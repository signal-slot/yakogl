#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""The gate's four check-run notices, from the log tools/check.sh printed.

usage: tools/ci/gate_notices.py [<gate log>] [--details-out <file>]
       (default build/gate-ci.log)

Prints four workflow commands (one more when a row failed, one more when a
compiler was above its class, one more when rows were running, one more when
the order row failed), so that the facts of a run can be read
without a token, from the job's check-run annotations
(GET /repos/<repo>/check-runs/<job id>/annotations):

  ::notice title=gate-scope::<scope line: path count and reason, e.g.
                          5 path(s), every row: tools/check.sh (outside the row
                          definitions: data:ROW_DEF_VOLATILE)>
  ::notice title=gate-failed-rows::<`rows:` and then one row name per line,
                          or `none`; before 2026-12-24 the names were joined
                          by single spaces>
  ::notice title=gate-slow-rows::<row>=<seconds>, <row>=<seconds>, ...
  ::notice title=gate-summary::<check.sh's summary line, from `check.sh: ` to
                          its end, verbatim: `check.sh: N ok, M failed, K
                          gap(s) ...`, or `none`>

  ::notice title=gate-failed-details::<each failed row and, below it and
                          indented, what failed in it: a test row's failed
                          binaries and tests, an order run's kind, seed, row and
                          command, the first error of a compile failure, the
                          first warning of a row that fails on warnings>
                          (only when a row failed. The text is the one
                          tools/ci/red_main_issue.py writes into the main-red
                          issue, from the same extractor, tools/ci/gate_failures.py,
                          which reads the rows' whole output, shortens absolute
                          paths, redacts, and says what it cut: here to DETAILS
                          characters, below an annotation's 4096. With
                          --details-out the extractor's answer, not yet cut, is
                          kept in <file> for that script: it is cleaned here,
                          where the gate ran, because the machine's names are
                          among what is redacted)

  ::notice title=gate-over-class::<one compiler per line: crate (kind, class)
                          peaked at N MB, above the M MB its class books>
                          (only when check.sh's summary named one: not a
                          failure, tools/gate/step.sh over_class)

  ::notice title=gate-running-rows::<row>=<seconds running>, ...   (only when a
                          row had started and was not done: a run cancelled at the
                          job limit; longest first)

  ::notice title=gate-order-failures::<one failed order run per line: target |
                          the row whose binary it is (its feature set) | kind and
                          seed | failed tests>   (only when the order row, `test
                          order runs`, failed: tools/gate/order.sh)
    e.g.  es3_foo | test    host-test,gpu-v3d (every tests/ target) | one thread, seed 17 | a_test, b_test
    The kind is `one thread, seed N`, `threads, seed N` or `alone`. A line
    that names fewer tests than failed says so, and the last line counts the
    runs left out of an annotation's 4096 characters (every binary keeps a run
    while there is room). The command and the paths of order.sh's lines are
    not in it: they are in the run's artifact.

The failed order runs come from the row's whole output, the file that
report_row (tools/gate/step.sh) names below the row (`(whole output:
build/check-fail/<pid>/<n>.log)`, from the working directory): the log itself
quotes the last 40 lines, and one failed binary can print twice that. Without
the file the quoted lines are read, and a first line says that runs can be
missing.

The running rows come from the files tools/check.sh keeps per row while it
runs: build/check/tests-<pid>/rows/<n>.label and <n>.started (epoch seconds),
and <n>.done once the entry is complete (a row answered by a recorded pass has
no <n>.ended, only <n>.done). The elapsed time is read when the notice is
written. A check.sh started by a row (a self-test) keeps a tests-<pid> of its
own in the same tree; only the gate's own run is listed, the one whose first
row started earliest. $GATE_NOTICES_ROWS names another glob of such rows
directories (the self-test points it at a fixture).

