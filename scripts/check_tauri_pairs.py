#!/usr/bin/env python3
"""Each Tauri crate and its npm twin are on one minor.

Usage:
    ./scripts/check_tauri_pairs.py [<Cargo.lock> <package-lock.json>]
    ./scripts/check_tauri_pairs.py --self-test

`tauri build` refuses to run when the `tauri` crate and `@tauri-apps/api`, or
a `tauri-plugin-<x>` crate and `@tauri-apps/plugin-<x>`, differ in major or
minor. Only release.yml runs `tauri build`, after the tag, so a lockfile that
splits a pair passes every PR job and fails the release (mmogr/gglib#2359).
Both versions are in the lockfiles, so this check reads them and builds
nothing.

The pairs are `tauri` with `@tauri-apps/api`, and every
`@tauri-apps/plugin-<x>` in package-lock.json with the crate
`tauri-plugin-<x>`, when Cargo.lock holds one. A crate locked at several
versions is held to the pair at each of them. A patch may differ, as
`tauri build` allows.

A Cargo.lock without `tauri`, and a package-lock.json without
`@tauri-apps/api`, each fail the check: the desktop app needs both, so their
absence is a misreading, never a pass.

What it does NOT check: `@tauri-apps/cli`, which `tauri build` holds to no
crate (package.json keeps it on `tauri`'s minor), and an npm plugin with no
crate of its name, or a crate with no npm package, which `tauri build` does
not pair either.
"""

from __future__ import annotations

import json
import re
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
NPM_PREFIX = "node_modules/@tauri-apps/"


def crates(cargo_lock: str) -> dict[str, list[str]]:
    """Every version Cargo.lock holds of each crate named `tauri` or
    `tauri-plugin-<x>`."""
    found: dict[str, list[str]] = {}
    for package in tomllib.loads(cargo_lock).get("package", []):
        name = package.get("name", "")
        if name == "tauri" or name.startswith("tauri-plugin-"):
            found.setdefault(name, []).append(package["version"])
    return found


def packages(package_lock: str) -> dict[str, str]:
    """The version package-lock.json installs of `@tauri-apps/api` and of
    each `@tauri-apps/plugin-<x>`, under the name of the crate it pairs
    with."""
    found: dict[str, str] = {}
    for path, entry in json.loads(package_lock).get("packages", {}).items():
        if not path.startswith(NPM_PREFIX):
            continue
        name = path[len(NPM_PREFIX) :]
        if name == "api":
            found["tauri"] = entry["version"]
        elif name.startswith("plugin-"):
            found["tauri-" + name] = entry["version"]
    return found


def minor(version: str) -> str:
    """`2.12.7` as `2.12`."""
    match = re.match(r"(\d+)\.(\d+)\.", version)
    if not match:
        raise ValueError(f"{version} is not a version")
    return f"{match.group(1)}.{match.group(2)}"


def npm_name(crate: str) -> str:
    if crate == "tauri":
        return "@tauri-apps/api"
    return "@tauri-apps/" + crate[len("tauri-") :]


def check(cargo_lock: str, package_lock: str) -> tuple[list[str], list[str]]:
    """The pairs read, and what is wrong with them."""
    locked = crates(cargo_lock)
    installed = packages(package_lock)
    errors: list[str] = []
    read: list[str] = []
    if "tauri" not in locked:
        errors.append("Cargo.lock holds no `tauri` crate, so no pair was read")
    if "tauri" not in installed:
        errors.append("package-lock.json holds no `@tauri-apps/api`, so no pair was read")
    for crate in sorted(installed):
        for version in sorted(locked.get(crate, [])):
            pair = f"{crate} {version} and {npm_name(crate)} {installed[crate]}"
            read.append(pair)
            if minor(version) != minor(installed[crate]):
                errors.append(f"{pair} are on different minors")
    return read, errors


def run(cargo_lock: Path, package_lock: Path) -> int:
    read, errors = check(
        cargo_lock.read_text(encoding="utf-8"),
        package_lock.read_text(encoding="utf-8"),
    )
    if errors:
        for error in errors:
            print(f"✗ {error}")
        print(
            "  `tauri build` refuses a Tauri crate and its npm twin on different\n"
            "  minors, and only a release runs it. Move both halves in one PR:\n"
            "  CONTRIBUTING.md, \"Dependency updates\"."
        )
        return 1
    print(f"✓ Each Tauri crate and its npm twin are on one minor: {'; '.join(read)}")
    return 0


