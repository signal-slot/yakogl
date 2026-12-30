#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Selftest of t6-memres-decode.py on synthetic region images, and of the
# image's writer (t6_result_region.c itself, compiled here for the host over
# stand-ins for Zephyr's headers) against it: which lines of a gl_test and a
# glmark2 console are kept, that runs of their size fit, and that a line that
# does not fit is counted as lost. Host only (python3 and cc).
# gate-row: row: tools   t6-memres-decode-selftest.sh (the T6 result region: the decoder on valid, torn, stale and unarmed regions; the image's writer keeps gl_test's and glmark2's lines and counts lost ones)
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
say() { # <what> <0 = ok>
  if [ "$2" = 0 ]; then echo "ok $1"; else echo "FAIL $1"; fail=1; fi
}
say "the message has the lines and the lost count" \
  "$([ "$(cat "$tmp/validB.err")" = 't6-memres-decode: slot B seq 2, 28 bytes, 1 lines, 0 lost' ]; echo $?)"

# ---- the image's writer, on the host ----------------------------------------
board="$here/../../driver/zephyr/lib/board/nanopc_t6"
fix="$here/../../driver/tools/kexec-zephyr/testdata"
kconfig() { sed -n "/^config YAKOGL_NANOPC_T6_RESULT_REGION_$1\$/,/^config /s/^\tdefault \(0x[0-9a-fA-F]*\)\$/\1/p" "$board/Kconfig"; }
mkdir -p "$tmp/inc/zephyr/sys"
for h in kernel init devicetree sys/barrier sys/device_mmio sys/printk sys/printk-hooks sys/libc-hooks sys/sys_io sys/util; do
  echo '#include "host.h"' > "$tmp/inc/zephyr/$h.h"
done
cat > "$tmp/inc/host.h" <<'EOF'
#pragma once
#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#define BUILD_ASSERT(c, m) _Static_assert(c, m)
#define IS_ENABLED(c) 0
#define ARRAY_SIZE(a) (sizeof(a) / sizeof((a)[0]))
#define STRINGIFY_(s) #s
#define STRINGIFY(s) STRINGIFY_(s)
#define DT_CHOSEN(n) 0
#define DT_REG_ADDR(n) 0x10000000u
#define DT_REG_SIZE(n) 0x10000000u
#define SYS_INIT(f, level, prio) _Static_assert(1, "")
#define K_MEM_CACHE_NONE 0
#define CONFIG_STDOUT_CONSOLE 1
#define CONFIG_CONSOLE_INIT_PRIORITY 60
typedef uintptr_t mm_reg_t;
typedef int (*printk_hook_fn_t)(int);
extern uint8_t dram[];
extern printk_hook_fn_t hook;
#define device_map(p, a, n, f) (*(p) = (uintptr_t)dram)
static inline uint32_t sys_read32(mm_reg_t a) { return *(volatile uint32_t *)a; }
static inline void sys_write32(uint32_t v, mm_reg_t a) { *(volatile uint32_t *)a = v; }
static inline void sys_write8(uint8_t v, mm_reg_t a) { *(volatile uint8_t *)a = v; }
#define barrier_dmem_fence_full() ((void)0)
#define barrier_dsync_fence_full() ((void)0)
#define irq_lock() 0u
#define irq_unlock(k) ((void)(k))
#define k_is_in_isr() false
#define __printk_get_hook() hook
#define __printk_hook_install(f) (hook = (f))
#define __stdout_hook_install(f) ((void)(f))
static inline void printk(const char *f, ...)
{
	char b[1024];
	va_list ap;

	va_start(ap, f);
	vsnprintf(b, sizeof(b), f, ap);
	va_end(ap);
	for (char *c = b; *c; c++)
		hook(*c);
}
EOF
cat > "$tmp/writer.c" <<'EOF'
/* writer REGION < console: the region file as the board's DRAM, the console
 * through the hook, every byte passed on to stdout. */
#include "host.h"
#define printf host_printf /* the source is Zephyr's: no libc output in it */
#include "t6_result_region.c"
#undef printf
_Alignas(4096) uint8_t dram[RR_SIZE];
printk_hook_fn_t hook = putchar;
int main(int argc, char **argv)
{
	FILE *f = argc == 2 ? fopen(argv[1], "r+b") : NULL;
	int c;

	if (!f || fread(dram, 1, RR_SIZE, f) != RR_SIZE)
		return 2;
	t6_result_region_init();
	t6_result_region_report();
	while ((c = getchar()) != EOF)
		hook(c);
	rewind(f);
	return fwrite(dram, 1, RR_SIZE, f) == RR_SIZE && fclose(f) == 0 ? 0 : 2;
}
EOF
addr=$(kconfig ADDR) size=$(kconfig SIZE)
"${CC:-cc}" -std=gnu11 -O2 -Wall -Werror -I"$tmp/inc" -I"$board" \
  "-DCONFIG_YAKOGL_NANOPC_T6_RESULT_REGION_ADDR=$addr" "-DCONFIG_YAKOGL_NANOPC_T6_RESULT_REGION_SIZE=$size" \
  -o "$tmp/writer" "$tmp/writer.c"