`none` stands for a run without a scope line (a full run), without a failed
row, or without row times, and for a log that does not end in the summary.
The summary is the last line that starts with `check.sh: N ok, M failed,
K gap(s)`, and only the verdict lines of summary() (tools/gate/summary.sh) may
follow it: a failed row's quoted output can hold the summary of a check.sh the
row started, at the start of a line, and a run cut after it has no summary of
its own. None is built from counted rows. The slow rows are the ten longest,
longest first.
A row label may hold spaces (test rows) and commas without a space (feature
sets): the failed rows are therefore one per line (a newline cannot occur in
a label; the line break travels as %0A and comes back as a newline in the
annotation), and the slow rows are split at ', ' followed by a label and
`=<digits>`.
Never fails: a missing log gives four `none`.
"""
import glob
import os
import re
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))  # python3 -I leaves it out
import gate_failures  # noqa: E402

_TS = re.compile(r"^\d{4}-\d\d-\d\dT[\d:.]+Z ?")
_ANSI = re.compile(r"\x1b\[[0-9;]*[A-Za-z]")
_SCOPE = re.compile(r"check\.sh: --changed \S+: (\d+ path\(s\)(?:, scopes: .*?)?)\s*$")
# What tools/gate/change.sh prints today after the path count, as the reason a
# diff reached every row (or how many rows a reads record answers):
#       every row: tools/check.sh (outside the row definitions: data:ROW_DEF_VOLATILE)
#   check.sh: reads record of <sha>: not used, every row: <why>
#   check.sh: reads record of <sha>: N row(s) answer by what they read, M of them reached; ...
_EVERYROW = re.compile(r"^\s+(every row: .*?)\s*$")
_READS = re.compile(r"^check\.sh: reads record of (\S+?): (.*?)\s*$")
_ROW = re.compile(r"^(ok|FAIL|gap)\s+(.*?)\s*\[(\d+)s\]\s*$")
_FAILNOTIME = re.compile(r"^FAIL\s+(\S.*?)\s*$")
# a compiler above its class, as check.sh's summary names it (step.sh, over_class)
_OVER = re.compile(r"^  (\S+ \(.*?, class \S+\) peaked at \d+ MB, above the \d+ MB its class books)\s*$")
# summary()'s line (tools/gate/summary.sh) and the lines it prints after it
_SUMMARY = re.compile(r"^check\.sh: \d+ ok, \d+ failed, \d+ gap\(s\).*$")
_VERDICT = re.compile(r"^(check\.sh: (clean$|fix the above before pushing$|not complete: ).*)?$")


def parse(text):
    scope, failed, times = None, [], {}
    reason = answer = None  # the first every-row reason, else the record's answer
    sco = False
    for ln in text.splitlines():
        ln = _ANSI.sub("", _TS.sub("", ln, count=1)).rstrip("\r")
        m = _SCOPE.search(ln)
        if m:
            scope, sco, reason, answer = m.group(1), True, None, None
            continue
        if sco and reason is None:
            m = _EVERYROW.match(ln)
            if m:
                reason = m.group(1)
                continue
            m = _READS.match(ln)
            if m:
                body = m.group(2)
                if "every row" in body:
                    reason = body[body.index("every row"):]
                elif "row(s) answer" in body:
                    answer = "reads record of %s: %s" % (m.group(1), body)
                continue
        m = _ROW.match(ln)
        if m:
            kind, label, secs = m.group(1), m.group(2), int(m.group(3))
            if kind == "FAIL":
                label = re.sub(r":\s.*$", "", label)
                failed.append(label)
            times[label] = secs
            continue
        m = _FAILNOTIME.match(ln)
        if m:
            failed.append(re.sub(r":\s.*$", "", m.group(1)))
    if scope and "scopes:" not in scope and (reason or answer):
        scope += ", " + (reason or answer)
    return scope, list(dict.fromkeys(failed)), times


def summary_line(text):
    """The summary line the log ends in, or None."""
    for ln in reversed(text.split("\n")):
        ln = _ANSI.sub("", _TS.sub("", ln, count=1)).rstrip("\r")
        if _SUMMARY.match(ln):
            return ln
        if not _VERDICT.match(ln):
            break
    return None


def escape(s):
    return s.replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A")


def notices(text):
    scope, failed, times = parse(text)
    slow = sorted(times.items(), key=lambda kv: (-kv[1], kv[0]))[:10]
    return [
        ("gate-scope", scope or "none"),
        ("gate-failed-rows", ("rows:\n" + "\n".join(failed)) if failed else "none"),
        ("gate-slow-rows", ", ".join(f"{k}={v}" for k, v in slow) or "none"),
        ("gate-summary", summary_line(text) or "none"),
    ]


def over_class(text):
    """The compilers above their class, each once (none: no notice)."""
    out = []
    for ln in text.splitlines():
        m = _OVER.match(_ANSI.sub("", _TS.sub("", ln, count=1)).rstrip("\r"))
        if m:
            out.append(m.group(1))
    return list(dict.fromkeys(out))


# The order row in report_row's output (tools/gate/step.sh) and the lines of
# order_row and order_runs in it (tools/gate/order.sh).
_ENTRY = re.compile(r"^(ok|FAIL|gap|skip)\s+(.*)$")
_ORDER_ROW = re.compile(r"^test\s+order runs: ")
_WHOLE = re.compile(r"^\(whole output: (build/check-fail/\d+/\d+\.log)\)$")
_ORDER_RUN = re.compile(
    r"^order  (\S+) \(test\): FAILED (?:(in one thread|on threads), shuffle seed (\d+)|alone in a process: (.*?)\(cd )")
_ORDER_TEST = re.compile(r"^ {9}test (\S+)(?: - .*?)? \.\.\. .*FAILED$")
_ORDER_PANIC = re.compile(r"^ {9}thread '([^']+)' .*panicked at")
_ORDER_BINARY = re.compile(r"^  FAILED binary (\S+) \(test\): passed in the row's order, .*?; the row: (.*)$")
_PATH = re.compile(r"(?<![^\s=:'\"(])/[^\s)]+")
QUOTED = 40  # report_row's `tail -40`
NAMED = 5  # order_runs' `head -5`
ANNOTATION = 4096  # the runner cuts a longer message (actions/runner, ExecutionContext.cs)
TESTS = 300  # characters of test names a line holds
DETAILS = 4000  # characters of gate-failed-details


def order_output(text):
    """(lines of the failed order row's output, whether they can lack runs), or None."""
    block = path = None
    for ln in text.splitlines():
        ln = _ANSI.sub("", _TS.sub("", ln, count=1)).rstrip("\r")
        m = _ENTRY.match(ln)
        if m:  # the order row is the last row: a row after it, and it was a nested run's
            block = [] if m.group(1) == "FAIL" and _ORDER_ROW.match(m.group(2)) else None
            path = None
        elif block is not None and path is None:
            m = _WHOLE.match(ln)
            if m:
                path = m.group(1)
            else:
                block.append(ln)
    if block is None:
        return None
    if path:
        try:
            with open(path, encoding="utf-8", errors="replace") as f:
                whole = [_ANSI.sub("", ln) for ln in f.read().splitlines()]
            if whole:
                return whole, False
        except OSError:
            pass
    return block, path is None or len(block) >= QUOTED


def order_tests(kind, alone, tests, panics):
    """The last field of a failed run's line."""
    names = alone.split() if kind == "alone" else tests
    if not names:
        # libtest's own threads are named by their test; `main` is no test
        names = [p for p in dict.fromkeys(panics) if p not in ("main", "<unnamed>")]
        return "no failed test named" + (", panic in thread " + ", ".join(names) if names else "")
    shown = names[:1]
    for name in names[1:]:
        if len(", ".join(shown + [name])) > TESTS:
            break
        shown.append(name)
    out = ", ".join(shown)
    if len(shown) < len(names):
        out += f" and {len(names) - len(shown)} more"
    elif kind != "alone" and len(names) >= NAMED:
        out += f" (the row names no more than {NAMED})"
    return out


def order_failures(text):
    """The gate-order-failures message, or None when the order row did not fail."""
    found = order_output(text)
    if found is None:
        return None
    lines, cut = found
    runs = []  # [binary's number, its run's number, target, row, kind, alone, tests, panics]
    binary, first = 0, 0
    for ln in lines:
        m = _ORDER_RUN.match(ln)
        if m:
            kind = {"in one thread": "one thread", "on threads": "threads"}.get(m.group(2))
            kind = f"{kind}, seed {m.group(3)}" if kind else "alone"
            runs.append([binary, len(runs) - first, m.group(1), "row not named", kind, m.group(4), [], []])
            continue
        m = _ORDER_BINARY.match(ln)
        if m:
            if len(runs) == first:
                runs.append([binary, 0, m.group(1), "", "no failed run named", "", [], []])
            for r in runs[first:]:
                r[3] = m.group(2)
            binary, first = binary + 1, len(runs)
            continue
        if len(runs) > first:
            for pat, names in ((_ORDER_TEST, runs[-1][6]), (_ORDER_PANIC, runs[-1][7])):
                m = pat.match(ln)
                if m:
                    names.append(m.group(1))
    out = [_PATH.sub("<path>", f"{t} | {row} | {kind} | {order_tests(kind, alone, tests, panics)}")[:1000]
           for _, _, t, row, kind, alone, tests, panics in runs]
    head = ["only the end of the row's output was read: runs can be missing"] if cut or not out else []
    # The first run of every binary, then the second ones, while they fit;
    # printed in the log's order. 40: the line that counts the rest.
    room = ANNOTATION - 40 - sum(len(ln) + 1 for ln in head)
    keep = []
    for i in sorted(range(len(out)), key=lambda i: (runs[i][1], i)):
        if len(out[i]) + 1 > room:
            break
        room -= len(out[i]) + 1
        keep.append(i)
    left = len(out) - len(keep)
    return "\n".join(head + [out[i] for i in sorted(keep)] + ([f"{left} failed run(s) left out"] if left else []))


def failed_details(text, path, out=None):
    """The gate-failed-details message; '' when no row failed or the extractor
    cannot say (this script never fails). With `out`, what the extractor gave
    is kept in that file, cleaned here, on the gate's machine, for
    tools/ci/red_main_issue.py; without an answer the file is removed."""
    try:
        if out:
            try:
                os.remove(out)
            except OSError:
                pass
        found = gate_failures.details(text, path)
        if out and found:
            try:
                gate_failures.save(found, out)
            except OSError:  # no build/: the notice is still printed
                pass
        return gate_failures.render(found, DETAILS)
    except Exception as e:
        return f"what failed in the rows is not known: {type(e).__name__}" if parse(text)[1] else ""


def started(rows):
    """{<rows>/<n>: epoch seconds} of the rows that directory says started."""
    out = {}
    for st in glob.glob(os.path.join(rows, "*.started")):
        try:
            with open(st) as f:
                out[st[: -len(".started")]] = float(f.read().strip())
        except (OSError, ValueError):
            continue
    return out


def running(now=None, pattern=None):
    """(label, seconds) of each row of the gate's run started and not done, longest first."""
    pattern = pattern or os.environ.get("GATE_NOTICES_ROWS") or "build/check/tests-*/rows"
    now = time.time() if now is None else now
    # A nested check.sh is started by a row of the outer run, so the outer
    # run's first row started before any row of a nested one.
    runs = [r for r in map(started, glob.glob(pattern)) if r]
    out = []
    for base, t0 in min(runs, key=lambda r: min(r.values()), default={}).items():
        if os.path.exists(base + ".done"):
            continue
        try:
            with open(base + ".label", encoding="utf-8", errors="replace") as f:
                label = f.read().strip()
        except OSError:
            continue
        out.append((label, max(0, int(now - t0))))
    return sorted(out, key=lambda kv: (-kv[1], kv[0]))[:20]


def main(argv):
    argv = list(argv)
    out = None
    if "--details-out" in argv:
        i = argv.index("--details-out")
        out = argv[i + 1] if i + 1 < len(argv) else None
        del argv[i:i + 2]
    path = argv[1] if len(argv) > 1 else "build/gate-ci.log"
    try:
        with open(path, encoding="utf-8", errors="replace") as f:
            text = f.read()
    except OSError:
        text = ""
    for title, msg in notices(text):
        print(f"::notice title={title}::{escape(msg)}")
    what = failed_details(text, path, out)
    if what:
        print("::notice title=gate-failed-details::" + escape(what))
    over = over_class(text)
    if over:
        print("::notice title=gate-over-class::" + escape("\n".join(over)))
    order = order_failures(text)
    if order:
        print("::notice title=gate-order-failures::" + escape(order))
    run = running()
    if run:
        print("::notice title=gate-running-rows::" + escape(", ".join(f"{k}={v}" for k, v in run)))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
