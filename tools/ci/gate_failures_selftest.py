#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
# gate-row: row: tools   gate_failures.py: a red run's notice and the main-red issue name what failed in each row
# gate-row: run: python3 -I tools/ci/gate_failures_selftest.py
"""Self-test of tools/ci/gate_failures.py, the one extractor of what failed in
a failed row, and of its two callers, tools/ci/gate_notices.py (the notice
`gate-failed-details`) and tools/ci/red_main_issue.py (the issue's body).

Run: python3 -I tools/ci/gate_failures_selftest.py

Every log is invented here and written to a directory of its own, laid out as
a run's artifact is (gate-ci.log with check-fail/<pid>/<n>.log beside it):

- a test row run by libtest and one run by nextest: the binary and the
  failed tests, a test named twice once, a binary that failed without a test
  with cargo_test's reason;
- the order row: each failed run with its target, kind, seed, failed tests,
  the row whose binary it is and the command, the first run of every binary
  before a second one;
- a compile failure: the first error and its place, not cargo's closing
  `error: could not compile`;
- a row that fails on warnings: the first warning and its place, from the
  log;
- a script row: its first line with FAIL; a row of which nothing is
  recognised; a row whose whole output is missing (the quoted lines are read,
  and the row says so); a FAIL line of a check.sh that a row started is not a
  row;
- an absolute path is never published as it stands: the checkout's becomes a
  path inside the repository, a cargo registry's keeps crate and file, any
  other keeps its last component;
- the classes of tools/release/redaction-scan.py and the machine's names are
  redacted; without that file nothing of a row's output is published;
- a log that is too long: a line is cut, a row's entries are counted when
  cut, the rows left out are counted, and the text stays within the limit;
- a run whose rows failed on warnings and one on a test: the test's row keeps
  its place in the text when the warning rows are cut; a body that the rows
  alone nearly fill stays below GitHub's limit;
- the notice and the issue's body hold the text of the extractor, the notice
  within an annotation's 4096 characters, and the issue's key does not depend
  on it.
"""
import hashlib
import importlib.util
import os
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
import gate_failures as gf  # noqa: E402

fails = 0


def check(ok, what):
    global fails
    if not ok:
        fails += 1
        print(f"FAIL {what}")


def same(got, want, what):
    check(got == want, f"{what}\n--- got\n{got}\n--- want\n{want}")


tmp = tempfile.mkdtemp(dir=os.environ.get("TMPDIR"))
PID = 4242
CO = "/srv/ci-one/_work/yakogl/yakogl"  # the invented checkout of the run
NAMES = ["ci-one", "builder"]  # the invented machine and user
TIME = "      time  +0.2s..+2.4s: waited 0.0s for a place in the pool, 0.0s for earlier rows; 1.0 CPU s"
ORDER = "test    order runs: the test targets the change edits, in other orders"
SET = "test    host-test,gpu-v3d,shaderc-online (every tests/ target)"


def run_dir(name, rows, tail=()):
    """Writes a run: rows of (label, its whole output or None for a file that
    is missing, the lines the log quotes); returns the log's path."""
    d = os.path.join(tmp, name)
    os.makedirs(os.path.join(d, "check-fail", str(PID)))
    log = ["check.sh: --changed abc: 2 path(s), scopes: tests"]
    n = 0
    for label, whole, quoted in rows:
        if label.startswith("ok "):
            log.append(f"\x1b[32mok    {label[3:]} [1s]\x1b[0m")
            continue
        if ": warnings" in label:
            log += [f"\x1b[31mFAIL  {label.replace(': warnings', ': 2 warning(s)')} [7s]\x1b[0m", TIME] + list(quoted)
            continue
        n += 1
        log += [f"\x1b[31mFAIL  {label} [3s]\x1b[0m", TIME] + list(quoted)
        log.append(f"(whole output: build/check-fail/{PID}/{n}.log)")
        if whole is not None:
            with open(os.path.join(d, "check-fail", str(PID), f"{n}.log"), "w") as f:
                f.write("\n".join(whole) + "\n")
    log += list(tail)
    path = os.path.join(d, "gate-ci.log")
    with open(path, "w") as f:
        f.write("\n".join(log) + "\n")
    return path


def said(log, limit=4000, names=NAMES):
    with open(log) as f:
        return gf.render(gf.details(f.read(), log, roots=[], names=names), limit)


