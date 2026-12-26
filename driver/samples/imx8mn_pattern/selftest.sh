#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-row: row: tools   imx8mn_pattern selftest.sh (the 800x800 test picture: reference byte for byte, found in a 1920x1080 frame, not in a mirrored one)
# gate-row: run: selftest_row driver/samples/imx8mn_pattern/selftest.sh
# Builds gen_reference.c with the host cc, checks that reference.ppm is byte for
# byte what it writes, that the reference has no NUL byte in its first 16 KiB,
# embeds it in a synthetic 1920x1080 frame at (563,142) and checks that
# tools/cts/kvm-region-compare.py passes on that frame (finding the shift) and
# fails on a copy with the picture mirrored. Host only; scratch under
# ${TMPDIR:-$PWD}, never /tmp.
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
tool="$root/tools/cts/kvm-region-compare.py"
work=$(mktemp -d "${TMPDIR:-$PWD}/imx8mnpat.XXXXXX") || exit 1
trap 'rm -rf "$work"' EXIT
fail() { echo "imx8mn_pattern selftest: FAIL: $*" >&2; exit 1; }

"${CC:-cc}" -std=c99 -Wall -Wextra -Werror -O1 -I"$here" -o "$work/gen" \
	"$here/gen_reference.c" "$here/pattern.c" || fail "generator does not build"
"$work/gen" "$work/ref.ppm" || fail "generator failed"
cmp -s "$work/ref.ppm" "$here/reference.ppm" || fail "reference.ppm differs from the generator's output"
head -c 16384 "$here/reference.ppm" | LC_ALL=C grep -q -P '\x00' && fail "NUL byte in the first 16 KiB of reference.ppm"

python3 -I - "$here/reference.ppm" "$work" <<'PY' || fail "frame build"
import sys
ref, work = sys.argv[1:3]
d = open(ref, "rb").read()
body = d[-800 * 800 * 3:]
rows = [body[y * 2400:(y + 1) * 2400] for y in range(800)]
ox, oy = 563, 142
for name, rr in (("good", rows), ("mirror", [r and b"".join(r[i:i + 3] for i in range(2397, -1, -3)) for r in rows])):
    frame = [bytearray(b"\x20\x30\x40" * 1920) for _ in range(1080)]
    for y in range(800):
        frame[oy + y][ox * 3:(ox + 800) * 3] = rr[y]
    with open("%s/%s.ppm" % (work, name), "wb") as f:
        f.write(b"P6\n1920 1080\n255\n")
        for r in frame:
            f.write(r)
PY

out=$(python3 -I "$tool" "$work/good.ppm" "$here/reference.ppm") || fail "compare fails on the embedded frame: $out"
case "$out" in *"dx=3 dy=2"*) ;; *) fail "origin not found at +3,+2: $out" ;; esac
echo "$out"
out=$(python3 -I "$tool" "$work/mirror.ppm" "$here/reference.ppm") && fail "compare passes on the mirrored frame: $out"
echo "$out"
echo "imx8mn_pattern selftest: ok"
