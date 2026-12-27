#!/usr/bin/env bash
# Write the body of an engine pin pull request to stdout.
#
#   engine_pin_body.sh <llama|sd> <current> <candidate> <before> <after> <recorder> <run url> [<in-process>]
#   engine_pin_body.sh flags <help file>
#   engine_pin_body.sh routes <routes file>
#   engine_pin_body.sh self-test
#
# <before> and <after> are folders laid out as contracts/upstream: the one
# committed on the default branch, and the one the recorder just wrote at the
# candidate. <recorder> is `ok`, or why the recorder did not run. On a
# llama.cpp bump <in-process> says the same of the in-process engine's
# recording into llama-inproc/; without it the body says nothing of it.
# ENGINE_PIN_ASKED, when it is not empty, says the run was asked for this
# release by name, and the body says what that skipped. The
# Engine pins workflow (.github/workflows/engine-pins.yml) calls it;
# CONTRIBUTING.md's "The engine pins" says what a reader does with the body.
#
# A llama.cpp body leads with the ADR readings that moved: each reading in the
# new observed.json that an ADR's criterion names and that differs from its
# entry in approvals.json, with the criterion as observed.json quotes it,
# checked against the ADR file, after one line for each tool question the
# engine refused, as check_adr_readings.sh knows one. Then one line of what
# else the recording saw, with every flag of `--help` (help.txt) and every
# route the server's Linux build holds as text (routes.txt) that came or went
# by name, the tier-3 probes (contracts/upstream/llama/tier3/), what upstream
# did near each gglib feature contracts/upstream/overlaps.json names
# (engine_pin_overlaps.sh), and the upstream commits in the range that touch a
# file an ADR in docs/adr/ cites, read with `gh api`. Every body has the
# trial's box: the engine tried on the owner's machine, which the Engine trial
# workflow ticks when it records the owner's `/tried` comment. A
# stable-diffusion.cpp body has no tier 3; its commit list also
# covers sd-server's folder, examples/server/, less its frontend, which no ADR
# cites by file. Nothing in it fails: a part that cannot be read says so.
# `flags` prints the first flag of each option a recorded `--help` lists, one
# per line: the one reading of a help text's flags, which scripts/engine_trial.py
# and scripts/record_trial.sh ask for too. `routes` prints a routes.txt, and
# fails when it is missing or empty, holds a NUL byte, or has a line that is
# not a route: what a list says reaches a pull request, and a recording job's
# list is not trusted to hold routes. engine_pin_overlaps.sh and
# record_trial.sh read theirs with it.
# `self-test`, which `make enforce` runs, holds the readings' part of the body
# and the flags and routes in its recorded line to planted trees.
#
# Backticks in the printf formats below are Markdown, not command substitution.
# shellcheck disable=SC2016

set -euo pipefail

# The first flag of each option a --help lists: a line indented eight spaces
# or fewer whose first word is a flag, as pinned_engines_tests.rs reads it.
options() {
  [ -f "$1" ] || { : > "$2"; return; }
  awk '{ match($0, /^ */) } RLENGTH <= 8 && $1 ~ /^--?[A-Za-z0-9]/ { sub(/,$/, "", $1); print $1 }' "$1" > "$2"
}

if [ "${1-}" = flags ]; then
  [ $# -eq 2 ] && [ -f "$2" ] || { sed -n '5p' "$0" | sed 's/^# *//' >&2; exit 2; }
  options "$2" /dev/stdout
  exit 0
fi

# A route: a path of the characters a URL's path and its parameters have.
ROUTE='^/[A-Za-z0-9_.{}:/-]{0,199}$'

listed_routes() {
  [ -s "$1" ] && tr -d '\0' < "$1" | cmp -s - "$1" || return 1
  ! LC_ALL=C grep -qvE "$ROUTE" "$1" || return 1
  cat "$1"
}

if [ "${1-}" = routes ]; then
  [ $# -eq 2 ] || { sed -n '6p' "$0" | sed 's/^# *//' >&2; exit 2; }
  listed_routes "$2" || { echo "$2 is missing or empty, or holds a line that is not a route" >&2; exit 1; }
  exit 0
fi

[ "$*" != self-test ] || set -- llama b1 b2 '' '' ok self-test
[ $# -eq 7 ] || [ $# -eq 8 ] || { sed -n '4p' "$0" | sed 's/^# *//' >&2; exit 2; }
ENGINE=$1 CURRENT=$2 CANDIDATE=$3 BEFORE=$4 AFTER=$5 RECORDER=$6 RUN_URL=$7 INPROC=${8-}
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TICK='`'

# CITED matches an upstream path an ADR cites, with at most one character
# before it that is not part of a path. SERVER is the engine's server folder,
# read whole beside the cited files, or empty.
case $ENGINE in
  llama) CONSTANT=PINNED_LLAMA_RELEASE PRODUCT=llama.cpp REPO=ggml-org/llama.cpp
         CITED='(tools/server|tools/mtmd|common)/[A-Za-z0-9_./-]+\.(cpp|h|hpp)' SERVER='' ;;
  sd)    CONSTANT=PINNED_SD_RELEASE PRODUCT=stable-diffusion.cpp REPO=leejet/stable-diffusion.cpp
         CITED='(^|[^A-Za-z0-9_/])src/[A-Za-z0-9_./-]+\.(cpp|h|hpp)' SERVER='examples/server' ;;
  *) echo "engine must be llama or sd, not $ENGINE" >&2; exit 2 ;;
