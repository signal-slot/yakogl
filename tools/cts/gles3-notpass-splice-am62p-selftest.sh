#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-reads: tools/cts/am62p-gles3-merge.py tools/cts/am62p-gles3-tree.txt
# gate-reads: tools/cts/check-gles3-tree.py tools/cts/gles3-notpass.py
# gate-reads: tools/cts/testdata/gles3-notpass-splice-am62p/**
#
#   tools/cts/gles3-notpass-splice-am62p-selftest.sh
#
# Host-only checks of gles3-notpass.py --splice joining the seven not-pass
# slice TSVs of one AM62P build (rows 0-5, 6-10, 11-15, 16-21, 22-30, 31-38,
# 39-48) into one table. The slices are synthetic, under
# tools/cts/testdata/gles3-notpass-splice-am62p/, with real mustpass case
# names (two per slice, listed in that directory's mustpass.txt) and the
# real tools/cts/am62p-gles3-tree.txt (49 rows). Checked:
#   1. one '# rows 0-48: build <sha8>, run <date>' line, one sha8;
#   2. a slice of a different build is refused;
#   3. overlapping rows and a missing row range are refused;
#   4. a NoResult line is kept and reported on stderr;
#   5. the output is sorted in mustpass order and deterministic (slice order
#      on the command line does not matter).
set -u

HERE=$(cd "$(dirname "$0")" && pwd)
TOOL=$HERE/gles3-notpass.py
D=$HERE/testdata/gles3-notpass-splice-am62p
fail=0
pass=0
ok()  { printf '  ok    %s\n' "$1"; pass=$((pass + 1)); }
bad() { printf '  FAIL  %s\n' "$1"; fail=$((fail + 1)); }

WORK=$(mktemp -d "${TMPDIR:-/tmp}/splice-am62p.XXXXXX") || exit 2
trap 'rm -rf "$WORK"' EXIT

splice() {  # splice OUT ERR slice...  (extra tool arguments in $EXTRA)
  local out=$1 err=$2; shift 2
  python3 "$TOOL" --splice "$D/old.tsv" --mustpass "$D/mustpass.txt" \
    --date 2026-12-06 ${EXTRA:-} -o "$out" "$@" 2>"$err" </dev/null
}
S=$D/slices
ALL=("$S"/notpass-rows0-5.tsv "$S"/notpass-rows6-10.tsv "$S"/notpass-rows11-15.tsv
     "$S"/notpass-rows16-21.tsv "$S"/notpass-rows22-30.tsv "$S"/notpass-rows31-38.tsv
     "$S"/notpass-rows39-48.tsv)

# 1. the header
if splice "$WORK/a.tsv" "$WORK/a.err" "${ALL[@]}"; then ok "seven slices splice"
else bad "seven slices splice: $(cat "$WORK/a.err")"; fi
n=$(grep -c '^# rows ' "$WORK/a.tsv")
[ "$n" = 1 ] && ok "one '# rows' line" || bad "'# rows' lines: $n"
grep -qx '# rows 0-48: build 78a736df, run 2026-12-06' "$WORK/a.tsv" \
  && ok "it names rows 0-48 and the one sha8" || bad "header: $(grep '^# rows' "$WORK/a.tsv")"
grep -q 'build 1111aaaa' "$WORK/a.tsv" && bad "OLD's build survived" || ok "OLD's build is gone"
grep -q '^Fail.*old$' "$WORK/a.tsv" && bad "an OLD line survived" || ok "every OLD line was replaced"
# the same with --rows given, equal to the slices'
EXTRA="--rows 0-48" splice "$WORK/r.tsv" "$WORK/r.err" "${ALL[@]}" && cmp -s "$WORK/a.tsv" "$WORK/r.tsv" \
  && ok "--rows 0-48 gives the same table" || bad "--rows 0-48: $(cat "$WORK/r.err")"
# without --date the slices' own dates are joined into the one line
python3 "$TOOL" --splice "$D/old.tsv" --mustpass "$D/mustpass.txt" "${ALL[@]}" 2>/dev/null </dev/null \
  | grep -qx '# rows 0-48: build 78a736df, run 2026-12-03/04/05/06' \
  && ok "no --date: the slices' dates are joined" || bad "dates of the slices not joined"

# 2. a different sha
if splice "$WORK/s.tsv" "$WORK/s.err" "$S"/notpass-rows0-5.tsv "$S"/notpass-rows6-10.tsv \
     "$D/bad/other-sha-rows11-15.tsv" "$S"/notpass-rows16-21.tsv "$S"/notpass-rows22-30.tsv \
     "$S"/notpass-rows31-38.tsv "$S"/notpass-rows39-48.tsv; then bad "a slice of another sha was accepted"
