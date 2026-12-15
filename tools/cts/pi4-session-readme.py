#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-row: row: tools   pi4-session-readme.py --self-test (a session README with its commit line, counts and verdicts)
# gate-row: run: no_board_env python3 -I tools/cts/pi4-session-readme.py --self-test
# gate-row: reads: tools/cts/check-pi4-gles3-log.py tools/cts/gles3-mustpass.txt
# gate-row:   tools/cts/testdata/pi4-session-readme/**
"""Write the README.md of a Pi 4 dEQP-GLES3 board session from its tallies.

Usage:
  tools/cts/pi4-session-readme.py --commit <full sha> [--tree FILE]
      [--times TSV] [--causes TSV] [--note TEXT]... [-o README.md] SESSION_DIR
  tools/cts/pi4-session-readme.py --slice --commit <full sha> --date YYYY-MM-DD
      --session WORD --labels LABEL[,LABEL...] [--user NAME] [--variant WORD]
      [--replaces SLICE[,SLICE...]] [--tree FILE] [--out DIR] RECORDS_DIR
  tools/cts/pi4-session-readme.py --self-test

--slice writes the session as a slice (tools/cts/log/README.md, "The slice
format"), the form a board result takes. RECORDS_DIR is the records/pi4/<...>
directory of the session (gitignored) with a <LABEL>.console.txt per label
that ran, and, where kept, <LABEL>.tally.txt and cycles.txt. The tool makes
tools/cts/log/<date>-pi4-gles3-<sha8>-<session>/ (--out moves the root): those
files, each read through console-redact.py's redact() with the login name of
--user (default $BOARD_USER; without a name its rule g is off, as in
console-redact.py) and given the two SPDX lines and a title; a short README
with the 'commit:' line; slice.txt (board=pi4, set=gles3, commit, date,
result=cases, listed=all, variant and replaces if given, scope = the session
word and the labels in tree order); cases.tsv from `slices.py cases`. Then it
runs `slices.py check` and `check-redaction.py --files` on the slice.
Refused (exit 1; nothing is left behind): a console that names no
'v3d_deqp: build <id>' line or a build of another commit, a label that is not
in the tree, given twice or has no console, a slice directory that exists, and
a slice that `slices.py` or `check-redaction.py` rejects.

SESSION_DIR is tools/cts/log/<date>-pi4-gles3-<sha8>-rowsAA-BB/ with a
<LABEL>.tally.txt (deqp-uart-tally.py --label LABEL) and a
<LABEL>.console.txt per image. The README (default: SESSION_DIR/README.md,
-o - for stdout) holds a 'commit: <sha>' line (what check-pi4-gles3-log.py and
gles3-notpass.py --pi4 read), the row range and image labels of the tree
('# image <LABEL>:' lines, rows counted from 1), and a table per image:
the mustpass Pass / Fail / NotSupported / other counts of the tally's TOTAL
line, the image's own verdict, run time, GPU recoveries and hangs.

--times TSV gives what only the session knows, one tab-separated line per
image: LABEL, run time (e.g. 22.0 s), GPU recoveries, hangs. A label or a
field that is missing is '-' (unknown); nothing is made up. Paths in the
README are relative to SESSION_DIR; the text carries no home path, host
name, address or tty device.

--causes TSV lists the refusing cases, one tab-separated line per refusal,
four columns: LABEL, CASE (the dEQP case name), CAUSE (one line of text), ISSUE
('-' when no issue covers it, an issue reference such as '#12', or a drafted
title written 'draft: <title>'). Blank lines and lines starting with '#' are
skipped. A line whose LABEL is not an image of the tree, or with other than
four columns, or an empty LABEL, CASE or CAUSE, is refused. The README gets a
'## Refusing cases' section (table: image, case, cause, issue) after the image
table. Without --causes the README is unchanged.

A cut (docs/es3/board-recipe-pi4.md section 6): an image dEQP aborted whose
label the tree has since cut after the abort trigger, the cases it never
began moved to later labels with their own tallies. Those later tallies may
be in other session directories of the same commit: the sibling directories
'*-pi4-gles3-<sha8>-*' of SESSION_DIR, and each --with DIR. The cut is
judged by check-pi4-gles3-log.py's own rule and named in its words: the
image keeps its verdict, followed by '; cut after abort trigger <case>
(<N> begun, <K> moved to <LABELS>)', and a line under the table names the
tally each moved case went to, so the K never-begun cases read as moved,
not lost. An aborted image that is not a cut, and every finished image,
reads as before.
"""
import argparse
import glob
import importlib.util
import os
import re
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
TOTAL = re.compile(r"^TOTAL\s+(\d+)\s+(\d+)\s+(\d+)\s+(\d+)\s*$", re.M)
VERDICT = re.compile(r"\b[0-9a-f]{6,40} ((?:DONE|STOPPED|ABORTED|FATAL|INCOMPLETE)[^:;|]*)")
STOPPED = re.compile(r"STOPPED: dEQP ended the session early")
GROUP = re.compile(r"^(?!TOTAL\b)([A-Za-z_][\w.]*)\s+(\d+)\s+(\d+)\s+(\d+)\s+(\d+)\s*$", re.M)
SUMMARY = re.compile(r"deqp: summary: (\d+) cases begun, (\d+) with a result, (\d+) without")
PRIVATE = re.compile(
    r"/home/|/Users/|(?<![\w.-])(?:\d{1,3}\.){3}\d{1,3}(?![\w.])|\.ts\.net|/dev/tty")


