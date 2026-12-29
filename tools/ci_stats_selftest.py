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
        if path.endswith("/main-watch.yml/runs"):
            return json.loads(load("mw-runs.json"))
        if path.endswith("/runs"):
            return json.loads(load("runs.json"))
        m = re.search(r"/runs/(\d+)/jobs$", path)
        if m and m.group(1).startswith("300"):
            return json.loads(load(f"mw-jobs-{m.group(1)}.json"))
        if m:
            return json.loads(load(f"jobs-{m.group(1)}.json"))
        if path == "/search/issues":
            return json.loads(load("search-merged.json"))
        raise AssertionError(path)

    token = "fixture"

    def get_annotations(self, job_id):
        return None          # a run from before the gate wrote notices

    def get_log(self, job_id):
        # run 1006 has no log file: a log that could not be fetched
        for n in (f"log-{job_id}.txt", f"mw-log-{job_id}.txt"):
            if os.path.exists(os.path.join(FIX, n)):
                return load(n)
        return None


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
# the current scope line: 'N path(s), <reason>' ('every row: ...', 'reads record of ...')
for name, want_full in (("log-2005.txt", True), ("log-2001.txt", False),
                        ("log-scope-every.txt", True), ("log-scope-reads.txt", False)):
    pl = cs.parse_log(load(name))
    check("scope line parsed: " + name, (pl["scopes"] is not None, pl["paths"] is not None), (True, True))
    check("scope line full: " + name, cs.is_full_scope(pl["scopes"]), want_full)
check("scope line 'every row' reason", cs.parse_log(load("log-scope-every.txt"))["scopes"].startswith("every row: "), True)
check("scope line 'reads record' reason", cs.parse_log(load("log-scope-reads.txt"))["scopes"].startswith("reads record of "), True)
# today's change.sh: the reason comes on the lines after 'N path(s)'
for name, want_full in (("log-scope-multiline-every.txt", True),
                        ("log-scope-multiline-norecord.txt", True),
                        ("log-scope-multiline-reads.txt", False)):
    pl = cs.parse_log(load(name))
    check("multi-line scope parsed: " + name, (pl["scopes"] is not None, pl["paths"] is not None), (True, True))
    check("multi-line scope full: " + name, cs.is_full_scope(pl["scopes"]), want_full)
check("multi-line 'every row' reason", cs.parse_log(load("log-scope-multiline-every.txt"))["scopes"].startswith("every row: tools/check.sh"), True)
check("multi-line 'reads record' reason", cs.parse_log(load("log-scope-multiline-reads.txt"))["scopes"].startswith("reads record of 0123456789: 2 file(s)"), True)
check("path count without a reason line is unknown", cs.parse_log(
    "check.sh: --changed 1234567: 3 path(s)\nok    x [1s]\n")["scopes"], None)
check("log and notice classify alike", cs.is_full_scope(cs.parse_notices(
    [{"title": "gate-scope", "message": "3 path(s), every row: x"}])["scope"]), True)
check("log without a scope line is unknown",
      cs.analyze(runs[:1], jobs, pulls, {2001: "no scope here"}, SINCE, UNTIL)
      ["measures"]["full_scope"]["unknown_no_scope_line"], 1)
# measure 6: the environment step (run 1005: 45 minutes; 1003: 30)
es = m["environment_step"]
check("env step: max min", es["min"]["max"], 45.0)
check("env step: over 10 min", (es["over"], [r["run"] for r in es["runs_over"]]),
      (2, [1003, 1005]))
check("env step: n", (es["min"]["n"], es["no_step"]), (6, 0))
# measure 6 with the shared gate-env action (.github/actions/gate-env): in the
# jobs API its step is named 'the gate environment (...)', not the workflow's
# old inline 'the project environment (...)'; both names must count
check("env step: old name still matches",
      cs.env_step({"steps": [{"name": "the project environment (the dependency layout, "
                                                "tools/cts/deps-env.sh)",
                              "started_at": "2026-12-01T00:00:00Z",
                              "completed_at": "2026-12-01T00:00:20Z"}]}), 20.0)
check("env step: gate-env name matches",
      cs.env_step({"steps": [{"name": "the gate environment (warm check, then the job-built "
                                                "dependencies; ./.github/actions/gate-env)",
                              "started_at": "2026-12-01T00:00:00Z",
                              "completed_at": "2026-12-01T00:00:30Z"}]}), 30.0)
