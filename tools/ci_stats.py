#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""ci_stats.py -- measure the pull-request gate (workflow `gate`).

--workflow <file> picks another workflow (default gate.yml), e.g. main-watch.yml:
its runs, jobs and steps are read, and the timeout figure is the timeout-minutes
of that workflow's `check` job in .github/workflows/<file> (or --timeout-min).
Measures that do not apply (the scope line of a run that skipped) are n/a.
For main-watch.yml the report also splits the runs into those that skipped
early (main unchanged: the tools/check.sh step never started) and those that
ran rows, each with its machine-hours.

Run it with `python3 -I tools/ci_stats.py` (standard library only).

Given a window it reads the runs of the workflow, their jobs, the job logs and
the pull requests merged into main, all read-only through the GitHub REST API
(token from GH_TOKEN or GITHUB_TOKEN), and prints first the plan's measures.
Without a token (--source auto; --source html forces it) it reads the public
github.com pages instead, which need neither a token nor the API's 60
requests an hour: the run list (/actions/workflows/<FILE>?query=created:A..B,
with branch:/event: for --branch/--event, every page), each run's page (its
jobs, their verdicts and the check job's notices, titled annotation-message
elements), the check job's page (<check-step data-started-at
data-completed-at>: the job's interval and its environment step) and the pull
request search pages (is:pr is:merged merged:A..B). At most one request a
--interval seconds; a 429 waits its Retry-After and retries; pages are kept
under --cache (a finished run's for good, a list or unfinished run's for 30
minutes). The pages show no step log without a login, so a run's scope comes
from its gate-scope notice only (unknown for runs before the gate wrote
notices), and runner names are left out; the report says so. --source api
keeps the unauthenticated REST API. The measures, in this order:

  1. time to verdict: the check job's started_at to its completed_at (not the
     time in the queue), median and p90, split by conclusion;
  2. gate machine-hours per merged pull request: the sum of the job durations
     (a job holds one VM for its whole duration) over the pull requests merged
     into main in the window, and the pull requests merged per day;
  3. virtual machines held at once: maximum, time-weighted mean and p90 of
     the number of gate jobs running at the same time, over the window, also
     for pull-request runs and for nightly/by-hand runs apart;
  4. timeout: the cancelled runs the job's own timeout-minutes (TIMEOUT_MIN)
     ended, told apart from other cancellations by the job's or a step's
     duration reaching the limit (or the log saying so);
  5. full scope: the share of runs whose check.sh scope line says "scopes:
     all", of the runs with a scope line; a run without a log or without the
     line is counted as unknown, never guessed;
  6. the environment step's duration, and the runs where it took more than
     ENV_SLOW_MIN minutes;
  7. pull requests merged into main per day (search API, is:pr is:merged
     merged:A..B).
Each measure carries the run IDs (or pull request numbers) it counted.
(5b) is the reads record, from the scope text of the log or the gate-scope
notice: 'reads record of <sha>: N row(s) answer by what they read, M of them
reached'. JSON measures.reads_record.per_run gives each run's commit, answered
(N) and reached (M), null when its text has no such line (no log or notice, a
run that reached every row, a full run with no scope line): unknown, never 0.
The text report prints, per window:
    reads record: rows answered (N) over K runs: median .. (range ..-..),
      D record commit(s); unknown U run(s)
    reached at least half of the answered rows: H of A runs (a different
      measure from full scope: A counts only runs with such a line and N > 0)
    passing runs, median verdict minutes by record commit and N (one line each)
--before/--after and --compare show the same beside the full-scope share.
--before FROM..TO --after FROM..TO prints two windows side by side.

Then: runs and machine-hours by conclusion and per day; the runs the job's own
timeout cancelled; the scope line of tools/check.sh and how often "scopes: all"
and each `every row: <path>` line occurred; the failing rows (FAIL lines) of
each failed run, marked `shared` when the same row also failed in a run of
another branch created within --same-main-hours (a failure main already had,
not caused by the change); the durations of named rows (--row); the
environment step's duration and whether it built entries; the runner of each job.

Everything fetched is kept under --cache (raw JSON, logs), so a rerun makes no
request. Requests are paced by the X-RateLimit-Remaining/-Reset headers
(--on-limit wait sleeps until the reset; stop ends cleanly and says how many
runs are unfetched; rerun with the same --cache). The default depends on the
token: without GH_TOKEN/GITHUB_TOKEN (60 core requests an hour) it is wait, or
a few hundred runs would end at once with nothing; with a token it is stop. An
explicit --on-limit always wins, and one stderr line names the default used.
Percentiles use linear interpolation between ranks.

Exit codes: 0 the report is complete as far as the API allows; 2 usage error
or a request the tool cannot make; 3 the figures are incomplete: a window
fetched 0 runs while merged pull requests show runs existed, or the limit cut
the runs, jobs or merged-pull-request fetch (stderr says so, and the report
is printed all the same): an empty or cut report is never a measurement.
"""
import argparse
import datetime as dt
import json
import os
import re
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
import hashlib
import html

API = "https://api.github.com"
TIMEOUT_MIN = 300      # gate.yml's check job timeout-minutes, when the file is not at hand
WORKFLOW = "gate.yml"
SKIP_STEP = "tools/check.sh"   # main-watch: the step a skipped run never starts
SKIP_WORKFLOW = "main-watch.yml"
ENV_SLOW_MIN = 10      # an environment step longer than this built something
DEFAULT_ROWS = ["host-test,gpu-powervr", "host-test,gpu-vivante"]


# ---------------------------------------------------------------- time, maths

def parse_ts(s):
    if not s:
        return None
    return dt.datetime.fromisoformat(s.replace("Z", "+00:00")).timestamp()


def iso(ts):
    return dt.datetime.fromtimestamp(ts, dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def day_of(ts):
    return iso(ts)[:10]


def pct(values, p):
    """p in 0..100, linear interpolation; None for no values."""
    v = sorted(values)
    if not v:
        return None
    k = (len(v) - 1) * p / 100.0
    lo = int(k)
    hi = min(lo + 1, len(v) - 1)
    return v[lo] + (v[hi] - v[lo]) * (k - lo)


def dist(values):
    return {"n": len(values), "median": pct(values, 50), "p90": pct(values, 90),
            "max": max(values) if values else None}


# ---------------------------------------------------------------- the API

class NoRequest(Exception):
    pass


class Unavailable(NoRequest):
    """The API refused (rate limit, 403/429): what needed it is left out."""


class RateLimited(Unavailable):
    """The remaining request budget is used up and --on-limit stop is set."""


class _NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *a, **k):
        return None


class Api:
    """Read-only GET against the REST API, cached by request under `cache`.

    Paced by the rate-limit headers (X-RateLimit-Remaining / -Reset, kept per
    X-RateLimit-Resource: core and search have separate budgets). When the
    remaining budget is `reserve` or less, the next uncached request either
    sleeps until the reset (on_limit "wait") or raises RateLimited (on_limit
    "stop"); everything fetched so far is in the cache, so a rerun repeats no
    request. `sleep` and `clock` are injectable for the self-test."""

    def __init__(self, cache, token=None, repo="signal-slot/yakogl",
                 on_limit="stop", reserve=3, sleep=time.sleep, clock=time.time):
        self.cache, self.token, self.repo = cache, token, repo
        self.on_limit, self.reserve = on_limit, reserve
        self.sleep, self.clock = sleep, clock
        self.requests = 0
        self.budget = {}         # resource -> (remaining, reset timestamp)
        self.waited = 0.0
        os.makedirs(cache, exist_ok=True)

    def _path(self, kind, key, ext):
        h = hashlib.sha1(key.encode()).hexdigest()[:16]
        return os.path.join(self.cache, f"{kind}-{h}.{ext}")

    @staticmethod
    def _resource(url):
        return "search" if "/search/" in url else "core"

    def _note(self, url, headers):
        """Record the budget a response's headers state."""
        if headers is None:
            return
        res = self._resource(url)
        try:
            rem = int(headers.get("X-RateLimit-Remaining"))
            reset = float(headers.get("X-RateLimit-Reset"))
        except (TypeError, ValueError):
            rem = reset = None
        if rem is not None:
            self.budget[res] = (rem, reset)
        ra = headers.get("Retry-After")        # secondary limit
        if ra:
            try:
                self.budget[res] = (0, self.clock() + float(ra))
            except ValueError:
                pass

    def _pace(self, url):
        """Before a request: wait or stop when the budget is low."""
        res = self._resource(url)
        st = self.budget.get(res)
        if not st or st[0] > self.reserve:
            return
        rem, reset = st
        now = self.clock()
        if reset <= now:                       # the window has reset already
            self.budget.pop(res, None)
            return
        if self.on_limit == "wait":
            d = reset - now + 1
            print(f"ci_stats: {res} rate limit: {rem} request(s) left, waiting "
                  f"{d:.0f} s for the reset", file=sys.stderr)
            self.sleep(d)
            self.waited += d
            self.budget.pop(res, None)
            return
        raise RateLimited(f"{res} rate limit: {rem} request(s) left, resets at "
                          f"{iso(reset)}")

    def _send(self, req):
        return urllib.request.build_opener(_NoRedirect).open(req, timeout=120)

    def _open(self, url, auth=True):
        """GET url; with auth and a token the token goes along, without a token
        the request is the unauthenticated REST API (runs, jobs, steps, pulls).
        Only requests to the API are paced; a signed log URL is not."""
        hdr = {"Accept": "application/vnd.github+json", "User-Agent": "ci-stats"}
        if auth and self.token:
            hdr["Authorization"] = "Bearer " + self.token
        paced = url.startswith(API)
        if paced:
            self._pace(url)
        self.requests += 1
        try:
            r = self._send(urllib.request.Request(url, headers=hdr))
        except urllib.error.HTTPError as e:
            if paced:
                self._note(url, e.headers)
            raise
        if paced:
            self._note(url, getattr(r, "headers", None))
        return r

    def get_json(self, path, params=None, absent=()):
        """The JSON of `path`; None (not cached) for an HTTP code in `absent`."""
        url = API + path
        if params:
            url += "?" + urllib.parse.urlencode(sorted(params.items()), safe=".:+")
        f = self._path("json", url, "json")
        if os.path.exists(f):
            with open(f) as fh:
                return json.load(fh)
        tries = 0
        while True:
            try:
                with self._open(url) as r:
                    data = json.load(r)
                break
            except urllib.error.HTTPError as e:
                if e.code in (401, 403, 429):
                    tries += 1
                    # waiting: the refusal was a spent budget, retry after the reset
                    if (self.on_limit == "wait" and e.code != 401 and tries < 4
                            and self.budget.get(self._resource(url), (1,))[0] <= self.reserve):
                        continue
                    how = "with the token" if self.token else "without a token"
                    raise Unavailable(f"{url}: HTTP {e.code} {how}")
                if e.code in absent:
                    return None
                raise SystemExit(f"ci_stats: {url}: HTTP {e.code}")
        with open(f, "w") as fh:
            json.dump(data, fh)
        return data

    def get_annotations(self, job_id):
        """The check run's annotations (the job id is the check-run id), all
        pages, or None when the job has none to read (404). Needs no token."""
        out, page = [], 1
        while True:
            d = self.get_json(f"/repos/{self.repo}/check-runs/{job_id}/annotations",
                              {"per_page": 100, "page": page}, absent=(404, 410))
            if d is None:
                return None
            out += d
            if len(d) < 100:
                return out
            page += 1

    def get_log(self, job_id):
        """The job's log text ("" for an expired one), or None when it is not
        cached and there is no token: the logs endpoint needs one."""
        url = f"{API}/repos/{self.repo}/actions/jobs/{job_id}/logs"
        f = self._path("log", url, "txt")
        if os.path.exists(f):
            with open(f, errors="replace") as fh:
                return fh.read()
        if not self.token:
            return None
        text = ""
        try:
            with self._open(url) as r:
                text = r.read().decode("utf-8", "replace")
        except Unavailable:
            return None                      # budget spent (stop): not cached
        except urllib.error.HTTPError as e:
            if e.code in (301, 302, 303, 307, 308):
                # the log lives on a signed URL: no token goes there
                try:
                    with self._open(e.headers["Location"], auth=False) as r:
                        text = r.read().decode("utf-8", "replace")
                except urllib.error.HTTPError:
                    text = ""
            elif e.code in (403, 429):
                return None                  # rate limit: not cached, unknown
            elif e.code not in (404, 410):   # an expired log stays empty
                raise SystemExit(f"ci_stats: {url}: HTTP {e.code}")
        with open(f, "w") as fh:
            fh.write(text)
        return text


