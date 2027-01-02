#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""A red gate run on main becomes a fix issue (docs/ci.md, "The nightly: a red
one is a fix task").

usage: python3 -I tools/ci/red_main_issue.py --job-status <status> --log <gate-ci.log> [--workflow <file>]

Run by the `red-main` job of .github/workflows/gate.yml after a failed run on
main, with the workflow's token in GITHUB_TOKEN and the run's facts in the
variables GitHub sets (GITHUB_REPOSITORY, GITHUB_RUN_ID, GITHUB_SHA,
GITHUB_SERVER_URL, GITHUB_API_URL). It

1. reads the failed rows from tools/check.sh's log: the `FAIL  <label> [Ns]`
   and `FAIL  <label>: N warning(s) [Ns]` lines of report_row, and the `gap`
   lines (a gap is not a pass and turns the run red too); with no row in the
   log (the job failed before or after check.sh), the failed steps of the run;
   and, below the rows, what failed in each (the failed tests, an order run's
   seed and command, the first error or warning), from the rows' whole output
   in check-fail/: the answer of tools/ci/gate_failures.py, the extractor the
   run's notice `gate-failed-details` uses too, which shortens paths and
   redacts. The gate job keeps that answer in the artifact's
   gate-failed-details.json (tools/ci/gate_notices.py --details-out), cleaned
   on its own machine, whose names this job does not know; here it is only
   bounded (DETAILS characters) and, without the file, left out. It is not
   part of the key of step 4: the same rows failing on another test are the
   same failure;
2. finds the last green run of the workflow that is running (--workflow; by
   default the file of GITHUB_WORKFLOW_REF, gate.yml without it: main-watch.yml
   is judged against its own green runs) on main and lists the commits between
   its commit and this one; for a scheduled or dispatched run (GITHUB_EVENT_NAME)
   the last green one of those events: a green push run of the gate ran only
   the rows its landings reached and no clippy row (docs/ci.md, section 10);
3. opens an issue titled `main red: <rows>`, labelled LABEL and `bug` (the
   farm takes an open `bug` issue as a fix task, CONTRIBUTING.md), when no
   open issue labelled LABEL exists (the red episode has none yet);
