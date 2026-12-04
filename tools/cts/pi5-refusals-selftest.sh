#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The self-test of tools/cts/pi5-refusals.py, without a board: synthetic
# refusal records, and the check that every text of pi5-family-refusals.txt
# occurs in src/ (git grep). Host only, a second.
#
#   tools/cts/pi5-refusals-selftest.sh   prints "pi5-refusals-selftest: N checks passed"
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
TOOL=$HERE/pi5-refusals.py
FAM=$HERE/pi5-family-refusals.txt
ROOT=$(cd "$HERE/../.." && pwd)
n=0 fails=0
ok() { n=$((n + 1)); echo "  ok    $1"; }
bad() { n=$((n + 1)); fails=$((fails + 1)); echo "  FAIL  $1"; }
check() { if "${@:2}"; then ok "$1"; else bad "$1"; fi; }
tmp=$(mktemp -d "${TMPDIR:-/tmp}/pi5-refusals.XXXXXX") || exit 1
trap 'rm -rf "$tmp"' EXIT

# 1. every family text exists in src/
missing=0 lines=0
while IFS=$'\t' read -r image fam text cases; do
  case "$image" in '#'*|'') continue;; esac
  lines=$((lines + 1))
  if ! git -C "$ROOT" grep -qF -e "$text" -- src; then
    echo "        text of $image/$fam not in src/: $text"; missing=$((missing + 1))
  fi
done < "$FAM"
check "every family text occurs in src/ ($lines lines)" test "$missing" -eq 0 -a "$lines" -gt 0

P=dEQP-GLES2.functional
DS='V3D 7.1: a depth range whose Z scale is under 0.01 (it needs the no-guardband clipper packet)'
# 2. a SMALL record with exactly the expected refusals, plus the header
{ printf 'case\trefusal\n'
  for k in compare write; do for v in half_to_half one_to_one zero_to_zero; do
    printf '%s.depth_range.%s.%s\t%s\n' "$P" $k $v "$DS"; done; done; } > "$tmp/small.tsv"
python3 -I "$TOOL" SMALL="$tmp/small.tsv" > "$tmp/o1.txt"; rc=$?
check "SMALL as expected: exit 0" test $rc -eq 0
check "SMALL: 6 DepthScaleTooSmall reported expected" grep -q 'expected  DepthScaleTooSmall: 6 case' "$tmp/o1.txt"
check "SMALL: no NEW or MISSING" test "$(grep -c 'NEW\|MISSING' "$tmp/o1.txt")" -eq 0

# 3. a new text, a known text on an unexpected case, and a missing expected one
{ head -4 "$tmp/small.tsv"
  printf '%s.depth_range.write.clamp_far\t%s\n' "$P" "$DS"
  printf '%s.buffer.x\tV3D 7.1: a brand new cause\n' "$P"; } > "$tmp/s2.tsv"
python3 -I "$TOOL" SMALL="$tmp/s2.tsv" > "$tmp/o2.txt"; rc=$?
check "SMALL with changes: exit 1" test $rc -eq 1
check "unknown text is NEW" grep -q "NEW .*buffer.x.*brand new cause" "$tmp/o2.txt"
check "known text on an unexpected case is NEW" grep -q 'NEW .*write.clamp_far' "$tmp/o2.txt"
check "expected case that did not appear is MISSING" grep -q 'MISSING .*write.zero_to_zero' "$tmp/o2.txt"

# 4. D: the product log-line form and the other family; image globs
{ printf '%s.shaders.discard.basic_texture\tV3D 7.1: the table samples no texture in this build (the texture path is host-test only)\n' "$P"
  printf '%s.shaders.builtin_variable.pointcoord\tgl_FragCoord/gl_PointCoord y transform (contents 0x3) is not given on 7.1 yet\n' "$P"
  printf 'yakogl/v3d71: draw refused: gl_FragCoord/gl_PointCoord y transform (contents 0x3) is not given on 7.1 yet\n'; } > "$tmp/d.tsv"
python3 -I "$TOOL" D="$tmp/d.tsv" > "$tmp/o3.txt"; rc=$?
check "D: NoTextures and FragCoordY counted, log line has no case check" \
  test "$(grep -c 'expected  FragCoordY: 2 case\|expected  NoTextures: 1 case' "$tmp/o3.txt")" -eq 2
check "D: the 4 other discard cases and fragcoord_xyz are MISSING (exit 1)" \
  test $rc -eq 1 -a "$(grep -c MISSING "$tmp/o3.txt")" -eq 5
: > "$tmp/t.tsv"
python3 -I "$TOOL" T3="$tmp/t.tsv" > "$tmp/o4.txt"; rc=$?
check "T3 with no refusals: wildcard families are not MISSING (exit 0)" test $rc -eq 0
python3 -I "$TOOL" SMALL="$tmp/small.tsv" X >/dev/null 2>&1
check "bad argument exits 2" test $? -eq 2
python3 -I "$TOOL" SMALL="$tmp/nope.tsv" >/dev/null 2>&1
check "unreadable record exits 2" test $? -eq 2

echo "pi5-refusals-selftest: $n checks, $fails failed"
[ "$fails" -eq 0 ] && echo "pi5-refusals-selftest: $n checks passed"
exit $((fails != 0))
