#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""ci_stats.py -- measure the pull-request gate (workflow `gate`).

Run it with `python3 -I tools/ci_stats.py` (standard library only).

Given a window it reads the runs of the workflow, their jobs, the job logs and
the pull requests merged into main, all read-only through the GitHub REST API
(token from GH_TOKEN or GITHUB_TOKEN; without one the unauthenticated API serves
runs, jobs, steps and pulls, and the measures that need job logs are printed as
left out), and prints first the plan's three
measures, in this order:

  1. time to verdict: the check job's started_at to its completed_at (not the
     time in the queue), median and p90, split by conclusion;
  2. gate machine-hours per merged pull request: the sum of the job durations
     (a job holds one VM for its whole duration) over the pull requests merged
     into main in the window, and the pull requests merged per day;
  3. virtual machines held at once: maximum, time-weighted mean and p90 of
     the number of gate jobs running at the same time, over the window, also
     for pull-request runs and for nightly/by-hand runs apart.

Then the acceptance measures: (a) runs cancelled by the 300-minute timeout (the
job's or a step's duration reaching it), (b) share of runs whose log printed
`scopes: all` (unknown when no log, never guessed), (c) environment step
duration and runs over 10 minutes, (d) merged pull requests per day, (e) time to
verdict, success and failure apart; --before/--after prints two windows next to
each other. Then: runs and machine-hours by conclusion and per day; the runs the job's own
timeout cancelled; the scope line of tools/check.sh and how often "scopes: all"
and each `every row: <path>` line occurred; the failing rows (FAIL lines) of
each failed run, marked `shared` when the same row also failed in a run of
another branch created within --same-main-hours (a failure main already had,
not caused by the change); the durations of named rows (--row); the
environment step's duration and whether it built entries; the runner of each job.

