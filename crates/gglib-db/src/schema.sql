-- The whole schema of a gglib library, as `setup_database` makes a new one:
-- in one transaction, with the stamp of `SCHEMA_GENERATION`.
--
-- A change here changes the generation: raise `SCHEMA_GENERATION` in
-- `setup_generation.rs`, then rewrite `schema_snapshot.sql` with
-- `GGLIB_UPDATE_SCHEMA_SNAPSHOT=1 cargo test -p gglib-db schema_snapshot`.
-- A library of another generation is never altered to fit.

-- ── Models ──────────────────────────────────────────────────────────────

-- `AUTOINCREMENT` makes an id permanent: a removed model's id is never given
-- to the next one, so an id remembered elsewhere (a conversation, a benchmark
-- run, another machine) names that model or none.
--
-- `defaults_origin` says who wrote `inference_defaults`
-- (`gglib_core::domain::DefaultsOrigin`). `template_caps` is llama-server's
-- capability report for the model's template, as JSON
-- (`gglib_core::domain::TemplateCaps`, ADR 0007): NULL until a launch reads
-- it. `image_family` is the image family a model's tensor names say it draws
-- as, by its wire name. `file_type` and `bits_per_weight` come from the
-- file's header; `variant_label` is what its uploader called it.
--
-- A model downloaded from the Hub has its repository in `hf_repo_id` and what
-- its variant was labelled there in `variant_label`. Its key is
-- `hf:<repo>#<variant>`, the variant being its first file's path in the
-- repository less `.gguf` and the shard's index, with the shard total kept
-- (`Q8_0/X-of-00002`): the files it is, whatever they are labelled. A model
-- added from disk has neither, and its key is `local:` and a hash of its path. A sharded model's
-- `file_path` is its first shard; the later shards follow from that name.
CREATE TABLE models (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    file_path TEXT NOT NULL,
    projector_path TEXT,
    param_count_b REAL,
    architecture TEXT,
    variant_label TEXT,
    file_type INTEGER,
    bits_per_weight REAL,
    context_length INTEGER,
    inference_defaults TEXT,
    defaults_origin TEXT,
    server_defaults TEXT,
    expert_count INTEGER,
    expert_used_count INTEGER,
    expert_shared_count INTEGER,
    metadata TEXT,
    added_at TEXT NOT NULL,
    hf_repo_id TEXT,
    tags TEXT DEFAULT '[]',
    model_key TEXT NOT NULL,
    capabilities INTEGER DEFAULT 0,
    template_caps TEXT,
    image_family TEXT,
    CHECK (hf_repo_id IS NULL OR (variant_label IS NOT NULL AND variant_label <> ''))
);

CREATE INDEX idx_models_file_path ON models(file_path);

-- A model's key is its identity.
CREATE UNIQUE INDEX idx_models_model_key ON models(model_key);

CREATE INDEX idx_models_name ON models(name);

