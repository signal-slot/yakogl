#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# gate-row: row: tools   ci_stats.py on saved API replies and public-page fixtures
# gate-row: run: tools/ci_stats_selftest.sh
#
# ci_stats_selftest.sh: tools/ci_stats.py without a network or a token.
# First its API-mode self-test (tools/ci_stats_selftest.py on
# tools/testdata/ci_stats/), then its public-page mode on the saved pages of
# tools/testdata/ci_stats_html/ (a run list of two pages, run pages, check-job
# pages, two pull-request search pages; written in the markup github.com
# serves): the parsers, the window filter, every measure the mode prints, the
# cache (a rerun makes no request), the pacing between requests and the wait
# on a refusal (429 with Retry-After), and a refusal that outlasts the wait
# (exit 3, the report says what was cut). The expected figures are those of
# the fixtures, never of a live window.
#
#   bash tools/ci_stats_selftest.sh      (exit 0: all ok; 1: a check failed)
set -u
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
T=$(mktemp -d "${TMPDIR:-.}/ci_stats_selftest.XXXXXX") || exit 2
trap 'rm -rf "$T"' EXIT
fail=0

if python3 -I "$HERE/ci_stats_selftest.py" >"$T/api.out" 2>&1; then
  echo "ok: API mode (tools/ci_stats_selftest.py)"
else
  cat "$T/api.out"
  echo "FAIL: API mode (tools/ci_stats_selftest.py)"
  fail=1
fi

python3 -I - "$HERE" "$T" <<'PY' || fail=1
import contextlib, io, os, re, sys, urllib.parse
here, tmp = sys.argv[1], sys.argv[2]
sys.path.insert(0, here)
import ci_stats as cs  # noqa: E402

FIX = os.path.join(here, "testdata", "ci_stats_html")
fails = 0


def check(name, got, want):
    global fails
    ok = abs(got - want) < 1e-6 if isinstance(want, float) and got is not None else got == want
    print(("ok:   " if ok else "FAIL: ") + name + ("" if ok else f": got {got!r}, want {want!r}"))
    fails += 0 if ok else 1


def fixture(url):
    """The saved page a URL stands for, or None (a 404)."""
    u = urllib.parse.urlsplit(url)
    q = urllib.parse.parse_qs(u.query)
    page = q.get("page", ["1"])[0]
    m = re.search(r"/actions/runs/\d+/job/(\d+)$", u.path)
    name = (f"job-{m.group(1)}" if m else
            "run-" + u.path.rsplit("/", 1)[1] if "/actions/runs/" in u.path else
            f"list-{page}" if "/actions/workflows/" in u.path else
            f"pulls-{page}" if u.path.endswith("/pulls") else None)
    p = os.path.join(FIX, f"{name}.html") if name else None
    return open(p).read() if p and os.path.exists(p) else None


def read(name):
    return open(os.path.join(FIX, name)).read()


class Fake:
    """send/sleep/clock for Site: serves the fixtures, counts requests, can
    refuse the first `refuse` requests with a 429 and a Retry-After."""

    def __init__(self, refuse=0, retry_after="7"):
        self.t, self.urls, self.slept, self.refuse, self.ra = 2.0e9, [], [], refuse, retry_after

    def send(self, url):
        self.urls.append(url)
        self.t += 0.25
        if self.refuse:
            self.refuse -= 1
            return 429, {"Retry-After": self.ra}, "rate limit"
        text = fixture(url)
        return (404, {}, "") if text is None else (200, {}, text)

    def sleep(self, d):
        self.slept.append(d)
        self.t += d

    def clock(self):
        return self.t


# ---- the parsers on the saved pages
runs, pages = cs.parse_run_list(read("list-1.html"))
check("run list: ids, newest first", [r["id"] for r in runs], [1003, 1002, 1001])
check("run list: total pages", pages, 2)
check("run list: event, branch, conclusion, created",
      (runs[1]["event"], runs[1]["head_branch"], runs[1]["conclusion"], runs[1]["created_at"]),
      ("pull_request", "topic-b", "failure", "2026-12-01T08:00:00Z"))
