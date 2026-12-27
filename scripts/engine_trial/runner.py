"""The run: the same checks on the installed engine and on the candidate."""

from __future__ import annotations

import contextlib
import json
import os
import shutil
import signal
import time

from . import additions, models, report
from .common import ENGINES, LIMITS, Refusal, gglib, installed, names_release, read_settings, run, said
from .pull import other_files, pull_request, recorded_flags, red_checks
from .sd import NEW, OLD, Checks, compared, cut_file
from .state import BLOCKED, DONE, PUT_BACK, RUNNING, Trial, is_live, refuse_unfinished

# What a run writes beside three copies of the engine: pictures, logs, a cut model file.
ROOM = 2 * 1024**3


class Stopped(BaseException):
    """A signal asked the run to stop."""


def folder_size(path: str) -> int:
    return sum(os.lstat(os.path.join(at, name)).st_size for at, _, names in os.walk(path) for name in names)


def refuse_no_checks(engine: str) -> None:
    if engine != "sd":
        raise Refusal(f"there are no checks for {ENGINES[engine]['product']} here, so a run would show nothing about it")


def settings_now(program: str) -> dict[str, str]:
    settings = read_settings(said([program, "config", "paths"]))
    for key in ("resource_root", "database_path"):
        if not settings.get(key):
            raise Refusal(f"`gglib config paths` names no {key}")
    return settings


def look_at(pr: dict) -> None:
    """Say what the pull request's own state means for the trial."""
    for name, expected, why in red_checks(pr):
        print(f"  {'expected' if expected else 'NOT EXPECTED'}: {name} is red{f' ({why})' if why else ''}")
    others = other_files(pr)
    if others:
        print(f"  It also changes {', '.join(others)}.")
        print("  The trial uses the gglib on your PATH, and not those changes.")


@contextlib.contextmanager
def stopping():
    """The first SIGINT, SIGTERM or SIGHUP raises `Stopped` inside, and those after it do nothing."""
    numbers = (signal.SIGINT, signal.SIGTERM, signal.SIGHUP)

    def stop(number: int, _frame: object) -> None:
        # Ignored from here, not from the `except` this reaches: a second one
        # in between would get out with the candidate installed.
        for each in numbers:
            signal.signal(each, signal.SIG_IGN)
        raise Stopped(signal.Signals(number).name)

    before = {number: signal.signal(number, stop) for number in numbers}
    try:
        yield
    finally:
        for number, handler in before.items():
            signal.signal(number, handler)


@contextlib.contextmanager
def unstoppable():
    """Putting an engine back is not left half done by a second Ctrl-C."""
    numbers = (signal.SIGINT, signal.SIGTERM, signal.SIGHUP)
    before = {number: signal.signal(number, signal.SIG_IGN) for number in numbers}
    try:
        yield
    finally:
        for number, handler in before.items():
            signal.signal(number, handler)


def restore(trial: Trial, program: str) -> str:
    """Unload what draws, put the saved engine back, and say what is now installed."""
    with unstoppable():
        still = ""
        try:
            Checks(trial, program, [], {}).unload()
        except Refusal as refusal:
            # The files are put back all the same: a server still running
            # keeps the ones it opened.
            still = f" But {refusal}; unload the image model before you draw again."
        line = trial.put_back()
        return f"The old engine is back: {line}.{still}"


def refuse_candidate_in_use(trial: Trial, pr: dict, line: str) -> None:
    """Refuse a run with no old engine to compare with: the candidate, of this pull request now or before, is in use."""
    engine = pr["engine"]
    if trial.load() and trial.state.get("status") == DONE and names_release(engine, line, trial.state["candidate"]):
        raise Refusal(
            f"pull request {trial.name} was tried already, and its candidate is the engine in use. "
            f"To try it again, put the old engine back first: make engine-trial-revert PR={trial.name}"
        )
    if names_release(engine, line, pr["candidate"]):
        raise Refusal(
            f"the engine in use is {pr['candidate']} already, so there is no old one to compare it with. "
            f"Install the pinned release first: gglib config {ENGINES[engine]['cli']} install --force"
        )


def emptied(trial: Trial) -> None:
    """Give a trial an empty folder, dropping what an earlier run of it left."""
    shutil.rmtree(trial.folder, ignore_errors=True)
    for part in (OLD, NEW, "pairs"):
        os.makedirs(trial.path(part))


