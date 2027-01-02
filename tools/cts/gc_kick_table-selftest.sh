#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Self-test of tools/cts/gc_kick_table.py on console lines made by hand here,
# in the shapes of driver/samples/zephyr/glmark2/src/gm_kick_series.h: the two
# whole lines that host/kick_series_test.c expects, first lines with and
# without the byte unit (new and old images), a normal scene, shared
# readings, kicks with no retire record, left-out and unprinted kicks, address
# sets and a console without them, and the refusals. No board.
#
#   tools/cts/gc_kick_table-selftest.sh
#
# gate-row: row: tools   gc_kick_table-selftest.sh (the per-kick log's reader on hand-made console lines)
# gate-row: run: selftest_row tools/cts/gc_kick_table-selftest.sh
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=tools/selftest_checks.sh
. "$HERE/../selftest_checks.sh"
checks_sites chk
T=$HERE/gc_kick_table.py
W=$(mktemp -d "${TMPDIR:-/tmp}/kicktable.XXXXXX") || exit 1
trap 'rm -rf "$W"' EXIT
fail=0
chk() { checks_ran; if eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; fail=1; fi; }

# run FILE [OPTION]: the output in $W/out, stderr in $W/err, the code in $rc
run() { python3 -I "$T" ${2:+"$2"} "$W/$1" >"$W/out" 2>"$W/err"; rc=$?; }
# has FILE TEXT: a line of FILE, its runs of blanks as one, holds TEXT
has() { sed 's/^ *//; s/  */ /g' "$W/$1" | grep -qF -- "$2"; }
# row TEXT: a line of the output, blanks as above, is TEXT
row() { sed 's/^ *//; s/  */ /g' "$W/out" | grep -qxF -- "$1"; }

SET='set SH0 (mc=SH0_READ_BANDWIDTH sh=PS_INST tx=MEM_READ_IN_8B ra=VALID_QUAD_AFTER_EARLY_Z)'
N='[terrain] <default>'
# head KICKS STORED LEFT_OUT RETIRED LEFT_OUT
head_line() { echo "glmark2-kick: $N: $SET kicks $1 stored $2 left out $3, retired $4 left out $5"; }
# kick F N ID: the fields of the submit record
kick() { echo "glmark2-kick: $N: f=$1 n=$2 id=$3 to=0x81000000/800x600 targets=1 draws=5 clears=0 verts=60 slot=3 cmd=0x80001000+4096 arena=0x80100000+512 ring=77 vs=0x82000000/11 fs=0x82001000/22"; }
# got RET CYC IDLE RD [SHARED]: the fields of the retire record
got() { echo " sub=1 ret=$1 busy=0 cyc=$2 idle=$3 rd=$4 wr=32 mc=5 sh=6 tx=7 ra=8${5:+ shared=$5}"; }

# the two whole lines that kick_series_test.c expects, as they are there
{
	echo "boot text"
	echo "glmark2-kick: [clear] <default>: set MMU (mc=MMU_READ_BANDWIDTH sh=RENDERED_PIXEL tx=MEM_READ ra=VALID_QUAD_AFTER_EARLY_Z) kicks 0 stored 0 left out 0, retired 0 left out 0, count 16 B"
	echo "glmark2-kick: arm=on [terrain] <default>: set SH0 (mc=SH0_READ_BANDWIDTH sh=PS_INST tx=MEM_READ_IN_8B ra=VALID_QUAD_AFTER_EARLY_Z) kicks 1 stored 1 left out 0, retired 1 left out 0, count 16 B"
	printf '%s\r\n' "glmark2-kick: arm=on [terrain] <default>: f=1 n=0 id=9 to=0x81000000/800x600 targets=2 draws=5 clears=1 verts=6000000000 slot=3 cmd=0x80001000+4096 arena=0x80100000+512 ring=77 vs=0x82000000/11 fs=0x82001000/22 sub=20 ret=90 busy=0 cyc=1 idle=2 rd=48 wr=64 mc=5 sh=6 tx=7 ra=8"
} >"$W/verbatim"
run verbatim
chk "verbatim lines: read" '[ $rc = 0 ] && has out "== scene 1: [clear] <default>" && has out "set MMU"'
chk "verbatim lines: every value" 'row "0 1 1 0 0 -1/-1/-1 48/48/48 64/64/64 5/5/5 6/6/6 7/7/7 8/8/8"'
chk "verbatim lines: the unit of each new first line" '[ "$(grep -cxF "rd and wr made at 16 B a count" "$W/out")" = 2 ]'
chk "verbatim lines: signal names" 'has out "mc:SH0_READ_BANDWIDTH sh:PS_INST tx:MEM_READ_IN_8B ra:VALID_QUAD_AFTER_EARLY_Z"'

