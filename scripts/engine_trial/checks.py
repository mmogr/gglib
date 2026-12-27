"""What the checks of either engine share: their results, unloading, and the server that answered."""

from __future__ import annotations

import os
import re
import time

from . import models
from .common import LIMITS, Refusal, processes, query, run
from .state import Trial

OLD, NEW = "old", "new"


class Checks:
    """One run's checks: each batch adds its results to the trial's state."""

    # Whether the engine serves the image models, or the others.
    images = False

    def __init__(self, trial: Trial, program: str):
        self.trial, self.program = trial, program
        # A server started before this is not the engine under test.
        self.fresh_since = 0.0

    def batch(self, side: str, model: dict) -> None:
        """Every check of one model on the installed engine."""
        raise NotImplementedError

    def add(self, side: str, model: dict, name: str, ok: bool, detail: str, seconds: float | None = None) -> bool:
        detail = self.trial.hide(detail)
        self.trial.state["checks"].append(
            {"side": side, "model": model["id"], "name": name, "ok": ok, "detail": detail,
             "seconds": None if seconds is None else round(seconds, 1)}
        )
        self.trial.save()
        took = "" if seconds is None else f" ({seconds:.0f} s)"
        self.trial.say(f"{side} {model['name']}: {name} {'✓' if ok else '✗'} {detail}{took}")
        return ok

    # --- The engine's process ---

    def unload(self) -> None:
        """Unload every model gglib has loaded on this engine, and wait for its server to end."""
        for model in models.loaded(self.program, self.trial.settings["database_path"], self.images):
            code, out = run([self.program, "model", "unload", str(model["id"])], LIMITS["unload"])
            self.trial.log(f"gglib model unload {model['id']}: exit {code}\n{out}")
        deadline = time.monotonic() + LIMITS["unload"]
        while running := processes(self.trial.server):
            if time.monotonic() > deadline:
                name = os.path.basename(self.trial.server)
                raise Refusal(f"{name} still runs after its model was unloaded (process {running[0]['pid']})")
            time.sleep(1)
        self.fresh_since = time.time()

    def engine_process(self) -> dict | None:
        """The server that answered, held to have started since the engine under test was put in place."""
        running = processes(self.trial.server)
        for process in running:
            # `ps` tells a start to the second.
            if process["since"] < self.fresh_since - 2:
                name = os.path.basename(self.trial.server)
                raise Refusal(f"process {process['pid']} is {name} from before the engine under test was put in place")
        for process in running:
            self.seen(process)
        return running[0] if running else None

    def seen(self, process: dict) -> None:
        """Called on each server `engine_process` finds, for a check that needs more of it than that it ran."""

    # --- A chat ---

    def in_a_chat(self, chat: int, typed: str, saved: str, read: str = "content") -> tuple[int, list[str], float]:
        """Type `typed` at `gglib chat`: its exit code, what it saved, the seconds.

        What it saved is `read` of each row `saved` names, both in SQL, in the
        order they were made.
        """
        # The chat reads the folder it is started in, so it is given an empty one.
        folder = self.trial.path("chat")
        os.makedirs(folder, exist_ok=True)
        # The chat's own rows are told by their ids: `created_at` is to the
        # second, so a row of the use before can share the chat's.
        database = self.trial.settings["database_path"]
        ((last,),) = query(database, "SELECT COALESCE(MAX(id), 0) FROM chat_messages")
        began = time.monotonic()
        code, out = run([self.program, "chat", str(chat)], LIMITS["chat"], typed=typed, cwd=folder)
        seconds = time.monotonic() - began
        self.trial.log(f"gglib chat {chat}: exit {code} after {seconds:.0f} s\n{out}")
        sql = f"SELECT {read} FROM chat_messages WHERE {saved} AND id > ?"
        values: tuple = (last,)
        if session := re.search(r"Session #([0-9]+)", out):
            sql, values = sql + " AND conversation_id = ?", (*values, int(session.group(1)))
        return code, [text for (text,) in query(database, sql + " ORDER BY id", values)], seconds