# written <name> <console> [noarm]: the console through the writer over a
# region armed by the decoder's --arm, then decoded into out-<name>.
written() {
  python3 -I - "$tmp/$1.bin" "$size" $([ "${3:-}" = noarm ] || python3 -I "$dec" --arm) <<'PY'
import struct, sys
r = bytearray(int(sys.argv[2], 16))
r[0x40:0x40 + 4 * len(sys.argv[3:])] = b"".join(struct.pack("<I", int(w, 16)) for w in sys.argv[3:])
open(sys.argv[1], "wb").write(r)
PY
  "$tmp/writer" "$tmp/$1.bin" < "$2" > "$tmp/$1.uart"
  python3 -I "$dec" "$tmp/$1.bin" "$tmp/out-$1" 2> "$tmp/$1.err"
}
for k in gl_test glmark2; do
  # the fixture is the kept text (its arm line is the writer's own here);
  # lines of a console that are not kept go in between
  grep -v '^# \|^t6: result region ' "$fix/$k-region-pass.uart" > "$tmp/$k.kept"
  sed "a mali arena 'cs': high-water 104 of 393216 bytes\nT6LIVE 1 1000\nglmark2-fb: 0 ffff AAAA" "$tmp/$k.kept" > "$tmp/$k.console"
  written "$k" "$tmp/$k.console"
  say "writer: the lines of a $k run are kept, the others not" \
    "$(grep -v '^t6: result region ' "$tmp/out-$k/image-console.txt" | cmp -s - "$tmp/$k.kept" && grep -q ', 0 lost$' "$tmp/$k.err"; echo $?)"
  say "writer: the arm line names the region and the UART has every line ($k)" \
    "$(grep -q "^t6: result region $size@$addr armed (nonce 0x" "$tmp/out-$k/image-console.txt" &&
      grep -v '^t6: result region ' "$tmp/$k.uart" | cmp -s - "$tmp/$k.console"; echo $?)"
done
# upstream prints the scene's name before its set-up, and a driver's line can
# land after it: both halves are kept
printf '[build] use-vbo=false:mali: depth/stencil buffers: high-water 1 of 32\n FPS: 209 FrameTime: 4.801 ms\n' > "$tmp/split.console"
written split "$tmp/split.console"
say "writer: a scene line a driver's line cut in two keeps its rest" "$(tail -n 1 "$tmp/out-split/image-console.txt" | grep -q '^ FPS: 209 '; echo $?)"
# room: every scene of glmark2's list with each of its lines as long as the
# line buffer, more than six scenes can print; and more check lines than the
# regression set prints, at the longest a check line gets
python3 -I - "$tmp" <<'PY'
import sys
d = sys.argv[1] + "/"
with open(d + "gm-big.console", "w") as f:
    for i in range(33):
        for p in ("[build] ", "glmark2-frame: ", "glmark2-steps: ", "glmark2-picture: ", "glmark2-list: "):
            f.write(p.ljust(512, "x") + "\n")
with open(d + "gt-big.console", "w") as f:
    f.writelines("gl_test:   check".ljust(128, "x") + "\n" for i in range(6000))
with open(d + "over.console", "w") as f:
    f.writelines("gl_test:   check".ljust(128, "x") + "\n" for i in range(8000))
with open(d + "long.console", "w") as f:
    f.write("gl_test: " + "x" * 504 + "\ngl_test: OK (rc=0)\n")
PY
for k in gm-big gt-big; do
  written "$k" "$tmp/$k.console"
  say "writer: $k fits ($(cut -d, -f2- "$tmp/$k.err"))" "$(grep -q ', 0 lost$' "$tmp/$k.err"; echo $?)"
done
written over "$tmp/over.console"
say "writer: lines past the end of the region are counted as lost ($(cut -d, -f2- "$tmp/over.err"))" \
  "$(awk -F'[ ,]+' '{ exit !($(NF - 1) > 0 && $(NF - 1) + $(NF - 3) == 8001) }' "$tmp/over.err"; echo $?)"
written long "$tmp/long.console"
say "writer: a line longer than the line buffer is lost, the next one kept" \
  "$(grep -q ', 1 lost$' "$tmp/long.err" && [ "$(tail -n 1 "$tmp/out-long/image-console.txt")" = 'gl_test: OK (rc=0)' ]; echo $?)"
written noarm "$tmp/gl_test.console" noarm && rc=0 || rc=$?
say "writer: not armed, the region stays as it was (decoder rc $rc)" \
  "$([ "$rc" = 1 ] && cmp -s "$tmp/noarm.bin" "$tmp/empty.bin" && grep -q "^t6: result region $size@$addr not armed" "$tmp/noarm.uart"; echo $?)"
exit $fail
