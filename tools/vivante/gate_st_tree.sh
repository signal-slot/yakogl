#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# gate_st_tree.sh - one of the three host checks of the STM32MP257F's GPU row
# (model 0x8000, revision 0x6205; issues #7, #1281) on a real Mesa 26.2.1
# etnaviv tree, as a gate row: `hwdb` and `golden` are tools/vivante/gate_st.sh's,
# `table` is tools/vivante/gate_st_table.sh (the ST shader table,
# tests/reference/vivante_blobs_st.rs, against the tree's etna_shc). Host
# only, no board.
#
#   tools/vivante/gate_st_tree.sh hwdb|golden|table
#
# The gate runs it through three rows of their own names, one per check
# (tools/check.sh, "Every self-test no row names"):
#   tools/vivante/gate_st_hwdb_tree_selftest.sh    gate_st_tree.sh hwdb
#   tools/vivante/gate_st_golden_tree_selftest.sh  gate_st_tree.sh golden
#   tools/vivante/gate_st_table_tree_selftest.sh   gate_st_tree.sh table
# tools/vivante/gate_st_tree_selftest.sh checks this script and the three with
# stand-in tools. A row of its own in tools/check.sh would make every pull
# request that adds it run every row of the gate (a change of check.sh reaches
# all of them): #16004, #17045, #17468 and #22779 did not finish within their
# limits that way. As self-test rows they scope as Vivante (their path), so a
# pull request pays for them only when its diff reaches that scope; the
# nightly run on main runs them always. What that costs: the table scopes as
# pvr, so a pull request that edits only tests/reference/vivante_blobs_st.rs
# does not reach the table row; the nightly does.
#
# The tree is MESA_ETNA_TREE when it is set (the caller's, or the dependency
# layout's: tools/check.sh exports it when tools/cts/deps-env.sh --present
# finds the layout's tree complete). Without it, tools/vivante/mesa-etna-build.sh
# makes the layout's tree first (<layout>/mesa-etna-26.2.1, from the Mesa
# tarball PCO_SHC's entry keeps in <layout>/downloads when it is there; five
# pinned Python sdists are fetched once): about 10 minutes with 2 jobs, once
# per machine, a no-op while the tree's marker matches the checkout's inputs.
# The three rows run side by side; the build's lock makes the second and third
# wait for the first and then find the tree complete. MESA_ETNA_JOBS is its
# ninja's -j (default 2 here: the gate runs other rows beside this one).
#
# Every step is bounded: the build GATE_ST_TREE_BUILD_TIMEOUT seconds (default
# 5400, with the wait for another build's lock), the check
# GATE_ST_TREE_CHECK_TIMEOUT seconds (default 900).
#
# Exit codes:
#   0   the check ran on a tree and passed.
#   77  a gap, one `gap:` line: MESA_ETNA_TREE is unset and no tree could be
#       made (no layout, the build failed or ran past its bound; its output
#       is above). The check was NOT run, and a gap is never a pass
#       (tools/check.sh's selftest_row makes exit 77 a gap row).
#   1   the check ran and failed, or the tree (given or made) is one the
#       check finds incomplete (its exit 2: no etna_shc, no drm-shim build,
#       for the table also no glslangValidator), or it ran past its bound.
#   64  usage.

set -u
export LC_ALL=C
unset MESA_ETNA_BUILD GATE_ST_WANT_FILE ETNA_SHC GATE_ST_TABLE_GEN

HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)

usage() {
	echo "usage: $0 hwdb|golden|table" >&2
	exit 64
}
[ $# -eq 1 ] || usage
case $1 in
hwdb | golden)
	what="gate_st.sh $1"
	check=("$HERE/gate_st.sh" "$1")
	;;
table)
	what="gate_st_table.sh (the ST shader table)"
	check=("$HERE/gate_st_table.sh")
	;;
*) usage ;;
esac

BUILD_TIMEOUT=${GATE_ST_TREE_BUILD_TIMEOUT:-5400}
CHECK_TIMEOUT=${GATE_ST_TREE_CHECK_TIMEOUT:-900}
for v in "$BUILD_TIMEOUT" "$CHECK_TIMEOUT"; do
	[[ $v =~ ^[1-9][0-9]*$ ]] || {
		echo "gate_st_tree: timeout '$v' is not a count of seconds" >&2
		exit 64
	}
done

gap() {
	echo "gap: no MESA_ETNA_TREE and $1; the $what check was NOT run (tools/vivante/README.md, mesa-etna-build.sh)" >&2
	exit 77
}
fail() {
	echo "FAIL: $what: $1" >&2
	exit 1
}

tree=${MESA_ETNA_TREE-}
if [ -z "$tree" ]; then
	layout=$("$ROOT/tools/cts/deps-env.sh" --layout) || gap "tools/cts/deps-env.sh --layout failed: no place for a tree"
	tar=()
	[ -f "$layout/downloads/mesa-26.2.1.tar.xz" ] && tar=(--tarball "$layout/downloads/mesa-26.2.1.tar.xz")
	echo "MESA_ETNA_TREE is unset: making the layout's tree with mesa-etna-build.sh"
	status=0
	MESA_ETNA_JOBS=${MESA_ETNA_JOBS:-2} timeout -k 60 "$BUILD_TIMEOUT" "$HERE/mesa-etna-build.sh" \
		"${tar[@]+"${tar[@]}"}" "$layout/mesa-etna-26.2.1" || status=$?
	case $status in
	0) ;;
	124 | 137) gap "mesa-etna-build.sh did not make $layout/mesa-etna-26.2.1 within ${BUILD_TIMEOUT}s (its output is above)" ;;
	*) gap "mesa-etna-build.sh could not make $layout/mesa-etna-26.2.1, exit $status (its output is above)" ;;
	esac
	tree=$layout/mesa-etna-26.2.1/mesa-26.2.1
fi

status=0
MESA_ETNA_TREE=$tree timeout -k 30 "$CHECK_TIMEOUT" "${check[@]}" || status=$?
case $status in
0) echo "ok: $what on $tree" ;;
124 | 137) fail "on $tree it did not finish within ${CHECK_TIMEOUT}s" ;;
2) fail "the tree $tree is incomplete for it (its gap line is above); a tree that is there and incomplete fails" ;;
*) fail "on $tree it exited $status" ;;
esac
