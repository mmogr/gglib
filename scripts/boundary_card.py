#!/usr/bin/env python3
"""Draw a change to the crate graph in the job summary on the run's page.

`ci.yml`'s `boundaries` job runs it after its checks. It reads the workspace
as `crate_list.py` does, at the checkout and at the commit the change is
measured from, and writes one card:

* nothing between the crates changed: one line, and no diagram;
* a dependency between two workspace crates was added or removed, a crate
  was added, removed or moved to another layer, or a dependency points up a
  layer: a diagram. It is a slice of the graph, not the whole of it: every
  crate on a changed or forbidden edge, then the crates the change touches
  while fewer than SHOWN are drawn, with the rest of each layer folded into
  one box. An added edge is green, a removed one dashed, a forbidden one
  red;
* the change edits this script, `crate_list.py` or `crates/layers.toml`,
  which decide the picture: the diagram, with whatever the change touches.

Under the diagram is the same picture as text, since a `mermaid` block that
is not drawn shows as its source.

On a runner it also prints annotations, each at the line of the manifest
that names the dependency: a notice for an added edge the layers allow, and
an error for every edge that points up a layer, added by this change or
not. A reviewer then meets the change on the diff, with word that the run's
summary draws it.

Usage:
    ./scripts/boundary_card.py [--base <commit>]
    ./scripts/boundary_card.py --self-test

`--base` is the commit to measure from; without it the card says what the
graph is and draws only what is forbidden.

What it does NOT do, so nobody reads more into a card than is there:

* It does not decide the job, and it checks nothing `crate_list.py --check`
  and `check_boundaries.sh` do not: a forbidden edge here is the one
  `crate_list.py` names. Its step is allowed to fail.
* It does not draw a dependency on a crate outside the workspace.

Exit codes:
    0  the card was written, or the self-test passed
    1  the workspace could not be read, or the self-test failed
"""

from __future__ import annotations

import argparse
import os
import re
import subprocess
import sys
import tempfile
from typing import NamedTuple

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import annotate_failure  # noqa: E402
import crate_list  # noqa: E402
import step_summary as summary  # noqa: E402

# The crates a diagram draws one by one; a changed or forbidden edge is
# drawn whatever the count.
SHOWN = 12
# The annotations of one level GitHub shows from a step.
ANNOTATIONS = 10
# The files that decide the picture.
DRAWN_BY = ("scripts/boundary_card.py", "scripts/crate_list.py", crate_list.LAYERS)

RED = "stroke:#d1242f,stroke-width:3px"
GREEN = "stroke:#1a7f37,stroke-width:3px"
GREY = "stroke:#8c959f,stroke-width:2px,stroke-dasharray:5 5"

Edge = tuple[str, str]


class Change(NamedTuple):
    added: list[Edge]
    removed: list[Edge]
    forbidden: list[Edge]  # as crate_list names them, at the checkout
    new: list[str]  # crates the base does not have
    gone: list[str]  # crates the checkout does not have
    moved: list[tuple[str, str, str]]  # (crate, the layer it was in, the layer it is in)
    touched: set[str]  # crates with a changed file
    redrawn: bool  # a file that decides the picture changed
    measured: bool  # there is a base to measure from

    def graph_changed(self) -> bool:
        return bool(self.added or self.removed or self.new or self.gone or self.moved)


def edges(workspace: crate_list.Workspace) -> set[Edge]:
    return {(crate.name, dep) for crate in workspace.crates for dep in crate.deps}


def forbidden(workspace: crate_list.Workspace) -> list[Edge]:
    found = []
    for problem in workspace.problems:
        if problem.kind == "edge":
            start, _, end = problem.subject.partition("->")
            found.append((start, end))
    return sorted(found)


def compare(base: crate_list.Workspace | None, head: crate_list.Workspace, changed: list[str]) -> Change:
    """What `changed`, the paths that differ, and the two workspaces say moved."""
    touched = {
        crate.name
        for crate in head.crates
        for path in changed
        if path.startswith(crate.path.rstrip("/") + "/")
    }
    redrawn = any(path in DRAWN_BY for path in changed)
    if base is None:
        return Change([], [], forbidden(head), [], [], [], touched, redrawn, False)
    was = {crate.name: crate for crate in base.crates}
    now = {crate.name: crate for crate in head.crates}
    return Change(
        added=sorted(edges(head) - edges(base)),
        removed=sorted(edges(base) - edges(head)),
        forbidden=forbidden(head),
        new=sorted(set(now) - set(was)),
        gone=sorted(set(was) - set(now)),
        moved=sorted((name, was[name].layer, now[name].layer) for name in set(was) & set(now) if was[name].layer != now[name].layer),
        touched=touched,
        redrawn=redrawn,
        measured=True,
    )


