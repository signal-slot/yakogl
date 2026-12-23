#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
#   tools/cts/mp2_deqp_results_selftest.sh
#
# Host-only check of tools/cts/mp2-deqp-results.py on small synthetic UART logs in
# $TMPDIR: the last status of a repeated case, an excluded name, a group with no
# logs, CR/NUL/time-stamp noise, the DK image's lane-z lines (no case), and the
# output read back by mp2-p9-diff.py; and blind runs whose console came back
# through raw SD sectors (MP2_SDLOG=1): a synthetic printk ring decoded by
# ramlog_decode.py into a run directory's console.txt, a whole ring read and
# made a slice (--slice, console_source in scope=, slices.py check), a ring
# that wrapped, one that did not come back, one without the end line and
# the runner's blind verdict lines refused, nothing written.
# gate-row: row: tools   mp2-deqp-results selftest (DK dEQP shard logs and blind SD-channel runs to results.tsv and a slice)
# gate-row: run: selftest_row tools/cts/mp2_deqp_results_selftest.sh
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
T=$(mktemp -d "${TMPDIR:-.}/mp2-results-selftest.XXXXXX") || exit 2
trap 'rm -rf "$T"' EXIT
fail=0
ok() { echo "ok: $1"; }
bad() { echo "FAIL: $1"; fail=1; }
P='dEQP-GLES2.functional'

printf '%s\n' "$P.color_clear.*" "$P.fbo.*" "$P.clipping.*" > "$T/list"
printf '%s\n' "$P.color_clear.a" "$P.color_clear.b" "$P.color_clear.c" "$P.fbo.x" "$P.fbo.y" "$P.clipping.line.wide" "$P.clipping.line.thin" > "$T/must"
printf '%s\tpending\n' "$P.clipping.line.wide" > "$T/excl"
{
    # the DK image's lane-z lines before the first case (deqp sample, Kconfig
    # DEQP_MP2_LANE_Z_LEVEL): no result, no case
    printf 'deqp: lane-z level=low texel=0x80808080 even=2048/0/0/0 odd=0/2048/0/0\r\n'
    printf 'deqp: lane-z mode=5 was=0 level=exact texel=0x80808080 even=2048/0/0/0 odd=2048/0/0/0\r\n'
    # the same lines with the trailing alpha field, and one without a level
    printf 'deqp: lane-z level=exact texel=0x80808080 even=2048/0/0/0 odd=2048/0/0/0 alpha=none\r\n'
    printf 'deqp: lane-z mode=6 was=0 level=low texel=0x90808080 even=0/2048/0/0 odd=0/2048/0/0 alpha=excess\r\n'
    printf 'deqp: Fail %s.color_clear.a\r\n' "$P"
    printf 'deqp: Pass %s.color_clear.b\r\n' "$P"
    printf '12:00:01 deqp: Pass %s.color_clear.a\r\n' "$P"
    printf '\0\0deqp: Crash %s.fbo.x\r\n' "$P"
    printf 'deqp: NotSupported %s.clipping.line.wide\n' "$P"
    printf 'deqp: QualityWarning %s.clipping.line.thin\n' "$P"
    printf 'deqp: Fail dEQP-GLES2.outside.nothing\n'
} > "$T/s1.log"
printf 'deqp: Pass %s.color_clear.c\ndeqp: Fail %s.color_clear.b\n' "$P" "$P" > "$T/s2.log"

run() { python3 -I "$HERE/mp2-deqp-results.py" --list "$T/list" --exclude "$T/excl" --mustpass "$T/must" "$@"; }
run "$T/s1.log" "$T/s2.log" > "$T/out.tsv" 2> "$T/err" || bad "tool exit"
row() { awk -F'\t' -v i="$1" '$1 == i' "$T/out.tsv"; }
# color_clear: a Pass (last), b Fail (last, from s2), c Pass; fbo: x Crash, y never ran
[ "$(row 0 | cut -f3-8)" = $'3\t2\t1\t0\t0\t0' ] && ok "repeated case keeps its last status" || bad "row 0: $(row 0)"
[ "$(row 0 | cut -f9)" = "$P.color_clear.b" ] && ok "failing name" || bad "failing name"
[ "$(row 1 | cut -f3-9)" = $'1\t0\t0\t0\t1\t1\t'"$P.fbo.x" ] && ok "other status and a mustpass case without a result" || bad "row 1: $(row 1)"
[ "$(row 2 | cut -f3-9)" = $'1\t0\t0\t0\t1\t0\t'"$P.clipping.line.thin" ] && ok "excluded name not counted" || bad "row 2: $(row 2)"
grep -q 'match no group' "$T/err" && ok "stray case reported on stderr" || bad "stray case"

