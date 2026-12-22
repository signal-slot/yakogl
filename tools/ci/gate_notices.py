#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""The gate's three check-run notices, from the log tools/check.sh printed.

usage: tools/ci/gate_notices.py [<gate log>]     (default build/gate-ci.log)

Prints exactly three workflow commands, so that the facts of a run can be
read without a token, from the job's check-run annotations
(GET /repos/<repo>/check-runs/<job id>/annotations):

  ::notice title=gate-scope::<scope line, e.g. 5 path(s), scopes: all>
  ::notice title=gate-failed-rows::<row names, one space between>
  ::notice title=gate-slow-rows::<row>=<seconds>, <row>=<seconds>, ...

`none` stands for a run without a scope line (a full run), without a failed
row, or without row times. The slow rows are the ten longest, longest first.
A row label may hold spaces (test rows) and commas without a space (feature
sets): the failed rows are therefore ambiguous when a label has a space, and
the slow rows are split at ', ' followed by a label and `=<digits>`.
Never fails: a missing log gives three `none`.
"""
import re
import sys

_TS = re.compile(r"^\d{4}-\d\d-\d\dT[\d:.]+Z ?")
_ANSI = re.compile(r"\x1b\[[0-9;]*[A-Za-z]")
_SCOPE = re.compile(r"check\.sh: --changed \S+: (\d+ path\(s\), scopes: .*?)\s*$")
_ROW = re.compile(r"^(ok|FAIL|gap)\s+(.*?)\s*\[(\d+)s\]\s*$")
_FAILNOTIME = re.compile(r"^FAIL\s+(\S.*?)\s*$")


def parse(text):
    scope, failed, times = None, [], {}
    for ln in text.splitlines():
        ln = _ANSI.sub("", _TS.sub("", ln, count=1)).rstrip("\r")
        m = _SCOPE.search(ln)
        if m:
            scope = m.group(1)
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
    return scope, list(dict.fromkeys(failed)), times


def escape(s):
    return s.replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A")


def notices(text):
    scope, failed, times = parse(text)
    slow = sorted(times.items(), key=lambda kv: (-kv[1], kv[0]))[:10]
    return [
        ("gate-scope", scope or "none"),
        ("gate-failed-rows", " ".join(failed) or "none"),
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
