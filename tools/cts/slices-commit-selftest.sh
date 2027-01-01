#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# slices.py state and families --commit read only the slices of the named
# commits, on slices made here: one commit, two, replaces= naming a slice
# outside them, the listed=notpass refusal on the subset, a malformed prefix
# and a prefix that matches nothing. The commits are made-up shas: the order
# across them is the date. Host only.
# gate-row: row: tools   slices-commit-selftest.sh (slices.py state and families --commit read one commit's slices)
# gate-row: run: no_board_env bash tools/cts/slices-commit-selftest.sh
set -u
here=$(cd "$(dirname "$0")" && pwd)
tool="$here/slices.py"
t=$(mktemp -d "${TMPDIR:-/tmp}/slices-commit-selftest.XXXXXX")
trap 'rm -rf "$t"' EXIT
fail=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fail=1; }
A=$(printf 'a%.0s' {1..40})
B=$(printf 'b%.0s' {1..40})
C=$(printf 'c%.0s' {1..40})

# slice NAME COMMIT DAY "extra key=value ..." case:Status...
slice() {
	local d="$t/log/$1" commit=$2 day=$3 extra=$4 c
	shift 4
	mkdir -p "$d"
	{
		printf '# SPDX-License-Identifier: Apache-2.0\n# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.\n# made here\n'
		printf 'board=x2\nset=gles3\ncommit=%s\ndate=%s\nresult=cases\n' "$commit" "$day"
		for c in $extra; do echo "$c"; done
	} >"$d/slice.txt"
	{
		printf '# SPDX-License-Identifier: Apache-2.0\n# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.\n# made here\n'
		printf 'case\tstatus\tvalue\tdetail\n'
		for c in "$@"; do printf '%s\t%s\t-\t\n' "${c%%:*}" "${c##*:}"; done
	} >"$d/cases.tsv"
}

A1=2026-01-01-x2-gles3-aaaaaaaa
B1=2026-01-02-x2-gles3-bbbbbbbb
C1=2026-01-03-x2-gles3-cccccccc
slice $A1 "$A" 2026-01-01 "" t.a:Fail t.b:Fail t.c:Pass
slice $B1 "$B" 2026-01-02 "replaces=$A1" t.a:Pass
slice $C1 "$C" 2026-01-03 "" t.b:Pass t.d:Fail
mkdir "$t/rules"
printf 't.*\n' >"$t/rules/all.txt"

run() { out=$(python3 -I "$tool" "$@" --log "$t/log" 2>"$t/err"); rc=$?; err=$(cat "$t/err"); }
state() { run state --board x2 --set gles3 --cases "$@"; }
# the case lines as `status case commit`
rows() { awk -F'\t' '{ sub(/^ */, "", $1); print $1, $2, $3 }' <<<"$out"; }
expect() { # label, wanted exit, wanted rows
	if [ "$rc" = "$2" ] && [ "$(rows)" = "$3" ]; then ok "$1"; else bad "$1: rc=$rc $out $err"; fi
}

state
expect "without --commit every case takes the newest slice" 0 \
	$'Pass t.a bbbbbbbb\nPass t.b cccccccc\nPass t.c aaaaaaaa\nFail t.d cccccccc'
state --commit aaaaaaaa
expect "one commit: its slices alone" 0 $'Fail t.a aaaaaaaa\nFail t.b aaaaaaaa\nPass t.c aaaaaaaa'
state --commit "aaaaaaaa,$C"
expect "two commits, a short and a full sha" 0 \
	$'Fail t.a aaaaaaaa\nPass t.b cccccccc\nPass t.c aaaaaaaa\nFail t.d cccccccc'
state --commit bbbbbbbb
expect "replaces= naming a slice outside the commit is no error" 0 'Pass t.a bbbbbbbb'

run families --board x2 --set gles3 --rules "$t/rules" --cases --commit aaaaaaaa
if [ "$rc" = 0 ] && grep -q '2 not-pass cases' <<<"$out" && ! grep -qE 'cccccccc|t\.d' <<<"$out"; then
	ok "families reads the commit's slices alone"
else
	bad "families --commit: rc=$rc $out $err"
fi

for p in aaaaaaa AAAAAAAA zzzzzzzz "aaaaaaaa," "" "$A"a; do
	state --commit "$p"
	if [ "$rc" = 2 ] && [ -z "$out" ] && grep -q -- '--commit' <<<"$err"; then
		ok "malformed prefix '$p' is a usage error"
	else
		bad "malformed prefix '$p': rc=$rc $out $err"
	fi
done

nothing() { # label, the prefix the message names
	if [ "$rc" = 1 ] && [ -z "$out" ] && grep -q -- "--commit $2: no slice" <<<"$err"; then ok "$1"
	else bad "$1: rc=$rc $out $err"; fi
}
state --commit dddddddd
nothing "a prefix that matches nothing says so" dddddddd
state --commit aaaaaaaa,dddddddd
nothing "one of two prefixes matching nothing says so" dddddddd
run state --board pi4 --set gles3 --commit aaaaaaaa
nothing "a commit without a slice of the board says so" aaaaaaaa
run families --board x2 --set gles2 --rules "$t/rules" --commit aaaaaaaa
nothing "families: a commit without a slice of the set says so" aaaaaaaa

# a listed=notpass slice is refused only against the listed=all slices read
D=$(printf 'd%.0s' {1..40})
slice 2026-01-04-x2-gles3-dddddddd "$D" 2026-01-04 "listed=notpass" t.e:Fail
state
[ "$rc" = 1 ] && grep -q 'listed=notpass) is newer' <<<"$err" && ok "the whole log refuses the newer not-pass slice" ||
	bad "notpass, whole log: rc=$rc $out $err"
state --commit dddddddd
expect "its commit alone is not refused" 0 'Fail t.e dddddddd'
state --commit aaaaaaaa,dddddddd
[ "$rc" = 1 ] && grep -q 'listed=notpass) is newer' <<<"$err" && ok "the refusal holds inside the commits read" ||
	bad "notpass, two commits: rc=$rc $out $err"

[ "$fail" = 0 ] && echo ok || echo "slices-commit-selftest: FAILED"
exit "$fail"
