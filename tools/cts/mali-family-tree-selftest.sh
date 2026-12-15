#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The self-test of tools/cts/mali-family-tree.py, without a board: a synthetic
# slice (refusals.tsv only), mustpass list and families file are written to a
# temporary directory. The table groups the refused cases by family in the
# families file's order and mustpass order, splits a family at --max, lists a
# case once, leaves out a case no line matches, and passes check-gles3-tree.py.
# --refusal filters; the error exits are checked. The real families file
# (mali-family-refusals.txt) is family<TAB>text on every line and classifies
# the board refusals of testdata/mali-family-tree/messages.tsv as that fixture
# says, a refusal it leaves out (ARITH_CONST's) included. Every check line
# must run (tools/selftest_checks.sh).
# gate-row: row: tools   mali-family-tree-selftest.sh (the Mali compile-refused cases by family, synthetic slices and board refusals)
# gate-row: run: selftest_row tools/cts/mali-family-tree-selftest.sh
# gate-row: reads: tools/cts/check-gles3-tree.py tools/cts/mali-family-refusals.txt
# gate-row:   tools/cts/mali-family-tree.py tools/cts/testdata/mali-family-tree/**
# gate-row:   tools/selftest_checks.sh
#
#   tools/cts/mali-family-tree-selftest.sh   prints "mali-family-tree-selftest: N checks passed"
#
# Host only, a few seconds.
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
TOOL=$HERE/mali-family-tree.py
# shellcheck source=tools/selftest_checks.sh
. "$HERE/../selftest_checks.sh"
n=0 fails=0
ok() { n=$((n + 1)); echo "  ok    $1"; }
bad() { n=$((n + 1)); fails=$((fails + 1)); echo "  FAIL  $1"; }
check() { checks_ran; if "${@:2}"; then ok "$1"; else bad "$1"; fi; }

tmp=$(mktemp -d "${TMPDIR:-/tmp}/mali-family-tree.XXXXXX") || exit 1
trap 'rm -rf "$tmp"' EXIT
mkdir "$tmp/a" "$tmp/b"
printf 'c.one\nc.two\nc.three\nc.four\nc.five\nc.six\nc.seven\n' > "$tmp/mp.txt"
printf 'fam1\ttext of the first\nfam1\talso the first\nfam2\ttext of the second\n' > "$tmp/fam.txt"
printf 'case\trefusal\nc.six\tMali(x: text of the second is not lowered)\nc.two\tMali(x: also the first)\nc.one\tMali(x: text of the first)\nc.five\tMali(x: an unlisted text)\n' > "$tmp/a/refusals.tsv"
printf 'case\trefusal\nc.one\tMali(x: text of the first)\nc.four\tMali(x: text of the first)\nc.seven\tMali(x: text of the first)\n' > "$tmp/b/refusals.tsv"

python3 -I "$TOOL" --mustpass "$tmp/mp.txt" --families "$tmp/fam.txt" --max 2 "$tmp/a" "$tmp/b" > "$tmp/t.txt" 2> "$tmp/err.txt"
check "the table is built (exit 0, no stderr)" test $? -eq 0 -a ! -s "$tmp/err.txt"
check "fam1 fills two rows of at most 2, in mustpass order" \
  test "$(grep -c '^c.one,c.two$\|^c.four,c.seven$' "$tmp/t.txt")" -eq 2
check "fam2 follows in row 3" test "$(grep -c '^c.six$' "$tmp/t.txt")" -eq 1
check "the unlisted case is left out" test "$(grep -c 'c.five' "$tmp/t.txt")" -eq 0
check "a case in two slices is listed once" test "$(grep -o 'c.one' "$tmp/t.txt" | wc -l)" -eq 1
check "the header names the rows of each family" \
  test "$(grep -c '^# fam1: T6RF001-T6RF002, 4 case(s)$\|^# fam2: T6RF003-T6RF003, 1 case(s)$' "$tmp/t.txt")" -eq 2
python3 -I "$HERE/check-gles3-tree.py" --mustpass "$tmp/mp.txt" --max 2 "$tmp/t.txt" > "$tmp/chk.txt" 2>&1
grep -q ' 5 matched once, 2 not matched, 0 matched more than once, 0 empty' "$tmp/chk.txt" || cat "$tmp/chk.txt"
check "check-gles3-tree.py counts the 5 cases once" \
  grep -q ' 5 matched once, 2 not matched, 0 matched more than once, 0 empty' "$tmp/chk.txt"

python3 -I "$TOOL" --mustpass "$tmp/mp.txt" --families "$tmp/fam.txt" --refusal 'second' "$tmp/a" "$tmp/b" > "$tmp/f.txt"
check "--refusal keeps the cases of that text only" \
  test "$(grep -vc '^#' "$tmp/f.txt")" -eq 1 -a "$(grep -c '^c.six$' "$tmp/f.txt")" -eq 1
