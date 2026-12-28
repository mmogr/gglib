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
RUNNING = os.path.join(ROOT, "running.json")
PID = 4242
SESSION = 27


def plan() -> dict:
    with open(os.path.join(ROOT, "plan.json"), encoding="utf-8") as handle:
        return json.load(handle)


def server(engine: str) -> str:
    return os.path.join(DATA, f".{engine}", "bin", f"{engine}-server")


def behaviour() -> dict:
    """How the engine on trial behaves as installed: the plan's part for the release it is of."""
    engine = plan()["engine"]
    with open(os.path.join(DATA, f".{engine}", f"{engine}-config.json"), encoding="utf-8") as handle:
        return plan().get(json.load(handle)["version"], {})


def value(argv: list[str], flag: str) -> str | None:
    return argv[argv.index(flag) + 1] if flag in argv else None


def loads(how: dict) -> None:
    """The daemon's server, up since the first use after an unload."""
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
    loads(how)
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
    loads(behaviour())
    drawn = [("tool", "Drew 1 image, 1024x1024 PNG, with Z-Image-Turbo in 70 s; the user can see it, you cannot."),
             ("assistant", "I drew a lighthouse.")]
    rows = drawn if "/draw with 7\n" in typed else [("user", typed.splitlines()[0]), ("assistant", "Paris")]
    marked = None
    if behaviour().get("silent_chat"):
        rows = [("assistant", "")]
    if behaviour().get("breaks_off"):
        # As gglib saves a reply that did not finish: its last row is marked, and the chat exits 0.
        rows, marked = [("user", "hi"), ("assistant", "I will look."), ("tool", "a file"), ("assistant", "Par")], '{"incomplete": true}'
    if typed.endswith("\n/quit\n"):
        with sqlite3.connect(os.path.join(DATA, "gglib.db")) as db:
            made = [(*row, marked if at == len(rows) else None) for at, row in enumerate(rows, 1)]
            db.executemany(f"INSERT INTO chat_messages (conversation_id, role, content, metadata) VALUES ({SESSION}, ?, ?, ?)", made)
    print(f"Session #{SESSION} saved.")
    end(behaviour(), "chat")
    return 0


def question(argv: list[str]) -> int:
    """`gglib q`: the plain question's answer, or the word in the file the tool may read."""
    how = behaviour()
    loads(how)
    if how.get("q_fails"):
        print(how["q_fails"])
        return 1
    if value(argv, "--tools") == "read_file" and "--no-tools" not in argv:
        with open("note.txt", encoding="utf-8") as handle:
            print(how.get("tool_answer") or handle.read().split()[-1].rstrip("."))
    else:
        print(how.get("answer", "Paris."), plan()["key"] if how.get("says_the_key") else "")
    return 0


def status() -> int:
    """`gglib daemon status`, which writes to stderr as gglib does."""
    print("  Status:  running at http://127.0.0.1:1\n  PID:     1", file=sys.stderr)
    print(f"  Proxy:   {plan().get('endpoint') or 'Off'}\n  API key: Required", file=sys.stderr)
    if plan().get("pinned"):
        print("  Unpin:   gglib proxy  (serve every model again)", file=sys.stderr)
    return 0


def gglib(argv: list[str]) -> int:
    known = {
        ("config", "paths"): f"version = 0.38.0-rc.1\nresource_root = {DATA}\ndatabase_path = {DATA}/gglib.db\n"
                             f"llama_server_path = {server('llama')}\nsd_server_path = {server('sd')}",
        ("config", "llama"): '{"acceleration": "Metal"}',
        ("model", "explain"): f"\n  Launch for Z-Image-Turbo (id 7)\n  '{server('sd')}' --diffusion-model {ROOT}/image.gguf --listen-port 0\n",
    }
    if argv[0] == "draw":
        return draw(argv)
    if argv[0] == "chat":
        return chat()
    if argv[0] == "q":
        return question(argv)
    if argv[:2] == ["daemon", "status"]:
        return status()
    if argv[:3] == ["config", "reveal", "proxy-api-key"]:
        print("proxy-api-key, as stored", file=sys.stderr)
        print(plan()["key"])
        return 0
    if argv[0] == "config" and argv[2:3] == ["install"]:
        engine = argv[1]
        release = os.environ.get(f"GGLIB_{engine.upper()}_RELEASE", "none")
        if os.path.exists(RUNNING):
            print(f"a model is running on {engine}-server. Stop it before installing")
            return 1
        if plan().get("install_fails"):
            # As a download that dies part-way: the old server is gone.
            os.unlink(server(engine))
            print("the download stopped")
            return 1
        if plan().get("install_does_nothing"):
            return 0
        shutil.rmtree(os.path.join(DATA, f".{engine}"))
        shutil.copytree(os.path.join(ROOT, "releases", release), os.path.join(DATA, f".{engine}"))
        return 0
    if argv[:2] == ["model", "inspect"]:
        on = {"llama": "4", "sd": "7"}[plan()["engine"]]
        served = "\n  Serving        : yes (port 9000)" if argv[2] == on and os.path.exists(RUNNING) else ""
        # Of the image models, 7 and 9 are given their family's name, and the others are not.
        family = "\n  Family         : Z-Image" if argv[2] in ("7", "9") else ""
        print(f"  File           : {ROOT}/image.gguf{family}\n    VAE          : {'missing' if argv[2] == '8' else '/vae'}{served}")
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
        engine = plan()["engine"]
        flag = {"llama": "--port", "sd": "--listen-port"}[engine]
        print(f"{PID} {up // 60:02d}:{up % 60:02d} {server(engine)} --host 127.0.0.1 {flag} {plan()['port']}")
    if name == "ps" and "-p" in argv:
        print(plan().get("programs", {}).get(value(argv, "-p"), ""))
    if name == "lsof":
        print(f"p{PID}\nfcwd\nn{ROOT}/cwd")
    return 0


if __name__ == "__main__":
    sys.exit(main())
