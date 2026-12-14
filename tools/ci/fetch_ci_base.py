#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Print the CI base of a pull request head: the main commit its newest
green pull_request run of gate.yml merged it onto.

usage: tools/ci/fetch_ci_base.py <pr head sha>

A pull request's run tests its head merged onto main as main is when the
job starts, and keeps that main commit as its artifact `gate-ci-base`
(file `base`, beside `head`, the head it merged). A merge-queue entry's
run passes it to tools/gate/queue_rows.sh --ci-base: only what main gained
after that commit is new to the pull request (docs/ci.md section 3.10).
Reads GITHUB_API_URL, GITHUB_REPOSITORY and GH_TOKEN (actions: read) from
the environment. A green run without the artifact (one that ran before the
runs kept it) names the same commit in its log, the line of the step that
merges the head ("testing <head> merged onto <base> at <commit>"); that
line is read instead. Exit 0 with the commit on stdout; exit 1 and a line
on stderr saying why when there is none: the caller then measures from the
merge base.
"""
import io
import os
import re
import sys
import zipfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from fetch_reads_record import get  # noqa: E402

ARTIFACT = "gate-ci-base"
SHA = re.compile(r"[0-9a-f]{40}")
MERGED = re.compile(r"testing ([0-9a-f]{40}) merged onto \S+ at ([0-9a-f]{7,40})\b")


def from_log(api, repo, token, run, head):
    """The CI base the run's merge step printed, or None."""
    jobs = get("%s/repos/%s/actions/runs/%d/jobs" % (api, repo, run["id"]), token)["jobs"]
    for job in jobs:
        if job["name"] != "check":
            continue
        log = get("%s/repos/%s/actions/jobs/%d/logs" % (api, repo, job["id"]), token, raw=True)
        for m in MERGED.finditer(log.decode("utf-8", "replace")):
            if m.group(1) == head:
                return m.group(2)
    return None


def main(argv):
    if len(argv) != 1 or not SHA.fullmatch(argv[0]):
        sys.exit(__doc__)
    head = argv[0]
    api, repo, token = (os.environ.get(k, "") for k in ("GITHUB_API_URL", "GITHUB_REPOSITORY", "GH_TOKEN"))
    if not (api and repo and token):
        print("fetch_ci_base.py: GITHUB_API_URL, GITHUB_REPOSITORY or GH_TOKEN is not set", file=sys.stderr)
        return 1
    # newest first; a green run of a closed pull request ran nothing and kept no artifact
    runs = get("%s/repos/%s/actions/workflows/gate.yml/runs?head_sha=%s&event=pull_request&status=success&per_page=20"
               % (api, repo, head), token)["workflow_runs"]
    for run in runs:
        arts = get("%s/repos/%s/actions/runs/%d/artifacts" % (api, repo, run["id"]), token)["artifacts"]
        art = next((a for a in arts if a["name"] == ARTIFACT and not a["expired"]), None)
        if art is None:
            base = from_log(api, repo, token, run, head)
            if base:
                print("fetch_ci_base.py: green run %d merged %s onto %s (its log)" % (run["id"], head[:12], base),
                      file=sys.stderr)
                print(base)
                return 0
            continue
        z = zipfile.ZipFile(io.BytesIO(get(art["archive_download_url"], token, raw=True)))
        base = z.read("base").decode().strip()
        recorded = z.read("head").decode().strip()
        if recorded != head or not SHA.fullmatch(base):
            print("fetch_ci_base.py: run %d recorded head %r base %r, not usable" % (run["id"], recorded, base),
                  file=sys.stderr)
            continue
        print("fetch_ci_base.py: green run %d merged %s onto %s" % (run["id"], head[:12], base[:12]), file=sys.stderr)
        print(base)
        return 0
    print("fetch_ci_base.py: none of the %d green pull_request run(s) of %s kept a %s artifact or a merge line"
          % (len(runs), head[:12], ARTIFACT), file=sys.stderr)
    return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