# an older image with clock gating off: the first line says so, each kick has
# rb and rl
ungated() { echo "$(head_line 3 3 0 3 0), count 16 B, ungate $1"; }
{
	ungated 2
	echo "$(kick 0 0 1)$(got 10 9000 0 9000) rb=90 rl=900"
	echo "$(kick 1 0 2)$(got 20 110 10 800) rb=5 rl=50"
	echo "$(kick 2 0 3)$(got 30 310 10 1600) rb=7 rl=70 shared=2"
} >"$W/ungated"
run ungated
chk "ungated: named" '[ $rc = 0 ] && row "ungate 2: module clock gating and the pulse eater off"'
chk "ungated: bursts and lasts" 'has out "ra:VALID_QUAD_AFTER_EARLY_Z rb rl" && row "0 2 1 1 0 100/100/100 800/800/800 32/32/32 5/5/5 6/6/6 7/7/7 8/8/8 5/5/5 50/50/50"'
chk "gated: not named" 'run verbatim; ! has out "ungate" && ! has out " rb"'
{ ungated 1; echo "$(kick 1 0 1)$(got 20 50 0 8)"; } >"$W/bad"
run bad
chk "refused: an ungated line cut before rb" '[ $rc = 2 ] && has err "no field '\''rb'\''"'

# a normal scene: frame 0 (far off) is skipped, then three frames of two kicks
{
	head_line 8 8 0 9 0
	echo "$(kick 0 0 1)$(got 10 9000 0 9000)"
	echo "$(kick 0 1 2)$(got 20 9000 0 9000)"
	echo "$(kick 1 0 3)$(got 30 110 10 800)"
	echo "$(kick 1 1 4)$(got 40 220 20 80)"
	echo "some other line"
	echo "$(kick 2 0 5)$(got 50 310 10 1600)"
	echo "$(kick 2 1 6)$(got 60 240 20 160)"
	echo "$(kick 3 0 7)$(got 70 210 10 2400)"
	echo "$(kick 3 1 8)$(got 80 230 20 240)"
} >"$W/normal"
run normal
chk "normal: exit 0, first frame said skipped" '[ $rc = 0 ] && has out "first frame (f=0) skipped: 2 lines"'
chk "normal: median, min, max" 'row "0 3 3 0 0 200/100/300 1600/800/2400 32/32/32 5/5/5 6/6/6 7/7/7 8/8/8" && row "1 3 3 0 0 210/200/220 160/80/240 32/32/32 5/5/5 6/6/6 7/7/7 8/8/8"'
chk "normal: a first line with no unit is an old image" 'row "rd and wr made at 8 B a count (none named: an old image; the GPU counts 16, so rd and wr are half)"'
chk "normal: the set-up record" 'has out "retire records with no kick line: 1"'
chk "normal: no frame rows unasked" '! has out "total busy"'
run normal --frames
chk "frames: a row a frame" 'row "1 100 800 200 80 - - 300 880" && row "3 200 2400 210 240 - - 410 2640"'
chk "frames: none for the first" '! grep -q "^ *0 *9000" "$W/out"'

