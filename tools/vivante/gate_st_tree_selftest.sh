#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-reads: **/*.py **/*.sh **/check.rows **/*selftest.py **/*selftest.sh check.rows
# gate-reads: driver/boards/check.rows driver/check.rows driver/compat/check.rows
# gate-reads: driver/docs/check.rows driver/dts/check.rows driver/rust/check.rows
# gate-reads: driver/rust/src/soc/am62p/check.rows driver/rust/src/soc/imx8mp/check.rows
# gate-reads: driver/samples/check.rows driver/samples/zephyr/glmark2/host/check.rows
# gate-reads: driver/soc/check.rows driver/src/check.rows driver/src/pvr/check.rows
# gate-reads: driver/src/v3d/check.rows driver/src/vivante/check.rows
# gate-reads: driver/tools/kexec-zephyr/board_lock_selftest.sh driver/tools/kexec-zephyr/check.rows
# gate-reads: driver/tools/mp2-standalone/check.rows driver/tools/offsetof/check.rows
# gate-reads: driver/tools/pvrlab/check.rows driver/tools/uboot-mp2/check.rows
# gate-reads: driver/zephyr/check.rows driver/zephyr/lib/board/imx8mp/host/check.rows
# gate-reads: driver/zephyr/lib/board/stm32mp2/host/check.rows examples/check.rows
# gate-reads: src/core/check.rows src/mali/check.rows src/pvr/check.rows
# gate-reads: src/shaderc/online/check.rows src/shaderc/online/mali/check.rows
# gate-reads: src/shaderc/online/powervr/check.rows src/shaderc/online/v3d/check.rows
# gate-reads: src/shaderc/online/vivante/check.rows src/v3d/check.rows src/vivante/check.rows
# gate-reads: tests/check.rows tools/* tools/*/*.sh tools/*/check.rows tools/*/common-tally.py
# gate-reads: tools/*/deqp-uart-tally.py tools/*/fault-record.py tools/*/gles3-mustpass-check.py
# gate-reads: tools/*/glmark2/check.rows tools/*/qpa-from-uart.py tools/*/rows/*.sh
# gate-reads: tools/*/rows/check.rows tools/*/rpi_5/check.rows tools/*/stm32mp257f_dk/check.rows
# gate-reads: tools/gate/rows/*.sh
#
# gate_st_tree_selftest.sh - checks tools/vivante/gate_st_tree.sh and its three
# gate rows (gate_st_hwdb_tree_selftest.sh, gate_st_golden_tree_selftest.sh,
# gate_st_table_tree_selftest.sh; issues #7, #1281) with stand-in tools and
# no Mesa tree: copies of the four scripts in a stand-in checkout whose
# gate_st.sh, gate_st_table.sh, mesa-etna-build.sh and deps-env.sh are stubs.
#
#   tools/vivante/gate_st_tree_selftest.sh
#
# What it pins, for each of the three rows:
#   - no MESA_ETNA_TREE and no tree that can be made (no layout, a build that
#     fails, a build past its bound): exit 77, one `gap:` line naming the
#     check and saying it was NOT run, and the check never started;
#   - no MESA_ETNA_TREE and a tree the build makes: the check runs on
#     <layout>/mesa-etna-26.2.1/mesa-26.2.1 (the layout's Mesa tarball passed
#     when it is there), and its pass is the row's pass;
#   - MESA_ETNA_TREE given: no build, the check runs on it; its pass is a
#     pass, its failure, its gap (an incomplete tree) and its hang each a
#     failure (exit 1), never 77 and never 0;
#   - the usage exit, the bad bound, and ETNA_SHC / GATE_ST_TABLE_GEN /
#     GATE_ST_WANT_FILE / MESA_ETNA_BUILD from the caller never reaching the
#     check.
# And in this checkout: tools/check.sh's selftest_row makes exit 77 a gap row,
# and each row script is one the gate runs (tools/check_selftests.py lists
# it, or tools/check.sh names it). The real checks on a real tree are the
# three rows themselves.
#
# Prints "N ok, M failed" and exits 0 only if none failed.

set -u
export LC_ALL=C
unset MESA_ETNA_TREE MESA_ETNA_BUILD GATE_ST_WANT_FILE ETNA_SHC GATE_ST_TABLE_GEN \
	GATE_ST_TREE_BUILD_TIMEOUT GATE_ST_TREE_CHECK_TIMEOUT MESA_ETNA_JOBS

HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)

ok=0
failed=0
pass() { ok=$((ok + 1)); }
fail() {
	failed=$((failed + 1))
	echo "FAIL: $1" >&2
}

TMP=$(mktemp -d "${TMPDIR:-/tmp}/gate_st_tree_selftest.XXXXXX") || exit 1
trap 'rm -rf "$TMP"' EXIT

