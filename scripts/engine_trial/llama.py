"""The checks a trial of llama.cpp makes, on one engine at a time."""

from __future__ import annotations

import json
import os
import secrets
import shlex
import time

from . import checks, models
from .checks import NEW, OLD
from .common import LIMITS, Ask, Refusal, plain, run
from .endpoint import Endpoint
from .state import Trial

QUESTION, ANSWER = "What is the capital of France? Answer with the city's name only.", "Paris"

# The question a tool answers: a word made for it, in a file only the tool reads.
NOTE = "note.txt"
READ_IT = f"Read the file {NOTE} and answer with the secret word in it, and nothing else."
SYLLABLES = ("bar", "del", "fen", "gor", "kip", "lum", "mor", "nov", "pel", "rud", "sab", "tov", "vex", "wim", "zan")

# The function the streamed request offers, and the request that calls for it.
FUNCTION = "get_weather"
TOOL = {
    "type": "function",
    "function": {
        "name": FUNCTION,
        "description": "The weather now in a city.",
        "parameters": {"type": "object", "properties": {"city": {"type": "string"}}, "required": ["city"]},
    },
}
ASK_FOR_IT = f"What is the weather in Paris now? Call {FUNCTION} to find out."

# How models write thinking, and calls of a tool, when it is left in the text.
# The calls' are KNOWN_RESIDUE_MARKERS of crates/gglib-core/src/normalize/residue.rs.
THINKING = ("<think>", "</think>", "[THINK]", "[/THINK]", "<|channel|>", "<|channel>")
CALLS = (
    "<tool_call>", "</tool_call>", "<function=", "[TOOL_CALLS]", "[TOOL_CALL]", "<｜tool▁calls▁begin｜>",
    "<｜tool▁call▁begin｜>", "<|python_tag|>", "functools[",
)

# A candidate that writes at less than this share of the old engine's speed is shown as slower.
SLOWER = 0.8


def look(program: str, settings: dict[str, str], asked: str, _question: Ask | None = None) -> dict:
    """What a run would use: the models to ask, and what to say of them. The endpoint must be on and serve each.

    Nothing is asked of a person: one chat model is taken, or the ones `asked` names.
    """
    chosen = models.chat_models(program, settings["database_path"], asked)
    served = Endpoint.found(program).names()
    for model in chosen:
        if model["id"] not in served:
            raise Refusal(f"gglib's endpoint does not list {model['name']} (id {model['id']}), so it cannot be asked through it")
    return {"models": chosen, "chat": None, "set_aside": [], "says": [f"Asks {model['name']}, because {model['why']}." for model in chosen]}


def marked(text: str, marks: tuple[str, ...]) -> str | None:
    """The first of `marks` that `text` holds."""
    return next((mark for mark in marks if mark in text), None)


def wrong_with(reply: dict) -> str | None:
    """Why a streamed reply is not the call it was asked for, or None."""
    if reply["error"]:
        return f"the stream failed: {plain(reply['error'])}"
    if mark := marked(reply["content"], THINKING + CALLS):
        return f"the reply's text holds {mark}"
    if not reply["calls"]:
        return "no tool call came"
    for call in reply["calls"]:
        if call["name"] != FUNCTION:
            return f"the call is of {plain(call['name']) or 'nothing'}, not {FUNCTION}"
        try:
            arguments = json.loads(call["arguments"])
        except json.JSONDecodeError:
            arguments = None
        if not isinstance(arguments, dict):
            return f"the call's arguments are not a JSON object: {plain(call['arguments'])}"
    return None


