#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Diff a STM32MP257F-DK gl_test run against the i.MX8MP baseline (roadmap P9).

    tools/cts/mp2-gltest-diff.py --baseline LOG [--baseline LOG]... [--set lib.rs]
                                 [--expected FILE] [--report-only]
                                 [--slice DIR --commit SHA --date YYYY-MM-DD [--scope TEXT]]
                                 RESULT...

RESULT is a DK gl_test UART log or a result list parsed from one. Read:
  "gl_test: case N <name>: PASS|FAIL|TIMEOUT|SKIP[ (why)]"   (runner verdict line)
  "gl_test: case N skipped[: why]"                            (a walk's skip)
  "gl_test: case N <name>: <text> SKIP <text>"                (a case that skips
        itself and says so, as case 16: "1x half done; SKIP the 4x half"; it
        returns -3, the tally counts a skip, and no verdict line follows. Only
        where the case has no PASS/FAIL/TIMEOUT/SKIP verdict line of its own)
  "N PASS|FAIL|TIMEOUT|SKIP"                                  (a result list)
A RESULT may also be a run directory of tools/board-stm32mp2.sh (meta.txt and
console.txt). Its meta.txt console_source= is the console's source (uart when
absent). A blind run read back from raw SD sectors (MP2_SDLOG=1,
console_source=sdlog) counts only when the console is whole: sdlog=ok, no
sdlog_lost= (the ring did not wrap), not row_eligible=no, and the image's end
line ("mp2: <why>: PSCI SYSTEM_RESET at <n> ms"); otherwise the input is
REFUSED (exit 2, nothing written): a case with no line is not a failure. A
console_source=ramlog run is refused too. A log's source is the `console=`
of the last runner verdict line in it (tools/cts/mp2-deqp-results.py's
reader, which this tool shares). Several inputs are merged, the last line of a case wins. A UART timestamp
prefix is ignored.

The baseline is the i.MX8MP's own gl_test record: one or more --baseline
logs (UART logs or result lists, read like a RESULT) of i.MX8MP gl_test runs.
A case skipped in a baseline log is a case the i.MX8MP skips; a case that
fails in any baseline log is flaky on the i.MX8MP. The regression set is
SET_ORDER of driver/tools/pvrlab/runner/src/lib.rs.
Classes (a count line and the sorted case numbers each):

  new       fails (FAIL, TIMEOUT) on the DK, not on the expected list and not
            flaky on the i.MX8MP: a regression
  flaky     fails on the DK and in a baseline log of the i.MX8MP (not counted new)
  expected  fails on the DK and is on --expected (default
            tools/cts/mp2-gltest-expected.txt, "N  # reason")
  stale     on the expected list but passes on the DK
  skipped   skipped on the DK but not by the i.MX8MP, or the other way round
  missing   a case of the regression set with no verdict on the DK

The lane-z A/B image (GL_TEST_MP2_LANE_Z_AB) runs the cases once per arm; each
arm starts "gl_test: lane-z arm <mode> <name>: gc_debug_set_lane_z_literals(<mode>)"
and ends "gl_test: lane-z arm <mode> <name>: rc <rc>". The merge above is
last line wins, so a diff reads the last arm (arm 0, the image's own result).

--slice DIR (with --commit, the full sha, and --date) writes DIR/slice.txt
(board=mp2, set=gltest, result=cases, scope= naming console_source=) and
DIR/cases.tsv from the RESULT consoles, then checks DIR with slices.py's
own check; DIR is named <date>-mp2-gltest-<sha8>[-suffix]. Cases of a console
with arms are kept apart: "gl_test.<N>.<name> lane_z=<mode>@<k>", <k> the
arm's turn among the arms of that mode (the order 0,5,6,0,8,0,9,0,7,0 is
lane_z=0@1, 5@1, 6@1, 0@2, 8@1, 0@3, ...); a case outside every arm (a
console without arms) is gl_test.<N>.<name>. The consoles are the
session's to redact and add to DIR. Only the --slice mode needs the
inputs to be consoles; the diff's classes are printed as before.

