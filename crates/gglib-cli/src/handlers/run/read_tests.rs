//! What `gglib run wrap-up` says of the run it was answered with: what
//! cancel says of a run that has ended, its own action for one that goes
//! on, and a refusal in fixed words for one that cannot be wrapped up.

use gglib_core::domain::runs::{RunFrames, RunInfo, RunKind, RunStatus};

use super::wrap_up_said;

fn run(status: RunStatus, can_wrap_up: bool) -> RunInfo {
    RunInfo {
        id: "r1".to_owned(),
        kind: RunKind::Agent,
        status,
        model: None,
        device: None,
        created_at_ms: 1,
        finished_at_ms: None,
        conversation_id: None,
        last_seq: 0,
        error: None,
        frames: RunFrames::Agent,
        can_wrap_up,
    }
}

#[test]
fn a_run_that_goes_on_is_said_to_be_asked() {
    assert_eq!(
        wrap_up_said("r1", &run(RunStatus::InProgress, true)).unwrap(),
        "  Asked r1 to wrap up its thinking; it is ended if the model is thinking now."
    );
}

#[test]
fn an_ended_run_is_said_to_have_ended_as_cancel_says() {
    assert_eq!(
        wrap_up_said("r1", &run(RunStatus::Completed, true)).unwrap(),
        "  r1 had already ended: completed."
    );
}

#[test]
fn a_run_that_cannot_be_wrapped_up_is_refused_in_fixed_words() {
    let refused = wrap_up_said("r1", &run(RunStatus::InProgress, false)).unwrap_err();
    assert_eq!(
        refused.to_string(),
        "run r1's thinking cannot be wrapped up: its model is not served where a press can reach it"
    );
}
