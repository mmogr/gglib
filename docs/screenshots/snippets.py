#!/usr/bin/env python3
"""Record the CLI reference's output blocks, and splice them into its pages.

Usage: python3 snippets.py [name...]
       python3 snippets.py --splice
       python3 snippets.py --check [--max-age-days N]

Each steps/cli/<name>.json is a record.py script that runs one command
against the demo copy (./demo.sh builds it; see README.md). For each one,
record.py records it, render.mjs --text writes what the terminal showed to
../cli/snippets/<name>.txt, and that text is spliced into every page under
../cli/ between

    <!-- snippet: <name> -->
    <!-- /snippet -->

as a ```console block. Names on the command line limit the recording to
those snippets; the splice always covers every page.

A recording is of one day and one gglib, and it does not change when gglib
does. So each one is dated: ../cli/snippets/recorded.json holds, for every
snippet, the gglib that printed it and the day, and the splice writes what
that file says between

    <!-- recorded -->
    <!-- /recorded -->

in ../cli/README.md, where a reader sees how old the blocks are.

The gglib recorded is the demo copy's own, first on PATH. Another gglib on
PATH is hidden, its folder stood in for by a folder in the copy that links
to everything else in it, so `config paths` lists what the copy has and no
other tool is lost. Every GGLIB_ variable is dropped from the environment,
and nothing is recorded unless that gglib says its data, engines and models
are under the copy's home: a recording writes.

A steps file may name a value another recording printed, as
<<run-start:run-[0-9a-f]+>>: the first match of that pattern in
run-start's text. That snippet is recorded in the same pass, first, asked
for or not, and when it fails the one that needs it is not recorded.

Renames are applied, as the pictures rename this machine's user: the demo
copy's home and this machine's become /Users/mmogr, and the copy's daemon
port 9907, proxy port 9908 and llama base port 9600 are shown as the ports a
default install has, 9887, 8080 and 9300.

A recording that times out, or that render.mjs refuses, is named at the
end, and the others still run and are spliced. --splice records nothing and splices the .txt files
already there, after a page's prose has been edited. --check writes nothing
and exits 1 when a page's block or the dated sentence differs from what
snippets/ holds, ../cli/README.md has no place for that sentence, a marker
names a snippet with no .txt, a .txt is used by no page or has no steps
file, a .txt and recorded.json disagree about which snippets there are, or
a recording's day is not a date. With --max-age-days it also exits 1 when
the oldest recording is older than that, which is how a release learns that
the pages show an old gglib.
"""

import argparse
import datetime
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
STEPS = HERE / "steps" / "cli"
CLI = HERE.parent / "cli"
SNIPPETS = CLI / "snippets"
STAMPS = SNIPPETS / "recorded.json"
MARKER = re.compile(r"(<!-- snippet: (\S+) -->\n)(.*?)(<!-- /snippet -->)", re.S)
RECORDED = re.compile(r"(<!-- recorded -->\n)(.*?)(<!-- /recorded -->)", re.S)
FROM = re.compile(r"<<([\w-]+):(.+?)>>")
HOME = os.path.expanduser("~")
DEMO = f"{HOME}/.local/share/gglib-demo"
DEMO_HOME = f"{DEMO}/home"
DEMO_BIN = f"{DEMO_HOME}/.cargo/bin"
# Where the folders that stand in for PATH entries are kept: in the copy, so
# a daemon a recording started still finds them after the recording.
STAND_INS = Path(DEMO) / "path"
RENAMES = [
    f"{DEMO_HOME}=/Users/mmogr",
    f"{HOME}=/Users/mmogr",
    # The machine that records keeps its own gglib up on 9887, 8080 and 9300,
    # so the demo copy's daemon is on 9907 and it stores proxy port 9908 and
    # llama base port 9600; the pages show the ports a default install has.
    # Each pair is anchored on the text around the number, so a figure that
    # holds the same digits is left alone.
    "127.0.0.1:9907=127.0.0.1:9887",
    "daemon_port = 9907=>daemon_port = 9887",
    "127.0.0.1:9908=127.0.0.1:8080",
    "--port 9908=--port 8080",
    "at port 9908=at port 8080",
    "proxy-port               9908=proxy-port               8080",
    "llama-base-port          9600=llama-base-port          9300",
    "yes (port 9600)=yes (port 9300)",
]
# Recorded last, in this order: they show what the copy has done, so they
# come after the snippets that load a model and ask it something.
LATE = ["benchmark-compare", "up-again", "proxy-trips", "daemon-status"]
# What the copy's gglib must say is under the copy's home before a
# recording, which writes, is allowed to start.
UNDER_HOME = ["data_root", "resource_root", "models_dir"]


