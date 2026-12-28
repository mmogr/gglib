"""The checks a trial of stable-diffusion.cpp makes, on one engine at a time."""

from __future__ import annotations

import os
import re
import shlex
import signal
import socket
import subprocess
import time

from . import checks, models, pictures
from .checks import NEW, OLD
from .common import LIMITS, Ask, Refusal, run, working_folder
from .state import Trial

# The four fixed-seed draws, in the order they are made. `size` is what the
# picture must come out as; a redraw takes its source's.
DRAWS = {
    "plain": {
        "seed": 42, "size": "1024x1024",
        "prompt": "A ginger cat asleep on a stack of old books by a rainy window, soft morning light",
    },
    "words": {"seed": 7, "size": "1280x768", "prompt": 'A wooden shop sign that reads "OPEN LATE" above a bakery door at dusk'},
    "redraw": {
        "seed": 11, "size": "1024x1024", "strength": "0.6",
        "prompt": "A black cat asleep on a stack of old books by a rainy window",
    },
    "masked": {
        "seed": 12, "size": "1024x1024", "strength": "0.9", "mask": True,
        "prompt": "A white rabbit asleep on a stack of old books",
    },
}
# The plain draw again, after a draw that was stopped.
AGAIN = "again"
STOPPED_AFTER = re.compile(r"sampling 3/")
STOP_EXIT = 130

# Folders sd-server has made for itself in its working directory.
STRAYS = ("output", "input", "dgl", "models")


class Strays:
    """Watches folders for the ones an engine should not make."""

    def __init__(self, since: float):
        self.since = since
        self.known: dict[str, set[str]] = {}

    def look(self, folder: str) -> list[str]:
        """The stray folders that came to `folder` since the last look, or since the run began."""
        there = {name for name in STRAYS if os.path.isdir(os.path.join(folder, name))}
        if folder not in self.known:
            self.known[folder] = {name for name in there if self.born(os.path.join(folder, name)) < self.since}
        came = there - self.known[folder]
        self.known[folder] |= came
        return [os.path.join(folder, name) for name in sorted(came)]

    @staticmethod
    def born(path: str) -> float:
        found = os.stat(path)
        return getattr(found, "st_birthtime", found.st_ctime)


def look(program: str, settings: dict[str, str], asked: str, question: Ask | None = None) -> dict:
    """What a run would use: the models to draw with, the chat's, and what to say of them.

    Where a family has more than one image model, `question` is asked which.
    """
    chosen, set_aside = models.image_models(program, settings["database_path"], asked, question)
    chat = models.chat_model(program, settings["database_path"])
    says = f"Draws with {', '.join(model['name'] for model in chosen)}; the chat is with {chat['name']}, because {chat['why']}."
    return {"models": chosen, "chat": chat, "set_aside": set_aside, "says": [*set_aside, says]}