# a group with no logs: begun 0, '-' names
run "$T/s2.log" > "$T/out2.tsv" || bad "tool exit 2"
[ "$(awk -F'\t' '$1 == 1' "$T/out2.tsv")" = $'1\t'"$P.fbo.*"$'\t0\t0\t0\t0\t0\t0\t-' ] && ok "a group with no logs shows begun 0" || bad "empty group"
[ "$(wc -l < "$T/out2.tsv")" -eq 4 ] && ok "header and one row per list entry" || bad "row count"

# noise-only: NULs, CRs and stamps give the same counts as clean text
tr -d '\r\0' < "$T/s1.log" | sed 's/^12:00:01 //' > "$T/clean.log"
run "$T/clean.log" "$T/s2.log" > "$T/out3.tsv" 2>/dev/null
cmp -s "$T/out.tsv" "$T/out3.tsv" && ok "CR/NUL/time-stamp noise dropped" || bad "noise changed the output"

# the output feeds mp2-p9-diff.py
python3 -I "$HERE/mp2-p9-diff.py" --report-only --baseline "$HERE/testdata/mp2-p9-diff/imx8mp-gles2-results.tsv" \
    --exclude "$HERE/mp2-deqp-gles2-exclude.txt" "$T/out.tsv" > "$T/diff.out" 2>&1
rc=$?
if [ $rc -eq 0 ] && grep -q '^mp2-p9-diff: ' "$T/diff.out"; then ok "mp2-p9-diff.py reads the output"; else bad "mp2-p9-diff rc=$rc: $(tail -2 "$T/diff.out")"; fi

# ---- blind runs, console from the SD channel (MP2_SDLOG=1)
DEC="$HERE/../probes/stm32mp257f_dk/ramlog/ramlog_decode.py"
# ring TEXTFILE SIZE OUT: the image's ring (ramlog.c's header, ramlog_decode.py's
# format) holding TEXTFILE's bytes in a data area of SIZE bytes (wrapped when
# the text is longer)
ring() {
    python3 -I -c '
import struct, sys
t = open(sys.argv[1], "rb").read(); size = int(sys.argv[2]); d = bytearray(size)
for i, b in enumerate(t): d[i % size] = b
open(sys.argv[3], "wb").write(struct.pack("<8I", 0x474C4B59, 1, size, len(t) & 0xffffffff, 1, int(len(t) > size), 0, 0) + bytes(d))
' "$@"
}
END_LINE='mp2: board: run over: PSCI SYSTEM_RESET at 51234 ms'
{
    printf '*** Booting Zephyr OS build v4.1.0 ***\n'
    printf 'deqp: lane-z level=exact texel=0x80808080 even=2048/0/0/0 odd=2048/0/0/0 alpha=none\n'
    printf 'deqp: Pass %s.color_clear.a\n' "$P"
    printf 'deqp: Fail %s.color_clear.b\n' "$P"
    printf 'deqp: Pass %s.fbo.x\n' "$P"
    printf 'deqp: summary: 3 cases begun, 3 with a result, 0 without\n'
    printf '%s\n' "$END_LINE"
} > "$T/sd.text"
# rundir NAME META...: a run directory as board-stm32mp2.sh run leaves a blind
# MP2_SDLOG=1 run, its console.txt decoded from $T/NAME.bin when there is one
rundir() {
    local d=$T/$1; shift
    mkdir -p "$d"
    printf '%s\n' name=shard-0000 blind=1 back=1 "$@" > "$d/meta.txt"
    [ ! -f "$d.bin" ] || python3 -I "$DEC" "$d.bin" > "$d/console.txt" 2> "$d.dec.err"
}
ring "$T/sd.text" 8192 "$T/r-ok.bin"
rundir r-ok sdlog=ok console_source=sdlog row_eligible=yes
cmp -s "$T/sd.text" "$T/r-ok/console.txt" && ok "the synthetic ring decodes to the console text" || bad "ramlog_decode of the synthetic ring"
S=$T/2026-12-23-mp2-gles2-0123abcd-sdlog
run --slice "$S" --commit 0123abcd0123abcd0123abcd0123abcd0123abcd --date 2026-12-23 --scope "shard 0 (synthetic)" \
    "$T/r-ok" > "$T/sd.tsv" 2> "$T/sd.err"
rc=$?
[ $rc -eq 0 ] && ok "a whole SD ring is read" || bad "whole SD ring rc=$rc: $(cat "$T/sd.err")"
[ "$(awk -F'\t' '$1 == 0' "$T/sd.tsv" | cut -f3-9)" = $'2\t1\t1\t0\t0\t1\t'"$P.color_clear.b" ] && ok "its cases are counted" || bad "sdlog row 0: $(awk -F'\t' '$1 == 0' "$T/sd.tsv")"
grep -qx 'scope=shard 0 (synthetic); console_source=sdlog (MP2_SDLOG=1, the printk ring read back from raw SD sectors)' "$S/slice.txt" &&
    ok "slice.txt names the console source in scope=" || bad "slice.txt: $(grep scope= "$S/slice.txt")"
