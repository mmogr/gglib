#!/usr/bin/env python3
"""The Rust files of a folder that are built into gglib, not only into its tests.

Usage: ./scripts/shipped_rust.py <root> <folder>...

Prints each such `.rs` file under the folders, one a line and sorted, by its
path from <root>. A file is a test's when it is named `tests.rs` or
`*_tests.rs`, or is loaded by a `mod x;` under `#[cfg(test)]` or
`#[cfg(all(test, …))]`, or by one in a file that is a test's.
scripts/check_overlaps.sh and scripts/check_sd_routes.py ask it, and their
self-tests plant each of these.

It reads the text of the crate's sources and builds nothing: a `mod` inside an
inline `mod { }`, or made by a macro, is not followed. Such a file counts as
built into gglib, so a check that asks reads more, never less.

Exit codes: 0 printed the files, 1 a folder is not there, 2 usage.
"""

from __future__ import annotations

import os
import re
import sys

# A file's `mod x;`, with the attributes and comments right above it.
DECLARED = re.compile(r"((?:(?:#\[[^\]]*\]|//[^\n]*)\s*)*)(?:pub(?:\([^)]*\))?\s+)?\bmod\s+(\w+)\s*;")
FOR_TESTS = re.compile(r"#\[cfg\((?:test|all\(\s*test\b[^\]]*)\)\]")
PATH = re.compile(r'#\[path\s*=\s*"([^"]+)"\]')


def rust_files(folder: str) -> list[str]:
    return [os.path.join(at, name) for at, _, names in os.walk(folder) for name in names if name.endswith(".rs")]


def loaded(path: str, name: str, attributes: str) -> list[str]:
    """The files a `mod name;` in `path` can load."""
    here, stem = os.path.dirname(path), os.path.splitext(os.path.basename(path))[0]
    given = PATH.search(attributes)
    if given:
        return [os.path.normpath(os.path.join(here, given.group(1)))]
    beside = [here, os.path.join(here, stem)]
    return [os.path.join(base, tail) for base in beside for tail in (f"{name}.rs", os.path.join(name, "mod.rs"))]


def source_root(folder: str) -> str:
    """The `src` a folder is in, where the `mod` that loads its files can be; the folder itself when it is in none."""
    parts = folder.strip("/").split("/")
    return "/".join(parts[: len(parts) - parts[::-1].index("src")]) if "src" in parts else folder


def shipped(root: str, folder: str) -> list[str]:
    """The files under `folder` built into gglib, by their paths from `root`."""
    whole = os.path.normpath(os.path.join(root, folder))
    if not os.path.isdir(whole):
        raise FileNotFoundError(folder)
    declared: dict[str, list[tuple[str, str]]] = {}
    for path in rust_files(os.path.normpath(os.path.join(root, source_root(folder)))):
        with open(path, encoding="utf-8") as handle:
            declared[path] = [(name, attributes) for attributes, name in DECLARED.findall(handle.read())]
    tests = {path for path in declared if path.endswith("_tests.rs") or os.path.basename(path) == "tests.rs"}
    waiting = [(path, True) for path in tests] + [(path, False) for path in declared]
    while waiting:
        path, all_of_it = waiting.pop()
        for name, attributes in declared[path]:
            if all_of_it or FOR_TESTS.search(attributes):
                for target in loaded(path, name, attributes):
                    if target in declared and target not in tests:
                        tests.add(target)
                        waiting.append((target, True))
    return sorted(os.path.relpath(path, root) for path in rust_files(whole) if path not in tests)


def main() -> int:
    if len(sys.argv) < 3:
        print("usage: shipped_rust.py <root> <folder>...", file=sys.stderr)
        return 2
    try:
        found = {path for folder in sys.argv[2:] for path in shipped(sys.argv[1], folder)}
    except FileNotFoundError as err:
        print(f"there is no folder {err}", file=sys.stderr)
        return 1
    print("\n".join(sorted(found)))
    return 0


if __name__ == "__main__":
    sys.exit(main())