def demo_env():
    """The environment of a recording: the copy's gglib and no other on PATH,
    and no GGLIB_ variable, since one that names a folder would win over the
    copy's home.

    A PATH folder that holds another gglib is stood in for by a folder under
    STAND_INS linking to everything in it but that gglib, so the tools beside
    it (a Homebrew node, say) are still found.
    """
    shutil.rmtree(STAND_INS, ignore_errors=True)
    path = [DEMO_BIN]
    for i, entry in enumerate(d for d in os.environ.get("PATH", "").split(os.pathsep) if d):
        folder = Path(entry).resolve()
        if not (folder / "gglib").exists() or folder == Path(DEMO_BIN).resolve():
            path.append(entry)
            continue
        stand_in = STAND_INS / str(i)
        stand_in.mkdir(parents=True)
        for tool in folder.iterdir():
            if tool.name != "gglib":
                (stand_in / tool.name).symlink_to(tool)
        path.append(str(stand_in))
    env = {k: v for k, v in os.environ.items() if not k.startswith("GGLIB_")}
    env["PATH"] = os.pathsep.join(dict.fromkeys(path))
    return env


def outside_home(env):
    """Each folder the copy's gglib names that is not under the copy's home."""
    env = dict(env, HOME=DEMO_HOME, GGLIB_DAEMON_PORT="9907")
    out = subprocess.run(["gglib", "config", "paths"], env=env, capture_output=True, text=True).stdout
    said = dict(line.split(" = ", 1) for line in out.splitlines() if " = " in line)
    return [f"{key} = {said.get(key, '')!r}" for key in UNDER_HOME if not said.get(key, "").startswith(DEMO_HOME + "/")]


def gglib_version(env):
    """What the gglib a recording runs calls itself: `0.42.0 (abc123)`."""
    out = subprocess.run(["gglib", "--version"], env=env, capture_output=True, text=True, check=True).stdout
    return out.strip().removeprefix("gglib ").strip()


def sources(name):
    """The snippets `name`'s steps file takes a value from."""
    return [source for source, _ in FROM.findall((STEPS / f"{name}.json").read_text())]


def ordered(names):
    """`names` and every snippet one of them takes a value from, with LATE
    last and each after the ones it takes a value from."""
    wanted = set()

    def want(name):
        if name in wanted:
            return
        if not (STEPS / f"{name}.json").exists():
            sys.exit(f"no {STEPS / f'{name}.json'}")
        wanted.add(name)
        for source in sources(name):
            want(source)

    for name in names:
        want(name)
    out = []
    placing = []

    def place(name):
        if name in out:
            return
        if name in placing:
            sys.exit(f"steps files take values from each other in a circle: {' -> '.join([*placing, name])}")
        placing.append(name)
        for source in sources(name):
            place(source)
        placing.pop()
        out.append(name)

    for name in sorted(wanted, key=lambda n: (LATE.index(n) if n in LATE else -1, n)):
        place(name)
    return out


