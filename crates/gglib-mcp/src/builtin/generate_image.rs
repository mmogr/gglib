//! `builtin:generate_image`: the chat model draws, through this machine's
//! image driver, only for a message the person sent with Draw pressed.
//!
//! The tool takes the prompt the model writes from the message, and a size,
//! a count and a seed when it wants them; never a model. Which image model
//! draws is the person's choice ([`DrawWith`], set by the door that composed
//! the tool) or, with none, the driver's (the default image model, or the
//! only complete one). The chat model is offered no such argument, and one
//! it sends anyway is not read.
//! While the render runs, each stage and step goes to the progress sink,
//! with its preview frame. Each image is stored as an attachment on the
//! tool's row, so the person sees it; the model reads one sentence saying
//! what was drawn, and never the image. A refusal or a failed render is a
//! result the model reads (`success: false`), not a fault of the loop.
//!
//! Of a draw the image runtime failed, or a model it could not load, a
//! missing file's included, the result says the kind of failure
//! ([`ImageError::remote_sentence`]), whoever's turn it is. The runtime's
//! own words can name a file of this machine by its full path, and a
//! result goes where another machine reads it: the run's events, which a
//! paired device's own run streams to it; the chat's saved row, which a
//! paired device that opens the chat is given; and the chat model's next
//! request. The whole sentence is logged here.
//!
//! Whether the tool is offered at all is [`DrawArm`]'s: armed for a run sent
//! with `draw: true`.
//! Such a run does not leave drawing to the model: its first reply must
//! call this tool, and it calls it once ([`DrawingTool::first_call`]).

use std::fmt;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use gglib_core::domain::agent::{FirstCall, ToolProgressSink, ToolProgressUpdate, ToolStage};
use gglib_core::ports::{
    ImageBatch, ImageError, ImageGenerationPort, ImageProgress, ImageRequest, ImageSize,
    ImageStage, MAX_IMAGES_PER_REQUEST,
};
use gglib_core::services::AttachmentService;
use gglib_core::{McpTool, ToolCall, ToolResult};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tracing::warn;

use super::BUILTIN_PREFIX;

/// The tool's name, unprefixed.
pub(crate) const NAME: &str = "generate_image";

/// What a run's failure says when a message sent with Draw got a first
/// reply that did not call this tool.
pub const NOT_ASKED: &str =
    "the model did not ask for the picture; try again or pick a model that calls tools";

/// The answer of a run sent with Draw when the model, asked after the tool
/// ran, says nothing. True whether the picture was drawn or the tool
/// answered with an error: the tool's own row says which.
pub const NO_WORDS: &str = "The model said nothing after the drawing tool ran.";

/// What the model is told on the request after the tool drew.
///
/// A model offered no tools is otherwise apt to say it cannot draw. Sent to
/// the model for that request and shown to no one. The words are
/// `gglib-core`'s, where the request pipeline knows a closing request by
/// them.
pub const THEN_SAY: &str = gglib_core::request_pipeline::DRAW_THEN_SAY;

/// What the model is told instead when the tool answered with an error.
pub const THEN_SAY_FAILED: &str = gglib_core::request_pipeline::DRAW_THEN_SAY_FAILED;

/// Whether the drawing tool is offered.
#[derive(Debug, Clone)]
pub enum DrawArm {
    /// Fixed for the life of a run: `true` for one sent with `draw: true`.
    Fixed(bool),
}

impl DrawArm {
    /// Whether the tool may be listed and called.
    #[must_use]
    pub fn is_armed(&self) -> bool {
        let Self::Fixed(armed) = self;
        *armed
    }
}

impl Default for DrawArm {
    /// Not armed.
    fn default() -> Self {
        Self::Fixed(false)
    }
}

/// The image model a person chose to draw with, by its catalogue id; none
/// for the one a request that names no model draws with.
///
/// A cell, shared with whoever composed the tool: a run's door sets it once
/// ([`DrawWith::model`]). The chat model never reads or fills it.
#[derive(Debug, Clone, Default)]
pub struct DrawWith(Arc<Mutex<Option<u32>>>);

impl DrawWith {
    /// A choice already made: `chosen`, or none.
    #[must_use]
    pub fn model(chosen: Option<u32>) -> Self {
        Self(Arc::new(Mutex::new(chosen)))
    }

    /// Choose `chosen` from now on, or with `None` go back to the default
    /// rule.
    pub fn set(&self, chosen: Option<u32>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = chosen;
    }