-- The files a downloaded model is made of, each as the Hub listed it when
-- it was downloaded: its role (weights, projector, or a component's role),
-- its size and its SHA-256. A model's own file is named by its path in the
-- repository, an image model's companion by its full path.
CREATE TABLE model_files (
    model_id   INTEGER NOT NULL REFERENCES models(id) ON DELETE CASCADE,
    file_index INTEGER NOT NULL,
    file_path  TEXT NOT NULL,
    role       TEXT NOT NULL,
    size       INTEGER NOT NULL,
    sha256     TEXT NOT NULL CHECK (length(sha256) = 64),
    PRIMARY KEY (model_id, file_path)
);

-- The files an image model draws with beside its weights, one row per role.
-- The index on `path` answers which models link a file.
CREATE TABLE model_components (
    model_id INTEGER NOT NULL REFERENCES models(id) ON DELETE CASCADE,
    role TEXT NOT NULL,
    path TEXT NOT NULL,
    PRIMARY KEY (model_id, role)
);

CREATE INDEX idx_model_components_path ON model_components(path);

-- ── Settings ────────────────────────────────────────────────────────────

-- One row per setting, under its `serde` field name, its value as JSON. No
-- row means the setting's default (`SqliteSettingsRepository`).
CREATE TABLE settings_kv (
    key TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

-- ── Chats ───────────────────────────────────────────────────────────────

-- A branched chat (ADR 0017): `lineage_id` is the first chat of its family,
-- NULL for that chat itself; `branch_of` the chat it was made from. Neither
-- has a foreign key: each names a row that may since have been deleted, and
-- a family outlives its first chat. `settings` holds the chat's own
-- parameters as JSON.
CREATE TABLE chat_conversations (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    title TEXT NOT NULL,
    model_id INTEGER,
    system_prompt TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    settings TEXT,
    lineage_id INTEGER,
    branch_of INTEGER,
    FOREIGN KEY (model_id) REFERENCES models(id) ON DELETE SET NULL
);

-- A chat's family is read whenever it is opened.
CREATE INDEX idx_conversations_lineage ON chat_conversations(lineage_id);

-- `origin_id` is the message a branch's copy copies, as first written; NULL
-- for a message written in its own chat.
CREATE TABLE chat_messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    conversation_id INTEGER NOT NULL,
    role TEXT NOT NULL CHECK(role IN ('system', 'user', 'assistant', 'tool')),
    content TEXT NOT NULL,
    metadata TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    origin_id INTEGER,
    FOREIGN KEY (conversation_id) REFERENCES chat_conversations(id) ON DELETE CASCADE
);

CREATE INDEX idx_messages_conversation ON chat_messages(conversation_id);

-- An image's bytes under the hash of them. `created_at` is when it was last
-- stored, in UTC, as `datetime('now')` writes it: the daemon's start deletes
-- an image no message carries a day after that (`daemon_startup.rs`).
CREATE TABLE attachments (
    id TEXT PRIMARY KEY NOT NULL,
    mime TEXT NOT NULL,
    width INTEGER NOT NULL,
    height INTEGER NOT NULL,
    data BLOB NOT NULL,
    created_at TEXT NOT NULL
);

-- The images each message carries, in order. A link goes with its message,
-- and with its conversation, by cascade.
CREATE TABLE message_attachments (
    message_id INTEGER NOT NULL REFERENCES chat_messages(id) ON DELETE CASCADE,
    attachment_id TEXT NOT NULL REFERENCES attachments(id),
    position INTEGER NOT NULL,
    PRIMARY KEY (message_id, position)
);

-- The daemon's sweep asks, of every image, whether a link names it.
CREATE INDEX idx_message_attachments_attachment ON message_attachments(attachment_id);

-- ── Tool servers ────────────────────────────────────────────────────────

-- An MCP server is a process gglib starts. `allow_remote` says whether
-- paired devices may use it, closed unless set.
CREATE TABLE mcp_servers (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 1,
    allow_remote INTEGER NOT NULL DEFAULT 0,
    lifecycle TEXT NOT NULL DEFAULT 'lazy' CHECK (lifecycle IN ('eager', 'lazy')),
    command TEXT,
    resolved_path_cache TEXT,
    args TEXT NOT NULL DEFAULT '[]',
    cwd TEXT,
    path_extra TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    last_connected_at TEXT,
    is_valid INTEGER NOT NULL DEFAULT 0,
    last_error TEXT
);

-- The environment variables a server is started with, where its API keys go.
CREATE TABLE mcp_server_env (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    server_id INTEGER NOT NULL,
    key TEXT NOT NULL,
    value TEXT NOT NULL,
    FOREIGN KEY (server_id) REFERENCES mcp_servers(id) ON DELETE CASCADE,
    UNIQUE(server_id, key)
);

CREATE INDEX idx_mcp_env_server ON mcp_server_env(server_id);

-- ── Benchmarks ──────────────────────────────────────────────────────────

-- A run groups results, which reference it with SET NULL, so deleting a run
-- keeps the per-model data. `applied_json` is the apply record
-- (`tune::apply::ApplyRecord`) written when a tune run's winner is stored as
-- a model's measured defaults; NULL on every run that was never applied.
CREATE TABLE benchmark_runs (
    id           INTEGER PRIMARY KEY,
    run_type     TEXT    NOT NULL,
    status       TEXT    NOT NULL,
    model_ids    TEXT    NOT NULL,
    prompt_text  TEXT,
    system_prompt TEXT,
    config_json  TEXT,
    applied_json TEXT,
    error        TEXT,
    created_at   TEXT    NOT NULL,
    completed_at TEXT
);

-- A compare's result per model: a real reply and its timings, which
-- llama-server may leave out.
CREATE TABLE model_compare_results (
    id               INTEGER PRIMARY KEY,
    model_id         INTEGER NOT NULL REFERENCES models(id) ON DELETE CASCADE,
    run_id           INTEGER REFERENCES benchmark_runs(id) ON DELETE SET NULL,
    prompt_text      TEXT    NOT NULL,
    system_prompt    TEXT,
    response_text    TEXT    NOT NULL,
    was_truncated    INTEGER NOT NULL DEFAULT 0,
    prompt_tokens    INTEGER,
    completion_tokens INTEGER,
    prompt_ms        REAL,
    generation_ms    REAL,
    prompt_tps       REAL,
    generation_tps   REAL,
    created_at       TEXT    NOT NULL
);

-- llama-bench's throughput per model.
CREATE TABLE model_perf_results (
    id           INTEGER PRIMARY KEY,
    model_id     INTEGER NOT NULL REFERENCES models(id) ON DELETE CASCADE,
    run_id       INTEGER REFERENCES benchmark_runs(id) ON DELETE SET NULL,
    pp_tps       REAL    NOT NULL,
    tg_tps       REAL    NOT NULL,
    pp_tokens    INTEGER NOT NULL,
    tg_tokens    INTEGER NOT NULL,
    backend      TEXT,
    ngl          INTEGER,
    context_size INTEGER,
    repetitions  INTEGER NOT NULL,
    created_at   TEXT    NOT NULL
);

-- One row per model, written with every result saved, joined into the model
-- list for its speed badges.
CREATE TABLE model_benchmark_summaries (
    model_id             INTEGER PRIMARY KEY REFERENCES models(id) ON DELETE CASCADE,
    best_tg_tps          REAL,
    best_pp_tps          REAL,
    latest_tg_tps        REAL,
    latest_pp_tps        REAL,
    latest_backend       TEXT,
    perf_run_count       INTEGER NOT NULL DEFAULT 0,
    compare_run_count    INTEGER NOT NULL DEFAULT 0,
    last_benchmarked_at  TEXT    NOT NULL,
    updated_at           TEXT    NOT NULL
);

-- A tune candidate's result per model. The JSON columns hold the
-- `InferenceConfig`, `CandidateSource` and `Vec<TuneTaskResult>` whole.
CREATE TABLE benchmark_tune_results (
    id                INTEGER PRIMARY KEY,
    model_id          INTEGER NOT NULL REFERENCES models(id) ON DELETE CASCADE,
    run_id            INTEGER REFERENCES benchmark_runs(id) ON DELETE SET NULL,
    config_json       TEXT    NOT NULL,
    source_json       TEXT    NOT NULL,
    composite_score   REAL    NOT NULL,
    pruned            INTEGER NOT NULL DEFAULT 0,
    tg_tps            REAL,
    task_results_json TEXT    NOT NULL,
    created_at        TEXT    NOT NULL
);

-- One raw-against-gglib run per row, its `AgenticEvalReport` whole as JSON;
-- the scalar columns are the ones filtered and sorted on.
CREATE TABLE benchmark_agentic_results (
    id                INTEGER PRIMARY KEY,
    model_id          INTEGER NOT NULL REFERENCES models(id) ON DELETE CASCADE,
    run_id            INTEGER REFERENCES benchmark_runs(id) ON DELETE SET NULL,
    raw_composite     REAL    NOT NULL,
    gglib_composite   REAL    NOT NULL,
    report_json       TEXT    NOT NULL,
    created_at        TEXT    NOT NULL
);

CREATE INDEX idx_compare_results_model ON model_compare_results(model_id, created_at DESC);

CREATE INDEX idx_perf_results_model ON model_perf_results(model_id, created_at DESC);

CREATE INDEX idx_tune_results_model ON benchmark_tune_results(model_id, created_at DESC);

CREATE INDEX idx_agentic_results_model ON benchmark_agentic_results(model_id, created_at DESC);

-- ── The loop guard's log ────────────────────────────────────────────────

-- A row per decision the guard took (`LoopGuardTripWriter` writes it,
-- `SqliteLoopGuardTripLog` reads it). The prune reads by `recorded_at`.
CREATE TABLE loop_guard_trips (
    id             INTEGER PRIMARY KEY,
    recorded_at    INTEGER NOT NULL,
    model_name     TEXT    NOT NULL,
    gglib_version  TEXT    NOT NULL,
    detector       TEXT    NOT NULL,
    signature_hash TEXT,
    session_hash   TEXT,
    repeat_count   INTEGER,
    threshold      INTEGER
);

CREATE INDEX idx_loop_guard_trips_recorded_at ON loop_guard_trips(recorded_at);

-- A row per UTC day, model and gglib build, counting the requests the
-- guard scanned. `gglib_version` holds the build as `gglib --version` prints
-- it, version and commit.
CREATE TABLE loop_guard_scans (
    day           INTEGER NOT NULL,
    model_name    TEXT    NOT NULL,
    gglib_version TEXT    NOT NULL,
    scanned       INTEGER NOT NULL,
    PRIMARY KEY (day, model_name, gglib_version)
);

-- ── The generation ──────────────────────────────────────────────────────

-- One row: the generation of this schema, written beside it in the same
-- transaction (`setup_generation.rs`).
CREATE TABLE schema_generation (generation INTEGER NOT NULL);