def filled(name):
    """The steps file's text, with each <<snippet:pattern>> replaced; None,
    and why on stderr, when a recording it takes a value from holds none."""
    missing = []

    def value(match):
        source, pattern = match.group(1), match.group(2)
        txt = SNIPPETS / f"{source}.txt"
        found = re.search(pattern, txt.read_text()) if txt.exists() else None
        if not found:
            missing.append(f"{name} takes a value from {source}, and {txt} holds no {pattern!r}")
            return ""
        return found.group(0)

    text = FROM.sub(value, (STEPS / f"{name}.json").read_text())
    for line in missing:
        print(line, file=sys.stderr)
    return None if missing else text


def read_stamps():
    """recorded.json: for each snippet, a `gglib` and a `date`."""
    stamps = json.loads(STAMPS.read_text()) if STAMPS.exists() else {}
    if not isinstance(stamps, dict) or not all(isinstance(s, dict) for s in stamps.values()):
        sys.exit(f"{STAMPS} wants an object holding, for each snippet, an object with a gglib and a date")
    return stamps


def record(names):
    """Record `names`; the ones that were not recorded."""
    names = ordered(names)
    if not (Path(DEMO_BIN) / "gglib").exists():
        sys.exit(f"no demo copy at {DEMO_HOME}: ./demo.sh builds it")
    SNIPPETS.mkdir(parents=True, exist_ok=True)
    failed = []
    with tempfile.TemporaryDirectory(prefix="gglib-snippets-") as tmp:
        env = demo_env()
        # A recording writes: `mcp add`, `chat` and `up` all do. Not to a
        # library of the person recording.
        outside = outside_home(env)
        if outside:
            sys.exit(f"the copy's gglib has {', '.join(outside)}, not under {DEMO_HOME}: stopping")
        stamp = {"gglib": gglib_version(env), "date": datetime.date.today().isoformat()}
        stamps = read_stamps()
        for name in names:
            # The value would be the one an older recording printed.
            if any(source in failed for source in sources(name)):
                failed.append(name)
                continue
            text = filled(name)
            if text is None:
                failed.append(name)
                continue
            steps = Path(tmp) / f"{name}.json"
            steps.write_text(text)
            cast = Path(tmp) / f"{name}.cast"
            if subprocess.run([sys.executable, HERE / "record.py", steps, cast], cwd=HERE, env=env).returncode:
                failed.append(name)
                continue
            # Rendered beside the page's text and moved in when it succeeds:
            # render.mjs refuses a recording that shows this machine.
            out = Path(tmp) / f"{name}.txt"
            render = ["node", HERE / "render.mjs", cast, "--text", out]
            for pair in RENAMES:
                render += ["--rename", pair]
            if subprocess.run(render, cwd=HERE).returncode or not out.exists():
                failed.append(name)
                continue
            shutil.copyfile(out, SNIPPETS / f"{name}.txt")
            stamps[name] = stamp
            STAMPS.write_text(json.dumps(stamps, indent=1, sort_keys=True) + "\n")
    return failed


def day(stamp):
    """A stamp's day as a date, or None when it is not `YYYY-MM-DD`."""
    text = stamp.get("date") if isinstance(stamp, dict) else None
    if not isinstance(text, str) or not re.fullmatch(r"\d{4}-\d{2}-\d{2}", text):
        return None
    try:
        return datetime.date.fromisoformat(text)
    except ValueError:
        return None


def dated(stamps):
    """The sentence that says which gglib the blocks show, and from when."""
    if not stamps:
        return "No block on these pages has been recorded.\n"
    days = sorted({str(s.get("date")) for s in stamps.values()})
    gglibs = sorted({str(s.get("gglib")) for s in stamps.values()})
    when = f"on {days[0]}" if len(days) == 1 else f"between {days[0]} and {days[-1]}"
    if len(gglibs) == 1:
        return f"The blocks on these pages were recorded {when}, with gglib {gglibs[0]}.\n"
    return (
        f"The blocks on these pages were recorded {when}, with {len(gglibs)} versions of gglib; "
        "[`snippets/recorded.json`](snippets/recorded.json) has the day and the gglib of each.\n"
    )


