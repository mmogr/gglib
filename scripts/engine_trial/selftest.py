"""The self-test: every reader on planted text, and the commands on a planted machine.

The machine is a scratch folder with its own PATH, home and data folder, and
planted.py standing in for gglib, GitHub, `ps`, `lsof` and `open`. The two
engines are scripts that answer `--version` and `--help` and hold routes as a
real server's binary does. Nothing here reaches the gglib, the models or the
network of the machine it runs on.
"""

from __future__ import annotations

import contextlib
import datetime
import glob
import http.server
import io
import json
import os
import re
import select
import shutil
import signal
import socketserver
import sqlite3
import struct
import subprocess
import sys
import tempfile
import threading
import time
import urllib.parse
import zlib
from unittest import mock

from . import additions, approval, common, endpoint, llama, models, pictures, pull, report, runner, sd, state
from .common import FIXTURE, SCRIPTS, Refusal

OLD_RELEASE, NEW_RELEASE = "master-1025-8ee08e3", "master-1094-3bad892"
OLD_LINE = "stable-diffusion.cpp version unknown, commit 8ee08e3"
NEW_LINE = "stable-diffusion.cpp version unknown, commit 3bad892"
LLAMA_OLD, LLAMA_NEW = "b12359", "b12400"
LLAMA_OLD_LINE, LLAMA_NEW_LINE = "version: 1.0.0-dev (build 12359, commit b1b770d90)", "version: 1.0.0-dev (build 12400, commit c2c881ea1)"
# The endpoint's key on a planted machine. No file and no line of a run may hold it.
KEY = "zq7-3f9c2a71e5d8b604"
# Text that a cut to 200 characters would end inside the key.
CUT_KEY = "x" * 190 + KEY
BASE_COMMIT, HEAD_COMMIT, LATER_COMMIT = "0" * 40, "4b1d2c3e" * 5, "9f8e7d6c" * 5
RUST = 'pub const {constant}: &str = "{release}";\n'

# Two releases of the real server, where a machine has both, and what the
# second has that the first has not.
REAL_OLD = "~/Downloads/sd-master-1288-trial-2026-12-26/backup-sd-master-1176/bin/sd-server"
REAL_NEW = "~/Library/Application Support/gglib/.sd/bin/sd-server"
REAL_LINES = ("commit c4adf9c", "commit addada6")
REAL_FLAGS = {"--allow-download-dir", "--allow-download-host", "--attn-type", "--autodl", "--download-threads", "--max-ram"}
# Of those, the ones that download a model, as gglib does itself, and two it has nothing like.
REAL_DOWNLOADS = {"--allow-download-dir", "--allow-download-host", "--autodl", "--download-threads", "/sdcpp/v1/dgl/downloads"}
REAL_UNMATCHED = {"--attn-type", "--max-ram"}
REAL_ROUTES = {
    "/loras", "/sdcpp/v1/dgl/downloads", "/sdcpp/v1/dgl/models/check", "/sdcpp/v1/dgl/template", "/sdcpp/v1/dgl/templates",
    "/sdcpp/v1/media-files", "/sdcpp/v1/media/metadata", "/sdcpp/v1/media/upload",
}

SERVER = """#!/bin/sh
case "$1" in
  --version) echo; echo "{line}"; exit 0 ;;
  --help) printf '%s\\n' 'Svr Options:' {options}; exit 0 ;;
esac
{start}
exit 1
"""
REFUSES = "echo 'Startup model validation failed'"
LISTENS = """exec python3 -c 'import socket, sys
held = socket.create_server(("127.0.0.1", int(sys.argv[sys.argv.index("--listen-port") + 1])))
held.settimeout(30)
held.accept()' "$@" """


class Results:
    def __init__(self) -> None:
        self.failures: list[str] = []

    def check(self, name: str, ok: object, detail: object = "") -> None:
        if not ok:
            self.failures.append(f"{name}{': ' + str(detail) if detail != '' else ''}")

    def refused(self, name: str, call, *wanted: str) -> None:
        try:
            with contextlib.redirect_stdout(io.StringIO()):
                call()
        except Refusal as refusal:
            for words in wanted:
                self.check(name, words in str(refusal), refusal)
        except runner.Stopped as stopped:
            self.check(name, False, f"{stopped} got out of the run")
        else:
            self.check(name, False, "it was not refused")


# --- The planted machine ------------------------------------------------------


def plant_file(path: str, text: str) -> None:
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as handle:
        handle.write(text)


def plant_server(path: str, line: str, flags: list[str], routes: list[str], start: str, library: str = "") -> None:
    """A server that answers as the engine's does, its routes as a binary holds them: in it, or in the library beside it."""
    options = " ".join(f"'  {flag:<30} what it does'" for flag in flags)
    plant_file(path, SERVER.format(line=line, options=options, start=start))
    with open(os.path.join(os.path.dirname(path), library) if library else path, "ab") as handle:
        handle.write(b"\0" + b"\0".join(route.encode() for route in routes) + b"\0")
    os.chmod(path, 0o755)


class Planted:
    """A machine with one image model that draws, one chat model, both engines and a bump of `engine`."""

    def __init__(self, root: str, engine: str = "sd"):
        self.root, self.engine = root, engine
        self.old, self.new = (LLAMA_OLD, LLAMA_NEW) if engine == "llama" else (OLD_RELEASE, NEW_RELEASE)
        self.data = os.path.join(root, "data")
        common_flags, common_routes = ["-h, --help", "--listen-port <int>"], ["/etc/ssl/cert.pem", "/v1/models"]
        library = "libllama-server-impl.dylib"
        for kind, release, line, flags, routes, start, beside in (
            ("sd", OLD_RELEASE, OLD_LINE, ["--gone"], [], LISTENS, ""),
            ("sd", NEW_RELEASE, NEW_LINE, ["--max-ram <string>"], ["/loras"], REFUSES, ""),
            ("llama", LLAMA_OLD, LLAMA_OLD_LINE, ["--gone"], [], REFUSES, library),
            ("llama", LLAMA_NEW, LLAMA_NEW_LINE, ["--quick", "--mcp-more <n>"], ["/v1/systemone"], REFUSES, library),
        ):
            folder = os.path.join(root, "releases", release)
            server = os.path.join(folder, "bin", f"{kind}-server")
            plant_server(server, line, common_flags + flags, common_routes + routes, start, beside)
            record = {"version": release, "platform": "macOS universal (Metal)", "installed_at": "2026-11-17T09:30:00+00:00"}
            plant_file(os.path.join(folder, f"{kind}-config.json"), json.dumps(record))
        for kind, release in (("sd", OLD_RELEASE), ("llama", LLAMA_OLD)):
            shutil.copytree(os.path.join(root, "releases", release), os.path.join(self.data, f".{kind}"))
        # What common/arg.cpp says of the new flags: the second is of a row, `mcp_`.
        options = "add_opt(common_arg({\"--quick\"}, params.quick = true));\nadd_opt(common_arg({\"--mcp-more\"}, params.mcp_more = n));\n"
        plant_file(os.path.join(root, "commits", LLAMA_NEW, "common", "arg.cpp"), options)
        for folder in ("bin", "home", "cwd"):
            os.makedirs(os.path.join(root, folder))
        for name in ("gglib", "gh", "ps", "lsof", "open"):
            os.symlink(os.path.join(SCRIPTS, "engine_trial", "planted.py"), os.path.join(root, "bin", name))
        for name in ("bash", "jq"):
            os.symlink(shutil.which(name) or f"/no/{name}", os.path.join(root, "bin", name))
        plant_file(os.path.join(root, "bin", "python3"), f'#!/bin/sh\nexec "{sys.executable}" "$@"\n')
        os.chmod(os.path.join(root, "bin", "python3"), 0o755)
        for name, size in (("image.gguf", 100), ("embed.gguf", 1), ("chat.gguf", 100), ("big.gguf", 200)):
            plant_file(os.path.join(root, name), "a model\n" * size)
        with contextlib.closing(sqlite3.connect(os.path.join(self.data, "gglib.db"))) as db, db:
            db.execute("CREATE TABLE models (id INTEGER, name TEXT, file_path TEXT, image_family TEXT, tags TEXT)")
            db.executemany(
                "INSERT INTO models VALUES (?, ?, ?, ?, ?)",
                [(3, "Embedder", f"{root}/embed.gguf", None, '["embedding"]'), (4, "Chat", f"{root}/chat.gguf", None, "[]"),
                 (5, "Big chat", f"{root}/big.gguf", None, "[]"), (7, "Z-Image-Turbo", f"{root}/image.gguf", "z-image", "[]"),
                 (6, "Unlisted", f"{root}/big.gguf", None, "[]"),
                 (8, "Half a model", f"{root}/image.gguf", "flux1", "[]")],
            )
            db.execute("CREATE TABLE settings_kv (key TEXT, value TEXT)")
            db.execute(
                "CREATE TABLE chat_messages (id INTEGER PRIMARY KEY AUTOINCREMENT, conversation_id INTEGER, role TEXT, content TEXT, metadata TEXT, "
                "created_at TEXT NOT NULL DEFAULT (datetime('now')))"
            )
        came = ["--quick", "--mcp-more <n>"] if engine == "llama" else ["--max-ram <string>"]
        # The recording is of another build of the engine, whose binary can hold a route this machine's does not.
        routes = ["/v1/systemone", "/v1/recorded"] if engine == "llama" else ["/loras"]
        for commit, release in ((BASE_COMMIT, self.old), (HEAD_COMMIT, self.new), (LATER_COMMIT, self.new)):
            old = release == self.old
            self.commit(commit, release, ["--gone"] if old else came, ["/gone-route"] if old else routes)
        self.pull(HEAD_COMMIT)
        self.port, self.endpoint = 0, ""
        self.behave()

    def commit(self, commit: str, release: str, flags: list[str], routes: list[str]) -> None:
        for engine, pin in {"llama": LLAMA_OLD, "sd": OLD_RELEASE, self.engine: release}.items():
            spec = common.ENGINES[engine]
            plant_file(os.path.join(self.root, "commits", commit, spec["pin_file"]), RUST.format(constant=spec["constant"], release=pin))
        text = "Svr Options:\n" + "".join(f"  {flag:<30} what it does\n" for flag in flags)
        plant_file(os.path.join(self.root, "commits", commit, f"contracts/upstream/{self.engine}/help.txt"), text)
        listed = "".join(f"{route}\n" for route in ["/v1/models", *routes])
        plant_file(os.path.join(self.root, "commits", commit, f"contracts/upstream/{self.engine}/routes.txt"), listed)

    def pull(self, head: str, red: str = "Test (Rust)") -> None:
        fields = {
            "state": "OPEN", "isCrossRepository": False, "headRefOid": head, "baseRefOid": BASE_COMMIT,
            "url": "https://example.invalid/pull/9",
            "files": [{"path": path} for path in (common.ENGINES[self.engine]["pin_file"], f"contracts/upstream/{self.engine}/help.txt", "README.md")],
            "statusCheckRollup": [
                {"name": red, "conclusion": "FAILURE", "detailsUrl": "https://example.invalid/runs/1/job/2"},
                {"name": "CI Success", "conclusion": "FAILURE"},
                {"name": "Format", "conclusion": "SUCCESS"},
            ],
        }
        plant_file(os.path.join(self.root, "pr.json"), json.dumps(fields))

    def behave(self, **how: object) -> None:
        """How the candidate behaves, and whether its install fails."""
        candidate = {"tint": 9, **how.pop("candidate", {})}
        plan = {"engine": self.engine, "port": self.port, "endpoint": self.endpoint, "key": KEY, self.new: candidate, **how}
        plant_file(os.path.join(self.root, "plan.json"), json.dumps(plan))

    def behaviour(self) -> dict:
        """How the engine installed now behaves."""
        with open(os.path.join(self.data, f".{self.engine}", f"{self.engine}-config.json"), encoding="utf-8") as handle:
            release = json.load(handle)["version"]
        with open(os.path.join(self.root, "plan.json"), encoding="utf-8") as handle:
            return json.load(handle).get(release, {})

    @property
    def environment(self) -> dict[str, str]:
        kept = {key: value for key, value in os.environ.items() if not key.startswith("GGLIB_")}
        return {**kept, "HOME": os.path.join(self.root, "home"), "PATH": f"{self.root}/bin:/usr/bin:/bin:/usr/sbin:/sbin"}

    def settings(self) -> dict[str, str]:
        servers = {f"{kind}_server_path": os.path.join(self.data, f".{kind}", "bin", f"{kind}-server") for kind in ("llama", "sd")}
        return {"resource_root": self.data, **servers}

    def install(self, release: str) -> None:
        """Another engine in place of the installed one, with no word to anyone."""
        engine = os.path.join(self.data, f".{self.engine}")
        shutil.rmtree(engine)
        shutil.copytree(os.path.join(self.root, "releases", release), engine)

    def spoil(self, folder: str) -> None:
        """The old engine's copy in `folder` made to hold the new one's server."""
        shutil.copy(os.path.join(self.root, "releases", NEW_RELEASE, "bin", "sd-server"), os.path.join(folder, "bin", "sd-server"))

    def line(self) -> str | None:
        return common.version_of(self.engine, self.settings()[f"{self.engine}_server_path"])

    def trial(self, name: str = "9") -> state.Trial:
        trial = state.Trial(self.settings(), name)
        trial.load()
        return trial


