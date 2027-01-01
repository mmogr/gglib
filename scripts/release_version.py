#!/usr/bin/env python3
"""The check a version passes before it is released.

    scripts/release_version.py check --version V --tags FILE
    scripts/release_version.py --self-test

A release is the version `main` reads, tagged `vX.Y.Z` on the commit that set
it. `check` holds the version to three rules, and prints `version=V` and
`previous=vP` on stdout for $GITHUB_OUTPUT and nothing else:

* It is `X.Y.Z`: three numbers and nothing after them.
* It is not tagged.
* It is above every version that is: apt, dnf, pacman, the AUR, Homebrew and
  the docs site each carry one version, and release.yml would replace the
  newer with the older.

`previous` is the newest version tagged before it, where the release's notes
start. A refusal is one `::error::` line on stderr and exit 1. It says what
is wrong with the version; how that is put right differs by caller, and each
workflow says it.

release-please.yml runs it on the version the release PR proposes, before
the lockfiles are moved to it, and release-tag.yml on the version `main`
reads, before anything is tagged.

FILE holds one ref per line: bare tags, or `git ls-remote` output, whose sha
and `refs/tags/` are dropped and whose `^{}` entries are skipped. `-` is
stdin. A tag that is not `vX.Y.Z` is not a version, and is passed over.
Nothing here runs git; the workflows pass what they already read.

Exit codes:
    0  passed, or the self-test passed
    1  refused (the reason is printed), or the self-test failed
"""

from __future__ import annotations

import argparse
import contextlib
import io
import os
import re
import sys
import tempfile
from typing import Dict, List, Optional, Sequence, Tuple

VERSION = re.compile(r"^(\d+)\.(\d+)\.(\d+)$")
CHANNELS = "apt, dnf, pacman, the AUR, Homebrew and the docs site"

Version = Tuple[int, int, int]


class Refusal(Exception):
    pass


def parse(text: str) -> Optional[Version]:
    """`X.Y.Z` as three numbers; None for anything else."""
    found = VERSION.match(text)
    if not found:
        return None
    major, minor, patch = found.groups()
    return int(major), int(minor), int(patch)


def spell(version: Version) -> str:
    return ".".join(str(part) for part in version)


def tags_in(lines: Sequence[str]) -> List[str]:
    """Bare tag names from a file of refs, as `git tag -l` or `git ls-remote` write them."""
    names = []
    for raw in lines:
        line = raw.strip()
        if not line:
            continue
        name = line.split()[-1]
        if name.endswith("^{}"):
            continue
        if name.startswith("refs/tags/"):
            name = name[len("refs/tags/") :]
        names.append(name)
    return names


def released(tags: Sequence[str]) -> List[Version]:
    """The versions that are tagged, the oldest first."""
    found = [parse(tag[1:]) for tag in tags if tag.startswith("v")]
    return sorted(version for version in found if version is not None)


def check(text: str, tags: Sequence[str]) -> Dict[str, str]:
    version = parse(text)
    if version is None:
        raise Refusal(f"'{text}' is not a version X.Y.Z, and nothing else is released")
    shipped = released(tags)
    if version in shipped:
        raise Refusal(f"v{text} is tagged already, and a version is released once")
    if not shipped:
        raise Refusal(f"no version is tagged before {text}, so there is nothing for its notes to start from")
    newest = shipped[-1]
    if version < newest:
        raise Refusal(
            f"v{spell(newest)} is the newest version, and {text} is not above it: releasing it would downgrade "
            f"{CHANNELS}, which each carry one version"
        )
    return {"version": text, "previous": f"v{spell(newest)}"}


# --- self-test ---------------------------------------------------------------

# Tags as the repository holds them: versions, and beside them the tags of
# candidates, which are not versions.
TODAY = ["v0.42.0", "v0.43.0-rc.1", "v0.43.0-rc.2", "v0.43.0", "v0.43.1-rc.1", "v0.43.1-rc.2", "v0.43.1-rc.3"]
LS_REMOTE = [
    "0123456789abcdef0123456789abcdef01234567\trefs/tags/v0.43.0",
    "89abcdef0123456789abcdef0123456789abcdef\trefs/tags/v0.43.0^{}",
    "",
    "fedcba9876543210fedcba9876543210fedcba98\trefs/tags/v0.43.1-rc.3",
    "00000000000000000000000000000000000000aa\trefs/tags/archive/repair-rate-signal",
]


