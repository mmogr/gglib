"""Which of the library's models a trial uses."""

from __future__ import annotations

import glob
import json
import os
import re

from .common import LIMITS, Refusal, query, run


def inspected(program: str, model: int) -> str:
    """What `gglib model inspect` says of a model; it loads nothing."""
    code, out = run([program, "model", "inspect", str(model)], LIMITS["short"])
    if code != 0:
        raise Refusal(f"gglib model inspect {model} failed:\n{out.strip()}")
    return out


def is_loaded(text: str) -> bool:
    return re.search(r"^\s*Serving\s*: yes\b", text, re.MULTILINE) is not None


def lacking(text: str) -> list[str]:
    """The files an image model needs and does not have, by `inspect`'s names for them."""
    return re.findall(r"^\s*(.+?)\s*: (?:missing|.* \(no file there\))\s*$", text, re.MULTILINE)


def disk_size(path: str) -> int:
    """A model's size on disk, every shard of it; 0 when it is not there."""
    pattern = re.sub(r"-[0-9]{5}-of-([0-9]{5}\.gguf)$", r"-*-of-\1", glob.escape(path))
    return sum(os.path.getsize(part) for part in glob.glob(pattern))


def image_models(program: str, database: str, asked: str) -> tuple[list[dict], list[str]]:
    """The image models to draw with, and a line for each one left out.

    Every image model in the library with all its files, or the ones whose
    ids `asked` names, each of which must have them.
    """
    rows = query(database, "SELECT id, name, file_path FROM models WHERE image_family IS NOT NULL ORDER BY id")
    known = {row[0]: {"id": row[0], "name": row[1], "path": row[2]} for row in rows}
    wanted = asked.replace(",", " ").split()
    for word in wanted:
        if not word.isdigit() or int(word) not in known:
            raise Refusal(f"{word} is not the id of an image model in the library ({', '.join(map(str, known)) or 'it has none'})")
    chosen, left_out = [], []
    for model in known.values():
        if wanted and str(model["id"]) not in wanted:
            continue
        lacks = lacking(inspected(program, model["id"]))
        if not os.path.isfile(model["path"]):
            lacks.insert(0, "its own file")
        if not lacks:
            chosen.append(model)
        elif wanted:
            raise Refusal(f"{model['name']} (id {model['id']}) cannot draw: it lacks {', '.join(lacks)}")
        else:
            left_out.append(f"{model['name']} (id {model['id']}) is left out: it lacks {', '.join(lacks)}")
    if not chosen:
        raise Refusal("no image model in the library has every file it needs, so there is nothing to draw with")
    return chosen, left_out


def chat_model(program: str, database: str) -> dict:
    """The model the chat draw is asked of, with why: one loaded now, else the default, else the smallest."""
    rows = query(database, "SELECT id, name, file_path FROM models WHERE image_family IS NULL ORDER BY id")
    models = [{"id": row[0], "name": row[1], "size": disk_size(row[2])} for row in rows]
    models = [model for model in models if model["size"]]
    if not models:
        raise Refusal("no chat model in the library has its file, and one draw is asked for in a chat")
    for model in models:
        if is_loaded(inspected(program, model["id"])):
            return dict(model, why="it is loaded")
    stored = query(database, "SELECT value FROM settings_kv WHERE key = 'default_model_id'")
    try:
        default = int(json.loads(stored[0][0])) if stored else None
    except (TypeError, ValueError):
        default = None
    for model in models:
        if model["id"] == default:
            return dict(model, why="it is the default")
    return dict(min(models, key=lambda model: model["size"]), why="it is the smallest")
