#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# gate_generations.py -- the commits of the last two green `image` jobs of
# gate.yml on main: the generations of the gate image a machine may start
# from (connected captures a machine as the next generation when that job
# ends green; the newest capture may lag one job behind).
#
#   python3 -I tools/env/gate_generations.py
#
# Prints the commits, one per line, newest first, and exits 0; prints the
# reason on stderr and exits 1 when the API cannot be read, no green image
# job is among the recent runs on main, or one of the two commits predates
# the generation stamp (its .github/actions/gate-env/action.yml does not run
# `gate-warm-check.sh --stamp`, or the commit is not in this clone): an image
# captured from such a job records no generation although it is current, so
# no generation can be judged yet. The warm check then warns and builds as
# before; enforcement starts by itself once the last two green image jobs
# stamped (pull request #32668, without this, stopped its own run: no image
# had been stamped yet, so every machine looked stale).
#
#   python3 -I tools/env/gate_generations.py --stamps SHA...
#
# Only the commit check (tools/cts/deps-selftest.sh): exit 0 when every SHA
# stamps its image, else 1 naming the first that does not.
#
# The runs are read whatever their status: connected captures the image when
# the job `image` ends green, about 20 minutes into a nightly whose job
# `check` runs up to 5 hours more. A filter on finished runs
# (`status=completed`, before 2026-12-25) left the newest generation out for
# those hours: the nightly 51631238865 (5fef037bf1) ended its image job at
# 17:25Z on 2026-12-24 and its run at 22:17Z. Its generation then counted as
# stale, or, while the last two finished green image jobs predated the stamp
# (5fef037bf1 and 79611e3026, both before 5d488b463 added --stamp), the
# generation stayed unknown for hours after a stamping image job was green
# (plan #374, c6-remeasure2).
#
# Reads GITHUB_API_URL, GITHUB_REPOSITORY and GITHUB_TOKEN (the job's token with `actions: read`).
# Each request is bounded to 15 s and at most RUNS runs are looked at, so the
# answer comes within a minute or not at all; it never retries.
# tools/env/gate-warm-check.sh --generations compares them with the stamp the
# image job wrote into the layout (--stamp).
import json
import os
import subprocess
import sys
import urllib.request

RUNS = 20
WANT = 2


def get(path):
    api = os.environ.get("GITHUB_API_URL", "https://api.github.com")
    req = urllib.request.Request(f"{api}{path}", headers={
        "Accept": "application/vnd.github+json",
        "Authorization": f"Bearer {os.environ['GITHUB_TOKEN']}",
        "X-GitHub-Api-Version": "2022-11-28",
    })
    with urllib.request.urlopen(req, timeout=15) as r:
        return json.load(r)


ACTION = ".github/actions/gate-env/action.yml"
ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))


def stamps(sha):
    """Whether the image job of commit SHA writes the generation stamp."""
    r = subprocess.run(["git", "-C", ROOT, "show", f"{sha}:{ACTION}"],
                       capture_output=True, text=True, timeout=30)
    return r.returncode == 0 and "gate-warm-check.sh --stamp" in r.stdout


def unstamped(shas):
    """The first of SHAS whose image records no generation, or None."""
    return next((s for s in shas if not stamps(s)), None)


def recent_runs(repo):
    """The newest RUNS runs on main that may have made an image, newest first.
    The push runs are asked for by status: most are cancelled while they wait
    for the running one, before any job, and would fill the list."""
    found = {}
    for q in ("event=schedule", "event=workflow_dispatch", "event=push&status=in_progress",
              "event=push&status=success", "event=push&status=failure"):
        for r in get(f"/repos/{repo}/actions/workflows/gate.yml/runs"
                     f"?branch=main&{q}&per_page={RUNS}")["workflow_runs"]:
            found.setdefault(r["id"], r)
    return sorted(found.values(), key=lambda r: r.get("created_at", ""), reverse=True)[:RUNS]


def main():
    if sys.argv[1:2] == ["--stamps"]:
        old = unstamped(sys.argv[2:])
        if old:
            print(f"gate_generations: {old} predates the generation stamp", file=sys.stderr)
            return 1
        return 0
    repo = os.environ.get("GITHUB_REPOSITORY")
    if not repo or not os.environ.get("GITHUB_TOKEN"):
        print("gate_generations: GITHUB_REPOSITORY and GITHUB_TOKEN are needed", file=sys.stderr)
        return 1
    try:
        # every run on main, finished or not: the image job ends green
        # minutes into a nightly whose check job runs for hours more
        runs = recent_runs(repo)
        found = []
        for run in runs:
            if run.get("event") == "pull_request":
                continue
            jobs = get(f"/repos/{repo}/actions/runs/{run['id']}/jobs?per_page=50")["jobs"]
            if any(j.get("name") == "image" and j.get("conclusion") == "success" for j in jobs):
                found.append(run["head_sha"])
                if len(found) == WANT:
                    break
    except (OSError, ValueError, KeyError, TypeError) as e:
        print(f"gate_generations: cannot read the image jobs of gate.yml: {e}", file=sys.stderr)
        return 1
    if not found:
        print(f"gate_generations: no green image job among the last {RUNS} runs of gate.yml on main",
              file=sys.stderr)
        return 1
    try:
        old = unstamped(found)
    except (OSError, subprocess.SubprocessError) as e:
        print(f"gate_generations: cannot read the image jobs' commits: {e}", file=sys.stderr)
        return 1
    if old:
        print(f"gate_generations: the green image job of {old} predates the generation stamp "
              f"(its {ACTION} has no --stamp, or the commit is not here): its image records no "
              f"generation, so none is judged until the last {WANT} green image jobs stamped",
              file=sys.stderr)
        return 1
    print("\n".join(found))
    return 0


if __name__ == "__main__":
    sys.exit(main())