def fetch_all(api, since, until, slice_h=6, gaps=None, workflow=WORKFLOW, cut=None):
    """(runs, jobs_by_run, pulls) of the window, from the API object.

    A request the API refuses (Unavailable: rate limit without a token) does
    not end the run: what it would have brought is left out and named in
    `gaps` (a list, appended to), and pulls is None when they are unknown.
    `cut` (a list, appended to) gets one word per fetch the limit cut."""
    gaps = [] if gaps is None else gaps
    cut = [] if cut is None else cut
    repo = api.repo
    runs, seen = [], set()
    try:
        _fetch_runs(api, repo, since, until, slice_h, runs, seen, workflow)
    except Unavailable as e:
        gaps.append(f"runs: the listing stopped after {len(runs)} run(s) ({e})")
        cut.append("the runs listing")
    jobs = {}
    for r in runs:
        try:
            jobs[r["id"]] = _fetch_jobs(api, repo, r["id"])
        except Unavailable as e:
            gaps.append(f"jobs of {len(runs) - len(jobs)} run(s) from run {r['id']} on ({e})")
            cut.append("the jobs of the runs")
            break
    try:
        pulls = _fetch_pulls(api, repo, since, until)
    except Unavailable as e:
        gaps.append(f"merged pull requests ({e})")
        cut.append("the merged pull requests")
        pulls = None
    return runs, jobs, pulls


def _fetch_runs(api, repo, since, until, slice_h, runs, seen, workflow=WORKFLOW):
    t = since
    while t < until:
        e = min(t + slice_h * 3600, until)
        rng = f"{iso(t)}..{iso(e - 1)}"
        page = 1
        while True:
            d = api.get_json(f"/repos/{repo}/actions/workflows/{workflow}/runs",
                             {"created": rng, "per_page": 100, "page": page})
            got = d.get("workflow_runs", [])
            for r in got:
                if r["id"] not in seen:
                    seen.add(r["id"])
                    runs.append(r)
            if len(got) < 100:
                break
            page += 1
        t = e


def _fetch_jobs(api, repo, run_id):
    page, js = 1, []
    while True:
        d = api.get_json(f"/repos/{repo}/actions/runs/{run_id}/jobs",
                         {"filter": "latest", "per_page": 100, "page": page})
        got = d.get("jobs", [])
        js += got
        if len(got) < 100:
            return js
        page += 1


def _fetch_pulls(api, repo, since, until):
    """Pull requests merged into main in [since, until], by the search API
    (`is:pr is:merged merged:A..B`: a few requests, not the whole closed list).
    Each result is {"number", "merged_at"}."""
    q = f"repo:{repo} is:pr is:merged base:main merged:{iso(since)}..{iso(until)}"
    pulls, page = [], 1
    while True:
        d = api.get_json("/search/issues",
                         {"q": q, "sort": "created", "order": "asc",
                          "per_page": 100, "page": page})
        got = d.get("items", [])
        for it in got:
            pulls.append({"number": it["number"],
                          "merged_at": (it.get("pull_request") or {}).get("merged_at")})
        if len(got) < 100 or len(pulls) >= d.get("total_count", 0):
            break
        page += 1
    return pulls


# ---------------------------------------------------------------- public pages

WEB = "https://github.com"


class Site:
    """Read-only GET of public github.com pages (no token, no API budget),
    cached under `cache`, paced: at least `interval` seconds between two
    uncached requests, and a 429/503 answer waits its Retry-After (doubling
    from 60 s without one) up to `max_wait` seconds in all before raising
    Unavailable. A page that can still change (a run list, a run or job not
    finished) is cached for `ttl` seconds only; get's `final` says whether a
    page may stay for good. `send`, `sleep` and `clock` are injectable for
    the self-test."""

    public_pages = True     # measure() takes the page path for this source

    def __init__(self, cache, repo="signal-slot/yakogl", interval=1.0, max_wait=3600,
                 ttl=1800, send=None, sleep=time.sleep, clock=time.time):
        self.cache, self.repo = cache, repo
        self.interval, self.max_wait, self.ttl = interval, max_wait, ttl
        self.sleep, self.clock = sleep, clock
        self.send = send or self._send
        self.requests = 0
        self.waited = 0.0
        self.last = None
        self.token = None
        os.makedirs(cache, exist_ok=True)

    def _path(self, url):
        return os.path.join(self.cache, "html-" + hashlib.sha1(url.encode()).hexdigest()[:16]
                            + ".html")

    @staticmethod
    def _send(url):
        """(status, headers, text) of a GET."""
        req = urllib.request.Request(url, headers={"User-Agent": "ci-stats",
                                                   "Accept": "text/html"})
        try:
            with urllib.request.urlopen(req, timeout=120) as r:
                return r.status, r.headers, r.read().decode("utf-8", "replace")
        except urllib.error.HTTPError as e:
            return e.code, e.headers, ""

    def url(self, path, params=None):
        u = f"{WEB}/{self.repo}{path}"
        if params:
            u += "?" + urllib.parse.urlencode(params)
        return u

    def get(self, path, params=None, final=None):
        """The page's text, or None for a 404. `final(text)`: True when the
        page will not change any more (kept for good), else kept `ttl` s."""
        url = self.url(path, params)
        f = self._path(url)
        if os.path.exists(f):
            keep = f + ".final"
            if os.path.exists(keep) or self.clock() - os.path.getmtime(f) < self.ttl:
                with open(f, errors="replace") as fh:
                    return fh.read()
        backoff, waited = 60.0, 0.0
        while True:
            if self.last is not None:
                d = self.interval - (self.clock() - self.last)
                if d > 0:
                    self.sleep(d)
            self.requests += 1
            code, headers, text = self.send(url)
            self.last = self.clock()
            if code == 200:
                break
            if code == 404:
                return None
            if code in (429, 502, 503, 504):
                try:
                    d = float((headers or {}).get("Retry-After") or backoff)
                except ValueError:
                    d = backoff
                backoff = min(backoff * 2, 900)
                if waited + d > self.max_wait:
                    raise Unavailable(f"{url}: HTTP {code}, still refused after "
                                      f"{waited:.0f} s of waiting")
                print(f"ci_stats: {url}: HTTP {code}, waiting {d:.0f} s", file=sys.stderr)
                self.sleep(d)
                waited += d
                self.waited += d
                continue
            raise Unavailable(f"{url}: HTTP {code}")
        with open(f, "w") as fh:
            fh.write(text)
        if final and final(text):
            open(f + ".final", "w").close()
        elif os.path.exists(f + ".final"):
            os.remove(f + ".final")
        return text


def embedded_json(text, key):
    """The React payload of a page (<script data-target="react-app.embeddedData">)
    whose JSON holds `key`, or None."""
    for m in re.finditer(r'<script type="application/json"[^>]*react-app\.embeddedData[^>]*>'
                         r'(.*?)</script>', text, re.S):
        if key not in m.group(1):
            continue
        try:
            return json.loads(m.group(1))
        except ValueError:
            continue
    return None


def _find(obj, key):
    """The first value of `key` in a nested dict/list."""
    stack = [obj]
    while stack:
        o = stack.pop(0)
        if isinstance(o, dict):
            if key in o:
                return o[key]
            stack += list(o.values())
        elif isinstance(o, list):
            stack += o
    return None


_CONCL = {"WORKFLOW_RUN_CONCLUSION_SUCCESS": "success", "WORKFLOW_RUN_CONCLUSION_FAILURE": "failure",
          "WORKFLOW_RUN_CONCLUSION_CANCELLED": "cancelled", "WORKFLOW_RUN_CONCLUSION_SKIPPED": "skipped",
          "WORKFLOW_RUN_CONCLUSION_TIMED_OUT": "timed_out", "WORKFLOW_RUN_CONCLUSION_NEUTRAL": "neutral",
          "WORKFLOW_RUN_CONCLUSION_STARTUP_FAILURE": "startup_failure",
          "WORKFLOW_RUN_CONCLUSION_ACTION_REQUIRED": "action_required"}