elif grep -q 'different commits' "$WORK/s.err" && grep -q 'deadbeef' "$WORK/s.err" \
     && grep -q '78a736df' "$WORK/s.err"; then ok "a slice of another sha is refused, naming both"
else bad "other sha: wrong message: $(cat "$WORK/s.err")"; fi
[ ! -s "$WORK/s.tsv" ] && ok "nothing written for it" || bad "output written for another sha"

# 3. overlap and a gap
if splice "$WORK/o.tsv" "$WORK/o.err" "$S"/notpass-rows0-5.tsv "$S"/notpass-rows6-10.tsv \
     "$S"/notpass-rows11-15.tsv "$D/bad/overlap-rows15-21.tsv" "$S"/notpass-rows22-30.tsv \
     "$S"/notpass-rows31-38.tsv "$S"/notpass-rows39-48.tsv; then bad "overlapping rows were accepted"
elif grep -q 'overlap: row 15 ' "$WORK/o.err"; then ok "overlapping rows are refused, naming row 15"
else bad "overlap: wrong message: $(cat "$WORK/o.err")"; fi
if EXTRA="--rows 0-48" splice "$WORK/m.tsv" "$WORK/m.err" "${ALL[@]:0:3}" "${ALL[@]:4}"; then
  bad "a missing range was accepted"
elif grep -q 'missing \[16, 17, 18, 19, 20, 21\]' "$WORK/m.err"; then ok "a missing range 16-21 is refused with --rows 0-48"
else bad "missing: wrong message: $(cat "$WORK/m.err")"; fi
if splice "$WORK/e.tsv" "$WORK/e.err" "${ALL[@]:0:3}" "${ALL[@]:4}"; then
  grep -qx '# rows 0-15: build 78a736df, run 2026-12-06' "$WORK/e.tsv" \
    && grep -qx '# rows 22-48: build 78a736df, run 2026-12-06' "$WORK/e.tsv" \
    && ok "without --rows a gap shows in the header (rows 0-15, 22-48), not as 0-48" \
    || bad "gap header: $(grep '^# rows' "$WORK/e.tsv")"
else bad "a gap without --rows: $(cat "$WORK/e.err")"; fi

# 4. NoResult
grep -c '^NoResult	' "$WORK/a.tsv" | grep -qx 1 && ok "the NoResult line is in the table" || bad "NoResult line missing"
grep -q '1 NoResult case(s)' "$WORK/a.err" && ok "the NoResult count is reported on stderr" \
  || bad "NoResult not reported: $(cat "$WORK/a.err")"
grep -q 'NoResult' "$WORK/m.err" && bad "NoResult reported when there is none"; true

# 5. sorted and deterministic
python3 - "$D/mustpass.txt" "$WORK/a.tsv" <<'P' && ok "the lines follow mustpass order" || bad "lines are not in mustpass order"
import sys
order = [l.strip() for l in open(sys.argv[1]) if l.strip() and not l.startswith("#")]
got = [l.split("\t")[1] for l in open(sys.argv[2]) if l.strip() and not l.startswith("#")]
sys.exit(0 if got and got == sorted(got, key=order.index) else 1)
P
rev=()
for ((i = ${#ALL[@]} - 1; i >= 0; i--)); do rev+=("${ALL[i]}"); done
splice "$WORK/b.tsv" "$WORK/b.err" "${rev[@]}" && cmp -s "$WORK/a.tsv" "$WORK/b.tsv" \
  && ok "reversed slice order gives the same bytes" || bad "slice order changes the table"
splice "$WORK/c.tsv" "$WORK/c.err" "${ALL[@]}" && cmp -s "$WORK/a.tsv" "$WORK/c.tsv" \
  && ok "a second run gives the same bytes" || bad "two runs differ"
# splicing the result over itself with the same slices is a fixed point
python3 "$TOOL" --splice "$WORK/a.tsv" --mustpass "$D/mustpass.txt" --date 2026-12-06 -o "$WORK/d.tsv" \
  "${ALL[@]}" 2>/dev/null </dev/null && cmp -s "$WORK/a.tsv" "$WORK/d.tsv" \
  && ok "splicing the table with its own slices is byte-identical" || bad "second splice changed the table"

printf '%d ok, %d failed\n' "$pass" "$fail"
[ "$fail" = 0 ]