# The stand-in checkout. Every stub appends one line to $LOG: what ran, with
# which MESA_ETNA_TREE and arguments. STUB_* set what they do.
FAKE=$TMP/root
LAYOUT=$TMP/layout
LOG=$TMP/log
mkdir -p "$FAKE/tools/vivante" "$FAKE/tools/cts" "$LAYOUT"
for f in gate_st_tree.sh gate_st_hwdb_tree_selftest.sh gate_st_golden_tree_selftest.sh gate_st_table_tree_selftest.sh; do
	cp "$HERE/$f" "$FAKE/tools/vivante/$f" || exit 1
done
stub() {
	# $1 path, $2 name in the log, $3 the exit variable, $4 the env var naming extra ones
	cat >"$1" <<EOF
#!/usr/bin/env bash
echo "$2 tree=\${MESA_ETNA_TREE-} args=\$* env=\${ETNA_SHC-}\${GATE_ST_TABLE_GEN-}\${GATE_ST_WANT_FILE-}\${MESA_ETNA_BUILD-} jobs=\${MESA_ETNA_JOBS-}" >>"$LOG"
[ -n "\${$4-}" ] && sleep "\$$4"
exit "\${$3:-0}"
EOF
	chmod +x "$1"
}
stub "$FAKE/tools/vivante/gate_st.sh" gate_st.sh STUB_CHECK_RC STUB_CHECK_SLEEP
stub "$FAKE/tools/vivante/gate_st_table.sh" gate_st_table.sh STUB_CHECK_RC STUB_CHECK_SLEEP
stub "$FAKE/tools/vivante/mesa-etna-build.sh" mesa-etna-build.sh STUB_BUILD_RC STUB_BUILD_SLEEP
cat >"$FAKE/tools/cts/deps-env.sh" <<EOF
#!/usr/bin/env bash
[ "\$*" = --layout ] || exit 99
[ "\${STUB_LAYOUT_RC:-0}" -eq 0 ] || exit "\$STUB_LAYOUT_RC"
echo "$LAYOUT"
EOF
chmod +x "$FAKE/tools/cts/deps-env.sh"

# run ROW ENV...: the row script of ROW (hwdb, golden, table) with ENV
# (VAR=value words) in front; exit in $rc, stdout in $TMP/out, stderr in
# $TMP/err, the stubs' lines in $LOG (emptied first).
run() {
	local row=$1
	shift
	: >"$LOG"
	env "$@" "$FAKE/tools/vivante/gate_st_${row}_tree_selftest.sh" >"$TMP/out" 2>"$TMP/err"
	rc=$?
}
check_line() {
	# what the stub log line of the row's check starts with
	case $1 in
	hwdb | golden) echo "gate_st.sh tree=$2 args=$1 " ;;
	table) echo "gate_st_table.sh tree=$2 args= " ;;
	esac
}
name_of() {
	case $1 in
	hwdb | golden) echo "gate_st.sh $1" ;;
	table) echo "gate_st_table.sh" ;;
	esac
}

expect_gap() {
	local row=$1 why=$2 n
	n=$(grep -c '^gap:' "$TMP/err")
	if [ "$rc" -eq 77 ] && [ "$n" -eq 1 ] &&
		grep -q "^gap: no MESA_ETNA_TREE and .*the $(name_of "$row").* check was NOT run" "$TMP/err" &&
		! grep -q '^gate_st' "$LOG"; then
		pass
	else
		fail "$row, $why: want exit 77, one gap line naming the check, no check run (rc=$rc, gap lines=$n): $(cat "$TMP/err" "$LOG")"
	fi
}
expect_fail() {
	local row=$1 why=$2
	if [ "$rc" -eq 1 ] && grep -q "^FAIL: $(name_of "$row")" "$TMP/err" && ! grep -q '^gap:' "$TMP/err"; then
		pass
	else
		fail "$row, $why: want exit 1 and a FAIL line, no gap (rc=$rc): $(cat "$TMP/err")"
	fi
}