esac

# `name` for each value, its own backticks removed, the first $2 of them, or
# all without it.
names() {
  local count most=${2:-}
  count=$(grep -c . <<<"$1" || true)
  head -n "${most:-$count}" <<<"$1" | tr -d "$TICK" | sed "s/.*/$TICK&$TICK/" | paste -sd, - | sed 's/,/, /g' \
    | { read -r list; [ "$count" -gt "${most:-$count}" ] && list="$list, …"; echo "$list"; }
}

# "1 thing", "2 things".
plural() {
  if [ "$1" = 1 ]; then echo "1 $2"; else echo "$1 ${2}s"; fi
}

# "+2 (`a`, `b`) −0", or "unchanged", from the lines of two files, with the
# first $3 names of each, or all without it.
delta() {
  local added removed out=""
  added=$(comm -13 <(sort -u "$1") <(sort -u "$2"))
  removed=$(comm -23 <(sort -u "$1") <(sort -u "$2"))
  [ -z "$added$removed" ] && { echo unchanged; return; }
  out="+$(grep -c . <<<"$added" || true)"
  [ -n "$added" ] && out="$out ($(names "$added" "${3-}"))"
  out="$out −$(grep -c . <<<"$removed" || true)"
  [ -n "$removed" ] && out="$out ($(names "$removed" "${3-}"))"
  echo "$out"
}

TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT

# The key paths shape.txt lists under the endpoints matching $3.
keys() {
  if [ -f "$1" ]; then awk -F'\t' -v e="$3" '$1 ~ e { print $2 }' "$1"; fi | sort -u > "$2"
}

# --- the ADR readings that moved -------------------------------------------

# The tool questions the engine refused, as entries, and `asked`, the question
# a reading is of: jq, over observed.json.
REFUSED='def asked: sub("\\.[^.]+$"; "");
  [ to_entries[] | select(.key | test("^(auto|required|none)_grammar\\..+\\.status$"))
    | select(.value.adr == null and .value.value != 200) ]'

# One line per question refused.
refused_questions() {
  jq -r "$REFUSED"' | .[] | "`\(.key)` is `\(.value.value | tojson)`"' "$AFTER/llama/observed.json"
}

