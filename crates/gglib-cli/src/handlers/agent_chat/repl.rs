//! Async REPL loop for `gglib chat`.
//!
//! # Design choices
//!
//! ## Blocking I/O and the Tokio runtime
//!
//! `rustyline::DefaultEditor::readline()` is synchronous, blocking the calling
//! thread until the user presses Enter.  Calling a blocking function directly
//! on a Tokio worker thread prevents other futures (MCP connections, SSE
//! streams, health checks) from running.
//!
//! **Solution**: each call to `readline` is wrapped in
//! [`tokio::task::spawn_blocking`], which hands the call to a dedicated
//! blocking-thread pool, returning the async executor immediately.
//!
//! ## Ctrl+C cancellation
//!
//! A Ctrl+C **during an agent response** is handled in [`super::turn`]: the
//! daemon's run is cancelled, and the REPL returns to the prompt.
//!
//! A Ctrl+C **at the readline prompt** is signalled by rustyline as
//! [`ReadlineError::Interrupted`]; the REPL prints a hint and continues to
//! the next prompt instead of exiting (keeping behaviour consistent with the
//! help text — `/quit` or Ctrl+D are the intended exit paths).

use std::io::{self, IsTerminal as _};
use std::sync::{Arc, Mutex};

use anyhow::Result;
use rustyline::DefaultEditor;
use rustyline::error::ReadlineError;

use gglib_core::domain::Thinking;
use gglib_core::domain::attachment::AttachmentId;
use gglib_core::domain::hub_chats::LocalTurn;

use crate::daemon_client::DaemonHandle;
use crate::target::Target;

use super::branches;
use super::draw::{DrawAsk, DrawSwitch};
use super::images::TurnImages;
use super::persistence::Conversation;
use super::pictures::Pictures;
use super::repl_line::{self, Line};
use super::turn::{self, Shown};

// =============================================================================
// Help text
// =============================================================================

pub(super) const REPL_HELP: &str = "\
  /help     print this message
  /image <path>  attach a PNG or JPEG to your next message
  /retry    answer the last question again; a saved reply is kept, on its own branch
  /edit <text>   ask the last question again as <text>; a reply to it is kept, on its own branch
  /branch   copy the chat into a new branch and go on there
  /branches list the other branches along the chat
  /draw     let the model draw a picture for your next message
  /draw <description>  send <description> now, and let the model draw for it
  /draw with <model>   /draw, with that image model (a name or id) from now on
  /draw default  /draw, with the daemon's default image model again
  /draw list     list the daemon's image models
  /quit     exit the session
  /exit     exit the session
  Ctrl+C    cancel the current agent response (return to prompt)
  Ctrl+D    exit the session (EOF)";

// =============================================================================
// Public entry point
// =============================================================================

/// A session at the prompt: the daemon its turns go to, the conversation
/// they are added to, and what each turn carries besides what is typed.
pub(crate) struct Session<'a> {
    pub daemon: DaemonHandle,
    pub conversation: Conversation<'a>,
    /// The images attached to the next message.
    pub images: TurnImages<'a>,
    /// The Draw switch (`/draw`). Private, so every session is made by
    /// [`Session::new`] and draws by one rule, however it was started.
    draw: DrawSwitch,
    /// The folder each turn says (`files`); `None` says none.
    pub folder: Option<String>,
    /// The Thinking choice this command line named, said on each turn.
    pub thinking: Option<Thinking>,
    pub shown: Shown,
    /// How the pictures a turn's tools make are shown.
    pictures: Pictures<'a>,
}

impl<'a> Session<'a> {
    /// A session on `target`'s model: `gglib chat`'s, and a `gglib q`
    /// continued into chat. Its Draw switch asks `daemon` whether it can
    /// draw ([`DrawSwitch::for_session`]).
    pub(crate) fn new(
        daemon: DaemonHandle,
        conversation: Conversation<'a>,
        images: TurnImages<'a>,
        target: Target,
        folder: Option<String>,
        thinking: Option<Thinking>,
        shown: Shown,
    ) -> Self {
        let draw = DrawSwitch::for_session(&daemon, target);
        // A tool's line, and its images' markers, go to stderr.
        let to_terminal = !shown.quiet && io::stderr().is_terminal();
        let pictures = Pictures::for_stream(images.service(), to_terminal);
        Self {
            daemon,
            conversation,
            images,
            draw,
            folder,
            thinking,
            shown,
            pictures,
        }
    }
}

