#!/usr/bin/env python3
"""Run a check, and when it fails on a runner say so in an annotation.

A check that fails with its findings in plain text leaves a run's page and
the pull request saying only that a process exited with an error. This runs
the check, passes its output through byte for byte as it comes, and exits
with its status. When that status is not 0 and the run is on GitHub Actions,
it then prints one `::error` line: the title names the check, and the
message is the end of what the check printed, which is where a check that
stops at its first failure says what it found.

Usage:
    ./scripts/annotate_failure.py <title> -- <command> [<argument>...]
    ./scripts/annotate_failure.py --self-test

`ci.yml` runs `make boundaries`, `make unused-deps`, `make enforce` and
`make bindings-check` through it. Off a runner it prints no annotation: the
command runs, and its status is the status.

What it does NOT do, so nobody reads more into an annotation than is there:

* It does not know what a check found. The message is the end of the
  output: the lines that are not blank among its last TAIL, without colour,
  and at most WIDTH characters of them. A check that prints its findings
  and then a long note on how to fix them shows the note.
* It does not keep the two streams apart. The check's stderr is read with
  its stdout, in the order the lines arrive.
* It does not return before the output ends. A check that leaves a process
  holding its output open is waited for until that process ends.

Exit codes:
    the command's own status; 128 plus the signal for a command a signal
    ended; 127 for a command that could not be started; 130 when this was
    interrupted; 2 for a call that names no command; for `--self-test`, 0
    when it passed and 1 when it did not
"""

from __future__ import annotations

import collections
import io
import os
import re
import signal
import subprocess
import sys

# The lines of a failed check's output an annotation is made from, and its
# length in characters at most.
TAIL = 20
WIDTH = 4000

ANSI = re.compile(r"\x1b\[[0-9;]*[A-Za-z]")


def escape(text: str, title: bool = False) -> str:
    """`text` as a workflow command carries it: its data, or a property.

    A runner ends a line at a carriage return too, so one left as it is
    would let the text after it start a command of its own."""
    text = text.replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A")
    if title:
        text = text.replace(":", "%3A").replace(",", "%2C")
    return text


def annotation(title: str, status: int, tail: list[str]) -> str:
    """The `::error` line for a check that exited `status` after printing `tail`."""
    lines = [line for line in (ANSI.sub("", raw).rstrip() for raw in tail) if line.strip()]
    said = "\n".join(lines)[-WIDTH:] or "It printed nothing."
    return f"::error title={escape(f'{title} failed (exit {status})', title=True)}::{escape(said)}"


def run(title: str, command: list[str], out: io.BufferedIOBase, on_runner: bool) -> int:
    tail: collections.deque[str] = collections.deque(maxlen=TAIL)
    last = b"\n"
    try:
        process = subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    except OSError as error:
        out.write(f"{command[0]} could not be started: {error}\n".encode())
        tail.append(f"{command[0]} could not be started: {error}")
        status = 127
    else:
        assert process.stdout is not None
        try:
            for raw in process.stdout:
                out.write(raw)
                out.flush()
                tail.append(raw.decode("utf-8", errors="replace"))
                last = raw
            status = process.wait()
        except KeyboardInterrupt:
            # A cancel reaches the command too: wait for it to end, and
            # annotate nothing.
            process.wait()
            return 130
        if status < 0:
            status = 128 - status
    if status and on_runner:
        # A workflow command is read only at the start of a line.
        start = b"" if last.endswith(b"\n") else b"\n"
        out.write(start + (annotation(title, status, list(tail)) + "\n").encode())
        out.flush()
    return status


def main() -> int:
    arguments = sys.argv[1:]
    if arguments == ["--self-test"]:
        return self_test()
    if len(arguments) < 3 or arguments[1] != "--":
        print(__doc__.split("Usage:")[1].split("\n\n")[0], file=sys.stderr)
        return 2
    return run(arguments[0], arguments[2:], sys.stdout.buffer, os.environ.get("GITHUB_ACTIONS") == "true")


# ---------------------------------------------------------------------------
# Self-test

TITLE = "Planted: check, one"
HEAD = "::error title=Planted%3A check%2C one failed"

