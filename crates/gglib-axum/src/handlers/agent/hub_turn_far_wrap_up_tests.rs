//! A run on the paired machine's model, asked to wrap up its thinking:
//! whether it can be is read from what this machine keeps of that machine's
//! answer about itself.

use gglib_app_services::{FarProxy, GuiError};
use gglib_core::domain::{Machine, ModelRef};
use gglib_proxy::models::GglibInfo;
use serde_json::json;

use super::wraps_up_reaching;
use crate::handlers::remote::fake_far::{FINGERPRINT, far, far_untold};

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
