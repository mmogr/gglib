#!/usr/bin/env python3
"""Run clippy, and put its findings on their lines and on the run's page.

`ci.yml`'s `clippy` job runs `cargo clippy` through this. It asks cargo for
its messages as JSON, prints each message as cargo renders it, a repeated
one once as cargo's own text does, so the log reads as it does without
this, and exits with cargo's status. From the messages it then writes:

* on a runner, one annotation per finding, at its file and line, so a
  finding shows in a pull request's "Files changed" where its line is part
  of the diff. GitHub shows ANNOTATED of a level from one step, so that many
  are written, the findings on lines the change touches first;
* a job summary: one line when clippy found nothing, and otherwise the
  count and a table of the lint, the crate, the place and the message, in
  the same order, which says how many findings have no annotation.

A finding is counted once. With `--all-targets` cargo checks a library
twice, alone and as its unit tests' build, and its JSON gives a finding in
library code once for each.

Usage:
    ./scripts/clippy_report.py [--base <commit>] -- cargo clippy [<argument>...]
    ./scripts/clippy_report.py --self-test

`--base` is the commit the change is measured from: the lines that differ
from it are the lines the change touches. Without it no finding is put
first.

What it does NOT do, so nobody reads more into a card than is there:

* It does not find everything in a failing run. Under `-D warnings` a
  finding is an error, and cargo checks no target that depends on one that
  failed, so a red run lists the findings of what failed first.
* It does not decide the job. Its status is cargo's, and a card or an
  annotation that cannot be written is a warning.
* It does not annotate a finding in a file outside the repository.

Exit codes:
    cargo's own status; 128 plus the signal for a cargo a signal ended; 127
    for a command that could not be started; 130 when this was interrupted;
    2 for a call that names no command; for `--self-test`, 0 when it passed
    and 1 when it did not
"""

from __future__ import annotations

import io
import json
import os
import re
import subprocess
import sys
from typing import NamedTuple

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import annotate_failure  # noqa: E402
import split_test_output  # noqa: E402
import step_summary as summary  # noqa: E402

# The annotations of one level GitHub shows from a step.
ANNOTATED = 10
# The findings a card lists before it points at the log.
SHOWN = 50
# Cargo's messages as JSON, each with the text and colour it would have printed.
FORMAT = "--message-format=json-diagnostic-rendered-ansi"
LINT_PAGE = "https://rust-lang.github.io/rust-clippy/master/index.html#"

Lines = dict[str, list[tuple[int, int]]]


class Finding(NamedTuple):
    level: str  # error or warning
    code: str  # the lint, or the compiler's error code, or the level
    crate: str
    path: str  # as cargo names it, with `/`
    line: int
    end: int
    column: int
    message: str

    def key(self) -> tuple:
        """What makes two messages one finding, whichever build gave them."""
        return (self.code, self.path, self.line, self.column, self.message)


def finding(message: dict) -> Finding | None:
    """The finding in one of cargo's `compiler-message` lines, if it is one
    with a place."""
    said = message.get("message") or {}
    if said.get("level") not in ("error", "warning"):
        return None
    span = next((span for span in said.get("spans") or [] if span.get("is_primary")), None)
    if span is None:
        return None
    return Finding(
        level=said["level"],
        code=(said.get("code") or {}).get("code") or said["level"],
        crate=split_test_output.package_name(message.get("package_id", "")),
        path=str(span.get("file_name", "")).replace("\\", "/"),
        line=int(span.get("line_start", 0)),
        end=int(span.get("line_end", span.get("line_start", 0))),
        column=int(span.get("column_start", 0)),
        message=str(said.get("message", "")).strip(),
    )


def with_format(command: list[str]) -> list[str]:
    """`command` asking for JSON: before the `--` that starts clippy's own
    arguments, or at the end."""
    cut = command.index("--") if "--" in command else len(command)
    return command[:cut] + [FORMAT] + command[cut:]


def changed_lines(diff: str) -> Lines:
    """The lines a `git diff -U0` adds or changes, by file."""
    lines: Lines = {}
    path = None
    before = ""
    for line in diff.splitlines():
        # A file's heading is the `+++` line after its `---` line; git ends
        # a path that holds a space with a tab.
        if line.startswith("+++ ") and before.startswith("--- "):
            path = line[6:].rstrip("\t") if line.startswith("+++ b/") else None
        before = line
        hunk = re.match(r"@@ -\d+(?:,\d+)? \+(\d+)(?:,(\d+))? @@", line)
        if hunk and path:
            start, count = int(hunk.group(1)), int(hunk.group(2) or 1)
            if count:
                lines.setdefault(path, []).append((start, start + count - 1))
    return lines


