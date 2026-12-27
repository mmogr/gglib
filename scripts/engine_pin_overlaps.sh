#!/usr/bin/env bash
# Write the "Upstream work near gglib's own features" section of an engine
# pin pull request's body to stdout.
#
#   engine_pin_overlaps.sh <llama|sd> <current> <candidate> <before> <after>
#   engine_pin_overlaps.sh match <llama|sd> <candidate> <flag or route>...
#   engine_pin_overlaps.sh self-test
#
# `match` says which row each flag (`--name`) and route (`/path`) given
# belongs to, for scripts/engine_trial.py, by the rules below: one
# `<name><TAB><row>` line each, the row empty where none matches. A route
# goes to the row whose `route:` identifier it starts with. A flag goes to the
# row whose identifier matches most of those `common/arg.cpp` gives it at
# <candidate>, or, for sd-server, whose flags have no such table, to the row
# whose words its name uses. It exits 1 when the rows, or `common/arg.cpp`,
# cannot be read, since every name would look like one that matches none.
#
# <before> and <after> are folders laid out as contracts/upstream, as
# engine_pin_body.sh takes them, which calls this. The rows of
# contracts/upstream/overlaps.json for the engine say what gglib does that the
# engine could come to do itself, and what of upstream's structure to watch
# for it: files, README headings, the code identifiers behind its flags and
# routes, the words it uses, and the recorder's readings. This reads upstream
# at both tags with `gh api` and says, per row, what moved near it:
#
#   1. a new or changed row of the server README's option table, attributed
#      by the `params.<field>` and `LLAMA_ARG_*` identifiers `common/arg.cpp`
#      gives the flag, to the row whose identifier matches most of it
#      (llama.cpp only: sd-server has no such table, and its --help is diffed
#      by engine_pin_body.sh);
#   2. a source file added directly under the server folder, to the row that
#      names it;
#   3. a README (llama) or api.md (sd) heading whose section grew, to the row
#      one of whose headings it starts with;
#   4. a route that came or went, to the row whose `route:` identifier it
#      starts with; one that went that gglib asks is said in bold outside the
#      fold. llama-server's are the ones its source registers, each with its
#      method; sd-server's are the recordings' (sd/routes.txt), and what
#      gglib asks of it is check_sd_routes.py's reading;
#   5. a commit in the range that touches a file a row names and whose subject
#      uses one of the row's words, under that row; a commit that touches a
#      row's file but says none of its words waits in the fold at the end;
#   6. a plain reading a row names that changed between the two recordings;
#   7. a path or heading a row names that <current> has and the candidate no
#      longer has, said, never dropped. One that neither has came later than
#      both, and is not said;
#   8. one fold of what came that matched no row.
#
# Nothing here fails: a part that cannot be read says so and is left out of
# the comparison. Upstream text goes into the body as engine_pin_body.sh puts
# it: in code spans, backticks removed, `#N` made plain so nothing links,
# mentions or closes here.
#
# `self-test`, which `make enforce` runs, reads a planted upstream through a
# stand-in for `gh`.
#
# Backticks in the printf formats below are Markdown, not command substitution.
# shellcheck disable=SC2016

set -euo pipefail

# selftest: a copy of this script beside a planted table, an upstream of two
# releases, and a `gh` that reads it from the folder.
selftest() {
  local dir status=0 out name row
  dir=$(mktemp -d)
  local here up=$dir/up
  here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
  mkdir -p "$dir/scripts" "$dir/bin" "$dir/contracts/upstream" "$dir/before/sd" "$dir/after/sd"
  cp "$here/engine_pin_overlaps.sh" "$here/engine_pin_body.sh" "$dir/scripts/"
  printf '#!/bin/sh\necho /asked\n' >"$dir/scripts/check_sd_routes.py"
  cat >"$dir/bin/gh" <<'GH'
#!/usr/bin/env bash
for arg in "$@"; do
  case $arg in
    repos/*/contents/*) tag=${arg##*ref=} path=${arg#*/contents/}; exec cat "$UPSTREAM/$tag/${path%%\?*}" ;;
    repos/*/git/trees/*) tag=${arg##*/trees/}; cd "$UPSTREAM/${tag%%\?*}" && find . -type f | sed 's|^\./||'; exit ;;
    repos/*/commits/*) echo 'abc 2026-01-01T00:00:00Z'; exit ;;
    repos/*/commits\?*) exit ;;
  esac
