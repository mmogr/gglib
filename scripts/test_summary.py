#!/usr/bin/env python3
"""Write what one `cargo test` run found to the job summary on the run's page.

`ci.yml`'s `test` job and each `test-cross-os` leg run it after their tests.
The card is one line when nothing is wrong: how many tests passed and were
ignored, in how many test binaries and doctest sets, across how many crates.
When something is wrong the card names it first: each failing test, each
test binary that printed no result, and whatever else `known_failures.py`
finds in the run. With `--list`, the OS's list of known failures, it says
whether the run fails exactly as the list says, and each way it does not.
The counts per crate are folded under the card.

The run is read by `known_failures.read_run()` and judged by its `judge()`,
so the card and the `test-cross-os` verdict cannot disagree.

Usage:
    ./scripts/test_summary.py [--list <list>] [--cargo-status N] <artifacts.json> <test-output.txt>
    ./scripts/test_summary.py --self-test

`<artifacts.json>` and `<test-output.txt>` are the two files
`known_failures.py` takes. The card goes to the file `GITHUB_STEP_SUMMARY`
names, and to stdout where none is named.

What it does NOT do, so nobody reads more into a card than is there:

* It does not decide the job. `cargo test` does on Linux and
  `known_failures.py check` on macOS and Windows; this exits 0 whatever the
  run found, and its step is allowed to fail.
* It does not show a failing test's output. The job's log has it.

Exit codes:
    0  the card was written, or the self-test passed
    1  a file could not be read, or the self-test failed
"""

from __future__ import annotations

import argparse
import os
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import known_failures as known  # noqa: E402
import step_summary as summary  # noqa: E402

# The rows a card lists before it points at the log.
SHOWN = 50

NOT_RUN = "**The tests did not run.** A step before `cargo test` failed, so there is no test output to read.\n"


def where(sections: list[known.Section]) -> str:
    doctests = sum(1 for section in sections if section.target == known.DOCTESTS)
    crates = len({section.package for section in sections})
    return (
        f"in {summary.count(len(sections) - doctests, 'test binary', 'test binaries')} and "
        f"{summary.count(doctests, 'doctest set', 'doctest sets')} across {summary.count(crates, 'crate', 'crates')}"
    )


def were(number: int) -> str:
    """`1 was`, `54 were`."""
    return f"{number:,} {'was' if number == 1 else 'were'}"


def shown(items: list[str]) -> list[str]:
    """`items`, cut at SHOWN with a line that says how many were left out."""
    if len(items) <= SHOWN:
        return items
    return items[:SHOWN] + [f"and {len(items) - SHOWN:,} more: the job's log has every one"]


def per_crate(sections: list[known.Section]) -> str:
    tallies: dict[str, dict[str, int]] = {}
    for section in sections:
        tally = tallies.setdefault(section.package, dict.fromkeys(known.STATUSES, 0))
        for status in known.STATUSES:
            tally[status] += section.counted[status]
    rows = [[summary.code(crate)] + [f"{tally[status]:,}" for status in known.STATUSES] for crate, tally in sorted(tallies.items())]
    return summary.fold("Each crate", summary.table(("Crate", "Passed", "Failed", "Ignored"), rows))


