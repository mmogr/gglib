//! What llama-server does with a tool, for the recorder: the status each
//! `tool_choice` is answered with, and the grammar `/slots` shows for the
//! task that answered.
//!
//! The status is a plain reading of its own, and a question answered with
//! anything but a 200 records nothing more: the slot then still shows the
//! task before it, whose grammar is another question's. `make adr-readings`
//! fails on such a status, and leaves the approvals of what was not read.

use serde_json::{Value, json};

use super::launch::Server;
use super::project::{Criterion, Engine, Recording};
use super::readings::{CHAT, json_of, prompt_tokens, question};

/// The templates asked with a tool and nothing else. Their prompt holds
/// today's date, so nothing rendered from it is kept: no render, no shape
/// and no stream. The grammar is written from the template and the tool.
const TOOL_TEMPLATES: [&str; 1] = ["meta-llama-Llama-3.2-3B-Instruct"];

/// [`TOOL_TEMPLATES`], of the engine that takes a tool: the in-process engine
/// refuses one with a 400.
pub(super) const fn templates_asked(engine: Engine) -> &'static [&'static str] {
    match engine {
        Engine::LlamaServer => &TOOL_TEMPLATES,
        Engine::InProcess => &[],
    }
}

/// Each `tool_choice` a template is asked under.
const CHOICES: [&str; 3] = ["auto", "required", "none"];

static CONSTRAIN: Criterion = Criterion {
    adr: "0002",
    quote: "upstream constrains dialect tool calls under both `tool_choice: \"required\"` and `\"auto\"`, with arguments conforming to the tool's own JSON Schema rather than merely being well-formed JSON",
    how_read: "stories260K under the template, one tool, tool_choice as named, without ignore_eos, answered 200; /slots with LLAMA_SERVER_SLOTS_DEBUG=1 once idle: grammar non-empty, grammar_lazy, grammar_triggers non-empty",
    if_moved: "what rests on it is re-taken: ADR 0002's deferral of the tool-call grammar to llama-server, and tool-call repair, which re-issues an invalid auto call under required",
};

/// [`TOOL_TEMPLATES`]' readings: each choice's status and grammar.
pub(super) async fn read_grammars(server: &Server, template: &str, r: &mut Recording) {
    for choice in CHOICES {
        ask(server, template, choice, r).await;
    }
}

/// A dateless template's: each choice's status and grammar, the shape of
/// what llama-server answered, and the chat format it parses under `auto`.
pub(super) async fn read_tools(server: &Server, template: &str, r: &mut Recording) {
    for choice in CHOICES {
        let Some((answer, slots)) = ask(server, template, choice, r).await else {
            continue;
        };
        r.shape_of("chat completion", &answer);
        if choice == "auto" {
            r.shape_of("/slots (debug)", &slots);
            r.plain(
                format!("slots_chat_format.{template}"),
                slots[0]["params"]["chat_format"].clone(),
            );
        }
    }
}

/// Whether the tool is rendered under `none`, where the question without one
/// is `without` tokens long. Its status is `none_grammar.<template>.status`.
pub(super) async fn read_rendered_under_none(
    server: &Server,
    template: &str,
    without: u64,
    r: &mut Recording,
) {
    let answer = server.post(CHAT, &question(Some("none"))).await;
    if answer.0 == 200 {
        r.plain(
            format!("tools_rendered_under_none.{template}"),
            prompt_tokens(answer) > without,
        );
    }
}

/// Ask with a tool under `choice`, and record the status and, of a 200, the
/// grammar of the task that answered. A 200's answer and `/slots`.
async fn ask(
    server: &Server,
    template: &str,
    choice: &str,
    r: &mut Recording,
) -> Option<(Value, Value)> {
    let name = format!("{choice}_grammar.{template}");
    let (status, body) = server.post(CHAT, &question(Some(choice))).await;
    r.plain(format!("{name}.status"), status);
    if status != 200 {
        eprintln!("{name}: no grammar reading, the question was answered {status}: {body}");
        return None;
    }
    let (slots, _) = server.idle_slots().await;
    let read = DebugView::of(&slots[0]["params"]);
    if choice == "none" {
        r.plain(format!("{name}.grammar"), read.grammar);
    } else {
        r.named(format!("{name}.grammar"), read.grammar, &CONSTRAIN);
        r.named(format!("{name}.lazy"), read.lazy, &CONSTRAIN);
        r.named(
            format!("{name}.triggers_present"),
            read.triggers,
            &CONSTRAIN,
        );
    }
    Some((json_of(&body), slots))
}

