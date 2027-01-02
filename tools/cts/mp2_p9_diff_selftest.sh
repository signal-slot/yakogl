#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
#   tools/cts/mp2_p9_diff_selftest.sh
#
# Host-only check of tools/cts/mp2-p9-diff.py on small synthetic baselines,
# results.tsv files and UART logs in a temporary directory: every class
# (shared, new, fixed, accepted changed, unlisted NotSupported, missing), both
# input forms, the default accepted lists and --accepted, the exit codes, and a whole-tree i.MX8MP results.tsv against itself
# (testdata/mp2-p9-diff/, a copy of a board record kept as a fixture, so a
# new record never changes this test). The rest is synthetic.
set -u

HERE=$(cd "$(dirname "$0")" && pwd)
TOOL=$HERE/mp2-p9-diff.py
D=$(mktemp -d "${TMPDIR:-/tmp}/mp2-p9.XXXXXX") || exit 2
trap 'rm -rf "$D"' EXIT
fail=0
pass=0
ok()  { printf '  ok    %s\n' "$1"; pass=$((pass + 1)); }
bad() { printf '  FAIL  %s\n' "$1"; fail=$((fail + 1)); }
chk() { local l=$1; shift; if "$@"; then ok "$l"; else bad "$l"; fi; }

P=dEQP-GLES2.functional
H=$(printf '# index\tfilter\tbegun\tpassed\tfailed\tnotsup\tother\tnoresult\tfailing names')
# baseline: A, B, C fail
printf '%s\n0\tf\t9\t6\t3\t0\t0\t0\t%s.a;%s.b;%s.c\n' "$H" $P $P $P >"$D/base.tsv"
printf '%s.acc1\n%s.acc2  # reason\n' $P $P >"$D/acc.txt"
printf '%s.a\n%s.b\n%s.c\n%s.d\n%s.acc1\n%s.acc2\n%s.e\n' $P $P $P $P $P $P $P >"$D/must.txt"
ARGS=(--baseline "$D/base.tsv" --accepted "$D/acc.txt" --mustpass "$D/must.txt")
# after <text> <pattern> <name>: the line after the first line matching <pattern> is <name>
after() { grep -A1 -- "$2" <<<"$1" | sed -n 2p | grep -qx -- "$3"; }
run() { python3 -I "$TOOL" "${ARGS[@]}" "$@" 2>&1; }

# DK results.tsv: a, d fail  -> shared a; new d; fixed b, c
printf '%s\n0\tf\t9\t7\t2\t0\t0\t0\t%s.a;%s.d\n' "$H" $P $P >"$D/dk.tsv"
out=$(run "$D/dk.tsv"); rc=$?
chk "tsv: summary line" grep -qx 'mp2-p9-diff: shared 1, new 1, fixed 2, missing 0' <<<"$out"
chk "tsv: new fails the exit" test $rc -eq 1
chk "tsv: shared name" grep -qx "$P.a" <<<"$out"
chk "tsv: new name listed under new" after "$out" 'new): 1' "$P.d"
chk "tsv: fixed names" bash -c "grep -A2 'fixed): 2' <<<'$out' | grep -q '$P.b'"
run --report-only "$D/dk.tsv" >/dev/null; chk "tsv: --report-only exits 0" test $? -eq 0

# a clean tsv: nothing new
printf '%s\n0\tf\t9\t8\t1\t0\t0\t0\t%s.b\n' "$H" $P >"$D/clean.tsv"
out=$(run "$D/clean.tsv"); rc=$?
chk "tsv clean: exit 0" test $rc -eq 0
chk "tsv clean: summary" grep -qx 'mp2-p9-diff: shared 1, new 0, fixed 2, missing 0' <<<"$out"

# an accepted name failing on the DK (tsv)
printf '%s\n0\tf\t9\t8\t1\t0\t0\t0\t%s.acc1\n' "$H" $P >"$D/acc.tsv"
out=$(run --report-only "$D/acc.tsv")
chk "tsv: accepted name now Fail" grep -q "$P.acc1 (NotSupported -> Fail)" <<<"$out"

