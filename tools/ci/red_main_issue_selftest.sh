#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Pins tools/ci/red_main_issue.py, the step that turns a red gate run on main
# into a fix issue (docs/ci.md, "The nightly: a red one is a fix task"), on
# the cases under tools/testdata/red_main/, one JSON file each (JSON needs no
# licence header): its job_status, its gate log (log, one string per line),
# its api ("METHOD path" -> the response; a missing key or null is a 404)
# that replaces the script's one network function (Api.http), and its calls,
# the calls in order; then:
#   no-issue    no open issue labelled nightly-red: the label is made and one
#               issue opened, titled "main red: <row>", labelled nightly-red
#               and bug, naming the run, the row and the commits since the
#               last green run (a pull request in the issue list is no issue)
#   open-issue  an open one: a comment on it, no new issue (no second notice)
#   green       a run that did not fail: no call at all
#   cancelled   a run cut at the job's time limit (job status cancelled, no
#               summary line in the log): an issue titled "main red: run cut
#               at the time limit; failed: <row>" that says it was cut, counts
#               the rows that passed, names the failed one and the rows that
#               never started
#   main-watch  the run is main-watch's ("workflow" in the case): the last green
#               run is looked up in main-watch.yml, and the commit range starts
#               at main-watch's newer green run, not at the gate's
#   two-rows    two failed rows (one with warnings) both named; the FAIL lines
#               of a check.sh run inside a row's output are not rows
#   last green  a nightly's is the last green nightly or dispatched run, not a
#               newer green push run (it ran a part of the rows); a push
#               run's is the newest of all
# and both workflows (gate.yml, main-watch.yml) start the red-main job on the
# check job's result, failure or cancelled
# No case may mention anyone: every `@` in a body or title is defused.
set -u
cd "$(dirname "$0")/../.." || exit 2
out=$(python3 -I - "$PWD" <<'EOF'
import importlib.util, json, os, re, sys, tempfile
root = sys.argv[1]
spec = importlib.util.spec_from_file_location("red_main_issue", f"{root}/tools/ci/red_main_issue.py")
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)
data = f"{root}/tools/testdata/red_main"
fails = 0
checks = 0

def check(case, ok, what):
    global fails, checks
    checks += 1
    if not ok:
        fails += 1
        print(f"FAIL {case}: {what}")

class Stub(m.Api):
    def __init__(self, api):
        super().__init__("https://api.invalid", "signal-slot/yakogl", "")
        self.api, self.calls = api, []
    def http(self, method, path, query=None, body=None):
        self.calls.append((method, path, query, body))
        return self.api.get(f"{method} {path}")

env = {"repo": "signal-slot/yakogl", "run_id": "900", "sha": "c" * 40,
       "server": "https://github.com", "api": "https://api.invalid"}
results = {}
tmp = tempfile.mkdtemp(dir=os.environ.get("TMPDIR"))
for name in sorted(os.listdir(data)):
    if not name.endswith(".json"):
        continue
    case = name[:-5]
    spec_ = json.load(open(f"{data}/{name}"))
    log = f"{tmp}/{case}.log"
    with open(log, "w") as f:
        f.write("\n".join(spec_["log"]))
    stub = Stub(spec_["api"])
    said = m.run(stub, dict(env, workflow=spec_.get("workflow", "")), spec_["job_status"], log)
    got = [f"{c[0]} {c[1]}" for c in stub.calls]
    want = spec_["calls"]
    check(case, got == want, f"calls\n  got  {got}\n  want {want}")
    for meth, path, query, body in stub.calls:
        for v in (body or {}).values():
            if isinstance(v, str):
                check(case, "@" not in v.replace("@​", ""), f"an undefused @ in {meth} {path}: {v!r}")
    results[case] = (said, stub.calls)

def posted(case, suffix):
    return [c[3] for c in results[case][1] if c[0] == "POST" and c[1].endswith(suffix)]

