#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-row: row: tools   glmark2-fb.py --self-test (a synthetic frame dump decoded)
# gate-row: run: no_board_env python3 -I tools/cts/glmark2-fb.py --self-test
"""Decode a glmark2 image's frame dump (CONFIG_GLMARK2_FRAME_DUMP) to a PNG.

    tools/cts/glmark2-fb.py <console log> <out.png> [--scene SUBSTRING]
    tools/cts/glmark2-fb.py --all <console log> <png directory>
    tools/cts/glmark2-fb.py --rundir <run directory> <png directory>
    tools/cts/glmark2-fb.py --self-test

The log has, per scene (driver/docs/glmark2.md, "The frame dump"):

    glmark2-fb: <scene> <w>x<h> begin
    glmark2-fb: <y> <crc16 hex> <row>                              (one per row)
    glmark2-fb: end crc32 <hex>

<row> is the row's RGB888 in base64, or "r:" and base64 of its pixels in runs
(driver/samples/zephyr/glmark2/src/gm_fb_row.h): a control byte c, then for
c < 128 c + 1 pixels as they are, for c >= 128 one pixel that stands c - 126
times. The crc16 is of the RGB888, whichever form the line has.

A lossy console can take a begin or an end line. A dump then ends where the
next one begins, where the row numbers start again, or at one of the lines the
image prints only between dumps (glmark2-picture:, -result:, -frame:, -steps:,
-counters:, -mem:, -fixed:, FPS:); one without its begin line is named by
those lines, -fixed: apart: it is a later frame of its scene, and is not
compared with a dump.
Only a loss that takes all of them and leaves the row numbers still rising
joins two dumps; the frame crc32 then differs.

A row whose line is missing, garbled, of the wrong length or whose crc16 does
not match is reported and drawn magenta; the frame crc32 and the scene's
`glmark2-picture:` line (probes, crc16 grid) are checked when every row is
good. Exit 0: a complete picture that agrees; 1: damaged or missing rows or a
disagreement (rerun the board, never patch pixels); 2: no dump in the log.

--all: every dump found in one console log is written to
<png directory>/<NN>-<slug>.png (NN: the dump's place in the log) and prints
one line: `glmark2-fb: <NN> <scene>: <w>x<h> crc32 <hex> ok` or `... damaged
(<reason>)`, with "(begin line lost)" or "(end line lost)" behind it. A
glmark2-picture: line of a scene with no dump at all is listed too. Exit 0
when every dump is good, 1 when one is damaged or missing, 2 with none.

--rundir: a mali-glmark2-run.sh run directory (log/<n>.out and .err, scenes.tsv).
Every scene whose log holds a dump is written to <png directory>/<NN>-<slug>.png
(NN: the scene's number, two digits; slug: its scene text from scenes.tsv, or
none without one) and prints one line: `glmark2-fb: <log>: <w>x<h> crc32 <hex>
ok`, `... no dump` or `... damaged (<reason>)`. Exit 0 when no dump is damaged,
whether or not some scenes have none; 1 when one is; 2 on a bad directory.
Stdlib only.
"""
import base64
import binascii
import re
import struct
import sys
import zlib

DAMAGED = (255, 0, 255)


def crc16(data, crc=0xFFFF):
    """CRC-16/CCITT-FALSE, the image's crc16_byte."""
    for b in data:
        crc ^= b << 8
        for _ in range(8):
            crc = ((crc << 1) ^ 0x1021) & 0xFFFF if crc & 0x8000 else (crc << 1) & 0xFFFF
    return crc


def write_png(path, w, h, rows):
    """rows: h byte strings of w*3 bytes."""
    raw = b"".join(b"\0" + r for r in rows)

    def chunk(tag, body):
        c = struct.pack(">I", len(body)) + tag + body
        return c + struct.pack(">I", binascii.crc32(tag + body) & 0xFFFFFFFF)

    png = (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
           + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b""))
    with open(path, "wb") as f:
        f.write(png)


