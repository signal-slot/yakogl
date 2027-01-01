#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Host only, no board.
# gate-row: row: tools   imx8mp-gles3-acceptance-selftest.sh (the campaign acceptance script on a fake repository, one case per check)
# gate-row: run: no_board_env bash tools/cts/imx8mp-gles3-acceptance-selftest.sh
#
# Self-test of imx8mp-gles3-acceptance.sh: a fake repository under
# $TMPDIR with stub python tools and a campaign declaration
# (tools/cts/imx8mp-gles3-campaign.txt), one all-pass case and one case per
# check that must turn only that check to FAIL; slices of another commit
# beside the declared campaign (not read), no declaration (exit 2);
# Armadillo-X2 slices (alone, mixed with a Verdin slice, without their
# measured-on line) and, with the real merge tool, a mixed Verdin + X2 tree
# of every entry of the frozen table. No check reads a document: c4-c6 read the records. Every run_case case also
# asserts the exact final line 'summary: <ok> ok, <fail> FAIL of 8' (issue
# #24's c2); the all-pass fixture and a fixture with one failing check pin
# that line as literals.
#
#   sh tools/cts/imx8mp-gles3-acceptance-selftest.sh
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
set -u

HERE=$(cd "$(dirname "$0")" && pwd)
ACC="$HERE/imx8mp-gles3-acceptance.sh"
BASE=${TMPDIR:-}
[ -n "$BASE" ] && [ -d "$BASE" ] || { echo "selftest: TMPDIR must name a directory" >&2; exit 2; }
WORK=$(mktemp -d "$BASE/imx8mp-acc.XXXXXX") || exit 2
trap 'rm -rf "$WORK"' EXIT
BAD=0
# ARGS is run_case's extra options for the acceptance script. The caller's
# environment may set it too (the gate's push run exports its check.sh
# options as ARGS), so drop that value and its export before any case.
unset ARGS

# A stub is a python file that fails when the marker file named after it
# exists in the fake root.
stub() { # stub <name> <stdout text>
	cat >"$R/tools/cts/$1" <<PYEOF
import os, sys
root = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
if os.path.exists(os.path.join(root, "fail-$1")):
    print("stub failure")
    sys.exit(1)
print("""$2""")
PYEOF
}

# the campaign commit of the fixtures, in full; every slice README names it (c5)
FULL=0123abcd00000000000000000000000000000000
CL="commit $FULL"
mkfix() { # mkfix <dir>: an all-pass fake repository
	R=$1
	mkdir -p "$R/tools/cts/log/2026-11-12-imx8mp-gles3-0123abcd-rows01-13" \
		"$R/tools/cts/log/2026-11-13-imx8mp-gles3-0123abcd-rows17-31" \
		"$R/tools/cts/log/2026-11-12-imx8mp-es2-0123abcd" "$R/docs/es3"
	printf '# SPDX-License-Identifier: Apache-2.0\n# the campaign\n\n%s\n' "$FULL" >"$R/tools/cts/imx8mp-gles3-campaign.txt"
	# c1 counts the table's entries; the stub merge reports that many
	printf '# table\ndEQP-GLES3.a.*\ndEQP-GLES3.b.*\n' >"$R/tools/cts/imx8mp-gles3-tree.txt"
	stub imx8mp-gles3-merge.py "checked 2 inputs, 2 entries with a record: OK"
	stub imx8mp-gles3-report.py "drafts"
	stub check-imx8mp-gles3-tree.py "OK"
	stub imx8mp-gles3-compare.py "# verdict	cause	entry	outcome	case
board-only	rc1-int-color-rt	e00	Fail	dEQP-GLES3.functional.a"
	stub imx8mp-es2-regress.py "es2 regress: 29/29 entries, 0 worse, 0 missing"
	: >"$R/tools/cts/imx8mp-gles3-causes.tsv"
	# documents the checks no longer read (p1e touches one)
	printf 'GC7000UL board run is pending\n' >"$R/docs/es3-cts-failures.md"
	printf 'nothing has run on the board yet\n' >"$R/docs/es3/board-recipe-imx8mp.md"
	echo "board.sh imx8mp e0 rc=0" >"$R/tools/cts/log/2026-11-12-imx8mp-es2-0123abcd/README.md"
	printf 'ok log\n%s\n' "$CL" >"$R/tools/cts/log/2026-11-12-imx8mp-gles3-0123abcd-rows01-13/README.md"
	printf 'ok log\n%s\n' "$CL" >"$R/tools/cts/log/2026-11-13-imx8mp-gles3-0123abcd-rows17-31/README.md"
	stub imx8mp-gles3-redact.py "redact: clean"
	mkdir -p "$R/third_party" "$R/driver/src/v3d/generated" "$R/driver/src/pvr/generated" "$R/driver/src/fw"
	echo v >"$R/third_party/f"; echo g >"$R/driver/src/v3d/generated/f"; echo g >"$R/driver/src/pvr/generated/f"
	echo b >"$R/driver/src/fw/pvr_fw_blob.h"
	git -C "$R" init -q . && git -C "$R" add -A &&
		git -C "$R" -c user.name=t -c user.email=t@t.invalid commit -q -m base &&
		git -C "$R" tag base
}
# expect <case> <expected exit> <expected FAIL list, space separated or ''>
# Every case asserts the exact final line 'summary: <ok> ok, <fail> FAIL of
# 8': of the eight checks (c1, c3-c8 and p1) the FAIL list names <fail> are
# not ok and <ok> = 8 - <fail> are.
run_case() {
	local name=$1 want_rc=$2 want_fail=$3 out rc got want_sum nf
	nf=$(printf '%s\n' "$want_fail" | wc -w | tr -d '[:space:]')
	want_sum="summary: $((8 - nf)) ok, $nf FAIL of 8"
	out=$(sh "$ACC" --since base ${ARGS:-} "$R" 2>"$WORK/stderr")
	rc=$?
	got=$(printf '%s\n' "$out" | sed -n 's/^\([cp][0-9]\) FAIL.*/\1/p' | tr '\n' ' ' | sed 's/ $//')
	lines=$(printf '%s\n' "$out" | grep -Ec '^[cp][0-9] (ok|FAIL) ')
	if [ "$rc" = "$want_rc" ] && [ "$got" = "$want_fail" ] && [ "$lines" = 8 ] &&
		[ "$(printf '%s\n' "$out" | tail -1)" = "$want_sum" ] && ! grep -Eiq 'not found|syntax|unbound|: line [0-9]|Traceback' "$WORK/stderr"; then
		echo "ok   $name"
	else
		echo "FAIL $name: rc=$rc (want $want_rc), failing '$got' (want '$want_fail'), $lines lines, last line '$(printf '%s\n' "$out" | tail -1)' (want '$want_sum')"
		printf '%s\n' "$out"
		cat "$WORK/stderr"
		BAD=$((BAD + 1))
	fi
}