# shared readings: frame 1 has two of one interrupt; one interrupt retires
# frame 2's second kick and frame 3's first
{
	head_line 7 7 0 7 0
	echo "$(kick 0 0 1)$(got 10 1 0 8)"
	echo "$(kick 1 0 2)$(got 30 500 100 800 2)"
	echo "$(kick 1 1 3)$(got 30 500 100 800 2)"
	echo "$(kick 2 0 4)$(got 40 70 0 16)"
	echo "$(kick 2 1 5)$(got 50 900 0 640 2)"
	echo "$(kick 3 0 6)$(got 50 900 0 640 2)"
	echo "$(kick 3 1 7)$(got 60 60 0 24)"
} >"$W/shared"
run shared --frames
chk "shared: no kick's own value" 'row "0 3 1 2 0 70/70/70 16/16/16 32/32/32 5/5/5 6/6/6 7/7/7 8/8/8" && row "1 3 1 2 0 60/60/60 24/24/24 32/32/32 5/5/5 6/6/6 7/7/7 8/8/8"'
chk "shared: once in the frame" 'row "1 s s s s 400 800 400 800"'
chk "shared across frames: the earlier has no total" 'row "2 70 16 s s - - - - shared reading counted in frame 3"'
chk "shared across frames: once, in the later" 'row "3 s s 60 24 900 640 960 664 shared reading includes frame 2"'
chk "shared: lines counted" 'has out "lines marked shared: 4"'

# kicks left out, no retire record, a line not printed, a scene not printed
{
	head_line 9 5 4 7 2
	echo "$(kick 0 0 1)$(got 10 1 0 8)"
	echo "$(kick 1 0 2)$(got 20 50 0 8)"
	echo "$(kick 1 1 3) no retire record"
	echo "glmark2-kick: kick 3 not printed (it does not fit a line)"
	echo "$(kick 2 1 5)$(got 40 60 0 16)"
	echo "glmark2-kick: not printed (the scene's name does not fit a line)"
} >"$W/dropped"
run dropped --frames
chk "dropped: left out" '[ $rc = 0 ] && has out "kicks left out: 4" && has out "retirements left out: 2"'
chk "dropped: records without a partner" 'has out "kicks with no retire record: 1" && has out "retire records with no kick line: 2"'
chk "dropped: not printed" 'has out "kick lines not printed: 1" && has out "scenes not printed (the name does not fit a line): 1"'
chk "dropped: no total without a reading" 'row "1 50 8 ? ? - - - -"'
chk "dropped: a lost kick's frame" 'row "2 ? ? 60 16 ? ? - - lines may be missing"'

# three frames of two kicks, one console line lost. lose F N FILE: the scene
# without that kick's line, run with --frames
{
	head_line 6 6 0 6 0
	echo "$(kick 0 0 1)$(got 10 100 0 8)"
	echo "$(kick 0 1 2)$(got 20 100 0 8)"
	echo "$(kick 1 0 3)$(got 30 100 0 8)"
	echo "$(kick 1 1 4)$(got 40 900 0 80)"
	echo "$(kick 2 0 5)$(got 50 100 0 8)"
	echo "$(kick 2 1 6)$(got 60 100 0 8)"
} >"$W/six"
lose() { grep -vF " f=$1 n=$2 " "$W/$3" >"$W/cut"; run cut --frames; }
lose 1 1 six
chk "lost end of a middle frame: no total" '[ $rc = 0 ] && row "1 100 8 ? ? ? ? - - lines may be missing"'
chk "lost end of a middle frame: the next keeps its total" 'row "2 100 8 100 8 - - 200 16"'
lose 1 0 six
chk "lost start of a frame: that frame only" 'row "1 ? ? 900 80 ? ? - - lines may be missing" && row "2 100 8 100 8 - - 200 16"'
lose 2 1 six
chk "lost last line: the last frame" 'row "1 100 8 900 80 - - 1000 88" && row "2 100 8 ? ? ? ? - - lines may be missing"'
lose 0 0 six
chk "lost first line: n locates it" 'row "1 100 8 900 80 - - 1000 88" && row "2 100 8 100 8 - - 200 16"'

