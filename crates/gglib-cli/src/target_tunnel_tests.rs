//! Every route the tunnel carries is reached by a command, or exempted with
//! the reason none does.
//!
//! `gglib-proxy`'s `router_tests.rs` holds [`TUNNEL_REACHABLE`] to the routes
//! the proxy registers; this holds the same list to the commands that use
//! them. Nothing links a route to a command mechanically, so the table is
//! written by hand and pinned at both ends: a route the paired machine opens
//! cannot go unnoticed here, and a command that takes `--remote` has to name
//! a route it uses.

use std::collections::BTreeSet;

use gglib_proxy::tunnel_routes::TUNNEL_REACHABLE;

use super::reach;
use crate::remote_flag::{declared_on, parse_from};

/// What reaches a route: the command lines that do, or why none does.
enum Reached {
    By(&'static [&'static [&'static str]]),
    Exempt(&'static str),
}

use Reached::{By, Exempt};

/// Each route the tunnel carries, once. The command lines are the ones
/// `--remote` sends there, directly or through this machine's daemon.
const ROUTES: &[(&str, Reached)] = &[
    (
        "/health",
        Exempt("a probe for a supervisor; it reports no state a command shows"),
    ),
    ("/v1/models", By(&[&["gglib", "model", "list"]])),
    (
        "/v1/models/{name}",
        Exempt("OpenAI's read of one listed model, for clients; `model inspect` reads /detail"),
    ),
    (
        "/v1/gglib/models/{name}/load",
        By(&[&["gglib", "serve", "7"]]),
    ),
    (
        "/v1/gglib/models/{name}/detail",
        By(&[
            &["gglib", "model", "inspect", "7"],
            &["gglib", "chat", "7"],
            &["gglib", "q", "hi"],
        ]),
    ),
    (
        "/v1/chat/completions",
        By(&[&["gglib", "chat", "7"], &["gglib", "q", "hi"]]),
    ),
    (
        "/v1/chat/completions/control",
        Exempt(
            "this machine's daemon sends it for a run of its own whose model is on the paired \
             machine; no command sends it with --remote",
        ),
    ),
    (
        "/v1/gglib/titles",
        Exempt(
            "a device asks it for a chat it keeps itself, and this machine's daemon for a chat \
             of its own whose model is on the paired machine; no command sends it with --remote",
        ),
    ),
    ("/v1/embeddings", Exempt("no gglib command embeds")),
    ("/v1/images/generations", By(&[&["gglib", "draw", "a cat"]])),
    (
        "/v1/gglib/images/drawing",
        Exempt(
            "the page asks it for a far chat's Draw button; a run on a far model does not \
             draw (ADR 0018, decision 11)",
        ),
    ),
    (
        "/v1/gglib/proxy/status",
        Exempt("`proxy dashboard` reads the stream form; the one-shot read is for scripts"),
    ),
    (
        "/v1/gglib/proxy/status/stream",
        By(&[&["gglib", "proxy", "dashboard"]]),
    ),
    (
        "/v1/gglib/proxy/cache/clear",
        By(&[&["gglib", "proxy", "cache-clear"]]),
    ),
    (
        "/v1/gglib/proxy/shutdown",
        By(&[&["gglib", "daemon", "stop"]]),
    ),
    (
        "/v1/gglib/runs",
        Exempt("a paired device's own runs, which the page lists; `gglib run` is this machine's"),
    ),
    ("/v1/gglib/runs/{id}", Exempt("as /v1/gglib/runs")),
    ("/v1/gglib/runs/{id}/events", Exempt("as /v1/gglib/runs")),
    ("/v1/gglib/runs/{id}/cancel", Exempt("as /v1/gglib/runs")),
    ("/v1/gglib/runs/{id}/wrap-up", Exempt("as /v1/gglib/runs")),
    (
        "/v1/gglib/chats",
        Exempt("the page's far chats, through the daemon's /api/remote routes"),
    ),
    ("/v1/gglib/chats/{id}", Exempt("as /v1/gglib/chats")),
    ("/v1/gglib/chats/{id}/changes", Exempt("as /v1/gglib/chats")),
    (
        "/v1/gglib/chats/{id}/pictures",
        Exempt("as /v1/gglib/chats"),
    ),
    ("/v1/gglib/attachments", Exempt("as /v1/gglib/chats")),
    ("/v1/gglib/attachments/{id}", Exempt("as /v1/gglib/chats")),
    (
        "/mcp",
        Exempt("the MCP gateway, guarded for the tunnel on its own (ADR 0024)"),
    ),
];

#[test]
fn the_table_names_every_route_the_tunnel_carries_once() {
    for (route, reached) in ROUTES {
        if let Exempt(why) = reached {
            assert!(!why.trim().is_empty(), "{route} is exempt with no reason");
        }
    }
    let named: Vec<&str> = ROUTES.iter().map(|(route, _)| *route).collect();
    let unique: BTreeSet<&str> = named.iter().copied().collect();
    assert_eq!(named.len(), unique.len(), "a route is named twice");
    let carried: BTreeSet<&str> = TUNNEL_REACHABLE.iter().copied().collect();
    assert_eq!(
        unique, carried,
        "the tunnel carries a route this table does not name, or the other way round: \
         say which command reaches it, or why none does"
    );
}

#[test]
fn every_command_the_table_names_takes_remote() {
    for (route, reached) in ROUTES {
        let By(lines) = reached else { continue };
        for argv in *lines {
            let with: Vec<&str> = argv.iter().copied().chain(["--remote"]).collect();
            assert!(
                matches!(parse_from(&with), Ok((_, true))),
                "{route} names `{}`, which does not take --remote",
                argv.join(" ")
            );
        }
    }
}

#[test]
fn every_command_that_takes_remote_reaches_a_route() {
    let reaching: BTreeSet<String> = ROUTES
        .iter()
        .filter_map(|(_, reached)| match reached {
            By(lines) => Some(*lines),
            Exempt(_) => None,
        })
        .flatten()
        .map(|argv| {
            let (cli, _) = parse_from(*argv).expect("the table's lines parse");
            reach(&cli.command.expect("a subcommand")).0.to_owned()
        })
        .collect();
    for name in declared_on() {
        assert!(
            reaching.contains(&name),
            "`{name}` takes --remote, but the table names no route it uses"
        );
    }
}
