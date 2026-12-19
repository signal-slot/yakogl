#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Host only, no cargo: the classifier of tools/mali/deqp-defect-audit.sh on
# canned test outputs written under $TMPDIR (pass, refused in both spellings,
# differs, crash by panic, by signal and by a test that did not run, hang).
#
#   tools/mali/deqp-defect-audit-selftest.sh   prints "...: N checks passed"
#
# tools/mali/deqp-defect-audit.sh: the classifier of the mali_deqp defect
# audit, on canned test outputs (no cargo).
# gate-row: row: tools   mali deqp-defect-audit classifier self-test
# gate-row: run: tools/mali/deqp-defect-audit-selftest.sh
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

# --diffs: a stubbed test binary run through the worker mode; one file per
# differs/crash/hang row, none for pass and refused.
mkdir -p "$tmp/o" "$tmp/d"
cat >"$tmp/stub" <<'EOS'
#!/bin/bash
echo 'running 1 test'
case "$STUB_MODE" in
  pass) exit 0 ;;
  refused) echo "thread 't' panicked at tests/x.rs:1:1:"; echo 'refused: arith'; exit 101 ;;
  differs) echo "thread 't' panicked at tests/x.rs:1:1:"; echo 'a: differs from its reference:'; echo 'word 3: 0x1 != 0x2'; exit 101 ;;
  crash) echo "thread 't' panicked at tests/x.rs:1:1:"; echo 'boom'; exit 101 ;;
  hang) sleep 30 ;;
esac
EOS
chmod +x "$tmp/stub"
for m in pass refused differs crash hang; do
  STUB_MODE=$m DEFECT_AUDIT_DIFFS=$tmp/d "$AUDIT" --run-one "$tmp/o" 1 "$tmp/stub" t "f::$m" >/dev/null 2>&1
done
checks_ran
total=$((total + 1))
got=$(cd "$tmp/d" && ls | tr '\n' ' ')
if [ "$got" = 'f::crash.txt f::differs.txt f::hang.txt ' ] && grep -q 'word 3: 0x1 != 0x2' "$tmp/d/f::differs.txt"; then
  echo "  ok    --diffs files: differs, crash, hang only, full text kept"
else
  failed=$((failed + 1)); echo "  FAIL  --diffs files: got '$got'"
fi
# without the option nothing is written
rm -f "$tmp/d"/*
STUB_MODE=differs "$AUDIT" --run-one "$tmp/o" 1 "$tmp/stub" t f::differs >/dev/null 2>&1
checks_ran
total=$((total + 1))
if [ -z "$(ls "$tmp/d")" ]; then echo "  ok    no --diffs, no files"; else failed=$((failed + 1)); echo "  FAIL  files without --diffs"; fi

# target dir: the caller's, else inside the worktree
checks_ran
total=$((total + 1))
if [ "$(env -u CARGO_TARGET_DIR "$AUDIT" --target-dir /wt/a)" = /wt/a/target/deqp-defect-audit ] &&
  [ "$(CARGO_TARGET_DIR=/x "$AUDIT" --target-dir /wt/a)" = /x ]; then
  echo "  ok    target dir default and override"
else
  failed=$((failed + 1)); echo "  FAIL  target dir"
fi

if ! checks_end || [ "$failed" -ne 0 ]; then
  echo "deqp-defect-audit-selftest: $failed of $total checks failed" >&2
  exit 1
fi
echo "deqp-defect-audit-selftest: $total checks passed"
