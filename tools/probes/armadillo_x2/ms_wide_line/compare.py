#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
"""Which shape do the wide lines in a log of the ms_wide_line probe have?

usage: python3 -I compare.py LOG

LOG is a console log or the Linux program's output. Each picture in it is
compared with two shapes of a line of width w from p0 to p1:

- strict: the rectangle centred on the segment, w wide at right angles to it;
- axis: the parallelogram whose ends are parallel to the minor axis, w wide
  along the minor axis. A line of 45 degrees may be taken as x-major or
  y-major (dEQP: x-major), so both are tried and the nearer one counts.

They are the two values of `lineNormalDir` in
verifyMultisampleLineGroupRasterization, VK-GL-CTS
93bca01861b0e3ef3c387027a9791e6d065f900c,
framework/common/tcuRasterizationVerifier.cpp; dEQP-GLES3 uses the strict one.

A pixel differs from a shape as verifyTriangleGroupRasterization of that file
says of the shape's two triangles: one wholly inside must be fully covered, one
wholly outside must be empty, and one on the border may have any coverage,
because ES 3.0 does not say where in the pixel the samples are. triangle() and
near() are its calculateTriangleCoverage and pixelNearLineSegment.

The single-sample pictures (1x) are sampled at the pixel's centre, with that
file's 3 subpixels of tolerance. dEQP holds them to the diamond-exit rule, not
to either shape; here a pixel within half a pixel of an end may be either.

Green tells where along the line a colour was taken, 0 to 1. It is compared
with the position along the segment (MultisampleLineInterpolator, the strict
rule) and along the major axis, each anywhere inside the pixel.

One line per picture, then one per kind of target. Exit 0 when the log is
whole, whatever the pictures show; 1 when a picture is damaged or missing or
the probe reported an error; 2 when LOG cannot be read.
"""
import math
import re
import sys
import zlib

TAG = "mswl: "
FORMAT = "1"
SHAPES = ("strict", "axis")
NONE, BORDER, FULL = range(3)

PROBE = re.compile(r"probe format=(\S+) size=(\d+) subpixel_bits=(\d+)$")
BEGIN = re.compile(r"begin (\S+) samples=(\d+) width=(\d+) ends=(-?\d+),(-?\d+),(-?\d+),(-?\d+)$")
ROW = re.compile(r"(cov|grn) (\d\d) ([0-9a-f?]+)$")
END = re.compile(r"end (\S+) crc32=([0-9a-f]{8})$")
DONE = re.compile(r"done pictures=(\d+) errors=(\d+)$")


class Picture:
    """One line's picture; cov[y][x] is '0' to '4' or '?', green[y][x] 0 to 255."""

    def __init__(self, name, size, bits, samples, width, ends):
        self.name, self.size, self.bits = name, size, min(bits, 16)
        self.multisampled = samples > 1
        self.width = width
        self.p0, self.p1 = ends
        dx, dy = (abs(self.p1[i] - self.p0[i]) for i in (0, 1))
        self.tie = abs(dx - dy) < 0.0005
        self.x_major = self.tie or dx > dy
        self.cov = {}
        self.green = {}


def slabs(pic, shape):
    """The shape as two slabs (unit normal, half width) around its middle:
    its long sides, then its ends, whose normal points from p0 to p1."""
    dx, dy = pic.p1[0] - pic.p0[0], pic.p1[1] - pic.p0[1]
    length = math.hypot(dx, dy)
    nx, ny = dy / length, -dx / length
    if shape == "strict":
        return ((nx, ny), pic.width / 2), ((-ny, nx), length / 2)
    # the sides' normal points up or right, as dEQP's lineNormalDir does here
    if pic.x_major:
        turn = math.copysign(1, ny)
        return ((turn * nx, abs(ny)), pic.width / 2 * abs(ny)), ((math.copysign(1, dx), 0), abs(dx) / 2)
    turn = math.copysign(1, nx)
    return ((abs(nx), turn * ny), pic.width / 2 * abs(nx)), ((0, math.copysign(1, dy)), abs(dy) / 2)


