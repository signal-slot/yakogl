#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Fetch the reads record of the newest recording run on main.

usage: tools/ci/fetch_reads_record.py <out.json>

The nightly run on main records the files each gate row read
(YAKOGL_CHECK_READS_RECORD, tools/check_reads.py) and keeps the record as
its artifact `gate-reads`. A pull request's run reads it
(YAKOGL_CHECK_READS) to reach the rows that read what it changed. This
writes the newest such record found among the last runs of gate.yml on
main (a scheduled or dispatched run, finished, red or green: a row that
failed has no record in it). Reads GITHUB_API_URL, GITHUB_REPOSITORY and
GH_TOKEN from the environment. Exit 0 with the file written; exit 1 and a
line saying why when there is none: the run then reaches its rows by their
scopes, as without a record. Issue #25328.
"""
import io
import json
import os
import sys
import urllib.error
import urllib.request
import zipfile

ARTIFACT = "gate-reads"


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
    if len(argv) != 1:
        sys.exit(__doc__)
    api, repo, token = (os.environ.get(k, "") for k in ("GITHUB_API_URL", "GITHUB_REPOSITORY", "GH_TOKEN"))
    if not (api and repo and token):
        print("fetch_reads_record.py: GITHUB_API_URL, GITHUB_REPOSITORY or GH_TOKEN is not set")
        return 1
    runs = get("%s/repos/%s/actions/workflows/gate.yml/runs?branch=main&status=completed&per_page=30"
               % (api, repo), token)["workflow_runs"]
    for run in runs:
        if run["event"] not in ("schedule", "workflow_dispatch"):
            continue
        arts = get("%s/repos/%s/actions/runs/%d/artifacts" % (api, repo, run["id"]), token)["artifacts"]
        art = next((a for a in arts if a["name"] == ARTIFACT and not a["expired"]), None)
        if art is None:
            continue
        z = zipfile.ZipFile(io.BytesIO(get(art["archive_download_url"], token, raw=True)))
        with open(argv[0], "wb") as f:
            f.write(z.read("record.json"))
        print("fetch_reads_record.py: the record of run %d (%s, commit %s)" % (run["id"], run["event"], run["head_sha"][:10]))
        return 0
    print("fetch_reads_record.py: no run of the last %d on main kept a %s artifact" % (len(runs), ARTIFACT))
    return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
