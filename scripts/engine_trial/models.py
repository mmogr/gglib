"""Which of the library's models a trial uses."""

from __future__ import annotations

import glob
import json
import os
import re

from .common import LIMITS, Ask, NoTerminal, Refusal, query, run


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


def loaded(program: str, database: str, images: bool) -> list[dict]:
    """The models gglib has loaded now: the image models, or the others."""
    rows = query(database, f"SELECT id, name FROM models WHERE image_family IS {'NOT ' if images else ''}NULL ORDER BY id")
    return [{"id": row[0], "name": row[1]} for row in rows if is_loaded(inspected(program, row[0]))]


def family_of(text: str, known: str) -> str:
    """An image model's family as `inspect` names it, else as the library does."""
    found = re.search(r"^\s*Family\s*: (.+?)\s*$", text, re.MULTILINE)
    return found.group(1) if found else known


def picked(family: list[dict]) -> dict:
    """The one of a family's models a trial draws with: one loaded now, else the smallest on disk."""
    return min(family, key=lambda model: (not model["loaded"], model["size"], model["id"]))


def choice(families: dict[str, list[dict]], marked: list[dict]) -> str:
    """The question that lists each family's models, with `marked` starred."""
    every = [model for family in families.values() for model in family]
    wide = {key: max(len(str(model[key])) for model in every) for key in ("family", "id", "name")}
    lines = ["  More than one image model of a family; one of each is enough."]
    for name, family in families.items():
        for place, model in enumerate(family):
            lines.append(
                f"    {'' if place else name:<{wide['family']}}  {'*' if model in marked else ' '} {model['id']:<{wide['id']}}  "
                f"{model['name']:<{wide['name']}}  {model['size'] / 1024**3:5.1f} GiB{'  loaded' if model['loaded'] else ''}"
            )
    ids = " ".join(str(model["id"]) for model in marked)
    return "\n".join([*lines, f"  Enter draws with the marked ones ({ids}), or type the ids to draw with: "])


def one_of_each(usable: list[dict], question: Ask | None) -> tuple[list[dict], list[str]]:
    """One of each family's models, and a line for each model passed over.

    `picked`'s. Where a family has more than one and there is a `question` to
    ask at, a person may name others there, of any family and any number;
    with no terminal to ask on, a line says nobody was asked.
    """
    families: dict[str, list[dict]] = {}
    for model in usable:
        families.setdefault(model["family"], []).append(model)
    chosen, said = [picked(family) for family in families.values()], []
    if question and len(chosen) < len(usable):
        try:
            typed = question(choice(families, chosen))
        except NoTerminal:
            typed = ""
            said.append("With no terminal to ask on, one image model of each family is taken; `MODELS=` names others.")
        words = typed.replace(",", " ").split()
        ids = {str(model["id"]) for model in usable}
        for word in words:
            if word not in ids:
                raise Refusal(f"{word} is not the id of an image model that has its files ({', '.join(sorted(ids, key=int))})")
        if words:
            chosen = [model for model in usable if str(model["id"]) in words]
    drawn = {model["family"] for model in chosen}
    for model in usable:
        if model not in chosen:
            why = f": another {model['family']} model is drawn with" if model["family"] in drawn else f", and no {model['family']} model is drawn with"
            said.append(f"{model['name']} (id {model['id']}) is passed over{why}")
    return chosen, said


def image_models(program: str, database: str, asked: str, question: Ask | None = None) -> tuple[list[dict], list[str]]:
    """The image models to draw with, and a line for each one that is not.

    The ones whose ids `asked` names, each of which must have all its files.
    Else, of those in the library that have theirs, `one_of_each` family.
    """
    rows = query(database, "SELECT id, name, file_path, image_family FROM models WHERE image_family IS NOT NULL ORDER BY id")
    known = {row[0]: {"id": row[0], "name": row[1], "path": row[2], "family": row[3]} for row in rows}
    wanted = asked.replace(",", " ").split()
    for word in wanted:
        if not word.isdigit() or int(word) not in known:
            raise Refusal(f"{word} is not the id of an image model in the library ({', '.join(map(str, known)) or 'it has none'})")
    usable, said = [], []
    for model in known.values():
        if wanted and str(model["id"]) not in wanted:
            continue
        text = inspected(program, model["id"])
        lacks = lacking(text)
        if not os.path.isfile(model["path"]):
            lacks.insert(0, "its own file")
        if not lacks:
            usable.append({**model, "family": family_of(text, model["family"]), "size": disk_size(model["path"]), "loaded": is_loaded(text)})
        elif wanted:
            raise Refusal(f"{model['name']} (id {model['id']}) cannot draw: it lacks {', '.join(lacks)}")
        else:
            said.append(f"{model['name']} (id {model['id']}) is left out: it lacks {', '.join(lacks)}")
    if not usable:
        raise Refusal("no image model in the library has every file it needs, so there is nothing to draw with")
    chosen, passed = (usable, []) if wanted else one_of_each(usable, question)
    return [{key: model[key] for key in ("id", "name", "path", "family")} for model in chosen], [*said, *passed]


def chat_library(database: str) -> list[dict]:
    """The library's chat models whose files are there. An embedding model answers no chat."""
    rows = query(database, "SELECT id, name, file_path, tags FROM models WHERE image_family IS NULL ORDER BY id")
    found = [
        {"id": row[0], "name": row[1], "size": disk_size(row[2])}
        for row in rows
        if "embedding" not in [str(tag).lower() for tag in json.loads(row[3] or "[]")]
    ]
    return [model for model in found if model["size"]]


def chat_model(program: str, database: str, default_first: bool = False) -> dict:
    """One chat model, with why: one loaded now, else the settings' default, else the smallest.

    With `default_first` the default comes before one that is loaded.
    """
    library = chat_library(database)
    if not library:
        raise Refusal("no chat model in the library has its file, so there is none to ask")
    stored = query(database, "SELECT value FROM settings_kv WHERE key = 'default_model_id'")
    try:
        default = int(json.loads(stored[0][0])) if stored else None
    except (TypeError, ValueError):
        default = None
    by_default = [dict(model, why="it is the default") for model in library if model["id"] == default]
    if default_first and by_default:
        return by_default[0]
    for model in library:
        if is_loaded(inspected(program, model["id"])):
            return dict(model, why="it is loaded")
    if by_default:
        return by_default[0]
    return dict(min(library, key=lambda model: model["size"]), why="it is the smallest")


def chat_models(program: str, database: str, asked: str) -> list[dict]:
    """The chat models a trial asks: the ones whose ids `asked` names, else the one `chat_model` finds, the default first."""
    wanted = asked.replace(",", " ").split()
    if not wanted:
        return [chat_model(program, database, default_first=True)]
    known = {str(model["id"]): model for model in chat_library(database)}
    for word in wanted:
        if word not in known:
            raise Refusal(f"{word} is not the id of a chat model whose file is there ({', '.join(known) or 'there is none'})")
    return [dict(known[word], why="it was asked for") for word in dict.fromkeys(wanted)]