BEGIN = re.compile(r"glmark2-fb: (.*) (\d+)x(\d+) begin\s*$")
END = re.compile(r"glmark2-fb: end crc32 ([0-9a-f]{8})\s*$")
ROW = re.compile(r"glmark2-fb: (\d+) ([0-9a-f]{4}) (\S+)\s*$")
# the lines the image prints after or before a dump, never inside one
BETWEEN = re.compile(r"glmark2-(?:picture|result|frame|steps|counters|mem|fixed): | FPS: \d+ FrameTime: ")
NAMES = re.compile(r"glmark2-(?:picture|frame|steps|counters): (.*?): ")


def events(text):
    """The log's lines that matter, in order: (kind, values...)."""
    out = []
    for line in text.splitlines():
        i = line.find("glmark2-fb: ")
        if i < 0:
            if BETWEEN.search(line):
                out.append(("between", line))
            continue
        line = line[i:]
        m = BEGIN.match(line)
        if m:
            out.append(("begin", m.group(1), int(m.group(2)), int(m.group(3))))
            continue
        m = END.match(line)
        if m:
            out.append(("end", int(m.group(1), 16)))
            continue
        m = ROW.match(line)
        if m:
            out.append(("row", int(m.group(1)), int(m.group(2), 16), m.group(3), line))
        elif line.startswith("glmark2-fb: end absent"):
            out.append(("absent", line))
        else:
            out.append(("bad", line))
    return out


def drop_garbled_numbers(ev):
    """A row number is under no crc16. One that the rows on both sides of it
    pass over is a garbled line, not the start of another dump."""
    at = [i for i, e in enumerate(ev) if e[0] != "bad"]
    for p, i, n in zip(at, at[1:], at[2:]):
        if ev[p][0] == ev[i][0] == ev[n][0] == "row":
            before, y, after = ev[p][1], ev[i][1], ev[n][1]
            if (before < after <= before + 4 and not before < y < after
                    and after != y + 1 and y != before + 1):
                ev[i] = ("bad", ev[i][4])
    return ev


def split(text):
    """-> (the log's dumps in order, picture lines of no dump's scene)"""
    dumps, waiting, orphans = [], [], []
    cur = None

    def new(name, w, h):
        d = {"scene": name, "w": w, "h": h, "begin": w is not None, "lines": {},
             "last": -1, "end": None, "bad": waiting[:], "pics": []}
        del waiting[:]
        dumps.append(d)
        return d

    for e in drop_garbled_numbers(events(text)):
        if e[0] == "begin":
            cur = new(*e[1:])
        elif e[0] == "row":
            y = e[1]
            if cur is None or y <= cur["last"]:
                cur = new(None, None, None)
            cur["lines"][y] = (e[2], e[3])
            if cur["h"] is None or y < cur["h"]:
                cur["last"] = y
        elif e[0] == "end":
            if cur is None:
                cur = new(None, None, None)
            cur["end"] = e[1]
            cur = None
        elif e[0] == "between":
            cur = None
            if dumps:
                d = dumps[-1]
                m = NAMES.search(e[1])
                if m and d["scene"] is None:
                    d["scene"] = m.group(1)
                j = e[1].find("glmark2-picture: ")
                if j >= 0:
                    d["pics"].append(e[1][j + len("glmark2-picture: "):])
            elif "glmark2-picture: " in e[1]:
                m = NAMES.search(e[1])
                if m:
                    orphans.append(m.group(1))
        else:  # "bad", "absent": of the open dump, else of the next one
            (waiting if cur is None else cur["bad"]).append(e[1][:60])
            if e[0] == "absent":
                cur = None
    if dumps:
        dumps[-1]["bad"] += waiting
    for d in dumps:
        for line in d["pics"]:
            if d["scene"] is not None and not line.startswith(d["scene"] + ": "):
                orphans.append(line.split(": ")[0])
    return dumps, orphans


