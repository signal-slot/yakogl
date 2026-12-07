#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The compilers' memory classes: the table is whole, a compiler is measured
# with its linker, and one above its class fails its row.
# gate-row: row: tools   check_rustc_slot.py: the memory classes hold their compilers
# gate-row: run: tools/check_rustc_slot_selftest.sh
# gate-row: scope: tools local
#
# Pins the compilers' memory classes (tools/check_rustc_slot.py, issue
# #25313). The table is whole: every class has a measured peak and books at
# least that, in whole units. The wrapper measures a compiler with its
# children (the linker): two children that each stay under a class but
# together go over it are seen over it. A compiler above its class is named
# on its standard error and in its log line, and tools/check.sh fails the
# row that ran it; the control, a compiler inside its class, is quiet and
# its row passes. Without this, a class that grew past its booking would
# stay in the table and the bound on the compilers at once would be wrong
# without a word.
set -u
export LC_ALL=C LANG=C LANGUAGE=C
cd "$(dirname "$0")/.." || exit 2
. tools/selftest_checks.sh
checks_sites check expect
fails=0
check() {
  checks_ran
  local label=$1
  shift
  "$@" || { echo "FAIL $label"; fails=$((fails + 1)); }
}
expect() {
  checks_ran
  local label=$1 pattern=$2 out=$3
  printf '%s\n' "$out" | grep -qE -- "$pattern" || {
    echo "FAIL $label: no line matches '$pattern'"
    printf '%s\n' "$out" | sed 's/^/    /' | tail -15
    fails=$((fails + 1))
  }
}
mkdir -p build/check
dir=$(mktemp -d build/check/slot-selftest.XXXXXX) || exit 2
trap 'rm -rf "$dir"' EXIT
abs=$PWD/$dir

# The table: each class measured, booking at least its measure, whole units.
table=$(cd tools && python3 -c '
import check_rustc_slot as m
for name, kind, crate, feature, measured, books in m.CLASSES:
    ok = measured > 0 and books >= measured and books % m.UNIT_MB == 0
    print("%s %s measured %d books %d" % ("ok" if ok else "bad", name, measured, books))
print("last", *m.CLASSES[-1][1:4])
')
check "table: a class without a measure, or booking less than it, or not whole units: $(printf '%s' "$table" | grep '^bad' | tr '\n' ';')" \
  test -z "$(printf '%s\n' "$table" | grep '^bad')"
expect "table: the last class takes any compiler" '^last \* \* \*$' "$table"

# A fake compiler classed as a build script (the smallest class) that holds
# <MB> in each of <N> children at once for a second.
BOOKS=$(cd tools && python3 -c 'import check_rustc_slot as m; print(m.class_named("build-script")[5])')
cat > "$dir/hold.sh" <<'HOLD'
#!/bin/sh
i=0
while [ "$i" -lt "$2" ]; do
  python3 -I -c 'import sys, time; b = b"x" * (int(sys.argv[1]) << 20); time.sleep(1.5)' "$1" &
  i=$((i + 1))
done
wait
HOLD
chmod +x "$dir/hold.sh"
wrapped() {
  rm -f "$abs/rustc.log"
  YAKOGL_CHECK_SLOTS_DIR="$abs" YAKOGL_CHECK_MEM_BUDGET_MB=999999 YAKOGL_CHECK_RUSTC_LOG="$abs/rustc.log" \
    tools/check_rustc_slot.py "$abs/hold.sh" "$1" "$2" --crate-name build_script_probe build.rs 2>&1
  echo "exit $?"
}
# By hand (no compilers' log): the wrapper names an over-class compiler on its standard error.
by_hand() {
  YAKOGL_CHECK_SLOTS_DIR="$abs" YAKOGL_CHECK_MEM_BUDGET_MB=999999 YAKOGL_CHECK_RUSTC_LOG= \
    tools/check_rustc_slot.py "$abs/hold.sh" "$1" "$2" --crate-name build_script_probe build.rs 2>&1
  echo "exit $?"
}
# Over: two children of 60% each, so only their sum is above the class.
half=$((BOOKS * 6 / 10))
out=$(by_hand "$half" 2)
expect "over, by hand: the wrapper names the compiler and its class" "^check_rustc_slot.py: build_script_probe \(build-script\) peaked at [0-9]+ MB, above the $BOOKS MB its class build-script books" "$out"
out=$(wrapped "$half" 2)
check "over, under check.sh: the compiler's standard error is left alone (the log names it)" \
  test -z "$(printf '%s\n' "$out" | grep 'peaked at')"
expect "over: the compiler's own status stands" '^exit 0$' "$out"
check "over: the log line carries a peak above the class (the children's sum)" \
  awk -F'\t' -v b="$BOOKS" '{ exit !($4 > b * 1024 && $9 == "build-script" && $10 == b) }' "$abs/rustc.log"
# Control: one child of 30%.
out=$(wrapped $((BOOKS * 3 / 10)) 1)
check "control: a compiler inside its class is quiet" test -z "$(printf '%s\n' "$out" | grep 'peaked at')"
check "control: its log line is inside the class" \
  awk -F'\t' -v b="$BOOKS" '{ exit !($4 <= b * 1024 && $4 > 0) }' "$abs/rustc.log"

# check.sh fails the row of a compiler above its class, and says what to do;
# the control row (inside its class) passes.
demo() {
  env -u YAKOGL_CHECK_JOBS -u MAKEFLAGS -u CARGO_MAKEFLAGS YAKOGL_CHECK_MEM_BUDGET_MB=999999 \
    YAKOGL_CHECK_TIMES="$abs/times.tsv" YAKOGL_DEMO_ROW="\"\$RUSTC_WRAPPER\" '$abs/hold.sh' $1 $2 --crate-name build_script_probe build.rs" \
    tools/check.sh --jobs 2 --pool-demo "$dir" 2>&1 | sed 's/\x1b\[[0-9;]*m//g'
}
out=$(demo "$half" 2)
expect "row: a compiler above its class fails its row" '^FAIL  demo    extra' "$out"
expect "row: the row says to measure the class again" 'a compiler used more memory than its class books; measure the class again' "$out"
expect "row: the compiler is named" "^  build_script_probe \(build-script, class build-script\) peaked at [0-9]+ MB, above the $BOOKS MB its class books" "$out"
check "row: every compiler's line is in the run's compilers table, after its row's number" \
  awk -F'\t' '$7 == "build_script_probe" && $1 ~ /^[0-9]+$/ { found = 1 } END { exit !found }' "$abs/times.compilers.tsv"
out=$(demo $((BOOKS * 3 / 10)) 1)
expect "control: the row of a compiler inside its class passes" '^ok    demo    extra' "$out"

checks_end || fails=$((fails + 1))
echo "check_rustc_slot_selftest: $fails failed"
[ "$fails" -eq 0 ]