# UART log: a Pass, b Fail (shared), c absent, d Fail (new), acc1 NotSupported
# (unchanged), acc2 Pass (changed), e absent (missing); c is absent too
cat >"$D/dk.log" <<EOF
deqp: case filter '$P.*'
13:00:01 deqp: Pass $P.a
13:00:02 deqp: Fail $P.b
13:00:03 deqp: Fail $P.d
13:00:04 deqp: NotSupported $P.acc1
13:00:05 deqp: Pass $P.acc2
deqp: done: 2 passed, 2 failed, 1 not supported, 0 warnings
deqp: summary: 5 cases begun, 5 with a result, 0 without
EOF
out=$(run "$D/dk.log"); rc=$?
chk "log: summary line" grep -qx 'mp2-p9-diff: shared 1, new 1, fixed 1, missing 2' <<<"$out"
chk "log: exit 1" test $rc -eq 1
chk "log: shared b" after "$out" 'shared with the i.MX8MP: 1' "$P.b"
chk "log: fixed a" after "$out" 'DK passes (fixed): 1' "$P.a"
chk "log: missing c and e (sorted)" bash -c "grep -A2 'missing from the DK run: 2' <<<'$out' | tail -2 | tr '\n' ' ' | grep -qx '$P.c $P.e '"
chk "log: accepted changed only acc2" bash -c "grep -A1 'changed state: 1' <<<'$out' | grep -qx '$P.acc2 (NotSupported -> Pass)'"
run --report-only "$D/dk.log" >/dev/null; chk "log: --report-only exits 0" test $? -eq 0

# case filter scope: a filter that excludes everything but .a leaves nothing missing
sed "s/case filter '[^']*'/case filter '$P.a'/" "$D/dk.log" >"$D/scoped.log"
out=$(run --report-only "$D/scoped.log")
chk "log: filtered scope has no missing" grep -q 'missing 0$' <<<"$out"

# a log that is missing only, no failures, exits 1 (M > 0)
cat >"$D/miss.log" <<EOF
deqp: Pass $P.a
EOF
run "$D/miss.log" >/dev/null; chk "log: missing alone exits 1" test $? -eq 1

# --exclude: a Q11-style file (TAB reason, a group, a comment)
printf '# header\n%s.d\tpending Q11\n%s.e*\tgroup\n' $P $P >"$D/excl.txt"
cat >"$D/ex.log" <<EOF
deqp: case filter '$P.*'
deqp: Pass $P.a
deqp: Fail $P.b
deqp: Pass $P.c
deqp: NotSupported $P.acc1
deqp: Pass $P.acc2
EOF
out=$(run --report-only "$D/ex.log")
chk "exclude: default summary unchanged" grep -qx 'mp2-p9-diff: shared 1, new 0, fixed 2, missing 2' <<<"$out"
out=$(run "$D/ex.log" --exclude "$D/excl.txt"); rc=$?
chk "exclude: missing 0, excluded 2" grep -qx 'mp2-p9-diff: shared 1, new 0, fixed 2, missing 0, excluded 2' <<<"$out"
chk "exclude: exit 0" test $rc -eq 0
printf '%s\n0\tf\t9\t6\t3\t0\t0\t0\t%s.a;%s.b;%s.d\n' "$H" $P $P $P >"$D/base2.tsv"
out=$(python3 -I "$TOOL" --baseline "$D/base2.tsv" --accepted "$D/acc.txt" --mustpass "$D/must.txt" --exclude "$D/excl.txt" "$D/dk.tsv")
chk "exclude tsv: d dropped from new and shared" grep -qx 'mp2-p9-diff: shared 1, new 0, fixed 1, missing 0, excluded 2' <<<"$out"
run --exclude "$D/nonexistent" "$D/ex.log" >/dev/null; chk "exclude: missing file exits 2" test $? -eq 2

# --cases: a log with no "case filter" line, a case list of two names (patch C)
printf '# the sweep list\n%s.a\n%s.d\n%s.not-in-mustpass\n' $P $P $P >"$D/cl.txt"
out=$(run "$D/miss.log"); rc=$?
chk "cases: without it every other mustpass name is missing" grep -q 'missing 6$' <<<"$out"
out=$(run --cases "$D/cl.txt" "$D/miss.log"); rc=$?
chk "cases: only the case list's .d is missing" grep -qx 'mp2-p9-diff: shared 0, new 0, fixed 1, missing 1' <<<"$out"
chk "cases: the missing name is .d" after "$out" 'missing from the DK run: 1' "$P.d"
chk "cases: a missing case still exits 1" test $rc -eq 1
printf '%s.a\n' $P >"$D/cl1.txt"
run --cases "$D/cl1.txt" "$D/miss.log" >/dev/null; chk "cases: all run, exit 0" test $? -eq 0
out=$(run --cases "$D/cl.txt" --exclude "$D/excl.txt" "$D/miss.log")
chk "cases: with --exclude, .d left out as excluded" grep -qx 'mp2-p9-diff: shared 0, new 0, fixed 1, missing 0, excluded 2' <<<"$out"
run --cases "$D/nonexistent" "$D/miss.log" >/dev/null; chk "cases: missing file exits 2" test $? -eq 2

