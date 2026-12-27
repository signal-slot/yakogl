#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Selftest of t6-memres-decode.py on synthetic region images. Host only.
# gate-row: row: tools   t6-memres-decode-selftest.sh (the T6 result-region decoder: valid A, newer B, torn B, bad checksum, empty)
# gate-row: run: no_board_env bash tools/cts/t6-memres-decode-selftest.sh
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
dec="$here/t6-memres-decode.py"
tmp=$(mktemp -d "${TMPDIR:-/tmp}/t6memres.XXXXXX")
trap 'rm -rf "$tmp"' EXIT

python3 -I - "$tmp" <<'PY'
import struct, sys, importlib.util, os
spec = importlib.util.spec_from_file_location("d", os.path.join(os.path.dirname(os.path.abspath("tools/cts/t6-memres-decode.py")), "t6-memres-decode.py"))
d = importlib.util.module_from_spec(spec); spec.loader.exec_module(d)
out = sys.argv[1]
A = b"A: case1 Pass\n"
B = b"A: case1 Pass\nB: case2 Fail\n"
def image(slots, data, size=0xE0000):
    r = bytearray(size)
    r[0x100:0x100 + len(data)] = data
    for off, seq, ln, cs in slots:
        struct.pack_into("<III", r, off, seq, ln, cs)
    return bytes(r)
def w(name, b):
    open(os.path.join(out, name + ".bin"), "wb").write(b)
w("validA", image([(0, 1, len(A), d.fnv1a32(A))], A))
w("validB", image([(0, 1, len(A), d.fnv1a32(A)), (0x20, 2, len(B), d.fnv1a32(B))], B))
# B newer but torn: data is B's, slot A's checksum no longer matches either
w("tornB", image([(0, 1, len(A), d.fnv1a32(A)), (0x20, 2, len(B), d.fnv1a32(B) ^ 1)], B))
w("badsum", image([(0, 1, len(A), d.fnv1a32(A) ^ 1)], A))
w("empty", bytes(0xE0000))
w("short", bytes(8))
PY

fail=0
check() { # name expect_rc expect_text
  local n=$1 rc=$2 want=$3 got=0
  python3 -I "$dec" "$tmp/$n.bin" "$tmp/out-$n" 2>"$tmp/$n.err" || got=$?
  if [ "$got" != "$rc" ]; then echo "FAIL $n: exit $got, want $rc"; cat "$tmp/$n.err"; fail=1; return; fi
  if [ "$rc" = 0 ]; then
    if [ "$(cat "$tmp/out-$n/image-console.txt")" != "$want" ]; then echo "FAIL $n: wrong data"; fail=1; return; fi
  else
    [ -e "$tmp/out-$n/image-console.txt" ] && { echo "FAIL $n: wrote output"; fail=1; return; }
    grep -q 'no valid result header' "$tmp/$n.err" || { echo "FAIL $n: no message"; fail=1; return; }
  fi
  echo "ok $n"
}
A=$'A: case1 Pass'
B=$'A: case1 Pass\nB: case2 Fail'
check validA 0 "$A"
check validB 0 "$B"
# torn B (newer, checksum wrong): fall back to slot A. B's data extends A's
# at the same offset, so A's checksum over its own length still holds.
check tornB 0 "$A"
check badsum 1 ""
check empty 1 ""
check short 1 ""
[ "$(python3 -I "$dec" 2>/dev/null; echo $?)" = 2 ] || { echo "FAIL usage"; fail=1; }
exit $fail
