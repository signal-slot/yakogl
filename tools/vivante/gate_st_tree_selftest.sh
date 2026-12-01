#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# gate_st_tree_selftest.sh - the three host checks of the STM32MP257F's GPU
# row (model 0x8000, revision 0x6205; issues #7, #1281) on a real Mesa 26.2.1
# etnaviv tree: the two of tools/vivante/gate_st.sh, hwdb and golden, and
# tools/vivante/gate_st_table.sh, the ST shader table
# (tests/reference/vivante_blobs_st.rs) against the tree's etna_shc. Host
# only, no board.
#
#   tools/vivante/gate_st_tree_selftest.sh
#
# The tree is MESA_ETNA_TREE when it is set (the caller's, or the dependency
# layout's: tools/check.sh exports it when tools/cts/deps-env.sh --present
# finds the layout's tree complete). Without it, tools/vivante/mesa-etna-build.sh
# makes the layout's tree first (<layout>/mesa-etna-26.2.1, from the Mesa
# tarball PCO_SHC's entry keeps in <layout>/downloads when it is there; five
# pinned Python sdists are fetched once): about 10 minutes with 2 jobs, once per
# machine, a no-op while the tree's marker matches the checkout's inputs.
# MESA_ETNA_JOBS is its ninja's -j (default 2 here: the gate runs other rows
# beside this one).
#
# Every step is bounded: the build GATE_ST_TREE_BUILD_TIMEOUT seconds (default
# 5400, with the wait for another build's lock), each check
# GATE_ST_TREE_CHECK_TIMEOUT seconds (default 900). A step past its bound
# fails the row, so a stalled download or a hung shim never holds the gate's
# job until its limit.
#
# The gate runs it as a row of the Vivante scope by itself (tools/check.sh,
# "Every self-test no row names"; tools/check_selftests.py), so only a run
# whose diff reaches that scope pays for the build. A row of its own in
# tools/check.sh would have made every pull request that adds it run every row
# of the gate (a change of check.sh reaches all of them): two pull requests
# that did so (#16004, #17045) did not finish within their limits, and a third
# (#17468) that also edited two files of the tools scope (251 more rows) did
# not either. The shader-table check is here for the same reason (#22779
# gave it and the two above rows of their own in check.sh and did not pass).
# What that costs: the table scopes as pvr, so a pull request that edits only
# tests/reference/vivante_blobs_st.rs does not reach this row; the nightly
# run on main, which runs every row, does.
#
# Prints "N ok, M failed" and exits 0 only if the three checks passed. A tree
# that cannot be made, or that a check finds incomplete (its exit 2, a gap:
# for the table also a missing glslangValidator), is a failure here, never a
# pass.

set -u
export LC_ALL=C
unset MESA_ETNA_BUILD GATE_ST_WANT_FILE ETNA_SHC GATE_ST_TABLE_GEN

HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)

BUILD_TIMEOUT=${GATE_ST_TREE_BUILD_TIMEOUT:-5400}
CHECK_TIMEOUT=${GATE_ST_TREE_CHECK_TIMEOUT:-900}
for v in "$BUILD_TIMEOUT" "$CHECK_TIMEOUT"; do
	[[ $v =~ ^[1-9][0-9]*$ ]] || {
		echo "gate_st_tree_selftest: timeout '$v' is not a count of seconds" >&2
		exit 64
	}
done

ok=0
failed=0
pass() {
	ok=$((ok + 1))
	echo "ok: $1"
}
fail() {
	failed=$((failed + 1))
	echo "FAIL: $1" >&2
}
finish() {
	echo "$ok ok, $failed failed"
	[ "$failed" -eq 0 ]
	exit
}

tree=${MESA_ETNA_TREE-}
if [ -z "$tree" ]; then
	layout=$("$ROOT/tools/cts/deps-env.sh" --layout) || {
		fail "tools/cts/deps-env.sh --layout failed: no place for the tree"
		finish
	}
	tar=()
	[ -f "$layout/downloads/mesa-26.2.1.tar.xz" ] && tar=(--tarball "$layout/downloads/mesa-26.2.1.tar.xz")
	echo "MESA_ETNA_TREE is unset: making the layout's tree with mesa-etna-build.sh"
	status=0
	MESA_ETNA_JOBS=${MESA_ETNA_JOBS:-2} timeout -k 60 "$BUILD_TIMEOUT" "$HERE/mesa-etna-build.sh" \
		"${tar[@]+"${tar[@]}"}" "$layout/mesa-etna-26.2.1" || status=$?
	case $status in
	0) ;;
	124 | 137)
		fail "mesa-etna-build.sh did not make $layout/mesa-etna-26.2.1 within ${BUILD_TIMEOUT}s (its output is above)"
		finish
		;;
	*)
		fail "mesa-etna-build.sh could not make $layout/mesa-etna-26.2.1, exit $status (its output is above)"
		finish
		;;
	esac
	tree=$layout/mesa-etna-26.2.1/mesa-26.2.1
fi

for sub in hwdb golden; do
	status=0
	MESA_ETNA_TREE=$tree timeout -k 30 "$CHECK_TIMEOUT" "$HERE/gate_st.sh" "$sub" || status=$?
	case $status in
	0) pass "gate_st.sh $sub on $tree" ;;
	124 | 137) fail "gate_st.sh $sub on $tree did not finish within ${CHECK_TIMEOUT}s" ;;
	2) fail "gate_st.sh $sub: the tree $tree is incomplete (its gap line is above); the check was not run" ;;
	*) fail "gate_st.sh $sub on $tree exited $status" ;;
	esac
done

# The ST shader table against the tree's own etna_shc (ETNA_SHC and
# GATE_ST_TABLE_GEN are unset above: either would replace what is checked).
status=0
MESA_ETNA_TREE=$tree timeout -k 30 "$CHECK_TIMEOUT" "$HERE/gate_st_table.sh" || status=$?
case $status in
0) pass "gate_st_table.sh on $tree" ;;
124 | 137) fail "gate_st_table.sh on $tree did not finish within ${CHECK_TIMEOUT}s" ;;
2) fail "gate_st_table.sh: the tree $tree has no etna_shc, or glslangValidator is missing (its gap line is above); the check was not run" ;;
*) fail "gate_st_table.sh on $tree exited $status" ;;
esac
finish