# --- a test row, libtest ----------------------------------------------------
LIBTEST = [
    "     Running es3_ok (test)", "running 1 test", "test fine ... ok",
    "     Running es3_blit (test)", "running 3 tests",
    "test blit_keeps_depth ... FAILED", "test blit_scissor ... ok",
    "test blit_wraps - should panic ... FAILED",
    "failures:", "    blit_keeps_depth", "    blit_wraps",
    f"thread 'blit_keeps_depth' (71) panicked at {CO}/tests/es3_blit.rs:40:5:",
    "test result: FAILED. 1 passed; 2 failed; 0 ignored",
    "     Running es3_abort (test)", "running 1 test",
    "cargo_test: 2 of 3 test binaries failed:",
    f"  FAILED binary es3_blit (test): exit 101, log {CO}/build/check/tests-{PID}/logs/2.log",
    f"  FAILED binary es3_abort (test): exit 134, log {CO}/build/check/tests-{PID}/logs/3.log",
]
same(said(run_dir("libtest", [("test    host-test,gpu-vivante (every tests/ target)", LIBTEST, LIBTEST[-3:])])),
     """test    host-test,gpu-vivante (every tests/ target)
  es3_blit (test): blit_keeps_depth, blit_wraps
  es3_abort (test): no failed test named (exit 134)""", "a libtest row")

# --- a test row, nextest ----------------------------------------------------
NEXTEST = [
    "    Starting 4 tests across 2 binaries",
    "        PASS [   0.010s] (1/4) yakogl::es3_blit blit_scissor",
    "        FAIL [   0.012s] (2/4) yakogl::es3_blit blit_keeps_depth",
    "--- STDERR:              yakogl::es3_blit blit_keeps_depth ---",
    "     SIGSEGV [   0.200s] (3/4) yakogl::es3_tex upload::big",
    "        LEAK [   0.300s] (4/4) yakogl::es3_tex upload::small",
    "     Summary [   0.522s] 4 tests run: 2 passed (1 leaky), 2 failed, 0 skipped",
    "        FAIL [   0.012s] (2/4) yakogl::es3_blit blit_keeps_depth",
    "     SIGSEGV [   0.200s] (3/4) yakogl::es3_tex upload::big",
    "error: test run failed",
    "cargo_test: 2 of 2 test binaries failed:",
    f"  FAILED binary es3_blit (test): exit 1, log {CO}/build/check/tests-{PID}/logs/1.log",
    f"  FAILED binary es3_tex (test): exit 1, log {CO}/build/check/tests-{PID}/logs/2.log",
]
same(said(run_dir("nextest", [("test    host-test,gpu-powervr (every tests/ target)", NEXTEST, NEXTEST[-3:])])),
     """test    host-test,gpu-powervr (every tests/ target)
  yakogl::es3_blit: blit_keeps_depth
  yakogl::es3_tex: upload::big (SIGSEGV)""", "a nextest row")

# --- the order row ----------------------------------------------------------


def order_run(target, kind, seed, tests):
    exe = f"{CO}/target/debug/deps/{target}-0123456789abcdef"
    log = f"{CO}/build/check/tests-{PID}/orders/1.1.order/order"
    if kind == "alone":
        head = (f"order  {target} (test): FAILED alone in a process: {' '.join(tests)} "
                f"(cd {CO} && {exe} --exact <test>), log {log}.alone.log")
    elif kind == "one":
        head = (f"order  {target} (test): FAILED in one thread, shuffle seed {seed}: (cd {CO} && RUSTC_BOOTSTRAP=1 "
                f"{exe} -Z unstable-options --shuffle-seed {seed} --test-threads 1 ), log {log}.one-{seed}.log")
    else:
        head = (f"order  {target} (test): FAILED on threads, shuffle seed {seed} (the threads' timing is not "
                f"reproduced by the seed): (cd {CO} && RUSTC_BOOTSTRAP=1 {exe} -Z unstable-options "
                f"--shuffle-seed {seed} ), log {log}.threads-{seed}.log")
    return [head] + [f"         test {t} ... FAILED" for t in tests] + \
        [f"         thread '{t}' (9) panicked at tests/{target}.rs:8:18:" for t in tests]


