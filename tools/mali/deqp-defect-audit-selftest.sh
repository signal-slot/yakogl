#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Host only, no cargo: the classifier of tools/mali/deqp-defect-audit.sh on
# canned test outputs written under $TMPDIR (pass, refused in both spellings,
# differs, crash by panic, by signal and by a test that did not run, hang).
#
#   tools/mali/deqp-defect-audit-selftest.sh   prints "...: N checks passed"
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
AUDIT=$HERE/deqp-defect-audit.sh
# shellcheck source=tools/selftest_checks.sh
. "$HERE/../selftest_checks.sh"
tmp=$(mktemp -d "${TMPDIR:-/tmp}/deqp-defect-audit-selftest-XXXXXX")
trap 'rm -rf "$tmp"' EXIT
checks_sites expect
total=0 failed=0

# expect WHAT STATUS OUTPUT WANT: the classifier's line for a canned run.
expect() {
  checks_ran
  local what=$1 status=$2 body=$3 want=$4 got
  printf '%b' "$body" >"$tmp/out"
  got=$("$AUDIT" --classify "$status" "$tmp/out" 2>/dev/null)
  total=$((total + 1))
  if [ "$got" = "$(printf '%b' "$want")" ]; then
    echo "  ok    $what"
  else
    failed=$((failed + 1))
    echo "  FAIL  $what: got '$got'"
  fi
}

HEAD='running 1 test\n'
expect "pass" 0 "${HEAD}test t ... ok\n" 'pass\t'
expect "ignored test that was filtered out" 0 'running 0 tests\n' 'crash\tthe test did not run'
expect "refused, the pair" 101 "${HEAD}thread 't' panicked at tests/x.rs:94:5:\nvs_a: the pair is refused: mali: an integer or boolean value is not lowered\n" \
  'refused\tmali: an integer or boolean value is not lowered'
expect "refused, ignore-style text" 101 "${HEAD}thread 't' panicked at tests/x.rs:9:1:\nrefused: arith (op.angle.acos)\n" \
  'refused\tarith (op.angle.acos)'
expect "differs" 101 "${HEAD}thread 't' panicked at tests/x.rs:96:5:\nvs_b: differs from its reference:\nword 3: 0x1 != 0x2\n" \
  'differs\tvs_b'
expect "crash, other panic" 101 "${HEAD}thread 't' panicked at tests/x.rs:5:5:\nindex out of bounds: the len is 3\n" \
  'crash\tindex out of bounds: the len is 3'
expect "crash, SIGSEGV" 139 "${HEAD}" 'crash\tkilled by signal 11'
expect "crash, no message" 101 "${HEAD}" 'crash\texit 101 without a panic message'
expect "hang, killed" 137 "${HEAD}" 'hang\tkilled after the timeout'
expect "hang, timeout status" 124 "" 'hang\tkilled after the timeout'

if ! checks_end || [ "$failed" -ne 0 ]; then
  echo "deqp-defect-audit-selftest: $failed of $total checks failed" >&2
  exit 1
fi
echo "deqp-defect-audit-selftest: $total checks passed"
