#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""The rows that failed in a pull request's previous gate run.

usage: python3 -I tools/ci/last_failed_rows.py <out>

Writes to <out>, one label a line, the rows that failed in the newest
finished run of gate.yml of this pull request that failed. gate.yml hands
the file to tools/check.sh (YAKOGL_CHECK_FIRST, tools/gate/first.sh), which
starts those rows before the others: a failure that is still there then ends
the run early (--stop-at-failure).

The labels come from the summary of check.sh in the log that run uploaded
(artifact gate-<commit>, gate-ci.log; the lines `check.sh: failed: <row>`).
Not from its gate-failed-rows notice: that one cuts a label at its first
colon and blank, and reading it needs a permission the gate does not have.

The labels only choose an order, and nothing here can fail the gate: no
earlier failed run, no artifact, no failed row in the log or an API that
cannot be read gives an empty <out>, one line saying why and exit 0. The
gate then runs in its usual order. The log is text an earlier run of the
pull request made: a label is written only when it is one printable line of
a label's length, and check.sh only compares it with its own rows' labels.

Reads GITHUB_API_URL, GITHUB_REPOSITORY, GITHUB_RUN_ID, GH_TOKEN (`actions:
read`), PR (the pull request's number) and HEAD_REF (its branch).
"""
import importlib.util
import io
import os
import re
import sys
import urllib.parse
import zipfile

ME = "last_failed_rows.py"
ARTIFACT = re.compile(r"gate-[0-9a-f]{40}")
LOG = "gate-ci.log"
ANSI = re.compile(r"\x1b\[[0-9;]*[A-Za-z]")
FAILED = re.compile(r"check\.sh: failed: (\S.*)")
MAX_ZIP = 256 << 20  # bytes of the artifact, of the log in it
MAX_LOG = 256 << 20
MAX_ROWS = 100
MAX_LABEL = 500


def reader():
    """get() of fetch_reads_record.py beside this file: it follows an
    archive's redirect without the token."""
    path = os.path.join(os.path.dirname(os.path.abspath(__file__)), "fetch_reads_record.py")
    spec = importlib.util.spec_from_file_location("fetch_reads_record", path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod.get


def labels(log):
    """The failed rows check.sh's summary names, each once, in its order."""
    out = {}
    for line in log.split("\n"):
        m = FAILED.fullmatch(ANSI.sub("", line).rstrip("\r"))
        if m and m.group(1).isprintable() and len(m.group(1)) <= MAX_LABEL:
            out[m.group(1)] = True
    return list(out)[:MAX_ROWS]


def previous_run(get, api, repo, token, own_id, pr, branch):
    """The newest failed run of the pull request but this one, or None. A
    run names its pull request while that is open; one that names none is
    told by its branch."""
    q = urllib.parse.urlencode({"event": "pull_request", "branch": branch, "status": "failure", "per_page": 30})
    runs = get("%s/repos/%s/actions/workflows/gate.yml/runs?%s" % (api, repo, q), token)["workflow_runs"]
    mine = [r for r in runs
            if r["event"] == "pull_request" and r["conclusion"] == "failure" and str(r["id"]) != own_id
            and r["head_branch"] == branch and (r.get("head_repository") or {}).get("full_name") == repo
            and (not r.get("pull_requests") or pr in [str(p["number"]) for p in r["pull_requests"]])]
    return max(mine, key=lambda r: r["id"], default=None)


def find(get):
    """(the labels, why)."""
    api, repo, token, own_id, pr, branch = (os.environ[k] for k in (
        "GITHUB_API_URL", "GITHUB_REPOSITORY", "GH_TOKEN", "GITHUB_RUN_ID", "PR", "HEAD_REF"))
    run = previous_run(get, api, repo, token, own_id, pr, branch)
    if run is None:
        return [], "no earlier failed run of this pull request"
    name = "the previous failed run %d" % run["id"]
    arts = get("%s/repos/%s/actions/runs/%d/artifacts" % (api, repo, run["id"]), token)["artifacts"]
    arts = [a for a in arts if ARTIFACT.fullmatch(a["name"]) and not a["expired"]]
    if not arts:
        return [], "%s kept no gate log" % name
    art = max(arts, key=lambda a: a["id"])
    if art["size_in_bytes"] > MAX_ZIP:
        return [], "the gate log's artifact of %s is too large" % name
    z = zipfile.ZipFile(io.BytesIO(get(art["archive_download_url"], token, raw=True)))
    log = next((i for i in z.infolist() if i.filename.split("/")[-1] == LOG), None)
    if log is None or log.file_size > MAX_LOG:
        return [], "%s kept no gate log that can be read" % name
    rows = labels(z.read(log).decode("utf-8", "replace"))
    if not rows:
        return [], "the gate log of %s names no failed row" % name
    return rows, "%d row(s) failed in %s: those among this run's rows start first" % (len(rows), name)


def main(argv):
    if len(argv) != 2:
        print("usage: python3 -I tools/ci/last_failed_rows.py <out>", file=sys.stderr)
        return 2
    try:
        rows, why = find(reader())
    except Exception as e:  # whatever the answer held, the gate goes on
        rows, why = [], "the previous run cannot be read (%s)" % " ".join(("%s: %s" % (type(e).__name__, e)).split())[:200]
    with open(argv[1], "w", encoding="utf-8") as f:
        f.writelines(r + "\n" for r in rows)
    print("%s: %s%s" % (ME, why, "" if rows else "; the rows run in their usual order"))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
