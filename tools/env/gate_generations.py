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
# reason on stderr and exits 1 when the API cannot be read or no green image
# job is among the recent runs on main. Reads GITHUB_API_URL,
# GITHUB_REPOSITORY and GITHUB_TOKEN (the job's token with `actions: read`).
# Each request is bounded to 15 s and at most RUNS runs are looked at, so the
# answer comes within a minute or not at all; it never retries.
# tools/env/gate-warm-check.sh --generations compares them with the stamp the
# image job wrote into the layout (--stamp).
import json
import os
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


def main():
    repo = os.environ.get("GITHUB_REPOSITORY")
    if not repo or not os.environ.get("GITHUB_TOKEN"):
        print("gate_generations: GITHUB_REPOSITORY and GITHUB_TOKEN are needed", file=sys.stderr)
        return 1
    try:
        runs = get(f"/repos/{repo}/actions/workflows/gate.yml/runs"
                   f"?branch=main&status=completed&per_page={RUNS}")["workflow_runs"]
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
    print("\n".join(found))
    return 0


if __name__ == "__main__":
    sys.exit(main())
