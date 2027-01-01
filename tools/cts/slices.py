#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Board result slices under tools/cts/log/: check one, build its cases.tsv,
print the views.

    tools/cts/slices.py check DIR...
    tools/cts/slices.py cases DIR [--stdout] [--mustpass FILE]
    tools/cts/slices.py state [--log DIR] [--board B[,B...]] [--set S]
                              [--variant V] [--mustpass FILE] [--cases [STATUS,...]]
                              [--commit SHA[,SHA...]]
    tools/cts/slices.py families --rules FILE|DIR --board B[,B...] --set S
                              [--log DIR] [--variant V] [--mustpass FILE]
                              [--cases | --tsv] [--commit SHA[,SHA...]]

A slice is one directory `tools/cts/log/<date>-<board>-<set>-<sha8>[-<suffix>]/`
(tools/cts/log/README.md, "The slice format"). This tool reads two files of
it: `slice.txt` (what ran, against which commit, when) and `cases.tsv` (one
line per case: status, value, first message); families also reads a Mali
runner slice's `refusals.tsv` (`case refusal`). Nothing it prints is kept in a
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
          run/scenes.tsv, Zephyr glmark2 consoles (glmark2-ms.py's
          parser; the frame times and the score are one console's, the
          first *console.txt or *.log that holds a score, else the first
          console-*.txt that does, and the title names it; every glmark2
          console of the slice is read for hangs: a scene during which the
          GPU hung, was reset or lost work in any of them is a Fail, and a
          hang outside every scene is a problem), and the i.MX8MP tree's count table (results.tsv:
          index, filter, counts, failing names; imx8mp-gles3-merge.py's
          reader). A dEQP console's result line whose name does not belong
          to the case its last Test case line opened was garbled by the
          capture (a line spliced into it, its end cut, the lines between
          two cases lost): it is not read, and a note on stderr names it
          (its case has no result in the slice: rerun it). --mustpass
          leaves out the cases outside the list (a row whose filter
          selected more than the list's names ran them), and the title
          names the option. --stdout prints instead of writing.
state     The current result per board, set and variant: every case takes its
          status from the newest slice that has it. Newest is the later
          commit (its commit time in git; of two commits made in the same
          second, the descendant), then the later date, then the name; a
          slice's `replaces=` puts it after the slices it names. A
          slice with `listed=notpass` names only its not-pass cases: it is
          read with the newer `listed=all` slices of its board and set (their
          Pass replaces its case). One of the i.MX8MP count table whose
          `scope=` names the tree rows it ran (`rows 9, 21 and 53 of
          tools/cts/imx8mp-gles3-tree.txt ...`) is read over those rows as a
          whole result: a list case of them it does not name passed at its
          commit (docs/notes/slices-notpass-scope.md); the output says so.
          But a row whose own count (the slice's results.tsv) has more
          not-pass results than cases.tsv names for it, or that the table
          has no count for, does not show that its unnamed cases passed:
          they are `Unresolved`, a group of the view beside the
          statuses, never Pass (a result the table counts for a case outside
          the list is told apart only when the table names it). Any
          other one newer than a `listed=all` slice is refused (exit 1: the
          cases it passed are not named), and so is a scope that misses a case
          the slice names or a row the tree lacks. --mustpass
          counts the cases of the list no slice names and leaves out cases
          outside it. --cases prints one line per case (only the
          given statuses, when named), tab-separated after two blanks:
          status, case, commit, slice, the value (only when the case has
          one), the first message. These lines are then all that is on
          stdout; the rest of the view (each group's head, counts, commits,
          slices and notes) goes to stderr. The
          pseudo-status Unnamed (with --mustpass) lists the cases of the
          list that no slice names, as `Unnamed	case	-	-`: the cases of
          a row that aborted and wrote no slice, to be rerun. Unresolved
          is another thing: a slice ran the case and did not name it.
          Without --variant, variant=snir is not printed as a current state
          when the default record of the same compile path has replaced it:
          every case of the snir state has a result in the default state of
          the same board and set, from a slice of that board that is later in
          the order above than the snir slice giving the case and whose
          meta.txt says it is a mali-shader-nir build (features= of its lib=
          line). A line under the default state names the superseded
          variant, its commit and its slice. Otherwise the variant stays
          apart: a case the default state lacks, holds as NoResult or
          Unresolved, or takes from an older slice, from an old-walks build
          or from one that does not say; or snir slices that do not list
          every case. Cases of the two are never mixed. --variant snir
          prints the snir state either way.
          --commit SHA[,SHA...] (state and families; lower-case hex prefixes
          of 8 to 40 digits) reads only the slices whose commit= starts with
          one of them: the result of one campaign's commits, without marking
          anything in the slices. Everything above then holds on those slices
          alone: the order, replaces= (a name outside them orders nothing),
          the variant groups and superseded snir, and the listed=notpass rules
          (a listed=all slice of another commit neither replaces a case nor
          causes a refusal). --mustpass and --cases Unnamed count what these
          slices name. Each prefix must match a slice with cases of the
          board(s), set and --variant asked for, or nothing is printed (exit
          1). Every slice under --log is still checked.
families  The not-pass cases of the current state, grouped by cause family.
          The rules are triage (causes), never counts, in one of two forms:
          - a directory (tools/cts/<board>-<set>-families/): one file per
            family, `<family>.txt`; after its `#` lines (the cause: where it
            is decided, the issue) one rule per line, `<case glob> [TAB
            <message regex>]`. A not-pass case belongs to the family whose
            rules match it (fnmatch on the case, re.search on its first
            message). A line `@variant <word>` makes the rules after it in
            that file apply to the slices of that variant only (without it a
            rule applies to every variant). A line `@commit <sha8>...` (one
            or more hex prefixes of 8 to 40 digits) does the same for the
            commits that made the slice a case's current state comes from;
            `@commit -` lifts it again. It lets a rule file outlive the
            results it describes: a rule for an old commit stays beside the
            rules for the new one. A case two families name is refused (stderr, exit 1),
            after the view is printed: the rules contradict each other. A
            case no family names is in the view as `unclassified` and listed
            after it (`no family names: ...`), and a rule that matches no case
            is listed there too (`rule matches no not-pass case: ...`): both are triage still to do, not an error, so a
            new slice is never refused for its new cases. Two changes that
            add rules to different families touch different files.
          - a file (tools/cts/<board>-<set>-families.txt): one rule per line,
            `<family> TAB <case globs, comma-separated> [TAB <message regex>
            [TAB <fixing commit>]]`, the first match wins; a case no rule
            names is `unclassified`.
          In both forms the regex reads the library's own refusal instead of
          the message when the case's slice has a `refusals.tsv` naming it
          (the Mali runner's: dEQP's message only says the shader failed to
          compile, the refusal names the site).
          --mustpass leaves out the cases outside the list, as state does.
          Unresolved cases (state) are in no family and not in --tsv: they
          are not known to be not-pass. A line says how many there are (on
          stderr with --tsv).
          --cases lists the cases under each family. --tsv prints instead the
          not-pass list itself, one case per line, sorted:
          `<status> TAB <case> TAB <first message> TAB <family>` (the shape
          gles3-triage.py and the other not-pass TSV readers take).

Exit 0: done. 1: a slice is malformed (check, or any slice the views read),
a reader found nothing to read (cases), a --commit prefix matches no slice
(state, families), or a case is in two families (families). 2: usage.
"""
import argparse
import binascii
import fnmatch
import functools
import importlib.util
import itertools
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
LOG = os.path.join(HERE, "log")

# The boards a slice can name (tools/board.sh's names, and the boards run by
# ssh or by hand); `host` is the host harness, not a board.
# imx8mn: the NXP i.MX 8M Nano EVK (issue #7).
# zero2w: the Orange Pi Zero 2W (issue #31625).
BOARDS = ("am62p", "imx8mp", "x2", "pi4", "reterminal", "pi5", "t6", "imx95", "mp2", "ok3572", "imx8mn", "zero2w", "host")
STATUSES = ("Pass", "Fail", "NotSupported", "QualityWarning", "CompatibilityWarning",
            "ResourceError", "InternalError", "Crash", "Timeout", "NoResult")
# a view's word, never a cases.tsv status: the slice ran the case, counted
# not-pass results of its row without naming them, and does not name this case
UNRESOLVED = "Unresolved"
# (variant, meta.txt feature): the variant that a newer default record saying it
# was built with the feature supersedes in the state view
SUPERSEDABLE = ("snir", "mali-shader-nir")
REQUIRED = ("board", "set", "commit", "date", "result")
OPTIONAL = ("listed", "value", "variant", "replaces", "scope")
CASES_HEADER = "case\tstatus\tvalue\tdetail"
COUNT_TABLE_HEAD = "# index\tfilter\tbegun"  # the i.MX8MP / X2 count table (results.tsv)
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
        # the i.MX8MP campaign measured on the Armadillo-X2 keeps the directory name
        # <date>-imx8mp-gles3-x2-<sha8>-rows..; its slice.txt says board=x2
        if k["board"] == "x2" and name.startswith("%s-imx8mp-%s-x2-" % (k["date"], k["set"])):
            stem = "%s-imx8mp-%s-" % (k["date"], k["set"])
        sha8 = k["commit"][:8] if k["commit"] != "unknown" else None
        words = name[len(stem):].split("-") if name.startswith(stem) else []
        # <stem>[<variant>-]<sha8>[-<suffix>]: the optional first word is a board
        # variant (x2) or session; the word before the sha8 is never 8 hex digits
        if words and sha8 and sha8 in words[1:2] and re.match(r"^[0-9a-f]{8}$", words[0]):
            words = []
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
            # an empty list is a result only where Pass is not listed: every
            # case the slice ran passed
            if not cases and not p and keys.get("listed") != "notpass":
                probs.append("cases.tsv lists no case")
            if keys.get("listed") == "notpass" and any(v[0] == "Pass" for v in cases.values()):
                probs.append("listed=notpass but cases.tsv lists a Pass")
            # the i.MX8MP / X2 count table names only the failing cases
            res = os.path.join(d, "results.tsv")
            if (keys.get("listed") != "notpass" and os.path.exists(res) and
                    open(res, encoding="utf-8", errors="replace").readline().startswith(COUNT_TABLE_HEAD)):
                probs.append("results.tsv is a count table (it names only the failing cases): slice.txt needs listed=notpass")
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


# The runners' words that are not dEQP's: Lost (no result), and pf_deqp's
# Fault (a job faulted or work was lost, as a sweep's FAULT) and JobTimeout
# (the kernel stopped a job at its timeout). The detail keeps what happened.
MALI_WORD = {"Lost": "NoResult", "Fault": "Crash", "JobTimeout": "Timeout"}


def from_mali_results(path):
    """the Mali runners' results.tsv: case status detail (MALI_WORD)"""
    rows = open(path, encoding="utf-8", errors="replace").read().splitlines()
    out = {}
    for l in rows[1:]:
        f = l.split("\t")
        if len(f) < 2 or not f[0]:
            continue
        st = MALI_WORD.get(f[1], f[1])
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


TEST_CASE_END = "'.."


def opened_name(line):
    """the case a `Test case '<name>'..` line opens, or None for another
    line. The line is known by its end: a capture that lost bytes from its
    start or middle still ends it with '..; the name is then the text after
    the last quote, or the whole line when the quote went too."""
    line = line.rstrip()
    if not line.endswith(TEST_CASE_END) or line == "..":
        return None
    return line[:-len(TEST_CASE_END)].rsplit("'", 1)[-1] or None


def same_case(opened, name):
    """does the result line's name `name` belong to the opened case? Equal,
    or the Test case line lost one run of bytes: `opened` is `name` with
    one run deleted, its own tail kept (a lost start or middle; its end is
    intact, as opened_name knows it by the end). A result line that lost
    bytes is shorter than the opened name, and one spliced with another
    writer's text ends in that text: neither belongs."""
    if opened == name:
        return True
    if len(opened) >= len(name):
        return False
    i = 0
    while i < len(opened) and opened[i] == name[i]:
        i += 1
    tail = opened[i:]
    return bool(tail) and name.endswith(tail)


def deqp_results(text, stamp, line_re):
    """-> ({case: last status}, {case: message}, [names not read]) of one dEQP
    console, from its `deqp: <Status> <case>` lines (line_re).

    dEQP prints `Test case '<case>'..`, the image prints `deqp: <Status>
    <case>`, dEQP prints `  <Status> (<message>)`, in that order. A capture
    that drops bytes (a UART overrun, a reconnect) or splices another
    writer's line into one garbles them: a result line's name cut short
    (`...functional.texture`), run into the next writer's text
    (`...const_mediumpyakogl-wdt:`), or the lines between two cases lost so
    the result line follows another case's Test case line. So in a console
    that has Test case lines, a result line is read only when its name
    belongs to the case the last Test case line opened (same_case); the
    others are not read (their case has no result here: it is rerun). A
    message is the status line right after a read result line of the same
    status. A console without Test case lines is read line by line."""
    got, msgs, dropped = {}, {}, []
    cur, last, seen_tc = None, None, False
    for line in text.splitlines():
        line = stamp.sub("", line, count=1)
        o = opened_name(line)
        if o is not None:
            cur, last, seen_tc = o, None, True
            continue
        m = line_re.match(line)
        if m:
            st, name = m.group(1), m.group(2)
            if seen_tc and (cur is None or not same_case(cur, name)):
                dropped.append(name)
                last = None
            else:
                got[name] = st
                last = (name, st)
            cur = None
            continue
        m = STAT_LINE.match(line)
        if m and last:
            if m.group(1) == last[1]:
                msgs[last[0]] = m.group(2) or ""
            last = None
    return got, msgs, dropped


CONSOLE_LOSS = "#### t6-uart-rfc2217:"  # the T6 console relay's loss note, written into the capture


def drop_cut_results(text):
    """the console text without the result lines a console-loss note cut: the
    note's own line, the text before the note on its line, and the 'deqp: '
    line just before a note that starts its line (the capture stopped inside
    it, so its case name or status may be cut). Those cases have no verdict."""
    out = []
    for line in text.split("\n"):
        i = line.find(CONSOLE_LOSS)
        if i < 0:
            out.append(line)
        elif i == 0 and out and "deqp: " in out[-1]:
            out.pop()
    return "\n".join(out)


def from_deqp_consoles(paths, notes=None):
    """dEQP consoles of one slice: each case's last status in its console
    (deqp_results: garbled result lines are not read, named in notes);
    a case two consoles give different statuses is a problem"""
    tally = load_module("deqp-uart-tally.py", "deqp_uart_tally")
    out, probs = {}, []
    for p in paths:
        text = drop_cut_results(open(p, encoding="utf-8", errors="replace").read())
        r = tally.scan(text)
        got, msgs, dropped = deqp_results(text.replace("\0", "").replace("\r", ""), tally.STAMP, tally.LINE)
        damaged = set(r["damaged"])
        if notes is not None:
            for name in dropped:
                notes.append("%s: a result line naming %s belongs to no Test case line before it: not read"
                             % (os.path.basename(p), name))
        for case, st in got.items():
            if case in damaged or case not in r["got"]:
                continue
            det = one_line(msgs.get(case, ""))
            if det == st:
                det = ""
            if case in out and out[case][0] != st:
                probs.append("%s: %s is %s here, %s in an earlier console" % (
                    os.path.basename(p), case, st, out[case][0]))
            out[case] = (st, "-", det)
    return out, probs


GLTEST_CASE = re.compile(r"(?<![A-Za-z0-9_])gl_test: case (\d+) ([^:\n]*): (PASS|FAIL|TIMEOUT|SKIP)\b ?(.*)$")
GLTEST_WORD = {"PASS": "Pass", "FAIL": "Fail", "TIMEOUT": "Timeout", "SKIP": "NotSupported"}


# the one-boot gc_tiled_rt A/B image's per-arm verdict (after the case's own
# 'gl_test: case N name: PASS' line): 'gc_gl_test: CASE <n> arm=off|on PASS'
GLTEST_ARM = re.compile(r"(?<![A-Za-z0-9_])gc_gl_test: CASE (\d+) arm=(off|on) (PASS|FAIL|TIMEOUT|SKIP)\b ?(.*)$")
V3D_GLTEST_CASE = re.compile(r"(?<![A-Za-z0-9_])v3d_gl_test: case (\d+) (PASS|FAIL|TIMEOUT|SKIP|no such case|\?)\s*$")
V3D_GLTEST_WORD = dict(GLTEST_WORD, **{"no such case": "NoResult", "?": "NoResult"})


def from_gltest_consoles(paths):
    """gl_test consoles: 'gl_test: case N <name>: PASS|FAIL|TIMEOUT|SKIP (why)';
    the case is gl_test.<N>.<name>. The Pi 5 / Pi 4 V3D builds print their
    verdicts as 'v3d_gl_test: case N PASS' (no name): such a case is
    gl_test.<N>, unless a named line of the same N is in the consoles (then
    that one is the case, and the unnamed line adds nothing)."""
    out, bare, armed, folded = {}, {}, {}, set()
    for p in paths:
        names = {}
        for line in open(p, encoding="utf-8", errors="replace"):
            line = line.rstrip("\r\n")
            m = GLTEST_ARM.search(line)
            if m:
                n, arm = m.group(1), m.group(2)
                base = names.get(n, "gl_test.%s" % n)
                det = "arm=%s" % arm
                if one_line(m.group(4)):
                    det += "; " + one_line(m.group(4))
                armed["%s gc_tiled_rt=%s" % (base, arm)] = (GLTEST_WORD[m.group(3)], "-", det)
                folded.add(base)
                continue
            m = GLTEST_CASE.search(line)
            if m:
                det = one_line(m.group(4)).strip("()")
                names[m.group(1)] = "gl_test.%s.%s" % (m.group(1), m.group(2).strip())
                out[names[m.group(1)]] = (GLTEST_WORD[m.group(3)], "-", det)
                continue
            m = V3D_GLTEST_CASE.search(line)
            if m:
                det = m.group(2) if m.group(2) in ("no such case", "?") else ""
                bare[m.group(1)] = (V3D_GLTEST_WORD[m.group(2)], "-", det)
    # a case that has arm rows is those rows, not one folded row
    for base in folded:
        out.pop(base, None)
    out.update(armed)
    named = {k.split(".")[1] for k in out}
    for n, v in bare.items():
        if n not in named:
            out["gl_test.%s" % n] = v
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


# a console that has glmark2's output (a boot that hung may have no score)
GLMARK2_CONSOLE = re.compile(r"glmark2 Score|glmark2-mem: entry \d|\[[\w-]+\] .*: FPS: ")
GLMARK2_NUMBERED = re.compile(r"^console-[\w.-]*\.txt$")  # console-2.txt, console-boot1.txt


def glmark2_consoles(files):
    """-> ([(path, text)] of the slice's glmark2 consoles, the one the frame
    times and the score are read from first), or [] when none holds a score.
    That one is the first *console.txt or *.log with a score, in name order,
    else the first console-*.txt with one, console-2 before console-10."""
    def natural(p):
        return [int(w) if w.isdigit() else w for w in re.split(r"(\d+)", p)]
    named = [p for p in files if p.endswith(("console.txt", ".log"))]
    numbered = sorted((p for p in files if p not in named and GLMARK2_NUMBERED.match(os.path.basename(p))), key=natural)
    found = []
    for p in named + numbered:
        text = open(p, encoding="utf-8", errors="replace").read()
        if GLMARK2_CONSOLE.search(text):
            found.append((p, text))
    for i, (_, text) in enumerate(found):
        if "glmark2 Score" in text:
            return [found[i]] + found[:i] + found[i + 1:]
    return []


def from_glmark2_consoles(d, consoles):
    """Zephyr glmark2 consoles (glmark2-ms.py's parser); value = ms a frame,
    and the score, of the first console. A scene during which the GPU hung in
    any console is a Fail without a value: its frame time holds the wait for
    the hung job. With more than one console, a hang and a problem name
    theirs."""
    gm = load_module("glmark2-ms.py", "glmark2_ms")
    out, probs, hung = {}, [], {}
    for i, (path, text) in enumerate(consoles):
        name = os.path.relpath(path, d) + ": " if len(consoles) > 1 else ""
        hangs = {}
        rows, _, score, _, found = gm.parse(text, hangs)
        probs += [name + p for p in found]
        for scene, detail in hangs.items():
            hung.setdefault(scene, []).append(name + detail)
        if i:
            continue
        for scene, ms, _fps, note in rows:
            out["glmark2 " + scene] = ("Pass", "%g" % ms, "") if ms is not None else ("Fail", "-", note or "")
        if score is not None:
            out["glmark2 score"] = ("Pass", str(score), "glmark2 Score")
    for scene, details in hung.items():
        note = out.get("glmark2 " + scene, ("", "", ""))[2]
        out["glmark2 " + scene] = ("Fail", "-", one_line("; ".join(filter(None, [note] + details))))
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
    if not any(m.counts(i) is not None for i in m.rec):
        probs.append("%s: no entry has a usable record (every row is '-'): nothing ran" % os.path.basename(path))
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


def build_cases(d, notes=None):
    """-> (cases, value unit or None or "notpass" for a listed=notpass
    reader, reader, problems): the first reader whose files the slice has;
    notes gets what a reader left out of a record that is not malformed"""
    res = os.path.join(d, "results.tsv")
    head = open(res, encoding="utf-8").readline() if os.path.exists(res) else ""
    if head.startswith("case\tstatus"):
        return from_mali_results(res), None, "results.tsv", []
    if head.startswith(COUNT_TABLE_HEAD):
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
        c, probs = from_deqp_consoles(deqp, notes)
        return c, None, "dEQP consoles (%d)" % len(deqp), probs
    gl = from_gltest_consoles(logs)
    if gl:
        return gl, None, "gl_test consoles", []
    consoles = glmark2_consoles(files)
    if consoles:
        c, probs = from_glmark2_consoles(d, consoles)
        reader = os.path.relpath(consoles[0][0], d)
        if len(consoles) > 1:
            reader += " (frame times and score; GPU hangs from all %d glmark2 consoles)" % len(consoles)
        return c, "ms", reader, probs
    return {}, None, None, []


def cases_text(title, cases):
    out = list(LICENCE) + ["# " + title, CASES_HEADER]
    for case in sorted(cases):
        st, val, det = cases[case]
        out.append("%s\t%s\t%s\t%s" % (case, st, val, det.replace("\t", " ")))
    return "\n".join(out) + "\n"


def cmd_cases(d, stdout, mustpass=None):
    notes = []
    cases, unit, reader, probs = build_cases(d, notes)
    if mustpass:
        # a row's filter that selects more than its list's names (a Zephyr
        # dEQP image's CONFIG_DEQP_CASE glob) ran cases outside the list:
        # the slice's scope is the list, so they are left out, and the
        # title says so
        keep = read_mustpass(mustpass)
        out = sorted(c for c in cases if c not in keep)
        if out:
            notes.append("%d case(s) outside %s left out, from %s to %s" % (len(out), mustpass, out[0], out[-1]))
        cases = {c: v for c, v in cases.items() if c in keep}
    for p in probs:
        print("%s: %s" % (d, p), file=sys.stderr)
    for n in notes:
        print("%s: note: %s" % (d, n), file=sys.stderr)
    # a count table with no failing name is a result (every case it counts
    # passed): an empty cases.tsv of a listed=notpass slice
    if not cases and unit != "notpass":
        print("%s: no run file this tool reads (results.tsv, run/scenes.tsv, dEQP, gl_test or glmark2 consoles)" % d,
              file=sys.stderr)
        return 1
    name = os.path.basename(os.path.normpath(d))
    how = "tools/cts/slices.py cases" + (" --mustpass %s" % mustpass if mustpass else "")
    text = cases_text("%s: one line per case, read from %s by %s" % (name, reader, how), cases)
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
        # set by read_over_scope: (tree, rows) when a listed=notpass slice is
        # read over the rows its scope= names (its unnamed cases there passed)
        self.over = None
        self.unresolved = []  # the rows of over whose unnamed cases are UNRESOLVED


# A count-table slice's scope=: `rows <list> of tools/cts/<tree>.txt ...`, the
# list `N`, `A-B`, joined by `,` and `and`; rows count from 1 over the tree's
# non-comment lines (row N is entry N-1), as imx8mp-gles3-slice.py writes it.
SCOPE_ROWS = re.compile(r"^rows? ([0-9][0-9, -]*(?: and [0-9][0-9-]*)?) of (tools/cts/[A-Za-z0-9_.-]+\.txt)(?=[ ,;(]|$)")
ROOT = os.path.dirname(os.path.dirname(HERE))


def scope_rows(scope):
    """-> (tree path as written, [row numbers]) or None: the rows of a tree
    whose count table names only the failing cases (IMX8MP_TREES)"""
    m = SCOPE_ROWS.match(scope or "")
    if not m or os.path.basename(m.group(2)) not in {t for t, _ in IMX8MP_TREES.values()}:
        return None
    rows = []
    for part in re.split(r",| and ", m.group(1)):
        part = part.strip()
        a, _, b = part.partition("-")
        if not a.isdigit() or (b and not b.isdigit()):
            return None
        rows.extend(range(int(a), int(b or a) + 1))
    return m.group(2), rows


def counted_cells(path, merge):
    """{entry: [[candidate name]]}: every result the count table's last column
    names, one item each. merge.read_rows gives a CRC group listed k times
    once, so the cell is read here as it is written (crc-resolved.tsv
    applied): `a,b` once is one result, twice is two."""
    fix, out = merge.read_corrections(path), {}
    with open(path, encoding="utf-8", errors="replace") as f:
        for l in f:
            c = l.rstrip("\n").split("\t")
            if l.startswith("#") or len(c) < 9 or merge.parse_int(c[0]) is None:
                continue
            i = int(c[0])
            words = [fix.get((i, w), w) for w in c[8].split(";") if w not in ("", "-")]
            out[i] = [[n for n in w.split(",") if n] for w in words]
    return out


def told_apart(results):
    """how many of the results ([[candidate name]]) can each be given a
    candidate of its own (a maximum matching): a case has one result, so two
    candidates of one result are one, and a name listed twice is one"""
    owner = {}

    def place(i, tried):
        for n in results[i]:
            if n not in tried:
                tried.add(n)
                if n not in owner or place(owner[n], tried):
                    owner[n] = i
                    return True
        return False
    return sum(place(i, set()) for i in range(len(results)))


def unresolved_rows(s, rows, table, per, merge):
    """The rows whose unnamed cases the slice's own count table does not show
    to have passed: it has more results that are not Pass (failed, notsup,
    other, no result, or never begun) than the slice names, or it has no count
    for the row. [] for a slice without a count table. Results are compared,
    not names: the candidates of one CRC group are all in cases.tsv but stand
    for one result. The table also counts the cases a row's filter selects
    outside the mustpass list; such a result is accounted for only when the
    table names it (a name outside the list, or a crc: word that is no list
    case of the row). One it only counts cannot be told from a list case's, so
    its row is unresolved."""
    path = os.path.join(s.path, "results.tsv")
    if not os.path.exists(path):
        return []
    with open(path, encoding="utf-8", errors="replace") as f:
        if not f.readline().startswith(COUNT_TABLE_HEAD):
            return []
    tallies = {row[0]: row[2] for row in merge.read_rows(path)
               if 0 <= row[0] < len(table) and row[1] == table[row[0]]}
    cells = counted_cells(path, merge)
    out = []
    for r in rows:
        tally = tallies.get(r - 1)
        if tally is None:
            out.append(r)
            continue
        names, results = set(per[r - 1]), cells.get(r - 1, [])
        crcs = {"crc:%04x" % binascii.crc_hqx(c.encode(), 0xffff) for c in names}  # as deqp_snvs.c's crc16_name

        def outside(n):
            return n not in names and n not in crcs and not n.startswith("PAGE")
        # a result is accounted for by a case cases.tsv names, or by a name outside the list
        named = told_apart([[n for n in g if n in s.cases or outside(n)] for g in results])
        in_cell = {n for g in results for n in g}
        named += sum(1 for c in names if c in s.cases and c not in in_cell)  # from a per-case source
        # every list case and every result outside the list is one result; what did not pass is the rest
        begun, passed = max(tally[0], sum(tally[1:])), tally[1]
        due = len(names) + sum(1 for g in results if any(outside(n) for n in g))
        if max(begun, due) - passed > named:
            out.append(r)
    return out


def read_over_scope(s, cache):
    """A listed=notpass slice of the i.MX8MP count table names every not-pass
    case of the rows it ran, and its scope= names those rows. So over those
    rows it is a whole result: a case of them it does not name passed at its
    commit. Its cases become the named ones plus Pass for the rest of the
    rows' list cases, or UNRESOLVED for those of a row whose count table says
    that it does not name every not-pass case (unresolved_rows). -> None, or
    the problem that stops it (a row outside the tree, a named case outside
    the rows)."""
    sr = scope_rows(s.k.get("scope"))
    if sr is None or s.over is not None:
        return None
    tree, rows = sr
    mustpass = next(m for t, m in IMX8MP_TREES.values() if t == os.path.basename(tree))
    if tree not in cache:
        merge = load_module("imx8mp-gles3-merge.py", "imx8mp_gles3_merge")
        table = merge.load_table(os.path.join(ROOT, tree))
        cache[tree] = (table, merge.entry_cases(table, os.path.join(HERE, mustpass)), merge)
    table, per, merge = cache[tree]
    n = len(table)
    bad = [r for r in rows if not 1 <= r <= n]
    if bad:
        return "%s: scope= names row %d, %s has rows 1-%d" % (s.name, bad[0], tree, n)
    names = set()
    for r in rows:
        names.update(per[r - 1])
    out = sorted(c for c in s.cases if c not in names)
    if out:
        return ("%s: scope= names rows %s of %s, but cases.tsv names %s outside them: its scope is not the rows "
                "it ran" % (s.name, ",".join(map(str, rows)), tree, out[0]))
    s.unresolved = unresolved_rows(s, rows, table, per, merge)
    cases = {c: ("Pass", "-", "") for c in names}
    for r in s.unresolved:
        cases.update((c, (UNRESOLVED, "-", "")) for c in per[r - 1])
    cases.update(s.cases)
    s.cases, s.over = cases, (tree, rows)
    return None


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


@functools.lru_cache(maxsize=None)
def is_ancestor(a, b):
    """whether commit a is an ancestor of commit b; False when git cannot say"""
    try:
        return subprocess.run(["git", "-C", HERE, "merge-base", "--is-ancestor", a, b],
                              capture_output=True).returncode == 0
    except OSError:
        return False


def comes_after(after, name, other):
    """whether `after` already puts name after other, directly or through others"""
    seen, todo = set(), [name]
    while todo:
        for n in after[todo.pop()]:
            if n == other:
                return True
            if n not in seen:
                seen.add(n)
                todo.append(n)
    return False


def ordered(slices, times):
    """oldest first: commit time, date, name; `replaces` puts a slice after
    the slices it names, and of two commits with one commit time the
    descendant's slices come after the ancestor's (unless `replaces` says
    otherwise)"""
    key = {s.name: (times.get(s.commit, 0), s.date, s.name) for s in slices}
    by = {s.name: s for s in slices}
    after = {s.name: set() for s in slices}  # name -> names that must come before it
    for s in slices:
        for r in s.replaces:
            if r in by:
                after[s.name].add(r)
    # git's commit time is in whole seconds: commits landed together share one
    same = {}  # time -> commit -> names
    for s in slices:
        if s.commit in times:
            same.setdefault(times[s.commit], {}).setdefault(s.commit, []).append(s.name)
    for commits in same.values():
        for a, b in itertools.permutations(sorted(commits), 2):
            if is_ancestor(a, b):
                for old in commits[a]:
                    for new in commits[b]:
                        if not comes_after(after, old, new):
                            after[new].add(old)
    out, done = [], set()
    while len(out) < len(slices):
        ready = [n for n in by if n not in done and after[n] <= done]
        if not ready:
            die("replaces= forms a cycle among %s" % ", ".join(sorted(set(by) - done)), 1)
        n = min(ready, key=lambda x: key[x])
        out.append(by[n])
        done.add(n)
    return out


GLTEST_NAMED = re.compile(r"^(gl_test\.\d+)\.[^ ]*")


def current(slices, times):
    """{case: (status, value, detail, slice)} newest slice wins. A gl_test
    case is one key, gl_test.<N>: a slice that read it from a named line
    (gl_test.<N>.<name>) and one that read it from an unnamed end record
    (gl_test.<N>) are the same case here; cases.tsv keeps the names."""
    state = {}
    for s in ordered(slices, times):
        for case, (st, val, det) in s.cases.items():
            state[GLTEST_NAMED.sub(r"\1", case)] = (st, val, det, s)
    return state


def listed_as(s):
    """how a slice is read: a listed=notpass slice read over its scope's rows
    lists every case of them (read_over_scope)"""
    return "all" if s.over is not None else s.listed


COMMIT_PREFIX = re.compile(r"[0-9a-f]{8,40}")


def commit_prefixes(text):
    """--commit's words, None without the option; exit 2 if one is not a sha prefix"""
    if text is None:
        return None
    words = text.split(",")
    if not all(COMMIT_PREFIX.fullmatch(w) for w in words):
        die("--commit %r: SHA[,SHA...], lower-case hex, 8 to 40 digits each" % text)
    return tuple(words)


def of_commits(slices, prefixes, boards, set_, variant):
    """the slices of the --commit prefixes (all of them for None); exit 1 if a
    prefix matches no slice with cases of the board(s), set and variant (None:
    any), which would read as an empty result"""
    if prefixes is None:
        return slices
    sel = [s for s in slices if s.commit.startswith(prefixes)]
    for p in prefixes:
        if not any(s.commit.startswith(p) and s.k["result"] == "cases" and (not boards or s.board in boards)
                   and (not set_ or s.set == set_) and (variant is None or s.variant == variant) for s in sel):
            asked = [w for w in ("board=" + ",".join(sorted(boards)) if boards else "",
                                 "set=" + set_ if set_ else "",
                                 "variant=" + variant if variant else "the default build" if variant == "" else "") if w]
            die("--commit %s: no slice with cases of that commit%s" % (p, " for " + ", ".join(asked) if asked else ""), 1)
    return sel


def groups(slices, boards, set_, variant, times):
    """{(boards, set, variant, listed): [slice]}. Slices that list every case
    and slices that list only their not-pass cases read as one state when no
    listed=notpass slice is newer than a listed=all one (an older not-pass
    case a newer run passed is then replaced by its Pass); listed is `all`,
    `notpass` or `mixed`. A listed=notpass slice of the i.MX8MP count table
    whose scope= names the tree rows it ran is read over those rows as a
    whole result (read_over_scope: the cases of them it does not name
    passed, or are UNRESOLVED), so it may be newer than a listed=all slice. Any other
    listed=notpass slice newer than a listed=all one could hide a Pass, so
    such a group is refused (exit 1)."""
    sel = [s for s in slices if s.k["result"] == "cases"
           and (not boards or s.board in boards) and (not set_ or s.set == set_)
           and (variant is None or s.variant == variant)]
    cache = {}
    for s in sel:
        if s.listed == "notpass":
            p = read_over_scope(s, cache)
            if p:
                die(p, 1)
    merged = ",".join(sorted(boards)) if boards and len(boards) > 1 else None
    g = {}
    for s in sel:
        g.setdefault((merged or s.board, s.set, s.variant), []).append(s)
    out = {}
    for key, ss in g.items():
        kinds = {listed_as(s) for s in ss}
        listed = kinds.pop() if len(kinds) == 1 else "mixed"
        if listed == "mixed":
            seen_all = None
            for s in ordered(ss, times):
                if listed_as(s) == "all":
                    seen_all = s
                elif seen_all is not None:
                    die("%s (listed=notpass) is newer than %s (listed=all): the cases it passed are not "
                        "named, so the two cannot be read as one state (its scope= names no rows of a "
                        "count-table tree, %s, that would name them)"
                        % (s.name, seen_all.name, ", ".join(sorted(t for t, _ in IMX8MP_TREES.values()))), 1)
        out[key + (listed,)] = ss
    return out


def fmt(n):
    return "{:,}".format(n)


def read_mustpass(path):
    return {l.strip() for l in open(path, encoding="utf-8") if l.strip() and not l.startswith("#")}


def build_features(s):
    """the words of features= in the lib= line of the slice's meta.txt"""
    try:
        with open(os.path.join(s.path, "meta.txt"), encoding="utf-8", errors="replace") as f:
            lines = f.read().splitlines()
    except OSError:
        return set()
    for l in lines:
        if l.startswith("lib="):
            for w in l.split(","):
                if w.startswith("features="):
                    return set(w[len("features="):].split("+"))
    return set()


def superseded(g, times, mp):
    """{default group key: (variant group key, [slices giving its cases])} of
    the SUPERSEDABLE variant groups whose every case a later default slice
    built with the feature has a result for (the module docstring, state)"""
    variant, feature = SUPERSEDABLE
    out = {}
    for key, ss in g.items():
        bnames, set_, v, listed = key
        base = next((k for k in g if k[:3] == (bnames, set_, "")), None)
        # a group that does not list every case has cases nothing here can name
        if v != variant or listed != "all" or base is None:
            continue
        rank = {s.name: i for i, s in enumerate(ordered(ss + g[base], times))}
        has = {s.name for s in g[base] if feature in build_features(s)}
        new = current(g[base], times)
        old = {c: s for c, (_, _, _, s) in current(ss, times).items() if mp is None or c in mp}

        def covered(case, s):
            if case not in new:
                return False
            st, _, _, d = new[case]
            return (st not in ("NoResult", UNRESOLVED) and d.name in has and d.board == s.board
                    and rank[d.name] > rank[s.name])

        if old and all(covered(c, s) for c, s in old.items()):
            out[base] = (key, sorted(set(old.values()), key=lambda s: rank[s.name]))
    return out


def cmd_state(a):
    prefixes = commit_prefixes(a.commit)
    boards = set(a.board.split(",")) if a.board else None
    slices = of_commits(load(a.log), prefixes, boards, a.set, a.variant)
    times = commit_times({s.commit for s in slices})
    mp = read_mustpass(a.mustpass) if a.mustpass else None
    want = set(a.cases.split(",")) if a.cases else None
    if want and "Unnamed" in want and mp is None:
        print("slices.py state: --cases Unnamed needs --mustpass", file=sys.stderr)
        return 1
    g = groups(slices, boards, a.set, a.variant, times)
    # with --cases stdout is the table alone: every other line of the view goes to stderr
    say = functools.partial(print, file=sys.stdout if a.cases is None else sys.stderr)
    if not g:
        say("no slice with cases matches")
        return 0
    gone = superseded(g, times, mp) if a.variant is None else {}
    hidden = {v for v, _ in gone.values()}
    for key in sorted(k for k in g if k not in hidden):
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
                                         {"notpass": " (not-pass cases only: the record does not name its Pass cases)",
                                          "mixed": " (some slices name only their not-pass cases)"}.get(listed, ""),
                                         fmt(len(state)))
        if mp is not None:
            head += " of %s in the list, %s %s" % (fmt(len(mp)), fmt(len(mp) - len(state)),
                                                   "with no result" if listed == "all" else
                                                   "not named (Pass, or no result)")
        say(head)
        say("  " + ", ".join("%s %s" % (st, fmt(counts[st])) for st in STATUSES + (UNRESOLVED,)
                               if st in counts))
        say("  commits: " + ", ".join("%s (%s cases)" % (c[:8], fmt(n)) for c, n in
                                        sorted(commits.items(), key=lambda x: -times.get(x[0], 0))))
        old = {}
        for s in ss:
            if s.commit not in commits:
                old.setdefault(s.commit, []).append(s)
        if old:
            say("  earlier runs: " + ", ".join(
                "%s (%s, %d slice%s)" % (c[:8], v[0] if v[0] == v[-1] else "%s .. %s" % (v[0], v[-1]), len(x),
                                         "" if len(x) == 1 else "s")
                for c, x in sorted(old.items(), key=lambda i: -times.get(i[0], 0))
                for v in [sorted(s.date for s in x)]))
        say("  run: %s .. %s; slices giving a case: %d of %d" % (dates[0], dates[-1], len(used), len(ss))
              if dates else "  no case")
        for name in sorted(used):
            say("    %s (%s)" % (name, fmt(used[name])))
        for s in sorted((s for s in ss if s.over is not None and s.name in used), key=lambda x: x.name):
            say("  %s names only its not-pass cases (listed=notpass); its scope= is rows %s of %s, so a case of "
                  "those rows it does not name passed at %s%s. It is the newest result of those cases, so the state "
                  "takes them from it, at its commit, not from an older slice of them."
                  % (s.name, ",".join(map(str, s.over[1])), s.over[0], s.commit[:8],
                     ", except in rows %s" % ",".join(map(str, s.unresolved)) if s.unresolved else ""))
            if s.unresolved:
                say("  %s: the cases of rows %s it does not name are Unresolved, not Pass: its results.tsv counts more "
                      "not-pass results in each of them than cases.tsv names (or has no count for the row)."
                      % (s.name, ",".join(map(str, s.unresolved))))
        if key in gone:
            vkey, vslices = gone[key]
            say("  superseded variant=%s, not a current state: %s"
                  % (vkey[2], ", ".join("%s in %s" % (s.commit[:8], s.name) for s in vslices)))
        if a.cases is not None:
            if want and "Unnamed" in want and mp is not None:
                # a row that aborted wrote no slice: its cases are in no cases.tsv
                for case in sorted(mp - set(state)):
                    print("  Unnamed\t%s\t-\t-" % case)
            for case in sorted(state):
                st, val, det, s = state[case]
                if want and st not in want:
                    continue
                print("  %s\t%s\t%s\t%s\t%s%s" % (st, case, s.commit[:8], s.name,
                                                  "" if val == "-" else val + "\t", det))
            # before the next group's summary: a reader of 2>&1 sees the lines in the view's order
            sys.stdout.flush()
    return 0


RULE_FILE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9_.-]*\.txt$")


