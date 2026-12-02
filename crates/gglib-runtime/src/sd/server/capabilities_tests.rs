//! What sd-server's capabilities answer says about drawing: its real
//! answers for a model it can draw with and for one it cannot, and every
//! answer that says neither.

use super::*;
use crate::sd::fake_server::{CANNOT_DRAW, DRAWS, FakeSdServer};

#[test]
fn a_model_it_draws_with_can_draw() {
    assert_eq!(can_draw(200, DRAWS), CanDraw::Yes);
}

/// A main file cut short and a chat model's GGUF: a 200 with no mode.
#[test]
fn a_model_it_cannot_draw_with_cannot() {
    assert_eq!(can_draw(200, CANNOT_DRAW), CanDraw::No);
    assert_eq!(
        can_draw(200, r#"{"supported_modes":["vid_gen"]}"#),
        CanDraw::No,
        "a model that only makes video draws no picture"
    );
}

/// Anything that is not a 200 with a list of modes says nothing either way.
#[test]
fn an_answer_that_says_neither_is_unknown() {
    for (status, body) in [
        (404, r#"{"error":"not found"}"#),
        (500, DRAWS),
        (200, "not json"),
        (200, "{}"),
        (200, r#"{"supported_modes":null}"#),
        (200, r#"{"supported_modes":"img_gen"}"#),
    ] {
        assert!(
            matches!(can_draw(status, body), CanDraw::Unknown(_)),
            "{status} {body}"
        );
    }
}

#[tokio::test]
async fn the_fake_is_asked_over_http() {
    let fake = FakeSdServer::serve().await;
    assert_eq!(ask_can_draw(fake.port).await, CanDraw::Yes);

    let closed = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    assert!(matches!(ask_can_draw(closed).await, CanDraw::Unknown(_)));
}