fresh() { # fresh <case>
	mkfix "$WORK/$1"
}

fresh all
run_case "all pass" 0 ""

# issue #24's c2 criterion, as literals: the all-ok fixture's final line is
# exactly 'summary: 8 ok, 0 FAIL of 8' with exit 0; one failing check gives a
# non-zero FAIL count and a non-zero exit.
out=$(sh "$ACC" --since base "$R" 2>/dev/null); rc=$?
if [ $rc -eq 0 ] && [ "$(printf '%s\n' "$out" | tail -1)" = "summary: 8 ok, 0 FAIL of 8" ]; then
	echo "ok   all-ok fixture: exactly 'summary: 8 ok, 0 FAIL of 8', exit 0"
else
	echo "FAIL all-ok exact summary line: rc=$rc, last line '$(printf '%s\n' "$out" | tail -1)'"
	BAD=$((BAD + 1))
fi
fresh c1only
touch "$R/fail-check-imx8mp-gles3-tree.py"
out=$(sh "$ACC" --since base "$R" 2>/dev/null); rc=$?
if [ $rc -ne 0 ] && [ "$(printf '%s\n' "$out" | tail -1)" = "summary: 7 ok, 1 FAIL of 8" ]; then
	echo "ok   one failing check: exactly 'summary: 7 ok, 1 FAIL of 8', exit non-zero"
else
	echo "FAIL one-failing-check exact summary line: rc=$rc, last line '$(printf '%s\n' "$out" | tail -1)'"
	BAD=$((BAD + 1))
fi

fresh c1
touch "$R/fail-imx8mp-gles3-merge.py"
run_case "c1 and c4 fail when the merge tool fails (c4 reads its not-pass list)" 1 "c1 c4"