# one interrupt retires a frame's last kick and the next frame's first, or the
# two before; the line of one of the two is lost
{
	head_line 6 6 0 6 0
	echo "$(kick 0 0 1)$(got 10 100 0 8)"
	echo "$(kick 1 0 2)$(got 20 100 0 8)"
	echo "$(kick 1 1 3)$(got 30 500 0 80 2)"
	echo "$(kick 2 0 4)$(got 30 500 0 80 2)"
	echo "$(kick 2 1 5)$(got 40 100 0 8)"
	echo "$(kick 3 0 6)$(got 50 100 0 8)"
} >"$W/pair"
lose 1 1 pair
chk "lost partner in the frame before: neither has a total" 'row "1 100 8 ? ? ? ? - - lines may be missing" && row "2 s s 100 8 500 80 - - a line of a shared reading may be missing"'
chk "lost partner: a frame further on keeps its total" 'row "3 100 8 - - - - 100 8"'
lose 0 0 pair
chk "lost line that nothing locates: the last frame" 'row "2 s s 100 8 500 80 600 88 shared reading includes frame 1" && row "3 100 8 ? ? ? ? - - lines may be missing"'
lose 2 0 pair
chk "lost partner in the frame after: neither has a total" 'row "1 100 8 s s 500 80 - - a line of a shared reading may be missing" && row "2 ? ? 100 8 ? ? - - lines may be missing"'

# address sets: the set line and the kick line kick_series_test.c expects, and
# a scene whose first kicks alternate between two sets, of which one is slow
{
	echo "$(head_line 1 1 0 1 0), count 16 B"
	echo "glmark2-kick: $N: ad=0 vb=2:0x85000000,0x85000010 ib=0x84000000 vt=1:0x86000000 ft=9:0x00000001,0x00000002,0x00000003,0x00000004,0x00000005,0x00000006,0x00000007,0x00000008 zs=0x83000000"
	echo "glmark2-kick: $N: f=1 n=0 id=9 to=0x81000000/800x600 targets=2 draws=5 clears=1 verts=6000000000 slot=3 cmd=0x80001000+4096 arena=0x80100000+512 ring=77 vs=0x82000000/11 fs=0x82001000/22 ad=0 sub=20 ret=90 busy=0 cyc=1 idle=2 rd=48 wr=64 mc=5 sh=6 tx=7 ra=8"
} >"$W/set"
run set --addresses
chk "sets: every address, and what was left out" '[ $rc = 0 ] && row "0 0 1 1 -1/-1/-1 48/48/48 2:0x85000000,0x85000010 0x84000000 1:0x86000000 9:0x00000001,0x00000002,0x00000003,0x00000004,0x00000005,0x00000006,0x00000007,0x00000008+1 0x83000000"'
set_line() { echo "glmark2-kick: $N: ad=$1 vb=1:0x8500000$1 ib=0x00000000 vt=1:0x86000000 ft=0 zs=0x00000000"; }
{
	head_line 6 6 0 6 0
	set_line 0
	echo "$(kick 0 0 1) ad=0$(got 10 9000 0 9000)"
	echo "$(kick 1 0 2) ad=0$(got 20 100 0 8)"
	set_line 1
	echo "$(kick 2 0 3) ad=1$(got 30 900 0 80)"
	echo "$(kick 3 0 4) ad=0$(got 40 110 0 8)"
	set_line 2
	echo "$(kick 4 0 5) ad=2$(got 50 950 0 80 2)"
	echo "$(kick 5 0 6) ad=1 no retire record"
} >"$W/sets"
run sets
chk "sets: unasked, the table alone" '[ $rc = 0 ] && ! has out "address" && row "0 5 3 1 1 110/100/900 8/8/80 32/32/32 5/5/5 6/6/6 7/7/7 8/8/8"'
run sets --addresses
chk "sets: a row a set, without the first frame" 'row "0 0 2 2 105/100/110 8/8/8 1:0x85000000 0x00000000 1:0x86000000 0 0x00000000" && row "0 1 2 1 900/900/900 80/80/80 1:0x85000001 0x00000000 1:0x86000000 0 0x00000000"'
chk "sets: a shared reading is not the set's" 'row "0 2 1 0 - - 1:0x85000002 0x00000000 1:0x86000000 0 0x00000000"'
grep -v ": ad=1 " "$W/sets" >"$W/cut"
run cut --addresses
chk "sets: a lost set line" '[ $rc = 0 ] && row "0 1 2 1 900/900/900 80/80/80 ? ? ? ? ?"'
run normal --addresses
chk "a console without sets: said, and its table as ever" '[ $rc = 0 ] && has out "no address sets" && row "0 3 3 0 0 200/100/300 1600/800/2400 32/32/32 5/5/5 6/6/6 7/7/7 8/8/8"'