def quad(pic, shape):
    """The four corners, in dEQP's order: two at each end."""
    (n, half_n), (m, half_m) = slabs(pic, shape)
    det = n[0] * m[1] - n[1] * m[0]
    poly = []
    for a, b in ((1, -1), (-1, -1), (-1, 1), (1, 1)):  # n.p = a half_n, m.p = b half_m
        a, b = a * half_n, b * half_m
        poly.append(((a * m[1] - b * n[1]) / det + (pic.p0[0] + pic.p1[0]) / 2,
                     (b * n[0] - a * m[0]) / det + (pic.p0[1] + pic.p1[1]) / 2))
    return poly


def area(pic, shape):
    """The shape's area inside the picture."""
    poly = quad(pic, shape)
    for axis, sign, limit in ((0, 1, 0), (0, -1, -pic.size), (1, 1, 0), (1, -1, -pic.size)):
        kept = []
        for p, q in zip(poly, poly[1:] + poly[:1]):
            dp, dq = sign * p[axis] - limit, sign * q[axis] - limit
            if dp >= 0:
                kept.append(p)
            if (dp >= 0) != (dq >= 0):
                f = dp / (dp - dq)
                kept.append((p[0] + f * (q[0] - p[0]), p[1] + f * (q[1] - p[1])))
        poly = kept
    return abs(sum(p[0] * q[1] - q[0] * p[1] for p, q in zip(poly, poly[1:] + poly[:1]))) / 2


def cross(a, b, p):
    """Positive when p is to the left of a to b."""
    return (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])


def apart(a, b, c, d):
    """c and d are on the same side of the line through a and b."""
    u, v = cross(a, b, c), cross(a, b, d)
    return (u < 0 and v < 0) or (u > 0 and v > 0)


def triangle(tri, unit):
    """The function (x, y) -> NONE, BORDER or FULL of one triangle, a pixel
    being `unit` subpixels wide."""
    if cross(*tri) <= 0:
        tri = (tri[0], tri[2], tri[1])
    edges = []
    for a, b in zip(tri, tri[1:] + tri[:1]):
        # each end rounded to a subpixel in all four ways
        rounded = [[(fx(p[0] * unit), fy(p[1] * unit)) for fx in (math.floor, math.ceil)
                    for fy in (math.floor, math.ceil)] for p in (a, b)]
        edges.append((a, b, math.dist(a, b), {(p, q) for p in rounded[0] for q in rounded[1]},
                      rounded[0][0], rounded[1][0]))
    # a rounded edge farther than this from the pixel's centre cannot touch it
    reach = math.sqrt(0.5) + math.sqrt(2) / unit

    def classify(x, y):
        dist = [cross(a, b, (x + 0.5, y + 0.5)) / length for a, b, length, *_ in edges]
        if min(dist) < -1:
            return NONE
        if min(dist) >= 1:
            return FULL
        pixel = [(unit * (x + i), unit * (y + j)) for i, j in ((0, 0), (1, 0), (1, 1), (0, 1))]
        for d, edge in zip(dist, edges):
            if abs(d) <= reach and any(
                    not apart(p, q, c, e) and not apart(c, e, p, q)
                    for p, q in edge[3] for c, e in zip(pixel, pixel[1:] + pixel[:1])):
                return BORDER
        return NONE if any(cross(p, q, pixel[0]) < 0 for *_, p, q in edges) else FULL

    return classify


def near(x, y, a, b):
    """The pixel is within its own diagonal of the line from a to b, and not
    much beyond its ends."""
    p, length = (x + 0.5, y + 0.5), math.dist(a, b)
    return abs(cross(a, b, p)) / length <= math.sqrt(2) and max(math.dist(p, a), math.dist(p, b)) <= length + 1.414


