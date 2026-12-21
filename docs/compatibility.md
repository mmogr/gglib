# What a version promises

From 1.0.0, gglib follows a simple rule. A release that breaks anything in the first list below is a new major version. There's no shim, alias or fallback kept for the old form. Minor and patch releases don't break them. Until 1.0.0, any release may still break them.

## Covered

- **The OpenAI routes:** `/v1/models`, `/v1/models/{name}`, `/v1/chat/completions`, `/v1/embeddings` and `/v1/images/generations`, as a client reads them.
- **gglib's own routes under `/v1/gglib/`**, which paired devices use, ggchat among them.
- **Error codes** gglib writes itself, as listed in [`error-codes.json`](error-codes.json), and the object the proxy refuses with, `{"error": {"message", "type", "code"}}`.
- **CLI command and flag names, and settings keys:** the ones listed in [`promised_surface.txt`](../crates/gglib-cli/tests/promised_surface.txt), except lines marked `(not covered)` or `(hidden)`. The [CLI reference](cli/) says what each command does.
- **Your library.** From 1.0.0, a newer gglib opens a library an older one wrote, and upgrades it in place. Until 1.0.0, a change to the library's schema makes a new library: gglib refuses a library an older gglib made, changes nothing in it, names the file and says how to start a new one: quit the desktop app, run `gglib daemon stop`, then move `gglib.db` aside, with `gglib.db-wal` and `gglib.db-shm` if they're beside it (`gglib config paths` shows where it is). gglib then makes a new library, without the old one's chats, settings, tool servers, paired devices, or benchmark, compare and tune history. The model files aren't touched: download each model again, and gglib checks the files already on disk and keeps the ones that match, fetching only the rest. An app on a phone sets the older library aside itself, as `gglib.db.old`, and makes a new one. An older gglib refuses a library a newer one made, rather than writing to it. When the older one is the `gglib` you typed and a copy on `PATH` opens the library, it runs your command with that copy and says so; on Windows, and for a build run from its own folder, it names the copy to run.

## Adding to an answer

A gglib answer only gains fields, and each new one is optional. A reader ignores any field it doesn't know, and any feature name in `/v1/models`' `gglib.features` it doesn't know. What a device sends to gglib's own routes is strict the other way: a hub refuses a turn on one of its chats, a change to a chat, or a branch whose body has a key it doesn't know. So a client sends a new key only to a hub whose `features` names the feature that brought it. Removing or changing a field is a new major version.

## Not covered

These can change in any release:

- the desktop app's and web page's look;
- `/api`, the management API the app and web page use;
- the CLI's human-readable output (its wording, tables and colours);
- benchmarks and diagnostics, including `model explain` and the proxy dashboard;
- the `GGLIB_DISABLE_*` switches;
- the Rust crates' APIs;
- the `llama_base_port` setting, which may go if llama-server's own router takes over residency;
- the loop guard: its `loop-guard` setting, its log (`gglib proxy trips`), and what it catches and does.

## Platforms

- **macOS (Apple silicon) and Linux:** built and tested.
- **Drawing images on Linux:** the image runtime's pre-built release needs glibc 2.43 or newer, which is Ubuntu 26.04 and later. On an older system, Ubuntu 24.04 and Debian 13 among them, gglib builds it from source instead of downloading it. Chat runs on the same systems as before.
- **Windows 11 (x64):** built and tested with no GPU, from the installer to a working chat. A GPU, drawing images and pairing a second device aren't tested there yet. [#1959](https://github.com/mmogr/gglib/issues/1959) lists what was found and fixed.
- **macOS builds aren't signed or notarized yet.** [Install](../README.md#pre-built-binaries-macos-linux-windows) says how to open them.
