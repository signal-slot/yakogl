#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Decode the T6 dEQP image's reserved result region into image-console.txt.

Usage: t6-memres-decode.py REGION.bin RUN_DIR

REGION.bin is the raw region (physical 0x110000, size 0xe0000) as read on the
board over ssh.  Layout (little endian):
  0x000 header slot A, 0x020 header slot B: u32 seq, u32 length, u32 FNV-1a 32
        of the data (the rest of the slot is reserved);
  0x040 arm block, written by the runner (ignored here);
  0x100 data: the result lines the image would print on the console.
The newest slot (highest seq) whose checksum matches wins.  The data goes to
RUN_DIR/image-console.txt.  Exit 0 on success, 1 when no slot is valid,
2 on a usage or I/O error.
"""
import os
import struct
import sys

REGION_SIZE = 0xE0000
SLOTS = (("A", 0x000), ("B", 0x020))
DATA_OFF = 0x100


def fnv1a32(data):
    h = 0x811C9DC5
    for b in data:
        h = ((h ^ b) * 0x01000193) & 0xFFFFFFFF
    return h


def pick(region):
    """Return (slot name, seq, data) of the newest valid slot, or (None, reason)."""
    best = None
    why = []
    for name, off in SLOTS:
        if len(region) < off + 12:
            why.append("slot %s: region too short" % name)
            continue
        seq, length, csum = struct.unpack_from("<III", region, off)
        if seq == 0 or seq == 0xFFFFFFFF:
            why.append("slot %s: empty (seq %#x)" % (name, seq))
            continue
        if DATA_OFF + length > len(region) or DATA_OFF + length > REGION_SIZE:
            why.append("slot %s: length %d beyond the region" % (name, length))
            continue
        data = bytes(region[DATA_OFF:DATA_OFF + length])
        if fnv1a32(data) != csum:
            why.append("slot %s: checksum mismatch (torn or stale)" % name)
            continue
        if best is None or seq > best[1]:
            best = (name, seq, data)
    return best, why


def main(argv):
    if len(argv) != 3:
        sys.stderr.write(__doc__)
        return 2
    try:
        with open(argv[1], "rb") as f:
            region = f.read()
    except OSError as e:
        sys.stderr.write("t6-memres-decode: cannot read %s: %s\n" % (argv[1], e))
        return 2
    best, why = pick(region)
    if best is None:
        sys.stderr.write("t6-memres-decode: no valid result header (%s)\n" % "; ".join(why))
        return 1
    name, seq, data = best
    try:
        os.makedirs(argv[2], exist_ok=True)
        with open(os.path.join(argv[2], "image-console.txt"), "wb") as f:
            f.write(data)
    except OSError as e:
        sys.stderr.write("t6-memres-decode: cannot write: %s\n" % e)
        return 2
    sys.stderr.write("t6-memres-decode: slot %s seq %d, %d bytes\n" % (name, seq, len(data)))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
