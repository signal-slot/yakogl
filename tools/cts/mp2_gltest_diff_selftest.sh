#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
#   tools/cts/mp2_gltest_diff_selftest.sh
#
# Host-only check of tools/cts/mp2-gltest-diff.py on synthetic gl_test logs in
# a temporary directory: every class (new, flaky, expected, stale, skipped,
# missing), both input forms, the exit codes, the baseline read from
# i.MX8MP gl_test logs, and the real set and expected files.
# Nothing here is a real capture.
set -u

HERE=$(cd "$(dirname "$0")" && pwd)
TOOL=$HERE/mp2-gltest-diff.py
D=$(mktemp -d "${TMPDIR:-/tmp}/mp2-gltest.XXXXXX") || exit 2
trap 'rm -rf "$D"' EXIT
fail=0
pass=0
ok()  { printf '  ok    %s\n' "$1"; pass=$((pass + 1)); }
bad() { printf '  FAIL  %s\n' "$1"; fail=$((fail + 1)); }
chk() { local l=$1; shift; if "$@"; then ok "$l"; else bad "$l"; fi; }

# synthetic baseline: set 1 2 3 4 5; 5 skipped on the i.MX8MP; 2 and 3 flaky
cat >"$D/lib.rs" <<'EOF'
pub static SET_ORDER: [i32; 5] = [
    1, 2, 3, 4, 5,
];
EOF
# two i.MX8MP gl_test records: 2 fails in one, 3 in the other
printf 'gl_test: case 1 a: PASS\ngl_test: case 2 b: FAIL\ngl_test: case 3 c: PASS\ngl_test: case 4 d: PASS\ngl_test: case 5 skipped: ES 3.00 source\n' >"$D/base1.log"
printf '1 PASS\n2 PASS\n3 TIMEOUT\n4 PASS\n5 SKIP\n' >"$D/base2.txt"
printf '10  # pending Q11: wide\n230 # pending Q11: wide\n' >"$D/exp.txt"
ARGS=(--baseline "$D/base1.log" --baseline "$D/base2.txt" --set "$D/lib.rs" --expected "$D/exp.txt")
run() { python3 -I "$TOOL" "${ARGS[@]}" "$@" 2>&1; }

# clean: 1..4 pass, 5 skipped, 10 and 230 fail (expected)
cat >"$D/clean.log" <<'EOF'
13:00:01 gl_test: case 1 uniform: PASS
gl_test: case 2 b: PASS
gl_test: case 3 c: PASS
gl_test: case 4 d: PASS
gl_test: case 5 skipped: ES 3.00 source
gl_test: case 10 prims: FAIL
gl_test: case 230 flat_lines: FAIL
EOF
out=$(run "$D/clean.log"); rc=$?
chk "clean: exit 0" test $rc -eq 0
chk "clean: summary" grep -qx 'mp2-gltest-diff: new 0, flaky 0, expected 2, missing 0' <<<"$out"

# new failure 4, flaky 2, stale 230 passes, 10 TIMEOUT expected, 1 missing,
# 5 now runs (i.MX8MP only skip), 3 skipped by the DK? no: 3 PASS
cat >"$D/bad.log" <<'EOF'
gl_test: case 2 b: FAIL
gl_test: case 3 c: PASS
gl_test: case 4 d: FAIL
gl_test: case 5 e: PASS
gl_test: case 10 prims: TIMEOUT
gl_test: case 230 flat_lines: PASS
EOF
out=$(run "$D/bad.log"); rc=$?
chk "bad: summary" grep -qx 'mp2-gltest-diff: new 1, flaky 1, expected 1, missing 1' <<<"$out"
chk "bad: exit 1" test $rc -eq 1
chk "bad: new is 4" bash -c "grep -A1 'new failures (DK only): 1' <<<'$out' | grep -qx 4"
chk "bad: flaky is 2" bash -c "grep -A1 'flaky on the i.MX8MP: 1' <<<'$out' | grep -qx 2"
chk "bad: stale 230" bash -c "grep -A1 'stale): 1' <<<'$out' | grep -qx 230"
chk "bad: missing 1" bash -c "grep -A1 'no verdict: 1' <<<'$out' | grep -qx 1"
chk "bad: i.MX8MP-only skip 5" grep -qx '5 (i.MX8MP only)' <<<"$out"
run --report-only "$D/bad.log" >/dev/null; chk "bad: --report-only exits 0" test $? -eq 0

