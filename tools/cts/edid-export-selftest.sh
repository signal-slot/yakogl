#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# gate-row: row: tools   edid-export-selftest.sh (wsd034.rs's EDID bytes written to a .bin, checksums, a corrupted copy refused)
# gate-row: run: selftest_row tools/cts/edid-export-selftest.sh
#
# Self-test of tools/cts/edid-export.py: exports the Waveshare panel's EDID
# from driver/rust/src/ip/edid/wsd034.rs, compares it with the array's own
# bytes, checks every block's checksum and the preferred detailed timing
# (800x800, 59.4 MHz), and checks that a copy with one byte changed is
# refused with no output written.
set -eu
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
tool="$here/edid-export.py"
src="$here/../../driver/rust/src/ip/edid/wsd034.rs"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fail() { echo "edid-export-selftest: FAIL: $*" >&2; exit 1; }

python3 -I "$tool" -o "$tmp/a.bin" "$src" >/dev/null || fail "export of wsd034.rs"
python3 -I "$tool" -o "$tmp/d.bin" >/dev/null || fail "default source"
cmp -s "$tmp/a.bin" "$tmp/d.bin" || fail "default source differs"

python3 -I - "$src" "$tmp/a.bin" <<'PY' || fail "content"
import re, sys
src, binp = sys.argv[1:]
data = open(binp, "rb").read()
text = re.sub(r"//[^\n]*", "", open(src).read())
m = re.search(r"const EDID[^=]*=\s*\[(.*?)\];", text, re.S)
want = bytes(int(x, 16) for x in re.findall(r"0x([0-9a-fA-F]{2})", m.group(1)))
assert data == want, "bytes differ from the array"
assert data[:8] == bytes([0, 255, 255, 255, 255, 255, 255, 0]), "header"
assert len(data) % 128 == 0 and data, "length"
for i in range(0, len(data), 128):
    assert sum(data[i:i + 128]) % 256 == 0, "checksum block %d" % (i // 128)
d = data[54:72]
clk = (d[0] | d[1] << 8) * 10
ha = d[2] | (d[4] & 0xF0) << 4
va = d[5] | (d[7] & 0xF0) << 4
assert (ha, va, clk) == (800, 800, 59400), (ha, va, clk)
PY

# one byte changed in the array: refused, nothing written
sed '0,/0x5e, 0x64/s/0x5e, 0x64/0x5f, 0x64/' "$src" >"$tmp/bad.rs"
cmp -s "$src" "$tmp/bad.rs" && fail "corrupting the copy did not change it"
if python3 -I "$tool" -o "$tmp/bad.bin" "$tmp/bad.rs" 2>"$tmp/err"; then
    fail "corrupted copy accepted"
fi
[ ! -e "$tmp/bad.bin" ] || fail "output written for a corrupted copy"
grep -q checksum "$tmp/err" || fail "refusal does not name the checksum"

# a file without the array is refused
echo 'fn main() {}' >"$tmp/none.rs"
if python3 -I "$tool" -o "$tmp/n.bin" "$tmp/none.rs" 2>/dev/null; then
    fail "file without EDID accepted"
fi
echo "edid-export-selftest: ok"
