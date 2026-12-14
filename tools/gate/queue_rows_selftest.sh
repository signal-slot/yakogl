#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Self-test of tools/gate/queue_rows.sh, the rows a merge-queue entry runs.
# A scratch repository stands in for main and the queue, and a stand-in for
# tools/check.sh plans one row per top directory a path is under (its label
# full of ERE metacharacters) and, when run with --only, runs the planned
# rows the ERE matches. The cases:
#   empty     the pull request and main's move since its fork reach no row
#             in common: nothing runs, exit 0
#   overlap   main renamed something in blend/ while the pull request added
#             a use in blend/ (no textual conflict): the blend row runs,
#             and only it
#   group     the second entry of a group: the overlap is with the entry
#             ahead of it, not with main, so it is found only when the
#             commit it stands on is that entry's head
#   squash    a pull request of three commits squashed: one commit taken
#             off the group head
#   rebase    the same three commits rebased: three taken off, and the
#             rows are those of the commit the entry stands on, not of the
#             pull request's own first commits
#   exact     a.b and aXb are both in the pull request's plan, only a.b in
#             both: the ERE runs a.b alone (an unescaped `.` would run aXb)
# gate-row: row: tools   gate merge-queue rows: X and Z plans, squash and rebase counts (queue_rows_selftest.sh)
# gate-row: run: tools/gate/queue_rows_selftest.sh
# gate-row: reads: tools/gate/queue_rows.sh tools/gate/queue_rows_selftest.sh tools/selftest_checks.sh
set -u
QR=$(realpath -- "$(dirname "$0")/queue_rows.sh")
T=$(mktemp -d "${TMPDIR:-/tmp}/queue_rows.XXXXXX") || exit 2
trap 'rm -rf "$T"' EXIT
fails=0
fail() { echo "FAIL: $*"; fails=$((fails + 1)); }

# the stand-in for tools/check.sh
cat > "$T/check.sh" <<'EOS'
#!/bin/bash
only=
while [ $# -gt 0 ]; do
  case "$1" in --only) only=$2; shift 2 ;; --no-clippy) shift ;; --changed) shift 2 ;; *) exit 2 ;; esac
done
labels=$(for p in $YAKOGL_CHECK_PATHS; do printf 'test    %s (x|y) [z]{2} ^$ +?* \\\\ end\n' "${p%%/*}"; done | sort -u)
n=0
while IFS= read -r l; do
  [ -n "$l" ] || continue
  if [ -n "${YAKOGL_CHECK_PLAN-}" ]; then echo "plan  $l"
  elif [[ $l =~ $only ]]; then echo "ran   $l"
  else echo "left  $l (--only)"; fi
  n=$((n + 1))
done <<<"$labels"
echo "check.sh: $n ok, 0 failed, 0 gap(s)"
EOS
chmod +x "$T/check.sh"
label() { printf 'test    %s (x|y) [z]{2} ^$ +?* \\\\ end' "$1"; }

R=$T/repo
git init -q -b main "$R"
g() { git -C "$R" -c user.name=t -c user.email=t@invalid -c commit.gpgsign=false "$@"; }
edit() { mkdir -p "$R/$(dirname "$1")"; echo "$2" >> "$R/$1"; g add -A; g commit -q -m "$1: $2"; }
for d in blend other a.b aXb docs; do edit "$d/f" base; done
B0=$(g rev-parse HEAD)
# main: the rename in blend/
edit blend/op.rs "fields renamed"
M1=$(g rev-parse HEAD)

# pull requests, each from its own fork point
g checkout -q -b pr-blend "$B0"; edit blend/use.rs "uses the old fields"
g checkout -q -b pr-docs "$B0"; edit docs/g "a doc"
g checkout -q -b pr-other1 "$M1"; edit other/f "first"
g checkout -q -b pr-other2 "$M1"; edit other/g "second"
g checkout -q -b pr-three "$B0"; edit aXb/f one; edit a.b/f two; edit a.b/g three
# main moves again, in a.b/
g checkout -q main; edit a.b/h "main's"
M2=$(g rev-parse HEAD)

