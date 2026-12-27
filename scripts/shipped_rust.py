#!/usr/bin/env python3
"""The Rust files of a folder that are built into gglib, not only into its tests.

Usage: ./scripts/shipped_rust.py <root> <folder>...
       ./scripts/shipped_rust.py --self-test

Prints each such `.rs` file under the folders, one a line and sorted, by its
path from <root>. A `mod x;` is resolved as Rust resolves it: beside the file
for `mod.rs`, `lib.rs`, `main.rs`, a file of `src/bin/` and one that a
`#[path]` loads, under `<stem>/` for any other, and where `#[path]` says. A
file is only a test's when nothing but tests loads it: every `mod` that names
it is under `#[cfg(test)]` or `#[cfg(all(test, …))]`, or is in a file that is
itself only a test's. One that no `mod` names is a test's when it is called
`tests.rs` or `*_tests.rs`, and is built into gglib otherwise.
scripts/check_overlaps.sh and scripts/check_sd_routes.py ask it.

It reads the text of the crate's sources and builds nothing. A `mod x;` made
by a macro is not seen, and one inside an inline `mod { }` is read as if it
stood outside, so the file it loads is one that no `mod` names.

`--self-test`, which `make enforce` runs, reads planted crates.

Exit codes: 0 printed the files, or the self-test passed, 1 a folder is not
there, or the self-test failed, 2 usage.
"""

from __future__ import annotations

import os
import re
import resource
import subprocess
import sys
import tempfile

MOD = re.compile(r"(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*;")
FOR_TESTS = re.compile(r"#\[cfg\((?:test|all\(\s*test\b[^\]]*)\)\]")
PATH = re.compile(r'#\[path\s*=\s*"([^"]+)"\]')


def rust_files(folder: str) -> list[str]:
    return [os.path.join(at, name) for at, _, names in os.walk(folder) for name in names if name.endswith(".rs")]


def declared(text: str) -> list[tuple[str, str]]:
    """Each `mod name;` of a file, with the attributes on it. One pass over the lines."""
    found: list[tuple[str, str]] = []
    attributes: list[str] = []
    depth = 0
    for line in text.splitlines():
        rest = line.strip()
        while depth or rest.startswith("#["):
            # An attribute, up to the bracket that closes it, on this line or a later one.
            if not depth:
                attributes.append("")
            end = len(rest)
            for at, char in enumerate(rest):
                depth += (char == "[") - (char == "]")
                if not depth and char == "]":
                    end = at + 1
                    break
            attributes[-1] += rest[:end]
            rest = rest[end:].lstrip()
            if depth:
                break
        if depth or not rest or rest.startswith("//"):
            continue
        name = MOD.match(rest)
        if name:
            found.append((name.group(1), "".join(attributes)))
        attributes = []
    return found


def source_root(folder: str) -> str:
    """The `src` a folder is in, where the `mod` that loads its files can be; the folder itself when it is in none."""
    parts = folder.strip("/").split("/")
    return "/".join(parts[: len(parts) - parts[::-1].index("src")]) if "src" in parts else folder


def built(source: str) -> set[str]:
    """The files under a crate's `src` that are built into gglib."""
    mods: dict[str, list[tuple[str, str]]] = {}
    for path in rust_files(source):
        with open(path, encoding="utf-8") as handle:
            mods[path] = declared(handle.read())
    named = {
        path: [(name, bool(FOR_TESTS.search(attributes)), PATH.search(attributes)) for name, attributes in found]
        for path, found in mods.items()
    }
    by_path = {
        os.path.normpath(os.path.join(os.path.dirname(path), given.group(1)))
        for path, found in named.items()
        for _, _, given in found
        if given
    }
    loads: dict[str, list[tuple[str, bool]]] = {}
    for path, found in named.items():
        here, base = os.path.split(path)
        beside = base in ("mod.rs", "lib.rs", "main.rs") or path in by_path or os.path.basename(here) == "bin"
        under = here if beside else os.path.join(here, base[: -len(".rs")])
        loads[path] = []
        for name, for_tests, given in found:
            if given:
                targets = [os.path.normpath(os.path.join(here, given.group(1)))]
            else:
                targets = [os.path.join(under, f"{name}.rs"), os.path.join(under, name, "mod.rs")]
            loads[path] += [(target, for_tests) for target in targets if target in mods]
    loaded = {target for found in loads.values() for target, _ in found}
    waiting = [
        path for path in mods if path not in loaded and not path.endswith("_tests.rs") and os.path.basename(path) != "tests.rs"
    ]
    shipped = set(waiting)
    while waiting:
        for target, for_tests in loads[waiting.pop()]:
            if not for_tests and target not in shipped:
                shipped.add(target)
                waiting.append(target)
    return shipped


