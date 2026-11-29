//! A run on the paired machine's model, asked to wrap up its thinking:
//! whether it can be is read from what this machine keeps of that machine's
//! answer about itself, and the press goes through the door the run's turns
//! go through, the paired machine's proxy, with the key it issued this
//! device, naming the model as that machine has it.

use gglib_app_services::{FarCredentials, FarProxy, GuiError};
use gglib_core::domain::{Machine, ModelRef};
use gglib_core::ports::{RunScope, RunsPort as _};
use gglib_proxy::models::{Feature, GglibInfo};
use serde_json::json;

use super::hub_turn_wrap_up_log_tests::{Captured, TAKEN};
use super::hub_turn_wrap_up_tests::{MARK, agent, until_logged};
use super::wraps_up_reaching;
use crate::handlers::agent::chat_sampling::ChatSampling;
use crate::handlers::agent::compose::{prepare_over, take_permit};
use crate::handlers::agent::endpoint_fixture::daemon;
use crate::handlers::agent::launch::Transcript;
use crate::handlers::agent::remote_upstream::remote;
use crate::handlers::agent::run_fixture::{launch, settled};
use crate::handlers::agent::thinking_llama::{reply_id, thinking_llama};
use crate::handlers::agent::turn_fixture::page;
use crate::handlers::remote::fake_far::{FINGERPRINT, KEY, far, far_untold};

const LOCAL: RunScope = RunScope::Local;

/// The paired machine's model 3.
fn far_ref() -> ModelRef {
    ModelRef {
        machine: Machine::Paired {
            fingerprint: FINGERPRINT.to_owned(),
        },
        id: 3,
    }
}

/// A paired machine's gglib that shares its runs and cannot end a reply's
/// thinking: its answer about itself lists no `wrap_up`.
fn without_wrap_up() -> GglibInfo {
    serde_json::from_value(json!({ "version": "0.41.0", "features": ["status", "runs"] }))
        .expect("an answer about itself")
}

/// A run on this machine's model can be wrapped up, and the paired machine
/// is not reached for it.
#[tokio::test]
async fn a_run_on_this_machines_model_can_be_wrapped_up() {
    let reach = async |_: &Machine| -> Result<FarProxy, GuiError> {
        panic!("a run on this machine's model reaches no paired machine")
    };

    assert!(wraps_up_reaching(reach, None).await);
}

/// A run on the paired machine's model can be wrapped up exactly when the
/// answer about itself this machine keeps for it lists `wrap_up`; with none
/// kept, or no machine reached, it cannot. Nothing is asked of it.
#[tokio::test]
async fn a_far_run_can_be_wrapped_up_as_the_kept_answer_says_and_nothing_is_asked() {
    let (told_all, all) = far(200, "{}").await;
    let (told_less, less) = far_untold(200, "{}").await;
    let less = less.knowing(without_wrap_up());
    let (untold, none) = far_untold(200, "{}").await;
    let named = far_ref();

    assert!(wraps_up_reaching(async |_: &Machine| Ok(all), Some(&named)).await);
    assert!(!wraps_up_reaching(async |_: &Machine| Ok(less), Some(&named)).await);
    assert!(!wraps_up_reaching(async |_: &Machine| Ok(none), Some(&named)).await);
    let not_connected = async |_: &Machine| {
        Err(GuiError::Conflict(
            "not connected to a remote machine".into(),
        ))
    };
    assert!(!wraps_up_reaching(not_connected, Some(&named)).await);

    for fake in [told_all, told_less, untold] {
        assert!(fake.seen.lock().unwrap().is_empty(), "nothing is asked");
    }
}

/// A far run's press reaches the paired machine's proxy, where its turn
/// went, with the key that machine issued this device, naming the reply's
/// completion id and the model by its id there; the run goes on to its
/// answer, and its log holds the mark. The press is written and counted in
/// this machine's ledger, under the name that machine has for the model, as
/// a far run's guard decisions are.
#[tokio::test]
async fn a_far_runs_press_goes_through_the_paired_machines_door_with_its_key() {
    let captured = Captured::default();
    let writer = captured.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .finish();
    // As in the log test: a second registered dispatcher makes callsites
    // other threads hit first consult this one too.
    let capture = tracing::Dispatch::new(subscriber);
    let _second = tracing::Dispatch::new(tracing::subscriber::NoSubscriber::default());
    let _default = tracing::dispatcher::set_default(&capture);
    tracing::callsite::rebuild_interest_cache();

    let far_proxy = thinking_llama().await;
    let credentials = FarCredentials {
        key: KEY.to_owned(),
        fingerprint: FINGERPRINT.to_owned(),
        name: None,
    };
    let at = format!("http://127.0.0.1:{}/v1", far_proxy.port);
    let far = FarProxy::new(&at, &credentials)
        .unwrap()
        .knowing(GglibInfo::this_build(Feature::ALL));
    let upstream = remote(&far, &far_ref(), &ChatSampling::default())
        .await
        .expect("looked up there");
    let counted_as = upstream.counted_as.clone();
    // This machine's endpoint runs, so its dashboard can be read; nothing
    // here is sent to the server behind it.
    let d = daemon(9, None).await;
    let state = &d.state;
    let prepared = prepare_over(state, page(json!({ "tool_filter": [] })), upstream, None).await;
    let transcript = Transcript {
        conversation_id: None,
        answer_saved: false,
        remember: None,
        remember_folder: None,
    };
    let created = launch(
        state,
        "f1",
        LOCAL,
        transcript,
        prepared,
        take_permit(state).expect("a free slot"),
    )
    .expect("started");
    assert!(created.info.can_wrap_up);
    far_proxy.holding().await;
    until_logged(state, "f1", agent("reasoning_delta")).await;

    state.runs.wrap_up(&LOCAL, "f1").unwrap();
    until_logged(state, "f1", agent(MARK)).await;
    until_logged(state, "f1", agent("text_delta")).await;
    far_proxy.finish();
    settled(state).await;
    let ledger = d.dashboard(None).await;
    d.stop().await;

    let bearer = Some(format!("Bearer {KEY}"));
    let presses = far_proxy.presses();
    assert_eq!(presses.len(), 1, "{presses:?}");
    assert_eq!(
        presses[0].body,
        json!({ "id": reply_id(1), "action": "reasoning_end", "model": "3" })
    );
    assert_eq!(presses[0].bearer, bearer, "the paired machine's key");
    let chats = far_proxy.chats();
    assert_eq!(chats.len(), 1, "{chats:?}");
    assert_eq!(
        chats[0].bearer, bearer,
        "the turn went through the same door"
    );
    assert_eq!(chats[0].body["model"], "3");
    assert_eq!(
        ledger["per_model_defects"][counted_as.as_str()]["thinking_wrapped_up"].as_u64(),
        Some(1),
        "{ledger}"
    );
    let log = captured.text();
    let taken: Vec<&str> = log.lines().filter(|line| line.contains(TAKEN)).collect();
    assert_eq!(taken.len(), 1, "one line for the press taken:\n{log}");
    assert!(taken[0].contains(&format!("id={}", reply_id(1))), "{log}");
    assert!(taken[0].contains(&format!("model={counted_as}")), "{log}");
}
