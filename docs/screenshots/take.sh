#!/bin/bash
# Retakes pictures in docs/assets from the demo copy.
#
# usage: ./take.sh <picture>...     e.g. ./take.sh cli-up gui-library
#        ./take.sh --list
#
# A picture is named without its extension. Each is one steps file run
# against the demo copy in ~/.local/share/gglib-demo (README.md says how to
# build it and what each picture wants in it), with the gglib under test
# first on PATH. OUT names another folder to write to (docs/assets), and
# CASTS a folder to keep the terminal recordings in.
#
# Every picture gets the same renames, so none names the machine that took
# it: this account becomes mmogr, the demo copy's folder becomes the folder
# gglib uses by default on a Mac, and the copy's proxy port 9908 is shown as
# 8080. shot.mjs and render.mjs refuse a picture that still holds a detail of
# this machine (private.mjs).
set -euo pipefail
cd "$(dirname "$0")"

PICTURES="cli-up cli-opencode cli-model-download cli-proxy-dashboard cli-remote gui-library gui-chat tray-dashboard social-preview"
if [ $# -eq 0 ] || [ "$1" = "--list" ]; then
  echo "$PICTURES" | tr ' ' '\n'
  exit 0
fi

DEMO=$HOME/.local/share/gglib-demo
OUT=${OUT:-../assets}
RENAMES=(
  --rename "$DEMO/home=/Users/mmogr"
  --rename "$DEMO=/Users/mmogr/Library/Application Support/gglib"
  --rename "$HOME=/Users/mmogr"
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

# The demo copy's gglib: its own data, models, daemon port and home.
demo() {
  GGLIB_DATA_DIR=$DEMO GGLIB_MODELS_DIR=$DEMO/models GGLIB_DAEMON_PORT=9907 HOME=$DEMO/home gglib "$@"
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
      ./remote-sandbox.sh up || { ./remote-sandbox.sh down; exit 1; }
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