Everything fetched is kept under --cache (raw JSON, logs), so a rerun makes no
request. Percentiles use linear interpolation between ranks.
"""
import argparse
import datetime as dt
import json
import os
import re
import sys
import urllib.error
import urllib.parse
import urllib.request
import hashlib

API = "https://api.github.com"
TIMEOUT_MIN = 300
DEFAULT_ROWS = ["host-test,gpu-powervr", "host-test,gpu-vivante",
                "check-gles3-failures-doc-selftest"]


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


class _NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *a, **k):
        return None


class Api:
    """Read-only GET against the REST API, cached by request under `cache`."""

    def __init__(self, cache, token=None, repo="signal-slot/yakogl"):
        self.cache, self.token, self.repo = cache, token, repo
        self.requests = 0
        os.makedirs(cache, exist_ok=True)

    def _path(self, kind, key, ext):
        h = hashlib.sha1(key.encode()).hexdigest()[:16]
        return os.path.join(self.cache, f"{kind}-{h}.{ext}")

    def _open(self, url, auth=True):
        hdr = {"Accept": "application/vnd.github+json", "User-Agent": "ci-stats"}
        if auth and self.token:
            hdr["Authorization"] = "Bearer " + self.token
        self.requests += 1
        op = urllib.request.build_opener(_NoRedirect)
        return op.open(urllib.request.Request(url, headers=hdr), timeout=120)

    def get_json(self, path, params=None):
        # without a token this is the unauthenticated REST API (60 requests an hour)
        url = API + path
        if params:
            url += "?" + urllib.parse.urlencode(sorted(params.items()), safe=".:+")
        f = self._path("json", url, "json")
        if os.path.exists(f):
            with open(f) as fh:
                return json.load(fh)
        try:
            with self._open(url) as r:
                data = json.load(r)
        except urllib.error.HTTPError as e:
            hint = "" if self.token or e.code != 403 else \
                " (rate limit of the unauthenticated API? set GH_TOKEN; what is cached is kept)"
            raise SystemExit(f"ci_stats: {url}: HTTP {e.code}{hint}")
        with open(f, "w") as fh:
            json.dump(data, fh)
        return data

    def get_log(self, job_id):
        url = f"{API}/repos/{self.repo}/actions/jobs/{job_id}/logs"
        f = self._path("log", url, "txt")
        if os.path.exists(f):
            with open(f, errors="replace") as fh:
                return fh.read()
        if not self.token:   # job logs need a token
            raise NoRequest("log not cached and no GH_TOKEN/GITHUB_TOKEN to fetch " + url)
        text = ""
        try:
            with self._open(url) as r:
                text = r.read().decode("utf-8", "replace")
        except urllib.error.HTTPError as e:
            if e.code in (301, 302, 303, 307, 308):
                # the log lives on a signed URL: no token goes there
                try:
                    with self._open(e.headers["Location"], auth=False) as r:
                        text = r.read().decode("utf-8", "replace")
                except urllib.error.HTTPError:
                    text = ""
            elif e.code not in (404, 410):   # an expired log stays empty
                raise SystemExit(f"ci_stats: {url}: HTTP {e.code}")
        with open(f, "w") as fh:
            fh.write(text)
        return text


def fetch_all(api, since, until, slice_h=6):
    """(runs, jobs_by_run, pulls) of the window, from the API object."""
    repo = api.repo
    runs, seen = [], set()
    t = since
    while t < until:
        e = min(t + slice_h * 3600, until)
        rng = f"{iso(t)}..{iso(e - 1)}"
        page = 1
        while True:
            d = api.get_json(f"/repos/{repo}/actions/workflows/gate.yml/runs",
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
    jobs = {}
    for r in runs:
        page, js = 1, []
        while True:
            d = api.get_json(f"/repos/{repo}/actions/runs/{r['id']}/jobs",
                             {"filter": "latest", "per_page": 100, "page": page})
            got = d.get("jobs", [])
            js += got
            if len(got) < 100:
                break
            page += 1
        jobs[r["id"]] = js
    pulls, page = [], 1
    while True:
        got = api.get_json(f"/repos/{repo}/pulls",
                           {"state": "closed", "base": "main", "sort": "updated",
                            "direction": "desc", "per_page": 100, "page": page})
        pulls += got
        if len(got) < 100 or parse_ts(got[-1].get("updated_at")) < since:
            break
        page += 1
    return runs, jobs, pulls


# ---------------------------------------------------------------- log parser

_TS = re.compile(r"^\d{4}-\d\d-\d\dT[\d:.]+Z ?")
_ANSI = re.compile(r"\x1b\[[0-9;]*[A-Za-z]")
_SCOPE = re.compile(r"check\.sh: --changed (\S+): (\d+) path\(s\), scopes: (.*?)\s*$")
_EVERY = re.compile(r"^\s+every row: (\S+)")
_ROW2 = re.compile(r"^(ok|FAIL|gap)\s+(.*?)\s*\[(\d+)s\]\s*$")
_FAILNOTIME = re.compile(r"^FAIL\s+(\S.*?)\s*$")
_SUMMARY = re.compile(r"(\d+) ok, (\d+) failed, (\d+) gap\(s\)")
_BUILT = re.compile(r"^built\s+(\S+)")
_FAILED = re.compile(r"^failed\s+(\S+?):?\s+(.*)$")
_TIMEOUT = re.compile(r"exceeded the maximum execution time")


def clean_lines(text):
    for ln in text.splitlines():
        yield _ANSI.sub("", _TS.sub("", ln, count=1)).rstrip("\r")


def parse_log(text):
    out = {"base": None, "paths": None, "scopes": None, "every_row": [],
           "rows": {}, "fail_rows": [], "summary": None, "built": [],
           "env_failed": [], "timeout_text": False, "have_log": bool(text)}
    for ln in clean_lines(text):
        if _TIMEOUT.search(ln):
            out["timeout_text"] = True
        m = _SCOPE.search(ln)
        if m:
            out["base"], out["paths"], out["scopes"] = m.group(1), int(m.group(2)), m.group(3)
            continue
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


# ---------------------------------------------------------------- analysis

def check_job(jobs):
    for j in jobs:
        if j.get("name", "").split(" ")[0] == "check" and j.get("started_at") \
                and j.get("completed_at"):
            return j
    return None


def env_step(job):
    for s in job.get("steps") or []:
        if s.get("name", "").startswith("the project environment"):
            a, b = parse_ts(s.get("started_at")), parse_ts(s.get("completed_at"))
            return (b - a) if a and b else None
    return None


def max_step(job):
    best = 0.0
    for s in job.get("steps") or []:
        a, b = parse_ts(s.get("started_at")), parse_ts(s.get("completed_at"))
        if a and b:
            best = max(best, b - a)
    return best


ENV_SLOW_SECS = 600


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


def analyze(runs, jobs_by_run, pulls, logs, since, until, rows_wanted=None,
            same_main_hours=6.0):
    """logs: job id -> log text. Returns the report as plain data."""
    rows_wanted = DEFAULT_ROWS if rows_wanted is None else rows_wanted
    recs = []
    for r in runs:
        j = check_job(jobs_by_run.get(r["id"], []))
        if not j:
            continue
        a, b = parse_ts(j["started_at"]), parse_ts(j["completed_at"])
        dur = max(b - a, 0)
        log = parse_log(logs.get(j["id"], ""))
        concl = j.get("conclusion") or "unknown"
        env = env_step(j)
        # the job's or a step's duration reaching the limit tells the job's own
        # timeout from a cancel by hand or by a newer push
        timeout = concl == "cancelled" and (dur >= (TIMEOUT_MIN - 1) * 60
                                            or max_step(j) >= (TIMEOUT_MIN - 1) * 60
                                            or log["timeout_text"])
        evt = r.get("event", "")
        recs.append({
            "run": r["id"], "job": j["id"], "branch": r.get("head_branch"),
            "event": evt, "kind": "pr" if evt == "pull_request" else "nightly",
            "created": parse_ts(r.get("created_at")), "start": a, "end": b,
            "secs": dur, "conclusion": concl, "timeout": timeout,
            "runner": j.get("runner_name"), "env_secs": env,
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

    merged = [p for p in pulls if p.get("merged_at")
              and since <= parse_ts(p["merged_at"]) < until]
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
        "merged_prs": len(merged),
        "merged_prs_per_day": len(merged) / days,
        "machine_hours_per_merged_pr": total_h / len(merged) if merged else None,
        "machine_hours_per_day": total_h / days,
        "vms_at_once": {
            "all": concurrency(ivs, since, until),
            "pull_request": concurrency([(x["start"], x["end"]) for x in recs
                                         if x["kind"] == "pr"], since, until),
            "nightly": concurrency([(x["start"], x["end"]) for x in recs
                                    if x["kind"] == "nightly"], since, until)},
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
    scoped = [x for x in recs if x["log"]["scopes"] is not None]
    allr = [x for x in scoped if re.search(r"\ball\b", x["log"]["scopes"])]
    every = {}
    for x in scoped:
        for p in dict.fromkeys(x["log"]["every_row"]):
            every[p] = every.get(p, 0) + 1
    rowstats = {}
    for name in rows_wanted:
        v = [s for x in recs for lbl, s in x["log"]["rows"].items() if name in lbl]
        rowstats[name] = {k: v2 for k, v2 in dist(v).items()}
    envs = [x for x in recs if x["env_secs"] is not None]
    return {
        "measures": m,
        "by_conclusion": by_conc,
        "per_day": dict(sorted(per_day.items())),
        "left_out": [],
        "timeout_runs": [{"run": x["run"], "branch": x["branch"], "hours": x["secs"] / 3600.0,
                          "scopes": x["log"]["scopes"]} for x in recs if x["timeout"]],
        "run_ids": [x["run"] for x in recs],
        "scope": {"runs_with_scope_line": len(scoped), "scopes_all": len(allr),
                  "runs": len(recs), "unknown": len(recs) - len(scoped),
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
                        "over_10min": [{"run": x["run"], "secs": x["env_secs"]}
                                       for x in envs if x["env_secs"] > ENV_SLOW_SECS],
                        "secs": dist([x["env_secs"] for x in envs]),
                        "built_entries_runs": [{"run": x["run"], "secs": x["env_secs"],
                                                "built": x["log"]["built"]}
                                               for x in envs if x["log"]["built"]],
                        "failed_runs": [{"run": x["run"], "failed": x["log"]["env_failed"]}
                                        for x in recs if x["log"]["env_failed"]]},
        "runners": [{"run": x["run"], "job": x["job"], "runner": x["runner"],
                     "conclusion": x["conclusion"], "min": x["secs"] / 60.0} for x in recs],
    }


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
    o += ["", "(2) gate machine-hours per merged pull request",
          f"    {f1(m['machine_hours'])} machine-hours / {m['merged_prs']} merged = "
          f"{f1(m['machine_hours_per_merged_pr'])}   ({f1(m['machine_hours_per_day'])} h a day)",
          f"    pull requests merged per day: {m['merged_prs_per_day']:.1f}",
          "", "(3) gate jobs (VMs) running at once"]
    for k, d in m["vms_at_once"].items():
        o.append(f"    {k:<13} max {d['max']:<3} mean {d['mean']:.1f}  p90 {d['p90']}")
    return o


def accept_lines(rep):
    """The five measures of the plan's acceptance checks, as (label, value) pairs."""
    m, s, e = rep["measures"], rep["scope"], rep["environment"]
    cancelled = rep["by_conclusion"].get("cancelled", {}).get("runs", 0)
    ttv = m["time_to_verdict_min"]
    out = [("(a) runs cancelled by the %d-minute timeout" % TIMEOUT_MIN,
            f"{len(rep['timeout_runs'])} of {cancelled} cancelled"),
           ("(b) runs with 'scopes: all'",
            (f"{s['scopes_all']} of {s['runs_with_scope_line']} with a scope line "
             f"({100 * s['share_all']:.0f} %)" if s["share_all"] is not None
             else "unknown (no scope line in any log)")
            + f"; {s['unknown']} of {s['runs']} runs unknown")]
    if e["runs"]:
        out.append(("(c) environment step", f"median {f1(e['secs']['median'])} s, max "
                    f"{f1(e['secs']['max'])} s; {len(e['over_10min'])} of {e['runs']} runs > 10 min"))
    else:
        out.append(("(c) environment step", "no run had the step"))
    out.append(("(d) merged pull requests per day",
                f"{m['merged_prs_per_day']:.2f} ({m['merged_prs']} in {m['window']['days']:.2f} days)"))
    for c in ("success", "failure"):
        d = ttv.get(c)
        out.append((f"(e) time to verdict, {c}, min",
                    f"n={d['n']} median {f1(d['median'])} p90 {f1(d['p90'])}" if d else "no runs"))
    return out