def order_binary(target, row=SET):
    return [f"  FAILED binary {target} (test): passed in the row's order, failed in another "
            f"(the order lines above); the row: {row}"]


ORDER_OUT = (["order  es3_probe (test): each test alone: every test (the changed paths are not known): 3 of 3"]
             + order_run("es3_probe", "one", 175195462, ["c_needs_b"])
             + order_run("es3_probe", "threads", 175195466, ["b_needs_a", "c_needs_b"])
             + order_binary("es3_probe")
             + order_run("gl_state", "alone", 0, ["needs_a_context"])
             + order_binary("gl_state", "test    host-test,gpu-mali (every tests/ target)"))
order_log = run_dir("order", [("ok " + SET, None, ()), (ORDER, ORDER_OUT, ORDER_OUT[-4:])])
ORDER_SAID = """test    order runs: the test targets the change edits, in other orders
  es3_probe (order run: one thread, seed 175195462): c_needs_b
    the row: test    host-test,gpu-v3d,shaderc-online (every tests/ target)
    reproduce: (cd . && RUSTC_BOOTSTRAP=1 target/debug/deps/es3_probe-0123456789abcdef -Z unstable-options --shuffle-seed 175195462 --test-threads 1)
  gl_state (order run: alone): needs_a_context
    the row: test    host-test,gpu-mali (every tests/ target)
    reproduce: (cd . && target/debug/deps/gl_state-0123456789abcdef --exact <test>)
  es3_probe (order run: threads, seed 175195466): b_needs_a, c_needs_b
    the row: test    host-test,gpu-v3d,shaderc-online (every tests/ target)
    reproduce: (cd . && RUSTC_BOOTSTRAP=1 target/debug/deps/es3_probe-0123456789abcdef -Z unstable-options --shuffle-seed 175195466)"""
same(said(order_log), ORDER_SAID, "the order row")

# --- a compile failure ------------------------------------------------------
COMPILE = [
    "   Compiling yakogl v0.1.0 (" + CO + ")",
    "warning: unused variable: `x`",
    "error[E0308]: mismatched types",
    "   --> src/vivante/backend.rs:120:9",
    "    |",
    "error[E0425]: cannot find value `y` in this scope",
    "  --> src/vivante/backend.rs:130:1",
    "error: could not compile `yakogl` (lib) due to 2 previous errors",
    "cargo_test: the build failed (cargo test --no-run --features host-test)",
]
same(said(run_dir("compile", [("test    host-test,gpu-vivante (every tests/ target)", COMPILE, COMPILE[-2:])])),
     """test    host-test,gpu-vivante (every tests/ target)
  first error: error[E0308]: mismatched types
    at src/vivante/backend.rs:120:9""", "a compile failure")

# --- a row that fails on warnings -------------------------------------------
WARN = ["warning: unneeded `return` statement", "   --> src/pvr/x.rs:10:5",
        "warning: this `if` has identical blocks", "   --> src/pvr/y.rs:3:1"]
same(said(run_dir("warn", [("clippy  host-test,gpu-powervr: warnings", None, WARN)])),
     """clippy  host-test,gpu-powervr
  first warning: warning: unneeded `return` statement
    at src/pvr/x.rs:10:5""", "a warning row")

# --- script rows, a missing file, a nested run ------------------------------
SCRIPT = ["case one: ok", "x_selftest: FAIL: case two: 3 != 4", "FAIL case three", "x_selftest: 2 failed"]
NESTED = ["\x1b[31mFAIL  an inner row [1s]\x1b[0m", "(whole output: build/check-fail/777/1.log)",
          "check.sh: 0 ok, 1 failed, 0 gap(s)"]
mixed = run_dir("mixed", [
    ("tools   tools/x_selftest.sh", SCRIPT, SCRIPT[-2:]),
    ("tools   tools/quiet.sh", ["it did not work"], ["it did not work"]),
    ("tools   tools/gone.sh", None, ["test gone_case ... FAILED"]),
    ("tools   tools/nested_selftest.sh", NESTED + ["outer: FAIL: the inner run was red"], NESTED),
])
same(said(mixed), """tools   tools/x_selftest.sh
  first line with FAIL: x_selftest: FAIL: case two: 3 != 4 (1 more such line(s))
tools   tools/quiet.sh
  nothing recognised in the row's output (build/check-fail/ of the artifact holds it)
tools   tools/gone.sh
  (the row's whole output was not found: only the lines the log quotes were read)
  a test binary: gone_case
tools   tools/nested_selftest.sh
  first line with FAIL: FAIL  an inner row [1s] (1 more such line(s))""", "script rows")
