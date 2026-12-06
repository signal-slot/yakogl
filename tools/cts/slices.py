#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Board result slices under tools/cts/log/: check one, build its cases.tsv,
print the views.

    tools/cts/slices.py check DIR...
    tools/cts/slices.py cases DIR [--stdout]
    tools/cts/slices.py state [--log DIR] [--board B[,B...]] [--set S]
                              [--variant V] [--mustpass FILE] [--cases [STATUS,...]]
    tools/cts/slices.py families --rules FILE --board B[,B...] --set S
                              [--log DIR] [--variant V] [--mustpass FILE] [--cases]

A slice is one directory `tools/cts/log/<date>-<board>-<set>-<sha8>[-<suffix>]/`
(tools/cts/log/README.md, "The slice format"). This tool reads only two files
of it: `slice.txt` (what ran, against which commit, when) and `cases.tsv` (one
line per case: status, value, first message). Nothing it prints is kept in a
file of the tree: a document that needs a result points at this tool or at
the slice directory.

check     Each DIR by itself: slice.txt's keys and values, the directory name,
          cases.tsv's header, columns, statuses, order and uniqueness. It reads
          no other slice and no document. Exit 1 names every problem found.
cases     Writes DIR/cases.tsv from the slice's own run files, the one reader
          of each kind a board session commits: the Mali runner's results.tsv
          (`case status detail`), dEQP consoles (`*.console.txt` with `deqp:
          <Status> <case>` lines, read by deqp-uart-tally.py's scanner; the
          message is the `  <Status> (<message>)` line after the case's
          `Test case` line), gl_test consoles (`gl_test: case N <name>: PASS`,
          `v3d_gl_test: case N PASS`), the Mali glmark2 runner's
          run/scenes.tsv, a Zephyr glmark2 console (glmark2-ms.py's
          parser), and the i.MX8MP tree's count table (results.tsv:
          index, filter, counts, failing names; imx8mp-gles3-merge.py's
          reader). --stdout prints instead of writing.
state     The current result per board, set and variant: every case takes its
          status from the newest slice that has it. Newest is the later
          commit (its commit time in git), then the later date, then the
          name; a slice's `replaces=` puts it after the slices it names. A
          slice with `listed=notpass` names only its not-pass cases: it is
          shown on a line of its own, never merged. --mustpass counts the
          cases of the list no slice gives a result ("no result") and leaves
          out cases outside it. --cases prints one line per case (only the
          given statuses, when named): status, case, commit, slice.
families  The not-pass cases of the current state, grouped by a triage file of
          cause families (tools/cts/<board>-<set>-families.txt): one rule per
          line, `<family> TAB <case globs, comma-separated> [TAB <message
          regex> [TAB <fixing commit>]]`, first match wins. The rule file holds
          causes, never counts. --mustpass leaves out the cases outside the
          list, as state does. --cases lists the cases under each family.