impl Session<'_> {
    /// The turn that adds `content` and `images` to the conversation, or,
    /// with `answer_saved`, answers the question it already ends in.
    fn turn(&self, content: String, images: Vec<AttachmentId>, answer_saved: bool) -> LocalTurn {
        let (draw, image_model) = self.draw.turn();
        LocalTurn {
            conversation_id: self.conversation.id,
            content,
            images,
            thinking: self.thinking,
            answer_saved,
            draw,
            image_model,
            folder: self.folder.clone(),
        }
    }

    /// Send `turn`, and show its reply. Draw is for one message, so whatever
    /// the turn did, finished, failed, refused or cancelled, the message
    /// after it is offered no image tool. `true` when the reply gave its
    /// answer; otherwise why it gave none, a refusal among them, has been
    /// said on stderr.
    pub(crate) async fn send(&self, turn: &LocalTurn) -> bool {
        let sent = turn::send(&self.daemon, turn, self.shown, Some(&self.pictures)).await;
        self.draw.sent();
        sent.unwrap_or_else(|refused| {
            eprintln!("  ✗  {refused}");
            false
        })
    }
}

/// What a line typed at the prompt comes to.
#[derive(Debug)]
pub(super) enum Typed {
    /// `/quit` or `/exit`.
    Quit,
    /// A command, done: nothing to send.
    Done,
    /// A turn to send.
    Turn(LocalTurn),
}

impl Session<'_> {
    /// Do what `input`, a trimmed line, asks: a command is done here, and a
    /// message, or a change that leaves a question to answer, is a turn.
    pub(super) async fn typed(&mut self, input: &str) -> Typed {
        match repl_line::read(input, &mut self.images).await {
            Line::Empty => Typed::Done,
            Line::Quit => Typed::Quit,
            Line::Help => {
                println!("{REPL_HELP}");
                Typed::Done
            }
            Line::Image(reply) => {
                eprintln!("{reply}");
                Typed::Done
            }
            Line::Branches => {
                branches::list(&self.conversation).await;
                Typed::Done
            }
            // A change that leaves a question to answer is answered by a
            // turn that adds no message.
            Line::Change(ask) => {
                if branches::go(&self.daemon, &mut self.conversation, ask).await {
                    Typed::Turn(self.turn(String::new(), Vec::new(), true))
                } else {
                    Typed::Done
                }
            }
            Line::Draw(ask) => {
                let said = self.draw.say(&ask).await;
                match ask {
                    // Images attached for the next message are taken only
                    // once it is sent, so a refusal leaves them waiting.
                    DrawAsk::Now(description) if self.draw.is_armed() => {
                        let images = self.images.take();
                        Typed::Turn(self.turn(description, images, false))
                    }
                    _ => {
                        eprintln!("{said}");
                        Typed::Done
                    }
                }
            }
            Line::Send { content, images } => Typed::Turn(self.turn(content, images, false)),
        }
    }
}

/// Run the interactive agent REPL until the user quits or reaches EOF.
///
/// Each message typed is a turn on the session's conversation, which the
/// daemon answers from the history it keeps. Also called by `gglib q` to go
/// on from a question as a chat.
pub(crate) async fn run_repl(mut session: Session<'_>) -> Result<()> {
    // Wrap the editor in Arc<Mutex> so it can be moved into spawn_blocking
    // on each turn while retaining readline history across turns.
    let editor: Arc<Mutex<DefaultEditor>> =
        Arc::new(Mutex::new(DefaultEditor::new().map_err(|e| {
            anyhow::anyhow!("failed to initialise readline editor: {e}")
        })?));

    println!("Agentic chat ready. Type /help for help, /quit to exit.");
    let id = session.conversation.id;
    println!(
        "{}Session #{id} — resume later with: gglib chat --continue {id}{}",
        crate::presentation::style::DIM,
        crate::presentation::style::RESET,
    );

    // ── REPL outer loop ──────────────────────────────────────────────────────
    loop {
        // ── 1. Read user input (blocking → spawn_blocking) ───────────────────
        let ed = Arc::clone(&editor);
        let line = tokio::task::spawn_blocking(move || {
            ed.lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .readline("You: ")
        })
        .await?;

        let input = match line {
            Ok(text) => text,
            Err(ReadlineError::Interrupted) => {
                // Ctrl+C at the prompt → cancel any pending input and return
                // to the prompt.  (Use /quit or Ctrl+D to exit the session.)
                println!("[use /quit or Ctrl+D to exit]");
                continue;
            }
            Err(ReadlineError::Eof) => break, // Ctrl+D / EOF
            Err(e) => return Err(anyhow::anyhow!("readline error: {e}")),
        };

        match session.typed(input.trim()).await {
            Typed::Quit => break,
            Typed::Done => {}
            Typed::Turn(turn) => {
                session.send(&turn).await;
            }
        }
    }

    let id = session.conversation.id;
    println!(
        "{}Session #{id} saved. Resume with: gglib chat --continue {id}{}",
        crate::presentation::style::DIM,
        crate::presentation::style::RESET,
    );

    Ok(())
}

#[cfg(test)]
#[path = "repl_turn_tests.rs"]
mod repl_turn_tests;
