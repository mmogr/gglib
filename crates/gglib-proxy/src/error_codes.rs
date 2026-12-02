//! The error codes gglib writes, as one table, and `docs/error-codes.json`
//! rendered from it (#1119).
//!
//! Clients match on these codes, so the list is published as data rather
//! than left in the Rust. The tests hold three things together: the
//! published file is this table rendered, every code a crate writes is in
//! the table, and every code in the table is written somewhere. What counts
//! as writing a code, and what the scan cannot see, is in `error_codes_scan`.
//!
//! A code relayed from llama-server or from a far machine is not gglib's and
//! is not here; [`is_gglib_code`] asks which a code is, for an agent run
//! that ends with the code its model's endpoint refused it with. To add a
//! code, write it, add its row here, and run
//! `GGLIB_WRITE_ERROR_CODES=1 cargo test -p gglib-proxy error_codes` to
//! rewrite the file.

use serde::Serialize;

#[cfg(test)]
/// The published file's shape. A change that would break a client that reads
/// version 0 is a new version.
const VERSION: u32 = 0;

#[cfg(test)]
/// The published file, from the repository root.
const PUBLISHED: &str = "docs/error-codes.json";

#[cfg(test)]
const ABOUT: &str = "The error codes gglib writes itself, rather than relays from \
llama-server, on its proxy and the daemon's runs. The proxy refuses with \
{\"error\":{\"message\":...,\"type\":...,\"code\":...}}, whatever refused: a route, a guard, a \
body, query or path that does not read, a method a route does not take, or a path no route \
serves. Past its guards, the MCP gateway at /mcp answers in JSON-RPC, or with a bare status \
as MCP's transport does. A stream already under way can end \
with that object as a data: frame. A run that failed carries {\"code\":...,\"message\":...} as its \
error, on /v1/gglib/runs and /api/runs. The daemon's /api/runs refuses with \
{\"error\":...,\"status\":...,\"type\":<code>}, and the proxy answers a paired device's turn on a \
hub chat with the daemon's refusal of it. The daemon's guards in front of /api refuse with \
upper-case types of their own, such as HOST_NOT_ALLOWED, which are not listed here. Match on \
code. type is the type the proxy writes beside the code: null where it writes more than one, \
or none. status is the HTTP status of every response that carries the code: null where those \
responses' writers do not all fix the same one, or where no response carries it, only a stream \
frame or a run's error. An availability answer is not such a response: GET /v1/gglib/images/drawing \
and the daemon's GET /api/images/drawing answer 200 to any query that reads, and the code in \
that body is the one a request to draw would be refused with.";

/// One code: what a client matches on, the `type` written beside it, the
/// status of the response that carries it, and a line on what it means.
#[derive(Serialize)]
struct ErrorCode {
    code: &'static str,
    #[serde(rename = "type")]
    kind: Kind,
    status: Option<u16>,
    meaning: &'static str,
}

/// The `type` the proxy writes beside a code, published as it or as null.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// This one, wherever the proxy writes the code.
    One(&'static str),
    /// More than one: it depends on the writer, or is llama-server's.
    Many,
    /// None: the proxy never writes the code beside a type.
    Untyped,
}

impl Serialize for Kind {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::One(kind) => serializer.serialize_str(kind),
            Self::Many | Self::Untyped => serializer.serialize_none(),
        }
    }
}

const fn row(
    code: &'static str,
    kind: Kind,
    status: Option<u16>,
    meaning: &'static str,
) -> ErrorCode {
    ErrorCode {
        code,
        kind,
        status,
        meaning,
    }
}

const INVALID: Kind = Kind::One("invalid_request_error");
const SERVER: Kind = Kind::One("server_error");
const UNAVAILABLE: Kind = Kind::One("service_unavailable");
const RATE: Kind = Kind::One("rate_limit_error");
const MANY: Kind = Kind::Many;
const UNTYPED: Kind = Kind::Untyped;

