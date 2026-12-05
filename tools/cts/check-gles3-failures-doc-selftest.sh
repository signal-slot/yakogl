#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# Selftest of check-gles3-failures-doc.py: a passing doc, a wrong count, a
# missing family, a family with no rows, an absent section (exit 2), and
# today's docs/es3-cts-failures.md (exit 0: its AM62P family table, added in
# c35b3702, agrees with the triage). --write: a wrong count, a wrong total
# and a row of a family with no rows are brought to the triage and nothing
# else changes; a family with no table row stays an error. --pi4: the same
# checks on the '## Pi 4 (V3D) failures by cause family' section (a Pi 4 table
# does not satisfy the AM62P check and the reverse), and today's Pi 4 table.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
chk="$here/check-gles3-failures-doc.py"
tmp=$(mktemp -d "${TMPDIR:-/tmp}/check-gles3-failures-doc.XXXXXX")
trap 'rm -rf "$tmp"' EXIT
fail() { echo "check-gles3-failures-doc-selftest: FAIL: $*" >&2; exit 1; }

printf 'Fail\tdEQP-GLES3.a.1\tm\tFAM-a\nFail\tdEQP-GLES3.a.2\tm\tFAM-a\nFail\tdEQP-GLES3.b.1\tm\n' >"$tmp/np.tsv"
printf 'FAM-b\tdEQP-GLES3.b.*\n' >"$tmp/fam.txt"

