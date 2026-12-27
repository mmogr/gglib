"""What the candidate can do that the engine before it could not: its new flags and routes.

A flag is read from `--help`. A route is read from the server binary itself,
or the library beside it that holds the server's code, which has each path it
answers as text; only the difference between the two engines is kept, so what
both hold drops out. A path short enough for the compiler to keep in code, not
as text, is not found this way.
"""

from __future__ import annotations

import http.client
import os
import re

from .common import LIMITS, Refusal, run, script
from .pull import flags_in

# A whole C string that reads as a URL path: a lower-case first segment of
# three characters or more, or a version such as `v1`, and no folder every
# system has at its root. sd-server writes a parameter as a group of a regular
# expression, `([A-Za-z0-9_\-]+)`, which is kept as `{id}`.
GROUP = rb"\([^()/\x00]{1,40}\)"
SEGMENT = rb"(?:[a-z][a-z0-9_.-]*|\{[a-z_]+\}|:[a-z_]+|" + GROUP + rb")"
ROUTE = re.compile(
    rb"(?<=\x00)/(?!(?:bin|dev|etc|home|lib|lib64|mnt|opt|proc|root|run|sbin|sys|tmp|usr|var)[/\x00])"
    rb"(?:[a-z][a-z0-9_.-]{2,}|v[0-9])(?:/" + SEGMENT + rb")*/?(?=\x00)"
)

NOT_ASKED = "not asked"
REFUSED = ("401", "403")
# What a route that takes only a POST answers a GET, on or off.
UNTOLD = ("404", "405")
CANNOT_TELL = "a GET cannot tell whether a route that takes only a POST is on"


# The library llama-server's code is in: `libllama-server-impl.dylib`, `.so` or `llama-server-impl.dll`.
SERVER_LIBRARY = re.compile(r"server.*\.(?:dylib|dll|so)(?:\.|$)")


def routes_in(binary: str) -> set[str]:
    """The URL paths a server holds, in its binary and in the libraries beside it that are the server's."""
    folder = os.path.dirname(binary)
    paths = [binary, *(os.path.join(folder, name) for name in os.listdir(folder) if SERVER_LIBRARY.search(name))]
    found: set[str] = set()
    for path in paths:
        with open(path, "rb") as handle:
            found |= {re.sub(GROUP, b"{id}", route).decode("ascii") for route in ROUTE.findall(handle.read())}
    return found


def list_routes(binary: str) -> None:
    """Print the routes of a server, one a line and sorted: what contracts/upstream/<engine>/routes.txt holds."""
    try:
        found = routes_in(binary)
    except OSError as err:
        raise Refusal(f"{binary} could not be read: {err.strerror}") from err
    if not found:
        raise Refusal(f"{binary} holds no route, so it is not a server gglib starts, or this cannot read it")
    print("\n".join(sorted(found)))


def help_flags(binary: str) -> set[str]:
    found = flags_in(run([binary, "--help"], LIMITS["short"])[1])
    if not found:
        raise Refusal(f"{binary} --help lists no flag")
    return found


def between(old: str, new: str) -> dict[str, set[str]]:
    """What the binary `new` gained and lost against `old`."""
    old_flags, new_flags = help_flags(old), help_flags(new)
    old_routes, new_routes = routes_in(old), routes_in(new)
    return {
        "flags": new_flags - old_flags,
        "flags_gone": old_flags - new_flags,
        "routes": new_routes - old_routes,
        "routes_gone": old_routes - new_routes,
    }


def rows_for(engine: str, candidate: str, names: list[str]) -> dict[str, str]:
    """The row of contracts/upstream/overlaps.json each name belongs to, or an empty string.

    scripts/engine_pin_overlaps.sh matches them. When it cannot, every name's
    row is `unread`, so each is asked about on its own.
    """
    if not names:
        return {}
    try:
        code, out = run([script("engine_pin_overlaps.sh"), "match", engine, candidate, *names], LIMITS["short"])
    except Refusal:
        code, out = 1, ""
    if code != 0:
        return {name: "unread" for name in names}
    found = dict(line.split("\t", 1) for line in out.splitlines() if "\t" in line)
    return {name: found.get(name, "unread") for name in names}


def ask_route(port: int, route: str) -> str:
    """What the server on `port` answers one GET of `route`: a status, or why there is none."""
    if "{" in route or ":" in route:
        return NOT_ASKED
    connection = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
    try:
        connection.request("GET", route)
        return str(connection.getresponse().status)
    except (OSError, http.client.HTTPException) as err:
        return f"no answer ({type(err).__name__})"
    finally:
        connection.close()


def listed(engine: str, candidate: str, flags: set[str], routes: set[str], answers: dict[str, str]) -> list[dict]:
    """Every addition as the report and the approval read it, flags first."""
    names = sorted(flags) + sorted(routes)
    rows = rows_for(engine, candidate, names)
    return [
        {"name": name, "row": rows[name], "get": answers.get(name, NOT_ASKED) if name in routes else None} for name in names
    ]


def does_nothing(addition: dict) -> bool:
    """Whether an addition matches nothing gglib does and is off under gglib's flags.

    A new flag gglib does not pass is off, unless its name turns something off
    that is then on. A route is off only when its GET was refused.
    """
    if addition["row"]:
        return False
    if addition["get"] is None:
        return not addition["name"].startswith(("--no-", "--disable-"))
    return addition["get"] in REFUSED