def short(crate: crate_list.Crate) -> str:
    """A crate as the README's graph names it: its folder, without `gglib-`."""
    return os.path.basename(crate.path.rstrip("/")).removeprefix("gglib-")


def drawn(change: Change, head: crate_list.Workspace) -> list[str]:
    """The crates the diagram draws one by one: every crate on a changed or
    forbidden edge, every new or moved one, then the touched ones while
    there is room."""
    present = {crate.name for crate in head.crates}
    must = {name for edge in change.added + change.forbidden for name in edge}
    must |= {name for edge in change.removed for name in edge if name in present}
    must |= set(change.new) | {name for name, _, _ in change.moved}
    names = sorted(must & present)
    for name in sorted(change.touched - must):
        if len(names) >= SHOWN:
            break
        names.append(name)
    return names


def said(edge: Edge, head: crate_list.Workspace) -> str:
    """`proxy → gguf (both infrastructure)`."""
    by_name = {crate.name: crate for crate in head.crates}
    start, end = (by_name.get(name) for name in edge)
    arrow = f"{short(start) if start else edge[0]} → {short(end) if end else edge[1]}"
    if not start or not end:
        return arrow
    if start.layer == end.layer:
        return f"{arrow} (both {start.layer})"
    return f"{arrow} ({start.layer} to {end.layer})"


def mermaid(change: Change, head: crate_list.Workspace) -> str:
    by_name = {crate.name: crate for crate in head.crates}
    shown = drawn(change, head)

    def node(name: str) -> str:
        return "n_" + re.sub(r"[^A-Za-z0-9]", "_", name)

    lines = ["flowchart TB"]
    for index, layer in enumerate(head.order):
        members = sorted(crate.name for crate in head.crates if crate.layer == layer)
        if not members:
            continue
        lines.append(f'  subgraph layer_{index}["{layer.upper()}"]')
        for name in members:
            if name not in shown:
                continue
            label = short(by_name[name])
            was = next((old for crate, old, _ in change.moved if crate == name), None)
            if was:
                label += f"<br/>was in {was}"
            kind = "new" if name in change.new else "touched" if name in change.touched else "plain"
            lines.append(f'    {node(name)}["{label}"]:::{kind}')
        folded = len([name for name in members if name not in shown])
        if folded:
            label = f"+{folded} more" if folded < len(members) else summary.count(folded, "crate", "crates")
            lines.append(f'    more_{index}["{label}"]:::more')
        lines.append("  end")

    styles: list[str] = []
    count = 0

    def link(edge: Edge, arrow: str, label: str = "", style: str = "") -> None:
        nonlocal count
        text = f"|{label}|" if label else ""
        lines.append(f"  {node(edge[0])} {arrow}{text} {node(edge[1])}")
        if style:
            styles.append(f"  linkStyle {count} {style}")
        count += 1

    marked = set(change.added) | set(change.forbidden)
    for edge in sorted(edges(head)):
        if edge[0] in shown and edge[1] in shown and edge not in marked:
            link(edge, "-->")
    # A crate with no row in layers.toml is in no layer, so it is not drawn,
    # and an edge to it has no end to reach.
    for edge in change.added:
        if edge not in change.forbidden and edge[0] in shown and edge[1] in shown:
            link(edge, "-->", "added", GREEN)
    for edge in change.forbidden:
        if edge[0] in shown and edge[1] in shown:
            link(edge, "==>", "added, points up a layer" if edge in change.added else "points up a layer", RED)
    for edge in change.removed:
        if edge[0] in shown and edge[1] in shown:
            link(edge, "-.->", "removed", GREY)
    lines += styles
    lines += [
        "  classDef touched stroke-width:3px",
        "  classDef new stroke:#1a7f37,stroke-width:3px",
        "  classDef more stroke-dasharray:4 3",
        "  classDef plain stroke-width:1px",
    ]
    return "\n".join(lines) + "\n"


