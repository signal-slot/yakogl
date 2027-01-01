#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# Self-test of gc_kick_table.py on small consoles made here, in the shapes
# gm_kick_series.h prints: a scene with its first frame skipped, kicks that
# share one reading (inside a frame and across two), a log that dropped kicks,
# missing partners and lines, and the refusals (a broken line, an unknown
# field, a cut line) with their line numbers. Host only; no board. Exit 0 when
# every check passes.
#
# The reader of the glmark2 image's per-kick log (CONFIG_GLMARK2_KICK_SERIES):
# its tables and what it refuses.
# gate-row: row: tools   gc_kick_table-selftest.sh (glmark2 per-kick log: tables, shared readings, dropped kicks, refusals)
# gate-row: run: selftest_row tools/cts/gc_kick_table-selftest.sh
set -u
here=$(cd "$(dirname "$0")" && pwd)
tool=$here/gc_kick_table.py
work=$(mktemp -d "${TMPDIR:-/tmp}/kicktable.XXXXXX") || exit 2
trap 'rm -rf "$work"' EXIT
fail=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fail=1; }
# has NAME REGEX FILE: a line of $work/FILE matches, runs of blanks as one
has() {
    if tr -s ' ' < "$work/$3" | grep -E -q -e "$2"; then ok "$1"; else bad "$1"; cat "$work/$3"; fi
}
run() { python3 -I "$tool" "$@" > "$work/out" 2> "$work/err"; }

SET='set=SH0 mc=SH0_READ_BANDWIDTH sh=PS_INST_COUNTER tx=MEM_READ_IN_8B_COUNT ra=VALID_QUAD_COUNT_AFTER_EARLY_Z'
# head NAME STORED DROPPED RETIRED RETIRES_DROPPED
head_line() {
    echo "glmark2-kick: $1: kicks $(($2 + $3)) stored $2 dropped $3; retired $(($4 + $5)) stored $4 dropped $5; $SET"
}
# submit NAME F.N ID: the fields every kick line starts with
submit() {
    echo "glmark2-kick: $1: f=$2 id=$3 fence=$((100 + $3)) to=0xb1000000/800x600 passes=1 draws=2 clears=1 verts=300 slot=0 cmd=0xb2000000+4096 arena=0xb3000000+512 ring=10 vs=0xb4000000/20 fs=0xb5000000/30"
}
# kick NAME F.N ID RETIRE I/M CYCLES RD [shared]: idle 100, the other values fixed
kick() {
    echo "$(submit "$1" "$2" "$3") submit=1 retire=$4 queued=0 irq=$5 cycles=$6 idle=100 rd=$7 wr=8 mc=5 sh=6 tx=7 ra=9${8:+ shared}"
}

# a scene: frame 0 is skipped; frames 1..3 of two kicks; frame 4's two kicks
# retire in one interrupt; frames 5 and 6 share one across the frame boundary.
# The name holds ": " and the lines carry the runner's stamp.
n='arm=off [terrain] a: b'
{
    echo '# a comment that says glmark2-kick: is not read'
    echo '12:00:00 glmark2: something else'
    head_line "$n" 13 0 13 0
    kick "$n" 0.0 1 10 1/1 999100 999
    kick "$n" 1.0 2 20 1/1 1100 1000
    kick "$n" 1.1 3 30 1/1 300 40
    kick "$n" 2.0 4 40 1/1 3100 3000
    kick "$n" 2.1 5 50 1/1 500 60
    kick "$n" 3.0 6 60 1/1 2100 2000
    kick "$n" 3.1 7 70 1/1 400 50
    kick "$n" 4.0 8 80 1/2 5100 500 shared
    kick "$n" 4.1 9 80 2/2 5100 500 shared
    kick "$n" 5.0 10 90 1/1 700 70
    kick "$n" 5.1 11 95 1/2 900 80 shared
    kick "$n" 6.0 12 95 2/2 900 80 shared
    kick "$n" 6.1 13 99 1/1 200 20
} | sed 's/^glmark2-kick/12:00:01 glmark2-kick/' > "$work/normal"
run --frames "$work/normal"; rc=$?
[ "$rc" = 0 ] && ok "normal: exit 0" || { bad "normal: exit $rc"; cat "$work/err"; }
has "normal: the block" '^== arm=off \[terrain\] a: b \(.*/normal: line 3\)$' out
has "normal: frame 0 said skipped" '^frame 0, the scene.s first, is skipped \(1 kicks\); frames read after it: 6$' out
# kick 0's own values: 1000, 3000, 2000, 600; frames 4 and 6 are shared
has "normal: kick 0 busy" '^ 0 busy 4 1500 600 3000$' out
has "normal: kick 0 rd" '^ 0 rd 4 1500 70 3000$' out
has "normal: kick 1 busy" '^ 1 busy 4 250 100 400$' out
has "shared: left out of the kicks" '^ kick 0: left out: 2 shared, 0 with no reading$' out
# whole frames 1..4: 1200, 3400, 2300, 5000 (the one reading once); 5 and 6 out
has "shared: counted once for the frame" '^ frame busy 4 2850 1200 5000$' out
has "shared: rd once" '^ frame rd 4 1545 500 3060$' out
has "frames: a plain row" '^ 1 1200 1040 1000 1000 200 40$' out
has "frames: shared in one frame" '^ 4 5000 500 shared A shared A shared A shared A$' out
has "frames: across two, first flagged" '^ 5 600~ 70~ 600 70 shared B shared B$' out
has "frames: across two, counted in the last" '^ 6 900~ 100~ shared B shared B 100 20$' out
has "frames: the reading" '^ shared B, one reading of kicks 5.1 6.0: busy 800, rd 80$' out
! grep -q 999 "$work/out" && ok "normal: nothing of frame 0" || bad "frame 0 in the tables"
has "normal: counts shared" '^ lines marked shared: 4$' out
has "normal: counts partners" '^ records without a partner: 0 kicks with no retirement, 0 retirements with no kick line$' out
run "$work/normal"
! grep -q 'per frame:' "$work/out" && ok "no --frames: no frame rows" || bad "frame rows without --frames"

