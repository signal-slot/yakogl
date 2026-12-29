#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# uimage_selftest.sh - tools/board/uimage.py (the legacy U-Boot image header
# without u-boot-tools): a script image's header fields and both CRCs against
# values computed here by a separate bitwise CRC-32 and byte arithmetic, and,
# when mkimage is installed, byte identity with mkimage at a fixed time.
# gate-row: row: tools   uimage.py self-test
# gate-row: run: tools/board/selftest/uimage_selftest.sh
#
#   tools/board/selftest/uimage_selftest.sh
#
# Prints "uimage_selftest: ok" and exits 0, or names the failure and exits 1.
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
U=$HERE/../uimage.py
T=$(mktemp -d "${TMPDIR:-/tmp}/uimage.XXXXXX") || exit 1
trap 'rm -rf "$T"' EXIT
printf 'echo hello\nsetenv x 1\n' > "$T/src.cmd"
TS=1700000000
python3 -I "$U" -A arm64 -O linux -T script -C none -n yakogl --time $TS -d "$T/src.cmd" "$T/out.scr" || { echo "uimage_selftest: FAIL: uimage.py failed"; exit 1; }
python3 -I - "$T/src.cmd" "$T/out.scr" $TS <<'PY' || exit 1
import sys
src = open(sys.argv[1], "rb").read()
img = open(sys.argv[2], "rb").read()
ts = int(sys.argv[3])

def crc32(b):  # bitwise, independent of zlib
    c = 0xFFFFFFFF
    for x in b:
        c ^= x
        for _ in range(8):
            c = (c >> 1) ^ (0xEDB88320 if c & 1 else 0)
    return c ^ 0xFFFFFFFF

def be(n, w=4):
    return n.to_bytes(w, "big")

data = be(len(src)) + be(0) + src
want = [("magic", img[0:4], be(0x27051956)),
        ("time", img[8:12], be(ts)),
        ("size", img[12:16], be(len(data))),
        ("load", img[16:20], be(0)),
        ("entry", img[20:24], be(0)),
        ("dcrc", img[24:28], be(crc32(data))),
        ("os/arch/type/comp", img[28:32], bytes([5, 22, 6, 0])),
        ("name", img[32:64], b"yakogl".ljust(32, b"\0")),
        ("data", img[64:], data)]
bad = 0
for n, got, w in want:
    if got != w:
        print("uimage_selftest: FAIL: %s: %s, want %s" % (n, got.hex(), w.hex()))
        bad = 1
h = bytearray(img[:64])
h[4:8] = b"\0\0\0\0"
if img[4:8] != be(crc32(bytes(h))):
    print("uimage_selftest: FAIL: header crc")
    bad = 1
if len(img) != 64 + len(data):
    print("uimage_selftest: FAIL: length")
    bad = 1
sys.exit(bad)
PY
if command -v mkimage > /dev/null 2>&1; then
    SOURCE_DATE_EPOCH=$TS mkimage -A arm64 -O linux -T script -C none -n yakogl -d "$T/src.cmd" "$T/ref.scr" > /dev/null || { echo "uimage_selftest: FAIL: mkimage failed"; exit 1; }
    cmp -s "$T/ref.scr" "$T/out.scr" || { echo "uimage_selftest: FAIL: differs from mkimage's output"; exit 1; }
    echo "uimage_selftest: byte-identical with mkimage"
fi
echo "uimage_selftest: ok"