# no-issue: one issue, its title, labels and body
issue = posted("no-issue", "/issues")
check("no-issue", len(issue) == 1, f"{len(issue)} issues opened, not 1")
if issue:
    b = issue[0]
    check("no-issue", b["title"] == "main red: tools/check-gles3-failures-doc-selftest.sh", f"title {b['title']!r}")
    check("no-issue", b["labels"] == ["nightly-red", "bug"], f"labels {b['labels']}")
    for want in ("https://github.com/signal-slot/yakogl/actions/runs/900",
                 "- `tools/check-gles3-failures-doc-selftest.sh`",
                 "actions/runs/800", "bbbbbbbbbbbb docs: the AM62P family table",
                 "cccccccccccc tests: bump @​types/node", "1 failed, 0 gap(s)"):
        check("no-issue", want in b["body"], f"body lacks {want!r}")
    check("no-issue", "host-test,gpu-vivante" not in b["body"], "body names a row that passed")
lab = posted("no-issue", "/labels")
check("no-issue", len(lab) == 1 and lab[0]["name"] == "nightly-red", f"label made: {lab}")
q = [c[2] for c in results["no-issue"][1] if c[1].endswith("/issues") and c[0] == "GET"]
check("no-issue", q and q[0].get("labels") == "nightly-red" and q[0].get("state") == "open", f"issue query {q}")
q = [c[2] for c in results["no-issue"][1] if c[1].endswith("/runs")]
check("no-issue", q and q[0].get("branch") == "main" and q[0].get("status") == "success", f"runs query {q}")

# open-issue: one comment on #42, nothing opened
check("open-issue", not posted("open-issue", "/yakogl/issues"), "an issue was opened beside the open one")
com = posted("open-issue", "/issues/42/comments")
check("open-issue", len(com) == 1 and "check-gles3-failures-doc-selftest.sh" in com[0]["body"], f"comment {com}")
check("open-issue", "#42" in results["open-issue"][0], f"said {results['open-issue'][0]!r}")

# green: nothing
check("green", results["green"][1] == [], f"calls {results['green'][1]}")
check("green", "nothing to do" in results["green"][0], f"said {results['green'][0]!r}")

# two-rows: both rows named, the inner run's FAIL line not
issue = posted("two-rows", "/issues")
check("two-rows", len(issue) == 1, f"{len(issue)} issues opened, not 1")
if issue:
    b = issue[0]
    want = "main red: test es3_msaa_gl_counts (host-test), clippy host-test,gpu-powervr: 2 warning(s)"
    check("two-rows", b["title"] == want, f"title {b['title']!r}")
    for row in ("- `test es3_msaa_gl_counts (host-test)`", "- `clippy host-test,gpu-powervr: 2 warning(s)`"):
        check("two-rows", row in b["body"], f"body lacks {row!r}")
    check("two-rows", "inner-row-of-a-selftest" not in b["body"] + b["title"], "a FAIL line of an inner check.sh named as a row")

# cancelled: one issue that says the run was cut, which rows passed and failed
issue = posted("cancelled", "/issues")
check("cancelled", len(issue) == 1, f"{len(issue)} issues opened, not 1")
if issue:
    b = issue[0]
    check("cancelled", b["title"] == "main red: run cut at the time limit; failed: tools/check-gles3-failures-doc-selftest.sh", f"title {b['title']!r}")
    for want in ("cut at the job's time limit", "Rows that finished and passed: 3", "Rows that failed: 1",
                 "- `tools/check-gles3-failures-doc-selftest.sh`", "never started", "actions/runs/900",
                 "bbbbbbbbbbbb docs: the AM62P family table"):
        check("cancelled", want in b["body"], f"body lacks {want!r}")
check("cancelled", not results["cancelled"][1] or "failed_steps" not in repr(results["cancelled"][1]) and not any("/jobs" in c[1] for c in results["cancelled"][1]), "asked for failed steps of a cut run")

# main-watch: the range starts at main-watch's green run (850, dddd...), not gate's
issue = posted("main-watch", "/issues")
check("main-watch", len(issue) == 1, f"{len(issue)} issues opened, not 1")
if issue:
    b = issue[0]["body"]
    check("main-watch", "actions/runs/850" in b and "dddddddddddd" in b, "body lacks main-watch's green run")
    check("main-watch", "actions/runs/800" not in b and "bbbbbbbbbbbb" not in b, "the range reaches back to the gate's green run")
    check("main-watch", "cccccccccccc tests: bump" in b, "body lacks the commit since main-watch's green run")