Exit 0: done. 1: a slice is malformed (check, or any slice the views read)
or a reader found nothing to read (cases). 2: usage.
"""
import argparse
import fnmatch
import importlib.util
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
LOG = os.path.join(HERE, "log")

# The boards a slice can name (tools/board.sh's names, and the boards run by
# ssh or by hand); `host` is the host harness, not a board.
BOARDS = ("am62p", "imx8mp", "x2", "pi4", "pi5", "t6", "imx95", "mp2", "host")
STATUSES = ("Pass", "Fail", "NotSupported", "QualityWarning", "CompatibilityWarning",
            "ResourceError", "InternalError", "Crash", "Timeout", "NoResult")
REQUIRED = ("board", "set", "commit", "date", "result")
OPTIONAL = ("listed", "value", "variant", "replaces", "scope")
CASES_HEADER = "case\tstatus\tvalue\tdetail"
LICENCE = ("# SPDX-License-Identifier: Apache-2.0",
           "# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.")
# Slices dated before the format keep the names they were committed with
# (tools/cts/log/README.md, "Directory name"); from this day on the name is
# built from slice.txt.
NAME_RULE_FROM = "2026-12-07"
WORD = re.compile(r"^[a-z0-9][a-z0-9-]*$")
DATE = re.compile(r"^20\d\d-[01]\d(-[0-3]\d)?$")
SHA = re.compile(r"^[0-9a-f]{40}$")
NUMBER = re.compile(r"^-?\d+(\.\d+)?$")


def die(msg, code=2):
    print("slices.py: " + msg, file=sys.stderr)
    sys.exit(code)


# ---------------------------------------------------------------- the format

def read_slice_txt(path):
    """-> (keys, problems)"""
    probs, keys = [], {}
    try:
        lines = open(path, encoding="utf-8").read().splitlines()
    except OSError as e:
        return {}, ["slice.txt: cannot read (%s)" % e.strerror]
    if len(lines) < 3 or tuple(lines[:2]) != LICENCE or not lines[2].startswith("# "):
        probs.append("slice.txt: the first three lines are the two SPDX lines and a '# ' title")
    for n, l in enumerate(lines[3:], 4):
        if not l.strip():
            continue
        if "=" not in l or l.startswith("#"):
            probs.append("slice.txt line %d: not key=value: %r" % (n, l))
            continue
        k, v = l.split("=", 1)
        if k not in REQUIRED + OPTIONAL:
            probs.append("slice.txt line %d: unknown key %r" % (n, k))
        elif k in keys:
            probs.append("slice.txt line %d: %s given twice" % (n, k))
        else:
            keys[k] = v
    return keys, probs


def check_keys(name, k):
    probs = []
    for r in REQUIRED:
        if r not in k:
            probs.append("slice.txt: no %s=" % r)
    if probs:
        return probs
    if k["board"] not in BOARDS:
        probs.append("board=%s: not one of %s" % (k["board"], ", ".join(BOARDS)))
    if not WORD.match(k["set"]):
        probs.append("set=%s: lower case letters, digits and '-' only" % k["set"])
    if k["commit"] == "unknown":
        if k["result"] != "none":
            probs.append("commit=unknown: only a slice with result=none may lack its commit")
    elif not SHA.match(k["commit"]):
        probs.append("commit=%s: the full 40-hex sha of the commit the images were built from" % k["commit"])
    if not DATE.match(k["date"]):
        probs.append("date=%s: YYYY-MM-DD (YYYY-MM only for a slice whose day was not kept)" % k["date"])
    if k["result"] not in ("cases", "none"):
        probs.append("result=%s: cases or none" % k["result"])
    if k.get("listed", "all") not in ("all", "notpass"):
        probs.append("listed=%s: all or notpass" % k["listed"])
    if "listed" in k and k["result"] != "cases":
        probs.append("listed= is for result=cases only")
    if "value" in k and not WORD.match(k["value"]):
        probs.append("value=%s: a unit word (fps, ms)" % k["value"])
    if "variant" in k and not WORD.match(k["variant"]):
        probs.append("variant=%s: a word" % k["variant"])
    for r in filter(None, k.get("replaces", "").split(",")):
        if not re.match(r"^20\d\d-[01]\d", r) or "/" in r:
            probs.append("replaces: %r is not a slice directory name" % r)
        if r == name:
            probs.append("replaces: names the slice itself")
    if not name.startswith(k["date"] + "-"):
        probs.append("the directory name does not start with date=%s" % k["date"])
    elif k["date"] >= NAME_RULE_FROM:
        stem = "%s-%s-%s-" % (k["date"], k["board"], k["set"])
        sha8 = k["commit"][:8] if k["commit"] != "unknown" else None
        words = name[len(stem):].split("-") if name.startswith(stem) else []
        if not words or (sha8 and sha8 not in words[:2]):
            probs.append("the directory name is not %s[<session>-]%s[-<suffix>]" % (stem, sha8 or "<sha8>"))
    return probs


def read_cases(path, want_value=False):
    """-> ({case: (status, value, detail)}, problems)"""
    probs, out = [], {}
    try:
        lines = open(path, encoding="utf-8").read().splitlines()
    except OSError as e:
        return {}, ["cases.tsv: cannot read (%s)" % e.strerror]
    if len(lines) < 4 or tuple(lines[:2]) != LICENCE or not lines[2].startswith("# "):
        probs.append("cases.tsv: the first three lines are the two SPDX lines and a '# ' title")
    if len(lines) < 4 or lines[3] != CASES_HEADER:
        probs.append("cases.tsv line 4: the header is %r" % CASES_HEADER)
    prev = None
    has_value = False
    for n, l in enumerate(lines[4:], 5):
        f = l.split("\t")
        if len(f) != 4:
            probs.append("cases.tsv line %d: %d columns, not 4" % (n, len(f)))
            continue
        case, st, val, det = f
        if not case or case != case.strip():
            probs.append("cases.tsv line %d: empty or padded case name" % n)
        if st not in STATUSES:
            probs.append("cases.tsv line %d: status %r is not one of %s" % (n, st, ", ".join(STATUSES)))
        if val != "-":
            has_value = True
            if not NUMBER.match(val):
                probs.append("cases.tsv line %d: value %r is not a number or '-'" % (n, val))
        if case in out:
            probs.append("cases.tsv line %d: %s listed twice" % (n, case))
        elif prev is not None and case < prev:
            probs.append("cases.tsv line %d: not sorted by case (%s after %s)" % (n, case, prev))
        out[case] = (st, val, det)
        prev = case
    if has_value and not want_value:
        probs.append("cases.tsv has values but slice.txt names no value= unit")
    return out, probs


def check_dir(d):
    """-> (keys, cases or None, problems) of one slice, read by itself"""
    name = os.path.basename(os.path.normpath(d))
    if not os.path.isdir(d):
        return {}, None, ["not a directory"]
    keys, probs = read_slice_txt(os.path.join(d, "slice.txt"))
    if keys or not probs:
        probs += check_keys(name, keys)
    cases = None
    cpath = os.path.join(d, "cases.tsv")
    if keys.get("result") == "cases":
        if not os.path.exists(cpath):
            probs.append("result=cases but no cases.tsv")
        else:
            cases, p = read_cases(cpath, "value" in keys)
            probs += p
            if not cases and not p:
                probs.append("cases.tsv lists no case")
            if keys.get("listed") == "notpass" and any(v[0] == "Pass" for v in cases.values()):
                probs.append("listed=notpass but cases.tsv lists a Pass")
    elif keys.get("result") == "none" and os.path.exists(cpath):
        probs.append("result=none but a cases.tsv is there")
    return keys, cases, probs


def cmd_check(dirs):
    bad = 0
    for d in dirs:
        _, _, probs = check_dir(d)
        for p in probs:
            print("%s: %s" % (d, p))
        bad += bool(probs)
    print("%d slice(s) checked, %d with problems" % (len(dirs), bad))
    return 1 if bad else 0


# ------------------------------------------------- cases.tsv from run files

def load_module(fname, modname):
    spec = importlib.util.spec_from_file_location(modname, os.path.join(HERE, fname))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def one_line(s):
    return re.sub(r"\s+", " ", s or "").strip()


def from_mali_results(path):
    """the Mali runner's results.tsv: case status detail; Lost is NoResult"""
    rows = open(path, encoding="utf-8", errors="replace").read().splitlines()
    out = {}
    for l in rows[1:]:
        f = l.split("\t")
        if len(f) < 2 or not f[0]:
            continue
        st = "NoResult" if f[1] == "Lost" else f[1]
        det = one_line(f[2]) if len(f) > 2 else ""
        out[f[0]] = (st, "-", "" if det == st else det)
    return out