def html_event(text):
    """The API's event name of a trigger as the pages word it ('Pull request',
    'Triggered via pull request', 'Scheduled', 'Manually run by ...')."""
    t = (text or "").strip().lower()
    if "pull request" in t or "pull_request" in t:
        return "pull_request"
    if "schedule" in t:
        return "schedule"
    if "manual" in t or "dispatch" in t:
        return "workflow_dispatch"
    if "push" in t:
        return "push"
    return t.replace(" ", "_") or None


def parse_run_list(text):
    """(runs, total pages) of a workflow's run list page; each run in the
    API's shape: id, run_number, created_at, head_branch, event, status,
    conclusion. ([], 0) for a page without the list."""
    d = embedded_json(text, "workflowRuns")
    if d is None:
        return [], 0
    out = []
    for r in _find(d, "workflowRuns") or []:
        st = r.get("state") or {}
        status = (st.get("status") or "").replace("WORKFLOW_RUN_STATUS_", "").lower()
        br = (r.get("branch") or {})
        name = br.get("title") or re.sub(r"^refs/heads/", "", br.get("name") or "")
        out.append({"id": int(r["id"]), "run_number": r.get("runNumber"),
                    "created_at": (r.get("createdAt") or {}).get("timestamp"),
                    "head_branch": name or None,
                    "event": html_event((r.get("description") or {}).get("primaryText")),
                    "status": status or None,
                    "conclusion": _CONCL.get(st.get("conclusion"))})
    return out, int(_find(d, "totalPages") or 0)


def parse_pull_list(text):
    """(pulls, total pages) of a pull request search page: number, merged_at."""
    d = embedded_json(text, "mergedAt")
    if d is None:
        return [], 0
    out = [{"number": p.get("number"), "merged_at": p.get("mergedAt")}
           for p in _find(d, "results") or [] if isinstance(p, dict) and "number" in p]
    return out, int(_find(d, "totalPages") or 0)


def _text(fragment):
    t = re.sub(r"<br\s*/?>", "\n", fragment)
    t = html.unescape(re.sub(r"<[^>]+>", "", t))
    return "\n".join(x.strip() for x in t.strip().splitlines())


def parse_annotations(text):
    """The <annotation-message> elements of a run or job page: job id (from
    its link), title (the <strong>: the notice's title, or the job's name for
    an annotation without one) and message."""
    out = []
    for m in re.finditer(r"<annotation-message\b(.*?)</annotation-message>", text, re.S):
        body = m.group(1)
        job = re.search(r"/job/(\d+)", body)
        title = re.search(r"<strong>(.*?)</strong>", body, re.S)
        msg = re.search(r'annotation-message\.annotationContainer"[^>]*>\s*<div>(.*?)</div>\s*</div>',
                        body, re.S)
        out.append({"job": int(job.group(1)) if job else None,
                    "title": _text(title.group(1)) if title else None,
                    "message": _text(msg.group(1)) if msg else ""})
    return out


_JOB_LABEL = (("completed successfully", "success"), ("failed", "failure"),
              ("cancelled", "cancelled"), ("timed out", "timed_out"), ("skipped", "skipped"),
              ("neutral", "neutral"))


def parse_run_page(text, run_id):
    """{"event", "jobs": [{"id", "name", "conclusion"}], "annotations"} of a run
    page; a job still running has conclusion None."""
    ev = re.search(r"Triggered via\s+([^<]+?)\s*<", text)
    jobs, seen = [], set()
    pat = re.compile(r'id="workflow-job-name-[^"]*"\s+href="[^"]*/actions/runs/%d/job/(\d+)"'
                     % int(run_id))
    ms = list(pat.finditer(text))
    for i, m in enumerate(ms):
        jid = int(m.group(1))
        if jid in seen:
            continue
        seen.add(jid)
        seg = text[m.end():ms[i + 1].start() if i + 1 < len(ms) else m.end() + 6000]
        name = re.search(r'streaming-graph-job\.name">\s*(.*?)\s*</span>', seg, re.S)
        label = re.search(r'aria-label="([^"]*)"', seg)
        concl = None
        if label:
            lab = label.group(1).lower()
            concl = next((c for k, c in _JOB_LABEL if lab.startswith(k)), None)
        jobs.append({"id": jid, "name": _text(name.group(1)) if name else None,
                     "conclusion": concl})
    return {"event": html_event(ev.group(1)) if ev else None, "jobs": jobs,
            "annotations": parse_annotations(text)}


def parse_job_page(text):
    """{"completed", "steps": [{"name", "number", "conclusion", "started_at",
    "completed_at"}], "annotations"} of a job page (<check-step> elements)."""
    steps = []
    for m in re.finditer(r"<check-step\b([^>]*)>", text):
        a = dict((k, html.unescape(v)) for k, v in re.findall(r'(data-[\w-]+)="([^"]*)"', m.group(1)))
        steps.append({"name": a.get("data-name"), "number": int(a.get("data-number") or 0),
                      "conclusion": a.get("data-conclusion") or None,
                      "started_at": a.get("data-started-at") or None,
                      "completed_at": a.get("data-completed-at") or None})
    st = re.search(r'<check-steps\b[^>]*data-job-status="([^"]*)"', text)
    return {"completed": bool(st and st.group(1) == "completed"), "steps": steps,
            "annotations": parse_annotations(text)}


def job_of(meta, page):
    """A job in the API's shape from the run page's entry and its job page:
    started_at / completed_at are its first step's start and last step's end."""
    starts = [s["started_at"] for s in page["steps"] if s["started_at"]]
    ends = [s["completed_at"] for s in page["steps"] if s["completed_at"]]
    done = page["completed"] and bool(ends)
    return {"id": meta["id"], "name": meta["name"] or "", "conclusion": meta["conclusion"],
            "started_at": min(starts, key=parse_ts) if starts else None,
            "completed_at": max(ends, key=parse_ts) if done else None,
            "steps": page["steps"], "runner_name": None}


def html_query(since, until, branch=None, event=None):
    q = [f"created:{iso(since)}..{iso(until - 1)}"]
    if branch:
        q.append(f"branch:{branch}")
    if event:
        q.append(f"event:{event}")
    return " ".join(q)


def fetch_html(site, since, until, gaps=None, workflow=WORKFLOW, cut=None,
               branch=None, event=None):
    """(runs, jobs_by_run, pulls, notices) of the window from public pages: the
    run list filtered by created:A..B (and branch:/event:), each run's page
    (its jobs, their verdicts), the check job's page (steps; its notices are
    its annotations) and the pull request search pages (is:merged merged:A..B).
    A page still refused after Site's waiting ends that part; what it would
    have brought is named in `gaps`, and `cut` gets one word per part cut."""
    gaps = [] if gaps is None else gaps
    cut = [] if cut is None else cut
    old = site.clock() - until > 6 * 3600       # a window well past: its pages settle
    runs, seen, page, pages = [], set(), 1, 1
    q = html_query(since, until, branch, event)
    try:
        while page <= pages:
            text = site.get(f"/actions/workflows/{workflow}", {"query": q, "page": page},
                            final=lambda t: old and all(r["status"] == "completed"
                                                        for r in parse_run_list(t)[0]))
            got, pages = parse_run_list(text or "")
            if not got:
                break
            for r in got:
                t = parse_ts(r["created_at"])
                if r["id"] not in seen and t is not None and since <= t < until:
                    seen.add(r["id"])
                    runs.append(r)
            page += 1
    except Unavailable as e:
        gaps.append(f"runs: the run list stopped after {len(runs)} run(s) ({e})")
        cut.append("the runs listing")
    runs.sort(key=lambda r: r["id"])
    jobs, notices = {}, {}
    for r in runs:
        try:
            text = site.get(f"/actions/runs/{r['id']}",
                            final=lambda t, rid=r["id"]: all(
                                j["conclusion"] for j in parse_run_page(t, rid)["jobs"]))
            rp = parse_run_page(text or "", r["id"])
            if rp["event"]:
                r["event"] = rp["event"]
            js = []
            for meta in rp["jobs"]:
                if meta["conclusion"] == "skipped" or (meta["name"] or "").split(" ")[0] != "check":
                    js.append({"id": meta["id"], "name": meta["name"] or "",
                               "conclusion": meta["conclusion"], "started_at": None,
                               "completed_at": None, "steps": []})
                    continue
                jt = site.get(f"/actions/runs/{r['id']}/job/{meta['id']}",
                              final=lambda t: parse_job_page(t)["completed"])
                jp = parse_job_page(jt or "")
                js.append(job_of(meta, jp))
                # the run page names a notice by its title; the job page by its step
                notices[meta["id"]] = parse_notices(
                    [a for a in rp["annotations"] if a["job"] == meta["id"]])
            jobs[r["id"]] = js
        except Unavailable as e:
            gaps.append(f"jobs of {len(runs) - len(jobs)} run(s) from run {r['id']} on ({e})")
            cut.append("the jobs of the runs")
            break
    pulls, page, pages = [], 1, 1
    q = f"is:pr is:merged base:main merged:{iso(since)}..{iso(until)}"
    try:
        while page <= pages:
            text = site.get("/pulls", {"q": q, "page": page}, final=lambda t: old)
            got, pages = parse_pull_list(text or "")
            if not got:
                break
            pulls += got
            page += 1
    except Unavailable as e:
        gaps.append(f"merged pull requests ({e})")
        cut.append("the merged pull requests")
        pulls = None
    return runs, jobs, pulls, notices

# ---------------------------------------------------------------- log parser

