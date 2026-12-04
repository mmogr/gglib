#!/usr/bin/env python3
"""Split one `cargo test` run's output into the per-crate files badges.yml reads.

`ci.yml` used to run the workspace suite once for the aggregate badge and then
again, fifteen times over, one `cargo test -p <crate>` per crate, purely so
`badges.yml` would have a `rust-test-<crate>.txt` to count. That loop cost
23m15s of a 57m job, and it did not merely repeat work: naming a crate with
`-p` changes feature unification, so `cargo test -p gglib-runtime` ran 329
tests where the workspace build ran 352 — the 23 in `llama::{build,config,
deps,download,update}` were behind features `gglib-cli` turned on. The loop
tested a configuration no real build used, and the badge was 23 short.

The whole-workspace run already contains everything the loop produced; it is
just not divided by crate. This divides it.

The map from binary to package cannot come from the text. Unit-test binaries
carry their crate name but integration-test binaries do not: `integration_guards`
belongs to `gglib-agent` and says so nowhere, and `gglib-cli`'s `[[bin]] name =
"gglib"` builds a binary called `gglib-<hash>` that matches no package at all.
So the map comes from `cargo test --no-run --message-format=json`, which names
the package for every artifact it builds. That stream is emitted on a fully
warm build too, with `"fresh": true` and `executable` still populated, so the
map does not evaporate when nothing recompiles.

Lines are copied out **verbatim**, ANSI escapes and all. `write_badges.py`
counts the `test result:` lines in these files for the per-crate badges, and
the cheapest guarantee that it keeps working is that the bytes are the ones
cargo wrote.

What this does NOT do, so nobody reads more into a pass than is there:

* It does not check that the tests passed. A file for a crate whose suite
  failed is written the same way, carrying its `test result: FAILED.` line.
  The exit status of `cargo test` is what gates the job.
* It does not verify per-crate coverage against any list. A crate with no test
  targets gets no file, exactly as it got none from the loop.

Usage:
    ./scripts/split_test_output.py <artifacts.json> <test-output.txt>
    ./scripts/split_test_output.py <artifacts.json> <test-output.txt> --out DIR
    ./scripts/split_test_output.py --self-test

`--self-test` splits one planted run per spelling cargo gives a test binary's
line (Linux, `--verbose`, Windows) and passes when each divides into the same
crates with the same counts.

Exit codes:
    0  every section was attributed, or the run produced no sections to split;
       or the self-test passed
    1  a section mapped to no package, or the doctests went missing; or the
       self-test failed
"""

from __future__ import annotations

import argparse
import json
import os
import re
import sys
import tempfile

ANSI = re.compile(r"\x1b\[[0-9;]*m")

# Cargo prints the binary two ways. Plain `cargo test` names the source and
# parenthesises the path; `--verbose` backticks an absolute path. CI runs the
# plain form, but the parity fixture is a `--verbose` capture from before this
# change, so both have to read.
#
# Both patterns end at the `<name>-<hash>`, which `.exe` follows on Windows,
# and then the line ends. That anchoring is what keeps `--verbose`'s thousands
# of rustc invocations out: they carry `/deps/` too, in
# `--extern foo=…/deps/libfoo-<hash>.rmeta`, but they do not end there.
#
# The folder is cargo's to choose: `deps/` up to 1.99, and
# `build/<package>/<hash>/out/` from 1.100. The plain form is printed for a
# test binary and nothing else, so it is read from any folder, and the JSON
# decides whose it is. The `--verbose` form is also how cargo shows a build
# script it runs, so it is read from those two folders alone; a build script
# there has no hash after its name.
BINARY = r"[A-Za-z0-9_.\-]+-[0-9a-f]{8,}(?:\.exe)?"
PLACE = r"(?:deps|build[/\\][^/\\`]+[/\\][0-9a-f]{8,}[/\\]out)"
RUNNING_PLAIN = re.compile(rf"^\s+Running\s+[^(`]*\((?P<path>[^)]*[/\\]{BINARY})\)\s*$")
RUNNING_VERBOSE = re.compile(rf"^\s+Running\s+`(?P<path>[^`]*[/\\]{PLACE}[/\\]{BINARY})`\s*$")
# The plain form with a path RUNNING_PLAIN does not read: a test binary named
# some other way. It belongs to no package here, so the run fails where a
# skipped line would leave that binary's tests out of every count.
RUNNING_UNREAD = re.compile(r"^\s+Running\s+[^(`]*\([^)]*\)\s*$")

# Doctests are attributed by lib name, not by binary — there is no executable.
DOC_TESTS = re.compile(r"^\s+Doc-tests\s+(?P<lib>[A-Za-z0-9_]+)\s*$")