done
exit 1
GH
  chmod +x "$dir/bin/gh" "$dir/scripts/check_sd_routes.py"

  # The flags of llama.cpp's own prompt cache, as common/arg.cpp has them,
  # against the table gglib has.
  mkdir -p "$up/b2/common"
  cp "$here/../contracts/upstream/overlaps.json" "$dir/contracts/upstream/overlaps.json"
  cat >"$up/b2/common/arg.cpp" <<'CPP'
    add_opt(common_arg(
        {"-cdisk", "--cache-disk"}, "PATH",
            params.cache_disk_path = value;
    ).set_env("LLAMA_ARG_CACHE_DISK"));
    add_opt(common_arg(
        {"--cache-disk-max-size"}, "N",
            params.cache_disk_max_size_mib = value;
    ).set_env("LLAMA_ARG_CACHE_DISK_MAX_SIZE"));
    add_opt(common_arg(
        {"--cache-disk-min-tokens"}, "N",
            params.cache_disk_min_tokens = value;
    ).set_env("LLAMA_ARG_CACHE_DISK_MIN_TOKENS"));
    add_opt(common_arg(
        {"--slot-save-path"}, "PATH",
            params.slot_save_path = value;
    ).set_env("LLAMA_ARG_SLOT_SAVE_PATH"));
    add_opt(common_arg(
        {"--moe-cache-fit"},
            params.moe_cache_fit = true;
    ).set_env("LLAMA_ARG_MOE_CACHE_FIT"));
CPP
  out=$(UPSTREAM=$up PATH=$dir/bin:$PATH "$dir/scripts/engine_pin_overlaps.sh" match llama b2 \
    -cdisk --cache-disk --cache-disk-max-size --cache-disk-min-tokens --slot-save-path --moe-cache-fit) || status=1
  while read -r name row; do
    if ! grep -qxF -- "$name"$'\t'"$row" <<<"$out"; then
      echo "❌ self-test: $name is not under \"$row\": $out"; status=1
    fi
  done <<'ROWS'
-cdisk slot-cache
--cache-disk slot-cache
--cache-disk-max-size slot-cache
--cache-disk-min-tokens slot-cache
--slot-save-path slot-cache
--moe-cache-fit
ROWS

  # A row whose files and headings are at neither release, at both, or gone.
  jq -n '{later: {engine: "sd", adr: null, paths: [], readings: [], upstream: {
      paths: ["src/later.cpp", "src/kept.cpp", "src/gone.cpp"], ids: ["route:/near"], phrases: [],
      headings: ["## Later", "## Kept", "## Gone"]}}}' >"$dir/contracts/upstream/overlaps.json"
  mkdir -p "$up/m1/src" "$up/m1/examples/server" "$up/m2/src" "$up/m2/examples/server"
  touch "$up/m1/src/kept.cpp" "$up/m1/src/gone.cpp" "$up/m2/src/kept.cpp"
  printf '## Kept\n## Gone\n' >"$up/m1/examples/server/api.md"
  printf '## Kept\n' >"$up/m2/examples/server/api.md"
  printf '/asked\n/kept\n' >"$dir/before/sd/routes.txt"
  printf '/kept\n/near/new\n/other\n' >"$dir/after/sd/routes.txt"
  bump() { UPSTREAM=$up PATH=$dir/bin:$PATH "$dir/scripts/engine_pin_overlaps.sh" sd m1 m2 "$dir/before" "$dir/after"; }
  out=$(bump) || status=1
  if [ "$out" != "$(cat <<'BODY'
### Upstream work near gglib's own features

- **route `/asked` is gone at m2, and gglib asks it.**

**later**
- new route `/near/new`
- **`src/gone.cpp` is not at m2**: the row names a path upstream moved or dropped
- **heading `## Gone` is not in examples/server/api.md at m2**

<details><summary>1 things that came and matched no row</summary>

- new route `/other`

</details>
BODY
)" ]; then
    echo "❌ self-test: the planted bump's section is"; echo "$out"; status=1
  fi

  # A list that holds more than routes is not quoted.
  printf '/kept\n/a`b @mmogr\n' >"$dir/after/sd/routes.txt"
  out=$(bump) || status=1
  if grep -qF mmogr <<<"$out" || ! grep -qF 'the recording after the bump has no sd/routes.txt, or' <<<"$out"; then
    echo "❌ self-test: a list that holds more than routes was read: $out"; status=1
  fi
  rm -rf "$dir"
  return "$status"
}