def tree_labels(tree):
    out = []
    with open(tree, encoding="utf-8") as f:
        for line in f:
            m = re.match(r"#\s*image\s+([^\s:]+)\s*:", line)
            if m and m.group(1) not in out:
                out.append(m.group(1))
    return out


def read_times(path):
    """{label: (run, recoveries, hangs)} from a TSV; '-' for blanks."""
    out = {}
    if not path:
        return out
    with open(path, encoding="utf-8") as f:
        for line in f:
            if not line.strip() or line.startswith("#"):
                continue
            c = [x.strip() or "-" for x in line.rstrip("\n").split("\t")]
            c += ["-"] * (4 - len(c))
            out[c[0]] = tuple(c[1:4])
    return out


def read_causes(path, labels):
    """[(label, case, cause, issue)] from a TSV; a label not in the tree is refused."""
    out = []
    if not path:
        return out
    with open(path, encoding="utf-8") as f:
        for n, line in enumerate(f, 1):
            if not line.strip() or line.startswith("#"):
                continue
            c = [x.strip() for x in line.rstrip("\n").split("\t")]
            if len(c) != 4 or not (c[0] and c[1] and c[2]):
                raise SystemExit("%s:%d: want LABEL, CASE, CAUSE, ISSUE (4 tab-separated "
                                 "columns, the first three not empty)" % (path, n))
            if c[0] not in labels:
                raise SystemExit("%s:%d: label not in the tree: %s" % (path, n, c[0]))
            out.append((c[0], c[1], c[2], c[3] or "-"))
    return out


def read_tally(path):
    """(pass, fail, n/s, other, verdict) of one tally; verdict from its text."""
    with open(path, encoding="utf-8", errors="replace") as f:
        text = f.read()
    t = TOTAL.search(text)
    counts = t.groups() if t else ("-",) * 4
    if t:
        # the group rows above TOTAL must add up to it
        rows = [list(map(int, g.groups()[1:])) for g in GROUP.finditer(text)]
        if rows and [sum(c) for c in zip(*rows)] != [int(x) for x in counts]:
            raise SystemExit("%s: the group rows do not add up to TOTAL" % path)
    m = VERDICT.search(text)
    s = SUMMARY.search(text)
    if m:
        verdict = m.group(1).strip()
    elif STOPPED.search(text):
        verdict = "STOPPED after %s cases (dEQP ended the session early)" % (
            s.group(1) if s else "?")
    else:
        if "complete=1" in text and s and s.group(3) == "0":
            verdict = "complete"
        else:
            verdict = "incomplete (no complete deqp summary)"
    return counts + (verdict,)


