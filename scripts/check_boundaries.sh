#!/bin/bash
# check_boundaries.sh - Validate workspace crate dependency boundaries
#
# The rules are CONTRIBUTING.md's "Crate Boundaries" section, which also says
# which of them this script checks. It reads each checked crate's direct
# dependencies and fails on:
# - an external crate on that crate's forbidden list (ADAPTER_DEPS and the
#   *_FORBIDDEN arrays in main);
# - a surface crate (the adapter layer in crates/layers.toml) that depends
#   on another, except gglib-cli and gglib-app on gglib-axum;
# - any other crate that depends on a surface crate;
# - gglib-broadcast, a leaf, depending on any gglib-* crate
#   (check_no_gglib_dependency).
#
# It also fails when a Rust file under crates/, outside BOOTSTRAP_ALLOWED_DIRS,
# names one of the shared composition entry points (BOOTSTRAP_GUARDS), and
# when check_readmes.sh --strict fails, whose results it merges into its own.
#
# Usage: ./scripts/check_boundaries.sh [--verbose]
# Output: boundary-status.json with pass/fail per crate
#
# Exit codes:
#   0 - All boundaries pass
#   1 - One or more boundaries violated

set -euo pipefail

VERBOSE=${1:-""}
OUTPUT_FILE="boundary-status.json"
FAILED=0

