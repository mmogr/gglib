# exec

<!-- module-docs:start -->

The update check behind `model upgrade`, and its off-queue download: it
resolves the variant's files and fetches them one after another with
`crate::executor`, as one download with one row. A plan carries a sink for notes only when there is a
`RowCallback` to show them on.

Nothing in this module draws. `model upgrade` downloads here, without the
download manager, and its files are fetched by `crate::solo`, which makes
the download's row with the queue's row builder and hands it to the
`RowCallback` that `update_model` was given. The CLI draws that row on its
download board. Only the CLI calls `update_model`: the daemon's upgrade
route queues the upgrade on the download manager instead, where the queue's
own row shows its progress.

<!-- module-docs:end -->
