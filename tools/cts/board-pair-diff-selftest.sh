#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Self-test of tools/cts/board-pair-diff.py on fake slice directories made
# in $TMPDIR (no git history, no board): the default and --tsv columns, the
# --triples form (case, B, A) that imx95-g310-cause.py reads, the newest
# slice winning per case, a listed=notpass view reading a missing case as
# Pass, --variant-a, --commit-a/--commit-b, --mustpass, --slice-a/--slice-b on the
# fixture slices of tools/cts/testdata/board-pair-diff, and the refusals.
#
#   tools/cts/board-pair-diff-selftest.sh
#
# gate-row: row: tools   board-pair-diff-selftest.sh (board-pair-diff.py on fake slice directories)
# gate-row: run: selftest_row tools/cts/board-pair-diff-selftest.sh
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=tools/selftest_checks.sh
. "$HERE/../selftest_checks.sh"
checks_sites chk
T=$HERE/board-pair-diff.py
W=$(mktemp -d "${TMPDIR:-/tmp}/boardpair.XXXXXX") || exit 1
trap 'rm -rf "$W"' EXIT
fail=0 n=0
bad() { n=$((n + 1)); echo "FAIL $1"; fail=1; }
chk() { checks_ran; if eval "$2"; then n=$((n + 1)); echo "ok   $1"; else bad "$1"; fi; }