STAT_LINE = re.compile(r"^\s+(Pass|Fail|NotSupported|QualityWarning|ResourceError|CompatibilityWarning|"
                       r"InternalError|Crash|Timeout)\b\s*(?:\((.*)\))?\s*$")
TEST_CASE = re.compile(r"Test case '(.*)'\.\.")


def deqp_messages(text, stamp):
    """{case: (status, message)} from the '  <Status> (<message>)' lines"""
    out, cur = {}, None
    for line in text.splitlines():
        line = stamp.sub("", line, count=1)
        m = TEST_CASE.search(line)
        if m:
            cur = m.group(1)
            continue
        if cur:
            m = STAT_LINE.match(line)
            if m:
                out[cur] = (m.group(1), m.group(2) or "")
                cur = None
    return out


def from_deqp_consoles(paths):
    """dEQP consoles of one slice: each case's last status in its console;
    a case two consoles give different statuses is a problem"""
    tally = load_module("deqp-uart-tally.py", "deqp_uart_tally")
    out, probs = {}, []
    for p in paths:
        text = open(p, encoding="utf-8", errors="replace").read()
        r = tally.scan(text)
        msgs = deqp_messages(text.replace("\r", ""), tally.STAMP)
        damaged = set(r["damaged"])
        for case, st in r["got"].items():
            if case in damaged:
                continue
            m = msgs.get(case)
            det = one_line(m[1]) if m and m[0] == st else ""
            if det == st:
                det = ""
            if case in out and out[case][0] != st:
                probs.append("%s: %s is %s here, %s in an earlier console" % (
                    os.path.basename(p), case, st, out[case][0]))
            out[case] = (st, "-", det)
    return out, probs


