"""The approval: what the run found, the person's answers, and the comment that records them."""

from __future__ import annotations

import datetime
import json
import os
import platform
import shutil
import subprocess
import sys
import tempfile
from collections.abc import Callable

from . import additions, report
from .checks import NEW
from .common import (
    ENGINES,
    Refusal,
    backend,
    gglib,
    installed,
    names_release,
    plain,
    record_time,
    said,
    this_machine,
    used_since,
)
from .pull import changed_since, pull_request, recorded
from .runner import settings_now
from .state import DONE, Trial

NOTHING, USE, REPLACES, UNDECIDED = "nothing to do", "gglib should use it", "it replaces gglib's code", "undecided"
ANSWERS = {"1": NOTHING, "2": USE, "3": REPLACES}
Ask = Callable[[str], str]

FOR_THE_READING = "If the `ADR criterion moved` check is red on help_diff.options, comment this line on the pull request:"


def ask(question: str) -> str:
    """One line typed by a person on this terminal; a refusal where there is none.

    The terminal is opened once to read and once to write. Python opens no
    text file both ways on what cannot seek, and a terminal cannot: one `r+`
    open fails on every terminal, with an error that reads here as there
    being none.
    """
    try:
        with open("/dev/tty", encoding="utf-8") as heard, open("/dev/tty", "w", encoding="utf-8") as shown:
            shown.write(question)
            shown.flush()
            return heard.readline().strip()
    except OSError as err:
        raise Refusal("there is no terminal to ask on: approving is a person's act; run this in your own terminal") from err


def comment(facts: dict) -> str:
    """The comment an approval posts: the request, then what was seen and decided, as JSON."""
    body = json.dumps(facts, indent=2, sort_keys=True)
    return f"/tried {facts['engine']} {facts['release']}\n\n```json\n{body}\n```\n"


def described(addition: dict) -> str:
    """One addition with what is known of it."""
    row = {"": "it matches no row of overlaps.json", "unread": "it could not be matched against overlaps.json"}.get(
        addition["row"], f"it matches the row {addition['row']}"
    )
    if addition["get"] is None:
        return f"{addition['name']}, a flag: {row}"
    got = "it was not asked" if addition["get"] == additions.NOT_ASKED else f"a GET of it got {addition['get']}"
    if addition["get"] in additions.UNTOLD:
        got += f", and {additions.CANNOT_TELL}"
    return f"{addition['name']}, a route: {row}; {got}"


def decided(found: list[dict], question: Ask | None) -> dict[str, str]:
    """A decision for each addition. With no one to ask, what a person must answer is `undecided`."""
    quiet = [addition for addition in found if additions.does_nothing(addition)]
    decisions = {addition["name"]: NOTHING for addition in quiet}
    if quiet and question:
        print("\nThese match nothing gglib does, and are off as gglib starts the engine:")
        for addition in quiet:
            print(f"  {described(addition)}")
        if question("Press Enter to record each as 'nothing to do', or type anything to stop: "):
            raise Refusal("not approved: the additions were not accepted")
    for addition in found:
        if addition in quiet:
            continue
        if question is None:
            decisions[addition["name"]] = UNDECIDED
            continue
        print(f"\n{described(addition)}")
        for number, words in ANSWERS.items():
            print(f"  {number} {words}")
        while (answer := question("1, 2 or 3: ")) not in ANSWERS:
            if not answer:
                raise Refusal(f"not approved: {addition['name']} was not decided")
        note = ""
        while answer != "1" and not note:
            note = plain(question("A short note, such as an issue's number: "))[:160].strip()
        decisions[addition["name"]] = ANSWERS[answer] + (f": {note}" if note else "")
    return decisions


def reading_line(found: list[dict], decisions: dict[str, str]) -> str | None:
    """The `/approve` line for the reading of llama-server's flags, from what was decided of each new one.

    None when no flag came, or when one is undecided.
    """
    flags = {addition["name"]: decisions[addition["name"]] for addition in found if addition["get"] is None}
    if not flags or UNDECIDED in flags.values():
        return None
    said_of_each = "; ".join(f"{name}, {decision}" for name, decision in flags.items())
    return f"/approve help_diff.options keeping, because each flag that came was decided: {said_of_each}"