_TS = re.compile(r"^\d{4}-\d\d-\d\dT[\d:.]+Z ?")
_ANSI = re.compile(r"\x1b\[[0-9;]*[A-Za-z]")
# 'check.sh: --changed <base>: N path(s), scopes: <x>' (older gate) or
# '..., <reason>' ('every row: ...' / 'reads record of <sha>: ...'), as _NSCOPE reads it
_SCOPE = re.compile(r"check\.sh: --changed (\S+): (\d+) path\(s\), (?:scopes: )?(.*?)\s*$")
_EVERY = re.compile(r"^\s+every row: (\S+)")
# change.sh prints no reason on the path-count line ('check.sh: --changed <base>:
# N path(s)'); it comes on the lines after it, in one of these forms:
#   '      every row: <path> (<why>)'                   (the check engine's change)
#   'check.sh: ...: every row: <why>' / '...not used, every row: ...' (no usable reads record)
#   'check.sh: reads record of <sha>: ...'              (narrowed by the record)
_SCOPE_NOREASON = re.compile(r"check\.sh: --changed (\S+): (\d+) path\(s\)\s*$")
_REASON_EVERY = re.compile(r"^\s+every row: (.*?)\s*$")
_REASON_EVERY_SH = re.compile(r"^check\.sh: (.*?)\bevery row(?::\s*(.*?))?\s*$")
_REASON_READS = re.compile(r"^check\.sh: (reads record of \S+?: .*?)\s*$")
_ROW2 = re.compile(r"^(ok|FAIL|gap)\s+(.*?)\s*\[(\d+)s\]\s*$")
_FAILNOTIME = re.compile(r"^FAIL\s+(\S.*?)\s*$")
_SUMMARY = re.compile(r"(\d+) ok, (\d+) failed, (\d+) gap\(s\)")
_BUILT = re.compile(r"^built\s+(\S+)")
_FAILED = re.compile(r"^failed\s+(\S+?):?\s+(.*)$")
_TIMEOUT = re.compile(r"exceeded the maximum execution time")


# change.sh's count line, in a log (after 'check.sh: ', or on the older
# path-count line) and in the scope text of a notice or of parse_log
_READS_COUNTS = (r"reads record of ([0-9a-f]+): (\d+) row\(s\) answer by what they read, "
                 r"(\d+) of them reached")
_LOG_COUNTS = re.compile(r"^check\.sh: (?:--changed \S+: \d+ path\(s\), )?" + _READS_COUNTS)
_SCOPE_COUNTS = re.compile(r"^" + _READS_COUNTS)


def reads_counts(m):
    """{"commit","answered","reached"} of a count-line match, or None."""
    return {"commit": m.group(1), "answered": int(m.group(2)),
            "reached": int(m.group(3))} if m else None


def is_full_scope(scope):
    """True for 'all' (older gate) and 'every row: ...' (current): a full-scope run."""
    return bool(re.search(r"\ball\b|^every row\b", scope or ""))


def clean_lines(text):
    for ln in text.splitlines():
        yield _ANSI.sub("", _TS.sub("", ln, count=1)).rstrip("\r")


def run_kind(event, workflow):
    """The class of a run, from its event and workflow: pr, nightly (the
    gate's schedule), by_hand (workflow_dispatch, on any branch),
    main_watch (main-watch.yml's own runs) or other."""
    if event == "pull_request":
        return "pr"
    if event == "workflow_dispatch":
        return "by_hand"
    if event == "schedule":
        return "main_watch" if workflow == SKIP_WORKFLOW else "nightly"
    return "other"


def parse_log(text):
    out = {"base": None, "paths": None, "scopes": None, "every_row": [],
           "rows": {}, "fail_rows": [], "summary": None, "built": [],
           "env_failed": [], "timeout_text": False, "have_log": bool(text),
           "reads": None}
    pending = False  # a path-count line without a reason was seen; its reason follows
    for ln in clean_lines(text):
        if _TIMEOUT.search(ln):
            out["timeout_text"] = True
        if out["reads"] is None:     # the gate's own line comes before any row
            out["reads"] = reads_counts(_LOG_COUNTS.match(ln))
        m = _SCOPE.search(ln)
        if m:
            out["base"], out["paths"], out["scopes"] = m.group(1), int(m.group(2)), m.group(3)
            pending = False
            continue
        m = _SCOPE_NOREASON.search(ln)
        if m:
            out["base"], out["paths"], out["scopes"] = m.group(1), int(m.group(2)), None
            pending = True
            continue
        if pending:
            m = _REASON_EVERY.match(ln)
            m2 = _REASON_EVERY_SH.match(ln)
            if m or m2:
                why = m.group(1) if m else (m2.group(2) or m2.group(1).rstrip(": ,"))
                out["scopes"], pending = "every row: " + why, False
            else:
                m = _REASON_READS.match(ln)
                if m:
                    out["scopes"], pending = m.group(1), False
            if _ROW2.match(ln) or _SUMMARY.search(ln):
                pending = False
        m = _EVERY.match(ln)
        if m:
            out["every_row"].append(m.group(1))
            continue
        m = _ROW2.match(ln)
        if m:
            kind, label, secs = m.group(1), m.group(2), int(m.group(3))
            if kind == "FAIL":
                label = re.sub(r":\s.*$", "", label)  # "label: N warning(s)"
                out["fail_rows"].append(label)
            out["rows"][label] = secs
            continue
        m = _FAILNOTIME.match(ln)
        if m:
            out["fail_rows"].append(re.sub(r":\s.*$", "", m.group(1)))
            continue
        m = _SUMMARY.search(ln)
        if m:
            out["summary"] = [int(x) for x in m.groups()]
        m = _BUILT.match(ln)
        if m:
            out["built"].append(m.group(1))
        m = _FAILED.match(ln)
        if m:
            out["env_failed"].append(m.group(1) + ": " + m.group(2))
    out["fail_rows"] = list(dict.fromkeys(out["fail_rows"]))
    return out


# The check job's notices (gate.yml `::notice title=...`), read as check-run
# annotations. Titles and message formats are fixed by the gate:
#   gate-scope       the scope line ('5 path(s), scopes: all'), 'none' for a full run
#   gate-failed-rows 'rows:' and one failed row name per line, or 'none'; the
#                    older form is the names separated by single spaces
#                    (a row name with a space is split there, unavoidably)
#   gate-slow-rows   '<row>=<seconds>' joined by ', ', longest first, or 'none'
NOTICE_TITLES = ("gate-scope", "gate-failed-rows", "gate-slow-rows")
# '5 path(s), scopes: all' (older gate), or the line change.sh prints today:
# '3 path(s), every row: <path> (<reason>)' / '4 path(s), reads record of <sha>: ...'
_NSCOPE = re.compile(r"^(\d+) path\(s\), (?:scopes: )?(.*?)\s*$")


def parse_notices(annotations):
    """{"scope","paths","failed","slow"} of a job's annotations, or None when it
    has none of the three notices (a run from before the gate wrote them).
    scope is None when the notice is missing or 'none' (a full run has no scope
    line); failed is a list ([] for 'none'); slow is {row: seconds}. Never guessed."""
    got = {}
    for a in annotations or []:
        t = a.get("title")
        if t in NOTICE_TITLES and t not in got:
            got[t] = (a.get("message") or "").strip()
    if not got:
        return None
    out = {"scope": None, "paths": None, "failed": None, "slow": None}
    m = _NSCOPE.match(got.get("gate-scope", ""))
    if m:
        out["paths"], out["scope"] = int(m.group(1)), m.group(2)
    f = got.get("gate-failed-rows")
    if f is not None:
        if f == "none":
            out["failed"] = []
        elif f.startswith("rows:\n") or f == "rows:":
            out["failed"] = [x.strip() for x in f.split("\n")[1:] if x.strip()]
        else:
            out["failed"] = f.split()  # older runs: single spaces between
    sl = got.get("gate-slow-rows")
    if sl is not None:
        rows = {}
        for ent in ([] if sl == "none" else sl.split(", ")):
            name, sep, n = ent.rpartition("=")
            if sep and name and n.strip().isdigit():
                rows[name.strip()] = int(n)
        out["slow"] = rows
    return out


def notices_of(api, jobs, runs, gaps, have_log):
    """job id -> parse_notices(...) for each check job with no log text to
    read (have_log(job id) false). A refused request ends the reading, named
    in gaps; the jobs not read stay unknown."""
    out = {}
    for r in runs:
        j = check_job(jobs.get(r["id"], []))
        if not j or have_log(j["id"]):
            continue
        try:
            out[j["id"]] = parse_notices(api.get_annotations(j["id"]))
        except Unavailable as e:
            gaps.append(f"check-run annotations from job {j['id']} on ({e}); "
                        "rerun with the same --cache")
            break
    return out


# ---------------------------------------------------------------- analysis

def check_job(jobs):
    for j in jobs:
        if j.get("name", "").split(" ")[0] == "check" and j.get("started_at") \
                and j.get("completed_at"):
            return j
    return None


def step_secs(s):
    a, b = parse_ts(s.get("started_at")), parse_ts(s.get("completed_at"))
    return (b - a) if a and b else None


# the environment step's names in the jobs API: the workflow's own inline step
# before the shared action, and the shared gate-env action's step since
# (.github/actions/gate-env/action.yml, used by gate.yml and main-watch.yml;
# the jobs API lists it under the workflow-level step name).
ENV_STEP_PREFIXES = ("the project environment", "the gate environment")


def env_step(job):
    for s in job.get("steps") or []:
        if s.get("name", "").startswith(ENV_STEP_PREFIXES):
            return step_secs(s)
    return None


def workflow_timeout(name, root=None):
    """timeout-minutes of the `check` job of .github/workflows/<name>, read
    from the tree; None when the file or the key is not there."""
    base = os.path.basename(name)
    root = root or os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
    try:
        with open(os.path.join(root, ".github", "workflows", base)) as f:
            text = f.read()
    except OSError:
        return None
    m = re.search(r"^  check:\s*\n(?:(?:    .*|\s*)\n)*?    timeout-minutes:\s*(\d+)",
                  text, re.M)
    return int(m.group(1)) if m else None


def skip_state(job):
    """main-watch: "skipped" when the tools/check.sh step was skipped (main
    unchanged: the job ended after main_watch.py), "ran" when it started,
    "unknown" when the job has no such step or it never reached it."""
    for s in job.get("steps") or []:
        if s.get("name", "").startswith(SKIP_STEP):
            if s.get("conclusion") == "skipped":
                return "skipped"
            return "ran" if s.get("started_at") else "unknown"
    return "unknown"


