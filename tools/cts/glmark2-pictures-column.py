#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
r"""Replace one column of tools/cts/glmark2-pictures.txt from a glmark2 run.

Usage:
  glmark2-pictures-column.py <table> <column> <console log or run dir>
      --commit <8 hex> --record records/<board>/<name> --header-text <text>
      [--out <file> | --in-place] [--check]
  glmark2-pictures-column.py <table> <column> --check
  glmark2-pictures-column.py <table> <column> --dumps <records dir>
      [--out <file> | --in-place]
  glmark2-pictures-column.py <table> <column> --dumps <records dir>
      --commit <8 hex> --record records/<board>/<name> --header-text <text>
      [--out <file> | --in-place]

The 33 lines come from `common-tally.py --gm-picture-lines <src> <column>`
(this tool does not parse the console itself). They must be exactly the 33
default scenes, in the order of the table's host column (of the existing
column when the table has no host column), each once. The column's lines and
its single "# <column>:" header are replaced in place; every other line is
kept byte for byte. Without --out and --in-place the new table goes to stdout.

Refused (exit 1): a header text without the commit and the record, a commit
that is not 8 hex digits, a record that is not under records/, a missing,
extra or duplicate scene, a scene out of order, and any text (header or
line) matching the redaction regex
  ([0-9]{1,3}\.){3}[0-9]{1,3}|/home/|/dev/tty|/Users/

For the imx8mp column the new header must also read "looked at by eye", then the
commit, then records/imx8mp/<name> (acceptance c3), contain no "NOT looked at by
eye", say "X2" (measured on the Armadillo-X2) and name the probe source
("framebuffer" for UART values, "KVM-approximate" for KVM screenshots).

--dumps takes the rows from frame-dump records instead of a console
(tools/cts/imx8mp-glmark2-dumps.sh run/take): <records dir> holds one record
directory per scene, <stamp>-gmNN-<name>-<sha8>/ with gmNN-<name>.png (or is
one such record). NN is the scene's place in the table's order; of several
records of one scene the last stamp wins; a *.damaged.png is ignored. Each
row is computed from the PNG with the board's own probe points (centre and the
four quarter points, the 40x30 grid: crc16, crc16q, mean, black), in the
format of the console's "glmark2-picture:" lines (alpha ff). A PNG that is not
the 800x600 of the glmark2 scenes is refused. Without header options this is
a partial run: only the rows of the scenes that have a record are replaced,
every other line, the header included, is kept byte for byte (the imx8mp
header keeps saying "NOT looked at by eye"). With --commit, --record and
--header-text (the imx8mp header rules above) it is the header step: refused,
and nothing written, unless all 33 scenes have a record in <records dir>.

--check validates the column of an existing table only: 33 lines in the host
column's order, one header with an 8-hex commit and a records/ path, nothing
matching the redaction regex. It prints the state; exit 0 when it is sound,
1 when not. Exit 2 for a usage error or a run with no picture lines.
"""

import importlib.util
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
TALLY = os.path.join(HERE, "common-tally.py")
SCENES = 33
REDACT_RE = re.compile(r"([0-9]{1,3}\.){3}[0-9]{1,3}|/home/|/dev/tty|/Users/")
COMMIT_RE = re.compile(r"(?<![0-9a-f])[0-9a-f]{8}(?![0-9a-f])")
RECORD_RE = re.compile(r"records/[A-Za-z0-9_.-]+/[A-Za-z0-9_./-]*[A-Za-z0-9_-]")


DUMP_RE = re.compile(r"^gm([0-9]{2})-.+\.png$")


def _load(name):
    spec = importlib.util.spec_from_file_location(name.replace("-", "_"), os.path.join(HERE, name + ".py"))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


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


def dump_rows(src, column, order):
    """{scene: line} from the dump records of src (a records dir or one record)"""
    cands = {}  # NN -> (record name, png path)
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
                cands[n] = (name, os.path.join(d, fn))
    if not cands:
        raise Refused("no gmNN-<name>.png in the dump records of %s" % src)
    return {order[n - 1]: "%s | %s | %s" % (column, order[n - 1], dump_row(path, order[n - 1]))
            for n, (_, path) in sorted(cands.items())}


class Refused(Exception):
    pass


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


def scene_of(line):
    return line.split(" | ", 2)[1]


def reference_order(lines, column):
    """the scene order the column must have: the host column's, else the column's own"""
    host = [scene_of(lines[i]) for i in column_parts(lines, "host")[1]]
    return host if host else [scene_of(lines[i]) for i in column_parts(lines, column)[1]]


def redaction(text, what):
    m = REDACT_RE.search(text)
    if m:
        raise Refused("%s matches the redaction regex (%r)" % (what, m.group(0)))


def check_header(header, column):
    text = header[len("# %s:" % column):]
    redaction(header, "the header")
    if not COMMIT_RE.search(text):
        raise Refused("the header has no 8-hex commit")
    if not RECORD_RE.search(text):
        raise Refused("the header has no records/ path")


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