def spliced(page, page_text, used, stamps):
    def block(match):
        name = match.group(2)
        used.add(name)
        txt = SNIPPETS / f"{name}.txt"
        if not txt.exists():
            sys.exit(f"a page names snippet {name!r}, and there is no {txt}")
        return f"{match.group(1)}```console\n{txt.read_text()}```\n{match.group(4)}"

    text = MARKER.sub(block, page_text)
    if page.name == "README.md":
        text = RECORDED.sub(lambda m: f"{m.group(1)}{dated(stamps)}{m.group(3)}", text)
    return text


def splice(check, max_age_days):
    used = set()
    stale = []
    stamps = read_stamps()
    if not (CLI / "README.md").exists():
        sys.exit(f"no {CLI / 'README.md'}, which holds the sentence that dates the recordings")
    for page in sorted(CLI.glob("*.md")):
        before = page.read_text()
        after = spliced(page, before, used, stamps)
        if after != before:
            if check:
                stale.append(page)
            else:
                page.write_text(after)
                print(f"spliced {page.relative_to(CLI.parent)}")
    problems = [f"{page.relative_to(CLI.parent)} differs from its snippets" for page in stale]
    places = len(RECORDED.findall((CLI / "README.md").read_text()))
    if places != 1:
        problems.append(
            f"cli/README.md has {places} places for the sentence that dates the recordings "
            "(<!-- recorded --> to <!-- /recorded -->), and wants one"
        )
    have = {p.stem for p in SNIPPETS.glob("*.txt")}
    problems += [f"snippets/{name}.txt is used by no page" for name in sorted(have - used)]
    problems += [
        f"snippets/{name}.txt has no steps/cli/{name}.json, so it cannot be recorded again"
        for name in sorted(have)
        if not (STEPS / f"{name}.json").exists()
    ]
    problems += [f"snippets/{name}.txt has no entry in recorded.json" for name in sorted(have - set(stamps))]
    problems += [f"recorded.json names {name}, and there is no snippets/{name}.txt" for name in sorted(set(stamps) - have)]
    undated = sorted(name for name, stamp in stamps.items() if day(stamp) is None or not stamp.get("gglib"))
    problems += [f"recorded.json's entry for {name} wants a gglib and a date as YYYY-MM-DD" for name in undated]
    if max_age_days is not None and stamps and not undated:
        name, oldest = min(stamps.items(), key=lambda item: day(item[1]))
        age = (datetime.date.today() - day(oldest)).days
        if age > max_age_days:
            problems.append(
                f"the CLI pages' output blocks were recorded {age} days ago ({name} on {oldest['date']}, with gglib "
                f"{oldest['gglib']}); the limit is {max_age_days}. Record them again: "
                'docs/screenshots/README.md, "CLI snippets" (./demo.sh, then python3 snippets.py)'
            )
    for problem in problems:
        print(problem, file=sys.stderr)
    if check and problems:
        sys.exit(1)


def main(argv):
    parser = argparse.ArgumentParser(usage=__doc__)
    parser.add_argument("--splice", action="store_true")
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--max-age-days", type=int)
    parser.add_argument("names", nargs="*")
    args = parser.parse_args(argv)
    if (args.splice and args.check) or (args.max_age_days is not None and not args.check):
        parser.error("--splice or --check, and --max-age-days only with --check")
    if (args.splice or args.check) and args.names:
        parser.error("names limit a recording; --splice and --check cover every page")
    failed = []
    if not (args.splice or args.check):
        failed = record(args.names or sorted(p.stem for p in STEPS.glob("*.json")))
    splice(args.check, args.max_age_days)
    if failed:
        sys.exit(f"not recorded: {' '.join(failed)}")


if __name__ == "__main__":
    main(sys.argv[1:])