python3 -I "$HERE/slices.py" check "$S" > "$T/check.out" 2>&1 && ok "the slice checks" || bad "slices.py check: $(cat "$T/check.out")"
[ "$(awk -F'\t' 'NR > 4 {print $1 "|" $2}' "$S/cases.tsv" | tr '\n' ' ')" = "$P.color_clear.a|Pass $P.color_clear.b|Fail $P.fbo.x|Pass " ] &&
    ok "cases.tsv lists the console's cases" || bad "cases.tsv: $(tail -n +5 "$S/cases.tsv")"

# refused: nothing on stdout, no slice written, exit 2
refused() {   # WHAT WHY-REGEX INPUT...
    local what=$1 why=$2 R=$T/2026-12-23-mp2-gles2-0123abcd-refused; shift 2
    rm -rf "$R"
    run --slice "$R" --commit 0123abcd0123abcd0123abcd0123abcd0123abcd --date 2026-12-23 "$@" > "$T/ref.out" 2> "$T/ref.err"
    local rc=$?
    if [ $rc -eq 2 ] && [ ! -s "$T/ref.out" ] && [ ! -e "$R" ] && grep -qE "REFUSED: .*$why" "$T/ref.err"; then ok "refused: $what"
    else bad "$what: rc=$rc out=$(wc -c < "$T/ref.out") err=$(cat "$T/ref.err")"; fi
}
# a ring that wrapped: the decoder keeps the last SIZE bytes, the start is lost
ring "$T/sd.text" 128 "$T/r-wrap.bin"
rundir r-wrap sdlog=ok sdlog_lost=$(( $(wc -c < "$T/sd.text") - 128 )) console_source=sdlog row_eligible=no
grep -q 'bytes lost' "$T/r-wrap.dec.err" && ok "the wrapped synthetic ring loses its start" || bad "wrapped ring decode"
refused "a wrapped ring" 'wrapped' "$T/r-wrap"
rundir r-miss sdlog=missing sdlog_read=failed
refused "a ring that did not come back" 'sdlog=missing' "$T/r-miss"
rundir r-noring sdlog=no_ring
refused "no ring on the card" 'sdlog=no_ring' "$T/r-noring"
grep -v 'PSCI SYSTEM_RESET' "$T/sd.text" > "$T/sd-noend.text"
ring "$T/sd-noend.text" 8192 "$T/r-noend.bin"
rundir r-noend sdlog=ok console_source=sdlog
refused "a ring without the end line" 'no end line' "$T/r-noend"
refused "one refused run among whole ones" 'sdlog=missing' "$T/r-ok" "$T/r-miss"
# shard logs: the runner's verdict line, then the console text
V='board-stm32mp2.sh stm32mp257f-dk shard-0000 rc=0'
{ echo "$V verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=60s console=sdlog"; cat "$T/sd.text"; } > "$T/l-row.log"
run "$T/l-row.log" > "$T/l.tsv" 2> "$T/l.err" && cmp -s "$T/l.tsv" "$T/sd.tsv" && ok "a shard log with a row console=sdlog verdict is read" || bad "l-row: $(cat "$T/l.err")"
{ echo "$V verdict=done boot=uboot-sd blind boot_verdict=complete result=record:APP back_after=60s console=sdlog"; cat "$T/sd.text"; } > "$T/l-blind.log"
refused "a blind console=sdlog verdict line" 'blind line' "$T/l-blind.log"
echo "$V verdict=returned boot=uboot-sd blind boot_verdict=unknown result=none back_after=60s sdlog=truncated" > "$T/l-none.log"
refused "a verdict line ending sdlog=<state>" 'sdlog=truncated' "$T/l-none.log"
{ echo "$V verdict=no_end_line boot=uboot-sd row boot_verdict=image_started result=none back_after=60s console=sdlog"; cat "$T/sd-noend.text"; } > "$T/l-noend.log"
refused "a console=sdlog shard log without the end line" 'no end line' "$T/l-noend.log"
run --commit 0123abcd0123abcd0123abcd0123abcd0123abcd "$T/r-ok" > /dev/null 2>&1
[ $? -eq 2 ] && ok "--commit without --slice is a usage error" || bad "--commit without --slice"
run --slice "$T/badname" --commit 0123abcd0123abcd0123abcd0123abcd0123abcd --date 2026-12-23 "$T/r-ok" > /dev/null 2> "$T/bn.err"
[ $? -eq 1 ] && grep -q 'directory name' "$T/bn.err" && ok "a slice name that is not the format's does not check" || bad "bad slice name: $(cat "$T/bn.err")"

[ $fail -eq 0 ] && echo "mp2_deqp_results_selftest: ok" || echo "mp2_deqp_results_selftest: FAILED"
exit $fail
