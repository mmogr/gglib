#!/usr/bin/env bash
# Fail when contracts/upstream/overlaps.json no longer describes gglib.
#
# overlaps.json names each gglib feature an engine could come to do itself,
# one row per feature: the engine (`llama` or `sd`), the ADR that decided it
# or null, the gglib paths that hold it, what of upstream's structure to
# watch for it (paths, README headings, code identifiers, phrases), and the
# recorder's readings that bear on it. scripts/engine_pin_overlaps.sh reads
# the rows against a bump; this check keeps the rows true:
#   - each row's `engine` is `llama` or `sd`, its `adr` is null or names a
#     file docs/adr/NNNN-*.md, each of its gglib `paths` exists, and
#     `upstream.paths`, `upstream.headings`, `upstream.ids`,
#     `upstream.phrases` and `readings` are lists of strings;
#   - every Rust file built into gglib (shipped_rust.py says which are) in the
#     folders whose code rewrites a request for an engine, or a reply from
#     one, is under some row's paths, or is listed in rewriting.json with one
#     sentence saying why no engine could come to do it. So such code cannot
#     be added without a row that watches for the engine doing it, or that
#     sentence.
# contracts/upstream/rewriting.json names those `folders`, once, and holds the
# list, `not_an_engines`: each `why` with the `paths` it is true of. A file on
# it is in one of the folders, listed once, and under no row.
# It reads the committed files only. `make enforce` runs it; a self-test runs
# first, planting one of each fault, and stops unless each is reported.

set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TABLE=contracts/upstream/overlaps.json
LIST=contracts/upstream/rewriting.json

command -v jq >/dev/null || { echo "check_overlaps.sh needs jq" >&2; exit 2; }

