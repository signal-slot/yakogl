#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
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
# and cargo's own `     Running unittests src/lib.rs (<binary>)` (a package's
# library is any `.../lib.rs`), `     Running tests/<t>.rs (<binary>)` and
# the `--lib` / `--test <t>` it names for a target that failed, after
# `-p <package>` when the command named several packages. The sets `lib`
# and `lib-es2` judge the library's binary (and any other that is not a
# tests/ target: yakogl-gl's, target `yakogl_gl`, yakogl-shaderc's, target
# `yakogl_shaderc`, and the code generator's, target
# `yakogl_shaderc_mali`), the sets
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
if grep -q '^BAD ' <<<"$listed"; then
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
  # the target a rerun flag of cargo names: "--lib", "--test <t>", and
  # after "-p <package> " the library of that package (its binary is the
  # package name with "_" for "-")
  function crashed(f,    pkg) {
    if (f ~ /^-p [^ ]+ /) { pkg = f; sub(/^-p /, "", pkg); sub(/ .*/, "", pkg); gsub(/-/, "_", pkg); sub(/^-p [^ ]+ /, "", f)
      if (f == "--lib") { if (pkg in lib) print lib[pkg] " CRASHED"; return } }
    if (f in target) print target[f] " CRASHED"
  }
  # cargo: "     Running unittests src/lib.rs (<dir>/yakogl-<hash>)",
  # "     Running unittests src/shaderc/lib.rs (<dir>/yakogl_shaderc-<hash>)",
  # "     Running tests/<t>.rs (<dir>/<t>-<hash>)"
  /^     Running / && ($2 == "unittests" || $2 ~ /\.rs$/) {
    b = $NF; sub(/^\(/, "", b); sub(/\)$/, "", b); sub(/.*\//, "", b); sub(/-[0-9a-f]+$/, "", b)
    if ($2 == "unittests") { l = ($3 ~ /(^|\/)lib\.rs$/); k = l ? "(lib)" : "(bin)"; flag = l ? "--lib" : "--bin " b }
    else { k = "(test)"; flag = "--test " b }
    t = mine(k) ? b : ""
    if (t != "") { target[flag] = b; if (k == "(lib)") lib[b] = b }
    next
  }
  # cargo_test: "     Running <target> (<kind>)[: not run, its log from main]"
  /^     Running / { k = $3; sub(/:$/, "", k); t = mine(k) ? $2 : ""; next }
  /^test [^ ]+ (- should panic )?\.\.\. (ok|FAILED|ignored)/ && t != "" {
    o = $0; sub(/^test [^ ]+ (- should panic )?\.\.\. /, "", o); sub(/[ ,].*/, "", o); print t " " $2 " " o }
  # cargo_test: "  FAILED binary <target> (<kind>): exit <n>, log <file>"
  /^  FAILED binary / { k = $4; sub(/:$/, "", k); if (mine(k)) print $3 " CRASHED"; next }
  # cargo: "error: test failed, to rerun pass `--lib`" (`-p <package> --lib`
  # when the command named several packages), or after
  # "error: <n> targets failed:" one "    `--test <t>`" line each
  /^error: test failed, to rerun pass `/ { f = $0; sub(/.*pass `/, "", f); sub(/`.*/, "", f); crashed(f); next }
  /^    `(-p [^ `]+ )?--[a-z]+( [^`]+)?`$/ { f = $0; gsub(/^ +`|`$/, "", f); crashed(f) }')
if ! grep -q ' ok$' <<<"$got"; then
  echo "no test passed: the build failed, or the log's lines are not read any more"
  printf '%s\n' "$out" | tail -20
  exit 1
fi
bad=0
failed=$(printf '%s\n' "$got" | awk '$3 == "FAILED" { print $1 " " $2 }' | LC_ALL=C sort -u)
ran=$(printf '%s\n' "$got" | awk 'NF == 3 { print $1 " " $2 " " $3 }')
# a binary that failed with no failing test of its own
for b in $(printf '%s\n' "$got" | awk '$2 == "CRASHED" { print $1 }' | LC_ALL=C sort -u); do
  grep -q "^$b " <<<"$failed" ||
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
