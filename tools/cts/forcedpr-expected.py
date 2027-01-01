#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""forcedpr-expected.py - host cross-check of gl_test case 217's expected image
(and of case 271's, --arm).

Case 217 (driver/tools/pvrlab/gl_test.c, "a forced partial render") draws N
layers of 512x512 rectangles into a 1024x1024 target, depth LESS, and
compares the read-back with an image it computes on the target. This tool
computes that image again, independently (it paints layers in descending
rank, so the least rank is painted last, instead of comparing ranks), so an
expectation bug is found on the host and not in a board session. N defaults
to the case's default layer count (CONFIG_GL_TEST_FORCEDPR_LAYERS,
driver/samples/zephyr/gl_test/Kconfig: DEFAULT_LAYERS below); the case sweeps
up from it by a quarter a step, so --layers names any step it may end at.

  forcedpr-expected.py [--layers N]       sha256, histogram, checks
  forcedpr-expected.py --pixel X Y        the covering layers at a pixel
  forcedpr-expected.py --dump FILE        the RGBA bytes (bottom row first)
  forcedpr-expected.py --arm a|b|c|d|e|g|h|i [--layers N] [--size S] [--dump FILE]
                                          case 271 (prvariants)'s image of an arm
  forcedpr-expected.py --explain TEXT     TEXT holds 'got 0x%08x want 0x%08x'
                                          and optionally '(x,y)' (the FAIL line)

Layer k: x0 = 173k mod 512, y0 = 97k mod 512, size 512, colour
(53k+17, 97k+101, 193k+7) & 255 with alpha 255, depth rank 2579k mod 4093 (LESS:
the least rank wins); a pixel no layer covers is the clear, 0xff000000. Pixel
words are the read-back's: R | G << 8 | B << 16 | A << 24, y from the bottom.

Case 271 (prvariants) draws the same layers on other targets: x0 = 173k mod
(width - 512), y0 = 97k mod (height - 512), the same ranks. Arm a is RGBA8
800x600, b RGBA16F 1024x1024, c RGBA8 1024x1024 at 4 samples (resolved; --size:
CONFIG_GL_TEST_PRVARIANTS_MSAA_SIZE), d RGBA8 1024x1024 with three times the
layers. Arm b's pixel is four halves, R G B A from the low address: R = 1 +
r/1024, G = 2 (1 + g/1024), B = 4 (1 + b/1024), A = (1 + a/1024) / 2, with r, g,
b, a = 53k+17, 97k+101, 193k+7, 389k+11 mod 1024, over the clear (0.375, 0.1875,
0.09375, 0.75). Arm e is RGBA16UI 1024x1024: four 16-bit integers, R G B A from
the low address, channel c (0 to 3) in [16384 c, 16384 (c + 1)): the offsets
there are 5003k+1009, 7001k+2003, 9001k+3003, 11003k+4003 mod 16384, over the
clear (0x0123, 0x4567, 0x89ab, 0xcdef). Arm g (a reused scratch slot) and arm i
(one that kept its memory) are case 217's picture. Arm f (two RGBA8 attachments) has no
entry: attachment 0 is case 217's picture and attachment 1 its complement in R,
G and B (the clear is the same in both).

Arm h is a 1024x1024 depth texture with no colour attachment, read back as the
words the case's read-back makes of it: R the high and G the low byte of the
depth in counts of 65535, B and A 255. Its frame is an opening quad on each of
8x8 cells, --layers filler rectangles and a closing quad on the late cells
(driver/tools/pvrlab/gl_test_prvariants.inc). The picture is painted from the
farthest quad to the nearest and is the same at every layer count. The report also
paints the frame without its opening and without its closing: every
pixel of the regions that rest on the missing part must change.

