#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
#
# compare.py on synthetic logs: lines drawn here by point sampling as the
# strict rectangle and as the axis-aligned parallelogram, and damaged logs.
# gate-row: row: tools   ms_wide_line compare.py (synthetic pictures of both line shapes, damaged logs)
# gate-row: run: python3 -I tools/probes/armadillo_x2/ms_wide_line/compare_selftest.py
"""Self-test of compare.py; no argument, exit 0 when every check holds."""
import contextlib
import io
import math
import os
import sys
import tempfile
import zlib

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import compare  # noqa: E402

SIZE = 64
# a rotated grid, one of the places a GPU may have its four samples
GRID = ((0.375, 0.125), (0.875, 0.375), (0.125, 0.625), (0.625, 0.875))
CENTRE = ((0.5, 0.5),)
LINES = {
    "horizontal": ((12.3, 32.2), (51.6, 32.2)),
    "vertical": ((32.2, 12.3), (32.2, 51.6)),
    "diagonal": ((14.3, 15.1), (48.9, 49.7)),
    "shallow": ((10.3, 24.2), (53.7, 37.4)),
}
failures = []


def check(what, ok):
    if not ok:
        failures.append(what)
        print("FAIL %s" % what)


def corners(p0, p1, width, drawn):
    """The four corners, written out from the definition of each shape."""
    dx, dy = p1[0] - p0[0], p1[1] - p0[1]
    length = math.hypot(dx, dy)
    ox, oy = {"strict": (-dy / length * width / 2, dx / length * width / 2),
              "axis": (0, width / 2) if abs(dx) > abs(dy) - 0.001 else (width / 2, 0),
              "axis-y": (width / 2, 0)}[drawn]
    return ((p0[0] - ox, p0[1] - oy), (p1[0] - ox, p1[1] - oy), (p1[0] + ox, p1[1] + oy), (p0[0] + ox, p0[1] + oy))


def inside(poly, x, y):
    turns = [(bx - ax) * (y - ay) - (by - ay) * (x - ax) for (ax, ay), (bx, by) in zip(poly, poly[1:] + poly[:1])]
    return all(t >= 0 for t in turns) or all(t <= 0 for t in turns)


def end_line(lines):
    crc = zlib.crc32("".join(line + "\n" for line in lines).encode())
    return "end %s crc32=%08x" % (lines[0].split()[1], crc)


def picture(direction, width, drawn, samples=4, vary=False, shift=0.0):
    """The log lines of one picture, as ms_wide_line.c prints them."""
    p0, p1 = LINES[direction]
    poly = corners(p0, p1, width, drawn)
    dx, dy = p1[0] - p0[0], p1[1] - p0[1]
    if drawn == "axis-y" or (drawn == "axis" and abs(dx) <= abs(dy) - 0.001):
        gx, gy = 0, 1 / dy
    else:
        gx, gy = (1 / dx, 0) if drawn == "axis" else (dx / (dx * dx + dy * dy), dy / (dx * dx + dy * dy))
    name = "%s-%s-w%.3f-%s" % ("4x" if samples == 4 else "1x", direction, width, "vary" if vary else "flat")
    ends = ",".join("%d" % round(v * 1000) for v in p0 + p1)
    lines = ["begin %s samples=%d width=%d ends=%s" % (name, samples, round(width * 1000), ends)]
    greens = []
    for y in reversed(range(SIZE)):
        cov, green = "", ""
        for x in range(SIZE):
            at = GRID if samples == 4 else CENTRE
            share = sum(inside(poly, x + sx, y + sy - shift) for sx, sy in at) / len(at)
            t = min(max((x + 0.5 - p0[0]) * gx + (y + 0.5 - p0[1]) * gy, 0), 1)
            cov += "%d" % (4 * share)
            green += "%02x" % round(255 * share * t)
        lines.append("cov %02d %s" % (y, cov))
        if vary and cov.strip("0"):
            greens.append("grn %02d %s" % (y, green))
    lines += greens
    return lines + [end_line(lines)]


def log(*pictures):
    lines = ["probe format=1 size=%d subpixel_bits=4" % SIZE, "GL_RENDERER synthetic"]
    for p in pictures:
        lines += p
    return ["mswl: " + line for line in lines + ["done pictures=%d errors=0" % len(pictures)]]


def run(lines):
    """(exit status, output) of compare.py on a file of these lines."""
    with tempfile.TemporaryDirectory() as tmp:
        path = os.path.join(tmp, "log")
        with open(path, "w", encoding="utf-8", newline="") as f:
            f.write("".join(line + "\n" for line in lines))
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            rc = compare.main([path])
    return rc, out.getvalue()


