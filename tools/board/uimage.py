#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""uimage.py - the legacy U-Boot image header, without u-boot-tools.

Replaces the one mkimage call of tools/board/imx8mn.sh:
    mkimage -A arm64 -O linux -T script -C none -n yakogl -d SRC OUT
as
    python3 -I tools/board/uimage.py -A arm64 -O linux -T script -C none -n yakogl -d SRC OUT

Standard library only. Covers the options imx8mn.sh uses: -A arm64 (also
arm), -O linux, -T script (also kernel, standalone: a plain payload), -C none,
-n NAME (at most 31 bytes), -d SRC, -a LOAD and -e ENTRY (hex, default 0), and
the time from SOURCE_DATE_EPOCH (else now), or --time N.

The header is 64 bytes, big-endian: magic 0x27051956, header CRC32 (computed
with its own field zero), time, data size, load, entry, data CRC32, os, arch,
type, comp (one byte each), name (32 bytes, NUL padded). For type script the
data is mkimage's multi-file table first: the script's length as a big-endian
32-bit word, a zero word ending the table, then the script.
"""
import os
import struct
import sys
import time
import zlib

MAGIC = 0x27051956
OS = {"linux": 5}
ARCH = {"arm": 2, "arm64": 22}
TYPE = {"standalone": 1, "kernel": 2, "script": 6}
COMP = {"none": 0}


def build(data, arch, os_, typ, comp, name, load=0, entry=0, when=0):
    if typ == "script":
        data = struct.pack(">II", len(data), 0) + data
    nb = name.encode()
    if len(nb) > 31:
        raise ValueError("name longer than 31 bytes")
    head = struct.pack(">7I4B32s", MAGIC, 0, when, len(data), load, entry,
                       zlib.crc32(data) & 0xFFFFFFFF,
                       OS[os_], ARCH[arch], TYPE[typ], COMP[comp], nb)
    hcrc = zlib.crc32(head) & 0xFFFFFFFF
    return head[:4] + struct.pack(">I", hcrc) + head[8:] + data


def main(argv):
    o = {"-A": None, "-O": None, "-T": None, "-C": None, "-n": "", "-d": None,
         "-a": "0", "-e": "0", "--time": None}
    args = argv[1:]
    out = None
    while args:
        k = args.pop(0)
        if k in o and args:
            o[k] = args.pop(0)
        elif out is None and not k.startswith("-"):
            out = k
        else:
            sys.stderr.write("uimage.py: unsupported argument %s\n" % k)
            return 2
    for k, tab in (("-A", ARCH), ("-O", OS), ("-T", TYPE), ("-C", COMP)):
        if o[k] not in tab:
            sys.stderr.write("uimage.py: %s %s is not supported (%s)\n"
                             % (k, o[k], ", ".join(tab)))
            return 2
    if not o["-d"] or not out:
        sys.stderr.write("usage: uimage.py -A arch -O os -T type -C comp [-n name] [-a load] [-e entry] -d SRC OUT\n")
        return 2
    try:
        with open(o["-d"], "rb") as f:
            data = f.read()
        if o["--time"] is not None:
            when = int(o["--time"])
        else:
            when = int(os.environ.get("SOURCE_DATE_EPOCH") or time.time())
        img = build(data, o["-A"], o["-O"], o["-T"], o["-C"], o["-n"],
                    int(o["-a"], 16), int(o["-e"], 16), when & 0xFFFFFFFF)
        with open(out, "wb") as f:
            f.write(img)
    except (OSError, ValueError) as e:
        sys.stderr.write("uimage.py: %s\n" % e)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