4. on the open one, comments, unless a report already written there (a
   comment, or the issue's body) is of a run that failed the same way: then
   it adds nothing and updates that report's last lines, the newest run and
   how many runs failed that way (key_of, MARK, TALLY).

One notice per red episode: the new issue is it. A comment names nobody, and
every `@` taken from a commit or a log is defused, so no text of a run
mentions anyone. The episode ends when the fix closes the issue.

Every network call goes through Api.http(), which the self-test replaces
(tools/ci/red_main_issue_selftest.sh); nothing else here reaches the network.
A run cancelled on main (the job's timeout-minutes cuts it as `cancelled`, not
`failure`) is handled too: the issue or comment says the run was cut at the
limit and lists the rows that finished (ok), failed, and the rest of the plan,
which check.sh's log does not list: those rows never started or were cut
while running. Any other job status does nothing.
"""
import argparse
import hashlib
import json
import os
import re
import sys
import urllib.error
import urllib.parse
import urllib.request

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))  # python3 -I leaves it out
import gate_failures  # noqa: E402

LABEL = "nightly-red"
LABELS = (LABEL, "bug")
WORKFLOW = "gate.yml"
BRANCH = "main"
FULL_EVENTS = ("schedule", "workflow_dispatch")  # the gate's runs of every row
TITLE_ROWS = 3  # rows named in the title; the body names them all
MAX_COMMITS = 100
SAVED = "gate-failed-details.json"  # beside the log, in the run's artifact
DETAILS = 20000  # characters of what failed in the rows, while the body has room
BODY = 60000  # characters of a body with it; GitHub refuses more than 65536
# What the script writes into its own reports to know them again: MARK is the
# first line (a quote of it is not: a quote starts with `> `), TALLY the last
# two. Only a report of AUTHOR, whose token the workflow's is, is ever edited.
AUTHOR = "github-actions[bot]"
MARK = re.compile(r"\A<!-- red-main-issue key=(?P<key>[0-9a-f]{64}) -->")
TALLY = re.compile(r"<!-- red-main-tally runs=(?P<runs>\d+) last=(?P<last>\d+) -->\r?\n"
                   r"Runs that failed this way: \d+\.(?P<newest>[^\r\n]*)")
ANSI = re.compile(r"\x1b\[[0-9;]*m")
# report_row of tools/check.sh: a failed row, a row with warnings, a gap.
FAIL = re.compile(r"^FAIL  (?P<label>.+?)(?P<warn>: \d+ warning\(s\))? \[[0-9?]+s\]$")
GAP = re.compile(r"^gap   (?P<label>.+?): an input is missing")
# the row's times, which check.sh prints under a row's line (issue #25313)
TIME = re.compile(r"^      time  \+")
WHOLE = re.compile(r"^\(whole output: build/check-fail/(?P<pid>\d+)/\d+\.log\)$")
OK = re.compile(r"^ok    (?P<label>.+?) \[[0-9?]+s\]$")
SUMMARY = re.compile(r"^check\.sh: \d+ ok, (?P<failed>\d+) failed, (?P<gaps>\d+) gap\(s\)")


def failed_rows(text):
    """The rows check.sh reported as failed and as gaps, in log order, and its
    summary line (None when the log has none).

    A failed row's report is followed by the row's own output (its errors and
    last 40 lines) and closed by `(whole output: build/check-fail/<pid>/<n>.log)`,
    where <pid> is check.sh's own. A row that runs a check.sh of its own (a
    self-test) can carry that inner run's FAIL lines in its output, with
    another pid: they are not rows of this run. So the outer pid is the one of
    the last such line, and a FAIL line's report runs to the next line with
    it. A gap's report is its line, the row's times and up to 5 lines of the
    row's output.
    """
    lines = [ANSI.sub("", ln).rstrip("\r\n") for ln in text.splitlines()]
    pid = gate_failures.outer_pid(lines)
    fails, gaps, summary = [], [], None
    i = 0
    while i < len(lines):
        ln = lines[i]
        m = FAIL.match(ln)
        if m:
            label = m.group("label")
            if m.group("warn"):
                fails.append(f"{label}{m.group('warn')}")
            else:
                fails.append(label)
                # skip the row's output up to this run's "(whole output" line
                j = i + 1
                while j < len(lines):
                    w = WHOLE.match(lines[j])
                    if w and (pid is None or w.group("pid") == pid):
                        break
                    j += 1
                i = j if j < len(lines) else i
            i += 1
            continue
        m = GAP.match(ln)
        if m:
            gaps.append(m.group("label"))
            i += 1
            if i < len(lines) and TIME.match(lines[i]):
                i += 1
            i += 5
            continue
        if SUMMARY.match(ln):
            summary = ln
        i += 1
    return fails, gaps, summary


def finished_ok(text):
    """The labels of the rows the log shows as passed, in log order."""
    out = []
    for ln in text.splitlines():
        m = OK.match(ANSI.sub("", ln).rstrip("\r\n"))
        if m:
            out.append(m.group("label"))
    return out


def what_failed(log_path, room=DETAILS):
    """The lines of a body that say what failed in each failed row, in no more
    than `room` characters: the shared extractor's answer as the gate job kept
    it beside the log (tools/ci/gate_notices.py --details-out). It is never
    made here from the rows' output: this job's machine does not know the
    names of the gate's machine, which are among what is redacted."""
    if room < 2 * gate_failures.FLOOR:
        return ["What failed in each row is left out: the rows alone fill the body "
                "(the artifact's check-fail/ holds each row's output).", ""]
    try:
        found = gate_failures.saved(os.path.join(os.path.dirname(os.path.abspath(log_path)), SAVED))
        if found is None:
            return ["What failed in each row is left out: the run's artifact has no " + SAVED +
                    " (the text as the gate's machine cleaned it); its check-fail/ holds each row's output.", ""]
        said = gate_failures.render(found, min(room, DETAILS))
    except Exception as e:  # never the reason a red run has no issue
        print(f"red_main_issue: what failed in the rows is not known: {type(e).__name__}")
        return []
    if not said:
        return []
    return ["What failed in each row (from the row's whole output, as the gate's machine cleaned it: paths "
            "shortened, private values and that machine's names redacted; cut where it says so):",
            "", "```text", said, "```", ""]