def as_text(change: Change, head: crate_list.Workspace) -> str:
    """The picture as text: every crate in its layer, then each marked edge."""
    width = max((len(layer) for layer in head.order), default=0) + 2
    lines = []
    for layer in head.order:
        members = sorted((crate for crate in head.crates if crate.layer == layer), key=short)
        if not members:
            continue
        names = []
        for crate in members:
            name = short(crate)
            if crate.name in change.new:
                name = f"+{name}"
            names.append(f"[{name}]" if crate.name in change.touched or crate.name in change.new else name)
        lines.append(f"{layer.upper():<{width}}" + "   ".join(names))
    lines.append("")
    lines.append("[x] the change touches this crate" + ("     +x a new crate" if change.new else ""))
    for edge in change.added:
        if edge not in change.forbidden:
            lines.append(f"+ {said(edge, head)}: added")
    for edge in change.forbidden:
        lines.append(f"✗ {said(edge, head)}: " + ("added, and points up a layer" if edge in change.added else "points up a layer"))
    for edge in change.removed:
        lines.append(f"- {said(edge, head)}: removed")
    for name, was, now in change.moved:
        lines.append(f"~ {name}: moved from {was} to {now}")
    for name in change.gone:
        lines.append(f"- {name}: no longer a crate")
    return "\n".join(lines) + "\n"


def render(change: Change, head: crate_list.Workspace) -> str:
    """The card."""
    size = (
        f"{summary.count(len(head.crates), 'crate', 'crates')} in {summary.count(len(head.order), 'layer', 'layers')}, "
        f"{summary.count(len(edges(head)), 'dependency', 'dependencies')} between them"
    )
    points = []
    allowed = [edge for edge in change.added if edge not in change.forbidden]
    if allowed:
        points.append(f"{summary.count(len(allowed), 'dependency', 'dependencies')} added: " + summary.names([said(edge, head) for edge in allowed]) + ".")
    if change.removed:
        points.append(f"{summary.count(len(change.removed), 'dependency', 'dependencies')} removed: " + summary.names([said(edge, head) for edge in change.removed]) + ".")
    if change.new:
        points.append(f"New: {summary.names([summary.code(name) for name in change.new])}.")
    if change.gone:
        points.append(f"No longer a crate: {summary.names([summary.code(name) for name in change.gone])}.")
    for name, was, now in change.moved:
        points.append(f"{summary.code(name)} moved from {was} to {now}.")

    if change.forbidden:
        by_subject = {problem.subject: problem.message for problem in head.problems if problem.kind == "edge"}
        head_line = f"**{summary.count(len(change.forbidden), 'dependency points', 'dependencies point')} up a layer.**"
        body = "".join(f"- {summary.prose(by_subject.get('->'.join(edge), said(edge, head)))}\n" for edge in change.forbidden)
        if points:
            body += "\n" + " ".join(points) + "\n"
    elif change.graph_changed():
        head_line = "**The crate graph changed, and its layers hold.** " + " ".join(points)
        body = ""
    elif change.redrawn:
        head_line = f"**The crate graph did not change; what draws it did.** {size[0].upper()}{size[1:]}."
        body = ""
    elif change.measured:
        return f"**The crate graph did not change.** {size[0].upper()}{size[1:]}.\n"
    else:
        return f"**{size[0].upper()}{size[1:]}.** No dependency points up a layer.\n"

    picture = f"```mermaid\n{mermaid(change, head)}```\n"
    text = summary.fold("The same as text", f"```text\n{as_text(change, head)}```")
    return f"{head_line}\n\n{body}\n{picture}\n{text}"


DEPENDENCY_TABLE = re.compile(r"(?:target\..+\.)?(?:build-)?dependencies")


def manifest_line(text: str, dep: str) -> int | None:
    """The line of a manifest that names `dep` in a normal or build
    dependency, the tables `crate_list.dependency_names` reads: its line in
    such a table, or the heading of a table of its own."""
    inside = False
    for number, line in enumerate(text.splitlines(), 1):
        heading = re.match(r"\s*\[([^\]]+)\]\s*(?:#.*)?$", line)
        if heading:
            table = heading.group(1).strip()
            own, _, name = table.rpartition(".")
            if DEPENDENCY_TABLE.fullmatch(own) and name.strip('"') == dep:
                return number
            inside = bool(DEPENDENCY_TABLE.fullmatch(table))
        elif inside and (re.match(rf"\s*{re.escape(dep)}\s*(=|\.)", line) or re.search(rf'package\s*=\s*"{re.escape(dep)}"', line)):
            return number
    return None


