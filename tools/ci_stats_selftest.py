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

    def get_log(self, job_id):
        return load(f"log-{job_id}.txt")


api = FixtureApi()
runs, jobs, pulls = cs.fetch_all(api, SINCE, UNTIL)
logs = {j["id"]: api.get_log(j["id"]) for js in jobs.values() for j in js if j["name"] == "check"}
rep = cs.analyze(runs, jobs, pulls, logs, SINCE, UNTIL)
m = rep["measures"]

# measure 1: time to verdict by conclusion (job start to completion)
v = m["time_to_verdict_min"]
check("runs read", len(rep["runners"]), 5)
check("success median", v["success"]["median"], 60.0)
check("failure median", v["failure"]["median"], 120.0)
check("failure p90", v["failure"]["p90"], 120.0)
check("cancelled", v["cancelled"]["median"], 300.0)
# measure 2: machine-hours / merged pull requests (11 h, 2 merged in the window)
check("machine hours", m["machine_hours"], 11.0)
check("merged in the window only", m["merged_prs"], 2)
check("hours per merged pr", m["machine_hours_per_merged_pr"], 5.5)
check("merged per day", m["merged_prs_per_day"], 2.0)
# measure 3: VMs at once
c = m["vms_at_once"]["all"]
check("vms max", c["max"], 3)
check("vms mean", c["mean"], 11 / 24)
check("vms p90", c["p90"], 2)
check("pr max", m["vms_at_once"]["pull_request"]["max"], 2)
check("nightly max", m["vms_at_once"]["nightly"]["max"], 1)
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
check("env max (45 min step)", env["secs"]["max"], 2700.0)
check("env over 10 min", sorted(e["run"] for e in env["over_10min"]), [1003, 1005])
check("env built", sorted(b["run"] for b in env["built_entries_runs"]), [1003, 1005])
check("runner", [r["runner"] for r in rep["runners"]][:2], ["ci-vm-01", "ci-vm-02"])
check("per day", rep["per_day"]["2026-12-01"]["runs"], 5)
check("percentile", cs.pct([1, 2, 3, 4], 50), 2.5)

# the five acceptance measures
check("timeout counted (job at the limit)", [t["run"] for t in rep["timeout_runs"]], [1004])
check("full-scope share", rep["scope"]["share_all"], 0.4)
check("no unknown scope with logs", rep["scope"]["unknown"], 0)
check("scoped runs are not full scope", rep["scope"]["runs_with_scope_line"] - rep["scope"]["scopes_all"], 3)
check("merged per day (fixture pull request in the window)", m["merged_prs_per_day"], 2.0)
check("verdict split", sorted(k for k in v if k in ("success", "failure")), ["failure", "success"])
al = dict(cs.accept_lines(rep))
check("(a) text", al["(a) runs cancelled by the 300-minute timeout"], "1 of 1 cancelled")
check("(c) text", "2 of 5 runs > 10 min" in al["(c) environment step"], True)
# no log: scope unknown, never guessed
logs2 = {k: t for k, t in logs.items() if k != 2001}
rep_nl = cs.analyze(runs, jobs, pulls, logs2, SINCE, UNTIL)
check("unknown without a log", rep_nl["scope"]["unknown"], 1)
check("share over known only", rep_nl["scope"]["share_all"], 0.5)
rep_none = cs.analyze(runs, jobs, pulls, {}, SINCE, UNTIL)
check("all unknown", (rep_none["scope"]["share_all"], rep_none["scope"]["unknown"]), (None, 5))
check("all-unknown text", "unknown (no scope line" in dict(cs.accept_lines(rep_none))["(b) runs with 'scopes: all'"], True)
# a cancelled job shorter than the limit but with a step that reached it
import copy
jobs3 = copy.deepcopy(jobs)
j3 = [j for j in jobs3[1004] if j["name"] == "check"][0]
j3["completed_at"] = "2026-12-01T01:00:00Z"
j3["steps"][1]["started_at"], j3["steps"][1]["completed_at"] = "2026-12-01T00:00:00Z", "2026-12-01T05:00:00Z"
check("timeout by step duration", len(cs.analyze(runs, jobs3, pulls, logs, SINCE, UNTIL)["timeout_runs"]), 1)
j3["steps"][1]["completed_at"] = "2026-12-01T00:30:00Z"
check("short cancel is no timeout", len(cs.analyze(runs, jobs3, pulls, {}, SINCE, UNTIL)["timeout_runs"]), 0)
# before / after: two windows with their run ids
wt = cs.windows_text(rep, rep_nl)
check("windows show run ids", "run ids, before: 1001 1002 1003 1004 1005" in wt, True)
check("windows show measures", "(d) merged pull requests per day" in wt and "(b) runs" in wt, True)
# no token: logs refuse, JSON is not refused (it would use the unauthenticated API)
with tempfile.TemporaryDirectory() as td0:
    nt = cs.Api(td0, token=None)
    try:
        nt.get_log(9)
        check("log without token refuses", False, True)
    except cs.NoRequest:
        check("log without token refuses", True, True)
    out, err = io.StringIO(), io.StringIO()
    _gj, _gl = cs.Api.get_json, cs.Api.get_log
    cs.Api.get_json = lambda self, path, params=None: FixtureApi().get_json(path, params)
    cs.Api.get_log = lambda self, jid: (_ for _ in ()).throw(cs.NoRequest("no token"))
    os.environ.pop("GH_TOKEN", None)
    os.environ.pop("GITHUB_TOKEN", None)
    with contextlib.redirect_stdout(out):
        rc = cs.main(["--since", "2026-12-01T00:00:00Z", "--until", "2026-12-02T00:00:00Z",
                      "--cache", td0])
    check("no token still reports", rc, 0)
    check("no token names what is left out", "measures left out:" in out.getvalue()
          and "5 run(s)" in out.getvalue() and "unknown (no scope line" in out.getvalue(), True)
    out = io.StringIO()
    with contextlib.redirect_stdout(out):
        cs.main(["--before", "2026-12-01T00:00:00Z..2026-12-02T00:00:00Z",
                 "--after", "2026-12-01T00:00:00Z..2026-12-02T00:00:00Z", "--cache", td0])
    check("before/after via main", "run ids, after:" in out.getvalue(), True)
    cs.Api.get_json, cs.Api.get_log = _gj, _gl

# the text and --compare
txt = cs.report_text(rep)
check("text starts with the measures", txt.index("(1)") < txt.index("(2)") < txt.index("(3)"), True)
with tempfile.TemporaryDirectory() as td:
    a, b = os.path.join(td, "a.json"), os.path.join(td, "b.json")
    json.dump(rep, open(a, "w"))
    rep2 = json.loads(json.dumps(rep))
    rep2["measures"]["machine_hours_per_merged_pr"] = 2.75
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

sys.exit(1 if fails else 0)