check("env step: another step is not the environment step",
      cs.env_step({"steps": [{"name": "Set up job",
                              "started_at": "2026-12-01T00:00:00Z",
                              "completed_at": "2026-12-01T00:02:00Z"}]}), None)
ge = json.loads(load("jobs-gate-env-step.json"))["jobs"]
gruns = [{"id": 7001, "event": "pull_request", "created_at": "2026-12-01T00:00:00Z"},
         {"id": 7002, "event": "pull_request", "created_at": "2026-12-01T01:00:00Z"}]
ges = cs.analyze(gruns, {7001: [ge[0]], 7002: [ge[1]]}, [], {}, SINCE, UNTIL)["measures"] \
    ["environment_step"]
check("gate-env fixture: both runs read their env step", (ges["min"]["n"], ges["no_step"]), (2, 0))
check("gate-env fixture: over 10 min counted, under not",
      (ges["over"], [r["run"] for r in ges["runs_over"]],
       [r["min"] for r in ges["runs_over"]]), (1, [7001], [12.0]))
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

# --workflow: main-watch.yml, one run that skipped early and one that ran rows
check("workflow timeout read from the tree", (cs.workflow_timeout("gate.yml"),
      cs.workflow_timeout("main-watch.yml")), (300, 90))
check("workflow timeout: no such file", cs.workflow_timeout("nope.yml"), None)
mr, mj, mp = cs.fetch_all(api, SINCE, UNTIL, workflow="main-watch.yml")
check("main-watch runs read", [r["id"] for r in mr], [3001, 3002])
mlogs = {j["id"]: api.get_log(j["id"]) for js in mj.values() for j in js}
mrep = cs.analyze(mr, mj, mp, mlogs, SINCE, UNTIL, timeout_min=90, workflow="main-watch.yml")
mm = mrep["measures"]
w = mm["main_watch"]
check("main-watch: skipped run", (w["skipped"]["run_ids"], w["skipped"]["hours"]), ([3001], 30 / 3600))
check("main-watch: run with rows", (w["ran"]["run_ids"], w["ran"]["hours"]), ([3002], 1.5))
check("main-watch: nothing unknown", w["unknown"]["runs"], 0)
check("main-watch: timeout is the workflow's own", mm["timeout"]["limit_min"], 90)
check("main-watch: scope of a skipped run is n/a, not unknown",
      (mm["full_scope"]["n_a_skipped"], mm["full_scope"]["unknown"], mm["full_scope"]["known"]),
      (1, 0, 1))
# a hand-started run (workflow_dispatch) on main is not the nightly; main-watch's
# schedule runs are labelled by their workflow
dr = json.loads(load("runs-dispatch-main.json"))["workflow_runs"]
dj = {1007: [dict(j, run_id=1007) for j in json.loads(load("jobs-1004.json"))["jobs"]]}
drep = cs.analyze(dr, dj, [], {}, SINCE, UNTIL)
dv = drep["measures"]["vms_at_once"]
check("dispatch on main: not nightly", dv["nightly"]["max"], 0)
check("dispatch on main: counted by hand", dv["by_hand"]["max"], 1)
check("run kinds", [cs.run_kind(e, w) for e, w in (
    ("schedule", "gate.yml"), ("workflow_dispatch", "gate.yml"),
    ("pull_request", "gate.yml"), ("schedule", "main-watch.yml"),
    ("workflow_dispatch", "main-watch.yml"))],
    ["nightly", "by_hand", "pr", "main_watch", "by_hand"])
check("main-watch schedule runs are main_watch, not nightly",
      (mm["vms_at_once"]["main_watch"]["max"], mm["vms_at_once"]["nightly"]["max"]), (1, 0))
check("main-watch: 90-min step counts as the timeout", cs.hit_timeout(
    {"conclusion": "cancelled", "steps": []}, 90 * 60, nolog, 90), True)
check("main-watch: 90 min is no timeout of the gate", cs.hit_timeout(
    {"conclusion": "cancelled", "steps": []}, 90 * 60, nolog), False)
mtxt = cs.report_text(mrep)
check("main-watch text: split", "skipped early" in mtxt and "ran rows" in mtxt
      and "n/a 1 (skipped early" in mtxt and "1.50 machine-hours" in mtxt, True)
