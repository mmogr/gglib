"""What a run found, as the report's text and as the recommendation."""

from __future__ import annotations

import os

from .additions import CANNOT_TELL, UNTOLD, does_nothing
from .checks import NEW, OLD
from .state import Trial


def failures(state: dict, side: str) -> list[str]:
    """The checks one engine failed, one line each."""
    names = {model["id"]: model["name"] for model in state["models"]}
    return [
        f"{names[check['model']]}: {check['name']}: {check['detail']}"
        for check in state["checks"]
        if check["side"] == side and not check["ok"]
    ]


def pictures_shown(state: dict) -> list[str]:
    lines = []
    for found in state["compared"]:
        for name, pair in found["pairs"].items():
            if pair["slow"]:
                lines.append(
                    f"{found['name']}: {name} took {pair['new_seconds']:.0f} s, and {pair['old_seconds']:.0f} s on the old engine"
                )
        if found["same_twice"] is False:
            lines.append(f"{found['name']}: the same seed drew two different pictures on the candidate")
    for found in state["cut"]:
        if "unread" in found:
            lines.append(f"{found['name']}: a cut model file was not tried: {found['unread']}")
        elif found[OLD] != found[NEW]:
            lines.append(f"{found['name']}: given a cut model file, the old engine {found[OLD]} and the candidate {found[NEW]}")
    return lines


def speeds_shown(state: dict) -> list[str]:
    return [
        f"{found['name']}: the candidate writes {found[NEW]['rate']:.1f} tokens a second, and the old engine {found[OLD]['rate']:.1f}"
        for found in state["compared"]
        if found["slow"]
    ]


def shown(state: dict) -> list[str]:
    """What the person should look at that does not block: one line each."""
    lines = pictures_shown(state) if state["engine"] == "sd" else speeds_shown(state)
    lines += [f"the old engine failed a check too: {line}" for line in failures(state, OLD)]
    asked = [addition["name"] for addition in state["additions"] if not does_nothing(addition)]
    if asked:
        lines.append(f"the approval asks about each of these: {', '.join(asked)}")
    return lines


def recommendation(state: dict) -> list[str]:
    """What to do, first line first. It names no command: whether one is safe is the caller's to know."""
    failed = failures(state, NEW)
    if failed:
        return ["Do not approve it. The candidate failed:", *(f"  - {line}" for line in failed)]
    lines = ["Every check passed on the candidate."]
    look = shown(state)
    if look:
        lines += ["Look at these before you approve it:", *(f"  - {line}" for line in look)]
    return lines


def percent(share: float) -> str:
    return f"{100 * share:.1f}%"


def speeds_table(state: dict) -> list[str]:
    """What each engine took to answer, and how fast it wrote."""
    out = ["", "## Speed, old against new", "", "| Model | Measured | Old engine | Candidate |", "|---|---|---|---|"]
    for found in state["compared"]:
        for part, what, form in (
            ("load", "seconds to a whole answer, from nothing loaded", "{:.1f}"),
            ("first", "seconds to the first streamed token", "{:.2f}"),
            ("rate", "tokens a second", "{:.1f}"),
            ("tokens", "tokens that speed was read over", "{:.0f}"),
        ):
            old, new = (form.format(found[side][part]) if found[side].get(part) else "not measured" for side in (OLD, NEW))
            out.append(f"| {found['name']} | {what} | {old} | {new} |")
    out += ["", "The old engine loads each model first, so the candidate may find the model's file in memory already."]
    return out


def pictures_tables(trial: Trial) -> list[str]:
    """How the pictures differ, and what a cut model file did."""
    state = trial.state
    out = ["", "## Pictures, old against new", "", "| Model | Picture | Pixels that differ | Largest channel difference |", "|---|---|---|---|"]
    for found in state["compared"]:
        for name, pair in found["pairs"].items():
            share = percent(pair["share"]) if "share" in pair else "not compared"
            out.append(f"| {found['name']} | {name} | {share} | {pair.get('largest', '')} |")
    out.append("")
    for found in state["compared"]:
        same = {True: "identical pixels", False: "different pixels", None: "not compared"}[found["same_twice"]]
        out.append(f"- {found['name']}: the plain seed drawn twice on the candidate: {same}.")
    for found in state["cut"]:
        what = found.get("unread") or f"the old engine {found[OLD]}; the candidate {found[NEW]}"
        out.append(f"- {found['name']}: with its file cut short, {what}.")
    return [*out, "", f"The pairs, old on the left: {trial.path('pairs')}"]


def written(trial: Trial) -> str:
    """The report, in Markdown."""
    state = trial.state
    out = [f"# Trial of {state['product']} {state['candidate']}", ""]
    if state["pr"]:
        out.append(f"Pull request {state['pr']}, at {state['head']}.")
    else:
        out.append("A rehearsal: the installed engine on both sides. Nothing was installed.")
    out += [
        "",
        f"- Old engine: {state['old_line']}",
        f"- Candidate: {state['new_line']}",
        f"- gglib: {state['gglib']}",
        f"- Models checked: {', '.join(model['name'] for model in state['models'])}",
        *([f"- Chat model: {state['chat']['name']} ({state['chat']['why']})"] if state["chat"] else []),
        # A trial run before these were kept has none.
        *[f"- {line}" for line in state.get("set_aside", [])],
        "",
        *recommendation(state),
        "",
        "## Checks",
        "",
        "| Model | Check | Old engine | Candidate |",
        "|---|---|---|---|",
    ]
    for model in state["models"]:
        for name in dict.fromkeys(check["name"] for check in state["checks"] if check["model"] == model["id"]):
            cells = []
            for side in (OLD, NEW):
                check = next(
                    (c for c in state["checks"] if (c["side"], c["model"], c["name"]) == (side, model["id"], name)), None
                )
                took = f", {check['seconds']:.0f} s" if check and check["seconds"] is not None else ""
                cells.append(f"{'passed' if check['ok'] else 'FAILED'}: {check['detail']}{took}" if check else "not run")
            out.append(f"| {model['name']} | {name} | {' | '.join(cell.replace('|', '/') for cell in cells)} |")
    out += pictures_tables(trial) if state["engine"] == "sd" else speeds_table(state)
    out += ["", "## What the candidate added", ""]
    if state["additions"]:
        out += ["| Name | Row of overlaps.json | One GET |", "|---|---|---|"]
        out += [f"| `{a['name']}` | {a['row'] or 'none'} | {a['get'] or ''} |" for a in state["additions"]]
        if any(a["get"] in UNTOLD for a in state["additions"]):
            out += ["", f"Of a route that answered {' or '.join(UNTOLD)}, {CANNOT_TELL}."]
    else:
        out.append("No new flag and no new route.")
    if state["gone"]:
        out += ["", f"Gone: {', '.join(f'`{name}`' for name in state['gone'])}"]
    return "\n".join(out) + "\n"


def write(trial: Trial) -> str:
    path = trial.path("report.md")
    with open(path + ".new", "w", encoding="utf-8") as handle:
        handle.write(written(trial))
    os.replace(path + ".new", path)
    return path
