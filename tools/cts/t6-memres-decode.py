#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Decode the T6 dEQP image's reserved result region into image-console.txt.

Usage: t6-memres-decode.py REGION.bin RUN_DIR

REGION.bin is the raw region as read on the board over ssh.  The layout is
the image writer's (driver/zephyr/lib/board/nanopc_t6/t6_result_region.c,
docs/notes/mali-t6-runner.md "The result region"), little endian:
  0x000 header slot A, 0x020 header slot B (32 bytes each):
        +0x00 magic "T6RH" 0x48523654, +0x04 seq, +0x08 len, +0x0c data_fnv,
        +0x10 lines, +0x14 lost, +0x18 nonce, +0x1c check;
  0x040 arm block, written by the runner: +0x00 magic "T6RA" 0x41523654,
        +0x04 nonce, +0x08 check, +0x0c 0;
  0x100 data: the result lines the image kept, at most 0xdff00 bytes.
check is FNV-1a 32 over the bytes before it (28 of a slot, 8 of the arm
block); data_fnv is FNV-1a 32 over data[0, len).  A slot is valid when its
magic and check are right, its nonce is the arm block's (which must itself be
valid), len <= 0xdff00 fits the region and FNV of the data equals data_fnv.
Of the valid slots the higher seq wins; a torn newer slot falls back to the
other one.  The data goes to RUN_DIR/image-console.txt.  Exit 0 on success,
1 when no slot is valid, 2 on a usage or I/O error.
"""
import os
import struct
import sys

REGION_SIZE = 0xE0000
SLOTS = (("A", 0x000), ("B", 0x020))
SLOT_SIZE = 0x20
ARM_OFF = 0x040
DATA_OFF = 0x100
DATA_MAX = REGION_SIZE - DATA_OFF
HDR_MAGIC = 0x48523654
ARM_MAGIC = 0x41523654
FNV_BASIS = 0x811C9DC5
FNV_PRIME = 0x01000193


def fnv1a32(data):
    h = FNV_BASIS
    for b in data:
        h = ((h ^ b) * FNV_PRIME) & 0xFFFFFFFF
    return h


def arm_nonce(region):
    """The arm block's nonce, or None when the block is not valid."""
    if len(region) < ARM_OFF + 12:
        return None
    magic, nonce, check = struct.unpack_from("<III", region, ARM_OFF)
    if magic != ARM_MAGIC or check != fnv1a32(region[ARM_OFF:ARM_OFF + 8]):
        return None
    return nonce


def pick(region):
    """Return ((slot name, seq, data) or None, reasons)."""
    best = None
    why = []
    nonce = arm_nonce(region)
    if nonce is None:
        return None, ["arm block missing or invalid"]
    for name, off in SLOTS:
        if len(region) < off + SLOT_SIZE:
            why.append("slot %s: region too short" % name)
            continue
        (magic, seq, length, dfnv, _lines, _lost, snonce,
         check) = struct.unpack_from("<8I", region, off)
        if magic != HDR_MAGIC:
            why.append("slot %s: bad magic %#x" % (name, magic))
            continue
        if check != fnv1a32(region[off:off + 28]):
            why.append("slot %s: header check mismatch (torn or stale)" % name)
            continue
        if snonce != nonce:
            why.append("slot %s: nonce %#x is not the arm's" % (name, snonce))
            continue
        if length > DATA_MAX or DATA_OFF + length > len(region):
            why.append("slot %s: length %d beyond the region" % (name, length))
            continue
        data = bytes(region[DATA_OFF:DATA_OFF + length])
        if fnv1a32(data) != dfnv:
            why.append("slot %s: data checksum mismatch (torn or stale)" % name)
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
