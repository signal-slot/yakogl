#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Selftest of t6-memres-decode.py on synthetic region images. Host only.
# gate-row: row: tools   t6-memres-decode-selftest.sh (the T6 result-region decoder: valid A, newer B, torn B, bad checksum, nonce, arm, empty; regions in the C header layout)
# gate-row: run: no_board_env bash tools/cts/t6-memres-decode-selftest.sh
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
dec="$here/t6-memres-decode.py"
tmp=$(mktemp -d "${TMPDIR:-/tmp}/t6memres.XXXXXX")
trap 'rm -rf "$tmp"' EXIT

python3 -I - "$tmp" "$here" <<'PY'
import struct, sys, importlib.util, os, re
out, here = sys.argv[1], sys.argv[2]
spec = importlib.util.spec_from_file_location("d", os.path.join(here, "t6-memres-decode.py"))
d = importlib.util.module_from_spec(spec); spec.loader.exec_module(d)

# The layout comes from the image writer's C constants, read from its source.
csrc = open(os.path.join(here, "../../driver/zephyr/lib/board/nanopc_t6/t6_result_region.c")).read()
def c(name):
    m = re.search(r"#define\s+%s\s+(0x[0-9a-fA-F]+)u?" % name, csrc)
    assert m, "constant %s not in t6_result_region.c" % name
    return int(m.group(1), 16)
RH = {n: c("RH_" + n) for n in ("MAGIC", "SEQ", "LEN", "FNV", "LINES", "LOST", "NONCE", "CHECK")}
RA = {n: c("RA_" + n) for n in ("MAGIC", "NONCE", "CHECK")}
SLOT_A, SLOT_B, ARM, DATA = c("RR_SLOT_A"), c("RR_SLOT_B"), c("RR_ARM"), c("RR_DATA")
HDR_MAGIC, ARM_MAGIC = c("RR_HDR_MAGIC"), c("RR_ARM_MAGIC")
BASIS, PRIME = c("FNV_BASIS"), c("FNV_PRIME")
# the decoder agrees with the C source on every constant
assert (d.SLOTS, d.ARM_OFF, d.DATA_OFF) == ((("A", SLOT_A), ("B", SLOT_B)), ARM, DATA)
assert (d.HDR_MAGIC, d.ARM_MAGIC, d.FNV_BASIS, d.FNV_PRIME) == (HDR_MAGIC, ARM_MAGIC, BASIS, PRIME)
assert c("RR_SLOT_SIZE") == d.SLOT_SIZE and RH["CHECK"] == 0x1c and RA["CHECK"] == 8

def fnv(b):
    h = BASIS
    for x in b:
        h = ((h ^ x) * PRIME) & 0xFFFFFFFF
    return h
NONCE = 0x5eed1234
def slot(r, off, seq, data_len, dfnv, nonce=NONCE, lines=1, lost=0, magic=HDR_MAGIC, bad_check=False):
    w = [0] * 7
    for k, v in (("MAGIC", magic), ("SEQ", seq), ("LEN", data_len), ("FNV", dfnv),
                 ("LINES", lines), ("LOST", lost), ("NONCE", nonce)):
        w[RH[k] // 4] = v
    struct.pack_into("<7I", r, off, *w)
    struct.pack_into("<I", r, off + RH["CHECK"], fnv(r[off:off + RH["CHECK"]]) ^ (1 if bad_check else 0))
def image(slots, data, arm_nonce=NONCE, size=0xE0000):
    r = bytearray(size)
    if arm_nonce is not None:
        struct.pack_into("<II", r, ARM + RA["MAGIC"], ARM_MAGIC, arm_nonce)
        struct.pack_into("<I", r, ARM + RA["CHECK"], fnv(r[ARM:ARM + RA["CHECK"]]))
    r[DATA:DATA + len(data)] = data
    for off, seq, ln, dfnv, kw in slots:
        slot(r, off, seq, ln, dfnv, **kw)
    return bytes(r)
def w(name, b):
    open(os.path.join(out, name + ".bin"), "wb").write(b)
A = b"A: case1 Pass\n"
B = b"A: case1 Pass\nB: case2 Fail\n"
sa = (SLOT_A, 1, len(A), fnv(A), {})
sb = (SLOT_B, 2, len(B), fnv(B), {})
w("validA", image([sa], A))
w("validB", image([sa, sb], B))
# B newer but its data checksum cannot match: falls back to A, whose data is a prefix of B's
w("tornB", image([sa, (SLOT_B, 2, len(B), fnv(B) ^ 1, {})], B))
# B newer but its header check is wrong (torn header write)
w("tornBhdr", image([sa, (SLOT_B, 2, len(B), fnv(B), {"bad_check": True})], B))
w("badsum", image([(SLOT_A, 1, len(A), fnv(A) ^ 1, {})], A))
w("badmagic", image([(SLOT_A, 1, len(A), fnv(A), {"magic": 0})], A))
w("badnonce", image([(SLOT_A, 1, len(A), fnv(A), {"nonce": NONCE + 1})], A))
w("noarm", image([sa], A, arm_nonce=None))
w("toolong", image([(SLOT_A, 1, 0xdff01, fnv(A), {})], A))
# the largest length the data area holds
full = bytes((i * 7) & 0xFF for i in range(0xdff00))
w("fullarea", image([(SLOT_A, 1, 0xdff00, fnv(full), {})], full))
w("empty", bytes(0xE0000))
w("short", bytes(8))
w("fullarea.data", full)
# a region in the C layout is not one the old decoder (seq/len/fnv at slot +0x00) could read:
# it would take magic as seq and seq as len and need fnv(data[0:seq]) == len-field.
img = image([sa], A)
o_seq, o_len, o_fnv = struct.unpack_from("<III", img, SLOT_A)
assert o_seq == HDR_MAGIC and fnv(img[DATA:DATA + o_len]) != o_fnv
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
check_full() {
  python3 -I "$dec" "$tmp/fullarea.bin" "$tmp/out-full" 2>/dev/null || { echo "FAIL fullarea"; fail=1; return; }
  cmp -s "$tmp/out-full/image-console.txt" "$tmp/fullarea.data.bin" || { echo "FAIL fullarea data"; fail=1; return; }
  echo "ok fullarea"
}
check_full
A=$'A: case1 Pass'
B=$'A: case1 Pass\nB: case2 Fail'
check validA 0 "$A"
check validB 0 "$B"
check badmagic 1 ""
check badnonce 1 ""
check noarm 1 ""
check toolong 1 ""
check tornBhdr 0 "$A"
# torn B (newer, checksum wrong): fall back to slot A. B's data extends A's
# at the same offset, so A's checksum over its own length still holds.
check tornB 0 "$A"
check badsum 1 ""
check empty 1 ""
check short 1 ""
[ "$(python3 -I "$dec" 2>/dev/null; echo $?)" = 2 ] || { echo "FAIL usage"; fail=1; }
exit $fail