def touched(found: Finding, lines: Lines) -> bool:
    return any(start <= found.end and found.line <= end for start, end in lines.get(found.path, []))


def ordered(findings: list[Finding], lines: Lines) -> list[Finding]:
    """Each finding once, those on a line the change touches first."""
    once = list({found.key(): found for found in findings}.values())
    return sorted(once, key=lambda found: (not touched(found, lines), found.path, found.line, found.column, found.code))


def annotations(findings: list[Finding]) -> list[str]:
    """A workflow command for each finding GitHub will show: ANNOTATED of
    each level, in the order given, and none for a file outside the tree."""
    written: list[str] = []
    counts = {"error": 0, "warning": 0}
    for found in findings:
        if not found.path or os.path.isabs(found.path) or re.match(r"[A-Za-z]:/", found.path) or counts[found.level] >= ANNOTATED:
            continue
        counts[found.level] += 1
        where = f"file={annotate_failure.escape(found.path, title=True)},line={found.line},endLine={found.end}"
        if found.end == found.line:
            where += f",col={found.column}"
        written.append(f"::{found.level} {where},title={annotate_failure.escape(found.code, title=True)}::{annotate_failure.escape(found.message)}")
    return written


def render(findings: list[Finding], lines: Lines, status: int, measured: bool) -> str:
    """The card, for findings already in order."""
    if not findings:
        if status == 0:
            return "**Clippy found nothing.**\n"
        return f"**Clippy exited {status} with no finding it could place.** The job's log has cargo's own words.\n"
    crates = len({found.crate for found in findings})
    head = f"**{summary.count(len(findings), 'finding', 'findings')} in {summary.count(crates, 'crate', 'crates')}"
    if measured:
        here = sum(touched(found, lines) for found in findings)
        head += f", {here} on lines this change touches"
    head += ".**"
    if status:
        head += " Cargo checks no target that depends on one that failed, so there may be more behind these."

    def lint(code: str) -> str:
        return f"[{summary.code(code)}]({LINT_PAGE}{code.removeprefix('clippy::')})" if code.startswith("clippy::") else summary.code(code)

    rows = [
        (
            lint(found.code),
            summary.code(found.crate),
            summary.code(f"{found.path}:{found.line}"),
            ("**this change:** " if touched(found, lines) else "") + summary.prose(found.message.splitlines()[0]).replace("|", "\\|"),
        )
        for found in findings[:SHOWN]
    ]
    body = "\n" + summary.table(("Lint", "Crate", "Where", "What"), rows)
    if len(findings) > SHOWN:
        body += f"\nAnd {len(findings) - SHOWN:,} more: the job's log has every one.\n"
    shown = len(annotations(findings))
    if shown < len(findings):
        body += f"\n{shown} of the {len(findings):,} are annotated on their lines: GitHub shows {ANNOTATED} of a level from one step, and a finding in a file outside the repository has no line here.\n"
    return f"{head}\n{body}"


def run(command: list[str], out: io.BufferedIOBase) -> tuple[int, list[Finding]]:
    """cargo's status and its findings, with what it would have printed
    written to `out` as it comes."""
    findings: list[Finding] = []
    printed: set[str] = set()
    try:
        process = subprocess.Popen(with_format(command), stdout=subprocess.PIPE)
    except OSError as error:
        out.write(f"{command[0]} could not be started: {error}\n".encode())
        return 127, findings
    assert process.stdout is not None
    try:
        for raw in process.stdout:
            try:
                message = json.loads(raw)
            except ValueError:
                message = None
            if not isinstance(message, dict) or "reason" not in message:
                out.write(raw)
                out.flush()
                continue
            if message["reason"] != "compiler-message":
                continue
            # The same text from a second build of the same code is the
            # duplicate cargo hides; two findings that differ in any word
            # are both printed.
            rendered = (message.get("message") or {}).get("rendered")
            if rendered and rendered not in printed:
                printed.add(rendered)
                out.write(rendered.encode())
                out.flush()
            found = finding(message)
            if found:
                findings.append(found)
        status = process.wait()
    except KeyboardInterrupt:
        process.wait()
        return 130, findings
    return (128 - status if status < 0 else status), findings