class Checks(checks.Checks):
    """The checks of a run of llama.cpp."""

    def __init__(self, trial: Trial, program: str):
        super().__init__(trial, program)
        self.endpoint: Endpoint | None = None

    def batch(self, side: str, model: dict) -> None:
        # Before anything is logged, so that the key is known to the trial from the first line.
        if self.endpoint is None:
            self.endpoint = Endpoint.found(self.program)
            if self.endpoint.key:
                self.trial.hidden.add(self.endpoint.key)
        # The first answer is timed from nothing loaded.
        self.unload()
        load = self.answer(side, model)
        if load is None and side == OLD:
            raise Refusal(f"the installed engine could not answer with {model['name']}, so there is nothing to compare with")
        self.use_a_tool(side, model)
        reply = self.stream(side, model)
        self.keep_a_chat(side, model)
        self.trial.state["speeds"].append(
            {"side": side, "model": model["id"], "load": load, **{part: reply.get(part) for part in ("first", "tokens", "rate")}}
        )
        self.trial.save()

    def ask(self, side: str, model: dict, name: str, options: list[str], question: str, folder: str) -> tuple[str, float] | None:
        """What `gglib q` answers, and the seconds it took; None, with the check failed, when it gave no answer."""
        argv = [self.program, "q", *options, "--quiet", "-m", str(model["id"]), question]
        began = time.monotonic()
        try:
            code, out = run(argv, LIMITS["chat"], cwd=folder)
        except Refusal as refusal:
            self.add(side, model, name, False, str(refusal))
            return None
        seconds = time.monotonic() - began
        # Before any of it is cut to a line: half a key is not found.
        out = self.trial.hide(out)
        self.trial.log(f"{shlex.join(argv)}\nexit {code} after {seconds:.0f} s\n{out}")
        if code != 0 or not out.strip():
            last = plain((out.strip().splitlines() or ["it said nothing"])[-1])
            self.add(side, model, name, False, f"exit {code}: {last}", seconds)
            return None
        self.engine_process()
        return out.strip(), seconds

    def answer(self, side: str, model: dict) -> float | None:
        """A plain question: the answer is there, with no thinking in it. The seconds it took when it is good."""
        asked = self.ask(side, model, "answer", ["--no-tools"], QUESTION, self.trial.folder)
        if not asked:
            return None
        text, seconds = asked
        mark = marked(text, THINKING)
        if mark:
            detail = f"the answer holds {mark}"
        elif ANSWER.lower() not in text.lower():
            detail = f"the answer is not {ANSWER}: {plain(text)}"
        else:
            detail = f"answered {ANSWER}"
        good = detail == f"answered {ANSWER}"
        self.add(side, model, "answer", good, detail, seconds)
        return seconds if good else None

    def use_a_tool(self, side: str, model: dict) -> bool:
        """A question whose answer is in a file, with the tool that reads files allowed."""
        word = "".join(secrets.choice(SYLLABLES) for _ in range(4))
        folder = self.trial.path("tool")
        os.makedirs(folder, exist_ok=True)
        with open(os.path.join(folder, NOTE), "w", encoding="utf-8") as handle:
            handle.write(f"The secret word is {word}.\n")
        asked = self.ask(side, model, "tool", ["--tools", "read_file"], READ_IT, folder)
        if not asked:
            return False
        text, seconds = asked
        good = word in text.lower()
        detail = "answered from a file it read" if good else f"the answer does not hold the word in the file, {word}: {plain(text)}"
        return self.add(side, model, "tool", good, detail, seconds)

    def stream(self, side: str, model: dict) -> dict:
        """A streamed request through gglib's endpoint: the call comes back as a call. The reply, empty when none came."""
        body = {
            "messages": [{"role": "user", "content": ASK_FOR_IT}],
            "tools": [TOOL],
            "temperature": 0,
        }
        began = time.monotonic()
        try:
            name = self.endpoint.names().get(model["id"])
            if name is None:
                raise Refusal(f"the endpoint does not list {model['name']}")
            reply = self.endpoint.stream({"model": name, **body}, LIMITS["chat"])
        except Refusal as refusal:
            self.add(side, model, "stream", False, str(refusal))
            return {}
        self.trial.log(f"a streamed request for {name}:\n{json.dumps(reply, ensure_ascii=False)}")
        self.engine_process()
        wrong = wrong_with(reply)
        self.add(side, model, "stream", wrong is None, wrong or f"called {FUNCTION}", time.monotonic() - began)
        return reply

    def keep_a_chat(self, side: str, model: dict) -> bool:
        """One turn of a chat, whose reply gglib saves whole."""
        # The last row of a reply that broke off is marked, and `gglib chat` exits 0 all the same.
        whole = "CASE WHEN json_extract(metadata, '$.incomplete') THEN '' ELSE trim(content) END"
        try:
            code, saved, seconds = self.in_a_chat(model["id"], f"{QUESTION}\n/quit\n", "role = 'assistant'", whole)
        except Refusal as refusal:
            return self.add(side, model, "chat", False, str(refusal))
        self.engine_process()
        wrong = f"gglib chat {model['id']} exited {code}" if code != 0 else None if saved and saved[-1] else "no whole reply was saved in the chat"
        return self.add(side, model, "chat", wrong is None, wrong or "the reply was saved", seconds)


# --- What is shown and does not block -----------------------------------------


def compare(trial: Trial, _program: str) -> None:
    trial.state["compared"] = [compared(trial.state, model) for model in trial.state["models"]]


def compared(state: dict, model: dict) -> dict:
    """Each engine's speeds with one model, and whether the candidate writes more slowly."""
    speeds = {found["side"]: found for found in state["speeds"] if found["model"] == model["id"]}
    old, new = speeds.get(OLD, {}), speeds.get(NEW, {})
    slow = bool(old.get("rate") and new.get("rate") and new["rate"] < SLOWER * old["rate"])
    return {"model": model["id"], "name": model["name"], OLD: old, NEW: new, "slow": slow}
