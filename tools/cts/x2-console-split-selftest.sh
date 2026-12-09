#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-row: row: tools   x2-console-split self-test
# gate-row: run: sh tools/cts/x2-console-split-selftest.sh
#
#   sh tools/cts/x2-console-split-selftest.sh
#
# Host-only check of tools/cts/x2-console-split.py on a small synthetic
# capture of three entries: a good split (each console.txt is its segment,
# stamped, CRs gone; meta.txt untouched), a selector mismatch refused and a
# missing jump line refused (nothing written either time).
#
# gate-row: row: tools   x2-console-split self-test
# gate-row: run: sh tools/cts/x2-console-split-selftest.sh
set -u
HERE=$(dirname "$0")
TOOL=$HERE/x2-console-split.py
D=$(mktemp -d "${TMPDIR:-.}/x2-split.XXXXXX") || exit 2
trap 'rm -rf "$D"' EXIT
fail=0
ok()  { printf '  ok    %s\n' "$1"; }
bad() { printf '  FAIL  %s\n' "$1"; fail=$((fail + 1)); }

mkrec() {  # mkrec DIR SEL...: run directories e00.. with their selectors
    local d=$1 i=0 s; shift
    for s in "$@"; do
        mkdir -p "$d/2026120900$i-e0$i"
        printf 'sel=%s\nconsole=stale\n' "$s" > "$d/2026120900$i-e0$i/meta.txt"
        echo "old $i" > "$d/2026120900$i-e0$i/console.txt"
        i=$((i + 1))
    done
}
cap() {  # cap FILE SEL...: a capture with one segment per selector
    local f=$1 s; shift; printf 'boot noise before the first jump\r\n' > "$f"
    for s in "$@"; do
        printf '[ 1.0] sysrq: Trigger a crash\r\nU-Boot text\r\nsample: build tree=x\r\ndeqp: selector %s\r\ndeqp: done: %s\r\n' "$s" "$s" >> "$f"
    done
}

mkrec "$D/r1" 0 1 2; cap "$D/c1" 0 1 2
out=$(python3 "$TOOL" --stamp 10:00:00 "$D/c1" "$D/r1"); rc=$?
[ $rc = 0 ] && [ "$(printf '%s\n' "$out" | grep -c ': ok, 5 lines')" = 3 ] && ok 'good split: 3 verdict lines, rc 0' || bad "good split rc=$rc: $out"
want=$(printf '10:00:00 [ 1.0] sysrq: Trigger a crash\n10:00:00 U-Boot text\n10:00:00 sample: build tree=x\n10:00:00 deqp: selector 1\n10:00:00 deqp: done: 1\n')
[ "$(cat "$D/r1/20261209001-e01/console.txt")" = "$want" ] && ok 'console.txt is its stamped segment' || bad 'console.txt of entry 1 differs'
grep -q 'console=stale' "$D/r1/20261209001-e01/meta.txt" && ok 'meta.txt unchanged' || bad 'meta.txt changed'

mkrec "$D/r2" 0 1 2; cap "$D/c2" 0 2 1
python3 "$TOOL" "$D/c2" "$D/r2" > /dev/null 2> "$D/err"; rc=$?
[ $rc = 1 ] && grep -q REFUSED "$D/err" && [ "$(cat "$D/r2/20261209000-e00/console.txt")" = 'old 0' ] \
    && ok 'selector mismatch refused, nothing written' || bad "selector mismatch rc=$rc"

mkrec "$D/r3" 0 1 2; cap "$D/c3" 0 1
python3 "$TOOL" "$D/c3" "$D/r3" > /dev/null 2> "$D/err"; rc=$?
[ $rc = 1 ] && grep -q '2 jump(s).*3 run' "$D/err" && [ "$(cat "$D/r3/20261209000-e00/console.txt")" = 'old 0' ] \
    && ok 'missing jump refused, nothing written' || bad "missing jump rc=$rc"

python3 "$TOOL" --help > /dev/null && ok '--help works' || bad '--help'
[ $fail = 0 ] && echo 'x2-console-split selftest: all passed' || { echo "x2-console-split selftest: $fail failed"; exit 1; }