def report(command: list[str], base: str, out: io.BufferedIOBase, on_runner: bool) -> int:
    status, findings = run(command, out)
    if status == 130:
        return status
    try:
        lines: Lines = {}
        if base:
            diff = subprocess.run(["git", "diff", "-U0", "--no-color", base, "HEAD"], capture_output=True, text=True, check=True)
            lines = changed_lines(diff.stdout)
        findings = ordered(findings, lines)
        if on_runner:
            for command_line in annotations(findings):
                out.write((command_line + "\n").encode())
            out.flush()
        summary.write(render(findings, lines, status, bool(base)))
    except Exception as error:  # noqa: BLE001  (nothing written after cargo may change its status)
        out.write(f"::warning::clippy's findings were not reported: {annotate_failure.escape(str(error))}\n".encode())
        out.flush()
    return status


def main() -> int:
    arguments = sys.argv[1:]
    if arguments == ["--self-test"]:
        return self_test()
    base = ""
    if arguments[:1] == ["--base"] and len(arguments) > 1:
        base, arguments = arguments[1], arguments[2:]
    if len(arguments) < 2 or arguments[0] != "--":
        print(__doc__.split("Usage:")[1].split("\n\n")[0], file=sys.stderr)
        return 2
    return report(arguments[1:], base, sys.stdout.buffer, os.environ.get("GITHUB_ACTIONS") == "true")


# ---------------------------------------------------------------------------
# Self-test


def message(code: str | None, path: str, line: int, text: str, level: str = "error", package: str = "crates/gglib-core#0.37.0", primary: bool = True) -> str:
    """One `compiler-message` line as cargo writes it."""
    return json.dumps({
        "reason": "compiler-message",
        "package_id": f"path+file:///home/runner/work/gglib/gglib/{package}",
        "target": {"kind": ["lib"], "name": "x"},
        "message": {
            "level": level, "message": text, "code": {"code": code} if code else None,
            "rendered": f"\x1b[1m{level}\x1b[0m: {text}\n --> {path}:{line}\n\n",
            "spans": [{"file_name": path, "line_start": line, "line_end": line, "column_start": 5, "is_primary": primary}] if path else [],
        },
    })


A = message("clippy::needless_return", "crates/gglib-core/src/a.rs", 3, "unneeded `return` statement")
B = message("clippy::ptr_arg", "crates/gglib-core/src/a.rs", 40, "writing `&Vec` instead of `&[_]`")
C = message("clippy::unwrap_used", "crates/gglib-db/src/b.rs", 7, "used `unwrap()` on an `Option` | value", package="crates/gglib-db#0.37.0")
OUTSIDE = message("clippy::all", "/home/runner/.cargo/registry/src/x/lib.rs", 1, "in a dependency")
SUMMED = message(None, "", 0, "aborting due to 3 previous errors")
NOTE = message(None, "crates/gglib-core/src/a.rs", 3, "a note", level="note")
DIFF = (
    "diff --git a/crates/gglib-db/src/b.rs b/crates/gglib-db/src/b.rs\n--- a/crates/gglib-db/src/b.rs\n+++ b/crates/gglib-db/src/b.rs\n"
    "@@ -6,0 +7,2 @@ fn f() {\n+    let x = y.unwrap();\n+    x\n"
    "@@ -20,2 +21,0 @@ fn g() {\n-    a\n-    b\n"
    "@@ -30 +29 @@ fn h() {\n-    old\n+++ not a heading\n"
    "@@ -40,0 +40 @@ fn i() {\n+    after the line that looked like one\n"
    "diff --git a/a b.rs b/a b.rs\n--- a/a b.rs\t\n+++ b/a b.rs\t\n@@ -1 +1 @@\n-x\n+y\n"
    "diff --git a/gone.rs b/gone.rs\n--- a/gone.rs\n+++ /dev/null\n@@ -1,3 +0,0 @@\n-a\n"
)
TABLE = "| Lint | Crate | Where | What |\n|---|---|---|---|\n"
ROW_A = f"| [`clippy::needless_return`]({LINT_PAGE}needless_return) | `gglib-core` | `crates/gglib-core/src/a.rs:3` | unneeded `return` statement |\n"
ROW_B = f"| [`clippy::ptr_arg`]({LINT_PAGE}ptr_arg) | `gglib-core` | `crates/gglib-core/src/a.rs:40` | writing `&Vec` instead of `&[_]` |\n"
ROW_C = f"| [`clippy::unwrap_used`]({LINT_PAGE}unwrap_used) | `gglib-db` | `crates/gglib-db/src/b.rs:7` | **this change:** used `unwrap()` on an `Option` \\| value |\n"


def planted(lines: list[str], status: int) -> list[str]:
    """A cargo that prints `lines` and exits `status`; it must be asked for JSON."""
    script = (
        "import sys\n"
        f"if {FORMAT!r} not in sys.argv[: sys.argv.index('--')]: sys.exit(99)\n"
        f"sys.stdout.write({chr(10).join(lines)!r} + '\\n')\n"
        f"sys.exit({status})\n"
    )
    return [sys.executable, "-c", script, "clippy", "--all-targets", "--", "-D", "warnings"]