def logcheck():
    """check-pi4-gles3-log.py as a module: its cut rule and wording."""
    spec = importlib.util.spec_from_file_location(
        "check_pi4_gles3_log", os.path.join(HERE, "check-pi4-gles3-log.py"))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def cuts(sessdir, commit, tree, have, others, mustpass):
    """{label: (why, [relative tally paths of the labels its cases moved to])}
    for each image of the session that check-pi4-gles3-log.py counts as cut."""
    lc = logcheck()
    counts = {}
    lc.labels_of(tree, counts)
    aborted = []
    for lab in have:
        p = os.path.join(sessdir, lab + ".tally.txt")
        if lc.complete(p) or (counts.get(lab) == 1 and lc.refused_one_case(p)):
            continue
        aborted.append(lab)
    if not aborted:
        return {}
    own = os.path.realpath(sessdir)
    dirs = [sessdir]
    # '*-pi4-gles3-<sha8>-*' also matches <date>-reterminal-pi4-gles3-<sha8>-*:
    # Pi 4 and reTerminal sessions of one commit are searched together.
    sib = os.path.join(os.path.dirname(own), "*-pi4-gles3-%s-*" % commit[:8])
    for d in sorted(glob.glob(sib)) + list(others):
        if os.path.isdir(d) and os.path.realpath(d) not in map(os.path.realpath, dirs):
            dirs.append(d)
    where = {}
    for d in dirs:
        for p in sorted(glob.glob(os.path.join(d, "*.tally.txt"))):
            where.setdefault(os.path.basename(p)[: -len(".tally.txt")], []).append(p)
    try:
        mp = lc.read_mustpass(mustpass)
    except OSError:
        mp = []
    exps = {k: lc.expand(v, mp) for k, v in lc.tree_cases(tree).items()}
    out = {}
    for lab in aborted:
        ok, why = lc.cut_verdict(lab, where[lab], mp, exps, where)
        if not ok:
            continue
        m = re.search(r"moved to (.*)\)$", why)
        subs = m.group(1).split() if m else []
        out[lab] = (why, [os.path.relpath(where[s][0], sessdir)
                          for s in subs if where.get(s)])
    return out


RT_LINE = "Measured on the reTerminal (CM4), BCM2711 / V3D 4.2, not on the Raspberry Pi 4."


def is_reterminal(sessdir, board=None):
    """A session of the reTerminal: --board reterminal (or cm4), or a dir named
    <date>-reterminal-pi4-gles3-<sha8>-..."""
    if board in ("reterminal", "cm4"):
        return True
    return "-reterminal-pi4-gles3-" in os.path.basename(os.path.normpath(sessdir))


def build(sessdir, commit, tree, times, notes, others=(), mustpass=None, causes=(),
          board=None):
    labels = tree_labels(tree)
    if not labels:
        raise SystemExit("%s: no '# image <LABEL>:' lines" % tree)
    have = [lab for lab in labels
            if os.path.isfile(os.path.join(sessdir, lab + ".tally.txt"))]
    if not have:
        raise SystemExit("%s: no <LABEL>.tally.txt of the tree" % sessdir)
    extra = sorted(f[:-len(".tally.txt")] for f in os.listdir(sessdir)
                   if f.endswith(".tally.txt") and f[:-len(".tally.txt")] not in labels)
    if extra:
        raise SystemExit("%s: tally of a label not in the tree: %s" % (sessdir, " ".join(extra)))
    rows = [labels.index(lab) + 1 for lab in have]
    lo, hi = min(rows), max(rows)
    name = os.path.basename(os.path.normpath(sessdir))
    out = [
        "<!-- SPDX-License-Identifier: Apache-2.0 -->",
        "<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->",
        "# Pi 4 dEQP-GLES3 rows %d-%d (%s) at %s" % (lo, hi, " ".join(have), commit[:8]),
        "",
        "commit: %s" % commit,
        "",
        "Session `%s`: rows %d-%d of `tools/cts/pi4-gles3-tree.txt` (%d images: %s)."
        % (name, lo, hi, len(have), " ".join(have)),
        "Per-image files, relative to this directory: `<LABEL>.console.txt`, "
        "`<LABEL>.tally.txt`. Counts are the mustpass view of the tally's TOTAL "
        "line; '-' is unknown.",
    ]
    if is_reterminal(sessdir, board):
        out.append(RT_LINE)
    out += [
        "",
        "| row | image | Pass | Fail | NotSupported | other | run | GPU recoveries | hangs | verdict |",
        "|---|---|---|---|---|---|---|---|---|---|",
    ]
    cut = cuts(sessdir, commit, tree, have, others,
               mustpass or os.path.join(HERE, "gles3-mustpass.txt"))
    for lab in have:
        p, f, n, o, v = read_tally(os.path.join(sessdir, lab + ".tally.txt"))
        if lab in cut:
            v += "; " + cut[lab][0]
        run, rec, hang = times.get(lab, ("-", "-", "-"))
        out.append("| %d | %s | %s | %s | %s | %s | %s | %s | %s | %s |"
                   % (labels.index(lab) + 1, lab, p, f, n, o, run, rec, hang, v))
    if cut:
        out.append("")
        out.append("Cut images (`docs/es3/board-recipe-pi4.md` section 6): the label keeps "
                   "its cases up to the abort trigger; the cases dEQP never began after it "
                   "moved to later labels and are counted there, not lost.")
        for lab in have:
            if lab in cut:
                why, paths = cut[lab]
                out.append("- %s: %s; %s %s." % (
                    lab, why, "tallies" if len(paths) > 1 else "tally",
                    ", ".join("`%s`" % p for p in paths) or "-"))
    if causes:
        out.append("")
        out.append("## Refusing cases")
        out.append("")
        out.append("| image | case | cause | issue |")
        out.append("|---|---|---|---|")
        for row in causes:
            out.append("| " + " | ".join(x.replace("|", "\\|") for x in row) + " |")
    if notes:
        out.append("")
        out.extend(notes)
    text = "\n".join(out) + "\n"
    m = PRIVATE.search(text)
    if m:
        raise SystemExit("output holds a private detail %r" % m.group(0))
    return text


