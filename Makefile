# Every target here is a command, not a file. The previous list named 15 of
# them, so `make test` and `make setup` were one stray directory away from
# being skipped as up-to-date.
.PHONY: help setup setup-stable install uninstall build build-dev build-gui build-all build-tauri icons \
        test check ios-check phone-llama engine-llama-test engine-llama-clippy \
        fmt lint doc doc-check readmes dev pre-commit release \
        lint-web typecheck-web deadcode-web test-web boundaries unused-deps enforce \
        adr-readings record-upstream record-upstream-inproc bindings bindings-check \
        engine-trial engine-trial-rehearse engine-trial-approve engine-trial-revert \
        ffi-binding ffi-binding-check ffi-xcframework ffi-xcframework-fast ffi-smoke \
        clean clean-gui clean-llama clean-all path-check \
        check-deps check-deps-bootstrap check-rust \
        llama-install llama-install-auto llama-update llama-status llama-rebuild \
        sd-install sd-status clean-sd \
        run-serve run-proxy run-gui run-web

# Platform specific configuration
UNAME_S := $(shell uname -s)
ifeq ($(UNAME_S),Linux)
    export LIBSQLITE3_SYS_USE_PKG_CONFIG := 1
    # Fix Node.js/npm segfault on WSL2 (io_uring not fully supported by WSL2 kernel)
    export UV_USE_IO_URING := 0
endif

# Define cargo command that sources Rust environment if needed (for non-interactive shells like VS Code tasks)
# This is a portable solution that works on Linux/macOS/Windows
CARGO_ENV := $(shell if [ -f "$$HOME/.cargo/env" ]; then echo ". $$HOME/.cargo/env &&"; fi)
# Name rustup's shim explicitly rather than relying on PATH order.
#
# Sourcing ~/.cargo/env is not sufficient on its own: that script only prepends
# ~/.cargo/bin when it is *absent* from PATH, so if it is present but ranked
# below a standalone toolchain (Homebrew's `rust` formula installs one at
# /opt/homebrew/bin), the script is a silent no-op and the standalone compiler
# wins. Those do not honour rust-toolchain.toml, so the build quietly runs on
# an unpinned rustc — and only in the shells that skip ~/.zshrc, which is
# exactly the non-interactive case this block exists to handle.
CARGO_BIN := $(shell if [ -x "$$HOME/.cargo/bin/cargo" ]; then echo "$$HOME/.cargo/bin/cargo"; else echo cargo; fi)
CARGO := $(CARGO_ENV) $(CARGO_BIN)

# Release optimization flags live in [profile.release] in Cargo.toml, not here.
# They used to be exported as CARGO_PROFILE_RELEASE_LTO/_CODEGEN_UNITS with the
# same values the manifest already had; because the env vars take precedence,
# any future edit to Cargo.toml would have been silently ignored under `make`.

##@ Dependencies

# Bootstrap dependency check - runs WITHOUT requiring Rust compilation.
# It checks the toolchains a build needs, and then, when a gglib binary
# exists, hands over to `gglib config check-deps` for the rest of the list.
check-deps-bootstrap: ## Check the build toolchains, then the rest if gglib is built
	@chmod +x scripts/check-deps.sh
	@./scripts/check-deps.sh

# Check if Rust/Cargo is installed
check-rust: ## Verify Rust and Cargo are installed
	@if ! command -v cargo >/dev/null 2>&1; then \
		echo ""; \
		echo "╔════════════════════════════════════════════════════════════════╗"; \
		echo "║  ✗ Rust is not installed                                       ║"; \
		echo "╚════════════════════════════════════════════════════════════════╝"; \
		echo ""; \
		echo "Rust and Cargo are required to build and run gglib."; \
		echo "Install Rust: curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh"; \
		exit 1; \
	fi

# The dependency check `setup` starts with. The list of what gglib needs is
# `gglib config check-deps`'s, in Rust, and the bash script holds only what
# has to be there before that command can be built.
check-deps: check-deps-bootstrap ## Check system dependencies

##@ Help

# Descriptions come from the `## ...` comment on each target, so this list can
# no longer drift from the targets themselves — which the hand-written version
# had, omitting check, fmt, lint, doc, dev, pre-commit, release and six others.
help: ## Show this help
	@echo "GGLib Makefile - Available targets:"
	@awk 'BEGIN {FS = ":.*##"} \
		/^##@/ { printf "\n\033[1m%s\033[0m\n", substr($$0, 5); next } \
		/^[a-zA-Z_-]+:.*?##/ { printf "  \033[36m%-22s\033[0m %s\n", $$1, $$2 }' $(MAKEFILE_LIST)

##@ Build and install

# Where `install` puts the binary, and so what `uninstall` removes (the same
# path is in `scripts/uninstall.sh`). It is a plain copy: no `cargo install`
# ever ran, so `cargo uninstall` has nothing to remove.
INSTALLED_BIN := $$HOME/.cargo/bin/gglib

# Uses pre-built binary from target/release/ (built by build-tauri or cargo build)
install: ## Build and install gglib to ~/.cargo/bin/
	@echo "Installing gglib..."
	@mkdir -p "$$HOME/.cargo/bin"
	@cp target/release/gglib "$(INSTALLED_BIN)"
ifeq ($(UNAME_S),Darwin)
	@codesign --force --sign - "$(INSTALLED_BIN)"
endif
	@echo "✓ Installed gglib to ~/.cargo/bin/gglib"
	@$(MAKE) --no-print-directory path-check

# Every gglib on PATH shares one data folder, so which one a shell runs
# decides the version, not the library. Says so when the copy just installed
# is not the one `gglib` runs, or another one sits behind it.
path-check:
	@first="$$(command -v gglib 2>/dev/null || true)"; \
	others="$$(which -a gglib 2>/dev/null | grep -vx "$(INSTALLED_BIN)" | sort -u || true)"; \
	if [ "$$first" != "$(INSTALLED_BIN)" ]; then \
		echo "⚠ \`gglib\` in this shell runs $${first:-nothing}, not $(INSTALLED_BIN)."; \
		echo "  Put ~/.cargo/bin earlier on PATH, or run $(INSTALLED_BIN) by its full path."; \
	elif [ -n "$$others" ]; then \
		echo "⚠ This build now shadows another gglib on PATH:"; \
		echo "$$others" | sed 's/^/    /'; \
		echo "  Both use the same library. \`gglib config paths\` lists every copy and which one runs."; \
	fi