check("run list: a scheduled run", cs.parse_run_list(read("list-2.html"))[0][0]["event"], "schedule")
check("run list: a page without the list", cs.parse_run_list("<html></html>"), ([], 0))
rp = cs.parse_run_page(read("run-1002.html"), 1002)
check("run page: jobs and their verdicts",
      [(j["id"], j["name"], j["conclusion"]) for j in rp["jobs"]],
      [(2102, "outside", "skipped"), (2002, "check", "failure")])
check("run page: trigger", rp["event"], "pull_request")
titles = [a["title"] for a in rp["annotations"]]
check("run page: annotation titles", titles,
      ["check", "gate-slow-rows", "gate-failed-rows", "gate-scope"])
check("run page: a message over two lines, entities decoded",
      rp["annotations"][2]["message"], "rows:\ntools   b selftest & more")
check("run page: annotations name their job", {a["job"] for a in rp["annotations"]}, {2002})
nt = cs.parse_notices([a for a in rp["annotations"] if a["job"] == 2002])
check("run page: notices read", (nt["paths"], nt["scope"], nt["failed"], nt["slow"]),
      (3, "every row: tools/check.sh (the check engine)", ["tools   b selftest & more"],
       {"test    host-test,gpu-a (tests/a.rs)": 600, "tools   b selftest": 30}))
jp = cs.parse_job_page(read("job-2001.html"))
check("job page: completed", jp["completed"], True)
check("job page: step names decoded",
      [s["name"] for s in jp["steps"]][3:5],
      ["a git configuration of this run's own",
       "tools/check.sh --no-clippy --changed <merge base> (a pull request, the rows its diff reaches)"])
check("job page: environment step from its times",
      cs.env_step({"steps": jp["steps"]}), 12 * 60.0)
job = cs.job_of({"id": 2001, "name": "check", "conclusion": "success"}, jp)
check("job: interval from the first step to the last",
      (job["started_at"], job["completed_at"]), ("2026-12-01T07:05:00Z", "2026-12-01T08:05:00Z"))
running = cs.job_of({"id": 9, "name": "check", "conclusion": None},
                    cs.parse_job_page(read("job-2001.html").replace('"completed"', '"in_progress"')))
check("job: a job still running has no end", running["completed_at"], None)
pl, pp = cs.parse_pull_list(read("pulls-1.html"))
check("pull list: numbers and merge times, pages",
      (pl, pp), ([{"number": 501, "merged_at": "2026-12-01T20:00:00Z"},
                  {"number": 500, "merged_at": "2026-12-01T10:00:00Z"}], 2))
check("query: window, branch and event filters",
      cs.html_query(cs.parse_ts("2026-12-01T00:00:00Z"), cs.parse_ts("2026-12-02T00:00:00Z"),
                    "main", "schedule"),
      "created:2026-12-01T00:00:00Z..2026-12-01T23:59:59Z branch:main event:schedule")


# ---- main without a token: the public pages are read
def run_main(cache, fake, extra=()):
    saved_site = cs.Site
    saved_env = {k: os.environ.pop(k, None) for k in ("GH_TOKEN", "GITHUB_TOKEN")}

    def mk(c, repo, interval=1.0):
        return saved_site(c, repo, interval=interval, max_wait=60, send=fake.send,
                          sleep=fake.sleep, clock=fake.clock)
    cs.Site = mk
    o, e = io.StringIO(), io.StringIO()
    try:
        with contextlib.redirect_stdout(o), contextlib.redirect_stderr(e):
            rc = cs.main(["--since", "2026-12-01T00:00:00Z", "--until", "2026-12-02T00:00:00Z",
                          "--cache", cache] + list(extra))
    finally:
        cs.Site = saved_site
        for k, v in saved_env.items():
            if v is not None:
                os.environ[k] = v
    return rc, o.getvalue(), e.getvalue()