def start(number: int | None, engine: str | None, asked: str) -> int:
    """`run` for a pull request, or `rehearse` with an engine and no pull request."""
    program = gglib()
    settings = settings_now(program)
    pr = pull_request(number) if number is not None else None
    engine = pr["engine"] if pr else engine
    refuse_no_checks(engine)
    spec = ENGINES[engine]
    if pr:
        print(f"Pull request {number} moves {spec['product']} from {pr['before']} to {pr['candidate']}.")
        look_at(pr)

    refuse_unfinished(settings)
    record, line = installed(engine, settings)
    if not record or not line:
        raise Refusal(f"{spec['product']} is not installed here, so there is no engine to compare a candidate with")
    trial = Trial(settings, str(number) if pr else f"rehearsal-{engine}")
    if pr:
        refuse_candidate_in_use(trial, pr, line)
    candidate = pr["candidate"] if pr else str(json.loads(record).get("version", "unknown"))
    chosen, left_out = models.image_models(program, settings["database_path"], asked)
    chat = models.chat_model(program, settings["database_path"])
    recorded = recorded_flags(pr) if pr else (set(), set())
    need = 3 * folder_size(os.path.join(settings["resource_root"], spec["folder"])) + ROOM
    free = shutil.disk_usage(settings["resource_root"]).free
    if free < need:
        raise Refusal(f"{free / 1024**3:.1f} GiB is free, and the trial needs {need / 1024**3:.1f} GiB")
    for left in left_out:
        print(f"  {left}")
    print(f"  Draws with {', '.join(model['name'] for model in chosen)}; the chat is with {chat['name']}, because {chat['why']}.")
    print(f"  {free / 1024**3:.0f} GiB free. Everything is kept in {trial.folder}")

    emptied(trial)
    trial.state = {
        "status": RUNNING,
        "pid": os.getpid(),
        "pr": number,
        "installs": pr is not None,
        "saved": False,
        "engine": engine,
        "product": spec["product"],
        "candidate": candidate,
        "head": pr["head"] if pr else None,
        "old_line": line,
        "new_line": None,
        "gglib": settings.get("version", "unknown"),
        "started": time.time(),
        "finished": None,
        "models": chosen,
        "chat": chat,
        "checks": [],
        "compared": [],
        "cut": [],
        "additions": [],
        "gone": [],
    }
    with stopping():
        try:
            trial.save()
            carry_out(trial, program, recorded)
            return finish(trial, program)
        except BaseException as error:
            try:
                with unstoppable():
                    stopped_short(trial, program, error)
            except Stopped as late:
                # The first signal, after another failure and before
                # `unstoppable` held. None can follow it.
                stopped_short(trial, program, late)
            raise


def stopped_short(trial: Trial, program: str, error: BaseException) -> None:
    """A run that did not finish leaves the old engine in place, and says why it stopped."""
    why = f"stopped by {error}" if isinstance(error, Stopped) else str(error) or type(error).__name__
    trial.log(f"stopped: {type(error).__name__}: {error}")
    if not trial.state["installs"]:
        back = "Nothing was installed."
    elif not trial.state["saved"]:
        back = "Nothing was installed yet, so the engine is as it was."
    else:
        try:
            back = restore(trial, program)
        except (Refusal, OSError) as failed:
            raise Refusal(
                f"the trial did not finish: {why}\nThe old engine could not be put back: {failed}\n"
                f"Its copy is in {trial.path('saved')}, and make engine-trial-revert PR={trial.state['pr']} tries again"
            ) from error
    trial.state["status"] = PUT_BACK
    trial.save()
    trial.log(back)
    raise Refusal(f"the trial did not finish: {why}\n{back}") from error


def confirm(trial: Trial, side: str) -> str:
    """The installed server's version line, held to be the engine this side is of."""
    line = installed(trial.engine, trial.settings)[1]
    if side == OLD or not trial.state["installs"]:
        right = line == trial.state["old_line"]
    else:
        right = bool(line) and names_release(trial.engine, line, trial.state["candidate"])
    if not right:
        wanted = trial.state["old_line"] if side == OLD else trial.state["candidate"]
        raise Refusal(f"the installed engine says {line or 'nothing'}, and this step is of {wanted}")
    return line


