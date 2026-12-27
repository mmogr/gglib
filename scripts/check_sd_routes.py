#!/usr/bin/env python3
"""Every route gglib asks sd-server is one the pinned sd-server holds.

Usage: ./scripts/check_sd_routes.py [--asked | --self-test]

The routes gglib asks are the paths in the URLs that the files of
crates/gglib-runtime/src/sd/server/ build, tests left out; the routes the
pinned server holds are contracts/upstream/sd/routes.txt, recorded from its
Linux binary by scripts/record_routes.sh. A parameter in the list, `{id}`,
stands for any one segment. A route that is not there fails, so a bump whose
server dropped or renamed one is red before anything is drawn with it.
llama-server's routes are asked from several crates and are not held yet
(#2441).

A URL is read from a string that starts with a server's address
(`http://127.0.0.1:{port}/…`, or any one placeholder: `{base_url}/…`, `{}/…`) or with the path itself, outside
comments. One put together in another way is not seen. No route found at all
fails, so a client that moved does not pass unread.

`--asked` prints the routes, one a line, each parameter as `{id}`;
scripts/engine_pin_overlaps.sh reads them to say in bold that a route gglib
asks went. The self-test runs before each check, on planted files, and
`--self-test` runs it alone. `make enforce` runs the check.

Exit codes: 0 pass, 1 a route is not in the list, there is no list, or the
self-test failed, 2 usage.
"""

from __future__ import annotations

import os
import re
import sys
import tempfile

from shipped_rust import shipped

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CLIENT = "crates/gglib-runtime/src/sd/server"
LIST = "contracts/upstream/sd/routes.txt"
URL = re.compile(r'"(?:https?://[^"/]+|\{[^{}]*\})?(/[a-z][^"?\s]*)["?]')
PARAMETER = re.compile(r"\{[^{}/]*\}")


def asked(root: str) -> dict[str, str]:
    """Each route the client asks, by the file that asks it first."""
    found: dict[str, str] = {}
    for path in shipped(root, [CLIENT]):
        with open(os.path.join(root, path), encoding="utf-8") as handle:
            code = [line for line in handle if not line.lstrip().startswith("//")]
        for route in URL.findall("".join(code)):
            found.setdefault(PARAMETER.sub("{id}", route), path)
    return found


def holds(listed: str, route: str) -> bool:
    """Whether a route of the list is `route`, a parameter in the list standing for any one segment."""
    ours, theirs = route.split("/"), listed.split("/")
    return len(ours) == len(theirs) and all(b == a or (PARAMETER.fullmatch(b) and a) for a, b in zip(ours, theirs))


def problems(root: str) -> list[str]:
    routes = asked(root)
    if not routes:
        return [f"no route was found in {CLIENT}: nothing was checked"]
    try:
        with open(os.path.join(root, LIST), encoding="utf-8") as handle:
            listed = handle.read().split()
    except FileNotFoundError:
        listed = []
    if not listed:
        return [
            f"{LIST} is not there or is empty. It is recorded from the pinned engine's Linux build: take it, and llama's, "
            "from the `upstream-recordings` artifact of CI's `CLI Check (x86_64-unknown-linux-gnu)` job on this branch, "
            "and commit both"
        ]
    return [
        f"{path} asks sd-server for {route}, which the pinned sd-server does not hold ({LIST})"
        for route, path in sorted(routes.items())
        if not any(holds(line, route) for line in listed)
    ]


def self_test() -> list[str]:
    failures: list[str] = []

    def expect(name: str, got: object, want: object) -> None:
        if got != want:
            failures.append(f"{name}: got {got}, not {want}")

    with tempfile.TemporaryDirectory() as root:

        def plant(path: str, text: str) -> None:
            whole = os.path.join(root, path)
            os.makedirs(os.path.dirname(whole), exist_ok=True)
            with open(whole, "w", encoding="utf-8") as handle:
                handle.write(text)

        plant(f"{CLIENT}/mod.rs", '#[cfg(test)]\npub(crate) mod fake_server;\nmod client;\n')
        plant(f"{CLIENT}/fake_server.rs", '("GET", "/v1/fake") => {}\n')
        plant(f"{CLIENT}/client_tests.rs", 'let url = format!("{base}/v1/tests");\n')
        plant(f"{CLIENT}/client.rs", "")
        expect("no route found", problems(root), [f"no route was found in {CLIENT}: nothing was checked"])
        plant(
            f"{CLIENT}/client.rs",
            '/// `GET "/v1/comment"`\n'
            'client.post(format!("{base_url}/v1/draw"))\n'
            'let url = format!("http://127.0.0.1:{port}/v1/caps?all=1");\n'
            'client.get(format!("{base_url}/v1/jobs/{job}/cancel"))\n'
            'const HEALTH: &str = "/v1/models";\n',
        )
        expect("the routes asked", sorted(asked(root)), ["/v1/caps", "/v1/draw", "/v1/jobs/{id}/cancel", "/v1/models"])
        for form in ("{}", "{0}", "{base2}", "{self.base}", "http://{}:{}", "https://[::1]:{port}"):
            plant(f"{CLIENT}/forms.rs", f'client.get(format!("{form}/v1/nope", base))\n')
            expect(f"a URL that starts with {form}", "/v1/nope" in asked(root), True)
        plant(f"{CLIENT}/forms.rs", "")
        expect("no list", [LIST in line and "upstream-recordings" in line for line in problems(root)], [True])
        plant(LIST, "")
        expect("an empty list", len(problems(root)), 1)
        good = "/v1/caps\n/v1/draw\n/v1/jobs/{id}/cancel\n/v1/models\n"
        plant(LIST, good)
        expect("every route there", problems(root), [])
        for gone, left in (("/v1/draw", "/v1/draw/"), ("/v1/jobs/{id}/cancel", "/v1/jobs/{id}\n/v1/jobs/"), ("/v1/caps", "/v1/{name}/caps")):
            plant(LIST, good.replace(gone, left))
            expect(f"{gone} not there", [f" {gone}, " in line for line in problems(root)], [True])
    expect("a parameter is one segment", (holds("/a/{id}", "/a/b"), holds("/a/{id}", "/a/b/c"), holds("/a/{id}", "/a/")), (True, False, False))
    expect("a parameter gglib sends is not any route", holds("/a/b", "/a/{id}"), False)
    return failures


def main() -> int:
    if sys.argv[1:] not in ([], ["--asked"], ["--self-test"]):
        print("usage: check_sd_routes.py [--asked | --self-test]", file=sys.stderr)
        return 2
    if sys.argv[1:] == ["--asked"]:
        print("\n".join(sorted(asked(REPO))))
        return 0
    failures = self_test()
    for failure in failures:
        print(f"❌ self-test: {failure}")
    if failures or sys.argv[1:]:
        if not failures:
            print("✅ check_sd_routes.py: the self-test passed")
        return 1 if failures else 0
    found = problems(REPO)
    for problem in found:
        print(f"::error title=an sd-server route gglib asks is not held::{problem}.")
    if not found:
        print(f"Each of the {len(asked(REPO))} routes gglib asks sd-server is in {LIST}.")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