fake = Fake()
cache = os.path.join(tmp, "c1")
rc, out, err = run_main(cache, fake)
check("pages: exit 0", rc, 0)
check("pages: said on stderr", "reading the public github.com pages" in err, True)
check("pages: no API request", any("api.github.com" in u for u in fake.urls), False)
check("pages: the run list by the window's created: filter",
      "created%3A2026-12-01T00%3A00%3A00Z..2026-12-01T23%3A59%3A59Z" in fake.urls[0], True)
check("pages: the run outside the window is left out",
      "run-1005" in " ".join(fake.urls) or "/runs/1005" in " ".join(fake.urls), False)
check("pages: skipped jobs' pages not fetched", any("/job/210" in u for u in fake.urls), False)
check("pages: one request a second at most",
      bool(fake.slept) and all(abs(d - 1.0) < 1e-6 for d in fake.slept), True)
check("(1) time to verdict, failure",
      re.search(r"failure\s+n=1\s+median\s+90\.0\s+p90\s+90\.0", out) is not None, True)
check("(1) time to verdict, success",
      re.search(r"success\s+n=2\s+median\s+120\.0\s+p90\s+168\.0", out) is not None, True)
check("(2) machine-hours, total and per merged pull request",
      "10.6 machine-hours / 3 merged = 3.5" in out, True)
check("(3) VMs at once, mean over the window",
      re.search(r"all\s+max 2\s+mean 0\.4", out) is not None, True)
check("(4) the run the timeout cancelled",
      "300-minute timeout: 1 of 1 cancelled" in out and "runs: 1003" in out, True)
check("(5) full scope from the notices",
      "'scopes: all'): 1 of 2 runs with a scope line = 50 %" in out
      and "full-scope runs: 1002" in out, True)
check("(5) a run without notices stays unknown", "unknown runs: 1001 1004" in out, True)
check("(6) the longest environment step",
      re.search(r"\(6\) environment step, minutes: n=4 .* max 20\.0", out) is not None, True)
check("(7) merged per day from the pull-request pages",
      "2026-12-01  3" in out and "merged: #499 #500 #501" in out, True)
check("pages: the failed row from the notice", "tools   b selftest & more   runs: 1002" in out, True)
check("pages: what the pages lack is named", "public pages show no step log" in out, True)
n = len(fake.urls)
fake2 = Fake()
rc2, out2, _ = run_main(cache, fake2)
check("cache: a rerun makes no request", (rc2, fake2.urls, out2 == out), (0, [], True))
check("cache: finished pages kept for good", any(f.endswith(".final") for f in os.listdir(cache)),
      True)

# a refusal: wait its Retry-After, then go on
fake3 = Fake(refuse=2, retry_after="7")
rc3, out3, err3 = run_main(os.path.join(tmp, "c3"), fake3)
check("429: waited the Retry-After twice, then the same figures",
      (rc3, [d for d in fake3.slept if d >= 7], out3 == out), (0, [7.0, 7.0], True))
check("429: said on stderr", "HTTP 429, waiting 7 s" in err3, True)

# a refusal longer than the wait: the part is cut, exit 3
fake4 = Fake(refuse=10 ** 6, retry_after="30")
rc4, out4, err4 = run_main(os.path.join(tmp, "c4"), fake4)
check("refused for good: exit 3, INCOMPLETE names the cut",
      (rc4, "INCOMPLETE" in err4 and "the runs listing" in err4), (3, True))
check("refused for good: the report names it", "still refused after" in out4, True)

# --event filters the runs and goes into the page query
fake5 = Fake()
rc5, out5, _ = run_main(os.path.join(tmp, "c5"), fake5, ["--event", "schedule"])
check("--event: in the query and applied", ("event%3Aschedule" in fake5.urls[0],
      "n=1    median   180.0" in out5), (True, True))
print("ci_stats html: " + ("all ok" if not fails else f"{fails} check(s) failed"))
sys.exit(1 if fails else 0)
PY

[ "$fail" = 0 ] && echo "ci_stats_selftest: ok" || echo "ci_stats_selftest: FAIL"
exit "$fail"