def row_bytes(text):
    """The RGB888 of one row's text, either form; ValueError when it is none."""
    packed = text.startswith("r:")
    data = base64.b64decode(text[2:] if packed else text, validate=True)
    if not packed:
        return data
    out, i = [], 0
    while i < len(data):
        c = data[i]
        n = 3 * (c + 1) if c < 128 else 3
        if i + 1 + n > len(data):
            raise ValueError("a run is cut short")
        chunk = data[i + 1:i + 1 + n]
        out.append(chunk if c < 128 else chunk * (c - 126))
        i += 1 + n
    return b"".join(out)


def rows_of(d, size):
    """One dump of split() -> (w, h, rows (None where bad), problems). size:
    (w, h) of the log's other dumps, for one without its begin line."""
    w, h = d["w"], d["h"]
    decoded, why = {}, {}
    for y, (_, text) in d["lines"].items():
        try:
            decoded[y] = row_bytes(text)
        except (binascii.Error, ValueError):
            why[y] = "row %d not base64 or runs" % y
    if w is None:
        if size is None:
            lengths = [len(r) // 3 for r in decoded.values()]
            size = (max(set(lengths), key=lengths.count) if lengths else 1,
                    max(d["lines"], default=0) + 1)
        w, h = size
    rows, problems = [], []
    for y in range(h):
        got = d["lines"].get(y)
        row = decoded.get(y)
        if got is None:
            problems.append("row %d missing" % y)
        elif row is None:
            problems.append(why[y])
        elif len(row) != w * 3:
            problems.append("row %d has %d bytes, not %d" % (y, len(row), w * 3))
            row = None
        elif crc16(row) != got[0]:
            problems.append("row %d crc16 differs" % y)
            row = None
        rows.append(row)
    for y in sorted(d["lines"]):
        if y >= h:
            problems.append("row %d is outside the %d rows" % (y, h))
    if d["bad"]:
        problems.append("%d unreadable fb line(s), first: %r" % (len(d["bad"]), d["bad"][0]))
    return w, h, rows, problems


def picture_of(d):
    key = "%s: " % d["scene"]
    pic = None
    for line in d["pics"]:
        if line.startswith(key):
            pic = line[len(key):].strip()
    return pic


def common_size(dumps):
    sizes = [(d["w"], d["h"]) for d in dumps if d["begin"]]
    return max(set(sizes), key=sizes.count) if sizes else None


def decode(text, scene=None):
    """-> (scene, w, h, rows (None where bad), problems, end crc32 or None, picture text or None)"""
    dumps = split(text)[0]
    size = common_size(dumps)
    if scene is not None:
        # the full scene string (name and options) picks its own dump; a
        # shorter text is a substring match, as before
        exact = [d for d in dumps if d["scene"] == scene]
        dumps = exact or [d for d in dumps if scene in (d["scene"] or "")]
    if not dumps:
        return None
    d = dumps[-1]
    w, h, rows, problems = rows_of(d, size)
    return d["scene"] or "(unnamed)", w, h, rows, problems, d["end"], picture_of(d)


def judge(w, h, rows, problems, end, pic):
    """-> (why the dump is damaged or None, frame crc32 of good rows or None)"""
    if problems:
        more = "" if len(problems) == 1 else " and %d more" % (len(problems) - 1)
        return problems[0] + more, None
    if end is None:
        return "no end line", None
    crc = binascii.crc32(b"".join(rows)) & 0xFFFFFFFF
    if crc != end:
        return "frame crc32 %08x, board %08x" % (crc, end), crc
    if pic is not None:
        diff = check_picture(w, h, rows, pic)
        if diff:
            return "picture value differs: " + diff[0], crc
    return None, crc


def picture_value(w, h, rows):
    """The image's capture_picture over the decoded rows (RGB; alpha reads ff)."""
    def px(x, y):
        return rows[y][x * 3:x * 3 + 3]

    pts = [(w // 2, h // 2), (w // 4, h // 4), (w * 3 // 4, h // 4), (w // 4, h * 3 // 4),
           (w * 3 // 4, h * 3 // 4)]
    probes = [px(x, y) for x, y in pts]
    c = cq = 0xFFFF
    s = [0, 0, 0]
    for gy in range(30):
        for gx in range(40):
            q = px((2 * gx + 1) * w // 80, (2 * gy + 1) * h // 60)
            c = crc16(q, c)
            cq = crc16(bytes(v >> 4 for v in q), cq)
            for i in range(3):
                s[i] += q[i]
    return probes, c, cq, [v // 1200 for v in s]


def check_picture(w, h, rows, pic):
    """Compare with a `glmark2-picture:` text; -> list of disagreements."""
    probes, c, cq, mean = picture_value(w, h, rows)
    out = []
    m = re.search(r"probes c (\w+), tl (\w+), tr (\w+), bl (\w+), br (\w+); crc16 (\w+), "
                  r"crc16q (\w+); mean (\d+) (\d+) (\d+)", pic)
    if not m:
        return ["the picture line is not readable: " + pic]
    for name, p, want in zip(("c", "tl", "tr", "bl", "br"), probes, m.groups()[:5]):
        if p.hex() != want[:6]:
            out.append("probe %s: dump %s, picture %s" % (name, p.hex(), want[:6]))
    if "%04x" % c != m.group(6):
        out.append("crc16: dump %04x, picture %s" % (c, m.group(6)))
    if "%04x" % cq != m.group(7):
        out.append("crc16q: dump %04x, picture %s" % (cq, m.group(7)))
    if [str(v) for v in mean] != list(m.groups()[7:]):
        out.append("mean: dump %s, picture %s" % (mean, m.groups()[7:]))
    return out


def run(log, png, scene=None):
    with open(log, errors="replace") as f:
        r = decode(f.read(), scene)
    if r is None:
        print("no glmark2-fb dump in " + log)
        return 2
    name, w, h, rows, problems, end, pic = r
    bad = sum(1 for x in rows if x is None)
    write_png(png, w, h, [x if x is not None else bytes(DAMAGED) * w for x in rows])
    print("%s: %dx%d, %d of %d rows good -> %s" % (name, w, h, h - bad, h, png))
    for p in problems[:40]:
        print("  damaged: " + p)
    if len(problems) > 40:
        print("  ... %d more" % (len(problems) - 40))
    if bad or problems:
        print("rerun the board for the damaged rows; pixels are never patched")
        return 1
    crc = binascii.crc32(b"".join(rows)) & 0xFFFFFFFF
    if end is None:
        print("  no end line (the log stops early)")
        return 1
    if crc != end:
        print("  frame crc32 differs: decoded %08x, board %08x" % (crc, end))
        return 1
    print("frame crc32 %08x agrees" % crc)
    if pic is None:
        print("no glmark2-picture line for this scene in the log: picture value not compared")
        return 0
    diff = check_picture(w, h, rows, pic)
    for d in diff:
        print("  picture value differs: " + d)
    if diff:
        return 1
    print("picture value agrees: probes, crc16, crc16q and mean of the dump match the board's line")
    return 0


def slug(text):
    return re.sub(r"[^a-z0-9]+", "-", text.lower()).strip("-")[:48]


def run_dir(rundir, pngdir):
    import os
    logdir = os.path.join(rundir, "log")
    if not os.path.isdir(logdir):
        print("glmark2-fb: no log directory in " + rundir)
        return 2
    scenes = {}
    try:
        with open(os.path.join(rundir, "scenes.tsv"), errors="replace") as f:
            rows = [x.split("\t")[0] for x in f.read().splitlines()]
        for n, scene in enumerate(rows[1:] if rows and rows[0] == "scene" else rows, 1):
            scenes[n] = scene
    except OSError:
        pass
    ids = {}
    for fn in os.listdir(logdir):
        stem, _, ext = fn.rpartition(".")
        if stem.isdigit() and ext in ("out", "err"):
            ids.setdefault(int(stem), []).append(fn)
    os.makedirs(pngdir, exist_ok=True)
    rc = 0
    for n in sorted(ids):
        fns = sorted(ids[n])
        name = fns[0] if len(fns) == 1 else "%d.out" % n
        text = ""
        for fn in fns:
            with open(os.path.join(logdir, fn), errors="replace") as f:
                text += f.read() + "\n"
        r = decode(text)
        if r is None:
            print("glmark2-fb: %s: no dump" % name)
            continue
        _, w, h, rows, problems, end, pic = r
        reason = judge(w, h, rows, problems, end, pic)[0]
        s = slug(scenes.get(n, ""))
        png = os.path.join(pngdir, "%02d%s.png" % (n, "-" + s if s else ""))
        write_png(png, w, h, [x if x is not None else bytes(DAMAGED) * w for x in rows])
        if reason:
            print("glmark2-fb: %s: damaged (%s)" % (name, reason))
            rc = 1
        else:
            print("glmark2-fb: %s: %dx%d crc32 %08x ok" % (name, w, h, end))
    return rc


def run_all(log, pngdir):
    import os
    with open(log, errors="replace") as f:
        dumps, orphans = split(f.read())
    if not dumps:
        print("no glmark2-fb dump in " + log)
        return 2
    size = common_size(dumps)
    os.makedirs(pngdir, exist_ok=True)
    rc = 0
    for n, d in enumerate(dumps, 1):
        w, h, rows, problems = rows_of(d, size)
        reason, crc = judge(w, h, rows, problems, d["end"], picture_of(d))
        lost = [what for what, gone in (("begin", not d["begin"]), ("end", d["end"] is None)) if gone]
        note = " (%s line lost)" % " and ".join(lost) if lost else ""
        s = slug(d["scene"] or "unnamed")
        write_png(os.path.join(pngdir, "%02d-%s.png" % (n, s)), w, h,
                  [x if x is not None else bytes(DAMAGED) * w for x in rows])
        what = "glmark2-fb: %02d %s: " % (n, d["scene"] or "(unnamed)")
        if reason:
            print(what + "damaged (%s)%s" % (reason, note))
            rc = 1
        else:
            print(what + "%dx%d crc32 %08x ok%s" % (w, h, crc, note))
    for name in orphans:
        print("glmark2-fb: %s: picture line, no dump" % name)
        rc = 1
    return rc


def self_test():
    import os
    import tempfile
    w, h = 80, 60
    rows = [bytes((x * 3 + y) & 255 if c == 0 else (y * 4) & 255 if c == 1 else x & 255
                  for x in range(w) for c in range(3)) for y in range(h)]
    probes, c, cq, mean = picture_value(w, h, rows)
    pic = ("%dx%d; probes c %s00, tl %s00, tr %s00, bl %s00, br %s00; crc16 %04x, crc16q %04x; "
           "mean %d %d %d; black no" % ((w, h) + tuple(p.hex() for p in probes) + (c, cq) + tuple(mean)))
    lines = ["noise", "glmark2-fb: [a] b=c %dx%d begin" % (w, h)]
    for y, r in enumerate(rows):
        lines.append("[0.1] glmark2-fb: %d %04x %s" % (y, crc16(r), base64.b64encode(r).decode()))
    lines.append("glmark2-fb: end crc32 %08x" % (binascii.crc32(b"".join(rows)) & 0xFFFFFFFF))
    lines.append("glmark2-picture: [a] b=c: " + pic)
    d = tempfile.mkdtemp(prefix="glmark2-fb.")
    log, png = os.path.join(d, "log"), os.path.join(d, "out.png")
    ok = True

    def expect(what, got, want):
        nonlocal ok
        if got != want:
            ok = False
            print("FAIL %s: got %r, want %r" % (what, got, want))

    def put(ls):
        with open(log, "w") as f:
            f.write("\n".join(ls) + "\n")

    put(lines)
    expect("clean log", run(log, png), 0)
    with open(png, "rb") as f:
        data = f.read()
    expect("png signature", data[:8], b"\x89PNG\r\n\x1a\n")
    expect("png size", struct.unpack(">II", data[16:24]), (w, h))
    raw = zlib.decompress(data[data.index(b"IDAT") + 4:data.index(b"IEND") - 8])
    expect("png pixels", raw[1:1 + w * 3], rows[0])
    # serial-observation logs: CRLF, a prefix column, console lines between rows
    # and a NUL at a reconnect decode to the same picture; a cut row never does
    def png_of(ls):
        put(ls)
        rc = run(log, png)
        with open(png, "rb") as f:
            return rc, f.read()

    want = png_of(lines)
    expect("crlf log", png_of([x + "\r" for x in lines]), want)
    pre = "[2026-11-15 10:00:00.123] "
    expect("prefixed log", png_of([pre + x for x in lines]), want)
    mixed = []
    for i, x in enumerate(lines):
        mixed.append(x)
        if i % 7 == 3:
            mixed.append("\x00\x00uart:~$ heartbeat %d\r" % i)
    mixed.insert(len(lines) // 2, "\x00" + pre + "[00:00:01.000,000] <inf> gpu: stray")
    expect("interleaved log", png_of([x + "\r" for x in mixed]), want)
    nul = list(lines)
    nul[5] = "\x00\x00" + pre + nul[5]
    expect("nul at reconnect", png_of(nul), want)
    cut = [pre + x + "\r" for x in lines]
    cut[12] = cut[12][:-8]  # one row cut short
    rc, _ = png_of(cut)
    expect("truncated row exits 1", rc, 1)
    r = decode("\n".join(cut))
    expect("truncated row is damaged", [y for y, x in enumerate(r[3]) if x is None], [10])
    cut = [x + "\r" for x in lines]
    cut[12] = cut[12][:30]  # cut inside the base64 text
    expect("row cut mid-line exits 1", png_of(cut)[0], 1)
    bad = list(lines)
    del bad[10]  # row 8 lost
    bad[20] = bad[20][:30] + "A" + bad[20][31:]  # row 19 garbled
    put(bad)
    expect("damaged log", run(log, png), 1)
    r = decode("\n".join(bad))
    expect("damaged rows", [y for y, x in enumerate(r[3]) if x is None], [8, 19])
    bad = [x.replace("probes c", "probes c ff", 1) if x.startswith("glmark2-picture") else x
           for x in lines]
    put(bad)
    expect("picture disagrees", run(log, png), 1)
    # a damaged end line is counted, not read as a clean dump
    bad = [x[:-3] if x.startswith("glmark2-fb: end") else x for x in lines]
    put(bad)
    expect("damaged end line exits 1", run(log, png), 1)
    r = decode("\n".join(bad))
    expect("damaged end line is a problem", len(r[4]), 1)
    # the picture value comes from the decoded dump's own run only
    pics = [x for x in lines if x.startswith("glmark2-picture")]
    other = [x.replace("probes c", "probes c ff", 1) for x in pics]
    nopic = [x for x in lines if not x.startswith("glmark2-picture")]
    expect("picture of the first run is not taken",
           decode("\n".join(lines + other + nopic))[6], None)
    expect("picture before its begin is not taken",
           decode("\n".join(pics + nopic))[6], None)
    expect("picture of the decoded run",
           decode("\n".join(other + lines))[6], decode("\n".join(lines))[6])
    put(["nothing"])
    expect("no dump", run(log, png), 2)
    # --rundir: two scenes with dumps, one without, one damaged
    import io
    import contextlib
    rd = os.path.join(d, "run")
    os.makedirs(os.path.join(rd, "log"))
    with open(os.path.join(rd, "scenes.tsv"), "w") as f:
        f.write("scene\tcommit\n[build] use-vbo=false\tx\n[texture] t=1\tx\n[shading]\tx\n[jellyfish]\tx\n")
    dam = list(lines)
    del dam[10]
    for n, ls in ((1, lines), (2, lines), (3, ["no dump here"]), (4, dam)):
        with open(os.path.join(rd, "log", "%d.out" % n), "w") as f:
            f.write("\n".join(ls) + "\n")
    open(os.path.join(rd, "log", "3.err"), "w").close()
    pd = os.path.join(d, "pngs")
    buf = io.StringIO()
    with contextlib.redirect_stdout(buf):
        rc = run_dir(rd, pd)
    out = buf.getvalue().splitlines()
    expect("rundir exit (a damaged dump)", rc, 1)
    ok_line = "%dx%d crc32 %08x ok" % (w, h, binascii.crc32(b"".join(rows)) & 0xFFFFFFFF)
    expect("rundir lines", [x.split(" (")[0] for x in out],
           ["glmark2-fb: 1.out: " + ok_line, "glmark2-fb: 2.out: " + ok_line,
            "glmark2-fb: 3.out: no dump", "glmark2-fb: 4.out: damaged"])
    expect("rundir pngs", sorted(os.listdir(pd)),
           ["01-build-use-vbo-false.png", "02-texture-t-1.png", "04-jellyfish.png"])
    with open(os.path.join(pd, "01-build-use-vbo-false.png"), "rb") as f:
        expect("rundir png", f.read(8), b"\x89PNG\r\n\x1a\n")
    os.remove(os.path.join(rd, "log", "4.out"))
    with contextlib.redirect_stdout(io.StringIO()):
        expect("rundir exit (none damaged, one no dump)", run_dir(rd, pd), 0)
        expect("rundir bad directory", run_dir(os.path.join(d, "nope"), pd), 2)
    # the runs form: the same picture, and a damaged line costs its own row
    def packed(r):
        out = bytearray()
        for x in range(0, len(r), 3 * 128):
            chunk = r[x:x + 3 * 128]
            out += bytes([len(chunk) // 3 - 1]) + chunk
        return "r:" + base64.b64encode(bytes(out)).decode()

    def dump(name, rs, form):
        return (["glmark2-fb: %s %dx%d begin" % (name, w, h)]
                + ["glmark2-fb: %d %04x %s" % (y, crc16(r), form(r)) for y, r in enumerate(rs)]
                + ["glmark2-fb: end crc32 %08x" % (binascii.crc32(b"".join(rs)) & 0xFFFFFFFF)])

    def raw(r):
        return base64.b64encode(r).decode()

    flat = [bytes((y, 9, 200)) * w for y in range(h)]
    runs = lambda r: "r:" + base64.b64encode(bytes((126 + w,)) + r[:3]).decode()
    expect("runs of a flat row", decode("\n".join(dump("[f] x", flat, runs)))[3:5], (flat, []))
    expect("literal runs", decode("\n".join(dump("[r] x", rows, packed)))[3:5], (rows, []))
    bad = dump("[f] x", flat, runs)
    bad[5] = bad[5][:-4]
    expect("a cut runs row costs itself",
           [y for y, x in enumerate(decode("\n".join(bad))[3]) if x is None], [4])

    # --all: two scenes, the first's end and the second's begin and first rows lost
    pics = lambda name, rs: "glmark2-picture: %s: %dx%d; probes c %s00, tl %s00, tr %s00, bl %s00, br %s00; crc16 %04x, crc16q %04x; mean %d %d %d; black no" % (
        (name, w, h) + tuple(p.hex() for p in picture_value(w, h, rs)[0]) + picture_value(w, h, rs)[1:3]
        + tuple(picture_value(w, h, rs)[3]))
    a, b = dump("[a] x", rows, raw), dump("[b] y", flat, runs)
    tail = ["[b] y: FPS: 1 FrameTime: 1.000 ms", pics("[b] y", flat)]
    joined = a[:-4] + b[4:] + tail
    got, orphans = split("\n".join(joined))
    expect("two dumps without the boundary", [(x["scene"], x["begin"], x["end"] is None) for x in got],
           [("[a] x", True, True), ("[b] y", False, False)])
    expect("no row goes to the neighbour",
           [sorted(x["lines"]) for x in got], [list(range(h - 3)), list(range(3, h))])
    put(joined)
    pd = os.path.join(d, "all")
    buf = io.StringIO()
    with contextlib.redirect_stdout(buf):
        rc = run_all(log, pd)
    expect("--all exit", rc, 1)
    expect("--all lines", buf.getvalue().splitlines(),
           ["glmark2-fb: 01 [a] x: damaged (row %d missing and 2 more) (end line lost)" % (h - 3),
            "glmark2-fb: 02 [b] y: damaged (row 0 missing and 2 more) (begin line lost)"])
    expect("--all pngs", sorted(os.listdir(pd)), ["01-a-x.png", "02-b-y.png"])
    # only the boundary lines lost, every row there: named, and both good
    joined = a[:-1] + [pics("[a] x", rows)] + b[1:] + tail
    put(joined)
    buf = io.StringIO()
    with contextlib.redirect_stdout(buf):
        run_all(log, pd)
    expect("--all with whole rows", [x.split(" crc32")[0] for x in buf.getvalue().splitlines()],
           ["glmark2-fb: 01 [a] x: damaged (no end line) (end line lost)",
            "glmark2-fb: 02 [b] y: %dx%d" % (w, h)])
    # a whole dump lost, its picture line left
    put(a + [pics("[a] x", rows)] + tail)
    buf = io.StringIO()
    with contextlib.redirect_stdout(buf):
        rc = run_all(log, pd)
    expect("--all lost dump", (rc, buf.getvalue().splitlines()[-1]),
           (1, "glmark2-fb: [b] y: picture line, no dump"))
    # the fixed-time frames come after every scene's dump: they end an open dump,
    # and neither name one nor stand for its picture
    fixed = ["glmark2-fixed: [a] x: at 9750 ms: " + pics("[b] y", flat).split(": ", 2)[2],
             "glmark2-fixed: [b] y: at 9750 ms: absent (the set-up failed)"]
    whole = a + [pics("[a] x", rows)] + b + tail
    got = []
    for ls in (whole, whole + fixed):
        put(ls)
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            got.append((run_all(log, pd), buf.getvalue()))
    expect("--all with fixed-time lines", got[1], got[0])
    expect("--all with fixed-time lines exit", got[1][0], 0)
    got, orphans = split("\n".join(b[1:-1] + fixed + b[-1:]))
    expect("a fixed-time line ends a dump and does not name it",
           ([(x["scene"], x["end"] is None, x["pics"]) for x in got], orphans),
           ([(None, True, []), (None, False, [])], []))
    # a garbled row number is one bad line, not a new dump
    for number in ("1", "1112"):
        bad = list(a)
        bad[13] = bad[13].replace("glmark2-fb: 12 ", "glmark2-fb: %s " % number)
        got = split("\n".join(bad))[0]
        expect("garbled number " + number, (len(got), sorted(got[0]["lines"])),
               (1, [y for y in range(h) if y != 12]))
    print("self-test: " + ("ok" if ok else "FAILED"))
    return 0 if ok else 1


def main(argv):
    if argv[1:] == ["--self-test"]:
        return self_test()
    if len(argv) == 4 and argv[1] == "--all":
        return run_all(argv[2], argv[3])
    if len(argv) == 4 and argv[1] == "--rundir":
        return run_dir(argv[2], argv[3])
    scene = None
    if "--scene" in argv:
        i = argv.index("--scene")
        scene = argv[i + 1]
        del argv[i:i + 2]
    if len(argv) != 3:
        print(__doc__)
        return 2
    return run(argv[1], argv[2], scene)


if __name__ == "__main__":
    sys.exit(main(sys.argv))