LOG=$W/log
mkdir -p "$LOG"
SHA1=1111111111111111111111111111111111111111
SHA2=2222222222222222222222222222222222222222
# mk <board> <date> <sha> <extra slice.txt lines> <cases lines...>
mk() {
	local b=$1 d=$2 sha=$3 extra=$4 name d2
	shift 4
	name=$d-$b-gles2-${sha:0:8}
	[ -n "$extra" ] && name=$name-x
	mkdir -p "$LOG/$name"
	{
		echo "# SPDX-License-Identifier: Apache-2.0"
		echo "# SPDX-FileCopyrightText: 2026 Signal Slot, Inc."
		echo "# fake"
		echo "board=$b"; echo "set=gles2"; echo "commit=$sha"; echo "date=$d"; echo "result=cases"
		[ -n "$extra" ] && printf '%s\n' "$extra"
	} > "$LOG/$name/slice.txt"
	{
		echo "# SPDX-License-Identifier: Apache-2.0"
		echo "# SPDX-FileCopyrightText: 2026 Signal Slot, Inc."
		echo "# fake"
		printf 'case\tstatus\tvalue\tdetail\n'
		printf '%s\n' "$@"
	} > "$LOG/$name/cases.tsv"
}
tab() { printf '%s\t%s\t-\t%s' "$1" "$2" "$3"; }
# t6 lists every case; ok3572 only its not-pass cases (listed=notpass)
mk t6 2026-12-10 $SHA1 "" "$(tab c.a Pass '')" "$(tab c.b Pass '')" "$(tab c.c Fail 'old msg')" "$(tab c.d Pass '')" "$(tab c.e NotSupported 'ns')"
mk ok3572 2026-12-11 $SHA1 "listed=notpass" "$(tab c.a Fail 'link failed')" "$(tab c.c Fail 'link failed too')" "$(tab c.e NotSupported 'ns')"
# a newer ok3572 slice: c.a passes now through variant snir only
mk ok3572 2026-12-12 $SHA2 "variant=snir" "$(tab c.a Pass '')" "$(tab c.b Crash 'boom')"
printf 'c.a\nc.b\nc.c\nc.d\nc.e\n' > "$W/mp.txt"
ST=$(python3 -I "$HERE/slices.py" check "$LOG"/* 2>&1); rc=$?
chk "the fake slices pass slices.py check" '[ $rc = 0 ]'

out=$(python3 -I "$T" --a ok3572 --b t6 --set gles2 --log "$LOG" --mustpass "$W/mp.txt" 2>"$W/err"); rc=$?
chk "default view: exit 0, only the differing case, with both messages and commits" \
	'[ $rc = 0 ] && grep -q "^c.a	Fail	Pass	link failed	-	11111111	11111111$" <<<"$out" && ! grep -q "^c.c" <<<"$out" && ! grep -q "^c.e" <<<"$out"'
chk "a case the notpass view does not name reads as Pass (c.b, c.d are no difference)" '! grep -q "^c.d" <<<"$out" && ! grep -q "^c.b" <<<"$out"'
chk "the summary goes to stderr with the status pairs" 'grep -q "Fail -> Pass: 1" "$W/err" && [ -z "$(grep "^board-pair" <<<"$out")" ]'
tr=$(python3 -I "$T" --a ok3572 --b t6 --set gles2 --log "$LOG" --mustpass "$W/mp.txt" --triples 2>/dev/null)
chk "--triples: case, B status, A status" '[ "$tr" = "$(printf "c.a\tPass\tFail")" ]'
chk "--triples chains into imx95-g310-cause.py" 'python3 -I "$HERE/imx95-g310-cause.py" <<<"$tr" | grep -q "^c.a	Pass	Fail	."'
sn=$(python3 -I "$T" --a ok3572 --b t6 --set gles2 --variant-a snir --log "$LOG" --mustpass "$W/mp.txt" --tsv 2>/dev/null)
chk "--variant-a snir reads the variant's slices: c.b differs, c.a does not" 'grep -q "^c.b	Crash	Pass" <<<"$sn" && ! grep -q "^c.a" <<<"$sn"'
# the old walks' measurement image (variant=oldwalks, the opt-in variant since
# the shader NIR path became the default) is a view of its own too
mk ok3572 2026-12-14 $SHA2 "$(printf 'listed=notpass\nvariant=oldwalks')" "$(tab c.a Crash 'walk')"
ow=$(python3 -I "$T" --a ok3572 --b t6 --set gles2 --variant-a oldwalks --log "$LOG" --mustpass "$W/mp.txt" --tsv 2>/dev/null)
chk "--variant-a oldwalks reads that variant's slices only: c.a differs, c.b does not" 'grep -q "^c.a	Crash	Pass" <<<"$ow" && ! grep -q "^c.b" <<<"$ow"'
sn2=$(python3 -I "$T" --a ok3572 --b t6 --set gles2 --variant-a snir --log "$LOG" --mustpass "$W/mp.txt" --tsv 2>/dev/null)
chk "an oldwalks slice changes neither the snir view nor the default one" '[ "$sn2" = "$sn" ] && ! python3 -I "$T" --a ok3572 --b t6 --set gles2 --log "$LOG" --mustpass "$W/mp.txt" --tsv 2>/dev/null | grep -q "Crash"'
sw=$(python3 -I "$T" --a t6 --b ok3572 --set gles2 --log "$LOG" --mustpass "$W/mp.txt" 2>/dev/null)
chk "swapping the boards swaps the columns" 'grep -q "^c.a	Pass	Fail	-	link failed" <<<"$sw"'
mp1=$W/mp1.txt; echo c.e > "$mp1"
one=$(python3 -I "$T" --a ok3572 --b t6 --set gles2 --log "$LOG" --mustpass "$mp1" 2>/dev/null)
chk "--mustpass limits the cases" '[ -z "$(grep -v "^#" <<<"$one")" ]'
# --commit-a/--commit-b: ok3572 has slices of SHA1 (c.a Fail) and SHA2 (variant snir only)
mk ok3572 2026-12-13 $SHA2 "listed=notpass" "$(tab c.d Fail 'late')"
c1=$(python3 -I "$T" --a ok3572 --b t6 --set gles2 --commit-a 1111 --log "$LOG" --mustpass "$W/mp.txt" 2>/dev/null)
chk "--commit-a: only that commit's slices (c.a Fail from 11111111, no c.d)" 'grep -q "^c.a	Fail	Pass" <<<"$c1" && ! grep -q "^c.d" <<<"$c1"'
c2=$(python3 -I "$T" --a ok3572 --b t6 --set gles2 --commit-a 2222 --log "$LOG" --mustpass "$W/mp.txt" 2>/dev/null)
chk "--commit-a of the newer commit: c.d differs, c.a does not" 'grep -q "^c.d	Fail	Pass" <<<"$c2" && ! grep -q "^c.a" <<<"$c2"'
c3=$(python3 -I "$T" --a t6 --b ok3572 --set gles2 --commit-b 1111 --log "$LOG" --mustpass "$W/mp.txt" 2>/dev/null)
chk "--commit-b selects board B's commit" 'grep -q "^c.a	Pass	Fail" <<<"$c3" && ! grep -q "^c.d" <<<"$c3"'
d0=$(python3 -I "$T" --a ok3572 --b t6 --set gles2 --log "$LOG" --mustpass "$W/mp.txt" 2>/dev/null)
chk "without --commit-*: every slice of the board is read" 'grep -q "^c.d	Fail	Pass" <<<"$d0" && grep -q "^c.a	Fail	Pass" <<<"$d0"'
e=$(python3 -I "$T" --a ok3572 --b t6 --set gles2 --commit-a 3333 --log "$LOG" --mustpass "$W/mp.txt" 2>&1); rc=$?
chk "a commit with no slice for the board: exit 1, named" '[ $rc = 1 ] && grep -q "3333" <<<"$e"'
e=$(python3 -I "$T" --a nosuch --b t6 --set gles2 --log "$LOG" --mustpass "$mp1" 2>&1); rc=$?
chk "a board with no slices: exit 1, named" '[ $rc = 1 ] && grep -q "nosuch" <<<"$e"'
e=$(python3 -I "$T" --a ok3572 --set gles2 2>&1); rc=$?
chk "a missing --b: exit 2" '[ $rc = 2 ]'
e=$(python3 -I "$T" --a ok3572 --b t6 --set gles2 --triples --tsv 2>&1); rc=$?
chk "--triples with --tsv: exit 2" '[ $rc = 2 ]'

# --slice-a/--slice-b on fixture slices (two ok3572 slices of one commit, one t6 slice)
FX=$HERE/testdata/board-pair-diff
fxd() { python3 -I "$T" --a ok3572 --b t6 --set gles2 --log "$FX" --mustpass "$FX/mp.txt" --tsv "$@" 2>&1; }
s0=$(fxd 2>/dev/null)
chk "without --slice-a both fixture slices count (p.x, p.y, p.z differ)" 'grep -q "^p.x" <<<"$s0" && grep -q "^p.z" <<<"$s0"'
s1=$(fxd --slice-a 2026-12-11-ok3572-gles2-11111111-one 2>/dev/null)
chk "--slice-a by name: only that slice's cases" 'grep -q "^p.x" <<<"$s1" && grep -q "^p.y" <<<"$s1" && ! grep -q "^p.z" <<<"$s1"'
s2=$(fxd --slice-a "$FX/2026-12-11-ok3572-gles2-11111111-two/" 2>/dev/null)
chk "--slice-a by path (trailing slash): only that slice's cases" 'grep -q "^p.z" <<<"$s2" && ! grep -q "^p.x" <<<"$s2"'
s3=$(fxd --slice-a 2026-12-11-ok3572-gles2-11111111-one --slice-a 2026-12-11-ok3572-gles2-11111111-two 2>/dev/null)
chk "--slice-a repeated: the union of the named slices" 'grep -q "^p.x" <<<"$s3" && grep -q "^p.z" <<<"$s3"'
s4=$(fxd --slice-a 2026-12-11-ok3572-gles2-11111111-one --commit-a 2222 2>&1); rc=$?
chk "--slice-a with a --commit-a that excludes it: intersection is empty, exit 1" '[ $rc = 1 ]'
s5=$(fxd --slice-a 2026-12-11-ok3572-gles2-11111111-one --commit-a 1111 2>/dev/null)
chk "--slice-a with a matching --commit-a: still that slice only" 'grep -q "^p.x" <<<"$s5" && ! grep -q "^p.z" <<<"$s5"'
s6=$(fxd --slice-b 2026-12-10-t6-gles2-11111111 2>/dev/null)
chk "--slice-b names board B's slice; the default view is unchanged" '[ "$s6" = "$s0" ]'
s7=$(fxd --slice-a nosuch-slice 2>&1); rc=$?
chk "--slice-a naming no slice of the board: exit 1, named" '[ $rc = 1 ] && grep -q "nosuch-slice" <<<"$s7"'
s8=$(fxd --slice-a 2026-12-10-t6-gles2-11111111 2>&1); rc=$?
chk "--slice-a naming the other board's slice: exit 1" '[ $rc = 1 ]'

checks_end || fail=1
echo "board-pair-diff-selftest: $([ $fail = 0 ] && echo "all ok" || echo "FAILED")"
[ $fail = 0 ]