# A build-status line ends whatever section was open. Under `--verbose` the
# rustdoc invocation inside a Doc-tests section is not one of these, so the
# section survives it.
BUILD_STATUS = re.compile(
    r"^\s+(Compiling|Fresh|Finished|Checking|Building|Downloading|Downloaded|Updating|Blocking|Installing)\b"
)


def package_name(package_id: str) -> str:
    """The package name out of a cargo PackageId.

    Cargo spells the same thing two ways, and both are in this workspace:
    `…/crates/gglib-core#0.15.3` when the directory matches the package name,
    and `…/src-tauri#gglib-app@0.15.3` when it does not.
    """
    path, _, fragment = package_id.rpartition("#")
    if "@" in fragment:
        return fragment.rpartition("@")[0]
    return path.rstrip("/").rpartition("/")[2]


def binary_name(path: str) -> str:
    """A path's last part, whichever separator it is written with: a Windows
    run's files are also read on Linux and macOS."""
    return re.split(r"[/\\]", path)[-1]


def artifacts(artifacts_path: str):
    """(package, target name, target kinds, binary or None) for each artifact
    in the JSON stream, build scripts left out."""
    with open(artifacts_path, encoding="utf-8", errors="replace") as stream:
        for line in stream:
            line = line.strip()
            if not line.startswith("{"):
                continue
            try:
                message = json.loads(line)
            except ValueError:
                continue
            if message.get("reason") != "compiler-artifact":
                continue

            target = message.get("target") or {}
            kinds = target.get("kind") or []
            # Build scripts share the basename `build-script-build` across every
            # package that has one. Nothing ever runs them as a test, but they
            # would collide in the map, so they do not go in it.
            if "custom-build" in kinds:
                continue

            package = package_name(message.get("package_id", ""))
            if not package:
                continue

            executable = message.get("executable")
            yield package, target.get("name", ""), kinds, binary_name(executable) if executable else None


def build_maps(artifacts_path: str) -> tuple[dict[str, str], dict[str, str]]:
    """Binary basename → package, and lib name → package, from the JSON stream."""
    by_binary: dict[str, str] = {}
    by_lib: dict[str, str] = {}

    for package, name, kinds, binary in artifacts(artifacts_path):
        if binary:
            by_binary[binary] = package
        if any(kind in ("lib", "rlib", "proc-macro") for kind in kinds):
            by_lib[name] = package

    by_lib.pop("", None)
    return by_binary, by_lib


def split(output_path: str, by_binary: dict[str, str], by_lib: dict[str, str]):
    """Group the run's lines by package, and report what could not be grouped."""
    sections: dict[str, list[str]] = {}
    unmapped: list[str] = []
    doc_sections = 0
    test_sections = 0
    current: str | None = None

    with open(output_path, encoding="utf-8", errors="replace") as stream:
        for raw in stream:
            raw = raw.rstrip("\n")
            plain = ANSI.sub("", raw)

            running = RUNNING_PLAIN.match(plain) or RUNNING_VERBOSE.match(plain)
            doc = DOC_TESTS.match(plain)

            if running:
                key = binary_name(running.group("path"))
                current = by_binary.get(key)
                test_sections += 1
                if current is None:
                    unmapped.append(key)
                    continue
            elif doc:
                lib = doc.group("lib")
                current = by_lib.get(lib)
                doc_sections += 1
                if current is None:
                    unmapped.append(f"Doc-tests {lib}")
                    continue
            elif RUNNING_UNREAD.match(plain):
                current = None
                unmapped.append(plain.strip())
                continue
            elif BUILD_STATUS.match(plain):
                current = None
                continue

            if current is not None:
                sections.setdefault(current, []).append(raw)

    return sections, unmapped, test_sections, doc_sections


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("artifacts", help="output of `cargo test --no-run --message-format=json`")
    parser.add_argument("output", help="output of the `cargo test` run itself")
    parser.add_argument("--out", default=".", help="directory to write rust-test-<crate>.txt into")
    args = parser.parse_args()

    if not os.path.exists(args.output):
        print(f"ℹ {args.output} does not exist — the build failed before any test ran, nothing to split")
        return 0

    by_binary, by_lib = build_maps(args.artifacts)
    if not by_binary:
        print(f"❌ {args.artifacts} named no test binaries.")
        print("   `cargo test --no-run --message-format=json` should emit a compiler-artifact")
        print("   message with a populated `executable` for every one, warm build or cold.")
        return 1

    sections, unmapped, test_sections, doc_sections = split(args.output, by_binary, by_lib)

    if not sections and not unmapped:
        print(f"ℹ {args.output} contains no test sections — the build failed before any test ran")
        return 0

    if unmapped:
        print("❌ these sections could not be attributed to a package:")
        for name in sorted(set(unmapped)):
            print(f"     {name}")
        print("\n   Every test binary should appear in the --message-format=json stream.")
        print("   If one does not, the two cargo invocations resolved different builds.")
        return 1

    # The doctests are only run by the plain `cargo test` above — the separate
    # `cargo test --doc` step was deleted because it re-ran these very sections
    # for an identical result. If they ever stop appearing, that deletion has
    # silently cost coverage, and this is the thing that says so.
    #
    # Only checked when the run got far enough to produce test sections at all,
    # and only when nothing failed: cargo runs the doctests last, so a red run
    # without --no-fail-fast legitimately stops before reaching them.
    failed = any(
        line.startswith("test result: FAILED.")
        for lines in sections.values()
        for line in lines
    )
    if test_sections and not doc_sections and not failed:
        print("❌ the run produced no `Doc-tests` sections.")
        print("   Plain `cargo test` runs doctests, which is why ci.yml has no separate")
        print("   `cargo test --doc` step. Adding `--all-targets` to the run would drop")
        print("   them silently; if that is what happened, restore the --doc step.")
        return 1

    os.makedirs(args.out, exist_ok=True)
    for package in sorted(sections):
        path = os.path.join(args.out, f"rust-test-{package}.txt")
        with open(path, "w", encoding="utf-8") as handle:
            handle.write("\n".join(sections[package]) + "\n")

    print(f"✅ split {test_sections} test binaries and {doc_sections} doctest sets across {len(sections)} crates")
    for package in sorted(sections):
        passed = sum(
            int(match.group(1))
            for line in sections[package]
            for match in [re.search(r"test result: (?:ok|FAILED)\. (\d+) passed", line)]
            if match
        )
        print(f"     {package:28s} {passed:5d} passed")
    if failed:
        print("\n⚠ at least one binary reported failures; cargo's exit status is what gates the job")
    return 0


