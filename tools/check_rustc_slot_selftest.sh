#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The compilers' memory classes: the table is whole and names the
# workspace's crates, each crate of the library takes its class, a compiler
# is measured with its linker, one above its class fails its row, and the
# compilers that wait for memory wait in flock(1).
# gate-row: row: tools   check_rustc_slot.py: the memory classes hold their compilers
# gate-row: run: tools/check_rustc_slot_selftest.sh
# gate-row: scope: local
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
  grep -qE -- "$pattern" <<<"$out" || {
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
# The classes name crates by the name the wrapper sees (--crate-name): each
# crate a class names is a package of the workspace, so a renamed crate
# cannot leave its class behind and fall to `other` unseen.
names=$(python3 -I -c '
import os, sys, tomllib
sys.path.insert(0, "tools")
import check_rustc_slot as m
root = tomllib.load(open("Cargo.toml", "rb"))
have = {root["package"]["name"].replace("-", "_")}
for d in root["workspace"]["members"]:
    have.add(tomllib.load(open(os.path.join(d, "Cargo.toml"), "rb"))["package"]["name"].replace("-", "_"))
for c in m.CLASSES:
    if c[2] != "*" and c[2] not in have:
        print("missing", c[0], c[2])
')
check "table: a class names a crate no package of the workspace has: $(printf '%s' "$names" | tr '\n' ';')" \
  test -z "$names"
# Each crate of the library takes its own class, the facade and the small
# crates `other`; a crate's unit-test binary and its library are told apart,
# and the C archive of the Mali from the other GPUs' (`archive-mali`).
classes=$(cd tools && python3 -c '
import check_rustc_slot as m
for a in (["--crate-name", "yakogl_shaderc_mali", "--test", "src/shaderc/online/mali/lib.rs"],
          ["--crate-name", "yakogl_shaderc_mali", "src/shaderc/online/mali/lib.rs"],
          ["--crate-name", "yakogl_shaderc", "--test", "src/shaderc/lib.rs"],
          ["--crate-name", "yakogl_shaderc", "src/shaderc/lib.rs"],
          ["--crate-name", "yakogl_gl", "--test", "src/gl/lib.rs"],
          ["--crate-name", "yakogl_gl", "src/gl/lib.rs"],
          ["--crate-name", "yakogl_mali", "--test", "src/mali/lib.rs"],
          ["--crate-name", "yakogl_vivante", "--test", "src/vivante/lib.rs"],
          ["--crate-name", "yakogl_pvr", "--test", "src/pvr/lib.rs"],
          ["--crate-name", "yakogl_v3d", "--test", "src/v3d/lib.rs"],
          ["--crate-name", "yakogl_pvr", "src/pvr/lib.rs"],
          ["--crate-name", "yakogl", "--test", "src/lib.rs"],
          ["--crate-name", "yakogl_core", "--test", "src/core/lib.rs"],
          ["--crate-name", "yakogl_capi", "capi/src/lib.rs"],
          ["--crate-name", "yakogl_capi", "--cfg", "feature=\"gpu-mali\"", "capi/src/lib.rs"],
          ["--crate-name", "usc_limits", "--test", "tests/usc_limits.rs"]):
    print(m.units_of(a)[3][0], end=" ")
')
expect "classes: each crate of the library and kind of compile" \
  '^shaderc-mali-unit-test shaderc-mali shaderc-unit-test shaderc gl-unit-test gl mali-unit-test vivante-unit-test pvr-unit-test v3d-unit-test other other other archive archive-mali test-crate $' \
  "$classes"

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

# Waiting: with room for one compiler, four started together run one after
# the other, and those that wait for the queue are flock(1) processes: at
# most the one that runs and the head of the queue are this program.
mkdir "$abs/q"
queued() {
  YAKOGL_CHECK_SLOTS_DIR="$abs/q" YAKOGL_CHECK_MEM_BUDGET_MB=$BOOKS YAKOGL_CHECK_RUSTC_LOG="$abs/q.log" \
    tools/check_rustc_slot.py "$abs/hold.sh" 1 1 --crate-name build_script_probe build.rs
}
if command -v flock > /dev/null; then
  pids=
  for i in 1 2 3 4; do
    queued &
    pids="$pids $!"
  done
  # Look until the two that wait behind the head of the queue are in
  # flock(1), not once after a fixed sleep: on a busy runner the wrappers
  # take longer than any fixed sleep to start and exec flock. The state
  # lasts while the first compiler runs; the deadline only bounds a broken
  # wrapper (one that never execs flock).
  deadline=$((SECONDS + 60))
  while :; do
    waiting=$(ps -eo args= | grep -F -- "$abs/hold.sh 1 1 --crate-name" | grep -v grep)
    [ "$(grep -c '^flock ' <<<"$waiting")" -ge 2 ] && break
    [ "$SECONDS" -ge "$deadline" ] && break
    sleep 0.05
  done
  check "waiting: the compilers that wait for the queue are flock(1): $(grep -c '^flock ' <<<"$waiting") of them" \
    test "$(grep -c '^flock ' <<<"$waiting")" -ge 2
  check "waiting: at most the running compiler's and the head of the queue are this program: $(grep -c 'python.*check_rustc_slot.py' <<<"$(grep -v '^flock ' <<<"$waiting")")" \
    test "$(grep -c 'python.*check_rustc_slot.py' <<<"$(grep -v '^flock ' <<<"$waiting")")" -le 2
  rcs=
  for p in $pids; do
    wait "$p"
    rcs="$rcs $?"
  done
  check "waiting: every compiler ran and ended 0 ($rcs)" test "$rcs" = " 0 0 0 0"
  check "waiting: four log lines, three of them with a wait, each started when its wrapper did" \
    awk -F'\t' '$2 > 0.5 { waited++ } $8 != 0 { bad = 1 } END { exit !(NR == 4 && waited == 3 && !bad) }' "$abs/q.log"
  overlaps=$(awk -F'\t' '{ print $1 + $2, $1 + $2 + $3 }' "$abs/q.log" | sort -n |
    awk '{ if (NR > 1 && $1 < end - 0.05) n++; end = $2 } END { print n + 0 }')
  check "waiting: the compilers ran one at a time ($overlaps runs start inside another)" test "$overlaps" -eq 0
fi

# check.sh names a compiler above its class, in the row's place and in the
# summary, and says what to do; the row passes all the same (the compile is
# right). The control row (inside its class) passes with no such line.
demo() {
  env -u YAKOGL_CHECK_JOBS -u MAKEFLAGS -u CARGO_MAKEFLAGS YAKOGL_CHECK_MEM_BUDGET_MB=999999 \
    YAKOGL_CHECK_TIMES="$abs/times.tsv" YAKOGL_DEMO_ROW="\"\$RUSTC_WRAPPER\" '$abs/hold.sh' $1 $2 --crate-name build_script_probe build.rs" \
    tools/check.sh --jobs 2 --pool-demo "$dir" 2>&1 | sed 's/\x1b\[[0-9;]*m//g'
}
out=$(demo "$half" 2)
expect "row: a compiler above its class does not fail its row" '^ok    demo    extra' "$out"
expect "row: the summary says to measure the class again" '^check\.sh: over class: a compiler used more memory than its class books \(not a failure; measure the class again' "$out"
expect "row: the compiler is named" "^  build_script_probe \(build-script, class build-script\) peaked at [0-9]+ MB, above the $BOOKS MB its class books" "$out"
check "row: every compiler's line is in the run's compilers table, after its row's number" \
  awk -F'\t' '$7 == "build_script_probe" && $1 ~ /^[0-9]+$/ { found = 1 } END { exit !found }' "$abs/times.compilers.tsv"
out=$(demo $((BOOKS * 3 / 10)) 1)
expect "control: the row of a compiler inside its class passes" '^ok    demo    extra' "$out"
check "control: the summary names no compiler above its class" bash -c '! grep -q "over class" <<<"$1"' - "$out"

checks_end || fails=$((fails + 1))
echo "check_rustc_slot_selftest: $fails failed"
[ "$fails" -eq 0 ]