def self_test() -> bool:
    failures: List[str] = []

    def passes(name: str, got: Dict[str, str], want: Dict[str, str]) -> None:
        if got != want:
            failures.append(f"{name}: got {got}, want {want}")

    def refuses(name: str, run, *needles: str) -> None:
        try:
            got = run()
        except Refusal as refusal:
            missing = [needle for needle in needles if needle not in str(refusal)]
            if missing:
                failures.append(f"{name}: refused without {missing!r}: {refusal}")
            return
        failures.append(f"{name}: passed with {got}, and must refuse")

    # tags: `git ls-remote` output and bare names both read, and only a vX.Y.Z is a version.
    if tags_in(LS_REMOTE) != ["v0.43.0", "v0.43.1-rc.3", "archive/repair-rate-signal"]:
        failures.append(f"tags: ls-remote read as {tags_in(LS_REMOTE)}")
    if released(tags_in(LS_REMOTE)) != [(0, 43, 0)]:
        failures.append(f"tags: the versions in ls-remote read as {released(tags_in(LS_REMOTE))}")
    # `git ls-remote` lists tags as text, so v0.10.0 comes before v0.9.0.
    if released(["v0.10.0", "v0.10.0-rc.1", "v0.9.0", "0.11.0", "v1", "vNext"]) != [(0, 9, 0), (0, 10, 0)]:
        failures.append("tags: versions sort as numbers whatever order they are listed in, and only vX.Y.Z counts")

    # check
    passes("a patch", check("0.43.1", TODAY), {"version": "0.43.1", "previous": "v0.43.0"})
    passes("a minor", check("0.44.0", TODAY), {"version": "0.44.0", "previous": "v0.43.0"})
    passes("a major, past a skipped minor", check("1.0.0", TODAY), {"version": "1.0.0", "previous": "v0.43.0"})
    passes("the next after a patch", check("0.43.2", TODAY + ["v0.43.1"]), {"version": "0.43.2", "previous": "v0.43.1"})
    passes("ls-remote output", check("0.43.1", tags_in(LS_REMOTE)), {"version": "0.43.1", "previous": "v0.43.0"})
    passes("tags listed as text, the newest not last", check("0.43.1", ["v0.10.0", "v0.43.0", "v0.9.1"]), {"version": "0.43.1", "previous": "v0.43.0"})
    refuses("a candidate", lambda: check("0.43.1-rc.4", TODAY), "not a version X.Y.Z")
    refuses("a suffix carried on a bump", lambda: check("0.43.2-rc.3", TODAY), "not a version X.Y.Z")
    refuses("with a v", lambda: check("v0.43.1", TODAY), "not a version X.Y.Z")
    refuses("not a version", lambda: check("banana", TODAY), "not a version X.Y.Z")
    refuses("two numbers", lambda: check("0.44", TODAY), "not a version X.Y.Z")
    refuses("tagged already", lambda: check("0.43.0", TODAY), "v0.43.0 is tagged already")
    refuses(
        "below the newest",
        lambda: check("0.42.1", TODAY),
        "v0.43.0 is the newest version", "downgrade", "each carry one version",
    )
    refuses(
        "below the newest by a patch, after a later minor",
        lambda: check("0.43.1", TODAY + ["v0.44.0"]),
        "v0.44.0 is the newest version",
    )
    refuses(
        "below the newest by a patch of its own minor",
        lambda: check("0.43.1", ["v0.43.0", "v0.43.2"]),
        "v0.43.2 is the newest version", "0.43.1 is not above it",
    )
    refuses("below the newest, the tags listed as text", lambda: check("0.9.2", ["v0.10.0", "v0.9.1"]), "v0.10.0 is the newest version")
    refuses("nothing before", lambda: check("0.1.0", ["v0.1.0-rc.1"]), "no version is tagged before")

    # The command line: the two lines a workflow appends to $GITHUB_OUTPUT on
    # stdout and exit 0, or one `::error::` line on stderr, nothing on stdout
    # and exit 1.
    def run(*argv: str) -> Tuple[int, str, str]:
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = main(list(argv))
        return code, out.getvalue(), err.getvalue()

    with tempfile.NamedTemporaryFile("w", suffix=".txt", delete=False, encoding="utf-8") as handle:
        handle.write("\n".join(LS_REMOTE) + "\n")
    try:
        got = run("check", "--version", "0.43.1", "--tags", handle.name)
        if got != (0, "version=0.43.1\nprevious=v0.43.0\n", ""):
            failures.append(f"command line: a version that passes gave {got}")
        code, out, err = run("check", "--version", "0.43.1-rc.4", "--tags", handle.name)
        if code != 1 or out != "" or not err.startswith("::error::") or err.count("\n") != 1:
            failures.append(f"command line: a refusal gave {(code, out, err)}")
    finally:
        os.unlink(handle.name)

    if not failures:
        print("✓ release_version.py self-test: a release is an untagged X.Y.Z above every tagged version, and its notes start at the newest of those", file=sys.stderr)
        return True
    print("✗ release_version.py self-test failed:", file=sys.stderr)
    for failure in failures:
        print(f"    {failure}", file=sys.stderr)
    return False


# --- command line ------------------------------------------------------------


def read_tags(path: str) -> List[str]:
    if path == "-":
        return tags_in(sys.stdin.read().splitlines())
    with open(path, encoding="utf-8") as handle:
        return tags_in(handle.read().splitlines())


def main(argv: Optional[List[str]] = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("--self-test", action="store_true", help="run the fixtures only")
    commands = parser.add_subparsers(dest="command")
    sub = commands.add_parser("check", help="hold a version to the rules of a release")
    sub.add_argument("--version", required=True, help="the version, X.Y.Z")
    sub.add_argument("--tags", required=True, help="a file of tags, or - for stdin")
    args = parser.parse_args(argv)

    if args.self_test:
        return 0 if self_test() else 1
    if args.command is None:
        parser.print_usage(sys.stderr)
        return 2
    try:
        out = check(args.version, read_tags(args.tags))
    except Refusal as refusal:
        print(f"::error::{refusal}", file=sys.stderr)
        return 1
    for key, value in out.items():
        print(f"{key}={value}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