with open(mixed) as f:
    check([b[0] for b in gf.failed_blocks(f.read())] ==
          ["tools   tools/x_selftest.sh", "tools   tools/quiet.sh", "tools   tools/gone.sh",
           "tools   tools/nested_selftest.sh"], "a nested run's FAIL line is taken for a row")
same(said(run_dir("green", [("ok fmt", None, ())])), "", "a run without a failed row")

# --- absolute paths and redaction -------------------------------------------
PRIVATE = [
    "     Running es3_paths (test)",
    "test reads_fixture ... FAILED",
    f"error: cannot read {CO}/tests/fixtures/a.bin from {CO}",
    f"  --> {CO}/tests/es3_paths.rs:9:1",
    f"  FAILED binary es3_paths (test): exit 101, log {CO}/build/check/tests-{PID}/logs/1.log",
]
# the private values are put together here, so that this file holds none for
# the tree's own redaction scan to find
HOME = "/" + "home/" + NAMES[1]
ADDR = ".".join(["192", "168", "7", "20"])
WORD = "pass" + "word=" + "hunter2hunter2"
MAIL = "someone" + "@" + "example.com"
TAIL = "board.tail1234." + "ts" + ".net"
ERRORS = [
    f"error: linking with `cc` failed: {HOME}/.cargo/registry/src/index.crates.io-6f17d22bba15001f/"
    "cc-1.0.83/src/lib.rs and /opt/secret-sdk/lib/libGLESv2.so and /rustc/0123456789abcdef/library/core/src/ops.rs "
    f"on ci-one at {ADDR} by builder, {WORD}, mail {MAIL}, {TAIL}",
    "  --> /var/lib/other/place.rs:1:1",
]
path_log = run_dir("paths", [
    ("test    host-test,gpu-v3d (every tests/ target)", PRIVATE, PRIVATE[-1:]),
    ("build   an image", ERRORS, ERRORS),
])
got = said(path_log)
same(got, """test    host-test,gpu-v3d (every tests/ target)
  es3_paths (test): reads_fixture
build   an image
  first error: error: linking with `cc` failed: <cargo registry>/cc-1.0.83/src/lib.rs and <outside the repository>/libGLESv2.so and /rustc/0123456789abcdef/library/core/src/ops.rs on [redacted] at [redacted] by [redacted], [redacted], mail [redacted], [redacted]
    at <outside the repository>/place.rs:1:1""", "paths and redaction")
# the order row's command is the checkout's path twice over: none of it is left
for text, what in ((said(order_log), "the order row"), (got, "the rows with paths")):
    for private in (CO, "/srv/", "/home/", "/opt/", "/var/", "ci-one", "builder", ADDR, "hunter2", MAIL, TAIL):
        check(private not in text, f"{what}: {private!r} is published")
with open(order_log) as f:
    raw = f.read() + "\n".join(ORDER_OUT)
check(CO in raw, "the order fixture holds no absolute path")
# the checkout's root is known from the working directory too, without a path of build/check/ in the text
c = gf.Cleaner([], roots=["/w/yakogl"], names=[])
same(c.clean("(cd /w/yakogl && /w/yakogl/target/debug/deps/a-1 --exact t) reads /w/yakogl/tests/a.rs:3 and /w/yakoglx/b"),
     "(cd . && target/debug/deps/a-1 --exact t) reads tests/a.rs:3 and <outside the repository>/b", "a root by name")
same(c.clean("a/b and 3/4 and x = y / z and https://example.org/a stay"),
     "a/b and 3/4 and x = y / z and https://example.org/a stay", "what is no absolute path")
# without the redaction rules nothing of a row's output is published
alone = os.path.join(tmp, "alone", "ci")
os.makedirs(alone)
shutil.copy(os.path.join(HERE, "gate_failures.py"), alone)
out = subprocess.run([sys.executable, "-I", os.path.join(alone, "gate_failures.py"), path_log],
                     capture_output=True, text=True, env=dict(os.environ, GATE_FAILURES_NAMES=""))