Exit status: 0, or 1 when a check fails (coverage, ranks, depth order).
"""
import argparse
import hashlib
import re
import struct
import sys

SIZE, RECT, P, P2 = 1024, 512, 4093, 2579
CLEAR = 0xFF000000
# CONFIG_GL_TEST_FORCEDPR_LAYERS's default (driver/samples/zephyr/gl_test/Kconfig
# and gl_test.c's fallback): the AM62P crossing, tools/cts/log/2026-11-02-pr-217probe.
DEFAULT_LAYERS = 1220


def rank(k):
    return (k * P2) % P


def x0(k):
    return (k * 173) % RECT


def y0(k):
    return (k * 97) % RECT


def rgba(k):
    return ((53 * k + 17) & 255) | (((97 * k + 101) & 255) << 8) | \
        (((193 * k + 7) & 255) << 16) | CLEAR


def covers(k, x, y):
    return x0(k) <= x < x0(k) + RECT and y0(k) <= y < y0(k) + RECT


def covering(n, x, y):
    return sorted((k for k in range(n) if covers(k, x, y)), key=rank)


def winners(n):
    """Per row, the winning layer of every pixel (None: clear)."""
    order = sorted(range(n), key=rank, reverse=True)  # least rank painted last
    img = []
    for y in range(SIZE):
        row = [None] * SIZE
        for k in order:
            if y0(k) <= y < y0(k) + RECT:
                row[x0(k):x0(k) + RECT] = [k] * RECT
        img.append(row)
    return img


def image_bytes(n, img):
    tab = {k: struct.pack("<I", rgba(k)) for k in range(n)}
    tab[None] = struct.pack("<I", CLEAR)
    return b"".join(b"".join(tab[w] for w in row) for row in img)


def f32(v):
    return struct.unpack("<f", struct.pack("<f", v))[0]


def check_coverage(n):
    """The vertices as the C float code computes them, through the viewport."""
    bad = []
    for k in range(n):
        for name, lo in (("x", x0(k)), ("y", y0(k))):
            for edge in (lo, lo + RECT):
                ndc = f32(f32(f32(edge) / f32(512.0)) - 1.0)
                win = (ndc + 1.0) * 512.0  # viewport 1024: (ndc + 1) * 1024 / 2
                if win != edge:
                    bad.append((k, name, edge, win))
    return bad


def depth16(k):
    z = f32(-0.9 + 1.8 * rank(k) / P)
    return int((z + 1.0) / 2.0 * 65535.0 + 0.5)


def depth_steps(n):
    ks = sorted(range(n), key=rank)
    return [(a, b, depth16(b) - depth16(a)) for a, b in zip(ks, ks[1:])]


def report(n):
    fail = 0
    print("forcedpr-expected: %d layers, %dx%d" % (n, SIZE, SIZE))
    img = winners(n)
    print("sha256 %s" % hashlib.sha256(image_bytes(n, img)).hexdigest())
    hist = {}
    for row in img:
        for w in set(row):
            hist[w] = hist.get(w, 0) + row.count(w)
    clear = hist.pop(None, 0)
    assert clear + sum(hist.values()) == SIZE * SIZE
    print("clear (no layer): %d pixels" % clear)
    print("layer-winner histogram (layer: winning pixels):")
    for i in range(0, n, 8):
        print("  " + "  ".join("%3d:%6d" % (k, hist.get(k, 0)) for k in range(i, min(i + 8, n))))
    zero = [k for k in range(n) if hist.get(k, 0) == 0]
    print("layers winning no pixel: %d %s" % (len(zero), zero[:16]))
    distinct = len({rank(k) for k in range(n)}) == n
    print("ranks distinct: %s" % ("yes" if distinct else "NO"))
    fail |= not distinct
    bad = check_coverage(n)
    if bad:
        fail = 1
        print("coverage: DISCREPANCY in %d edges, first %s" % (len(bad), bad[0]))
    else:
        print("coverage: exact whole-pixel coverage for all %d layers (xa..xb, ya..yb are "
              "multiples of 1/512 in float32 and land on whole pixels of a %d viewport)" % (n, SIZE))
    steps = depth_steps(n)
    low = [s for s in steps if s[2] < 1]
    if low:
        fail = 1
        print("depth: 16-bit order broken for %d rank pairs, first %s" % (len(low), low[0]))
    else:
        print("depth: float32 z keeps the %d ranks distinct and ordered in 16-bit unorm "
              "(smallest step %d)" % (n, min([s[2] for s in steps] or [0])))
    return fail


# case 271: width, height, samples, format, default layers
ARMS = {
    "a": (800, 600, 1, "RGBA8", DEFAULT_LAYERS),
    "b": (1024, 1024, 1, "RGBA16F", DEFAULT_LAYERS),
    "c": (1024, 1024, 4, "RGBA8", DEFAULT_LAYERS),
    "d": (1024, 1024, 1, "RGBA8", 3 * DEFAULT_LAYERS),
    "e": (1024, 1024, 1, "RGBA16UI", DEFAULT_LAYERS),
    "g": (1024, 1024, 1, "RGBA8", DEFAULT_LAYERS),
    "h": (1024, 1024, 1, "D16", DEFAULT_LAYERS),
    "i": (1024, 1024, 1, "RGBA8", DEFAULT_LAYERS),
}


def half_pixel(k):
    """Arm b's pixel: the values as fractions, packed by Python's own half."""
    if k is None:
        return struct.pack("<4e", 0.375, 0.1875, 0.09375, 0.75)
    m = [((a * k + b) % 1024) / 1024 for a, b in ((53, 17), (97, 101), (193, 7), (389, 11))]
    return struct.pack("<4e", 1 + m[0], 2 * (1 + m[1]), 4 * (1 + m[2]), (1 + m[3]) / 2)


def uint_pixel(k):
    """Arm e's pixel: four 16-bit integers, each in its channel's quarter."""
    if k is None:
        return struct.pack("<4H", 0x0123, 0x4567, 0x89AB, 0xCDEF)
    line = ((5003, 1009), (7001, 2003), (9001, 3003), (11003, 4003))
    return struct.pack("<4H", *(16384 * c + (a * k + b) % 16384 for c, (a, b) in enumerate(line)))


def rgba8_pixel(k):
    return struct.pack("<I", CLEAR if k is None else rgba(k))


PIXEL = {"RGBA8": rgba8_pixel, "RGBA16F": half_pixel, "RGBA16UI": uint_pixel}


def arm_edges(n, size, step):
    """The farthest a vertex lands from its whole pixel, in pixels, through
    the case's float32 arithmetic and a viewport of `size`."""
    worst = 0.0
    for k in range(n):
        lo = (k * step) % (size - RECT)
        for edge in (lo, lo + RECT):
            ndc = f32(f32(f32(edge) / f32(size / 2)) - 1.0)
            worst = max(worst, abs((ndc + 1.0) * size / 2 - edge))
    return worst