# Asks before each of three things, in `scripts/uninstall.sh`: the program,
# gglib's data (the shared data folder, what an older build left in this
# checkout, the desktop app), and the downloaded models.
uninstall: ## Remove gglib; asks before deleting your data, and again for your models
	@./scripts/uninstall.sh

build: ## Build Rust CLI in release mode
	@echo "Building release binary..."
	$(CARGO) build --release

build-dev: ## Build Rust CLI in debug mode
	@echo "Building debug binary..."
	$(CARGO) build

# Build web UI frontend
build-gui: ## Build web UI frontend
	@echo "Building web UI frontend..."
	@if ! command -v npm >/dev/null 2>&1; then echo "Error: npm not found"; exit 1; fi
	@# `npm ci`, not `npm install`: a build installs what package-lock.json
	@# says and leaves the file alone. `npm install` rewrites it (npm 10
	@# drops its "libc" entries), and a modified lockfile stops a
	@# `git pull` that changes it. tests/setup_scripts.rs pins both lines.
	UV_USE_IO_URING=0 npm ci
	UV_USE_IO_URING=0 npm run build
	@echo "✓ Web UI built to web_ui/"

# Clippy's `--all-features` turns on gglib-app's `custom-protocol`, which embeds
# web_ui/ at compile time, so `lint` needs it. Built only when missing; a stale
# build is left alone.
web_ui/index.html:
	@$(MAKE) build-gui

# Build everything (Rust + Web UI)
build-all: build-gui build ## Build Rust CLI and web UI
	@echo "✓ Built Rust CLI and Web UI"

# Every app and tray icon is drawn by one script, which writes them all; its
# header says what each file is for. Run it after changing a shape.
icons: ## Redraw every app and tray icon from scripts/icons (macOS, Xcode 26)
	./scripts/icons/build.py

##@ Rust checks

# Run all tests
#
# A test binary runs one test per core, and many of them open a database, a
# runtime and ports of their own. On a 16-core Mac that runs past the 256 open
# files macOS gives a shell, and dozens of tests fail with "Too many open
# files". So the limit is raised for this run, and never lowered.
test: ## Run Rust tests
	@echo "Running all tests..."
	@n=$$(ulimit -n); \
	if [ "$$n" != unlimited ] && [ "$$n" -lt 10240 ]; then \
		ulimit -Sn 10240 2>/dev/null || ulimit -Sn "$$(ulimit -Hn)" 2>/dev/null; \
		n=$$(ulimit -n); \
		[ "$$n" -ge 1024 ] || echo "The open-file limit is $$n and can go no higher here; if tests fail with \"Too many open files\", raise the hard limit."; \
	fi; \
	$(CARGO) test

# Check code without building
check: ## Check Rust code without building
	@echo "Checking code..."
	$(CARGO) check

# Format code
fmt: ## Format Rust code
	@echo "Formatting code..."
	$(CARGO) fmt

# Run clippy
lint: web_ui/index.html ## Run clippy with warnings denied
	@echo "Running clippy linter..."
	@# `--all-targets --all-features`, matching ci.yml exactly. Without
	@# --all-targets clippy skips test code, so a lint error inside a
	@# `#[cfg(test)]` module passes `make pre-commit` and fails CI — which is
	@# precisely how a single-element loop reached main. A pre-commit target
	@# that claims to run everything CI requires has to actually run it.
	$(CARGO) clippy --all-targets --all-features -- -D warnings

# Generate and open documentation
doc: ## Generate and open documentation
	@echo "Generating documentation..."
	@# `--document-private-items` as in `doc-check` and CI, so a private
	@# intra-doc link resolves here exactly as it does there.
	$(CARGO) doc --document-private-items --open

# `export` rather than a command-prefix assignment, for the reason spelled out
# above the `bindings` target: `$(CARGO)` expands to `. $$HOME/.cargo/env &&
# …cargo`, so `RUSTDOCFLAGS=x $(CARGO) doc` prefixes the `.` builtin rather
# than cargo. That it works at all is an accident of POSIX — assignments before
# a *special* builtin persist into the shell — and it is not a rule worth
# resting a gate on. Written the way the rest of this file already writes it.
doc-check: export RUSTDOCFLAGS := -D warnings

doc-check: ## Build rustdoc with warnings denied, exactly as CI does
	@echo "Checking rustdoc..."
	@# The same invocation as ci.yml and release.yml. Every flag
	@# matters: `--document-private-items` is what makes these docs worth
	@# reading (most of this codebase is private), and it is also what the
	@# workspace's `private_intra_doc_links = "allow"` is predicated on.
	@# `--exclude gglib-app`: the one member whose build can need the Web UI
	@# (its `tauri::generate_context!()` embeds `frontendDist` when
	@# `custom-protocol` is on); see the note above `bindings`.
	@# Through the script, which renders each crate after the crates it
	@# links to; a bare `cargo doc` leaves cross-crate links unresolved on
	@# a cold target/doc.
	$(CARGO_ENV) ./scripts/doc_workspace.py -- --document-private-items --exclude gglib-app
	@# rustdoc passes a Markdown link that goes nowhere; this does not.
	@./scripts/check_doc_links.py "$${CARGO_TARGET_DIR:-target}/doc"

# The generated parts of the crate READMEs, from crates/layers.toml and the
# manifests: each crate's header block, and the crate graph and catalogue in
# crates/README.md (the graph also in gglib-core's). `enforce` fails while one
# is out of date.
readmes: ## Rewrite the generated blocks in the crate READMEs
	@./scripts/crate_list.py readmes --write
	@./scripts/crate_graph.py --write

# The crates a phone build compiles, and the only list of them: `ios-check`
# checks them for aarch64-apple-ios, and `boundaries` passes them to
# scripts/check_phone_closure.sh, which keeps their closure for that target
# clear of desktop-only packages. ci.yml's `ios-check` and `boundaries` jobs
# run those two targets.
PHONE_CRATES := gglib-core gglib-gguf gglib-db gglib-download gglib-hf \
                gglib-mcp gglib-agent gglib-broadcast gglib-bootstrap gglib-proxy \
                gglib-ffi gglib-engine-llama