GLTEST_CASE = re.compile(r"(?<![A-Za-z0-9_])gl_test: case (\d+) ([^:\n]*): (PASS|FAIL|TIMEOUT|SKIP)\b ?(.*)$")
GLTEST_WORD = {"PASS": "Pass", "FAIL": "Fail", "TIMEOUT": "Timeout", "SKIP": "NotSupported"}


def from_gltest_consoles(paths):
    """gl_test consoles: 'gl_test: case N <name>: PASS|FAIL|TIMEOUT|SKIP (why)';
    the case is gl_test.<N>.<name>"""
    out = {}
    for p in paths:
        for line in open(p, encoding="utf-8", errors="replace"):
            m = GLTEST_CASE.search(line.rstrip("\n"))
            if m:
                det = one_line(m.group(4)).strip("()")
                out["gl_test.%s.%s" % (m.group(1), m.group(2).strip())] = (GLTEST_WORD[m.group(3)], "-", det)
    return out


def from_mali_scenes(path):
    """the Mali glmark2 runner's run/scenes.tsv: scene verdict ms_frame ...; value = ms a frame"""
    rows = open(path, encoding="utf-8", errors="replace").read().splitlines()
    hdr = rows[0].split("\t")
    ix = {h: i for i, h in enumerate(hdr)}
    out = {}
    for l in rows[1:]:
        f = l.split("\t")
        if len(f) < len(hdr):
            continue
        v = f[ix["verdict"]]
        st = {"ok": "Pass", "crash": "Crash", "timeout": "Timeout"}.get(v, "Fail")
        ms = f[ix["ms_frame"]]
        out["glmark2 " + f[ix["scene"]]] = (st, ms if NUMBER.match(ms) else "-",
                                            "" if st == "Pass" else one_line(v + ": " + f[ix["exit_line"]]))
    return out


def from_glmark2_console(path):
    """a Zephyr glmark2 console (glmark2-ms.py's parser); value = ms a frame"""
    gm = load_module("glmark2-ms.py", "glmark2_ms")
    rows, _, score, _, probs = gm.parse(open(path, encoding="utf-8", errors="replace").read())
    out = {}
    for scene, ms, _fps, note in rows:
        out["glmark2 " + scene] = ("Pass", "%g" % ms, "") if ms is not None else ("Fail", "-", note or "")
    if score is not None:
        out["glmark2 score"] = ("Pass", str(score), "glmark2 Score")
    return out, probs


