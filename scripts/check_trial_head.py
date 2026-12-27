#!/usr/bin/env python3
"""Fail a pull request that moves an engine's pin and changed after it was approved.

    scripts/check_trial_head.py <pull request number> [--base HEAD^1] [--head HEAD]
    scripts/check_trial_head.py --self-test

contracts/upstream/<engine>/trial.json names the commit the owner approved a
bump at (`trial.head`, written by scripts/record_trial.sh from the owner's
`/tried` comment). For each engine whose pin differs between --base and
--head, and whose record is of the new pin, every commit of the pull request
that is not an ancestor of the approved one is read, and one that changes any
file but the records themselves fails: contracts/upstream/*/trial.json, and
contracts/upstream/llama/approvals.json, which `/approve` writes. A merge
commit is not read, so main can be merged in. A record of the new pin that
names no commit, or one the pull request does not hold, fails too, since
nothing then says what was approved. Approving again names the new commit; it
needs no new run.

A pin whose record is of another release passes here: `Test (Rust)` fails it
until its trial is recorded.

The pins and the records are read from the checkout with git, and the
commits from GitHub with `gh api`, for the repository GITHUB_REPOSITORY names.
GitHub lists 250 commits of a pull request at most, so a list without the pull
request's own head is not the whole of it, and counts as not read. The
self-test runs first, on planted commits, a planted checkout and a planted gh.

Exit codes:
    0  no pin moved, or nothing changed since each approval
    1  something did (named on stdout), or the self-test failed
    2  the arguments were refused, or git or GitHub could not be read
"""

from __future__ import annotations

import argparse
import contextlib
import fnmatch
import io
import json
import os
import re
import subprocess
import sys
import tempfile
from collections.abc import Callable
from unittest import mock

PINS = {
    "llama": ("crates/gglib-core/src/domain/engine_pins.rs", "PINNED_LLAMA_RELEASE"),
    "sd": ("crates/gglib-runtime/src/sd/install/release.rs", "PINNED_SD_RELEASE"),
}
RECORDS = ("contracts/upstream/*/trial.json", "contracts/upstream/llama/approvals.json")


class Unread(Exception):
    """git or GitHub could not be read."""


def is_record(path: str) -> bool:
    # fnmatch's `*` crosses folders, and a record is directly in its engine's.
    return any(fnmatch.fnmatchcase(path, pattern) and path.count("/") == pattern.count("/") for pattern in RECORDS)


def since(commits: list[dict], approved: str) -> list[dict] | None:
    """The commits that are neither the approved one nor behind it, merges left out.

    `commits` is the pull request's, each with its `sha` and its `parents`'
    shas. None when the approved one is not among them.
    """
    parents = {commit["sha"]: commit["parents"] for commit in commits}
    if approved not in parents:
        return None
    behind, waiting = set(), [approved]
    while waiting:
        sha = waiting.pop()
        if sha in parents and sha not in behind:
            behind.add(sha)
            waiting += parents[sha]
    return [commit for commit in commits if commit["sha"] not in behind and len(commit["parents"]) < 2]


def problems(engine: str, trial: dict, commits: list[dict], files_of: Callable[[str], list[str]]) -> list[str]:
    """What is wrong with an engine's approval, one line each."""
    approved = (trial.get("trial") or {}).get("head")
    where = f"contracts/upstream/{engine}/trial.json"
    if not approved:
        return [f"{where} names no commit that was approved"]
    after = since(commits, approved)
    if after is None:
        return [f"{where} approves commit {approved}, which this pull request does not hold"]
    found = []
    for commit in after:
        changed = [path for path in files_of(commit["sha"]) if not is_record(path)]
        if changed:
            found.append(f"commit {commit['sha'][:9]} came after the approval of {approved[:9]} and changes {', '.join(changed)}")
    return found


def pin_in(text: str, constant: str) -> str | None:
    found = re.search(rf'{constant}: &str = "([^"]+)"', text)
    return found.group(1) if found else None


def output(argv: list[str]) -> str:
    try:
        done = subprocess.run(argv, capture_output=True, text=True, check=False, timeout=120)
    except (OSError, subprocess.TimeoutExpired) as err:
        raise Unread(f"{argv[0]}: {err}") from err
    if done.returncode != 0:
        raise Unread(f"{' '.join(argv)}: {done.stderr.strip()}")
    return done.stdout