python3 -I "$TOOL" --mustpass "$tmp/mp.txt" --families "$tmp/fam.txt" --refusal 'second' --refusal 'also' "$tmp/a" "$tmp/b" > "$tmp/g.txt"
check "--refusal repeats: two texts keep both families" test "$(grep -c '^# image ' "$tmp/g.txt")" -eq 2

# iMX95 slice: its own name, rows.tsv with a hang row, no kmsg/; and a hung row's
# slice with no refusals.tsv at all (a note on stderr, no refusal counted).
im=$tmp/2026-12-01-imx95-gles2-S1-e63ab28e; hg=$tmp/2026-12-01-imx95-gles2-S2-e63ab28e
mkdir "$im" "$hg"
cp "$tmp/b/refusals.tsv" "$im/refusals.tsv"
printf 'row\tlabel\tcases\tstatus\tseconds\tkmsg\tresets\tssh_after\tboot_same\texit_line\n1\tT6S1R01\t3\tdone\t9\t0\t0\tyes\tyes\t-\n2\tT6S1R02\t2\thang\t360\t0\t0\tyes\tyes\tverdin_imx95: WDOG3 feeding stopped\n' > "$im/rows.tsv"
python3 -I "$TOOL" --mustpass "$tmp/mp.txt" --families "$tmp/fam.txt" "$im" "$hg" > "$tmp/i.txt" 2> "$tmp/ierr.txt"
check "iMX95 slice (rows.tsv, no kmsg/) builds a table; the slice without refusals.tsv is noted" \
  test $? -eq 0 -a "$(grep -c 'no refusals.tsv' "$tmp/ierr.txt")" -eq 1 -a "$(grep -c '^# image T6RF001: 3$' "$tmp/i.txt")" -eq 1

python3 -I "$TOOL" --mustpass "$tmp/mp.txt" --families "$tmp/fam.txt" "$tmp/nonesuch" > /dev/null 2>&1
check "a slice that cannot be read exits 2" test $? -eq 2
python3 -I "$TOOL" --mustpass "$tmp/mp.txt" --families "$tmp/fam.txt" > /dev/null 2>&1
check "no slice exits 2" test $? -eq 2
python3 -I "$TOOL" --mustpass "$tmp/mp.txt" --families "$tmp/fam.txt" --max 0 "$tmp/a" > /dev/null 2>&1
check "--max 0 exits 2" test $? -eq 2
head -2 "$tmp/mp.txt" > "$tmp/short.txt"
python3 -I "$TOOL" --mustpass "$tmp/short.txt" --families "$tmp/fam.txt" "$tmp/a" > /dev/null 2>&1
check "a refused case outside the mustpass list exits 1" test $? -eq 1
printf 'fam1 no tab\n' > "$tmp/badfam.txt"
python3 -I "$TOOL" --mustpass "$tmp/mp.txt" --families "$tmp/badfam.txt" "$tmp/a" > /dev/null 2>&1
check "a families line without a tab exits 2" test $? -eq 2

check "every real families line is family<TAB>text" \
  test "$(grep -v '^#' "$HERE/mali-family-refusals.txt" | grep -vcP '^[a-z]+\t[^\t]+$')" -eq 0

# The real families file on board refusals: one slice of the fixture's
# refusals, the fixture's cases as the mustpass list, one case per row, so
# each row's family (the header's ranges) is its case's.
FX=$HERE/testdata/mali-family-tree/messages.tsv
mkdir "$tmp/fx"
{ printf 'case\trefusal\n'; grep -v '^#' "$FX" | cut -f1,2; } > "$tmp/fx/refusals.tsv"
grep -v '^#' "$FX" | cut -f1 > "$tmp/fx-mp.txt"
python3 -I "$TOOL" --mustpass "$tmp/fx-mp.txt" --max 1 "$tmp/fx" > "$tmp/fx-t.txt"
check "the real families file builds a table of the fixture's refusals" test $? -eq 0
awk '
  /^# [a-z]+: T6RF[0-9]+-T6RF[0-9]+,/ { f = $2; sub(/:$/, "", f); split($3, r, "-"); sub(/,$/, "", r[2])
                                        for (i = substr(r[1], 5) + 0; i <= substr(r[2], 5) + 0; i++) fam[i] = f; next }
  /^# image T6RF/ { row = substr($3, 5) + 0; next }
  /^#/ { next }
  { print $0 "\t" fam[row] }
' "$tmp/fx-t.txt" > "$tmp/fx-got.tsv"
fx_bad=$(grep -v '^#' "$FX" | while IFS=$'\t' read -r c _ want; do
  got=$(awk -F'\t' -v c="$c" '$1 == c { print $2 }' "$tmp/fx-got.tsv")
  [ "${got:--}" = "$want" ] || echo "    $c: ${got:--}, want $want"
done)
[ -z "$fx_bad" ] || printf '%s\n' "$fx_bad"
check "each board refusal of the fixture gets its family (- for one left out)" test -z "$fx_bad"

checks_end || fails=$((fails + 1))
if [ "$fails" -eq 0 ]; then echo "mali-family-tree-selftest: $n checks passed"; else echo "mali-family-tree-selftest: $fails of $n checks FAILED"; exit 1; fi