def depth_region(x, y):
    """Arm h: the region of pixel (x, y), y from the bottom."""
    if y < 128:
        return "early only"
    return "early" if (x // 128 + y // 128) % 2 else "late"


def depth_quads(n):
    """Arm h's frame in the order drawn: (part, depth, x0, y0, size)."""
    cells = [(c, c % 8 * 128, c // 8 * 128) for c in range(64)]
    late = [c for c in cells if depth_region(c[1], c[2]) == "late"]
    quads = [("opening", 49152 + 128 * c if (c, x, y) in late else 4096 + 256 * c, x, y, 128) for c, x, y in cells]
    quads += [("filler", 24576 + 5 * rank(k), k * 173 % 512, 128 + k * 97 % 384, RECT) for k in range(n)]
    return quads + [("closing", 4096 + 256 * c, x, y, 128) for c, x, y in late]


def depth_paint(quads):
    """The depth each pixel is left with, rows from the bottom; the clear is 65535."""
    rows = [[65535] * SIZE for _ in range(SIZE)]
    for _, d, qx, qy, size in sorted(quads, key=lambda q: -q[1]):  # the nearest is painted last
        for row in rows[qy:qy + size]:
            row[qx:qx + size] = [d] * size
    return rows


def depth_report(n, dump):
    quads = depth_quads(n)
    img = depth_paint(quads)
    data = b"".join(struct.pack("<I", 0xFFFF0000 | (d & 255) << 8 | d >> 8) for row in img for d in row)
    if dump:
        with open(dump, "wb") as f:
            f.write(data)
    print("forcedpr-expected: arm h: %d layers, %dx%d x1 D16, no colour" % (n, SIZE, SIZE))
    print("sha256 %s" % hashlib.sha256(data).hexdigest())
    fail = 0
    area = {}
    for y in range(SIZE):
        for x in range(0, SIZE, 128):
            area[depth_region(x, y)] = area.get(depth_region(x, y), 0) + 128
    print("regions: " + ", ".join("%s %d" % r for r in sorted(area.items())))
    for part, regions in (("opening", ("early", "early only")), ("closing", ("late",))):
        lost = depth_paint([q for q in quads if q[0] != part])
        changed = dict.fromkeys(area, 0)
        for y in range(SIZE):
            for x in range(0, SIZE, 128):
                (want,), got = set(img[y][x:x + 128]), lost[y][x:x + 128]  # a cell has one depth
                changed[depth_region(x, y)] += sum(got.count(v) for v in set(got) if abs(v - want) >= 256)
        good = all(changed[r] == (area[r] if r in regions else 0) for r in area)
        fail |= not good
        print("without the %s: %s pixels change: %s" % (
            part, ", ".join("%s %d" % r for r in sorted(changed.items())), "as wanted" if good else "WRONG"))
    return int(fail)


def arm_report(arm, n, size, dump):
    w, h, samples, form, layers = ARMS[arm]
    n = layers if n is None else n
    if arm == "h":
        return depth_report(n, dump)
    if size is not None:
        w = h = size
    order = sorted(range(n), key=rank, reverse=True)  # least rank painted last
    pix = {k: PIXEL[form](k) for k in [None, *range(n)]}
    sha, hist, data = hashlib.sha256(), {}, []
    for y in range(h):
        row = [None] * w
        for k in order:
            yk = (k * 97) % (h - RECT)
            if yk <= y < yk + RECT:
                xk = (k * 173) % (w - RECT)
                row[xk:xk + RECT] = [k] * RECT
        assert len(row) == w
        for k in set(row):
            hist[k] = hist.get(k, 0) + row.count(k)
        line = b"".join(pix[k] for k in row)
        sha.update(line)
        data.append(line)
    if dump:
        with open(dump, "wb") as f:
            f.write(b"".join(data))
    clear = hist.pop(None, 0)
    print("forcedpr-expected: arm %s: %d layers, %dx%d x%d %s" % (arm, n, w, h, samples, form))
    print("sha256 %s" % sha.hexdigest())
    print("clear (no layer): %d pixels; %d layers win a pixel, the last of them layer %d" % (clear, len(hist), max(hist)))
    # a sample is at least 1/8 pixel from a whole-pixel edge (4x), so an edge
    # this near its whole pixel covers exactly the rectangle's samples
    worst = max(arm_edges(n, w, 173), arm_edges(n, h, 97))
    low = [s for s in depth_steps(n) if s[2] < 1]
    print("edges: at most %.6f pixels from a whole pixel: %s" % (worst, "exact coverage" if worst < 1 / 64 else "NOT EXACT"))
    print("depth: 16-bit order %s" % ("kept" if not low else "BROKEN, first %s" % (low[0],)))
    return 1 if worst >= 1 / 64 or low else 0


def fmt(w):
    return "0x%08x" % w


def near(a, b, tol):
    return all(abs(((a >> s) & 255) - ((b >> s) & 255)) <= tol for s in (0, 8, 16, 24))


def explain(text, n):
    m = re.search(r"got\s+(0x[0-9a-fA-F]+)\s+want\s+(0x[0-9a-fA-F]+)", text)
    if not m:
        sys.exit("forcedpr-expected: no 'got 0x... want 0x...' in the text")
    got, want = int(m.group(1), 16), int(m.group(2), 16)
    p = re.search(r"\((\d+),\s*(\d+)\)", text)
    pos = (int(p.group(1)), int(p.group(2))) if p else None
    print("got %s want %s%s" % (fmt(got), fmt(want), " at (%d,%d)" % pos if pos else ""))
    w = None
    if pos:
        cov = covering(n, *pos)
        w = cov[0] if cov else None
        exp = CLEAR if w is None else rgba(w)
        print("host: %d layer(s) cover it; winner %s; expected %s"
              % (len(cov), "none (clear)" if w is None else "layer %d (rank %d)" % (w, rank(w)), fmt(exp)))
        if not near(exp, want, 1):
            print("EXPECTATION MISMATCH: gl_test wants %s, the host computes %s" % (fmt(want), fmt(exp)))
    else:
        # colours repeat every 256 layers (53k, 97k, 193k mod 256): past 256 a
        # colour names a class of layers, every 256th from the first
        lw = [k for k in range(n) if rgba(k) == want]
        print("want is %s" % ("the clear" if want == CLEAR else "layer %s" % lw if lw else "no layer's colour"))
    if near(got, want, 1):
        print("got is within one count of want per channel: not a mismatch for gl_test")
        return
    if got == CLEAR:
        print("got is the clear colour: the layer was never drawn, or the clear was reloaded "
              "over it (a lost tile, or a partial render that reloaded the clear)")
    elif got == 0:
        print("got is 0: transparent black, memory never written (an unwritten or unstored tile)")
    else:
        ls = []
        for tol in (0, 1):
            ls = [k for k in range(n) if near(got, rgba(k), tol)]
            if ls:
                break
        if not ls:
            print("got is no layer's colour and not the clear: a blend, garbage or a wrong store")
        elif pos and len(ls) > 1:
            # the class of layers with that colour: the ones covering the pixel
            # are the candidates; the rest are named once
            out = [j for j in ls if not covers(j, *pos)]
            ls = [j for j in ls if covers(j, *pos)]
            if out:
                print("got is the colour of %d layers (every 256th from %d); %d of them do NOT cover the pixel: %s"
                      % (len(out) + len(ls), min(out + ls), len(out), out))
            if not ls:
                print("no layer of that colour covers the pixel (a misplaced tile or a wrong address)")
        for j in ls:
            msg = "got is layer %d's colour (rank %d%s)" % (j, rank(j), ", within 1" if tol else "")
            if not pos:
                msg += "; give the '(x,y)' of the FAIL line to compare against the covering layers"
            elif not covers(j, *pos):
                msg += "; layer %d does NOT cover the pixel (a misplaced tile or a wrong address)" % j
            elif w is not None and rank(j) > rank(w):
                msg += "; it is BEHIND the winner (rank %d): the depth of an earlier pass was lost" % rank(w)
            elif w is not None and rank(j) < rank(w):
                msg += "; it is in front of the winner: the expectation or the depth compare is wrong"
            print(msg)


def main():
    ap = argparse.ArgumentParser(description="host cross-check of gl_test case 217's expected image")
    ap.add_argument("--layers", type=int)
    ap.add_argument("--arm", choices=sorted(ARMS), help="case 271's arm instead of case 217")
    ap.add_argument("--size", type=int, help="with --arm c: the target's width and height")
    ap.add_argument("--pixel", nargs=2, type=int, metavar=("X", "Y"))
    ap.add_argument("--dump", metavar="FILE")
    ap.add_argument("--explain", metavar="TEXT")
    a = ap.parse_args()
    n = DEFAULT_LAYERS if a.layers is None else a.layers
    if not 1 <= n <= P:
        sys.exit("forcedpr-expected: --layers must be 1..%d" % P)
    if a.size is not None and (a.arm != "c" or not 640 <= a.size <= 1024):
        sys.exit("forcedpr-expected: --size is arm c's, 640..1024")
    if a.arm:
        if a.pixel or a.explain is not None:
            sys.exit("forcedpr-expected: --pixel and --explain are case 217's, not --arm's")
        return arm_report(a.arm, a.layers, a.size, a.dump)
    if a.explain is not None:
        explain(a.explain, n)
        return 0
    if a.pixel:
        cov = covering(n, *a.pixel)
        w = cov[0] if cov else None
        print("pixel (%d,%d): covered by %d layer(s) %s" % (a.pixel[0], a.pixel[1], len(cov), cov))
        print("winner %s word %s" % (w, fmt(CLEAR if w is None else rgba(w))))
        return 0
    if a.dump:
        with open(a.dump, "wb") as f:
            f.write(image_bytes(n, winners(n)))
    return report(n)


if __name__ == "__main__":
    sys.exit(main())