check("gate report has no main-watch split", "main_watch" in m or "(8)" in cs.report_text(rep), False)
check("job without the check.sh step is unknown", cs.skip_state({"steps": []}), "unknown")

# the check job's notices (check-run annotations) when there is no log: no token needed
class NoticeApi(FixtureApi):
    """annotations-<job>.json; a job with no file is a 404 (None)."""
    token = None

    def get_annotations(self, job_id):
        n = f"annotations-{job_id}.json"
        return json.loads(load(n)) if os.path.exists(os.path.join(FIX, n)) else None

    def get_log(self, job_id):
        return None


napi, ngaps = NoticeApi(), []
nt = cs.notices_of(napi, jobs, runs, ngaps, lambda jid: False)
check("notices: jobs with annotations read, 404 is none",
      {k: v is not None for k, v in sorted(nt.items())},
      {2001: True, 2002: True, 2003: True, 2004: True, 2005: True, 2006: False})
check("notices: scoped run", (nt[2001]["scope"], nt[2001]["paths"], nt[2001]["failed"]),
      ("tools docs", 3, []))
check("notices: full-scope run", (nt[2005]["scope"], nt[2005]["slow"]),
      ("all", {"host-test,gpu-vivante": 793}))
check("notices: failed run rows", nt[2003]["failed"],
      ["tools,check-gles3-failures-doc-selftest", "test,es3_foo"])
check("notices: a full run has no scope line", (nt[2004]["scope"], nt[2004]["slow"]), (None, {}))
_cur = cs.parse_notices([{"title": "gate-scope", "message":
    "3 path(s), every row: tools/check.sh (outside the row definitions: data:ROW_DEF_VOLATILE)"}])
check("notices: the scope line of change.sh today (path count and reason)",
      (_cur["paths"], _cur["scope"]),
      (3, "every row: tools/check.sh (outside the row definitions: data:ROW_DEF_VOLATILE)"))
check("notices: none of the three is None", cs.parse_notices([]), None)
check("notices: other annotations are not ours",
      cs.parse_notices([{"title": "warning", "message": "x"}]), None)
check("notices: a malformed slow entry is dropped, not guessed",
      cs.parse_notices([{"title": "gate-slow-rows", "message": "a=1, b=x, c"}])["slow"], {"a": 1})
_ann = lambda n: json.load(open(os.path.join(FIX, n)))
check("notices: a failed row name with spaces stays whole",
      cs.parse_notices(_ann("annotations-failed-spaces.json"))["failed"],
      ["test es3_msaa_pvr gpu-powervr", "host-test,gpu-powervr shaderc-online"])
check("notices: the older space-joined failed rows still split on spaces",
      cs.parse_notices([{"title": "gate-failed-rows", "message": "a,b c"}])["failed"], ["a,b", "c"])
nrep = cs.analyze(runs, jobs, pulls, {}, SINCE, UNTIL, notices=nt)
nfs = nrep["measures"]["full_scope"]
check("notices: full-scope share from gate-scope",
      (nfs["known"], nfs["scopes_all"], nfs["runs_all"]), (4, 2, [1002, 1005]))
check("notices: run without notices stays unknown", 1006 in nfs["runs_unknown"], True)
check("notices: a run with the scope 'none' stays unknown", 1004 in nfs["runs_unknown"], True)
nn = nrep["notices"]
check("notices: runs read and with notices", (nn["read"], nn["with_notices"]), (6, 5))
check("notices: the run without any is listed", 1006 in nn["without_notices"], True)
check("notices: failed rows count the failed runs",
      {r: d["runs"] for r, d in nn["failed_rows"].items()},
      {"tools,check-gles3-failures-doc-selftest": 2, "test,es3_foo": 1})
check("notices: a row's median over the runs listing it",
      (nn["slow_rows"]["tools,check-gles3-failures-doc-selftest"]["n"],
       nn["slow_rows"]["tools,check-gles3-failures-doc-selftest"]["median"]), (2, 40.0))
check("notices: slowest rows come longest median first",
      list(nn["slow_rows"])[0], "host-test,gpu-powervr")
pages = []


class Paged(cs.Api):
    def get_json(self, path, params=None, absent=()):
        pages.append((path, params["page"], absent))
        return [{"title": "x"}] * (100 if params["page"] == 1 else 3)