def report_text(rep):
    o = measures_text(rep["measures"])
    o += ["", "acceptance measures"] + [f"    {k}: {v}" for k, v in accept_lines(rep)]
    if rep.get("left_out"):
        o += ["", "measures left out:"] + [f"    {x}" for x in rep["left_out"]]
    o += ["", "runs and machine-hours by conclusion"]
    for c, d in rep["by_conclusion"].items():
        o.append(f"    {c:<10} {d['runs']:>4} runs {d['hours']:>8.1f} h")
    o += ["", "per day (UTC, by job start; merged by merge time)"]
    for d, v in rep["per_day"].items():
        o.append(f"    {d}  {v['runs']:>4} runs {v['hours']:>8.1f} h  {v['merged']:>3} merged")
    o += ["", f"runs cancelled by the job's {TIMEOUT_MIN}-minute timeout: {len(rep['timeout_runs'])}"]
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
    o += ["", "runner of each job"]
    for r in rep["runners"]:
        o.append(f"    run {r['run']} job {r['job']} {r['runner']} {r['conclusion']} {r['min']:.0f} min")
    return "\n".join(o)


def windows_text(a, b):
    """--before / --after: the acceptance measures of two windows side by side,
    each with its run ids."""
    o = [f"before: {a['measures']['window']['since']} .. {a['measures']['window']['until']}"
         f"  ({len(a['run_ids'])} runs)",
         f"after:  {b['measures']['window']['since']} .. {b['measures']['window']['until']}"
         f"  ({len(b['run_ids'])} runs)", ""]
    la, lb = dict(accept_lines(a)), dict(accept_lines(b))
    for k in la:
        o += [k, f"    before: {la[k]}", f"    after:  {lb[k]}"]
    o += ["", compare_text(a, b), ""]
    for name, r in (("before", a), ("after", b)):
        o.append(f"run ids, {name}: " + (" ".join(map(str, r["run_ids"])) or "-"))
        for lo in r.get("left_out", []):
            o.append(f"  {name}: left out: {lo}")
    return "\n".join(o)