def read_rules(path):
    """[(family, [globs], regex or None, fixing commit, where, variant, commits)]: a
    directory of family files (one glob a rule) or one ordered rule file.
    variant is "" (the rule applies to every variant) or the one it names;
    commits is () (every commit) or the sha prefixes the rule is scoped to"""
    if os.path.isdir(path):
        return read_rule_dir(path)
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
        rules.append((f[0], [g for g in f[1].split(",") if g], rx, f[3] if len(f) > 3 else "",
                      "%s:%d" % (os.path.relpath(path), n), "", ()))
    return rules


def read_rule_dir(path):
    rules = []
    names = sorted(os.listdir(path))
    for name in names:
        if not RULE_FILE.match(name) or not os.path.isfile(os.path.join(path, name)):
            die("%s: %s is not a family file <family>.txt" % (path, name))
    if not names:
        die("%s: no family file" % path)
    for name in names:
        fam, fpath, n_rules, variant = name[:-4], os.path.join(path, name), 0, ""
        commits = ()
        for n, l in enumerate(open(fpath, encoding="utf-8"), 1):
            l = l.rstrip("\n")
            if not l.strip() or l.startswith("#"):
                continue
            if l.startswith("@commit "):  # `@commit <sha8>...`: the rules after it apply to slices of those commits only
                words = l.split()[1:]
                if words == ["-"]:
                    commits = ()
                elif words and all(re.match(r"^[0-9a-f]{8,40}$", w) for w in words):
                    commits = tuple(words)
                else:
                    die("%s line %d: @commit <sha8>... (hex, 8 to 40 digits) or @commit -" % (fpath, n))
                continue
            if l.startswith("@"):  # `@variant <word>`: the rules after it apply to that slice variant only
                variant = l[len("@variant "):] if l.startswith("@variant ") else ""
                if not WORD.match(variant):
                    die("%s line %d: @variant <word>" % (fpath, n))
                continue
            f = l.split("\t")
            if len(f) > 2 or not f[0] or f[0] != f[0].strip() or "," in f[0] or (len(f) == 2 and not f[1]):
                die("%s line %d: <case glob> [TAB <message regex>], one glob a line" % (fpath, n))
            try:
                rx = re.compile(f[1]) if len(f) == 2 else None
            except re.error as e:
                die("%s line %d: %s" % (fpath, n, e))
            rules.append((fam, [f[0]], rx, "", "%s:%d" % (os.path.relpath(fpath), n), variant, commits))
            n_rules += 1
        if not n_rules:
            die("%s: no rule" % fpath)
    return rules