def cargo_fixture(*crate_versions: tuple[str, str]) -> str:
    return "version = 4\n" + "".join(
        f'\n[[package]]\nname = "{name}"\nversion = "{version}"\n'
        for name, version in crate_versions
    )


def npm_fixture(**versions: str) -> str:
    packages_ = {"": {"name": "gglib-gui"}}
    for name, version in versions.items():
        packages_[NPM_PREFIX + name.replace("_", "-")] = {"version": version}
    return json.dumps({"lockfileVersion": 3, "packages": packages_})


def self_test() -> int:
    together = cargo_fixture(
        ("serde", "1.0.0"),
        ("tauri", "2.12.7"),
        ("tauri-build", "2.7.6"),
        ("tauri-plugin-dialog", "2.8.4"),
        ("tauri-plugin-autostart", "2.7.0"),
    )
    cases = [
        # (what, Cargo.lock, package-lock.json, pairs read, errors)
        (
            "both pairs on one minor, patches apart",
            together,
            npm_fixture(api="2.12.5", plugin_dialog="2.8.4", cli="2.13.0"),
            2,
            [],
        ),
        (
            "the lockfiles of v0.41.2: both pairs split",
            together,
            npm_fixture(api="2.13.0", plugin_dialog="2.9.0", cli="2.13.0"),
            2,
            [
                "tauri 2.12.7 and @tauri-apps/api 2.13.0 are on different minors",
                "tauri-plugin-dialog 2.8.4 and @tauri-apps/plugin-dialog 2.9.0 are on different minors",
            ],
        ),
        (
            "the crate ahead of its package",
            cargo_fixture(("tauri", "2.13.0"), ("tauri-plugin-dialog", "2.8.4")),
            npm_fixture(api="2.12.5", plugin_dialog="2.8.4"),
            2,
            ["tauri 2.13.0 and @tauri-apps/api 2.12.5 are on different minors"],
        ),
        (
            "a major apart with the same minor",
            cargo_fixture(("tauri", "3.12.0")),
            npm_fixture(api="2.12.5"),
            1,
            ["tauri 3.12.0 and @tauri-apps/api 2.12.5 are on different minors"],
        ),
        (
            "a crate locked twice, one copy off the pair",
            cargo_fixture(("tauri", "2.12.7"), ("tauri", "2.11.0")),
            npm_fixture(api="2.12.5"),
            2,
            ["tauri 2.11.0 and @tauri-apps/api 2.12.5 are on different minors"],
        ),
        (
            "an npm plugin with no crate, and a crate with no package, pair with nothing",
            together,
            npm_fixture(api="2.12.0", plugin_shell="2.0.0"),
            1,
            [],
        ),
        (
            "no tauri crate",
            cargo_fixture(("serde", "1.0.0")),
            npm_fixture(api="2.12.5"),
            0,
            ["Cargo.lock holds no `tauri` crate, so no pair was read"],
        ),
        (
            "no @tauri-apps/api",
            together,
            npm_fixture(plugin_dialog="2.8.4"),
            1,
            ["package-lock.json holds no `@tauri-apps/api`, so no pair was read"],
        ),
    ]
    failed = 0
    for what, cargo_lock, package_lock, pairs, errors in cases:
        read, found = check(cargo_lock, package_lock)
        if len(read) != pairs or found != errors:
            failed += 1
            print(f"✗ {what}: read {len(read)} pairs, wanted {pairs}; errors {found}, wanted {errors}")
    if failed:
        return 1
    print(f"✓ check_tauri_pairs.py: {len(cases)} planted lockfile pairs read as expected")
    return 0


def main() -> int:
    args = sys.argv[1:]
    if args == ["--self-test"]:
        return self_test()
    if not args:
        return run(ROOT / "Cargo.lock", ROOT / "package-lock.json")
    if len(args) == 2:
        return run(Path(args[0]), Path(args[1]))
    print(__doc__.split("\n\n")[1], file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main())