def annotations(change: Change, head: crate_list.Workspace, manifest: dict[str, str]) -> list[str]:
    """One workflow command per added or forbidden edge, at the line of the
    manifest that names it; `manifest` holds each crate's Cargo.toml."""
    by_name = {crate.name: crate for crate in head.crates}
    messages = {problem.subject: problem.message for problem in head.problems if problem.kind == "edge"}

    def command(level: str, title: str, edge: Edge, message: str) -> str:
        path = f"{by_name[edge[0]].path.rstrip('/')}/Cargo.toml".replace(os.sep, "/")
        line = manifest_line(manifest.get(edge[0], ""), edge[1])
        where = f"file={annotate_failure.escape(path, title=True)}" + (f",line={line}" if line else "")
        return f"::{level} {where},title={annotate_failure.escape(title, title=True)}::{annotate_failure.escape(message)}"

    errors = [
        command("error", "A dependency points up a layer", edge, messages.get("->".join(edge), said(edge, head)))
        for edge in change.forbidden
        if edge[0] in by_name
    ]
    notices = [
        command("notice", "The crate graph changed", edge, f"{edge[0]} now depends on {edge[1]}: {said(edge, head)}. The layers allow it, and this run's summary draws it.")
        for edge in change.added
        if edge not in change.forbidden and edge[0] in by_name
    ]
    return errors[:ANNOTATIONS] + notices[:ANNOTATIONS]


# ---------------------------------------------------------------------------
# The tree, through git


def git(root: str, *arguments: str) -> str:
    return subprocess.run(["git", "-C", root, *arguments], check=True, capture_output=True, text=True).stdout


def workspace_at(root: str, commit: str, into: str) -> crate_list.Workspace:
    """The workspace as `commit` has it: its manifests and layers.toml,
    written into `into` and read as the checkout is."""

    def write(path: str) -> str:
        text = git(root, "show", f"{commit}:{path}")
        target = os.path.join(into, path)
        os.makedirs(os.path.dirname(target), exist_ok=True)
        with open(target, "w", encoding="utf-8") as handle:
            handle.write(text)
        return target

    members = crate_list.read_toml(write("Cargo.toml"))["workspace"]["members"]
    write(crate_list.LAYERS)
    for member in members:
        write(f"{member}/Cargo.toml")
    return crate_list.load(into)


def card(root: str, base: str | None) -> tuple[str, list[str]]:
    head = crate_list.load(root)
    if base:
        with tempfile.TemporaryDirectory() as tmp:
            was = workspace_at(root, base, tmp)
        changed = git(root, "diff", "--name-only", base, "HEAD").splitlines()
    else:
        was, changed = None, []
    change = compare(was, head, changed)
    manifest = {}
    for edge in change.added + change.forbidden:
        crate = next((crate for crate in head.crates if crate.name == edge[0]), None)
        if crate and crate.name not in manifest:
            with open(os.path.join(root, crate.path, "Cargo.toml"), encoding="utf-8") as handle:
                manifest[crate.name] = handle.read()
    return render(change, head), annotations(change, head, manifest)


# ---------------------------------------------------------------------------
# Self-test

LAYERS_TOML = 'order = ["adapter", "infrastructure", "core"]\n'


def planted(tmp: str, name: str, crates: dict[str, tuple[str, list[str]]]) -> crate_list.Workspace:
    """A workspace on disk: each crate's layer and the crates it depends on."""
    root = os.path.join(tmp, name)
    os.makedirs(os.path.join(root, "crates"), exist_ok=True)
    with open(os.path.join(root, "Cargo.toml"), "w", encoding="utf-8") as handle:
        handle.write("[workspace]\nmembers = [" + ", ".join(f'"crates/{crate}"' for crate in crates) + "]\n")
    layers = LAYERS_TOML
    for crate, (layer, deps) in crates.items():
        layers += f'\n[crate.{crate}]\nlayer = "{layer}"\n'
        os.makedirs(os.path.join(root, "crates", crate), exist_ok=True)
        with open(os.path.join(root, "crates", crate, "Cargo.toml"), "w", encoding="utf-8") as handle:
            handle.write(f'[package]\nname = "{crate}"\nversion = "0.1.0"\n\n[dependencies]\nserde = "1"\n' + "".join(f'{dep} = {{ path = "../{dep}" }}\n' for dep in deps))
    with open(os.path.join(root, crate_list.LAYERS), "w", encoding="utf-8") as handle:
        handle.write(layers)
    return crate_list.load(root)


