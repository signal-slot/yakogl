#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Stage 1's five fields of a whole dEQP-GLES2 tree record, as one verdict.

    tools/cts/es2-tree-gate.py [--accepted FILE] [--accepted-for BOARD] [--mustpass FILE]
                              [--table FILE] [--board x2] RECORD_DIR

RECORD_DIR is a tree record as tools/cts/board-stage.sh <board> deqp writes it
(records/<board>/deqp-<sha8>/): tree.txt (one row per image or table entry:
name, image, selector, filter), one run directory per row
(<YYYYMMDD>-<HHMM>-<name>-<sha8>/ with console.txt, or console.ts), and, for
the i.MX8MP's selector form after `tools/board.sh imx8mp tally`, results.tsv.
The i.MX8MP (imx8mp-full-tree.txt, one image, rows picked by a selector) and
the Raspberry Pi 4 (pi4-full-tree.txt, one image per row) are read the same
way: from the consoles' "deqp: <Status> <case>" lines through
tools/cts/deqp-uart-tally.py (scan, read_log; not parsed again here), and from
results.tsv where the consoles of a row are absent.

It prints

    Fail N                  cases that ended Fail
    NoResult N              mustpass cases (--mustpass, default
                            tools/cts/gles2-mustpass.txt) without a result line,
                            or the images' own "without" count if larger
    crashes N               Crash, Timeout, InternalError, ResourceError cases,
                            and runs dEQP ended with die() ("deqp: fatal:")
    NotSupported N
    NotSupported names: all in es2-accepted.txt
                        (or: not in es2-accepted.txt: <names>)

and last "stage1: PASS" or "stage1: FAIL (<reasons>)". Stage 1 holds when Fail,
NoResult and crashes are 0, every row finished (a summary line, not a session
dEQP ended early, no lost lines, no fatal), every NotSupported case is in the accepted list, and every entry of
that list is NotSupported (exactly the agreed set). Names of
NotSupported cases come from consoles only; a record without them cannot pass.

The accepted list is tools/cts/es2-accepted.txt. --accepted-for BOARD takes the
lists BOARD_LISTS gives that board: for the Vivante boards (imx8mp, x2, imx8mn,
stm32mp257f-dk) es2-accepted-vivante.txt is added, the cases only that GPU
answers NotSupported; any other board, and a call that names none, gets the
common list alone. --accepted FILE replaces the lists, additions included.
The gate judges new trees: a Vivante record made before 52bd0815b passed the
cases of the addition, so it now fails the exact-set rule with a Vivante board
named. There is no commit switch.

Exit status: 0 PASS, 1 FAIL, 2 the record is unreadable.