def self_test() -> int:
    wrong: list[str] = []

    def expect(name: str, got: object, wanted: object) -> None:
        if got != wanted:
            wrong.append(f"{name}: got\n{got!r}\n       and not\n{wanted!r}")

    expect("JSON is asked for before clippy's own arguments", with_format(["cargo", "clippy", "--all-targets", "--", "-D", "warnings"]),
           ["cargo", "clippy", "--all-targets", FORMAT, "--", "-D", "warnings"])
    expect("JSON is asked for at the end where clippy has no arguments", with_format(["cargo", "clippy"]), ["cargo", "clippy", FORMAT])
    expect("the lines a diff adds", changed_lines(DIFF), {"crates/gglib-db/src/b.rs": [(7, 8), (29, 29), (40, 40)], "a b.rs": [(1, 1)]})

    # A run with a finding given twice, one in a dependency, a summing-up
    # and a note: three findings in the tree, each once, the one on a
    # changed line first; the log as cargo would print it; cargo's status.
    out = io.BytesIO()
    status, findings = run(planted([A, B, "   Compiling x", A, C, OUTSIDE, SUMMED, NOTE, '{"reason":"build-finished","success":false}'], 101), out)
    lines = changed_lines(DIFF)
    listed = ordered(findings, lines)
    expect("cargo's status", status, 101)
    expect("the findings, each once, the one on a changed line first", [found.code for found in listed],
           ["clippy::unwrap_used", "clippy::all", "clippy::needless_return", "clippy::ptr_arg"])
    log = out.getvalue().decode()
    expect("the log: each finding as cargo renders it, once; what is no finding; and a line that is no message",
           (log.count("unneeded `return` statement"), log.count("aborting due to 3 previous errors"), log.count("a note"), "   Compiling x\n" in log, "build-finished" in log),
           (1, 1, 1, True, False))
    expect("the annotations: none for a file outside the tree", annotations(listed), [
        "::error file=crates/gglib-db/src/b.rs,line=7,endLine=7,col=5,title=clippy%3A%3Aunwrap_used::used `unwrap()` on an `Option` | value",
        "::error file=crates/gglib-core/src/a.rs,line=3,endLine=3,col=5,title=clippy%3A%3Aneedless_return::unneeded `return` statement",
        "::error file=crates/gglib-core/src/a.rs,line=40,endLine=40,col=5,title=clippy%3A%3Aptr_arg::writing `&Vec` instead of `&[_]`",
    ])
    in_tree = [found for found in listed if found.code != "clippy::all"]
    expect("the card of a failing run", render(in_tree, lines, 101, True),
           "**3 findings in 2 crates, 1 on lines this change touches.** Cargo checks no target that depends on one that failed, so there may be more behind these.\n\n"
           + TABLE + ROW_C + ROW_A + ROW_B)
    expect("the card with nothing to measure from", render(ordered(findings[:2], {}), {}, 101, False).split("\n")[0],
           "**2 findings in 1 crate.** Cargo checks no target that depends on one that failed, so there may be more behind these.")
    expect("the card of a clean run", render([], {}, 0, True), "**Clippy found nothing.**\n")
    expect("the card of a run that failed with nothing to place", render([], {}, 101, True),
           "**Clippy exited 101 with no finding it could place.** The job's log has cargo's own words.\n")

    # Two findings of one lint with one message, on two lines, are two; and
    # so are two that differ only in what cargo renders, which are both in
    # the log.
    twice = [message("clippy::needless_return", "src/t.rs", number, "unneeded `return` statement") for number in (3, 9)]
    out = io.BytesIO()
    _, found_twice = run(planted(twice + twice, 101), out)
    expect("one lint and one message on two lines", [found.line for found in ordered(found_twice, {})], [3, 9])
    expect("each of the two printed once", out.getvalue().decode().count("unneeded `return` statement"), 2)
    same_place = json.loads(A)
    same_place["message"]["rendered"] += "in this macro invocation, a second time\n"
    out = io.BytesIO()
    run(planted([A, json.dumps(same_place)], 101), out)
    expect("the same finding rendered two ways is printed both ways", out.getvalue().decode().count("unneeded `return` statement"), 2)

    # A finding over several lines carries no column.
    spread = json.loads(A)
    spread["message"]["spans"][0]["line_end"] = 5
    expect("a finding over several lines", annotations([finding(spread)]),
           ["::error file=crates/gglib-core/src/a.rs,line=3,endLine=5,title=clippy%3A%3Aneedless_return::unneeded `return` statement"])

    # The cap is for each level: every warning is annotated beside ten errors.
    mixed = [finding(json.loads(message("clippy::x", "src/m.rs", number, f"finding {number}"))) for number in range(1, ANNOTATED + 3)]
    mixed += [finding(json.loads(message("clippy::y", "src/w.rs", number, f"warning {number}", level="warning"))) for number in (1, 2)]
    expect("the cap, level by level", [line.split(" ")[0] for line in annotations(mixed)].count("::warning"), 2)
    expect("the cap, level by level, errors", [line.split(" ")[0] for line in annotations(mixed)].count("::error"), ANNOTATED)

    # More findings than GitHub shows from a step: ANNOTATED are annotated,
    # and the card says so.
    many = ordered([finding(json.loads(message("clippy::x", "src/m.rs", number, f"finding {number}"))) for number in range(1, ANNOTATED + 6)], {})
    expect("the cap on annotations", len(annotations(many)), ANNOTATED)
    if f"\n{ANNOTATED} of the {ANNOTATED + 5} are annotated on their lines: GitHub shows {ANNOTATED} of a level from one step" not in render(many, {}, 101, False):
        wrong.append("more findings than are annotated: the card does not say how many are")

    # The program itself: cargo's status whatever it found, annotations on a
    # runner alone, a cargo a signal ended, and one that cannot be started.
    here = os.path.abspath(__file__)
    environment = {name: value for name, value in os.environ.items() if name not in ("GITHUB_ACTIONS", "GITHUB_STEP_SUMMARY")}
    for name, command, runner, status, parts, absent in (
        ("a failing run on a runner", planted([A], 101), "true", 101, ["::error file=crates/gglib-core/src/a.rs,line=3", "**1 finding in 1 crate.**"], []),
        ("a failing run off a runner", planted([A], 101), None, 101, ["**1 finding in 1 crate.**"], ["::error"]),
        ("a clean run", planted([], 0), "true", 0, ["**Clippy found nothing.**"], ["::error"]),
        ("a cargo that fails before it prints", [sys.executable, "-c", "import sys; sys.exit(3)", "clippy"], "true", 3, ["**Clippy exited 3 with no finding it could place.**"], ["::error"]),
        ("a cargo a signal ended", [sys.executable, "-c", "import os, signal; os.kill(os.getpid(), signal.SIGTERM)", "clippy"], "true", 143, [], []),
        ("a command that cannot be started", [os.path.join(os.sep, "no", "such", "cargo"), "clippy"], "true", 127, ["could not be started"], []),
        ("a run interrupted while cargo prints",
         [sys.executable, "-c", "import os, signal, time; os.kill(os.getppid(), signal.SIGINT); time.sleep(0.3)", "clippy"], "true", 130, [], ["**"]),
    ):
        called = subprocess.run(
            [sys.executable, here, "--", *command],
            env=environment if runner is None else {**environment, "GITHUB_ACTIONS": runner},
            stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, check=False,
        )
        text = called.stdout.decode()
        if called.returncode != status or any(part not in text for part in parts) or any(part in text for part in absent):
            wrong.append(f"{name}: exited {called.returncode} and wrote {text!r}; wanted {status}, with {parts} and without {absent}")
    called = subprocess.run([sys.executable, here, "cargo", "clippy"], env=environment, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, check=False)
    expect("a call that names no command", called.returncode, 2)

    # A summary that cannot be written is a warning, and the status is cargo's.
    nowhere = os.path.join(os.path.dirname(here), "no-such-folder", "summary.md")
    called = subprocess.run(
        [sys.executable, here, "--", *planted([A], 101)], env={**environment, "GITHUB_ACTIONS": "true", "GITHUB_STEP_SUMMARY": nowhere},
        stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, check=False,
    )
    if called.returncode != 101 or b"::warning::clippy's findings were not reported" not in called.stdout:
        wrong.append(f"a summary that cannot be written: exited {called.returncode} and wrote {called.stdout.decode()!r}")

    if wrong:
        print("❌ self-test: a planted run was not reported as planted:")
        for line in wrong:
            print(f"     {line}")
        return 1
    print("✅ self-test: a planted run's findings each once and in order, its log, annotations and cards as pinned; "
          f"the cap at {ANNOTATED} annotations; 9 calls of the program, each with cargo's status or the interrupt's, one of them through a summary that could not be written")
    return 0


if __name__ == "__main__":
    sys.exit(main())