def hit_timeout(job, secs, log, limit=None):
    """A cancelled job the job's timeout-minutes ended: the job or one of its
    steps lasted (within a minute) TIMEOUT_MIN, or the log says so. Other
    cancellations (a newer push, by hand) are shorter and say nothing."""
    if (job.get("conclusion") or "") not in ("cancelled", "timed_out"):
        return False
    lim = ((limit or TIMEOUT_MIN) - 1) * 60
    steps = [step_secs(s) or 0 for s in job.get("steps") or []]
    return secs >= lim or max(steps, default=0) >= lim or log["timeout_text"]


def concurrency(intervals, lo, hi):
    """Time-weighted max, mean and p90 of the count of overlapping intervals
    inside [lo, hi]."""
    ev = []
    for a, b in intervals:
        a, b = max(a, lo), min(b, hi)
        if b > a:
            ev += [(a, 1), (b, -1)]
    ev.sort()
    cur, last, weight, mx = 0, lo, {}, 0
    for t, d in ev:
        if t > last:
            weight[cur] = weight.get(cur, 0) + (t - last)
            last = t
        cur += d
        mx = max(mx, cur)
    if hi > last:
        weight[cur] = weight.get(cur, 0) + (hi - last)
    total = sum(weight.values()) or 1
    mean = sum(k * w for k, w in weight.items()) / total
    acc, p90 = 0, 0
    for k in sorted(weight):
        acc += weight[k]
        p90 = k
        if acc >= 0.9 * total:
            break
    return {"max": mx, "mean": mean, "p90": p90}


def _days(since, until):
    """The UTC days the window touches, in order."""
    d, out = dt.datetime.fromtimestamp(since, dt.timezone.utc).date(), []
    last = dt.datetime.fromtimestamp(max(until - 1, since), dt.timezone.utc).date()
    while d <= last:
        out.append(d.isoformat())
        d += dt.timedelta(days=1)
    return out


def analyze(runs, jobs_by_run, pulls, logs, since, until, rows_wanted=None,
            same_main_hours=6.0, left_out=None, timeout_min=None, workflow=WORKFLOW,
            notices=None):
    """logs: job id -> log text (a job missing from it, or None, has no log
    to read: its scope is unknown, never guessed). pulls None: the merged
    pull requests are unknown. left_out: the measures the caller could not
    fetch, kept in the report. notices: job id -> parse_notices() for the jobs
    read from annotations instead of a log (a job absent from it, or None, has
    none to read: its scope stays unknown). Returns the report as plain data."""
    notices = notices or {}
    rows_wanted = DEFAULT_ROWS if rows_wanted is None else rows_wanted
    recs = []
    for r in runs:
        j = check_job(jobs_by_run.get(r["id"], []))
        if not j:
            continue
        a, b = parse_ts(j["started_at"]), parse_ts(j["completed_at"])
        dur = max(b - a, 0)
        text = logs.get(j["id"])
        log = parse_log(text or "")
        log["fetched"] = text is not None
        nt = notices.get(j["id"]) if text is None else None
        if nt and nt["scope"] is not None:
            log["paths"], log["scopes"] = nt["paths"], nt["scope"]
            log["reads"] = reads_counts(_SCOPE_COUNTS.match(nt["scope"]))
        concl = j.get("conclusion") or "unknown"
        timeout = hit_timeout(j, dur, log, timeout_min)
        evt = r.get("event", "")
        recs.append({
            "run": r["id"], "job": j["id"], "branch": r.get("head_branch"),
            "event": evt, "kind": run_kind(evt, workflow),
            "created": parse_ts(r.get("created_at")), "start": a, "end": b,
            "secs": dur, "conclusion": concl, "timeout": timeout,
            "runner": j.get("runner_name"), "env_secs": env_step(j),
            "notice": nt, "notice_tried": j["id"] in notices and text is None,
            "skip": skip_state(j) if workflow == SKIP_WORKFLOW else None,
            "log": log})
    # failing rows shared with other branches' runs at about the same main
    win = same_main_hours * 3600
    for rec in recs:
        rec["fail_detail"] = []
        for row in rec["log"]["fail_rows"]:
            shared = any(o is not rec and o["branch"] != rec["branch"]
                         and row in o["log"]["fail_rows"]
                         and abs((o["created"] or 0) - (rec["created"] or 0)) <= win
                         for o in recs)
            rec["fail_detail"].append({"row": row, "shared": shared})

    def secs(rs):
        return [x["secs"] for x in rs]

    merged = [p for p in pulls or [] if p.get("merged_at")
              and since <= parse_ts(p["merged_at"]) < until]
    known_pulls = pulls is not None
    days = max((until - since) / 86400.0, 1e-9)
    total_h = sum(secs(recs)) / 3600.0
    by_conc = {}
    for c in sorted({x["conclusion"] for x in recs}):
        rs = [x for x in recs if x["conclusion"] == c]
        by_conc[c] = {"runs": len(rs), "hours": sum(secs(rs)) / 3600.0,
                      "verdict_min": {k: (v / 60 if v is not None else None)
                                      for k, v in dist(secs(rs)).items() if k != "n"}}
    ivs = [(x["start"], x["end"]) for x in recs]
    m = {
        "window": {"since": iso(since), "until": iso(until), "days": days},
        "time_to_verdict_min": {c: {"n": by_conc[c]["runs"], **by_conc[c]["verdict_min"]}
                                for c in by_conc},
        "machine_hours": total_h,
        "merged_prs": len(merged) if known_pulls else None,
        "merged_prs_per_day": len(merged) / days if known_pulls else None,
        "machine_hours_per_merged_pr": total_h / len(merged) if merged else None,
        "machine_hours_per_day": total_h / days,
        "vms_at_once": {
            "all": concurrency(ivs, since, until),
            "pull_request": concurrency([(x["start"], x["end"]) for x in recs
                                         if x["kind"] == "pr"], since, until),
            **{k: concurrency([(x["start"], x["end"]) for x in recs
                               if x["kind"] == k], since, until)
               for k in ("nightly", "by_hand", "main_watch")}},
    }
    per_day = {}
    for x in recs:
        d = per_day.setdefault(day_of(x["start"]), {"runs": 0, "hours": 0.0, "merged": 0})
        d["runs"] += 1
        d["hours"] += x["secs"] / 3600.0
    for p in merged:
        d = per_day.setdefault(day_of(parse_ts(p["merged_at"])),
                               {"runs": 0, "hours": 0.0, "merged": 0})
        d["merged"] += 1
    na = [x for x in recs if x["skip"] == "skipped"]    # no scope line by design
    scoped = [x for x in recs if x["log"]["scopes"] is not None]
    allr = [x for x in scoped if is_full_scope(x["log"]["scopes"])]
    unknown = [x for x in recs if x["log"]["scopes"] is None and x not in na]
    every = {}
    for x in scoped:
        for p in dict.fromkeys(x["log"]["every_row"]):
            every[p] = every.get(p, 0) + 1
    rowstats = {}
    for name in rows_wanted:
        v = [s for x in recs for lbl, s in x["log"]["rows"].items() if name in lbl]
        rowstats[name] = {k: v2 for k, v2 in dist(v).items()}
    envs = [x for x in recs if x["env_secs"] is not None]
    slow_env = [x for x in envs if x["env_secs"] > ENV_SLOW_MIN * 60]
    cancelled = [x for x in recs if x["conclusion"] in ("cancelled", "timed_out")]
    tmo = [x for x in cancelled if x["timeout"]]
    # the acceptance measures, each with the run IDs it counted
    m["timeout"] = {"limit_min": timeout_min or TIMEOUT_MIN, "cancelled": len(cancelled),
                    "by_timeout": len(tmo), "other_cancelled": len(cancelled) - len(tmo),
                    "runs": [x["run"] for x in tmo]}
    m["full_scope"] = {
        "runs": len(recs), "known": len(scoped), "scopes_all": len(allr),
        "share_of_known": len(allr) / len(scoped) if scoped else None,
        "unknown": len(unknown),
        **({"n_a_skipped": len(na)} if workflow == SKIP_WORKFLOW else {}),
        "unknown_no_log": len([x for x in unknown if not x["log"]["fetched"]]),
        "unknown_no_scope_line": len([x for x in unknown if x["log"]["fetched"]]),
        "runs_all": [x["run"] for x in allr],
        "runs_unknown": [x["run"] for x in unknown]}
    m["reads_record"] = reads_report([x for x in recs if x not in na])
    m["environment_step"] = {
        "runs": len(envs), "no_step": len(recs) - len(envs),
        "min": {k: (v / 60 if v is not None and k != "n" else v)
                for k, v in dist([x["env_secs"] for x in envs]).items()},
        "over_min": ENV_SLOW_MIN, "over": len(slow_env),
        "runs_over": [{"run": x["run"], "min": x["env_secs"] / 60} for x in slow_env]}
    m["merged_per_day"] = (
        {d: sum(1 for p in merged if day_of(parse_ts(p["merged_at"])) == d)
         for d in _days(since, until)} if known_pulls else None)
    m["merged_pr_numbers"] = sorted(p.get("number") for p in merged) if known_pulls else None
    if workflow == SKIP_WORKFLOW:
        grp = {}
        for k in ("skipped", "ran", "unknown"):
            rs = [x for x in recs if x["skip"] == k]
            grp[k] = {"runs": len(rs), "hours": sum(secs(rs)) / 3600.0,
                      "run_ids": [x["run"] for x in rs]}
        m["main_watch"] = grp
    m["workflow"] = workflow
    m["run_ids"] = [x["run"] for x in sorted(recs, key=lambda x: x["run"])]
    m["left_out"] = list(left_out or [])
    return {
        "measures": m,
        "by_conclusion": by_conc,
        "per_day": dict(sorted(per_day.items())),
        "timeout_runs": [{"run": x["run"], "branch": x["branch"], "hours": x["secs"] / 3600.0,
                          "scopes": x["log"]["scopes"]} for x in recs if x["timeout"]],
        "scope": {"runs_with_scope_line": len(scoped), "scopes_all": len(allr),
                  "share_all": len(allr) / len(scoped) if scoped else None,
                  "every_row_paths": dict(sorted(every.items(), key=lambda kv: (-kv[1], kv[0])))},
        "failed_runs": [{"run": x["run"], "branch": x["branch"], "conclusion": x["conclusion"],
                         "rows": x["fail_detail"],
                         "only_shared": bool(x["fail_detail"])
                         and all(f["shared"] for f in x["fail_detail"]),
                         "env_failed": x["log"]["env_failed"]}
                        for x in recs if x["conclusion"] == "failure"],
        "rows": rowstats,
        "environment": {"runs": len(envs),
                        "secs": dist([x["env_secs"] for x in envs]),
                        "built_entries_runs": [{"run": x["run"], "secs": x["env_secs"],
                                                "built": x["log"]["built"]}
                                               for x in envs if x["log"]["built"]],
                        "failed_runs": [{"run": x["run"], "failed": x["log"]["env_failed"]}
                                        for x in recs if x["log"]["env_failed"]]},
        "notices": notice_report(recs),
        "runners": [{"run": x["run"], "job": x["job"], "runner": x["runner"],
                     "conclusion": x["conclusion"], "min": x["secs"] / 60.0} for x in recs],
    }


