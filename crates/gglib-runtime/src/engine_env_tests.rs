//! Which names an engine is given, and that every variable the pinned
//! llama-server's help says it reads has an answer here.

use gglib_core::utils::process::cmd;

use super::{KEPT, REMOVED, is_removed, removed_line};

/// llama-server's `--help` at the pin, as the contract recorder keeps it.
const HELP: &str = include_str!("../../../contracts/upstream/llama/help.txt");

#[test]
fn an_option_a_key_a_role_or_a_route_is_removed() {
    for name in [
        "LLAMA_ARG_TOOLS",
        "LLAMA_ARG_NO_JINJA",
        "LLAMA_API_KEY",
        "LLAMA_SERVER_ROUTER_PORT",
        "LLAMA_SERVER_CHILD_ROLE",
        "LLAMA_SERVER_SLOTS_DEBUG",
        "LLAMA_SERVER_SLOTS_N_DIFF",
        "LLAMA_SERVER_DEBUG_PROXY_ALLOW_PRIVATE",
        "LLAMA_APP_CMD",
        "LLAMA_MEDIA_MARKER",
        "LLAMA_MOE_CACHE_TRACE",
        "LLAMA_MOE_RANDOM_ROUTING",
        "LLAMA_LOG_FILE",
        "MTMD_BACKEND_DEVICE",
        "MTMD_DEBUG_EMBEDDINGS",
        "AIP_MODE",
        "AIP_HTTP_PORT",
        "AIP_HEALTH_ROUTE",
        "AIP_PREDICT_ROUTE",
        // A kept name is kept whole, and no name that only begins with it.
        "LLAMA_CACHE_RAM",
    ] {
        assert!(is_removed(name, false), "{name}");
        assert!(is_removed(name, true), "{name}");
    }
}

#[test]
fn what_a_driver_a_backend_or_a_person_needs_is_given() {
    for name in [
        "PATH",
        "HOME",
        "SystemRoot",
        "HTTPS_PROXY",
        "no_proxy",
        "SSL_CERT_FILE",
        "GGML_METAL_NO_RESIDENCY",
        "GGML_VK_VISIBLE_DEVICES",
        "CUDA_VISIBLE_DEVICES",
        "ONEAPI_DEVICE_SELECTOR",
        "HIP_VISIBLE_DEVICES",
        "VK_ICD_FILENAMES",
        "MTL_DEBUG_LAYER",
        "LD_LIBRARY_PATH",
        "XDG_CONFIG_HOME",
        "HF_ENDPOINT",
        "SD_VK_DEVICE",
        "GGLIB_LLAMA_SERVER_PATH",
        "MY_LLAMA_ARG_TOOLS",
        "LLAMA",
    ] {
        assert!(!is_removed(name, false), "{name}");
        assert!(!is_removed(name, true), "{name}");
    }
    for name in [
        "HF_TOKEN",
        "LLAMA_CACHE",
        "LLAMA_GRAPH_REUSE_DISABLE",
        "LLAMA_KV_ROWS_DISABLE",
    ] {
        assert!(!is_removed(name, false), "{name}");
        assert!(!is_removed(name, true), "{name}");
    }
}

/// The names kept, said a second time: one dropped from the list, or added to
/// it, is a change to what an engine is given.
#[test]
fn the_kept_names_are_these_four() {
    assert_eq!(
        KEPT.iter().map(|(name, _)| *name).collect::<Vec<_>>(),
        [
            "HF_TOKEN",
            "LLAMA_CACHE",
            "LLAMA_GRAPH_REUSE_DISABLE",
            "LLAMA_KV_ROWS_DISABLE",
        ]
    );
}

/// Windows gives a program `llama_arg_tools` when it asks for
/// `LLAMA_ARG_TOOLS`; nothing else does.
#[test]
fn a_name_s_case_counts_only_where_the_system_counts_it() {
    for name in ["llama_arg_tools", "Llama_Api_Key", "aip_mode"] {
        assert!(is_removed(name, true), "{name}");
        assert!(!is_removed(name, false), "{name}");
    }
    assert!(!is_removed("llama_cache", true));
}

/// The names in `help`'s `(env: …)`, in order. A description wraps where the
/// column ends, so the help is read with its line breaks and its padding as
/// one space each, and a name is what stands between the mark and the `)`,
/// whatever was between them.
fn env_names(help: &str) -> Vec<String> {
    let one_line = help.split_whitespace().collect::<Vec<_>>().join(" ");
    one_line
        .split("(env:")
        .skip(1)
        .map(|rest| {
            let (name, _) = rest.split_once(')').expect("a `(env:` is closed");
            name.trim().to_owned()
        })
        .collect()
}

#[test]
fn a_wrapped_env_mark_is_read_as_one_on_a_line_is() {
    let help = "\
--tools TOOL1,TOOL2,...                 tools, and more words until the line
                                        ends (env: LLAMA_ARG_TOOLS)
--a                                     the mark ends its line (env:
                                        LLAMA_ARG_A)
--b                                     the line ends before the mark
                                        (env:   LLAMA_ARG_B
                                        )
";
    assert_eq!(
        env_names(help),
        ["LLAMA_ARG_TOOLS", "LLAMA_ARG_A", "LLAMA_ARG_B"]
    );
}

/// A bump that adds a variable to the help makes the choice here: a name no
/// beginning in [`REMOVED`] takes and [`KEPT`] does not list fails, so a new
/// one is not given to engines unseen.
#[test]
fn every_variable_the_pinned_help_names_is_removed_or_kept_by_name() {
    let names = env_names(HELP);
    for known in ["LLAMA_ARG_TOOLS", "LLAMA_API_KEY", "HF_TOKEN"] {
        assert!(
            names.iter().any(|n| n == known),
            "the help's marks are not read: no {known} in {names:?}"
        );
    }
    let marks = HELP.matches("(env").count();
    assert_eq!(names.len(), marks, "a mark in the help was not read");

    let plain = |name: &str| {
        name.chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
    };
    let unanswered: Vec<&String> = names
        .iter()
        .filter(|name| {
            !plain(name) || !(is_removed(name, false) || KEPT.iter().any(|(kept, _)| kept == name))
        })
        .collect();
    assert!(
        unanswered.is_empty(),
        "llama-server reads {unanswered:?}: take its beginning into REMOVED, or name it in KEPT \
         with why it changes nothing a launch does"
    );
}

/// A name kept for a reason no longer begins as anything removed does, or is
/// not in the help, and then says nothing.
#[test]
fn each_kept_name_is_one_the_rules_need() {
    let names = env_names(HELP);
    for (kept, why) in KEPT {
        assert!(!why.is_empty(), "{kept} has no reason");
        assert!(
            REMOVED.iter().any(|start| kept.starts_with(start))
                || names.iter().any(|name| name == kept),
            "{kept} need not be listed"
        );
    }
}

/// Nothing is said of a launch that lost nothing, whatever it was given.
#[test]
fn a_command_that_lost_nothing_has_no_line() {
    let mut command = cmd("/engines/llama-server");
    assert_eq!(removed_line(&command), None);
    command.env("LLAMA_MEDIA_MARKER", "set on purpose");
    assert_eq!(removed_line(&command), None);
    command.env_remove("LLAMA_ARG_TOOLS");
    let line = removed_line(&command).expect("a line");
    assert!(
        line.starts_with("llama-server was not given LLAMA_ARG_TOOLS: "),
        "{line}"
    );
}
