#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-row: row: tools   fetch_reads_record.py takes the record of a finished run, or a cut run's folded one
# gate-row: run: python3 -I tools/ci/fetch_reads_record_selftest.py
"""Self-test of tools/ci/fetch_reads_record.py with a faked GitHub API.

Run: python3 -I tools/ci/fetch_reads_record_selftest.py

Cases: a cancelled or timed-out newest run is taken when its record is marked
as folded and skipped for the next older one when it is not, and for another
artifact than the reads record always; an API that cannot be read gives exit
2 and no file; a newest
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
import urllib.error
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


def attempt(runs, records={}, args=(), down=False):
    """Run main() against runs (newest first), each with the record
    records[<id>], or 'rec<id>'; down: the API answers no request."""
    def fake_get(url, token, raw=False):
        if down:
            raise urllib.error.URLError("down")
        m = re.search(r"/runs\?branch=main&event=(\w+)&status=completed&per_page=30$", url)
        if m:
            return {"workflow_runs": [r for r in runs if r["event"] == m.group(1)][:30]}
        if url.endswith("/artifacts"):
            rid = int(url.split("/runs/")[1].split("/")[0])
            return {"artifacts": [{"name": name, "expired": False, "archive_download_url": "dl/%d" % rid}
                                  for name in ("gate-reads", "passes")]}
        assert raw
        rid = int(url.split("/")[1])
        return zipped(records.get(rid, "rec%d" % rid))
    frr.get = fake_get
    os.environ.update(GITHUB_API_URL="http://api", GITHUB_REPOSITORY="o/r", GH_TOKEN="t")
    with tempfile.TemporaryDirectory() as d:
        out = os.path.join(d, "out")
        sys.stdout, old = io.StringIO(), sys.stdout
        try:
            rc = frr.main([*args, out])
        finally:
            sys.stdout = old
        return rc, (open(out).read() if os.path.exists(out) else None)


def check(name, got, want):
    if got != want:
        FAILS.append("%s: got %r, want %r" % (name, got, want))


check("cancelled newest skipped", attempt([run(3, "completed", "cancelled"), run(2, "completed", "success")]), (0, "rec2"))
FOLDED = '{"commit": "c", "folded": true, "rows": {}}'
for how in ("cancelled", "timed_out"):
    cut = [run(3, "completed", how), run(2, "completed", "success")]
    check(how + " with a folded record taken", attempt(cut, {3: FOLDED}), (0, FOLDED))
    for text in ('{"commit": "c", "rows": {}}', '{"commit": "c", "folded": false, "rows": {}}', '["folded"]'):
        check("%s with the unmarked %s skipped" % (how, text), attempt(cut, {3: text}), (0, "rec2"))
    check(how + " with another artifact skipped", attempt(cut, {3: FOLDED}, ("--artifact", "passes")), (0, "rec2"))
check("in-progress newest with a folded record skipped",
      attempt([run(3, "in_progress", None), run(2, "completed", "success")], {3: FOLDED}), (0, "rec2"))
check("an API that cannot be read", attempt([run(2, "completed", "success")], down=True), (2, None))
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