def quiet(text):
    """`text` with every `@` defused, so that it mentions nobody."""
    return text.replace("@", "@​")


class Api:
    """The GitHub REST API with the workflow's token. http() is the only
    function that reaches the network."""

    def __init__(self, url, repo, token):
        self.url, self.repo, self.token = url.rstrip("/"), repo, token

    def http(self, method, path, query=None, body=None):
        url = self.url + path
        if query:
            url += "?" + urllib.parse.urlencode(query)
        data = None if body is None else json.dumps(body).encode()
        req = urllib.request.Request(url, data=data, method=method)
        req.add_header("Accept", "application/vnd.github+json")
        req.add_header("X-GitHub-Api-Version", "2022-11-28")
        if self.token:
            req.add_header("Authorization", f"Bearer {self.token}")
        if data is not None:
            req.add_header("Content-Type", "application/json")
        try:
            with urllib.request.urlopen(req, timeout=60) as r:
                raw = r.read()
        except urllib.error.HTTPError as e:
            if e.code == 404:
                return None
            raise SystemExit(f"red_main_issue: {method} {path}: HTTP {e.code}: {e.read()[:500]!r}")
        return json.loads(raw) if raw else {}

    def r(self, rest):
        return f"/repos/{self.repo}{rest}"

    def last_green(self, run_id, workflow=WORKFLOW, event=""):
        """The newest successful run of `workflow` on main other than this one:
        (sha, run URL), or None. For a run of FULL_EVENTS, the newest of those."""
        runs = []
        for only in FULL_EVENTS if event in FULL_EVENTS else (None,):
            query = {"branch": BRANCH, "status": "success", "per_page": 30}
            if only:
                query["event"] = only
            got = self.http("GET", self.r(f"/actions/workflows/{workflow}/runs"), query)
            runs += [r for r in (got or {}).get("workflow" "_runs", [])
                     if str(r.get("id")) != str(run_id) and r.get("event") != "pull_request"
                     and only in (None, r.get("event"))]
        if event in FULL_EVENTS:
            runs.sort(key=lambda r: r["id"], reverse=True)
        return (runs[0]["head_sha"], runs[0].get("html_url", "")) if runs else None

    def commits_between(self, base, head):
        """The commits after `base` up to `head`, oldest first: (sha, subject)."""
        got = self.http("GET", self.r(f"/compare/{base}...{head}")) or {}
        return [(c["sha"], c["commit"]["message"].splitlines()[0] if c["commit"]["message"] else "")
                for c in got.get("commits", [])]

    def failed_steps(self, run_id):
        """The failed jobs' failed steps of this run, as `job: step`."""
        got = self.http("GET", self.r(f"/actions/runs/{run_id}/jobs"), {"per_page": 100}) or {}
        out = []
        for job in got.get("jobs", []):
            for step in job.get("steps") or []:
                if step.get("conclusion") == "failure":
                    out.append(f"{job.get('name', '?')}: {step.get('name', '?')}")
        return out

    def open_issue(self):
        """The open issue labelled LABEL (the oldest), or None."""
        got = self.http("GET", self.r("/issues"),
                        {"labels": LABEL, "state": "open", "per_page": 100,
                         "sort": "created", "direction": "asc"}) or []
        issues = [i for i in got if "pull_request" not in i]
        return issues[0] if issues else None

    def ensure_label(self):
        if self.http("GET", self.r(f"/labels/{LABEL}")) is None:
            self.http("POST", self.r("/labels"), body={
                "name": LABEL, "color": "b60205",
                "description": "the gate is red on main (tools/ci/red_main_issue.py)"})

    def create_issue(self, title, body):
        got = self.http("POST", self.r("/issues"), body={"title": title, "body": body, "labels": list(LABELS)})
        return (got or {}).get("number")

    def comment(self, number, body):
        self.http("POST", self.r(f"/issues/{number}/comments"), body={"body": body})

    def comments(self, number):
        """Every comment of the issue, oldest first; None when not readable."""
        out, page = [], 1
        while True:
            got = self.http("GET", self.r(f"/issues/{number}/comments"), {"per_page": 100, "page": page})
            if not isinstance(got, list):
                return None
            out += got
            if len(got) < 100:
                return out
            page += 1

    def edit(self, rest, body):
        """Replaces the body of an issue or comment; False when it is gone."""
        return self.http("PATCH", self.r(rest), body={"body": body}) is not None