pg = Paged(tempfile.gettempdir(), token=None, repo="x/y").get_annotations(77)
check("annotations: paged by 100, no token, 404 tolerated",
      (len(pg), [p[:2] for p in pages], pages[0][2] != ()),
      (103, [("/repos/x/y/check-runs/77/annotations", 1),
             ("/repos/x/y/check-runs/77/annotations", 2)], True))
check("notices: log text wins, notices are not read for it",
      cs.analyze(runs, jobs, pulls, logs, SINCE, UNTIL, notices=nt)["notices"]["read"], 1)
ntxt = cs.report_text(nrep)
check("notices: text section", "from the check job's notices" in ntxt
      and "failed rows, runs that failed on each" in ntxt
      and "host-test,gpu-vivante: n=2 median 1397.0" in ntxt, True)
check("notices: no section when none was read",
      "from the check job's notices" in cs.report_text(rep), False)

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

    # pacing by the rate-limit headers; the fixture is a near-empty budget
    class Resp(io.BytesIO):
        def __init__(self, body, headers):
            super().__init__(body)
            self.headers = headers

    hdrs = json.loads(load("rate-limited-headers.json"))
    for mode in ("stop", "wait"):
        slept, now = [], [1000000.0]
        rl = cs.Api(os.path.join(td, "rl-" + mode), token="t", on_limit=mode, reserve=3,
                    sleep=lambda d, slept=slept, now=now: (slept.append(d),
                                                           now.__setitem__(0, now[0] + d)),
                    clock=lambda now=now: now[0])
        sent = []

        def send(req, sent=sent, hdrs=hdrs, now=now):
            sent.append(req.full_url)
            h = dict(hdrs)
            if len(sent) > 1 and now[0] >= 1000060:
                h["X-RateLimit-Remaining"] = "5000"
            return Resp(b"[1]", h)
        rl._send = send
        check(mode + ": first request goes out", rl.get_json("/a"), [1])
        check(mode + ": budget read from the headers", rl.budget["core"], (2, 1000060.0))
        if mode == "stop":
            try:
                rl.get_json("/b")
                check("stop: low budget raises RateLimited", False, True)
            except cs.RateLimited as e:
                check("stop: low budget raises RateLimited", "resets at" in str(e), True)
            check("stop: no request made after the stop", len(sent), 1)
            check("stop: cached request still read", rl.get_json("/a"), [1])
            check("stop: log not fetched, None", rl.get_log(9), None)
            check("stop: search budget is separate", rl._pace(cs.API + "/search/issues"), None)
            # the run stops cleanly with what it has; unfetched runs are counted
            class Low(FixtureApi):
                def get_json(self, path, params=None):
                    if "/jobs" in path and "1003" in path:
                        raise cs.RateLimited(path + ": core rate limit")
                    return super().get_json(path, params)
            g = []
            r3, j3, p3 = cs.fetch_all(Low(), SINCE, UNTIL, gaps=g)
            check("stop: jobs before the limit kept", sorted(j3), [1001, 1002])
            check("stop: unfetched runs", len(r3) - len(j3), 4)
        else:
            check("wait: second request waits for the reset", rl.get_json("/b"), [1])
            check("wait: slept until the reset plus one", slept, [61.0])
            check("wait: two requests sent", len(sent), 2)

    # a 403 that spends the budget: wait retries after the reset, stop raises
    for mode in ("stop", "wait"):
        now, slept, calls = [1000000.0], [], []
        r4 = cs.Api(os.path.join(td, "r4-" + mode), token="t", on_limit=mode,
                    sleep=lambda d, now=now, slept=slept: (slept.append(d),
                                                           now.__setitem__(0, now[0] + d)),
                    clock=lambda now=now: now[0])

        def send4(req, calls=calls, now=now):
            calls.append(1)
            if len(calls) == 1:
                raise cs.urllib.error.HTTPError(
                    req.full_url, 403, "rate limit",
                    {"X-RateLimit-Remaining": "0", "X-RateLimit-Reset": "1000030"}, None)
            return Resp(b"[7]", {"X-RateLimit-Remaining": "4999", "X-RateLimit-Reset": "1003600"})
        r4._send = send4
        try:
            got = r4.get_json("/c")
        except cs.Unavailable:
            got = "unavailable"
        check("403 spent budget: " + mode, (got, slept), ([7], [31.0]) if mode == "wait"
              else ("unavailable", []))

    # merged pull requests through the search API: query and result
    qs = []

    class Search(FixtureApi):
        def get_json(self, path, params=None):
            qs.append((path, params))
            return super().get_json(path, params)
    sp = cs._fetch_pulls(Search(), "x/y", SINCE, UNTIL)
    check("search: one request", len(qs), 1)
    check("search: path", qs[0][0], "/search/issues")
    check("search: query",
          qs[0][1]["q"], "repo:x/y is:pr is:merged base:main merged:"
          "2026-12-01T00:00:00Z..2026-12-02T00:00:00Z")
    check("search: numbers and merge times", [(p["number"], p["merged_at"]) for p in sp][1],
          (11, "2026-12-01T03:10:00Z"))

    # fetch_all degrades: refused jobs and pulls are named, not fatal
    class Refusing(FixtureApi):
        def get_json(self, path, params=None):
            if "/jobs" in path and "1003" in path or path == "/search/issues":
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
    cs.Api = lambda cache, token, repo, **kw: NoToken()
    out, err = io.StringIO(), io.StringIO()
    try:
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            rc = cs.main(["--since", "2026-12-01T00:00:00Z", "--until", "2026-12-02T00:00:00Z",
                          "--cache", td, "--source", "api"])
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
                          "--cache", td, "--source", "api"])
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
    # --on-limit's default depends on the token; an explicit value wins; a cut
    # or empty fetch exits 3 and says so
    seen = {}

    class Cut(NoToken):
        def get_json(self, path, params=None):
            if "/jobs" in path and "1003" in path:
                raise cs.RateLimited(path + ": core rate limit")
            return super().get_json(path, params)

    class Empty(NoToken):
        def get_json(self, path, params=None):
            if path.endswith("/runs"):
                return {"workflow_runs": []}
            return super().get_json(path, params)

    def run_main(extra, token, cls=NoToken):
        for k in ("GH_TOKEN", "GITHUB_TOKEN"):
            os.environ.pop(k, None)
        if token:
            os.environ["GH_TOKEN"] = "t"

        def mk(cache, tok, repo, **kw):
            seen.update(kw)
            return cls()
        cs.Api = mk
        o, e = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(o), contextlib.redirect_stderr(e):
            rc = cs.main(["--since", "2026-12-01T00:00:00Z", "--until",
                          "2026-12-02T00:00:00Z", "--cache", td, "--source", "api"] + extra)
        os.environ.pop("GH_TOKEN", None)
        return rc, e.getvalue()
    try:
        rc, e = run_main([], False)
        check("on-limit: no token, none given: wait, said on stderr",
              (seen["on_limit"], "default wait" in e and "no GH_TOKEN" in e), ("wait", True))
        rc, e = run_main([], True)
        check("on-limit: token, none given: stop, said on stderr",
              (seen["on_limit"], "default stop" in e), ("stop", True))
        rc, e = run_main(["--on-limit", "stop"], False)
        check("on-limit: explicit stop kept without a token",
              (seen["on_limit"], "default" in e.split("ci_stats: no GH_TOKEN")[0]), ("stop", False))
        rc, e = run_main(["--on-limit", "wait"], True)
        check("on-limit: explicit wait kept with a token", seen["on_limit"], "wait")
        rc, e = run_main([], False, Cut)
        check("cut fetch: exit 3 and the message",
              (rc, "INCOMPLETE" in e and "the jobs of the runs" in e), (3, True))
        rc, e = run_main([], False, Empty)
        check("0 runs while pull requests merged: exit 3 and the message",
              (rc, "INCOMPLETE" in e and "0 runs fetched" in e), (3, True))
        rc, e = run_main([], False)
        check("complete fetch: exit 0, no incomplete line", (rc, "INCOMPLETE" in e), (0, False))
    finally:
        cs.Api = saved[0]
    try:
        cs.window("2026-12-02T00:00:00Z..2026-12-01T00:00:00Z")
        check("window: reversed refused", False, True)
    except cs.argparse.ArgumentTypeError:
        check("window: reversed refused", True, True)