fresh c1b
rm -r "$R"/tools/cts/log/*-imx8mp-gles3-*-rows*
run_case "no slice directory fails c1 c3 c4 c5 (c6 c7 c8 stay)" 1 "c1 c3 c4 c5"

fresh c3
touch "$R/fail-imx8mp-gles3-report.py"
run_case "c3 report fails" 1 "c3"

fresh c3p
cat >"$R/tools/cts/imx8mp-gles3-report.py" <<'PYEOF'
import sys
print("  problem: entry 7 has no record")
print("with the ROADMAP.md draft above")
sys.exit(1)
PYEOF
out=$(sh "$ACC" "$R" 2>/dev/null)
if grep -q '^c3 FAIL .*report exit 1: entry 7 has no record$' <<<"$out"; then
	echo "ok   c3 FAIL names report.py's problem line"
else
	echo "FAIL c3 problem line"; printf '%s\n' "$out" | grep '^c3'; BAD=$((BAD + 1))
fi

# c3's default day: the earliest date in the names of the campaign's slice directories
day() { # day <case> <day> [acceptance options...]: c3 is ok for that day
	local name=$1 want=$2 out
	shift 2
	out=$(sh "$ACC" --since base "$@" "$R" 2>/dev/null)
	if grep -qx "c3 ok report for $want: no PARTIAL" <<<"$out"; then
		echo "ok   $name"
	else
		echo "FAIL $name (want $want)"; printf '%s\n' "$out" | grep '^c3'; BAD=$((BAD + 1))
	fi
}
L() { echo "$R/tools/cts/log/$1"; } # L <slice directory name>

fresh c3b
day "c3 day: the earliest slice" 2026-11-12
day "c3 day: --date overrides the slice names" 2026-10-01 --date 2026-10-01
mv "$(L 2026-11-13-imx8mp-gles3-0123abcd-rows17-31)" "$(L 2026-11-10-imx8mp-gles3-x2-0123abcd-rows17-31)"
day "c3 day: an earlier slice that is not rows01-13 and of another name form" 2026-11-10
rm -r "$(L 2026-11-12-imx8mp-gles3-0123abcd-rows01-13)"
day "c3 day: no rows01-13 slice at all" 2026-11-10
mkdir "$(L 2026-11-01-imx8mp-gles3-4567cdef-rows01-13)"
day "c3 day: an earlier slice of another commit does not count" 2026-11-10

fresh c3c
mv "$(L 2026-11-12-imx8mp-gles3-0123abcd-rows01-13)" "$(L 2026-11-imx8mp-gles3-0123abcd-rows01-13)"
day "c3 day: a name without a full date is passed over" 2026-11-13
mv "$(L 2026-11-13-imx8mp-gles3-0123abcd-rows17-31)" "$(L 2026-11-imx8mp-gles3-0123abcd-rows17-31)"
printf '# slice\n\nRun 2026-11-12, 19:47-22:19 UTC (the board clock)\n%s\n' "$CL" >"$(L 2026-11-imx8mp-gles3-0123abcd-rows01-13)/README.md"
run_case "c3 no dated slice name (a README 'Run' line gives no day)" 1 "c3"
ARGS="--date 2026-11-12" run_case "c3 --date gives the day no name has" 0 ""
ARGS=

fresh c4
touch "$R/fail-imx8mp-gles3-compare.py"
run_case "c4 compare.py --causes fails" 1 "c4"

fresh c4b
stub imx8mp-gles3-compare.py "board-only	rc1-int-color-rt	e00	Fail	dEQP-GLES3.functional.a
board-only	unclassified	e01	Fail	dEQP-GLES3.functional.b"
run_case "c4 a not-pass case without a cause" 1 "c4"
if sh "$ACC" --since base "$R" 2>/dev/null | grep -q '^c4 FAIL 1 of 2 not-pass case(s) .*unclassified.* (first: dEQP-GLES3.functional.b)$'; then
	echo "ok   c4 names the first unclassified case"
else
	echo "FAIL c4 unclassified detail"; BAD=$((BAD + 1))
fi

fresh c5
printf 'ok log\ncommit 0123abcd\n' >"$R/tools/cts/log/2026-11-13-imx8mp-gles3-0123abcd-rows17-31/README.md"
run_case "c5 a slice README without the full commit" 1 "c5"
if sh "$ACC" --since base "$R" 2>/dev/null | grep -q '^c5 FAIL .*: 2026-11-13-imx8mp-gles3-0123abcd-rows17-31$'; then
	echo "ok   c5 names the slice"
else
	echo "FAIL c5 slice name"; BAD=$((BAD + 1))
fi

fresh c5b
printf 'ok log\ncommit 0123abcdffffffffffffffffffffffffffffffff\n' >"$R/tools/cts/log/2026-11-13-imx8mp-gles3-0123abcd-rows17-31/README.md"
run_case "c5 a README naming another commit of the same 8-digit prefix" 1 "c5"

fresh c6
touch "$R/fail-imx8mp-es2-regress.py"
run_case "c6 es2-regress fails" 1 "c6"

fresh c6b
mv "$R/tools/cts/log/2026-11-12-imx8mp-es2-0123abcd" "$R/tools/cts/log/2026-11-12-imx8mp-es2-4567cdef"
run_case "c6 no ES 2.0 record of the campaign commit (another commit's does not count)" 1 "c6"

fresh c6c
mv "$R/tools/cts/log/2026-11-12-imx8mp-es2-0123abcd" "$R/tools/cts/log/2026-12-11-x2-es2-0123abcd"
run_case "c6 reads an x2-es2-<sha8> record" 0 ""

fresh c6d
mv "$R/tools/cts/log/2026-11-12-imx8mp-es2-0123abcd" "$R/tools/cts/log/2026-12-29-x2-gles2-0123abcd"
run_case "c6 reads an x2-gles2-<sha8> record" 0 ""
# a record es2-regress refuses: the FAIL line names the directory read and what the first bad entry lacks
cat >"$R/tools/cts/imx8mp-es2-regress.py" <<'PYEOF'
import sys
print("e00 same passed 9->9 bad 0->0")
print("e01 WORSE passed 19->19 bad 0->0 (row not clean)")
print("es2 regress: 29/29 entries, 1 worse, 0 missing")
sys.exit(1)
PYEOF
run_case "c6 an x2-gles2-<sha8> record that es2-regress refuses" 1 "c6"
if sh "$ACC" --since base "$R" 2>/dev/null | grep -qx 'c6 FAIL imx8mp-es2-regress.py exit 1: es2 regress: 29/29 entries, 1 worse, 0 missing (read: 2026-12-29-x2-gles2-0123abcd; first: e01 WORSE passed 19->19 bad 0->0 (row not clean))'; then
	echo "ok   c6 names the directory read and the first bad entry"
else
	echo "FAIL c6 detail"; sh "$ACC" --since base "$R" 2>/dev/null | grep '^c6'; BAD=$((BAD + 1))
fi

fresh c7
touch "$R/fail-check-imx8mp-gles3-tree.py"
run_case "c7 tree check fails" 1 "c7"

fresh c8
echo "uart on /dev/ttyUSB0" >"$R/tools/cts/log/2026-11-12-imx8mp-gles3-0123abcd-rows01-13/e00.console.txt"
run_case "c8 device path" 1 "c8"

fresh c8b
# The tree holds no private address literally (the gate's redaction scan
# reads this file too): the fixture address is joined at run time.
printf 'host %s.%s.%s.%s:22\n' 192 168 1 5 >"$R/tools/cts/log/2026-11-12-imx8mp-es2-0123abcd/x.txt"
run_case "c8 address in an es2 log" 1 "c8"

# c8 reads the Armadillo-X2's ES 2.0 slices under both names (documentation range, joined at run time)
doc=$(printf '%s.%s.%s.%s' 192 0 2 7)
ver="dEQP Core vulkan-cts-$(printf '%s.%s.%s.%s' 1 3 4 0)-555-g93bca01861b0 (0x93bca018)"
for name in x2-gles2 x2-es2; do
	fresh "c8-$name"
	d="$R/tools/cts/log/2026-12-09-$name-4567cdef"
	mkdir -p "$d" && printf 'host %s up\n' "$doc" >"$d/e00.console.txt"
	run_case "c8 address in an $name slice" 1 "c8"
	printf '%s\nBOARD_HOST=<user@%s>\n' "$ver" board >"$d/e00.console.txt"
	run_case "c8 the dEQP version and a placeholder in an $name slice pass" 0 ""
	printf '%s peer %s\n' "$ver" "$doc" >"$d/e00.console.txt"
	run_case "c8 an address on the version's line in an $name slice" 1 "c8"
done
# the grep alone (the redact tool is the stub): the FAIL line names the file and the line, and only that one
printf '%s\n%s peer %s\n' "$ver" "$ver" "$doc" >"$d/e00.console.txt"
out=$(sh "$ACC" --since base "$R" 2>/dev/null)
if grep -qx "c8 FAIL 1 line(s) match (first: $d/e00.console.txt:2)" <<<"$out"; then
	echo "ok   c8 names the file and line beside the version"
else
	echo "FAIL c8 hit line"; printf '%s\n' "$out"; BAD=$((BAD + 1))
fi
# anything else stays a hit: a port, a fifth number, another prefix
for s in "vulkan-cts-$doc:22" "vulkan-cts-$doc.5" "vulkan-cts $doc" "opengl-cts-$doc"; do
	printf '%s\n' "$s" >"$d/e00.console.txt"
	run_case "c8 not the version: ${s%%192*}" 1 "c8"
done

fresh c8c
touch "$R/fail-imx8mp-gles3-redact.py"
run_case "c8 redact --check fails" 1 "c8"

fresh p1
run_case "p1 ok when no protected path changed" 0 ""

fresh p1b
echo x >>"$R/third_party/f"
run_case "p1 third_party touched" 1 "p1"

fresh p1c
echo x >>"$R/driver/src/fw/pvr_fw_blob.h"
run_case "p1 pvr_fw_blob.h touched" 1 "p1"

fresh p1d
echo x >"$R/driver/src/pvr/generated/new.rs"
git -C "$R" add driver/src/pvr/generated/new.rs
run_case "p1 new staged generated file" 1 "p1"

fresh p1e
echo x >>"$R/docs/es3-cts-failures.md"
run_case "p1 other path touched: ok" 0 ""

fresh p1f
ARGS="--since nosuchrev" run_case "p1 unknown base: cannot tell, FAIL" 1 "p1"
ARGS=

# p1 judges the campaign's own commits only
ci() { git -C "$R" add -A && git -C "$R" -c user.name=t -c user.email=t@t.invalid commit -q -m "$1"; }
fresh p1g
echo x >>"$R/third_party/f"
ci vendoring
run_case "p1 an unrelated commit changing a protected path passes" 0 ""

# one case per kind of campaign path
for f in tools/cts/log/2026-11-13-imx8mp-gles3-0123abcd-rows17-31/note tools/cts/imx8mp-gles3-note \
	tools/cts/check-imx8mp-gles3-note; do
	fresh "p1h-${f##*/}-$(basename "$(dirname "$f")")"
	echo x >"$R/$f"
	echo x >>"$R/third_party/f"
	ci campaign
	h=$(git -C "$R" rev-parse --short HEAD)
	# a later commit puts the path back: the campaign commit still changed it
	echo v >"$R/third_party/f"
	ci revert
	run_case "p1 a campaign commit changing a protected path fails ($f)" 1 "p1"
	if sh "$ACC" --since base "$R" 2>/dev/null | grep -q "^p1 FAIL .*: $h third_party/f (1 "; then
		echo "ok   p1 names the commit and the path"
	else
		echo "FAIL p1 commit and path"; BAD=$((BAD + 1))
	fi
