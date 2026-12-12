# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The directory of a run and what a row may leave in it: the rows' output
# and the test rows' state, the shared files of the gate and of a row's
# script (lib.sh, cargo.sh), and the pruning of the build directories a
# row was the last to read. A part of tools/check.sh.

# One directory per run, because a run can hold another (the self-tests run
# check.sh inside the gate); the directories of runs that ended go. The rows
# keep their output under $ROWS, the test rows their binaries' logs and
# state under $TEST_RUN (cargo_test below).
TEST_RUN=build/check/tests-$$
for d in build/check/tests-*; do
  [ -d "$d" ] && ! kill -0 "${d##*-}" 2>/dev/null && rm -rf "$d"
done
ROWS=$TEST_RUN/rows
mkdir -p "$ROWS" || exit 2
ROWS_ABS=$PWD/$ROWS

# YAKOGL_CHECK_PRUNE=1: a full run on a small disk. The full gate of
# 760aad3d filled a 193 GB disk (docs/ci.md 3.7) and needs about 220 GB
# unpruned. With the knob, cargo writes no incremental files
# (CARGO_INCREMENTAL=0 unless the caller set it), and a row that passed
# removes the build directories only it reads (row_private, in the row's
# function), before it is complete, so a row waiting on its `uses` lane
# starts after the removal:
#   <target>/check-artefact         the "no Mesa reference" row's archives
#   build/pvr-check/rgx-target      after pvr km_check, its second and last
#                                   reader (pvr rgxlayer_check is the first)
#   build/zephyr-werror/<image>     each image a Zephyr row built, after that
#                                   row's own checks of it
# No later row reads any of them; a directory a later row reads (the shared
# target's deps, the test-ok store, build/precompiled, build/glmark2-host)
# is never listed. A row that failed keeps its directories. Before each row
# starts, any number of rows at once (--jobs), whole build directories of
# the target that no row is using go while the disk is short (prune_sets).
# Off by default: the CI's runners keep these directories warm between
# runs. A check.sh started from a row (a self-test) never prunes.
PRUNE=0
if [ "${YAKOGL_CHECK_PRUNE-}" = 1 ]; then
  PRUNE=1
  export CARGO_INCREMENTAL="${CARGO_INCREMENTAL:-0}" YAKOGL_CHECK_PRUNE=0
fi
# YAKOGL_CHECK_PRUNE_FREE_BELOW: the free GiB the pruning keeps on the
# target's disk at each row's start (prune_target, prune_sets): the room the
# rows that start next build in. Default 16: a build directory of one feature
# set holds its library and one executable per test target, about 15 MiB
# each without debug info (5,657 test executables of 2026-11, 83 GiB, in a
# farm host's CI cache), so the largest, gpu-mali's with the test targets of
# its 244 test rows, is about 4 GiB, and two rows (--jobs 2) that each start one from
# nothing need about 8. A one-target row's directory was 48 to 60 MiB, a
# clippy one 12 to 34 MiB (--only runs of 2026-12-11). On a host with 35 GiB
# free about 19 GiB of builds then stay for the rows that use them again.
PRUNE_FREE_BELOW=${YAKOGL_CHECK_PRUNE_FREE_BELOW:-16}
[[ $PRUNE_FREE_BELOW =~ ^[0-9]+$ ]] ||
  { echo "check.sh: YAKOGL_CHECK_PRUNE_FREE_BELOW '$PRUNE_FREE_BELOW' is not a whole number of GiB"; exit 2; }
