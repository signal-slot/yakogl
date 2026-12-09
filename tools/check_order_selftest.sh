#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-row: row: tools   check.sh order runs: shuffled, on threads, each test alone
# gate-row: run: tools/check_order_selftest.sh
# gate-row: scope: tools local
#
# Self-test of tools/check.sh's order runs (cargo_test, order_runs; issue
# #25448): a target of tests/ that a change edits runs again in shuffled
# orders, in one thread and on threads, and with each test alone.
#
# A probe crate with three test files, each run as a row that passes in its
# own order (one thread, names sorted):
#   after_another  a test that reads a static before the others change it:
#                  it fails when any of them runs first, so the shuffled
#                  one-thread runs must fail, and the printed command must
#                  fail again (an order is its seed);
#   needs_another  a test that reads what an earlier test wrote: alone in a
#                  process it fails, every time;
#   independent    tests that share a static under a lock and reset it: every
#                  run passes. It also shows the shuffle option works with
#                  this toolchain.
# Then the targets a change edits, from check.sh --changed's plan.
#
# gate-row: row: tools   check.sh order runs: shuffled, on threads, each test alone
# gate-row: run: tools/check_order_selftest.sh
# gate-row: scope: tools local
set -u
cd "$(dirname "$0")/.." || exit 2
top=$PWD
# shellcheck source=tools/selftest_checks.sh
. tools/selftest_checks.sh
checks_sites check has hasnt
fails=0
check() {
  checks_ran
  if [ "$2" -eq 0 ]; then echo "ok: $1"; else echo "FAIL: $1"; fails=$((fails + 1)); fi
}
# has <what> <ERE> <text> / hasnt <what> <ERE> <text>: a line of the text matches (not)
has() {
  checks_ran
  local rc
  printf '%s\n' "$3" | grep -qE -- "$2"
  rc=$?
  check "$1" "$rc"
  [ "$rc" -eq 0 ] || printf '%s\n' "$3" | tail -20 | sed 's/^/    /'
}
hasnt() {
  checks_ran
  ! printf '%s\n' "$3" | grep -qE -- "$2"
  check "$1" $?
}
mkdir -p build/check || exit 2
tmp=$(mktemp -d build/check/order-selftest.XXXXXX) || exit 2
tmp=$(cd "$tmp" && pwd -P)
trap 'rm -rf "$tmp"' EXIT
trap 'exit 2' INT TERM

probe=$tmp/probe
mkdir -p "$probe/src" "$probe/tests" || exit 2
cat > "$probe/Cargo.toml" << 'EOF'
[package]
name = "order_probe"
version = "0.0.0"
edition = "2021"
publish = false

# its own workspace: not part of the YakoGL crate
[workspace]
EOF
: > "$probe/src/lib.rs"
{
  echo 'use std::sync::atomic::{AtomicU32, Ordering};'
  echo 'static COUNT: AtomicU32 = AtomicU32::new(0);'
  echo '#[test]'
  echo 'fn a_starts_from_zero() {'
  echo '    assert_eq!(COUNT.load(Ordering::SeqCst), 0);'
  echo '}'
  for k in $(seq 1 15); do
    printf '#[test]\nfn b%02d_counts() {\n    COUNT.fetch_add(1, Ordering::SeqCst);\n}\n' "$k"
  done
} > "$probe/tests/after_another.rs"
cat > "$probe/tests/needs_another.rs" << 'EOF'
use std::sync::atomic::{AtomicBool, Ordering};
static WRITTEN: AtomicBool = AtomicBool::new(false);
#[test]
fn a_writes() {
    WRITTEN.store(true, Ordering::SeqCst);
}
#[test]
fn b_reads_what_a_wrote() {
    assert!(WRITTEN.load(Ordering::SeqCst));
}
EOF
{
  echo 'use std::sync::Mutex;'
  echo 'static SHARED: Mutex<u32> = Mutex::new(0);'
  for k in $(seq 1 16); do
    printf '#[test]\nfn t%02d() {\n    let mut g = SHARED.lock().unwrap();\n    *g = 0;\n    *g += %d;\n    assert_eq!(*g, %d);\n}\n' "$k" "$k" "$k"
  done
} > "$probe/tests/independent.rs"