def title_of(fails, gaps, steps):
    names = fails + [f"gap {g}" for g in gaps]
    if not names:
        names = [f"step {s}" for s in steps] or ["no failed row or step found"]
    shown = ", ".join(names[:TITLE_ROWS])
    if len(names) > TITLE_ROWS:
        shown += f" (+{len(names) - TITLE_ROWS} more)"
    title = f"main red: {shown}"
    return quiet(title if len(title) <= 240 else title[:237] + "...")


def cancelled_title(fails, gaps):
    names = fails + [f"gap {g}" for g in gaps]
    shown = ", ".join(names[:TITLE_ROWS]) + (f" (+{len(names) - TITLE_ROWS} more)" if len(names) > TITLE_ROWS else "")
    title = "main red: run cut at the time limit" + (f"; failed: {shown}" if names else "")
    return quiet(title if len(title) <= 240 else title[:237] + "...")


def cancelled_body(env, oks, fails, gaps, summary, green, commits, log_found, what=()):
    run_url = f"{env['server']}/{env['repo']}/actions/runs/{env['run_id']}"
    out = [f"The gate run on main at {env['sha']} was cut at the job's time limit (the run ended as cancelled, "
           "not failed): it gave no verdict.", "", f"Run: {run_url}",
           f"Artifact: gate-{env['sha']} (build/gate-ci.log and the whole output of each failed row in build/check-fail/)", ""]
    if not log_found:
        out += ["No check.sh log reached this job: which rows finished is not known.", ""]
    else:
        out.append(f"Rows that finished and passed: {len(oks)}")
        out.append("")
        out.append(f"Rows that failed: {len(fails)}")
        out += [f"- `{f}`" for f in fails]
        if what:
            out += [""] + list(what[:-1])
        if gaps:
            out += ["", "Gaps (an input was missing; a gap is not a pass):"] + [f"- `{g}`" for g in gaps]
        out += ["", "Rows that never started, or were cut while running: every other row of the plan "
                "(check.sh's log lists no row before it finishes; the plan is `YAKOGL_CHECK_PLAN=1 tools/check.sh`)."]
        out.append("")
    if summary:
        out += ["check.sh's summary:", "", "```", summary, "```", ""]
    if green is None:
        out.append("No green run of the gate on main was found: the commits since are not listed.")
    else:
        gsha, gurl = green
        if not commits:
            out.append(f"The last green run on main ({gurl}) was on this same commit {gsha[:12]}.")
        else:
            out.append(f"Commits since the last green run on main ({gurl}, {gsha[:12]}), oldest first:")
            out += [f"- {s[:12]} {subj}" for s, subj in commits[-MAX_COMMITS:]]
            if len(commits) > MAX_COMMITS:
                out.append(f"- ... and {len(commits) - MAX_COMMITS} older ones")
    out += ["", "Until a run finishes, main's rows are unverified; the fix lands as a pull request that closes this "
            "issue, and the next run on main that finishes green proves it "
            "(docs/ci.md, \"The nightly: a red one is a fix task\")."]
    return quiet("\n".join(out))


