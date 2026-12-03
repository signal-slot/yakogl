#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Pins tools/check.sh's lock-wait report (lock_wait_summary, plan #425): the
# minutes rows waited per lane, the minutes of them with a free compiler
# slot, the total, and cargo's "Blocking waiting for file lock" lines. Runs
# the function on a fixture of <n>.lw and <n>.out files, and on none.
set -u
cd "$(dirname "$0")/.." || exit 2
fail=0
expect() {
  if [ "$2" != "$3" ]; then echo "FAIL $1"; printf 'want:\n%s\ngot:\n%s\n' "$2" "$3"; fail=$((fail + 1)); else echo "ok   $1"; fi
}
eval "$(sed -n '/^lock_wait_summary() {$/,/^}$/p' tools/check.sh)"
d=${TMPDIR:-/var/tmp}/lockwait.$$
mkdir -p "$d/empty" "$d/fix"
trap 'rm -rf "$d"' EXIT

out=$(lock_wait_summary "$d/empty")
expect "empty input: totals of nothing" "check.sh: lock-wait total waited 0.0 min, slot free but no row could start 0.0 min
check.sh: lock-wait cargo file-lock lines: 0" "$out"

printf 'demo 120.000 60.000\ntree 30.000 0.000\n' > "$d/fix/1.lw"
printf 'demo 60.000 60.000\n' > "$d/fix/2.lw"
: > "$d/fix/3.lw"
printf 'Blocking waiting for file lock on build directory\nok\nBlocking waiting for file lock on package cache\n' > "$d/fix/1.out"
printf 'Blocking waiting for file lock on build directory\n' > "$d/fix/2.out"
out=$(lock_wait_summary "$d/fix")
expect "fixture: lanes, total, lock lines" "check.sh: lock-wait lane demo waited 3.0 min, slot free 2.0 min
check.sh: lock-wait lane tree waited 0.5 min, slot free 0.0 min
check.sh: lock-wait total waited 3.5 min, slot free but no row could start 2.0 min
check.sh: lock-wait cargo file-lock lines: 3" "$out"

printf 'rows: %s\n' "$fail failed"
[ "$fail" -eq 0 ]
