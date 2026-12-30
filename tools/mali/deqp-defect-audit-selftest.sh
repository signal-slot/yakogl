#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Host only, no cargo: the classifier of tools/mali/deqp-defect-audit.sh on
# canned test outputs written under $TMPDIR (pass, refused in both spellings,
# differs, crash by panic, by signal and by a test that did not run, hang).
# Then, on a fixture tree with one single-file target and one directory
# target (copies of the two scripts, a stub cargo and stub test binaries):
# what deqp-defect-audit.sh and run-deqp-tests.sh find, pick and name.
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
checks_sites expect same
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

# The two target forms, on a fixture tree.
tree=$tmp/tree
grp=$tree/tests/mali_deqp_grp
mkdir -p "$tree/tools/mali" "$grp" "$tmp/bin"
cp "$AUDIT" "$HERE/run-deqp-tests.sh" "$tree/tools/mali/"
for f in "$tree/tests/mali_deqp_one.rs:mali_deqp_one" "$grp/main.rs:mali_deqp_grp"; do
  printf '//! cargo test --features x --test %s\n' "${f##*:}" >"${f%:*}"
done
: >"$grp/mali_deqp_alpha.rs"
: >"$grp/mali_deqp_beta.rs"
: >"$grp/helper.rs"
# the stub cargo builds, for each --test <t>, a binary that lists t's tests
cat >"$tmp/bin/cargo" <<'EOS'
#!/bin/bash
echo "$*" >>"$STUB_DIR/cargo.args"
while [ $# -gt 0 ]; do
  if [ "$1" = --test ]; then
    t=$2
    case $t in
      mali_deqp_grp) names='mali_deqp_alpha::same mali_deqp_beta::same mali_deqp_beta::other top' ;;
      *) names=same ;;
    esac
    printf '#!/bin/bash\nif [ "$1" = --list ]; then printf "%%s: test\\n" %s; else echo "running 1 test"; fi\n' \
      "$names" >"$STUB_DIR/$t"
    chmod +x "$STUB_DIR/$t"
    printf '{"reason":"compiler-artifact","executable":"%s","target":{"kind":["test"],"name":"%s"}}\n' \
      "$STUB_DIR/$t" "$t"
  fi
  shift
done
EOS
chmod +x "$tmp/bin/cargo"

same() {
  checks_ran
  total=$((total + 1))
  if [ "$2" = "$3" ]; then
    echo "  ok    $1"
  else
    failed=$((failed + 1))
    echo "  FAIL  $1: got '$2'"
  fi
}

# audit ARG...: the tests the audit reports, on one line.
audit() {
  : >"$tmp/bin/cargo.args"
  STUB_DIR=$tmp/bin PATH=$tmp/bin:$PATH CARGO_TARGET_DIR=$tmp/target \
    "$tree/tools/mali/deqp-defect-audit.sh" "$@" 2>/dev/null | cut -f1,2 | tr '\t\n' '= '
}
# built: the targets of the audit's last build.
built() { grep -o -- '--test [a-z_0-9]*' "$tmp/bin/cargo.args" | cut -d' ' -f2 | tr '\n' ' '; }

same "audit: single and grouped targets, tests named by file or module" "$(audit)" \
  'mali_deqp_alpha::same=pass mali_deqp_beta::other=pass mali_deqp_beta::same=pass mali_deqp_grp::top=pass mali_deqp_one::same=pass '
same "audit: both targets are built" "$(built)" 'mali_deqp_one mali_deqp_grp '
same "audit: --only a single file" "$(audit --only mali_deqp_one.rs) / $(built)" \
  'mali_deqp_one::same=pass  / mali_deqp_one '
same "audit: --only a module of a group" "$(audit --only mali_deqp_beta) / $(built)" \
  'mali_deqp_beta::other=pass mali_deqp_beta::same=pass  / mali_deqp_grp '
same "audit: --only a group" "$(audit --only mali_deqp_grp)" \
  'mali_deqp_alpha::same=pass mali_deqp_beta::other=pass mali_deqp_beta::same=pass mali_deqp_grp::top=pass '
same "audit: TEST module::name" "$(audit mali_deqp_alpha::same)" 'mali_deqp_alpha::same=pass '
same "audit: TEST name" "$(audit same)" \
  'mali_deqp_alpha::same=pass mali_deqp_beta::same=pass mali_deqp_one::same=pass '

run() { "$tree/tools/mali/run-deqp-tests.sh" --list "$@" 2>&1; }
whole=$'cargo test --features x --test mali_deqp_one --test mali_deqp_grp\n1 groups, 3 tests files, 0 failed'
one=$'cargo test --features x --test mali_deqp_one\n1 groups, 1 tests files, 0 failed'
beta=$'cargo test --features x --test mali_deqp_grp -- mali_deqp_beta::\n1 groups, 1 tests files, 0 failed'
group=$'cargo test --features x --test mali_deqp_grp\n1 groups, 2 tests files, 0 failed'
same "run: single and grouped targets" "$(run)" "$whole"
same "run: a path glob over all files takes the modules too" "$(run --only 'tests/mali_deqp_*.rs')" "$whole"
same "run: --only a single file" "$(run --only tests/mali_deqp_one.rs)" "$one"
same "run: --only a module, by its base name" "$(run --only mali_deqp_beta.rs)" "$beta"
same "run: --only a module, by its path" "$(run --only tests/mali_deqp_grp/mali_deqp_beta.rs)" "$beta"
same "run: --only a module, by its path as a single file" "$(run --only tests/mali_deqp_beta.rs)" "$beta"
same "run: --only a group" "$(run --only mali_deqp_grp)" "$group"
same "run: --only a group's main.rs" "$(run --only tests/mali_deqp_grp/main.rs)" "$group"
same "run: a path glob that fits only the group's name takes no module" \
  "$(run --only 'tests/mali_deqp_g*.rs' | tail -n 1)" '0 groups, 0 tests files, 1 failed'
same "run: --include-ignored on a module" "$(run --include-ignored --only mali_deqp_beta.rs | head -n 1)" \
  'cargo test --features x --test mali_deqp_grp -- mali_deqp_beta:: --include-ignored'
: >"$grp/main.rs"
same "run: a group without a header is named" "$(run --only mali_deqp_grp)" \
  "run-deqp-tests: tests/mali_deqp_grp/main.rs: no feature-set header (expected '//! cargo test <flags> --test mali_deqp_grp')
0 groups, 2 tests files, 1 failed"

if ! checks_end || [ "$failed" -ne 0 ]; then
  echo "deqp-defect-audit-selftest: $failed of $total checks failed" >&2
  exit 1
fi
echo "deqp-defect-audit-selftest: $total checks passed"
