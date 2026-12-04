#!/usr/bin/env python3
"""Decide `CI Success`: every job of a `ci.yml` run did what its scope says.

`CI Success` is the one check a pull request is required to pass, and it
waits on every other job. A job with no gate must have succeeded. A gated
job must have succeeded when the `scope` output that gates it is `true` and
been skipped when it is `false`, so a job that should have run and did not
fails the run as a job that failed does. GitHub also skips a gated job when
the job it waits on besides `scope` did not succeed; that is named for what
it is, a job that runs once the other passes.

The verdict is also written to the job summary on the run's page: one line
when every job did what its scope says, naming the jobs scope skipped and
the output that skipped them, and each job that did not, first, when any did
not. A table of every job is folded under it.

Usage:
    NEEDS='<the needs context as JSON>' ./scripts/ci_verdict.py
    ./scripts/ci_verdict.py --self-test

`ci.yml` passes `toJSON(needs)`: for each job `CI Success` needs, its
`result` and, for `scope`, its `outputs`.

What it does NOT do, so nobody reads more into a pass than is there:

* It does not know which jobs `ci.yml` has. A job missing from `CI Success`'s
  `needs:` is not in the context, and nothing here misses it, unless it is
  one of the gated jobs below.
* It does not let the summary decide anything. A summary that cannot be
  written is a warning, and the verdict stands.

Exit codes:
    0  every job did what its scope says, or the self-test passed
    1  a job did not, a scope output is not `true` or `false`, `NEEDS` is
       not the context, or the self-test failed
"""

from __future__ import annotations

import io
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import step_summary as summary  # noqa: E402

# The scope output that gates each gated job, as its `if:` in ci.yml reads it.
GATES = {
    "cli-cross-os": "cross_os",
    "clippy-cross-os": "cross_os",
    "test-cross-os": "cross_os",
    "ios-check": "ios",
    "ffi-apple": "apple",
    "phone-llama": "apple",
}
# The job each gated job waits on besides `scope`: GitHub skips the gated job
# when it does not succeed.
WAITS_ON = {
    "cli-cross-os": "clippy",
    "clippy-cross-os": "clippy",
    "test-cross-os": "clippy",
}
OUTPUTS = ("version_only", "rust", "ffi", "ios", "lock", "cross_os", "apple")

CANCELLED = "ran past its timeout-minutes, or a newer run replaced this one"

# (job, its result, the result its scope says, its gate or None)
Row = tuple[str, str, str, "str | None"]
# (kind, job or None, sentence)
Problem = tuple[str, "str | None", str]


def judge(needs: dict) -> tuple[dict, list[Row], list[Problem]]:
    """The scope's outputs, each job against its scope, and what is wrong.

    A job skipped because the job it waits on did not succeed comes last
    among the problems: the other job's own failure is the one to read."""
    scope = needs.get("scope", {}).get("outputs", {})
    bad: list[Problem] = []
    held: list[Problem] = []
    for name in OUTPUTS:
        value = scope.get(name)
        if value not in ("true", "false"):
            bad.append(("scope", None, f"scope output {name} is {value!r}, not true or false"))
    for job in GATES:
        if job not in needs:
            bad.append(("missing", job, f"{job} is gated here but missing from needs"))
    for job, waits_on in WAITS_ON.items():
        if waits_on not in needs:
            bad.append(("missing", waits_on, f"{job} waits on {waits_on} here, but {waits_on} is missing from needs"))

    rows: list[Row] = []
    for job, info in sorted(needs.items()):
        gate = GATES.get(job)
        want = "success" if gate is None or scope.get(gate) == "true" else "skipped"
        got = info["result"]
        rows.append((job, got, want, gate))
        if got == want:
            continue
        waits_on = WAITS_ON.get(job)
        cause = needs.get(waits_on, {}).get("result")
        if got == "skipped" and waits_on and cause != "success":
            held.append(("held", job, f"{job} is skipped because {waits_on} is {cause}; it runs once {waits_on} passes"))
        elif got == "cancelled":
            bad.append(("cancelled", job, f"{job} is cancelled, and must be {want}: it {CANCELLED}"))
        else:
            bad.append(("wrong", job, f"{job} is {got}, and must be {want}"))
    return scope, rows, bad + held