Last line: "mp2-gltest-diff: new N, flaky F, expected E, missing M". Exit 1 when
N > 0 or M > 0, unless --report-only; 2 on a usage or input error.
"""
import argparse
import importlib.util
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
VERDICT = re.compile(r"gl_test: case (\d+) \S+: (PASS|FAIL|TIMEOUT|SKIP)\b")
SELF_SKIP = re.compile(r"gl_test: case (\d+) \S+: .*\bSKIP\b")
SKIPPED = re.compile(r"gl_test: case (\d+) skipped\b")
LIST = re.compile(r"^\s*(\d+)\s+(PASS|FAIL|TIMEOUT|SKIP)\s*$")
FAILS = ("FAIL", "TIMEOUT")
ARM_BEGIN = re.compile(r"gl_test: lane-z arm (\d+) (\S+): (?!rc -?\d+\s*$)")
ARM_END = re.compile(r"gl_test: lane-z arm (\d+) (\S+): rc (-?\d+)\s*$")
CASE_LINE = re.compile(r"(?<![A-Za-z0-9_])gl_test: case (\d+) ([^:\n]*): (PASS|FAIL|TIMEOUT|SKIP)\b ?(.*)$")
WORD = {"PASS": "Pass", "FAIL": "Fail", "TIMEOUT": "Timeout", "SKIP": "NotSupported"}
SOURCE_WHY = {
    "sdlog": "MP2_SDLOG=1, the printk ring read back from raw SD sectors",
    "external": "a blind run's console handed in by board-stm32mp2.sh judge",
    "uart": "a serial capture",
}


def load(fname, modname):
    spec = importlib.util.spec_from_file_location(modname, os.path.join(HERE, fname))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def console(path):
    """(text, source) of a RESULT: a console or result list file, or a run
    directory. A blind SD-channel console that is not whole is refused (the
    reader of mp2-deqp-results.py, which raises Refused)."""
    mod = load("mp2-deqp-results.py", "mp2_deqp_results")
    try:
        _, text, src = mod.read_input(path)
    except mod.Refused as e:
        raise ValueError("REFUSED: %s: %s" % (path, e))
    return text, src


def arms_of(text):
    """[(mode, name, k, [case lines])] of a lane-z A/B console, k the turn of
    that mode among the arms; [] when there is no arm line"""
    arms, cur, turn = [], None, {}
    for l in text.replace("\0", "").replace("\r", "").splitlines():
        m = ARM_END.search(l)
        if m:
            cur = None
            continue
        m = ARM_BEGIN.search(l)
        if m:
            mode = int(m.group(1))
            turn[mode] = turn.get(mode, 0) + 1
            cur = (mode, m.group(2), turn[mode], [])
            arms.append(cur)
            continue
        if cur is not None:
            cur[3].append(l)
    return arms


def slice_cases(texts):
    """{case: (status, value, detail)} of consoles; an arm's cases carry
    ' lane_z=<mode>@<k>' (the arm's own lines only)"""
    out = {}
    for text in texts:
        arms = arms_of(text)
        if not arms:
            segs = [("", text.replace("\0", "").replace("\r", "").splitlines())]
        else:
            segs = [(" lane_z=%d@%d" % (m, k), ls) for m, _, k, ls in arms]
        for suffix, ls in segs:
            for l in ls:
                m = CASE_LINE.search(l)
                if m:
                    det = re.sub(r"\s+", " ", m.group(4)).strip().strip("()")
                    out["gl_test.%s.%s%s" % (m.group(1), m.group(2).strip(), suffix)] = (WORD[m.group(3)], "-", det)
    return out


def write_slice(a, texts, sources):
    sl = load("slices.py", "slices")
    d = a.slice
    name = os.path.basename(os.path.normpath(d))
    srcs = sorted(set(sources))
    how = "console_source=%s (%s)" % (",".join(srcs), "; ".join(SOURCE_WHY.get(x, x) for x in srcs))
    scope = "%s; %s" % (a.scope, how) if a.scope else how
    cases = slice_cases(texts)
    if not cases:
        raise ValueError("the inputs have no gl_test case line")
    os.makedirs(d, exist_ok=True)
    with open(os.path.join(d, "slice.txt"), "w", encoding="utf-8") as fh:
        fh.write("\n".join(list(sl.LICENCE) + [
            "# %s: what ran, against which commit, when (tools/cts/log/README.md, \"The slice format\")" % name,
            "board=mp2", "set=gltest", "commit=" + a.commit, "date=" + a.date, "result=cases",
            "scope=" + " ".join(scope.split())]) + "\n")
    with open(os.path.join(d, "cases.tsv"), "w", encoding="utf-8") as fh:
        fh.write(sl.cases_text("%s: one line per case, read from gl_test consoles (%d) by tools/cts/mp2-gltest-diff.py --slice"
                               % (name, len(texts)), cases))
    _, _, probs = sl.check_dir(d)
    for p in probs:
        print("%s: %s" % (d, p), file=sys.stderr)
    return 1 if probs else 0


def read(path):
    with open(path, errors="replace") as fh:
        return fh.read()


def scan(text):
    got = {}
    weak = set()  # cases whose entry is only a self-skip line
    for l in text.splitlines():
        m = VERDICT.search(l) or LIST.match(l)
        if m:
            got[int(m.group(1))] = m.group(2)
            weak.discard(int(m.group(1)))
            continue
        m = SELF_SKIP.search(l)
        if m:
            c = int(m.group(1))
            if c not in got or c in weak:
                got[c] = "SKIP"
                weak.add(c)
            continue
        m = SKIPPED.search(l)
        if m:
            got[int(m.group(1))] = "SKIP"
    return got


def set_order(src):
    m = re.search(r"static SET_ORDER:\s*\[i32;\s*\d+\]\s*=\s*\[([^\]]*)\]", src)
    if not m:
        raise ValueError("no SET_ORDER in the runner's lib.rs")
    return [int(x) for x in re.findall(r"\d+", m.group(1))]


def baseline(paths):
    """(skipped, flaky) of the i.MX8MP gl_test records: the cases a baseline
    log skips, and the cases that fail (FAIL, TIMEOUT) in any of them."""
    skipped, flaky = set(), set()
    for p in paths:
        got = scan(read(p))
        if not got:
            raise ValueError("%s: no gl_test verdict line in the baseline" % p)
        skipped |= {c for c, s in got.items() if s == "SKIP"}
        flaky |= {c for c, s in got.items() if s in FAILS}
    return skipped, flaky


def expected_cases(path):
    out = set()
    with open(path) as fh:
        for l in fh:
            l = l.split("#", 1)[0].strip()
            if l:
                out.add(int(l))
    return out


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("result", nargs="+")
    ap.add_argument("--baseline", action="append", required=True,
                    help="an i.MX8MP gl_test log or result list (repeatable)")
    ap.add_argument("--set", dest="setsrc",
                    default=os.path.join(ROOT, "driver/tools/pvrlab/runner/src/lib.rs"))
    ap.add_argument("--expected", default=os.path.join(HERE, "mp2-gltest-expected.txt"))
    ap.add_argument("--report-only", action="store_true")
    ap.add_argument("--slice", metavar="DIR", help="also write DIR/slice.txt and DIR/cases.tsv")
    ap.add_argument("--commit", help="with --slice: the full sha of the image's commit")
    ap.add_argument("--date", help="with --slice: the run day, YYYY-MM-DD")
    ap.add_argument("--scope", help="with --slice: what ran (scope= text, before the console source)")
    a = ap.parse_args()
    if a.slice and not (a.commit and a.date):
        ap.error("--slice needs --commit and --date")
    if not a.slice and (a.commit or a.date or a.scope):
        ap.error("--commit, --date and --scope are for --slice")
    try:
        order = set_order(read(a.setsrc))
        base_skip, base_flaky = baseline(a.baseline)
        expected = expected_cases(a.expected)
        got, texts, sources = {}, [], []
        for p in a.result:
            text, src = console(p)
            texts.append(text)
            sources.append(src)
            got.update(scan(text))
    except (OSError, ValueError) as e:
        print("mp2-gltest-diff: %s" % e, file=sys.stderr)
        return 2

    if a.slice:
        try:
            if write_slice(a, texts, sources):
                return 1
        except (OSError, ValueError) as e:
            print("mp2-gltest-diff: %s" % e, file=sys.stderr)
            return 2

    fail = {c for c, s in got.items() if s in FAILS}
    new = sorted(fail - expected - base_flaky)
    flaky = sorted((fail & base_flaky) - expected)
    exp = sorted(fail & expected)
    stale = sorted(c for c in expected if got.get(c) == "PASS")
    dk_skip = {c for c, s in got.items() if s == "SKIP"}
    skipped = ["%d (DK only)" % c for c in sorted(dk_skip - base_skip)]
    skipped += ["%d (i.MX8MP only)" % c
                for c in sorted(c for c in base_skip if c in got and c not in dk_skip)]
    missing = sorted(c for c in order if c not in got)

    def show(title, items):
        print("== %s: %d" % (title, len(items)))
        for i in items:
            print(i)

    show("new failures (DK only)", new)
    show("failures flaky on the i.MX8MP", flaky)
    show("expected differences failing", exp)
    show("expected-list entries that pass (stale)", stale)
    show("skip differences", skipped)
    show("regression-set cases with no verdict", missing)
    print("mp2-gltest-diff: new %d, flaky %d, expected %d, missing %d"
          % (len(new), len(flaky), len(exp), len(missing)))
    return 1 if (new or missing) and not a.report_only else 0


if __name__ == "__main__":
    sys.exit(main())