def body_of(env, fails, gaps, summary, steps, green, commits, log_found, what=()):
    run_url = f"{env['server']}/{env['repo']}/actions/runs/{env['run_id']}"
    out = [f"The gate failed on main at {env['sha']}.", "", f"Run: {run_url}",
           f"Artifact: gate-{env['sha']} (build/gate-ci.log and the whole output of each failed row in build/check-fail/)", ""]
    if fails:
        out.append("Failed rows:")
        out += [f"- `{f}`" for f in fails]
        out.append("")
        out += what
    if gaps:
        out.append("Gaps (an input was missing; a gap is not a pass):")
        out += [f"- `{g}`" for g in gaps]
        out.append("")
    if not fails and not gaps:
        out.append("check.sh's log names no failed row" if log_found else "No check.sh log reached this job")
        out.append("(the job failed before or after check.sh's rows). Failed steps:")
        out += [f"- {s}" for s in steps] or ["- none found"]
        out.append("")
    if summary:
        out += ["check.sh's summary:", "", "```", summary, "```", ""]
    if green is None:
        out.append("No green run of the gate on main was found: the commits that made it red are not listed.")
    else:
        gsha, gurl = green
        if not commits:
            out.append(f"The last green run on main ({gurl}) was on this same commit {gsha[:12]}: "
                       "nothing changed since, the failure is the runner's or a flaky row's.")
        else:
            out.append(f"Commits since the last green run on main ({gurl}, {gsha[:12]}), oldest first:")
            out += [f"- {s[:12]} {subj}" for s, subj in commits[-MAX_COMMITS:]]
            if len(commits) > MAX_COMMITS:
                out.append(f"- ... and {len(commits) - MAX_COMMITS} older ones")
    out += ["", "The fix lands as a pull request that closes this issue; the next run on main proves it "
            "(docs/ci.md, \"The nightly: a red one is a fix task\")."]
    return quiet("\n".join(out))


def key_of(workflow, cut, fails, gaps, steps, log_found):
    """The way a run failed: its workflow, whether it was cut at the limit, and
    the failed rows, gaps or failed steps it names (a row's count of warnings
    aside). None when the run names nothing to compare: such a run is never
    taken for another."""
    if not (fails or gaps or steps or (cut and log_found)):
        return None
    rows = {re.sub(r": \d+ warning\(s\)$", ": warnings", f) for f in fails}
    way = [workflow, cut, sorted(rows), sorted(set(gaps)), sorted(set(steps))]
    return hashlib.sha256(json.dumps(way).encode()).hexdigest()


def tally_of(env, runs):
    run_url = f"{env['server']}/{env['repo']}/actions/runs/{env['run_id']}"
    return (f"<!-- red-main-tally runs={runs} last={env['run_id']} -->\n"
            f"Runs that failed this way: {runs}. Newest: {run_url} at {env['sha'][:12]}.")


def counted(text, env):
    """The report `text` with this run counted in: itself when it already names
    this run as its newest. A run older than the newest one (it ended later) is
    counted and does not replace it."""
    found = list(TALLY.finditer(text))
    if not found:  # edited away: the report itself was one run
        return f"{text}\n\n{tally_of(env, 2)}"
    m = found[-1]
    runs, last, run_id = int(m["runs"]) + 1, int(m["last"]), int(env["run_id"])
    if run_id == last:
        return text
    if run_id > last:
        new = tally_of(env, runs)
    else:
        new = (f"<!-- red-main-tally runs={runs} last={last} -->\n"
               f"Runs that failed this way: {runs}.{m['newest']}")
    return text[:m.start()] + new + text[m.end():]


def earlier_report(api, issue, key):
    """The script's own report of this way of failing on the open issue, as
    (the path that edits it, its body): the newest such comment, else the
    issue's body. None when there is none or the comments cannot be read."""
    try:
        comments = api.comments(issue["number"])
    except (Exception, SystemExit) as e:  # http() exits on an HTTP error
        print(f"red_main_issue: the comments cannot be read: {e}")
        return None
    if comments is None:
        return None
    reports = [(f"/issues/comments/{c.get('id')}", c) for c in reversed(comments)]
    reports.append((f"/issues/{issue['number']}", issue))
    for path, report in reports:
        body = report.get("body") or ""
        m = MARK.match(body)
        if m and m["key"] == key and (report.get("user") or {}).get("login") == AUTHOR:
            return path, body
    return None


def update(api, issue, key, env):
    """Counts this run in an earlier report of the same way of failing; a line
    saying so, or None when the run still needs a comment of its own."""
    found = earlier_report(api, issue, key)
    if found is None:
        return None
    path, body = found
    new = counted(body, env)
    number = issue["number"]
    if new == body:
        return f"this run is already counted on the open {LABEL} issue #{number}"
    try:
        if not api.edit(path, new):
            return None
    except (Exception, SystemExit) as e:
        print(f"red_main_issue: the earlier report cannot be updated: {e}")
        return None
    return f"updated the report of the same failure on the open {LABEL} issue #{number} (no new comment)"