# The self-test's planted run: three test binaries and one doctest set, in
# three crates. gglib-agent's binary carries no crate name and gglib-cli's is
# named for its `[[bin]]`, so only the JSON stream can place either.
SELF_TEST_BINARIES = [
    # (package id's tail, target kind, target name, binary, the source as
    # cargo shows it, tests)
    ("crates/gglib-core#0.37.0", "lib", "gglib_core", "gglib_core-0123456789abcdef", ("unittests ", "src", "lib.rs"), 2),
    ("crates/gglib-agent#0.37.0", "test", "integration_guards", "integration_guards-fedcba9876543210", ("", "tests", "integration_guards.rs"), 3),
    ("crates/gglib-cli#0.37.0", "bin", "gglib", "gglib-0011223344556677", ("unittests ", "src", "main.rs"), 1),
]
SELF_TEST_EXPECTED = {"gglib-core": 2 + 4, "gglib-agent": 3, "gglib-cli": 1}

# One case per spelling: the checkout's root as cargo's JSON names it, the
# path separator, the suffix of an executable, whether the run was
# `--verbose`, and whether the binaries are where cargo 1.100 puts them.
SELF_TEST_CASES = [
    ("Linux", "/home/runner/work/gglib/gglib", "/", "", False, False),
    ("Linux, --verbose", "/home/runner/work/gglib/gglib", "/", "", True, False),
    ("Windows", "D:\\a\\gglib\\gglib", "\\", ".exe", False, False),
    ("Linux, cargo 1.100", "/home/runner/work/gglib/gglib", "/", "", False, True),
    ("Linux, cargo 1.100, --verbose", "/home/runner/work/gglib/gglib", "/", "", True, True),
    ("Windows, cargo 1.100", "D:\\a\\gglib\\gglib", "\\", ".exe", False, True),
]