SWEEP_CASE = re.compile(r"^panthor-gltest: verdict case (\d+) (\S+): (\S+) ?(.*)$")
SWEEP_WORD = {"PASS": "Pass", "FAIL": "Fail", "REFUSED": "Fail", "FAULT": "Crash", "SKIP": "NotSupported"}


def from_sweep_verdicts(paths):
    """panthor-gltest --sweep verdict files, one run each: 'verdict case N <name>: WORD ...';
    NO-CASE (no case of that number) is not a case; a later run's line replaces an earlier one"""
    out, probs = {}, []
    for p in paths:
        for line in open(p, encoding="utf-8", errors="replace"):
            m = SWEEP_CASE.match(line.rstrip())
            if not m or m.group(3) == "NO-CASE":
                continue
            st = SWEEP_WORD.get(m.group(3), "Fail")
            case = "gl_test.%s.%s" % (m.group(1), m.group(2))
            det = one_line("" if m.group(3) == "PASS" else m.group(3) + " " + m.group(4))
            if case in out and out[case][0] != st:
                probs.append("%s: %s is %s here, %s in an earlier run" % (os.path.basename(p), case, st, out[case][0]))
            out[case] = (st, "-", det)
    return out, probs


# the tree tables and mustpass lists of the i.MX8MP count tables, by the
# suite the table's filters select
IMX8MP_TREES = {"dEQP-GLES2": ("imx8mp-full-tree.txt", "gles2-mustpass.txt"),
                "dEQP-GLES3": ("imx8mp-gles3-tree.txt", "gles3-mustpass.txt")}


def from_imx8mp_counts(d, path):
    """the i.MX8MP tree's count table (tools/board.sh imx8mp|x2 tree): it
    names only the failing cases, so the slice is listed=notpass. A case
    takes the status a per-case source of the slice gives (its consoles),
    else Fail; only the mustpass cases of the entries the table has a row
    for, as imx8mp-gles3-merge.py --notpass prints them (its own code)."""
    merge = load_module("imx8mp-gles3-merge.py", "imx8mp_gles3_merge")
    first = next((l.split("\t")[1] for l in open(path, encoding="utf-8")
                  if not l.startswith("#") and "\t" in l), "")
    suite = first.split(".")[0]
    if suite not in IMX8MP_TREES:
        return {}, ["%s: the filters select neither dEQP-GLES2 nor dEQP-GLES3" % os.path.basename(path)]
    tree, mustpass = (os.path.join(HERE, f) for f in IMX8MP_TREES[suite])
    table = merge.load_table(tree)
    m = merge.Merge(table, merge.entry_cases(table, mustpass), [d])
    probs = [p for p in m.problems if "names no commit" not in p and "no verdict" not in p]
    out = {}
    for i in sorted(m.rec):
        r = m.rec[i]
        if m.counts(i) is None:
            continue
        src = merge.sourced(m, i)
        for n in r["names"]:
            if n not in src:
                out[n] = ("Fail", "-", "")
        for n, st in src.items():
            if st != "Pass":
                out[n] = (st, "-", "")
    return out, probs


def run_files(d):
    """the slice's text files, sorted, without the licence sidecars and the
    kernel-line and refusal directories (no case result is read from them)"""
    out = []
    for root, dirs, files in os.walk(d):
        dirs[:] = sorted(x for x in dirs if x not in ("kmsg", "refusals"))
        for f in sorted(files):
            if not f.endswith(".license"):
                out.append(os.path.join(root, f))
    return sorted(out)


