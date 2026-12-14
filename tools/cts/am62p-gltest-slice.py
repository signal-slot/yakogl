#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""am62p-gltest-slice.py: an AM62P gl_test record becomes a slice directory.

usage: am62p-gltest-slice.py --commit SHA40 [--cases 196-205] [--date YYYY-MM-DD]
                             [--out-dir DIR] RECORD_DIR

RECORD_DIR is a tools/board.sh run record, records/am62p/<YYYYMMDD-HHMM>-<name>-<sha8>/, of the
gl_test ES 3.0 image (console.txt; INDEX.txt beside it). --cases is a list or range of gl_test
case numbers (default 196-205: the ES 3.0 cases). The slice written is
tools/cts/log/<date>-am62p-gltest-<sha8>/ (or --out-dir DIR, whose name must still be that),
the format of tools/cts/log/README.md:
  slice.txt   board=am62p set=gltest commit=SHA40 date result=cases, scope= the case range and
              the run's resets
  cases.tsv   gl_test.<N>.<name> with Pass, Fail (a hang or a reset too) or NotSupported (a skip),
              the reading in the detail of a case that did not pass
  GT.console.txt  the record's console, redacted (tools/cts/console-redact.py), under three '#' lines
Cases are judged by tools/cts/am62p-gltest-es3-verdicts.py (the same readings and resets).
The date is --date, else the record directory's YYYYMMDD. Refused (exit 1, nothing written):
a record whose name does not end in the first 8 hex of --commit, a case of the range with no
trace in the console (MISSING), an existing output directory. Exit 2: bad arguments or an
unreadable record. The selftest is tools/cts/selftest_am62p_gltest_slice.sh.
"""
import importlib.util
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
LOG = os.path.join(HERE, "log")
SHA40 = re.compile(r"^[0-9a-f]{40}$")
LINE = re.compile(r"^case (\d+) (\S+) (PASS|FAIL|SKIP|MISSING) verdict=(\w+) resets=(\d+) ?(.*)$")
STATUS = {"PASS": "Pass", "FAIL": "Fail", "SKIP": "NotSupported"}
LICENCE = "# SPDX-License-Identifier: Apache-2.0\n# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.\n"


def load(fname, modname):
    spec = importlib.util.spec_from_file_location(modname, os.path.join(HERE, fname))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def err(msg):
    print("am62p-gltest-slice: " + msg, file=sys.stderr)


def parse_cases(s):
    out = []
    for part in s.split(","):
        m = re.match(r"^(\d+)(?:-(\d+))?$", part.strip())
        if not m:
            return None
        a, b = int(m.group(1)), int(m.group(2) or m.group(1))
        if b < a:
            return None
        out += range(a, b + 1)
    return out if out and len(set(out)) == len(out) else None


def one_line(s):
    return re.sub(r"\s+", " ", s).strip()


def main(argv):
    commit = cases_arg = date = out_dir = rec = None
    args = argv[1:]
    while args:
        a = args.pop(0)
        if a in ("--commit", "--cases", "--date", "--out-dir") and args:
            v = args.pop(0)
            if a == "--commit":
                commit = v
            elif a == "--cases":
                cases_arg = v
            elif a == "--date":
                date = v
            else:
                out_dir = v
        elif a.startswith("-") or rec:
            err("bad argument %r" % a)
            return 2
        else:
            rec = a
    cases = parse_cases(cases_arg or "196-205")
    if not rec or not commit or not SHA40.match(commit) or not cases:
        print(__doc__.split("\n\n")[0], file=sys.stderr)
        return 2
    name = os.path.basename(os.path.normpath(rec))
    sha8 = commit[:8]
    m = re.match(r"^(\d{4})(\d\d)(\d\d)-\d{4}-.*-([0-9a-f]{8})$", name)
    if not m:
        err("the record directory %r is not <YYYYMMDD-HHMM>-<name>-<sha8>" % name)
        return 2
    if m.group(4) != sha8:
        err("the record was built from %s, not %s: refused" % (m.group(4), sha8))
        return 1
    date = date or "%s-%s-%s" % m.groups()[:3]
    if not re.match(r"^20\d\d-[01]\d-[0-3]\d$", date):
        err("bad --date")
        return 2
    try:
        with open(os.path.join(rec, "console.txt"), "rb") as fh:
            raw = fh.read()
    except OSError as e:
        err("cannot read the record's console.txt: %s" % (e.strerror or e))
        return 2
    text = raw.decode("utf-8", errors="replace")
    V = load("am62p-gltest-es3-verdicts.py", "am62p_gltest_es3_verdicts")
    lines, _ = V.judge(cases, [text])
    rows, resets, missing = [], 0, []
    for l in lines:
        m = LINE.match(l)
        if not m:
            continue
        n, cname, word, _v, k, reading = int(m.group(1)), m.group(2), m.group(3), m.group(4), int(m.group(5)), m.group(6)
        if word == "MISSING":
            missing.append(n)
            continue
        resets += k
        det = "" if word == "PASS" else one_line("%s resets=%d" % (reading, k) if k else reading)
        rows.append(("gl_test.%d.%s" % (n, cname), STATUS[word], det))
    if missing:
        err("no result in the console for case(s) %s: refused" % ",".join(map(str, missing)))
        return 1
    out = out_dir or os.path.join(LOG, "%s-am62p-gltest-%s" % (date, sha8))
    if os.path.basename(os.path.normpath(out)) != "%s-am62p-gltest-%s" % (date, sha8):
        err("the output directory must be named %s-am62p-gltest-%s" % (date, sha8))
        return 2
    if os.path.exists(out):
        err("%s exists: a slice is never rewritten" % out)
        return 1
    R = load("console-redact.py", "console_redact")
    red = R.redact(raw.replace(b"\0", b"")).decode("utf-8", errors="replace")
    red = "\n".join(l.rstrip("\r") for l in red.split("\n"))
    sname = "%s-am62p-gltest-%s" % (date, sha8)
    os.makedirs(out)
    rng = cases_arg or "196-205"
    with open(os.path.join(out, "slice.txt"), "w", encoding="utf-8") as f:
        f.write(LICENCE + "# %s: what ran, against which commit, when (tools/cts/log/README.md, \"The slice format\")\n" % sname)
        f.write("board=am62p\nset=gltest\ncommit=%s\ndate=%s\nresult=cases\n" % (commit, date))
        f.write("scope=gl_test cases %s; GPU resets in the run: %d\n" % (rng, resets))
    with open(os.path.join(out, "cases.tsv"), "w", encoding="utf-8") as f:
        f.write(LICENCE + "# %s: one line per case, from the gl_test console by tools/cts/am62p-gltest-slice.py\n" % sname)
        f.write("case\tstatus\tvalue\tdetail\n")
        for c, st, det in sorted(rows):
            f.write("%s\t%s\t-\t%s\n" % (c, st, det))
    with open(os.path.join(out, "GT.console.txt"), "w", encoding="utf-8") as f:
        f.write(LICENCE + "# Verdin AM62P console, gl_test ES 3.0 cases %s at %s (redacted)\n" % (rng, sha8))
        f.write(red if red.endswith("\n") else red + "\n")
    print("wrote %s: %d case(s), %d not Pass, %d reset(s)" % (out, len(rows), sum(r[1] != "Pass" for r in rows), resets))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