def render(
    sections: list[known.Section],
    unmapped: list[str],
    cargo_status: int | None = None,
    list_path: str | None = None,
    listed: list[str] | None = None,
    list_problems: list[tuple[str, str]] | None = None,
) -> str:
    """The card for one run, with `listed` the rows of the list it is held to."""
    problems, _, _ = known.judge(sections, unmapped, listed or [], cargo_status)
    problems = (list_problems or []) + problems
    if not sections:
        head = "No test binary or doctest set the run printed could be read." if unmapped else "The run printed no test binary and no doctest set."
        return f"**{head}**\n" + "".join(f"- {summary.prose(sentence)}\n" for kind, sentence in problems if kind != "empty")

    tally = dict.fromkeys(known.STATUSES, 0)
    for section in sections:
        for status in known.STATUSES:
            tally[status] += section.counted[status]
    passed, failed, ignored = (tally[status] for status in known.STATUSES)
    ran = where(sections)
    body = ""

    if list_path is None:
        failures = [
            (section.package, section.target, test)
            for section in sections
            for test, statuses in sorted(section.statuses.items())
            if "FAILED" in statuses
        ]
        # A failing test is in the table; on Linux nothing is listed, so
        # `judge` names each one as unlisted too.
        others = [sentence for kind, sentence in problems if kind != "unlisted"]
        if not failures and not others:
            head = f"**{summary.count(passed, 'test', 'tests')} passed** {ran}. {ignored:,} ignored."
        else:
            if failures:
                head = f"**{summary.count(failed, 'test', 'tests')} failed**, {passed:,} passed and {were(ignored)} ignored, {ran}."
            else:
                head = (
                    f"**{summary.count(len(others), 'problem', 'problems')} in a run with no failing test.** "
                    f"{passed:,} passed and {were(ignored)} ignored, {ran}."
                )
            if failures:
                rows = [[summary.code(part) for part in failure] for failure in failures[:SHOWN]]
                body += "\n" + summary.table(("Crate", "Target", "Test"), rows)
                if len(failures) > SHOWN:
                    body += f"\nAnd {len(failures) - SHOWN:,} more: the job's log has every one.\n"
            if others:
                body += "\n" + "".join(f"- {summary.prose(sentence)}\n" for sentence in shown(others))
    elif not problems:
        if failed:
            head = (
                f"**The run fails exactly as `{list_path}` says.** {summary.count(failed, 'test fails and is', 'tests fail and are')} "
                f"listed, {passed:,} passed and {were(ignored)} ignored, {ran}."
            )
        else:
            head = f"**{summary.count(passed, 'test', 'tests')} passed** {ran}. {ignored:,} ignored. `{list_path}` lists none."
    else:
        head = f"**The run and `{list_path}` disagree.** {failed:,} failed, {passed:,} passed and {were(ignored)} ignored, {ran}."
        body += "\n" + "".join(f"- {summary.prose(sentence)}\n" for sentence in shown([sentence for _, sentence in problems]))

    return f"{head}\n{body}\n{per_crate(sections)}"


def card(args: argparse.Namespace) -> str:
    if not os.path.exists(args.output):
        return NOT_RUN
    sections, unmapped = known.read_run(args.artifacts, args.output)
    if args.list is None:
        return render(sections, unmapped, args.cargo_status)
    _, listed, list_problems = known.read_list(args.list)
    return render(sections, unmapped, args.cargo_status, args.list, listed, list_problems)


# ---------------------------------------------------------------------------
# Self-test

LIST = "scripts/known-failures/planted.txt"
RAN = "in 2 test binaries and 1 doctest set across 2 crates"
EACH_CRATE = (
    "<details>\n<summary>Each crate</summary>\n\n| Crate | Passed | Failed | Ignored |\n|---|---|---|---|\n"
    "| `gglib-agent` | 1 | 0 | 0 |\n| `gglib-core` | {core} |\n\n</details>\n"
)
ONE_IGNORED = known.with_tests({known.CORE: [("paths::a", known.OK), ("paths::b", known.IGNORED)]})

# (name, the run's tests, what else it plants, Windows spelling, the list's
#  rows or None for a run held to no list, cargo's status, the whole card)
PINNED = [
    (
        "a passing run, held to no list",
        ONE_IGNORED, {}, False, None, 0,
        f"**3 tests passed** {RAN}. 1 ignored.\n\n" + EACH_CRATE.format(core="2 | 0 | 1"),
    ),
    (
        "a failing test, held to no list",
        known.B_FAILS, {"colour": True}, False, None, 101,
        f"**1 test failed**, 3 passed and 0 were ignored, {RAN}.\n\n"
        "| Crate | Target | Test |\n|---|---|---|\n| `gglib-core` | `gglib_core` | `paths::b` |\n\n"
        + EACH_CRATE.format(core="2 | 1 | 0"),
    ),
    (
        "a failure that is listed, on Windows",
        known.B_FAILS, {}, True, [known.ROW_B], 101,
        f"**The run fails exactly as `{LIST}` says.** 1 test fails and is listed, 3 passed and 0 were ignored, {RAN}.\n\n"
        + EACH_CRATE.format(core="2 | 1 | 0"),
    ),
    (
        "a passing run, held to an empty list",
        known.BASE, {}, False, [], 0,
        f"**4 tests passed** {RAN}. 0 ignored. `{LIST}` lists none.\n\n" + EACH_CRATE.format(core="3 | 0 | 0"),
    ),
    (
        "a listed test that passes",
        known.BASE, {}, False, [known.ROW_B], 0,
        f"**The run and `{LIST}` disagree.** 0 failed, 4 passed and 0 were ignored, {RAN}.\n\n"
        f"- is listed and passes: delete the row {known.ROW_B}\n\n" + EACH_CRATE.format(core="3 | 0 | 0"),
    ),
]