# ------------------------------------------------------------------ --slice

LICENCE = ("# SPDX-License-Identifier: Apache-2.0",
           "# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.")
MD_LICENCE = ("<!-- SPDX-License-Identifier: Apache-2.0 -->",
              "<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->")
WORD = re.compile(r"^[a-z0-9][a-z0-9-]*$")
BUILD = re.compile(r"v3d_deqp: build ([0-9a-f]{6,40})\b")


class Refuse(Exception):
    pass


def load_tool(fname, modname):
    spec = importlib.util.spec_from_file_location(modname, os.path.join(HERE, fname))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def with_header(text, title):
    """the text with the two SPDX lines and a '# ' title on top (kept if there)"""
    lines = text.split("\n")
    if tuple(lines[:2]) == LICENCE and len(lines) > 2 and lines[2].startswith("# "):
        return text
    return "\n".join(LICENCE + ("# " + title,)) + "\n" + text


class Source:
    """The records directory of a session, read only through redacted():
    every byte that reaches the slice passes console-redact.py's rules, the
    login name's rule g) included when a name is given."""

    def __init__(self, recdir, user):
        if not os.path.isdir(recdir):
            raise Refuse("%s: not a directory" % recdir)
        self.recdir = recdir
        self.user = user.encode("utf-8") if user else None
        self.redact = load_tool("console-redact.py", "console_redact").redact

    def has(self, fname):
        return os.path.isfile(os.path.join(self.recdir, fname))

    def raw(self, fname):
        with open(os.path.join(self.recdir, fname), "rb") as f:
            # a serial capture may carry NUL bytes (line noise); they are no text
            return f.read().replace(b"\0", b"")

    def redacted(self, fname):
        return self.redact(self.raw(fname), None, self.user).decode(
            "utf-8", "replace").replace("\r", "")


def check_builds(text, fname, sha):
    ids = sorted(set(BUILD.findall(text)))
    if not ids:
        raise Refuse("%s names no build (no 'v3d_deqp: build <id>' line): "
                     "its commit is unknown" % fname)
    for i in ids:
        if len(i) < 8 or not sha.startswith(i):
            raise Refuse("%s names build %s, not the commit %s" % (fname, i, sha[:8]))


def run_tool(args):
    r = subprocess.run([sys.executable, "-I"] + args, capture_output=True, text=True)
    return r.returncode, r.stdout + r.stderr