# result list form, DK-only skip, merge (last wins)
printf '1 PASS\n2 PASS\n3 PASS\n4 SKIP\n5 SKIP\n' >"$D/list.txt"
printf '1 FAIL\n' >"$D/list2.txt"
out=$(run "$D/list.txt"); rc=$?
chk "list: DK-only skip 4" grep -qx '4 (DK only)' <<<"$out"
chk "list: exit 0" test $rc -eq 0
out=$(run "$D/list.txt" "$D/list2.txt"); rc=$?
chk "merge: later input wins, 1 new" grep -q 'new 1,' <<<"$out"
chk "merge: exit 1" test $rc -eq 1

# a skipped-only log misses nothing it names; an empty log misses all 5
: >"$D/empty.log"
out=$(run "$D/empty.log"); rc=$?
chk "empty: missing 5" bash -c "grep -q 'missing 5\$' <<<'$out'"
chk "empty: exit 1" test $rc -eq 1

# a case that skips itself prints its own line (case 16's real wording): a
# verdict, not "missing"; a case with no line at all stays missing
cat >"$D/self.log" <<'EOF'
gl_test: case 1 a: PASS
gl_test: case 2 b: PASS
gl_test: case 3 c: PASS
gl_test: case 4 d: PASS
gl_test: case 5 msaa: 1x half done; SKIP the 4x half (no 4x EGL config offered)
EOF
out=$(run "$D/self.log"); rc=$?
chk "self-skip the i.MX8MP skips too: missing 0" grep -qx 'mp2-gltest-diff: new 0, flaky 0, expected 0, missing 0' <<<"$out"
chk "self-skip: exit 0" test $rc -eq 0
# the i.MX8MP skips 5; a self-skip of case 4 on the DK alone is a skip difference
sed 's/case 4 d: PASS/case 4 d: 1x half done; SKIP the 4x half/' "$D/self.log" >"$D/self4.log"
out=$(run "$D/self4.log")
chk "self-skip DK only: reported 4 (DK only)" grep -qx '4 (DK only)' <<<"$out"
chk "self-skip DK only: not missing" grep -q 'missing 0$' <<<"$out"
# no line at all for case 5: still missing
grep -v 'case 5' "$D/self.log" >"$D/noline.log"
out=$(run "$D/noline.log"); rc=$?
chk "no line at all: missing 1" grep -q 'missing 1$' <<<"$out"
chk "no line at all: exit 1" test $rc -eq 1
# a verdict line wins over a self-skip sub-line, in either order
printf 'gl_test: case 4 d: x; SKIP sub\ngl_test: case 4 d: FAIL\n' >"$D/w.log"
chk "verdict after sub-skip wins" grep -q 'new 1,' <<<"$(run "$D/w.log")"
printf 'gl_test: case 4 d: FAIL\ngl_test: case 4 d: x; SKIP sub\n' >"$D/w2.log"
chk "sub-skip after verdict ignored" grep -q 'new 1,' <<<"$(run "$D/w2.log")"

# one baseline log alone: 3 passes there, so a DK failure of 3 is new
out=$(python3 -I "$TOOL" --baseline "$D/base1.log" --set "$D/lib.rs" --expected "$D/exp.txt" "$D/bad.log" 2>&1)
chk "one baseline: flaky only 2" grep -qx 'mp2-gltest-diff: new 1, flaky 1, expected 1, missing 1' <<<"$out"
printf 'gl_test: case 3 c: FAIL\n' >>"$D/bad3.log"; cat "$D/bad.log" >>"$D/bad3.log"
out=$(python3 -I "$TOOL" --baseline "$D/base1.log" --set "$D/lib.rs" --expected "$D/exp.txt" "$D/bad3.log" 2>&1)
chk "one baseline: 3 failing on the DK is new" grep -q 'new 1, flaky 1' <<<"$out"

# error exits
run "$D/nonexistent" >/dev/null; chk "missing input exits 2" test $? -eq 2
python3 -I "$TOOL" --baseline "$D/lib.rs" "$D/clean.log" >/dev/null 2>&1
chk "a baseline without verdict lines exits 2" test $? -eq 2
python3 -I "$TOOL" "$D/clean.log" >/dev/null 2>&1
chk "no --baseline exits 2" test $? -eq 2

# the real files: expected list has no entries; the runner's set parses
out=$(python3 -I "$TOOL" --baseline "$D/base1.log" --report-only "$D/clean.log" 2>&1); rc=$?
chk "real set parses (exit 0 report-only)" test $rc -eq 0
chk "real set: cases missing from a 7-case log" grep -q 'missing [0-9]*$' <<<"$out"
chk "real expected list has no cases" test "$(grep -c '^[0-9]' "$HERE/mp2-gltest-expected.txt")" -eq 0
chk "every expected line has a reason" test -z "$(grep '^[0-9]' "$HERE/mp2-gltest-expected.txt" | grep -v '#')"