done

fresh p1i
echo x >>"$R/driver/src/v3d/generated/f"
run_case "p1 an uncommitted edit of a protected path fails" 1 "p1"

# a shallow clone without the base: cannot tell
fresh p1j
git -C "$R" -c user.name=t -c user.email=t@t.invalid commit -q --allow-empty -m tip
git clone -q --depth 1 "file://$R" "$WORK/p1j-shallow"
R="$WORK/p1j-shallow"
run_case "p1 a shallow clone without the base: FAIL" 1 "p1"
if sh "$ACC" --since base "$R" 2>/dev/null | grep -q '^p1 FAIL cannot tell: no commit base .*(a shallow clone)$'; then
	echo "ok   p1 says it cannot tell in a shallow clone"
else
	echo "FAIL p1 shallow detail"; BAD=$((BAD + 1))
fi

fresh empty
rm -r "$R"/tools/cts/log/*
run_case "empty log tree: clean FAIL, c7 ok" 1 "c1 c3 c4 c5 c6"

fresh nodecl
rm "$R/tools/cts/imx8mp-gles3-campaign.txt"
out=$(sh "$ACC" --since base "$R" 2>"$WORK/stderr"); rc=$?
if [ "$rc" = 2 ] && grep -q 'no campaign commit' "$WORK/stderr"; then
	echo "ok   no declaration and no --commit: exit 2"
else
	echo "FAIL no declaration: rc=$rc"; BAD=$((BAD + 1))
fi
ARGS="--commit 0123abcd" run_case "no declaration, --commit given" 0 ""
ARGS=

# two campaigns in one tree: the merge tool refuses a directory of the other commit
mk2() {
	mkdir -p "$R/tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows01-13"
	echo "commit 9bc82915" >"$R/tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows01-13/README.md"
	sed -i 's/^import os, sys$/import os, sys\nif any("9bc82915" in a for a in sys.argv):\n    print("two commits")\n    sys.exit(1)/' "$R/tools/cts/imx8mp-gles3-merge.py"
}
fresh two
mk2
run_case "two campaigns: the declared commit reads only its own slices" 0 ""
if sh "$ACC" --since base "$R" 2>/dev/null | head -1 | grep -qx 'campaign 0123abcd'; then
	echo "ok   the first line names the declared campaign"
else
	echo "FAIL campaign line"; BAD=$((BAD + 1))
fi
printf '%s\n' 9bc8291500000000000000000000000000000000 >"$R/tools/cts/imx8mp-gles3-campaign.txt"
git -C "$R" commit -qam decl
out=$(sh "$ACC" --since base "$R" 2>/dev/null)
if grep -qx 'campaign 9bc82915' <<<"$out" && grep -q '^c1 FAIL ' <<<"$out" && ! grep -q '0123abcd' <<<"$out"; then
	echo "ok   a declaration of the other commit reads only that commit's slices"
else
	echo "FAIL declaration of another commit"; printf '%s\n' "$out"; BAD=$((BAD + 1))
fi
printf '%s\n' "$FULL" >"$R/tools/cts/imx8mp-gles3-campaign.txt"
ARGS="--commit 0123abcd"
run_case "--commit reads only that campaign's slices" 0 ""
ARGS="--commit 0123abcd000000"
run_case "--commit takes a longer hash (cut to 8)" 0 ""
ARGS=
out=$(sh "$ACC" --commit xyz "$R" 2>&1); rc=$?
if [ "$rc" = 2 ]; then echo "ok   --commit with non-hex: usage error 2"; else echo "FAIL --commit non-hex: rc=$rc"; BAD=$((BAD + 1)); fi

# Armadillo-X2 slices (board.sh x2 verdict lines; rows by the owner's decision of 2026-11-27)
X2L='board.sh x2 e17 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent back_after=40s (kexec-dev: a development run, never a row)'
fresh x2
printf 'Run 2026-11-13 on the Armadillo-X2, measured on the Armadillo-X2 (tools/board.sh x2, crash-route kexec)\n%s\n%s\n' "$X2L" "$CL" \
	>"$R/tools/cts/log/2026-11-13-imx8mp-gles3-0123abcd-rows17-31/README.md"
run_case "a Verdin and an X2 slice (mixed tree) pass" 0 ""
if sh "$ACC" "$R" 2>/dev/null | grep -q '^c1 ok .*(2 slice dirs, 1 measured on the Armadillo-X2)$'; then
	echo "ok   c1 counts the X2 slices"
else
	echo "FAIL c1 X2 count"; BAD=$((BAD + 1))
fi
fresh x2b
printf '%s\n%s\n' "$X2L" "$CL" >"$R/tools/cts/log/2026-11-13-imx8mp-gles3-0123abcd-rows17-31/README.md"
run_case "an X2 slice that does not say it was measured on the X2 fails c1" 1 "c1"
if sh "$ACC" "$R" 2>/dev/null | grep -q "^c1 FAIL X2 slice README without 'measured on the Armadillo-X2': 2026-11-13-imx8mp-gles3-0123abcd-rows17-31$"; then
	echo "ok   c1 names the unmarked X2 slice"
else
	echo "FAIL c1 unmarked X2 slice name"; BAD=$((BAD + 1))
fi

# X2 slice directories named x2-<sha8> (the recorded shape) next to the Verdin form
fresh xn
mv "$R/tools/cts/log/2026-11-13-imx8mp-gles3-0123abcd-rows17-31" "$R/tools/cts/log/2026-11-13-imx8mp-gles3-x2-0123abcd-rows17-31"
printf 'measured on the Armadillo-X2\n%s\n%s\n' "$X2L" "$CL" >"$R/tools/cts/log/2026-11-13-imx8mp-gles3-x2-0123abcd-rows17-31/README.md"
ARGS="--commit 0123abcd"
run_case "x2-<sha8> slice found with --commit <sha8> beside the Verdin one" 0 ""
out=$(sh "$ACC" --commit 0123abcd "$R" 2>/dev/null)
if grep -q '^c1 ok .*(2 slice dirs, 1 measured on the Armadillo-X2)$' <<<"$out" &&
	grep -q '^slice 2026-11-13-imx8mp-gles3-x2-0123abcd-rows17-31: measured on the Armadillo-X2$' <<<"$out" &&
	grep -q '^slice 2026-11-12-imx8mp-gles3-0123abcd-rows01-13: measured on the Verdin$' <<<"$out"; then
	echo "ok   x2-<sha8> and Verdin slices both found, each labelled with its board"
else
	echo "FAIL x2-<sha8> labelling"; printf '%s\n' "$out"; BAD=$((BAD + 1))
fi
ARGS="--commit x2-0123abcd"
out=$(sh "$ACC" --commit x2-0123abcd "$R" 2>/dev/null)
if grep -q '^c1 ok .*(1 slice dirs, 1 measured on the Armadillo-X2)$' <<<"$out" && ! grep -q 'on the Verdin' <<<"$out"; then
	echo "ok   --commit x2-<sha8> reads only the X2 slices"
else
	echo "FAIL --commit x2-<sha8>"; printf '%s\n' "$out"; BAD=$((BAD + 1))
fi
ARGS=
printf '%s\n%s\n' "$X2L" "$CL" >"$R/tools/cts/log/2026-11-13-imx8mp-gles3-x2-0123abcd-rows17-31/README.md"
ARGS="--commit 0123abcd"
run_case "an x2-<sha8> slice without the measured-on line fails c1" 1 "c1"
ARGS=

# The real merge tool on a mixed tree: a Verdin slice (entries 0-66) and an X2 slice (entries 67-132, '-' in
# begun and noresult, board.sh x2 lines) of one commit give c1 ok. The table and the mustpass list are the
# frozen copies under tools/cts/testdata/imx8mp-gles3-e2e/tools/cts/, never the live ones.
FROZEN="$HERE/testdata/imx8mp-gles3-e2e/tools/cts"
fresh real
rm -r "$R"/tools/cts/log/*-imx8mp-gles3-*
cp "$HERE/imx8mp-gles3-merge.py" "$FROZEN/imx8mp-gles3-tree.txt" "$R/tools/cts/"
gzip -dc "$FROZEN/gles3-mustpass.txt.gz" >"$R/tools/cts/gles3-mustpass.txt"
V="$R/tools/cts/log/2026-11-16-imx8mp-gles3-0123abcd-rows01-67"
X="$R/tools/cts/log/2026-11-16-imx8mp-gles3-0123abcd-rows68-133"
mkdir -p "$V" "$X"
python3 -I - "$FROZEN/imx8mp-gles3-tree.txt" "$V" "$X" "$HERE" "$R/tools/cts/gles3-mustpass.txt" <<'PYEOF'
import importlib.util, sys
spec = importlib.util.spec_from_file_location('merge', sys.argv[4] + '/imx8mp-gles3-merge.py')
m = importlib.util.module_from_spec(spec); spec.loader.exec_module(m)
table = [l.rstrip('\n') for l in open(sys.argv[1]) if l.strip() and not l.lstrip().startswith('#')]
c = '0123abcd' + '0' * 32
for d, lo, hi, board in ((sys.argv[2], 0, 67, 'imx8mp'), (sys.argv[3], 67, len(table), 'x2')):
    with open(d + '/README.md', 'w') as f:
        f.write('commit %s\n' % c)
        if board == 'x2':
            f.write('measured on the Armadillo-X2 (tools/board.sh x2, crash-route kexec)\n')
        for i in range(lo, hi):
            if board == 'x2':
                f.write('board.sh x2 e%02d rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP '
                        'resets=absent back_after=40s (kexec-dev: a development run, never a row)\n' % i)
            else:
                f.write('board.sh imx8mp e%02d rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled '
                        'result=record:DEQP resets=absent back_after=90s uptime=25s\n' % i)
    with open(d + '/results.tsv', 'w') as f:
        f.write('# index\tfilter\tbegun\tpassed\tfailed\tnotsup\tother\tnoresult\tfailing names\n')
        for i, (e, cases) in enumerate(zip(table, m.entry_cases(table, sys.argv[5]))):
            if not lo <= i < hi:
                f.write('%d\t%s\t-\t-\t-\t-\t-\t-\t-\n' % (i, e))
            elif board == 'x2':
                f.write('%d\t%s\t-\t%d\t0\t0\t0\t-\t-\n' % (i, e, len(cases)))
            else:
                f.write('%d\t%s\t%d\t%d\t0\t0\t0\t0\t-\n' % (i, e, len(cases), len(cases)))
PYEOF
NT=$(grep -cvE '^[[:space:]]*(#|$)' "$FROZEN/imx8mp-gles3-tree.txt")
out=$(sh "$ACC" "$R" 2>/dev/null)
if grep -q "^c1 ok $NT entries with a record: OK (2 slice dirs, 1 measured on the Armadillo-X2)\$" <<<"$out"; then
	echo "ok   the real merge tool accepts a mixed Verdin + X2 tree (c1)"
else
	echo "FAIL real merge on a mixed tree"; printf '%s\n' "$out"; BAD=$((BAD + 1))
fi
sed -i '/measured on the Armadillo-X2/d' "$X/README.md"
if sh "$ACC" "$R" 2>/dev/null | grep -q "^c1 FAIL X2 slice README without 'measured on the Armadillo-X2': ${X##*/}$"; then
	echo "ok   the same tree without the X2 line fails c1"
