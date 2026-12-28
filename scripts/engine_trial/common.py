"""What every part of the trial shares: the engines, commands, and small readers."""

from __future__ import annotations

import datetime
import json
import os
import platform
import re
import shutil
import sqlite3
import subprocess
import time
import urllib.parse
from collections.abc import Callable, Iterable

SCRIPTS = os.path.normpath(os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
FIXTURE = os.path.join(SCRIPTS, "fixtures", "engine-trial-comment.txt")

# Each engine: its product name, where its pin is and under which constant,
# the form of its tags, the override that names a release, its part of the
# command line and of the data folder, and what gglib saves of a use of it.
ENGINES = {
    "llama": {
        "product": "llama.cpp",
        "pin_file": "crates/gglib-core/src/domain/engine_pins.rs",
        "constant": "PINNED_LLAMA_RELEASE",
        "tag": re.compile(r"^b([0-9]+)$"),
        "env": "GGLIB_LLAMA_RELEASE",
        "cli": "llama",
        "server_key": "llama_server_path",
        "folder": ".llama",
        "record": "llama-config.json",
        "used": "replies",
    },
    "sd": {
        "product": "stable-diffusion.cpp",
        "pin_file": "crates/gglib-runtime/src/sd/install/release.rs",
        "constant": "PINNED_SD_RELEASE",
        "tag": re.compile(r"^master-([0-9]+)-([0-9a-f]+)$"),
        "env": "GGLIB_SD_RELEASE",
        "cli": "sd",
        "server_key": "sd_server_path",
        "folder": ".sd",
        "record": "sd-config.json",
        "used": "pictures",
    },
}

# Each command's time limit, in seconds. An install is a download, or a
# source build when this machine has no download. A draw waits its turn
# behind whatever else the daemon is doing.
LIMITS = {"short": 60, "unload": 120, "install": 3600, "draw": 1800, "chat": 2400}

# What a line shown on a pull request may hold: printable ASCII, no backtick.
PLAIN = re.compile(r"^[ -_a-~]{1,200}$")


class Refusal(Exception):
    """Why the script stops, in words for the person."""


class NoTerminal(Refusal):
    """There is no terminal to ask a person on."""


# What asks a person one question and gives back the line they type.
Ask = Callable[[str], str]


def on_terminal(question: str) -> str:
    """One line typed by a person on this terminal; `NoTerminal` where there is none.

    Input that ends with no line, as Ctrl-D ends it, is no answer and a
    refusal: Enter alone is an answer, and the two must not read alike.

    The terminal is opened once to read and once to write. Python opens no
    text file both ways on what cannot seek, and a terminal cannot: one `r+`
    open fails on every terminal, with an error that reads here as there
    being none.
    """
    try:
        with open("/dev/tty", encoding="utf-8") as heard, open("/dev/tty", "w", encoding="utf-8") as shown:
            shown.write(question)
            shown.flush()
            line = heard.readline()
    except OSError as err:
        raise NoTerminal("there is no terminal to ask on") from err
    if not line:
        raise Refusal("the question was not answered: the terminal's input ended")
    return line.strip()


# --- Readers, each of one thing ---------------------------------------------


def pin_in(text: str, constant: str) -> str | None:
    """The release `constant` names in a Rust source file."""
    found = re.search(rf'{re.escape(constant)}: &str = "([^"]+)"', text)
    return found.group(1) if found else None


def moved(base: dict[str, str], head: dict[str, str]) -> tuple[str, str, str]:
    """The engine a pull request moves, with its pin before and after.

    `base` and `head` are each engine's pin file, by engine, at the pull
    request's base and at its head.
    """
    found = []
    for engine, spec in ENGINES.items():
        before = pin_in(base.get(engine, ""), spec["constant"])
        after = pin_in(head.get(engine, ""), spec["constant"])
        if before is None or after is None:
            raise Refusal(f"{spec['constant']} is not in {spec['pin_file']}")
        if before != after:
            if not spec["tag"].match(after):
                raise Refusal(f"{after!r} is not a {spec['product']} release tag")
            found.append((engine, before, after))
    if not found:
        raise Refusal("the pull request moves no engine's pin")
    if len(found) > 1:
        raise Refusal("the pull request moves both engines' pins; try one bump at a time")
    return found[0]


def read_settings(text: str) -> dict[str, str]:
    """`key = value` lines, as `gglib config paths` prints them."""
    found: dict[str, str] = {}
    for line in text.splitlines():
        key, sep, value = line.partition(" = ")
        if sep and key.strip() and " " not in key.strip():
            found[key.strip()] = value.strip()
    return found


def version_line(engine: str, text: str) -> str | None:
    """What the server says it is: the line the recorder keeps of `--version`."""
    lines = [line.strip() for line in text.splitlines() if line.strip()]
    if engine == "llama":
        lines = [line for line in lines if line.startswith("version:")]
    return lines[0] if lines else None


def names_release(engine: str, line: str, release: str) -> bool:
    """Whether a server's version line is of `release`.

    llama-server prints its build number, the `n` of `b<n>`; sd-server prints
    its commit, the last part of `master-<n>-<commit>`.
    """
    tag = ENGINES[engine]["tag"].match(release)
    if not tag:
        return False
    if engine == "llama":
        build = re.search(r"\(build ([0-9]+),", line)
        return bool(build) and build.group(1) == tag.group(1)
    commit = re.search(r"commit ([0-9a-f]+)\b", line)
    return bool(commit) and commit.group(1) == tag.group(2)


def record_time(record: str) -> datetime.datetime:
    """When an install's record says it was installed or built, in UTC."""
    try:
        fields = json.loads(record)
    except json.JSONDecodeError as err:
        raise Refusal(f"the install's record is not JSON: {err}") from err
    stamp = fields.get("installed_at") or fields.get("build_date")
    if not isinstance(stamp, str):
        raise Refusal("the install's record has no time in it")
    try:
        when = datetime.datetime.fromisoformat(stamp.replace("Z", "+00:00"))
    except ValueError as err:
        raise Refusal(f"the install's record has a time that is not one: {stamp!r}") from err
    if when.tzinfo is None:
        when = when.replace(tzinfo=datetime.timezone.utc)
    return when.astimezone(datetime.timezone.utc)


def plain(text: str) -> str:
    """`text` as one line a pull request can show: no backtick, printable, cut."""
    kept = "".join(ch for ch in text if " " <= ch <= "~" and ch != "`")
    return kept.strip()[:200]


def shapes_of(secret: str) -> set[str]:
    """`secret` as text can hold it: as it is, inside a JSON string, and in a URL."""
    return {
        secret,
        json.dumps(secret)[1:-1],
        json.dumps(secret, ensure_ascii=False)[1:-1],
        urllib.parse.quote(secret, safe=""),
        urllib.parse.quote_plus(secret),
    }


def without(text: str, secrets: Iterable[str]) -> str:
    """`text` with every shape of each secret taken out, the longest first."""
    shapes = {shape for secret in secrets if secret for shape in shapes_of(secret)}
    for shape in sorted(shapes, key=len, reverse=True):
        text = text.replace(shape, "[hidden]")
    return text


# --- gglib's database, read-only ----------------------------------------------


def query(database: str, sql: str, values: tuple = ()) -> list[tuple]:
    """Rows of gglib's database, opened read-only.

    It is in WAL mode, which a reader beside a running daemon is safe in.
    """
    address = "file:" + urllib.parse.quote(database) + "?mode=ro"
    try:
        db = sqlite3.connect(address, uri=True, timeout=10)
        try:
            return db.execute(sql, values).fetchall()
        finally:
            db.close()
    except sqlite3.Error as err:
        raise Refusal(f"gglib's database could not be read ({database}): {err}") from err


def stamp(when: float) -> str:
    """A time as SQLite's `datetime('now')` writes it: UTC, to the second, no zone."""
    return datetime.datetime.fromtimestamp(when, datetime.timezone.utc).strftime("%Y-%m-%d %H:%M:%S")


def used_since(database: str, since: float, until: float) -> dict[str, int]:
    """Replies saved and pictures drawn in a chat from `since` to `until`.

    A picture drawn in a chat is its tool's row, whose text starts `Drew`.
    """
    span = (stamp(since), stamp(until))
    where = "created_at >= ? AND created_at <= ?"
    replies = query(database, f"SELECT COUNT(*) FROM chat_messages WHERE role = 'assistant' AND {where}", span)
    pictures = query(
        database, f"SELECT COUNT(*) FROM chat_messages WHERE role = 'tool' AND content LIKE 'Drew %' AND {where}", span
    )
    return {"replies": int(replies[0][0]), "pictures": int(pictures[0][0])}


# --- Commands -----------------------------------------------------------------


def run(argv: list[str], limit: int, env: dict[str, str] | None = None, typed: str | None = None,
        cwd: str | None = None, answer_only: bool = False) -> tuple[int, str]:
    """Run `argv`, with `typed` on its input; its exit code and what it said.

    With `answer_only`, what it said is its output without what it wrote as errors.
    """
    given = {"stdin": subprocess.DEVNULL} if typed is None else {"input": typed}
    try:
        done = subprocess.run(
            argv, env=env, cwd=cwd, timeout=limit, check=False, stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL if answer_only else subprocess.STDOUT, text=True, errors="replace", **given,
        )
    except FileNotFoundError as err:
        raise Refusal(f"{argv[0]} is not installed") from err
    except OSError as err:
        raise Refusal(f"{argv[0]} could not be run: {err}") from err
    except subprocess.TimeoutExpired as err:
        raise Refusal(f"{' '.join(argv)} did not finish in {limit} s") from err
    return done.returncode, done.stdout


def said(argv: list[str], limit: int = LIMITS["short"]) -> str:
    """What `argv` printed, or a refusal with it when it failed."""
    code, out = run(argv, limit)
    if code != 0:
        raise Refusal(f"{' '.join(argv)} failed:\n{out.strip()}")
    return out


def script(name: str) -> str:
    return os.path.join(SCRIPTS, name)


def gglib() -> str:
    found = shutil.which("gglib")
    if not found:
        raise Refusal("there is no `gglib` on PATH; the trial uses the gglib you use (`make setup` installs it)")
    return found


def version_of(engine: str, server: str) -> str | None:
    """What a server binary says it is, or None where there is none."""
    if not server or not os.path.isfile(server):
        return None
    return version_line(engine, run([server, "--version"], LIMITS["short"])[1])


def installed(engine: str, settings: dict[str, str]) -> tuple[str | None, str | None]:
    """The install's record as text, and what the server says it is; None where there is none."""
    spec = ENGINES[engine]
    try:
        with open(os.path.join(settings["resource_root"], spec["folder"], spec["record"]), encoding="utf-8") as handle:
            record = handle.read()
    except FileNotFoundError:
        record = None
    return record, version_of(engine, settings.get(spec["server_key"], ""))


def this_machine() -> str:
    system = platform.system()
    if system == "Darwin":
        return plain(f"macOS {platform.mac_ver()[0]} {platform.machine()}")
    return plain(f"{system} {platform.release()} {platform.machine()}")


def backend(program: str) -> str:
    """The acceleration gglib detects here, in its own word."""
    code, out = run([program, "config", "llama", "detect", "--json"], LIMITS["short"])
    try:
        found = json.loads(out[out.index("{"): out.rindex("}") + 1]).get("acceleration") if code == 0 else None
    except (ValueError, json.JSONDecodeError):
        found = None
    return plain(str(found)) if found else "unknown"


# --- The engine's processes ---------------------------------------------------


def seconds_of(etime: str) -> int:
    """`ps`'s elapsed time, `[[days-]hours:]minutes:seconds`, in seconds."""
    days, _, clock = etime.strip().rpartition("-")
    total = 0
    for part in clock.split(":"):
        total = total * 60 + int(part)
    return total + int(days or 0) * 86400


def processes(server: str) -> list[dict]:
    """The running processes whose program is `server`: pid, start time, listening port."""
    code, out = run(["ps", "-axww", "-o", "pid=,etime=,command="], LIMITS["short"])
    if code != 0:
        raise Refusal(f"the running processes could not be read:\n{out.strip()}")
    found = []
    for line in out.splitlines():
        fields = line.split(None, 2)
        if len(fields) < 3 or not (fields[2] == server or fields[2].startswith(server + " ")):
            continue
        port = re.search(r"--(?:listen-)?port ([0-9]+)", fields[2])
        found.append(
            {"pid": int(fields[0]), "since": time.time() - seconds_of(fields[1]), "port": int(port.group(1)) if port else None}
        )
    return found


def working_folder(pid: int) -> str | None:
    """A process's working directory, or None when it cannot be read."""
    if shutil.which("lsof"):
        _, out = run(["lsof", "-a", "-p", str(pid), "-d", "cwd", "-Fn"], LIMITS["short"])
        names = [line[1:] for line in out.splitlines() if line.startswith("n/")]
        return names[0] if names else None
    try:
        return os.readlink(f"/proc/{pid}/cwd")
    except OSError:
        return None