/// Every code, one row each: rustfmt would give every field of a row its own
/// line, and the table would stop reading as one.
#[rustfmt::skip]
const CODES: &[ErrorCode] = &[
    // The proxy's own refusals: `ErrorResponse`'s constructors.
    row("model_loading", UNAVAILABLE, Some(503), "The model is still loading; retry shortly."),
    row("admission_timeout", UNAVAILABLE, Some(503), "The request waited its limit for the model without being admitted; retry shortly."),
    row("model_not_found", INVALID, None, "No model with that id or name is in the catalog: a 404. A run or turn that says draw and names an image_model no longer in the catalog is refused with this code as a 400. A turn whose chat names a model this machine does not hold ends failed with it, the message naming the model."),
    row("profile_not_found", INVALID, Some(404), "No model has that name, and its :suffix names no inference profile."),
    row("not_an_embedding_model", INVALID, Some(400), "An embeddings request named a model not tagged embedding."),
    row("embedding_model_cannot_chat", INVALID, Some(400), "A chat request named an embedding model."),
    row("image_model_cannot_chat", INVALID, Some(400), "A chat request named an image model, which draws and cannot chat."),
    row("image_model_incomplete", INVALID, Some(400), "An image model's family needs a file it has none linked for, such as its VAE; the message names every missing role and the gglib model update --component command that links it."),
    row("model_load_failed", SERVER, Some(500), "The model did not load: its engine cannot start, its server could not be started or reached, stopped while loading, or was not ready in time. The proxy says which, and nothing of the machine; the daemon's API, which only its owner reaches, says why, with the line the engine printed."),
    row("image_runtime_not_installed", SERVER, Some(503), "An image model was asked for and stable-diffusion.cpp's sd-server is not installed; install it with gglib config sd install. Retrying will not help."),
    row("model_does_not_fit", SERVER, Some(507), "A chat model's weights and its smallest context need more memory than this device gives a model; the message gives both sizes. Use a smaller model or quantization. Retrying will not help."),
    // Drawing: `ImageError::code`, on `/v1/images/generations` and the daemon's twin.
    row("not_an_image_model", INVALID, Some(400), "An image request named a model that is not an image model; name an image model, or leave the model out. Also what a run or turn is refused with when its image_model is not an image model."),
    row("invalid_image_size", INVALID, Some(400), "The size cannot be read as WIDTHxHEIGHT, or is not one the image model's family draws, in which case the message gives the family's rule and a size to try."),
    row("drawing_unavailable", INVALID, Some(400), "Nothing here can draw the request, or draw for a run that says draw: the chat's model is on another machine, the chat's model calls no tools, the proxy runs outside the daemon, there is no image runtime or no image model, there are several and none is named or set as the default, or the default or the only one is missing a file; the message says which. The availability routes answer 200 and give this code, with the reason, as what a request to draw would be refused with."),
    row("image_generation_failed", SERVER, Some(502), "No picture was drawn: the image runtime took the render and failed it, or lost it (try another prompt or size, or retry); the image runtime could not load the image model for the render. The image runtime's own words are in the message only at the daemon's own door, on the machine that drew, and in its log; the endpoint and its /mcp say the kind of failure, as the words can name a file there by its path; the image model was stopped while it drew; or a run sent with Draw ended because its model's first reply did not call the image tool (try again, or pick a model that calls tools)."),
    row("image_render_stalled", SERVER, Some(504), "The render made no progress for three minutes, or ran past its thirty-minute limit, so the image model was stopped; retry."),
    row("model_cannot_read_images", INVALID, Some(400), "A message carries an image and the model has no projector linked; link one with gglib model update <model> --projector <path>."),
    row("request_too_large", INVALID, Some(413), "The request body is over its route's limit: 32 MiB for a chat completion, an image request or a run, 2 MiB for an embeddings request, a load or a shutdown."),
    // An image a message carries by id (`AttachmentError`).
    row("image_too_large", INVALID, Some(413), "An uploaded image is over the 8 MiB one image may be."),
    row("unsupported_image", INVALID, Some(400), "An uploaded file is not a PNG or a JPEG whose size can be read."),
    row("attachment_not_found", INVALID, None, "A message names an image id that is not stored (400), or an image was asked for by an id that is not stored (404); upload the image again. Also what keeping a picture on a chat is refused with (400): when the picture to keep is not stored, which an upload fixes, or when the picture it was made from is on no tool row of that chat, which no upload changes."),
    row("request_images_too_large", INVALID, Some(400), "The images a chat's messages carry, history included, are over the 16 MiB one request to a model may carry; the run is refused before it starts. Start a new chat, or send fewer or smaller images."),
    row("upstream_error", MANY, None, "The model server (for a run, the proxy) failed, could not be reached, or ended a reply early; the type beside it may be llama-server's."),
    row("context_length_exceeded", Kind::One("context_length_exceeded"), Some(400), "The conversation does not fit the model's context even trimmed; start a new one."),
    row("invalid_request", INVALID, Some(400), "The request could not be read or is not valid."),
    row("internal_error", SERVER, None, "gglib failed on its own side; the message says where."),
    row("model_file_not_found", INVALID, Some(404), "The model is in the catalog but its file is missing."),
    row("pinned_model_mismatch", INVALID, Some(404), "This endpoint serves one pinned model, and the request named another."),
    // A press that ends a reply's thinking (`POST /v1/chat/completions/control`).
    row("model_not_running", INVALID, Some(409), "A press to end a reply's thinking named a model no llama-server here is running, so nothing was sent; a press never loads a model."),
    row("cannot_wrap_up", INVALID, Some(409), "A press to end a reply's thinking named a model gglib's own in-process engine serves, which cannot end a reply's thinking."),
    // The guards in front of every route.
    row("host_not_allowed", INVALID, Some(403), "The Host is neither loopback nor a host allowed with --allowed-host."),
    row("origin_not_allowed", INVALID, Some(403), "A page on another site sent a change."),
    row("invalid_api_key", INVALID, Some(401), "The bearer token is missing or wrong."),
    row("device_not_paired", INVALID, Some(403), "A request came through the tunnel without a paired device's key."),
    row("mcp_not_allowed_over_tunnel", INVALID, Some(403), "The MCP gateway is never reachable through the tunnel."),
    // What no route answers.
    row("unknown_route", INVALID, Some(404), "No route serves the path. gglib's own routes are under /v1/gglib/."),
    row("method_not_allowed", INVALID, Some(405), "The route does not take the request's method; the Allow header lists the ones it does."),
    // Stopping the daemon (`POST /v1/gglib/proxy/shutdown`).
    row("no_daemon_to_stop", INVALID, Some(409), "The proxy runs outside the gglib daemon, so there is nothing to stop from here."),
    // The runs and the hub's chats.
    row("device_not_named", INVALID, Some(403), "The route serves a paired device through the tunnel, and the request did not name one."),
    row("runs_unavailable", UNAVAILABLE, Some(503), "This proxy runs outside the gglib daemon, so it holds no runs."),
    row("chats_unavailable", UNAVAILABLE, Some(503), "This proxy runs outside the gglib daemon, so it holds no chats."),
    row("not_found", INVALID, Some(404), "Nothing with that id is visible to the caller."),
    row("conflict", INVALID, Some(409), "The run id is taken, the conversation already has a live reply, or a run or a device's turn names a chat that ran on another machine."),
    row("not_yours", INVALID, Some(403), "The run belongs to a paired device, so only that device may read its reply."),
    row("too_many_runs", RATE, Some(429), "Too many runs are still going; cancel one or wait."),
    row("shutting_down", MANY, Some(503), "The daemon is stopping, so it starts no more runs."),
    // The daemon's refusals of an agent run, relayed to a device's turn.
    row("conversation_not_found", INVALID, Some(404), "No conversation has that id."),
    row("agent_busy", RATE, Some(429), "Every agent loop slot is in use; retry later."),
    row("no_model", INVALID, Some(422), "The chat names no model and nothing is running on the hub."),
    row("model_unavailable", SERVER, Some(503), "The chat's model could not be loaded on the hub. When it did not load or its file is missing, the message says why: in full on this machine's own turn, as its kind alone on a paired device's."),
    row("unavailable", SERVER, Some(503), "Something the run needs is unavailable, such as a model stopped while the run was prepared; retry."),
    // The daemon's refusals of its own page's run, which a device's turn never meets.
    row("folder_unusable", UNTYPED, Some(400), "The folder a run says is not an absolute path to a folder on this machine; the message names the path."),
    row("folder_missing", UNTYPED, Some(409), "The folder the conversation remembers is gone; say another folder, or \"\" to clear it."),
    // A change to a chat (ADR 0017), and a run that answers one, refused by the
    // branching rules: on /api the code is the refusal's type, and the proxy
    // answers a device's change or turn with it beside this type.
    row("message_not_found", INVALID, Some(404), "The message a change to a chat names is not in its conversation."),
    row("unchanged", INVALID, Some(400), "The edit leaves the message as it was."),
    row("not_a_reply", INVALID, Some(400), "The message a regenerate names is a question; only a reply is answered again."),
    row("nothing_to_answer", INVALID, Some(409), "The conversation does not end in a question with no reply, so a regenerate or a run that answers it has nothing to answer."),
    // Inside a stream already under way.
    row("upstream_timeout", SERVER, Some(504), "The model server sent nothing, or did not finish, within its time limit; retry."),
    // A run's error, which no response carries on its own.
    row("run_panicked", UNTYPED, None, "The run stopped on an internal failure."),
    row("proxy_not_running", UNTYPED, None, "The proxy was not running, so the chat run had nowhere to go."),
    row("log_full", UNTYPED, None, "The reply passed the 8 MB a run may hold."),
    row("max_iterations", UNTYPED, None, "The agent reached its iteration limit without a final answer."),
    row("loop_detected", UNTYPED, None, "The agent repeated the same tool calls and got the same results, so the run was stopped."),
    row("stagnation_detected", UNTYPED, None, "The agent gave the same reply too often, so the run was stopped."),
    row("too_many_tool_calls", UNTYPED, None, "The model asked for more tool calls at once than are allowed."),
    row("turn_too_long", UNTYPED, None, "The model's turn was cut off at its token limit while it wrote a tool call, or before it wrote any text, so the agent run stopped rather than use half of it; retry, or turn thinking off."),
    row("no_answer", UNTYPED, None, "The agent run's final reply was no answer: it had no text, or it was a tool call written as text on a turn that offered no tools. What the model wrote, its thinking included, is in the run's events."),
    row("agent_error", UNTYPED, None, "The agent loop failed; the run's last event says why. A run whose model's server refused its request ends with the refusal's code instead when it is one of these."),
    row("transcript_not_saved", UNTYPED, None, "The reply could not be saved to its conversation."),
];

#[cfg(test)]
/// The published file's whole text.
fn render() -> String {
    #[derive(Serialize)]
    struct Published {
        version: u32,
        about: &'static str,
        codes: &'static [ErrorCode],
    }
    let published = Published {
        version: VERSION,
        about: ABOUT,
        codes: CODES,
    };
    let mut text = serde_json::to_string_pretty(&published).expect("the table serializes");
    text.push('\n');
    text
}

/// Whether `code` is one of gglib's own codes, a row of the table, rather
/// than one relayed from llama-server or the tunnel, or one this build does
/// not know.
#[must_use]
pub fn is_gglib_code(code: &str) -> bool {
    CODES.iter().any(|row| row.code == code)
}

#[cfg(test)]
#[path = "error_codes_tokens.rs"]
mod error_codes_tokens;

#[cfg(test)]
#[path = "error_codes_items.rs"]
mod error_codes_items;

#[cfg(test)]
#[path = "error_codes_scan.rs"]
mod error_codes_scan;

#[cfg(test)]
#[path = "error_codes_tests.rs"]
mod error_codes_tests;

#[cfg(test)]
#[path = "error_codes_scan_tests.rs"]
mod error_codes_scan_tests;