# Needs the aarch64-apple-ios standard library, which rustup installs from
# rust-toolchain.toml, and Xcode's iOS SDK, for the C that ring, aws-lc-sys and
# the bundled SQLite compile in their build scripts, so it runs on macOS only
# and is not part of `pre-commit`.
ios-check: ## Check the phone crates compile for aarch64-apple-ios (macOS)
	@echo "Checking the phone crates for aarch64-apple-ios..."
	$(CARGO) check --locked --target aarch64-apple-ios $(addprefix -p ,$(PHONE_CRATES))

# llama.cpp's own llama.xcframework at the pin, for the iPhone, its simulator
# and the Mac, in target/apple/llama-<pin>/; a folder already built at the pin
# is kept, and the check reads that folder whatever GGLIB_LLAMA_XCFRAMEWORK
# names. A cold build compiles llama.cpp three times with CMake and Xcode,
# so it runs on macOS only and is not part of `pre-commit`. Export the
# GGLIB_LLAMA_XCFRAMEWORK line it prints for the phone engine's build.
phone-llama: ## Build llama.cpp's xcframework at the pin for the phone engine (macOS)
	@./scripts/apple/build-llama-xcframework.sh
	@./scripts/apple/check-llama-xcframework.sh "$(CURDIR)/target/apple/llama-$$(./scripts/llama_pin.sh)/llama.xcframework"

# The phone engine's decoder over llama.h (gglib-engine-llama's `llama`
# feature), built against GGLIB_LLAMA_XCFRAMEWORK, or else the framework
# `phone-llama` builds for the pin. `engine-llama-test` runs the crate's tests
# on the Mac's slice; the decoder's read the test models in
# GGLIB_ENGINE_MODELS_DIR and are skipped without them (failed under CI).
# `engine-llama-clippy` lints the decoder for the Mac, the iPhone and its
# simulator. ci.yml's `phone-llama` job runs both. macOS only, and not part
# of `pre-commit`.
LLAMA_XCFRAMEWORK_AT_PIN = fw="$${GGLIB_LLAMA_XCFRAMEWORK:-$(CURDIR)/target/apple/llama-$$(./scripts/llama_pin.sh)/llama.xcframework}"; \
	[ -d "$$fw" ] || { echo "✗ no llama.xcframework at $$fw: run 'make phone-llama' first"; exit 1; }; \
	export GGLIB_LLAMA_XCFRAMEWORK="$$fw"

engine-llama-test: ## Test the phone engine's decoder over llama.framework on the Mac's slice (macOS)
	@$(LLAMA_XCFRAMEWORK_AT_PIN); \
	 $(CARGO) test --locked -p gglib-engine-llama --features llama

engine-llama-clippy: ## Lint the phone engine's decoder for the Mac, the iPhone and its simulator (macOS)
	@$(LLAMA_XCFRAMEWORK_AT_PIN); \
	 $(CARGO) clippy --locked -p gglib-engine-llama --all-targets --features llama -- -D warnings && \
	 $(CARGO) clippy --locked --target aarch64-apple-ios -p gglib-engine-llama --features llama -- -D warnings && \
	 $(CARGO) clippy --locked --target aarch64-apple-ios-sim -p gglib-engine-llama --features llama -- -D warnings

##@ Frontend and architecture checks

lint-web: ## Run eslint over src/ (no warnings allowed)
	@echo "Linting web UI..."
	npm run lint -- --max-warnings 0

typecheck-web: ## Type-check src, tests and the build config
	@echo "Type-checking web UI..."
	npm run typecheck

deadcode-web: ## Find TypeScript files nothing imports, and undeclared imports
	@echo "Checking for dead files..."
	@# Neither tsc nor eslint can see this: a file nothing imports still
	@# compiles, and eslint judges one file at a time. Scoped to files and
	@# dependencies; the export-level classes are not gated yet.
	npm run deadcode

test-web: ## Run the frontend test suite
	@echo "Running frontend tests..."
	npm run test:run

# `boundaries`, `unused-deps` and `enforce` are what ci.yml runs: its
# `boundaries` job calls the first two and its `enforcement` job the third, so
# a check added to one of these recipes runs in CI and in `pre-commit` alike.
boundaries: ## Check crate boundaries and the phone crates' iOS closure
	@./scripts/check_boundaries.sh
	@./scripts/check_phone_closure.sh $(PHONE_CRATES)

# The Rust sibling of `deadcode-web`. cargo-shear is a tool of its own: CI
# installs a prebuilt binary, and `cargo binstall cargo-shear` or
# `brew install cargo-shear` does the same here. Building it with
# `cargo install` can need a newer rustc than rust-toolchain.toml pins.
unused-deps: ## Find dependencies no crate uses (needs cargo-shear)
	@echo "Checking for unused dependencies..."
	@$(CARGO) shear --version >/dev/null 2>&1 || { \
		echo "✗ cargo-shear is not installed: cargo binstall cargo-shear, or brew install cargo-shear"; \
		exit 1; \
	}
	@# `--deny-warnings`: an optional dependency nothing uses and an `ignored`
	@# entry that is no longer needed fail too.
	$(CARGO) shear --deny-warnings

