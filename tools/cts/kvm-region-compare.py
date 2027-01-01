#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Compare an 800x800 region of a NanoKVM screenshot with a reference picture.

    tools/cts/kvm-region-compare.py <screenshot> <reference> [--x 560] [--y 140]
        [--search 4] [--mae 6.0] [--over-share 0.02] [--threshold 32]
        [--case NAME] [--tsv-row]

<screenshot> is the NanoKVM's capture of the board's 1920x1080 HDMI output;
<reference> is the 800x800 RGB picture the board should draw (what gl_test's
read-back dumped, as PNG or binary PPM "P6"). The region's origin defaults to
the centre of 1920x1080 (x=560, y=140). Because the KVM's scaler may shift the
picture, the origin is searched within +-N pixels (--search, default 4): the
offset with the lowest mean absolute error (found on every 4th pixel, then
measured on all of them) is the one judged, and it is printed.

Formats: 8-bit PNG (read with glmark2-picdiff.py's reader) and P6 PPM, stdlib
only. The KVM's JPEG screenshots need Pillow (the other tools/cts picture
tools use none); without it a JPEG is bad input: convert it to PNG first.
(A PNG made from a JPEG no longer says how it was subsampled, so it is
compared as a PNG.)

Chroma subsampling: a 4:2:0 or 4:2:2 JPEG holds one colour value per 2x2 or
2x1 pixels, so a right picture differs from the reference at coloured edges.
The capture's sampling factors are read from its JPEG header, and the
reference, placed where it is judged in the capture's frame (so the chroma
blocks fall where the capture's fall), is saved with the same subsampling at
quality 100 and decoded again; the capture is compared with that. The pixels
around the region, which share a chroma block with its edge, are the
capture's own. The capture's quantisation is not applied. A PNG, PPM or 4:4:4
JPEG is compared with the reference as it is. Other subsamplings are bad
input.

Tolerance (both must hold for Pass), defaults chosen for the KVM's JPEG at
about quality 80 plus a scaler that is exact at 1:1 (the 1080p capture of a
1080p output):
  --mae N         mean |diff| per channel over the region, default 6.0. JPEG
                  noise on smooth or flat content is 1..3 levels and on
                  hard-edged content up to about 5; a wrong picture is
                  tens of levels away (an inverted one averages ~128 here).
  --over-share F  share of pixels with any channel differing by more than
                  --threshold levels (default 32), default 0.02 (2 %). JPEG
                  ringing puts a thin halo around sharp edges, a few percent
                  of a picture at most; a wrong picture is far above that.
Both are options, so a session with different content tightens or loosens
them, and the printed numbers are what a person reads.

Output: one line
  kvm-region <Pass|Fail> mae=<m> over=<share> dx=<dx> dy=<dy> origin=<x>,<y> sub=<s> qmean=<q> (limits mae<=A over<=B thr=T)
where sub is the capture's chroma subsampling (4:4:4, 4:2:2, 4:2:0; none for
a PNG, PPM or grey JPEG) and qmean the mean step of each component's JPEG
quantisation table, in Y,Cb,Cr order (1 is the finest; - if not read),
and with --tsv-row a second line, a cases.tsv row of tools/cts/slices.py
(case, status, value = mean |diff|, detail), case --case (default
kvm.region.800x800).