def shipped(root: str, folders: list[str]) -> list[str]:
    """The files under the folders built into gglib, by their paths from `root`. Each crate is read once."""
    crates: dict[str, set[str]] = {}
    found: set[str] = set()
    for folder in folders:
        whole = os.path.normpath(os.path.join(root, folder))
        if not os.path.isdir(whole):
            raise FileNotFoundError(folder)
        source = os.path.normpath(os.path.join(root, source_root(folder)))
        if source not in crates:
            crates[source] = built(source)
        found |= {os.path.relpath(path, root) for path in crates[source] if path.startswith(whole + os.sep)}
    return sorted(found)


def self_test() -> list[str]:
    failures: list[str] = []

    def expect(name: str, files: dict[str, str], want: list[str]) -> None:
        with tempfile.TemporaryDirectory() as root:
            for path, text in files.items():
                whole = os.path.join(root, "src", path)
                os.makedirs(os.path.dirname(whole), exist_ok=True)
                with open(whole, "w", encoding="utf-8") as handle:
                    handle.write(text)
            got = [path[len("src/") :] for path in shipped(root, ["src"])]
        if got != sorted(want):
            failures.append(f"{name}: got {got}, not {sorted(want)}")

    expect(
        "test files, by name and by `mod`",
        {
            "lib.rs": "mod a;\n#[cfg(test)]\nmod fake;\n#[cfg(all(test, unix))]\n// why\npub(crate) mod only_unix;\n"
            '#[cfg(test)] #[path = "odd.rs"] mod by_path;\n#[cfg(all(\n    test,\n    unix\n))]\nmod long;\n#[cfg(unix)]\nmod unix;\n',
            "a.rs": "", "a_tests.rs": "", "tests.rs": "", "fake.rs": "mod inner;\n", "fake/inner.rs": "", "only_unix/mod.rs": "",
            "odd.rs": "mod beside;\n", "beside.rs": "", "long.rs": "", "unix.rs": "", "nobody.rs": "",
        },
        ["lib.rs", "a.rs", "unix.rs", "nobody.rs"],
    )
    expect(
        "a test module with the name of a shipped sibling",
        {"lib.rs": "mod client;\nmod health;\n", "client.rs": "#[cfg(test)]\nmod health;\n", "health.rs": "", "client/health.rs": ""},
        ["lib.rs", "client.rs", "health.rs"],
    )
    expect(
        "a file a test loads by `#[path]` that is also shipped",
        {"lib.rs": "mod shared;\nmod user;\n", "shared.rs": "mod deep;\n", "shared/deep.rs": "",
         "user.rs": '#[cfg(test)]\n#[path = "shared.rs"]\nmod copy;\n'},
        ["lib.rs", "shared.rs", "user.rs", "shared/deep.rs"],
    )

    # Comment lines that each hold `//` twice more are read in one pass. A
    # process of its own, so a reading that never ends fails here too.
    with tempfile.TemporaryDirectory() as root:
        os.mkdir(os.path.join(root, "src"))
        with open(os.path.join(root, "src", "lib.rs"), "w", encoding="utf-8") as handle:
            handle.write("/// see https://a.example/b // and http://c.example\n" * 200 + "fn main() {}\n")
        before = resource.getrusage(resource.RUSAGE_CHILDREN).ru_utime
        try:
            subprocess.run([sys.executable, os.path.abspath(__file__), root, "src"], check=True, stdout=subprocess.DEVNULL, timeout=20)
            took = resource.getrusage(resource.RUSAGE_CHILDREN).ru_utime - before
        except subprocess.TimeoutExpired:
            took = 20.0
        if took >= 1:
            failures.append(f"200 comment lines that hold `//` took {took:.1f} s to read, not under 1")
    return failures


def main() -> int:
    if sys.argv[1:] == ["--self-test"]:
        failures = self_test()
        for failure in failures:
            print(f"❌ self-test: {failure}")
        if not failures:
            print("✅ shipped_rust.py: the self-test passed")
        return 1 if failures else 0
    if len(sys.argv) < 3:
        print("usage: shipped_rust.py <root> <folder>... | --self-test", file=sys.stderr)
        return 2
    try:
        found = shipped(sys.argv[1], sys.argv[2:])
    except FileNotFoundError as err:
        print(f"there is no folder {err}", file=sys.stderr)
        return 1
    print("\n".join(found))
    return 0


if __name__ == "__main__":
    sys.exit(main())