def write_slice(src, sha, date, session, labels, out_root, replaces=(), variant=None):
    """Make <out_root>/<date>-pi4-gles3-<sha8>-<session>/ from the records
    directory `src` (a Source): the redacted consoles of `labels` (tree order),
    their tallies and cycles.txt if kept, a README, slice.txt and cases.tsv
    (slices.py cases); then slices.py check and check-redaction.py --files.
    Returns the slice directory. Refuse (nothing written) on bad input; on a
    failed step the directory is removed and Refuse says why."""
    if not re.fullmatch(r"\d{4}-\d\d-\d\d", date):
        raise Refuse("--date: YYYY-MM-DD")
    if not WORD.match(session):
        raise Refuse("--session: lower case letters, digits and '-'")
    if variant is not None and not WORD.match(variant):
        raise Refuse("--variant: lower case letters, digits and '-'")
    for r in replaces:
        if not re.fullmatch(r"\d{4}-\d\d(?:-\d\d)?-[a-z0-9][a-z0-9-]*", r):
            raise Refuse("--replaces: %r is not a slice directory name" % r)
    if not labels:
        raise Refuse("--labels: name the images that ran")
    files = {}
    for lab in labels:
        cname = lab + ".console.txt"
        if not src.has(cname):
            raise Refuse("no %s in the records directory" % cname)
        check_builds(src.raw(cname).decode("utf-8", "replace"), cname, sha)
        files[cname] = with_header(
            src.redacted(cname), "Pi 4 dEQP-GLES3 image %s at %s: the console of the run "
            "(README.md)" % (lab, sha[:8]))
        tname = lab + ".tally.txt"
        if src.has(tname):
            files[tname] = with_header(
                src.redacted(tname), "Pi 4 dEQP-GLES3 image %s: the tally of %s" % (lab, cname))
    if src.has("cycles.txt"):
        files["cycles.txt"] = with_header(src.redacted("cycles.txt"),
                                          "Pi 4 session %s: boot cycles" % session)
    name = "%s-pi4-gles3-%s-%s" % (date, sha[:8], session)
    d = os.path.join(out_root, name)
    if os.path.exists(d):
        raise Refuse("%s exists: a slice is never overwritten" % d)
    images = " ".join(labels)
    readme = "\n".join(MD_LICENCE + (
        "# %s: Pi 4 dEQP-GLES3 %s at %s" % (name, session, sha[:8]), "",
        "commit: %s" % sha, "",
        "Measured on the Raspberry Pi 4 (BCM2711 / V3D 4.2).", "",
        "Session `%s`: images %s of `tools/cts/pi4-gles3-tree.txt`, written as a slice "
        "by `tools/cts/pi4-session-readme.py --slice` from the session's records "
        "(redacted by `tools/cts/console-redact.py`). Files: `<LABEL>.console.txt`, "
        "`<LABEL>.tally.txt` and `cycles.txt` where the session kept them. `cases.tsv` "
        "is read from the consoles by `tools/cts/slices.py cases`." % (session, images))) + "\n"
    keys = [("board", "pi4"), ("set", "gles3"), ("commit", sha), ("date", date),
            ("result", "cases"), ("listed", "all")]
    if variant:
        keys.append(("variant", variant))
    if replaces:
        keys.append(("replaces", ",".join(replaces)))
    keys.append(("scope", "%s: images %s of tools/cts/pi4-gles3-tree.txt" % (session, images)))
    slice_txt = "\n".join(LICENCE + (
        "# %s: what ran, against which commit, when (tools/cts/log/README.md, "
        "\"The slice format\")" % name,) + tuple("%s=%s" % kv for kv in keys)) + "\n"
    os.makedirs(d)
    try:
        for fn, text in files.items():
            with open(os.path.join(d, fn), "w", encoding="utf-8") as f:
                f.write(text if text.endswith("\n") else text + "\n")
        for fn, text in (("README.md", readme), ("slice.txt", slice_txt)):
            with open(os.path.join(d, fn), "w", encoding="utf-8") as f:
                f.write(text)
        slices = os.path.join(HERE, "slices.py")
        for verb in ("cases", "check"):
            rc, out = run_tool([slices, verb, d])
            if rc:
                raise Refuse("slices.py %s failed:\n%s" % (verb, out))
        # the last guard: what console-redact.py's rules let through (a class
        # they lack) fails here; the output names classes, never the values
        rc, out = run_tool([os.path.join(HERE, "check-redaction.py"), "--files"]
                           + sorted(os.path.join(d, f) for f in os.listdir(d)))
        if rc:
            raise Refuse("check-redaction.py --files found a private detail in the "
                         "slice:\n%s" % out)
    except BaseException:
        shutil.rmtree(d, ignore_errors=True)
        raise
    return d