# One row of check.sh through cargo_test, with no test cache of the gate's.
row() {
  env -u YAKOGL_CHECK_RECORD YAKOGL_TEST_OK="$tmp/test-ok" CARGO_TARGET_DIR="$tmp/target" YAKOGL_CHECK_NEXTEST=0 \
    tools/check.sh "$@" 2>&1 | sed 's/\x1b\[[0-9;]*m//g'
}
probe_row() {
  local t=$1
  shift
  row "$@" --manifest-path "$probe/Cargo.toml" --test "$t" -- --test-threads 1
}

# The controls: in the row's own order each file passes.
for t in after_another needs_another independent; do
  out=$(probe_row "$t" --cargo-test)
  has "$t: the row's own order passes" '^check.sh: 1 ok, 0 failed' "$out"
  hasnt "$t: no order run for a row of a target the change does not edit" '^order ' "$out"
done
# A target the change does not edit runs no order run.
out=$(probe_row after_another --order-cargo-test "needs_another")
has "after_another, another target edited: the row passes" '^check.sh: 1 ok, 0 failed' "$out"
hasnt "after_another, another target edited: no order run" '^order ' "$out"

out=$(probe_row independent --order-cargo-test "independent")
has "independent: the row passes in every order" '^check.sh: 1 ok, 0 failed' "$out"
has "independent: every order run passed" '^order  independent \(test\): 13 runs passed' "$out"
has "independent: the time of the order runs is printed" '^order  1 binaries in other orders: [0-9.]+s$' "$out"

out=$(probe_row after_another --order-cargo-test "after_another")
has "after_another: the row is red" '^check.sh: 0 ok, 1 failed' "$out"
has "after_another: a shuffled one-thread run failed, named by its seed" \
  '^order  after_another \(test\): FAILED in one thread, shuffle seed [0-9]+' "$out"
has "after_another: the failed test is named" 'test a_starts_from_zero \.\.\. FAILED' "$out"
has "after_another: the row says it passed in its own order" 'after_another \(test\): passed in the row.s order, failed in another' "$out"
hasnt "after_another: alone in a process every test passes" 'FAILED alone in a process' "$out"
# The printed command is the reproduction: the same order fails again.
repro=$(printf '%s\n' "$out" | sed -nE 's/^order  after_another \(test\): FAILED in one thread, shuffle seed [0-9]+: \((.*)\), log .*/\1/p' | head -1)
[ -n "$repro" ] && (eval "$repro") > "$tmp/repro.log" 2>&1
check "after_another: the printed one-thread command fails again" $((!$?))
has "after_another: the same test fails in the reproduction" 'test a_starts_from_zero \.\.\. FAILED' "$(cat "$tmp/repro.log")"

out=$(probe_row needs_another --order-cargo-test "needs_another")
has "needs_another: the row is red" '^check.sh: 0 ok, 1 failed' "$out"
has "needs_another: the test that needs another fails alone" \
  '^order  needs_another \(test\): FAILED alone in a process: b_reads_what_a_wrote ' "$out"
hasnt "needs_another: the test that writes passes alone" 'FAILED alone in a process: .*a_writes' "$out"

# The targets of a change: the files of tests/ it edits and the targets that
# pull them in (tools/check_tests_reach.py); none for a change outside tests/.
# The plan only (YAKOGL_CHECK_PLAN=1): nothing is built or run.
plan() { YAKOGL_CHECK_PATHS="$1" YAKOGL_CHECK_PLAN=1 tools/check.sh --no-clippy --changed HEAD 2>&1 | sed 's/\x1b\[[0-9;]*m//g'; }
out=$(plan tests/gc_layout.rs)
has "a change of tests/gc_layout.rs: its target runs in other orders" '^check.sh: order runs .*: (.* )?gc_layout( |$)' "$out"
out=$(plan tests/common/gc_scenes.rs)
has "a change of a harness file: the targets that pull it in run in other orders" \
  '^check.sh: order runs .*: (.* )?gc_scene_kicks_depth_tpu( |$)' "$out"
out=$(plan docs/README.md)
hasnt "a change of a document: no order run" '^check.sh: order runs' "$out"

cd "$top" || exit 2
checks_end || fails=$((fails + 1))
echo "check_order_selftest: $fails failed"
[ "$fails" -eq 0 ]
