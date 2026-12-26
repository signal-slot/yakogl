#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# gate-row: row: tools   edid-make: EDID image from a timing round-trips
# gate-row: run: tools/cts/edid-make-selftest.sh
#
# Self-test of tools/cts/edid-make.py: builds an image from the published
# Waveshare 3.4in 800x800 timing (59.4 MHz, 800/68/32/200 both ways, -/-) and
# from 1080P (the panel's vertical front porch 68 does not fit a DTD's 6 bits:
# it reads back as 63/32/205, the same 300 lines of blanking), reads each back, and feeds hex text and a damaged image.
set -eu
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
tool="$here/edid-make.py"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fail() { echo "edid-make-selftest: FAIL: $*" >&2; exit 1; }

panel='edid: preferred 800x800 clk=59400 h=800/68/32/200 v=800/63/32/205 pol=--'
fhd='edid: preferred 1920x1080 clk=148500 h=1920/88/44/148 v=1080/4/5/36 pol=++'

got=$(python3 -I "$tool" from-timing --clk 59400 --h 800/68/32/200 \
    --v 800/68/32/200 --pol=-- -o "$tmp/p.bin")
[ "$got" = "$panel" ] || fail "build: '$got'"
[ "$(wc -c <"$tmp/p.bin")" = 256 ] || fail "image is not 256 bytes"

got=$(python3 -I "$tool" from-edid "$tmp/p.bin" -o "$tmp/p2.bin")
[ "$got" = "$panel" ] || fail "round trip: '$got'"
cmp "$tmp/p.bin" "$tmp/p2.bin" || fail "binary round trip differs"

# hex text, 128-byte base block only: the extension is appended
python3 -I - "$tmp/p.bin" "$tmp/p.hex" <<'PY'
import sys
d = open(sys.argv[1], "rb").read()
open(sys.argv[2], "w").write(" ".join("%02x" % x for x in d[:128]) + "\n")
PY
got=$(python3 -I "$tool" from-edid "$tmp/p.hex" -o "$tmp/p3.bin")
[ "$got" = "$panel" ] || fail "hex: '$got'"
[ "$(wc -c <"$tmp/p3.bin")" = 256 ] || fail "hex image is not 256 bytes"

# the second DTD is 1080P: make it the preferred one and read it
got=$(python3 -I "$tool" from-timing --clk 148500 --h 1920/88/44/148 \
    --v 1080/4/5/36 --pol=++ -o "$tmp/f.bin")
[ "$got" = "$fhd" ] || fail "1080P: '$got'"
second=$(python3 -I - "$tool" "$tmp/p.bin" <<'PY'
import sys, importlib.util
s = importlib.util.spec_from_file_location("em", sys.argv[1])
m = importlib.util.module_from_spec(s); s.loader.exec_module(m)
d = open(sys.argv[2], "rb").read()
t = m.parse_dtd(d[72:90])
print(m.summary(t))
PY
)
[ "$second" = "$fhd" ] || fail "second DTD: '$second'"

# a damaged image is refused
python3 -I - "$tmp/p.bin" "$tmp/bad.bin" <<'PY'
import sys
b = bytearray(open(sys.argv[1], "rb").read()); b[60] ^= 1
open(sys.argv[2], "wb").write(b)
PY
if python3 -I "$tool" from-edid "$tmp/bad.bin" >/dev/null 2>&1; then
    fail "a bad checksum was accepted"
fi
echo "edid-make-selftest: ok"
