//! Each forward against a fake far proxy on a loopback port: the path it
//! reaches, the key it carries, the body it sends, and what comes back.

use std::time::Duration;

use axum::http::{StatusCode, header};
use http_body_util::BodyExt;

use super::super::fake_far::{KEY, carries_key, far, far_untold, json, only, read};
use super::{
    RemoteTurnBody, add_turn_via, cancel_run_via, drawing_via, list_chats_via, list_runs_via,
    open_chat_via, run_events_via, wrap_up_run_via,
};

#[tokio::test]
async fn a_listing_reaches_the_far_chats_with_the_key_and_comes_back_as_it_was() {
    let listed = r#"{"chats":[{"id":12,"title":"Why","updated_at":"2026-09-30 09:13:07"}]}"#;
    let (fake, far) = far(200, listed).await;

    let (status, body) = read(list_chats_via(&far).await.unwrap()).await;

    assert_eq!((status, body.as_str()), (StatusCode::OK, listed));
    let seen = only(&fake);
    assert_eq!(
        (seen.method.as_str(), seen.uri.as_str()),
        ("GET", "/v1/gglib/chats")
    );
    assert!(carries_key(&seen), "{seen:?}");
}

#[tokio::test]
async fn opening_a_chat_reaches_it_by_id() {
    let (fake, far) = far(200, r#"{"conversation":{},"messages":[]}"#).await;

    let (status, _) = read(open_chat_via(&far, 12).await.unwrap()).await;

    assert_eq!(status, StatusCode::OK);
    let seen = only(&fake);
    assert_eq!(
        (seen.method.as_str(), seen.uri.as_str()),
        ("GET", "/v1/gglib/chats/12")
    );
    assert!(carries_key(&seen), "{seen:?}");
}

#[tokio::test]
async fn a_turn_is_the_chat_and_the_message_only_and_its_201_comes_back() {
    let started = r#"{"id":"chat-1","kind":"agent","status":"queued"}"#;
    let (fake, far) = far(201, started).await;
    let body = RemoteTurnBody {
        content: "And how do I fix it?".to_owned(),
        images: Vec::new(),
        thinking: None,
        draw: false,
        image_model: None,
    };

    let (status, answer) = read(add_turn_via(&far, 12, "chat-1", body).await.unwrap()).await;

    assert_eq!((status, answer.as_str()), (StatusCode::CREATED, started));
    let seen = only(&fake);
    assert_eq!(
        (seen.method.as_str(), seen.uri.as_str()),
        ("PUT", "/v1/gglib/runs/chat-1?kind=agent")
    );
    assert!(carries_key(&seen), "{seen:?}");
    assert_eq!(
        json(&seen.body),
        serde_json::json!({ "conversation_id": 12, "content": "And how do I fix it?" })
    );
}

/// A turn sent with Draw pressed says so to the far machine; one sent
/// without carries no such key, which an older far machine would refuse.
#[tokio::test]
async fn a_turn_sent_with_draw_says_so_and_one_without_carries_no_key() {
    let (fake, hub) = far(201, "{}").await;
    let pressed: RemoteTurnBody =
        serde_json::from_str(r#"{"content":"a fox","draw":true}"#).unwrap();

    read(add_turn_via(&hub, 12, "chat-1", pressed).await.unwrap()).await;

    assert_eq!(
        json(&only(&fake).body),
        serde_json::json!({ "conversation_id": 12, "content": "a fox", "draw": true })
    );
    let unsaid: RemoteTurnBody = serde_json::from_str(r#"{"content":"hi"}"#).unwrap();
    assert!(!unsaid.draw);
}

/// The image model chosen for a far chat's picture goes to the far machine
/// as it came, for that machine to judge among its own: with `draw` and
/// without, an id this machine has never heard of included. A turn that
/// chose none carries no such key, which an older far machine would refuse.
#[tokio::test]
async fn a_far_turns_image_model_is_handed_on_untouched() {
    let (fake, hub) = far(201, "{}").await;
    let chosen: RemoteTurnBody =
        serde_json::from_str(r#"{"content":"a fox","draw":true,"image_model":4242}"#).unwrap();
    read(add_turn_via(&hub, 12, "chat-1", chosen).await.unwrap()).await;
    let alone: RemoteTurnBody =
        serde_json::from_str(r#"{"content":"a fox","image_model":4242}"#).unwrap();
    read(add_turn_via(&hub, 12, "chat-2", alone).await.unwrap()).await;
    let unsaid: RemoteTurnBody =
        serde_json::from_str(r#"{"content":"a fox","draw":true}"#).unwrap();
    read(add_turn_via(&hub, 12, "chat-3", unsaid).await.unwrap()).await;

    let sent: Vec<serde_json::Value> = fake
        .seen
        .lock()
        .unwrap()
        .iter()
        .map(|request| json(&request.body))
        .collect();
    assert_eq!(
        sent,
        [
            serde_json::json!(
                { "conversation_id": 12, "content": "a fox", "draw": true, "image_model": 4242 }
            ),
            serde_json::json!({ "conversation_id": 12, "content": "a fox", "image_model": 4242 }),
            serde_json::json!({ "conversation_id": 12, "content": "a fox", "draw": true }),
        ]
    );
}

/// A turn's images go on as their ids, in order, and a turn may be its
/// images alone. The page's body reads with or without the key, and still
/// refuses any other.
#[tokio::test]
async fn a_turn_with_images_sends_their_ids() {
    let (fake, far) = far(201, "{}").await;
    let ids = [b"one", b"two"].map(|bytes| gglib_core::domain::AttachmentId::of(bytes));
    let sent = serde_json::json!({ "content": "", "images": ids });
    let body: RemoteTurnBody = serde_json::from_value(sent).unwrap();

    read(add_turn_via(&far, 12, "chat-1", body).await.unwrap()).await;

    assert_eq!(
        json(&only(&fake).body),
        serde_json::json!({ "conversation_id": 12, "content": "", "images": ids })
    );
    let bare: RemoteTurnBody = serde_json::from_str(r#"{"content":"hi"}"#).unwrap();
    assert!(bare.images.is_empty());
    let more = r#"{"content":"hi","images":[],"messages":[]}"#;
    assert!(serde_json::from_str::<RemoteTurnBody>(more).is_err());
}

/// The page's turn on a far chat carries the chat's Thinking choice on, in
/// the word it was said. A word that is neither is not a turn's body.
#[tokio::test]
async fn a_far_turn_forwards_the_thinking_choice() {
    for word in ["off", "default"] {
        let (fake, far) = far(201, "{}").await;
        let sent = serde_json::json!({ "content": "hi", "thinking": word });
        let body: RemoteTurnBody = serde_json::from_value(sent).unwrap();

        read(add_turn_via(&far, 12, "chat-1", body).await.unwrap()).await;

        assert_eq!(
            json(&only(&fake).body),
            serde_json::json!({ "conversation_id": 12, "content": "hi", "thinking": word })
        );
    }
    let other = r#"{"content":"hi","thinking":"on"}"#;
    assert!(serde_json::from_str::<RemoteTurnBody>(other).is_err());
}

#[tokio::test]
async fn the_runs_a_cancel_and_a_wrap_up_reach_the_far_runs() {
    let (fake, far) = far(200, r#"{"runs":[]}"#).await;

    read(list_runs_via(&far).await.unwrap()).await;
    read(cancel_run_via(&far, "chat-1").await.unwrap()).await;
    read(wrap_up_run_via(&far, "chat-1").await.unwrap()).await;

    let seen = fake.seen.lock().unwrap().clone();
    let asked: Vec<_> = seen
        .iter()
        .map(|s| (s.method.as_str(), s.uri.as_str()))
        .collect();
    assert_eq!(
        asked,
        [
            ("GET", "/v1/gglib/runs"),
            ("POST", "/v1/gglib/runs/chat-1/cancel"),
            ("POST", "/v1/gglib/runs/chat-1/wrap-up")
        ]
    );
    let key = format!("Bearer {KEY}");
    assert!(
        seen.iter()
            .all(|s| s.bearer.as_deref() == Some(key.as_str()))
    );
}

/// The far machine's drawing availability comes back as it answered.
#[tokio::test]
async fn the_far_drawing_availability_comes_back_as_it_was() {
    let answer = r#"{"available":true,"model":"sdxl"}"#;
    let (fake, hub) = far(200, answer).await;

    let (status, body) = read(drawing_via(&hub, None).await.unwrap()).await;

    assert_eq!((status, body.as_str()), (StatusCode::OK, answer));
    let seen = only(&fake);
    assert_eq!(
        (seen.method.as_str(), seen.uri.as_str()),
        ("GET", "/v1/gglib/images/drawing")
    );
    assert!(carries_key(&seen), "{seen:?}");
}

/// A far gglib from before devices said their version is a `409` asking for
/// it to be updated, and one that does not serve a feature a `409` saying so,
/// each before the far route is asked: the page shows the sentence.
#[tokio::test]
async fn a_far_machine_that_does_not_serve_a_call_is_a_conflict_that_says_why() {
    let cases = [
        (
            r#"{"object":"list","data":[]}"#,
            format!(
                "the paired machine runs a gglib older than this machine's {} — update gglib on \
                 the paired machine",
                gglib_proxy::models::THIS_VERSION
            ),
        ),
        (
            r#"{"object":"list","data":[],"gglib":{"version":"9.9.9","features":["status"]}}"#,
            "the paired machine, on gglib 9.9.9, does not draw for this machine".to_owned(),
        ),
    ];
    for (list, sentence) in cases {
        let (fake, hub) = far_untold(200, list).await;

        let err = drawing_via(&hub, None).await.unwrap_err();

        let (status, body) = read(axum::response::IntoResponse::into_response(err)).await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert_eq!(json(&body)["error"], sentence.as_str(), "{body}");
        assert_eq!(only(&fake).uri, "/v1/models");
    }
}

/// A chosen image model goes to the far machine with the question, as the
/// `image_model` its own route reads.
#[tokio::test]
async fn the_far_drawing_question_carries_the_chosen_image_model() {
    let answer =
        r#"{"available":false,"code":"image_model_incomplete","reason":"why","models":[]}"#;
    let (fake, hub) = far(200, answer).await;

    let (status, body) = read(drawing_via(&hub, Some(12)).await.unwrap()).await;

    assert_eq!((status, body.as_str()), (StatusCode::OK, answer));
    let seen = only(&fake);
    assert_eq!(
        (seen.method.as_str(), seen.uri.as_str()),
        ("GET", "/v1/gglib/images/drawing?image_model=12")
    );
    assert!(carries_key(&seen), "{seen:?}");
}

/// Frame one arrives while the far run is still writing: the stream is
/// passed on as it comes, in order, never gathered first.
#[tokio::test]
async fn a_runs_events_stream_through_in_order_as_they_come() {
    let (fake, far) = far(200, "").await;

    // Bounded: a forward that gathered the stream first would wait here for
    // an end the far run only reaches after the first frame is read.
    let response = tokio::time::timeout(Duration::from_secs(5), run_events_via(&far, "chat-1", 3))
        .await
        .expect("the events were answered before the run ended")
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers().get(header::CONTENT_TYPE).unwrap(),
        "text/event-stream"
    );
    let seen = only(&fake);
    assert_eq!(seen.uri, "/v1/gglib/runs/chat-1/events?after=3");
    assert!(carries_key(&seen), "{seen:?}");

    let mut body = response.into_body();
    let first = tokio::time::timeout(Duration::from_secs(5), body.frame())
        .await
        .expect("the first frame came before the run went on")
        .unwrap()
        .unwrap()
        .into_data()
        .unwrap();
    assert_eq!(first, "id: 1\ndata: {\"n\":1}\n\n");

    fake.release.notify_one();
    let rest = body.collect().await.unwrap().to_bytes();
    assert_eq!(
        rest,
        "id: 2\ndata: {\"n\":2}\n\nevent: run\ndata: {\"status\":\"completed\"}\n\n"
    );
}

#[path = "chats_refusal_tests.rs"]
mod refusals;

/// A far machine whose gglib cannot wrap up a run's thinking, one that
/// shares its runs but lists no `wrap_up`, is refused in fixed words, and
/// the press is not sent: only the list was read.
#[tokio::test]
async fn a_far_machine_that_cannot_wrap_up_is_refused_in_fixed_words() {
    let list =
        r#"{"object":"list","data":[],"gglib":{"version":"0.41.0","features":["status","runs"]}}"#;
    let (fake, hub) = far_untold(200, list).await;

    let err = wrap_up_run_via(&hub, "chat-1").await.unwrap_err();

    let (status, body) = read(axum::response::IntoResponse::into_response(err)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(
        json(&body)["error"],
        "the paired machine, on gglib 0.41.0, cannot wrap up a run's thinking for this machine; \
         update gglib there",
        "{body}"
    );
    assert_eq!(only(&fake).uri, "/v1/models");
}