class Checks(checks.Checks):
    """The checks of a run of stable-diffusion.cpp."""

    images = True

    def __init__(self, trial: Trial, program: str):
        super().__init__(trial, program)
        self.strays = Strays(time.time())
        self.strays.look(os.path.expanduser("~"))
        # The working directories of the servers seen since the batch began.
        self.worked_in: set[str] = set()

    def picture(self, side: str, model: dict, name: str) -> str:
        return self.trial.path(side, f"{model['id']}-{name}.png")

    def seen(self, process: dict) -> None:
        """A server's working directory is kept for the batch's last check, since the server may have ended by then."""
        if folder := working_folder(process["pid"]):
            self.worked_in.add(folder)

    # --- One batch ---

    def batch(self, side: str, model: dict) -> None:
        """Every check of one image model on the installed engine."""
        self.worked_in.clear()
        for name in DRAWS:
            if not self.draw(side, model, name) and side == OLD and name == "plain":
                raise Refusal(f"the installed engine could not draw with {model['name']}, so there is nothing to compare with")
        self.stop_a_draw(side, model)
        self.draw(side, model, AGAIN)
        self.draw_in_a_chat(side, model)
        self.engine_process()
        came = [path for folder in sorted({os.path.expanduser("~"), *self.worked_in}) for path in self.strays.look(folder)]
        found = [f"made {', '.join(came)}"] if came else []
        if not self.worked_in:
            found.append("no sd-server's working directory could be read, so none was looked in")
        self.add(side, model, "folders", not found, "; ".join(found) or "none left behind")

    def arguments(self, side: str, model: dict, name: str) -> list[str]:
        """The `gglib draw` that makes a picture. A redraw starts from the old engine's plain one on both sides."""
        draw = DRAWS["plain" if name == AGAIN else name]
        argv = [self.program, "draw", "-m", str(model["id"]), "--seed", str(draw["seed"]), "-o", self.picture(side, model, name)]
        if "strength" not in draw:
            return [*argv, "--size", draw["size"], draw["prompt"]]
        argv += ["--from", self.picture(OLD, model, "plain"), "--strength", draw["strength"]]
        if draw.get("mask"):
            mask = self.trial.path("mask.png")
            width, height = map(int, draw["size"].split("x"))
            pictures.mask(mask, width, height)
            argv += ["--mask", mask]
        return [*argv, draw["prompt"]]

    def draw(self, side: str, model: dict, name: str) -> bool:
        """One picture: it is drawn, it decodes, it has the size asked for, and it holds the picture only."""
        argv = self.arguments(side, model, name)
        began = time.monotonic()
        try:
            code, out = run(argv, LIMITS["draw"])
        except Refusal as refusal:
            return self.add(side, model, name, False, str(refusal))
        seconds = time.monotonic() - began
        self.trial.log(f"{shlex.join(argv)}\nexit {code} after {seconds:.0f} s\n{out}")
        if code != 0:
            last = out.strip().splitlines()[-1:] or ["it said nothing"]
            return self.add(side, model, name, False, f"exit {code}: {last[0]}", seconds)
        self.engine_process()
        wrong = self.wrong_with(self.picture(side, model, name), DRAWS["plain" if name == AGAIN else name]["size"])
        return self.add(side, model, name, wrong is None, wrong or "drawn", seconds)

    @staticmethod
    def wrong_with(path: str, size: str) -> str | None:
        try:
            picture = pictures.read(path)
        except pictures.BadPicture as bad:
            return f"the picture is not good: {bad}"
        if picture.size != size:
            return f"the picture is {picture.size}, and {size} was asked for"
        extra = sorted(set(picture.chunks) - {"IHDR", "IDAT", "IEND"})
        return f"the picture holds more than the picture: {', '.join(extra)}" if extra else None

    def stop_a_draw(self, side: str, model: dict) -> bool:
        """A draw stopped after its third step, with Ctrl-C's signal."""
        argv = [self.program, "draw", "-m", str(model["id"]), "--seed", "99", "-o", self.picture(side, model, "stopped"),
                "A lighthouse in a storm"]
        log = self.trial.path(side, f"{model['id']}-stopped.log")
        began = time.monotonic()
        with open(log, "w", encoding="utf-8") as out:
            drawing = subprocess.Popen(argv, stdin=subprocess.DEVNULL, stdout=out, stderr=subprocess.STDOUT)
        stepped = False
        try:
            while drawing.poll() is None and time.monotonic() - began < LIMITS["draw"]:
                with open(log, encoding="utf-8", errors="replace") as text:
                    stepped = STOPPED_AFTER.search(text.read()) is not None
                if stepped:
                    drawing.send_signal(signal.SIGINT)
                    break
                time.sleep(0.2)
            code = drawing.wait(timeout=LIMITS["short"]) if stepped or drawing.poll() is not None else None
        except subprocess.TimeoutExpired:
            code = None
        finally:
            if drawing.poll() is None:
                drawing.kill()
                drawing.wait()
        seconds = time.monotonic() - began
        if not stepped:
            detail = "it never came to a third step to be stopped at"
        elif code is None:
            detail = f"it did not end within {LIMITS['short']} s of being stopped"
        else:
            detail = f"exit {code} when stopped" + ("" if code == STOP_EXIT else f", not {STOP_EXIT}")
        return self.add(side, model, "stopped", stepped and code == STOP_EXIT, detail, seconds)

    def draw_in_a_chat(self, side: str, model: dict) -> bool:
        """One picture drawn in a chat, which gglib saves as a tool's row that starts `Drew`."""
        typed = f"/draw with {model['id']}\n/draw a small red lighthouse on a rocky shore at sunset\n/quit\n"
        chat = self.trial.state["chat"]
        try:
            code, drawn, seconds = self.in_a_chat(chat["id"], typed, "role = 'tool' AND content LIKE 'Drew %'")
        except Refusal as refusal:
            return self.add(side, model, "chat", False, str(refusal))
        if code != 0:
            return self.add(side, model, "chat", False, f"gglib chat {chat['id']} exited {code}", seconds)
        if not drawn:
            return self.add(side, model, "chat", False, f"{chat['name']} saved no picture in the chat", seconds)
        self.engine_process()
        return self.add(side, model, "chat", True, drawn[0].split(";")[0], seconds)


# --- What is shown and does not block -----------------------------------------