# --- blind SD-channel runs and the lane-z arms (synthetic; no real capture) ---
# a run directory as board-stm32mp2.sh writes it: two arms (0, then 5, then 0
# again) over cases 1..5, arm 5 fails case 2, the second arm 0 fails case 4
mkrun() {  # DIR META-LINES...: console.txt is $D/arms.con
	mkdir -p "$1"; cp "$D/arms.con" "$1/console.txt"; shift_dir=$1; shift
	printf '%s\n' "$@" >"$shift_dir/meta.txt"
}
{
	echo 'mp2: system counter at PRE_KERNEL_1: 1 ticks'
	for arm in "0 profile PASS PASS PASS PASS PASS" "5 dual16-sh-config PASS FAIL PASS PASS PASS" "0 profile PASS PASS PASS FAIL PASS"; do
		set -- $arm; m=$1; n=$2; shift 2; c=1
		echo "gl_test: lane-z arm $m $n: gc_debug_set_lane_z_literals($m)"
		for v in "$@"; do echo "gl_test: case $c x$c: $v"; c=$((c + 1)); done
		echo "gl_test: lane-z arm $m $n: rc 0"
	done
	echo 'mp2: board: run over: PSCI SYSTEM_RESET at 9000 ms'
} >"$D/arms.con"
mkrun "$D/runok" console_source=sdlog sdlog=ok blind=1 row_eligible=yes
mkrun "$D/runwrap" console_source=sdlog sdlog=ok sdlog_lost=4096 blind=1 row_eligible=no
mkrun "$D/runmiss" console_source=sdlog sdlog=missing blind=1
mkrun "$D/runram" console_source=ramlog ramlog=ok
mkrun "$D/runuart" console_source=uart
grep -v 'PSCI SYSTEM_RESET' "$D/arms.con" >"$D/noend.con"
mkdir -p "$D/runnoend"; cp "$D/noend.con" "$D/runnoend/console.txt"
printf '%s\n' console_source=sdlog sdlog=ok blind=1 row_eligible=yes >"$D/runnoend/meta.txt"

out=$(run --report-only "$D/runok"); rc=$?
chk "sdlog run: read, exit 0" test $rc -eq 0
chk "sdlog run: last arm's verdicts win (4 fails)" grep -q 'new 1,' <<<"$out"
for r in runwrap runmiss runram runnoend; do
	out=$(run --report-only "$D/$r"); rc=$?
	chk "refused $r: exit 2" test $rc -eq 2
	chk "refused $r: says REFUSED" grep -q 'REFUSED' <<<"$out"
done
run --report-only "$D/runuart" >/dev/null; chk "uart run dir: read" test $? -eq 0

S=$D/slices/2026-12-23-mp2-gltest-01234567
SARGS=(--commit 0123456789abcdef0123456789abcdef01234567 --date 2026-12-23)
out=$(run --report-only --slice "$S" "${SARGS[@]}" "$D/runok"); rc=$?
chk "slice: written, exit 0" test $rc -eq 0
chk "slice: result=cases, set=gltest" grep -qx 'set=gltest' "$S/slice.txt"
chk "slice: console source recorded" grep -q '^scope=.*console_source=sdlog' "$S/slice.txt"
chk "slice: arms kept apart (the two arm-0 turns differ)" bash -c "
	grep -P '^gl_test\.4\.x4 lane_z=0@1\tPass' '$S/cases.tsv' && grep -P '^gl_test\.4\.x4 lane_z=0@2\tFail' '$S/cases.tsv' &&
	grep -P '^gl_test\.2\.x2 lane_z=5@1\tFail' '$S/cases.tsv'" >/dev/null
chk "slice: no arm-less duplicate of a case" test -z "$(grep -P '^gl_test\.[0-9]+\.x[0-9]+\t' "$S/cases.tsv")"
chk "slice: slices.py check accepts it" python3 -I "$HERE/slices.py" check "$S" >/dev/null
# a console without arms: plain case names
S2=$D/slices/2026-12-23-mp2-gltest-01234567-plain
run --report-only --slice "$S2" "${SARGS[@]}" "$D/clean.log" >/dev/null
chk "slice without arms: plain names, checks" bash -c "grep -qP '^gl_test\.1\.uniform\tPass' '$S2/cases.tsv' && python3 -I '$HERE/slices.py' check '$S2' >/dev/null"
# a refused input writes nothing
run --report-only --slice "$D/slices/none" "${SARGS[@]}" "$D/runwrap" >/dev/null 2>&1
chk "refused input: exit 2, no slice" bash -c "test ! -e '$D/slices/none'"
run --report-only --slice "$D/slices/x" "$D/runok" >/dev/null 2>&1
chk "--slice without --commit/--date: usage error" test $? -eq 2

echo "mp2_gltest_diff selftest: $pass ok, $fail failed"
[ "$fail" -eq 0 ]
