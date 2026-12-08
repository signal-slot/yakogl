#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Write (or extend) the Armadillo-X2 ES 2.0 regression slice of one commit.

    python3 -I tools/cts/x2-es2-slice.py --commit <40-hex> [--date YYYY-MM-DD]
        [--log DIR] [--session NAME] RECORD_DIR...

The 29 ES 2.0 regression entries of tools/cts/imx8mp-full-tree.txt run on the
Armadillo-X2 in several board sessions (plan #372: e2a, e2b, e2c), all from one
origin/main commit. They are ONE slice, <LOG>/<date>-x2-es2-<sha8>/ (LOG is
tools/cts/log). Each RECORD_DIR is one session's record directory
(records/imx8mp/... or records/x2/..., gitignored, already redacted). It holds
results.tsv (tools/board.sh's count table), meta.txt (a `commit=<hex>` line)
and the `board.sh x2 eNN rc=...` verdict lines (verdicts.txt, README.md,
INDEX.txt or any top-level *.txt, *.md or *.log; a page line eNN-pP is
ignored, the last line of an entry wins).

The slice holds slice.txt (board=x2, set=es2, listed=notpass), results.tsv
(the count table rows of the entries ran), verdicts.txt (one verbatim line per
entry, with the record names), README.md (says "measured on the Armadillo-X2"
and repeats the verbatim lines) and cases.tsv (written by slices.py cases).
A later session adds its entries to the directory an earlier one wrote: the
existing directory for the commit is found by its name's sha8 and read back
from its verdicts.txt and results.tsv; the files are rewritten from the union.

Refused, nothing written (exit 1): a record of another commit (or without a
commit it can be told by), an entry listed twice (in two sessions, or already
in the directory), an entry with a verdict line and no results.tsv row, an
entry out of 0-28, and any text that acceptance check c8 flags (an IPv4
address, user@host, host:port, /dev/ttyUSB or /dev/ttyACM). Exit 2: bad usage.
After writing, slices.py check must pass or the write is undone.
"""
import argparse
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
SLICES = os.path.join(HERE, "slices.py")
LOG = os.path.join(HERE, "log")
N_ENTRIES = 29
LINE = re.compile(r"board\.sh x2 e(\d+)(-p\d+)? rc=(-?\d+)")
SHA = re.compile(r"^[0-9a-f]{40}$")
DATE = re.compile(r"^20\d\d-[01]\d-[0-3]\d$")
LICENCE = ["# SPDX-License-Identifier: Apache-2.0",
           "# SPDX-FileCopyrightText: 2026 Signal Slot, Inc."]
RESULTS_HEAD = ("# index\tfilter\tbegun\tpassed\tfailed\tnotsup\tother\tnoresult"
                "\tfailing names (';'-separated)")
# acceptance check c8 (tools/cts/imx8mp-gles3-acceptance.sh), plus host:port
C8 = [re.compile(p) for p in (
    r"/dev/tty(USB|ACM)",
    r"\b(?:\d{1,3}\.){3}\d{1,3}\b",
    r"[A-Za-z0-9._-]+@[A-Za-z0-9-]+\.[A-Za-z]",
    r"[A-Za-z0-9_-]+@[A-Za-z0-9_-]+\b",
    r"\b(?:[A-Za-z0-9-]+\.)+[A-Za-z][A-Za-z0-9-]*:\d{2,5}\b",
    r"(?i)\bport[ =:]+\d{2,5}\b",
)]


class Refused(Exception):
    pass


def c8_hits(where, text):
    for n, ln in enumerate(text.splitlines(), 1):
        for rx in C8:
            if rx.search(ln):
                raise Refused("%s line %d: text acceptance check c8 flags "
                              "(address, login, port or tty path)" % (where, n))


def top_files(d):
    return sorted(os.path.join(d, f) for f in os.listdir(d)
                  if f.endswith((".txt", ".md", ".log")) and
                  os.path.isfile(os.path.join(d, f)))


def read_commit(d, name, commit):
    """the record's commit must be the campaign commit"""
    seen = set()
    meta = os.path.join(d, "meta.txt")
    if os.path.isfile(meta):
        for ln in open(meta, errors="replace"):
            m = re.match(r"\s*commit\s*[=:]\s*([0-9a-fA-F]{8,40})\b", ln)
            if m:
                seen.add(m.group(1).lower())
    if not seen:
        raise Refused("%s: meta.txt names no commit; cannot tell it is from %s"
                      % (name, commit[:8]))
    for s in seen:
        if not commit.startswith(s):
            raise Refused("%s: record is from commit %s, the campaign commit is %s"
                          % (name, s[:8], commit[:8]))


def read_session(d, commit):
    """-> (name, {entry: verdict line}, {entry: results.tsv row})"""
    name = os.path.basename(os.path.normpath(d))
    if not os.path.isdir(d):
        raise Refused("%s: not a directory" % d)
    read_commit(d, name, commit)
    lines = {}
    for p in top_files(d):
        if os.path.basename(p) == "meta.txt":
            continue
        for ln in open(p, errors="replace"):
            m = LINE.search(ln)
            if m and not m.group(2):
                lines[int(m.group(1))] = ln[m.start():].rstrip()
    rows = {}
    res = os.path.join(d, "results.tsv")
    if not os.path.isfile(res):
        raise Refused("%s: no results.tsv" % name)
    for ln in open(res, errors="replace"):
        if ln.startswith("#") or not ln.strip():
            continue
        f = ln.rstrip("\n").split("\t")
        if len(f) != 9 or not f[0].isdigit():
            raise Refused("%s: results.tsv row is not the 9-column count table" % name)
        rows[int(f[0])] = ln.rstrip("\n")
    if not lines:
        raise Refused("%s: no 'board.sh x2 eNN rc=' verdict line" % name)
    for i in lines:
        if not 0 <= i < N_ENTRIES:
            raise Refused("%s: entry %d is not one of 0-%d" % (name, i, N_ENTRIES - 1))
        if i not in rows:
            raise Refused("%s: e%02d has a verdict line and no results.tsv row" % (name, i))
    return name, lines, {i: rows[i] for i in lines}


def read_existing(d, commit):
    """the entries an earlier session wrote into the directory"""
    keys = {}
    for ln in open(os.path.join(d, "slice.txt")):
        if "=" in ln and not ln.startswith("#"):
            k, _, v = ln.rstrip("\n").partition("=")
            keys[k] = v
    if keys.get("commit") != commit:
        raise Refused("%s holds commit %s, the campaign commit is %s"
                      % (d, keys.get("commit", "?")[:8], commit[:8]))
    names, lines, rows = [], {}, {}
    for ln in open(os.path.join(d, "verdicts.txt")):
        if ln.startswith("# record: "):
            names.append(ln[len("# record: "):].strip())
        m = LINE.search(ln)
        if m and not ln.startswith("#"):
            lines[int(m.group(1))] = ln.rstrip("\n")
    for ln in open(os.path.join(d, "results.tsv")):
        if not ln.startswith("#") and ln.strip():
            rows[int(ln.split("\t")[0])] = ln.rstrip("\n")
    return keys["date"], names, lines, rows


def slice_txt(name, commit, date):
    return "\n".join(LICENCE + [
        "# %s: what ran, against which commit, when (tools/cts/log/README.md, "
        '"The slice format")' % name,
        "board=x2", "set=es2", "commit=" + commit, "date=" + date,
        "result=cases", "listed=notpass",
        "scope=entries of tools/cts/imx8mp-full-tree.txt, the dEQP-GLES2 "
        "regression rows; the entries are in verdicts.txt", ""])


def verdicts_txt(name, names, lines):
    out = LICENCE + [
        "# every verdict line tools/board.sh x2 printed for the ES 2.0 regression "
        "entries of this slice, one per entry (a page line is left out)"]
    out += ["# record: " + n for n in names]
    out += [lines[i] for i in sorted(lines)]
    return "\n".join(out) + "\n"


def readme(name, commit, names, lines, rows):
    ents = ", ".join(str(i) for i in sorted(lines))
    out = ["<!-- SPDX-License-Identifier: Apache-2.0 -->",
           "<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->",
           "# i.MX8MP dEQP-GLES2 regression rows, measured on the Armadillo-X2",
           "",
           "commit " + commit,
           "",
           "These ES 2.0 regression rows were measured on the Armadillo-X2 "
           "(i.MX 8M Plus, GC7000UL) with `tools/board.sh x2`, not on the "
           "Verdin i.MX8MP, which is off the farm. The rows are entries of "
           "`tools/cts/imx8mp-full-tree.txt`; the baseline they are compared "
           "with is `tools/cts/log/2026-10-03-imx8mp-gles2-29460f96/results.tsv` "
           "(`python3 -I tools/cts/imx8mp-es2-regress.py <this directory>`). "
           "One directory holds all board sessions of the commit; a session "
           "adds its entries to it (`tools/cts/x2-es2-slice.py`).",
           "",
           "Entries in this directory: " + ents + ".",
           "",
           "Records (gitignored): " + ", ".join("`%s`" % n for n in names),
           "",
           "## Verdict lines",
           "",
           "Verbatim from `tools/board.sh x2`, one per entry:",
           "",
           "```"]
    out += [lines[i] for i in sorted(lines)]
    out += ["```", "",
            "`results.tsv` is the count table of these entries; `cases.tsv` is "
            "read from it by `tools/cts/slices.py cases` (`listed=notpass`).", ""]
    return "\n".join(out)


def run(argv, check=False):
    return subprocess.run([sys.executable, "-I"] + argv, capture_output=True,
                          text=True)


def write_slice(target, name, commit, date, names, lines, rows):
    """stage in a scratch dir, make cases.tsv, check; only then replace"""
    stage = tempfile.mkdtemp(prefix="x2-es2-slice.", dir=os.environ.get("TMPDIR"))
    try:
        d = os.path.join(stage, name)
        os.mkdir(d)
        texts = {
            "slice.txt": slice_txt(name, commit, date),
            "verdicts.txt": verdicts_txt(name, names, lines),
            "results.tsv": "\n".join([RESULTS_HEAD] + [rows[i] for i in sorted(rows)]) + "\n",
            "README.md": readme(name, commit, names, lines, rows),
        }
        for fn, t in texts.items():
            c8_hits(fn, t)
            with open(os.path.join(d, fn), "w", encoding="utf-8") as f:
                f.write(t)
        with open(os.path.join(d, "results.tsv.license"), "w") as f:
            f.write("SPDX-License-Identifier: Apache-2.0\n"
                    "SPDX-FileCopyrightText: 2026 Signal Slot, Inc.\n")
        r = run([SLICES, "cases", d])
        if r.returncode != 0:
            raise Refused("slices.py cases: " + (r.stderr or r.stdout).strip())
        c8_hits("cases.tsv", open(os.path.join(d, "cases.tsv")).read())
        r = run([SLICES, "check", d])
        if r.returncode != 0:
            raise Refused("slices.py check: " + r.stdout.strip())
        os.makedirs(target, exist_ok=True)
        for fn in sorted(os.listdir(d)):
            shutil.copyfile(os.path.join(d, fn), os.path.join(target, fn))
    finally:
        shutil.rmtree(stage, ignore_errors=True)


def main(argv):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--commit", required=True)
    ap.add_argument("--date")
    ap.add_argument("--log", default=LOG)
    ap.add_argument("records", nargs="+")
    a = ap.parse_args(argv)
    commit = a.commit.lower()
    if not SHA.match(commit):
        print("x2-es2-slice: --commit is the full 40-hex sha", file=sys.stderr)
        return 2
    if a.date and not DATE.match(a.date):
        print("x2-es2-slice: --date is YYYY-MM-DD", file=sys.stderr)
        return 2
    sha8 = commit[:8]
    try:
        found = sorted(f for f in (os.listdir(a.log) if os.path.isdir(a.log) else [])
                       if re.match(r"^20[\d-]+-x2-es2-%s$" % sha8, f))
        if len(found) > 1:
            raise Refused("more than one slice directory for %s: %s" % (sha8, ", ".join(found)))
        names, lines, rows, date = [], {}, {}, a.date
        if found:
            date, names, lines, rows = read_existing(os.path.join(a.log, found[0]), commit)
        date = date or time.strftime("%Y-%m-%d", time.gmtime())
        owner = {i: "the directory " + found[0] for i in lines}
        for rd in a.records:
            n, ls, rs = read_session(rd, commit)
            if n in names:
                raise Refused("%s: the record is already in the slice" % n)
            for i in ls:
                if i in owner:
                    raise Refused("e%02d is in %s and in %s: an entry once" % (i, owner[i], n))
                owner[i] = n
            names.append(n)
            lines.update(ls)
            rows.update(rs)
        for n in names:
            c8_hits("record name", n)
        for i, ln in lines.items():
            c8_hits("e%02d verdict line" % i, ln)
        for i, ln in rows.items():
            c8_hits("e%02d results.tsv row" % i, ln)
        name = "%s-x2-es2-%s" % (date, sha8)
        if found and found[0] != name:
            raise Refused("the existing directory is %s, not %s" % (found[0], name))
        write_slice(os.path.join(a.log, name), name, commit, date, names, lines, rows)
    except (Refused, OSError) as e:
        print("x2-es2-slice: refused: %s" % e, file=sys.stderr)
        return 1
    print("x2-es2-slice: %s: %d of %d entries, from %d record(s)"
          % (name, len(lines), N_ENTRIES, len(names)))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