def check(number: int, base: str, head: str) -> int:
    repo = os.environ.get("GITHUB_REPOSITORY") or ""
    if not repo:
        raise Unread("GITHUB_REPOSITORY is not set")
    commits: list[dict] | None = None

    def files_of(sha: str) -> list[str]:
        jq = ".files[] | .filename, (.previous_filename // empty)"
        return output(["gh", "api", "--paginate", f"repos/{repo}/commits/{sha}", "--jq", jq]).splitlines()

    wrong = []
    for engine, (path, constant) in PINS.items():
        before, after = (pin_in(output(["git", "show", f"{ref}:{path}"]), constant) for ref in (base, head))
        if before is None or after is None:
            raise Unread(f"{constant} is not in {path}")
        if before == after:
            continue
        trial = json.loads(output(["git", "show", f"{head}:contracts/upstream/{engine}/trial.json"]))
        if trial.get("release") != after:
            print(f"{engine} moves to {after}, which is not recorded as tried yet.")
            continue
        if commits is None:
            jq = ".[] | {sha, parents: [.parents[].sha]}"
            said = output(["gh", "api", "--paginate", f"repos/{repo}/pulls/{number}/commits?per_page=100", "--jq", jq])
            commits = [json.loads(line) for line in said.splitlines() if line]
            own = output(["gh", "api", f"repos/{repo}/pulls/{number}", "--jq", ".head.sha"]).strip()
            if own not in {commit["sha"] for commit in commits}:
                raise Unread(f"GitHub lists {len(commits)} commits of the pull request, and its head {own} is not one of them")
        found = problems(engine, trial, commits, files_of)
        wrong += found
        if not found:
            print(f"{engine} moves to {after}, and nothing but records changed since it was approved.")
    for line in wrong:
        print(f"::error title=changed after its approval::{line}. Approve it again: make engine-trial-approve PR={number}")
    return 1 if wrong else 0


# gh, answering `gh api <address> --jq <program>` from a file named for the address.
GH = """#!/bin/sh
for word; do
  case $word in repos/*) address=$word ;; esac
  program=$word
done
exec jq -rc "$program" "$PLANTED/$(printf %s "$address" | tr -c 'A-Za-z0-9' _)"
"""


def checked(folder: str) -> list[str]:
    """What `check` gets wrong on a planted checkout, with a planted gh."""
    failures = []
    trial = "contracts/upstream/sd/trial.json"
    checkout, answers = os.path.join(folder, "checkout"), os.path.join(folder, "answers")
    # A git hook names its own repository to git; the planted one is meant here.
    kept = {name: value for name, value in os.environ.items() if not name.startswith("GIT_")}
    path = f"{folder}{os.pathsep}{os.environ.get('PATH', '')}"
    environment = {**kept, "PATH": path, "PLANTED": answers, "GITHUB_REPOSITORY": "o/r"}

    def plant(path: str, text: str) -> None:
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w", encoding="utf-8") as handle:
            handle.write(text)

    def commit(name: str, pin: str, record: dict) -> None:
        for engine, (path, constant) in PINS.items():
            plant(os.path.join(checkout, path), f'pub const {constant}: &str = "{pin if engine == "sd" else "b1"}";\n')
        plant(os.path.join(checkout, trial), json.dumps(record))
        output(["git", "add", "--all"])
        output(["git", "-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false",
                "-c", "core.hooksPath=/dev/null", "commit", "-q", "-m", name])
        output(["git", "tag", name])

    def answer(address: str, fields: object) -> None:
        plant(os.path.join(answers, re.sub("[^A-Za-z0-9]", "_", f"repos/o/r/{address}")), json.dumps(fields))

    def expect(name: str, head: str, code: int | None, words: str, last: str = "late") -> None:
        """`check` of `head` against `base`, the pull request's head being `last`; no code is `Unread`."""
        answer("pulls/9", {"head": {"sha": last}})
        said = io.StringIO()
        try:
            with contextlib.redirect_stdout(said):
                got = check(9, "base", head)
        except Unread as err:
            got = None
            said.write(str(err))
        if got != code or words not in said.getvalue():
            failures.append(f"{name}: {got}, {said.getvalue()}")

    plant(os.path.join(folder, "gh"), GH)
    os.chmod(os.path.join(folder, "gh"), 0o755)
    os.makedirs(checkout)
    here = os.getcwd()
    with mock.patch.dict(os.environ, environment, clear=True):
        os.chdir(checkout)
        try:
            output(["git", "init", "-q"])
            commit("base", "master-1-a", {"release": "master-1-a", "trial": None})
            commit("untried", "master-2-b", {"release": "master-1-a", "trial": None})
            commit("tried", "master-2-b", {"release": "master-2-b", "trial": {"head": "fix"}})
            answer("pulls/9/commits?per_page=100",
                   [{"sha": sha, "parents": [{"sha": parent}]} for sha, parent in (("fix", "m0"), ("late", "fix"))])

            expect("no pin moved", "base", 0, "")
            expect("a pin whose record is of another release passes", "untried", 0, "master-2-b, which is not recorded as tried yet")
            answer("commits/late", {"files": [{"filename": trial}]})
            expect("a record after the approval passes", "tried", 0, "nothing but records changed")
            answer("commits/late", {"files": [{"filename": trial}, {"filename": "README.md"}]})
            expect("a file changed after the approval fails", "tried", 1, "commit late came after the approval of fix and changes README.md")
            answer("commits/late", {"files": [{"filename": trial, "previous_filename": "src/a.rs"}]})
            expect("a file renamed onto a record fails", "tried", 1, "changes src/a.rs")
            answer("commits/late", {"files": [{"filename": trial}]})
            expect("a list of commits without the pull request's head is not read", "tried", None, "its head later is not one of them", "later")
            os.unlink(os.path.join(answers, "repos_o_r_commits_late"))
            expect("a commit GitHub does not give is not read", "tried", None, "commits/late")
        finally:
            os.chdir(here)
    return failures