@contextlib.contextmanager
def planted(root: str, engine: str = "sd"):
    """A planted machine, in force for the commands run inside."""
    machine = Planted(root, engine)
    with mock.patch.dict(os.environ, machine.environment, clear=True):
        yield machine


@contextlib.contextmanager
def answering(statuses: dict[str, int] | None = None):
    """A server on a free port that answers a GET with its path's status, or 403, and says what it was asked."""
    asked: list[str] = []

    class Handler(http.server.BaseHTTPRequestHandler):
        def do_GET(self) -> None:
            asked.append(self.path)
            self.send_error((statuses or {}).get(self.path, 403))

        def log_message(self, *_: object) -> None:
            pass

    # Not HTTPServer, which looks its own address up by name.
    server = socketserver.TCPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    try:
        yield server.server_address[1], asked
    finally:
        server.shutdown()
        server.server_close()


def frames_of(how: dict) -> list[dict]:
    """The frames of a planted streamed reply: thinking, words, a call in two parts, and the engine's own figures."""

    def delta(**fields: object) -> dict:
        return {"choices": [{"delta": fields}]}

    call = [
        delta(tool_calls=[{"index": 0, "function": {"name": how.get("call_name", "get_weather"), "arguments": '{"city": '}}]),
        delta(tool_calls=[{"index": 0, "function": {"arguments": how.get("arguments_end", '"Paris"}')}}]),
    ]
    words = [delta(content=part) for part in how.get("words", ["I will ", "look."])]
    figures = {"choices": [], "usage": {"completion_tokens": 30}, "timings": {"predicted_n": 30, "predicted_per_second": how.get("rate", 40.0)}}
    return [delta(role="assistant", content=None), delta(reasoning_content="The user"), *words, *([] if how.get("no_call") else call), figures]


@contextlib.contextmanager
def serving(machine: Planted):
    """gglib's endpoint and the engine's own server, planted as one on a free port; says what it was asked."""
    asked: list[str] = []

    class Handler(http.server.BaseHTTPRequestHandler):
        def refused(self) -> bool:
            """Whether the key is missing, or the planted endpoint fails, saying the key back as a careless one might."""
            given = self.headers.get("Authorization")
            if given == f"Bearer {KEY}" and not (self.command == "POST" and machine.behaviour().get("says_the_key")):
                return False
            # "late" puts the key across the 2000th byte of the body, behind lines of nothing.
            late = machine.behaviour().get("says_the_key") == "late"
            words = "upstream failed for "
            pad = "\n" * (2000 - len(words) - len("Bearer ") - 8) if late else ""
            self.give(500, f"{pad}{words}{given}".encode())
            return True

        def give(self, status: int, body: bytes) -> None:
            self.send_response(status)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def do_GET(self) -> None:
            asked.append(self.path)
            if self.path != "/v1/models":
                self.send_error(404)
            elif not self.refused():
                listed = [{"id": "Chat:coding", "gglib_id": 4, "profile": "coding"}, {"id": "Chat", "gglib_id": 4},
                          {"id": "Big chat", "gglib_id": 5}]
                self.give(200, json.dumps({"data": listed}).encode())

        def do_POST(self) -> None:
            body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            asked.append(f"{self.path} {body['model']}")
            if self.refused():
                return
            if drips := machine.behaviour().get("drips"):
                # Bytes that never come to an end, for as long as anyone reads them.
                until = time.monotonic() + 20
                with contextlib.suppress(OSError):
                    if drips != "headers":
                        self.send_response(200)
                        self.end_headers()
                    while time.monotonic() < until:
                        self.wfile.write(b'data: {"choices": []}\n' if drips == "frames" else b"x")
                        time.sleep(0.05)
                return
            frames = [f"data: {json.dumps(frame)}\n\n" for frame in frames_of(machine.behaviour())]
            self.give(200, (": waiting\n\n" + "".join(frames) + "data: [DONE]\n\n").encode())

        def log_message(self, *_: object) -> None:
            pass

    server = socketserver.TCPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    machine.port = server.server_address[1]
    machine.endpoint = f"On at http://127.0.0.1:{machine.port}/v1"
    machine.behave()
    try:
        yield asked
    finally:
        server.shutdown()
        server.server_close()


def heard(call) -> tuple[object, str]:
    """What a command returned, and what it printed."""
    said = io.StringIO()
    with contextlib.redirect_stdout(said):
        code = call()
    return code, said.getvalue()


def asked_in_a_child(typed: str | None) -> tuple[bool, str]:
    """What `ask` gives a child process, and whether its question was shown.

    The child has a terminal of its own with `typed` typed on it once the
    question shows, or, with `None`, no terminal at all. A refusal comes back
    as its words after `refused: `. A child still waiting after ten seconds is
    ended, and its answer is whatever it had said.
    """
    import pty  # Not on Windows, which has no /dev/tty for `ask` either.

    question = "release: "
    answer_out, answer_in = os.pipe()
    pid, terminal = (os.fork(), None) if typed is None else pty.fork()
    if pid == 0:
        try:
            os.close(answer_out)
            if typed is None:
                os.setsid()
            try:
                answer = approval.ask(question)
            except Refusal as refusal:
                answer = f"refused: {refusal}"
            os.write(answer_in, answer.encode())
        finally:
            os._exit(0)
    os.close(answer_in)
    reading = {answer_out} if terminal is None else {answer_out, terminal}
    shown, answer, sent = b"", b"", False
    deadline = time.monotonic() + 10
    while answer_out in reading and time.monotonic() < deadline:
        ready, _, _ = select.select(list(reading), [], [], 0.2)
        for descriptor in ready:
            try:
                chunk = os.read(descriptor, 1024)
            except OSError:
                chunk = b""
            if not chunk:
                reading.discard(descriptor)
            elif descriptor == answer_out:
                answer += chunk
            else:
                shown += chunk
        if terminal is not None and not sent and question.encode() in shown:
            os.write(terminal, f"{typed}\n".encode())
            sent = True
    try:
        os.kill(pid, 9)
    except ProcessLookupError:
        pass
    os.waitpid(pid, 0)
    os.close(answer_out)
    if terminal is not None:
        os.close(terminal)
    return question.encode() in shown, answer.decode()