# The architecture checks. This recipe is the only list of them: CONTRIBUTING
# and scripts/README point here and keep no list of their own.
enforce: ## Run the architecture enforcement checks
	@./scripts/check-tauri-commands.sh
	@./scripts/check-frontend-ipc.sh
	@./scripts/check_transport_branching.sh
	@./scripts/check_param_source_exhaustive.sh
	@# A setting that exists, is plumbed, is read, and is settable from nowhere
	@# compiles perfectly — the failure is an absence. tool_call_repair sat that
	@# way for months while the settings listing printed it.
	@./scripts/check_settings_surfaces.sh
	@# `let _ = sqlx::query(…)` tolerates a locked database and a missing table
	@# on the same terms as the duplicate column its comment named. #796 shipped
	@# exactly that: an ALTER failed with "no such table", said nothing, and left
	@# every fresh install without the column until a second boot.
	@./scripts/check_swallowed_db_errors.sh
	@# `.unwrap_or(DEFAULT_CONTEXT_SIZE)` reads as a harmless default and turns
	@# "the user chose nothing" into "the user chose 4096", which outranks the
	@# fitted rung. The same construct shipped in #925, #926 and #934, each time
	@# found months later by reading. The construct is the tell.
	@./scripts/check_context_floor.sh
	@./scripts/check_lint_inheritance.sh
	@# A test Windows never compiles leaves the code it covers untested there,
	@# so the count of them per crate rises only in a change that says why.
	@./scripts/check_unix_only_tests.py
	@# CI runs this too, but it cannot catch a break in ci.yml itself: GitHub
	@# starts no jobs at all in a workflow file it will not parse. Local is the
	@# only place that case gets caught before the push.
	@./scripts/check_workflow_yaml.sh
	@# issue-labels.yml, label-check.yml and release-pr-current.yml take their
	@# rules from .github/scripts. issue-labels.yml runs only from main, on an
	@# issue, and release-pr-current.yml's rule for a release PR runs only on
	@# one, so a break in a rule first shows on someone's issue or on a
	@# release. The tests beside the rules run here instead.
	@node --test --test-reporter=dot .github/scripts/*.test.cjs
	@# promote.py runs only when someone presses Promote, so a break in it would
	@# first show in a stable release. Its fixtures run here instead.
	@./scripts/promote.py --self-test
	@# release_lines.py decides, in the release workflows alone, what main and
	@# a maintenance line may each release; its fixtures run here for the same
	@# reason as promote.py's.
	@./scripts/release_lines.py --self-test
	@./scripts/doc_workspace.py --self-test
	@# split_test_output.py divides a test run by crate from the line cargo
	@# prints for each test binary, and that line is spelled differently on
	@# Windows and under --verbose. Its fixtures hold one run per spelling.
	@./scripts/split_test_output.py --self-test
	@# known_failures.py is the verdict of CI's macOS and Windows test job. Its
	@# fixtures plant each way a run and its list can disagree.
	@./scripts/known_failures.py --self-test
	@# test_summary.py writes a test job's card from the run known_failures.py
	@# reads, and a card is seen only on a run's page. Its fixtures pin the
	@# cards here.
	@./scripts/test_summary.py --self-test
	@# ci_verdict.py is the verdict of the one required check, so a mistake in
	@# it passes a run that should fail. Its fixtures plant a job that failed,
	@# was skipped, was cancelled or is missing, and hold each to its errors
	@# and its exit status.
	@./scripts/ci_verdict.py --self-test
	@# clippy_report.py runs CI's clippy and passes its status on, so a
	@# status it drops passes a finding. Its planted runs hold the status,
	@# each finding once, and what is annotated and listed.
	@./scripts/clippy_report.py --self-test
	@# check_pe_imports.py reads Windows programs, which only Windows CI and a
	@# release build make, so its planted images run here, on every OS.
	@./scripts/check_pe_imports.py --self-test
	@# release_smoke.py runs only in a release or a test run of release.yml,
	@# so its per-OS table and its checks are held here, on every change.
	@./scripts/release_smoke.py --self-test
	@# apt_packages.py installs every system package a workflow asks for, and
	@# its rules for a runner's mirror list are seen only on a day a mirror is
	@# slow. Its fixtures hold them here.
	@./scripts/apt_packages.py --self-test
	@# A step that runs `apt-get install` itself has no cache and nothing to
	@# turn to when the runner's mirror is slow, and it works on the day it is
	@# written. Every install goes through the apt-packages action.
	@./scripts/check_system_packages.sh
	@# `tauri build` refuses a Tauri crate and its npm twin on different
	@# minors, and only a release runs it, after the tag. #2355 split both
	@# pairs in the lockfiles and passed every PR job. The lockfiles hold both
	@# versions, so the pairs are read here.
	@./scripts/check_tauri_pairs.py --self-test
	@./scripts/check_tauri_pairs.py
	@# annotate_failure.py runs every gate of three CI jobs, so a status it
	@# drops passes a check that failed. Its planted checks hold each status,
	@# a signal's included, every byte passed through, and what an
	@# annotation carries.
	@./scripts/annotate_failure.py --self-test
	@# boundary_card.py draws a change to the crate graph on a run's page,
	@# where a wrong picture is seen by a reviewer and by no check. Its
	@# fixtures pin the cards and the annotations.
	@./scripts/boundary_card.py --self-test
	@# engine_trial.py runs only on the owner's machine, when a pin pull request
	@# is tried, so a whole run, its refusals and its approval are held here on
	@# a planted machine, on every change.
	@./scripts/engine_trial.py --self-test
	@# record_trial.sh runs only on a `/tried` comment, so what it records and
	@# what it refuses are held here, on planted checkouts.
	@./scripts/record_trial.sh --self-test
	@# What fails a bump that changed after it was approved, on planted commits.
	@./scripts/check_trial_head.py --self-test
	@# ts-rs reads Rust types, not serde's behaviour, so two annotations stand
	@# between the generated bindings and a new class of lie: i64 becomes a
	@# `bigint` no `JSON.parse` can produce, and `skip_serializing_if` becomes a
	@# required nullable rather than an optional. Neither fails to compile.
	@./scripts/check_ts_bindings.sh
	@# The TypeScript README tables are written by hand. Apart from this, the
	@# only check on them is that the README exists and has its markers.
	@./scripts/check_readme_tables.py
	@# A link into docs/adr/ breaks when an ADR or a heading is renamed, and
	@# rustdoc does not follow a URL.
	@./scripts/check_adrs.py --check
	@# crates/layers.toml is the one crate list coverage.yml, badges.yml and
	@# check_boundaries.sh read. This fails when it and the workspace disagree,
	@# a crate depends on a layer above its own, a README links a badge file
	@# the pipeline does not write, or a crate's header block is stale.
	@./scripts/crate_list.py --check
	@# The crate graph and catalogue are written from the manifests, so an
	@# edge or a crate added without `make readmes` fails here.
	@./scripts/crate_graph.py --check
	@# The diagrams inside the crate READMEs are drawn by hand; this fails when
	@# one names a type or a .rs file the code no longer has.
	@./scripts/check_diagram_names.py --check
	@# contracts/upstream/overlaps.json names each gglib feature an engine could
	@# come to do itself, and what of upstream to watch for it. This fails when a
	@# row names a path or an ADR the tree no longer has, or a file in a folder
	@# whose code rewrites a request for an engine, or its reply, is under no row
	@# and not in rewriting.json with why no engine could do it.
	@./scripts/check_overlaps.sh
	@# Which Rust files are built into gglib, for that check and check_sd_routes.py.
	@./scripts/shipped_rust.py --self-test
	@# What an engine pin pull request's body says upstream did near each row,
	@# on a planted upstream: no request leaves the machine.
	@./scripts/engine_pin_overlaps.sh self-test
	@# contracts/upstream/<engine>/routes.txt is recorded from the engines in CI,
	@# so what reads and refuses it is held here on planted servers.
	@./scripts/record_routes.sh --self-test
	@# Every route gglib asks sd-server is one the pinned sd-server holds.
	@./scripts/check_sd_routes.py
	@# What an engine pin pull request's body says of the readings that moved
	@# and the questions the engine refused, on planted trees.
	@./scripts/engine_pin_body.sh self-test
	@# The output blocks on the CLI pages are recordings. This fails when a
	@# page holds anything but what docs/cli/snippets holds, or a recording
	@# has no date. It records nothing: that takes a loaded model.
	@python3 docs/screenshots/snippets.py --check

# The ADR readings in contracts/upstream against their approvals. Not
# in `enforce`: CI runs it as a job of its own, `ADR criterion moved`, so one
# moved reading is one red row.
adr-readings: ## Check each ADR reading in contracts/upstream against its approval
	@./scripts/check_adr_readings.sh

# Record contracts/upstream again from the pinned engines, as CI does.
# GGLIB_ENGINES_DIR is a folder `gglib config llama install` and `config sd
# install` installed into (with GGLIB_DATA_DIR set to it), and
# GGLIB_ENGINE_MODELS_DIR holds the models in
# .github/actions/pinned-engines/models.txt, with the pin's chat templates in
# templates/ (that action fetches both).
record-upstream: export GGLIB_RECORD_CONTRACTS := 1
record-upstream: ## Record contracts/upstream again from the pinned engines
	@[ -n "$$GGLIB_ENGINES_DIR" ] && [ -n "$$GGLIB_ENGINE_MODELS_DIR" ] || { \
		echo "✗ set GGLIB_ENGINES_DIR and GGLIB_ENGINE_MODELS_DIR first"; \
		exit 1; \
	}
	$(CARGO) test -p gglib-runtime --lib engine_contract -- --ignored
	@if [ "$$(uname -s)" = Linux ]; then ./scripts/record_routes.sh "$$GGLIB_ENGINES_DIR"; \
	else echo "routes.txt is not recorded here: it is read from the engines' Linux builds"; fi

# Try the engine a pin pull request proposes, on this machine: scripts/
# engine_trial.py says how. `engine-trial` checks the engine the `gglib` on
# PATH uses, installs the candidate over it, makes the same checks and
# reports; one that fails a check is taken out again. `engine-trial-approve`
# says on the pull request that it works, which is what lets the bump merge,
# and `engine-trial-revert` puts back what was installed before.
# `engine-trial-rehearse` makes every check with the installed engine on both
# sides, and installs and posts nothing. Not this checkout's build: the trial
# is of the gglib the owner uses.
engine-trial: ## Try a pin pull request's engine on this machine, against yours (PR=<number> [MODELS="4 5"])
	@[ -n "$(PR)" ] || { echo "✗ name the pull request: make engine-trial PR=<number>"; exit 1; }
	@./scripts/engine_trial.py run $(PR) $(if $(MODELS),--models "$(MODELS)")

engine-trial-rehearse: ## Make every check of an engine trial with the engine you have (ENGINE=llama|sd [MODELS="4 5"])
	@[ -n "$(ENGINE)" ] || { echo "✗ name the engine: make engine-trial-rehearse ENGINE=llama, or ENGINE=sd"; exit 1; }
	@./scripts/engine_trial.py rehearse $(ENGINE) $(if $(MODELS),--models "$(MODELS)")

engine-trial-approve: ## Approve a pin pull request whose engine passed its trial here (PR=<number>)
	@[ -n "$(PR)" ] || { echo "✗ name the pull request: make engine-trial-approve PR=<number>"; exit 1; }
	@./scripts/engine_trial.py approve $(PR)

engine-trial-revert: ## Put back the engine that was installed before a trial (PR=<number>)
	@[ -n "$(PR)" ] || { echo "✗ name the pull request: make engine-trial-revert PR=<number>"; exit 1; }
	@./scripts/engine_trial.py revert $(PR)

# Record contracts/upstream/llama-inproc again: gglib-engine-llama's shim over
# its decoder on llama.h, in the test process, asked what the pinned
# llama-server is asked, on the models in GGLIB_ENGINE_MODELS_DIR. It builds
# gglib-runtime's tests with `inproc-contract` against GGLIB_LLAMA_XCFRAMEWORK,
# or else the framework `phone-llama` builds for the pin. macOS only, and not
# part of `pre-commit`; tests on every OS hold what it records to
# contracts/upstream/llama.
record-upstream-inproc: export GGLIB_RECORD_CONTRACTS := 1
record-upstream-inproc: export GGLIB_INPROC_ENGINE := 1
record-upstream-inproc: ## Record contracts/upstream/llama-inproc again from the in-process engine (macOS)
	@[ -n "$$GGLIB_ENGINE_MODELS_DIR" ] || { echo "✗ set GGLIB_ENGINE_MODELS_DIR first"; exit 1; }
	@$(LLAMA_XCFRAMEWORK_AT_PIN); \
	 $(CARGO) test --locked -p gglib-runtime --lib --features inproc-contract \
	   engine_contract_tests::the_in_process_engine -- --ignored

##@ Bindings

BINDINGS_DIR := src/types/generated
BINDINGS_LOG := target/bindings-export.log

# An unqualified `--features ts-bindings` under `--workspace` reaches every
# package that defines it — measured, not assumed — and keeps reaching any
# crate that declares it later, which a hand-maintained package list would
# not.
#
# `--exclude gglib-app`: that package defines no `ts-bindings` and derives no
# `TS`, so it has nothing to export, and leaving it out keeps the export clear
# of the one member whose build can need the Web UI (its
# `tauri::generate_context!()` embeds `frontendDist` when `custom-protocol` is
# on). A `TS` derive added there would not be exported while it is excluded.
#
# `export` rather than a command-prefix assignment, and this is not style.
# `$(CARGO)` expands to `. $$HOME/.cargo/env && …cargo`, so
# `VAR=x $(CARGO) test` prefixes the `.` builtin, not cargo — and that
# assignment survives in macOS `/bin/sh` but is DROPPED by both bash and dash.
# `/bin/sh` is dash on ubuntu, so in CI the variable never arrived, ts-rs fell
# back to its default `./bindings`, and the `git diff` below then inspected an
# untouched tree and passed on every input.
bindings bindings-check: export TS_RS_EXPORT_DIR := $(CURDIR)/$(BINDINGS_DIR).new

# Regenerate the TypeScript the frontend imports, from the Rust that defines it.
#
# Generated into a sibling and swapped in only once both guards below pass, so
# no failure path leaves the tree without its bindings. It used to `rm -rf` the
# real directory first, before anything that could fail — a compile error
# anywhere in the workspace, or a Ctrl-C, left 178 committed files deleted with
# no message saying so, and `check_ts_bindings.sh` reported a clean run over
# the hole.
#
# The swap keeps the property that motivated emptying it: a type that stops
# deriving `TS` still returns as a deletion, because the whole directory is
# replaced rather than written over.
bindings: ## Regenerate src/types/generated from the Rust wire types
	@mkdir -p target
	@rm -rf $(BINDINGS_DIR).new
	@$(CARGO) test --workspace --exclude gglib-app --features ts-bindings export_bindings_ \
		> $(BINDINGS_LOG) 2>&1 || { rm -rf $(BINDINGS_DIR).new; cat $(BINDINGS_LOG); exit 1; }
	@ran=$$(grep -cE 'export_bindings_[a-z0-9_]+ \.\.\. ok' $(BINDINGS_LOG) || true); \
	 if [ "$$ran" -lt 1 ]; then \
		rm -rf $(BINDINGS_DIR).new; \
		echo "✗ no export tests ran — the ts-bindings feature did not take."; \
		cat $(BINDINGS_LOG); \
		exit 1; \
	 fi; \
	 if [ ! -d "$(BINDINGS_DIR).new" ]; then \
		echo "✗ $$ran export tests ran but $(BINDINGS_DIR).new does not exist —"; \
		echo "  TS_RS_EXPORT_DIR did not reach cargo. Check the shell it runs under."; \
		exit 1; \
	 fi; \
	 rm -rf $(BINDINGS_DIR); \
	 mv $(BINDINGS_DIR).new $(BINDINGS_DIR); \
	 echo "✓ bindings regenerated ($$ran types)"

# Regenerates first, then compares against HEAD — so this asks "do the
# committed bindings match the Rust?", which is the question that matters. A
# hand-edit of a generated file is not caught here so much as undone: the
# regeneration overwrites it, and if it was committed, the overwrite is the
# diff. Against HEAD rather than the index, so a staged edit cannot hide.
bindings-check: bindings ## Fail if the committed bindings are stale
	@git diff HEAD --exit-code -- $(BINDINGS_DIR) || { \
		echo ""; \
		echo "✗ $(BINDINGS_DIR) is out of date with the Rust."; \
		echo "  Run 'make bindings' and commit the result."; \
		exit 1; \
	}
	@# An orphan: a type deleted from Rust leaves its binding behind, and a
	@# regenerate-and-diff cannot see it, because nothing rewrites a file that
	@# no longer has a source. `git status` does, now that the directory is
	@# emptied first.
	@untracked=$$(git status --porcelain -- $(BINDINGS_DIR)); \
	 if [ -n "$$untracked" ]; then \
		echo "$$untracked"; \
		echo ""; \
		echo "✗ $(BINDINGS_DIR) has files git does not know about."; \
		echo "  Usually a type that was renamed or deleted in Rust. Commit or remove them."; \
		exit 1; \
	 fi
	@# The other place ts-rs writes: `<crate>/bindings` is its default, taken
	@# whenever TS_RS_EXPORT_DIR does not reach cargo — which a scoped
	@# `cargo test export_bindings_` run does not carry. The gate above looks
	@# only at $(BINDINGS_DIR), so a second copy of every generated type was
	@# once committed beside the crates without anything noticing. .gitignore
	@# stops them being tracked; this stops them being written and left.
	@strays=$$(find crates -type d -name bindings -not -path '*/node_modules/*' 2>/dev/null); \
	 if [ -n "$$strays" ]; then \
		echo "$$strays"; \
		echo ""; \
		echo "✗ ts-rs wrote to its default directory instead of $(BINDINGS_DIR)."; \
		echo "  TS_RS_EXPORT_DIR did not reach cargo. Remove these and re-run"; \
		echo "  'make bindings', which exports through the staging directory."; \
		exit 1; \
	 fi
	@echo "✓ bindings match the Rust they are generated from"

##@ Swift framework

# gglib-ffi is the Swift-facing crate, shipped as GglibFFI.xcframework (a
# dynamic framework per slice) with the Swift uniffi generates for it. The
# scripts are in scripts/apple/; ci.yml's `ffi-apple` job runs
# `ffi-xcframework-fast`, `ffi-binding-check` and `ffi-smoke`, in that order,
# on macOS, and `pre-commit` runs none of them. The framework and the smoke
# test need Xcode and llama.cpp's llama.xcframework, which every slice links
# (`phone-llama`, or GGLIB_LLAMA_XCFRAMEWORK), and the smoke test serves
# tinygemma3-Q8_0.gguf from GGLIB_ENGINE_MODELS_DIR. `ffi-binding` and
# `ffi-binding-check` work on Linux too.
FFI_SWIFT_DIR := crates/gglib-ffi/swift

ffi-binding: ## Regenerate crates/gglib-ffi/swift (binding, header, modulemap)
	@./scripts/apple/generate-swift.sh $(FFI_SWIFT_DIR)

# Regenerates, then compares against HEAD, as `bindings-check` does for the
# TypeScript. The generated Swift carries uniffi's API checksums and calls
# fatalError() at its first call when they disagree with the framework's, so
# a stale copy is a crash in an app, not a build error.
ffi-binding-check: ffi-binding ## Fail if the committed Swift binding is stale
	@git diff HEAD --exit-code -- $(FFI_SWIFT_DIR) || { \
		echo ""; \
		echo "✗ $(FFI_SWIFT_DIR) is not what gglib-ffi generates."; \
		echo "  Run 'make ffi-binding' and commit the result."; \
		exit 1; \
	}
	@untracked=$$(git status --porcelain -- $(FFI_SWIFT_DIR)); \
	 if [ -n "$$untracked" ]; then \
		echo "$$untracked"; \
		echo ""; \
		echo "✗ $(FFI_SWIFT_DIR) has files git does not know about. Commit or remove them."; \
		exit 1; \
	 fi
	@echo "✓ the committed Swift binding is what gglib-ffi generates"

ffi-xcframework: ## Build target/apple/GglibFFI.xcframework, optimised (macOS, Xcode)
	@PROFILE=release ./scripts/apple/build-xcframework.sh

ffi-xcframework-fast: ## Build target/apple/GglibFFI.xcframework unoptimised (macOS, Xcode)
	@PROFILE=dev ./scripts/apple/build-xcframework.sh

ffi-smoke: ## Call every export that needs no network through the generated Swift, and stream a reply from its engine (macOS slice)
	@./scripts/apple/swift-smoke.sh

##@ Cleaning

# Clean build artifacts
clean: ## Remove Rust build artifacts
	@echo "Cleaning build artifacts..."
	$(CARGO) clean
	@echo "✓ Removed target/ directory"

# Clean web UI build
clean-gui: ## Remove web UI build and node_modules
	@echo "Cleaning web UI build artifacts..."
	@if [ -d web_ui ]; then \
		rm -rf web_ui && echo "✓ Removed web_ui/ directory"; \
	else \
		echo "⚠ web_ui/ directory not found"; \
	fi
	@if [ -d node_modules ]; then \
		rm -rf node_modules && echo "✓ Removed node_modules/ directory"; \
	else \
		echo "⚠ node_modules/ directory not found"; \
	fi

# The install lives in the shared data folder, not the checkout, so the CLI
# removes it: it knows where, and asks a running daemon first.
clean-llama: ## Remove the llama.cpp installation (shared by every gglib build)
	@$(GGLIB) config llama uninstall

# Nuclear option - remove everything
clean-all: ## Remove everything (git clean -xffd)
	@echo "⚠️  WARNING: This will remove ALL untracked files and build artifacts!"
	@printf "Are you sure? [y/N] "; \
	read REPLY; \
	if [ "$$REPLY" = "y" ] || [ "$$REPLY" = "Y" ]; then \
		git clean -xffd; \
		echo "✓ Repository cleaned"; \
	else \
		echo "Cancelled."; \
	fi

##@ llama.cpp

# The gglib a llama.cpp target runs: the release build, else the debug build,
# else one `cargo run` builds first. Expanded when a recipe runs, so it sees a
# binary built earlier in the same `make`.
GGLIB = $(or $(addprefix ./,$(firstword $(wildcard target/release/gglib target/debug/gglib))),$(CARGO) run -p gglib-cli --)

# llama.cpp management targets
llama-install: ## Install llama.cpp (manual)
	@echo "Installing llama.cpp (manual)..."
	@$(GGLIB) config llama install

llama-install-auto: ## Install the pinned llama.cpp, answering its question when nobody is there to
	@echo "Installing the pinned llama.cpp..."
	@scripts/install-engine.sh llama

llama-update: ## Update llama.cpp to the pinned release
	@echo "Updating llama.cpp..."
	@$(GGLIB) config llama install

llama-status: ## Show llama.cpp status
	@$(GGLIB) config llama status

llama-rebuild: clean-llama llama-install-auto ## Reinstall llama.cpp from scratch
	@echo "✓ llama.cpp reinstalled"

##@ Image runtime

# stable-diffusion.cpp's sd-server, which serves image models. `make setup`
# installs it after llama.cpp, and goes on without it when that fails: chat
# models need only llama.cpp.
sd-install: ## Install the pinned image runtime (stable-diffusion.cpp's sd-server)
	@echo "Installing the pinned image runtime..."
	@scripts/install-engine.sh sd

sd-status: ## Show the image runtime's status
	@$(GGLIB) config sd status

# Through the CLI for the reason clean-llama gives.
clean-sd: ## Remove the image runtime installation (shared by every gglib build)
	@$(GGLIB) config sd uninstall

##@ Running

# Quick run targets
run-serve: ## Run gglib serve (release mode)
	@echo "Running gglib serve (release mode)..."
	$(CARGO) run -p gglib-cli --release -- serve $(if $(ID),$(ID),1)

run-proxy: ## Run gglib proxy (release mode)
	@echo "Starting gglib proxy (release mode)..."
	$(CARGO) run -p gglib-cli --release -- proxy

# Run desktop GUI
run-gui: ## Run the desktop GUI
	@echo "Starting desktop GUI..."
	$(CARGO) run -p gglib-cli -- gui

# Run web server
#
# No PORT: `gglib web` ensures the daemon and prints its URL, and the daemon's
# port is a fixed loopback constant by design so every client can find the one
# daemon without configuration. This target passed `--port $(PORT)`, which the
# command has never accepted — `make run-web PORT=9999` failed with a clap
# error.
run-web: ## Run the web server
	@echo "Starting web server..."
	$(CARGO) run -p gglib-cli -- web

##@ Tauri

# Build Tauri desktop app (production)
# Uses "Manual Build + Bundle" strategy to avoid double compilation:
# 1. Build frontend (vite)
# 2. Build both CLI and Tauri app in a single cargo invocation (shared deps compile once)
# 3. Bundle the already-built binary into platform installers
build-tauri: ## Build Tauri desktop app
	@echo "Building Tauri desktop app..."
	@if ! command -v npm >/dev/null 2>&1; then echo "Error: npm not found"; exit 1; fi
	@rm -f target/release/bundle/dmg/*.dmg 2>/dev/null || true
	UV_USE_IO_URING=0 npm ci
	# Step A: Build frontend
	UV_USE_IO_URING=0 npm run build:tauri
	# Step B: Unified cargo build - both CLI and Tauri app share dependency compilation
	# custom-protocol is required for Tauri to serve bundled frontend assets via
	# its asset protocol.  Without it the WebView falls back to devUrl and shows
	# a blank white screen in production.
	$(CARGO) build --release -p gglib-cli -p gglib-app --features gglib-app/custom-protocol
	# Step C: Bundle the already-built binary into platform installers
	# On Linux: use --bundles deb,rpm to avoid AppImage issues on Arch.
	# linuxdeploy's embedded strip fails on Arch due to RELR relocations (linuxdeploy#272).
	# NO_STRIP=1 is a linuxdeploy-supported knob that avoids the failure by skipping stripping.
	# On macOS: use defaults to produce .app bundle.
	@if [ "$(UNAME_S)" = "Linux" ]; then \
		NO_STRIP=1 UV_USE_IO_URING=0 npm run tauri:bundle -- --bundles deb,rpm; \
	else \
		npm run tauri:bundle; \
	fi
	@echo "✓ Tauri app built to target/release/gglib-gui"

##@ Workflows

# Full setup from scratch
# Note: build-tauri builds the web UI, gglib-app and gglib-cli, so nothing
# else here builds; install just copies the binary
# Both engines are installed at their pinned releases without setup asking
# first: the download where this machine has one and a source build where it
# has none, which at a terminal still asks before it starts. llama-install-auto is REQUIRED to succeed, since chat needs it; the
# image runtime comes after it, and a failure there is said and skipped.
setup: check-deps build-tauri install ## Full setup (check deps + build + install)
	@echo "Models download to $$(./target/release/gglib config paths | sed -n 's/^models_dir = //p'); change that with: gglib config set models-dir <path>"
	@echo "✓ Core setup complete!"
	@$(MAKE) llama-install-auto
	@scripts/install-engine.sh sd || echo "○ The image runtime was not installed or updated; chat models work without it. Retry with: make sd-install"

# The newest stable release, built from source. `main` is the development
# version and reads as the next release candidate; the branch `stable` is
# where Promote leaves each stable version (CONTRIBUTING, "Run Promote").
#
# `setup-stable` builds that branch and comes back: it refuses over
# uncommitted changes to tracked files, fetches the branch by name (so a
# clone made with one branch has it too), switches to it, takes it forward
# only by a fast-forward, which every promotion is, and runs `setup` in a
# make of its own, so the Makefile read is the stable version's, not this
# one. Then it switches back to where the checkout was, however the build
# ended: finished, failed, interrupted or its terminal closed. The switch,
# the build and the way back are one shell for that, with the way back
# trapped on its exit. A kill that cannot be caught leaves the checkout on
# `stable`, as does a way back git refuses, and that one is said.
#
# The make that builds is named through STABLE_MAKE, never written out in the
# recipe: `make -n` runs any recipe line that names it, and this line
# switches branches.
STABLE_MAKE = $(MAKE)

setup-stable: ## Build the newest stable release, then return to this branch
	@if ! git diff --quiet || ! git diff --cached --quiet; then \
		echo "✗ This checkout has uncommitted changes. Commit or stash them, then run this again."; \
		exit 1; \
	fi
	@git fetch origin '+refs/heads/stable:refs/remotes/origin/stable'
	@# The branch is made before the switch, not by it. A clone made with one
	@# branch cannot track `origin/stable`, and `git switch --create --track`
	@# there changes the files to the stable version's and then fails, still
	@# on the old branch. `git branch` fails before it has done anything, and
	@# the branch is then made without tracking.
	@if ! git show-ref --verify --quiet refs/heads/stable; then \
		git branch --quiet --track stable origin/stable 2>/dev/null \
			|| git branch --quiet --no-track stable origin/stable; \
	fi
	@if from=$$(git symbolic-ref --quiet --short HEAD); then detach=; else from=$$(git rev-parse --short HEAD); detach=--detach; fi; \
	back() { \
		status=$$?; \
		trap - EXIT INT TERM HUP; \
		if git switch --quiet $$detach "$$from"; then \
			where="This checkout is back on $$from."; \
		else \
			where="This checkout is still on the stable branch; go back with: git switch $${detach:+--detach }$$from"; \
		fi; \
		if [ "$$status" -eq 0 ]; then \
			echo "✓ Built the stable release. $$where"; \
		else \
			echo "✗ The stable build did not finish. $$where"; \
		fi; \
		exit "$$status"; \
	}; \
	trap back EXIT; \
	trap 'exit 130' INT TERM HUP; \
	git switch --quiet stable && git merge --quiet --ff-only origin/stable && $(STABLE_MAKE) setup

# Development workflow
dev: fmt lint test ## Format, lint and test
	@echo "✓ Development checks passed"

# Pre-commit checks.
#
# These are exactly the jobs ci-success requires, in the same order: fmt,
# clippy, cargo test, the eslint/tsc gate, the unimported-file check, the
# frontend suite, the boundary script, the unused-dependency check, the
# architecture scripts, the binding staleness gate and rustdoc. It used to be
# `fmt lint check test` — all Cargo — which meant a clean local run could
# still fail CI on eslint, on a type error in a test file, or on any of the
# five shell checks.
#
# `bindings-check` earns its place for the same reason `doc-check` did: the
# `test` job runs it, so a stale binding fails CI, and `enforce`'s
# `check_ts_bindings.sh` cannot stand in — that reads annotations, and a
# missing annotation regenerates consistently and leaves this diff clean.
# Without it, adding a Rust wire field and forgetting `make bindings` passed
# a target whose help text reads "everything CI requires" and then cost a
# full Rust CI leg to discover.
pre-commit: fmt lint test lint-web typecheck-web deadcode-web test-web boundaries unused-deps enforce adr-readings bindings-check doc-check ## Run everything CI requires
	@echo "✓ All pre-commit checks passed"

# Release workflow
release: clean test lint build-all install ## Clean, test, lint, build and install
	@echo "✓ Release build and install complete"
