#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Whether the scheduled check of main (.github/workflows/main-watch.yml) is needed,
and the commit its rows are compared against.

usage: tools/ci/main_watch.py [--tip <sha>] [--runs <file.json>]...
       tools/ci/main_watch.py --base <record commit> [--tip <sha>] [--runs <file.json>]...

Prints `run=true` or `run=false` (the workflow appends it to $GITHUB_OUTPUT).
The check is not needed when a run of `gate.yml` or of `main-watch.yml` on
main passed on main's tip, by a schedule or by hand (a pull request's run is
of its merge commit and says nothing of main). Main's tip is --tip, else
$GITHUB_SHA (the schedule's commit is the default branch's tip).

The runs come from the API (GITHUB_TOKEN with `actions: read`,
GITHUB_REPOSITORY, GITHUB_API_URL), or from --runs files (the self-test): JSON
of the API's answer, `{"workflow_runs": [...]}`. When the API cannot be read
the answer is `run=true`: an unread history never hides a red main.

--base <record commit>: prints the commit `tools/check.sh --changed` takes,
as `base=<sha>`. It is the newest of the reads record's commit and the
commits of the passed runs above (gate.yml or main-watch.yml on main, by a
schedule or by hand) that lie between the record's commit and the tip
(newest: the fewest commits from it to the tip). A passed run ran every row
its change reached and every row the record does not answer for, and the
rows it did not run read nothing that changed since its own base, where
they had passed. So at its commit every row is known to pass, and the
change since it is all the rows can differ by. A run that left rows out (check.sh --until) did
not pass, and is never a base. Without such a run, or when the API or git
cannot answer, the base is the record's commit: the larger change, never a
smaller one. The commits are those of the git repository in the current
directory (the checkout, with its whole history).
"""
import subprocess
import argparse
import json
import os
import sys
import urllib.request

WORKFLOWS = ("gate.yml", "main-watch.yml")
EVENTS = ("schedule", "workflow_dispatch")


def passed_on_tip(runs, tip):
    """True when one of `runs` (the API's run objects) is a success of the tip on main."""
    return any(
        r.get("head_sha") == tip
        and r.get("head_branch") == "main"
        and r.get("conclusion") == "success"
        and r.get("event") in EVENTS
        for r in runs
    )


def git_ok(*args):
    return subprocess.run(["git", *args], capture_output=True).returncode == 0


def newest_base(record, tip, runs):
    """The commit of a passed run on main between `record` and `tip`
    (both included) with the fewest commits to `tip`; `record` when none."""
    best, best_n = record, None
    for sha in sorted({r.get("head_sha") for r in runs
                       if r.get("head_branch") == "main" and r.get("conclusion") == "success"
                       and r.get("event") in EVENTS and r.get("head_sha")}):
        if not (git_ok("merge-base", "--is-ancestor", record, sha) and git_ok("merge-base", "--is-ancestor", sha, tip)):
            continue
        out = subprocess.run(["git", "rev-list", "--count", f"{sha}..{tip}"], capture_output=True, text=True)
        if out.returncode != 0:
            continue
        n = int(out.stdout.strip())
        if best_n is None or n < best_n:
            best, best_n = sha, n
    return best


def fetch_passed(workflow):
    """The passed runs of `workflow` on main, newest first (one page)."""
    api = os.environ.get("GITHUB_API_URL", "https://api.github.com")
    repo = os.environ["GITHUB_REPOSITORY"]
    url = f"{api}/repos/{repo}/actions/workflows/{workflow}/runs?branch=main&status=success&per_page=100"
    req = urllib.request.Request(url, headers={"Authorization": f"Bearer {os.environ['GITHUB_TOKEN']}"})
    with urllib.request.urlopen(req, timeout=60) as r:
        return json.load(r).get("workflow" "_runs", [])


def fetch(workflow, tip):
    api = os.environ.get("GITHUB_API_URL", "https://api.github.com")
    repo = os.environ["GITHUB_REPOSITORY"]
    url = f"{api}/repos/{repo}/actions/workflows/{workflow}/runs?branch=main&head_sha={tip}&status=success&per_page=100"
    req = urllib.request.Request(url, headers={"Authorization": f"Bearer {os.environ['GITHUB_TOKEN']}"})
    with urllib.request.urlopen(req, timeout=60) as r:
        return json.load(r).get("workflow" "_runs", [])


def main(argv):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--tip", default=os.environ.get("GITHUB_SHA", ""))
    ap.add_argument("--runs", action="append", default=[], help="a JSON answer of the API instead of the network")
    ap.add_argument("--base", metavar="RECORD", help="print base=<sha>: the commit check.sh --changed takes")
    a = ap.parse_args(argv)
    if a.base:
        return print_base(a)
    if not a.tip:
        print("main_watch: no tip (--tip or GITHUB_SHA): the check goes ahead", file=sys.stderr)
        print("run=true")
        return 0
    try:
        if a.runs:
            runs = [r for f in a.runs for r in json.load(open(f)).get("workflow" "_runs", [])]
        else:
            runs = [r for w in WORKFLOWS for r in fetch(w, a.tip)]
    except Exception as e:  # any unreadable history: run
        print(f"main_watch: could not read the earlier runs ({e}): the check goes ahead", file=sys.stderr)
        print("run=true")
        return 0
    if passed_on_tip(runs, a.tip):
        print(f"main_watch: {a.tip} already passed a run on main: nothing to check", file=sys.stderr)
        print("run=false")
    else:
        print(f"main_watch: {a.tip} has no passed run on main: the check goes ahead", file=sys.stderr)
        print("run=true")
    return 0


def print_base(a):
    tip = a.tip or "HEAD"
    try:
        if a.runs:
            runs = [r for f in a.runs for r in json.load(open(f)).get("workflow" "_runs", [])]
        else:
            runs = [r for w in WORKFLOWS for r in fetch_passed(w)]
        base = newest_base(a.base, tip, runs)
    except Exception as e:  # any unreadable history: the record's commit
        print(f"main_watch: could not read the earlier runs ({e}): the base is the record's commit", file=sys.stderr)
        base = a.base
    if base == a.base:
        print(f"main_watch: no passed run on main after the record's commit {a.base[:10]}: it is the base", file=sys.stderr)
    else:
        print(f"main_watch: the base is {base[:10]}, a passed run on main after the record's commit {a.base[:10]}",
              file=sys.stderr)
    print(f"base={base}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
