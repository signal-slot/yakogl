#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Pins the weights of tools/check.sh's row pool (issue #25313: the pool
# counted rows; a whole-suite test row and a one-core script row took one
# place each). The demo rows (--weight-demo, 4 cores, --jobs 8): three rows
# of weight 1, one of weight 4, four of weight 1.
#   - The weights running at once never pass the cores.
#   - The light rows fill the cores: the last four run at once.
#   - The heavy row waits for the light rows before it to end, and no light
#     row behind it starts before it (it is not starved: the pool keeps the
#     script's order).
#   - The control: with 64 cores the heavy row runs beside the first light
#     rows, so the checks above can see rows overlap.
#   - --jobs stays a cap on the rows at once.
#   - A weight line that is not a count stops the run.
#   - The times table gives each row's CPU seconds: the heavy row's busy
#     loop has some, a sleeping row next to none.
# And the weights of this tree's rows, from the plan listing
# (YAKOGL_CHECK_PLAN=weight): a whole-suite test row a quarter of the cores,
# a row of one test file 1, a Zephyr image row 2, a row with a `weight:`
# line at most the cores; no row above the cores.
# gate-row: row: tools   check.sh pool weights: the cores, the order, the rows' weights
# gate-row: run: tools/check_pool_weight_selftest.sh
# gate-row: scope: local
set -u
export LC_ALL=C LANG=C LANGUAGE=C
cd "$(dirname "$0")/.." || exit 2
# every line that calls check must run (tools/selftest_checks.sh): no count
# is pinned
# shellcheck source=tools/selftest_checks.sh
. tools/selftest_checks.sh
fails=0
check() {
  checks_ran
  local label=$1
  shift
  if "$@"; then
    echo "ok   $label"
  else
    echo "FAIL $label"
    fails=$((fails + 1))
  fi
}
mkdir -p build/check
dir=$(mktemp -d "$PWD/build/check/pool-weight-selftest.XXXXXX") || exit 2
trap 'rm -rf "$dir"' EXIT

# demo <cores> <jobs> [env...]: a run of the demo rows; the log in $dir/log
demo() {
  local cores=$1 jobs=$2
  shift 2
  rm -f "$dir"/log "$dir"/run.* "$dir"/times.tsv
  env -u YAKOGL_CHECK_JOBS -u MAKEFLAGS -u CARGO_MAKEFLAGS YAKOGL_CHECK_POOL_CORES="$cores" \
    YAKOGL_CHECK_TIMES="$dir/times.tsv" "$@" tools/check.sh --jobs "$jobs" --weight-demo "$dir" 2>&1 |
    sed 's/\x1b\[[0-9;]*m//g'
}
# most <field>: the most weight (2) or rows (4) any row saw running
most() { awk -v f="$1" '$1 == "start" || $1 == "beside" { v = (f == 2) ? $4 : $6; if (v > m) m = v } END { print m + 0 }' "$dir/log"; }
# line <event> <row>: the line number of the event in the log
line() { grep -n -x "$1 $2.*" "$dir/log" | head -1 | cut -d: -f1; }
# before <event> <row> <event> <row>: the first event came before the second
before() { local a b; a=$(line "$1" "$2") b=$(line "$3" "$4"); [ -n "$a" ] && [ -n "$b" ] && [ "$a" -lt "$b" ]; }
# all_before <event> <rows> <event> <rows>: every event of the first rows
# before every one of the second
all_before() {
  local x y
  for x in $2; do for y in $4; do before "$1" "$x" "$3" "$y" || return 1; done; done
}
# most_beside <rows>: the most rows the given rows saw at once
most_beside() { awk -v r=" $1 " '($1 == "start" || $1 == "beside") && index(r, " " $2 " ") { if ($6 > m) m = $6 } END { print m + 0 }' "$dir/log"; }

out=$(demo 4 8)
check "4 cores: every row passed" grep -qE '^check.sh: 8 ok, 0 failed' <<< "$out"
check "4 cores: the weights at once never passed the cores (most seen: $(most 2))" test "$(most 2)" -le 4
check "4 cores: the heavy row ran with nothing beside it" test "$(awk '$2 == "h" && ($1 == "start" || $1 == "beside") && $6 > m { m = $6 } END { print m + 0 }' "$dir/log")" -eq 1
check "4 cores: the heavy row started after the light rows before it ended" all_before end "l1 l2 l3" start h
check "4 cores: no light row behind the heavy one started before it (not starved)" all_before start h start "l4 l5 l6 l7"
check "4 cores: the light rows behind it waited for it to end" all_before end h start "l4 l5 l6 l7"
check "4 cores: the light rows filled the cores (four at once, seen $(most_beside "l4 l5 l6 l7"))" test "$(most_beside "l4 l5 l6 l7")" -eq 4
# times_of <row>: the row's ran and cpu_s from the times table, for a label
times_of() {
  awk -F'\t' -v r=" $1 (" 'NR == 1 { for (i = 1; i <= NF; i++) c[$i] = i; next }
    index($c["label"], r) { printf "ran %s s, cpu_s %s", $c["ran"], $c["cpu_s"]; f = 1 }
    END { if (!f) printf "no line in the table" }' "$dir/times.tsv"
}
check "times table: the heavy row's busy loop is CPU time ($(times_of h))" awk -F'\t' 'NR == 1 { for (i = 1; i <= NF; i++) c[$i] = i; next }
  $c["label"] ~ / h \(weight 4\)$/ { found = 1; ok = ($c["cpu_s"] > 0.1) } END { exit !(found && ok) }' "$dir/times.tsv"