# row_private <dir>... (the directories only this row reads) and row_gap
# (the row could not run) are tools/gate/lib.sh's, the cargo of the rows
# tools/gate/cargo.sh's; a row's script sources them too. The merge base's
# script, listing its row definitions (YAKOGL_CHECK_ROWS_AT,
# script_rows_changed), sources the merge base's: so a change of one of them
# changes the definitions or the machinery it changes when the same code is
# in this script, and not only the scopes, which a reads record overrides.
for gate_file in tools/gate/lib.sh tools/gate/cargo.sh; do eval "$GATE_PART"; done
# row_prune <n>: remove what row <n> listed (run_row, after it passed).
row_prune() {
  local n=$1 p
  [ -s "$ROWS/$n.prune" ] || return 0
  sort -u "$ROWS/$n.prune" | while IFS= read -r p; do
    case "$p" in '' | / | . | ..) continue ;; esac
    [ ! -d "$p" ] || { rm -rf -- "$p" && echo "check.sh: pruned $p (YAKOGL_CHECK_PRUNE=1)" >> "$ROWS/$n.out"; }
  done
}

# prune_target <n>: with one row at a time (--jobs 1: no other row shares the
# target), after row <n>, tools/env/gate_prune.sh drops the incremental files
# and compiled test executables of the shared target when its disk has less
# than YAKOGL_CHECK_PRUNE_FREE_BELOW GiB free (default 16). Later rows relink
# what they need, so no row is skipped or changed; a failure of the script is
# only noted. TEST_OK_DIR lies outside the target and is never touched.
# The target directory is pruned with each feature set's directory under it
# (cargo_build, tools/gate/cargo.sh).
prune_target() {
  local n=$1 t=${CARGO_TARGET_DIR:-} rc d
  [ -n "$t" ] && [ -d "$t" ] || return 0
  for d in "$t" "$t"/set/*; do
    [ -d "$d" ] || continue
    tools/env/gate_prune.sh "$d" --incremental --artefacts \
      --if-free-below "$PRUNE_FREE_BELOW" >> "$ROWS/$n.out" 2>&1
    rc=$?
    [ "$rc" -eq 0 ] || echo "check.sh: gate_prune.sh $d exit $rc, nothing pruned there" >> "$ROWS/$n.out"
  done
  return 0
}

# prune_sets <n>: before row <n> starts (step, in check.sh's own shell, any
# --jobs), the build directories of the target ($GATE_TARGET/set/<build>,
# one per feature set, profile and target: tools/gate/cargo.sh) that no
# running row holds go, least recently used first, while the target's disk
# has less than YAKOGL_CHECK_PRUNE_FREE_BELOW GiB free
# (tools/gate/set_prune.sh). Without it the run keeps every build it made: a
# full run makes about a hundred (34 test feature sets and 47 clippy sets on
# cff840fa, beside the packages' and release builds), and their sum is what
# filled 193 GB on 2026-11-14 (docs/ci.md 3.7). The rows of one build are
# spread over the script (the per-file test rows alternate between feature
# sets), so a build goes by its last use and the rows that use it again soon
# find it; one that went is built again by its next row, which is only
# slower. Kept: the builds of the rows that wrote a lane (lane_writer_sets),
# because a later row reads their outputs without building them, and
# $GATE_TARGET itself. What went is noted in row <n>'s output.
prune_sets() {
  local n=$1 b
  local -a keep=()
  [ -d "$GATE_TARGET/set" ] || return 0
  if [ -s "$ROWS/keep.sets" ]; then
    while IFS= read -r b; do keep+=(--keep "$b"); done < <(sort -u "$ROWS/keep.sets")
  fi
  tools/gate/set_prune.sh "$GATE_TARGET" --free-below "$PRUNE_FREE_BELOW" ${keep[@]+"${keep[@]}"} \
    > "$ROWS/$n.evict" 2>&1 || echo "check.sh: set_prune.sh exit $?, nothing pruned" >> "$ROWS/$n.evict"
  return 0
}
# lane_writer_sets <n>: the builds row <n> used, when it wrote a lane other
# than the checkout (n.uses, step): prune_sets keeps them.
lane_writer_sets() {
  local n=$1 u
  [ -s "$ROWS/$n.sets" ] && [ -s "$ROWS/$n.uses" ] || return 0
  for u in $(cat "$ROWS/$n.uses"); do
    case "$u" in
    w:tree) ;;
    w:?*) grep -vx '\.' "$ROWS/$n.sets" >> "$ROWS/keep.sets"; return 0 ;;
    esac
  done
  return 0
}
