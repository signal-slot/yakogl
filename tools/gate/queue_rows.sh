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
#   X     the paths this entry changes: from the commit it stands on
#         (prev, below) to the group's head, the pull request's change as
#         the queue applied it. A pull request whose change main already
#         has changes nothing here, and runs nothing
#   Z     the paths changed from the CI base to prev: what main gained
#         after the pull request's green run merged it onto main (that
#         run's tree was the head merged onto the CI base), and the
#         entries ahead of it in the group
#   rows  plan(X) and plan(Z), each listed by tools/check.sh
#         (YAKOGL_CHECK_PATHS, YAKOGL_CHECK_PLAN=1, --no-clippy, --changed
#         <Z's start>): a row in both is run, nothing else. The base is
#         where Z starts because check.sh also reads it, apart from the
#         paths: the row definitions changed from it to this tree run, and
#         the reads record answers for the rows main's change since the
#         record does not reach. From the CI base that is what the pull
#         request's own run planned with (its merge base was the CI base);
#         from an older merge base, every row main redefined since then
#         would be in both plans whatever the paths
#
# The CI base is the main commit the newest green pull_request run of this
# head merged onto, which that run records (gate.yml, artifact
# gate-ci-base; tools/ci/fetch_ci_base.py reads it) and the caller passes
# as --ci-base. Without one (no green run of this head, its record
# expired), or with one that prev does not contain, Z is measured from the
# pull request's merge base instead, which is never less than the CI base
# would give (it adds what the run already saw), and the log says so.
#
# A row reached by one side only was run by the pull request's own run
# (X alone) or is not touched by this change (Z alone, the nightly's).
#
# prev, the commit this entry stands on, is the merge group's parent
# commit, the event's merge_group.base_sha: main's tip for the first entry
# of a group, the head of the entry ahead for the others. The caller passes
# it; it must be the group head or one of its ancestors.
#
# usage: tools/gate/queue_rows.sh [--list] [--ci-base <commit>] <pr head> <prev> [<group head>]
#   --ci-base     the CI base (above); empty or absent: none recorded
#   <pr head>     the pull request's head commit (refs/pull/N/head)
#   <prev>        the commit the entry stands on (merge_group.base_sha)
#   <group head>  the merge group's head (default HEAD, the checkout)
#   --list        print X, Z, prev and the rows, and run nothing
# Without --list it runs tools/check.sh --no-clippy --changed <Z's start>
# with YAKOGL_CHECK_PATHS=X and --only an ERE that matches exactly the rows,
# and exits with its status; no row in both: exits 0 saying so.
# QUEUE_ROWS_CHECK=<cmd> stands in for tools/check.sh and QUEUE_ROWS_ROOT=<dir>
# for the checkout (the self-test, tools/gate/queue_rows_selftest.sh).
set -u
cd -P "${QUEUE_ROWS_ROOT:-$(dirname "$0")/../..}" || exit 2

LIST=0
CIBASE=
while [ $# -gt 0 ]; do
  case "$1" in
    --list) LIST=1; shift ;;
    --ci-base) CIBASE=${2-}; shift 2 || shift ;;
    *) break ;;
  esac
done
USAGE="usage: tools/gate/queue_rows.sh [--list] [--ci-base <commit>] <pr head> <prev> [<group head>]"
[ $# -ge 2 ] || { echo "$USAGE"; exit 2; }
head=${3:-HEAD}
CHECK=${QUEUE_ROWS_CHECK:-tools/check.sh}
pr=$(git rev-parse --verify "$1^{commit}") || { echo "queue_rows: $1 is not a commit"; exit 2; }
prev=$(git rev-parse --verify "$2^{commit}") || { echo "queue_rows: $2 is not a commit"; exit 2; }
head=$(git rev-parse --verify "$head^{commit}") || { echo "queue_rows: ${3-HEAD} is not a commit"; exit 2; }
git merge-base --is-ancestor "$prev" "$head" ||
  { echo "queue_rows: the entry's base ${prev:0:12} is not in the group head ${head:0:12}"; exit 2; }
fork=$(git merge-base "$pr" "$prev") || { echo "queue_rows: $pr and $prev share no history"; exit 2; }
echo "queue_rows: pull request head ${pr:0:12}, the entry stands on ${prev:0:12}, group head ${head:0:12}; its merge base ${fork:0:12}"

# zfrom, zwhat: where Z starts (the CI base when it is usable, header)
zfrom=$fork zwhat="its merge base"
if [ -z "$CIBASE" ]; then
  echo "queue_rows: no CI base recorded for ${pr:0:12} (no green pull request run of this head found): Z from its merge base"
elif ! cb=$(git rev-parse -q --verify "$CIBASE^{commit}"); then
  echo "queue_rows: the CI base $CIBASE is not a commit here: Z from its merge base"
elif ! git merge-base --is-ancestor "$cb" "$prev"; then
  echo "queue_rows: the CI base ${cb:0:12} is not in ${prev:0:12}: Z from its merge base"
elif ! git merge-base --is-ancestor "$fork" "$cb"; then
  echo "queue_rows: the CI base ${cb:0:12} does not contain the merge base ${fork:0:12}: Z from its merge base"
else
  zfrom=$cb zwhat="the CI base"
  echo "queue_rows: the pull request's green run merged it onto ${cb:0:12}: Z from there"
fi
X=$(git diff --no-renames --name-only "$prev" "$head")
Z=$(git diff --no-renames --name-only "$zfrom" "$prev")
echo "queue_rows: X (from ${prev:0:12} to ${head:0:12}): $(grep -c . <<<"$X"); Z (from $zwhat ${zfrom:0:12} to ${prev:0:12}): $(grep -c . <<<"$Z")"

# plan <paths>: the labels of the rows check.sh plans for those paths. A
# listing that could not start (no summary line, or exit status 2 or more)
# fails the script: an empty list must mean no row, never no listing.
plan() {
  local out rc
  [ -n "$1" ] || return 0
  out=$(YAKOGL_CHECK_PATHS=$1 YAKOGL_CHECK_PLAN=1 $CHECK --no-clippy --changed "$zfrom" 2>&1)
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
YAKOGL_CHECK_PATHS=$X exec $CHECK --no-clippy --only "$only" --changed "$zfrom"