def self_test():
    sha = "ab" * 20
    fails = []

    def check(name, ok):
        print("%s %s" % ("ok  " if ok else "FAIL", name))
        if not ok:
            fails.append(name)

    with tempfile.TemporaryDirectory() as td:
        tree = os.path.join(td, "tree.txt")
        with open(tree, "w", encoding="utf-8") as f:
            f.write("# image A1: dEQP-GLES3.a\nx\n# image B2: dEQP-GLES3.b\ny\n"
                    "# image C3: dEQP-GLES3.c\nz\n")
        d = os.path.join(td, "2026-11-pi4-gles3-abababab-rows2-3")
        os.makedirs(d)
        tally = ("# t\n%s.console.txt: deqp: done: 5 passed, 1 failed, 0 not supported, "
                 "0 warnings, complete=1 | deqp: summary: 6 cases begun, 6 with a result, "
                 "0 without\nTOTAL    %d   1   0   0\n"
                 "  %s: abababab DONE: 6 cases, P 5 F 1\n")
        with open(os.path.join(d, "B2.tally.txt"), "w") as f:
            f.write(tally % ("B2", 5, "B2"))
        with open(os.path.join(d, "C3.tally.txt"), "w") as f:
            f.write("TOTAL 2 0 0 0\ndeqp: complete=0\n")
        tsv = os.path.join(td, "t.tsv")
        with open(tsv, "w") as f:
            f.write("B2\t12.5 s\t0\t0\n")
        text = build(d, sha, tree, read_times(tsv), [])
        check("commit line with the full sha",
              re.search(r"^commit: %s$" % sha, text, re.M) is not None)
        check("row range and labels", "rows 2-3 of" in text and "B2 C3" in text)
        check("counts and verdict of B2",
              "| 2 | B2 | 5 | 1 | 0 | 0 | 12.5 s | 0 | 0 | DONE |" in text)
        check("unknown is '-' and an aborted image is named",
              "| 3 | C3 | 2 | 0 | 0 | 0 | - | - | - | incomplete" in text)
        check("image without a tally is not listed", "A1" not in text.split("\n", 6)[6])
        check("no private detail", PRIVATE.search(text) is None)
        try:
            build(d, sha, tree, {}, ["see " + "/ho" + "me/x"])
            check("a private note is refused", False)
        except SystemExit:
            check("a private note is refused", True)
        out = os.path.join(d, "README.md")
        with open(out, "w") as f:
            f.write(text)
        r = subprocess.run([sys.executable, "-I", os.path.join(HERE, "check-pi4-gles3-log.py"),
                            "--commit", sha, "--tree", tree, d],
                           capture_output=True, text=True)
        check("check-pi4-gles3-log.py accepts the commit and finds no private detail",
              "README.md has no" not in r.stdout and "private detail" not in r.stdout
              and "names commit" not in r.stdout)

    # testdata/pi4-session-readme/cut/: K aborted at k.c (its filter k.*),
    # the tree cut K after k.c, its 3 never-begun cases ran as K2 in a
    # later session directory of the same commit.
    cd = os.path.join(HERE, "testdata", "pi4-session-readme", "cut")
    ctree, cmp = os.path.join(cd, "tree.txt"), os.path.join(cd, "mustpass.txt")
    s1 = os.path.join(cd, "2026-11-pi4-gles3-abababab-s1")
    s2 = os.path.join(cd, "2026-11-pi4-gles3-abababab-s2")
    ctimes = read_times(os.path.join(cd, "times.tsv"))
    why = "cut after abort trigger dEQP-GLES3.k.c (3 begun, 3 moved to K2)"
    text = build(s1, sha, ctree, ctimes, [], (), cmp)
    check("cut: finished image unchanged",
          "| 1 | L1 | 2 | 0 | 0 | 0 | 1.2 s | 0 | none | DONE, all passed |\n" in text)
    check("cut: aborted image keeps its verdict and counts, then the cut",
          "| 2 | K | 2 | 0 | 0 | 1 | 0.9 s | 0 | none | "
          "incomplete (no complete deqp summary); %s |\n" % why in text)
    check("cut: the never-begun cases are moved to K2 (its tally named), not lost",
          "- K: %s; tally `../2026-11-pi4-gles3-abababab-s2/K2.tally.txt`." % why in text
          and "not lost" in text)
    check("cut: K2 (another session) is not a row here", "| K2 |" not in text)
    check("cut: no private detail", PRIVATE.search(text) is None)
    with tempfile.TemporaryDirectory() as td:
        # the same wording as check-pi4-gles3-log.py's info line
        for s, lab in ((s1, "K"), (s1, "L1"), (s2, "K2")):
            d = os.path.join(td, os.path.basename(s))
            os.makedirs(d, exist_ok=True)
            for ext in (".tally.txt", ".console.txt"):
                if os.path.isfile(os.path.join(s, lab + ext)):
                    with open(os.path.join(s, lab + ext)) as f, \
                            open(os.path.join(d, lab + ext), "w") as g:
                        g.write(f.read())
        d1 = os.path.join(td, os.path.basename(s1))
        d2 = os.path.join(td, os.path.basename(s2))
        for d in (d1, d2):
            with open(os.path.join(d, "README.md"), "w") as f:
                f.write(build(d, sha, ctree, ctimes, [], (), cmp))
        r = subprocess.run([sys.executable, "-I", os.path.join(HERE, "check-pi4-gles3-log.py"),
                            "--commit", sha, "--tree", ctree, "--mustpass", cmp, d1, d2],
                           capture_output=True, text=True)
        check("cut: check-pi4-gles3-log.py passes the record with the same words",
              r.returncode == 0 and ("info: K: %s" % why) in r.stdout)
        # alone (no K2 tally anywhere) K is an abort, not a cut: as before
        os.rename(d2, os.path.join(td, "elsewhere"))
        text = build(d1, sha, ctree, ctimes, [], (), cmp)
        check("cut: without the remainder's tally K reads as before",
              "| 2 | K | 2 | 0 | 0 | 1 | 0.9 s | 0 | none | "
              "incomplete (no complete deqp summary) |\n" in text and "cut" not in text)
        text = build(d1, sha, ctree, ctimes, [], [os.path.join(td, "elsewhere")], cmp)
        check("cut: --with DIR finds the remainder outside the siblings",
              "moved to K2" in text and "`../elsewhere/K2.tally.txt`" in text)
    # reTerminal (CM4): the dir name or --board names the board; a cut is found
    # across a Pi 4 and a reTerminal session of the same commit; Pi 4 text has
    # no such line.
    with tempfile.TemporaryDirectory() as td:
        rt = os.path.join(td, "2026-12-reterminal-pi4-gles3-abababab-rows1-2")
        p4 = os.path.join(td, "2026-12-pi4-gles3-abababab-rows3-3")
        os.makedirs(rt)
        os.makedirs(p4)
        for f in ("K.tally.txt", "K.console.txt", "L1.tally.txt"):
            shutil.copy(os.path.join(s1, f), rt)
        shutil.copy(os.path.join(s2, "K2.tally.txt"), p4)
        text = build(rt, sha, ctree, ctimes, [], (), cmp)
        check("reterminal dir: README names the reTerminal (CM4)", RT_LINE in text)
        check("reterminal dir: cut found in a Pi 4 sibling of the same commit",
              "moved to K2" in text and "`../2026-12-pi4-gles3-abababab-rows3-3/K2.tally.txt`" in text)
        check("reterminal dir: no private detail", PRIVATE.search(text) is None)
        ptext = build(s1, sha, ctree, ctimes, [], (), cmp)
        check("pi4 dir: no reTerminal line", "reTerminal" not in ptext)
        check("--board reterminal on a pi4-named dir",
              RT_LINE in build(s1, sha, ctree, ctimes, [], (), cmp, board="cm4"))
        check("reterminal line only adds one line to the Pi 4 text",
              text.replace(RT_LINE + "\n", "").count("\n") > 0
              and build(s1, sha, ctree, ctimes, [], (), cmp, board="reterminal")
              .replace(RT_LINE + "\n", "") == ptext)
    print("pi4-session-readme self-test: %d failed" % len(fails))
    return 1 if fails else 0