# One line per moved reading: adr, criterion, if_moved, reading, approved, now.
# A reading approvals.json names that the recording no longer has is "gone",
# and is left out when its own tool question was refused.
# Two lists are shown by their counts and what came and went, not whole.
moved_readings() {
  local observed=$AFTER/llama/observed.json approvals=$AFTER/llama/approvals.json
  local before=$BEFORE/llama/observed.json
  [ -f "$before" ] || before=$observed
  jq -r --slurpfile a "$approvals" --slurpfile b "$before" '
    ($a[0]) as $a | ($b[0]) as $b
    | '"$REFUSED"' as $refused
    | (with_entries(select(.value.adr != null))) as $named
    | def shown($old; $new):
        if ($old | type) == "array" and ($new | type) == "array" then
          ["\($old | length)",
           "\($new | length) (\(([($new - $old)[] | "+`\(.)`"] + [($old - $new)[] | "−`\(.)`"]) | join(", ")))"]
        else [($old | tojson), ($new | tojson)] end;
    ( $named | to_entries[] | .key as $k
        | select(($a | has($k) | not) or $a[$k].approved != .value.value)
        | (if $a | has($k) then shown($a[$k].approved; .value.value)
           else ["no approval", (.value.value | tojson)] end) as $pair
        | [.value.adr, .value.criterion, .value.if_moved, $k, $pair[0], $pair[1]] ),
      ( $a | keys[] | . as $k | select($named | has($k) | not)
        | select(any($refused[]; (.key | asked) == ($k | asked)) | not)
        | ($b[$k] // {}) as $o
        | [($o.adr // "?"), ($o.criterion // ""), ($o.if_moved // ""), $k,
           ($a[$k].approved | tojson), "gone, remove its entry"] )
    | @tsv' "$observed"
}

# The ADR file for a number, and whether it still holds the quote.
adr_names() {
  local adr=$1 quote=$2 docs doc
  docs=("$ROOT_DIR"/docs/adr/"$adr"-*.md)
  doc=${docs[0]}
  if [ -f "$doc" ] && [ "$(jq -n --rawfile doc "$doc" --arg q "$quote" '
      def norm: gsub("(?m)^[ \t]*>[ \t]?"; "") | gsub("\\s+"; " ") | gsub("~~.*?~~"; "") | gsub("\\s+"; " ");
      ($doc | norm) | contains($q | norm)')" = true ]; then
    printf 'ADR %s: "%s"' "$adr" "$quote"
  else
    printf 'ADR %s (its quote is no longer in docs/adr/%s-…)' "$adr" "$adr"
  fi
}

readings_section() {
  local rows criteria count lines refused
  refused=$(refused_questions)
  while IFS= read -r lines; do
    [ -n "$lines" ] || continue
    printf '**%s: the engine refused the recorder'"'"'s question.** Fix what the recorder sends and record again; what it could not read is not in this body, and keeps its approval.\n\n' "$lines"
  done <<<"$refused"
  rows=$(moved_readings)
  if [ -z "$rows" ]; then
    [ -z "$refused" ] || return 0
    printf '**Nothing an ADR watches moved.**\n\n'
    return
  fi
  count=$(grep -c . <<<"$rows")
  criteria=$(cut -f1,2 <<<"$rows" | sort -u | grep -c .)
  local noun="criterion" it="it is"
  [ "$criteria" -gt 1 ] && noun="criteria"
  [ "$count" -gt 1 ] && it="they are"
  local extra=""
  [ "$count" -gt "$criteria" ] && extra=" ($count readings)"
  printf '**%s ADR %s moved%s. This PR is red until %s approved.**\n' "$criteria" "$noun" "$extra" "$it"
  # One bullet per criterion, its readings first, and the criterion's own
  # if_moved: the new recording's, or the last one's when every reading of it
  # is gone, which come after the others. A reading neither names has none.
  while IFS=$'\t' read -r adr criterion; do
    lines=$(awk -F'\t' -v a="$adr" -v c="$criterion" -v t="$TICK" '
      $1 == a && $2 == c { printf "%s%s%s%s: %s → %s", sep, t, $4, t, $5, $6; sep = "; "; if (m == "") m = $3 }
      END { printf "\t%s", m }' <<<"$rows")
    local readings=${lines%%$'\t'*} if_moved=${lines#*$'\t'}
    printf -- '- %s. %s%s. Approve with a `/approve <reading> <note>` comment on this PR.\n' \
      "$readings" "$(adr_names "$adr" "$criterion")" "${if_moved:+ → $if_moved}"
  done < <(cut -f1,2 <<<"$rows" | sort -u)
  echo
}

# --- what else the recording saw -------------------------------------------

# The routes that came and went, from the recorded lists: every one by name.
routes_delta() {
  local before=$BEFORE/$ENGINE/routes.txt after=$AFTER/$ENGINE/routes.txt
  if [ ! -s "$after" ]; then
    echo 'routes not recorded'
  elif ! listed_routes "$after" > /dev/null; then
    echo '**routes not shown: the recorded list holds a line that is not a route**'
  elif ! listed_routes "$before" > /dev/null; then
    echo "routes not compared, since the last recording has no list of them ($(grep -c . "$after") now)"
  else
    echo "routes the Linux build holds as text $(delta "$before" "$after")"
  fi
}

recorded_line() {
  local side
  if [ "$ENGINE" = sd ]; then
    options "$BEFORE/sd/help.txt" "$TMP/sd.before"; options "$AFTER/sd/help.txt" "$TMP/sd.after"
    printf 'Recorded on %s: sd-server `--help` options %s; %s.\n\n' \
      "$CANDIDATE" "$(delta "$TMP/sd.before" "$TMP/sd.after")" "$(routes_delta)"
    return
  fi
  for side in before after; do
    local dir=$BEFORE; [ $side = after ] && dir=$AFTER
    options "$dir/llama/help.txt" "$TMP/help.$side"
    keys "$dir/llama/shape.txt" "$TMP/props.$side" '^/props$'
    keys "$dir/llama/shape.txt" "$TMP/slots.$side" '^/slots'
    if [ -f "$dir/llama/shape.txt" ]; then cat "$dir/llama/shape.txt"; fi > "$TMP/shape.$side"
    jq -r 'to_entries[] | select(.value.adr == null) | "\(.key)\t\(.value.value | tojson)"' \
      "$dir/llama/observed.json" 2>/dev/null > "$TMP/plain.$side" || : > "$TMP/plain.$side"
  done
  local shape others
  shape=$(comm -3 <(sort "$TMP/shape.before") <(sort "$TMP/shape.after") | grep -c . || true)
  others=$(comm -3 <(sort "$TMP/plain.before") <(sort "$TMP/plain.after") | sed 's/^\t//' | cut -f1 | sort -u)
  printf 'Recorded on %s: `--help` options %s; %s; `/props` keys %s; `/slots` keys %s; %s' \
    "$CANDIDATE" "$(delta "$TMP/help.before" "$TMP/help.after")" "$(routes_delta)" \
    "$(delta "$TMP/props.before" "$TMP/props.after" 5)" "$(delta "$TMP/slots.before" "$TMP/slots.after" 5)" \
    "$(plural "$shape" "shape.txt line") changed"
  if [ -n "$others" ]; then
    printf '; %s no ADR names changed (%s)' "$(plural "$(grep -c . <<<"$others")" reading)" "$(names "$others" 5)"
  fi
  printf '.\n\n'
}

# --- tier 3 ----------------------------------------------------------------

tier3_line() {
  local now=$AFTER/llama/tier3/readings.json was=$BEFORE/llama/tier3/readings.json
  if [ ! -f "$now" ]; then
    printf 'Qwen3.5-0.8B: the tier-3 probes wrote no readings.\n\n'
    return
  fi
  [ -f "$was" ] || was=/dev/null
  jq -rn --slurpfile now "$now" --rawfile was "$was" '
    ($now[0]) as $n | (try ($was | fromjson) catch null) as $w
    | def word: if . == true then "yes" elif . == false then "no" else "not run" end;
      def why($p): if $p.value == true then "" else ", `\($p.reason // "no reason given" | gsub("`"; ""))`" end;
      [["tool_call_native", "tool call native"], ["tool_call_parsed", "tool call parsed"],
       ["reasoning_split", "reasoning split"],
       ["image_in_tool_message_answered", "image in tool message answered"],
       ["thinking_off_by_budget_alone", "thinking off by the budget alone"],
       ["thinking_off_as_gglib_sends_it", "thinking off as gglib sends it"]] as $probes
    | ($n.model // "the model" | sub("-Q[0-9].*$"; "") | sub("\\.gguf$"; "")) as $model
    | if $w != null and all($probes[]; $n[.[0]].value == $w[.[0]].value) then
        "\($model): \([$probes[] | .[1]] | join(", ")): unchanged"
        + ([$probes[] | select($n[.[0]].value != true) | "\(.[1]): \($n[.[0]].value | word)\(why($n[.[0]]))"]
           | if length > 0 then "; \(join("; "))" else "" end) + "."
      else
        "\($model)\(if $w == null then " (first reading)" else "" end): "
        + ([$probes[] | .[0] as $k | $n[$k] as $p
            | "\(.[1]): \(if $w != null and $w[$k].value != $p.value then "\($w[$k].value | word) → " else "" end)\($p.value | word)\(why($p))"]
           | join("; ")) + "."
      end'
  echo
}

# --- the in-process engine -------------------------------------------------

# Why llama-inproc/ was not recorded, at the top of the body.
inproc_failed() {
  if [ -n "$INPROC" ] && [ "$INPROC" != ok ]; then
    printf '**The in-process engine was not recorded (`%s`): `contracts/upstream/llama-inproc/` is still the last pin'"'"'s, so `Test (Rust)` is red until someone runs `make record-upstream-inproc` on a Mac.**\n\n' "${INPROC//\`/}"
  fi
}

# What the in-process recording says of itself against llama-server's.
inproc_line() {
  [ "$INPROC" = ok ] || return 0
  jq -r --arg c "$CANDIDATE" '
    [to_entries[] | select(.key | startswith("template_parity.")) | .value.value] as $p
    | "The in-process engine, recorded on \($c): \([$p[] | select(. == true)] | length) of \($p | length) dateless templates render as llama-server renders them, and tinygemma3 streams \(if .["greedy_parity.tinygemma3"].value == true then "the same" else "**another**" end) greedy reply."' \
    "$AFTER/llama-inproc/observed.json" 2>/dev/null || echo 'The in-process engine wrote no readings.'
  echo
}

# --- upstream commits that touch a file an ADR cites, or the server --------

# The files an ADR cites, one per line, and the server folder when there is
# one; a cited file under that folder is covered by it.
cited_paths() {
  local paths
  paths=$(grep -ohE "$CITED" "$ROOT_DIR"/docs/adr/*.md | sed -E 's|^[^A-Za-z0-9_/]||' | sort -u | head -40)
  if [ -n "$SERVER" ]; then
    paths=$(grep -v "^$SERVER/" <<<"$paths"; echo "$SERVER")
  fi
  grep . <<<"$paths" || true
}

# Whether a commit changes a file of the server folder outside its frontend:
# a folder is asked whole, and `sync: update frontend` would otherwise fill
# the list. Returns 2 when the commit could not be read.
touches_server_code() {
  local answer
  answer=$(gh api "repos/$REPO/commits/$1" \
    --jq "[.files[].filename | select(startswith(\"$SERVER/\") and (test(\"^$SERVER/(frontend|webui)(/|$)\") | not))] | length > 0" \
    2> "$TMP/gh.err") || return 2
  [ "$answer" = true ]
}

commits_section() {
  local paths since list
  paths=$(cited_paths)
  if [ -z "$paths" ]; then return; fi
  local own
  if ! own=$(gh api "repos/$REPO/commits/$CURRENT" --jq '.sha + " " + .commit.committer.date' 2> "$TMP/gh.err"); then
    printf 'The %s commits that touch files the ADRs cite were not read: %s\n\n' "$PRODUCT" "$(head -1 "$TMP/gh.err")"
    return
  fi
  since=${own#* } own=${own%% *}
  : > "$TMP/commits"
  local what rc
  while read -r path; do
    what="files the ADRs cite"
    [ -n "$SERVER" ] && [ "$path" = "$SERVER" ] && what="$SERVER/"
    if ! gh api --paginate "repos/$REPO/commits?sha=$CANDIDATE&path=$path&since=$since&per_page=100" \
        --jq ".[] | [.commit.committer.date, .sha, (.commit.message | split(\"\n\")[0]), .html_url, \"$path\"] | @tsv" \
        > "$TMP/commits.path" 2> "$TMP/gh.err"; then
      printf 'The %s commits that touch %s were not read: %s\n\n' "$PRODUCT" "$what" "$(head -1 "$TMP/gh.err")"
      return
    fi
    if [ -n "$SERVER" ] && [ "$path" = "$SERVER" ]; then
      : > "$TMP/commits.server"
      while IFS=$'\t' read -r date sha rest; do
        [ -n "$sha" ] || continue
        rc=0
        touches_server_code "$sha" || rc=$?
        case $rc in
          0) printf '%s\t%s\t%s\n' "$date" "$sha" "$rest" >> "$TMP/commits.server" ;;
          2) printf 'The %s commits that touch %s were not read: %s\n\n' "$PRODUCT" "$what" "$(head -1 "$TMP/gh.err")"
             return ;;
        esac
      done < "$TMP/commits.path"
      mv "$TMP/commits.server" "$TMP/commits.path"
    fi
    cat "$TMP/commits.path" >> "$TMP/commits"
  done <<<"$paths"
  # One line per commit, newest first, with every cited file it touches. A
  # subject goes in a code span with its #N made plain, so the body neither
  # links nor closes anything in this repository.
  list=$(sort -r "$TMP/commits" \
    | awk -F'\t' -v t="$TICK" '
        !($2 in seen) { seen[$2] = 1; order[++n] = $2; subj[$2] = $3; url[$2] = $4 }
        { files[$2] = files[$2] (files[$2] ? ", " : "") t $5 t }
        END { for (i = 1; i <= n; i++) { s = order[i]; m = subj[s]; gsub(/`/, "", m)
              printf "- [%s%s%s](%s) %s%s%s (%s)\n", t, substr(s, 1, 9), t, url[s], t, m, t, files[s] } }' \
    | sed -E "s/(^|[^A-Za-z0-9_.\/-])#([0-9]+)/\1${REPO#*/}#\2/g")
  # The range starts after the current pin, which `since` includes.
  list=$(grep -v "/commit/$own)" <<<"$list" || true)
  local count
  count=$(grep -c . <<<"$list" || true)
  what="files the ADRs cite"
  [ -n "$SERVER" ] && what="files the ADRs cite or $SERVER/"
  if [ "$count" -eq 0 ]; then
    printf 'No %s commit from %s to %s touches %s.\n\n' "$PRODUCT" "$CURRENT" "$CANDIDATE" "$what"
    return
  fi
  printf '<details><summary>%s %s commits touch %s</summary>\n\n' "$count" "$PRODUCT" "$what"
  head -50 <<<"$list"
  [ "$count" -gt 50 ] && printf -- '- … and %s more\n' $((count - 50))
  printf '\n</details>\n\n'
}

# --- self-test -------------------------------------------------------------

# reads <name> [<section>]: the section, or readings_section, prints what
# stdin holds, byte for byte.
reads() {
  local want got
  want=$(cat)
  got=$("${2:-readings_section}")
  [ "$got" = "$want" ] && return 0
  echo "❌ engine_pin_body.sh self-test: $1:"
  diff <(printf '%s\n' "$want") <(printf '%s\n' "$got") | sed 's/^/     /'
  return 1
}

selftest() {
  local status=0
  ROOT_DIR=$TMP BEFORE=$TMP/before AFTER=$TMP/after
  mkdir -p "$TMP/docs/adr" "$BEFORE/llama" "$AFTER/llama"
  printf 'One quoted. Two quoted.\n' > "$TMP/docs/adr/0099-selftest.md"
  local now=$AFTER/llama/observed.json approved=$AFTER/llama/approvals.json

  # A refused question alone, which no approval names.
  echo '{}' | tee "$BEFORE/llama/observed.json" > "$approved"
  echo '{"none_grammar.Qwen-Qwen3.5-4B.status": {"value": 400}}' > "$now"
  reads 'a refused question alone' <<'BODY' || status=1
**`none_grammar.Qwen-Qwen3.5-4B.status` is `400`: the engine refused the recorder's question.** Fix what the recorder sends and record again; what it could not read is not in this body, and keeps its approval.
BODY

  # Nothing refused, nothing moved.
  echo '{"auto_grammar.t.status": {"value": 200}, "over_context.status": {"value": 400}}' > "$now"
  reads 'nothing refused, nothing moved' <<'BODY' || status=1
**Nothing an ADR watches moved.**
BODY

  # Refused, moved and gone under one criterion; a template whose name another
  # starts with, refused and not; an ADR-named status at 400 whose other readings are gone.
  jq -n '
    def r($c): {value: true, adr: "0099", criterion: "\($c) quoted.", if_moved: "act on \($c), as before"};
    { "auto_grammar.Qwen-Qwen3.5-4B.grammar": r("One"), "auto_grammar.Qwen-Qwen3.grammar": r("One"),
      "auto_grammar.Qwen-Qwen3.5-4B-long.grammar": r("One"), "required_grammar.t.grammar": r("One"),
      "toolless.t.auto.status": r("Two"), "toolless.t.auto.tool_calls": r("Two") }' > "$BEFORE/llama/observed.json"
  jq -n '
    def r($v; $c): {value: $v, adr: "0099", criterion: "\($c) quoted.", if_moved: "act on \($c)"};
    { "auto_grammar.Qwen-Qwen3.5-4B.status": {value: 400}, "auto_grammar.Qwen-Qwen3.status": {value: 200},
      "none_grammar.t.status": {value: false}, "none_grammar.u.status": {value: "200"},
      "required_grammar.u.status": {value: 400}, "other_grammar.t.status": {value: 400}, "required_grammar.named.status": r(400; "One"),
      "required_grammar.t.status": {value: 200}, "required_grammar.t.grammar": r(false; "One"),
      "over_context.status": {value: 400}, "toolless.t.auto.status": r(400; "Two") }' > "$now"
  jq -n '
    reduce ("auto_grammar.Qwen-Qwen3.5-4B.grammar", "auto_grammar.Qwen-Qwen3.grammar",
        "auto_grammar.Qwen-Qwen3.5-4B-long.grammar", "required_grammar.t.grammar", "toolless.t.auto.status", "toolless.t.auto.tool_calls") as $k
      ({"required_grammar.named.status": {approved: 400}}; .[$k] = {approved: true})' > "$approved"
  reads 'refused, moved and gone' <<'BODY' || status=1
**`auto_grammar.Qwen-Qwen3.5-4B.status` is `400`: the engine refused the recorder's question.** Fix what the recorder sends and record again; what it could not read is not in this body, and keeps its approval.

**`none_grammar.t.status` is `false`: the engine refused the recorder's question.** Fix what the recorder sends and record again; what it could not read is not in this body, and keeps its approval.

**`none_grammar.u.status` is `"200"`: the engine refused the recorder's question.** Fix what the recorder sends and record again; what it could not read is not in this body, and keeps its approval.

**`required_grammar.u.status` is `400`: the engine refused the recorder's question.** Fix what the recorder sends and record again; what it could not read is not in this body, and keeps its approval.

**2 ADR criteria moved (5 readings). This PR is red until they are approved.**
- `required_grammar.t.grammar`: true → false; `auto_grammar.Qwen-Qwen3.5-4B-long.grammar`: true → gone, remove its entry; `auto_grammar.Qwen-Qwen3.grammar`: true → gone, remove its entry. ADR 0099: "One quoted." → act on One. Approve with a `/approve <reading> <note>` comment on this PR.
- `toolless.t.auto.status`: true → 400; `toolless.t.auto.tool_calls`: true → gone, remove its entry. ADR 0099: "Two quoted." → act on Two. Approve with a `/approve <reading> <note>` comment on this PR.
BODY

  # Every reading of a criterion gone: the last recording says what to do.
  jq -n '{"auto_grammar.Qwen-Qwen3.grammar": {approved: true}}' > "$approved"
  echo '{}' > "$now"
  reads 'gone alone' <<'BODY' || status=1
**1 ADR criterion moved. This PR is red until it is approved.**
- `auto_grammar.Qwen-Qwen3.grammar`: true → gone, remove its entry. ADR 0099: "One quoted." → act on One, as before. Approve with a `/approve <reading> <note>` comment on this PR.
BODY

  # Gone, and the last recording did not have it either.
  echo '{"unknown": {"approved": 1}}' > "$approved"
  reads 'gone before' <<'BODY' || status=1
**1 ADR criterion moved. This PR is red until it is approved.**
- `unknown`: 1 → gone, remove its entry. ADR ? (its quote is no longer in docs/adr/?-…). Approve with a `/approve <reading> <note>` comment on this PR.
BODY

  # Every flag and route is named, past five, for either engine; other keys are cut at five.
  local side engine
  echo '{}' | tee "$BEFORE/llama/observed.json" > "$now"
  CANDIDATE=b2
  for side in "$BEFORE" "$AFTER"; do
    for engine in llama sd; do
      mkdir -p "$side/$engine"
      printf '  --port N  a port\n' > "$side/$engine/help.txt"
      printf '/v1/models\n' > "$side/$engine/routes.txt"
    done
    printf '/props\tkept\tnumber\n' > "$side/llama/shape.txt"
  done
  for engine in llama sd; do
    printf '  --old  gone\n' >> "$BEFORE/$engine/help.txt"
    printf '/old\n' >> "$BEFORE/$engine/routes.txt"
    printf '  --%s  new\n' a b c d e f >> "$AFTER/$engine/help.txt"
    printf '/%s\n' a b c d e 'jobs/{id}' >> "$AFTER/$engine/routes.txt"
  done
  printf '/props\t%s\tnumber\n' a b c d e f >> "$AFTER/llama/shape.txt"
  ENGINE=sd
  reads 'an sd-server that gained six flags and six routes' recorded_line <<'BODY' || status=1
Recorded on b2: sd-server `--help` options +6 (`--a`, `--b`, `--c`, `--d`, `--e`, `--f`) −1 (`--old`); routes the Linux build holds as text +6 (`/a`, `/b`, `/c`, `/d`, `/e`, `/jobs/{id}`) −1 (`/old`).
BODY
  ENGINE=llama
  reads 'a llama-server that gained six flags and six routes' recorded_line <<'BODY' || status=1
Recorded on b2: `--help` options +6 (`--a`, `--b`, `--c`, `--d`, `--e`, `--f`) −1 (`--old`); routes the Linux build holds as text +6 (`/a`, `/b`, `/c`, `/d`, `/e`, `/jobs/{id}`) −1 (`/old`); `/props` keys +6 (`a`, `b`, `c`, `d`, `e`, …) −0; `/slots` keys unchanged; 6 shape.txt lines changed.
BODY
  ENGINE=sd
  cp "$BEFORE/sd/help.txt" "$AFTER/sd/help.txt"
  # A list from the recording job that holds more than routes is not quoted,
  # and a backtick in a flag does not end its code span.
  local planted
  cp "$AFTER/sd/routes.txt" "$TMP/routes.good"
  for planted in '/a`b @mmogr [x](http://e) #1' '/a @mmogr' 'v1/models' '/a\0b'; do
    { cat "$TMP/routes.good"; printf '%b\n' "$planted"; } > "$AFTER/sd/routes.txt"
    reads "a list of routes that holds $planted" recorded_line <<'BODY' || status=1
Recorded on b2: sd-server `--help` options unchanged; **routes not shown: the recorded list holds a line that is not a route**.
BODY
  done
  cp "$TMP/routes.good" "$AFTER/sd/routes.txt"
  printf '  --g`@mmogr`  new\n' >> "$AFTER/sd/help.txt"
  reads 'a flag that holds backticks' recorded_line <<'BODY' || status=1
Recorded on b2: sd-server `--help` options +1 (`--g@mmogr`) −0; routes the Linux build holds as text +6 (`/a`, `/b`, `/c`, `/d`, `/e`, `/jobs/{id}`) −1 (`/old`).
BODY
  cp "$BEFORE/sd/help.txt" "$AFTER/sd/help.txt"
  rm "$BEFORE/sd/routes.txt"
  reads 'a first list of routes' recorded_line <<'BODY' || status=1
Recorded on b2: sd-server `--help` options unchanged; routes not compared, since the last recording has no list of them (7 now).
BODY
  rm "$AFTER/sd/routes.txt"
  reads 'no list of routes' recorded_line <<'BODY' || status=1
Recorded on b2: sd-server `--help` options unchanged; routes not recorded.
BODY
  return "$status"
}

if [ "$RUN_URL" = self-test ]; then
  selftest || exit 1
  echo 'engine_pin_body.sh: the self-test passed.'
  exit 0
fi

# --- the body --------------------------------------------------------------

printf 'Moves %s from %s to %s: https://github.com/%s/compare/%s...%s\n\n' \
  "$TICK$CONSTANT$TICK" "$TICK$CURRENT$TICK" "$TICK$CANDIDATE$TICK" "$REPO" "$CURRENT" "$CANDIDATE"

if [ -n "${ENGINE_PIN_ASKED:-}" ]; then
  printf '**Asked for by name**, so it was not held to the rules a weekly candidate is: three days old%s. It was published %s.\n\n' \
    "$([ "$ENGINE" != llama ] || printf ', and named by a `v*` release')" \
    "$(gh release view "$CANDIDATE" -R "$REPO" --json publishedAt -q .publishedAt 2>/dev/null || echo 'at a time that could not be read')"
fi

# Reasons come from logs and probes: in a code span, nothing in them links
# or mentions anyone.
if [ "$RECORDER" != ok ]; then
  printf '**The recorder did not run (`%s`); "Compare with contracts/upstream" is red until someone records.**\n\n' "${RECORDER//\`/}"
fi
inproc_failed
# Every bump records llama-server again, so an sd bump reads the ADR
# readings too, before its picture.
if [ "$RECORDER" = ok ]; then
  readings_section
fi
# The one step CI cannot do. engine-trial.yml ticks this line by its first
# words, `- [ ] Try `, for the reader; `Test (Rust)` reads the record.
printf -- '- [ ] Try %s on your own machine before merging: `make engine-trial PR=<this number>` runs the trial, then `make engine-trial-approve PR=<this number>`. `Test (Rust)` is red until the trial is recorded.\n\n' "$TICK$CANDIDATE$TICK"
if [ "$RECORDER" = ok ]; then
  recorded_line
fi
inproc_line
if [ "$ENGINE" = llama ]; then
  tier3_line
fi
# What upstream did near each feature contracts/upstream/overlaps.json names,
# then every commit touching a file an ADR cites.
"$ROOT_DIR/scripts/engine_pin_overlaps.sh" "$ENGINE" "$CURRENT" "$CANDIDATE" "$BEFORE" "$AFTER" \
  || printf 'The overlap reading did not run; read the run.\n\n'
commits_section

printf 'Push fixes onto this branch: a closed candidate is not proposed again, and nothing newer is proposed while this is open. Opened by the Engine pins workflow: %s\n' "$RUN_URL"