# Colors for terminal output
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[0;33m'
NC='\033[0m' # No Color

# JSON results array
declare -a RESULTS=()

log() {
    echo -e "$1"
}

log_verbose() {
    if [[ "$VERBOSE" == "--verbose" ]]; then
        echo -e "$1"
    fi
}

# A crate's direct dependencies, one name per line: normal, build and dev
# edges, with every feature of the crate on and every target platform's
# dependency tables read, so an optional or platform-specific edge is seen
# on any host.
direct_deps() {
    cargo tree -p "$1" --depth 1 --prefix none --all-features --target all 2>/dev/null | tail -n +2 | awk '{print $1}'
}

check_crate_deps() {
    local crate=$1
    shift
    local forbidden=("$@")
    
    log_verbose "${YELLOW}Checking $crate...${NC}"
    
    local deps
    deps=$(direct_deps "$crate")
    
    local violations=()
    for dep in $deps; do
        for forbidden_dep in "${forbidden[@]}"; do
            if [[ "$dep" == "$forbidden_dep" ]]; then
                violations+=("$dep")
            fi
        done
    done
    
    if [[ ${#violations[@]} -gt 0 ]]; then
        log "${RED}FAIL${NC}: $crate"
        log "  Forbidden dependencies found: ${violations[*]}"
        local violations_json=$(printf '"%s",' "${violations[@]}" | sed 's/,$//')
        RESULTS+=("{\"crate\": \"$crate\", \"status\": \"fail\", \"violations\": [$violations_json]}")
        return 1
    else
        log "${GREEN}PASS${NC}: $crate"
        RESULTS+=("{\"crate\": \"$crate\", \"status\": \"pass\", \"violations\": []}")
        return 0
    fi
}

check_surface_isolation() {
    local crate=$1
    local deps
    deps=$(direct_deps "$crate")

    local violations=()
    for dep in $deps; do
        for sibling in "${SURFACE_CRATES[@]}"; do
            if [[ "$dep" == "$sibling" && "$dep" != "$crate" ]]; then
                local edge="$crate->$dep"
                local allowed=0
                for exception in "${SURFACE_ALLOWED_EXCEPTIONS[@]}"; do
                    [[ "$edge" == "$exception" ]] && allowed=1
                done
                [[ $allowed -eq 0 ]] && violations+=("$dep")
            fi
        done
    done

    if [[ ${#violations[@]} -gt 0 ]]; then
        log "${RED}FAIL${NC}: $crate"
        log "  Undocumented surface-to-surface dependencies: ${violations[*]}"
        local violations_json=$(printf '"%s",' "${violations[@]}" | sed 's/,$//')
        RESULTS+=("{\"crate\": \"$crate-surface-isolation\", \"status\": \"fail\", \"violations\": [$violations_json]}")
        return 1
    else
        log "${GREEN}PASS${NC}: $crate"
        RESULTS+=("{\"crate\": \"$crate-surface-isolation\", \"status\": \"pass\", \"violations\": []}")
        return 0
    fi
}

# An infrastructure crate may not depend on a surface crate. The forbidden
# lists above name external crates only, so they cannot see an edge to a
# sibling `gglib-*` surface; this names the surfaces. A crate `cargo tree`
# cannot resolve fails here rather than passing with no dependencies read.
check_no_surface_dependency() {
    local crate=$1
    local deps
    if ! deps=$(direct_deps "$crate"); then
        log "${RED}FAIL${NC}: $crate"
        log "  cargo tree could not read its dependencies"
        RESULTS+=("{\"crate\": \"$crate-no-surface\", \"status\": \"fail\", \"violations\": [\"cargo tree failed\"]}")
        return 1
    fi

    local violations=()
    for dep in $deps; do
        for surface in "${SURFACE_CRATES[@]}"; do
            [[ "$dep" == "$surface" ]] && violations+=("$dep")
        done
    done

    if [[ ${#violations[@]} -gt 0 ]]; then
        log "${RED}FAIL${NC}: $crate"
        log "  Depends on a surface crate: ${violations[*]}"
        local violations_json
        violations_json=$(printf '"%s",' "${violations[@]}" | sed 's/,$//')
        RESULTS+=("{\"crate\": \"$crate-no-surface\", \"status\": \"fail\", \"violations\": [$violations_json]}")
        return 1
    else
        log "${GREEN}PASS${NC}: $crate"
        RESULTS+=("{\"crate\": \"$crate-no-surface\", \"status\": \"pass\", \"violations\": []}")
        return 0
    fi
}

# A leaf crate may not depend on any other gglib-* crate. A forbidden list
# would have to name every sibling and grow with the workspace; this matches
# the prefix. A crate `cargo tree` cannot resolve fails here rather than
# passing with no dependencies read.
check_no_gglib_dependency() {
    local crate=$1
    local deps
    if ! deps=$(direct_deps "$crate"); then
        log "${RED}FAIL${NC}: $crate"
        log "  cargo tree could not read its dependencies"
        RESULTS+=("{\"crate\": \"$crate-leaf\", \"status\": \"fail\", \"violations\": [\"cargo tree failed\"]}")
        return 1
    fi

    local violations=()
    for dep in $deps; do
        [[ "$dep" == gglib-* ]] && violations+=("$dep")
    done

    if [[ ${#violations[@]} -gt 0 ]]; then
        log "${RED}FAIL${NC}: $crate"
        log "  Depends on a gglib crate: ${violations[*]}"
        local violations_json
        violations_json=$(printf '"%s",' "${violations[@]}" | sed 's/,$//')
        RESULTS+=("{\"crate\": \"$crate-leaf\", \"status\": \"fail\", \"violations\": [$violations_json]}")
        return 1
    else
        log "${GREEN}PASS${NC}: $crate"
        RESULTS+=("{\"crate\": \"$crate-leaf\", \"status\": \"pass\", \"violations\": []}")
        return 0
    fi
}

main() {
    log "🔍 Checking workspace crate boundaries..."
    log ""
    
    # Adapter/infra dependencies that should NOT appear in core
    ADAPTER_DEPS=(axum tower tower-http clap tauri sqlx hyper reqwest)
    
    # gglib-core: Pure domain, no adapter or infra deps
    log "📦 gglib-core (pure domain - no adapters, no sqlx, no HTTP client)"
    if ! check_crate_deps "gglib-core" "${ADAPTER_DEPS[@]}"; then
        FAILED=1
    fi
    log ""
    
    # gglib-db: Core + sqlx only, no web/cli/gui adapters
    DB_FORBIDDEN=(axum tower tower-http clap tauri hyper)
    log "📦 gglib-db (core + sqlx - no adapters)"
    if ! check_crate_deps "gglib-db" "${DB_FORBIDDEN[@]}"; then
        FAILED=1
    fi
    log ""
    
    # gglib-cli: Should not have web/gui deps
    CLI_FORBIDDEN=(axum tower tower-http tauri hyper)
    log "📦 gglib-cli (core + db + clap - no web/gui)"
    if ! check_crate_deps "gglib-cli" "${CLI_FORBIDDEN[@]}"; then
        FAILED=1
    fi
    log ""
    
    # gglib-axum: Should not have cli/gui deps
    AXUM_FORBIDDEN=(clap tauri)
    log "📦 gglib-axum (core + db + axum - no cli/gui)"
    if ! check_crate_deps "gglib-axum" "${AXUM_FORBIDDEN[@]}"; then
        FAILED=1
    fi
    log ""
    
    # gglib-ffi: the Swift-facing surface, built into the dynamic framework an
    # iPhone app embeds, and a phone crate. Nothing desktop-only: no CLI, no
    # GUI toolkit, no host probe, none of the remote-access transport, and
    # neither the process runner nor the desktop's backend. No HTTP server or
    # database of its own either: it composes gglib's own crates, and the
    # engine it serves is gglib-proxy in front of gglib-engine-llama.
    FFI_FORBIDDEN=(clap tauri axum tower-http hyper sqlx sysinfo netdev nix iroh modelpipe gglib-runtime gglib-app-services)
    log "📦 gglib-ffi (Swift surface - nothing desktop-only, no server or database of its own)"
    if ! check_crate_deps "gglib-ffi" "${FFI_FORBIDDEN[@]}"; then
        FAILED=1
    fi
    log ""

    # Surface-to-surface isolation: CLI_FORBIDDEN/AXUM_FORBIDDEN/FFI_FORBIDDEN
    # above only match external crate names (e.g. `axum`), never sibling
    # `gglib-*` crates, so they miss a direct surface-to-surface edge like
    # `gglib-cli -> gglib-axum`. Check sibling names directly instead, with
    # the exceptions CONTRIBUTING.md documents: the CLI and the desktop app
    # both host the daemon gglib-axum builds.
    #
    # The surface crates are the adapter layer in crates/layers.toml and the
    # infrastructure crates every other member, so a new crate is checked
    # from the day it has a row. The assignments fail the run when
    # crate_list.py refuses, rather than checking an empty list.
    local crate_list
    crate_list="$(dirname "${BASH_SOURCE[0]}")/crate_list.py"
    local adapters others
    adapters=$(python3 "$crate_list" list adapter)
    others=$(python3 "$crate_list" list non-adapter)
    # shellcheck disable=SC2206 # one package name per line, no spaces
    SURFACE_CRATES=($adapters)
    # shellcheck disable=SC2206
    INFRA_CRATES=($others)
    SURFACE_ALLOWED_EXCEPTIONS=("gglib-cli->gglib-axum" "gglib-app->gglib-axum")

    log "📦 Surface-to-surface isolation (no undocumented cross-deps between ${SURFACE_CRATES[*]})"
    for surface_crate in "${SURFACE_CRATES[@]}"; do
        if ! check_surface_isolation "$surface_crate"; then
            FAILED=1
        fi
    done
    log ""

    # Domain/service layer crates - no UI adapters
    DOMAIN_FORBIDDEN=(axum tower tower-http clap tauri hyper sqlx)
    
    log "📦 gglib-download (domain/adapter - no UI adapters)"
    if ! check_crate_deps "gglib-download" "${DOMAIN_FORBIDDEN[@]}"; then
        FAILED=1
    fi
    log ""
    
    log "📦 gglib-gguf (parser - no adapters)"
    if ! check_crate_deps "gglib-gguf" "${DOMAIN_FORBIDDEN[@]}"; then
        FAILED=1
    fi
    log ""
    
    log "📦 gglib-app-services (service facade - no UI adapters)"
    if ! check_crate_deps "gglib-app-services" "${DOMAIN_FORBIDDEN[@]}"; then
        FAILED=1
    fi
    log ""
    
    log "📦 gglib-hf (HTTP adapter - no UI adapters)"
    if ! check_crate_deps "gglib-hf" "${DOMAIN_FORBIDDEN[@]}"; then
        FAILED=1
    fi
    log ""
    
    log "📦 gglib-mcp (domain service - no adapters)"
    if ! check_crate_deps "gglib-mcp" "${DOMAIN_FORBIDDEN[@]}"; then
        FAILED=1
    fi
    log ""
    
    log "📦 gglib-agent (pure domain agentic loop - no adapters, no infra crates)"
    if ! check_crate_deps "gglib-agent" "${DOMAIN_FORBIDDEN[@]}"; then
        FAILED=1
    fi
    log ""
    
    log "📦 gglib-runtime (process runner - no UI adapters)"
    if ! check_crate_deps "gglib-runtime" "${DOMAIN_FORBIDDEN[@]}"; then
        FAILED=1
    fi
    log ""

    # gglib-broadcast: pure leaf utility (generic SSE broadcaster). It
    # legitimately depends on axum (for the Sse/Event response types), so it
    # is NOT checked against DOMAIN_FORBIDDEN. It must never gain
    # adapter-specific deps beyond that, nor depend on any other gglib-*
    # crate, which is what lets both a surface and an infrastructure crate
    # use it.
    BROADCAST_FORBIDDEN=(clap tauri sqlx tower-http)
    log "📦 gglib-broadcast (pure leaf - generic SSE broadcaster, no gglib-* deps)"
    if ! check_crate_deps "gglib-broadcast" "${BROADCAST_FORBIDDEN[@]}"; then
        FAILED=1
    fi
    if ! check_no_gglib_dependency "gglib-broadcast"; then
        FAILED=1
    fi
    log ""

    # gglib-test-http: the connection a test's fake server answers on
    # (dev-dependency only). It reads bytes and must speak no HTTP library of
    # its own: most crates whose tests use it may not take hyper or axum as a
    # direct dependency, and their depth-1 check would not see either arriving
    # through it.
    TEST_HTTP_FORBIDDEN=(axum tower tower-http hyper reqwest clap tauri sqlx)
    log "📦 gglib-test-http (test-only leaf - reads requests, no HTTP library)"
    if ! check_crate_deps "gglib-test-http" "${TEST_HTTP_FORBIDDEN[@]}"; then
        FAILED=1
    fi
    log ""

    # gglib-proxy: the OpenAI-compatible server. It depends on axum, so it is
    # not checked against DOMAIN_FORBIDDEN. It is a phone crate, and reads
    # nothing of its host itself: a caller that can read the host's name or
    # free disk hands it a reader in `HostFacts`.
    PROXY_FORBIDDEN=(sysinfo)
    log "📦 gglib-proxy (server - no host probe of its own)"
    if ! check_crate_deps "gglib-proxy" "${PROXY_FORBIDDEN[@]}"; then
        FAILED=1
    fi
    log ""

    # gglib-engine-llama: llama.cpp in-process, and the server on loopback
    # gglib-proxy forwards to in its place. It depends on axum for that
    # server, so it is checked against DOMAIN_FORBIDDEN less axum. It is a
    # phone crate, and the proxy is its client: no host probe, no process
    # runner, and no dependency on the proxy itself.
    ENGINE_FORBIDDEN=(tower tower-http clap tauri hyper sqlx sysinfo gglib-runtime gglib-proxy)
    log "📦 gglib-engine-llama (in-process engine - no process runner, no proxy, no host probe)"
    if ! check_crate_deps "gglib-engine-llama" "${ENGINE_FORBIDDEN[@]}"; then
        FAILED=1
    fi
    log ""

    # Every crate outside the adapter layer (INFRA_CRATES, read above), those
    # with no forbidden list of their own included.
    log "📦 Non-surface crates (no direct dependency on a surface crate)"
    for infra_crate in "${INFRA_CRATES[@]}"; do
        if ! check_no_surface_dependency "$infra_crate"; then
            FAILED=1
        fi
    done
    log ""

    # Source-level guards: shared composition root (gglib-bootstrap) is the
    # ONLY place where the following infrastructure entry points may be
    # called from adapters. This prevents Phase 1/2/3 of #458 from regressing.
    log "📦 gglib-bootstrap (sole call site for shared infra entry points)"
    BOOTSTRAP_GUARDS=(
        "setup_database"
        "build_download_manager"
        "ModelVerificationService::new"
        "ModelRegistrar::new"
    )
    # The match is by substring, so "setup_database" also guards
    # setup_database_setting_aside, the open an app on a phone asks for.
    # Allowed to call: gglib-bootstrap (the shared root), gglib-db (defines
    # both), gglib-download (defines build_download_manager),
    # gglib-core (defines ModelVerificationService/ModelRegistrar). Adapter
    # crates must go through CoreBootstrap::build instead.
    BOOTSTRAP_ALLOWED_DIRS=(
        "crates/gglib-bootstrap"
        "crates/gglib-db"
        "crates/gglib-download"
        "crates/gglib-core"
    )
    bootstrap_violations=()
    for symbol in "${BOOTSTRAP_GUARDS[@]}"; do
        # Find every Rust source line that mentions the symbol, then
        # filter out the allowed directories.
        # shellcheck disable=SC2207
        hits=($(grep -rln --include='*.rs' "$symbol" crates 2>/dev/null || true))
        for hit in "${hits[@]:-}"; do
            allowed=0
            for dir in "${BOOTSTRAP_ALLOWED_DIRS[@]}"; do
                if [[ "$hit" == "$dir"/* ]]; then
                    allowed=1
                    break
                fi
            done
            if [[ $allowed -eq 0 ]]; then
                bootstrap_violations+=("$symbol -> $hit")
            fi
        done
    done
    if [[ ${#bootstrap_violations[@]} -gt 0 ]]; then
        log "${RED}FAIL${NC}: gglib-bootstrap source guard"
        for v in "${bootstrap_violations[@]}"; do
            log "  $v"
        done
        FAILED=1
        violations_json=$(printf '"%s",' "${bootstrap_violations[@]}" | sed 's/,$//')
        RESULTS+=("{\"crate\": \"gglib-bootstrap-source-guard\", \"status\": \"fail\", \"violations\": [$violations_json]}")
    else
        log "${GREEN}PASS${NC}: gglib-bootstrap source guard"
        RESULTS+=("{\"crate\": \"gglib-bootstrap-source-guard\", \"status\": \"pass\", \"violations\": []}")
    fi
    log ""

    # README coverage and quality (all logic delegated to check_readmes.sh)
    log "📋 README coverage and quality"
    _readme_exit=0
    bash "$(dirname "${BASH_SOURCE[0]}")/check_readmes.sh" --json --strict || _readme_exit=$?
    if [[ $_readme_exit -ne 0 ]]; then
        FAILED=1
    fi
    # Merge readme-status.txt entries into RESULTS before writing boundary-status.json
    if [[ -f "readme-status.txt" ]]; then
        while IFS= read -r _entry; do
            [[ -n "$_entry" ]] && RESULTS+=("$_entry")
        done < "readme-status.txt"
        rm -f "readme-status.txt"
    fi
    log ""

    # Build JSON output
    local timestamp=$(date -u +"%Y-%m-%dT%H:%M:%SZ")
    local overall_status="pass"
    if [[ $FAILED -eq 1 ]]; then
        overall_status="fail"
    fi
    
    # Join results array
    local results_json=$(IFS=,; echo "${RESULTS[*]}")
    
    cat > "$OUTPUT_FILE" << EOF
{
  "timestamp": "$timestamp",
  "overall": "$overall_status",
  "crates": [
    $results_json
  ]
}
EOF
    
    # Summary
    if [[ $FAILED -eq 0 ]]; then
        log "✅ ${GREEN}All boundary checks passed${NC}"
        log ""
        log "Results written to: $OUTPUT_FILE"
        exit 0
    else
        log "❌ ${RED}Boundary violations detected${NC}"
        log ""
        log "Results written to: $OUTPUT_FILE"
        exit 1
    fi
}

main
