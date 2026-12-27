#!/usr/bin/env python3
"""The planted gglib, gh, ps, lsof and open the self-test puts on PATH.

Each is a link to this file, in the `bin` folder of a scratch folder, and does
what its name says there: `plan.json` in the scratch folder says how the
planted engine behaves, and everything read or written is under it.
"""

from __future__ import annotations

import json
import os
import shutil
import signal
import sqlite3
import sys
import time

# A link's folder is the scratch one; this file's own is a package's.
sys.path[0] = os.path.dirname(os.path.dirname(os.path.realpath(__file__)))

ROOT = os.path.normpath(os.path.join(os.path.dirname(os.path.abspath(sys.argv[0])), ".."))
DATA = os.path.join(ROOT, "data")
SERVER = os.path.join(DATA, ".sd", "bin", "sd-server")
RUNNING = os.path.join(ROOT, "running.json")
PID = 4242
SESSION = 27


def plan() -> dict:
    with open(os.path.join(ROOT, "plan.json"), encoding="utf-8") as handle:
        return json.load(handle)


def behaviour() -> dict:
    """How the installed engine behaves: the plan's part for the release it is of."""
    with open(os.path.join(DATA, ".sd", "sd-config.json"), encoding="utf-8") as handle:
        return plan().get(json.load(handle)["version"], {})


def value(argv: list[str], flag: str) -> str | None:
    return argv[argv.index(flag) + 1] if flag in argv else None


def load(how: dict) -> None:
    """The daemon's server, up since the first draw after an unload."""
    if not os.path.exists(RUNNING):
        with open(RUNNING, "w", encoding="utf-8") as handle:
            json.dump({"since": time.time() - how.get("started_ago", 0)}, handle)
    if how.get("folder"):
        os.makedirs(os.path.join(ROOT, "cwd", "output"), exist_ok=True)


def end(how: dict, after: str) -> None:
    """The server ends after a use the plan names: a `draw` or a `chat`."""
    if after in how.get("ends_after", []):
        os.unlink(RUNNING)


