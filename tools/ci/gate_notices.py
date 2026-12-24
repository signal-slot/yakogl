#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""The gate's three check-run notices, from the log tools/check.sh printed.

usage: tools/ci/gate_notices.py [<gate log>]     (default build/gate-ci.log)

Prints exactly three workflow commands, so that the facts of a run can be
read without a token, from the job's check-run annotations
(GET /repos/<repo>/check-runs/<job id>/annotations):

  ::notice title=gate-scope::<scope line: path count and reason, e.g.
                          5 path(s), every row: tools/check.sh (outside the row
                          definitions: data:ROW_DEF_VOLATILE)>
  ::notice title=gate-failed-rows::<`rows:` and then one row name per line,
                          or `none`; before 2026-12-24 the names were joined
                          by single spaces>
  ::notice title=gate-slow-rows::<row>=<seconds>, <row>=<seconds>, ...

`none` stands for a run without a scope line (a full run), without a failed
row, or without row times. The slow rows are the ten longest, longest first.
A row label may hold spaces (test rows) and commas without a space (feature
sets): the failed rows are therefore one per line (a newline cannot occur in
a label; the line break travels as %0A and comes back as a newline in the
annotation), and the slow rows are split at ', ' followed by a label and
`=<digits>`.
Never fails: a missing log gives three `none`.
"""
import re
import sys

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


def escape(s):
    return s.replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A")


def notices(text):
    scope, failed, times = parse(text)
    slow = sorted(times.items(), key=lambda kv: (-kv[1], kv[0]))[:10]
    return [
        ("gate-scope", scope or "none"),
        ("gate-failed-rows", ("rows:\n" + "\n".join(failed)) if failed else "none"),
        ("gate-slow-rows", ", ".join(f"{k}={v}" for k, v in slow) or "none"),
    ]


def main(argv):
    path = argv[1] if len(argv) > 1 else "build/gate-ci.log"
    try:
        with open(path, encoding="utf-8", errors="replace") as f:
            text = f.read()
    except OSError:
        text = ""
    for title, msg in notices(text):
        print(f"::notice title={title}::{escape(msg)}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