made=$LAYOUT/mesa-etna-26.2.1/mesa-26.2.1
for row in hwdb golden table; do
	# No tree, and none can be made: a gap, the check not run.
	run "$row" STUB_LAYOUT_RC=3
	expect_gap "$row" "no layout"
	run "$row" STUB_BUILD_RC=1
	expect_gap "$row" "the build fails"
	if grep -q "^mesa-etna-build.sh tree= args=$LAYOUT/mesa-etna-26.2.1 .* jobs=2$" "$LOG"; then pass; else
		fail "$row: the build is asked for the layout's tree with 2 jobs and no tarball: $(cat "$LOG")"
	fi
	run "$row" STUB_BUILD_SLEEP=5 GATE_ST_TREE_BUILD_TIMEOUT=1
	expect_gap "$row" "the build runs past its bound"
	grep -q 'within 1s' "$TMP/err" && pass || fail "$row: the bound is named in the gap line"

	# No tree, and the build makes one: the check runs on it.
	run "$row" MESA_ETNA_JOBS=5
	if [ "$rc" -eq 0 ] && grep -q "^$(check_line "$row" "$made")" "$LOG" &&
		grep -q "jobs=5$" "$LOG" && grep -q "^ok: $(name_of "$row")" "$TMP/out"; then pass; else
		fail "$row: a made tree that passes is a pass (rc=$rc): $(cat "$LOG" "$TMP/err")"
	fi
	run "$row" STUB_CHECK_RC=1
	expect_fail "$row" "a made tree that fails"

	# A tree given: no build; pass, failure, incomplete tree, hang.
	run "$row" MESA_ETNA_TREE="$TMP/given"
	if [ "$rc" -eq 0 ] && [ "$(wc -l <"$LOG")" -eq 1 ] && grep -q "^$(check_line "$row" "$TMP/given")" "$LOG"; then pass; else
		fail "$row: a given tree is checked, nothing built (rc=$rc): $(cat "$LOG")"
	fi
	run "$row" MESA_ETNA_TREE="$TMP/given" STUB_CHECK_RC=1
	expect_fail "$row" "a given tree that fails"
	run "$row" MESA_ETNA_TREE="$TMP/given" STUB_CHECK_RC=2
	expect_fail "$row" "an incomplete given tree"
	run "$row" MESA_ETNA_TREE="$TMP/given" STUB_CHECK_SLEEP=5 GATE_ST_TREE_CHECK_TIMEOUT=1
	expect_fail "$row" "a check past its bound"

	# What the caller sets that would replace what is checked never reaches it.
	run "$row" MESA_ETNA_TREE="$TMP/given" ETNA_SHC=x GATE_ST_TABLE_GEN=x GATE_ST_WANT_FILE=x MESA_ETNA_BUILD=x
	if [ "$rc" -eq 0 ] && grep -q " env= jobs=" "$LOG"; then pass; else
		fail "$row: ETNA_SHC, GATE_ST_TABLE_GEN, GATE_ST_WANT_FILE, MESA_ETNA_BUILD are unset for the check: $(cat "$LOG")"
	fi
done

# The layout's Mesa tarball is passed to the build when it is there.
mkdir -p "$LAYOUT/downloads"
: >"$LAYOUT/downloads/mesa-26.2.1.tar.xz"
run hwdb
if [ "$rc" -eq 0 ] && grep -q "^mesa-etna-build.sh tree= args=--tarball $LAYOUT/downloads/mesa-26.2.1.tar.xz $LAYOUT/mesa-etna-26.2.1 " "$LOG"; then pass; else
	fail "the layout's tarball is passed to the build: $(cat "$LOG")"
fi

# Usage and bounds.
for args in "" bogus "hwdb golden" HWDB table2; do
	: >"$LOG"
	# shellcheck disable=SC2086 # word splitting of the literal list is the point
	"$FAKE/tools/vivante/gate_st_tree.sh" $args >/dev/null 2>&1
	rc=$?
	if [ "$rc" -eq 64 ] && [ ! -s "$LOG" ]; then pass; else fail "usage exit for '$args' (rc=$rc)"; fi
done
run hwdb GATE_ST_TREE_CHECK_TIMEOUT=0
if [ "$rc" -eq 64 ] && [ ! -s "$LOG" ]; then pass; else fail "a bound of 0 is a usage exit (rc=$rc)"; fi

# In this checkout: exit 77 of a self-test is a gap row, and the gate runs the
# three rows.
if sed -n '/^selftest_row() {/,/^}/p' "$ROOT/tools/check.sh" "$ROOT"/tools/gate/*.sh | grep -q '"$status" -eq 77' &&
	sed -n '/^selftest_row() {/,/^}/p' "$ROOT/tools/check.sh" "$ROOT"/tools/gate/*.sh | grep -q '\.gap"'; then pass; else
	fail "tools/check.sh's selftest_row no longer makes exit 77 a gap row"
fi
if unnamed=$(cd "$ROOT" && python3 -I tools/check_selftests.py); then
	for row in hwdb golden table; do
		f=tools/vivante/gate_st_${row}_tree_selftest.sh
		if grep -qxF "$f" <<<"$unnamed" || grep -qF "$f" "$ROOT/tools/check.sh"; then pass; else
			fail "$f is in no row of tools/check.sh (is it tracked?)"
		fi
	done
else
	fail "tools/check_selftests.py failed"
fi

for f in gate_st_tree.sh gate_st_hwdb_tree_selftest.sh gate_st_golden_tree_selftest.sh gate_st_table_tree_selftest.sh; do
	bash -n "$HERE/$f" && pass || fail "bash -n $f"
done

echo "$ok ok, $failed failed"
[ "$failed" -eq 0 ]