def classifier(pic, shape):
    """The function (x, y) -> NONE, BORDER or FULL."""
    if pic.multisampled:
        q = quad(pic, shape)
        halves = [triangle(t, 1 << pic.bits) for t in ((q[0], q[1], q[2]), (q[0], q[2], q[3]))]

        def multisampled(x, y):
            found = [half(x, y) for half in halves]
            if FULL in found or found == [NONE, NONE]:
                return max(found)
            # on the edge the two triangles share, and on no other: inside
            inner = NONE not in found and near(x, y, q[0], q[2]) and not any(
                near(x, y, a, b) for a, b in zip(q, q[1:] + q[:1]))
            return FULL if inner else BORDER

        return multisampled

    mid = ((pic.p0[0] + pic.p1[0]) / 2, (pic.p0[1] + pic.p1[1]) / 2)
    fuzz = 3 / (1 << pic.bits)
    tests = [(*n, half, reach) for (n, half), reach in zip(slabs(pic, shape), (fuzz, 0.5 + fuzz))]

    def single(x, y):
        px, py = x + 0.5 - mid[0], y + 0.5 - mid[1]
        over = [(abs(nx * px + ny * py) - half, reach) for nx, ny, half, reach in tests]
        if any(d >= reach for d, reach in over):
            return NONE
        return FULL if all(d <= -reach for d, reach in over) else BORDER

    return single


def coverage_differs(pic, shape):
    """How many pixels the shape does not allow."""
    classify = classifier(pic, shape)
    bad = 0
    for y in range(pic.size):
        for x in range(pic.size):
            want = classify(x, y)
            bad += (want == FULL and pic.cov[y][x] != "4") or (want == NONE and pic.cov[y][x] != "0")
    return bad


def colour_differs(pic, shape):
    """How many covered pixels have a green from outside the pixel, the
    position taken along the segment (strict) or the major axis (axis)."""
    dx, dy = pic.p1[0] - pic.p0[0], pic.p1[1] - pic.p0[1]
    if shape == "axis":
        dx, dy = (dx, 0.0) if pic.x_major else (0.0, dy)
    gx, gy = dx / (dx * dx + dy * dy), dy / (dx * dx + dy * dy)
    reach = (abs(gx) + abs(gy)) / 2
    bad = 0
    for y in range(pic.size):
        for x in range(pic.size):
            if pic.cov[y][x] in "0?":
                continue
            full = 255 * int(pic.cov[y][x]) / 4
            t = (x + 0.5 - pic.p0[0]) * gx + (y + 0.5 - pic.p0[1]) * gy
            low, high = (min(max(v, 0.0), 1.0) * full for v in (t - reach, t + reach))
            # two steps of 255: the resolve's rounding, and the print's
            bad += not low - 2 <= pic.green[y][x] <= high + 2
    return bad


def read(lines):
    """(pictures, problems, the probe's other lines) of a log's lines."""
    pictures, problems, notes = [], [], []
    size = bits = None
    pic, crc, whole, count = None, 0, True, 0

    def drop(why):
        problems.append("%s: %s" % (pic.name, why))

    def unfinished():
        if pic is not None:
            drop("no end line")
        if size is not None:
            problems.append("no done line: the run stopped early")

    for line in lines:
        at = line.find(TAG)
        if at < 0:
            continue
        text = line[at + len(TAG):].rstrip("\r\n")
        probe, begin, end = PROBE.match(text), BEGIN.match(text), END.match(text)
        row, done = ROW.match(text), DONE.match(text)
        if probe:
            unfinished()
            pic, count = None, 0
            if probe[1] != FORMAT:
                problems.append("format %s, this script reads %s" % (probe[1], FORMAT))
            size, bits = int(probe[2]), int(probe[3])
            notes.append(text)
        elif size is None:
            problems.append("a line before the probe line: %s" % text[:60])
        elif begin:
            if pic is not None:
                drop("no end line")
            v = [int(g) / 1000 for g in begin.groups()[2:]]
            pic = Picture(begin[1], size, bits, int(begin[2]), v[0], ((v[1], v[2]), (v[3], v[4])))
            crc, whole = zlib.crc32((text + "\n").encode()), True
        elif row and pic is not None:
            crc = zlib.crc32((text + "\n").encode(), crc)
            y, data = int(row[2]), row[3]
            into, width = (pic.cov, size) if row[1] == "cov" else (pic.green, 2 * size)
            legal = not set(data) - set("01234?") if row[1] == "cov" else "?" not in data
            if len(data) != width or not legal or y >= size or y in into:
                whole = False
            else:
                into[y] = data if row[1] == "cov" else bytes.fromhex(data)
        elif end and pic is not None:
            if end[1] != pic.name:
                drop("ended by the end line of %s" % end[1])
            elif not whole or len(pic.cov) != size:
                drop("a row is damaged or missing")
            elif int(end[2], 16) != crc:
                drop("the checksum is %08x, the log says %s" % (crc, end[2]))
            else:
                for y in range(size):
                    pic.green.setdefault(y, bytes(size))
                pictures.append(pic)
                count += 1
            pic = None
        elif done:
            if pic is not None:
                drop("no end line")
            if int(done[1]) != count:
                problems.append("%s pictures were printed, %d are whole" % (done[1], count))
            if done[2] != "0":
                problems.append("the probe counted %s errors" % done[2])
            pic = size = None
        elif text.startswith("error "):
            problems.append("the probe says: " + text)
        elif text.startswith("GL_"):
            notes.append(text)
        else:
            problems.append("a line that is not the probe's: %s" % text[:60])
    unfinished()
    if not notes:
        problems.append("no probe line: not a log of this probe")
    return pictures, problems, notes