# mk NAME ROWS
mk() {
  { printf '## Other\n\ntext\n\n## AM62P failures by cause family\n\n'
    printf '| Family | Count | Sites | Issue |\n|---|---:|---|---|\n%s\n\n## Next\n' "$2"; } >"$tmp/$1.md"
}
A='| `FAM-a` | 2 | `src/x.rs:1` | #1 |'
B='| FAM-b | 1 | `src/y.rs:2` | #2 |'
mk pass "$A
$B"
mk count "| FAM-a | 3 | \`src/x.rs:1\` | #1 |
$B"
mk missing "$A"
mk extra "$A
$B
| FAM-c | 1 | s | #3 |"
mk nosite "$A
| FAM-b | 1 | src/y.rs | #2 |"
mk noissue "$A
| FAM-b | 1 | \`src/y.rs:2\` | see text |"
printf '## Other\n' >"$tmp/absent.md"

# run NAME WANT_EXIT WANT_TEXT
run() {
  rc=0
  python3 -I "$chk" "$tmp/$1.md" "$tmp/np.tsv" "$tmp/fam.txt" >"$tmp/out" 2>&1 || rc=$?
  [ "$rc" = "$2" ] || { cat "$tmp/out" >&2; fail "$1: exit $rc, want $2"; }
  grep -q "$3" "$tmp/out" || { cat "$tmp/out" >&2; fail "$1: output lacks '$3'"; }
}
run pass 0 "ok, 2 families, 3 rows"
run count 1 "table says 3, triage counts 2"
run missing 1 "family 'FAM-b' (1 rows) is missing"
run extra 1 "'FAM-c' names a family with no rows"
run nosite 1 "has no file:line site"
run noissue 1 "has no #NNN"
run absent 2 "section '## AM62P failures by cause family' is absent"

grep -q -- "--write" "$tmp/out" && fail "absent: the hint names --write for a table that is absent"
run count 1 "check-gles3-failures-doc.py --write"

# --write: counts, total and rows of families with no rows; the rest byte for byte
mk fix "| FAM-a | 3 | \`src/x.rs:1\` | #1 |
$B
| FAM-c | 1 | \`src/z.rs:3\` | #3 |
| total | 1,234 | | |"
mk fixed "| FAM-a | 2 | \`src/x.rs:1\` | #1 |
$B
| total | 3 | | |"
rc=0
python3 -I "$chk" --write "$tmp/fix.md" "$tmp/np.tsv" "$tmp/fam.txt" >"$tmp/out" 2>&1 || rc=$?
[ "$rc" = 0 ] || { cat "$tmp/out" >&2; fail "--write: exit $rc"; }
grep -q -- "--write: 2 count(s) changed, 1 row(s) of families with no rows removed" "$tmp/out" ||
  { cat "$tmp/out" >&2; fail "--write: what it changed"; }
cmp -s "$tmp/fix.md" "$tmp/fixed.md" || { diff "$tmp/fix.md" "$tmp/fixed.md" >&2; fail "--write: the table it left"; }
# a table that agrees is not rewritten
cp "$tmp/pass.md" "$tmp/same.md"
python3 -I "$chk" --write "$tmp/same.md" "$tmp/np.tsv" "$tmp/fam.txt" >"$tmp/out" 2>&1 || fail "--write on a passing doc"
cmp -s "$tmp/same.md" "$tmp/pass.md" || fail "--write changed a table that agreed"
grep -q -- "--write: 0 count(s) changed, 0 row(s)" "$tmp/out" || fail "--write on a passing doc: its line"
# a family with rows and no table row: --write cannot write its prose
cp "$tmp/missing.md" "$tmp/miss2.md"
rc=0
python3 -I "$chk" --write "$tmp/miss2.md" "$tmp/np.tsv" "$tmp/fam.txt" >"$tmp/out" 2>&1 || rc=$?
[ "$rc" = 1 ] && grep -q "family 'FAM-b' (1 rows) is missing" "$tmp/out" ||
  { cat "$tmp/out" >&2; fail "--write: a missing family stays an error (exit $rc)"; }

rc=0
python3 -I "$chk" "$here/../../docs/es3-cts-failures.md" "$here/../../docs/es3/am62p-gles3-notpass.tsv" \
  "$here/am62p-gles3-families.txt" >"$tmp/out" 2>&1 || rc=$?
if [ "$rc" != 0 ] || ! grep -q "^check-gles3-failures-doc: ok, " "$tmp/out"; then
  cat "$tmp/out" >&2; fail "current doc: exit $rc"
fi
# --pi4: the Pi 4 section, with its own heading
{ printf '## Pi 4 (V3D) failures by cause family\n\n| Family | Count | Sites | Issue |\n|---|---:|---|---|\n%s\n%s\n\n## Next\n' "$A" "$B"; } >"$tmp/pi4.md"
rc=0
python3 -I "$chk" --pi4 "$tmp/pi4.md" "$tmp/np.tsv" "$tmp/fam.txt" >"$tmp/out" 2>&1 || rc=$?
[ "$rc" = 0 ] && grep -q "ok, 2 families, 3 rows" "$tmp/out" || { cat "$tmp/out" >&2; fail "--pi4: passing doc (exit $rc)"; }
sed 's/| 2 |/| 5 |/' "$tmp/pi4.md" >"$tmp/pi4bad.md"
rc=0
python3 -I "$chk" --pi4 "$tmp/pi4bad.md" "$tmp/np.tsv" "$tmp/fam.txt" >"$tmp/out" 2>&1 || rc=$?
[ "$rc" = 1 ] && grep -q "table says 5, triage counts 2" "$tmp/out" || { cat "$tmp/out" >&2; fail "--pi4: wrong count (exit $rc)"; }
# the AM62P heading is absent from a Pi 4-only doc, and the Pi 4 heading from an AM62P-only doc
rc=0
python3 -I "$chk" "$tmp/pi4.md" "$tmp/np.tsv" "$tmp/fam.txt" >"$tmp/out" 2>&1 || rc=$?
[ "$rc" = 2 ] && grep -q "section '## AM62P failures by cause family' is absent" "$tmp/out" || { cat "$tmp/out" >&2; fail "--pi4: AM62P check on a Pi 4 doc (exit $rc)"; }
rc=0
python3 -I "$chk" --pi4 "$tmp/pass.md" "$tmp/np.tsv" "$tmp/fam.txt" >"$tmp/out" 2>&1 || rc=$?
[ "$rc" = 2 ] && grep -q "section '## Pi 4 (V3D) failures by cause family' is absent" "$tmp/out" || { cat "$tmp/out" >&2; fail "--pi4: Pi 4 check on an AM62P doc (exit $rc)"; }
# --pi4 --write
sed 's/| 2 |/| 9 |/' "$tmp/pi4.md" >"$tmp/pi4w.md"
python3 -I "$chk" --write --pi4 "$tmp/pi4w.md" "$tmp/np.tsv" "$tmp/fam.txt" >"$tmp/out" 2>&1 || { cat "$tmp/out" >&2; fail "--pi4 --write"; }
cmp -s "$tmp/pi4w.md" "$tmp/pi4.md" || fail "--pi4 --write: the table it left"
# today's Pi 4 table agrees with the triage
rc=0
python3 -I "$chk" --pi4 "$here/../../docs/es3-cts-failures.md" "$here/../../docs/es3/pi4-gles3-notpass.tsv" \
  "$here/pi4-gles3-families.txt" >"$tmp/out" 2>&1 || rc=$?
if [ "$rc" != 0 ] || ! grep -q "^check-gles3-failures-doc: ok, " "$tmp/out"; then
  cat "$tmp/out" >&2; fail "current doc, Pi 4 table: exit $rc"
fi
# no arguments: the defaults run and print a verdict (0, 1 or 2, never a crash)
rc=0
python3 -I "$chk" >"$tmp/out" 2>&1 || rc=$?
[ "$rc" -le 2 ] && [ -s "$tmp/out" ] || { cat "$tmp/out" >&2; fail "defaults: exit $rc"; }
echo "check-gles3-failures-doc-selftest: ok"