def build_cases(d):
    """-> (cases, value unit or None or "notpass" for a listed=notpass
    reader, reader, problems): the first reader whose files the slice has"""
    res = os.path.join(d, "results.tsv")
    head = open(res, encoding="utf-8").readline() if os.path.exists(res) else ""
    if head.startswith("case\tstatus"):
        return from_mali_results(res), None, "results.tsv", []
    if head.startswith("# index\tfilter\tbegun"):
        c, probs = from_imx8mp_counts(d, res)
        return c, "notpass", "the i.MX8MP count table results.tsv", probs
    scenes = os.path.join(d, "run", "scenes.tsv")
    if os.path.exists(scenes):
        return from_mali_scenes(scenes), "ms", "run/scenes.tsv", []
    files = run_files(d)
    sweep = [p for p in files if p.endswith(".verdicts.txt") and os.path.basename(p).startswith("sweep-")]
    if sweep:
        c, probs = from_sweep_verdicts(sweep)
        return c, None, "panthor-gltest sweep verdicts (%d runs)" % len(sweep), probs
    logs = [p for p in files if p.endswith(("console.txt", ".log"))]
    text = {p: open(p, encoding="utf-8", errors="replace").read() for p in logs}
    word = re.compile(r"^(?:\S+ )?deqp: (%s) " % "|".join(STATUSES[:-1]), re.M)
    deqp = [p for p in logs if word.search(text[p])]
    if deqp:
        c, probs = from_deqp_consoles(deqp)
        return c, None, "dEQP consoles (%d)" % len(deqp), probs
    gl = from_gltest_consoles(logs)
    if gl:
        return gl, None, "gl_test consoles", []
    for p in logs:
        if "glmark2 Score" in text[p]:
            c, probs = from_glmark2_console(p)
            return c, "ms", os.path.relpath(p, d), probs
    return {}, None, None, []


def cases_text(title, cases):
    out = list(LICENCE) + ["# " + title, CASES_HEADER]
    for case in sorted(cases):
        st, val, det = cases[case]
        out.append("%s\t%s\t%s\t%s" % (case, st, val, det.replace("\t", " ")))
    return "\n".join(out) + "\n"


def cmd_cases(d, stdout):
    cases, unit, reader, probs = build_cases(d)
    for p in probs:
        print("%s: %s" % (d, p), file=sys.stderr)
    if not cases:
        print("%s: no run file this tool reads (results.tsv, run/scenes.tsv, dEQP, gl_test or glmark2 consoles)" % d,
              file=sys.stderr)
        return 1
    name = os.path.basename(os.path.normpath(d))
    text = cases_text("%s: one line per case, read from %s by tools/cts/slices.py cases" % (name, reader), cases)
    if stdout:
        sys.stdout.write(text)
    else:
        with open(os.path.join(d, "cases.tsv"), "w", encoding="utf-8") as f:
            f.write(text)
        need = "listed=notpass" if unit == "notpass" else "value=%s" % unit if unit else ""
        print("%s/cases.tsv: %d cases from %s%s" % (d, len(cases), reader, "; slice.txt needs " + need if need else ""))
    return 1 if probs else 0


# ------------------------------------------------------------------ the views

class Slice:
    def __init__(self, path, keys, cases):
        self.path, self.name = path, os.path.basename(path)
        self.k, self.cases = keys, cases
        self.board, self.set, self.commit = keys["board"], keys["set"], keys["commit"]
        self.date, self.variant = keys["date"], keys.get("variant", "")
        self.listed = keys.get("listed", "all")
        self.replaces = [r for r in keys.get("replaces", "").split(",") if r]


def load(log):
    """every slice under log, checked; exit 1 if one is malformed"""
    out, bad = [], 0
    for name in sorted(os.listdir(log)):
        d = os.path.join(log, name)
        if not os.path.isdir(d):
            continue
        keys, cases, probs = check_dir(d)
        for p in probs:
            print("%s: %s" % (name, p), file=sys.stderr)
        if probs:
            bad += 1
            continue
        out.append(Slice(d, keys, cases))
    if bad:
        die("%d malformed slice(s); `slices.py check` names the problems" % bad, 1)
    return out