    /// The model chosen now, if one is.
    #[must_use]
    pub fn get(&self) -> Option<u32> {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Draws through `images`, storing what it draws through `attachments`.
#[derive(Clone)]
pub struct DrawingTool {
    images: Arc<dyn ImageGenerationPort>,
    attachments: Arc<AttachmentService>,
    with: DrawWith,
}

impl fmt::Debug for DrawingTool {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DrawingTool")
            .field("images", &self.images)
            .finish_non_exhaustive()
    }
}

impl DrawingTool {
    /// A tool over this machine's image driver (or the daemon's, for the
    /// CLI) and the store the run's images go to.
    #[must_use]
    pub fn new(images: Arc<dyn ImageGenerationPort>, attachments: Arc<AttachmentService>) -> Self {
        Self {
            images,
            attachments,
            with: DrawWith::default(),
        }
    }

    /// The same tool, drawing with the image model `with` holds whenever it
    /// is called: the person's choice, placed on the request the driver
    /// reads ([`ImageRequest::model`]) and nowhere the chat model sees.
    #[must_use]
    pub fn drawing_with(mut self, with: DrawWith) -> Self {
        self.with = with;
        self
    }

    /// What a run sent with Draw pressed is held to: its first reply calls
    /// this tool, by its qualified name, and is offered no other. Pressing
    /// Draw is the person's explicit ask, so whether to draw is not left to
    /// the model; a first reply that does not call this tool fails the run
    /// with [`NOT_ASKED`]. The tool then runs once: the model's next reply
    /// is offered no tools and is the run's answer, or [`NO_WORDS`] when it
    /// has no text. That next request tells the model what to say:
    /// [`THEN_SAY`] when the tool drew, [`THEN_SAY_FAILED`] when it answered
    /// with an error.
    #[must_use]
    pub fn first_call() -> FirstCall {
        FirstCall {
            tool: format!("{BUILTIN_PREFIX}{NAME}"),
            if_missing: NOT_ASKED.to_owned(),
            if_wordless: NO_WORDS.to_owned(),
            then_say: THEN_SAY.to_owned(),
            then_say_failed: THEN_SAY_FAILED.to_owned(),
        }
    }

    /// Draw what `call` asks for, telling `sink` how far it has got.
    pub(crate) async fn draw(&self, call: &ToolCall, sink: &dyn ToolProgressSink) -> ToolResult {
        let mut request = match request_of(&call.arguments) {
            Ok(request) => request,
            Err(why) => return ToolResult::text(call.id.clone(), why, false),
        };
        // The person's choice, never the arguments': `request_of` names no
        // model whatever they say.
        request.model = self.with.get().map(|id| id.to_string());
        match self.render(request, sink).await {
            Ok(batch) => self.store(call, &batch).await,
            Err(e) => ToolResult::text(call.id.clone(), failed_sentence(&e), false),
        }
    }

    /// Run the render, passing each report to `sink` as it comes.
    async fn render(
        &self,
        request: ImageRequest,
        sink: &dyn ToolProgressSink,
    ) -> Result<ImageBatch, ImageError> {
        let (reports, mut rx) = mpsc::channel(64);
        let work = self.images.generate(request, reports);
        tokio::pin!(work);
        let result = loop {
            tokio::select! {
                biased;
                Some(progress) = rx.recv() => sink.progress(update_of(progress)),
                result = &mut work => break result,
            }
        };
        while let Ok(progress) = rx.try_recv() {
            sink.progress(update_of(progress));
        }
        result
    }

