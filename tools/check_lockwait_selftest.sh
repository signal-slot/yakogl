#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The lines every run prints before its verdict (lockwait_summary): the
# row-minutes waited on the pool, each `uses` lane and a compiler slot, the
# minutes a slot was free and no row could start, cargo's file-lock lines;
# on fixtures with known times. A few awk runs, no build.
# gate-row: row: tools   check.sh lock-wait summary: waits per lock, free slots, cargo locks
# gate-row: run: tools/check_lockwait_selftest.sh
# gate-row: scope: tools local
# gate-row: reads: tools/check.sh
#
# Pins tools/check.sh's lock-wait summary (lockwait_summary), the lines every
# run prints before its verdict: the row-minutes the rows waited on the pool,
# on each `uses` lane and on a compiler slot; the minutes in which a compiler
# slot was free and no row could start; cargo's "Blocking waiting for file
# lock" lines per lock. A fixture of three rows with known times, and the
# corner cases: no row, an outer run's slots, a row with no end, a decimal
# comma, a row that passed on main (its output is main's, not counted).
set -u
export LC_ALL=C LANG=C LANGUAGE=C
cd "$(dirname "$0")/.." || exit 2
fails=0
checks=0
mkdir -p build/check
dir=$(mktemp -d build/check/lockwait-selftest.XXXXXX) || exit 2
trap 'rm -rf "$dir"' EXIT
expect() {
  local label=$1 want=$2 out=$3
  checks=$((checks + 1))
  grep -qxF -- "$want" <<<"$out" || {
    echo "FAIL $label: no line is '$want'"
    printf '%s\n' "$out" | sed 's/^/    /'
    fails=$((fails + 1))
  }
}
summ() { tools/check.sh --lockwait-summary "$@" 2>&1 | grep '^check.sh: compiler slots and lock waits:'; }
p="check.sh: compiler slots and lock waits:"

# Row 1 runs 100-400. Row 2 waits on the precompile-bin lane 100-340 and
# runs 340-400 (no end line: killed; the run's last time stands in). Row 3
# waits for the pool 100-160 and for a token 160-190, then runs 190-400.
# With 4 slots: 100-190 one row runs and two wait (90 s, 3 free), 190-340 two
# run and one waits (150 s, 2 free): 4.0 min, 9.5 slot-minutes, of 5.0 min.
mk() { printf '%s\n' "${@:2}" > "$dir/$1"; }
mk 1.sched "queued 100.0" "launch 100.0" "ready 100.0" "start 100.0" "end 400.0"
mk 2.sched "queued 100.0" "launch 100.0" "lane precompile-bin 100.0 340.0" "ready 340.0" "start 340.0"
mk 3.sched "queued 100,0" "launch 160,0" "ready 160,0" "start 190,0" "end 400,0"
mk 1.out "   Blocking waiting for file lock on build directory" "x" "   Blocking waiting for file lock on build directory"
mk 1.verdict ok
mk 2.out "   Blocking waiting for file lock on build directory"
mk 2.verdict "cached 0123abcd"
mk 3.out "   Blocking waiting for file lock on package cache" "   Blocking waiting for file lock on build directory"
mk 3.verdict fail
out=$(summ "$dir" 4)
expect "waits per lock" "$p waited pool 1.0 row-min (1 row(s)); compiler slot 0.5 row-min (1 row(s)); lane precompile-bin 4.0 row-min (1 row(s))" "$out"
expect "free slot, no row could start" "$p a compiler slot was free and no row could start for 4.0 min (9.5 slot-min, 4 slot(s)) of 5.0 min with rows running or waiting" "$out"
expect "cargo locks, the cached row left out" "$p cargo file locks (inside the rows' time): build directory 3 line(s) in 2 row(s); package cache 1 line(s) in 1 row(s)" "$out"

# Two slots: 100-190 one row runs (1 free, 90 s), 190-340 two run (none
# free): 1.5 min, 1.5 slot-minutes.
out=$(summ "$dir" 2)
expect "two slots" "$p a compiler slot was free and no row could start for 1.5 min (1.5 slot-min, 2 slot(s)) of 5.0 min with rows running or waiting" "$out"

# An outer run's jobserver: no slot count, only the busy time.
out=$(summ "$dir" 0)
expect "outer slots" "$p the compiler slots are an outer run's; 5.0 min with rows running or waiting" "$out"

# A serial run: no pool, no lane, nothing waited, no cargo lock.
rm -f "$dir"/*
mk 1.sched "launch 10" "ready 10" "start 10" "end 70"
mk 1.out "Compiling yakogl"
out=$(summ "$dir" 1)
expect "serial: waited for nothing" "$p waited for nothing" "$out"
expect "serial: no free slot" "$p a compiler slot was free and no row could start for 0.0 min (0.0 slot-min, 1 slot(s)) of 1.0 min with rows running or waiting" "$out"
expect "serial: no cargo lock" "$p cargo file locks (inside the rows' time): none" "$out"

# No row at all (every row skipped).
rm -f "$dir"/*
out=$(summ "$dir" 4)
expect "no row" "$p no row ran" "$out"
expect "no row: no cargo lock" "$p cargo file locks (inside the rows' time): none" "$out"

if [ "$fails" -eq 0 ]; then
  echo "check_lockwait_selftest: $checks checks passed"
else
  echo "check_lockwait_selftest: $fails of $checks checks FAILED"
  exit 1
fi
