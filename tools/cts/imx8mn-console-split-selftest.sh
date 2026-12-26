#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
#   sh tools/cts/imx8mn-console-split-selftest.sh
#
# Host-only check of tools/cts/imx8mn-console-split.py on synthetic consoles
# with U-Boot noise between boots.
#
# gate-row: row: tools   imx8mn-console-split self-test
# gate-row: run: sh tools/cts/imx8mn-console-split-selftest.sh
set -u
HERE=$(dirname "$0")
TOOL=$HERE/imx8mn-console-split.py
D=$(mktemp -d "${TMPDIR:-.}/imx8mn-split.XXXXXX") || exit 2
trap 'rm -rf "$D"' EXIT
fail=0
ok()  { printf '  ok    %s\n' "$1"; }
bad() { printf '  FAIL  %s\n' "$1"; fail=$((fail + 1)); }

noise() { printf 'I: sample done (0): resetting the SoC\r\n\r\nU-Boot SPL 2024.04\r\nU-Boot 2024.04\r\nautoboot\r\n## Executing script at 50000000\r\nboot.scr: selector %s\r\n' "$1"; }
entry() {  # entry SEL [nosummary]
    printf 'sample: build tree=abc table=def\r\nI: deqp: selector %s\r\ncase line %s\r\n' "$1" "$1"
    [ "${2:-}" = nosummary ] || printf 'deqp: summary: pass=1 fail=0\r\n'
    printf 'I: sample done (0): resetting the SoC\r\n'
}
{ printf 'power on noise\r\n'; for s in 0 1 2; do entry $s; noise $((s + 1)); done; } > "$D/c1"
out=$(python3 "$TOOL" --count 3 "$D/c1" "$D/o1"); rc=$?
[ $rc = 0 ] && [ "$(printf '%s\n' "$out" | grep -c ': ok, 5 lines')" = 3 ] && ok 'three entries split, rc 0' || bad "split rc=$rc: $out"
want=$(printf 'sample: build tree=abc table=def\nI: deqp: selector 1\ncase line 1\ndeqp: summary: pass=1 fail=0\nI: sample done (0): resetting the SoC')
[ "$(cat "$D/o1/e01.console.txt")" = "$want" ] && ok 'e01 is its part only, no U-Boot noise, no CR' || bad 'e01 differs'
! grep -q 'U-Boot' "$D"/o1/*.txt && ok 'no noise in any file' || bad 'noise leaked'

{ entry 0; noise 1; entry 2; } > "$D/c2"
python3 "$TOOL" --count 3 "$D/c2" "$D/o2" > /dev/null 2> "$D/err"; rc=$?
[ $rc = 1 ] && grep -q 'entry 01: missing' "$D/err" && [ -f "$D/o2/e00.console.txt" ] && [ ! -e "$D/o2/e01.console.txt" ] \
    && ok 'missing entry reported, not made up' || bad "missing rc=$rc"

{ entry 0; noise 1; entry 1 nosummary; noise 2; printf 'sample: build tree=abc\r\nI: deqp: selector 2\r\ncase\r\n'; } > "$D/c3"
python3 "$TOOL" --count 3 "$D/c3" "$D/o3" > /dev/null 2> "$D/err"; rc=$?
[ $rc = 1 ] && grep -q 'entry 01: cut short' "$D/err" && grep -q 'entry 02: cut short' "$D/err" && [ ! -e "$D/o3/e01.console.txt" ] \
    && ok 'cut-short entries (one with sample done, one at EOF) reported' || bad "cut short rc=$rc"

{ entry 0; noise 1; entry 1 nosummary; noise 1; entry 1; noise 2; entry 2; } > "$D/c4"
out=$(python3 "$TOOL" --count 3 "$D/c4" "$D/o4"); rc=$?
[ $rc = 0 ] && grep -q 'entry 01: ran 2 times' <<< "$out" && grep -q 'summary' "$D/o4/e01.console.txt" \
    && ok 'entry run twice keeps the complete run' || bad "twice rc=$rc: $out"

printf '# c\n\nx\ny\n' > "$D/t"; { entry 0; entry 1; } > "$D/c5"
python3 "$TOOL" --table "$D/t" "$D/c5" "$D/o5" > /dev/null && ok '--table counts non-comment lines' || bad '--table'
{ entry 0; entry 5; } > "$D/c6"
python3 "$TOOL" --count 2 "$D/c6" "$D/o6" > /dev/null 2> "$D/err"; rc=$?
[ $rc = 1 ] && grep -q 'selector 5' "$D/err" && ok 'selector beyond the table reported' || bad "range rc=$rc"

[ $fail = 0 ] && echo 'imx8mn-console-split selftest: all passed' || { echo "imx8mn-console-split selftest: $fail failed"; exit 1; }
