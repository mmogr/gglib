//! An sd-server that is ready but says it cannot draw with its model fails
//! the launch, naming the model, and is stopped; one that can draw, or
//! that cannot be asked, launches as `/v1/models` found it (#2297).
//!
//! The stand-in sd-server records the port it was given and sleeps; a fake
//! answers there in its place, its capabilities scripted.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gglib_core::domain::RuntimeKind;
use gglib_core::ports::{Admission, LaunchOverrides, LoadCause, ModelRuntimeError};
use tokio::sync::RwLock;

use super::ResidentSet;
use super::launch_sd_tests::{flux, set_and_core};
use crate::process::core::GuiProcessCore;
use crate::sd::fake_server::{CANNOT_DRAW, FakeSdServer};

/// Ids no other test in this binary uses: `spawn` writes a pidfile keyed by
/// model id into this binary's data root.
const CANNOT_ID: u32 = 999_211;
const DRAWS_ID: u32 = 999_212;
const UNASKED_ID: u32 = 999_213;
const SILENT_ID: u32 = 999_214;

/// What sd-server master-1141 printed when it read a main file cut to 1 MB.
const CUT_LINE: &str = "[E] tensor 'cap_embedder.1.weight' extends beyond its model file --- model_loader_files.cpp:183";

/// A stand-in sd-server in `dir` that records its arguments, one to a line,
/// prints `said` on stderr, and sleeps until it is killed.
fn stand_in(dir: &Path, said: &[&str]) -> (PathBuf, PathBuf) {
    let argv = dir.join("sd-server.argv");
    let prints = said.iter().fold(String::new(), |mut prints, line| {
        prints.push_str("eprint ");
        prints.push_str(line);
        prints.push('\n');
        prints
    });
    let script = format!("argv {}\n{prints}sleep 60\n", argv.display());
    (gglib_test_proc::install(dir, "sd-server", &script), argv)
}

/// Launch `flux` (model `id`) on a stand-in that prints `said`, with a fake
/// on its port whose capabilities answer `capabilities`: the admission,
/// and the set and core it was made in.
async fn launch(
    dir: &Path,
    id: u32,
    base_port: u16,
    said: &[&str],
    capabilities: (u16, &'static str),
) -> (
    Result<Admission, ModelRuntimeError>,
    ResidentSet,
    Arc<RwLock<GuiProcessCore>>,
) {
    let (sd, argv) = stand_in(dir, said);
    let (set, core) = set_and_core(
        flux(dir, id),
        base_port,
        Path::new("/nonexistent/llama"),
        &sd,
    );
    let set = Arc::new(set);
    let (task_set, task_core) = (Arc::clone(&set), Arc::clone(&core));
    let admitting = tokio::spawn(async move {
        task_set
            .admit(&task_core, "flux", None, None, LaunchOverrides::default())
            .await
    });

    let argv = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Ok(text) = std::fs::read_to_string(&argv) {
                return text;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the stand-in sd-server was started");
    let argv: Vec<&str> = argv.lines().collect();
    let at = argv
        .iter()
        .position(|a| *a == "--listen-port")
        .expect("a port");
    let port: u16 = argv[at + 1].parse().unwrap();
    let fake = FakeSdServer::serve_on_answering(port, capabilities).await;

    let admission = tokio::time::timeout(Duration::from_secs(20), admitting)
        .await
        .expect("the launch finished")
        .unwrap();
    drop(fake);
    let set = Arc::into_inner(set).expect("the launch let go of the set");
    (admission, set, core)
}

/// Wait until the core no longer runs `id`.
async fn stopped(core: &Arc<RwLock<GuiProcessCore>>, id: u32) -> bool {
    tokio::time::timeout(Duration::from_secs(15), async {
        while core.read().await.is_running(id) {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .is_ok()
}

/// The answer sd-server gave for a main file cut short: the launch fails
/// with the server's word, naming the model and carrying the error line it
/// printed, the server is stopped and the slot is free again.
#[tokio::test]
async fn an_sd_server_that_cannot_draw_with_its_model_fails_the_launch() {
    gglib_core::paths::isolate_data_root();
    let dir = tempfile::tempdir().unwrap();
    let said = [
        "[I] listening on: http://127.0.0.1:1 --- main.cpp:164",
        CUT_LINE,
    ];

    let (admission, set, core) =
        launch(dir.path(), CANNOT_ID, 19_910, &said, (200, CANNOT_DRAW)).await;

    let refused = admission.map(|_| ()).unwrap_err();
    let ModelRuntimeError::LoadFailed(failure) = &refused else {
        panic!("expected a failed load, got {refused:?}");
    };
    assert_eq!(failure.model, "flux");
    assert_eq!(failure.runtime, RuntimeKind::StableDiffusion);
    assert_eq!(
        failure.cause,
        LoadCause::CannotDraw {
            said: Some(
                "tensor 'cap_embedder.1.weight' extends beyond its model file --- \
                 model_loader_files.cpp:183"
                    .to_owned()
            ),
        }
    );
    assert!(refused.to_string().contains("flux"), "{refused}");
    assert!(
        stopped(&core, CANNOT_ID).await,
        "the server was left running"
    );
    assert!(set.queue().slot(1).is_none(), "the slot is free again");
}

/// A chat model's GGUF as the main file: sd-server printed no error, so
/// the line it did print, where it listens, is not given as the reason.
#[tokio::test]
async fn a_server_that_printed_no_error_is_given_no_line() {
    gglib_core::paths::isolate_data_root();
    let dir = tempfile::tempdir().unwrap();
    let said = ["[I] listening on: http://127.0.0.1:1 --- main.cpp:164"];

    let (admission, _set, core) =
        launch(dir.path(), SILENT_ID, 19_940, &said, (200, CANNOT_DRAW)).await;

    match admission.map(|_| ()).unwrap_err() {
        ModelRuntimeError::LoadFailed(failure) => {
            assert_eq!(failure.cause, LoadCause::CannotDraw { said: None });
        }
        other => panic!("expected a failed load, got {other:?}"),
    }
    assert!(stopped(&core, SILENT_ID).await);
}

/// A model it can draw with launches; so does one whose server could not
/// be asked, which is launched as `/v1/models` found it.
#[tokio::test]
async fn a_server_that_draws_or_cannot_be_asked_launches() {
    gglib_core::paths::isolate_data_root();
    for (case, id, base_port, capabilities) in [
        ("draws", DRAWS_ID, 19_920, None),
        (
            "no such route",
            UNASKED_ID,
            19_930,
            Some((404, r#"{"error":"not found"}"#)),
        ),
        ("an error", UNASKED_ID, 19_950, Some((500, "oops"))),
        ("unreadable", UNASKED_ID, 19_960, Some((200, "{}"))),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let capabilities = capabilities.unwrap_or((200, crate::sd::fake_server::DRAWS));

        let (admission, set, core) = launch(dir.path(), id, base_port, &[], capabilities).await;

        let admission = admission.unwrap_or_else(|e| panic!("{case}: {e}"));
        assert_eq!(
            admission.target.runtime,
            RuntimeKind::StableDiffusion,
            "{case}"
        );
        assert_eq!(set.queue().slot(1).map(|r| r.model_id), Some(id), "{case}");
        drop(admission);
        set.recycle(1, &core, crate::process::StopReason::Asked)
            .await;
        assert!(stopped(&core, id).await, "{case}");
    }
}