# --- The readers --------------------------------------------------------------


def readers(results: Results) -> None:
    check, refused = results.check, results.refused

    def files(llama: str, image: str) -> dict[str, str]:
        return {
            "llama": RUST.format(constant="PINNED_LLAMA_RELEASE", release=llama),
            "sd": "//! notes\n" + RUST.format(constant="PINNED_SD_RELEASE", release=image),
        }

    # Which engine a pull request moves, and to what.
    base = files("b12359", OLD_RELEASE)
    moved = common.moved
    check("an sd bump is read", moved(base, files("b12359", NEW_RELEASE)) == ("sd", OLD_RELEASE, NEW_RELEASE))
    check("a llama bump is read", moved(base, files("b12400", OLD_RELEASE)) == ("llama", "b12359", "b12400"))
    refused("no pin moved", lambda: moved(base, base), "moves no engine's pin")
    refused("both pins moved", lambda: moved(base, files("b12400", NEW_RELEASE)), "both engines' pins")
    refused("a pin that is no tag", lambda: moved(base, files("b12359", "latest")), "is not a stable-diffusion.cpp release tag")
    refused("a file without its constant", lambda: moved(base, {"llama": "", "sd": base["sd"]}), "PINNED_LLAMA_RELEASE is not in")

    # What a server says it is, and whether that is the release.
    llama_said = "load_backend: loaded Metal backend\nversion: 1.0.0-dev (build 12359, commit b1b770d90)\nbuilt with clang\n"
    line = common.version_line("llama", llama_said)
    check("llama's version line is the `version:` one", line == "version: 1.0.0-dev (build 12359, commit b1b770d90)", line)
    check("llama's build is its release's number", common.names_release("llama", line or "", "b12359"))
    check("another build is not the release", not common.names_release("llama", line or "", "b1235"))
    line = common.version_line("sd", f"\n{NEW_LINE}\n")
    check("sd's version line is the first with anything on it", line == NEW_LINE, line)
    check("sd's commit is its release's", common.names_release("sd", NEW_LINE, NEW_RELEASE))
    check("another commit is not the release", not common.names_release("sd", NEW_LINE, "master-1094-3bad89"))
    check("a server that says nothing has no line", common.version_line("sd", "\n\n") is None)

    # When an install was made, from either shape of record.
    at = datetime.datetime(2026, 11, 17, 9, 30, tzinfo=datetime.timezone.utc)
    check("a download's time is read in UTC", common.record_time('{"installed_at": "2026-11-17T19:30:00+10:00"}') == at)
    check("a source build's time is read", common.record_time('{"build_date": "2026-11-17T09:30:00Z"}') == at)
    refused("a record that is not JSON", lambda: common.record_time("{"), "is not JSON")
    refused("a record with no time", lambda: common.record_time("{}"), "has no time in it")

    # `gglib config paths`, `model inspect`, `ps`, and a line fit for a pull request.
    settings = common.read_settings("version = 0.38.0-rc.1\nnot a setting\nresource_root = /a b\n")
    check("paths are read by key", settings == {"version": "0.38.0-rc.1", "resource_root": "/a b"}, settings)
    check("a shown line has no backtick or control character", common.plain("a`b\x1b[0mc\n") == "ab[0mc")
    inspected = "  Family : FLUX.1\n    VAE          : missing\n    CLIP-L       : /c (no file there)\n    T5-XXL       : /t\n  Serving        : yes (port 9000)\n"
    check("what an image model lacks is read", models.lacking(inspected) == ["VAE", "CLIP-L"], models.lacking(inspected))
    check("a loaded model is told", models.is_loaded(inspected) and not models.is_loaded("  File : /x\n"))
    family = (models.family_of(inspected, "flux1"), models.family_of("  File : /x\n", "flux1"))
    check("a family is named as `inspect` names it, else as the library does", family == ("FLUX.1", "flux1"), family)
    alike = [{"id": number, "size": 5, "loaded": False} for number in (12, 9)]
    check("of a family's models of one size, the lowest id is taken", models.picked(alike)["id"] == 9, models.picked(alike))
    check("an elapsed time is read", [common.seconds_of(t) for t in ("00:07", "01:02:03", "2-00:00:01")] == [7, 3723, 172801])
    server = "/a b/bin/sd-server"
    others = f"9 01:00 {server}.old --listen-port 9\n10 01:00 {server}-1176 --listen-port 9\n11 01:00 less {server}\n"
    with mock.patch.object(common, "run", return_value=(0, f"{others}7 00:01 {server}\n8 00:01 {server} --listen-port 9001\n")):
        found = [(process["pid"], process["port"]) for process in common.processes(server)]
    check("a server's processes are those of its program, by its whole path", found == [(7, None), (8, 9001)], found)
    check("failed tests are read", pull.failed_tests("test a::b ... ok\n12Z test a::c ... FAILED\n") == {"c"})

    # What was used in a span: rows outside it do not count, and a picture is
    # a tool's row that starts `Drew`.
    with tempfile.TemporaryDirectory() as folder:
        path = os.path.join(folder, "gglib.db")
        with contextlib.closing(sqlite3.connect(path)) as db, db:
            db.execute("CREATE TABLE chat_messages (role TEXT, content TEXT, created_at TEXT)")
            rows = [("assistant", "before", "09:29:59"), ("tool", "Drew 1 image", "09:29:59"), ("user", "hi", "09:31:00"),
                    ("assistant", "in it", "09:31:05"), ("tool", "read 3 files", "09:32:00"), ("tool", "Drew 2 images", "09:33:00"),
                    ("assistant", "after", "09:40:01"), ("tool", "Drew 1 image", "09:40:01")]
            db.executemany("INSERT INTO chat_messages VALUES (?, ?, ?)", [(r, c, f"2026-11-17 {t}") for r, c, t in rows])
        span = (at.timestamp(), at.timestamp() + 600)
        used = common.used_since(path, *span)
        check("replies and pictures of the span are counted", used == {"replies": 1, "pictures": 1}, used)
        refused("a database that is not there", lambda: common.used_since(os.path.join(folder, "none.db"), *span), "could not be read")


def picture_files(results: Results) -> None:
    check, refused = results.check, results.refused
    with tempfile.TemporaryDirectory() as folder:
        path = os.path.join(folder, "a.png")
        # A row of each filter, undone by hand: 2x5, grey.
        raw = bytes([0, 10, 20, 1, 10, 20, 2, 1, 2, 3, 1, 2, 4, 1, 2])
        want = [bytes([10, 20]), bytes([10, 30]), bytes([11, 32]), bytes([6, 21]), bytes([7, 23])]
        pictures.write(path, 2, 5, 0, [b"\0\0"] * 5)
        with mock.patch.object(pictures, "unpacked", return_value=raw):
            got = pictures.read(path).rows
        check("each row filter is undone", got == want, [list(row) for row in got])

        # The last filter's three choices: above, left, and the corner.
        for above, line, row in (([9, 9], [1, 200], [10, 210]), ([10, 10], [5, 0], [15, 15]), ([20, 21], [255, 0], [19, 20])):
            got = bytearray(line)
            pictures.unfilter(4, got, bytes(above), 1)
            check(f"the nearest of three is taken over {above}", list(got) == row, list(got))

        black, white = bytes(30), b"\xff" * 30
        pictures.write(path, 10, 4, 2, [black, black, black, white])
        old = pictures.read(path)
        check("a picture is read back", (old.size, old.rows, old.chunks) == ("10x4", [black] * 3 + [white], ["IHDR", "IDAT", "IEND"]))
        new = pictures.Picture(10, 4, 2, [black, black, bytes([0, 5, 0]) + bytes(27), white], [])
        check("one pixel of forty differs, by five", pictures.difference(old, new) == (1 / 40, 5), pictures.difference(old, new))
        check("a picture does not differ from itself", pictures.difference(old, old) == (0, 0))
        check("two sizes are not compared", pictures.difference(old, pictures.Picture(4, 10, 2, [], [])) is None)
        pictures.side_by_side(old, new, path)
        check("a pair is both and a gap wide", pictures.read(path).size == "28x4")

        def unreadable(name: str, data: bytes, words: str) -> None:
            with open(path, "wb") as handle:
                handle.write(data)
            detail = sd.Checks.wrong_with(path, "10x4") or ""
            check(name, words in detail, detail)

        pictures.write(path, 10, 4, 2, [black] * 4)
        with open(path, "rb") as handle:
            good = handle.read()
        check("a good picture has nothing wrong", sd.Checks.wrong_with(path, "10x4") is None)
        check("another size is wrong", "20x4 was asked for" in (sd.Checks.wrong_with(path, "20x4") or ""))
        unreadable("a file that is no PNG", b"GIF89a", "it is not a PNG")
        unreadable("a picture cut short", good[:-6], "cut short")
        unreadable("a picture with a changed byte", good.replace(b"IDAT", b"IDAT\1", 1)[:-1], "not match its checksum")

        # The same picture with other bytes in a chunk it must have.
        def chunk(kind: bytes, body: bytes) -> bytes:
            return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))

        before, pixels = good[:33], good[41:-16]
        check("a picture taken apart and put together is the same", before + chunk(b"IDAT", pixels) + chunk(b"IEND", b"") == good)
        unreadable("a picture with text in its end", before + chunk(b"IDAT", pixels) + chunk(b"IEND", b"a path"), "IEND chunk is not empty")
        unreadable("a picture with text after its pixels", before + chunk(b"IDAT", pixels + b"a path") + chunk(b"IEND", b""), "6 bytes after its pixels")
        unreadable("a picture with pixels missing", before + chunk(b"IDAT", pixels[:-6]) + chunk(b"IEND", b""), "do not unpack")
        pictures.write(path, 10, 4, 2, [black] * 4, [(b"tEXt", b"parameters\0a path")])
        check("a picture with text in it", "tEXt" in (sd.Checks.wrong_with(path, "10x4") or ""), sd.Checks.wrong_with(path, "10x4"))


