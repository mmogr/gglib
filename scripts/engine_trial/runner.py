"""The run: the same checks on the installed engine and on the candidate."""

from __future__ import annotations

import contextlib
import json
import os
import shutil
import signal
import time

from . import additions, llama, models, report, sd
from .checks import NEW, OLD
from .common import ENGINES, LIMITS, Ask, Refusal, gglib, installed, names_release, on_terminal, read_settings, run, said
from .pull import other_files, pull_request, recorded, red_checks
from .state import BLOCKED, DONE, PUT_BACK, RUNNING, Trial, is_live, refuse_unfinished

# What a run writes beside three copies of the engine: pictures, logs, a cut model file.
ROOM = 2 * 1024**3

# The checks of each engine.
PARTS = {"llama": llama, "sd": sd}


class Stopped(BaseException):
    """A signal asked the run to stop."""


def folder_size(path: str) -> int:
    return sum(os.lstat(os.path.join(at, name)).st_size for at, _, names in os.walk(path) for name in names)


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
    """Unload the engine's models, put the saved engine back, and say what is now installed."""
    with unstoppable():
        still = ""
        try:
            PARTS[trial.engine].Checks(trial, program).unload()
        except Refusal as refusal:
            # The files are put back all the same: a server still running
            # keeps the ones it opened.
            still = f" But {refusal}; unload its model before you use it again."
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


def start(number: int | None, engine: str | None, asked: str, question: Ask = on_terminal) -> int:
    """`run` for a pull request, or `rehearse` with an engine and no pull request.

    `question` is asked which models to use, where the engine's look finds a choice.
    """
    program = gglib()
    settings = settings_now(program)
    pr = pull_request(number) if number is not None else None
    engine = pr["engine"] if pr else engine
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
    used = PARTS[engine].look(program, settings, asked, question)
    loaded = models.loaded(program, settings["database_path"], PARTS[engine].Checks.images)
    came = recorded(pr) if pr else {}
    need = 3 * folder_size(os.path.join(settings["resource_root"], spec["folder"])) + ROOM
    free = shutil.disk_usage(settings["resource_root"]).free
    if free < need:
        raise Refusal(f"{free / 1024**3:.1f} GiB is free, and the trial needs {need / 1024**3:.1f} GiB")
    for line_of_it in used["says"]:
        print(f"  {line_of_it}")
    if loaded:
        print(f"  Unloads what is loaded now: {', '.join(model['name'] for model in loaded)}")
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
        "models": used["models"],
        "chat": used["chat"],
        "set_aside": used["set_aside"],
        "checks": [],
        "compared": [],
        "cut": [],
        "speeds": [],
        "additions": [],
        "gone": [],
    }
    with stopping():
        try:
            trial.save()
            carry_out(trial, program, came)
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
    why = f"stopped by {error}" if isinstance(error, Stopped) else trial.hide(str(error)) or type(error).__name__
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


def carry_out(trial: Trial, program: str, came: dict[str, set[str]]) -> None:
    state, spec = trial.state, ENGINES[trial.engine]
    trial.say("Saving a copy of the installed engine")
    trial.save_engine()

    checks = PARTS[trial.engine].Checks(trial, program)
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
    # The recordings are of the Linux engine, and the binaries here are this machine's.
    found = {kind: names | came.get(kind, set()) for kind, names in additions.between(trial.saved_server, trial.server).items()}
    process = checks.engine_process()
    port = process["port"] if process else None
    answers = {route: additions.ask_route(port, route) for route in sorted(found["routes"])} if port else {}
    state["additions"] = additions.listed(
        trial.engine, state["candidate"], found["flags"], found["routes"], answers
    )
    state["gone"] = sorted(found["flags_gone"]) + sorted(found["routes_gone"])

    PARTS[trial.engine].compare(trial, program)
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
        print(f"\n{state['product']} {state['candidate']} stays installed.")
        if trial.engine == "sd":
            print(f"The pictures are in {trial.path('pairs')}")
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
