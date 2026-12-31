#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""What a push run of the gate on main checks: the landings since the last
push run that finished (docs/ci.md, section 10).

usage: python3 -I tools/ci/push_range.py [--nightly] [--head <sha>]

One push run covers several landings: the push runs share one concurrency
group, a running run is never cancelled, and GitHub cancels the waiting one
when a newer push arrives. So the push before this one (github.event.before)
may never have been checked. The base of the diff is the newest commit of
main whose push run of gate.yml finished:

- the run's conclusion is success or failure (not cancelled, not skipped);
- its job `check` ran the step RAN_STEP to success: every row picked has a
  verdict. A run that ended before that (the environment step failed, the
  machine was lost, check.sh could not start) checked nothing, and neither
  did the push runs from before the gate ran on a push (the job `image`
  alone): their landings are still to be checked.

Prints two lines for $GITHUB_OUTPUT, and the reason as a notice on stderr:

    args=<tools/check.sh's arguments>
    deps=<true|false>

args is `--no-clippy --changed <base>`, or `--no-clippy` alone, every row,
when there is no such run, the API cannot be read, or the base is not an
ancestor of the pushed commit in this clone. Clippy is the nightly's
(docs/ci.md, 3.1a). deps says whether tools/cts/deps.toml or
tools/env/runner-update.sh changed in the same range (the job `image`); true
when the range is not known.

--nightly is for the run of every row on main (the schedule, a dispatch):
one line, `base=<commit>`, that of the newest such run that finished by the
same two rules, or `base=` when it is not known. That run then puts the test
targets edited since it in other orders in the feature sets the push runs
left (YAKOGL_CHECK_ORDER_BASE, tools/gate/change.sh).

--head is the pushed commit, $GITHUB_SHA by default. Reads GITHUB_API_URL,
GITHUB_REPOSITORY, GITHUB_RUN_ID and GH_TOKEN (`actions: read`). get() is the
only function that reaches the network; the self-test replaces it
(tools/ci/push_range_selftest.py). The exit status is 0 in every case above:
an unread history never hides a landing, it runs every row.
"""
import argparse
import json
import os
import subprocess
import sys
import urllib.request

DEPS = "tools/cts/deps.toml"
# a change of one of these makes the machine image's next generation
IMAGE = (DEPS, "tools/env/runner-update.sh")
JOB = "check"
# the step of gate.yml that succeeds when check.sh reached its summary
RAN_STEP = "every picked row has a verdict (the next push run starts from here)"
PUSH = ("push",)
NIGHTLY = ("schedule", "workflow_dispatch")


def get(path):
    api = os.environ.get("GITHUB_API_URL", "https://api.github.com")
    req = urllib.request.Request(api + path, headers={
        "Accept": "application/vnd.github+json",
        "Authorization": "Bearer " + os.environ["GH_TOKEN"]})
    with urllib.request.urlopen(req, timeout=60) as r:
        return json.load(r)


def finished_runs(repo, own_id, events):
    """The runs of gate.yml on main of these events that ended in success or
    failure, newest first, without this run. One question per event and
    conclusion: most push runs are cancelled while they wait, and would fill
    a list of all."""
    runs = []
    for event in events:
        for conclusion in ("success", "failure"):
            got = get("/repos/%s/actions/workflows/gate.yml/runs?branch=main&event=%s&status=%s&per_page=30"
                      % (repo, event, conclusion))
            runs += [r for r in got["workflow" "_runs"]
                     if r["event"] == event and r["head_branch"] == "main"
                     and r["conclusion"] == conclusion and str(r["id"]) != own_id]
    return sorted(runs, key=lambda r: r["run_number"], reverse=True)


def rows_ran(repo, run):
    """Whether the run's check job gave every picked row a verdict."""
    jobs = get("/repos/%s/actions/runs/%d/jobs?per_page=50" % (repo, run["id"]))["jobs"]
    return any(j["name"] == JOB and any(s["name"] == RAN_STEP and s["conclusion"] == "success"
                                        for s in j.get("steps") or [])
               for j in jobs)


def git(*args):
    return subprocess.run(("git",) + args, capture_output=True, text=True)


def blobs(commit):
    return [git("rev-parse", "--verify", "--quiet", "%s:%s" % (commit, f)).stdout for f in IMAGE]


def find_base(head, events=PUSH, kind="push run"):
    """(the base commit or None, why)."""
    try:
        repo = os.environ["GITHUB_REPOSITORY"]
        run = next((r for r in finished_runs(repo, os.environ.get("GITHUB_RUN_ID", ""), events) if rows_ran(repo, r)), None)
    except (OSError, ValueError, KeyError, TypeError) as e:
        return None, "the earlier runs cannot be read (%s: %s)" % (type(e).__name__, e)
    if run is None:
        return None, "no %s of the gate on main has finished yet" % kind
    base = run["head_sha"]
    if git("merge-base", "--is-ancestor", base, head).returncode != 0:
        return None, "%s, the commit of the last finished %s %d, is not an ancestor of %s here" % (
            base[:10], kind, run["id"], head[:10])
    n = git("rev-list", "--count", "--first-parent", "%s..%s" % (base, head)).stdout.strip()
    return base, "%s landing(s) since %s, the commit of the last finished %s %d (%s)" % (
        n, base[:10], kind, run["id"], run["conclusion"])


def main(argv):
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--head", default=os.environ.get("GITHUB_SHA", "HEAD"))
    ap.add_argument("--nightly", action="store_true")
    a = ap.parse_args(argv)
    head = a.head
    if a.nightly:
        base, why = find_base(head, NIGHTLY, "run of every row")
        print("::notice title=the nightly's order runs::%s%s" % (
            why, "" if base else ": the test targets edited in the last days instead"), file=sys.stderr)
        print("base=" + (base or ""))
        return 0
    base, why = find_base(head)
    # the files' blob ids: the job `push-range` has a clone without contents
    deps = base is None or blobs(base) != blobs(head)
    print("::notice title=the push's range::%s: %s" % (why, "the rows they reach" if base else "every row"),
          file=sys.stderr)
    print("args=--no-clippy" + (" --changed " + base if base else ""))
    print("deps=" + ("true" if deps else "false"))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