def render(scope: dict, rows: list[Row], problems: list[Problem]) -> str:
    """The card for one run."""
    every = summary.table(
        ("Job", "Result", "Scope says", "Gate"),
        [
            (summary.code(job), got, want, summary.code(f"{gate}={scope.get(gate)}") if gate else "")
            for job, got, want, gate in rows
        ],
    )
    outputs = "Scope: " + ", ".join(summary.code(f"{name}={scope.get(name)}") for name in OUTPUTS) + ".\n\n"

    if not problems:
        passed = sum(1 for _, got, _, _ in rows if got == "success")
        head = f"**All {summary.count(len(rows), 'job', 'jobs')} did what scope says.** {passed} passed."
        by_gate: dict[str, list[str]] = {}
        for job, got, _, gate in rows:
            if got == "skipped" and gate:
                by_gate.setdefault(gate, []).append(summary.code(job))
        if by_gate:
            skipped = sum(len(jobs) for jobs in by_gate.values())
            head += f" Scope skipped {skipped}: " + "; ".join(
                f"{summary.names(jobs)} ({summary.code(f'{gate}=false')})" for gate, jobs in by_gate.items()
            ) + "."
        return f"{head}\n\n{summary.fold('Every job', outputs + every)}"

    cancelled = [summary.code(job) for kind, job, _ in problems if kind == "cancelled"]
    others = [sentence for kind, _, sentence in problems if kind != "cancelled"]
    lines = [f"- {summary.prose(sentence)}" for sentence in others]
    if cancelled:
        were = "was" if len(cancelled) == 1 else "were"
        lines.append(f"- {summary.names(cancelled)} {were} cancelled: each {CANCELLED}")
    if others:
        head = "**This run does not pass.**"
    else:
        head = "**This run was cut short.**"
    return f"{head}\n\n" + "\n".join(lines) + f"\n\n{summary.fold('Every job', outputs + every, opened=True)}"


def check(needs: dict) -> int:
    scope, rows, problems = judge(needs)
    for name in OUTPUTS:
        print(f"scope: {name}={scope.get(name)}")
    for job, got, _, gate in rows:
        print(f"{job}: {got}" + (f" ({gate}={scope.get(gate)})" if gate else ""))
    for _, _, sentence in problems:
        print(f"::error::{sentence}")
    try:
        summary.write(render(scope, rows, problems))
    except Exception as error:  # noqa: BLE001  (no failure to write a card may change the verdict)
        print(f"::warning::the verdict's summary was not written: {error}")
    return 1 if problems else 0


# ---------------------------------------------------------------------------
# Self-test

UNGATED = ("adr-readings", "bindings", "boundaries", "clippy", "enforcement", "fmt", "scope", "test")


def planted(scope_on: tuple[str, ...] = OUTPUTS, **results: str) -> dict:
    """A needs context: every job as its scope says, but for `results`."""
    outputs = {name: "true" if name in scope_on else "false" for name in OUTPUTS}
    needs = {job: {"result": "success", "outputs": {}} for job in UNGATED}
    needs["scope"]["outputs"] = outputs
    for job, gate in GATES.items():
        needs[job] = {"result": "success" if outputs[gate] == "true" else "skipped", "outputs": {}}
    for job, result in results.items():
        needs[job.replace("_", "-")]["result"] = result
    return needs


def without(needs: dict, job: str) -> dict:
    return {name: info for name, info in needs.items() if name != job}


def no_output(needs: dict, name: str) -> dict:
    del needs["scope"]["outputs"][name]
    return needs


