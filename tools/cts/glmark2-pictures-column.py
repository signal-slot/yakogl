#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-row: row: tools   glmark2-pictures.txt columns (live table through glmark2-pictures-column.py --check)
# gate-row: run: python3 -I tools/cts/glmark2-pictures-column.py tools/cts/glmark2-pictures.txt --check
r"""Replace one column of tools/cts/glmark2-pictures.txt from glmark2 runs.

Usage:
  glmark2-pictures-column.py <table> <column> <console log or run dir>
      --commit <8 hex> --record <record> [--header-text <text>]
      [--out <file> | --in-place] [--check]
  glmark2-pictures-column.py <table> <column> --check
  glmark2-pictures-column.py <table> --check
  glmark2-pictures-column.py <table> <column> --dumps <records dir>
      [--commit <8 hex>] [--out <file> | --in-place]
  glmark2-pictures-column.py <table> imx8mp --header [--out <file> | --in-place]

A row of a column is
  <column> | <scene> | <picture value> | <8-hex commit> | records/<board>/<name>
The last two fields are the row's provenance: the origin/main commit of the
image that drew the picture and the record it was read from: a
records/<board>/<name> (gitignored, on the machine that made it) or a committed
slice tools/cts/log/<slice>, which must exist in this checkout. A row without them is from a run made before rows
carried their provenance (the imx8mp rows of 445c5653): an old row. Every row
still starts with "<column> | ". Records are never copied between machines, so
each board session fills only its own rows; the imx8mp header is then written
from the rows (--header), never from one records directory.

Console run (the first form): the 33 lines come from `common-tally.py
--gm-picture-lines <src> <column>` (this tool does not parse the console
itself). They must be exactly the 33 default scenes, in the order of the
table's host column (of the existing column when the table has no host
column), each once; each gets --commit and --record as its provenance. For a
column other than imx8mp --header-text is required and replaces the column's
single "# <column>:" header (it must name the commit and the record). The column
must already have its header and 33 lines (a new column is seeded by hand). For
imx8mp --header-text is refused: the header comes from the rows (--header)
and is kept here. Every other line is kept byte for byte. Without --out and
--in-place the new table goes to stdout.

--dumps takes rows from frame-dump records instead of a console
(tools/cts/imx8mp-glmark2-dumps.sh run/take): <records dir> holds one record
directory per scene, <stamp>-gmNN-<name>-<sha8>/ with gmNN-<name>.png (or is
one such record). NN is the scene's place in the table's order; of several
records of one scene the last stamp wins; a *.damaged.png is ignored. Each
row is computed from the PNG with the board's own probe points (centre and the
four quarter points, the 40x30 grid: crc16, crc16q, mean, black), in the
format of the console's "glmark2-picture:" lines (alpha ff). A PNG that is not
the 800x600 of the glmark2 scenes is refused. Its provenance is the record's
own: the commit is the first 8 hex digits of the commit= line of the record's
meta.txt (--commit stands in for a record without one, and must agree with
one that has it), the record is records/<column>/<record directory name>.
Only the rows of the scenes that have a record are replaced; every other
line, the header included, is kept byte for byte. Runs from different record
directories (different sessions, different machines) add up in the table.

--header (imx8mp only) writes the imx8mp header from the rows in the table and
needs no records directory: refused, and nothing written, unless every scene's
row carries its provenance (no old row left). The header says the pictures
were looked at by eye (frame dumps on the Armadillo-X2, the same SoC and GPU
as the i.MX8MP; probes are framebuffer values) and names each commit with the
scenes and records it covers. Run it only when the by-eye verdicts of every
scene are in docs/notes/imx8mp-glmark2-pictures-by-eye.md.

A column named in LEFT_OUT has no row for the scenes listed there (its board's looked-at run
drew them wrong, so they are no reference): the column has the other scenes' lines only, a run's
line for a left-out scene is dropped, and a row for one is refused. Remove the scene from
LEFT_OUT in the change that adds its row.

Refused (exit 1): a header text without the commit and the record, a commit
that is not 8 hex digits, a record that is neither under records/ nor an
existing tools/cts/log/<slice>, a missing,
extra or duplicate scene, a scene out of order, a row whose provenance is not
"<8 hex> | <record>", and any text (header or line) matching the redaction
regex
  ([0-9]{1,3}\.){3}[0-9]{1,3}|/home/|/dev/tty|/Users/

An imx8mp header (written by --header) must read "looked at by eye", then the
commit, then records/imx8mp/<name> (acceptance c3), contain no "NOT looked at
by eye", say "X2" (measured on the Armadillo-X2) and name the probe source
("framebuffer" for UART values, "KVM-approximate" for KVM screenshots).

--check validates the column of an existing table only: 33 lines in the host
column's order, one header with an 8-hex commit and a record, each
row's provenance when it has one, nothing matching the redaction regex. It
prints the state; exit 0 when it is sound, 1 when not. Exit 2 for a usage
error or a run with no picture lines.

--check without a column (the gate row) does the same for every whole-board
column the table holds, found from its "# <column>:" headers and its rows, so
a new column is checked without being named here. host (black by design, no
board's picture) and mali (partial: only the scenes that ran) are left out.
Every unsound column is named; exit 1 when there is one, or when the table
has no column to check.
"""