# (name, the planted check as Python, on a runner, its status, and every
#  byte that must be written)
PLANTED = [
    ("a check that passes adds nothing", "print('fine')", True, 0, b"fine\n"),
    ("a failure off a runner adds nothing", "import sys; print('bad'); sys.exit(3)", False, 3, b"bad\n"),
    (
        "a failure on a runner is annotated with what it printed: both streams, colour and blank lines out",
        "import sys; print('\\x1b[0;31m✗ a.rs:3 breaks the rule\\x1b[0m\\n', flush=True); print('100% sure', file=sys.stderr); sys.exit(1)",
        True, 1,
        "\x1b[0;31m✗ a.rs:3 breaks the rule\x1b[0m\n\n100% sure\n".encode()
        + f"{HEAD} (exit 1)::✗ a.rs:3 breaks the rule%0A100%25 sure\n".encode(),
    ),
    (
        "a check that prints nothing",
        "import sys; sys.exit(2)", True, 2,
        f"{HEAD} (exit 2)::It printed nothing.\n".encode(),
    ),
    (
        "a last line with no end: the annotation starts a line of its own",
        "import sys; sys.stdout.write('cut off'); sys.exit(1)", True, 1,
        f"cut off\n{HEAD} (exit 1)::cut off\n".encode(),
    ),
    (
        "a carriage return inside a line cannot start a second command",
        "import sys; sys.stdout.write('a\\r::warning::b\\n'); sys.exit(1)", True, 1,
        f"a\r::warning::b\n{HEAD} (exit 1)::a%0D::warning::b\n".encode(),
    ),
    (
        "bytes that are no UTF-8 pass through as they are",
        "import sys; sys.stdout.buffer.write(b'\\xff\\xfe bad bytes\\n'); sys.exit(1)", True, 1,
        b"\xff\xfe bad bytes\n" + f"{HEAD} (exit 1)::�� bad bytes\n".encode(),
    ),
    (
        "a check a signal ended fails, as 128 plus the signal",
        "import os, signal; print('going', flush=True); os.kill(os.getpid(), signal.SIGTERM)", True, 128 + signal.SIGTERM,
        f"going\n{HEAD} (exit {128 + signal.SIGTERM})::going\n".encode(),
    ),
]


def planted(script: str) -> list[str]:
    return [sys.executable, "-c", script]


def self_test() -> int:
    wrong: list[str] = []
    for name, script, on_runner, status, output in PLANTED:
        out = io.BytesIO()
        got = run(TITLE, planted(script), out, on_runner)
        if (got, out.getvalue()) != (status, output):
            wrong.append(f"{name}: exited {got} and wrote {out.getvalue()!r}, not {status} and {output!r}")

    # More than TAIL lines: the annotation holds the last TAIL, in order.
    out = io.BytesIO()
    status = run("Long", planted(f"import sys\nfor n in range({TAIL + 5}): print('line', n)\nsys.exit(1)"), out, True)
    last = out.getvalue().decode().splitlines()[-1]
    expected = "::error title=Long failed (exit 1)::" + "%0A".join(f"line {n}" for n in range(5, TAIL + 5))
    if status != 1 or last != expected:
        wrong.append(f"a long output: exited {status} and annotated {last!r}")

    # More than WIDTH characters: the annotation holds the last WIDTH.
    out = io.BytesIO()
    run("Wide", planted(f"import sys; print('head' + 'x' * {WIDTH} + 'tail'); sys.exit(1)"), out, True)
    last = out.getvalue().decode().splitlines()[-1]
    if last != "::error title=Wide failed (exit 1)::" + "x" * (WIDTH - 4) + "tail":
        wrong.append(f"a wide output: the annotation is {len(last)} characters and ends {last[-12:]!r}")

    # A command that does not exist is a failure with its own words.
    out = io.BytesIO()
    status = run("Missing", [os.path.join(os.sep, "no", "such", "check")], out, True)
    if status != 127 or b"::error title=Missing failed (exit 127)::" not in out.getvalue():
        wrong.append(f"a command that cannot start: exited {status} and wrote {out.getvalue()!r}")

    # The program itself, as ci.yml calls it: the status is the check's, and
    # GITHUB_ACTIONS alone decides whether a failure is annotated.
    fails = [sys.executable, os.path.abspath(__file__), "Called", "--", *planted("import sys; print('no'); sys.exit(7)")]
    passes = fails[:-1] + ["print('yes')"]
    environment = {name: value for name, value in os.environ.items() if name != "GITHUB_ACTIONS"}
    for name, command, runner, status, output in (
        ("a failing check, called on a runner", fails, "true", 7, "no\n::error title=Called failed (exit 7)::no\n"),
        ("a failing check, called off a runner", fails, None, 7, "no\n"),
        ("a failing check, called where GITHUB_ACTIONS is not true", fails, "false", 7, "no\n"),
        ("a passing check, called on a runner", passes, "true", 0, "yes\n"),
        ("a call that names no command", fails[:3], "true", 2, ""),
    ):
        called = subprocess.run(
            command, env=environment if runner is None else {**environment, "GITHUB_ACTIONS": runner},
            stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, check=False,
        )
        if (called.returncode, called.stdout.decode()) != (status, output):
            wrong.append(f"{name}: exited {called.returncode} and wrote {called.stdout.decode()!r}, not {status} and {output!r}")

    if wrong:
        print("❌ self-test: a planted check was not run as planted:")
        for line in wrong:
            print(f"     {line}")
        return 1
    print(
        f"✅ self-test: {len(PLANTED) + 3} planted checks, each with its status and every byte written as planted; "
        "5 calls of the program, each with the check's status, annotated on a runner alone"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
