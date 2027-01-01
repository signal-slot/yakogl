#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Compare the i.MX8MP ES 2.0 regression rows with the stage-1 baseline.

    python3 -I tools/cts/imx8mp-es2-regress.py [--baseline FILE] PATH...

PATH is a README.md (or any text file) or a directory (its README.md, else
its verdicts.txt, else its results.tsv). A *.tsv PATH is read in the baseline's
own shape. The text files carry the verdict lines tools/board.sh imx8mp prints
(docs/es3/board-recipe-imx8mp.md, "Expected verdict lines"):

    board.sh imx8mp e<NN> rc=<n> verdict=done ... resets=absent|0
        record=<w0>,<w1>,<w2>,<w3> back_after=<n>s ...

The line has no tally of its own; the DEQP record words do: w1 = passed (low
16 bits) and failed (high), w2 = not supported (low) and other (high), w3 low
16 bits = cases begun (as board.sh results_tsv derives them; a three-word
record has no w3 and no-result is then unknown, counted 0). Pages
(e<NN>-p<page>) are ignored; the last line of an entry wins.

board.sh prints the words bare (no field names), so the encoding is checked
before it is read; a record that does not fit stops the tool (exit 2, the
entry and the reason on stderr) instead of turning a regression into an
improvement or the reverse:
    - record= is absent, or three or four hex words; anything else is refused
    - w0 must be a record (magic 0x594b) of kind DEQP (8) or DEQP_CASES (9: two bits per case), and agree with the
      line's result=record:<KIND>; on a row that is not clean (the record may
      be a stale or breadcrumb one) a non-DEQP record is read as no result
    - passed+failed+notsup+other <= cases begun (w3) <= the entry's case
      total (the baseline's begun); without w3, the sum <= the case total
    - w1 or w2 with its halves swapped: the fixed reading differs from the
      baseline while the swapped one equals it (a swap keeps every sum, so
      only the baseline can give it away; a swap that also moved counts is
      not seen)

The baseline, tools/cts/log/2026-10-03-imx8mp-gles2-29460f96/results.tsv, holds per-entry
counts (begun passed failed notsup other noresult), so every entry is compared
on counts. Per entry:
    same     the same passed and the same failed+other+noresult
    better   more passed or fewer bad cases, none worse
    WORSE    fewer passed or more failed/other/noresult, or the row is not
             clean (rc != 0, verdict other than done, resets present)
    missing  no verdict line (or no usable record) for the entry
Refused on purpose: the GC7000UL answers some cases NotSupported, and the
repository names them (the accepted lists es2-tree-gate.py gives the
Vivante boards: es2-accepted.txt and es2-accepted-vivante.txt). When PATH is
a directory with a cases.tsv, its case names are tied to the entries by the
filters of tools/cts/imx8mp-full-tree.txt, and an entry is then WORSE if
    - its passes drop by more than the number of its listed cases that are
      NotSupported in this run (a smaller drop is not WORSE), or
    - any of its cases is NotSupported and not listed, whatever the counts
      (a gain elsewhere in the entry does not hide it),
besides the bad cases and the unclean row above. Only the cases the cases.tsv
names are seen. Without case names (a text or *.tsv PATH, a directory with no
cases.tsv) the counts alone are judged. An entry's names come from the PATH
its verdict came from.
The first line names the board(s) of the verdict lines (board.sh imx8mp =
Verdin i.MX8MP, board.sh x2 = Armadillo-X2); both are read and judged the same
way, the board does not change any verdict. The board is taken from every
verdict line read, also one with no record (record=absent or none, the entry
then missing), so an X2 run whose lines have no record still names the
Armadillo-X2. Last line: 'es2 regress: <n>/29 entries, <w> worse, <m> missing'. Exit 0 only
if all 29 entries are present and none is worse; 1 otherwise; 2 bad input.
"""
import fnmatch
import importlib.util
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
BASELINE = os.path.join(HERE, "log", "2026-10-03-imx8mp-gles2-29460f96", "results.tsv")
TABLE = os.path.join(HERE, "imx8mp-full-tree.txt")
LINE = re.compile(r"board\.sh (imx8mp|x2) e(\d+)(-p\d+)? rc=(-?\d+)(.*)")
REC = re.compile(r"\brecord=(\S*)")
WORDS = re.compile(r"[0-9a-fA-F]{1,8}(?:,[0-9a-fA-F]{1,8}){2,3}$")
KIND = re.compile(r"\bresult=record:(\S+)")
MAGIC, DEQP, DEQP_CASES = 0x594B, 8, 9
# the board a verdict line came from: board.sh's first argument (imx8mp is the
# Verdin; x2 is the Armadillo-X2, same i.MX 8M Plus and GC7000UL). The judging
# does not look at it; only the header line names it.
BOARDS = {"imx8mp": "Verdin i.MX8MP", "x2": "Armadillo-X2"}


def counts(tb, tp, tf, tn, to):
    nr = tb - tp - tf - tn - to if tb is not None else 0
    return dict(passed=tp, failed=tf, notsup=tn, other=to, noresult=max(nr, 0))


def read_tsv(path):
    out = {}
    for ln in open(path, errors="replace"):
        if ln.startswith("#") or not ln.strip():
            continue
        f = ln.rstrip("\n").split("\t")
        if len(f) < 8 or "-" in f[2:8]:
            continue
        bg, p, fl, n, o, nr = (int(x) for x in f[2:8])
        out[int(f[0])] = dict(begun=bg, passed=p, failed=fl, notsup=n, other=o,
                              noresult=nr, clean=True)
    return out


def check_cases(where, w, kname, b):
    """Kind 9, DEQP_CASES (driver/zephyr/lib/board/imx8mp/gc_result.h): w0's
    low byte = cases begun; w1..w2 = two bits per case, case i at bits
    2*(i % 16) of word 1 + i / 16: 0 no result, 1 Pass, 2 Fail, 3 NotSupported
    or any other status (counted as other). w3, if present, holds the first
    failure's index and the GPU counters; it is not read."""
    if kname is not None and kname != "DEQP_CASES":
        raise ValueError(where + "w0 says kind DEQP_CASES, the line says "
                         "result=record:%s: unknown record encoding" % kname)
    begun = w[0] & 0xFF
    if begun > 32:
        raise ValueError(where + "cases begun %d exceeds 32 (the kind's "
                         "maximum): unknown record encoding" % begun)
    if b is not None and begun > b["begun"]:
        raise ValueError(where + "cases begun %d exceeds the entry's %d cases: "
                         "unknown record encoding" % (begun, b["begun"]))
    tally = [0, 0, 0, 0]
    for i in range(32):
        v = ((w[1 + i // 16] >> (2 * (i % 16))) & 3) if 1 + i // 16 < 3 else 0
        if i >= begun and v:
            raise ValueError(where + "case %d has a result but only %d cases "
                             "begun: unknown record encoding" % (i, begun))
        tally[v] += 1
    return counts(begun, tally[1], tally[2], 0, tally[3])


def check_words(where, w, clean, kname, b):
    """The record's counts, or None for a not-clean row's non-DEQP record.
    ValueError for words the DEQP layout cannot explain."""
    where += ": record=%s: " % ",".join("%08x" % x for x in w)
    kind = (w[0] >> 8) & 0xFF if w[0] >> 16 == MAGIC else None
    if kind == DEQP_CASES:
        return check_cases(where, w, kname, b)
    if kind != DEQP:
        if not clean:
            return None
        raise ValueError(where + "w0 is %s, not a DEQP record (magic 594b, "
                         "kind 8): unknown record encoding" %
                         ("kind %d" % kind if kind is not None else "no record"))
    if kname is not None and kname != "DEQP":
        raise ValueError(where + "w0 says kind DEQP, the line says "
                         "result=record:%s: unknown record encoding" % kname)
    p, f, n, o = w[1] & 0xFFFF, w[1] >> 16, w[2] & 0xFFFF, w[2] >> 16
    total = b["begun"] if b is not None else None
    tb = (w[3] & 0xFFFF) if len(w) > 3 else None
    if tb is not None and p + f + n + o > tb:
        raise ValueError(where + "passed+failed+notsup+other = %d exceeds cases "
                         "begun %d: unknown record encoding" % (p + f + n + o, tb))
    top = tb if tb is not None else p + f + n + o
    if total is not None and top > total:
        raise ValueError(where + "%s %d exceeds the entry's %d cases: unknown "
                         "record encoding" % ("cases begun" if tb is not None
                                              else "passed+failed+notsup+other",
                                              top, total))
    if b is not None:
        for what, got, want in (
                ("w1 (passed | failed << 16)", (p, f), (b["passed"], b["failed"])),
                ("w2 (notsup | other << 16)", (n, o), (b["notsup"], b["other"]))):
            if got != want and got[::-1] == want:
                raise ValueError(where + "%s reads %d,%d where the baseline has "
                                 "%d,%d: halves swapped, unknown record encoding"
                                 % (what, got[0], got[1], want[0], want[1]))
    return counts(tb, p, f, n, o)


def read_text(path, bl=None, boards=None):
    """The entries' counts; BOARDS (a set, if given) collects the board of
    every verdict line read, with or without a record."""
    bl = bl or {}
    out = {}
    for ln in open(path, errors="replace"):
        m = LINE.search(ln)
        if not m or m.group(3):
            continue
        if boards is not None:
            boards.add(BOARDS[m.group(1)])
        rest = m.group(0)
        i = int(m.group(2))
        clean = m.group(4) == "0" and "verdict=done" in rest and \
            re.search(r"resets=(absent|0)\b", rest) is not None
        r = REC.search(rest)
        if not r or r.group(1) == "absent":
            out.pop(i, None)
            continue
        where = "%s e%02d" % (path, i)
        if not WORDS.match(r.group(1)):
            raise ValueError("%s: record=%s is neither 'absent' nor three or four "
                             "hex words: unknown record encoding" %
                             (where, r.group(1)))
        w = [int(x, 16) for x in r.group(1).split(",")]
        k = KIND.search(rest)
        b = bl.get(i)
        c = check_words(where, w, clean, k.group(1) if k else None, b)
        if c is None:
            # a stale or breadcrumb record on a failed row: no tally, all lost
            c = counts(b["begun"] if b else 0, 0, 0, 0, 0)
        c["clean"] = clean
        c["board"] = BOARDS[m.group(1)]
        out[i] = c
    return out


def refusals(d):
    """{entry: [names NotSupported]} of the slice directory D's cases.tsv, a
    case tied to its entry by the table's filters; None without a cases.tsv."""
    path = os.path.join(d, "cases.tsv")
    if not os.path.isfile(path):
        return None
    with open(TABLE, encoding="utf-8") as f:
        table = [l.strip().split(",") for l in f
                 if l.strip() and not l.startswith("#")]
    out = {}
    for ln in open(path, encoding="utf-8", errors="replace"):
        f = ln.rstrip("\n").split("\t")
        if len(f) < 2 or f[1] != "NotSupported":
            continue
        for i, globs in enumerate(table):
            if any(fnmatch.fnmatchcase(f[0], g) for g in globs):
                out.setdefault(i, []).append(f[0])
                break
    return out


def accepted_names():
    """The accepted lists of the Vivante boards, as es2-tree-gate.py reads
    them."""
    spec = importlib.util.spec_from_file_location(
        "es2_tree_gate", os.path.join(HERE, "es2-tree-gate.py"))
    gate = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(gate)
    files = dict.fromkeys(f for b in BOARDS for f in gate.BOARD_LISTS[b])
    try:
        return [n for f in files
                for n in gate.names_of(os.path.join(HERE, f), "accepted list")]
    except gate.Unreadable as e:
        raise ValueError(str(e))


def read_path(p, bl=None, boards=None):
    """The entries' counts; from a directory with a cases.tsv each entry also
    has "refused", its NotSupported case names."""
    ref = None
    if os.path.isdir(p):
        ref = refusals(p)
        for n in ("README.md", "verdicts.txt", "results.tsv"):
            if os.path.isfile(os.path.join(p, n)):
                p = os.path.join(p, n)
                break
        else:
            raise OSError("no README.md, verdicts.txt or results.tsv in " + p)
    out = read_tsv(p) if p.endswith(".tsv") else read_text(p, bl, boards)
    if ref is not None:
        for i, r in out.items():
            r["refused"] = ref.get(i, [])
    return out


def board_names(got, boards):
    """The header's board name(s): those of the records, and those of the
    verdict lines without a record (board.sh x2 = Armadillo-X2)."""
    names = sorted(set(boards) | {r["board"] for r in got.values()
                                  if "board" in r})
    return ", ".join(names) if names else "not named by the records"


def bad(c):
    return c["failed"] + c["other"] + c["noresult"]


def split_refused(r, accepted):
    """(listed, unlisted) names among the entry's NotSupported cases."""
    listed, unlisted = [], []
    for c in r.get("refused", []):
        ok = any(fnmatch.fnmatchcase(c, a) for a in accepted)
        (listed if ok else unlisted).append(c)
    return listed, unlisted


def judge(b, r, accepted=()):
    listed, unlisted = split_refused(r, accepted)
    if (not r["clean"] or b["passed"] - r["passed"] > len(listed) or unlisted
            or bad(r) > bad(b)):
        return "WORSE"
    if r["passed"] > b["passed"] or bad(r) < bad(b):
        return "better"
    return "same"


def main(argv):
    base = BASELINE
    args = argv[1:]
    if args[:1] == ["--baseline"] and len(args) > 1:
        base, args = args[1], args[2:]
    if not args or args[0] in ("-h", "--help"):
        print(__doc__)
        return 2
    try:
        bl = read_tsv(base)
        got, boards = {}, set()
        for p in args:
            got.update(read_path(p, bl, boards))
        # the lists are read only when there is a name to look up in them
        accepted = accepted_names() if any(
            r.get("refused") for r in got.values()) else []
    except (OSError, ValueError) as e:
        print("es2 regress: " + str(e), file=sys.stderr)
        return 2
    if len(bl) != 29:
        print("es2 regress: baseline has %d entries, not 29" % len(bl),
              file=sys.stderr)
        return 2
    print("es2 regress: board %s (baseline: Verdin i.MX8MP stage 1)" %
          board_names(got, boards))
    n = w = m = 0
    for i in sorted(bl):
        b, r = bl[i], got.get(i)
        if r is None:
            m += 1
            print("e%02d missing" % i)
            continue
        n += 1
        v = judge(b, r, accepted)
        w += v == "WORSE"
        listed, unlisted = split_refused(r, accepted)
        note = "" if r["clean"] else " (row not clean)"
        if r["passed"] < b["passed"] and listed:
            note += " (%d listed NotSupported)" % len(listed)
        if unlisted:
            note += " (%d NotSupported not listed, first %s)" % (
                len(unlisted), unlisted[0])
        print("e%02d %s passed %d->%d bad %d->%d%s" % (
            i, v, b["passed"], r["passed"], bad(b), bad(r), note))
    print("es2 regress: %d/29 entries, %d worse, %d missing" % (n, w, m))
    return 0 if n == 29 and w == 0 else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))