Exit 0 Pass, 1 Fail, 2 bad input (unreadable or unsupported file, reference
not 800x800, region outside the screenshot).
"""
import argparse
import importlib.util
import io
import os
import sys

SIZE = 800
STEP = 4


class BadInput(Exception):
    pass


def _picdiff():
    p = os.path.join(os.path.dirname(os.path.abspath(__file__)), "glmark2-picdiff.py")
    spec = importlib.util.spec_from_file_location("glmark2_picdiff", p)
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


def read_ppm(path, data):
    toks, pos = [], 2
    while len(toks) < 3:
        while pos < len(data) and data[pos:pos + 1].isspace():
            pos += 1
        if data[pos:pos + 1] == b"#":
            while pos < len(data) and data[pos:pos + 1] != b"\n":
                pos += 1
            continue
        s = pos
        while pos < len(data) and not data[pos:pos + 1].isspace():
            pos += 1
        if s == pos:
            raise BadInput("%s: truncated PPM header" % path)
        toks.append(data[s:pos])
    try:
        w, h, mx = (int(t) for t in toks)
    except ValueError:
        raise BadInput("%s: bad PPM header" % path)
    pos += 1
    if mx != 255 or w <= 0 or h <= 0:
        raise BadInput("%s: only 8-bit P6 PPMs are read" % path)
    body = data[pos:]
    if len(body) < w * h * 3:
        raise BadInput("%s: PPM data too short" % path)
    return w, h, [bytes(body[y * w * 3:(y + 1) * w * 3]) for y in range(h)]


SUBSAMPLING = {"4:2:2": 1, "4:2:0": 2}  # Pillow's values for those that lose chroma


def jpeg_header(path, im):
    """-> (subsampling name, quantisation summary) of an opened, not yet converted JPEG"""
    layer = getattr(im, "layer", None) or []
    tables = getattr(im, "quantization", None) or {}
    try:
        qmean = ",".join("%.1f" % (sum(tables[c[3]]) / len(tables[c[3]])) for c in layer) or "-"
    except (KeyError, IndexError, ZeroDivisionError):
        qmean = "-"
    if len(layer) == 1:
        return "none", qmean
    factors = [(c[1], c[2]) for c in layer]
    if len(factors) == 3:
        if factors[0] == factors[1] == factors[2]:
            return "4:4:4", qmean
        if factors[1:] == [(1, 1), (1, 1)] and factors[0] == (2, 1):
            return "4:2:2", qmean
        if factors[1:] == [(1, 1), (1, 1)] and factors[0] == (2, 2):
            return "4:2:0", qmean
    raise BadInput("%s: unsupported JPEG sampling factors %s" % (path, factors))


def subsampled_ref(shot, sw, sh, ref, ox, oy, sub):
    """The reference at ox,oy of the capture's frame after the subsampling round trip."""
    from PIL import Image
    # The window starts on a 16-pixel boundary, so its chroma blocks are the
    # frame's, and reaches past every pixel the decoder's upsampling reads.
    x0, y0 = max(0, ox // 16 * 16 - 16), max(0, oy // 16 * 16 - 16)
    x1, y1 = min(sw, (ox + SIZE + 15) // 16 * 16 + 16), min(sh, (oy + SIZE + 15) // 16 * 16 + 16)
    frame = Image.frombytes("RGB", (x1 - x0, y1 - y0),
                            b"".join(shot[y][x0 * 3:x1 * 3] for y in range(y0, y1)))
    frame.paste(Image.frombytes("RGB", (SIZE, SIZE), b"".join(ref)), (ox - x0, oy - y0))
    buf = io.BytesIO()
    frame.save(buf, "JPEG", quality=100, subsampling=SUBSAMPLING[sub])
    raw = Image.open(buf).convert("RGB").crop((ox - x0, oy - y0, ox - x0 + SIZE, oy - y0 + SIZE)).tobytes()
    return [raw[y * SIZE * 3:(y + 1) * SIZE * 3] for y in range(SIZE)]


def read_picture(path):
    """-> (w, h, rows of w*3 RGB bytes, subsampling name, quantisation summary)"""
    try:
        with open(path, "rb") as f:
            data = f.read()
    except OSError as e:
        raise BadInput("%s: %s" % (path, e.strerror))
    if data[:2] == b"P6":
        return read_ppm(path, data) + ("none", "-")
    if data[:8] == b"\x89PNG\r\n\x1a\n":
        try:
            return tuple(_picdiff().read_png(path)) + ("none", "-")
        except Exception as e:  # picdiff.BadInput
            raise BadInput(str(e))
    if data[:2] == b"\xff\xd8":
        try:
            from PIL import Image
        except ImportError:
            raise BadInput("%s: JPEG needs Pillow, which is not installed; convert it to PNG" % path)
        try:
            im = Image.open(io.BytesIO(data))
            sub, qmean = jpeg_header(path, im)
            im = im.convert("RGB")
        except BadInput:
            raise
        except Exception as e:
            raise BadInput("%s: %s" % (path, e))
        w, h = im.size
        raw = im.tobytes()
        return w, h, [raw[y * w * 3:(y + 1) * w * 3] for y in range(h)], sub, qmean
    raise BadInput("%s: not a PNG, P6 PPM or JPEG" % path)


def sampled_mae(shot, ref, ox, oy):
    s = n = 0
    for y in range(0, SIZE, STEP):
        a = shot[oy + y][ox * 3:(ox + SIZE) * 3]
        b = ref[y]
        for i in range(0, SIZE * 3, STEP * 3):
            s += abs(a[i] - b[i]) + abs(a[i + 1] - b[i + 1]) + abs(a[i + 2] - b[i + 2])
            n += 3
    return s / n


def full_compare(shot, ref, ox, oy, thr):
    total = over = 0
    for y in range(SIZE):
        a = shot[oy + y][ox * 3:(ox + SIZE) * 3]
        b = ref[y]
        d = [abs(p - q) for p, q in zip(a, b)]
        total += sum(d)
        for i in range(0, SIZE * 3, 3):
            if d[i] > thr or d[i + 1] > thr or d[i + 2] > thr:
                over += 1
    return total / (SIZE * SIZE * 3), over / (SIZE * SIZE)


def main(argv):
    ap = argparse.ArgumentParser(description="compare an 800x800 region of a KVM screenshot with a reference")
    ap.add_argument("screenshot")
    ap.add_argument("reference")
    ap.add_argument("--x", type=int, default=560)
    ap.add_argument("--y", type=int, default=140)
    ap.add_argument("--search", type=int, default=4)
    ap.add_argument("--mae", type=float, default=6.0)
    ap.add_argument("--over-share", type=float, default=0.02)
    ap.add_argument("--threshold", type=int, default=32)
    ap.add_argument("--case", default="kvm.region.800x800")
    ap.add_argument("--tsv-row", action="store_true")
    try:
        a = ap.parse_args(argv)
    except SystemExit as e:
        return 2 if e.code else 0
    try:
        if a.search < 0:
            raise BadInput("--search must be >= 0")
        sw, sh, shot, sub, qmean = read_picture(a.screenshot)
        rw, rh, ref = read_picture(a.reference)[:3]
        if (rw, rh) != (SIZE, SIZE):
            raise BadInput("reference is %dx%d, not %dx%d" % (rw, rh, SIZE, SIZE))
        offs = [(dx, dy) for dy in range(-a.search, a.search + 1) for dx in range(-a.search, a.search + 1)
                if 0 <= a.x + dx and a.x + dx + SIZE <= sw and 0 <= a.y + dy and a.y + dy + SIZE <= sh]
        if not offs:
            raise BadInput("region %d,%d+%dx%d is outside the %dx%d screenshot" % (a.x, a.y, SIZE, SIZE, sw, sh))
    except BadInput as e:
        print("kvm-region: bad input: %s" % e, file=sys.stderr)
        return 2
    def expected(o):
        if sub not in SUBSAMPLING:
            return ref
        return subsampled_ref(shot, sw, sh, ref, a.x + o[0], a.y + o[1], sub)

    best = min(offs, key=lambda o: (sampled_mae(shot, expected(o), a.x + o[0], a.y + o[1]), abs(o[0]) + abs(o[1])))
    mae, over = full_compare(shot, expected(best), a.x + best[0], a.y + best[1], a.threshold)
    ok = mae <= a.mae and over <= a.over_share
    st = "Pass" if ok else "Fail"
    print("kvm-region %s mae=%.3f over=%.4f dx=%d dy=%d origin=%d,%d sub=%s qmean=%s"
          " (limits mae<=%g over<=%g thr=%d)"
          % (st, mae, over, best[0], best[1], a.x + best[0], a.y + best[1], sub, qmean,
             a.mae, a.over_share, a.threshold))
    if a.tsv_row:
        print("%s\t%s\t%.3f\tover=%.4f dx=%d dy=%d" % (a.case, st, mae, over, best[0], best[1]))
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
