#!/usr/bin/env python3
"""Try the engine a pin pull request proposes, on this machine, and approve it.

Usage:
    ./scripts/engine_trial.py run PR [--models "4 5"]   # try the candidate
    ./scripts/engine_trial.py approve PR                # say on the pull request that it works
    ./scripts/engine_trial.py approve PR --print        # print that comment; ask and post nothing
    ./scripts/engine_trial.py revert PR                 # put back what was installed before
    ./scripts/engine_trial.py rehearse llama|sd [--models …]  # every check, the installed engine on both sides
    ./scripts/engine_trial.py routes <server program>   # print the routes a server holds
    ./scripts/engine_trial.py --self-test

A pin pull request moves the release of llama.cpp or stable-diffusion.cpp
that gglib installs. CI proves the candidate starts and takes gglib's flags.
It cannot use it: load a real model on a real GPU, answer, draw. `run` is that
step, on the owner's machine, with the `gglib` on PATH and the owner's own
models and database.

`run` takes these steps, and says each on one line:

1. It looks, and changes nothing: the pull request's red checks and which of
   them a bump not yet tried is expected to fail, the files it changes that
   the trial does not use, the models, which of them it unloads, the free
   disk, an unfinished trial. For llama.cpp, that gglib's endpoint is on.
2. It copies the installed engine, and reads the copy back.
3. It checks the installed engine.
4. It installs the candidate, with the override CONTRIBUTING gives for trying
   a release (`GGLIB_LLAMA_RELEASE=<tag> gglib config llama install --force`,
   or `GGLIB_SD_RELEASE` and `sd`), set on that one command and nowhere else.
5. It makes the same checks on the candidate.
6. It lists the flags and routes the candidate added, asks each new route one
   GET on the server gglib started, and matches each addition against
   contracts/upstream/overlaps.json. What the pull request's recordings of
   the Linux engine gained (help.txt, routes.txt) is listed too.
7. It writes the report, with the speeds or the pairs of pictures, and
   recommends.

Everything is kept in engine-trial/<PR>/ in gglib's data folder: state.json,
saved/ (the old engine), old/, new/, pairs/, run.log and report.md. A run that
fails or is interrupted after step 2 puts the old engine back; so does one
whose candidate fails a check, once its report is written. A candidate that
passes stays installed.

A check that fails on the candidate blocks the approval. Of llama.cpp, for one
chat model (the settings' default, else one that is loaded, else the smallest)
or for each that `--models` names:

* a plain question asked with `gglib q`, answered right, with no thinking left
  in the answer;
* a question whose answer is in a file, with gglib's tool that reads files;
* a streamed request through gglib's endpoint that offers a function: the call
  comes back as a call of it with JSON arguments, and the text beside it holds
  no thinking and no call;
* one turn of `gglib chat`, whose reply gglib saves whole.

Shown, and not blocking: the seconds to the first answer from nothing loaded
and to the first streamed token, and the tokens a second, old against new. A
candidate more than 20% slower by the last is pointed out. The endpoint's key,
when it asks for one, is held in memory and kept out of every file and line.

Of stable-diffusion.cpp, for one image model of each family that has its files
(one that is loaded, else the smallest on disk; where a family has more than
one, step 1 lists them and asks which, and takes its own with no terminal to
ask on) or for each that `--models` names:

* four fixed-seed draws, each a whole PNG of the size asked for that holds the
  picture and nothing else;
* a draw stopped after its third step, which exits as stopped, and a draw
  after it;
* a picture drawn in a chat, which gglib saves;
* no folder left in the engine's working directory or the home folder.

Shown, and not blocking: how the pictures differ, old against new; whether one
seed draws one picture twice; a draw more than 1.5 times slower; what each
engine does at startup with a model file cut short.

A check that fails on the old engine alone does not block either, except its
first answer or draw: without that there is nothing to compare with.

`approve` refuses without a finished run that passed, when the pull request
proposes another release, and when the installed engine is not the candidate.
It shows what changed on the pull request since the run, asks what to do about
each addition, and for the release to be typed. For stable-diffusion.cpp it
first opens the pairs and asks whether they look right. The questions are asked
on a terminal, and refused where there is none: approving is a person's act,
not a script's. It then posts a `/tried <engine> <release>` comment from the
owner's account, which names the commit approved and the decisions. The Engine
trial workflow hears only the owner, and records the trial on the pull
request's branch (scripts/record_trial.sh); that record is what lets the bump
merge. When
llama.cpp gained flags, `approve` also prints, and does not post, an `/approve`
line made of the decisions, for the case where the `ADR criterion moved` check
is red on `help_diff.options`.

`routes` prints the URL paths a server program and the libraries beside it hold,
one a line and sorted, by the reading step 6 makes. It starts nothing.
scripts/record_routes.sh keeps what it prints of the pinned engines' Linux
builds in contracts/upstream/<engine>/routes.txt.

`--self-test` drives all of this against a planted gglib, engine and GitHub in
a scratch folder, and holds the comment to
scripts/fixtures/engine-trial-comment.txt, the sample record_trial.sh's own
self-test reads, so the two cannot drift.

The parts are in scripts/engine_trial/.

Exit codes:
    0  done, or the self-test passed
    1  refused, stopped, or the candidate failed a check (the reason is
       printed), or the self-test failed
    2  the arguments were refused
"""

from __future__ import annotations

import argparse
import sys

# The package beside this file: a folder that is a package is imported before
# a module of the same name.
from engine_trial.additions import list_routes
from engine_trial.approval import approve
from engine_trial.common import ENGINES, Refusal
from engine_trial.runner import revert, start
from engine_trial.selftest import self_test


def main() -> int:
    # What this prints and what the commands it runs print share the terminal, in order.
    sys.stdout.reconfigure(line_buffering=True)
    if sys.argv[1:] == ["--self-test"]:
        return 0 if self_test() else 1
    parser = argparse.ArgumentParser(description=(__doc__ or "").split("\n\n", 1)[0])
    commands = parser.add_subparsers(dest="command", required=True)
    for name, about in (
        ("run", "check the installed engine and the candidate, and report"),
        ("rehearse", "every check with the installed engine on both sides; installs and posts nothing"),
        ("approve", "say on the pull request that it works"),
        ("revert", "put back what was installed before"),
    ):
        command = commands.add_parser(name, help=about)
        if name == "rehearse":
            command.add_argument("engine", choices=sorted(ENGINES), help="the engine to rehearse a trial of")
        else:
            command.add_argument("pr", type=int, help="the pin pull request's number")
        if name in ("run", "rehearse"):
            command.add_argument("--models", default="", help="ids of the models to check: chat models for llama.cpp, image models for stable-diffusion.cpp")
        if name == "approve":
            command.add_argument("--print", action="store_true", dest="print_only", help="print the comment; ask and post nothing")
    routes = commands.add_parser("routes", help="print the routes a server program holds; starts nothing")
    routes.add_argument("server", help="the path of a llama-server or an sd-server")
    args = parser.parse_args()
    try:
        if args.command == "run":
            return start(args.pr, None, args.models)
        if args.command == "rehearse":
            return start(None, args.engine, args.models)
        if args.command == "approve":
            return approve(args.pr, args.print_only)
        if args.command == "routes":
            list_routes(args.server)
            return 0
        return revert(args.pr)
    except Refusal as refusal:
        print(f"✗ {refusal}", file=sys.stderr)
        return 1
    except KeyboardInterrupt:
        # Before a run writes its state; from there it catches its own.
        print("\n✗ stopped", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
