#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# gate-row: row: test    host-test,gpu-mali,shaderc-online,no-shader-table,report-es2 (--lib, failures as tools/mali/known-failures.txt)
# gate-row: run: tools/mali/known-failures.sh lib-es2 cargo test --no-fail-fast --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table,report-es2 --lib
# gate-row: scope: mali local
#
# The Mali test rows' judge: the tests that failed must be the lines of one
# set of tools/mali/known-failures.txt, test for test.
#
#   tools/mali/known-failures.sh <set> <command> <argument>...
#       runs the command (a `cargo test`) and judges what it printed
#   tools/mali/known-failures.sh <set> < <log>
#       judges a log on stdin (what tools/check.sh's cargo_test printed)
#
# Green (exit 0) when the tests that failed are the set's lines. Red
# (exit 1) on a failure the list does not have; on a listed test that
# passed, was ignored or did not run (so the list cannot go stale); on a
# test binary that failed with no failing test named (a crash); when no
# test passed (the build failed, or the log's form is not read any more);
# and on a list line that is not `<set> <target> <test> #<issue>`. Exit 2:
# a wrong call.
#
# It reads both forms of a test binary's head line: cargo_test's
# `     Running <target> (<kind>)` and `  FAILED binary <target> (<kind>): ...`,
# and cargo's own `     Running unittests src/lib.rs (<binary>)`,
# `     Running tests/<t>.rs (<binary>)` and the `--lib` / `--test <t>` it
# names for a target that failed. The sets `lib` and `lib-es2` judge the
# library's binary (and any other that is not a tests/ target), the sets
# `tests` and `tests-es2` the tests/ targets only: with
# YAKOGL_CHECK_EMPTY_TARGETS=prove a `--tests` row builds the library's own
# tests too, and those are the `lib` rows'.
#
# MALI_KNOWN_FAILURES names another list (the self-test's); the default is
# the known-failures.txt beside this script.
set -u
if [ $# -lt 1 ]; then
  echo "usage: tools/mali/known-failures.sh <set> [<command> <argument>...]" >&2
  exit 2
fi
set_name=$1
shift
case "$set_name" in
lib | lib-es2 | tests | tests-es2) ;;
*) echo "known-failures.sh: no set '$set_name' (lib, lib-es2, tests, tests-es2)" >&2; exit 2 ;;
esac
list=${MALI_KNOWN_FAILURES:-$(dirname "$0")/known-failures.txt}
[ -r "$list" ] || { echo "known-failures.sh: cannot read the list $list"; exit 1; }