# refuse LINE WHY: a log's first line, then LINE, refused as line 2 with WHY
refuse() {
	{ head_line 1 1 0 1 0; echo "$1"; } >"$W/bad"
	run bad
	[ $rc = 2 ] && [ ! -s "$W/out" ] && has err "line 2: " && has err "$2"
}
good="$(kick 1 0 1)$(got 20 50 0 8)"
chk "refused: unknown field" 'refuse "$good extra=1" "unknown field '\''extra'\''"'
chk "refused: rb in a gated scene" 'refuse "$good rb=1 rl=2" "unknown field '\''rb'\''"'
chk "refused: a cut line" 'refuse "${good% wr=*}" "no field '\''wr'\''"'
chk "refused: a bad value" 'refuse "${good/cyc=50/cyc=5x}" "broken line at '\''cyc=5x'\''"'
chk "refused: text after the line" 'refuse "$good [00:01] reset" "broken line"'
chk "refused: text before the line" 'refuse "uart:~$ $good" "text before"'
chk "refused: a cut unit" '{ echo "$(head_line 1 1 0 1 0), count 16"; } >"$W/bad"; run bad; [ $rc = 2 ] && has err "line 1: " && has err "neither"'
chk "refused: no kind of line" 'refuse "glmark2-kick: $N: set SH0" "neither"'
chk "refused: a cut address set" 'refuse "$(set_line 0 | sed "s/ zs=.*//")" "not a whole address set"'
chk "refused: more addresses than the set'\''s count" 'refuse "$(set_line 0 | sed s/vb=1:/vb=0:/)" "broken line at"'
chk "refused: a count with no address" 'refuse "$(set_line 0 | sed s/ft=0/ft=3/)" "broken line at"'
later() { { head_line 4 4 0 4 0; echo "$1"; echo "$2"; } >"$W/bad"; run bad; [ $rc = 2 ] && has err "line 3: " && has err "$3"; }
chk "refused: a set number again" 'later "$(set_line 0)" "$(set_line 0)" "does not follow"'
chk "refused: a kick that lost its set" 'later "$(kick 1 0 1) ad=0$(got 20 50 0 8)" "$(kick 1 1 2)$(got 30 50 0 8)" "only some"'
jump() { { head_line 4 4 0 4 0; echo "$(kick 1 0 1)$(got 20 50 0 8)"; echo "$1$(got 30 50 0 8)"; } >"$W/bad"; run bad; [ $rc = 2 ] && has err "line 3: " && has err "$2"; }
chk "refused: id against n" 'jump "$(kick 1 1 3)" "does not follow"'
chk "refused: id past the stored" 'jump "$(kick 2 0 9)" "is past the 4 kicks"'
chk "refused: another scene'\''s kick" 'refuse "${good/terrain/refract}" "no log'\''s first line"'

echo "boot text" >"$W/none"
run none
chk "no kick line: exit 1" '[ $rc = 1 ]'

checks_end || exit 1
exit $fail