def shape(lines, want_shape, want_colour=None):
    """The one picture of a whole log has this verdict."""
    rc, out = run(log(lines))
    name = lines[0].split()[1]
    got = next((line for line in out.splitlines() if line.startswith(name + ": ")), "")
    ok = rc == 0 and ": shape %s (" % want_shape in got
    if want_colour:
        ok = ok and "; colour %s (" % want_colour in got
    check("%s: want shape %s, colour %s; exit %d, %s" % (name, want_shape, want_colour, rc, got), ok)


def shapes():
    for samples in (4, 1):
        for drawn in ("strict", "axis"):
            for width in (1.0, 5.0, 10.0, 16.0):
                # one shape, so no picture can tell them apart
                shape(picture("horizontal", width, drawn, samples), "both")
                shape(picture("vertical", width, drawn, samples), "both")
            for direction in ("diagonal", "shallow"):
                shape(picture(direction, 10.0, drawn, samples, vary=True), drawn, drawn)
            shape(picture("diagonal", 5.0, drawn, samples), drawn)
    # the other way to take a line of 45 degrees
    shape(picture("diagonal", 10.0, "axis-y", 1, vary=True), "axis", "axis")
    shape(picture("diagonal", 10.0, "axis-y", 4, vary=True), "axis", "axis")
    # the right width in the wrong place
    shape(picture("shallow", 5.0, "strict", shift=3.0), "neither")
    shape(picture("horizontal", 5.0, "strict", shift=3.0), "neither")
    # one pixel short of a sample in the middle of the line, where the two
    # triangles of the shape meet
    holed = picture("shallow", 10.0, "strict")[:-1]
    row = next(i for i, line in enumerate(holed) if line.startswith("cov 30 "))
    at = len("cov 30 ") + 31
    check("the middle of the line is covered", holed[row][at] == "4")
    holed[row] = holed[row][:at] + "3" + holed[row][at + 1:]
    shape(holed + [end_line(holed)], "neither")
    # nothing drawn, where every pixel of the shape is on its border
    shape(picture("horizontal", 1.0, "strict", shift=100.0, vary=True), "neither")


def damage():
    a, b = picture("diagonal", 5.0, "strict"), picture("shallow", 5.0, "axis", vary=True)
    good = log(a, b)
    rc, out = run(good)
    check("the undamaged log: exit %d" % rc, rc == 0 and "DAMAGED" not in out)

    # what a console adds: a stamp, a carriage return, lines of others
    noisy = []
    for line in good:
        noisy += ["[00:00:01.000] " + line + "\r", "yk-record: 594b0100 00000001 00000000 00000000"]
    rc, out = run(noisy)
    check("a console's own text beside the lines: exit %d" % rc, rc == 0 and "DAMAGED" not in out)

    row = next(i for i, line in enumerate(good) if " cov 32 " in line)
    name = a[0].split()[1]
    full = good[row].rindex("4")
    bent = good[row][:full] + "3" + good[row][full + 1:]
    last = max(i for i, line in enumerate(good) if line.startswith("mswl: end "))
    cases = {
        "a changed digit": good[:row] + [bent] + good[row + 1:],
        "a lost character": good[:row] + [good[row][:-1]] + good[row + 1:],
        "a lost row": good[:row] + good[row + 1:],
        "a row twice": good[:row] + [good[row]] + good[row:],
        "a lost end line": [x for x in good if not x.startswith("mswl: end " + name)],
        "a changed width": [x.replace("width=5000", "width=6000", 1) if name in x else x for x in good],
    }
    for what, lines in cases.items():
        rc, out = run(lines)
        check("%s: exit %d" % (what, rc), rc == 1 and "DAMAGED %s: " % name in out)
        check("%s: the damaged picture has no verdict" % what, name + ": shape" not in out)
        check("%s: the whole picture keeps its verdict" % what, b[0].split()[1] + ": shape axis" in out)
    for what, lines in {
        "cut inside the last picture": good[:last - 3],
        "cut before the done line": good[:-1],
        "a lost picture": good[:2] + good[2 + len(a):],
        "an error of the probe": good[:2] + ["mswl: error 4x: GL error 0x0502"] + good[2:],
        "no line of the probe": ["booting", "done"],
        "nothing": [],
    }.items():
        rc, out = run(lines)
        check("%s: exit %d" % (what, rc), rc == 1 and "DAMAGED" in out)


if __name__ == "__main__":
    shapes()
    damage()
    print("compare_selftest: %s" % ("%d checks failed" % len(failures) if failures else "ok"))
    sys.exit(1 if failures else 0)