# (name, the needs context, the errors that must be printed, in order: a run
#  with none passes, and any other fails)
PLANTED = [
    ("every job ran and passed", planted(), []),
    ("a version-only change: every gated job skipped", planted(scope_on=("version_only",)), []),
    ("a job failed", planted(test="failure"), ["test is failure, and must be success"]),
    ("a job with no gate was skipped", planted(clippy="skipped"), ["clippy is skipped, and must be success"]),
    (
        "a gated job was skipped though its scope said to run",
        planted(ios_check="skipped"),
        ["ios-check is skipped, and must be success"],
    ),
    (
        "a gated job ran though its scope said to skip",
        planted(scope_on=(), ffi_apple="success"),
        ["ffi-apple is success, and must be skipped"],
    ),
    (
        "nothing wrong but a cancelled job",
        planted(bindings="cancelled"),
        [f"bindings is cancelled, and must be success: it {CANCELLED}"],
    ),
    (
        "clippy failed, so GitHub skipped the three jobs that wait on it",
        planted(clippy="failure", cli_cross_os="skipped", clippy_cross_os="skipped", test_cross_os="skipped"),
        ["clippy is failure, and must be success"]
        + [
            f"{job} is skipped because clippy is failure; it runs once clippy passes"
            for job in ("cli-cross-os", "clippy-cross-os", "test-cross-os")
        ],
    ),
    (
        "clippy was cancelled, and the three jobs that wait on it skipped",
        planted(clippy="cancelled", cli_cross_os="skipped", clippy_cross_os="skipped", test_cross_os="skipped"),
        [f"clippy is cancelled, and must be success: it {CANCELLED}"]
        + [
            f"{job} is skipped because clippy is cancelled; it runs once clippy passes"
            for job in ("cli-cross-os", "clippy-cross-os", "test-cross-os")
        ],
    ),
    (
        "scope failed and left an output unset",
        no_output(planted(scope="failure"), "apple"),
        [
            "scope output apple is None, not true or false",
            "ffi-apple is success, and must be skipped",
            "phone-llama is success, and must be skipped",
            "scope is failure, and must be success",
        ],
    ),
    (
        "a gated job is missing from needs",
        without(planted(), "ios-check"),
        ["ios-check is gated here but missing from needs"],
    ),
    (
        "the job the cross-OS jobs wait on is missing from needs",
        without(planted(), "clippy"),
        [f"{job} waits on clippy here, but clippy is missing from needs" for job in ("cli-cross-os", "clippy-cross-os", "test-cross-os")],
    ),
]

# What `ci.yml` could pass that is not the context; each fails.
NOT_A_CONTEXT = (None, "", "not JSON", "[]", '{"test": "success"}', '{"test": {"outputs": {}}}')

EVERY_JOB = (
    "<details{opened}>\n<summary>Every job</summary>\n\n"
    "Scope: `version_only={v}`, `rust={o}`, `ffi={o}`, `ios={o}`, `lock={o}`, `cross_os={o}`, `apple={o}`.\n\n"
    "| Job | Result | Scope says | Gate |\n|---|---|---|---|\n"
    "| `adr-readings` | success | success |  |\n"
    "| `bindings` | {bindings} | success |  |\n"
    "| `boundaries` | success | success |  |\n"
    "| `cli-cross-os` | {gated} | {gated} | `cross_os={o}` |\n"
    "| `clippy` | success | success |  |\n"
    "| `clippy-cross-os` | {gated} | {gated} | `cross_os={o}` |\n"
    "| `enforcement` | success | success |  |\n"
    "| `ffi-apple` | {gated} | {gated} | `apple={o}` |\n"
    "| `fmt` | success | success |  |\n"
    "| `ios-check` | {gated} | {gated} | `ios={o}` |\n"
    "| `phone-llama` | {gated} | {gated} | `apple={o}` |\n"
    "| `scope` | success | success |  |\n"
    "| `test` | {test} | success |  |\n"
    "| `test-cross-os` | {gated} | {gated} | `cross_os={o}` |\n"
    "\n</details>\n"
)

