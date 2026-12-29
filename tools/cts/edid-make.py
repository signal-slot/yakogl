#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Build an EDID image for the NanoKVM (Python 3 stdlib only; run with -I).

  edid-make.py from-edid FILE -o OUT.bin
      FILE: raw EDID bytes, binary or hex text. Checks the header and every
      block's checksum, prints the preferred detailed timing as one line

        edid: preferred WxH clk=<kHz> h=<active>/<fp>/<sync>/<bp> v=... pol=<h><v>

      and writes OUT.bin (see "Format").

  edid-make.py from-timing --clk KHZ --h A/FP/SYNC/BP --v A/FP/SYNC/BP \\
                           --pol=HV -o OUT.bin
      A valid base block whose preferred mode is that timing, a second DTD
      of 1920x1080@60 (148.5 MHz, 2200x1125) and a CTA-861 extension block.
      --pol=XY (the = is needed for -- values) is two characters, + or -, for hsync and vsync (default --).
      The same one-line summary is printed.

Format. Sipeed's NanoKVM FAQ (wiki.sipeed.com/hardware/en/kvm/NanoKVM/faq.html)
applies an EDID with `/kvmapp/system/tool/nanokvm_update_edid FILE.bin` and
ships E21_NanoKVM.bin; it does not state the file's layout, and nothing public
found says more.
A vertical front porch over 63 lines does not fit a DTD: the excess moves to
the back porch (same blanking and sync width) with a note on stderr. So the output is a plain 256-byte binary (base block plus one
CTA-861 extension block), the layout a binary EDID file normally has. That
the NanoKVM tool takes exactly this is NOT verified. An input of 128 bytes
gets an empty CTA extension appended (extension count and checksum fixed);
an input of 256 bytes or more is kept as read, cut to 256.
"""
import argparse
import re
import sys

HEADER = bytes([0, 255, 255, 255, 255, 255, 255, 0])
HEX_TEXT = re.compile(rb"^[0-9A-Fa-f\sx:,]+$")


def fix_sum(block):
    b = bytearray(block)
    b[127] = (-sum(b[:127])) & 0xFF
    return bytes(b)


def load(path):
    raw = open(path, "rb").read()
    if raw[:8] != HEADER and HEX_TEXT.match(raw):
        txt = re.sub(rb"0[xX]", b"", raw)
        digits = re.sub(rb"[^0-9A-Fa-f]", b"", txt)
        if len(digits) % 2:
            raise SystemExit("edid-make: odd number of hex digits")
        raw = bytes.fromhex(digits.decode())
    return raw


def validate(data):
    if len(data) < 128 or len(data) % 128:
        raise SystemExit("edid-make: length %d is not a multiple of 128" % len(data))
    if data[:8] != HEADER:
        raise SystemExit("edid-make: bad header")
    for i in range(0, len(data), 128):
        if sum(data[i:i + 128]) & 0xFF:
            raise SystemExit("edid-make: block %d checksum is wrong" % (i // 128))
    if len(data) > 128 and data[126] != len(data) // 128 - 1:
        raise SystemExit("edid-make: extension count %d does not match length" % data[126])


def parse_dtd(d):
    clk = (d[0] | d[1] << 8) * 10
    if clk == 0:
        return None
    ha = d[2] | (d[4] >> 4) << 8
    hb = d[3] | (d[4] & 15) << 8
    va = d[5] | (d[7] >> 4) << 8
    vb = d[6] | (d[7] & 15) << 8
    hfp = d[8] | (d[11] >> 6) << 8
    hs = d[9] | ((d[11] >> 4) & 3) << 8
    vfp = (d[10] >> 4) | ((d[11] >> 2) & 3) << 4
    vs = (d[10] & 15) | (d[11] & 3) << 4
    return dict(clk=clk, h=(ha, hfp, hs, hb - hfp - hs), v=(va, vfp, vs, vb - vfp - vs),
                pol=("+" if d[17] & 2 else "-") + ("+" if d[17] & 4 else "-"))


def preferred(data):
    t = parse_dtd(data[54:72])
    if t is None:
        raise SystemExit("edid-make: no preferred detailed timing")
    return t


def summary(t):
    return "edid: preferred %dx%d clk=%d h=%s v=%s pol=%s" % (
        t["h"][0], t["v"][0], t["clk"], "/".join(map(str, t["h"])),
        "/".join(map(str, t["v"])), t["pol"])


def make_dtd(clk, h, v, pol, size_mm=(0, 0)):
    ha, hfp, hs, hbp = h
    va, vfp, vs, vbp = v
    if vfp > 63 and vs <= 63:
        # The DTD's vertical front porch has 6 bits. The excess moves to the
        # back porch: same blanking, same sync width, the image sits that
        # many lines later in the frame.
        print("edid-make: vertical front porch %d does not fit 6 bits: "
              "%d lines moved to the back porch" % (vfp, vfp - 63), file=sys.stderr)
        vbp += vfp - 63
        vfp = 63
    hb, vb = hfp + hs + hbp, vfp + vs + vbp
    if clk % 10 or not 10 <= clk <= 655350:
        raise SystemExit("edid-make: clk must be a multiple of 10 kHz up to 655350")
    if max(ha, hb) > 4095 or max(va, vb) > 4095 or hfp > 1023 or hs > 1023 or vfp > 63 or vs > 63:
        raise SystemExit("edid-make: a timing field does not fit the DTD")
    if min(h + v) < 0 or ha == 0 or va == 0:
        raise SystemExit("edid-make: bad timing")
    c = clk // 10
    d = bytearray(18)
    d[0], d[1] = c & 255, c >> 8
    d[2], d[3], d[4] = ha & 255, hb & 255, (ha >> 8) << 4 | hb >> 8
    d[5], d[6], d[7] = va & 255, vb & 255, (va >> 8) << 4 | vb >> 8
    d[8], d[9] = hfp & 255, hs & 255
    d[10] = (vfp & 15) << 4 | (vs & 15)
    d[11] = (hfp >> 8) << 6 | (hs >> 8) << 4 | (vfp >> 4) << 2 | (vs >> 4)
    mw, mh = size_mm
    d[12], d[13], d[14] = mw & 255, mh & 255, (mw >> 8) << 4 | mh >> 8
    d[17] = 0x18 | (2 if pol[0] == "+" else 0) | (4 if pol[1] == "+" else 0)
    return bytes(d)


def text_desc(tag, text):
    return bytes([0, 0, 0, tag, 0]) + (text + "\n").ljust(13).encode()[:13]


def base_block(first, second):
    t1 = parse_dtd(first)
    hz = [t["clk"] * 1000 / ((sum(t["h"])) * sum(t["v"])) for t in (t1, parse_dtd(second))]
    hk = [t["clk"] / sum(t["h"]) for t in (t1, parse_dtd(second))]
    clk_max = max(t1["clk"], parse_dtd(second)["clk"])
    rng = bytes([0, 0, 0, 0xFD, 0,
                 max(1, int(min(hz)) - 5), int(max(hz)) + 6,
                 max(1, int(min(hk)) - 5), int(max(hk)) + 6,
                 (clk_max // 10000) + 1, 0, 0x0A] + [0x20] * 6)
    b = bytearray(128)
    b[0:8] = HEADER
    b[8:10] = bytes([0x2E, 0x6B])          # manufacturer "YKG"
    b[10:12] = bytes([1, 0])               # product code
    b[16:18] = bytes([1, 36])              # week 1, year 2026
    b[18:20] = bytes([1, 4])               # EDID 1.4
    b[20] = 0x80 | 0x20 | 0x05             # digital, 8 bit, HDMI-a
    b[21:23] = bytes([0, 0])               # size undefined
    b[23] = 120                            # gamma 2.2
    b[24] = 0x0A                           # RGB 4:4:4, preferred timing in DTD1
    b[25:35] = bytes([0xEE, 0x91, 0xA3, 0x54, 0x4C, 0x99, 0x26, 0x0F, 0x50, 0x54])  # sRGB
    for i in range(8):
        b[38 + 2 * i:40 + 2 * i] = bytes([1, 1])   # standard timings unused
    b[54:72] = first
    b[72:90] = second
    b[90:108] = text_desc(0xFC, "YAKOGL EDID")
    b[108:126] = rng
    b[126] = 1
    return fix_sum(b)


def cta_block():
    b = bytearray(128)
    b[0], b[1], b[2], b[3] = 0x02, 0x03, 4, 0x00   # CTA-861 rev 3, no DTDs, no basic audio
    b[4] = 0x03 << 5 | 5                           # vendor specific data block, 5 bytes
    b[5:8] = bytes([0x03, 0x0C, 0x00])             # HDMI OUI 00-0C-03
    b[8:10] = bytes([0x10, 0x00])                  # physical address 1.0.0.0
    b[2] = 10
    return fix_sum(b)


def to_256(data):
    if len(data) == 128:
        b = bytearray(data)
        b[126] = 1
        return fix_sum(b) + cta_block()
    return bytes(data[:256])


def parse_triple(s, name):
    try:
        v = tuple(int(x) for x in s.split("/"))
    except ValueError:
        v = ()
    if len(v) != 4:
        raise SystemExit("edid-make: %s must be <active>/<fp>/<sync>/<bp>" % name)
    return v


def main(argv):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    a = sub.add_parser("from-edid")
    a.add_argument("file")
    a.add_argument("-o", "--out")
    t = sub.add_parser("from-timing")
    t.add_argument("--clk", type=int, required=True, help="pixel clock, kHz")
    t.add_argument("--h", required=True)
    t.add_argument("--v", required=True)
    t.add_argument("--pol", default="--")
    t.add_argument("-o", "--out", required=True)
    args = ap.parse_args(argv)
    if args.cmd == "from-edid":
        data = load(args.file)
        validate(data)
        out = to_256(data)
        validate(out)
    else:
        if len(args.pol) != 2 or set(args.pol) - set("+-"):
            raise SystemExit("edid-make: --pol is two of + and -")
        first = make_dtd(args.clk, parse_triple(args.h, "--h"), parse_triple(args.v, "--v"), args.pol)
        second = make_dtd(148500, (1920, 88, 44, 148), (1080, 4, 5, 36), "++")
        out = base_block(first, second) + cta_block()
        validate(out)
    print(summary(preferred(out)))
    if args.out:
        with open(args.out, "wb") as f:
            f.write(out)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