def reads_report(recs):
    """The reads-record measures over these runs; a run without a count line
    is unknown, never counted as zero rows."""
    have = [x for x in recs if x["log"]["reads"]]
    answered = [x["log"]["reads"]["answered"] for x in have]
    nonzero = [x for x in have if x["log"]["reads"]["answered"] > 0]
    half = [x for x in nonzero
            if 2 * x["log"]["reads"]["reached"] >= x["log"]["reads"]["answered"]]
    groups = {}
    for x in sorted(have, key=lambda x: (x["start"], x["run"])):
        if x["conclusion"] == "success":
            rr = x["log"]["reads"]
            groups.setdefault((rr["commit"], rr["answered"]), []).append(x)
    return {
        "per_run": [{"run": x["run"],
                     **(x["log"]["reads"]
                        or {"commit": None, "answered": None, "reached": None})}
                    for x in sorted(recs, key=lambda x: x["run"])],
        "known": len(have),
        "unknown": len(recs) - len(have),
        "answered": {"median": pct(answered, 50), "min": min(answered, default=None),
                     "max": max(answered, default=None)},
        "commits": len({x["log"]["reads"]["commit"] for x in have}),
        "half_of": len(nonzero), "half_reached": len(half),
        "share_half_reached": len(half) / len(nonzero) if nonzero else None,
        "runs_half_reached": [x["run"] for x in half],
        "passing": [{"commit": c, "answered": n, "runs": len(v),
                     "median_min": pct([x["secs"] for x in v], 50) / 60,
                     "run_ids": [x["run"] for x in v]}
                    for (c, n), v in groups.items()]}


def notice_report(recs):
    """What the check jobs' notices say: per failed row the runs that failed on
    it, per row the median of its seconds. Runs without notices stay unknown."""
    tried = [x for x in recs if x["notice_tried"]]
    have = [x for x in tried if x["notice"]]
    failed = [x for x in have if x["conclusion"] == "failure"]
    by_row, no_row = {}, []
    for x in failed:
        if x["notice"]["failed"]:
            for row in dict.fromkeys(x["notice"]["failed"]):
                by_row.setdefault(row, []).append(x["run"])
        elif x["notice"]["failed"] is not None:
            no_row.append(x["run"])
    secs = {}
    for x in have:
        for row, v in (x["notice"]["slow"] or {}).items():
            secs.setdefault(row, []).append(v)
    med = {r: pct(sorted(v), 50) for r, v in secs.items()}
    return {
        "read": len(tried), "with_notices": len(have),
        "without_notices": [x["run"] for x in tried if not x["notice"]],
        "failed_runs": len(failed),
        "failed_no_row": no_row,
        "failed_rows": {r: {"runs": len(v), "run_ids": v} for r, v in
                        sorted(by_row.items(), key=lambda kv: (-len(kv[1]), kv[0]))},
        "slow_rows": {r: {"n": len(secs[r]), "median": med[r], "max": max(secs[r])}
                      for r in sorted(secs, key=lambda r: (-med[r], r))}}


# ---------------------------------------------------------------- output

def f1(v):
    return "-" if v is None else f"{v:.1f}"


def measures_text(m):
    w = m["window"]
    o = [f"window {w['since']} .. {w['until']} ({w['days']:.2f} days)", "",
         "(1) time from the check job's start to its verdict, minutes"]
    for c, d in m["time_to_verdict_min"].items():
        o.append(f"    {c:<10} n={d['n']:<4} median {f1(d['median']):>7}  p90 {f1(d['p90']):>7}"
                 f"  max {f1(d['max']):>7}")
    merged = "unknown" if m["merged_prs"] is None else m["merged_prs"]
    o += ["", "(2) gate machine-hours per merged pull request",
          f"    {f1(m['machine_hours'])} machine-hours / {merged} merged = "
          f"{f1(m['machine_hours_per_merged_pr'])}   ({f1(m['machine_hours_per_day'])} h a day)",
          f"    pull requests merged per day: {f1(m['merged_prs_per_day'])}",
          "", "(3) gate jobs (VMs) running at once"]
    for k, d in m["vms_at_once"].items():
        o.append(f"    {k:<13} max {d['max']:<3} mean {d['mean']:.1f}  p90 {d['p90']}")
    t = m.get("timeout")
    if t:
        o += ["", f"(4) runs cancelled by the job's {t['limit_min']}-minute timeout: "
                  f"{t['by_timeout']} of {t['cancelled']} cancelled "
                  f"({t['other_cancelled']} cancelled otherwise)",
              "    runs: " + ids(t["runs"])]
    fs = m.get("full_scope")
    if fs and "n_a_skipped" in fs:
        o += ["", f"(5) full scope ('scopes: all'): {fs['scopes_all']} of {fs['known']} runs with "
                  f"a scope line = {share(fs['share_of_known'])}; n/a {fs['n_a_skipped']} "
                  f"(skipped early, no check.sh); unknown {fs['unknown']}",
              "    full-scope runs: " + ids(fs["runs_all"]),
              "    unknown runs: " + ids(fs["runs_unknown"])]
    elif fs:
        o += ["", f"(5) full scope ('scopes: all'): {fs['scopes_all']} of {fs['known']} runs with "
                  f"a scope line = {share(fs['share_of_known'])}; unknown {fs['unknown']} "
                  f"({fs['unknown_no_log']} without a log, "
                  f"{fs['unknown_no_scope_line']} whose log has no scope line)",
              "    full-scope runs: " + ids(fs["runs_all"]),
              "    unknown runs: " + ids(fs["runs_unknown"])]
    rr = m.get("reads_record")
    if rr:
        a = rr["answered"]
        o += ["", f"(5b) reads record: rows answered (N) over {rr['known']} runs: median "
                  f"{num(a['median'])} (range {num(a['min'])}-{num(a['max'])}), "
                  f"{rr['commits']} record commit(s); unknown {rr['unknown']} run(s)",
              f"    reached at least half of the answered rows: {rr['half_reached']} of "
              f"{rr['half_of']} runs = {share(rr['share_half_reached'])} "
              "(not the full-scope share above)",
              "    those runs: " + ids(rr["runs_half_reached"]),
              "    passing runs, median verdict minutes by record commit and N:"]
        o += passing_lines(rr, "        ") or ["        -"]
    mw = m.get("main_watch")
    if mw:
        o += ["", "(8) main-watch: runs that skipped early (main unchanged) and runs that ran rows"]
        for k, label in (("skipped", "skipped early"), ("ran", "ran rows"),
                         ("unknown", "unknown")):
            d = mw[k]
            o.append(f"    {label:<14} {d['runs']:>4} runs {d['hours']:>8.2f} machine-hours"
                     f"   runs: {ids(d['run_ids'])}")
        days = m["window"]["days"]
        o.append(f"    machine-hours per day: skipped {mw['skipped']['hours'] / days:.2f}, "
                 f"ran {mw['ran']['hours'] / days:.2f}")
    e = m.get("environment_step")
    if e:
        d = e["min"]
        o += ["", f"(6) environment step, minutes: n={d['n']} median {f1(d['median'])} "
                  f"p90 {f1(d['p90'])} max {f1(d['max'])}; over {e['over_min']} min: "
                  f"{e['over']} run(s); no step: {e['no_step']}",
              "    over: " + (" ".join(f"{r['run']} ({r['min']:.0f} min)" for r in e["runs_over"])
                             or "-")]
    if "merged_per_day" in m:
        o += ["", "(7) pull requests merged into main per day (UTC, by merged_at)"]
        if m["merged_per_day"] is None:
            o.append("    unknown (the pulls API was not reachable)")
        else:
            for d, n in m["merged_per_day"].items():
                o.append(f"    {d}  {n}")
            o.append("    merged: " + ids(m["merged_pr_numbers"], "#"))
    if m.get("left_out"):
        o += ["", "left out (could not be fetched; not guessed):"]
        o += ["    " + x for x in m["left_out"]]
    return o


def num(v):
    return "-" if v is None else f"{v:g}"


def passing_lines(rr, indent):
    return [f"{indent}{g['commit']} N={g['answered']}: {f1(g['median_min'])} min "
            f"over {g['runs']} run(s)" for g in rr["passing"]]


def ids(xs, prefix=""):
    return " ".join(f"{prefix}{x}" for x in xs) if xs else "-"


def share(v):
    return "-" if v is None else f"{100 * v:.0f} %"