def commit_times(shas):
    """{sha: committer time}; a sha git does not know is left out"""
    if not shas:
        return {}
    try:
        r = subprocess.run(["git", "-C", HERE, "log", "--no-walk=unsorted", "--format=%H %ct"] + sorted(shas),
                           capture_output=True, text=True)
    except OSError:
        return {}
    times = {}
    for l in r.stdout.splitlines():
        h, t = l.split()
        times[h] = int(t)
    if r.returncode != 0:  # one unknown sha fails the whole call: ask one by one
        for s in shas:
            q = subprocess.run(["git", "-C", HERE, "log", "-1", "--format=%ct", s], capture_output=True, text=True)
            if q.returncode == 0 and q.stdout.strip():
                times[s] = int(q.stdout.strip())
    return times


def ordered(slices, times):
    """oldest first: commit time, date, name; `replaces` puts a slice after
    the slices it names"""
    key = {s.name: (times.get(s.commit, 0), s.date, s.name) for s in slices}
    by = {s.name: s for s in slices}
    after = {s.name: set() for s in slices}  # name -> names that must come before it
    for s in slices:
        for r in s.replaces:
            if r in by:
                after[s.name].add(r)
    out, done = [], set()
    while len(out) < len(slices):
        ready = [n for n in by if n not in done and after[n] <= done]
        if not ready:
            die("replaces= forms a cycle among %s" % ", ".join(sorted(set(by) - done)), 1)
        n = min(ready, key=lambda x: key[x])
        out.append(by[n])
        done.add(n)
    return out


def current(slices, times):
    """{case: (status, value, detail, slice)} newest slice wins"""
    state = {}
    for s in ordered(slices, times):
        for case, (st, val, det) in s.cases.items():
            state[case] = (st, val, det, s)
    return state


def groups(slices, boards, set_, variant):
    sel = [s for s in slices if s.k["result"] == "cases"
           and (not boards or s.board in boards) and (not set_ or s.set == set_)
           and (variant is None or s.variant == variant)]
    merged = ",".join(sorted(boards)) if boards and len(boards) > 1 else None
    g = {}
    for s in sel:
        g.setdefault((merged or s.board, s.set, s.variant, s.listed), []).append(s)
    return g


def fmt(n):
    return "{:,}".format(n)


def read_mustpass(path):
    return {l.strip() for l in open(path, encoding="utf-8") if l.strip() and not l.startswith("#")}


def cmd_state(a):
    slices = load(a.log)
    boards = set(a.board.split(",")) if a.board else None
    times = commit_times({s.commit for s in slices})
    mp = read_mustpass(a.mustpass) if a.mustpass else None
    want = set(a.cases.split(",")) if a.cases else None
    g = groups(slices, boards, a.set, a.variant)
    if not g:
        print("no slice with cases matches")
        return 0
    for key in sorted(g):
        bnames, set_, variant, listed = key
        ss = g[key]
        state = current(ss, times)
        if mp is not None:
            state = {c: v for c, v in state.items() if c in mp}
        counts = {}
        for st, _, _, _ in state.values():
            counts[st] = counts.get(st, 0) + 1
        used = {}
        for _, _, _, s in state.values():
            used[s.name] = used.get(s.name, 0) + 1
        commits = {}
        for _, _, _, s in state.values():
            commits[s.commit] = commits.get(s.commit, 0) + 1
        dates = sorted(s.date for s in ss if s.name in used)
        head = "%s %s%s%s: %s cases" % (bnames, set_, " variant=" + variant if variant else "",
                                         " (not-pass cases only: the record does not name its Pass cases)"
                                         if listed == "notpass" else "", fmt(len(state)))
        if mp is not None:
            head += " of %s in the list, %s with no result" % (fmt(len(mp)), fmt(len(mp) - len(state)))
        print(head)
        print("  " + ", ".join("%s %s" % (st, fmt(counts[st])) for st in STATUSES if st in counts))
        print("  commits: " + ", ".join("%s (%s cases)" % (c[:8], fmt(n)) for c, n in
                                        sorted(commits.items(), key=lambda x: -times.get(x[0], 0))))
        print("  run: %s .. %s; slices giving a case: %d of %d" % (dates[0], dates[-1], len(used), len(ss))
              if dates else "  no case")
        for name in sorted(used):
            print("    %s (%s)" % (name, fmt(used[name])))
        if a.cases is not None:
            for case in sorted(state):
                st, val, det, s = state[case]
                if want and st not in want:
                    continue
                print("  %s\t%s\t%s\t%s\t%s%s" % (st, case, s.commit[:8], s.name,
                                                  "" if val == "-" else val + "\t", det))
    return 0