    /// Store each image and say in one sentence what was drawn.
    async fn store(&self, call: &ToolCall, batch: &ImageBatch) -> ToolResult {
        let mut images = Vec::new();
        let mut refusals = Vec::new();
        for image in &batch.images {
            match self.attachments.ingest(&image.bytes).await {
                Ok(upload) => images.push(upload.info),
                Err(e) => refusals.push(e.to_string()),
            }
        }
        let content = drew_sentence(batch, images.len(), &refusals);
        ToolResult {
            images,
            ..ToolResult::text(
                call.id.clone(),
                content,
                refusals.len() < batch.images.len(),
            )
        }
    }
}

/// What a chat is told of a render that failed with `error`:
/// [`ImageError::remote_sentence`], and what that leaves out is logged
/// here, on the machine that drew.
fn failed_sentence(error: &ImageError) -> String {
    let whole = error.to_string();
    let said = error.remote_sentence();
    if said != whole {
        warn!(error = %whole, "a draw failed in a chat; the chat is told only the kind of failure");
    }
    said
}

/// "Drew 1 image, 1024x1024 PNG, with flux in 76 s; the user can see it, you
/// cannot." With any image refused by the store, what became of it; with
/// none stored, that the user cannot see them either.
pub(crate) fn drew_sentence(batch: &ImageBatch, stored: usize, refusals: &[String]) -> String {
    let drawn = batch.images.len();
    let plural = if drawn == 1 { "image" } else { "images" };
    let size = batch.images.first().map_or_else(String::new, |image| {
        let format = image
            .mime
            .strip_prefix("image/")
            .unwrap_or(image.mime)
            .to_uppercase();
        format!(", {}x{} {format}", image.width, image.height)
    });
    let secs = batch.elapsed.as_secs_f64().round();
    let head = format!(
        "Drew {drawn} {plural}{size}, with {} in {secs:.0} s",
        batch.model
    );
    if refusals.is_empty() {
        let them = if drawn == 1 { "it" } else { "them" };
        return format!("{head}; the user can see {them}, you cannot.");
    }
    let why = refusals.join("; ");
    if stored == 0 {
        return format!("{head}, but none could be stored, so the user cannot see them: {why}");
    }
    format!(
        "{head}; the user can see {stored} of them, you cannot. {} could not be stored: {why}",
        refusals.len()
    )
}

/// The request `arguments` ask for, or what is wrong with them, in words the
/// model can act on.
///
/// It names no image model, whatever `arguments` say: a `model` key is not
/// read, since which model draws is never the calling model's to choose.
///
/// A prompt, and optionally `size` (`WIDTHxHEIGHT`), `n` (1 to
/// [`MAX_IMAGES_PER_REQUEST`]) and `seed`. A `size` that is empty, or only
/// whitespace, is read as no size, the image model's default; it is the
/// tool's one optional argument that is a string. These are the tool's one set of
/// argument rules, for an agent run's call and for the `/mcp` gateway's
/// (exported as `gglib_mcp::image_request_of`). Arguments that are not an
/// object have no prompt.
///
/// # Errors
///
/// The sentence to hand the calling model: no prompt, a `size` that says
/// something and is not `WIDTHxHEIGHT`, or an `n` out of range.
pub fn request_of(arguments: &Value) -> Result<ImageRequest, String> {
    let prompt = arguments
        .get("prompt")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .ok_or_else(|| {
            "generate_image needs a prompt: describe the picture in detail".to_owned()
        })?;
    // An empty size is an absent one: a model fills an optional argument
    // it has nothing to say for with "".
    let named = arguments.get("size").and_then(Value::as_str);
    let size = match named.filter(|text| !text.trim().is_empty()) {
        Some(text) => Some(text.parse::<ImageSize>().map_err(|e| e.to_string())?),
        None => None,
    };
    let n = match arguments.get("n").and_then(Value::as_u64) {
        Some(n) => u8::try_from(n)
            .ok()
            .filter(|n| (1..=MAX_IMAGES_PER_REQUEST).contains(n))
            .ok_or_else(|| format!("n is from 1 to {MAX_IMAGES_PER_REQUEST}, not {n}"))?,
        None => 1,
    };
    Ok(ImageRequest {
        size,
        n,
        seed: arguments.get("seed").and_then(Value::as_i64),
        ..ImageRequest::new(prompt)
    })
}

/// A render's report, as the tool's progress.
pub(crate) fn update_of(progress: ImageProgress) -> ToolProgressUpdate {
    let mut update = match progress.stage {
        ImageStage::Queued { position, .. } => ToolProgressUpdate {
            position: Some(position),
            ..ToolProgressUpdate::stage(ToolStage::Queued)
        },
        ImageStage::Loading => ToolProgressUpdate::stage(ToolStage::Loading),
        ImageStage::Sampling { pass, step, total } => ToolProgressUpdate {
            pass: Some(pass),
            done: Some(step),
            total: Some(total),
            ..ToolProgressUpdate::stage(ToolStage::Sampling)
        },
        ImageStage::Decoding => ToolProgressUpdate::stage(ToolStage::Decoding),
        ImageStage::Finishing => ToolProgressUpdate::stage(ToolStage::Finishing),
    };
    update.preview = progress.preview;
    update
}

/// The tool as the model is offered it.
pub(crate) fn definition(_root: Option<&Path>) -> McpTool {
    McpTool::new(NAME)
        .with_description(
            "The user pressed Draw for this message. Call this once with a detailed prompt you \
             write from their message; then say in one sentence what you drew.",
        )
        .with_input_schema(json!({
            "type": "object",
            "properties": {
                "prompt": {
                    "type": "string",
                    "description": "A detailed description of the picture: subject, setting, \
                                    style, lighting, composition."
                },
                "size": {
                    "type": "string",
                    "description": "WIDTHxHEIGHT, such as 1024x1024; leave it out for the \
                                    model's default square."
                },
                "n": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": MAX_IMAGES_PER_REQUEST,
                    "description": "How many images; leave it out for one."
                },
                "seed": {
                    "type": "integer",
                    "description": "A seed, to draw the same picture again; leave it out for \
                                    a random one."
                }
            },
            "required": ["prompt"]
        }))
}

#[cfg(test)]
#[path = "generate_image_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "generate_image_cancel_tests.rs"]
mod cancel_tests;