BASE = {
    "gglib-cli": ("adapter", ["gglib-db", "gglib-core"]),
    "gglib-db": ("infrastructure", ["gglib-core"]),
    "gglib-hf": ("infrastructure", ["gglib-core"]),
    "gglib-core": ("core", []),
}
ALLOWED = {**BASE, "gglib-db": ("infrastructure", ["gglib-core", "gglib-hf"])}
UPWARD = {**BASE, "gglib-core": ("core", ["gglib-db"])}
TEXT_HEAD = "<details>\n<summary>The same as text</summary>\n\n```text\n"
CLASSES = (
    "  classDef touched stroke-width:3px\n  classDef new stroke:#1a7f37,stroke-width:3px\n"
    "  classDef more stroke-dasharray:4 3\n  classDef plain stroke-width:1px\n```\n\n"
)

ALLOWED_CARD = (
    "**The crate graph changed, and its layers hold.** 1 dependency added: db → hf (both infrastructure).\n\n\n"
    "```mermaid\nflowchart TB\n"
    '  subgraph layer_0["ADAPTER"]\n    more_0["1 crate"]:::more\n  end\n'
    '  subgraph layer_1["INFRASTRUCTURE"]\n    n_gglib_db["db"]:::touched\n    n_gglib_hf["hf"]:::plain\n  end\n'
    '  subgraph layer_2["CORE"]\n    more_2["1 crate"]:::more\n  end\n'
    "  n_gglib_db -->|added| n_gglib_hf\n"
    f"  linkStyle 0 {GREEN}\n" + CLASSES + TEXT_HEAD +
    "ADAPTER         cli\nINFRASTRUCTURE  [db]   hf\nCORE            core\n\n"
    "[x] the change touches this crate\n+ db → hf (both infrastructure): added\n```\n</details>\n"
)
UPWARD_CARD = (
    "**1 dependency points up a layer.**\n\n"
    "- gglib-core (core) depends on gglib-db (infrastructure), a layer above its own\n\n"
    "```mermaid\nflowchart TB\n"
    '  subgraph layer_0["ADAPTER"]\n    n_gglib_cli["cli"]:::touched\n  end\n'
    '  subgraph layer_1["INFRASTRUCTURE"]\n    n_gglib_db["db"]:::plain\n    more_1["+1 more"]:::more\n  end\n'
    '  subgraph layer_2["CORE"]\n    n_gglib_core["core"]:::touched\n  end\n'
    "  n_gglib_cli --> n_gglib_core\n  n_gglib_cli --> n_gglib_db\n  n_gglib_db --> n_gglib_core\n"
    "  n_gglib_core ==>|added, points up a layer| n_gglib_db\n"
    f"  linkStyle 3 {RED}\n" + CLASSES + TEXT_HEAD +
    "ADAPTER         [cli]\nINFRASTRUCTURE  db   hf\nCORE            [core]\n\n"
    "[x] the change touches this crate\n✗ core → db (core to infrastructure): added, and points up a layer\n```\n</details>\n"
)