def draw(argv: list[str]) -> int:
    from engine_trial import pictures

    how = behaviour()
    load(how)
    seed = int(value(argv, "--seed") or 0)
    print("loading the model…", flush=True)
    if seed == 99:
        step = 0

        def stopped(*_: object) -> None:
            os.write(1, f"stopped at step {step}\n".encode())
            os._exit(how.get("stop_exit", 130))

        signal.signal(signal.SIGINT, stopped)
        for step in range(1, 9):
            print(f"sampling {step}/8", flush=True)
            if step == 2 and how.get("ends_early"):
                return 130
            # Slow enough, when the plan says so, for each step to be seen.
            time.sleep(5 if step >= 3 else 0.6 if how.get("slow_steps") else 0.02)
    if how.get("fails_seed") == seed:
        print("the render failed: the planted engine cannot")
        return 1
    source = value(argv, "--from")
    size = value(argv, "--size") or pictures.read(source).size
    width, height = map(int, size.split("x"))
    ground = bytes([seed, 90, 120]) * width
    stripe = bytes([seed + how.get("tint", 0), 90, 120]) * width
    extra = [(b"tEXt", b"parameters\0a path")] if how.get("writes_text") else []
    rows = [stripe if y < height // 4 else ground for y in range(height)]
    pictures.write(value(argv, "-o"), width, height, 2, rows, extra)
    print(f"[image {size}] {value(argv, '-o')}")
    end(how, "draw")
    return 0


def chat() -> int:
    typed = sys.stdin.read()
    load(behaviour())
    if "/draw with 7\n" in typed and not behaviour().get("silent_chat"):
        with sqlite3.connect(os.path.join(DATA, "gglib.db")) as db:
            rows = [("tool", "Drew 1 image, 1024x1024 PNG, with Z-Image-Turbo in 70 s; the user can see it, you cannot."),
                    ("assistant", "I drew a lighthouse.")]
            db.executemany(f"INSERT INTO chat_messages (conversation_id, role, content) VALUES ({SESSION}, ?, ?)", rows)
    print(f"Session #{SESSION} saved.")
    end(behaviour(), "chat")
    return 0


def gglib(argv: list[str]) -> int:
    known = {
        ("config", "paths"): f"version = 0.38.0-rc.1\nresource_root = {DATA}\ndatabase_path = {DATA}/gglib.db\nsd_server_path = {SERVER}",
        ("config", "llama"): '{"acceleration": "Metal"}',
        ("model", "explain"): f"\n  Launch for Z-Image-Turbo (id 7)\n  '{SERVER}' --diffusion-model {ROOT}/image.gguf --listen-port 0\n",
    }
    if argv[0] == "draw":
        return draw(argv)
    if argv[0] == "chat":
        return chat()
    if argv[:3] == ["config", "sd", "install"]:
        release = os.environ.get("GGLIB_SD_RELEASE", "none")
        if plan().get("install_fails"):
            # As a download that dies part-way: the old server is gone.
            os.unlink(SERVER)
            print("the download stopped")
            return 1
        if plan().get("install_does_nothing"):
            return 0
        shutil.rmtree(os.path.join(DATA, ".sd"))
        shutil.copytree(os.path.join(ROOT, "releases", release), os.path.join(DATA, ".sd"))
        return 0
    if argv[:2] == ["model", "inspect"]:
        served = "\n  Serving        : yes (port 9000)" if argv[2] == "7" and os.path.exists(RUNNING) else ""
        print(f"  File           : {ROOT}/image.gguf\n    VAE          : {'missing' if argv[2] == '8' else '/vae'}{served}")
        return 0
    if argv[:2] == ["model", "unload"]:
        os.unlink(RUNNING)
        return 0
    if tuple(argv[:2]) in known:
        print(known[tuple(argv[:2])])
        return 0
    print(f"the planted gglib has no {argv}")
    return 9


def gh(argv: list[str]) -> int:
    if argv[:2] == ["pr", "view"]:
        with open(os.path.join(ROOT, "pr.json"), encoding="utf-8") as handle:
            print(handle.read())
        return 0
    if argv[:2] == ["repo", "view"]:
        print("someone/gglib")
        return 0
    if argv[:2] == ["pr", "comment"]:
        shutil.copy(value(argv, "--body-file"), os.path.join(ROOT, "posted.md"))
        return 0
    address = next((word for word in argv if word.startswith("repos/")), "")
    if "/contents/" in address:
        path, _, ref = address.split("/contents/", 1)[1].partition("?ref=")
        with open(os.path.join(ROOT, "commits", ref, path), encoding="utf-8") as handle:
            sys.stdout.write(handle.read())
        return 0
    if address.endswith("/logs") and "--allow-escape-sequences" in argv:
        print("test engine_contract_tests::each_pinned_engine_is_the_release_on_record_as_tried ... FAILED")
        return 0
    if "/compare/" in address:
        print("README.md")
        return 0
    print(f"the planted gh has no {argv}")
    return 9


def main() -> int:
    name, argv = os.path.basename(sys.argv[0]), sys.argv[1:]
    if name == "gglib":
        return gglib(argv)
    if name == "gh":
        return gh(argv)
    if name == "ps" and "-p" not in argv and os.path.exists(RUNNING):
        with open(RUNNING, encoding="utf-8") as handle:
            up = int(time.time() - json.load(handle)["since"])
        print(f"{PID} {up // 60:02d}:{up % 60:02d} {SERVER} --listen-ip 127.0.0.1 --listen-port {plan()['port']}")
    if name == "ps" and "-p" in argv:
        print(plan().get("programs", {}).get(value(argv, "-p"), ""))
    if name == "lsof":
        print(f"p{PID}\nfcwd\nn{ROOT}/cwd")
    return 0


if __name__ == "__main__":
    sys.exit(main())
