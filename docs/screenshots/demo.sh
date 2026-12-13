#!/bin/bash
# Builds the demo copy that the pictures and the CLI pages' output blocks are
# recorded against.
#
# usage: ./demo.sh            the whole copy: gglib, three models (the small
#                             one the default), both engines
#        ./demo.sh --bare     the copy before `gglib up` has run: one model and
#                             no engines, which the cli-up picture wants. Run
#                             ./demo.sh again afterwards for the rest
#        ./demo.sh --remove   stop the copy's daemon and delete the copy
#        ./demo.sh run <args> run the copy's gglib with those arguments, where
#                             you stand: ./demo.sh run model list
#
# GGLIB_BIN    the gglib to record (default: the one on PATH)
# MODELS_FROM  the folder the models are copied from
#              (default: ~/.local/share/llama_models)
#
# The copy is a home folder, ~/.local/share/gglib-demo/home, and gglib is
# given that HOME and a daemon port, and no other GGLIB_ variable: one your
# shell sets is dropped. So it keeps its data, engines and models where a
# default install keeps them, under that home, and what it prints is what a
# default install prints. It stores proxy port 9908 and llama base port 9600, and its
# daemon is on 9907, so a gglib of your own can stay up on 8080, 9300 and 9887
# while you record.
#
# Running it again adds what is missing and changes nothing else.
set -euo pipefail
# A GGLIB_ variable in the caller's shell would win over the copy's home:
# GGLIB_DATA_DIR, GGLIB_MODELS_DIR and GGLIB_RESOURCE_DIR each name a folder.
# GGLIB_BIN is this script's own, so it is read first. It and MODELS_FROM
# are taken from where the caller stands, not from this folder.
from_bin=${GGLIB_BIN:-}
case "$from_bin" in "" | /*) ;; *) from_bin=$PWD/$from_bin ;; esac
MODELS_FROM=${MODELS_FROM:-$HOME/.local/share/llama_models}
case "$MODELS_FROM" in /*) ;; *) MODELS_FROM=$PWD/$MODELS_FROM ;; esac
for name in $(compgen -e | grep '^GGLIB_' || true); do
  unset "$name"
done

DEMO=$HOME/.local/share/gglib-demo
DEMO_HOME=$DEMO/home
BIN=$DEMO_HOME/.cargo/bin
MODELS=$DEMO_HOME/.local/share/llama_models

# The demo copy's gglib.
demo() {
  HOME=$DEMO_HOME GGLIB_DAEMON_PORT=9907 "$BIN/gglib" "$@"
}

# Stops unless the copy's gglib keeps its data, its engines and its models
# under the copy's home. If it would not, nothing here is safe to run: it
# would be changing a library of yours.
guard() {
  local paths line key
  paths=$(demo config paths 2>/dev/null || true)
  for key in data_root resource_root models_dir; do
    line=$(printf '%s\n' "$paths" | sed -n "s/^$key = //p")
    case "$line" in
      "$DEMO_HOME"/*) ;;
      *) echo "the copy's gglib has $key = '$line', not under $DEMO_HOME: stopping" >&2; exit 1 ;;
    esac
  done
}

if [ "${1:-}" = "run" ]; then
  shift
  [ -x "$BIN/gglib" ] || { echo "no demo copy at $DEMO: ./demo.sh builds it" >&2; exit 1; }
  guard
  demo "$@"
  exit
fi
cd "$(dirname "$0")"

if [ "${1:-}" = "--remove" ]; then
  [ -x "$BIN/gglib" ] && demo daemon stop >/dev/null 2>&1 || true
  rm -rf "$DEMO"
  echo "removed $DEMO"
  exit 0
fi
bare=false
[ "${1:-}" = "--bare" ] && bare=true

# The small model: its folder under MODELS_FROM, and its file.
SMALL_FOLDER=unsloth_Qwen3-4B-Instruct-2507-GGUF
SMALL_FILE=Qwen3-4B-Instruct-2507-Q8_0.gguf
# Each larger model: its repository, its quantization, the name `model list`
# gives it, its folder under MODELS_FROM, then each file in that folder.
LARGER=(
  "unsloth/gemma-4-26B-A4B-it-GGUF UD-Q8_K_XL Gemma-4-26B-A4B-It unsloth_gemma-4-26B-A4B-it-GGUF gemma-4-26B-A4B-it-UD-Q8_K_XL.gguf mmproj-F32.gguf"
  "unsloth/Qwen3.8-27B-GGUF UD-Q8_K_XL Qwen3.8-27B unsloth_Qwen3.8-27B-GGUF Qwen3.8-27B-UD-Q8_K_XL.gguf mmproj-BF16.gguf"
)

# Whether the copy's library holds a model of this name.
listed() {
  demo model list 2>/dev/null | grep -q " $1 "
}

# <folder> <file>...: put each file in the copy's models folder, as a clone
# where the file system makes one (it takes no room), else as a copy.
place() {
  local folder=$1
  shift
  mkdir -p "$MODELS/$folder"
  for file in "$@"; do
    [ -f "$MODELS/$folder/$file" ] && continue
    if [ ! -f "$MODELS_FROM/$folder/$file" ]; then
      echo "no $MODELS_FROM/$folder/$file: download the model, or name its folder with MODELS_FROM" >&2
      exit 1
    fi
    cp -c "$MODELS_FROM/$folder/$file" "$MODELS/$folder/$file" 2>/dev/null ||
      cp "$MODELS_FROM/$folder/$file" "$MODELS/$folder/$file"
  done
}

# 1. The gglib under test, where a source install puts it.
mkdir -p "$BIN"
if [ ! -x "$BIN/gglib" ] || [ -n "$from_bin" ]; then
  from=${from_bin:-$(command -v gglib || true)}
  [ -n "$from" ] || { echo "no gglib on PATH: name one with GGLIB_BIN" >&2; exit 1; }
  [ -x "$from" ] || { echo "no gglib at $from" >&2; exit 1; }
  cp "$from" "$BIN/gglib.new"
  mv "$BIN/gglib.new" "$BIN/gglib"
fi

# 2. It must keep everything under the copy's home.
guard

# 3. Ports of its own.
demo config set proxy-port 9908 >/dev/null
demo config set llama-base-port 9600 >/dev/null

# 4. The small model every recording asks, added first so it is model 1.
place "$SMALL_FOLDER" "$SMALL_FILE"
listed Qwen3-4B-Instruct-2507 || demo model add "$MODELS/$SMALL_FOLDER/$SMALL_FILE"

# 5. The project the recordings run in: a small service whose export leaks
# database connections, committed, so a `git diff` has something to show.
if [ ! -d "$DEMO_HOME/orders-api/.git" ]; then
  mkdir -p "$DEMO_HOME/orders-api"
  cp orders-api/* "$DEMO_HOME/orders-api/"
  sed -i '' 's|127.0.0.1:8080/v1|127.0.0.1:9908/v1|' "$DEMO_HOME/orders-api/opencode.json"
  git -C "$DEMO_HOME/orders-api" init -q
  git -C "$DEMO_HOME/orders-api" add .
  git -C "$DEMO_HOME/orders-api" -c user.name=demo -c user.email=demo@example.invalid \
    commit -q --no-gpg-sign -m "orders-api"
fi

if $bare; then
  echo "bare copy at $DEMO: one model, no engines"
  exit 0
fi

# 6. Both engines, at the releases this gglib pins.
demo config llama install
demo config sd install

# 7. Two larger models, for a library worth looking at. `model download`
# finds each file already in place and fetches nothing; it reads the Hub's
# page for the model, so the copy's daemon starts here.
for model in "${LARGER[@]}"; do
  # shellcheck disable=SC2086
  set -- $model
  repo=$1 quant=$2 name=$3 folder=$4
  shift 4
  place "$folder" "$@"
  listed "$name" || demo model download "$repo" -q "$quant"
done

# 8. The small model is the default, so `gglib q` with no `-m` asks it.
demo config set default-model-id Qwen3-4B-Instruct-2507 >/dev/null

demo daemon stop >/dev/null 2>&1 || true
demo model list
echo "demo copy at $DEMO"
