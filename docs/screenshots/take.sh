#!/bin/bash
# Retakes pictures in docs/assets from the demo copy.
#
# usage: ./take.sh <picture>...     e.g. ./take.sh cli-up gui-library
#        ./take.sh --list
#
# A picture is named without its extension. Each is one steps file run
# against the demo copy in ~/.local/share/gglib-demo (./demo.sh builds it,
# and README.md says what each picture wants in it), with the copy's own
# gglib first on PATH. OUT names another folder to write to (docs/assets),
# and CASTS a folder to keep the terminal recordings in.
#
# Every picture gets the same renames, so none names the machine that took
# it: the demo copy's home and this account's become /Users/mmogr, and the
# copy's daemon port 9907 and proxy port 9908 are shown as 9887 and 8080.
# shot.mjs and render.mjs refuse a picture that still holds a detail of this
# machine (private.mjs).
set -euo pipefail
cd "$(dirname "$0")"
# A GGLIB_ variable in the caller's shell would win over the copy's home,
# in the commands here and in the shells record.py starts: three of them
# name a folder.
# GGLIB_LINUX is not gglib's: it names the Linux gglib for cli-remote, and
# is handed to remote-sandbox.sh alone.
linux=${GGLIB_LINUX:-}
for name in $(compgen -e | grep '^GGLIB_' || true); do
  unset "$name"
done

PICTURES="cli-up cli-opencode cli-model-download cli-proxy-dashboard cli-remote gui-library gui-chat tray-dashboard social-preview"
if [ $# -eq 0 ] || [ "$1" = "--list" ]; then
  echo "$PICTURES" | tr ' ' '\n'
  exit 0
fi

DEMO=$HOME/.local/share/gglib-demo
OUT=${OUT:-../assets}
RENAMES=(
  --rename "$DEMO/home=/Users/mmogr"
  --rename "$HOME=/Users/mmogr"
  --rename "127.0.0.1:9907=127.0.0.1:9887"
  --rename "127.0.0.1:9908=127.0.0.1:8080"
  --rename "--port 9908=--port 8080"
)
if [ -n "${CASTS:-}" ]; then
  casts=$CASTS
  mkdir -p "$casts"
else
  casts=$(mktemp -d)
  trap 'rm -rf "$casts"' EXIT
fi

# The demo copy's gglib: the copy's home and a daemon port of its own, and
# nothing else, so it keeps its data where a default install does.
export PATH="$DEMO/home/.cargo/bin:$PATH"
demo() {
  GGLIB_DAEMON_PORT=9907 HOME=$DEMO/home gglib "$@"
}

# Every picture but the link card and the invite is of the copy. Stops when
# there is none, or when its gglib would keep its data, engines or models
# anywhere but under the copy's home: a recording writes, and it must not
# write to a library of yours.
need_copy() {
  [ -x "$DEMO/home/.cargo/bin/gglib" ] || { echo "no demo copy at $DEMO: ./demo.sh builds it" >&2; exit 1; }
  local paths line key
  paths=$(demo config paths 2>/dev/null || true)
  for key in data_root resource_root models_dir; do
    line=$(printf '%s\n' "$paths" | sed -n "s/^$key = //p")
    case "$line" in
      "$DEMO/home"/*) ;;
      *) echo "the copy's gglib has $key = '$line', not under $DEMO/home: stopping" >&2; exit 1 ;;
    esac
  done
}

# The window's address, with the daemon's token in its fragment.
window() {
  demo web --no-open 2>&1 | grep -o 'http://[^ ]*' | head -1
}

# <name> <output file> <seconds a pause is cut to> <seconds the last frame holds>
terminal() {
  python3 record.py "steps/$1.json" "$casts/$1.cast" &&
    node render.mjs "$casts/$1.cast" "$OUT/$2" --idle "$3" --hold "$4" "${RENAMES[@]}"
}

for picture in "$@"; do
  # The link card is a page, and the invite is made in a container that
  # only wants the folder its terminal starts in.
  case "$picture" in
    social-preview) ;;
    cli-remote) mkdir -p "$DEMO/home" ;;
    *) need_copy ;;
  esac
  case "$picture" in
    cli-up) terminal cli-up cli-up.gif 1 5 ;;
    cli-opencode)
      # The lower pane follows the daemon's log, and the model's launch card
      # lands in it when opencode's first request loads the model: so the
      # daemon starts fresh, with nothing loaded.
      demo daemon stop >/dev/null 2>&1 || true
      window >/dev/null
      terminal cli-opencode cli-opencode.gif 1 6
      ;;
    cli-model-download) terminal cli-model-download cli-model-download.gif 1 4 ;;
    cli-proxy-dashboard)
      # The dashboard lists this proxy run's requests, so the picture's
      # height depends on how many there were: a fresh daemon has none.
      demo daemon stop >/dev/null 2>&1 || true
      window >/dev/null
      terminal cli-proxy-dashboard cli-proxy-dashboard.gif 1 4
      ;;
    cli-remote)
      # An invite spells its machine's addresses, so this one is made in a
      # container that has none worth keeping; remote-sandbox.sh says how.
      GGLIB_LINUX=$linux ./remote-sandbox.sh up || { ./remote-sandbox.sh down; exit 1; }
      terminal cli-remote cli-remote.png 1 0 || { ./remote-sandbox.sh down; exit 1; }
      ./remote-sandbox.sh down
      ;;
    gui-library)
      node shot.mjs "$(window)" "$OUT/gui-library.png" steps/library.json "${RENAMES[@]}"
      ;;
    gui-chat)
      H=1040 node shot.mjs "$(window)" "$OUT/gui-chat.png" steps/chat.json "${RENAMES[@]}"
      ;;
    tray-dashboard)
      # The tray says Working while a loaded model answers, so one long
      # request is sent just before the shot and left to finish. It goes to
      # the endpoint, which saves no chat, so the sidebar in the other
      # pictures stays as it was; the model is the copy's default.
      url=$(window)
      curl -s -o /dev/null -H 'content-type: application/json' \
        -d '{"model":"Qwen3-4B-Instruct-2507","max_tokens":700,"messages":[{"role":"user","content":"Explain how a hash map works, in about 400 words."}]}' \
        http://127.0.0.1:9908/v1/chat/completions &
      W=360 H=480 node shot.mjs "${url%%#*}tray.html#${url#*#}" "$OUT/tray-dashboard.png" steps/tray.json "${RENAMES[@]}"
      wait
      ;;
    social-preview)
      # GitHub's card is 1280×640, and holds the chat picture.
      W=1280 H=640 SCALE=1 node shot.mjs "file://$PWD/social.html" "$OUT/social-preview.png"
      ;;
    *)
      echo "no picture named $picture; ./take.sh --list names them" >&2
      exit 2
      ;;
  esac
done