REFUSALS_HEADER = "case\trefusal"


def slice_refusals(s, cache):
    """{case: refusal text} of a slice's refusals.tsv (the Mali runner's: a
    header line, then `case refusal`, tools/cts/log/README.md), {} without one"""
    if s.path not in cache:
        p, out = os.path.join(s.path, "refusals.tsv"), {}
        if os.path.exists(p):
            rows = open(p, encoding="utf-8", errors="replace").read().splitlines()
            if not rows or rows[0] != REFUSALS_HEADER:
                die("%s: the first line is not %r" % (p, REFUSALS_HEADER), 1)
            for l in rows[1:]:
                f = l.split("\t", 1)
                if len(f) == 2 and f[0] and f[0] not in out:
                    out[f[0]] = one_line(f[1])
        cache[s.path] = out
    return cache[s.path]


def rule_matches(rule, case, detail):
    _, globs, rx, _, _, _, _ = rule
    return any(fnmatch.fnmatchcase(case, x) for x in globs) and (rx is None or rx.search(detail) is not None)


def cmd_families(a):
    prefixes = commit_prefixes(a.commit)
    boards = set(a.board.split(","))
    slices = of_commits(load(a.log), prefixes, boards, a.set, a.variant or "")
    one_family = os.path.isdir(a.rules)  # the directory form: each case in exactly one family
    rules = read_rules(a.rules)
    times = commit_times({s.commit for s in slices})
    g = groups(slices, boards, a.set, a.variant or "", times)
    mp = read_mustpass(a.mustpass) if a.mustpass else None
    if not g:
        print("no slice with cases matches")
        return 0
    refused, used, unnamed, refusals = [], set(), [], {}
    for key in sorted(g):
        state = current(g[key], times)
        if mp is not None:
            state = {c: v for c, v in state.items() if c in mp}
        fam, listed, unresolved = {}, [], 0
        for case in sorted(state):
            st, _, det, s = state[case]
            if st == "Pass":
                continue
            if st == UNRESOLVED:
                unresolved += 1
                continue
            # the library's own refusal, when the slice's refusals.tsv names
            # the case, is the text a rule's regex reads: dEQP's message only
            # says the shader failed to compile
            text = slice_refusals(s, refusals).get(case, det)
            hits = [r for r in rules if r[5] in ("", key[2])
                    and (not r[6] or any(s.commit.startswith(c) for c in r[6])) and rule_matches(r, case, text)]
            if one_family:
                used.update(r[4] for r in hits)
                names = sorted({r[0] for r in hits})
                if len(names) > 1:
                    refused.append("%s: in %d families (%s)" % (case, len(names), ", ".join(r[4] for r in hits)))
                    fid = "overlap"
                elif names:
                    fid = names[0]
                else:
                    unnamed.append("%s %s (message %r)" % (st, case, det))
                    fid = "unclassified"
            else:
                fid = hits[0][0] if hits else "unclassified"
            fam.setdefault(fid, []).append((case, st, s))
            listed.append((st, case, det, fid))
        note = ("%s %s%s: %s Unresolved cases are in no family: their slice counts not-pass results it does not name"
                % (key[0], key[1], " variant=" + key[2] if key[2] else "", fmt(unresolved)))
        if a.tsv:
            if unresolved:
                print("families: " + note, file=sys.stderr)
            for row in listed:
                print("\t".join(row))
            continue
        print("%s %s%s: %s not-pass cases in %d families (rules %s)" % (
            key[0], key[1], " variant=" + key[2] if key[2] else "",
            fmt(sum(len(v) for v in fam.values())), len(fam), os.path.relpath(a.rules)))
        if unresolved:
            print(note)
        fixed = {r[0]: r[3] for r in rules if r[3]}
        order = sorted(fam) if one_family else [r[0] for r in rules] + ["unclassified"]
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
    if one_family:
        if not a.tsv:
            for u in unnamed:
                print("no family names: %s" % u)
            for r in rules:
                if r[4] not in used:
                    print("rule matches no not-pass case: %s" % r[4])
        for r in refused:
            print("families: " + r, file=sys.stderr)
        if refused:
            print("families: %d case(s) in more than one family of %s"
                  % (len(refused), os.path.relpath(a.rules)), file=sys.stderr)
            return 1
    return 0


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    p = sub.add_parser("check")
    p.add_argument("dirs", nargs="+")
    p = sub.add_parser("cases")
    p.add_argument("dir")
    p.add_argument("--stdout", action="store_true")
    p.add_argument("--mustpass")
    for name in ("state", "families"):
        p = sub.add_parser(name)
        p.add_argument("--log", default=LOG)
        p.add_argument("--board", required=name == "families")
        p.add_argument("--set", required=name == "families")
        p.add_argument("--variant")
        p.add_argument("--mustpass")
        p.add_argument("--commit")
        if name == "state":
            p.add_argument("--cases", nargs="?", const="")
        else:
            p.add_argument("--rules", required=True)
            out = p.add_mutually_exclusive_group()
            out.add_argument("--cases", action="store_true")
            out.add_argument("--tsv", action="store_true")
    a = ap.parse_args()
    if a.cmd == "check":
        return cmd_check(a.dirs)
    if a.cmd == "cases":
        return cmd_cases(a.dir, a.stdout, a.mustpass)
    if a.cmd == "state":
        return cmd_state(a)
    return cmd_families(a)


if __name__ == "__main__":
    sys.exit(main())
