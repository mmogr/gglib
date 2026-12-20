# repositories

<!-- module-docs:start -->

Repository implementations using `SQLite`.

These implementations encapsulate all SQL queries and database access.
The `SqlitePool` is confined to this module and never exposed through
the port trait signatures.

`SqliteModelRepository` reads and writes a model's `model_components` rows
beside its own row (`model_component_rows`): every read attaches them, the
listing in one query; a registration adds them without overwriting a role
already linked; an update replaces the set in the transaction that updates
the row, and drops the `model_files` row of any link it removes or points
elsewhere (the registrar's record of a companion, by its absolute path).
A registration writes the model's `model_files` rows in that same
transaction (`model_file_rows`); `ModelFilesRepository` reads them.

`SqliteChatHistoryRepository` changes a conversation's settings key by key
(`conversation_rows`), with `json_set` and `json_remove` on the stored text,
so a key this build does not know or cannot read stays as it is; text that
is not a JSON object is left alone and the change refused.

<!-- module-docs:end -->
