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
#             commit it stands on (its merge_group.base_sha) is that
#             entry's head
#   squash    a pull request of three commits squashed: X is its three
#             paths, from the commit it stands on to the group head
#   rebase    the same three commits rebased: the same X and rows
#   landed    main already has the pull request's change, so the group
#             head is the commit it stands on: X is empty, nothing runs
#   notin     a base that is not in the group head: refused, exit 2
#   exact     a.b and aXb are both in the pull request's plan, only a.b in
#             both: the ERE runs a.b alone (an unescaped `.` would run aXb)
#   seen      the overlap case with a CI base after main's rename: the
#             pull request's green run already had the rename, nothing runs
#   cibase    a pull request in blend/ and a.b/ forked before main's
#             rename, green on a CI base after it, queued after main moved
#             in a.b/: Z is a.b/ alone, only a.b's row runs, check.sh's
#             --changed is the CI base
#   fallback  the same with no CI base, and with one the entry does not
#             stand on: Z from the merge base, blend's row too, saying why
#   gbase     the group with each entry's CI base the commit the group
#             stands on: the first entry's Z is empty, the second's is the
#             first entry alone
# gate-row: row: tools   gate merge-queue rows: X and Z plans, CI base, entry base, squash and rebase (queue_rows_selftest.sh)
# gate-row: run: tools/gate/queue_rows_selftest.sh
# gate-row: scope: tools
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
  case "$1" in --only) only=$2; shift 2 ;; --no-clippy) shift ;; --changed) base=$2; shift 2 ;; *) exit 2 ;; esac
done
[ -n "${YAKOGL_CHECK_PLAN-}" ] || echo "base  $base"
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
g checkout -q -b pr-mixed "$B0"; edit blend/use2.rs "uses the fields"; edit a.b/m "mixed"
g checkout -q -b pr-landed "$B0"; edit a.b/h "main's"
# main moves again, in a.b/
g checkout -q main; edit a.b/h "main's"
M2=$(g rev-parse HEAD)

# squash <base> <branch>: the queue's squash commit of the branch on base
squash() { g checkout -q --detach "$1" && g merge -q --squash "$2" >/dev/null 2>&1 && g commit -q -m "squash $2" && g rev-parse HEAD; }
# rebase <base> <branch>: the branch's commits replayed on base
rebase() { g checkout -q --detach "$1" && g cherry-pick "$(g merge-base "$1" "$2")..$2" >/dev/null 2>&1 && g rev-parse HEAD; }
# run <expect status> <log> <pr> <base> <head> [option...]
run() {
  local want=$1 log=$2 pr=$3 base=$4 head=$5; shift 5
  QUEUE_ROWS_ROOT=$R QUEUE_ROWS_CHECK=$T/check.sh "$QR" "$@" "$(g rev-parse "$pr")" "$base" "$head" > "$T/$log" 2>&1
  local rc=$?
  [ "$rc" -eq "$want" ] || { fail "$log: exit $rc, wanted $want"; sed 's/^/    /' "$T/$log"; }
}
has() { grep -qxF -- "$2" "$T/$1" || { fail "$1: no line '$2'"; sed 's/^/    /' "$T/$1"; }; }
hasnt() { ! grep -qxF -- "$2" "$T/$1" || { fail "$1: line '$2'"; sed 's/^/    /' "$T/$1"; }; }
# xis <log> <n>: X has n paths
xis() { grep -q "X (from [0-9a-f]* to [0-9a-f]*): $2;" "$T/$1" || { fail "$1: X is not $2 path(s)"; sed 's/^/    /' "$T/$1"; }; }

# empty: docs/ against main's blend/
H=$(squash "$M1" pr-docs)
run 0 empty pr-docs "$M1" "$H"
grep -q 'nothing to run' "$T/empty" || fail "empty: does not say nothing runs"
grep -q '^ran ' "$T/empty" && fail "empty: ran a row"

# overlap: blend/ against main's blend/; blend's row runs, alone
H=$(squash "$M1" pr-blend)
run 0 overlap pr-blend "$M1" "$H"
has overlap "ran   $(label blend)"
has overlap "base  $B0"
[ "$(grep -c '^ran ' "$T/overlap")" -eq 1 ] || fail "overlap: ran other rows"

# group: other2 queued after other1; both forked from M1, so only the entry
# ahead of it reaches other/
E1=$(squash "$M1" pr-other1)
E2=$(squash "$E1" pr-other2)
run 0 group pr-other2 "$E1" "$E2"
has group "ran   $(label other)"
run 0 group1 pr-other1 "$M1" "$E1"
grep -q 'nothing to run' "$T/group1" || fail "group1: the first entry has no overlap with main"

