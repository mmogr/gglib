"""The job summary a run's page shows, for the scripts that write a card to it.

`write` appends to the file `GITHUB_STEP_SUMMARY` names, and puts the card's
first line in the log, so the log says what the page does. Where no such
file is named it prints the whole card, so a card is read by hand as a
runner writes it. The rest is the markdown a card here is made of: a count
with its noun, a list of names, a table, and a block folded under one line.

Not a program: `ci_verdict.py` and `test_summary.py` import it.
"""

from __future__ import annotations

import os
from typing import Iterable, Sequence


def write(markdown: str) -> None:
    path = os.environ.get("GITHUB_STEP_SUMMARY")
    if not path:
        print(markdown, end="")
        return
    with open(path, "a", encoding="utf-8", newline="\n") as handle:
        handle.write(markdown)
    print(markdown.split("\n", 1)[0])


def count(number: int, one: str, many: str) -> str:
    """`1 test`, `8,835 tests`."""
    return f"{number:,} {one if number == 1 else many}"


def names(items: Sequence[str]) -> str:
    """`a`, `a and b`, `a, b and c`."""
    if len(items) < 2:
        return "".join(items)
    return f"{', '.join(items[:-1])} and {items[-1]}"


def prose(text: str) -> str:
    """`text` as markdown that opens no HTML tag."""
    return text.replace("<", "&lt;")


def code(text: str) -> str:
    """`text` in code font, in a table cell or out of one."""
    return "`" + text.replace("`", "'").replace("|", "\\|") + "`"


def table(head: Sequence[str], rows: Iterable[Sequence[str]]) -> str:
    lines = ["| " + " | ".join(head) + " |", "|" + "---|" * len(head)]
    lines += ["| " + " | ".join(row) + " |" for row in rows]
    return "\n".join(lines) + "\n"


def fold(title: str, body: str, opened: bool = False) -> str:
    """`body` under a line that opens it. GitHub reads the markdown inside
    `<details>` only after a blank line."""
    return f"<details{' open' if opened else ''}>\n<summary>{title}</summary>\n\n{body}\n</details>\n"