def added(results: Results) -> None:
    check = results.check
    rows = additions.rows_for("sd", NEW_RELEASE, ["--max-ram", "--max-steps", "/loras", "/sdcpp/v1/jobs/new"])
    want = {"--max-ram": "", "--max-steps": "sd-recipes", "/loras": "", "/sdcpp/v1/jobs/new": "sd-recipes"}
    check("additions are matched by engine_pin_overlaps.sh", rows == want, rows)
    # Nothing is matched where the rows cannot be read, which is not the same as matching none.
    with tempfile.TemporaryDirectory() as folder:
        matcher = os.path.join(folder, "scripts", "engine_pin_overlaps.sh")
        table = os.path.join(folder, "contracts", "upstream", "overlaps.json")
        os.makedirs(os.path.dirname(matcher))
        shutil.copy(common.script("engine_pin_overlaps.sh"), matcher)
        with open(os.path.join(SCRIPTS, "..", "contracts", "upstream", "overlaps.json"), encoding="utf-8") as handle:
            whole = handle.read()
        no_jq = os.path.join(folder, "bin")
        plant_file(os.path.join(no_jq, "jq"), "#!/bin/sh\nexit 127\n")
        os.chmod(os.path.join(no_jq, "jq"), 0o755)

        def matched(name: str, text: str | None, row: str, path: str = os.environ["PATH"]) -> None:
            if text is not None:
                plant_file(table, text)
            with mock.patch.object(additions, "script", return_value=matcher), mock.patch.dict(os.environ, PATH=path):
                found = additions.listed("sd", NEW_RELEASE, {"--max-ram"}, set(), {})
            check(f"an addition is {'matched' if not row else 'asked about alone'} with {name}",
                  found[0]["row"] == row and additions.does_nothing(found[0]) == (not row), found)

        matched("no rows", None, "unread")
        matched("the rows", whole, "")
        matched("no jq", whole, "unread", f"{no_jq}{os.pathsep}{os.environ['PATH']}")
        matched("rows cut short", whole[:len(whole) // 2], "unread")
        matched("an empty file of rows", "", "unread")
        with mock.patch.object(additions, "run", side_effect=Refusal("it did not finish")):
            matched("a match that does not finish", whole, "unread")
        with mock.patch.object(additions, "run", return_value=(1, "--max-ram\t\n")):
            matched("a match that fails after it answers", whole, "unread")
    for name, row, get, quiet in (
        ("--max-ram", "", None, True), ("--no-cache", "", None, False), ("--disable-x", "", None, False),
        ("--steps-x", "sd-recipes", None, False), ("--x", "unread", None, False), ("/a", "", "401", True), ("/a", "", "403", True), ("/a", "", "500", False),
        ("/a", "", "200", False), ("/a", "", "not asked", False), ("/a", "", "no answer (TimeoutError)", False),
    ):
        check(f"{name} ({row or 'no row'}, {get}) is {'' if quiet else 'not '}taken as doing nothing",
              additions.does_nothing({"name": name, "row": row, "get": get}) == quiet)

    # Of four routes, the one whose GET was refused is accepted with one Enter, and each other is asked about.
    statuses = {"/refused": 403, "/missing": 404, "/post-only": 405, "/open": 200}
    with answering(statuses) as (port, asked):
        found = [{"name": route, "row": "", "get": additions.ask_route(port, route)} for route in statuses]
    check("each route is asked with one GET", asked == list(statuses), asked)

    def answer(question: str) -> str:
        return "" if question.startswith("Press Enter") else "2" if question.startswith("1, 2") else "a note"

    decisions, said = heard(lambda: approval.decided(found, answer))
    want = {route: approval.NOTHING if route == "/refused" else f"{approval.USE}: a note" for route in statuses}
    check("a route is off only when its GET is refused", decisions == want, decisions)
    together, _, alone = said.partition("\n\n")
    check("the refused route alone is in the one-Enter group", "/refused" in together and not any(r in together for r in list(statuses)[1:]), said)
    untold = [line.split(",")[0] for line in alone.splitlines() if additions.CANNOT_TELL in line]
    check("a 404 and a 405 are said to tell nothing", untold == ["/missing", "/post-only"], said)

    # A server's routes, printed as contracts/upstream/<engine>/routes.txt holds them.
    with tempfile.TemporaryDirectory() as folder:
        server = os.path.join(folder, "sd-server")
        text = [b"/v1/models", b"/sdcpp/v1/jobs/([A-Za-z0-9_\\-]+)/cancel", b"/slots/:id_slot", b"/usr/lib/ssl", b"/lib64/ld-linux-x86-64.so.2", b"/loras", b"/a (note)"]
        with open(server, "wb") as handle:
            handle.write(b"\0" + b"\0".join(text) + b"\0")
        code, said = heard(lambda: additions.list_routes(server) or 0)
        want = "/loras\n/sdcpp/v1/jobs/{id}/cancel\n/slots/:id_slot\n/v1/models\n"
        check("a server's routes are printed, sorted", (code, said) == (0, want), said)
        plant_file(server, "no server")
        results.refused("a file with no route", lambda: additions.list_routes(server), "holds no route")
        results.refused("a server that is not there", lambda: additions.list_routes(os.path.join(folder, "none", "x")), "could not be read")

    rows = additions.rows_for("sd", NEW_RELEASE, sorted(REAL_DOWNLOADS | REAL_UNMATCHED))
    check("sd-server's downloader is a row's", rows == {**dict.fromkeys(REAL_DOWNLOADS, "sd-download"), **dict.fromkeys(REAL_UNMATCHED, "")}, rows)

    old, new = os.path.expanduser(REAL_OLD), os.path.expanduser(REAL_NEW)
    lines = tuple((common.version_of("sd", path) or "").rpartition(", ")[2] for path in (old, new))
    if lines == REAL_LINES:
        found = additions.between(old, new)
        check("the real new flags are read", found["flags"] == REAL_FLAGS, sorted(found["flags"]))
        check("the real new routes are read", found["routes"] == REAL_ROUTES, sorted(found["routes"]))
        rows = additions.rows_for("sd", "master-1288-addada6", sorted(found["flags"] | found["routes"]))
        near = {name for name, row in rows.items() if row == "sd-download"}
        check("the real downloader is a row's, and nothing else is", near == REAL_DOWNLOADS, near)
        check("two real flags match no row", all(rows.get(name) == "" for name in REAL_UNMATCHED), rows)
    else:
        print("  the two real sd-server releases are not on this machine, so what one added was read on planted ones alone", file=sys.stderr)


# --- The commands -------------------------------------------------------------


def a_good_run(results: Results, machine: Planted) -> None:
    check, refused = results.check, results.refused
    with answering() as (port, asked):
        machine.port = port
        machine.behave(candidate={"slow_steps": True})
        code, said = heard(lambda: runner.start(9, None, ""))
    trial = machine.trial()
    state_now = trial.state
    failed = [c for c in state_now["checks"] if not c["ok"]]
    check("a good run passes", code == 0 and state_now["status"] == state.DONE and not failed, (code, said, failed))
    check("every check is made on both sides", len(state_now["checks"]) == 16, len(state_now["checks"]))
    check("the candidate stays installed", machine.line() == NEW_LINE, machine.line())
    check("the old engine is saved", common.version_of("sd", trial.saved_server) == OLD_LINE)
    check("the red checks of a bump are expected", "expected: Test (Rust) is red" in said and "NOT EXPECTED" not in said, said)
    check("files the trial does not use are named", "It also changes README.md." in said, said)
    check("a model that lacks a file is left out", "Half a model (id 8) is left out: it lacks VAE" in said, said)
    check("a run ends with the approve command", "make engine-trial-approve PR=9" in said, said)
    with open(trial.path("run.log"), encoding="utf-8") as handle:
        redraws = [line for line in handle if " --from " in line]
    from_old = [line for line in redraws if f"--from {trial.path('old', '7-plain.png')} " in line]
    check("both engines redraw the old engine's picture", len(from_old) == len(redraws) == 4, redraws)
    with open(trial.path("new", "7-stopped.log"), encoding="utf-8") as handle:
        stopped = handle.read()
    check("a draw is stopped at its third step", stopped.endswith("stopped at step 3\n"), stopped)
    names = [(a["name"], a["row"], a["get"]) for a in state_now["additions"]]
    check("the additions are read", names == [("--max-ram", "", None), ("/loras", "", "403")], names)
    check("a new route is asked once, and an old one is not", asked == ["/loras"], asked)
    check("what went is read", state_now["gone"] == ["--gone", "/gone-route"], state_now["gone"])
    pair = state_now["compared"][0]["pairs"]["plain"]
    check("the pictures are compared", (pair["share"], pair["largest"]) == (0.25, 9), pair)
    check("one seed draws one picture", state_now["compared"][0]["same_twice"] is True)
    pairs = sorted(os.listdir(trial.path("pairs")))
    check("each pair is written", pairs == ["7-masked.png", "7-plain.png", "7-redraw.png", "7-words.png"], pairs)
    cut = state_now["cut"][0]
    check("a cut model file is tried on both", (cut.get("old"), cut.get("new")) == ("starts and listens", "refuses it at startup"), cut)
    with open(trial.path("report.md"), encoding="utf-8") as handle:
        report_text = handle.read()
    check("the report has the run", all(words in report_text for words in (OLD_LINE, NEW_LINE, "25.0%", "`/loras`", "a cut model file")))
    refused("a second run over the candidate", lambda: runner.start(9, None, ""), "was tried already", "engine-trial-revert PR=9")

    # The comment, with nothing about this machine or this minute in it.
    trial.state.update(finished=trial.state["started"] + 2940)
    trial.save()
    with contextlib.closing(sqlite3.connect(os.path.join(machine.data, "gglib.db"))) as db, db:
        db.execute("INSERT INTO chat_messages (role, content, created_at) VALUES ('assistant', 'after the run', datetime('now', '+1 day'))")
    with mock.patch.object(approval, "this_machine", return_value="macOS 27.2 arm64"):
        code, printed = heard(lambda: approval.approve(9, True))
        with open(FIXTURE, encoding="utf-8") as handle:
            check("the comment is scripts/fixtures/engine-trial-comment.txt", printed == handle.read(), printed)
        approvals(results, machine, trial, printed)

    code, said = heard(lambda: runner.revert(9))
    check("revert puts the old engine back", code == 0 and machine.line() == OLD_LINE, (said, machine.line()))
    refused("a second revert", lambda: runner.revert(9), "is back already")
    refused("an approval after a revert", lambda: approval.approve(9, True), "no trial of pull request 9 is finished here")


def approvals(results: Results, machine: Planted, trial: state.Trial, printed: str) -> None:
    check, refused = results.check, results.refused

    def answers(*given: str):
        left = list(given)
        return lambda _question: left.pop(0) if left else ""

    posted = os.path.join(machine.root, "posted.md")
    refused("pairs that look wrong", lambda: approval.approve(9, False, answers("n")), "the pairs did not look right")
    refused("additions not accepted", lambda: approval.approve(9, False, answers("y", "no")), "were not accepted")
    refused("another release typed", lambda: approval.approve(9, False, answers("y", "", "yes")), "the release typed was not")
    check("a refused approval posts nothing", not os.path.exists(posted))
    code, _ = heard(lambda: approval.approve(9, False, answers("y", "", NEW_RELEASE)))
    with open(posted, encoding="utf-8") as handle:
        check("what is posted is what --print shows", code == 0 and handle.read() == printed)

    # An addition a person decides, and a commit after the run with a flag and a route the run did not see.
    trial.state["additions"].append({"name": "/sdcpp/v1/jobs/new", "row": "sd-recipes", "get": "404"})
    trial.save()
    written = report.written(trial)
    check("the report says what a 404 does not tell", f"Of a route that answered 404 or 405, {additions.CANNOT_TELL}." in written, written)
    machine.commit(LATER_COMMIT, NEW_RELEASE, ["--max-ram <string>", "--no-late"], ["/loras", "/late"])
    machine.pull(LATER_COMMIT)
    _, printed = heard(lambda: approval.approve(9, True))
    undecided = json.loads(printed.split("```json\n")[1].split("```")[0])["decisions"]
    want = {"--max-ram": "nothing to do", "/loras": "nothing to do", "/sdcpp/v1/jobs/new": "undecided", "--no-late": "undecided", "/late": "undecided"}
    check("--print leaves what a person decides undecided", undecided == want, undecided)
    refused("an addition not decided", lambda: approval.approve(9, False, answers("y", "", "")), "was not decided")
    code, said = heard(lambda: approval.approve(9, False, answers("y", "", "4", "3", "", "#12 `x`", "1", "2", "#13", NEW_RELEASE)))
    with open(posted, encoding="utf-8") as handle:
        facts = json.loads(handle.read().split("```json\n")[1].split("```")[0])
    want.update({"/sdcpp/v1/jobs/new": "it replaces gglib's code: #12 x", "--no-late": "nothing to do", "/late": "gglib should use it: #13"})
    check("the decisions are posted", facts["decisions"] == want, facts["decisions"])
    check("the commit approved is the pull request's head now", facts["head"] == LATER_COMMIT, facts["head"])
    check("what changed since the run is shown", "since the run: README.md" in said, said)

    machine.commit(LATER_COMMIT, NEW_RELEASE, ["--max-ram <string>"], ["/loras"])
    listed = os.path.join(machine.root, "commits", LATER_COMMIT, "contracts/upstream/sd/routes.txt")
    plant_file(listed, "")
    refused("an empty list of routes", lambda: approval.approve(9, True), "sd/routes.txt lists nothing at the pull request's head")
    os.unlink(listed)
    refused("no list of routes", lambda: approval.approve(9, True), "sd/routes.txt could not be read at the pull request's head")

    machine.commit(LATER_COMMIT, "master-1098-b521db4", [], [])
    refused("a pull request that proposes another release", lambda: approval.approve(9, True), "now proposes", "master-1098-b521db4")
    machine.pull(HEAD_COMMIT)
    with mock.patch.object(approval, "installed", return_value=("{}", OLD_LINE)):
        refused("an engine that is not the candidate", lambda: approval.approve(9, True), "does not say it is master-1094-3bad892")


def runs_that_fail(results: Results, machine: Planted) -> None:
    check, refused = results.check, results.refused
    engine = os.path.join(machine.data, ".sd")

    def restored(name: str, status: str) -> None:
        now = machine.trial().state["status"]
        check(f"{name}: the old engine is back", machine.line() == OLD_LINE and os.path.isfile(f"{engine}/sd-config.json"), machine.line())
        check(f"{name}: the state says so", now == status, now)

    machine.behave(install_fails=True)
    refused("an install that fails", lambda: runner.start(9, None, "7"), "the download stopped", f"The old engine is back: {OLD_LINE}")
    restored("an install that fails", state.PUT_BACK)

    machine.behave(candidate={"started_ago": 1000})
    refused("an engine from before the install", lambda: runner.start(9, None, ""), "from before the engine under test", "is back")
    restored("an engine from before the install", state.PUT_BACK)
    drawn = [c["name"] for c in machine.trial().state["checks"] if c["side"] == sd.NEW]
    check("an engine from before the install is refused at its first draw", not drawn, drawn)

    # A row of a picture for each second the run may take, saved before the
    # chat that draws none, and a server that ends before the folders are read.
    with contextlib.closing(sqlite3.connect(os.path.join(machine.data, "gglib.db"))) as db, db:
        db.executemany(
            "INSERT INTO chat_messages (conversation_id, role, content, created_at) VALUES (27, 'tool', 'Drew 1 image', datetime('now', ?))",
            [(f"+{second} seconds",) for second in range(600)],
        )
    machine.behave(candidate={"writes_text": True, "fails_seed": 12, "folder": True, "stop_exit": 0, "silent_chat": True,
                              "ends_after": ["chat"]})
    code, said = heard(lambda: runner.start(9, None, ""))
    check("a candidate that fails is not recommended", code == 1 and "Do not approve it" in said, said)
    for words in ("plain: the picture holds more than the picture: tEXt", "masked: exit 1: the render failed",
                  "stopped: exit 0 when stopped, not 130", "chat: Chat saved no picture", f"folders: made {machine.root}/cwd/output"):
        check(f"a candidate that fails is blocked for {words}", f"  - Z-Image-Turbo: {words}" in said, said)
    check("a candidate that fails gets no approve command", "engine-trial-approve" not in said, said)
    with open(machine.trial().path("report.md"), encoding="utf-8") as handle:
        report_text = handle.read()
    check("a candidate that fails is reported", "FAILED: exit 1" in report_text and "The old engine is back" in report_text)
    restored("a candidate that fails", state.BLOCKED)
    refused("an approval of a candidate that failed", lambda: approval.approve(9, True), "failed a check")

    machine.behave(candidate={"ends_early": True, "ends_after": ["draw", "chat"]})
    with mock.patch.dict(sd.DRAWS, {"plain": sd.DRAWS["plain"]}, clear=True):
        code, said = heard(lambda: runner.start(9, None, ""))
    for words in ("stopped: it never came to a third step", "folders: no sd-server's working directory could be read"):
        check(f"a candidate is blocked for {words}", code == 1 and f"  - Z-Image-Turbo: {words}" in said, said)
    restored("a server that is never seen", state.BLOCKED)

    # Stopped from outside, while the candidate is installed and drawing.
    machine.behave()
    for number in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
        argv = [sys.executable, os.path.join(SCRIPTS, "engine_trial.py"), "run", "9"]
        with open(os.path.join(machine.root, "stopped.txt"), "w+", encoding="utf-8") as out:
            running = subprocess.Popen(argv, stdout=out, stderr=out, start_new_session=True)
            deadline = time.monotonic() + 60
            while running.poll() is None and time.monotonic() < deadline:
                out.seek(0)
                if "new Z-Image-Turbo: plain" in out.read():
                    running.send_signal(number)
                    break
                time.sleep(0.05)
            try:
                code = running.wait(timeout=60)
            finally:
                if running.poll() is None:
                    running.kill()
                    running.wait()
            out.seek(0)
            said = out.read()
        check(f"a run stopped by {number.name} says so", code == 1 and f"stopped by {number.name}" in said and "is back" in said, said)
        restored(f"a run stopped by {number.name}", state.PUT_BACK)

    # A run that was killed outright: the candidate is installed, and nothing put it right.
    trial = machine.trial()
    trial.state["status"] = state.RUNNING
    trial.save()
    shutil.rmtree(engine)
    shutil.copytree(os.path.join(machine.root, "releases", NEW_RELEASE), engine)
    refused("a run after one that was killed", lambda: runner.start(None, "sd", ""), "engine-trial-revert PR=9")
    heard(lambda: runner.revert(9))
    restored("a run that was killed, reverted", state.PUT_BACK)


@contextlib.contextmanager
def batches(after=lambda _checks, _side, _model: None):
    """Two image models, and each batch of checks a note of its side and model, then `after`: the steps around them, alone."""
    made: list[tuple[str, int]] = []
    image_models = models.image_models

    def two(*given: object) -> tuple[list[dict], list[str]]:
        (model,), left_out = image_models(*given)
        return [model, {**model, "id": 70}], left_out

    def batch(checks: sd.Checks, side: str, model: dict) -> None:
        made.append((side, model["id"]))
        after(checks, side, model)

    with mock.patch.object(models, "image_models", two), mock.patch.object(sd.Checks, "batch", batch):
        yield made


def copying(then):
    """`shutil.copytree`, with `then` called on the name and the path of each copy made."""
    copytree = shutil.copytree

    def copy(source: str, to: str, *given: object, **named: object) -> str:
        made = copytree(source, to, *given, **named)
        then(os.path.basename(to), to)
        return made

    return mock.patch.object(shutil, "copytree", copy)


def steps_held(results: Results, machine: Planted) -> None:
    """What each step of a run is held to, and signals at the worst moments."""
    check, refused = results.check, results.refused
    run = lambda: runner.start(9, None, "")  # noqa: E731

    def send(*numbers: int) -> None:
        for number in numbers:
            os.kill(os.getpid(), number)

    every = (signal.SIGINT, signal.SIGTERM, signal.SIGHUP)

    # The saved copy is read back before anything is installed.
    with batches() as made, copying(lambda name, path: machine.spoil(path) if name == "saved" else None):
        refused("a copy that is not the engine", run, f"the copy of the installed engine says {NEW_LINE}", "Nothing was installed yet")
    check("a copy that is not the engine stops the run", not made, made)

    # The installed engine is read before each batch, and after the install.
    for side, release, wanted in ((sd.OLD, NEW_RELEASE, OLD_LINE), (sd.NEW, OLD_RELEASE, NEW_RELEASE)):
        with batches(lambda _checks, now, _model: machine.install(release) if now == side else None) as made:
            refused(f"an engine changed under the {side} checks", run, f"this step is of {wanted}", "is back")
        check(f"an engine changed under the {side} checks is not checked", made.count((side, 7)) == 1 and (side, 70) not in made, made)
        check(f"an engine changed under the {side} checks is put right", machine.line() == OLD_LINE, machine.line())
    machine.behave(install_does_nothing=True)
    with batches() as made:
        refused("an install that changed nothing", run, f"says {OLD_LINE}, and this step is of {NEW_RELEASE}")
    with open(machine.trial().path("run.log"), encoding="utf-8") as handle:
        check("an install that changed nothing is found before the candidate's checks", "Checking the candidate" not in handle.read())

    # A signal as a run that is stopping, or that failed, comes to put the engine back.
    unstoppable = runner.unstoppable

    def pressed():
        send(signal.SIGTERM)
        return unstoppable()

    machine.behave()
    with batches(lambda _checks, side, _model: send(signal.SIGHUP) if side == sd.NEW else None):
        with mock.patch.object(runner, "unstoppable", pressed):
            refused("a second signal", run, "stopped by SIGHUP", f"The old engine is back: {OLD_LINE}")
    check("a second signal: the old engine is back", machine.line() == OLD_LINE, machine.line())
    machine.behave(install_fails=True)
    with batches(), mock.patch.object(runner, "unstoppable", pressed):
        refused("a signal after a failure", run, "stopped by SIGTERM", f"The old engine is back: {OLD_LINE}")
    check("a signal after a failure: the old engine is back", machine.line() == OLD_LINE, machine.line())

    # Signals while it is put back do not interrupt that.
    log = state.Trial.log

    def logged(trial: state.Trial, text: str) -> None:
        if text.startswith("stopped: "):
            send(*every)
        log(trial, text)

    with batches(), mock.patch.object(state.Trial, "log", logged):
        refused("signals as a failed run ends", run, "the download stopped", f"The old engine is back: {OLD_LINE}")
    machine.behave()
    with batches(lambda checks, side, model: checks.add(side, model, "plain", side == sd.OLD, "planted")):
        with copying(lambda name, _path: send(*every) if name == "incoming" else None):
            try:
                code, said = heard(run)
            except (Refusal, runner.Stopped) as stopped:
                code, said = None, str(stopped)
    now = machine.trial().state["status"]
    check("signals while an engine is put back do nothing", (code, now, machine.line()) == (1, state.BLOCKED, OLD_LINE), (now, said))

    # A trial that runs, one that was killed, and neither.
    def left(**fields: object) -> state.Trial:
        trial = machine.trial()
        trial.state.update({"status": state.RUNNING, "pid": 5151, "installs": True, "saved": True, **fields})
        trial.save()
        return trial

    def unfinished() -> None:
        state.refuse_unfinished(machine.settings())

    left()
    machine.behave(programs={"5151": "python3 ./scripts/engine_trial.py run 9"})
    refused("a run beside another", unfinished, "a trial is running already (9, process 5151)")
    refused("a revert of a trial that runs", lambda: runner.revert(9), "that trial is running now (process 5151)")
    machine.behave(programs={"5151": "less notes.txt"})
    refused("a run after one that was killed, its number another program's", unfinished, "stopped before it finished", "revert PR=9")
    machine.behave()
    refused("a run after one that was killed", unfinished, "stopped before it finished", "revert PR=9")
    for name, fields in (("saved nothing", {"saved": False}), ("installs nothing", {"installs": False}), ("finished", {"status": state.DONE})):
        left(**fields)
        try:
            unfinished()
        except Refusal as refusal:
            check(f"a trial that {name} does not stop the next", False, refusal)
    left(saved=False)
    refused("a revert of a trial that saved nothing", lambda: runner.revert(9), "before it installed anything")

    # The saved engine is read before it is put back, and what was put back after.
    trial = left()
    machine.install(NEW_RELEASE)
    with copying(lambda name, path: machine.spoil(path) if name == "incoming" else None):
        refused("an engine put back that is another", lambda: runner.revert(9), f"the engine put back says {NEW_LINE}")
    heard(lambda: runner.revert(9))
    check("a killed trial is reverted", (machine.line(), machine.trial().state["status"]) == (OLD_LINE, state.PUT_BACK), machine.line())
    left()
    machine.install(NEW_RELEASE)
    installed = os.stat(trial.server).st_ino
    machine.spoil(trial.path("saved"))
    refused("a saved engine that is not whole", lambda: runner.revert(9), "is not whole, so it was not put back")
    check("a saved engine that is not whole is left where it is", os.stat(trial.server).st_ino == installed)


def rehearsal(results: Results, machine: Planted) -> None:
    check, refused = results.check, results.refused
    with open(os.path.join(machine.root, "plan.json"), "w", encoding="utf-8") as handle:
        json.dump({"engine": "sd", "port": 1, "install_fails": True}, handle)
    code, said = heard(lambda: runner.start(None, "sd", "7"))
    check("a rehearsal passes with nothing installed", code == 0 and machine.line() == OLD_LINE, said)
    check("a rehearsal names no approve command", "engine-trial-approve" not in said, said)
    now = machine.trial("rehearsal-sd").state
    check("a rehearsal finds nothing added", not now["additions"] and not now["gone"], now["additions"])
    refused("a model that is not an image model", lambda: runner.start(None, "sd", "4"), "4 is not the id of an image model")
    refused("a model asked for that lacks a file", lambda: runner.start(None, "sd", "8"), "it lacks VAE")
    machine.pull(HEAD_COMMIT, red="Clippy")
    found = pull.red_checks(pull.pull_request(9))
    check("another red check is not expected", [ok for _, ok, _ in found] == [False, False], found)


def families(results: Results, machine: Planted) -> None:
    """One image model of each family, and the question where a family has more than one."""
    check, refused = results.check, results.refused
    program, database = common.gglib(), os.path.join(machine.data, "gglib.db")
    asked: list[str] = []

    def answers(*given: str):
        left = list(given)

        def answer(question: str) -> str:
            asked.append(question)
            return left.pop(0) if left else ""

        return answer

    def chosen(typed: str = "", named: str = "") -> tuple[list[int], list[str]]:
        found, said = models.image_models(program, database, named, answers(typed))
        return [model["id"] for model in found], said

    left_out = "Half a model (id 8) is left out: it lacks VAE"
    ids, said = chosen()
    check("one image model of each family asks nothing", (ids, said, asked) == ([7], [left_out], []), (ids, said, asked))

    # A second model of 7's family, on a smaller file, and one of another family that `inspect` does not name.
    plant_file(os.path.join(machine.root, "small.gguf"), "a model\n" * 50)
    with contextlib.closing(sqlite3.connect(database)) as db, db:
        more = [(9, "Z-Image-Base", f"{machine.root}/small.gguf", "z-image", "[]"), (10, "Flux one", f"{machine.root}/image.gguf", "flux1", "[]")]
        db.executemany("INSERT INTO models VALUES (?, ?, ?, ?, ?)", more)
    ids, said = chosen()
    check("with none loaded, the smallest of a family is taken", ids == [9, 10], ids)
    listed = asked[-1]
    shown = all(part in listed for part in ("Z-Image  ", "* 9 ", "Z-Image-Turbo", "flux1", "* 10", "(9 10)"))
    check("the question lists each family's models, with the picks marked", shown and "* 7" not in listed and "Half a model" not in listed, listed)
    passed = "Z-Image-Turbo (id 7) is passed over: another Z-Image model is drawn with"
    check("what is set aside is said, a missing file first", said == [left_out, passed], said)

    running = os.path.join(machine.root, "running.json")
    plant_file(running, "{}")
    ids, _ = chosen()
    check("a loaded model is taken before a smaller one", ids == [7, 10] and "* 7" in asked[-1] and "loaded" in asked[-1], (ids, asked[-1]))
    os.unlink(running)

    ids, said = chosen("7, 9")
    check("ids typed take the picks' place, any number of a family", ids == [7, 9], ids)
    check("a family none is drawn of is said", said[-1] == "Flux one (id 10) is passed over, and no flux1 model is drawn with", said)
    refused("an id typed of a model that lacks a file", lambda: chosen("8"), "8 is not the id of an image model that has its files (7, 9, 10)")
    refused("a word typed that is no id", lambda: chosen("both"), "both is not the id of an image model that has its files")
    before = len(asked)
    ids, said = chosen(named="9 7")
    check("models named outright are taken, and nothing is asked", (ids, said, len(asked)) == ([7, 9], [], before), (ids, said))

    def nowhere(_question: str) -> str:
        raise common.NoTerminal("there is no terminal to ask on")

    found, said = models.image_models(program, database, "", nowhere)
    told = [line for line in said if line.startswith("With no terminal to ask on")]
    check("with no terminal the picks are taken, and a line says so", [model["id"] for model in found] == [9, 10] and len(told) == 1, said)
    found, said = models.image_models(program, database, "")
    check("with no question to ask the picks are taken", [model["id"] for model in found] == [9, 10] and said == [left_out, passed], said)

    # A run asks before it touches anything, draws with what was typed, and its report names the rest.
    before = len(asked)
    code, said = heard(lambda: runner.start(None, "sd", "", answers("7")))
    trial = machine.trial("rehearsal-sd")
    drawn = [model["id"] for model in trial.state["models"]]
    check("a run asks once, and draws with what was typed", (code, drawn, len(asked)) == (0, [7], before + 1), (code, drawn, said))
    aside = trial.state["set_aside"]
    check("a run says what it set aside", len(aside) == 3 and all(f"  {line}" in said for line in aside), (aside, said))
    with open(trial.path("report.md"), encoding="utf-8") as handle:
        report_text = handle.read()
    check("the report names what was set aside", all(f"- {line}" in report_text for line in aside), report_text)
    del trial.state["set_aside"]
    older = report.written(trial)
    check("a trial run before this was kept still has its report", "- Models checked: Z-Image-Turbo" in older and "passed over" not in older, older)
    check("a run is asked on the terminal unless told otherwise", runner.start.__defaults__ == (common.on_terminal,), runner.start.__defaults__)


def streams(results: Results) -> None:
    """Reading a streamed reply, and what is wrong with one."""
    check = results.check

    def read(frames: list[dict], done: bool = True) -> dict:
        lines = [f"data: {json.dumps(frame)}\n".encode() for frame in frames] + ([b"data: [DONE]\n"] if done else [])
        return endpoint.gathered(lines, time.monotonic())

    good = read(frames_of({}))
    check("a call's parts are joined", good["calls"] == [{"name": "get_weather", "arguments": '{"city": "Paris"}'}], good)
    check("thinking and words are kept apart", (good["thinking"], good["content"]) == ("The user", "I will look."), good)
    check("the engine's own speed is taken", (good["rate"], good["tokens"]) == (40.0, 30), good)
    check("a good reply has nothing wrong", llama.wrong_with(good) is None, llama.wrong_with(good))
    for name, how, words in (
        ("a reply with no call", {"no_call": True}, "no tool call came"),
        ("arguments cut short", {"arguments_end": '"Par'}, "are not a JSON object"),
        ("thinking split over two frames", {"words": ["<thi", "nk>hm"]}, "holds <think>"),
        ("a call of another function", {"call_name": "get_time"}, "the call is of get_time, not get_weather"),
        *((f"{mark} in the text", {"words": [f"hm {mark} ok"]}, f"holds {mark}")
          for mark in ("<think>", "</think>", "[THINK]", "[/THINK]", "<|channel|>", "<|channel>", "<tool_call>")),
    ):
        wrong = llama.wrong_with(read(frames_of(how)))
        check(f"{name} is wrong", words in (wrong or ""), wrong)
    with open(os.path.join(SCRIPTS, "..", "crates", "gglib-core", "src", "normalize", "residue.rs"), encoding="utf-8") as handle:
        listed = handle.read().split("KNOWN_RESIDUE_MARKERS: &[&str] = &[", 1)[1].split("];", 1)[0]
    check("a call's marks are gglib's own", listed.split('"')[1::2] == list(llama.CALLS), listed)
    check("a stream cut short is wrong", "before it said it was done" in (llama.wrong_with(read(frames_of({}), False)) or ""))
    broken = read([{"error": {"message": "out of memory"}}])
    check("a stream that fails is wrong", "out of memory" in (llama.wrong_with(broken) or ""), broken)
    clock = iter([1.0, 3.0])
    with mock.patch.object(endpoint.time, "monotonic", lambda: next(clock)):
        lines = [f"data: {json.dumps(frame)}\n".encode() for frame in (
            {"choices": [{"delta": {"content": "a"}}]}, {"choices": [{"delta": {"content": "b"}}]},
            {"choices": [], "usage": {"completion_tokens": 10}})]
        timed = endpoint.gathered([*lines, b"data: [DONE]\n"], 0.0)
    check("with no speed of its own, tokens are counted against the clock", (timed["first"], timed["rate"]) == (1.0, 5.0), timed)


def held_key(machine: Planted, *said: str) -> list[str]:
    """Where the endpoint's key is, or its first part, among what a run wrote and printed."""
    found = [f"what was printed: {text}" for text in said if KEY[:6] in text]
    for at, _, names in os.walk(os.path.join(machine.data, "engine-trial")):
        for name in names:
            with open(os.path.join(at, name), "rb") as handle:
                if KEY[:6].encode() in handle.read():
                    found.append(os.path.join(at, name))
    return found


def llama_runs(results: Results, machine: Planted) -> None:
    check, refused = results.check, results.refused
    running = os.path.join(machine.root, "running.json")
    refused("a run with the endpoint off", lambda: runner.start(9, None, ""), "endpoint is not on")
    with serving(machine) as asked:
        machine.behave(pinned=True)
        refused("a run with the endpoint pinned", lambda: runner.start(9, None, ""), "serves one model only")
        refused("a model that chats with no one", lambda: runner.start(9, None, "3"), "3 is not the id of a chat model")
        refused("a model the endpoint does not list", lambda: (machine.behave(), runner.start(9, None, "6")), "does not list Unlisted")

        # A good run, begun with a model loaded and a candidate that writes at 70% of the speed.
        plant_file(running, json.dumps({"since": time.time() - 1000}))
        machine.behave(candidate={"rate": 28.0})
        asked.clear()
        code, said = heard(lambda: runner.start(9, None, ""))
        trial = machine.trial()
        made = [(c["side"], c["name"], c["ok"]) for c in trial.state["checks"]]
        want = [(side, name, True) for side in ("old", "new") for name in ("answer", "tool", "stream", "chat")]
        check("a good llama run makes every check on both sides", code == 0 and made == want, (code, made, said))
        check("a llama candidate that passes stays installed", machine.line() == LLAMA_NEW_LINE, machine.line())
        check("what will be unloaded is named first", "Unloads what is loaded now: Chat\n" in said.split("Saving a copy")[0], said)
        check("the model asked is said, with why", "Asks Chat, because it is loaded." in said, said)
        check("the endpoint is asked for the model by its own name", asked.count("/v1/chat/completions Chat") == 2, asked)
        check("a new llama route is asked once", asked.count("/v1/systemone") == 1 and "/health" not in asked, asked)
        names = [(a["name"], a["row"], a["get"]) for a in trial.state["additions"]]
        want_names = [("--mcp-more", "mcp-gateway", None), ("--quick", "", None), ("/v1/recorded", "", "404"), ("/v1/systemone", "", "404")]
        check("llama's additions are read", names == want_names, names)
        check("a slower candidate is shown", "Chat: the candidate writes 28.0 tokens a second, and the old engine 40.0" in said, said)
        with open(trial.path("report.md"), encoding="utf-8") as handle:
            text = handle.read()
        with open(trial.path("run.log"), encoding="utf-8") as handle:
            words = re.findall(r"--tools read_file .*\nexit 0 .*\n(\w+)\n", handle.read())
        check("each file to read has a word of its own", len(words) == len(set(words)) == 2, words)
        check("the report has the speeds", "| Chat | tokens a second | 40.0 | 28.0 |" in text and "Pictures" not in text, text)
        check("a good run leaves the key nowhere", not held_key(machine, said), held_key(machine, said))
        llama_approval(results, machine, trial)
        heard(lambda: runner.revert(9))
        check("revert puts the old llama back", machine.line() == LLAMA_OLD_LINE, machine.line())

        # Each fault of the candidate blocks it, and the old engine comes back.
        for how, words in (
            ({"no_call": True}, ["stream: no tool call came"]),
            ({"answer": "<think>France...</think>Paris", "tool_answer": "I cannot read files.", "silent_chat": True},
             ["answer: the answer holds <think>", "tool: the answer does not hold the word", "chat: no whole reply was saved in the chat"]),
            ({"answer": "Lyon", "says_the_key": True},
             ["answer: the answer is not Paris: Lyon [hidden]",
              "stream: the endpoint answered POST /chat/completions with 500: upstream failed for Bearer [hidden]"]),
            ({"answer": CUT_KEY, "tool_answer": CUT_KEY, "call_name": CUT_KEY, "breaks_off": True},
             ["answer: the answer is not Paris: x", "tool: the answer does not hold the word", "stream: the call is of x",
              "chat: no whole reply was saved in the chat"]),
            ({"q_fails": CUT_KEY, "arguments_end": CUT_KEY},
             ["answer: exit 1: x", "tool: exit 1: x", "stream: the call's arguments are not a JSON object: {"]),
        ):
            machine.behave(candidate=how)
            code, said = heard(lambda: runner.start(9, None, "4"))
            blocked = [line for line in said.splitlines() if line.startswith("  - ")]
            wanted = [f"  - Chat: {line}" for line in words]
            right = len(blocked) == len(wanted) and all(line.startswith(want) for line, want in zip(blocked, wanted))
            check(f"a llama candidate is blocked for {words}", code == 1 and right, said)
            check(f"the old llama is back after {words}", machine.line() == LLAMA_OLD_LINE, machine.line())
            check(f"the key is nowhere after {words}", not held_key(machine, said), held_key(machine, said))
        # At exactly the share it is not slower.
        machine.behave(candidate={"rate": 32.0})
        _, said = heard(lambda: runner.start(9, None, ""))
        check("a candidate a fifth slower is not shown", "tokens a second" not in said, said)
        heard(lambda: runner.revert(9))
        with contextlib.suppress(FileNotFoundError):
            os.unlink(running)
        code, said = heard(lambda: runner.start(None, "llama", "4 5"))
        check("a llama rehearsal installs nothing", code == 0 and machine.line() == LLAMA_OLD_LINE, said)
        with open(machine.trial("rehearsal-llama").path("run.log"), encoding="utf-8") as handle:
            unloads = handle.read().count("gglib model unload 4: exit 0")
        check("each model's first answer is from nothing loaded", unloads == 3, unloads)

        # The endpoint's own words have the key taken out before the trial sees them.
        machine.install(LLAMA_NEW)
        machine.behave(candidate={"says_the_key": True})
        asked_at = endpoint.Endpoint(f"http://127.0.0.1:{machine.port}/v1", KEY)
        refused("an endpoint that says the key", lambda: asked_at.stream({"model": "Chat"}, 60), "upstream failed for Bearer [hidden]")
        machine.behave(candidate={"says_the_key": "late"})
        refused("an endpoint that says the key across its cut", lambda: asked_at.stream({"model": "Chat"}, 60), "upstream failed for Bearer [hidden]")
        # A key the owner typed changes shape inside JSON and inside a URL.
        typed = 'p"q\\r+s/t \u00e9'
        shaped = [json.dumps(typed), json.dumps(typed, ensure_ascii=False), urllib.parse.quote(typed, safe=""), urllib.parse.quote_plus(typed)]
        by_endpoint = [endpoint.Endpoint("http://127.0.0.1:1/v1", typed).hide(f"x {shape} y") for shape in shaped]
        check("a typed key is taken out in each shape text holds it in", all("q" not in text and "[hidden]" in text for text in by_endpoint), by_endpoint)
        keeps = machine.trial("shapes")
        keeps.hidden.add(typed)
        by_trial = [keeps.hide(f"x {shape} y") for shape in shaped]
        check("a trial takes a typed key out in each shape too", all("q" not in text and "[hidden]" in text for text in by_trial), by_trial)
        for drips in ("bytes", "frames", "headers"):
            machine.behave(candidate={"drips": drips})
            began = time.monotonic()
            refused(f"an endpoint that drips {drips}", lambda: asked_at.stream({"model": "Chat"}, 1), "still answering", "after 1 s")
            check(f"an endpoint that drips {drips} is ended in time", time.monotonic() - began < 10, time.monotonic() - began)
        machine.install(LLAMA_OLD)

        # A failure's own words, which reach the terminal through the refusal.
        def fails(checks: llama.Checks, _side: str, _model: dict) -> None:
            checks.trial.hidden.add(KEY)
            raise Refusal(f"planted {KEY}")

        machine.behave()
        with mock.patch.object(llama.Checks, "batch", fails):
            refused("a run that fails over the key", lambda: runner.start(9, None, "4"), "the trial did not finish: planted [hidden]")

    # Which model is asked: the default, else one loaded, else the smallest that chats.
    database = os.path.join(machine.data, "gglib.db")
    if os.path.exists(running):
        os.unlink(running)
    check("the smallest chat model is asked", models.chat_models("gglib", database, "")[0]["id"] == 4)
    with contextlib.closing(sqlite3.connect(database)) as db, db:
        db.execute("INSERT INTO settings_kv VALUES ('default_model_id', '5')")
    plant_file(running, json.dumps({"since": time.time()}))
    check("the default is asked before a loaded one", models.chat_models("gglib", database, "")[0]["id"] == 5)
    check("a chat draw is with a loaded one first", models.chat_model("gglib", database)["id"] == 4)
    check("models are narrowed by id", [m["id"] for m in models.chat_models("gglib", database, "5, 4")] == [5, 4])


def llama_approval(results: Results, machine: Planted, trial: state.Trial) -> None:
    """Approving a llama.cpp candidate: no pictures, and the line for the reading of its flags."""
    check = results.check
    errors = io.StringIO()
    with contextlib.redirect_stderr(errors):
        code, printed = heard(lambda: approval.approve(9, True))
    facts = json.loads(printed.split("```json\n")[1].split("```")[0])
    check("a llama comment is of llama", code == 0 and printed.startswith(f"/tried llama {LLAMA_NEW}\n") and facts["used"]["replies"] == 2, printed)
    check("no line is filled while a flag is undecided", "/approve" not in printed + errors.getvalue(), errors.getvalue())

    questions: list[str] = []
    given = ["", "2", "#12", "1", "1", LLAMA_NEW]

    def answer(question: str) -> str:
        questions.append(question)
        return given.pop(0)

    code, said = heard(lambda: approval.approve(9, False, answer))
    check("a llama approval asks nothing of pictures", code == 0 and not any("pairs" in question for question in questions), questions)
    condition, _, line = said.rstrip().rpartition("\n")
    want = ("/approve help_diff.options keeping, because each flag that came was decided: "
            "--mcp-more, gglib should use it: #12; --quick, nothing to do")
    asked_alone = [line for line in said.splitlines() if line.startswith("/v1/systemone, a route")]
    check("a new llama route that answered 404 is asked about alone", len(asked_alone) == 1 and additions.CANNOT_TELL in asked_alone[0]
          and questions.count("1, 2 or 3: ") == 3, (asked_alone, questions))
    check("the reading's line is filled from the decisions", line == want, line)
    check("the reading's line has its condition above it", "If the `ADR criterion moved` check is red" in condition.splitlines()[-1], condition)
    with open(os.path.join(machine.root, "posted.md"), encoding="utf-8") as handle:
        check("the reading's line is not posted", "/approve" not in handle.read())
    folder = os.path.join(machine.root, "reading")
    plant_file(os.path.join(folder, "observed.json"), '{"help_diff.options": {"adr": "0012", "value": ["--quick"]}}')
    plant_file(os.path.join(folder, "approvals.json"), "{}")
    plant_file(os.path.join(folder, "comment.txt"), f"{line}\n")
    argv = [common.script("approve_reading.sh"), *(os.path.join(folder, name) for name in ("observed.json", "approvals.json", "comment.txt"))]
    code, out = common.run(argv, 60)
    check("approve_reading.sh takes the line", code == 0, out)


def self_test() -> bool:
    results = Results()
    readers(results)
    picture_files(results)
    added(results)
    streams(results)
    # The release is asked for on a terminal: a real one, since a terminal is
    # what `ask` opens, and nowhere else. Windows has neither, and no signals
    # to stop a run with.
    if os.name != "nt":
        asked = asked_in_a_child(f"  {NEW_RELEASE} ")
        results.check("a question is asked on a terminal, and what is typed comes back", asked == (True, NEW_RELEASE), asked)
        _, ended = asked_in_a_child("\x04")
        results.check("input that ends is no answer", ended.startswith("refused: the question was not answered"), ended)
        _, entered = asked_in_a_child("")
        results.check("Enter alone is an answer", entered == "", entered)
        _, nowhere = asked_in_a_child(None)
        results.check("with no terminal a question is refused", nowhere.startswith("refused: there is no terminal to ask on"), nowhere)
        for part, engine in (
            (a_good_run, "sd"), (runs_that_fail, "sd"), (steps_held, "sd"), (rehearsal, "sd"), (families, "sd"), (llama_runs, "llama"),
        ):
            with tempfile.TemporaryDirectory() as root, planted(os.path.realpath(root), engine) as machine:
                try:
                    part(results, machine)
                except Refusal as refusal:
                    logs = [open(path, encoding="utf-8").read()[-1500:] for path in glob.glob(f"{machine.data}/engine-trial/*/run.log")]
                    results.check(part.__name__, False, f"refused: {refusal}\n{''.join(logs)}")

    if results.failures:
        print("❌ self-test failed:", file=sys.stderr)
        for failure in results.failures:
            print(f"  - {failure}", file=sys.stderr)
        return False
    print(
        "✅ self-test: a planted bump of each engine is run, blocked, put back, approved and refused; its additions, pictures "
        "and streamed replies are read; the endpoint's key is kept nowhere; the comment is the shared sample",
        file=sys.stderr,
    )
    return True