else
	echo "FAIL real tree without the X2 line"; BAD=$((BAD + 1))
fi

# the same mixed tree with --date of the Verdin day, later-dated slices: the date is the campaign's start, the
# slice directory dates do not enter any check
mv "$V" "${V/2026-11-16/2026-11-14}"
mv "$X" "${X/2026-11-16/2026-11-20}"
V=${V/2026-11-16/2026-11-14}
X=${X/2026-11-16/2026-11-20}
printf 'measured on the Armadillo-X2 (tools/board.sh x2, crash-route kexec)\n' >>"$X/README.md"
out=$(sh "$ACC" --date 2026-11-14 --commit 0123abcd "$R" 2>/dev/null)
if grep -q "^c1 ok $NT entries" <<<"$out" && ! grep -q '^c3 FAIL' <<<"$out"; then
	echo "ok   --date 2026-11-14 with an X2 slice dated 2026-11-20: c1 ok, c3 ok"
else
	echo "FAIL mixed dates"; printf '%s\n' "$out"; BAD=$((BAD + 1))
fi
# an incomplete campaign (the X2 slice missing) still fails c1
mv "$X" "$WORK/x2-away"
if sh "$ACC" --date 2026-11-14 "$R" 2>/dev/null | grep -q '^c1 FAIL'; then
	echo "ok   an incomplete mixed campaign fails c1"