check(out.returncode == 0 and out.stdout.count(gf.WITHHELD) == 2 and "reads_fixture" not in out.stdout
      and "first error" not in out.stdout, f"without redaction-scan.py: {out.stdout!r} {out.stderr!r}")

# --- a log that is too long --------------------------------------------------
LONG = ["     Running es3_long (test)"] + [f"test case_{i:04}_with_a_long_name ... FAILED" for i in range(400)]
got = said(run_dir("long-names", [("test    a", LONG, ())]))
check(got.endswith(" more") and "case_0000_with_a_long_name" in got and len(got) < gf.NAMES + 100,
      f"400 failed tests of one binary: {len(got)} characters")
got = said(run_dir("long-line", [("build   b", ["error: " + "x" * 5000], ())]))
check(got.endswith(" ... (cut)") and max(map(len, got.splitlines())) <= gf.LINE + 2, "a line of 5000 characters")
many = []
for b in range(30):
    for seed in range(13):
        many += order_run(f"target_{b:02}", "threads", 1000 + seed, ["a_test"])
    many += order_binary(f"target_{b:02}")
rows = [("ok " + SET, None, ())] + [(f"test    set-{i} (every tests/ target)", LIBTEST, ()) for i in range(40)]
long_log = run_dir("long", rows + [(ORDER, many, ())])
for limit in (4000, 20000):
    got = said(long_log, limit)
    check(len(got) <= limit, f"limit {limit}: {len(got)} characters")
    check(got.splitlines()[0] == "test    set-0 (every tests/ target)" and "  es3_blit (test): " in got, f"limit {limit}: the first row")
    last = got.splitlines()[-1]
    if ORDER in got:
        check("more cut (size limit)" in last, f"limit {limit}: the order runs cut are not counted: {last!r}")
        runs = [ln for ln in got.splitlines() if "(order run: " in ln]
        targets = [ln.split()[0] for ln in runs]
        check(len(set(targets[:len(set(targets))])) == len(set(targets)), f"limit {limit}: a second run before every binary's first")
    else:
        check(last.endswith("more failed row(s) cut (size limit)") and last.startswith("... "),
              f"limit {limit}: the rows cut are not counted: {last!r}")
check(ORDER in said(long_log, 20000) and ORDER not in said(long_log, 4000), "the long log does not show both cuts")
got = said(run_dir("long-order", [(ORDER, many, ())]))
check(len(got) <= 4000 and len(got) > 3000 and got.splitlines()[-1] == f"  ... {30 * 13 - got.count('(order run: ')} more cut (size limit)",
      f"the order row alone: {len(got)} characters, {got.splitlines()[-1]!r}")

# the rows that failed on warnings are the first to go
warned = [(f"clippy  set-{i:03}: warnings", None, WARN) for i in range(60)]
warn_log = run_dir("warned", warned[:50] + [("test    host-test,gpu-vivante (every tests/ target)", LIBTEST, ())] + warned[50:])
got = said(warn_log)
check(len(got) <= 4000 and "  es3_blit (test): blit_keeps_depth, blit_wraps" in got and "clippy  set-000\n  first warning: " in got
      and "clippy  set-059" not in got and got.splitlines()[-1].endswith("more failed row(s) cut (size limit)"),
      f"warning rows and a test row: {got}")
lines = got.splitlines()
check(lines.index("test    host-test,gpu-vivante (every tests/ target)") > lines.index("clippy  set-000"), "the rows are not in the log's order")

# --- the two callers --------------------------------------------------------
env = dict(os.environ, GATE_FAILURES_NAMES=" ".join(NAMES), GATE_NOTICES_ROWS=os.path.join(tmp, "none", "rows"))
for k in ("GITHUB_WORKSPACE", "YAKOGL_REDACTION_PRIVATE", "YAKOGL_REDACTION_PRIVATE_FILE"):
    env.pop(k, None)
    os.environ.pop(k, None)  # the issue's body is made in this process


def notice(log):
    out = subprocess.run([sys.executable, "-I", os.path.join(HERE, "gate_notices.py"), log],
                         capture_output=True, text=True, env=env, cwd=tmp).stdout
    found = [ln.split("::", 2)[2] for ln in out.splitlines() if ln.startswith("::notice title=gate-failed-details::")]
    return None if not found else found[0].replace("%0A", "\n").replace("%0D", "\r").replace("%25", "%")