def self_test_run(root: str, sep: str, suffix: str, verbose: bool, by_package: bool) -> tuple[str, str]:
    """The JSON stream and the test output of one planted run."""
    target = [root, "target", "debug"]

    def place(tail: str, binary: str) -> list[str]:
        """The folder of a test binary, from the target directory: `deps`,
        or the package's own with the binary's hash."""
        if not by_package:
            return ["deps"]
        return ["build", tail.split("#")[0].split("/")[-1], binary.rsplit("-", 1)[1], "out"]

    url = "path+file://" + ("/" if not root.startswith("/") else "") + root.replace("\\", "/")
    # A build script, which every package with one names alike.
    script = ["build", "gglib-core", "00aa11bb22cc33dd", "out", "build_script_build"] if by_package else ["build", "gglib-core-00", "build-script-build"]
    script_path = sep.join(target + script) + suffix
    artifacts = [
        {"reason": "compiler-artifact", "package_id": f"{url}/crates/gglib-core#0.37.0",
         "target": {"kind": ["custom-build"], "name": "build-script-build"},
         "executable": script_path},
        {"reason": "build-finished", "success": True},
    ]
    output = ["   Compiling gglib-core v0.37.0", "    Finished `test` profile [unoptimized + debuginfo] target(s) in 1.00s"]
    if verbose:
        # `--verbose` shows a build script it runs as it shows a test binary.
        output.insert(1, f"     Running `{script_path}`")

    def results(count: int) -> list[str]:
        return (
            ["", f"running {count} tests"]
            + [f"test planted::case_{n} ... ok" for n in range(count)]
            + ["", f"test result: ok. {count} passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s", ""]
        )

    for tail, kind, name, binary, (label, folder, source), count in SELF_TEST_BINARIES:
        executable = sep.join(target + place(tail, binary) + [binary + suffix])
        artifacts.append({"reason": "compiler-artifact", "package_id": f"{url}/{tail}",
                          "target": {"kind": [kind], "name": name}, "executable": executable})
        if verbose:
            output.append(f"     Running `{executable}`")
        else:
            shown = sep.join(["target", "debug"] + place(tail, binary) + [binary + suffix])
            output.append(f"     Running {label}{folder}{sep}{source} ({shown})")
        output += results(count)
    output += ["   Doc-tests gglib_core"] + results(4)
    return "\n".join(json.dumps(message) for message in artifacts) + "\n", "\n".join(output) + "\n"


def self_test() -> int:
    failures: list[str] = []
    with tempfile.TemporaryDirectory() as tmp:
        for name, root, sep, suffix, verbose, by_package in SELF_TEST_CASES:
            artifacts, output = self_test_run(root, sep, suffix, verbose, by_package)
            artifacts_path = os.path.join(tmp, "artifacts.json")
            output_path = os.path.join(tmp, "output.txt")
            with open(artifacts_path, "w", encoding="utf-8") as handle:
                handle.write(artifacts)
            with open(output_path, "w", encoding="utf-8") as handle:
                handle.write(output)

            by_binary, by_lib = build_maps(artifacts_path)
            sections, unmapped, test_sections, doc_sections = split(output_path, by_binary, by_lib)
            passed = {
                package: sum(
                    int(match.group(1))
                    for line in lines
                    for match in [re.search(r"test result: ok\. (\d+) passed", line)]
                    if match
                )
                for package, lines in sections.items()
            }
            if unmapped:
                failures.append(f"{name}: no package for {', '.join(sorted(set(unmapped)))}")
            if (test_sections, doc_sections) != (len(SELF_TEST_BINARIES), 1):
                failures.append(
                    f"{name}: read {test_sections} test binaries and {doc_sections} doctest sets, "
                    f"planted {len(SELF_TEST_BINARIES)} and 1"
                )
            if passed != SELF_TEST_EXPECTED:
                failures.append(f"{name}: split into {passed}, planted {SELF_TEST_EXPECTED}")

        # A test binary's line in a spelling nobody reads yet is named as one
        # no package owns, and what was read is counted as before.
        odd = "     Running tests/odd.rs (target/debug/somewhere/odd_tests)"
        artifacts, output = self_test_run("/home/runner/work/gglib/gglib", "/", "", False, False)
        with open(artifacts_path, "w", encoding="utf-8") as handle:
            handle.write(artifacts)
        with open(output_path, "w", encoding="utf-8") as handle:
            handle.write(output + odd + "\n\nrunning 1 test\ntest planted::unread ... ok\n\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n")
        sections, unmapped, test_sections, _ = split(output_path, *build_maps(artifacts_path))
        counted = sum(line.startswith("test planted::") for lines in sections.values() for line in lines)
        if unmapped != [odd.strip()] or test_sections != len(SELF_TEST_BINARIES) or counted != sum(SELF_TEST_EXPECTED.values()):
            failures.append(f"a line for a test binary in an unread spelling: named {unmapped}, with {test_sections} binaries and {counted} tests read")

    if failures:
        print("❌ self-test: a planted run did not split as planted:")
        for failure in failures:
            print(f"     {failure}")
        return 1
    print(f"✅ self-test: {len(SELF_TEST_CASES)} planted runs split alike: {'; '.join(c[0] for c in SELF_TEST_CASES)}")
    return 0


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        sys.exit(self_test())
    sys.exit(main())