import importlib.util
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))  # the checkout's root: slice paths are relative to it
TALLY = os.path.join(HERE, "common-tally.py")
SCENES = 33
NOT_WHOLE_BOARD = ("host", "mali")  # black by design; partial
# scenes a board drew wrong when its pictures were looked at: no row, so "no reference"
# imx8mn shadow: tools/cts/log/2026-12-30-imx8mn-glmark2-67fab7af-pictures
LEFT_OUT = {"imx8mn": ("[shadow] <default>",)}
HEADER_COLUMN_RE = re.compile(r"# ([a-z][a-z0-9_-]*):")
REDACT_RE = re.compile(r"([0-9]{1,3}\.){3}[0-9]{1,3}|/home/|/dev/tty|/Users/")
COMMIT_RE = re.compile(r"(?<![0-9a-f])[0-9a-f]{8}(?![0-9a-f])")
RECORD_RE = re.compile(r"records/[A-Za-z0-9_.-]+/[A-Za-z0-9_./-]*[A-Za-z0-9_-]")
SLICE_RE = re.compile(r"tools/cts/log/[A-Za-z0-9_](?:[A-Za-z0-9_.-]*[A-Za-z0-9_-])?")
SHA8_RE = re.compile(r"[0-9a-f]{8}")
META_COMMIT_RE = re.compile(r"^commit=([0-9a-f]{8,40})\s*$", re.M)


DUMP_RE = re.compile(r"^gm([0-9]{2})-.+\.png$")


def _load(name):
    spec = importlib.util.spec_from_file_location(name.replace("-", "_"), os.path.join(HERE, name + ".py"))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


class Refused(Exception):
    pass