def self_test() -> bool:
    failures = []

    def commit(sha: str, *parents: str) -> dict:
        return {"sha": sha, "parents": list(parents)}

    # bump -> fix -> record -> merge of main (m1, m2) -> late
    line = [commit("bump", "m0"), commit("fix", "bump"), commit("record", "fix"), commit("merge", "record", "m2")]
    trial = "contracts/upstream/sd/trial.json"
    files = {
        "bump": ["crates/pin.rs"], "fix": ["README.md"], "record": [trial], "merge": ["src/from_main.rs"],
        "approvals": ["contracts/upstream/llama/approvals.json"], "late": ["README.md", trial],
        "deep": ["contracts/upstream/sd/x/trial.json"], "help": ["contracts/upstream/sd/help.txt"],
    }

    def expect(name: str, approved: str | None, commits: list[dict], *wanted: str) -> None:
        got = problems("sd", {"trial": {"head": approved}}, commits, files.__getitem__)
        if len(got) != len(wanted) or any(words not in text for words, text in zip(wanted, got)):
            failures.append(f"{name}: {got}")

    expect("the record itself, and main merged in, pass", "fix", line)
    expect("an approval at the head passes", "merge", line)
    expect("an approval written after it passes", "fix", [*line, commit("approvals", "merge")])
    expect("a commit after the approval fails", "fix", [*line, commit("late", "merge")], "commit late came after the approval of fix and changes README.md")
    expect("a commit between the bump and the head fails an approval of the bump", "bump", line, "commit fix came after")
    expect("GitHub's order does not matter", "fix", [commit("late", "merge"), *reversed(line)], "commit late")
    expect("a commit beside the approved one fails", "fix", [*line, commit("late", "bump")], "commit late")
    expect("a file deeper than a record is not one", "fix", [*line, commit("deep", "merge")], "sd/x/trial.json")
    expect("a recording is not a record", "fix", [*line, commit("help", "merge")], "help.txt")
    expect("an approval of a commit that is gone fails", "gone", line, "does not hold")
    expect("a record with no commit fails", None, line, "names no commit")
    if problems("sd", {"release": "x", "trial": None}, line, files.__getitem__) != [f"{trial} names no commit that was approved"]:
        failures.append("a record of no trial")
    if pin_in('pub const PINNED_SD_RELEASE: &str = "master-1-a";', PINS["sd"][1]) != "master-1-a":
        failures.append("a pin is read")
    with tempfile.TemporaryDirectory() as folder:
        try:
            failures += checked(os.path.realpath(folder))
        except (Unread, json.JSONDecodeError) as err:
            failures.append(f"the planted checkout: {err}")

    for failure in failures:
        print(f"❌ check_trial_head.py self-test: {failure}", file=sys.stderr)
    return not failures


def main() -> int:
    parser = argparse.ArgumentParser(description="Fail a pull request that changed after its engine bump was approved.")
    parser.add_argument("number", type=int, nargs="?", help="the pull request's number")
    parser.add_argument("--base", default="HEAD^1")
    parser.add_argument("--head", default="HEAD")
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    if not args.self_test and args.number is None:
        parser.error("name the pull request")
    if not self_test():
        return 1
    if args.self_test:
        print("✅ check_trial_head.py: the self-test passed", file=sys.stderr)
        return 0
    try:
        return check(args.number, args.base, args.head)
    except (Unread, json.JSONDecodeError) as err:
        print(f"::error title=the approval could not be checked::{err}")
        return 2


if __name__ == "__main__":
    sys.exit(main())
