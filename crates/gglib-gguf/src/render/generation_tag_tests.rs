//! A template's `generation` and `endgeneration` tags, held to what the
//! pinned llama-server renders.
//!
//! Each reading is what llama-server `b12774` answered `POST
//! /apply-template` on stories260K with the template given as a file.

use super::super::{ChatKwargs, ChatMessage, ChatTemplate, RenderError, VocabTokens, render_chat};

/// Inkling-2-Mini's template as the model carries it. It wraps the text of
/// a model's turn in a `generation` pair.
const INKLING_2: &str = include_str!("testdata/thinkingmachines-Inkling-2-Mini.jinja");

/// The pin's prompt for a question, its answer and a second question: the
/// answer is the turn the pair wraps.
const INKLING_2_THREE_TURNS: &str = "<|message_system|><|content_text|>Thinking effort level: 0.9<|end_message|><|message_user|><|content_text|>What is 17 times 23?<|end_message|><|message_model|><|content_text|>391<|end_message|><|content_model_end_sampling|><|message_user|><|content_text|>And 18 times 23?<|end_message|>";

/// The tags on lines of their own, indented.
const ON_LINES: &str = "{% for message in messages %}[{{ message.role }}]\n  {% generation %}\n{{ message.content }}\n  {% endgeneration %}\n;{% endfor %}";

/// The tags with a whitespace mark on each side.
const WITH_MARKS: &str = "{% for message in messages %}[{{ message.role }}]  {%- generation -%}  {{ message.content }}  {%- endgeneration -%}  ;{% endfor %}";

/// The tags with no mark, between spaces.
const PLAIN: &str = "{% for message in messages %}[{{ message.role }}] {% generation %} {{ message.content }} {% endgeneration %} ;{% endfor %}";

/// An opening tag with nothing to close it.
const UNPAIRED: &str = "{% for message in messages %}[{{ message.role }}] {% generation %} {{ message.content }} ;{% endfor %}";

/// A mark on one side of each tag only, with a space on one side and a tab
/// on the other, so which side is trimmed shows.
const ONE_SIDE: &str = "{% for message in messages %}[{{ message.role }}] {%- generation %}\t{{ message.content }} {% endgeneration -%}\t;{% endfor %}";

/// A word after the tag's own, which llama-server refuses the template for.
const WORD_AFTER: &str = "{% for message in messages %}[{{ message.role }}] {% generation x %} {{ message.content }} ;{% endfor %}";

/// stories260K's tokens, as the pin served them beside the readings.
fn template(source: &str) -> Result<ChatTemplate, RenderError> {
    let vocab = VocabTokens {
        bos: "<s>".to_owned(),
        eos: "</s>".to_owned(),
        add_bos: true,
        add_eos: false,
    };
    ChatTemplate::new(source, vocab)
}

fn rendered(source: &str, messages: &[ChatMessage]) -> String {
    let kwargs = ChatKwargs::from_request(&serde_json::json!({})).expect("valid");
    let template = template(source).expect("compiles");
    render_chat(&template, messages, true, &kwargs).expect("renders")
}

/// The template as the model carries it compiles, and its model turn
/// renders as the pin renders it.
#[test]
fn inkling_2s_template_renders_a_model_turn_as_the_pin_does() {
    assert!(INKLING_2.contains("{%- generation -%}"), "as carried");
    let chat = [
        ChatMessage::new("user", "What is 17 times 23?"),
        ChatMessage::new("assistant", "391"),
        ChatMessage::new("user", "And 18 times 23?"),
    ];
    assert_eq!(rendered(INKLING_2, &chat), INKLING_2_THREE_TURNS);
}

/// A tag writes nothing, and its whitespace marks, its line and its
/// indentation are read as any tag's are; neither tag needs the other.
#[test]
fn a_generation_tag_writes_nothing_and_keeps_its_whitespace_marks() {
    let hi = [ChatMessage::new("user", "hi")];
    assert_eq!(rendered(ON_LINES, &hi), "[user]\nhi\n;");
    assert_eq!(rendered(WITH_MARKS, &hi), "[user]hi;");
    assert_eq!(rendered(PLAIN, &hi), "[user]  hi  ;");
    assert_eq!(rendered(UNPAIRED, &hi), "[user]  hi ;");
    assert_eq!(rendered(ONE_SIDE, &hi), "[user]\thi ;");
}

/// A tag with a word after its own does not compile, as the pin refuses the
/// template: it is left as it is, and minijinja refuses the statement.
#[test]
fn a_generation_tag_with_a_word_after_it_does_not_compile() {
    let Err(refused) = template(WORD_AFTER) else {
        panic!("compiled");
    };
    assert!(refused.to_string().contains("generation"), "{refused}");
}

/// A source of nothing but unclosed `{%` is read once through. It does not
/// compile, and is refused in the time one read takes.
#[test]
fn a_source_of_unclosed_tags_is_refused_without_a_search_from_each() {
    let source = "{%".repeat(200_000);
    let started = std::time::Instant::now();
    assert!(template(&source).is_err());
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
}