# (5b) the reads record: N, M and the commit, from a log or a gate-scope notice
def _count(sha, n, mm):
    return (f"reads record of {sha}: {n} row(s) answer by what they read, {mm} of them "
            "reached; 0 added path(s) cargo would find as a target")


def _log(*lines):
    return "".join(f"2026-12-28T00:00:00.0000000Z {x}\n" for x in lines)


def _note(msg):
    return cs.parse_notices([{"title": "gate-scope", "message": msg}])


rids = [8001, 8002, 8003, 8004, 8005, 8006]
mins = {8001: 100, 8002: 20, 8003: 30, 8004: 200, 8005: 40, 8006: 10}
rruns = [{"id": i, "event": "pull_request", "created_at": "2026-12-01T00:00:00Z"} for i in rids]
rjobs = {i: [{"id": i + 100, "name": "check", "conclusion": "failure" if i == 8006 else "success",
              "started_at": "2026-12-01T00:00:00Z",
              "completed_at": cs.iso(cs.parse_ts("2026-12-01T00:00:00Z") + 60 * mins[i])}]
         for i in rids}
# 8001 and 8003 from logs, 8002 and 8006 from notices; 8004 a full run, 8005 no notice
rlogs = {8101: _log("check.sh: --changed 1234567: 3 path(s)",
                    "check.sh: reads record of aaaaaaaaaa: 2 path(s) of the change are new since it;"
                    " 1 file(s) changed since it name one: their 3 reader row(s) run",
                    "check.sh: " + _count("aaaaaaaaaa", 2242, 1903)),
         8103: _log("check.sh: --changed 1234567: 4 path(s), " + _count("bbbbbbbbbb", 709, 38)),
         8104: _log("check.sh: --changed 1234567: 2 path(s)",
                    "      every row: tools/check.sh (engine)")}