def dump_row(png_path, scene):
    """one column line's text after '<column> | <scene> | ' from a frame-dump PNG"""
    fb, pp = _load("glmark2-fb"), _load("glmark2-photo-probes")
    try:
        with open(png_path, "rb") as f:
            w, h, rows = pp.decode_png(f.read())
    except (OSError, pp.Bad) as e:
        raise Refused("%s: %s" % (os.path.basename(png_path), e))
    if (w, h) != (800, 600):
        raise Refused("%s is %dx%d, not 800x600" % (os.path.basename(png_path), w, h))
    probes, crc, crcq, mean = fb.picture_value(w, h, rows)
    black = not any(any(p) for p in probes)
    for gy in range(30):
        for gx in range(40):
            q = rows[(2 * gy + 1) * h // 60][(2 * gx + 1) * w // 80 * 3:][:3]
            if any(q):
                black = False
    pr = ", ".join("%s %s" % (n, p.hex() + "ff") for n, p in zip(("c", "tl", "tr", "bl", "br"), probes))
    return "%dx%d; probes %s; crc16 %04x, crc16q %04x; mean %d %d %d; black %s" % (
        w, h, pr, crc, crcq, mean[0], mean[1], mean[2], "yes" if black else "no")


def is_record(text):
    """records/<board>/<name>, or a committed slice tools/cts/log/<slice> that exists"""
    if RECORD_RE.fullmatch(text):
        return True
    return bool(SLICE_RE.fullmatch(text)) and os.path.isdir(os.path.join(ROOT, text))


def make_row(column, scene, value, commit, record):
    return "%s | %s | %s | %s | %s" % (column, scene, value, commit, record)


def record_commit(d, override):
    """the 8-hex commit of a dump record: its meta.txt commit= line, else --commit"""
    try:
        with open(os.path.join(d, "meta.txt"), encoding="utf-8", errors="replace") as f:
            m = META_COMMIT_RE.findall(f.read())
    except OSError:
        m = []
    commit = m[-1][:8] if m else None
    if commit and override and commit != override:
        raise Refused("%s: meta.txt names commit %s, --commit says %s" % (os.path.basename(d), commit, override))
    commit = commit or override
    if not commit:
        raise Refused("%s: no commit= line in its meta.txt and no --commit" % os.path.basename(d))
    return commit


def dump_rows(src, column, order, override):
    """{scene: line} from the dump records of src (a records dir or one record), each row with
    its record's own provenance"""
    cands = {}  # NN -> (record name, record dir, png path)
    entries = [(os.path.basename(os.path.normpath(src)), src)]
    if os.path.isdir(src):
        entries += [(n, os.path.join(src, n)) for n in sorted(os.listdir(src))]
    for name, d in entries:
        if not os.path.isdir(d):
            continue
        for fn in sorted(os.listdir(d)):
            m = DUMP_RE.match(fn)
            if not m or fn.endswith(".damaged.png"):
                continue
            n = int(m.group(1))
            if not 1 <= n <= len(order):
                raise Refused("%s: scene number %d is outside 1-%d" % (fn, n, len(order)))
            if n not in cands or name >= cands[n][0]:
                cands[n] = (name, d, os.path.join(d, fn))
    if not cands:
        raise Refused("no gmNN-<name>.png in the dump records of %s" % src)
    got = {}
    for n, (name, d, path) in sorted(cands.items()):
        record = "records/%s/%s" % (column, name)
        if not RECORD_RE.fullmatch(record):
            raise Refused("record name %r is not a plain directory name" % name)
        scene = order[n - 1]
        got[scene] = make_row(column, scene, dump_row(path, scene), record_commit(d, override), record)
    return got


def usage(msg=None):
    if msg:
        print("glmark2-pictures-column: %s" % msg, file=sys.stderr)
    print(__doc__.split("\n\n")[1].rstrip(), file=sys.stderr)
    sys.exit(2)


def column_parts(lines, column):
    """(header indexes, line indexes) of a column in a table's lines"""
    head = [i for i, l in enumerate(lines) if l.startswith("# %s:" % column)]
    rows = [i for i, l in enumerate(lines) if l.startswith("%s | " % column)]
    return head, rows


def row_parts(line):
    """(column, scene, value, provenance) of a row; provenance is (commit, record), or None
    for an old row (no provenance fields)"""
    parts = line.split(" | ")
    if len(parts) == 3:
        return parts[0], parts[1], parts[2], None
    if len(parts) == 5:
        if not SHA8_RE.fullmatch(parts[3]):
            raise Refused("row of %s: provenance commit %r is not 8 hex digits" % (parts[1], parts[3]))
        if not is_record(parts[4]):
            raise Refused("row of %s: provenance record %r is not records/<board>/<name> or an existing "
                          "tools/cts/log/<slice>" % (parts[1], parts[4]))
        return parts[0], parts[1], parts[2], (parts[3], parts[4])
    raise Refused("a row is not '<column> | <scene> | <value>[ | <commit> | <record>]': %s" % line[:80])


def scene_of(line):
    return line.split(" | ", 2)[1]


def reference_order(lines, column):
    """the scene order the column must have: the host column's, else the column's own"""
    host = [scene_of(lines[i]) for i in column_parts(lines, "host")[1]]
    return host if host else [scene_of(lines[i]) for i in column_parts(lines, column)[1]]


def column_order(lines, column):
    """the scenes the column must have, in order: reference_order() without its LEFT_OUT ones"""
    return [s for s in reference_order(lines, column) if s not in LEFT_OUT.get(column, ())]


def column_size(column):
    return SCENES - len(LEFT_OUT.get(column, ()))


def redaction(text, what):
    m = REDACT_RE.search(text)
    if m:
        raise Refused("%s matches the redaction regex (%r)" % (what, m.group(0)))


def check_header(header, column):
    text = header[len("# %s:" % column):]
    redaction(header, "the header")
    if not COMMIT_RE.search(text):
        raise Refused("the header has no 8-hex commit")
    slices = SLICE_RE.findall(text)
    for s in slices:
        if not is_record(s):
            raise Refused("the header names a slice that does not exist: %s" % s)
    if not slices and not RECORD_RE.search(text):
        raise Refused("the header has no records/ or tools/cts/log/ path")


C3_RE = re.compile(r"^# imx8mp: .*looked at by eye.*[0-9a-f]{8}.*records/imx8mp/")


def check_imx8mp_header(header):
    """a new imx8mp header: measured on the Armadillo-X2 (farm rule), by eye, probe source named"""
    if "NOT looked at by eye" in header:
        raise Refused("the imx8mp header still says 'NOT looked at by eye'")
    if not C3_RE.search(header):
        raise Refused("the imx8mp header must read 'looked at by eye', then the commit, then records/imx8mp/<name>")
    if not re.search(r"\bX2\b", header):
        raise Refused("the imx8mp header must say it was measured on the X2 (Armadillo-X2)")
    if not re.search(r"KVM-approximate|framebuffer", header):
        raise Refused("the imx8mp header must say whether the probe values are "
                      "'framebuffer' (UART) or 'KVM-approximate'")


def check_scenes(scenes, order, size=SCENES):
    seen = set()
    for s in scenes:
        if s in seen:
            raise Refused("duplicate scene %s" % s)
        seen.add(s)
    missing = [s for s in order if s not in seen]
    extra = [s for s in scenes if s not in order]
    if missing:
        raise Refused("missing scene(s): %s" % "; ".join(missing))
    if extra:
        raise Refused("scene(s) not in the table's order: %s" % "; ".join(extra))
    if scenes != order:
        raise Refused("scenes are not in the host column's order")
    if len(scenes) != size:
        raise Refused("%d scenes, not %d" % (len(scenes), size))


def check_table(lines, column):
    """the column is sound; returns the number of rows that carry their provenance"""
    head, rows = column_parts(lines, column)
    if len(head) != 1:
        raise Refused("%d '# %s:' header lines, not 1" % (len(head), column))
    if len(rows) != column_size(column):
        raise Refused("%d '%s |' lines, not %d" % (len(rows), column, column_size(column)))
    check_header(lines[head[0]], column)
    prov = 0
    for i in rows:
        redaction(lines[i], "line %d" % (i + 1))
        if row_parts(lines[i])[3] is not None:
            prov += 1
    check_scenes([scene_of(lines[i]) for i in rows], column_order(lines, column), column_size(column))
    return prov


def board_columns(lines):
    """the whole-board columns of a table, from its headers and rows, in file order"""
    found = {}
    for line in lines:
        m = HEADER_COLUMN_RE.match(line)
        # the table's prose has "# <word>:" lines too: a column's header names its run
        if m and COMMIT_RE.search(line) and (RECORD_RE.search(line) or SLICE_RE.search(line)):
            found[m.group(1)] = None
        elif " | " in line and not line.startswith(("#", "animated ")):
            found[line.split(" | ", 1)[0]] = None
    return [c for c in found if c not in NOT_WHOLE_BOARD]


def check_all(table, lines):
    """--check without a column: every whole-board column; 0 when all are sound"""
    columns = board_columns(lines)
    if not columns:
        print("glmark2-pictures-column: refused: %s: no board column to check" % table, file=sys.stderr)
        return 1
    bad = 0
    for column in columns:
        try:
            prov = check_table(lines, column)
        except Refused as e:
            print("glmark2-pictures-column: refused: column %s: %s" % (column, e), file=sys.stderr)
            bad += 1
            continue
        print("glmark2-pictures-column: %s: %s ok (%d lines, %d with provenance)"
              % (table, column, column_size(column), prov))
    return 1 if bad else 0


def run_tally(src, column):
    p = subprocess.run([sys.executable, "-I", TALLY, "--gm-picture-lines", src, column],
                       stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    if p.returncode != 0:
        sys.stderr.write(p.stderr)
        sys.exit(2)
    sys.stderr.write(p.stderr)  # its notes on scenes with no value
    return [l for l in p.stdout.splitlines() if l.startswith("%s | " % column)]


def ranges(nums):
    """'6-9, 12' from [6, 7, 8, 9, 12]"""
    out, start, prev = [], None, None
    for n in nums:
        if start is not None and n == prev + 1:
            prev = n
            continue
        if start is not None:
            out.append("%d" % start if start == prev else "%d-%d" % (start, prev))
        start = prev = n
    if start is not None:
        out.append("%d" % start if start == prev else "%d-%d" % (start, prev))
    return ", ".join(out)


def header_from_rows(lines, column):
    """the imx8mp header written from the rows' own provenance"""
    _, rows = column_parts(lines, column)
    parts = [row_parts(lines[i]) for i in rows]
    old = [p[1] for p in parts if p[3] is None]
    if old:
        raise Refused("%d of %d %s rows have no provenance (old run): %s"
                      % (len(old), len(parts), column, "; ".join(old)))
    by_commit = {}  # commit -> ([scene numbers], [records]) in row order
    for n, p in enumerate(parts, 1):
        nums, recs = by_commit.setdefault(p[3][0], ([], []))
        nums.append(n)
        if p[3][1] not in recs:
            recs.append(p[3][1])
    groups = "; ".join("commit %s, scenes %s: %s" % (c, ranges(nums), ", ".join(recs))
                       for c, (nums, recs) in by_commit.items())
    return ("# %s: looked at by eye, one frame dump a scene on the Armadillo-X2 (measured on the X2, "
            "the same SoC and GPU as the i.MX8MP, standing in for the Verdin iMX8MP), read over the UART: "
            "the probes are framebuffer values, alpha ff. Each row ends with its own commit (the "
            "origin/main commit of the image) and record (gitignored, on the machine that made it); "
            "verdicts in docs/notes/imx8mp-glmark2-pictures-by-eye.md. %s." % (column, groups))


def parse_args(argv):
    pos, opt = [], {}
    flags = {"--check", "--in-place", "--header"}
    withval = {"--commit", "--record", "--header-text", "--out", "--dumps"}
    i = 0
    while i < len(argv):
        a = argv[i]
        if a in flags:
            opt[a] = True
        elif a in withval:
            if i + 1 >= len(argv):
                usage("%s needs a value" % a)
            i += 1
            opt[a] = argv[i]
        elif a.startswith("--"):
            usage("unknown option %s" % a)
        else:
            pos.append(a)
        i += 1
    if "--out" in opt and "--in-place" in opt:
        usage("--out and --in-place exclude each other")
    modes = [m for m in ("--dumps", "--header") if m in opt]
    if len(modes) > 1:
        usage("--dumps and --header exclude each other")
    if modes and "--check" in opt:
        usage("--check takes a console run or nothing, not %s" % modes[0])
    if modes and len(pos) != 2:
        usage("wrong arguments")
    if "--header" in opt:
        if pos[1] != "imx8mp":
            usage("--header writes the imx8mp header only")
        if any(k in opt for k in ("--commit", "--record", "--header-text")):
            usage("--header takes no --commit, --record or --header-text: the header comes from the rows")
    if "--dumps" in opt and any(k in opt for k in ("--record", "--header-text")):
        usage("--dumps takes each row's record from its record directory and writes no header "
              "(the imx8mp header: --header)")
    if not modes and len(pos) not in ((1, 2, 3) if "--check" in opt else (3,)):
        usage("wrong arguments")
    return pos, opt


def main(argv):
    pos, opt = parse_args(argv)
    opt["table"] = pos[0]
    table = pos[0]
    column = pos[1] if len(pos) > 1 else None  # None: --check of every column
    check = "--check" in opt
    with open(table, encoding="utf-8", newline="") as f:
        data = f.read()
    # keep every line's own ending: split on \n only, rejoin the same way
    lines = data.split("\n")
    trailing = lines[-1] == ""
    if trailing:
        lines.pop()

    if column is None:
        return check_all(table, lines)

    try:
        if check and len(pos) == 2:
            prov = check_table(lines, column)
            head, _ = column_parts(lines, column)
            print("glmark2-pictures-column: %s: %s ok (%d lines, %d with provenance, header %s)"
                  % (table, column, column_size(column), prov, lines[head[0]][:60] + "..."))
            return 0

        if "--header" in opt:
            check_table(lines, column)
            header = header_from_rows(lines, column)
            redaction(header, "the header")
            check_header(header, column)
            check_imx8mp_header(header)
            out = list(lines)
            out[column_parts(lines, column)[0][0]] = header
            check_table(out, column)
            return finish(out, trailing, opt, False, column)

        override = opt.get("--commit")
        if override is not None and not SHA8_RE.fullmatch(override):
            raise Refused("--commit is not 8 hex digits")

        if "--dumps" in opt:
            order = reference_order(lines, column)
            got = dump_rows(opt["--dumps"], column, order, override)
            head, rows = column_parts(lines, column)
            if len(head) != 1 or len(rows) != column_size(column):
                raise Refused("the table's %s column is not 1 header and %d lines" % (column, column_size(column)))
            out = list(lines)
            for i in rows:
                if scene_of(lines[i]) in got:
                    out[i] = got[scene_of(lines[i])]
            for i in rows:
                redaction(out[i], "a picture line")
            check_table(out, column)
            print("glmark2-pictures-column: %d of %d %s rows replaced from the dump records"
                  % (len(got), column_size(column), column), file=sys.stderr)
            return finish(out, trailing, opt, False, column)

        # a console run
        for k in ("--commit", "--record"):
            if k not in opt:
                usage("%s is required" % k)
        if column == "imx8mp" and "--header-text" in opt:
            usage("the imx8mp header comes from the rows (--header), not --header-text")
        if column != "imx8mp" and "--header-text" not in opt:
            usage("--header-text is required")
        commit, record = override, opt["--record"]
        if not is_record(record):
            raise Refused("--record is not records/<board>/<name> or an existing tools/cts/log/<slice>")
        redaction(record, "the record")
        head, rows = column_parts(lines, column)
        if len(head) != 1:
            raise Refused("the table has %d '# %s:' header lines, not 1" % (len(head), column))
        if len(rows) != column_size(column):
            raise Refused("the table's %s column has %d lines, not %d" % (column, len(rows), column_size(column)))
        header = lines[head[0]]
        if "--header-text" in opt:
            text = opt["--header-text"]
            redaction(text, "the header text")
            if commit not in text or record not in text:
                raise Refused("the header text does not name the commit and the record")
            header = "# %s: %s" % (column, text)
            check_header(header, column)

        new = [l + " | %s | %s" % (commit, record) for l in run_tally(pos[2], column)
               if scene_of(l) not in LEFT_OUT.get(column, ())]
        for l in new:
            redaction(l, "a picture line")
        check_scenes([scene_of(l) for l in new], column_order(lines, column), column_size(column))
        out = list(lines)
        out[head[0]] = header
        for i, l in zip(rows, new):
            out[i] = l
        check_table(out, column)
    except Refused as e:
        print("glmark2-pictures-column: refused: %s" % e, file=sys.stderr)
        return 1

    return finish(out, trailing, opt, check, column)


def finish(out, trailing, opt, check, column):
    result = "\n".join(out) + ("\n" if trailing else "")
    if check:  # --check with a run: validate only, write nothing
        print("glmark2-pictures-column: the new %s column is sound (%d lines)" % (column, column_size(column)))
    elif "--in-place" in opt:
        with open(opt["table"], "w", encoding="utf-8", newline="") as f:
            f.write(result)
    elif "--out" in opt:
        with open(opt["--out"], "w", encoding="utf-8", newline="") as f:
            f.write(result)
    else:
        sys.stdout.write(result)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
