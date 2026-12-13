#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# gate-row: row: tools   check.sh: a named test target with 0 tests is a red row
# gate-row: run: tools/check_zero_tests_selftest.sh
# gate-row: scope: tools local
# gate-row: reads: Cargo.toml tools/check.sh tools/testdata/zero_tests/**
#
# Pins that a test row naming a test target (`--test X`) that holds no test is
# red. bb08f1a4a7 made tests/es3_msaa_pvr.rs need `test-knobs` and updated one
# of the file's two check.sh rows (the msaa-fbo row, added on a parallel
# branch by 19ad0c3c4, kept the old feature list): that row ran the binary with
# 0 tests, passed, and main carried it until c71bf452d. The fixture
# tools/testdata/zero_tests has the same shape. A target a row may leave empty
# is named in YAKOGL_CHECK_ZERO_TESTS_OK (none today).
set -u
cd "$(dirname "$0")/.." || exit 2
fails=0
checks=0
mkdir -p build/check
dir=$(mktemp -d build/check/zero-tests-selftest.XXXXXX) || exit 2
trap 'rm -rf "$dir"' EXIT
fx=tools/testdata/zero_tests
row() {
  env -u YAKOGL_CHECK_RECORD -u YAKOGL_TEST_ENV_EXTRA YAKOGL_TEST_OK="$dir/ok" YAKOGL_CHECK_NEXTEST=0 \
    CARGO_TARGET_DIR="$PWD/$dir/target" "$@" 2>&1 | sed 's/\x1b\[[0-9;]*m//g'
}
expect() {
  local label=$1 pattern=$2 out=$3
  checks=$((checks + 1))
  grep -qE "$pattern" <<< "$out" || {
    echo "FAIL $label: no line matches '$pattern'"
    sed 's/^/    /' <<< "$out" | tail -15
    fails=$((fails + 1))
  }
}
cmd=(tools/check.sh --cargo-test --no-default-features --manifest-path "$fx/Cargo.toml" --test msaa)
out=$(row "${cmd[@]}" --features host-test)
expect "0 tests: the row is red" '1 failed' "$out"
expect "0 tests: the target is named" 'msaa \(test\): the row named this test target and it holds no test' "$out"
out=$(row "${cmd[@]}" --features host-test,msaa-fbo)
expect "0 tests with another feature: red" '1 failed' "$out"
out=$(row "${cmd[@]}" --features host-test,test-knobs)
expect "the feature present: green" '1 ok, 0 failed' "$out"
out=$(row YAKOGL_CHECK_ZERO_TESTS_OK="msaa" "${cmd[@]}" --features host-test)
expect "declared allowed empty: green" '1 ok, 0 failed' "$out"
if [ "$fails" -ne 0 ]; then
  echo "check_zero_tests_selftest: $fails of $checks checks failed"
  exit 1
fi
echo "check_zero_tests_selftest: $checks checks ok"