def report_text(rep):
    o = measures_text(rep["measures"])
    o += ["", "runs and machine-hours by conclusion"]
    for c, d in rep["by_conclusion"].items():
        o.append(f"    {c:<10} {d['runs']:>4} runs {d['hours']:>8.1f} h")
    o += ["", "per day (UTC, by job start; merged by merge time)"]
    for d, v in rep["per_day"].items():
        o.append(f"    {d}  {v['runs']:>4} runs {v['hours']:>8.1f} h  {v['merged']:>3} merged")
    o += ["", "timeout runs in detail"]
    for t in rep["timeout_runs"]:
        o.append(f"    run {t['run']} {t['branch']} {t['hours']:.1f} h  scopes: {t['scopes']}")
    s = rep["scope"]
    sh = "-" if s["share_all"] is None else f"{100 * s['share_all']:.0f} %"
    o += ["", f"scope line: {s['runs_with_scope_line']} runs, 'scopes: all' in {s['scopes_all']} ({sh})",
          "    every row: <path>, runs naming it"]
    for p, n in s["every_row_paths"].items():
        o.append(f"    {n:>4}  {p}")
    o += ["", f"failed runs: {len(rep['failed_runs'])}  (shared = also failed on another branch near it)"]
    for r in rep["failed_runs"]:
        tag = " [only shared rows]" if r["only_shared"] else ""
        o.append(f"    run {r['run']} {r['branch']}{tag}")
        for f in r["rows"]:
            o.append(f"        FAIL {f['row']}" + ("   (shared)" if f["shared"] else ""))
        for e in r["env_failed"]:
            o.append(f"        environment: failed {e}")
    o += ["", "named rows (seconds)"]
    for n, d in rep["rows"].items():
        o.append(f"    {n}: n={d['n']} median {f1(d['median'])} p90 {f1(d['p90'])} max {f1(d['max'])}")
    e = rep["environment"]
    o += ["", f"environment step: {e['runs']} runs, seconds median {f1(e['secs']['median'])} "
              f"p90 {f1(e['secs']['p90'])} max {f1(e['secs']['max'])}; "
              f"{len(e['built_entries_runs'])} built entries"]
    for b in e["built_entries_runs"]:
        o.append(f"    run {b['run']} {b['secs']:.0f}s built {' '.join(b['built'])}")
    n = rep.get("notices")
    if n and n["read"]:
        o += ["", f"from the check job's notices (runs with no log): {n['with_notices']} of "
                  f"{n['read']} runs had them; without (unknown): {ids(n['without_notices'])}",
              f"    failed runs with notices: {n['failed_runs']}; "
              f"failed with no failed row named: {ids(n['failed_no_row'])}",
              "    failed rows, runs that failed on each"]
        for r, d in n["failed_rows"].items():
            o.append(f"    {d['runs']:>4}  {r}   runs: {ids(d['run_ids'])}")
        o.append("    slowest rows, seconds over the runs that listed them")
        for r, d in n["slow_rows"].items():
            o.append(f"    {r}: n={d['n']} median {f1(d['median'])} max {f1(d['max'])}")
    o += ["", "runner of each job"]
    for r in rep["runners"]:
        o.append(f"    run {r['run']} job {r['job']} {r['runner']} {r['conclusion']} {r['min']:.0f} min")
    return "\n".join(o)


def compare_text(a, b):
    ma, mb = a["measures"], b["measures"]
    o = [f"before: {ma['window']['since']} .. {ma['window']['until']}",
         f"after:  {mb['window']['since']} .. {mb['window']['until']}", "",
         f"{'measure':<48}{'before':>10}{'after':>10}{'change':>10}"]

    def line(name, x, y, fmt=f1):
        ch = "" if x in (None, 0) or y is None else f"{100 * (y - x) / x:+.0f} %"
        o.append(f"{name:<48}{fmt(x):>10}{fmt(y):>10}{ch:>10}")

    def g(mm, *path):
        for k in path:
            mm = mm.get(k) if isinstance(mm, dict) else None
        return mm

    def n(v):
        return "-" if v is None else str(v)

    for c in sorted(set(ma["time_to_verdict_min"]) | set(mb["time_to_verdict_min"])):
        da = ma["time_to_verdict_min"].get(c, {})
        db = mb["time_to_verdict_min"].get(c, {})
        line(f"verdict min, {c}, median (n {da.get('n', 0)}/{db.get('n', 0)})",
             da.get("median"), db.get("median"))
        line(f"verdict min, {c}, p90", da.get("p90"), db.get("p90"))
    line("machine-hours per merged PR", ma["machine_hours_per_merged_pr"],
         mb["machine_hours_per_merged_pr"])
    line("machine-hours per day", ma["machine_hours_per_day"], mb["machine_hours_per_day"])
    line("PRs merged per day", ma["merged_prs_per_day"], mb["merged_prs_per_day"])
    for k in ("max", "mean", "p90"):
        line(f"VMs at once, {k}", ma["vms_at_once"]["all"][k], mb["vms_at_once"]["all"][k])
    line("runs", len(ma.get("run_ids") or []) or None, len(mb.get("run_ids") or []) or None, n)
    line(f"runs cancelled by the {g(ma, 'timeout', 'limit_min') or TIMEOUT_MIN}-min timeout", g(ma, "timeout", "by_timeout"),
         g(mb, "timeout", "by_timeout"), n)
    line("runs cancelled otherwise", g(ma, "timeout", "other_cancelled"),
         g(mb, "timeout", "other_cancelled"), n)
    line("full-scope share of runs with a scope line, %",
         *(None if v is None else 100 * v for v in (g(ma, "full_scope", "share_of_known"),
                                                    g(mb, "full_scope", "share_of_known"))))
    line("runs with the scope unknown", g(ma, "full_scope", "unknown"),
         g(mb, "full_scope", "unknown"), n)
    line("reached >= half of the record's rows, % of runs",
         *(None if v is None else 100 * v for v in
           (g(ma, "reads_record", "share_half_reached"),
            g(mb, "reads_record", "share_half_reached"))))
    for label, path in (("median", ("answered", "median")), ("min", ("answered", "min")),
                        ("max", ("answered", "max"))):
        line(f"rows the reads record answers for, {label}",
             g(ma, "reads_record", *path), g(mb, "reads_record", *path))
    line("distinct reads record commits", g(ma, "reads_record", "commits"),
         g(mb, "reads_record", "commits"), n)
    line("runs with the record's rows unknown", g(ma, "reads_record", "unknown"),
         g(mb, "reads_record", "unknown"), n)
    line("environment step min, median", g(ma, "environment_step", "min", "median"),
         g(mb, "environment_step", "min", "median"))
    line("environment step min, p90", g(ma, "environment_step", "min", "p90"),
         g(mb, "environment_step", "min", "p90"))
    line(f"environment step over {ENV_SLOW_MIN} min, runs", g(ma, "environment_step", "over"),
         g(mb, "environment_step", "over"), n)
    for side, mm in (("before", ma), ("after", mb)):
        o.append("")
        o.append(f"{side} runs ({len(mm.get('run_ids') or [])}): " + ids(mm.get("run_ids")))
        if mm.get("timeout"):
            o.append(f"{side} timeout runs: " + ids(mm["timeout"]["runs"]))
        if mm.get("full_scope"):
            o.append(f"{side} full-scope runs: " + ids(mm["full_scope"]["runs_all"]))
        if mm.get("reads_record"):
            o.append(f"{side} runs that reached >= half of the record's rows: "
                     + ids(mm["reads_record"]["runs_half_reached"]))
            o.append(f"{side} passing runs, median verdict minutes by record commit and N:")
            o += passing_lines(mm["reads_record"], "    ") or ["    -"]
        if mm.get("merged_pr_numbers") is not None:
            o.append(f"{side} merged: " + ids(mm["merged_pr_numbers"], "#"))
        for x in mm.get("left_out") or []:
            o.append(f"{side} left out: {x}")
    return "\n".join(o)


# ---------------------------------------------------------------- main

LOG_MEASURES = ("the full-scope share counts them as unknown; their failing rows, "
                "named rows and built entries are left out, and a timeout is told "
                "by the job's and steps' durations only")


def window(text):
    """'FROM..TO' (UTC ISO times) -> (since, until) as timestamps."""
    a, sep, b = text.partition("..")
    try:
        since, until = parse_ts(a), parse_ts(b)
    except ValueError:
        since = until = None
    if not sep or since is None or until is None or until <= since:
        raise argparse.ArgumentTypeError(
            f"{text!r}: want FROM..TO, e.g. 2026-11-30T17:09:00Z..2026-12-01T17:45:00Z")
    return since, until


def measure(api, since, until, a):
    """Fetch and analyze one window; what could not be fetched is named in
    the report's measures.left_out instead of failing."""
    gaps, cut = [], []
    if getattr(api, "public_pages", False):
        return measure_html(api, since, until, a)
    runs, jobs, pulls = fetch_all(api, since, until, gaps=gaps, workflow=a.workflow,
                                  cut=cut)
    runs = [r for r in runs if wanted(r, a)]
    if not runs and pulls:
        cut.append(f"0 runs fetched while {len(pulls)} pull request(s) merged in the window")
    getattr(a, "incomplete", []).extend(cut)
    logs, no_log = {}, 0
    notices = {}
    if a.no_logs:
        gaps.append("job logs (--no-logs): " + LOG_MEASURES)
        notices = notices_of(api, jobs, runs, gaps, lambda jid: False)
    else:
        for r in runs:
            j = check_job(jobs.get(r["id"], []))
            if j:
                text = api.get_log(j["id"])
                if text is None:
                    no_log += 1
                else:
                    logs[j["id"]] = text
        if no_log:
            notices = notices_of(api, jobs, runs, gaps, lambda jid: jid in logs)
            why = "no GH_TOKEN/GITHUB_TOKEN (the logs endpoint needs one)" \
                if not api.token else "the API refused"
            gaps.append(f"job logs of {no_log} run(s): {why}: " + LOG_MEASURES)
    left = len(runs) - len(jobs)
    if left or (no_log and api.token):
        gaps.append(f"still unfetched: jobs of {left} run(s), logs of {no_log} run(s); "
                    "rerun with the same --cache to fetch the rest")
        print(f"ci_stats: still unfetched: {left} run(s) without jobs, {no_log} "
              f"without a log (of {len(runs)}); the cache keeps the rest", file=sys.stderr)
    if pulls is None:
        gaps.append("merged pull requests per day and machine-hours per merged pull "
                    "request: unknown")
    return analyze(runs, jobs, pulls, logs, since, until, a.row, a.same_main_hours,
                   left_out=gaps, timeout_min=a.timeout_min, workflow=a.workflow,
                   notices=notices)