check "times table: a sleeping row used less CPU time than it ran ($(times_of l1))" awk -F'\t' 'NR == 1 { for (i = 1; i <= NF; i++) c[$i] = i; next }
  $c["label"] ~ / l1 \(weight 1\)$/ { found = 1; ok = ($c["cpu_s"] < $c["ran"]) } END { exit !(found && ok) }' "$dir/times.tsv"
# cpu_s is user plus system time of the row and its children: row_times
# (tools/gate/step.sh) on a fixed `times` output, whose two times on a line
# are separated by a space (2.0, not the 1.3 of the user times alone)
cpu_of_times() {
  local r=$dir/rows
  mkdir -p "$r"
  for k in label:demo reached:100 forked:100 started:100 ended:102 verdict:ok; do echo "${k#*:}" > "$r/7.${k%%:*}"; done
  printf '0m0.265s 0m0.023s\n0m1.009s 0m0.700s\n' > "$r/7.cpu"
  # shellcheck source=tools/gate/step.sh
  bash -c '. tools/gate/step.sh && ROWS=$1 GATE_EPOCH0=100 row_times 7' - "$r" | awk -F'\t' 'NR == 2 { print $NF }'
}
cpu_s=$(cpu_of_times)
check "times table: cpu_s adds the user and the system times (got $cpu_s, want 2.0)" test "$cpu_s" = 2.0
check "the row's line says its CPU time" grep -qE '^      time  \+.*; [0-9.]+ CPU s$' <<< "$out"

# The control: with room for every weight the heavy row starts while the
# light rows before it run, so the order above is the weights' doing.
out=$(demo 64 8)
check "64 cores: every row passed" grep -qE '^check.sh: 8 ok, 0 failed' <<< "$out"
check "control, 64 cores: the heavy row started before a light row before it ended" before start h end l1

# --jobs is a cap on the rows at once, whatever the weights allow.
out=$(demo 64 2)
check "--jobs 2: every row passed" grep -qE '^check.sh: 8 ok, 0 failed' <<< "$out"
check "--jobs 2: never more than two rows at once (most seen: $(most 4))" test "$(most 4)" -le 2

out=$(demo 4 8 YAKOGL_DEMO_BAD_WEIGHT=1)
check "a weight of 0 is refused, with the reason" grep -q "a weight line says '0', not a count of cores" <<< "$out"
check "a weight of 0 runs no row" test ! -s "$dir/log"

# This tree's weights. A whole-suite test row is labelled `test    <feature
# set>` (a set with host-test; a package's row, `test    <package>`, runs
# that package's binaries and weighs 1) or names "every tests/ target"; a
# row of one test file names it.
plan() {
  env -u MAKEFLAGS -u CARGO_MAKEFLAGS YAKOGL_CHECK_POOL_CORES="$1" YAKOGL_CHECK_PLAN=weight tools/check.sh 2>&1 |
    sed 's/\x1b\[[0-9;]*m//g' | sed -n 's/^plan  //p'
}
p8=$(plan 8)
p4=$(plan 4)
# weights <listing> <awk condition on the label $1>: the weights of those rows, once each
weights() { awk -F'\t' "$2"' { sub(/;.*/, "", $2); sub(/^weight /, "", $2); print $2 }' <<< "$1" | sort -u | paste -sd' '; }
whole='$1 ~ /^test    host-test[a-z0-9,-]*$/ || $1 ~ /^test    .*every tests\/ target/'
check "8 cores: the whole-suite test rows weigh 2 (got: $(weights "$p8" "$whole"))" test "$(weights "$p8" "$whole")" = 2
check "4 cores: the whole-suite test rows weigh 1 (got: $(weights "$p4" "$whole"))" test "$(weights "$p4" "$whole")" = 1
check "8 cores: a row of one test file weighs 1" test "$(weights "$p8" '$1 ~ /^test    .*\(tests\/[a-z0-9_]+\.rs\)$/')" = 1
check "8 cores: a Zephyr image row weighs 2" test "$(weights "$p8" '$1 ~ /^zephyr  /')" = 2
check "8 cores: a row's own weight line (weight: 2) is its weight" test "$(weights "$p8" '$1 ~ /^tools   host dEQP random shader generator /')" = 2
check "8 cores: no row weighs more than the cores" test "$(weights "$p8" '1' | tr ' ' '\n' | sort -n | tail -1)" -le 8

checks_end || fails=$((fails + 1))
echo "check_pool_weight_selftest: $fails failed"
[ "$fails" -eq 0 ]