rnotes = {8102: _note("5 path(s), " + _count("bbbbbbbbbb", 709, 38)),
          8106: _note("1 path(s), " + _count("aaaaaaaaaa", 2242, 1121)),
          8105: None}
rrep = cs.analyze(rruns, rjobs, [], rlogs, SINCE, UNTIL, notices=rnotes)
rr = rrep["measures"]["reads_record"]
per = {p["run"]: (p["commit"], p["answered"], p["reached"]) for p in rr["per_run"]}
check("reads: N=2242 M=1903 from a multi-line log", per[8001], ("aaaaaaaaaa", 2242, 1903))
check("reads: N=709 M=38 from a notice", per[8002], ("bbbbbbbbbb", 709, 38))
check("reads: N=709 M=38 from the path-count line", per[8003], ("bbbbbbbbbb", 709, 38))
check("reads: a full run is unknown", per[8004], (None, None, None))
check("reads: no scope notice is unknown", per[8005], (None, None, None))
check("reads: known and unknown", (rr["known"], rr["unknown"]), (4, 2))
check("reads: N median and range", rr["answered"],
      {"median": 1475.5, "min": 709, "max": 2242})
check("reads: distinct record commits", rr["commits"], 2)
check("reads: at least half, exactly half counts",
      (rr["half_reached"], rr["half_of"], rr["runs_half_reached"]), (2, 4, [8001, 8006]))
check("reads: share of known runs", rr["share_half_reached"], 0.5)
check("reads: passing runs by commit and N",
      [(g["commit"], g["answered"], g["median_min"], g["run_ids"]) for g in rr["passing"]],
      [("aaaaaaaaaa", 2242, 100.0, [8001]), ("bbbbbbbbbb", 709, 25.0, [8002, 8003])])
rfs = rrep["measures"]["full_scope"]
check("reads: full scope is unchanged", (rfs["scopes_all"], rfs["known"]), (1, 5))
rtxt = cs.report_text(rrep)
check("reads: text section",
      all(x in rtxt for x in ("median 1475.5 (range 709-2242), 2 record commit(s); unknown 2",
                              "2 of 4 runs = 50 %", "bbbbbbbbbb N=709: 25.0 min over 2 run(s)")),
      True)
ctxt = cs.compare_text(rep, rrep)
check("reads: compare shows it beside full scope, unknown window as -",
      ("reached >= half of the record's rows" in ctxt
       and "aaaaaaaaaa N=2242: 100.0 min over 1 run(s)" in ctxt), True)
none = rep["measures"]["reads_record"]
check("reads: a window with no count line is unknown, not zero",
      (none["answered"]["median"], none["share_half_reached"], none["passing"]), (None, None, []))

sys.exit(1 if fails else 0)