check("workflow", m.workflow_of("signal-slot/yakogl/.github/workflows/main-watch.yml@refs/heads/main") == "main-watch.yml", "ref")
class Greens(m.Api):
    def http(self, method, path, query=None, body=None):
        runs = [{"id": i, "event": e, "head_sha": s * 40} for i, e, s in
                ((9, "push", "9"), (7, "schedule", "7"), (8, "workflow_dispatch", "8"), (6, "schedule", "6"))]
        return {"workflow_runs": [r for r in runs if query.get("event") in (None, r["event"])]}
greens = Greens("https://api.invalid", "o/r", "")
for event, own, want in (("push", 900, "9"), ("schedule", 900, "8"), ("workflow_dispatch", 8, "7")):
    got = greens.last_green(own, "gate.yml", event)
    check("last green", got and got[0] == want * 40, f"for a {event} run: {got}")
check("workflow", m.workflow_of("") == "gate.yml" and m.workflow_of("x/y/.github/workflows/gate.yml@r") == "gate.yml", "default")

# the parser on the pieces the cases leave out
f, g, s = m.failed_rows("")
check("parse", (f, g, s) == ([], [], None), f"empty log: {(f, g, s)}")
f, g, s = m.failed_rows("\x1b[33mgap   zephyr image: an input is missing (a gap is not a pass) [0s]\x1b[0m\nZEPHYR_WS not set\n")
check("parse", g == ["zephyr image"] and f == [], f"gap: {(f, g)}")
# a gap's line with the row's times under it (check.sh since issue #25313),
# then 5 lines of its output whose last is a FAIL line of an inner run, and
# a real FAIL row after them
f, g, s = m.failed_rows("gap   v3d71: an input is missing (a gap is not a pass) [3s]\n"
                        "      time  +1.0s..+4.0s: waited 0.0s for a place in the pool, 0.0s for earlier rows\n"
                        "o1\no2\no3\no4\nFAIL  inner [1s]\nFAIL  outer row: 1 warning(s) [2s]\n")
check("parse", g == ["v3d71"] and f == ["outer row: 1 warning(s)"], f"gap with times: {(f, g)}")
t = m.title_of(["a", "b", "c", "d"], ["z"], [])
check("parse", t == "main red: a, b, c (+2 more)", f"title {t!r}")
t = m.title_of([], [], ["check: the project environment"])
check("parse", t == "main red: step check: the project environment", f"title {t!r}")

import shutil
shutil.rmtree(tmp)
# both workflows' red-main jobs run on the check job's result: failure() and
# cancelled() are both false after a job cut at its own timeout-minutes
for wf in ("gate.yml", "main-watch.yml"):
    text = open(f"{root}/.github/workflows/{wf}").read()
    job = re.search(r"^  red-main:\n((?:    .*\n|\n)+)", text, re.M)
    cond = re.search(r"^    if: (.*)$", job.group(1), re.M) if job else None
    cond = cond.group(1) if cond else ""
    check(wf, cond.startswith("always() && "), f"red-main's condition does not start with always(): {cond!r}")
    for result in ("failure", "cancelled"):
        check(wf, f"needs.check.result == '{result}'" in cond, f"red-main's condition does not test needs.check.result for {result}: {cond!r}")

check("cases", {"cancelled", "green", "main-watch", "no-issue", "open-issue", "two-rows"} <= set(results), f"cases {sorted(results)}")
print(f"red_main_issue_selftest: {checks} checks, {fails} failed")
sys.exit(1 if fails else 0)
EOF
)
rc=$?
printf '%s\n' "$out"
# the script itself, as the workflow runs it: a run that did not fail does
# nothing and needs neither a token nor the network
said=$(env -u GITHUB_TOKEN -u GITHUB_REPOSITORY python3 -I tools/ci/red_main_issue.py --job-status success --log /nonexistent 2>&1)
if [ $? -ne 0 ] || [[ "$said" != *"nothing to do"* ]]; then
  echo "FAIL cli: --job-status success: $said"
  rc=1
fi
[ "$rc" -eq 0 ] && echo "red_main_issue_selftest: ok"
exit "$rc"