def compare_text(a, b):
    ma, mb = a["measures"], b["measures"]
    o = [f"before: {ma['window']['since']} .. {ma['window']['until']}",
         f"after:  {mb['window']['since']} .. {mb['window']['until']}", "",
         f"{'measure':<40}{'before':>10}{'after':>10}{'change':>10}"]

    def line(name, x, y):
        ch = "" if x in (None, 0) or y is None else f"{100 * (y - x) / x:+.0f} %"
        o.append(f"{name:<40}{f1(x):>10}{f1(y):>10}{ch:>10}")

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
    return "\n".join(o)


# ---------------------------------------------------------------- main

def main(argv=None):
    ap = argparse.ArgumentParser(
        description="Measure the gate: time to verdict, machine-hours per merged pull "
                    "request, VMs at once, and the row/scope/environment details "
                    "(read-only against the GitHub API; see the module's header).")
    ap.add_argument("--since", help="window start, UTC, e.g. 2026-11-30T17:09:00Z")
    ap.add_argument("--until", help="window end, UTC, e.g. 2026-12-01T17:45:00Z")
    ap.add_argument("--cache", default=os.path.join(os.environ.get("TMPDIR", "."), "ci_stats_cache"),
                    help="directory for the raw JSON and logs; a rerun makes no request "
                         "(default $TMPDIR/ci_stats_cache)")
    ap.add_argument("--repo", default="signal-slot/yakogl")
    ap.add_argument("--json", action="store_true", help="print the report as JSON")
    ap.add_argument("--compare", nargs=2, metavar=("BEFORE.json", "AFTER.json"),
                    help="print the three measures of two --json reports side by side")
    ap.add_argument("--row", action="append", metavar="SUBSTR",
                    help="a row label (substring) whose durations to report; repeatable "
                         "(default: the host-test powervr/vivante rows and the gles3 doc self-test)")
    ap.add_argument("--before", metavar="FROM..TO",
                    help="with --after: two windows (UTC, e.g. 2026-11-30T17:09:00Z..2026-12-01T17:45:00Z) "
                         "printed side by side with their run ids: runs cancelled by the 300-minute "
                         "timeout, share of full-scope ('scopes: all') runs, environment-step duration (runs over "
                         "10 minutes), merged-per-day pull requests, time to verdict by success/failure")
    ap.add_argument("--after", metavar="FROM..TO", help="see --before")
    ap.add_argument("--same-main-hours", type=float, default=6.0,
                    help="a failing row is `shared` when another branch's run created within "
                         "this many hours failed it too (default 6)")
    ap.add_argument("--no-logs", action="store_true", help="do not read job logs")
    # without a token the runs, jobs, steps and pulls come from the unauthenticated
    # API; job logs need a token, and what depends on them is printed as left out
    a = ap.parse_args(argv)
    if a.compare:
        ra, rb = (json.load(open(p)) for p in a.compare)
        print(compare_text(ra, rb))
        return 0
    token = os.environ.get("GH_TOKEN") or os.environ.get("GITHUB_TOKEN")
    api = Api(a.cache, token, a.repo)

    def window(since, until):
        try:
            runs, jobs, pulls = fetch_all(api, since, until)
        except NoRequest as e:
            raise SystemExit("ci_stats: " + str(e))
        logs, left = {}, []
        if a.no_logs:
            left.append("job logs (--no-logs): 'scopes: all' share and failing rows unknown")
        else:
            missing = 0
            for r in runs:
                j = check_job(jobs.get(r["id"], []))
                if j:
                    try:
                        logs[j["id"]] = api.get_log(j["id"])
                    except NoRequest:
                        missing += 1
            if missing:
                left.append(f"job logs of {missing} run(s): no GH_TOKEN/GITHUB_TOKEN and not "
                            "cached; 'scopes: all' share is unknown for them, failing rows "
                            "and environment build output are not read")
        rep = analyze(runs, jobs, pulls, logs, since, until, a.row, a.same_main_hours)
        rep["left_out"] = left
        return rep

    def span(txt):
        try:
            x, y = txt.split("..")
            return parse_ts(x), parse_ts(y)
        except ValueError:
            ap.error(f"window {txt!r} is not FROM..TO")

    if a.before or a.after:
        if not (a.before and a.after):
            ap.error("--before and --after go together")
        ra, rb = window(*span(a.before)), window(*span(a.after))
        print(json.dumps({"before": ra, "after": rb}, indent=1, sort_keys=True)
              if a.json else windows_text(ra, rb))
        return 0
    if not (a.since and a.until):
        ap.error("--since and --until are required (or --before/--after, or --compare)")
    rep = window(parse_ts(a.since), parse_ts(a.until))
    print(json.dumps(rep, indent=1, sort_keys=True) if a.json else report_text(rep))
    return 0


if __name__ == "__main__":
    sys.exit(main())