else
	echo "FAIL incomplete campaign passed c1"; BAD=$((BAD + 1))
fi
mv "$WORK/x2-away" "$X"
# a slice of another commit beside the declared campaign is not read (the real merge tool would refuse the
# mix); --commit of that other commit reads only it, an incomplete campaign
Y="$R/tools/cts/log/2026-11-21-imx8mp-gles3-1111aaaa-rows01-13"
mkdir -p "$Y"
sed 's/0123abcd/1111aaaa/' "$V/README.md" | head -1 >"$Y/README.md"
cp "$V/results.tsv" "$Y/results.tsv"
out=$(sh "$ACC" --date 2026-11-14 "$R" 2>/dev/null)
if grep -q "^c1 ok $NT entries" <<<"$out" && grep -q '^c4 ok ' <<<"$out" && grep -q '^c5 ok ' <<<"$out"; then
	echo "ok   a slice of another commit beside the declared campaign is not read"
else
	echo "FAIL foreign slice beside the declared campaign"; printf '%s\n' "$out"; BAD=$((BAD + 1))
fi
if sh "$ACC" --date 2026-11-14 --commit 1111aaaa "$R" 2>/dev/null | grep -q '^c1 FAIL'; then
	echo "ok   --commit of the other commit reads only its slice (incomplete: c1 FAIL)"
