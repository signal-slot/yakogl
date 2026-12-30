#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""The gate's four check-run notices, from the log tools/check.sh printed.

usage: tools/ci/gate_notices.py [<gate log>]     (default build/gate-ci.log)

Prints four workflow commands (one more when a compiler was above its class,
one more when rows were running), so that the facts of a run can be read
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

  ::notice title=gate-over-class::<one compiler per line: crate (kind, class)
                          peaked at N MB, above the M MB its class books>
                          (only when check.sh's summary named one: not a
                          failure, tools/gate/step.sh over_class)

  ::notice title=gate-running-rows::<row>=<seconds running>, ...   (only when a
                          row had started and was not done: a run cancelled at the
                          job limit; longest first)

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
    path = argv[1] if len(argv) > 1 else "build/gate-ci.log"
    try:
        with open(path, encoding="utf-8", errors="replace") as f:
            text = f.read()
    except OSError:
        text = ""
    for title, msg in notices(text):
        print(f"::notice title={title}::{escape(msg)}")
    over = over_class(text)
    if over:
        print("::notice title=gate-over-class::" + escape("\n".join(over)))
    run = running()
    if run:
        print("::notice title=gate-running-rows::" + escape(", ".join(f"{k}={v}" for k, v in run)))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