def wanted(run, a):
    """--branch / --event: the run's branch and event match (when given)."""
    return ((not getattr(a, "branch", None) or run.get("head_branch") == a.branch)
            and (not getattr(a, "event", None) or run.get("event") == a.event))


HTML_LEFT_OUT = ("job logs: the public pages show no step log without a login, so the "
                 "scope comes from the check job's gate-scope notice only (a run from "
                 "before the gate wrote notices has its scope unknown); failing rows, "
                 "named rows and built entries come from the notices or are left out; "
                 "runner names are not on the pages")


def measure_html(site, since, until, a):
    """One window from public github.com pages (no token): see fetch_html."""
    gaps, cut = [], []
    runs, jobs, pulls, notices = fetch_html(site, since, until, gaps=gaps,
                                            workflow=a.workflow, cut=cut,
                                            branch=getattr(a, "branch", None),
                                            event=getattr(a, "event", None))
    runs = [r for r in runs if wanted(r, a)]
    if not runs and pulls:
        cut.append(f"0 runs fetched while {len(pulls)} pull request(s) merged in the window")
    getattr(a, "incomplete", []).extend(cut)
    gaps.append(HTML_LEFT_OUT)
    if pulls is None:
        gaps.append("merged pull requests per day and machine-hours per merged pull "
                    "request: unknown")
    print(f"ci_stats: public pages: {len(runs)} run(s), {site.requests} request(s), "
          f"{site.waited:.0f} s waited for refusals", file=sys.stderr)
    return analyze(runs, jobs, pulls, {}, since, until, a.row, a.same_main_hours,
                   left_out=gaps, timeout_min=a.timeout_min, workflow=a.workflow,
                   notices=notices)


EPILOG = """measures (each with the run IDs it counted):
  (1) time to verdict, median and p90, split into success and failure
  (2) machine-hours per merged pull request
  (3) VMs (gate jobs) at once
  (4) timeout: runs cancelled by the job's 300-minute timeout-minutes, told
      apart from other cancellations by the job's or a step's duration
  (5) full scope: share of runs whose check.sh log printed 'scopes: all';
      a run without a log or scope line is counted as unknown, never guessed
  (6) environment step: its duration, and the runs where it took over 10 min
  (7) merged per day: pull requests merged into main per day (search API,
      is:pr is:merged merged:A..B)

Token from GH_TOKEN or GITHUB_TOKEN. Without one (--source auto) the public
github.com pages are read instead of the API: the run list
(/actions/workflows/<FILE>?query=created:A..B), each run's page, the check
job's page (its <check-step> times and annotation notices) and the pull
request search pages (is:merged merged:A..B), at most one request a
--interval, a refusal (429) waiting its Retry-After; the pages are cached under
--cache. --source api keeps the unauthenticated REST API (60 requests an hour);
job logs need a token either way, and the report names every measure it had
to leave out.

--on-limit defaults to wait without a token (60 requests an hour: stopping
would end almost at once) and to stop with one; giving it always wins.

exit codes: 0 complete; 2 usage error or a request the tool cannot make;
3 incomplete (0 runs fetched while pull requests merged, or the rate limit cut
a fetch): stderr says so, the report is still printed.

  --since A --until B          one window
  --before A..B --after C..D   both windows side by side, with their run IDs
  --compare X.json Y.json      the same from two saved --json reports"""


INCOMPLETE_EXIT = 3


def finish(a, token):
    """Closing stderr lines and the exit code: 3 when a fetch was cut."""
    if not token:
        print("ci_stats: no GH_TOKEN/GITHUB_TOKEN: unauthenticated API; "
              "see 'left out' above", file=sys.stderr)
    if a.incomplete:
        print("ci_stats: INCOMPLETE: the figures above are not a measurement ("
              + "; ".join(a.incomplete) + "); rerun with the same --cache"
              + (" and --on-limit wait" if a.on_limit == "stop" else ""),
              file=sys.stderr)
        return INCOMPLETE_EXIT
    return 0


def main(argv=None):
    ap = argparse.ArgumentParser(
        description="Measure the gate: time to verdict, machine-hours per merged pull "
                    "request, VMs at once, the timeout, full-scope, environment-step and "
                    "merged-per-day measures, and the row/scope/environment details "
                    "(read-only against the GitHub API; see the module's header).",
        epilog=EPILOG, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--since", help="window start, UTC, e.g. 2026-11-30T17:09:00Z")
    ap.add_argument("--until", help="window end, UTC, e.g. 2026-12-01T17:45:00Z")
    ap.add_argument("--before", type=window, metavar="FROM..TO",
                    help="the 'before' window; with --after prints both windows' measures "
                         "side by side with their run IDs")
    ap.add_argument("--after", type=window, metavar="FROM..TO", help="the 'after' window")
    ap.add_argument("--cache", default=os.path.join(os.environ.get("TMPDIR", "."), "ci_stats_cache"),
                    help="directory for the raw JSON and logs; a rerun makes no request "
                         "(default $TMPDIR/ci_stats_cache)")
    ap.add_argument("--repo", default="signal-slot/yakogl")
    ap.add_argument("--json", action="store_true", help="print the report as JSON "
                    "(with --before/--after: {\"before\": ..., \"after\": ...})")
    ap.add_argument("--compare", nargs=2, metavar=("BEFORE.json", "AFTER.json"),
                    help="print the measures of two --json reports side by side")
    ap.add_argument("--row", action="append", metavar="SUBSTR",
                    help="a row label (substring) whose durations to report; repeatable "
                         "(default: the host-test powervr and vivante rows)")
    ap.add_argument("--same-main-hours", type=float, default=6.0,
                    help="a failing row is `shared` when another branch's run created within "
                         "this many hours failed it too (default 6)")
    ap.add_argument("--on-limit", choices=("wait", "stop"), default=None,
                    help="when the API's remaining budget runs low: wait until the reset, or "
                         "stop cleanly and keep the cache for a rerun (default: wait "
                         "without a token, stop with one)")
    ap.add_argument("--reserve", type=int, default=3, metavar="N",
                    help="requests left unspent in each budget before pacing (default 3)")
    ap.add_argument("--workflow", default=WORKFLOW, metavar="FILE",
                    help="the workflow file whose runs, jobs and steps are read "
                         "(default gate.yml); main-watch.yml adds the skipped/ran split")
    ap.add_argument("--timeout-min", type=int, metavar="N",
                    help="the job's timeout-minutes (default: read from the `check` job of "
                         ".github/workflows/<FILE> in the tree)")
    ap.add_argument("--no-logs", action="store_true", help="do not read job logs")
    ap.add_argument("--source", choices=("auto", "api", "html"), default="auto",
                    help="where runs come from: the REST API, or the public github.com "
                         "pages (no token needed); auto: the API with a token, the pages "
                         "without one")
    ap.add_argument("--interval", type=float, default=1.0, metavar="S",
                    help="public pages: seconds at least between two requests (default 1)")
    ap.add_argument("--branch", help="only runs of this branch (a branch: filter on the pages)")
    ap.add_argument("--event", help="only runs of this event, e.g. pull_request "
                    "(an event: filter on the pages)")
    a = ap.parse_args(argv)
    if a.compare:
        ra, rb = (json.load(open(p)) for p in a.compare)
        print(compare_text(ra, rb))
        return 0
    if bool(a.before) != bool(a.after):
        ap.error("--before and --after go together")
    if a.before and (a.since or a.until):
        ap.error("--before/--after or --since/--until, not both")
    if not a.before and not (a.since and a.until):
        ap.error("--since and --until are required (or --before/--after, or --compare)")
    if a.workflow != os.path.basename(a.workflow):
        ap.error("--workflow takes a file name such as main-watch.yml")
    if a.timeout_min is None:
        a.timeout_min = workflow_timeout(a.workflow)
        if a.timeout_min is None and a.workflow == WORKFLOW:
            a.timeout_min = TIMEOUT_MIN
        if a.timeout_min is None:
            ap.error(f"no timeout-minutes for the check job of {a.workflow} in the tree: "
                     "give --timeout-min")
    token = os.environ.get("GH_TOKEN") or os.environ.get("GITHUB_TOKEN")
    if a.source == "auto":
        a.source = "api" if token else "html"
    if a.source == "html":
        if a.on_limit is None:
            a.on_limit = "wait"
        a.incomplete = []
        site = Site(a.cache, a.repo, interval=a.interval)
        print("ci_stats: no GH_TOKEN/GITHUB_TOKEN: reading the public github.com pages"
              if not token else "ci_stats: --source html: reading the public github.com pages",
              file=sys.stderr)
        try:
            if a.before:
                ra, rb = (measure(site, s, u, a) for s, u in (a.before, a.after))
                print(json.dumps({"before": ra, "after": rb}, indent=1, sort_keys=True)
                      if a.json else compare_text(ra, rb))
            else:
                rep = measure(site, parse_ts(a.since), parse_ts(a.until), a)
                print(json.dumps(rep, indent=1, sort_keys=True) if a.json else report_text(rep))
        except NoRequest as e:
            print("ci_stats:", e, file=sys.stderr)
            return 2
        return finish(a, True)   # no "unauthenticated API" line: the API was not used
    if a.on_limit is None:
        a.on_limit = "stop" if token else "wait"
        print(f"ci_stats: --on-limit not given: default {a.on_limit} "
              + ("(a token is set: the budget is 5000 requests an hour)" if token else
                 "(no GH_TOKEN/GITHUB_TOKEN: 60 requests an hour, stopping would end "
                 "almost at once with nothing)"), file=sys.stderr)
    a.incomplete = []
    api = Api(a.cache, token, a.repo, on_limit=a.on_limit, reserve=a.reserve)
    try:
        if a.before:
            ra, rb = (measure(api, s, u, a) for s, u in (a.before, a.after))
            print(json.dumps({"before": ra, "after": rb}, indent=1, sort_keys=True)
                  if a.json else compare_text(ra, rb))
            return finish(a, token)
        rep = measure(api, parse_ts(a.since), parse_ts(a.until), a)
    except NoRequest as e:
        print("ci_stats:", e, file=sys.stderr)
        return 2
    print(json.dumps(rep, indent=1, sort_keys=True) if a.json else report_text(rep))
    return finish(a, token)


if __name__ == "__main__":
    sys.exit(main())