if [ "$*" = self-test ]; then
  selftest || { echo "engine_pin_overlaps.sh: the self-test failed" >&2; exit 1; }
  echo "engine_pin_overlaps.sh: the self-test passed."
  exit 0
fi

MATCH=''
if [ "${1-}" = match ]; then
  [ $# -ge 4 ] || { sed -n '6p' "$0" | sed 's/^# *//' >&2; exit 2; }
  MATCH=1 ENGINE=$2 CANDIDATE=$3
  shift 3
else
  [ $# -eq 5 ] || { sed -n '5p' "$0" | sed 's/^# *//' >&2; exit 2; }
  ENGINE=$1 CURRENT=$2 CANDIDATE=$3 BEFORE=$4 AFTER=$5
fi
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TABLE=$ROOT_DIR/contracts/upstream/overlaps.json
TICK='`'

case $ENGINE in
  llama) REPO=ggml-org/llama.cpp PRODUCT=llama.cpp SERVER=tools/server
         README=tools/server/README.md ARGS=common/arg.cpp ROUTES=tools/server/server.cpp ;;
  sd)    REPO=leejet/stable-diffusion.cpp PRODUCT=stable-diffusion.cpp SERVER=examples/server
         README=examples/server/api.md ARGS='' ;;
  *) echo "engine must be llama or sd, not $ENGINE" >&2; exit 2 ;;
esac

TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT
UNREAD=()    # what could not be read, one line each
UNMATCHED=() # what came and matched no row
LOUD=()      # what is said outside the fold whatever row it has

# --- helpers ---------------------------------------------------------------

# Upstream text made safe for the body: printable, no backticks, `#N` plain.
safe() {
  tr -cd '[:print:]' | tr -d '`' | sed -E "s/(^|[^A-Za-z0-9_.\/-])#([0-9]+)/\1${REPO#*/}#\2/g"
}

# code <text>: the text in a code span, made safe.
code() { printf '`%s`' "$(printf '%s' "$1" | safe)"; }

# fetch <path> <tag> <out>: the file at the tag; on failure the file is empty
# and the reason is in $TMP/gh.err. gh writes its error body to stdout, so a
# failed read is emptied rather than kept.
fetch() {
  if ! gh api -H 'Accept: application/vnd.github.raw' "repos/$REPO/contents/$1?ref=$2" > "$3" 2> "$TMP/gh.err"; then
    : > "$3"
    return 1
  fi
}

# tree <tag> <out>: every path at the tag, one per line; empty on failure.
tree() {
  if ! gh api "repos/$REPO/git/trees/$1?recursive=1" --jq '.tree[].path' > "$2" 2> "$TMP/gh.err"; then
    : > "$2"
    return 1
  fi
}

unread() { UNREAD+=("$1: $(head -1 "$TMP/gh.err" | safe)"); }

# The rows for this engine, as `id<TAB>json`.
rows() {
  jq -r --arg e "$ENGINE" 'to_entries[] | select(.value.engine == $e) | "\(.key)\t\(.value | tojson)"' "$TABLE"
}

# row_list <id> <jq path>: one list item per line.
row_list() {
  jq -r --arg id "$1" ".[\$id]$2[]?" "$TABLE"
}

# A row's label: `id` and its ADR when it has one.
label() {
  local adr
  adr=$(jq -r --arg id "$1" '.[$id].adr // empty' "$TABLE")
  if [ -n "$adr" ]; then printf '**%s** (ADR %s)' "$1" "$adr"; else printf '**%s**' "$1"; fi
}

# A phrase as a grep -E pattern: its characters literal, `_-/` read as spaces.
pattern() {
  tr '_/-' '   ' <<<"$1" | sed -E 's/[][\.*^$+?(){}|\\]/\\&/g'
}