def main():
    ap = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--commit", help="full 40-digit sha of the session's build")
    ap.add_argument("--tree", default=os.path.join(HERE, "pi4-gles3-tree.txt"))
    ap.add_argument("--times", help="TSV: LABEL, run time, GPU recoveries, hangs")
    ap.add_argument("--causes", help="TSV: LABEL, CASE, CAUSE, ISSUE ('-' or 'draft: <title>')")
    ap.add_argument("--note", action="append", default=[], help="a line of text under the table")
    ap.add_argument("--with", dest="others", action="append", default=[], metavar="DIR",
                    help="another session directory of the commit (for cuts; the "
                    "'*-pi4-gles3-<sha8>-*' siblings are read anyway)")
    ap.add_argument("--mustpass", default=os.path.join(HERE, "gles3-mustpass.txt"),
                    help="mustpass list the tree globs expand against (for cuts)")
    ap.add_argument("-o", "--output", help="README path (default SESSION_DIR/README.md; - = stdout)")
    ap.add_argument("--board", choices=("pi4", "reterminal", "cm4"),
                    help="board of the session (default: from the dir name; "
                    "reterminal/cm4 name the reTerminal (CM4) in the README)")
    ap.add_argument("--slice", action="store_true",
                    help="write the session as a slice tools/cts/log/<date>-pi4-gles3-"
                    "<sha8>-<session>/ (DIR is the records/pi4 directory)")
    ap.add_argument("--date", help="--slice: the run day YYYY-MM-DD")
    ap.add_argument("--session", help="--slice: the suffix word (e.g. fixed-a)")
    ap.add_argument("--labels", help="--slice: the tree labels that ran, comma-separated")
    ap.add_argument("--user", metavar="NAME", default=os.environ.get("BOARD_USER") or None,
                    help="--slice: login user name redacted to <user> (default: $BOARD_USER)")
    ap.add_argument("--variant", help="--slice: slice.txt's variant word (not the default build)")
    ap.add_argument("--replaces", help="--slice: slice names this one reruns, comma-separated")
    ap.add_argument("--out", default=os.path.join(HERE, "log"),
                    help="--slice: where the slice directory is made (default tools/cts/log)")
    ap.add_argument("--self-test", action="store_true")
    ap.add_argument("dir", nargs="?")
    a = ap.parse_args()
    if a.self_test:
        return self_test()
    if a.slice:
        return main_slice(ap, a)
    if not a.dir or not a.commit:
        ap.error("SESSION_DIR and --commit are required")
    sha = a.commit.lower()
    if not re.fullmatch(r"[0-9a-f]{40}", sha):
        ap.error("--commit needs a full 40-digit sha")
    text = build(a.dir, sha, a.tree, read_times(a.times), a.note, a.others, a.mustpass,
                 read_causes(a.causes, tree_labels(a.tree)), board=a.board)
    if a.output == "-":
        sys.stdout.write(text)
    else:
        with open(a.output or os.path.join(a.dir, "README.md"), "w", encoding="utf-8") as f:
            f.write(text)
    return 0


def main_slice(ap, a):
    if not a.dir or not a.commit or not a.date or not a.session or not a.labels:
        ap.error("--slice needs RECORDS_DIR, --commit, --date, --session and --labels")
    sha = a.commit.lower()
    if not re.fullmatch(r"[0-9a-f]{40}", sha):
        ap.error("--commit needs a full 40-digit sha")
    try:
        known = tree_labels(a.tree)
        given = [x for x in a.labels.split(",") if x]
        twice = sorted({x for x in given if given.count(x) > 1})
        if twice:
            raise Refuse("labels given twice: %s" % " ".join(twice))
        bad = [x for x in given if x not in known]
        if bad:
            raise Refuse("labels not in the tree: %s" % " ".join(bad))
        labels = sorted(given, key=known.index)
        if not a.user:
            print("pi4-session-readme: no --user or $BOARD_USER: the login name rule "
                  "of console-redact.py is off", file=sys.stderr)
        src = Source(a.dir, a.user)
        replaces = [x for x in (a.replaces or "").split(",") if x]
        print(write_slice(src, sha, a.date, a.session, labels, a.out, replaces, a.variant))
    except Refuse as e:
        print("pi4-session-readme: refused: %s" % e, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