listed=$(awk -v set="$set_name" '
  /^[ \t]*(#|$)/ { next }
  $1 != "lib" && $1 != "lib-es2" && $1 != "tests" && $1 != "tests-es2" { print "BAD " FILENAME ":" NR ": no set " $1 ": " $0; next }
  NF != 4 || $4 !~ /^#[0-9]+$/ { print "BAD " FILENAME ":" NR ": not <set> <target> <test> #<issue>: " $0; next }
  $1 == set { print $2 " " $3 }' "$list") || exit 1
if printf '%s\n' "$listed" | grep -q '^BAD '; then
  printf '%s\n' "$listed" | sed -n 's/^BAD //p'
  exit 1
fi

if [ $# -gt 0 ]; then
  out=$("$@" 2>&1)
else
  out=$(cat)
fi

# "<target> <test> <outcome>" for every test that ran; "<target> CRASHED"
# for a binary named as failed.
got=$(printf '%s\n' "$out" | awk -v set="$set_name" '
  function mine(kind) { return set ~ /^lib/ ? kind != "(test)" : kind == "(test)" }
  # cargo: "     Running unittests src/lib.rs (<dir>/yakogl-<hash>)",
  # "     Running tests/<t>.rs (<dir>/<t>-<hash>)"
  /^     Running / && ($2 == "unittests" || $2 ~ /\.rs$/) {
    b = $NF; sub(/^\(/, "", b); sub(/\)$/, "", b); sub(/.*\//, "", b); sub(/-[0-9a-f]+$/, "", b)
    if ($2 == "unittests") { k = ($3 == "src/lib.rs") ? "(lib)" : "(bin)"; flag = ($3 == "src/lib.rs") ? "--lib" : "--bin " b }
    else { k = "(test)"; flag = "--test " b }
    t = mine(k) ? b : ""
    if (t != "") target[flag] = b
    next
  }
  # cargo_test: "     Running <target> (<kind>)[: not run, its log from main]"
  /^     Running / { k = $3; sub(/:$/, "", k); t = mine(k) ? $2 : ""; next }
  /^test [^ ]+ (- should panic )?\.\.\. (ok|FAILED|ignored)/ && t != "" {
    o = $0; sub(/^test [^ ]+ (- should panic )?\.\.\. /, "", o); sub(/[ ,].*/, "", o); print t " " $2 " " o }
  # cargo_test: "  FAILED binary <target> (<kind>): exit <n>, log <file>"
  /^  FAILED binary / { k = $4; sub(/:$/, "", k); if (mine(k)) print $3 " CRASHED"; next }
  # cargo: "error: test failed, to rerun pass `--lib`", or after
  # "error: <n> targets failed:" one "    `--test <t>`" line each
  /^error: test failed, to rerun pass `/ { f = $0; sub(/.*pass `/, "", f); sub(/`.*/, "", f); if (f in target) print target[f] " CRASHED"; next }
  /^    `--[a-z]+( [^`]+)?`$/ { f = $0; gsub(/^ +`|`$/, "", f); if (f in target) print target[f] " CRASHED" }')
if ! printf '%s\n' "$got" | grep -q ' ok$'; then
  echo "no test passed: the build failed, or the log's lines are not read any more"
  printf '%s\n' "$out" | tail -20
  exit 1
fi
bad=0
failed=$(printf '%s\n' "$got" | awk '$3 == "FAILED" { print $1 " " $2 }' | LC_ALL=C sort -u)
ran=$(printf '%s\n' "$got" | awk 'NF == 3 { print $1 " " $2 " " $3 }')
# a binary that failed with no failing test of its own
for b in $(printf '%s\n' "$got" | awk '$2 == "CRASHED" { print $1 }' | LC_ALL=C sort -u); do
  printf '%s\n' "$failed" | grep -q "^$b " ||
    { echo "binary $b failed with no failing test named (see its log above)"; bad=1; }
done
new=$(LC_ALL=C comm -23 <(printf '%s\n' "$failed" | grep .) <(printf '%s\n' "$listed" | grep . | LC_ALL=C sort -u))
stale=$(LC_ALL=C comm -13 <(printf '%s\n' "$failed" | grep .) <(printf '%s\n' "$listed" | grep . | LC_ALL=C sort -u))
if [ -n "$new" ]; then
  printf '%s\n' "$new" | sed 's/^/failed, not in the list: /'
  bad=1
fi
if [ -n "$stale" ]; then
  while IFS= read -r l; do
    echo "listed, $(printf '%s\n' "$ran" | awk -v k="$l" '$1 " " $2 == k { o = $3 } END { print (o == "" ? "did not run" : o == "ok" ? "passed" : o) }'): $l ($list)"
  done <<< "$stale"
  bad=1
fi
if [ "$bad" -ne 0 ]; then
  printf '%s\n' "$out" | grep -E '^test result: F|panicked|^cargo_test:|^  FAILED binary|^error: ' | head -40
  exit 1
fi
printf '%s\n' "$got" | awk -v n="$(printf '%s\n' "$listed" | grep -c .)" '
  $3 == "ok" { p++ } $3 == "FAILED" { f++ } $3 == "ignored" { i++ } { b[$1] = 1 }
  END { for (k in b) nb++; print p + 0 " passed, " f + 0 " failed (the " n " listed), " i + 0 " ignored, in " nb + 0 " binaries" }'
