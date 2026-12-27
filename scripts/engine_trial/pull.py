"""What GitHub says of the pull request a trial is for. Everything here reads."""

from __future__ import annotations

import json
import os
import re
import tempfile

from .common import ENGINES, LIMITS, Refusal, moved, run, said, script

# The checks a bump fails until its trial is recorded, by the one test that
# holds each pin to its record, and the check that sums the others up.
TRIAL_TEST = "each_pinned_engine_is_the_release_on_record_as_tried"
TRIAL_CHECKS = ("Test (Rust)", "Test (aarch64-apple-darwin)", "Test (x86_64-pc-windows-msvc)")
SUMMARY_CHECK = "CI Success"
RED = {"FAILURE", "ERROR", "TIMED_OUT", "CANCELLED", "ACTION_REQUIRED", "STARTUP_FAILURE"}


def repository() -> str:
    return said(["gh", "repo", "view", "--json", "nameWithOwner", "--jq", ".nameWithOwner"]).strip()


def file_at(repo: str, path: str, ref: str) -> str:
    return said(["gh", "api", "-H", "Accept: application/vnd.github.raw", f"repos/{repo}/contents/{path}?ref={ref}"])


def pull_request(number: int) -> dict:
    """The pull request: the engine it moves and to what, its commits, its files and its checks."""
    wanted = "state,isCrossRepository,headRefOid,baseRefOid,url,files,statusCheckRollup"
    fields = json.loads(said(["gh", "pr", "view", str(number), "--json", wanted]))
    if fields["state"] != "OPEN":
        raise Refusal(f"pull request {number} is {fields['state'].lower()}")
    if fields["isCrossRepository"]:
        raise Refusal(f"pull request {number} is from another repository; a trial is recorded on a branch here")
    repo = repository()
    base, head = fields["baseRefOid"], fields["headRefOid"]
    at_base = {engine: file_at(repo, spec["pin_file"], base) for engine, spec in ENGINES.items()}
    at_head = {engine: file_at(repo, spec["pin_file"], head) for engine, spec in ENGINES.items()}
    engine, before, after = moved(at_base, at_head)
    return {
        "engine": engine,
        "before": before,
        "candidate": after,
        "url": fields["url"],
        "repo": repo,
        "base": base,
        "head": head,
        "files": [entry["path"] for entry in fields.get("files") or []],
        "checks": fields.get("statusCheckRollup") or [],
    }


def other_files(pr: dict) -> list[str]:
    """The files a pull request changes beyond its engine's pin and the recordings."""
    pin = ENGINES[pr["engine"]]["pin_file"]
    return [path for path in pr["files"] if path != pin and not path.startswith("contracts/upstream/")]


def failed_tests(log: str) -> set[str]:
    """The tests a job's log says failed, by their own names."""
    return {name.rsplit("::", 1)[-1] for name in re.findall(r"\btest (\S+) \.\.\. FAILED", log)}


def red_checks(pr: dict) -> list[tuple[str, bool, str]]:
    """Each failing check: its name, whether a bump not yet tried fails it, and why."""
    red = [check for check in pr["checks"] if (check.get("conclusion") or check.get("state")) in RED]
    found: list[tuple[str, bool, str]] = []
    summary = False
    for check in red:
        name = check.get("name") or check.get("context") or "a check with no name"
        if name == SUMMARY_CHECK:
            summary = True
        elif name in TRIAL_CHECKS:
            job = re.search(r"/job/([0-9]+)", check.get("detailsUrl") or "")
            # A log holds colour codes, which `gh api` prints only when told to.
            argv = ["gh", "api", "--allow-escape-sequences", f"repos/{pr['repo']}/actions/jobs/{job.group(1) if job else 0}/logs"]
            code, log = run(argv, LIMITS["short"])
            tests = failed_tests(log) if code == 0 else set()
            if tests == {TRIAL_TEST}:
                found.append((name, True, "red until the trial is recorded"))
            elif tests:
                found.append((name, False, f"fails {', '.join(sorted(tests - {TRIAL_TEST}))}"))
            else:
                found.append((name, False, "its log names no failed test, or could not be read"))
        else:
            found.append((name, False, ""))
    if summary:
        expected = bool(found) and all(ok for _, ok, _ in found)
        found.append((SUMMARY_CHECK, expected, "red because of the checks above" if found else ""))
    return found


def changed_since(pr: dict, head: str) -> list[str] | None:
    """The files changed on the pull request since `head`; None when GitHub cannot compare them."""
    if pr["head"] == head:
        return []
    code, out = run(
        ["gh", "api", f"repos/{pr['repo']}/compare/{head}...{pr['head']}", "--jq", ".files[].filename"], LIMITS["short"]
    )
    return [line for line in out.splitlines() if line] if code == 0 else None


def flags_in(help_text: str) -> set[str]:
    """The flags a `--help` lists, as scripts/engine_pin_body.sh reads them."""
    with tempfile.TemporaryDirectory() as folder:
        path = os.path.join(folder, "help.txt")
        with open(path, "w", encoding="utf-8") as handle:
            handle.write(help_text)
        return set(said([script("engine_pin_body.sh"), "flags", path]).split())


def recorded(pr: dict) -> dict[str, set[str]]:
    """What the pull request's recordings of the engine gained and lost, as `additions.between` says it of two binaries."""
    found: dict[str, set[str]] = {}
    for kind, name, read in (("flags", "help.txt", flags_in), ("routes", "routes.txt", lambda text: set(text.split()))):
        path = f"contracts/upstream/{pr['engine']}/{name}"
        listed: dict[str, set[str]] = {}
        for side in ("base", "head"):
            try:
                listed[side] = read(file_at(pr["repo"], path, pr[side]))
            except Refusal as err:
                raise Refusal(f"{path} could not be read at the pull request's {side}: {err}") from err
            if not listed[side]:
                raise Refusal(f"{path} lists nothing at the pull request's {side}")
        found[kind], found[f"{kind}_gone"] = listed["head"] - listed["base"], listed["base"] - listed["head"]
    return found
