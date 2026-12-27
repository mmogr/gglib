#!/usr/bin/env bash
# Record the routes each pinned engine's Linux server holds, into
# contracts/upstream/<engine>/routes.txt.
#
#   record_routes.sh <engines folder> [<contracts/upstream folder>]
#   record_routes.sh --self-test
#
# <engines folder> is where gglib installed the engines (GGLIB_ENGINES_DIR):
# .llama/bin/llama-server and .sd/bin/sd-server. The routes are read by
# `engine_trial.py routes`, one a line and sorted, out of the programs; no
# server is started. It runs on Linux and refuses elsewhere: another
# system's build holds some paths in another form, so a list made there is
# not the one CI compares with.
#
# A list that names the machine it was recorded on, by the markers
# engine_contract_project.rs keeps out of every recording (LOCAL), is refused.
# A list that could not be read, or is refused, is removed, so the last
# release's is never taken for the candidate's; it exits 1 then, after
# trying both.
#
# engine-pins.yml runs it on a candidate, ci.yml's Linux CLI Check leg on the
# pins, holding the committed lists to what it writes, and `make
# record-upstream` on Linux. `make enforce` runs the self-test, on planted
# servers.

set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MARKERS_IN=crates/gglib-runtime/src/engine_contract_project.rs

# What must not reach a committed file, one marker per line, lower case.
markers() {
  sed -nE 's/^const LOCAL: \[&str; [0-9]+\] = \[(.*)\];$/\1/p' "$ROOT_DIR/$MARKERS_IN" \
    | grep -oE '"[^"]+"' | tr -d '"'
}

# record <engines> <upstream>: write both lists; 1 when either failed.
record() {
  local engines=$1 upstream=$2 engine list named status=0 local_names
  local_names=$(markers) && [ -n "$local_names" ] \
    || { echo "LOCAL could not be read from $MARKERS_IN" >&2; return 1; }
  for engine in llama sd; do
    list=$upstream/$engine/routes.txt
    if ! "$ROOT_DIR/scripts/engine_trial.py" routes "$engines/.$engine/bin/$engine-server" > "$list.new"; then
      rm -f "$list" "$list.new"
      status=1
      continue
    fi
    if named=$(grep -iF -m1 -e "$local_names" "$list.new"); then
      echo "$engine/routes.txt would commit a path of the machine that recorded it: $named" >&2
      rm -f "$list" "$list.new"
      status=1
      continue
    fi
    mv "$list.new" "$list"
    echo "$engine/routes.txt: $(grep -c . "$list") routes" >&2
  done
  return "$status"
}

# ── Self-test: two servers recorded, and each fault refused ─────────────────

selftest() {
  local dir status=0 out
  dir=$(mktemp -d)
  mkdir -p "$dir/engines/.llama/bin" "$dir/engines/.sd/bin" "$dir/upstream/llama" "$dir/upstream/sd"
  local llama=$dir/engines/.llama/bin sd=$dir/engines/.sd/bin
  printf 'x' > "$llama/llama-server"
  printf '\0/props\0/v1/models\0/health\0' > "$llama/libllama-server-impl.so"
  printf '\0/sdcpp/v1/jobs/([a-z]+)\0/v1/models\0' > "$sd/sd-server"

  out=$(record "$dir/engines" "$dir/upstream" 2>&1) || { echo "❌ self-test: two good servers were refused: $out"; status=1; }
  [ "$(cat "$dir/upstream/llama/routes.txt")" = $'/health\n/props\n/v1/models' ] \
    || { echo "❌ self-test: llama/routes.txt is not its server's routes"; status=1; }
  [ "$(cat "$dir/upstream/sd/routes.txt")" = $'/sdcpp/v1/jobs/{id}\n/v1/models' ] \
    || { echo "❌ self-test: sd/routes.txt is not its server's routes"; status=1; }

  # A path of the recording machine: refused, the old list gone, the other kept.
  printf '\0/v1/models\0/private/tmp/build\0' > "$sd/sd-server"
  if out=$(record "$dir/engines" "$dir/upstream" 2>&1) || ! grep -qF 'would commit a path of the machine' <<<"$out"; then
    echo "❌ self-test: a path of the recording machine was not refused for it: $out"; status=1
  fi
  [ ! -e "$dir/upstream/sd/routes.txt" ] && [ -s "$dir/upstream/llama/routes.txt" ] \
    || { echo "❌ self-test: a refused list was left, or the other was lost"; status=1; }

  # A server that holds none, and one that is not there.
  printf 'no routes' > "$llama/libllama-server-impl.so"
  rm "$sd/sd-server"
  if out=$(record "$dir/engines" "$dir/upstream" 2>&1); then
    echo "❌ self-test: servers with no route to read were recorded"; status=1
  fi
  [ -z "$(find "$dir/upstream" -type f)" ] \
    || { echo "❌ self-test: a list that could not be read left a file"; status=1; }
  rm -rf "$dir"
  return "$status"
}

if [ "${1-}" = --self-test ] && [ $# -eq 1 ]; then
  selftest || { echo "record_routes.sh: the self-test failed" >&2; exit 1; }
  echo "✅ record_routes.sh: the self-test passed" >&2
  exit 0
fi

[ $# -eq 1 ] || [ $# -eq 2 ] || { sed -n '5p' "$0" | sed 's/^# *//' >&2; exit 2; }
[ "$(uname -s)" = Linux ] || { echo "the routes are recorded from the engines' Linux builds, and this is $(uname -s)" >&2; exit 1; }
record "$1" "${2:-$ROOT_DIR/contracts/upstream}"