spec = importlib.util.spec_from_file_location("red_main_issue", os.path.join(HERE, "red_main_issue.py"))
red = importlib.util.module_from_spec(spec)
spec.loader.exec_module(red)


class Stub(red.Api):
    def __init__(self):
        super().__init__("https://api.invalid", "signal-slot/yakogl", "")
        self.bodies = []

    def http(self, method, path, query=None, body=None):
        if method == "POST" and path.endswith("/issues"):
            self.bodies.append(body["body"])
            return {"number": 1}
        return None


def issue(log, status="failure"):
    stub = Stub()
    red.run(stub, {"repo": "signal-slot/yakogl", "run_id": "900", "sha": "c" * 40, "server": "https://github.com",
                   "api": "https://api.invalid", "workflow": "gate.yml"}, status, log)
    return stub.bodies[0] if stub.bodies else ""


def fenced(body):
    """The text between the body's ```text fence and its end."""
    if "```text\n" not in body:
        return None
    return body.split("```text\n", 1)[1].split("\n```", 1)[0]


os.environ["GATE_FAILURES_NAMES"] = " ".join(NAMES)
here = os.getcwd()
os.chdir(tmp)
try:
    for name, log in (("order", order_log), ("mixed", mixed), ("paths", path_log)):
        want = said(log)
        same(notice(log), want, f"the notice of {name}")
        body = issue(log)
        same(fenced(body), want, f"the issue's body of {name}")
        check("Failed rows:\n- `" in body and body.index("Failed rows:") < body.index("```text"), f"{name}: the rows are not above the text")
        same(fenced(issue(log, "cancelled")), want, f"the body of a cut run, {name}")
    check(notice(os.path.join(tmp, "green", "gate-ci.log")) is None, "a notice for a run without a failed row")
    check("```text" not in issue(os.path.join(tmp, "green", "gate-ci.log")), "a green log's body holds the text")
    got = notice(long_log)
    check(got is not None and len(got) <= 4096 and got == said(long_log, 4000), "the long log's notice")
    body = issue(long_log)
    check(len(body) < 65536 and fenced(body) == said(long_log, 20000), f"the long log's body: {len(body)} characters")
    # the rows alone nearly fill a body: what failed takes the room left, or none
    for count in (900, 1100):
        crowd = run_dir(f"crowd-{count}", [(f"test    a row with a rather long label, number {i:04}", LIBTEST[:6], ()) for i in range(count)])
        body = issue(crowd)
        check(40000 < len(body) < 65536, f"{count} failed rows: a body of {len(body)} characters")
        check(("```text" in body) == (count == 900) and ("is left out" in body) == (count == 1100), f"{count} failed rows: the text")
    # the key of a report is of the rows, not of what failed in them
    with open(order_log) as f:
        text = f.read()
    rows, gaps, _ = red.failed_rows(text)
    key = red.key_of("gate.yml", False, rows, gaps, [], True)
    check(rows == [ORDER] and f"<!-- red-main-issue key={key} -->" == issue(order_log).splitlines()[0], "the key's line")
    other = run_dir("order-other", [("ok " + SET, None, ()), (ORDER, order_run("es3_other", "one", 5, ["z"]) + order_binary("es3_other"), ())])
    check(issue(other).splitlines()[0] == issue(order_log).splitlines()[0] and fenced(issue(other)) != fenced(issue(order_log)),
          "another failed test in the same row changes the key")
    check(hashlib.sha256(b'["gate.yml", false, ["' + ORDER.encode() + b'"], [], []]').hexdigest() == key, "the key is not what it was")
finally:
    os.chdir(here)

# the red-main jobs check out what the extractor loads
for wf in ("gate.yml", "main-watch.yml"):
    with open(os.path.join(ROOT, ".github", "workflows", wf)) as f:
        job = f.read().split("\n  red-main:\n", 1)[-1]
    sparse = job.split("sparse-checkout:", 1)[-1].split("- name:", 1)[0].split()
    check("tools/ci" in sparse and "tools/release" in sparse, f"{wf}: red-main's checkout lacks tools/ci or tools/release: {sparse}")

shutil.rmtree(tmp)
print("gate_failures_selftest: " + ("ok" if not fails else f"{fails} failed"))
sys.exit(1 if fails else 0)
