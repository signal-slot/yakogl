#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-row: row: tools   imx8mn_pattern selftest.sh (800x800 test picture: reference bytes, KVM region compare)
# gate-row: run: selftest_row driver/samples/imx8mn_pattern/selftest.sh
# Builds gen_reference.c with the host cc, checks reference.ppm is byte-identical to its output, embeds
# it at (560,140) in a synthetic 1920x1080 frame and checks kvm-region-compare passes on it and fails on
# the mirrored frame. Scratch under ${TMPDIR:-$PWD}, never /tmp.
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
tool="$here/../../../tools/cts/kvm-region-compare.py"
work=$(mktemp -d "${TMPDIR:-$PWD}/imx8mnpat.XXXXXX") || exit 1
trap 'rm -rf "$work"' EXIT
cc -std=c99 -Wall -Wextra -Werror -O2 -I"$here" -o "$work/gen" "$here/gen_reference.c" "$here/pattern.c" || exit 1
"$work/gen" "$work/ref.ppm" || exit 1
cmp "$work/ref.ppm" "$here/reference.ppm" || { echo "FAIL: reference.ppm differs from gen_reference output"; exit 1; }
echo "ok   reference.ppm is byte-identical to the generated one"
python3 -I - "$here/reference.ppm" "$work" <<'PY' || exit 1
import sys
ref, work = sys.argv[1:3]
d = open(ref, "rb").read()
hdr = b"P6\n800 800\n255\n"
assert d.startswith(hdr)
body = d[len(hdr):]
rows = [body[y * 2400:(y + 1) * 2400] for y in range(800)]
def frame(pic, path):
    out = [bytes([40, 40, 40]) * 1920 for _ in range(1080)]
    for y in range(800):
        r = bytearray(out[140 + y])
        r[560 * 3:1360 * 3] = pic[y]
        out[140 + y] = bytes(r)
    open(path, "wb").write(b"P6\n1920 1080\n255\n" + b"".join(out))
frame(rows, work + "/frame.ppm")
def mirror(r):
    return b"".join(r[i:i + 3] for i in range(len(r) - 3, -1, -3))
frame([mirror(r) for r in rows], work + "/mirror.ppm")
PY
fail=0
out=$(python3 -I "$tool" "$work/frame.ppm" "$here/reference.ppm" 2>&1); rc=$?
if [ $rc != 0 ]; then echo "FAIL embedded frame: exit $rc: $out"; fail=1; else echo "ok   embedded: $out"; fi
out=$(python3 -I "$tool" "$work/mirror.ppm" "$here/reference.ppm" 2>&1); rc=$?
if [ $rc != 1 ]; then echo "FAIL mirrored frame: exit $rc, want 1: $out"; fail=1; else echo "ok   mirrored fails: $out"; fi
exit $fail
