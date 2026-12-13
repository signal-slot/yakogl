#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The rows a merge-queue entry runs (.github/workflows/gate.yml, event
# merge_group; docs/ci.md section 3.10). A pull request's own run checked
# its change against main as it was then. Two changes that are each green
# that way, with no textual conflict, can still break main together (one
# renames a field, the other adds a use of the old name). The queue builds
# each entry on main plus the entries ahead of it; this script runs, on
# that tree, the rows reached both by the pull request's change and by
# what its own run did not see:
#
#   X     the paths the pull request changes: its merge base with the
#         commit it is queued after (prev, below) to its head
#   Z     the paths changed from that merge base to prev: main's moves
#         since the pull request forked, and the entries ahead of it. It
#         includes what the pull request's run may already have seen
#         (that run merged onto main as it was when it started), which
#         only adds rows
#   rows  plan(X) and plan(Z), each listed by tools/check.sh
#         (YAKOGL_CHECK_PATHS, YAKOGL_CHECK_PLAN=1, --no-clippy, --changed
#         <merge base>): a row in both is run, nothing else
#
# A row reached by one side only was run by the pull request's own run
# (X alone) or is not touched by this change (Z alone, the nightly's).
#
# prev, the commit this entry stands on, is the group's head with this
# pull request's commits taken off along the first parents. How many it
# contributed depends on the queue's merge method: one commit for squash
# (and a merge commit, whose second parent is the head), each of its
# commits for rebase. The method is not read from GitHub's settings: the
# count is the run of commits from the group head down whose patch-ids are
# those of the pull request's own commits (at most as many as it has), and
# at least one. A count too small only moves the pull request's own early
# commits from X's side into Z (more rows, never fewer); the count is
# never larger than the commits the pull request has.
#
# usage: tools/gate/queue_rows.sh [--list] <pr head> [<group head>]
#   <pr head>     the pull request's head commit (refs/pull/N/head)
#   <group head>  the merge group's head (default HEAD, the checkout)
#   --list        print X, Z, prev and the rows, and run nothing
# Without --list it runs tools/check.sh --no-clippy --changed <merge base>
# with YAKOGL_CHECK_PATHS=X and --only an ERE that matches exactly the rows,
# and exits with its status; no row in both: exits 0 saying so.
# QUEUE_ROWS_CHECK=<cmd> stands in for tools/check.sh and QUEUE_ROWS_ROOT=<dir>
# for the checkout (the self-test, tools/gate/queue_rows_selftest.sh).
set -u
cd -P "${QUEUE_ROWS_ROOT:-$(dirname "$0")/../..}" || exit 2

LIST=0
[ "${1-}" = --list ] && { LIST=1; shift; }
pr=${1:?usage: tools/gate/queue_rows.sh [--list] <pr head> [<group head>]}
head=${2:-HEAD}
CHECK=${QUEUE_ROWS_CHECK:-tools/check.sh}
pr=$(git rev-parse --verify "$pr^{commit}") || { echo "queue_rows: $1 is not a commit"; exit 2; }
head=$(git rev-parse --verify "$head^{commit}") || { echo "queue_rows: ${2-HEAD} is not a commit"; exit 2; }

# patch_id <commit>: the patch-id of its change (empty for an empty commit)
patch_id() { git show --no-color --format= "$1" | git patch-id --stable | cut -d' ' -f1; }

# contributed: how many first-parent commits from the group head are this
# pull request's (header).
contributed() {
  local fork n ids c id i=0
  if [ "$(git rev-parse -q --verify "$head^2" 2>/dev/null)" = "$pr" ]; then echo 1; return; fi
  fork=$(git merge-base "$pr" "$head") || { echo 1; return; }
  n=$(git rev-list --count --no-merges "$fork..$pr")
  ids=$(git rev-list --no-merges "$fork..$pr" | while read -r c; do patch_id "$c"; done | grep . | sort -u)
  c=$head
  while [ "$i" -lt "$n" ]; do
    id=$(patch_id "$c")
    [ -n "$id" ] && grep -qxF "$id" <<<"$ids" || break
    i=$((i + 1))
    c=$(git rev-parse -q --verify "$c^1") || break
  done
  [ "$i" -ge 1 ] && echo "$i" || echo 1
}

k=$(contributed)
prev=$(git rev-parse --verify "$head~$k") || { echo "queue_rows: $head has no ancestor $k first parents down"; exit 2; }
fork=$(git merge-base "$pr" "$prev") || { echo "queue_rows: $pr and $prev share no history"; exit 2; }
X=$(git diff --no-renames --name-only "$fork" "$pr")
Z=$(git diff --no-renames --name-only "$fork" "$prev")
echo "queue_rows: pull request head ${pr:0:12}, ${k} commit(s) of it on the group head ${head:0:12}, so it stands on ${prev:0:12}; its merge base ${fork:0:12}"
echo "queue_rows: X (the pull request's paths): $(grep -c . <<<"$X"); Z (from its merge base to ${prev:0:12}): $(grep -c . <<<"$Z")"

# plan <paths>: the labels of the rows check.sh plans for those paths. A
# listing that could not start (no summary line, or exit status 2 or more)
# fails the script: an empty list must mean no row, never no listing.
plan() {
  local out rc
  [ -n "$1" ] || return 0
  out=$(YAKOGL_CHECK_PATHS=$1 YAKOGL_CHECK_PLAN=1 $CHECK --no-clippy --changed "$fork" 2>&1)
  rc=$?
  if [ "$rc" -ge 2 ] || ! grep -qE '^check\.sh: [0-9]+ ok' <<<"$out"; then
    printf '%s\n' "$out" | tail -20
    echo "queue_rows: the plan listing failed (exit $rc)"
    return 1
  fi
  printf '%s\n' "$out" | sed -n 's/^plan  //p' | sort -u
}
px=$(plan "$X") || exit 2
pz=$(plan "$Z") || exit 2
rows=$(comm -12 <(printf '%s\n' "$px" | grep .) <(printf '%s\n' "$pz" | grep .))
echo "queue_rows: rows reached by X: $(grep -c . <<<"$px"), by Z: $(grep -c . <<<"$pz"), by both: $(grep -c . <<<"$rows")"
if [ -z "$rows" ]; then
  echo "queue_rows: no row is reached both by this pull request and by what its own run did not see: nothing to run"
  exit 0
fi
printf '%s\n' "$rows" | sed 's/^/both  /'
[ "$LIST" -eq 1 ] && exit 0

# ere <label>...: an ERE that matches exactly these labels, each character
# that is special in an ERE (POSIX: ^ . [ $ ( ) | * + ? { \) escaped.
ere() {
  local l alts=()
  for l in "$@"; do alts+=("$(printf '%s' "$l" | sed 's/[\\^.[$()|*+?{]/\\&/g')"); done
  local IFS='|'
  printf '^(%s)$' "${alts[*]}"
}
mapfile -t labels <<<"$rows"
only=$(ere "${labels[@]}")
YAKOGL_CHECK_PATHS=$X exec $CHECK --no-clippy --only "$only" --changed "$fork"