--board x2 judges the Armadillo-X2's own whole tree, the support gate's
condition 2 (issue #23138): RECORD_DIR is records/x2/<YYYYMMDD-HHMM>-deqp-gles2-<sha8>/
as `tools/board.sh x2 tree tools/cts/imx8mp-full-tree.txt` writes it with
BOARD_BOOT=uboot-mmc (Atmark's U-Boot starts the image from the eMMC). On top
of stage 1 (--table defaults to tools/cts/imx8mp-full-tree.txt, 29 entries) it
needs every table entry to have a run directory whose INDEX.txt verdict line
("verdict: board.sh x2 <name> ... boot=<form> ...") names boot=uboot-mmc, and
every entry's image to come from one commit, the record's <sha8> (the image's
YAKOGL_SAMPLE_TREE in meta.txt image_build or INDEX.txt, else the console's
"sample: build tree=" line; a -dirty tree is no row). A tree with a kexec-dev
run (tools/board.sh x2's default boot) is refused with exit 2: a development
run, not a row. After the stage 1 line it prints the line the RESULTS row cites,

    x2-own: PASS records/x2/<dir>/ boot=uboot-mmc commit=<sha8> entries 29/29 Fail 0 NotSupported N

or "x2-own: FAIL (<reasons>)". --board x2 also takes the x2's accepted lists.
The i.MX 8M Nano EVK (imx8mn, GC7000UL rev 0x6203) needs no board form: its
tree record is read with --accepted-for imx8mn (the common list and the Vivante
addition; the plain call does not accept the latter).
Without --board x2 none of the x2-own conditions apply (the
tally of tools/board.sh x2, kexec-dev trees included, is judged by stage 1
alone).
"""
import argparse
import fnmatch
import importlib.util
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
CRASH = ("Crash", "Timeout", "InternalError", "ResourceError")
RUN_DIR = re.compile(r"^[0-9]{8}-[0-9]{4}-(.+)-([0-9a-f]{8}|probe)$")
X2_BOOT = "uboot-mmc"  # the only boot form an X2 row comes from; kexec-dev is development (common-row.py the same)
X2_REC = re.compile(r"^[0-9]{8}-[0-9]{4}-deqp-gles2-([0-9a-f]{8})$")
X2_TABLE = os.path.join(HERE, "imx8mp-full-tree.txt")
# the one place that maps a board (tools/board.sh's name) to its accepted lists
COMMON_LISTS = ("es2-accepted.txt",)
VIVANTE_LISTS = COMMON_LISTS + ("es2-accepted-vivante.txt",)
BOARD_LISTS = {b: VIVANTE_LISTS for b in ("imx8mp", "x2", "imx8mn", "stm32mp257f-dk")}


class Unreadable(Exception):
    pass


class Refused(Exception):
    """a record that can never be the X2's row (a kexec-dev tree); exit 2"""


def load_tally():
    spec = importlib.util.spec_from_file_location("deqp_uart_tally", os.path.join(HERE, "deqp-uart-tally.py"))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def names_of(path, what):
    """non-comment first words of a list file (es2-accepted.txt, gles2-mustpass.txt)"""
    try:
        with open(path, encoding="utf-8") as f:
            out = [l.split("#", 1)[0].strip() for l in f]
    except (OSError, UnicodeDecodeError) as e:
        raise Unreadable("cannot read %s %s: %s" % (what, path, e))
    return [l for l in out if l]


def tree_rows(rec):
    """[(name, selector)] of tree.txt, or None when the record has none"""
    p = os.path.join(rec, "tree.txt")
    if not os.path.isfile(p):
        return None
    rows = []
    with open(p, encoding="utf-8", errors="replace") as f:
        for l in f:
            c = l.rstrip("\n").split("\t")
            if c[0].strip() and not c[0].startswith("#"):
                rows.append((c[0], c[2] if len(c) > 2 else "-"))
    return rows


def console_of(d):
    for n in ("console.txt", "console.ts"):
        if os.path.isfile(os.path.join(d, n)):
            return os.path.join(d, n)
    return None


def run_dirs(rec, name=None):
    out = []
    for e in sorted(os.listdir(rec)):
        m = RUN_DIR.match(e)
        if m and os.path.isdir(os.path.join(rec, e)) and (name is None or m.group(1) == name):
            out.append(os.path.join(rec, e))
    return out


def tsv_rows(rec):
    """{selector: (begun, pass, fail, notsup, other, noresult)} of results.tsv ('-' is None), or None"""
    p = os.path.join(rec, "results.tsv")
    if not os.path.isfile(p):
        return None
    rows = {}
    with open(p, encoding="utf-8", errors="replace") as f:
        for l in f:
            if l.startswith("#") or not l.strip():
                continue
            c = l.rstrip("\n").split("\t")
            if len(c) < 8:
                raise Unreadable("results.tsv: a row with %d columns" % len(c))
            try:
                rows[c[0]] = None if c[2] == "-" else tuple(0 if x == "-" else int(x) for x in c[2:8])
            except ValueError:
                raise Unreadable("results.tsv: a count that is not a number in row %s" % c[0])
    return rows


def pick_run(tally, dirs):
    """(dir, console, verdict, scan) of a row's best run: the latest whose log is complete, else the latest"""
    best = None
    for d in dirs:
        c = console_of(d)
        if not c:
            continue
        with open(c, "rb") as f:
            text = f.read().decode("utf-8", "replace")
        verdict = tally.read_log(text)[0]
        cur = (d, c, verdict, tally.scan(text))
        if verdict is None:
            best = cur
        elif best is None or best[2] is not None:
            best = cur
    return best


def gate(rec, accepted, listed, mustpass, table_rows, tally):
    rows = tree_rows(rec)
    tsv = tsv_rows(rec)
    got, fatal_rows = {}, 0
    reasons, notes = [], []
    without = 0
    ns_blind = False  # NotSupported cases whose names no console gave
    tsv_ns = tsv_fail = tsv_other = tsv_nr = 0
    if rows is None:
        # no tree.txt: every run directory is a row
        dirs = run_dirs(rec)
        if not dirs and tsv is None:
            raise Unreadable("%s: no tree.txt, no run directories, no results.tsv" % rec)
        rows = [(RUN_DIR.match(os.path.basename(d)).group(1), "-") for d in dirs]
    if not rows:
        raise Unreadable("%s: tree.txt has no rows" % rec)
    if table_rows is not None and len(rows) != table_rows:
        reasons.append("%d rows in tree.txt, the table has %d" % (len(rows), table_rows))
    bad, nocon = [], []
    for name, sel in rows:
        run = pick_run(tally, run_dirs(rec, name))
        if run is None:
            t = tsv.get(sel) if tsv is not None else None
            if t is None:
                nocon.append(name)
                continue
            # a row with results.tsv numbers but no console: counts only, no names
            _, _, f, n, o, nr = t
            tsv_fail += f
            tsv_ns += n
            tsv_other += o
            tsv_nr += nr
            ns_blind |= n > 0
            notes.append("row %s: results.tsv only (no console)" % name)
            continue
        _, c, verdict, r = run
        got.update(r["got"])
        if r["summary"]:
            without += r["summary"][2]
        if verdict:
            bad.append("%s %s" % (name, verdict.split(":")[0]))
            if verdict.startswith("FATAL"):
                fatal_rows += 1
        elif r["loss"]:
            bad.append("%s INCOMPLETE" % name)
        if tsv is not None and tsv.get(sel) is not None and verdict is None:
            t = tsv[sel]
            mine = (sum(1 for s in r["got"].values() if s == "Fail"),
                    sum(1 for s in r["got"].values() if s == "NotSupported"))
            if (t[2], t[3]) != mine:
                reasons.append("row %s: results.tsv says Fail %d NotSupported %d, the console %d and %d"
                               % (name, t[2], t[3], mine[0], mine[1]))
    if nocon:
        reasons.append("%d row(s) without a console or results.tsv numbers: %s" % (len(nocon), ", ".join(nocon[:6])))
    if bad:
        reasons.append("row(s) not finished: " + ", ".join(bad[:6]))

    fails = sorted(c for c, s in got.items() if s == "Fail")
    crashes = sorted(c for c, s in got.items() if s in CRASH)
    nsn = sorted(c for c, s in got.items() if s == "NotSupported")
    n_fail = len(fails) + tsv_fail
    n_crash = len(crashes) + fatal_rows + tsv_other
    n_ns = len(nsn) + tsv_ns
    n_nr = without + tsv_nr
    if mustpass:
        n_nr = max(n_nr, len(set(mustpass) - set(got)) if got else len(mustpass))
    unacc = [c for c in nsn if not any(fnmatch.fnmatchcase(c, p) for p in accepted)]
    absent = [p for p in accepted if not any(fnmatch.fnmatchcase(c, p) for c in nsn)]

    info = ["record: %s rows (%s)" % (len(rows), "selector form with results.tsv" if tsv is not None else "console form")]
    info += notes
    out = list(info)
    out.append("Fail %d" % n_fail)
    out += ["  Fail: %s" % c for c in fails[:20]]
    out.append("NoResult %d" % n_nr)
    out.append("crashes %d" % n_crash)
    out += ["  %s: %s" % (got[c], c) for c in crashes[:20]]
    out.append("NotSupported %d" % n_ns)
    if unacc:
        out.append("NotSupported names: not in %s: %s" % (listed, ", ".join(unacc)))
    elif ns_blind:
        out.append("NotSupported names: not checkable (results.tsv numbers without a console)")
    else:
        out.append("NotSupported names: all in %s" % listed)
    if n_fail:
        reasons.append("Fail %d" % n_fail)
    if n_nr:
        reasons.append("NoResult %d" % n_nr)
    if n_crash:
        reasons.append("crashes %d" % n_crash)
    if unacc:
        reasons.append("%d NotSupported not accepted" % len(unacc))
    if ns_blind:
        reasons.append("NotSupported names not checkable")
    if absent and not ns_blind and not nocon and not bad:
        reasons.append("%d accepted name(s) not NotSupported (%s)" % (len(absent), ", ".join(absent[:3])))
    out.append("stage1: PASS" if not reasons else "stage1: FAIL (%s)" % "; ".join(reasons))
    return out, not reasons


def read(path):
    try:
        with open(path, encoding="utf-8", errors="replace") as f:
            return f.read(1 << 20)
    except OSError:
        return ""


def run_facts(d):
    """(verdict line or None, boot or None, commit or None, dirty) of one run directory"""
    idx = read(os.path.join(d, "INDEX.txt"))
    meta = read(os.path.join(d, "meta.txt"))
    m = re.search(r"^verdict: (board\.sh .*)$", idx, re.M)
    line = m.group(1) if m else None
    b = re.search(r"\bboot=(\S+)", line) if line else None
    boot = b.group(1) if b else None
    commit, dirty = None, False
    con = console_of(d)
    for t, rx in ((meta, r"YAKOGL_SAMPLE_TREE=([0-9a-f]{7,40})(-dirty)?"),
                  (idx, r"YAKOGL_SAMPLE_TREE=([0-9a-f]{7,40})(-dirty)?"),
                  (read(con) if con else "", r": build tree=([0-9a-f]{7,40})(-dirty)?")):
        c = re.search(rx, t)
        if c:
            commit, dirty = c.group(1)[:8], bool(c.group(2))
            break
    return line, boot, commit, dirty


def x2_own(rec, rows, tally):
    """the X2's own-tree conditions: (reasons, cite, commit); raises Refused for a kexec-dev tree"""
    rec = os.path.abspath(rec.rstrip("/"))
    base, parent = os.path.basename(rec), os.path.basename(os.path.dirname(rec))
    m = X2_REC.match(base)
    if parent != "x2" or not m:
        raise Unreadable("%s: an X2 own tree is records/x2/<YYYYMMDD-HHMM>-deqp-gles2-<sha8>/" % rec)
    sha8, cite = m.group(1), "records/x2/%s/" % base
    reasons, dev, other, noline, commits, dirty, missing = [], [], [], [], {}, [], []
    for name, _ in rows:
        dirs = run_dirs(rec, name)
        if not dirs:
            missing.append(name)
            continue
        for d in dirs:
            line, boot, _, _ = run_facts(d)
            if line is None:
                continue
            if boot == "kexec-dev" or " DEV " in line:
                dev.append(name)
            elif boot != X2_BOOT:
                other.append("%s boot=%s" % (name, boot))
        run = pick_run(tally, dirs)
        d = run[0] if run else dirs[-1]
        line, _, commit, drt = run_facts(d)
        if line is None:
            noline.append(name)
        if drt:
            dirty.append(name)
        commits.setdefault(commit or "none", []).append(name)
    if dev:
        raise Refused("%s: development run, not a row: entr%s %s booted by kexec-dev; only boot=%s "
                      "(tools/board.sh x2 with BOARD_BOOT=%s) gives the Armadillo-X2's row"
                      % (cite, "y" if len(set(dev)) == 1 else "ies", ", ".join(sorted(set(dev))[:6]), X2_BOOT, X2_BOOT))
    if missing:
        reasons.append("%d entr%s missing: %s" % (len(missing), "y" if len(missing) == 1 else "ies", ", ".join(missing[:6])))
    if noline:
        reasons.append("no board.sh verdict line (INDEX.txt): %s" % ", ".join(noline[:6]))
    if other:
        reasons.append("not boot=%s: %s" % (X2_BOOT, ", ".join(other[:6])))
    if dirty:
        reasons.append("image from a -dirty tree: %s" % ", ".join(dirty[:6]))
    if len(commits) > 1 or (commits and next(iter(commits)) != sha8):
        reasons.append("not one image commit %s: %s" % (sha8, "; ".join(
            "%s %s" % (c, ",".join(n[:4]) + (",..." if len(n) > 4 else "")) for c, n in sorted(commits.items()))))
    return reasons, cite, sha8


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("record")
    ap.add_argument("--accepted", metavar="FILE", help="this list and no other, instead of the board's lists")
    ap.add_argument("--accepted-for", metavar="BOARD", help="the board the tree is from: its accepted lists "
                    "(a Vivante board adds es2-accepted-vivante.txt; --board x2 implies x2)")
    ap.add_argument("--mustpass", default=os.path.join(HERE, "gles2-mustpass.txt"))
    ap.add_argument("--table", help="the board's full-tree table (imx8mp-full-tree.txt, pi4-full-tree.txt): "
                    "the record must have one row per non-comment line (--board x2: imx8mp-full-tree.txt)")
    ap.add_argument("--board", choices=["x2"], help="x2: the Armadillo-X2's own tree (uboot-mmc, one commit, "
                    "every table entry); a kexec-dev tree is refused")
    a = ap.parse_args()
    if a.board == "x2" and not a.table:
        a.table = X2_TABLE
    try:
        if not os.path.isdir(a.record):
            raise Unreadable("%s is not a directory" % a.record)
        if a.accepted:
            accepted, listed = names_of(a.accepted, "--accepted"), "es2-accepted.txt"
        else:
            lists = BOARD_LISTS.get(a.board or a.accepted_for, COMMON_LISTS)
            accepted = [n for f in lists for n in names_of(os.path.join(HERE, f), "accepted list")]
            listed = " + ".join(lists)
        mustpass = names_of(a.mustpass, "--mustpass")
        table_rows = len(names_of(a.table, "--table")) if a.table else None
        tally = load_tally()
        x2 = None
        if a.board == "x2":
            rows = tree_rows(a.record)
            if not rows:
                raise Unreadable("%s: an X2 own tree needs its tree.txt" % a.record)
            x2 = x2_own(a.record, rows, tally)
        out, ok = gate(a.record, accepted, listed, mustpass, table_rows, tally)
        if x2 is not None:
            reasons, cite, sha8 = x2
            if not ok:
                reasons = reasons + ["stage 1 FAIL"]
            if reasons:
                out.append("x2-own: FAIL (%s)" % "; ".join(reasons))
            else:
                n_ns = next(l for l in out if l.startswith("NotSupported ")).split()[1]
                out.append("x2-own: PASS %s boot=%s commit=%s entries %d/%d Fail 0 NotSupported %s"
                           % (cite, X2_BOOT, sha8, len(rows), table_rows, n_ns))
            ok = ok and not reasons
    except (Unreadable, Refused, OSError) as e:
        print("es2-tree-gate.py: %s" % e, file=sys.stderr)
        return 2
    print("\n".join(out))
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