# squash <base> <branch>: the queue's squash commit of the branch on base
squash() { g checkout -q --detach "$1" && g merge -q --squash "$2" >/dev/null 2>&1 && g commit -q -m "squash $2" && g rev-parse HEAD; }
# rebase <base> <branch>: the branch's commits replayed on base
rebase() { g checkout -q --detach "$1" && g cherry-pick "$(g merge-base "$1" "$2")..$2" >/dev/null 2>&1 && g rev-parse HEAD; }
# run <expect status> <log> <pr> <head> [--list]
run() {
  local want=$1 log=$2 pr=$3 head=$4; shift 4
  QUEUE_ROWS_ROOT=$R QUEUE_ROWS_CHECK=$T/check.sh "$QR" "$@" "$(g rev-parse "$pr")" "$head" > "$T/$log" 2>&1
  local rc=$?
  [ "$rc" -eq "$want" ] || { fail "$log: exit $rc, wanted $want"; sed 's/^/    /' "$T/$log"; }
}
has() { grep -qxF -- "$2" "$T/$1" || { fail "$1: no line '$2'"; sed 's/^/    /' "$T/$1"; }; }
hasnt() { ! grep -qxF -- "$2" "$T/$1" || { fail "$1: line '$2'"; sed 's/^/    /' "$T/$1"; }; }
stands() { grep -q "commit(s) of it on the group head ${3:0:12}, so it stands on ${2:0:12};" "$T/$1" ||
  { fail "$1: does not stand on ${2:0:12}"; sed 's/^/    /' "$T/$1"; }; }

# empty: docs/ against main's blend/
H=$(squash "$M1" pr-docs)
run 0 empty pr-docs "$H"
stands empty "$M1" "$H"
grep -q 'nothing to run' "$T/empty" || fail "empty: does not say nothing runs"
grep -q '^ran ' "$T/empty" && fail "empty: ran a row"

# overlap: blend/ against main's blend/; blend's row runs, alone
H=$(squash "$M1" pr-blend)
run 0 overlap pr-blend "$H"
stands overlap "$M1" "$H"
has overlap "ran   $(label blend)"
[ "$(grep -c '^ran ' "$T/overlap")" -eq 1 ] || fail "overlap: ran other rows"

# group: other2 queued after other1; both forked from M1, so only the entry
# ahead of it reaches other/
E1=$(squash "$M1" pr-other1)
E2=$(squash "$E1" pr-other2)
run 0 group pr-other2 "$E2"
stands group "$E1" "$E2"
has group "ran   $(label other)"
run 0 group1 pr-other1 "$E1"
grep -q 'nothing to run' "$T/group1" || fail "group1: the first entry has no overlap with main"

# squash: three commits, one squash commit taken off
H=$(squash "$M2" pr-three)
run 0 squash pr-three "$H" --list
stands squash "$M2" "$H"
grep -q ', 1 commit(s) of it' "$T/squash" || fail "squash: not one commit"
has squash "both  $(label a.b)"
hasnt squash "both  $(label aXb)"

# rebase: the same three commits replayed, three taken off
H=$(rebase "$M2" pr-three)
run 0 rebase pr-three "$H" --list
stands rebase "$M2" "$H"
grep -q ', 3 commit(s) of it' "$T/rebase" || fail "rebase: not three commits"
has rebase "both  $(label a.b)"
hasnt rebase "both  $(label aXb)"

# exact: the run of the rebased entry runs a.b's row, not aXb's
run 0 exact pr-three "$H"
has exact "ran   $(label a.b)"
hasnt exact "ran   $(label aXb)"
has exact "left  $(label aXb) (--only)"

if [ "$fails" -gt 0 ]; then echo "queue_rows_selftest: $fails failure(s)"; exit 1; fi
echo "queue_rows_selftest: ok"
