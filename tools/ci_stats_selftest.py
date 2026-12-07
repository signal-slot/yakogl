#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Self-test of tools/ci_stats.py on tools/testdata/ci_stats/ (no network, no token).

Run: python3 -I tools/ci_stats_selftest.py
"""
import contextlib
import io
import json
import os
import re
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import ci_stats as cs  # noqa: E402

FIX = os.path.join(HERE, "testdata", "ci_stats")
SINCE, UNTIL = cs.parse_ts("2026-12-01T00:00:00Z"), cs.parse_ts("2026-12-02T00:00:00Z")
fails = 0


def check(name, got, want):
    global fails
    ok = abs(got - want) < 1e-6 if isinstance(want, float) else got == want
    print(("ok    " if ok else "FAIL  ") + name + ("" if ok else f": got {got!r}, want {want!r}"))
    fails += 0 if ok else 1


def load(n):
    with open(os.path.join(FIX, n)) as f:
        return f.read()


class FixtureApi:
    repo = "x/y"

    def get_json(self, path, params=None):
        page = (params or {}).get("page", 1)
        if page != 1:
            return {"workflow_runs": [], "jobs": []} if "actions" in path else []
        if path.endswith("/runs"):
            return json.loads(load("runs.json"))
        m = re.search(r"/runs/(\d+)/jobs$", path)
        if m:
            return json.loads(load(f"jobs-{m.group(1)}.json"))
        if path.endswith("/pulls"):
            return json.loads(load("pulls.json"))
        raise AssertionError(path)

    token = "fixture"

    def get_log(self, job_id):
        # run 1006 has no log file: a log that could not be fetched
        if not os.path.exists(os.path.join(FIX, f"log-{job_id}.txt")):
            return None
        return load(f"log-{job_id}.txt")


api = FixtureApi()
runs, jobs, pulls = cs.fetch_all(api, SINCE, UNTIL)
logs = {j["id"]: api.get_log(j["id"]) for js in jobs.values() for j in js if j["name"] == "check"}
check("a missing log is None", logs[2006], None)
rep = cs.analyze(runs, jobs, pulls, logs, SINCE, UNTIL)
m = rep["measures"]

# measure 1: time to verdict by conclusion (job start to completion)
v = m["time_to_verdict_min"]
check("runs read", len(rep["runners"]), 6)
check("run ids", m["run_ids"], [1001, 1002, 1003, 1004, 1005, 1006])
check("success median", v["success"]["median"], 60.0)
check("success p90", v["success"]["p90"], 60.0)
check("failure median", v["failure"]["median"], 120.0)
check("failure p90", v["failure"]["p90"], 120.0)
check("cancelled max", v["cancelled"]["max"], 300.0)
# measure 2: machine-hours / merged pull requests (11.5 h, 2 merged in the window)
check("machine hours", m["machine_hours"], 11.5)
check("merged in the window only", m["merged_prs"], 2)
check("hours per merged pr", m["machine_hours_per_merged_pr"], 5.75)
check("merged per day", m["merged_prs_per_day"], 2.0)
# measure 3: VMs at once
c = m["vms_at_once"]["all"]
check("vms max", c["max"], 3)
check("vms mean", c["mean"], 11.5 / 24)
check("vms p90", c["p90"], 2)
check("pr max", m["vms_at_once"]["pull_request"]["max"], 2)
check("nightly max", m["vms_at_once"]["nightly"]["max"], 1)
# measure 4: the 300-minute timeout (run 1004) told from another cancellation
# (run 1006, 30 minutes); a step that reached the limit counts too
t = m["timeout"]
check("timeout: cancelled", t["cancelled"], 2)
check("timeout: by the limit", (t["by_timeout"], t["runs"]), (1, [1004]))
check("timeout: other cancelled", t["other_cancelled"], 1)
nolog = cs.parse_log("")
step_job = {"conclusion": "cancelled", "steps": [
    {"started_at": "2026-12-01T00:00:00Z", "completed_at": "2026-12-01T04:59:30Z"}]}
check("timeout: by a step's duration", cs.hit_timeout(step_job, 0, nolog), True)
check("timeout: a short cancel is not", cs.hit_timeout(
    {"conclusion": "cancelled", "steps": []}, 1800, nolog), False)
check("timeout: a 300-min failure is not", cs.hit_timeout(
    {"conclusion": "failure"}, 300 * 60, nolog), False)
# measure 5: full scope from the scope line; no log = unknown, not guessed
fs = m["full_scope"]
check("full scope: all", (fs["scopes_all"], fs["runs_all"]), (2, [1004, 1005]))
check("full scope: known", fs["known"], 5)
check("full scope: share", fs["share_of_known"], 0.4)
check("full scope: unknown", (fs["unknown"], fs["unknown_no_log"], fs["runs_unknown"]),
      (1, 1, [1006]))
check("scoped log is not all", cs.parse_log(load("log-2001.txt"))["scopes"], "tools docs")
check("full-scope log", cs.parse_log(load("log-2005.txt"))["scopes"], "all")
check("log without a scope line is unknown",
      cs.analyze(runs[:1], jobs, pulls, {2001: "no scope here"}, SINCE, UNTIL)
      ["measures"]["full_scope"]["unknown_no_scope_line"], 1)
# measure 6: the environment step (run 1005: 45 minutes; 1003: 30)
es = m["environment_step"]
check("env step: max min", es["min"]["max"], 45.0)
check("env step: over 10 min", (es["over"], [r["run"] for r in es["runs_over"]]),
      (2, [1003, 1005]))
check("env step: n", (es["min"]["n"], es["no_step"]), (6, 0))
# measure 7: merged per day (#11 and #13 merged in the window, #10 before it)
check("merged per day", m["merged_per_day"], {"2026-12-01": 2})
check("merged numbers", m["merged_pr_numbers"], [11, 13])
check("days of a window", cs._days(cs.parse_ts("2026-11-30T17:09:00Z"),
                                   cs.parse_ts("2026-12-01T17:45:00Z")),
      ["2026-11-30", "2026-12-01"])
check("nothing left out", m["left_out"], [])
# details
check("timeout runs", [t["run"] for t in rep["timeout_runs"]], [1004])
check("scopes all", rep["scope"]["scopes_all"], 2)
check("scope runs", rep["scope"]["runs_with_scope_line"], 5)
check("every row count", rep["scope"]["every_row_paths"]["tools/check.sh"], 2)
fr = {r["run"]: r for r in rep["failed_runs"]}
check("failed runs", sorted(fr), [1002, 1003])
check("only shared", fr[1002]["only_shared"], True)
check("own failure is not shared",
      [(f["row"], f["shared"]) for f in fr[1003]["rows"]],
      [("tools,check-gles3-failures-doc-selftest", True), ("test,es3_foo", False)])
check("environment failure", fr[1003]["env_failed"], ["HOST_DEQP_CTS: the build exited 1"])
check("named row", rep["rows"]["host-test,gpu-vivante"]["max"], 2001)
check("named row n", rep["rows"]["host-test,gpu-powervr"]["n"], 2)
env = rep["environment"]
check("env max", env["secs"]["max"], 2700.0)
check("env built", sorted(b["run"] for b in env["built_entries_runs"]), [1003, 1005])
check("runner", [r["runner"] for r in rep["runners"]][:2], ["ci-vm-01", "ci-vm-02"])
check("per day", rep["per_day"]["2026-12-01"]["runs"], 6)
check("percentile", cs.pct([1, 2, 3, 4], 50), 2.5)

# the text and --compare
txt = cs.report_text(rep)
check("text starts with the measures",
      [txt.index(f"({i})") for i in range(1, 8)] == sorted(txt.index(f"({i})") for i in range(1, 8)),
      True)
check("text: timeout", "timeout: 1 of 2 cancelled" in txt, True)
check("text: full scope", "2 of 5 runs with a scope line = 40 %; unknown 1" in txt, True)
check("text: env over", "over 10 min: 2 run(s)" in txt and "1005 (45 min)" in txt, True)
check("text: merged", "merged: #11 #13" in txt, True)
with tempfile.TemporaryDirectory() as td:
    a, b = os.path.join(td, "a.json"), os.path.join(td, "b.json")
    json.dump(rep, open(a, "w"))
    rep2 = json.loads(json.dumps(rep))
    rep2["measures"]["machine_hours_per_merged_pr"] = 2.875
    json.dump(rep2, open(b, "w"))
    out = io.StringIO()
    with contextlib.redirect_stdout(out):
        cs.main(["--compare", a, b])
    check("compare shows -50 %", "-50 %" in out.getvalue(), True)

    # the cache: a second read makes no request
    ca = cs.Api(td, token=None)
    with open(ca._path("json", cs.API + "/x", "json"), "w") as f:
        f.write("[1]")
    check("cached json read", ca.get_json("/x"), [1])
    with open(ca._path("log", f"{cs.API}/repos/{ca.repo}/actions/jobs/7/logs", "txt"), "w") as f:
        f.write("cached")
    check("cached log read", ca.get_log(7), "cached")

    # without a token: JSON goes to the unauthenticated API, logs are not fetched
    seen = []

    def fake_open(url, auth=True):
        seen.append((url, auth))
        return io.BytesIO(b"[2]")
    ca._open = fake_open
    check("uncached json without token: unauthenticated GET", ca.get_json("/y"), [2])
    check("  one request", len(seen), 1)
    check("uncached log without token: None, no request", (ca.get_log(8), len(seen)), (None, 1))

    def refused(url, auth=True):
        raise cs.urllib.error.HTTPError(url, 403, "rate limit", {}, None)
    ca._open = refused
    try:
        ca.get_json("/z")
        check("rate limit raises Unavailable", False, True)
    except cs.Unavailable:
        check("rate limit raises Unavailable", True, True)

    # fetch_all degrades: refused jobs and pulls are named, not fatal
    class Refusing(FixtureApi):
        def get_json(self, path, params=None):
            if "/jobs" in path and "1003" in path or path.endswith("/pulls"):
                raise cs.Unavailable(path + ": HTTP 403 without a token")
            return super().get_json(path, params)
    gaps = []
    r2, j2, p2 = cs.fetch_all(Refusing(), SINCE, UNTIL, gaps=gaps)
    check("refused: jobs before kept", sorted(j2), [1001, 1002])
    check("refused: pulls unknown", p2, None)
    check("refused: gaps named", len(gaps), 2)
    m2 = cs.analyze(r2, j2, p2, {}, SINCE, UNTIL)["measures"]
    check("refused: merged unknown", (m2["merged_prs"], m2["merged_per_day"]), (None, None))

    # main without a token: prints the measures and what it left out, exit 0
    class NoToken(FixtureApi):
        token = None

        def get_log(self, job_id):
            return None
    saved = cs.Api, os.environ.pop("GH_TOKEN", None), os.environ.pop("GITHUB_TOKEN", None)
    cs.Api = lambda cache, token, repo: NoToken()
    out, err = io.StringIO(), io.StringIO()
    try:
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            rc = cs.main(["--since", "2026-12-01T00:00:00Z", "--until", "2026-12-02T00:00:00Z",
                          "--cache", td])
        check("no token: exit 0", rc, 0)
        o = out.getvalue()
        check("no token: names what it left out",
              "left out" in o and "job logs of 6 run(s): no GH_TOKEN/GITHUB_TOKEN" in o, True)
        check("no token: full scope unknown", "unknown 6 (6 without a log" in o, True)
        check("no token: timeout still by duration", "timeout: 1 of 2 cancelled" in o, True)

        # --before/--after: both windows side by side with their run IDs
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            rc = cs.main(["--before", "2026-12-01T00:00:00Z..2026-12-02T00:00:00Z",
                          "--after", "2026-12-01T00:00:00Z..2026-12-01T12:00:00Z",
                          "--cache", td])
        o = out.getvalue()
        check("before/after: exit 0", rc, 0)
        check("before/after: both windows", "before: 2026-12-01T00:00:00Z .. 2026-12-02" in o
              and "after:  2026-12-01T00:00:00Z .. 2026-12-01T12" in o, True)
        check("before/after: run ids", "before runs (6): 1001 1002 1003 1004 1005 1006" in o
              and "after runs (6):" in o, True)
        check("before/after: timeout line", re.search(r"300-min timeout\s+1\s+1", o) is not None,
              True)
        check("before/after: env over line",
              re.search(r"environment step over 10 min, runs\s+2\s+2", o) is not None, True)
        check("before/after: merged per day halves the window, doubles",
              re.search(r"PRs merged per day\s+2\.0\s+4\.0\s+\+100 %", o) is not None, True)
    finally:
        cs.Api = saved[0]
        for k, v in zip(("GH_TOKEN", "GITHUB_TOKEN"), saved[1:]):
            if v is not None:
                os.environ[k] = v
    try:
        cs.window("2026-12-02T00:00:00Z..2026-12-01T00:00:00Z")
        check("window: reversed refused", False, True)
    except cs.argparse.ArgumentTypeError:
        check("window: reversed refused", True, True)

sys.exit(1 if fails else 0)
