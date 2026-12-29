#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-row: row: tools   fetch_reads_record.py takes the record of a finished run only
# gate-row: run: python3 -I tools/ci/fetch_reads_record_selftest.py
"""Self-test of tools/ci/fetch_reads_record.py with a faked GitHub API.

Run: python3 -I tools/ci/fetch_reads_record_selftest.py

Cases: a cancelled newest run is skipped for the next older one; a newest
run still in progress is skipped; a failed run counts; no qualifying run
gives exit 1 and no file (the run then runs every row); the newest of a
scheduled and a dispatched run counts; a day of push runs does not hide the
nightly.
"""
import importlib.util
import io
import os
import re
import sys
import tempfile
import zipfile

here = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("frr", os.path.join(here, "fetch_reads_record.py"))
frr = importlib.util.module_from_spec(spec)
spec.loader.exec_module(frr)

FAILS = []


def zipped(text):
    b = io.BytesIO()
    with zipfile.ZipFile(b, "w") as z:
        z.writestr("record.json", text)
    return b.getvalue()


def run(rid, status, conclusion, event="schedule"):
    return {"id": rid, "status": status, "conclusion": conclusion, "event": event, "head_sha": "a" * 40}


def attempt(runs):
    """Run main() against runs (newest first), each with a record 'rec<id>'."""
    def fake_get(url, token, raw=False):
        m = re.search(r"/runs\?branch=main&event=(\w+)&status=completed&per_page=30$", url)
        if m:
            return {"workflow_runs": [r for r in runs if r["event"] == m.group(1)][:30]}
        if url.endswith("/artifacts"):
            rid = int(url.split("/runs/")[1].split("/")[0])
            return {"artifacts": [{"name": "gate-reads", "expired": False,
                                   "archive_download_url": "dl/%d" % rid}]}
        assert raw
        return zipped("rec" + url.split("/")[1])
    frr.get = fake_get
    os.environ.update(GITHUB_API_URL="http://api", GITHUB_REPOSITORY="o/r", GH_TOKEN="t")
    with tempfile.TemporaryDirectory() as d:
        out = os.path.join(d, "out")
        sys.stdout, old = io.StringIO(), sys.stdout
        try:
            rc = frr.main([out])
        finally:
            sys.stdout = old
        return rc, (open(out).read() if os.path.exists(out) else None)


def check(name, got, want):
    if got != want:
        FAILS.append("%s: got %r, want %r" % (name, got, want))


check("cancelled newest skipped", attempt([run(3, "completed", "cancelled"), run(2, "completed", "success")]), (0, "rec2"))
check("in-progress newest skipped", attempt([run(3, "in_progress", None), run(2, "completed", "success")]), (0, "rec2"))
check("timed out skipped", attempt([run(3, "completed", "timed_out"), run(2, "completed", "failure")]), (0, "rec2"))
check("failed run counts", attempt([run(3, "completed", "failure"), run(2, "completed", "success")]), (0, "rec3"))
check("no qualifying run", attempt([run(3, "completed", "cancelled"), run(2, "in_progress", None),
                                    run(1, "completed", "success", event="push")]), (1, None))

check("the newer of two events", attempt([run(3, "completed", "success", event="workflow_dispatch"),
                                          run(2, "completed", "success")]), (0, "rec3"))
check("push runs do not hide the nightly", attempt([run(i, "completed", "cancelled", event="push") for i in range(200, 50, -1)]
                                                   + [run(2, "completed", "success")]), (0, "rec2"))

for f in FAILS:
    print("fetch_reads_record_selftest: FAIL: " + f)
sys.exit(1 if FAILS else 0)