/// What a slot's debug view says of its last task's grammar.
#[derive(Debug, PartialEq, Eq)]
struct DebugView {
    grammar: bool,
    lazy: bool,
    triggers: bool,
}

impl DebugView {
    /// From the `params` of a slot that has just run a task.
    ///
    /// They hold the three grammar keys, an empty grammar among them, only
    /// under `LLAMA_SERVER_SLOTS_DEBUG`. One that is not there, or a slot
    /// with no `params`, says nothing of the grammar, and stops the recording.
    fn of(params: &Value) -> Self {
        let missing = |key: &str| -> ! {
            panic!("/slots has no params.{key}: is LLAMA_SERVER_SLOTS_DEBUG=1 read?")
        };
        Self {
            grammar: params["grammar"]
                .as_str()
                .map_or_else(|| missing("grammar"), |text| !text.is_empty()),
            lazy: params["grammar_lazy"]
                .as_bool()
                .unwrap_or_else(|| missing("grammar_lazy")),
            triggers: params["grammar_triggers"]
                .as_array()
                .map_or_else(|| missing("grammar_triggers"), |list| !list.is_empty()),
        }
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::AsyncWriteExt as _;
    use tokio::net::TcpListener;

    use super::*;

    /// A server that answers every chat with `status`, and `/slots` with one
    /// idle slot whose last task has `params`, if it has any.
    async fn answering(status: u16, params: Option<Value>) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let mut slot = json!({"id": 0, "is_processing": false});
        if let Some(params) = params {
            slot["params"] = params;
        }
        let slots = json!([slot]).to_string();
        tokio::spawn(async move {
            while let Ok((request, mut socket)) = gglib_test_http::accept(&listener).await {
                let (status, body) = match request.path.as_str() {
                    "/slots" => (200, slots.as_str()),
                    _ => (status, r#"{"choices":[],"usage":{"prompt_tokens":9}}"#),
                };
                let head = format!(
                    "HTTP/1.1 {status} X\r\nconnection: close\r\ncontent-length: {}\r\n\r\n",
                    body.len()
                );
                let _ = socket.write_all(head.as_bytes()).await;
                let _ = socket.write_all(body.as_bytes()).await;
                let _ = socket.shutdown().await;
            }
        });
        Server::at(&base)
    }

    /// The debug view of a task with a lazy grammar.
    fn lazy_grammar() -> Value {
        json!({"grammar": "root ::= \"x\"", "grammar_lazy": true,
               "grammar_triggers": [{"type": 0}], "chat_format": "peg-native"})
    }

    /// Every reading of `r`, with whether an ADR names it.
    fn readings(r: &Recording) -> Vec<(&str, String, bool)> {
        let each = r.observed.iter();
        each.map(|(name, (value, adr))| (name.as_str(), value.to_string(), adr.is_some()))
            .collect()
    }

    /// `ignore_eos` bans the tokens a grammar ends on, so a question with a
    /// tool leaves it out; the one without is asked of both engines with it.
    #[test]
    fn only_a_question_without_a_tool_sends_ignore_eos() {
        assert_eq!(
            question(None),
            json!({
                "messages": [{"role": "user", "content": "What is the weather in Paris?"}],
                "max_tokens": 4, "ignore_eos": true, "temperature": 0, "seed": 1,
            })
        );
        for choice in CHOICES {
            let asked = question(Some(choice));
            assert_eq!(asked["ignore_eos"], Value::Null, "{choice}");
            assert_eq!(asked["tool_choice"], json!(choice));
            assert!(asked["tools"][0]["function"].is_object(), "{choice}");
        }
    }

    /// The slot still shows the task before a refused question, and nothing
    /// of it is recorded.
    #[tokio::test]
    async fn a_question_not_answered_200_records_its_status_and_no_grammar() {
        let server = answering(400, Some(lazy_grammar())).await;
        let mut r = Recording::default();
        read_tools(&server, "t", &mut r).await;
        let status = |choice| (choice, "400".to_owned(), false);
        assert_eq!(
            readings(&r),
            [
                status("auto_grammar.t.status"),
                status("none_grammar.t.status"),
                status("required_grammar.t.status"),
            ]
        );
        assert!(r.shape.is_empty(), "{:?}", r.shape);
    }

    /// No reading but the grammar's, of a template whose prompt holds a date.
    #[tokio::test]
    async fn a_dated_template_keeps_its_statuses_and_grammars_alone() {
        let server = answering(200, Some(lazy_grammar())).await;
        let mut r = Recording::default();
        read_grammars(&server, "t", &mut r).await;
        let reading = |name, value: &str, adr| (name, value.to_owned(), adr);
        assert_eq!(
            readings(&r),
            [
                reading("auto_grammar.t.grammar", "true", true),
                reading("auto_grammar.t.lazy", "true", true),
                reading("auto_grammar.t.status", "200", false),
                reading("auto_grammar.t.triggers_present", "true", true),
                reading("none_grammar.t.grammar", "true", false),
                reading("none_grammar.t.status", "200", false),
                reading("required_grammar.t.grammar", "true", true),
                reading("required_grammar.t.lazy", "true", true),
                reading("required_grammar.t.status", "200", false),
                reading("required_grammar.t.triggers_present", "true", true),
            ]
        );
        assert!(r.shape.is_empty() && r.bodies.is_empty() && r.prompts.is_empty());
    }

    /// What `/slots` shows without the debug switch: a task, and no grammar.
    #[tokio::test]
    #[should_panic(expected = "/slots has no params.grammar: is LLAMA_SERVER_SLOTS_DEBUG=1 read?")]
    async fn a_task_without_its_debug_view_stops_the_recording() {
        let server = answering(200, Some(json!({"temperature": 0.0}))).await;
        read_grammars(&server, "t", &mut Recording::default()).await;
    }

    /// A question answered 200 has just run in the slot.
    #[tokio::test]
    #[should_panic(expected = "/slots has no params.grammar")]
    async fn a_slot_without_a_task_stops_the_recording() {
        let server = answering(200, None).await;
        read_grammars(&server, "t", &mut Recording::default()).await;
    }

    /// And one that was not has not, on a server that has answered nothing.
    #[tokio::test]
    async fn a_refusal_on_a_slot_without_a_task_records_its_status() {
        let server = answering(400, None).await;
        let mut r = Recording::default();
        read_grammars(&server, "t", &mut r).await;
        assert_eq!(readings(&r).len(), CHOICES.len(), "{:?}", readings(&r));
    }

    #[tokio::test]
    async fn whether_a_tool_is_rendered_under_none_is_read_of_a_200_alone() {
        for (status, without, read) in [(200, 8, Some(true)), (200, 9, Some(false)), (400, 8, None)]
        {
            let server = answering(status, None).await;
            let mut r = Recording::default();
            read_rendered_under_none(&server, "t", without, &mut r).await;
            let kept = r.observed.get("tools_rendered_under_none.t");
            assert_eq!(kept.map(|(value, _)| value.clone()), read.map(Value::from));
            assert_eq!(r.observed.len(), usize::from(read.is_some()));
        }
    }

    #[test]
    fn the_in_process_engine_is_launched_under_no_dated_template() {
        assert_eq!(templates_asked(Engine::InProcess), [""; 0]);
        assert_eq!(templates_asked(Engine::LlamaServer), TOOL_TEMPLATES);
    }

    /// An empty grammar is an answer; a key that is gone is not one.
    #[test]
    fn a_debug_view_is_read_whole() {
        let none = json!({"grammar": "", "grammar_lazy": false, "grammar_triggers": []});
        let read = DebugView {
            grammar: false,
            lazy: false,
            triggers: false,
        };
        assert_eq!(DebugView::of(&none), read);
        for key in ["grammar", "grammar_lazy", "grammar_triggers"] {
            let mut view = lazy_grammar();
            view.as_object_mut().unwrap().remove(key);
            let stopped = std::panic::catch_unwind(|| DebugView::of(&view));
            assert!(stopped.is_err(), "read without {key}: {stopped:?}");
        }
    }
}