def carry_out(trial: Trial, program: str, recorded: tuple[set[str], set[str]]) -> None:
    state, spec = trial.state, ENGINES[trial.engine]
    trial.say("Saving a copy of the installed engine")
    trial.save_engine()

    checks = Checks(trial, program, state["models"], state["chat"])
    trial.say(f"Checking the installed engine: {state['old_line']}")
    checks.unload()
    for model in state["models"]:
        confirm(trial, OLD)
        checks.batch(OLD, model)

    checks.unload()
    if state["installs"]:
        trial.say(f"Installing {state['candidate']}")
        env = dict(os.environ, **{spec["env"]: state["candidate"]})
        code, out = run([program, "config", spec["cli"], "install", "--force"], LIMITS["install"], env=env)
        trial.log(f"gglib config {spec['cli']} install --force: exit {code}\n{out}")
        if code != 0:
            last = "\n".join(out.strip().splitlines()[-5:])
            raise Refusal(f"the install of {state['candidate']} failed (exit {code}):\n{last}")
        checks.unload()
    state["new_line"] = confirm(trial, NEW)
    trial.say(f"Checking the {'candidate' if state['installs'] else 'installed engine again'}: {state['new_line']}")
    for model in state["models"]:
        confirm(trial, NEW)
        checks.batch(NEW, model)
    # What the run saved is counted up to here: the rest reads.
    state["finished"] = time.time()

    trial.say("Reading what the candidate added")
    found = additions.between(trial.saved_server, trial.server)
    process = checks.drawing_process()
    port = process["port"] if process else None
    answers = {route: additions.ask_route(port, route) for route in sorted(found["routes"])} if port else {}
    state["additions"] = additions.listed(
        trial.engine, state["candidate"], found["flags"] | recorded[0], found["routes"], answers
    )
    state["gone"] = sorted(found["flags_gone"] | recorded[1]) + sorted(found["routes_gone"])

    trial.say("Comparing the pictures")
    state["compared"] = [compared(trial, model) for model in state["models"]]
    trial.say("Starting each engine on a cut model file")
    state["cut"] = [cut_file(trial, program, model) for model in state["models"]]
    report.write(trial)
    # A blocked candidate is still installed: `finish` changes this once the
    # old engine is back.
    if not (state["installs"] and report.failures(state, NEW)):
        state["status"] = BLOCKED if report.failures(state, NEW) else DONE
    trial.save()


def finish(trial: Trial, program: str) -> int:
    """Say what the run found; after a blocking failure, put the old engine back first."""
    state = trial.state
    failed = report.failures(state, NEW)
    trial.say(f"The report: {trial.path('report.md')}")
    print()
    for line in report.recommendation(state):
        print(line)
    if failed:
        if state["installs"]:
            back = restore(trial, program)
            state["status"] = BLOCKED
            trial.save()
            trial.log(back)
            with open(trial.path("report.md"), "a", encoding="utf-8") as handle:
                handle.write(f"\n{back}\n")
            print(f"\n{back}")
        return 1
    if state["installs"]:
        print(f"\n{state['product']} {state['candidate']} stays installed. The pictures are in {trial.path('pairs')}")
        print(f"  make engine-trial-approve PR={state['pr']}   # it works: let the bump merge")
        print(f"  make engine-trial-revert PR={state['pr']}    # put back what you had")
    return 0


def revert(number: int) -> int:
    """Put back the engine a trial saved."""
    program = gglib()
    trial = Trial(settings_now(program), str(number))
    if not trial.load():
        raise Refusal(f"no trial of pull request {number} was run here, so there is nothing to put back")
    if trial.state["status"] == RUNNING and is_live(trial.state.get("pid")):
        raise Refusal(f"that trial is running now (process {trial.state['pid']}); stop it with Ctrl-C and it puts the engine back")
    if trial.state["status"] in (PUT_BACK, BLOCKED):
        raise Refusal(f"the engine from before the trial of pull request {number} is back already")
    if not trial.state["saved"]:
        raise Refusal(f"the trial of pull request {number} stopped before it installed anything, so there is nothing to put back")
    print(restore(trial, program))
    trial.state["status"] = PUT_BACK
    trial.save()
    return 0