# check <root> <table> <list>: one ::error line per problem; returns 1 if any.
check() {
  local root=$1 table=$2 list=$3 failures=0 problems

  if ! jq -e 'type == "object" and length > 0' "$root/$table" >/dev/null 2>&1; then
    echo "::error title=overlaps.json is not valid::$table must be one JSON object with a row per feature."
    return 1
  fi

  # Shape, engine and lists, from jq alone.
  problems=$(jq -r --arg t "$table" '
    def strings: type == "array" and all(.[]; type == "string");
    to_entries[] | .key as $id | .value
    | ( select((.engine == "llama" or .engine == "sd") | not)
        | "::error title=overlaps.json row is malformed::\($id): engine must be llama or sd, not \(.engine | tojson)." ),
      ( select((.adr == null or (.adr | type == "string" and test("^[0-9]{4}$"))) | not)
        | "::error title=overlaps.json row is malformed::\($id): adr must be null or four digits, not \(.adr | tojson)." ),
      ( select((.paths | strings and length > 0) | not)
        | "::error title=overlaps.json row is malformed::\($id): paths must be a non-empty list of gglib paths." ),
      ( select((.upstream | type == "object" and (.paths | strings) and (.headings | strings) and (.ids | strings) and (.phrases | strings)) | not)
        | "::error title=overlaps.json row is malformed::\($id): upstream must hold the lists paths, headings, ids and phrases." ),
      ( select((.readings | strings) | not)
        | "::error title=overlaps.json row is malformed::\($id): readings must be a list of reading names.")
  ' "$root/$table") || return 1
  if [ -n "$problems" ]; then
    printf '%s\n' "$problems"
    failures=$((failures + $(grep -c . <<<"$problems")))
  fi

  # Each ADR and each gglib path exists.
  while IFS=$'\t' read -r id adr; do
    [ -n "$id" ] || continue
    if ! compgen -G "$root/docs/adr/$adr-*.md" >/dev/null; then
      echo "::error title=overlaps.json names a missing ADR::$id names ADR $adr, and docs/adr/ has no $adr-*.md."
      failures=$((failures + 1))
    fi
  done < <(jq -r 'to_entries[] | select(.value.adr != null) | "\(.key)\t\(.value.adr)"' "$root/$table")
  while IFS=$'\t' read -r id path; do
    [ -n "$id" ] || continue
    if [ ! -e "$root/$path" ]; then
      echo "::error title=overlaps.json names a missing path::$id names $path, which is not in the tree."
      failures=$((failures + 1))
    fi
  done < <(jq -r 'to_entries[] | .key as $id | .value.paths[]? | select(type == "string") | "\($id)\t\(.)"' "$root/$table")

  # Every file that rewrites is under a row, or on the list.
  if ! jq -e '
      def paths: type == "array" and length > 0 and all(.[]; type == "string" and length > 0);
      (keys == ["folders", "not_an_engines"]) and (.folders | paths)
      and (.not_an_engines | type == "array" and all(.[];
        (keys == ["paths", "why"]) and (.paths | paths) and (.why | type == "string" and test("^[^\n]{10,}[.]$"))))
      ' "$root/$list" >/dev/null 2>&1; then
    echo "::error title=rewriting.json is not valid::$list must hold the folders, and not_an_engines: each a one-line sentence, why, and its paths."
    return 1
  fi
  local rewriting listed covered file path row
  rewriting=$(jq -r '.folders[]' "$root/$list" | tr '\n' '\0' | xargs -0 "$ROOT_DIR/scripts/shipped_rust.py" "$root" 2>&1) || {
    echo "::error title=rewriting.json names a missing folder::$rewriting"
    return 1
  }
  listed=$(jq -r '.not_an_engines[].paths[]' "$root/$list")
  covered=$(jq -r 'to_entries[] | .key as $id | .value.paths[]? | select(type == "string") | "\($id)\t\(.)"' "$root/$table")
  while IFS= read -r file; do
    [ -n "$file" ] || continue
    row=""
    while IFS=$'\t' read -r id path; do
      if [ "$file" = "$path" ] || [[ $file == "${path%/}"/* ]]; then row=$id; break; fi
    done <<<"$covered"
    if grep -qxF -- "$file" <<<"$listed"; then
      if [ -n "$row" ]; then
        echo "::error title=a file is both under a row and listed::$file is under $row in $table, and $list says no engine could do it. Take it out of one."
        failures=$((failures + 1))
      fi
    elif [ -z "$row" ]; then
      echo "::error title=a file that rewrites has no overlap row::$file is in a folder whose code rewrites a request for an engine or its reply, and no row of $table holds it. Add it to a row's paths, so a bump that brings the engine's own version is read against it; or, if no engine could come to do what it does, to $list with one sentence saying why."
      failures=$((failures + 1))
    fi
  done <<<"$rewriting"
  while IFS= read -r file; do
    [ -n "$file" ] || continue
    if ! grep -qxF -- "$file" <<<"$rewriting"; then
      echo "::error title=rewriting.json lists a file that is not there::$file is not a Rust file built into gglib in one of the folders $list names."
      failures=$((failures + 1))
    fi
  done <<<"$listed"
  while IFS= read -r file; do
    [ -n "$file" ] || continue
    echo "::error title=rewriting.json lists a file twice::$file is listed more than once in $list."
    failures=$((failures + 1))
  done < <(sort <<<"$listed" | uniq -d)

  if [ "$failures" -gt 0 ]; then
    echo "$failures problem(s) in $table."
    return 1
  fi
}

# ── Self-test: one of each fault, each of which must be reported ────────────

selftest() {
  local dir out status=0
  dir=$(mktemp -d)
  mkdir -p "$dir/contracts/upstream" "$dir/docs/adr" "$dir/crates/a/src" "$dir/crates/b/src/deep"
  touch "$dir/docs/adr/0001-one.md" "$dir/crates/a/src/stage.rs"
  # Built into gglib: lib, orphan, deep/nested, listed. For tests: the rest.
  local b=$dir/crates/b/src
  printf 'mod orphan;\nmod listed;\n#[cfg(test)]\n#[path = "loaded.rs"]\nmod by_path;\n#[cfg(all(test, unix))]\nmod fixtures;\n' > "$b/lib.rs"
  touch "$b/orphan.rs" "$b/listed.rs" "$b/deep/nested.rs" "$b/orphan_tests.rs" "$b/loaded.rs"
  mkdir "$b/fixtures"
  touch "$b/fixtures/helper.rs"
  printf 'mod helper;\n' > "$b/fixtures.rs"
  jq -n '
    def up: {paths: [], headings: [], ids: [], phrases: []};
    { good: {engine: "llama", adr: "0001", paths: ["crates/a"], upstream: up, readings: []},
      engine: {engine: "cuda", adr: null, paths: ["crates/a"], upstream: up, readings: []},
      adr: {engine: "sd", adr: "0099", paths: ["crates/a"], upstream: up, readings: []},
      path: {engine: "llama", adr: null, paths: ["crates/nowhere"], upstream: up, readings: []},
      lists: {engine: "llama", adr: null, paths: ["crates/a"], upstream: {paths: "x"}, readings: "y"} }' \
    >"$dir/$TABLE"
  local folders='["crates/a/src", "crates/b/src"]' why="It only loads the others."
  jq -n --argjson f "$folders" --arg w "$why" '{folders: $f, not_an_engines: [
      {why: $w, paths: ["crates/b/src/lib.rs", "crates/b/src/listed.rs", "crates/b/src/gone.rs"]},
      {why: $w, paths: ["crates/b/src/listed.rs", "crates/a/src/stage.rs"]}]}' >"$dir/$LIST"
  out=$(check "$dir" "$TABLE" "$LIST") && status=1
  for expected in \
    "overlaps.json row is malformed::engine: engine must be" \
    "overlaps.json names a missing ADR::adr names ADR 0099" \
    "overlaps.json names a missing path::path names crates/nowhere" \
    "overlaps.json row is malformed::lists: upstream must hold" \
    "overlaps.json row is malformed::lists: readings must be" \
    "a file that rewrites has no overlap row::crates/b/src/orphan.rs" \
    "a file that rewrites has no overlap row::crates/b/src/deep/nested.rs" \
    "a file is both under a row and listed::crates/a/src/stage.rs" \
    "rewriting.json lists a file that is not there::crates/b/src/gone.rs" \
    "rewriting.json lists a file twice::crates/b/src/listed.rs"; do
    if ! grep -qF "::error title=$expected" <<<"$out"; then
      echo "❌ self-test: no \"$expected\" for its planted fault"
      status=1
    fi
  done
  if [ "$(grep -c '^::error' <<<"$out")" -ne 10 ]; then
    echo "❌ self-test: expected 10 errors for 10 planted faults:"
    printf '%s\n' "$out" | sed 's/^/     /'
    status=1
  fi

  # With each fault mended, nothing is reported.
  jq '{good} | .good.paths += ["crates/b/src/deep"]' "$dir/$TABLE" >"$dir/good.json"
  jq --arg w "$why" '.not_an_engines = [{why: $w, paths: ["crates/b/src/lib.rs", "crates/b/src/listed.rs", "crates/b/src/orphan.rs"]}]' \
    "$dir/$LIST" >"$dir/good-list.json"
  if ! out=$(check "$dir" good.json good-list.json); then
    echo "❌ self-test: a table and a list with no fault were refused: $out"
    status=1
  fi

  # A list of another shape, and a folder that is not there.
  local program
  for program in 'del(.folders)' '.folders = []' '.not_an_engines[0].why = ""' '.not_an_engines[0].why = "no full stop here"' \
      'del(.not_an_engines[0].why)' '.folders += ["crates/c"]'; do
    jq "$program" "$dir/good-list.json" >"$dir/bad-list.json"
    if check "$dir" good.json bad-list.json >/dev/null; then
      echo "❌ self-test: a list changed by $program passed"
      status=1
    fi
  done
  echo '[]' >"$dir/$TABLE"
  if check "$dir" "$TABLE" good-list.json >/dev/null; then
    echo "❌ self-test: a table that is not an object passed"
    status=1
  fi
  rm -rf "$dir"
  return "$status"
}

selftest || { echo "check_overlaps.sh: the self-test failed, so a clean run would prove nothing." >&2; exit 1; }

check "$ROOT_DIR" "$TABLE" "$LIST" || exit 1

rows=$(jq 'length' "$ROOT_DIR/$TABLE")
listed=$(jq '[.not_an_engines[].paths[]] | length' "$ROOT_DIR/$LIST")
echo "Self-test passed: each of 17 planted faults was reported."
echo "All $rows rows of $TABLE name an engine, an ADR that exists or none, and paths that exist; every file of $(jq '.folders | length' "$ROOT_DIR/$LIST") folders that rewrite for an engine is under a row, or is one of the $listed $LIST says why no engine could do."