# squash: three commits, one squash commit
H=$(squash "$M2" pr-three)
run 0 squash pr-three "$M2" "$H" --list
xis squash 3
has squash "both  $(label a.b)"
hasnt squash "both  $(label aXb)"

# rebase: the same three commits replayed
H=$(rebase "$M2" pr-three)
run 0 rebase pr-three "$M2" "$H" --list
xis rebase 3
has rebase "both  $(label a.b)"
hasnt rebase "both  $(label aXb)"

# landed: main (M2) already has pr-landed's change; the group head is M2
run 0 landed pr-landed "$M2" "$M2"
xis landed 0
grep -q 'nothing to run' "$T/landed" || fail "landed: does not say nothing runs"
grep -q '^ran ' "$T/landed" && fail "landed: ran a row"

# notin: other1's entry head is not in the group head M2
run 2 notin pr-three "$E1" "$M2"
grep -q "is not in the group head" "$T/notin" || fail "notin: does not say the base is not in the group head"

# exact: the run of the rebased entry runs a.b's row, not aXb's
run 0 exact pr-three "$M2" "$H"
has exact "ran   $(label a.b)"
hasnt exact "ran   $(label aXb)"
has exact "left  $(label aXb) (--only)"

# seen: the overlap pull request, its green run merged onto M1 (the rename)
H=$(squash "$M1" pr-blend)
run 0 seen pr-blend "$M1" "$H" --ci-base "$M1"
grep -q "merged it onto ${M1:0:12}: Z from there" "$T/seen" || fail "seen: Z not from the CI base"
grep -q 'nothing to run' "$T/seen" || fail "seen: does not say nothing runs"

# cibase: green on M1, queued on M2 (main's a.b/h after the run)
H=$(squash "$M2" pr-mixed)
run 0 cibase pr-mixed "$M2" "$H" --list --ci-base "$M1"
grep -q "Z (from the CI base ${M1:0:12} to ${M2:0:12}): 1$" "$T/cibase" || { fail "cibase: Z is not a.b/h alone"; sed 's/^/    /' "$T/cibase"; }
has cibase "both  $(label a.b)"
hasnt cibase "both  $(label blend)"
run 0 cibaserun pr-mixed "$M2" "$H" --ci-base "$M1"
has cibaserun "base  $M1"
has cibaserun "ran   $(label a.b)"

# fallback: no CI base; a CI base that M2 does not contain (other1's head)
run 0 fallback pr-mixed "$M2" "$H" --list --ci-base ""
grep -q 'no CI base recorded' "$T/fallback" || fail "fallback: does not say there is no CI base"
grep -q "Z (from its merge base ${B0:0:12} to ${M2:0:12}): 2$" "$T/fallback" || { fail "fallback: Z not from the merge base"; sed 's/^/    /' "$T/fallback"; }
has fallback "both  $(label a.b)"
has fallback "both  $(label blend)"
run 0 fallback2 pr-mixed "$M2" "$H" --list --ci-base "$(g rev-parse pr-other1)"
grep -q "is not in ${M2:0:12}: Z from its merge base" "$T/fallback2" || fail "fallback2: does not say the CI base is not in the entry"
has fallback2 "both  $(label blend)"

# gbase: other1 and other2 both green on M1 and queued on M1 in that order
run 0 gbase1 pr-other1 "$M1" "$E1" --ci-base "$M1"
grep -q "Z (from the CI base ${M1:0:12} to ${M1:0:12}): 0$" "$T/gbase1" || { fail "gbase1: Z not empty"; sed 's/^/    /' "$T/gbase1"; }
grep -q 'nothing to run' "$T/gbase1" || fail "gbase1: does not say nothing runs"
run 0 gbase2 pr-other2 "$E1" "$E2" --ci-base "$M1"
grep -q "Z (from the CI base ${M1:0:12} to ${E1:0:12}): 1$" "$T/gbase2" || { fail "gbase2: Z is not the entry ahead alone"; sed 's/^/    /' "$T/gbase2"; }
has gbase2 "ran   $(label other)"
has gbase2 "base  $M1"
[ "$(grep -c '^ran ' "$T/gbase2")" -eq 1 ] || fail "gbase2: ran other rows"

if [ "$fails" -gt 0 ]; then echo "queue_rows_selftest: $fails failure(s)"; exit 1; fi
echo "queue_rows_selftest: ok"