def fit(differs):
    """The shapes that no pixel contradicts."""
    fits = [s for s in SHAPES if differs[s] == 0]
    return {0: "neither", 1: fits[0] if fits else "", 2: "both"}[len(fits)]


def report(pictures):
    """The lines that say what each picture, then each kind of target, shows."""
    out, totals = [], {}
    for pic in pictures:
        cov = {s: coverage_differs(pic, s) for s in SHAPES}
        if pic.tie:
            pic.x_major = False
            y_major = coverage_differs(pic, "axis")
            pic.x_major = cov["axis"] <= y_major
            cov["axis"] = min(cov["axis"], y_major)
        drawn = sum(int(c) for row in pic.cov.values() for c in row if c != "?") / 4
        odd = sum(row.count("?") for row in pic.cov.values())
        blank = not drawn and not odd  # a thin shape is all border: dEQP fails this too
        verdict = "neither" if blank else fit(cov)
        text = "%s: shape %s (strict %d, axis %d pixels differ; area %.2f, strict %.2f, axis %.2f)" % (
            pic.name, verdict, cov["strict"], cov["axis"], drawn, area(pic, "strict"), area(pic, "axis"))
        if not pic.x_major and pic.tie:
            text += "; axis as y-major"
        if blank:
            text += "; nothing is drawn"
        if odd:
            text += "; %d pixels are no quarter of full red" % odd
        target = pic.name.split("-")[0]
        keys = [(target, "shape", verdict)]
        if pic.name.endswith("-vary") and not blank:
            col = {s: colour_differs(pic, s) for s in SHAPES}
            text += "; colour %s (strict %d, axis %d pixels differ)" % (fit(col), col["strict"], col["axis"])
            keys.append((target, "colour", fit(col)))
        out.append(text)
        for key in keys:
            totals[key] = totals.get(key, 0) + 1
    for target, what in dict.fromkeys(k[:2] for k in totals):
        out.append("%s %s: %s" % (target, what, ", ".join(
            "%s %d" % (f, totals[target, what, f])
            for f in ("strict", "axis", "both", "neither") if (target, what, f) in totals)))
    return out


def main(argv):
    if len(argv) != 1 or argv[0].startswith("-"):
        print(__doc__)
        return 0 if argv in (["-h"], ["--help"]) else 2
    try:
        with open(argv[0], encoding="utf-8", errors="replace", newline="\n") as f:
            pictures, problems, notes = read(f)
    except OSError as e:
        print("compare.py: %s: %s" % (argv[0], e.strerror), file=sys.stderr)
        return 2
    for line in notes + report(pictures):
        print(line)
    for problem in problems:
        print("DAMAGED %s" % problem)
    print("%d pictures whole, %d problems" % (len(pictures), len(problems)))
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