# dropped kicks, a kick with no retirement, one with no reading, two files
{
    head_line x 5 3 6 2
    echo "glmark2-kick: x: dropped for lack of room: the scene's last 3 kicks and 2 retirements (the store holds 5)"
    echo "$(submit x 0.0 1) submit=1 retire=2 queued=0 irq=1/1 counters=absent"
    kick x 1.0 2 20 1/1 1100 10
    echo "$(submit x 2.0 3) retire=absent"
    kick x 3.0 4 40 1/1 2100 30
    kick x 4.0 5 50 1/1 4100 50
} > "$work/dropped"
run --frames "$work/dropped" "$work/normal"; rc=$?
[ "$rc" = 0 ] && ok "dropped: exit 0" || { bad "dropped: exit $rc"; cat "$work/err"; }
has "dropped: said" '^ dropped by the log: 3 kicks, 2 retirements$' out
has "dropped: no partner" '^ records without a partner: 1 kicks with no retirement, 2 retirements with no kick line$' out
has "dropped: no earlier reading" '^ lines with no earlier interrupt to count from: 1$' out
has "dropped: the last frame is not whole" '^ frame busy 2 1500 1000 2000$' out
has "dropped: flagged" '^ 4 4000\? 50\? 4000 50$' out
has "dropped: no reading" '^ 2 -\? -\? - -$' out
[ "$(grep -c '^== ' "$work/out")" = 2 ] && ok "two files: two blocks" || bad "two blocks"

# a text that ends early: stored lines are missing
head -n 7 "$work/normal" > "$work/short"
run "$work/short"
has "missing lines: counted" '^ stored kicks with no line in this text: 9$' out
has "missing lines: retirements unknown" 'unknown retirements with no kick line$' out
has "missing lines: the last frame is out" '^ frame busy 1 1200 1200 1200$' out

# refused NAME LINE-NUMBER REGEX: $work/bad is refused there, nothing printed
refused() {
    run "$work/bad"; local rc=$?
    if [ "$rc" = 2 ] && [ ! -s "$work/out" ] && grep -E -q -e "bad: line $2: .*$3" "$work/err"; then
        ok "refused: $1"
    else
        bad "refused: $1 (exit $rc)"; cat "$work/err"
    fi
}
good() { head_line x 2 0 2 0; kick x 0.0 1 10 1/1 200 10; }
{ good; kick x 1.0 2 20 1/1 200 10 | sed 's/ idle=100.*//'; } > "$work/bad"
refused "a broken line" 3 "ends before the field 'idle'"
{ good; kick x 1.0 2 20 1/1 200 10 | sed 's/ wr=8/ wr=8k/'; } > "$work/bad"
refused "a broken value" 3 "the value of 'wr'"
{ good; kick x 1.0 2 20 1/1 200 10 | sed 's/ mc=5/ l2=1 mc=5/'; } > "$work/bad"
refused "an unknown field" 3 "unknown field 'l2'"
{ good; echo "$(kick x 1.0 2 20 1/1 200 10) zz=1"; } > "$work/bad"
refused "an unknown last field" 3 "unknown field 'zz'"
{ good; printf '%s' "$(kick x 1.0 2 20 1/1 200 10)"; } > "$work/bad"
refused "a cut last line" 3 "no newline"
{ good; kick x 1.0 2 20 1/2 200 10; } > "$work/bad"
refused "irq=1/2 without 'shared'" 3 "'shared' does not fit"
{ good; kick y 1.0 2 20 1/1 200 10; } > "$work/bad"
refused "a kick of no log" 3 "no first line"
{ good; kick x 0.0 1 10 1/1 200 10; } > "$work/bad"
refused "a kick twice" 3 "a second time"
echo 'glmark2: nothing here' > "$work/bad"
run "$work/bad"; [ "$?" = 2 ] && ok "refused: no log in the text" || bad "no log"

[ "$fail" = 0 ] && echo "gc_kick_table-selftest: ok" || echo "gc_kick_table-selftest: FAILED"
exit "$fail"
