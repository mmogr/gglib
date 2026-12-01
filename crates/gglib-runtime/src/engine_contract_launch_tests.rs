//! What the recorder's servers are given: none of the caller's variables an
//! engine takes an option from, and the recorder's own of the same names.

use std::ffi::{OsStr, OsString};
use std::process::Command;

use super::{Inputs, Launch, MEDIA_MARKER, STORIES};
use crate::engine_env::engine_cmd;
use crate::engine_env::engine_env_spawn_tests::{
    MARKER, assert_the_child_passes, this_is_the_child,
};

/// What a command says of a variable.
#[derive(Debug, PartialEq, Eq)]
enum Says {
    /// Nothing: the program inherits it.
    Nothing,
    /// The program is not given it.
    TakenOut,
    /// The program is given this value.
    Set(OsString),
}

/// What `command` says of the variable `name`.
fn says(command: &Command, name: &str) -> Says {
    let mut envs = command.get_envs();
    match envs.find(|(n, _)| *n == OsStr::new(name)) {
        None => Says::Nothing,
        Some((_, None)) => Says::TakenOut,
        Some((_, Some(value))) => Says::Set(value.to_owned()),
    }
}

#[test]
fn the_recorder_s_own_variables_reach_its_server_and_the_caller_s_do_not() {
    assert_the_child_passes(
        "engine_contract_tests::launch::engine_contract_launch_tests::the_child_reads_the_recorder_s_commands",
    );
}

/// Run by the parent above, which exports a `LLAMA_SERVER_SLOTS_DEBUG` and a
/// `LLAMA_MEDIA_MARKER` of its own.
#[test]
fn the_child_reads_the_recorder_s_commands() {
    if !this_is_the_child() {
        return;
    }
    let scratch = tempfile::tempdir().expect("temp dir");
    let inputs = Inputs {
        llama_server: "/e/llama-server".into(),
        sd_server: "/e/sd-server".into(),
        models: "/m".into(),
        scratch: scratch.path().to_path_buf(),
    };
    let marker = || Says::Set(MEDIA_MARKER.into());
    let config = scratch.path().join("xdg");

    for (slots_debug, expected) in [(true, Says::Set("1".into())), (false, Says::TakenOut)] {
        let launch = Launch {
            model: STORIES,
            tags: &[],
            template: None,
            projector: None,
            slots_debug,
        };
        let command = inputs.llama_command(&launch, 19_431);
        assert_eq!(says(&command, "LLAMA_SERVER_SLOTS_DEBUG"), expected);
        assert_eq!(says(&command, "LLAMA_MEDIA_MARKER"), marker());
        assert_eq!(
            says(&command, "XDG_CONFIG_HOME"),
            Says::Set(config.clone().into())
        );
        assert_eq!(says(&command, "LLAMA_ARG_TOOLS"), Says::TakenOut);
        assert_eq!(says(&command, "LLAMA_API_KEY"), Says::TakenOut);
    }

    let command = inputs.clean(engine_cmd(&inputs.sd_server));
    assert_eq!(says(&command, "LLAMA_MEDIA_MARKER"), marker());
    assert_eq!(says(&command, "LLAMA_SERVER_SLOTS_DEBUG"), Says::TakenOut);

    println!("{MARKER}");
}