def check_scenes(scenes, order):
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
    if len(scenes) != SCENES:
        raise Refused("%d scenes, not %d" % (len(scenes), SCENES))


def check_table(lines, column):
    head, rows = column_parts(lines, column)
    if len(head) != 1:
        raise Refused("%d '# %s:' header lines, not 1" % (len(head), column))
    if len(rows) != SCENES:
        raise Refused("%d '%s |' lines, not %d" % (len(rows), column, SCENES))
    check_header(lines[head[0]], column)
    for i in rows:
        redaction(lines[i], "line %d" % (i + 1))
    check_scenes([scene_of(lines[i]) for i in rows], reference_order(lines, column))


def run_tally(src, column):
    p = subprocess.run([sys.executable, "-I", TALLY, "--gm-picture-lines", src, column],
                       stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    if p.returncode != 0:
        sys.stderr.write(p.stderr)
        sys.exit(2)
    sys.stderr.write(p.stderr)  # its notes on scenes with no value
    return [l for l in p.stdout.splitlines() if l.startswith("%s | " % column)]


def replace(lines, column, new, header):
    head, rows = column_parts(lines, column)
    if len(head) != 1:
        raise Refused("the table has %d '# %s:' header lines, not 1" % (len(head), column))
    if len(rows) != SCENES:
        raise Refused("the table's %s column has %d lines, not %d" % (column, len(rows), SCENES))
    out = list(lines)
    out[head[0]] = header
    for i, l in zip(rows, new):
        out[i] = l
    return out


def main(argv):
    pos, opt = [], {}
    flags = {"--check", "--in-place"}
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
    opt["table"] = pos[0] if pos else None
    check = "--check" in opt
    if "--dumps" in opt and not check:
        pos.append(opt["--dumps"])
    if len(pos) not in ((2, 3) if check else (3,)):
        usage("wrong arguments")
    if "--out" in opt and "--in-place" in opt:
        usage("--out and --in-place exclude each other")
    table, column = pos[0], pos[1]
    with open(table, encoding="utf-8", newline="") as f:
        data = f.read()
    # keep every line's own ending: split on \n only, rejoin the same way
    lines = data.split("\n")
    trailing = lines[-1] == ""
    if trailing:
        lines.pop()

    try:
        if check and len(pos) == 2:
            check_table(lines, column)
            head, _ = column_parts(lines, column)
            print("glmark2-pictures-column: %s: %s ok (%d lines, header %s)"
                  % (table, column, SCENES, lines[head[0]][:60] + "..."))
            return 0

        if "--dumps" in opt and not any(k in opt for k in ("--commit", "--record", "--header-text")):
            order = reference_order(lines, column)
            got = dump_rows(opt["--dumps"], column, order)
            head, rows = column_parts(lines, column)
            if len(head) != 1 or len(rows) != SCENES:
                raise Refused("the table's %s column is not 1 header and %d lines" % (column, SCENES))
            out = list(lines)
            for i in rows:
                if scene_of(lines[i]) in got:
                    out[i] = got[scene_of(lines[i])]
            for i in rows:
                redaction(out[i], "a picture line")
            check_table(out, column)
            print("glmark2-pictures-column: %d of %d %s rows replaced from the dump records"
                  % (len(got), SCENES, column), file=sys.stderr)
            return finish(out, trailing, opt, False, column)
        for k in ("--commit", "--record", "--header-text"):
            if k not in opt:
                usage("%s is required" % k)
        commit, record, text = opt["--commit"], opt["--record"], opt["--header-text"]
        if not re.fullmatch(r"[0-9a-f]{8}", commit):
            raise Refused("--commit is not 8 hex digits")
        if not re.fullmatch(r"records/.+", record):
            raise Refused("--record is not under records/")
        redaction(text, "the header text")
        redaction(record, "the record")
        if commit not in text or record not in text:
            raise Refused("the header text does not name the commit and the record")
        header = "# %s: %s" % (column, text)
        check_header(header, column)
        if column == "imx8mp":
            check_imx8mp_header(header)

        if "--dumps" in opt:
            order = reference_order(lines, column)
            got = dump_rows(opt["--dumps"], column, order)
            if len(got) != SCENES:
                raise Refused("%d of %d scenes have a dump record: the header step needs all of them"
                              % (len(got), SCENES))
            new = [got[s] for s in order]
        else:
            new = run_tally(pos[2], column)
        for l in new:
            redaction(l, "a picture line")
        check_scenes([scene_of(l) for l in new], reference_order(lines, column))
        out = replace(lines, column, new, header)
        check_table(out, column)
    except Refused as e:
        print("glmark2-pictures-column: refused: %s" % e, file=sys.stderr)
        return 1

    return finish(out, trailing, opt, check, column)


def finish(out, trailing, opt, check, column):
    result = "\n".join(out) + ("\n" if trailing else "")
    if check:  # --check with a run: validate only, write nothing
        print("glmark2-pictures-column: the new %s column is sound (%d lines)" % (column, SCENES))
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
