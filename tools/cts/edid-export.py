#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Write the EDID byte array of a Rust source file to a binary file.

  python3 -I tools/cts/edid-export.py [-o OUT.bin] [FILE.rs]

FILE defaults to driver/rust/src/ip/edid/wsd034.rs (the Waveshare 3.4in
800x800 panel). The bytes of `const EDID: [u8; N] = [ ... ];` are parsed
(comments skipped), every 128-byte block must sum to 0 mod 256 and the length
must be a multiple of 128, else the exit status is 1 and nothing is written.
OUT defaults to wsd034-edid.bin in the current directory. Prints one line
"edid-export: N bytes, B block(s), checksums ok -> OUT". The result is the
raw EDID that tools/cts/edid-make.py from-edid reads.
"""
import argparse
import os
import re
import sys

DEFAULT = os.path.join(os.path.dirname(os.path.abspath(__file__)),
                       "..", "..", "driver", "rust", "src", "ip", "edid", "wsd034.rs")


def parse(text):
    text = re.sub(r"//[^\n]*", "", text)
    text = re.sub(r"/\*.*?\*/", "", text, flags=re.S)
    m = re.search(r"\bconst\s+EDID\s*:[^=]*=\s*\[(.*?)\]\s*;", text, re.S)
    if not m:
        raise ValueError("no `const EDID: [u8; N] = [...]` found")
    items = [s.strip() for s in m.group(1).split(",") if s.strip()]
    out = bytearray()
    for s in items:
        if not re.fullmatch(r"0[xX][0-9a-fA-F]{1,2}|\d{1,3}", s):
            raise ValueError("not a byte: %r" % s)
        v = int(s, 0)
        if v > 255:
            raise ValueError("not a byte: %r" % s)
        out.append(v)
    return bytes(out)


def check(data):
    if not data or len(data) % 128:
        raise ValueError("length %d is not a multiple of 128" % len(data))
    for i in range(0, len(data), 128):
        s = sum(data[i:i + 128]) & 0xFF
        if s:
            raise ValueError("block %d checksum: sum is 0x%02x, not 0" % (i // 128, s))


def main(argv):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("file", nargs="?", default=DEFAULT)
    ap.add_argument("-o", "--out", default="wsd034-edid.bin")
    a = ap.parse_args(argv)
    try:
        with open(a.file, encoding="utf-8") as f:
            data = parse(f.read())
        check(data)
    except (OSError, ValueError) as e:
        print("edid-export: %s: %s" % (a.file, e), file=sys.stderr)
        return 1
    with open(a.out, "wb") as f:
        f.write(data)
    print("edid-export: %d bytes, %d block(s), checksums ok -> %s"
          % (len(data), len(data) // 128, a.out))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