def run(api, env, job_status, log_path):
    """What the step does; returns a line saying what it did."""
    if job_status not in ("failure", "cancelled"):
        return f"the run is {job_status or 'unknown'}, not failure: nothing to do"
    log_found = bool(log_path) and os.path.isfile(log_path)
    text = open(log_path, encoding="utf-8", errors="replace").read() if log_found else ""
    fails, gaps, summary = failed_rows(text)
    cut = job_status == "cancelled"
    steps = [] if cut or fails or gaps else api.failed_steps(env["run_id"])
    green = api.last_green(env["run_id"], env.get("workflow") or WORKFLOW, env.get("event", ""))
    commits = api.commits_between(green[0], env["sha"]) if green and green[0] != env["sha"] else []
    def body_with(what):
        if cut:
            return cancelled_body(env, finished_ok(text), fails, gaps, summary, green, commits, log_found, what)
        return body_of(env, fails, gaps, summary, steps, green, commits, log_found, what)

    # what failed in the rows takes the room the rest of the body leaves
    body = body_with(what_failed(log_path, BODY - len(body_with([])) - 300) if fails else [])
    key = key_of(env.get("workflow") or WORKFLOW, cut, fails, gaps, steps, log_found)
    if key:
        body = f"<!-- red-main-issue key={key} -->\n{body}\n\n{tally_of(env, 1)}"
    issue = api.open_issue()
    if issue is not None:
        said = update(api, issue, key, env) if key else None
        if said:
            return said
        api.comment(issue["number"], body)
        return f"commented on the open {LABEL} issue #{issue['number']}"
    api.ensure_label()
    title = cancelled_title(fails, gaps) if cut else title_of(fails, gaps, steps)
    number = api.create_issue(title, body)
    return f"opened issue #{number}: {title}"


def workflow_of(ref):
    """The workflow file of a GITHUB_WORKFLOW_REF
    (`owner/repo/.github/workflows/<file>@<ref>`); WORKFLOW when unset."""
    name = os.path.basename(ref.split("@", 1)[0]) if ref else ""
    return name if name.endswith((".yml", ".yaml")) else WORKFLOW


def env_of():
    need = {"repo": "GITHUB_REPOSITORY", "run_id": "GITHUB_RUN_ID", "sha": "GITHUB_SHA"}
    env = {k: os.environ.get(v, "") for k, v in need.items()}
    missing = [need[k] for k, v in env.items() if not v]
    if missing:
        sys.exit(f"red_main_issue: {', '.join(missing)} not set")
    env["server"] = os.environ.get("GITHUB_SERVER_URL", "https://github.com")
    env["api"] = os.environ.get("GITHUB_API_URL", "https://api.github.com")
    env["event"] = os.environ.get("GITHUB_EVENT_NAME", "")
    env["workflow"] = workflow_of(os.environ.get("GITHUB_WORKFLOW_REF", ""))
    return env


def main(argv):
    ap = argparse.ArgumentParser(description="A red gate run on main becomes a fix issue.")
    ap.add_argument("--job-status", required=True, help="the gate job's result (failure, success, cancelled)")
    ap.add_argument("--log", default="", help="tools/check.sh's log (build/gate-ci.log); may be missing")
    ap.add_argument("--workflow", default="",
                    help="the workflow file whose last green run on main starts the commit range "
                         "(default: the running workflow, GITHUB_WORKFLOW_REF; else gate.yml)")
    a = ap.parse_args(argv)
    if a.job_status not in ("failure", "cancelled"):
        print(f"red_main_issue: the run is {a.job_status}, neither failure nor cancelled: nothing to do")
        return 0
    env = env_of()
    if a.workflow:
        env["workflow"] = os.path.basename(a.workflow)
    token = os.environ.get("GITHUB_TOKEN", "")
    if not token:
        sys.exit("red_main_issue: GITHUB_TOKEN not set")
    print("red_main_issue: " + run(Api(env["api"], env["repo"], token), env, a.job_status, a.log))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