# NotSupported and the accepted lists. A Vivante-only name and a common name,
# read from the lists themselves; the run passes no --accepted, so both default.
first() { sed -n 's/^\(dEQP-[^ #]*\).*/\1/p' "$HERE/$1" | head -n 1; }
V=$(first es2-accepted-vivante.txt)
C=$(first es2-accepted.txt)
printf '%s.a\n%s.d\n%s\n%s\n' $P $P "$V" "$C" >"$D/ns-must.txt"
printf 'deqp: Pass %s.a\ndeqp: Pass %s.d\ndeqp: NotSupported %s\ndeqp: NotSupported %s\n' $P $P "$V" "$C" >"$D/ns.log"
NS=(--baseline "$D/base.tsv" --mustpass "$D/ns-must.txt")
UNL='on no accepted list (unlisted)'
out=$(python3 -I "$TOOL" "${NS[@]}" "$D/ns.log" 2>&1); rc=$?
chk "unlisted: Vivante and common names are accepted by default" grep -qxF "== NotSupported cases $UNL: 0" <<<"$out"
chk "unlisted: accepted names exit 0" test $rc -eq 0
chk "unlisted: Vivante name not reported as changed" bash -c '! grep -qF "$1 (" <<<"$2"' _ "$V" "$out"

sed "s/Pass $P.d$/NotSupported $P.d/" "$D/ns.log" >"$D/unl.log"
out=$(python3 -I "$TOOL" "${NS[@]}" "$D/unl.log" 2>&1); rc=$?
chk "unlisted: a NotSupported on no list exits 1" test $rc -eq 1
chk "unlisted: its name" after "$out" '(unlisted): 1' "$P.d"
chk "unlisted: summary fields unchanged" grep -qx 'mp2-p9-diff: shared 0, new 0, fixed 1, missing 0' <<<"$out"
python3 -I "$TOOL" "${NS[@]}" --report-only "$D/unl.log" >/dev/null; chk "unlisted: --report-only exits 0" test $? -eq 0
printf '%s.d\tgroup\n' $P >"$D/ns-excl.txt"
out=$(python3 -I "$TOOL" "${NS[@]}" --exclude "$D/ns-excl.txt" "$D/unl.log" 2>&1); rc=$?
chk "unlisted: an excluded name is not listed" test $rc -eq 0

# --accepted replaces both lists; a glob and a '# reason' are read
printf '%s.d  # reason\n' $P >"$D/own.txt"
out=$(python3 -I "$TOOL" "${NS[@]}" --accepted "$D/own.txt" "$D/unl.log" 2>&1); rc=$?
chk "accepted: explicit list replaces the defaults" after "$out" '(unlisted): 2' "$V"
chk "accepted: explicit list, unlisted exit 1" test $rc -eq 1
chk "accepted: explicit list's name is accepted" bash -c '! grep -qxF "$1.d" <<<"$2"' _ "$P" "$out"
printf 'dEQP-*\n' >"$D/glob.txt"
python3 -I "$TOOL" "${NS[@]}" --accepted "$D/glob.txt" "$D/unl.log" >/dev/null
chk "accepted: a glob covers the names" test $? -eq 0

# without an importable es2-tree-gate.py both lists are still read
mkdir "$D/alone"
cp "$TOOL" "$HERE/deqp-uart-tally.py" "$HERE/es2-accepted.txt" "$HERE/es2-accepted-vivante.txt" "$D/alone/"
python3 -I "$D/alone/mp2-p9-diff.py" "${NS[@]}" "$D/ns.log" >/dev/null
chk "accepted: both lists without the gate script" test $? -eq 0

# a results.tsv has no NotSupported names
out=$(run "$D/clean.tsv")
chk "unlisted tsv: said to be not checkable" grep -qF "$UNL: 0 (a results.tsv lists no NotSupported names" <<<"$out"

# error exits
run "$D/nonexistent" >/dev/null; chk "missing input exits 2" test $? -eq 2
run "$D/dk.tsv" "$D/dk.log" >/dev/null; chk "mixed forms exit 2" test $? -eq 2

# a whole-tree results.tsv against itself: its 19 failing names shared, none new
REAL=$HERE/testdata/mp2-p9-diff/imx8mp-gles2-results.tsv
out=$(python3 -I "$TOOL" --report-only --baseline "$REAL" "$REAL"); rc=$?
chk "i.MX8MP results.tsv: 19 shared, 0 new" grep -qx 'mp2-p9-diff: shared 19, new 0, fixed 0, missing 0' <<<"$out"
chk "i.MX8MP results.tsv: --report-only exit 0" test $rc -eq 0
python3 -I "$TOOL" --baseline "$REAL" "$REAL" >/dev/null
chk "i.MX8MP results.tsv: exit 0 without --report-only" test $? -eq 0

echo "mp2_p9_diff selftest: $pass ok, $fail failed"
[ "$fail" -eq 0 ]