# (name, the run's tests, what else it plants, what the card must hold)
HELD = [
    (
        "a binary that printed no result is named, with what it had run",
        known.BASE, {"stopped": (known.CORE,)},
        ["**1 problem in a run with no failing test.** 4 passed and 0 were ignored", "- gglib-core gglib_core printed no `test result:` line: it crashed or was stopped after 2 tests"],
    ),
    (
        "a binary cargo says failed after a clean result is named",
        known.BASE, {"crashed": (known.GUARDS,)},
        ["- gglib-agent integration_guards printed its result with no failure, and cargo says it failed"],
    ),
    (
        "failures in two crates are each listed, and a binary with no result beside them",
        known.with_tests({known.CORE: [("paths::a", known.OK), ("paths::b", known.FAILED)], known.GUARDS: [("guard", known.FAILED)]}),
        {"stopped": (known.DOCS,)},
        [
            "**2 tests failed**, 2 passed and 0 were ignored",
            "| `gglib-agent` | `integration_guards` | `guard` |",
            "| `gglib-core` | `gglib_core` | `paths::b` |",
            "- gglib-core doctests printed no `test result:` line",
        ],
    ),
]


def self_test() -> int:
    wrong: list[str] = []
    with tempfile.TemporaryDirectory() as tmp:
        artifacts_path, output_path, list_path = (os.path.join(tmp, name) for name in ("a.json", "o.txt", "l.txt"))

        def plant(tests, odd, windows=False) -> None:
            artifacts, output = known.planted_run(tests, windows, **odd)
            for path, text in ((artifacts_path, artifacts), (output_path, output)):
                with open(path, "w", encoding="utf-8") as handle:
                    handle.write(text)

        for name, tests, odd, windows, rows, status, expected in PINNED:
            plant(tests, odd, windows)
            sections, unmapped = known.read_run(artifacts_path, output_path)
            if rows is None:
                written = render(sections, unmapped, status)
            else:
                with open(list_path, "w", encoding="utf-8") as handle:
                    handle.write("# planted\n" + "".join(row + "\n" for row in rows))
                _, listed, list_problems = known.read_list(list_path)
                written = render(sections, unmapped, status, LIST, listed, list_problems)
            if written != expected:
                wrong.append(f"{name}: wrote\n{written}\n       and not\n{expected}")

        for name, tests, odd, parts in HELD:
            plant(tests, odd)
            written = render(*known.read_run(artifacts_path, output_path), 101)
            wrong += [f"{name}: the card does not hold {part!r}:\n{written}" for part in parts if part not in written]

        # More failures than a card lists: SHOWN rows, and a count of the rest.
        many = [(f"paths::t{number:03}", known.FAILED) for number in range(SHOWN + 7)]
        plant(known.with_tests({known.CORE: many}), {})
        written = render(*known.read_run(artifacts_path, output_path), 101)
        if written.count("| `gglib-core` | `gglib_core` | `paths::t") != SHOWN or "\nAnd 7 more: the job's log has every one.\n" not in written:
            wrong.append(f"{SHOWN + 7} failures: the card does not list {SHOWN} and count 7 more")

        # No output file: the tests never ran, and the card says so.
        missing = argparse.Namespace(artifacts=artifacts_path, output=os.path.join(tmp, "none.txt"), list=None, cargo_status=None)
        if card(missing) != NOT_RUN:
            wrong.append("a run with no output file: the card does not say the tests did not run")

        # A run that printed nothing to read.
        with open(output_path, "w", encoding="utf-8") as handle:
            handle.write("error: could not compile `gglib-core`\n")
        written = render(*known.read_run(artifacts_path, output_path), 101)
        nothing = "**The run printed no test binary and no doctest set.**\n- cargo test exited 101 and named no test binary that failed: read the run's log\n"
        if written != nothing:
            wrong.append(f"an output with no section: wrote {written!r}")
        written = render([], ["Doc-tests gone"], None)
        if written != "**No test binary or doctest set the run printed could be read.**\n- Doc-tests gone belongs to no package in the build's JSON\n":
            wrong.append(f"an output whose only section belongs to no package: wrote {written!r}")

    if wrong:
        print("❌ self-test: a planted run's card is not as pinned:")
        for line in wrong:
            print(f"     {line}")
        return 1
    print(f"✅ self-test: {len(PINNED)} cards as pinned, {len(HELD)} held to what they must name, the cut at {SHOWN} rows, and three runs with nothing to read")
    return 0


def main() -> int:
    if sys.argv[1:] == ["--self-test"]:
        return self_test()
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("--list", help="the OS's list, scripts/known-failures/<os>.txt; without it the run is held to none")
    parser.add_argument("--cargo-status", type=int, help="the status `cargo test` exited with")
    parser.add_argument("artifacts", help="the JSON messages of the `cargo test --no-run` build")
    parser.add_argument("output", help="output of the `cargo test --no-fail-fast` run")
    summary.write(card(parser.parse_args()))
    return 0


if __name__ == "__main__":
    sys.exit(main())