def read_rules(path):
    rules = []
    for n, l in enumerate(open(path, encoding="utf-8"), 1):
        l = l.rstrip("\n")
        if not l.strip() or l.startswith("#"):
            continue
        f = l.split("\t")
        if len(f) < 2:
            die("%s line %d: <family> TAB <globs> [TAB <regex> [TAB <commit>]]" % (path, n))
        try:
            rx = re.compile(f[2]) if len(f) > 2 and f[2] else None
        except re.error as e:
            die("%s line %d: %s" % (path, n, e))
        rules.append((f[0], [g for g in f[1].split(",") if g], rx, f[3] if len(f) > 3 else ""))
    return rules


def cmd_families(a):
    slices = load(a.log)
    rules = read_rules(a.rules)
    times = commit_times({s.commit for s in slices})
    g = groups(slices, set(a.board.split(",")), a.set, a.variant or "")
    g = {k: v for k, v in g.items() if k[3] == "all"} or g
    mp = read_mustpass(a.mustpass) if a.mustpass else None
    if not g:
        print("no slice with cases matches")
        return 0
    for key in sorted(g):
        state = current(g[key], times)
        if mp is not None:
            state = {c: v for c, v in state.items() if c in mp}
        fam = {}
        for case, (st, _, det, s) in state.items():
            if st == "Pass":
                continue
            fid = "unclassified"
            for f, globs, rx, _ in rules:
                if any(fnmatch.fnmatchcase(case, x) for x in globs) and (rx is None or rx.search(det)):
                    fid = f
                    break
            fam.setdefault(fid, []).append((case, st, s))
        print("%s %s%s: %s not-pass cases in %d families (rules %s)" % (
            key[0], key[1], " variant=" + key[2] if key[2] else "",
            fmt(sum(len(v) for v in fam.values())), len(fam), os.path.relpath(a.rules)))
        fixed = {f: c for f, _, _, c in rules if c}
        order = [f for f, _, _, _ in rules] + ["unclassified"]
        seen = set()
        for f in order:
            if f in seen or f not in fam:
                continue
            seen.add(f)
            rows = fam[f]
            sts = {}
            for _, st, _ in rows:
                sts[st] = sts.get(st, 0) + 1
            print("  %-48s %6s  %s%s" % (f, fmt(len(rows)), ", ".join("%s %s" % (k, fmt(v)) for k, v in sorted(sts.items())),
                                         "; fixed by " + fixed[f] if f in fixed else ""))
            if a.cases:
                for case, st, s in sorted(rows):
                    print("      %s\t%s\t%s" % (st, case, s.commit[:8]))
    return 0


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    p = sub.add_parser("check")
    p.add_argument("dirs", nargs="+")
    p = sub.add_parser("cases")
    p.add_argument("dir")
    p.add_argument("--stdout", action="store_true")
    for name in ("state", "families"):
        p = sub.add_parser(name)
        p.add_argument("--log", default=LOG)
        p.add_argument("--board", required=name == "families")
        p.add_argument("--set", required=name == "families")
        p.add_argument("--variant")
        p.add_argument("--mustpass")
        if name == "state":
            p.add_argument("--cases", nargs="?", const="")
        else:
            p.add_argument("--rules", required=True)
            p.add_argument("--cases", action="store_true")
    a = ap.parse_args()
    if a.cmd == "check":
        return cmd_check(a.dirs)
    if a.cmd == "cases":
        return cmd_cases(a.dir, a.stdout)
    if a.cmd == "state":
        return cmd_state(a)
    return cmd_families(a)


if __name__ == "__main__":
    sys.exit(main())