# (name, the needs context, the whole card)
PINNED = [
    (
        "every job ran and passed",
        planted(),
        "**All 14 jobs did what scope says.** 14 passed.\n\n"
        + EVERY_JOB.format(opened="", v="true", o="true", gated="success", bindings="success", test="success"),
    ),
    (
        "a version-only change",
        planted(scope_on=("version_only",)),
        "**All 14 jobs did what scope says.** 8 passed. Scope skipped 6: "
        "`cli-cross-os`, `clippy-cross-os` and `test-cross-os` (`cross_os=false`); `ffi-apple` and `phone-llama` (`apple=false`); "
        "`ios-check` (`ios=false`).\n\n"
        + EVERY_JOB.format(opened="", v="true", o="false", gated="skipped", bindings="success", test="success"),
    ),
    (
        "a failed job and a cancelled one",
        planted(test="failure", bindings="cancelled"),
        "**This run does not pass.**\n\n"
        "- test is failure, and must be success\n"
        f"- `bindings` was cancelled: each {CANCELLED}\n\n"
        + EVERY_JOB.format(opened=" open", v="true", o="true", gated="success", bindings="cancelled", test="failure"),
    ),
    (
        "nothing wrong but a cancellation",
        planted(bindings="cancelled"),
        "**This run was cut short.**\n\n"
        f"- `bindings` was cancelled: each {CANCELLED}\n\n"
        + EVERY_JOB.format(opened=" open", v="true", o="true", gated="success", bindings="cancelled", test="success"),
    ),
]


def self_test() -> int:
    wrong: list[str] = []
    said = io.StringIO()
    stdout, sys.stdout = sys.stdout, said
    path = os.environ.get("GITHUB_STEP_SUMMARY")
    # A summary that cannot be written: every verdict below is reached
    # through one, and must be what it would be with a summary.
    os.environ["GITHUB_STEP_SUMMARY"] = os.path.join(os.path.dirname(os.path.abspath(__file__)), "no-such-folder", "summary.md")
    try:
        for name, needs, expected in PLANTED:
            said.seek(0)
            said.truncate()
            status = verdict(json.dumps(needs))
            errors = [line[len("::error::"):] for line in said.getvalue().splitlines() if line.startswith("::error::")]
            if errors != expected:
                wrong.append(f"{name}: its errors were {errors or 'none'}, planted {expected or 'none'}")
            if status != (1 if expected else 0):
                wrong.append(f"{name}: exited {status}, with {len(expected)} errors planted")
            if "::warning::the verdict's summary was not written" not in said.getvalue():
                wrong.append(f"{name}: a summary that could not be written was not warned of")
        for raw in NOT_A_CONTEXT:
            if verdict(raw) != 1:
                wrong.append(f"NEEDS as {raw!r} is not the context, and did not fail")
    finally:
        sys.stdout = stdout
        if path is None:
            del os.environ["GITHUB_STEP_SUMMARY"]
        else:
            os.environ["GITHUB_STEP_SUMMARY"] = path

    for name, needs, expected in PINNED:
        written = render(*judge(needs))
        if written != expected:
            wrong.append(f"{name}: wrote\n{written}\n       and not\n{expected}")

    if wrong:
        print("❌ self-test: a planted run was not judged as planted:")
        for line in wrong:
            print(f"     {line}")
        return 1
    faults = sum(1 for case in PLANTED if case[2])
    print(
        f"✅ self-test: {len(PLANTED)} planted runs, {faults} with a fault, each with its errors and its status as planted, "
        f"through a summary that could not be written; {len(NOT_A_CONTEXT)} values that are no context, each failed; {len(PINNED)} cards as pinned"
    )
    return 0


def verdict(raw: str | None) -> int:
    """`check`, for the needs context as `ci.yml` passes it: a context that
    cannot be read fails."""
    try:
        if raw is None:
            raise ValueError("it is not set")
        needs = json.loads(raw)
        if not isinstance(needs, dict) or not all(isinstance(info, dict) and "result" in info for info in needs.values()):
            raise ValueError("not an object of jobs with a result each")
    except ValueError as error:
        print(f"::error::NEEDS is not the needs context as JSON: {error}")
        return 1
    return check(needs)


def main() -> int:
    if sys.argv[1:] == ["--self-test"]:
        return self_test()
    return verdict(os.environ.get("NEEDS"))


if __name__ == "__main__":
    sys.exit(main())
