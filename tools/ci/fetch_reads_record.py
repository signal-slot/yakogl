#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Fetch the reads record of the newest recording run on main, or another
artifact of the newest run on main that kept one.

usage: tools/ci/fetch_reads_record.py [--workflow <file> --artifact <name> --member <file>] <out>

The nightly run on main records the files each gate row read
(YAKOGL_CHECK_READS_RECORD, tools/check_reads.py) and keeps the record as
its artifact `gate-reads`. A pull request's run reads it
(YAKOGL_CHECK_READS) to reach the rows that read what it changed. This
writes the newest such record found among the last runs of gate.yml on
main (a scheduled or dispatched run, asked for by event, as the push runs
would fill a list of all within hours; whose conclusion is success or
failure: a row that failed has no record in it, so it runs in full; a
cancelled, timed-out or unfinished run is skipped for the next older one). With --workflow, --artifact and --member it
writes that member of the newest such artifact of that workflow instead
(main-watch.yml: the rows' passes it carries, `main-watch-passes`,
passes.json; tools/check.sh --carry). Reads GITHUB_API_URL,
GITHUB_REPOSITORY and GH_TOKEN from the environment. Exit 0 with the file
written; exit 1 and a line saying why when there is none: the run then runs
every row. Issue #25328.
"""
import argparse
import io
import json
import os
import sys
import urllib.error
import urllib.request
import zipfile

ARTIFACT = "gate-reads"
EVENTS = ("schedule", "workflow_dispatch")


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args, **kwargs):
        return None


def get(url, token, raw=False):
    """The API's answer; an archive's redirect is followed without the token
    (the storage it points to takes a signed URL, not the API's token)."""
    req = urllib.request.Request(url, headers={"Authorization": "Bearer " + token,
                                               "Accept": "application/vnd.github+json"})
    try:
        with urllib.request.build_opener(NoRedirect).open(req, timeout=60) as r:
            data = r.read()
    except urllib.error.HTTPError as e:
        if e.code not in (301, 302, 303, 307, 308):
            raise
        with urllib.request.urlopen(e.headers["Location"], timeout=120) as r:
            data = r.read()
    return data if raw else json.loads(data)


def main(argv):
    ap = argparse.ArgumentParser(usage=__doc__.split("\n\n")[1].split("usage: ")[1])
    ap.add_argument("--workflow", default="gate.yml")
    ap.add_argument("--artifact", default=ARTIFACT)
    ap.add_argument("--member", default="record.json")
    ap.add_argument("out")
    a = ap.parse_args(argv)
    me = "fetch_reads_record.py"
    api, repo, token = (os.environ.get(k, "") for k in ("GITHUB_API_URL", "GITHUB_REPOSITORY", "GH_TOKEN"))
    if not (api and repo and token):
        print("%s: GITHUB_API_URL, GITHUB_REPOSITORY or GH_TOKEN is not set" % me)
        return 1
    runs = [r for event in EVENTS
            for r in get("%s/repos/%s/actions/workflows/%s/runs?branch=main&event=%s&status=completed&per_page=30"
                         % (api, repo, a.workflow, event), token)["workflow_runs"]]
    runs.sort(key=lambda r: r["id"], reverse=True)
    for run in runs:
        if run["event"] not in EVENTS:
            continue
        # Only a conclusive run counts: success, or failure (a failed run
        # recorded every row it ran; the rows that failed have no record, so
        # they run in full). A cancelled or timed-out run, or one still going,
        # is cut short and its record has lost the readers of rows never run.
        if run.get("status", "completed") != "completed" or run.get("conclusion") not in ("success", "failure"):
            continue
        arts = get("%s/repos/%s/actions/runs/%d/artifacts" % (api, repo, run["id"]), token)["artifacts"]
        art = next((x for x in arts if x["name"] == a.artifact and not x["expired"]), None)
        if art is None:
            continue
        z = zipfile.ZipFile(io.BytesIO(get(art["archive_download_url"], token, raw=True)))
        with open(a.out, "wb") as f:
            f.write(z.read(a.member))
        print("%s: the %s of run %d (%s, commit %s)" % (me, a.artifact, run["id"], run["event"], run["head_sha"][:10]))
        return 0
    print("%s: no finished run (success or failure) of the last %d of %s on main kept a %s artifact" % (me, len(runs), a.workflow, a.artifact))
    return 1

if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