def self_test() -> int:
    wrong: list[str] = []

    def expect(name: str, got: object, wanted: object) -> None:
        if got != wanted:
            wrong.append(f"{name}: got\n{got}\n       and not\n{wanted}")

    with tempfile.TemporaryDirectory() as tmp:
        base = planted(tmp, "base", BASE)
        allowed = planted(tmp, "allowed", ALLOWED)
        upward = planted(tmp, "upward", UPWARD)

        expect("nothing changed", render(compare(base, base, ["crates/gglib-db/src/lib.rs"]), base),
               "**The crate graph did not change.** 4 crates in 3 layers, 4 dependencies between them.\n")
        expect("no base to measure from", render(compare(None, base, []), base),
               "**4 crates in 3 layers, 4 dependencies between them.** No dependency points up a layer.\n")
        expect("an added edge the layers allow", render(compare(base, allowed, ["crates/gglib-db/Cargo.toml"]), allowed), ALLOWED_CARD)
        expect("an added edge that points up a layer",
               render(compare(base, upward, ["crates/gglib-core/Cargo.toml", "crates/gglib-cli/src/main.rs"]), upward), UPWARD_CARD)

        # A removed edge, a new crate and a crate that moved layer, each in
        # the headline and in the picture.
        moved = planted(tmp, "moved", {
            "gglib-cli": ("adapter", ["gglib-core"]),
            "gglib-db": ("infrastructure", ["gglib-core"]),
            "gglib-hf": ("adapter", ["gglib-core"]),
            "gglib-core": ("core", []),
            "gglib-new": ("infrastructure", ["gglib-core"]),
        })
        written = render(compare(base, moved, []), moved)
        for part in (
            "**The crate graph changed, and its layers hold.** 1 dependency added: new → core (infrastructure to core). "
            "1 dependency removed: cli → db (adapter to infrastructure). New: `gglib-new`. `gglib-hf` moved from infrastructure to adapter.",
            '    n_gglib_new["new"]:::new\n',
            '    n_gglib_hf["hf<br/>was in infrastructure"]:::plain\n',
            "  n_gglib_cli -.->|removed| n_gglib_db\n",
            f"  linkStyle 4 {GREY}\n",
            "INFRASTRUCTURE  db   [+new]\n",
            "~ gglib-hf: moved from infrastructure to adapter\n",
        ):
            if part not in written:
                wrong.append(f"a removed edge, a new crate and a moved one: the card does not hold {part!r}:\n{written}")

        # A crate that is gone: its edges are removed, it is named, and no
        # box is drawn for it.
        gone = planted(tmp, "gone", {name: row for name, row in BASE.items() if name != "gglib-hf"})
        written = render(compare(base, gone, []), gone)
        for part in (
            "1 dependency removed: gglib-hf → core. No longer a crate: `gglib-hf`.",
            "- gglib-hf → core: removed\n",
            "- gglib-hf: no longer a crate\n",
        ):
            if part not in written:
                wrong.append(f"a crate that is gone: the card does not hold {part!r}:\n{written}")
        if "n_gglib_hf" in written:
            wrong.append(f"a crate that is gone is drawn:\n{written}")
        # One that nothing depended on, and that depended on nothing, is a
        # change all the same.
        solo = planted(tmp, "solo", {**BASE, "gglib-solo": ("core", [])})
        written = render(compare(solo, base, []), base)
        if not written.startswith("**The crate graph changed, and its layers hold.** No longer a crate: `gglib-solo`.\n"):
            wrong.append(f"a crate with no edge that is gone: wrote\n{written}")

        # An edge that pointed up a layer before the change is still an
        # error and still red, and is not called added.
        still = render(compare(upward, upward, []), upward)
        if "  n_gglib_core ==>|points up a layer| n_gglib_db\n" not in still or not still.startswith("**1 dependency points up a layer.**"):
            wrong.append(f"an edge that was forbidden already: wrote\n{still}")
        expect("the error for an edge that was forbidden already", len(annotations(compare(upward, upward, []), upward, {})), 1)

        # A folder whose name starts with another crate's is not that crate.
        twins = planted(tmp, "twins", {**BASE, "gglib-db-extra": ("infrastructure", ["gglib-core"])})
        expect("a change in a folder whose name starts with another crate's", compare(twins, twins, ["crates/gglib-db-extra/src/lib.rs"]).touched, {"gglib-db-extra"})

        # A change to what draws the picture draws it, with every crate folded.
        written = render(compare(base, base, ["scripts/boundary_card.py"]), base)
        if not written.startswith("**The crate graph did not change; what draws it did.** 4 crates in 3 layers") or 'more_1["2 crates"]:::more' not in written:
            wrong.append(f"a change to the drawing: wrote\n{written}")

        # More touched crates than a diagram draws: SHOWN are drawn, an edge's ends first.
        many = {f"gglib-x{number:02}": ("infrastructure", ["gglib-core"]) for number in range(SHOWN + 4)}
        wide_base = planted(tmp, "wide-base", {**many, "gglib-core": ("core", [])})
        wide = planted(tmp, "wide", {**many, "gglib-x15": ("infrastructure", ["gglib-core", "gglib-x14"]), "gglib-core": ("core", [])})
        change = compare(wide_base, wide, [f"crates/{name}/src/lib.rs" for name in many])
        shown = drawn(change, wide)
        if len(shown) != SHOWN or shown[:2] != ["gglib-x14", "gglib-x15"] or f'more_1["+{len(many) - SHOWN} more"]' not in mermaid(change, wide):
            wrong.append(f"more touched crates than are drawn: drew {shown}")

        # More added edges than GitHub shows notices from a step.
        fan = planted(tmp, "fan", {**many, "gglib-x00": ("infrastructure", ["gglib-core"] + sorted(many)[1:]), "gglib-core": ("core", [])})
        expect("the cap on notices", len(annotations(compare(wide_base, fan, []), fan, {})), ANNOTATIONS)

        # A dependency on a crate with no row in layers.toml: no link to a
        # box that no layer holds.
        unplaced = crate_list.Workspace(base.root, base.order, base.crates, base.problems)
        change = compare(base, unplaced, [])._replace(added=[("gglib-db", "gglib-nowhere")])
        if "n_gglib_nowhere" in mermaid(change, unplaced):
            wrong.append("an edge to a crate in no layer is linked to a box nothing declares")

        # The annotations: an allowed edge is a notice at the manifest's
        # line, a forbidden one an error.
        manifests = {"gglib-db": '[package]\nname = "gglib-db"\n\n[dependencies]\nserde = "1"\ngglib-core = { path = "../gglib-core" }\ngglib-hf = { path = "../gglib-hf" }\n'}
        expect("the notice for an allowed edge", annotations(compare(base, allowed, []), allowed, manifests), [
            "::notice file=crates/gglib-db/Cargo.toml,line=7,title=The crate graph changed::gglib-db now depends on gglib-hf: "
            "db → hf (both infrastructure). The layers allow it, and this run's summary draws it."
        ])
        expect("the error for a forbidden edge", annotations(compare(base, upward, []), upward, {}), [
            "::error file=crates/gglib-core/Cargo.toml,title=A dependency points up a layer::"
            "gglib-core (core) depends on gglib-db (infrastructure), a layer above its own"
        ])
        expect("a dependency named through `package`", manifest_line('[dependencies]\ndb = { package = "gglib-db", path = "x" }\n', "gglib-db"), 2)
        expect("a dependency on a crate whose name starts another's", manifest_line("[dependencies]\ngglib-db-extra = 1\ngglib-db.workspace = true\n", "gglib-db"), 3)
        expect("a dev-dependency and a feature of the same name come first",
               manifest_line('[features]\ngglib-db = ["dep:gglib-db"]\n\n[dev-dependencies]\ngglib-db = "1"\n\n[build-dependencies]\ngglib-db = "1"\n', "gglib-db"), 8)
        expect("a dependency in a target's table", manifest_line('[target.\'cfg(unix)\'.dependencies]\ngglib-db = "1"\n', "gglib-db"), 2)
        expect("a dependency with a table of its own", manifest_line('[package]\nname = "x"\n\n[dependencies.gglib-db]\npath = "../gglib-db"\n', "gglib-db"), 4)
        expect("a name no dependency table holds", manifest_line('[dev-dependencies]\ngglib-db = "1"\n', "gglib-db"), None)

    if wrong:
        print("❌ self-test: a planted change was not drawn as planted:")
        for line in wrong:
            print(f"     {line}")
        return 1
    print("✅ self-test: 4 cards as pinned; a removed edge, a new crate, a moved one and one that is gone each drawn; the cut at "
          f"{SHOWN} crates and at {ANNOTATIONS} notices; the notice and the error at their manifest lines")
    return 0


def main() -> int:
    if sys.argv[1:] == ["--self-test"]:
        return self_test()
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("--base", default="", help="the commit to measure the change from; none draws the graph as it is")
    args = parser.parse_args()
    written, commands = card(crate_list.REPO, args.base or None)
    if os.environ.get("GITHUB_ACTIONS") == "true":
        for command in commands:
            print(command)
    summary.write(written)
    return 0


if __name__ == "__main__":
    sys.exit(main())
