//! A reply's completion id, as [`collect_stream`] passes it on: in stream
//! order, beside the reasoning, so whoever runs the loop knows which reply a
//! press that ends the thinking is for. It is none of the reply's text.

use std::pin::Pin;

use anyhow::Result;
use futures_util::stream;
use gglib_agent::collect_stream;
use gglib_core::{AgentEvent, LlmStreamEvent};
use tokio::sync::mpsc;

fn make_stream(
    events: Vec<LlmStreamEvent>,
) -> Pin<Box<dyn futures_core::Stream<Item = Result<LlmStreamEvent>> + Send>> {
    Box::pin(stream::iter(events.into_iter().map(Ok)))
}

#[tokio::test]
async fn the_completion_id_is_passed_on_in_order_and_is_no_text() {
    let (tx, mut rx) = mpsc::channel(16);
    let stream = make_stream(vec![
        LlmStreamEvent::CompletionId {
            id: "chatcmpl-7".into(),
        },
        LlmStreamEvent::ReasoningDelta {
            content: "Hmm.".into(),
        },
        LlmStreamEvent::TextDelta {
            content: "Done.".into(),
        },
        LlmStreamEvent::Done {
            finish_reason: Some("stop".into()),
        },
    ]);

    let response = collect_stream(stream, &tx).await.unwrap();
    drop(tx);

    assert_eq!(response.content, "Done.");
    assert_eq!(response.reasoning_content, "Hmm.");
    let mut kinds = Vec::new();
    while let Some(event) = rx.recv().await {
        kinds.push(match event {
            AgentEvent::CompletionId { id } => format!("id {id}"),
            AgentEvent::ReasoningDelta { .. } => "reasoning".to_owned(),
            AgentEvent::TextDelta { .. } => "text".to_owned(),
            other => format!("{other:?}"),
        });
    }
    assert_eq!(kinds, ["id chatcmpl-7", "reasoning", "text"]);
}