def compare(trial: Trial, program: str) -> None:
    trial.say("Comparing the pictures")
    trial.state["compared"] = [compared(trial, model) for model in trial.state["models"]]
    trial.say("Starting each engine on a cut model file")
    trial.state["cut"] = [cut_file(trial, program, model) for model in trial.state["models"]]


def compared(trial: Trial, model: dict) -> dict:
    """The old engine's pictures against the new one's, and the new one's plain picture against itself."""

    def read(side: str, name: str) -> pictures.Picture | None:
        try:
            return pictures.read(trial.path(side, f"{model['id']}-{name}.png"))
        except pictures.BadPicture:
            return None

    seconds = {(c["side"], c["name"]): c["seconds"] for c in trial.state["checks"] if c["model"] == model["id"]}
    found: dict = {"model": model["id"], "name": model["name"], "pairs": {}}
    for name in DRAWS:
        old, new = read(OLD, name), read(NEW, name)
        pair: dict = {"old_seconds": seconds.get((OLD, name)), "new_seconds": seconds.get((NEW, name))}
        differ = pictures.difference(old, new) if old and new else None
        if differ:
            pair["share"], pair["largest"] = differ
            pictures.side_by_side(old, new, trial.path("pairs", f"{model['id']}-{name}.png"))
        pair["slow"] = bool(pair["old_seconds"] and pair["new_seconds"] and pair["new_seconds"] > 1.5 * pair["old_seconds"])
        found["pairs"][name] = pair
    plain, again = read(NEW, "plain"), read(NEW, AGAIN)
    found["same_twice"] = pictures.difference(plain, again) == (0.0, 0) if plain and again else None
    return found


def launch(program: str, model: dict) -> list[str]:
    """The command gglib starts an image model's server with, from `gglib model explain`."""
    code, out = run([program, "model", "explain", str(model["id"])], LIMITS["short"])
    lines = [line.strip() for line in out.splitlines()]
    at = next((i for i, line in enumerate(lines) if line.startswith("Launch for ")), None)
    if code != 0 or at is None or at + 1 >= len(lines):
        raise Refusal(f"gglib model explain {model['id']} showed no launch command")
    argv = shlex.split(lines[at + 1])
    if model["path"] not in argv or "--listen-port" not in argv[:-1]:
        raise Refusal(f"gglib model explain {model['id']} showed a launch command without its model or its port")
    return argv


def cut_file(trial: Trial, program: str, model: dict) -> dict:
    """What each engine does at startup with a copy of the model's file cut short."""
    folder = trial.path("cut")
    os.makedirs(folder, exist_ok=True)
    cut = os.path.join(folder, os.path.basename(model["path"]))
    found: dict = {"model": model["id"], "name": model["name"]}
    try:
        argv = launch(program, model)
        left = min(os.path.getsize(model["path"]) // 2, 256 * 1024 * 1024)
        with open(model["path"], "rb") as whole, open(cut, "wb") as part:
            while left > 0 and (block := whole.read(min(left, 1024 * 1024))):
                part.write(block)
                left -= len(block)
        for side, server in ((OLD, trial.saved_server), (NEW, trial.server)):
            found[side] = started_with(trial, server, [cut if word == model["path"] else word for word in argv[1:]], folder)
    except (Refusal, OSError, ValueError) as err:
        found["unread"] = str(err)
    finally:
        if os.path.exists(cut):
            os.unlink(cut)
    return found


def started_with(trial: Trial, server: str, argv: list[str], folder: str) -> str:
    """Start `server` on a free port, and say whether it refused or came to listen. It is ended here."""
    with socket.socket() as held:
        held.bind(("127.0.0.1", 0))
        port = held.getsockname()[1]
    argv[argv.index("--listen-port") + 1] = str(port)
    with open(trial.path("cut.log"), "a", encoding="utf-8") as log:
        started = subprocess.Popen([server, *argv], cwd=folder, stdin=subprocess.DEVNULL, stdout=log, stderr=subprocess.STDOUT)
    try:
        deadline = time.monotonic() + LIMITS["short"]
        while time.monotonic() < deadline:
            if started.poll() is not None:
                return "refuses it at startup"
            with socket.socket() as knock:
                knock.settimeout(1)
                if knock.connect_ex(("127.0.0.1", port)) == 0:
                    return "starts and listens"
            time.sleep(0.2)
        return f"neither listened nor ended in {LIMITS['short']} s"
    finally:
        if started.poll() is None:
            started.terminate()
            try:
                started.wait(timeout=10)
            except subprocess.TimeoutExpired:
                started.kill()
                started.wait()
