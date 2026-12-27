"""A trial's folder in gglib's data folder, and the saved copy of the engine in it."""

from __future__ import annotations

import json
import os
import shutil
import time

from .common import ENGINES, LIMITS, Refusal, installed, run, version_of, without

# What a state's `status` says. Only `running` leaves an engine in doubt.
RUNNING, DONE, BLOCKED, PUT_BACK = "running", "done", "blocked", "put back"


def trials_root(settings: dict[str, str]) -> str:
    return os.path.join(settings["resource_root"], "engine-trial")


class Trial:
    """One trial's folder: its state, its log and what it saved."""

    def __init__(self, settings: dict[str, str], name: str):
        self.settings = settings
        self.name = name
        self.folder = os.path.join(trials_root(settings), name)
        self.state: dict = {}
        self.began = time.monotonic()
        # What this process holds and no file or line may show, such as the endpoint's key.
        self.hidden: set[str] = set()

    def path(self, *parts: str) -> str:
        return os.path.join(self.folder, *parts)

    def load(self) -> bool:
        try:
            with open(self.path("state.json"), encoding="utf-8") as handle:
                self.state = json.load(handle)
        except FileNotFoundError:
            return False
        except json.JSONDecodeError as err:
            raise Refusal(f"{self.path('state.json')} is not JSON: {err}") from err
        return True

    def save(self) -> None:
        """Write the state whole: a reader sees the one before or this one."""
        with open(self.path("state.json.new"), "w", encoding="utf-8") as handle:
            json.dump(self.state, handle, indent=2)
        os.replace(self.path("state.json.new"), self.path("state.json"))

    def hide(self, text: str) -> str:
        """`text` without anything in `hidden`, in any shape text can hold it in."""
        return without(text, self.hidden)

    def log(self, text: str) -> None:
        with open(self.path("run.log"), "a", encoding="utf-8") as handle:
            handle.write(f"[{time.strftime('%Y-%m-%d %H:%M:%S')}] {self.hide(text).rstrip()}\n")

    def say(self, text: str) -> None:
        """One line on the terminal, with the time since the start, and in the log."""
        text = self.hide(text)
        passed = int(time.monotonic() - self.began)
        print(f"[{passed // 60:3d}:{passed % 60:02d}] {text}")
        self.log(text)

    # --- The engine ---

    @property
    def engine(self) -> str:
        return self.state["engine"]

    @property
    def server(self) -> str:
        """The installed server's path."""
        return self.settings[ENGINES[self.engine]["server_key"]]

    @property
    def install_folder(self) -> str:
        return os.path.join(self.settings["resource_root"], ENGINES[self.engine]["folder"])

    @property
    def saved_server(self) -> str:
        return self.path("saved", os.path.relpath(self.server, self.install_folder))

    def save_engine(self) -> None:
        """Copy the installed engine to `saved/`, and read the copy back."""
        shutil.copytree(self.install_folder, self.path("saved"), symlinks=True)
        copied = version_of(self.engine, self.saved_server)
        if copied != self.state["old_line"]:
            raise Refusal(f"the copy of the installed engine says {copied or 'nothing'}, not {self.state['old_line']}")
        self.state["saved"] = True
        self.save()

    def put_back(self) -> str:
        """Put the saved engine back in place of the installed one; what it then says it is.

        The copy is made beside the install and moved in, so an engine folder
        is never half of one release and half of another.
        """
        if version_of(self.engine, self.saved_server) != self.state["old_line"]:
            raise Refusal(f"the saved engine in {self.path('saved')} is not whole, so it was not put back")
        incoming, outgoing = self.path("incoming"), self.path("outgoing")
        for leftover in (incoming, outgoing):
            shutil.rmtree(leftover, ignore_errors=True)
        shutil.copytree(self.path("saved"), incoming, symlinks=True)
        if os.path.isdir(self.install_folder):
            os.rename(self.install_folder, outgoing)
        os.rename(incoming, self.install_folder)
        shutil.rmtree(outgoing, ignore_errors=True)
        line = installed(self.engine, self.settings)[1]
        if line != self.state["old_line"]:
            raise Refusal(f"the engine put back says {line or 'nothing'}, not {self.state['old_line']}")
        return line


def is_live(pid: int | None) -> bool:
    """Whether `pid` is a trial still running, and not another program with its number."""
    if not pid or pid == os.getpid():
        return False
    _, out = run(["ps", "-ww", "-o", "command=", "-p", str(pid)], LIMITS["short"])
    return "engine_trial.py" in out


def refuse_unfinished(settings: dict[str, str]) -> None:
    """Refuse while a trial runs, or when one stopped without putting its engine back."""
    root = trials_root(settings)
    for name in sorted(os.listdir(root)) if os.path.isdir(root) else []:
        other = Trial(settings, name)
        if not other.load() or other.state.get("status") != RUNNING:
            continue
        if is_live(other.state.get("pid")):
            raise Refusal(f"a trial is running already ({name}, process {other.state['pid']})")
        if other.state.get("installs") and other.state.get("saved"):
            raise Refusal(
                f"the trial of pull request {name} stopped before it finished, and the engine in use may be its candidate. "
                f"Put the old one back first: make engine-trial-revert PR={name}"
            )
