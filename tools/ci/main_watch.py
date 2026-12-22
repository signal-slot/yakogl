#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Whether the scheduled check of main (.github/workflows/main-watch.yml) is needed.

usage: tools/ci/main_watch.py [--tip <sha>] [--runs <file.json>]...

Prints `run=true` or `run=false` (the workflow appends it to $GITHUB_OUTPUT).
The check is not needed when a run of `gate.yml` or of `main-watch.yml` on
main passed on main's tip, by a schedule or by hand (a pull request's run is
of its merge commit and says nothing of main). Main's tip is --tip, else
$GITHUB_SHA (the schedule's commit is the default branch's tip).

The runs come from the API (GITHUB_TOKEN with `actions: read`,
GITHUB_REPOSITORY, GITHUB_API_URL), or from --runs files (the self-test): JSON
of the API's answer, `{"workflow_runs": [...]}`. When the API cannot be read
the answer is `run=true`: an unread history never hides a red main.

What a run compares main against is not this script's: the rows' passes
of the earlier runs travel as the workflow's artifact (tools/check.sh
--carry, docs/ci.md section 7).
"""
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
    a = ap.parse_args(argv)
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


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