# id_row <ident>...: the row one of whose `params:`/`env:`/`route:`
# identifiers is the longest prefix of any identifier given, or nothing.
id_row() {
  local best="" best_len=0 id have want
  while IFS=$'\t' read -r id json; do
    while IFS= read -r want; do
      [ -n "$want" ] || continue
      for have in "$@"; do
        if [[ $have == "$want"* ]] && [ "${#want}" -gt "$best_len" ]; then best=$id best_len=${#want}; fi
      done
    done < <(jq -r '.upstream.ids[]?' <<<"$json")
  done < <(rows)
  [ -n "$best" ] && echo "$best"
}

# flag_ids <flag>: the identifiers behind a flag, from $TMP/args.after: from
# the option list naming it (`{"-f", "--flag"}`) to the next option's add_opt.
flag_ids() {
  local block
  block=$(awk -v f="\"$1\"" '
    !on { i = index($0, f); j = index($0, "{"); if (i && j && j < i) { on = 1; print; next } }
    on && /add_opt\(/ { exit } on { print }' "$TMP/args.after")
  { grep -oE 'params\.[A-Za-z0-9_.]+' <<<"$block" | sed 's/^params\./params:/' || true
    grep -oE 'set_env\("[A-Z0-9_]+"' <<<"$block" | sed -E 's/set_env\("(.*)"/env:\1/' || true; } | sort -u
}

# says_words <row> <text>: whether the text uses one of the row's phrases,
# case-insensitive, at a word start.
says_words() {
  local lower phrase
  lower=$(tr '[:upper:]' '[:lower:]' <<<"$2" | tr '_/-' '   ')
  while IFS= read -r phrase; do
    [ -n "$phrase" ] || continue
    if grep -qE "(^|[^a-z0-9])$(pattern "$phrase")" <<<"$lower"; then return 0; fi
  done < <(row_list "$1" .upstream.phrases)
  return 1
}

# heading_row <heading>: the row one of whose headings the README heading
# starts with (a README heading carries a description after the name), or
# nothing.
heading_row() {
  local id h
  while IFS=$'\t' read -r id json; do
    while IFS= read -r h; do
      [ -n "$h" ] || continue
      if [[ $1 == "$h"* ]]; then echo "$id"; return; fi
    done < <(row_list "$id" .upstream.headings)
  done < <(rows)
}

# The row that names a path, or nothing.
path_row() {
  local id
  while IFS=$'\t' read -r id json; do
    if jq -e --arg p "$1" '[.upstream.paths[]] | index($p) != null' <<<"$json" >/dev/null; then echo "$id"; return; fi
  done < <(rows)
}

# --- match -----------------------------------------------------------------

# match_row <flag or route>: the row it belongs to, or nothing.
match_row() {
  local ids id json
  case $1 in
    /*) id_row "route:$1" ;;
    *)
      if [ -n "$ARGS" ]; then
        ids=$(flag_ids "$1")
        # shellcheck disable=SC2086
        [ -z "$ids" ] || id_row $ids
      else
        while IFS=$'\t' read -r id json; do
          if says_words "$id" "$1"; then echo "$id"; return; fi
        done < <(rows)
      fi ;;
  esac
}

if [ -n "$MATCH" ]; then
  # `rows` is read in process substitutions below, where its failure is lost.
  if ! rows > "$TMP/rows" || ! [ -s "$TMP/rows" ]; then
    echo "the $ENGINE rows of contracts/upstream/overlaps.json could not be read" >&2
    exit 1
  fi
  if [ -n "$ARGS" ] && ! fetch "$ARGS" "$CANDIDATE" "$TMP/args.after"; then
    echo "$ARGS at $CANDIDATE could not be read: $(head -1 "$TMP/gh.err")" >&2
    exit 1
  fi
  for name in "$@"; do
    printf '%s\t%s\n' "$name" "$(match_row "$name" || true)"
  done
  exit 0
fi

# --- the readings ----------------------------------------------------------

# One line per row: what moved near it. Collected first, printed by row.
declare -A NEAR=()
near() { NEAR[$1]+="- $2"$'\n'; }

tree "$CURRENT" "$TMP/tree.before" || unread "the tree at $CURRENT"
tree "$CANDIDATE" "$TMP/tree.after" || unread "the tree at $CANDIDATE"
fetch "$README" "$CURRENT" "$TMP/readme.before" || unread "$README at $CURRENT"
fetch "$README" "$CANDIDATE" "$TMP/readme.after" || unread "$README at $CANDIDATE"
if [ -n "$ARGS" ]; then
  fetch "$ARGS" "$CANDIDATE" "$TMP/args.after" || unread "$ARGS at $CANDIDATE"
fi
if [ "$ENGINE" = sd ]; then
  for side in before after; do
    from=$BEFORE
    [ "$side" = after ] && from=$AFTER
    if ! "$ROOT_DIR/scripts/engine_pin_body.sh" routes "$from/sd/routes.txt" > "$TMP/routes.$side" 2>/dev/null; then
      UNREAD+=("sd-server's routes: the recording $side the bump has no sd/routes.txt, or one that holds more than routes")
    fi
  done
else
  fetch "$ROUTES" "$CURRENT" "$TMP/routes.before" || unread "$ROUTES at $CURRENT"
  fetch "$ROUTES" "$CANDIDATE" "$TMP/routes.after" || unread "$ROUTES at $CANDIDATE"
fi

# 1. The option table's new and changed rows, attributed by identifier.
options_section() {
  [ -s "$TMP/readme.before" ] && [ -s "$TMP/readme.after" ] && [ -s "$TMP/args.after" ] || return 0
  local side
  for side in before after; do
    sed -n '/HELP_START/,/HELP_END/p' "$TMP/readme.$side" | grep -E '^\| `-' > "$TMP/options.$side" || true
  done
  comm -13 <(sort "$TMP/options.before") <(sort "$TMP/options.after") > "$TMP/options.new"
  [ -s "$TMP/options.new" ] || return 0
  local line flag ids hit changed with
  while IFS= read -r line; do
    flag=$(sed -E 's/^\| `([^`, ]+).*/\1/' <<<"$line")
    changed=""
    grep -qE "^\| ${TICK}${flag}([ ,\`])" "$TMP/options.before" && changed=" (text changed)"
    ids=$(flag_ids "$flag")
    with=""
    [ -n "$ids" ] && with=" ($(paste -sd, - <<<"$ids" | sed 's/,/, /g'))"
    hit=""
    if [ -n "$ids" ]; then
      # shellcheck disable=SC2046
      hit=$(id_row $(printf '%s\n' "$ids") || true)
    fi
    if [ -n "$hit" ]; then
      near "$hit" "$(code "$flag")$changed, a flag$with"
    else
      UNMATCHED+=("flag $(code "$flag")$changed$with")
    fi
  done < "$TMP/options.new"
}

# 2. Source files added directly under the server folder.
new_modules_section() {
  [ -s "$TMP/tree.before" ] && [ -s "$TMP/tree.after" ] || return 0
  comm -13 <(sort "$TMP/tree.before") <(sort "$TMP/tree.after") \
    | grep -E "^$SERVER/[^/]+\.(cpp|h|hpp)$" > "$TMP/modules.new" || true
  [ -s "$TMP/modules.new" ] || return 0
  local path hit
  while IFS= read -r path; do
    hit=$(path_row "$path" || true)
    if [ -n "$hit" ]; then near "$hit" "new module $(code "$path")"; else UNMATCHED+=("new module $(code "$path")"); fi
  done < "$TMP/modules.new"
}

# 3. Headings whose sections grew, by row. Each added line is placed by its
# line number in the after file, from the unified diff's hunks.
headings_section() {
  [ -s "$TMP/readme.before" ] && [ -s "$TMP/readme.after" ] || return 0
  diff -u "$TMP/readme.before" "$TMP/readme.after" \
    | awk '/^@@/ { split($3, a, /[,+]/); n = a[2]; next }
           /^\+\+\+/ || /^---/ { next }
           /^\+/ { print n; n++; next }
           /^-/ { next }
           { n++ }' > "$TMP/readme.added" || true
  [ -s "$TMP/readme.added" ] || return 0
  awk 'NR == FNR { added[$1] = 1; next }
       /^#{1,6} / { h = $0 }
       (FNR in added) && h != "" { count[h]++ }
       END { for (h in count) printf "%d\t%s\n", count[h], h }' \
    "$TMP/readme.added" "$TMP/readme.after" | sort -rn > "$TMP/headings.grown"
  [ -s "$TMP/headings.grown" ] || return 0
  local count heading hit
  while IFS=$'\t' read -r count heading; do
    [ -n "$heading" ] || continue
    hit=$(heading_row "$heading" || true)
    if [ -n "$hit" ]; then
      near "$hit" "$(code "$heading") +$count lines"
    elif [ "$count" -ge 5 ]; then
      UNMATCHED+=("$(code "$heading") +$count lines")
    fi
  done < "$TMP/headings.grown"
}

# 4. Routes that came or went, by the row whose `route:` identifier they
# start with; a gone route gglib asks is said outside the fold. A line of a
# list is a route, after its method where the list has one.
routes_section() {
  [ -s "$TMP/routes.before" ] && [ -s "$TMP/routes.after" ] || return 0
  local side
  for side in before after; do
    if [ "$ENGINE" = sd ]; then
      sort -u "$TMP/routes.$side" > "$TMP/routes.$side.list"
      continue
    fi
    { grep -oE 'ctx_http\.(get|post|ws|del|put) *\("[^"]+"' "$TMP/routes.$side" || true; } \
      | sed -E 's/ctx_http\.([a-z]+) *\("([^"]+)"/\1 \2/' | sort -u > "$TMP/routes.$side.list"
  done
  # The routes gglib asks llama-server: the recorder's endpoints, and the chat
  # route the recorder names as its own constant.
  local asked
  if [ "$ENGINE" = sd ]; then
    asked=$("$ROOT_DIR/scripts/check_sd_routes.py" --asked) || UNREAD+=("the routes gglib asks sd-server")
  else asked=$( { cut -f1 "$AFTER/llama/shape.txt" 2>/dev/null | grep '^/' | sed 's/ .*//'
             sed -nE 's/.*const CHAT: &str = "([^"]+)".*/\1/p' "$ROOT_DIR/crates/gglib-runtime/src/engine_contract_readings.rs"; } | sort -u || true)
  fi
  local line route hit
  while IFS= read -r line; do
    route=${line##* }
    [ -n "$route" ] || continue
    hit=$(id_row "route:$route" || true)
    if [ -n "$hit" ]; then near "$hit" "new route $(code "$line")"; else UNMATCHED+=("new route $(code "$line")"); fi
  done < <(comm -13 "$TMP/routes.before.list" "$TMP/routes.after.list")
  while IFS= read -r line; do
    route=${line##* }
    [ -n "$route" ] || continue
    if grep -qxF "$route" <<<"$asked"; then
      LOUD+=("**route $(code "$line") is gone at $CANDIDATE, and gglib asks it.**")
      continue
    fi
    hit=$(id_row "route:$route" || true)
    if [ -n "$hit" ]; then near "$hit" "route $(code "$line") is gone"; else UNMATCHED+=("route $(code "$line") is gone"); fi
  done < <(comm -23 "$TMP/routes.before.list" "$TMP/routes.after.list")
}

# 5. Commits touching a row's files whose subject uses a row's words.
commits_section() {
  local own since
  if ! own=$(gh api "repos/$REPO/commits/$CURRENT" --jq '.sha + " " + .commit.committer.date' 2> "$TMP/gh.err"); then
    unread "the commits since $CURRENT"
    return 0
  fi
  since=${own#* } own=${own%% *}
  : > "$TMP/commits"
  local id json path
  while IFS=$'\t' read -r id json; do
    while IFS= read -r path; do
      [ -n "$path" ] || continue
      if ! gh api --paginate "repos/$REPO/commits?sha=$CANDIDATE&path=${path%/}&since=$since&per_page=100" \
          --jq ".[] | select(.sha != \"$own\") | [\"$id\", .sha, (.commit.message | split(\"\n\")[0]), .html_url] | @tsv" \
          >> "$TMP/commits" 2> "$TMP/gh.err"; then
        unread "the commits touching $path"
        return 0
      fi
    done < <(row_list "$id" .upstream.paths)
  done < <(rows)
  [ -s "$TMP/commits" ] || return 0
  # Attribute: the subject uses one of the row's phrases (case-insensitive,
  # at a word start). A commit is named once per row; one named by no row
  # waits in the fold, once, with the rows whose files it touches.
  local sha subject url
  declare -A seen=() attributed=() touches=() subjects=() urls=()
  while IFS=$'\t' read -r id sha subject url; do
    [ -n "$sha" ] || continue
    [ -z "${seen[$id $sha]-}" ] || continue
    seen[$id $sha]=1
    subjects[$sha]=$subject urls[$sha]=$url
    touches[$sha]+="${touches[$sha]:+, }$id"
    if says_words "$id" "$subject"; then
      attributed[$sha]=1
      near "$id" "[$(code "${sha:0:9}")]($url) $(code "$subject")"
    fi
  done < "$TMP/commits"
  for sha in "${!subjects[@]}"; do
    [ -z "${attributed[$sha]-}" ] || continue
    UNMATCHED+=("[$(code "${sha:0:9}")](${urls[$sha]}) $(code "${subjects[$sha]}") (touches the files of ${touches[$sha]})")
  done
}

# 6. Plain readings a row names that changed.
readings_section() {
  local before=$BEFORE/llama/observed.json after=$AFTER/llama/observed.json
  [ -f "$before" ] && [ -f "$after" ] || return 0
  local id glob key was now
  while IFS=$'\t' read -r id json; do
    while IFS= read -r glob; do
      [ -n "$glob" ] || continue
      while IFS=$'\t' read -r key was now; do
        [ -n "$key" ] || continue
        near "$id" "reading $(code "$key"): $(code "$was") → $(code "$now")"
      done < <(jq -r --arg g "^$(sed 's/\./\\./g; s/\*/.*/g' <<<"$glob")\$" --slurpfile b "$before" '
        $b[0] as $b | to_entries[] | .key as $k | select($k | test($g))
        | select(($b | has($k) | not) or (($b[$k].value | tojson) != (.value.value | tojson)))
        | [$k, (if $b | has($k) then ($b[$k].value | tojson) else "absent" end), (.value.value | tojson)] | @tsv' "$after")
    done < <(row_list "$id" .readings)
  done < <(rows)
}

# 7. Paths and headings a row names that were there at the current pin and are
# not at the candidate.
staleness_section() {
  [ -s "$TMP/tree.before" ] && [ -s "$TMP/tree.after" ] || return 0
  local id path heading
  while IFS=$'\t' read -r id json; do
    while IFS= read -r path; do
      [ -n "$path" ] || continue
      if grep -qE "^${path%/}(/|$)" "$TMP/tree.before" && ! grep -qE "^${path%/}(/|$)" "$TMP/tree.after"; then
        near "$id" "**$(code "$path") is not at $CANDIDATE**: the row names a path upstream moved or dropped"
      fi
    done < <(row_list "$id" .upstream.paths)
    if [ -s "$TMP/readme.before" ] && [ -s "$TMP/readme.after" ]; then
      while IFS= read -r heading; do
        [ -n "$heading" ] || continue
        if has_heading "$heading" "$TMP/readme.before" && ! has_heading "$heading" "$TMP/readme.after"; then
          near "$id" "**heading $(code "$heading") is not in $README at $CANDIDATE**"
        fi
      done < <(row_list "$id" .upstream.headings)
    fi
  done < <(rows)
}

has_heading() { awk -v h="$1" 'index($0, h) == 1 { found = 1 } END { exit !found }' "$2"; }

options_section
new_modules_section
headings_section
routes_section
commits_section
readings_section
staleness_section

# --- the section -----------------------------------------------------------

printf '### Upstream work near gglib'"'"'s own features\n\n'
if [ "${#LOUD[@]}" -gt 0 ]; then
  printf -- '- %s\n' "${LOUD[@]}"
  printf '\n'
fi
any=0
while IFS=$'\t' read -r id json; do
  [ -n "${NEAR[$id]-}" ] || continue
  any=1
  printf '%s\n%s\n' "$(label "$id")" "${NEAR[$id]}"
done < <(rows)
if [ "$any" -eq 0 ]; then
  printf 'Nothing in %s from %s to %s landed near a row of `contracts/upstream/overlaps.json`.\n\n' "$PRODUCT" "$CURRENT" "$CANDIDATE"
fi
if [ "${#UNMATCHED[@]}" -gt 0 ]; then
  printf '<details><summary>%s things that came and matched no row</summary>\n\n' "${#UNMATCHED[@]}"
  printf -- '- %s\n' "${UNMATCHED[@]}"
  printf '\n</details>\n\n'
fi
if [ "${#UNREAD[@]}" -gt 0 ]; then
  printf 'Not read, so not compared: %s.\n\n' "$(printf '%s; ' "${UNREAD[@]}" | sed 's/; $//')"
fi