else
	echo "FAIL --commit of the foreign slice"; BAD=$((BAD + 1))
fi

# the table of the campaign commit, not the working tree's: the real merge tool on a campaign whose commit holds
# one entry, after the table was split in two
fresh split
rm -r "$R"/tools/cts/log/*-imx8mp-gles3-*
cp "$HERE/imx8mp-gles3-merge.py" "$R/tools/cts/"
printf 'dEQP-GLES3.a.*\n' >"$R/tools/cts/imx8mp-gles3-tree.txt"
printf 'dEQP-GLES3.a.0\n' >"$R/tools/cts/gles3-mustpass.txt"
git -C "$R" add -A && git -C "$R" -c user.name=t -c user.email=t@t.invalid commit -q -m campaign
BUILT=$(git -C "$R" rev-parse HEAD)
printf '%s\n' "$BUILT" >"$R/tools/cts/imx8mp-gles3-campaign.txt"
printf 'dEQP-GLES3.a.0\ndEQP-GLES3.a.*\n' >"$R/tools/cts/imx8mp-gles3-tree.txt"
S="$R/tools/cts/log/2026-11-12-imx8mp-gles3-${BUILT:0:8}-rows01-01"
mkdir -p "$S"
printf 'commit %s\nboard.sh imx8mp e00 rc=0 verdict=done resets=absent\n' "$BUILT" >"$S/README.md"
printf '0\tdEQP-GLES3.a.*\t1\t1\t0\t0\t0\t0\t-\n' >"$S/results.tsv"
out=$(sh "$ACC" --since base --date 2026-11-12 "$R" 2>/dev/null)
if grep -q '^c1 ok 1 entries with a record: OK ' <<<"$out"; then
	echo "ok   c1 counts the entries of the campaign commit's table"
else
	echo "FAIL c1 with a split working table"; printf '%s\n' "$out"; BAD=$((BAD + 1))
fi
# c4 hands compare.py the same table: the stub keeps a copy of the one it got
cat >"$R/tools/cts/imx8mp-gles3-compare.py" <<'PYEOF'
import os, sys
root = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
with open(sys.argv[sys.argv.index('--table') + 1]) as f:  # a pipe or a file
    table = f.read()
with open(os.path.join(root, 'seen-table'), 'w') as f:
    f.write(table)
PYEOF
sh "$ACC" --since base --date 2026-11-12 "$R" >/dev/null 2>&1
if [ "$(cat "$R/seen-table" 2>/dev/null)" = 'dEQP-GLES3.a.*' ]; then
	echo "ok   c4 passes compare.py the campaign commit's table"
else
	echo "FAIL c4 table: $(cat "$R/seen-table" 2>&1)"; BAD=$((BAD + 1))
fi
# a declared commit git does not have: the working tree's table, as c1 and merge.py take it
printf '%s\n' "$FULL" >"$R/tools/cts/imx8mp-gles3-campaign.txt"
sed "s/$BUILT/$FULL/" "$S/README.md" >"$S/README.new" && mv "$S/README.new" "$S/README.md"
mv "$S" "${S/${BUILT:0:8}/0123abcd}"
rm -f "$R/seen-table"
sh "$ACC" --since base --date 2026-11-12 "$R" >/dev/null 2>&1
if cmp -s "$R/seen-table" "$R/tools/cts/imx8mp-gles3-tree.txt"; then
	echo "ok   c4 falls back to the working tree's table without the campaign commit"
else
	echo "FAIL c4 fallback table: $(cat "$R/seen-table" 2>&1)"; BAD=$((BAD + 1))
fi

# slices named <date>-x2-gles3-<sha8>-rowsAA-BB (from 2026-12-07) are read beside the old form
fresh names
rm -rf "$R/tools/cts/log/2026-11-12-imx8mp-gles3-0123abcd-rows01-13" "$R/tools/cts/log/2026-11-13-imx8mp-gles3-0123abcd-rows17-31"
cp -R "$HERE/testdata/imx8mp-gles3-acceptance/log/." "$R/tools/cts/log/"
for f in "$R"/tools/cts/log/*-gles3-0123abcd-rows*/README.md; do echo "$CL" >>"$f"; done
ARGS="--commit 0123abcd"
run_case "both name forms of one commit: c1 reads them" 0 ""
out=$(sh "$ACC" --commit 0123abcd "$R" 2>/dev/null)
if grep -q '^c1 ok .*(2 slice dirs, 1 measured on the Armadillo-X2)$' <<<"$out" &&
	grep -q '^slice 2026-12-08-x2-gles3-0123abcd-rows17-31: measured on the Armadillo-X2$' <<<"$out" &&
	grep -q '^slice 2026-11-12-imx8mp-gles3-0123abcd-rows01-13: measured on the Verdin$' <<<"$out" &&
	grep -q '^c3 ok ' <<<"$out"; then
	echo "ok   a <date>-x2-gles3-<sha8>-rowsAA-BB slice is read beside the old form"
else
	echo "FAIL x2-gles3 name form"; printf '%s\n' "$out"; BAD=$((BAD + 1))
fi
ARGS=

# slices named <date>-imx8mp-gles3-x2-<sha8>-rows.. give c3 its campaign day
fresh names-x2
mv "$R/tools/cts/log/2026-11-12-imx8mp-gles3-0123abcd-rows01-13" "$R/tools/cts/log/2026-11-12-imx8mp-gles3-x2-0123abcd-rows01-13"
mv "$R/tools/cts/log/2026-11-13-imx8mp-gles3-0123abcd-rows17-31" "$R/tools/cts/log/2026-11-13-imx8mp-gles3-x2-0123abcd-rows17-31"
day "a <date>-imx8mp-gles3-x2-<sha8>-rows.. slice gives c3 its day" 2026-11-12 --commit 0123abcd

if [ $BAD -eq 0 ]; then
	echo "imx8mp-gles3-acceptance-selftest: all cases passed"
else
	echo "imx8mp-gles3-acceptance-selftest: $BAD case(s) failed"
	exit 1
fi
