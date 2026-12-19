# CLI Exec

<!-- module-docs:start -->

CLI download utility layer.

This module provides utilities used by CLI commands that are intentionally
separated from the queue-based
[`DownloadManagerPort`](gglib_core::ports::DownloadManagerPort) path.

# What lives here

- [`update_model`] — the download of `model upgrade`, made once
  `ModelOps::check_update` has found files that differ. It hands the
  download's row to a [`RowCallback`] while its files are fetched

# What moved out

Interactive downloads (the `model download` command) now route through
[`DownloadManagerPort::queue_smart`](gglib_core::ports::DownloadManagerPort::queue_smart),
giving the CLI the same queue,
progress events, and model registration path as the GUI.

# Console output

Every `println!`-shaped line this layer produces (`model upgrade`'s status
lines) goes through `gglib_core::telemetry::console_println` instead
of a direct `println!`/`eprintln!`. With no hook installed it's a plain
`eprintln!`; the CLI installs a hook
(`CliConsole`, in `gglib-cli`) that routes it through the live
`MultiProgress::println` so it can't corrupt a bar's redraw bookkeeping. See
[`gglib_core::telemetry`](../../../gglib-core/src/telemetry.rs). A note about
one download goes to its row instead, through the plan's `NoticeCallback`
(see the [`exec/`](exec/) submodule below).

<!-- module-docs:end -->