def tried(number: int, program: str, settings: dict[str, str]) -> tuple[Trial, dict, str, str]:
    """The finished trial, the pull request now, the install's record and its version line; or why not to approve."""
    trial = Trial(settings, str(number))
    if not trial.load():
        raise Refusal(f"no trial of pull request {number} was run here; run `make engine-trial PR={number}` first")
    failed = report.failures(trial.state, NEW)
    if failed:
        raise Refusal("the candidate failed a check, and that is not approved past:\n" + "\n".join(f"  - {line}" for line in failed))
    if trial.state["status"] != DONE:
        raise Refusal(f"no trial of pull request {number} is finished here ({trial.state['status']}); run it again")
    engine, candidate, product = trial.engine, trial.state["candidate"], trial.state["product"]
    pr = pull_request(number)
    if (pr["engine"], pr["candidate"]) != (engine, candidate):
        raise Refusal(
            f"pull request {number} now proposes {ENGINES[pr['engine']]['product']} {pr['candidate']}, "
            f"and what was tried for it is {product} {candidate}; run the trial again"
        )
    record, line = installed(engine, settings)
    if not record or not line or not names_release(engine, line, candidate):
        raise Refusal(
            f"what is installed now does not say it is {candidate}: {line or 'it did not answer --version'}. Run the trial again"
        )
    return trial, pr, record, line


def approve(number: int, print_only: bool, question: Ask = ask) -> int:
    program = gglib()
    settings = settings_now(program)
    trial, pr, record, line = tried(number, program, settings)
    state, engine = trial.state, trial.engine
    used = used_since(settings["database_path"], state["started"], state["finished"])
    if used[ENGINES[engine]["used"]] < 1:
        raise Refusal(f"gglib keeps no {ENGINES[engine]['used']} saved during the run; was its chat deleted? Run the trial again")

    # The recordings may have gained a flag or a route since the run: it is decided too.
    known = {addition["name"] for addition in state["additions"]}
    came = recorded(pr)
    late = additions.listed(engine, state["candidate"], came["flags"] - known, came["routes"] - known, {})
    found = state["additions"] + late

    if not print_only:
        for text in report.recommendation(state):
            print(text)
        changed = changed_since(pr, state["head"])
        if changed is None:
            print("\nWhat changed on the pull request since the run could not be read. Look at it before you approve.")
        elif changed:
            print(f"\nChanged on the pull request since the run: {', '.join(changed)}")
        if engine == "sd":
            pairs = trial.path("pairs")
            print(f"\nThe pairs, old on the left: {pairs}")
            if platform.system() == "Darwin" and shutil.which("open"):
                subprocess.run(["open", pairs], check=False, timeout=60)
            if question("Do the pairs look right? (y/n) ").lower() not in ("y", "yes"):
                raise Refusal("not approved: the pairs did not look right")
        else:
            print(f"\nThe report, with each engine's speed: {trial.path('report.md')}")
    decisions = decided(found, None if print_only else question)

    fields = json.loads(record)
    facts = {
        "engine": engine,
        "release": state["candidate"],
        "head": pr["head"],
        "binary": plain(line),
        "platform": plain(str(fields.get("platform") or fields.get("acceleration") or "unknown")),
        "installed_at": record_time(record).astimezone(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "machine": this_machine(),
        "backend": backend(program),
        "gglib": plain(state["gglib"]),
        "used": used,
        "ran": {
            "checks": sum(check["side"] == NEW for check in state["checks"]),
            "models": [plain(model["name"]) for model in state["models"]],
            "seconds": round(state["finished"] - state["started"]),
        },
        "decisions": decisions,
    }
    text = comment(facts)
    line_to_post = reading_line(found, decisions) if engine == "llama" else None
    if print_only:
        sys.stdout.write(text)
        if line_to_post:
            # Not part of the comment, so not on its stream.
            print(f"\n{FOR_THE_READING}\n{line_to_post}", file=sys.stderr)
        return 0

    print(f"\nThis says on pull request {number} that {state['product']} {state['candidate']} works on this machine:\n")
    print(text)
    typed = question(f"Type the release ({state['candidate']}) to approve it, or anything else to stop: ")
    if typed != state["candidate"]:
        raise Refusal("not approved: the release typed was not the one tried")
    with tempfile.NamedTemporaryFile("w", suffix=".md", encoding="utf-8", delete=False) as handle:
        handle.write(text)
    try:
        said(["gh", "pr", "comment", str(number), "--body-file", handle.name])
    finally:
        os.unlink(handle.name)
    print(f"\n✓ Said so on {pr['url']}. The Engine trial workflow records it on the branch.")
    if line_to_post:
        print(f"\n{FOR_THE_READING}\n{line_to_post}")
    return 0
