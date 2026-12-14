#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# Self-test of imx8mp-gles3-sessions.py on a small synthetic table, mustpass list, Pi 4 record and board slices
# of both GC7000UL boards (Verdin 'board.sh imx8mp' lines and Armadillo-X2 'board.sh x2' lines):
# sh tools/cts/imx8mp-gles3-sessions-selftest.sh   (host only, exit 0 when every check holds)
# gate-row: row: tools   imx8mp-gles3-sessions-selftest.sh (i.MX8MP GLES3 case counts, board-second estimates and session ranges)
# gate-row: run: selftest_row tools/cts/imx8mp-gles3-sessions-selftest.sh
# gate-row: reads: tools/cts/**
set -eu
# grep_text <text> <grep argument>...: grep over <text>, given to grep as a
# here-document. Through a pipe (printf ... | grep -q), a grep that stops at
# its first match leaves printf writing to a closed pipe: "write error:
# Broken pipe" on stderr, or a false status under pipefail. POSIX sh has no
# here-string.
grep_text() {
  _grep_text=$1
  shift
  grep "$@" <<GREP_TEXT_EOF
$_grep_text
GREP_TEXT_EOF
}
here=$(cd "$(dirname "$0")" && pwd)
py="$here/imx8mp-gles3-sessions.py"
tmp=$(mktemp -d "${TMPDIR:-/tmp}/sessions-selftest.XXXXXX")
trap 'rm -rf "$tmp"' EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }

# mustpass: 4 lifetime (measured), 2 filtering.3d (assumed 22 s), 6 shaders (assumed 0.3 s), 3 ubo (assumed)
{
  for i in 1 2 3 4; do echo "dEQP-GLES3.functional.lifetime.c$i"; done
  for i in 1 2; do echo "dEQP-GLES3.functional.texture.filtering.3d.f$i"; done
  for i in 1 2 3 4 5 6; do echo "dEQP-GLES3.functional.shaders.loops.s$i"; done
  for i in 1 2 3; do echo "dEQP-GLES3.functional.ubo.u$i"; done
} > "$tmp/mustpass.txt"
{
  echo '# synthetic (15 cases)'
  echo 'dEQP-GLES3.functional.lifetime.*'
  echo 'dEQP-GLES3.functional.texture.filtering.3d.*'
  echo 'dEQP-GLES3.functional.shaders.loops.s1,dEQP-GLES3.functional.shaders.loops.s2,dEQP-GLES3.functional.shaders.loops.s3'
  echo 'dEQP-GLES3.functional.shaders.loops.s4,dEQP-GLES3.functional.shaders.loops.s5,dEQP-GLES3.functional.shaders.loops.s6'
  echo 'dEQP-GLES3.functional.ubo.*'
} > "$tmp/table.txt"
# Pi 4 record: image FO2 is row 9 of the Pi 4 table, LT the 8th image (row 16): rows 0-15 are filler
mkdir "$tmp/rec"
{
  i=0; while [ $i -lt 16 ]; do echo "dEQP-GLES3.nothing$i.*"; i=$((i + 1)); done
  echo 'dEQP-GLES3.functional.lifetime.*'
} > "$tmp/pi4.txt"
cat > "$tmp/rec/cycles.txt" <<EOF
LT sha256=00 boot0=x
   4 cases in 2000 ms, record at 2 s after boot
EOF

run() { python3 "$py" --table "$tmp/table.txt" --mustpass "$tmp/mustpass.txt" --record "$tmp/rec" \
        --pi4-table "$tmp/pi4.txt" --gles2-results /nonexistent --no-board-rates "$@"; }

run > "$tmp/out.tsv" 2> "$tmp/err.txt" || fail "the table run exited nonzero: $(cat "$tmp/err.txt")"
rows=$(grep -v '^#' "$tmp/out.tsv" | awk -F'\t' '$1 ~ /^[0-9]+$/ {n++} END {print n + 0}')
[ "$rows" = 5 ] || fail "expected 5 rows, got $rows"
row() { awk -F'\t' -v i="$1" '$1 == i' "$tmp/out.tsv"; }
field() { row "$1" | cut -f"$2"; }
# counts
[ "$(field 0 2)" = 4 ] || fail "lifetime cases: $(field 0 2)"
[ "$(field 1 2)" = 2 ] || fail "filtering.3d cases: $(field 1 2)"
[ "$(field 2 2)" = 3 ] || fail "shader row 2 cases: $(field 2 2)"
[ "$(field 3 2)" = 3 ] || fail "shader row 3 cases: $(field 3 2)"
[ "$(field 4 2)" = 3 ] || fail "ubo cases: $(field 4 2)"
total=$(grep -v '^#' "$tmp/out.tsv" | awk -F'\t' '$1 ~ /^[0-9]+$/ {s += $2} END {print s}')
[ "$total" = 15 ] || fail "case sum $total, expected 15"
# estimates: 4 x 0.5 s measured, 2 x 22 s, 3 x 0.3 s, 3 x (0.5 x 600/600)
[ "$(field 0 3)" = 2.0 ] || fail "lifetime seconds: $(field 0 3)"
[ "$(field 1 3)" = 44.0 ] || fail "filtering seconds: $(field 1 3)"
[ "$(field 2 3)" = 0.9 ] || fail "shader seconds: $(field 2 3)"
[ "$(field 4 3)" = 1.5 ] || fail "ubo seconds: $(field 4 3)"
field 0 4 | grep -q '^pi4:LT$' || fail "lifetime source: $(field 0 4)"
field 1 4 | grep -q '^assumed:' || fail "filtering source: $(field 1 4)"
# risk flag: 44 s is at risk with --window 50 --margin 0.8 (> 40 s), not with the default
[ "$(field 1 5)" = - ] || fail "default risk flag: $(field 1 5)"
run --window 50 --margin 0.8 | awk -F'\t' '$1 == 1' | cut -f5 | grep -q '^RISK$' || fail "risk flag not raised"
run --window 50 --margin 0.8 | awk -F'\t' '$1 == 0' | cut -f5 | grep -q '^-$' || fail "risk flag raised on a quick row"

# ranges: contiguous, no gap, no overlap, cover 0..4 once
check_ranges() {
  awk -F'\t' -v last="$1" 'BEGIN { next_start = 0 } $1 ~ /^[0-9]+$/ && NF == 7 && $2 ~ /^[0-9]+$/ {
        if ($2 != next_start) { print "gap or overlap at session " $1; bad = 1 }
        if ($3 < $2) { print "empty range " $1; bad = 1 }
        next_start = $3 + 1; n++ }
      END { if (next_start != last + 1) { print "does not end at " last; bad = 1 } exit bad }'
}
for n in 1 2 3 5 9; do
  run --sessions "$n" | grep -v '^#' | check_ranges 4 || fail "--sessions $n coverage"
done
run --sessions 2 | grep -v '^#' | awk -F'\t' 'NR > 1 {n++} END {exit n != 2}' || fail "--sessions 2 gave other than 2 ranges"
for b in 1 50 100000; do
  run --session-budget "$b" | grep -v '^#' | check_ranges 4 || fail "--session-budget $b coverage"
done
# a huge budget gives one range
run --session-budget 100000 | grep -v '^#' | awk -F'\t' 'NR > 1 {n++} END {exit n != 1}' || fail "a huge budget should give 1 range"

# measured GC7000UL rates: a synthetic slice with e00 (lifetime, 4 cases, 40 s) and e02 (a shader row, 3 cases,
# 30 s; its duplicate line and its e02-p0 page line are not counted); e00 has 1 failure; e04 (ubo) is unmeasured
sl="$tmp/slices/2026-11-imx8mp-gles3-9bc82915-rows00-02"
mkdir -p "$sl"
cat > "$sl/verdicts.txt" <<EOF
# synthetic
board.sh imx8mp e00 rc=0 verdict=done boot=x back_after=40s uptime=20s
board.sh imx8mp e02 rc=0 verdict=done boot=x back_after=30s uptime=20s
board.sh imx8mp e02 rc=0 verdict=done boot=x back_after=30s uptime=20s
board.sh imx8mp e02-p0 rc=0 verdict=done boot=x back_after=999s uptime=20s
EOF
printf '# index\tfilter\tbegun\tpassed\tfailed\tnotsup\tother\tnoresult\tnames\n0\tx\t4\t3\t1\t0\t0\t0\t-\n2\tx\t3\t3\t0\t0\t0\t0\t-\n' > "$sl/results.tsv"
runb() { python3 "$py" --table "$tmp/table.txt" --mustpass "$tmp/mustpass.txt" --record "$tmp/rec" \
         --pi4-table "$tmp/pi4.txt" --gles2-results /nonexistent --group-rates --board-slices "$tmp/slices/*" "$@"; }
runb > "$tmp/outb.tsv" 2> "$tmp/errb.txt" || fail "the measured run exited nonzero: $(cat "$tmp/errb.txt")"
rowb() { awk -F'\t' -v i="$1" '$1 == i' "$tmp/outb.tsv" | cut -f"$2"; }
[ "$(rowb 0 3)" = 40.0 ] || fail "measured lifetime seconds: $(rowb 0 3)"
[ "$(rowb 0 4)" = imx8mp:rows00-02 ] || fail "measured source: $(rowb 0 4)"
[ "$(rowb 2 3)" = 30.0 ] || fail "measured shader seconds: $(rowb 2 3)"
[ "$(rowb 1 3)" = 44.0 ] || fail "unmeasured filtering must stay assumed: $(rowb 1 3)"
[ "$(rowb 4 4 | cut -c1-8)" = assumed: ] || fail "unmeasured ubo source: $(rowb 4 4)"
grep -q '^# rate functional.lifetime = 10.0000 s/case (imx8mp:rows00-02' "$tmp/outb.tsv" || fail "header lacks the measured rate"
# --pages: lifetime fail fraction 1/4 x 4 cases = 1 expected fail = 1 page of 90 s; the passing rows gain nothing
runb --pages --page-seconds 90 | awk -F'\t' '$1 == 0 {print $3}' | grep -qx 130.0 || fail "--pages estimate of row 0"
runb --pages --page-seconds 90 | awk -F'\t' '$1 == 2 {print $3}' | grep -qx 30.0 || fail "--pages changed a passing row"
for n in 1 3; do
  runb --sessions "$n" | grep -v '^#' | check_ranges 4 || fail "measured --sessions $n coverage"
done
# a slice of any campaign commit: the 05769bf2-style name (full date, other hash) reads the same way; the
# different back_after figures prove these rates come from this slice (e00 44 s / 4 cases, e02 33 s / 3 cases)
sl2="$tmp/slices2/2026-11-16-imx8mp-gles3-05769bf2-rows00-02"
mkdir -p "$sl2"
cat > "$sl2/verdicts.txt" <<EOF
# synthetic
board.sh imx8mp e00 rc=0 verdict=done boot=x back_after=44s uptime=20s
board.sh imx8mp e02 rc=0 verdict=done boot=x back_after=33s uptime=20s
EOF
cp "$sl/results.tsv" "$sl2/results.tsv"
runb2() { python3 "$py" --table "$tmp/table.txt" --mustpass "$tmp/mustpass.txt" --record "$tmp/rec" \
          --pi4-table "$tmp/pi4.txt" --gles2-results /nonexistent --group-rates --board-slices "$tmp/slices2/*" "$@"; }
runb2 > "$tmp/outb2.tsv" 2> "$tmp/errb2.txt" || fail "the 05769bf2-style slice run exited nonzero: $(cat "$tmp/errb2.txt")"
rowb2() { awk -F'\t' -v i="$1" '$1 == i' "$tmp/outb2.tsv" | cut -f"$2"; }
[ "$(rowb2 0 3)" = 44.0 ] || fail "05769bf2-style measured lifetime seconds: $(rowb2 0 3)"
[ "$(rowb2 0 4)" = imx8mp:rows00-02 ] || fail "05769bf2-style source label: $(rowb2 0 4)"
[ "$(rowb2 2 3)" = 33.0 ] || fail "05769bf2-style measured shader seconds: $(rowb2 2 3)"
grep -q '^# rate functional.lifetime = 11.0000 s/case (imx8mp:rows00-02' "$tmp/outb2.tsv" || fail "header lacks the 05769bf2-style measured rate"
# mixed commits: one glob must not mix the slices of two campaign commits (imx8mp-gles3-merge.py --check mirrors this)
mkdir -p "$tmp/mixed"
cp -r "$sl" "$sl2" "$tmp/mixed/"
rc=0; python3 "$py" --table "$tmp/table.txt" --mustpass "$tmp/mustpass.txt" --record "$tmp/rec" \
     --pi4-table "$tmp/pi4.txt" --gles2-results /nonexistent --group-rates --board-slices "$tmp/mixed/*" \
     > "$tmp/mixout" 2> "$tmp/mixerr" || rc=$?
[ "$rc" = 2 ] || fail "mixed commits exited $rc, expected 2"
grep -q '9bc82915' "$tmp/mixerr" && grep -q '05769bf2' "$tmp/mixerr" || fail "mixed-commit message names no commits: $(cat "$tmp/mixerr")"
grep -q 'mixed commits\|campaign commits' "$tmp/mixerr" || fail "mixed-commit message unclear: $(cat "$tmp/mixerr")"
[ ! -s "$tmp/mixout" ] || fail "mixed commits wrote output"
# a slice directory whose name carries no commit hash is skipped with a note, not used
mkdir -p "$tmp/slices3/2026-11-imx8mp-gles3-rows00-02"
cp "$sl/verdicts.txt" "$sl/results.tsv" "$tmp/slices3/2026-11-imx8mp-gles3-rows00-02/"
python3 "$py" --table "$tmp/table.txt" --mustpass "$tmp/mustpass.txt" --record "$tmp/rec" \
         --pi4-table "$tmp/pi4.txt" --gles2-results /nonexistent --group-rates --board-slices "$tmp/slices3/*" \
         > "$tmp/skipout" 2> "$tmp/skiperr" || fail "a run with an unparseable slice name exited nonzero: $(cat "$tmp/skiperr")"
grep -q '^# note: skipped 2026-11-imx8mp-gles3-rows00-02: ' "$tmp/skipout" || fail "no skip note for the unparseable name"
[ "$(awk -F'\t' '$1 == 0 {print $3}' "$tmp/skipout")" = 2.0 ] || fail "the skipped slice still gave a measured rate"
[ "$(awk -F'\t' '$1 == 0 {print $4}' "$tmp/skipout")" = pi4:LT ] || fail "the skipped slice changed the rate source"
# Armadillo-X2 slices: 'board.sh x2 e<NN> ...' verdict lines (the crash-route kexec words; a 'lost' line with no
# back_after; a page line; an uptime that must NOT be subtracted) in a slice named with slice.py's 'x2-' form
# 2026-11-imx8mp-gles3-x2-<hex8>-rowsAA-BB: read like the Verdin slices, the rate source names the board
# ('x2:rows00-02'), and the results.tsv three-word rows ('-' in begun and noresult, as 'board.sh x2 tree'
# writes them) still give a fail fraction with begun derived from the counts
sxx="$tmp/x2/2026-11-imx8mp-gles3-x2-05769bf2-rows00-02"
mkdir -p "$sxx"
cat > "$sxx/verdicts.txt" <<EOF
# synthetic Armadillo-X2 slice
board.sh x2 e00 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent back_after=44s (kexec-dev: a development run, never a row)
board.sh x2 e00-p0 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_FAILS resets=absent back_after=999s (kexec-dev)
board.sh x2 e01 rc=5 verdict=lost boot=kexec-dev DEV boot_verdict=none result=none resets=absent
board.sh x2 e02 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent back_after=33s uptime=250s (kexec-dev)
EOF
printf '# index\tfilter\tbegun\tpassed\tfailed\tnotsup\tother\tnoresult\tnames\n0\tx\t-\t3\t1\t0\t0\t-\tdEQP-GLES3.functional.lifetime.c1\n2\tx\t-\t3\t0\t0\t0\t-\t-\n' > "$sxx/results.tsv"
runx2() { python3 "$py" --table "$tmp/table.txt" --mustpass "$tmp/mustpass.txt" --record "$tmp/rec" \
          --pi4-table "$tmp/pi4.txt" --gles2-results /nonexistent --group-rates --board-slices "$tmp/x2/*" "$@"; }
runx2 > "$tmp/outx.tsv" 2> "$tmp/errx.txt" || fail "the x2 slice run exited nonzero: $(cat "$tmp/errx.txt")"
rowx() { awk -F'\t' -v i="$1" '$1 == i' "$tmp/outx.tsv" | cut -f"$2"; }
[ -z "$(grep '^# note: skipped' "$tmp/outx.tsv")" ] || fail "the x2-named slice was skipped: $(grep '^# note: skipped' "$tmp/outx.tsv")"
[ "$(rowx 0 3)" = 44.0 ] || fail "x2 measured lifetime seconds: $(rowx 0 3)"
[ "$(rowx 0 4)" = x2:rows00-02 ] || fail "the x2 rate source names the board: $(rowx 0 4)"
[ "$(rowx 2 3)" = 33.0 ] || fail "x2 seconds use back_after, uptime not subtracted: $(rowx 2 3)"
[ "$(rowx 2 4)" = x2:rows00-02 ] || fail "the x2 shader source: $(rowx 2 4)"
[ "$(rowx 1 3)" = 44.0 ] || fail "the x2 verdict=lost entry reads as measured: $(rowx 1 3)"
rowx 1 4 | grep -q '^assumed:' || fail "the x2 verdict=lost source: $(rowx 1 4)"
grep -q '^# rate functional.lifetime = 11.0000 s/case (x2:rows00-02' "$tmp/outx.tsv" || fail "header lacks the x2 measured rate"
grep -q '^# rate functional.shaders = 11.0000 s/case (x2:rows00-02' "$tmp/outx.tsv" || fail "header lacks the x2 shader rate"
# --pages on the three-word rows: fraction 1 / (3 + 1 derived begun) over 4 cases = 1 expected fail = 1 page of 90 s
runx2 --pages --page-seconds 90 | awk -F'\t' '$1 == 0 {print $3}' | grep -qx 134.0 || fail "--pages with an x2 slice (begun derived from the counts)"
runx2 --pages --page-seconds 90 | awk -F'\t' '$1 == 2 {print $3}' | grep -qx 33.0 || fail "--pages changed a passing x2 row"
# an 'x2-' name without a commit hash is skipped with a note, like the other unparseable names
mkdir -p "$tmp/slices4/2026-11-imx8mp-gles3-x2-rows00-02"
cp "$sl/verdicts.txt" "$sl/results.tsv" "$tmp/slices4/2026-11-imx8mp-gles3-x2-rows00-02/"
python3 "$py" --table "$tmp/table.txt" --mustpass "$tmp/mustpass.txt" --record "$tmp/rec" \
         --pi4-table "$tmp/pi4.txt" --gles2-results /nonexistent --group-rates --board-slices "$tmp/slices4/*" \
         > "$tmp/skip4out" 2> "$tmp/skip4err" || fail "a run with an unparseable x2 name exited nonzero: $(cat "$tmp/skip4err")"
grep -q '^# note: skipped 2026-11-imx8mp-gles3-x2-rows00-02: ' "$tmp/skip4out" || fail "no skip note for the x2 name without a hash"
[ "$(awk -F'\t' '$1 == 0 {print $3}' "$tmp/skip4out")" = 2.0 ] || fail "the skipped x2-named slice still gave a measured rate"
# a group measured on both boards at one commit (imx8mp-gles3-merge.py --check accepts a Verdin and an X2 slice
# of one commit): the pool names the board per slice in the rate source; a single-board group keeps its one label
mkdir -p "$tmp/mixb"
cp -r "$sl2" "$tmp/mixb/"
mkdir -p "$tmp/mixb/2026-11-imx8mp-gles3-x2-05769bf2-rows03-04"
cat > "$tmp/mixb/2026-11-imx8mp-gles3-x2-05769bf2-rows03-04/verdicts.txt" <<EOF
# synthetic
board.sh x2 e03 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent back_after=12s (kexec-dev)
EOF
printf '# index\tfilter\tbegun\tpassed\tfailed\tnotsup\tother\tnoresult\tnames\n3\tx\t-\t3\t0\t0\t0\t-\t-\n' \
  > "$tmp/mixb/2026-11-imx8mp-gles3-x2-05769bf2-rows03-04/results.tsv"
python3 "$py" --table "$tmp/table.txt" --mustpass "$tmp/mustpass.txt" --record "$tmp/rec" \
         --pi4-table "$tmp/pi4.txt" --gles2-results /nonexistent --group-rates --board-slices "$tmp/mixb/*" \
         > "$tmp/mixbout" 2> "$tmp/mixberr" || fail "a Verdin + X2 slice glob exited nonzero: $(cat "$tmp/mixberr")"
[ "$(awk -F'\t' '$1 == 2 {print $3}' "$tmp/mixbout")" = 22.5 ] || fail "both-board shader seconds: $(awk -F'\t' '$1 == 2 {print $3}' "$tmp/mixbout")"
[ "$(awk -F'\t' '$1 == 2 {print $4}' "$tmp/mixbout")" = imx8mp:rows00-02+x2:rows03-04 ] || fail "the both-board rate source: $(awk -F'\t' '$1 == 2 {print $4}' "$tmp/mixbout")"
grep -q '^# rate functional.shaders = 7.5000 s/case (imx8mp:rows00-02+x2:rows03-04' "$tmp/mixbout" || fail "header lacks the both-board rate label"
[ "$(awk -F'\t' '$1 == 0 {print $4}' "$tmp/mixbout")" = imx8mp:rows00-02 ] || fail "the Verdin-only group lost its label: $(awk -F'\t' '$1 == 0 {print $4}' "$tmp/mixbout")"
# the two newer board.sh x2 forms (made-up lines, no real host): (1) a refused kexec jump, 'rc=3 verdict=refused'
# with a meta.txt of jump=refused / refused_rc / refused= and no t_reboot, back or rc_cycle: a row that did not run,
# no rate, no fail fraction, a note; (2) a return seen only over ssh ('ping n/a' in the timeline, lost= and back=1):
# an ordinary return, e00 with its back_after, e02 without one timed from its eNN.meta.txt 'ssh back 36s'
srf="$tmp/x2r/2026-11-16-imx8mp-gles3-x2-05769bf2-rows00-05"
mkdir -p "$srf"
cat > "$srf/verdicts.txt" <<EOF
# synthetic Armadillo-X2 slice: a refused jump and ping-less returns
board.sh x2 e00 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=absent back_after=40s
board.sh x2 e01 rc=3 verdict=refused boot=kexec-dev DEV boot_verdict=refused result=none resets=absent record=absent back_after=?s
board.sh x2 e02 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=absent back_after=?s
board.sh x2 e04 rc=3 verdict=refused boot=kexec-dev DEV boot_verdict=refused result=none resets=absent record=absent back_after=?s
EOF
cat > "$srf/e00.meta.txt" <<EOF
name=e00
boot=kexec-dev
t_reboot=1000
jump=ok
lost=4
timeline=jump 0s, ping n/a (no reply; a new boot_id over ssh is the return), ssh back 40s, route --crash
back=1
t_back=1040
EOF
cat > "$srf/e02.meta.txt" <<EOF
name=e02
boot=kexec-dev
jump=ok
lost=5
timeline=jump 0s, ping n/a (no reply; a new boot_id over ssh is the return), ssh back 36s, route --crash
back=1
EOF
for e in 01 04; do
  cat > "$srf/e$e.meta.txt" <<EOF
name=e$e
boot=kexec-dev
jump=refused (exit 1)
refused_rc=3
refused=kexec_zephyr refused (exit 1): made-up loader line one made-up loader line two
EOF
done
# e01's and e04's rows carry made-up failures: counted, they would give filtering.3d and ubo a fail fraction
printf '# index\tfilter\tbegun\tpassed\tfailed\tnotsup\tother\tnoresult\tnames\n0\tx\t-\t4\t0\t0\t0\t-\t-\n1\tx\t-\t0\t2\t0\t0\t-\t-\n2\tx\t-\t3\t0\t0\t0\t-\t-\n4\tx\t-\t0\t3\t0\t0\t-\t-\n' > "$srf/results.tsv"
runr() { python3 "$py" --table "$tmp/table.txt" --mustpass "$tmp/mustpass.txt" --record "$tmp/rec" \
         --pi4-table "$tmp/pi4.txt" --gles2-results /nonexistent --group-rates --board-slices "$tmp/x2r/*" "$@"; }
runr > "$tmp/outr.tsv" 2> "$tmp/errr.txt" || fail "the refused / ping n/a slice run exited nonzero: $(cat "$tmp/errr.txt")"
! grep -q 'Traceback\|ValueError' "$tmp/errr.txt" || fail "the refused / ping n/a slice raised: $(cat "$tmp/errr.txt")"
rowr() { awk -F'\t' -v i="$1" '$1 == i' "$tmp/outr.tsv" | cut -f"$2"; }
[ "$(rowr 0 3)" = 40.0 ] || fail "ping n/a return with back_after: $(rowr 0 3)"
[ "$(rowr 0 4)" = x2:rows00-05 ] || fail "ping n/a return source: $(rowr 0 4)"
[ "$(rowr 2 3)" = 36.0 ] || fail "ping n/a return without back_after, timed from ssh back: $(rowr 2 3)"
[ "$(rowr 3 3)" = 36.0 ] || fail "the shader group rate of the ping n/a return: $(rowr 3 3)"
[ "$(rowr 1 3)" = 44.0 ] || fail "the refused e01 gave a rate: $(rowr 1 3)"
rowr 1 4 | grep -q '^assumed:' || fail "the refused e01 source: $(rowr 1 4)"
rowr 4 4 | grep -q '^assumed:' || fail "the refused e04 source: $(rowr 4 4)"
grep -q '^# note: 2026-11-16-imx8mp-gles3-x2-05769bf2-rows00-05: e01 refused' "$tmp/outr.tsv" || fail "no note for the refused e01"
grep -q '^# note: .*: e04 refused' "$tmp/outr.tsv" || fail "no note for the refused e04"
! grep -q '^# note: .*: e0[02] refused' "$tmp/outr.tsv" || fail "a ping n/a return was noted as refused"
# --pages: the refused rows' failures are no fail fraction (neither pass nor crash); the passing rows gain nothing
runr --pages --page-seconds 90 > "$tmp/outrp.tsv" || fail "--pages on the refused / ping n/a slice"
[ "$(awk -F'\t' '$1 == 1 {print $3}' "$tmp/outrp.tsv")" = 44.0 ] || fail "--pages counted the refused e01's failures"
[ "$(awk -F'\t' '$1 == 4 {print $3}' "$tmp/outrp.tsv")" = 1.5 ] || fail "--pages counted the refused e04's failures"
[ "$(awk -F'\t' '$1 == 0 {print $3}' "$tmp/outrp.tsv")" = 40.0 ] || fail "--pages changed the passing ping n/a row"
# a refused line followed by a later done line of the same entry (a rerun): the done line counts
cat >> "$srf/verdicts.txt" <<EOF
board.sh x2 e01 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=absent back_after=50s
EOF
runr > "$tmp/outr2.tsv" 2> "$tmp/errr2.txt" || fail "the rerun slice exited nonzero: $(cat "$tmp/errr2.txt")"
[ "$(awk -F'\t' '$1 == 1 {print $3}' "$tmp/outr2.tsv")" = 50.0 ] || fail "the rerun after a refusal: $(awk -F'\t' '$1 == 1 {print $3}' "$tmp/outr2.tsv")"
! grep -q '^# note: .*: e01 refused' "$tmp/outr2.tsv" || fail "the rerun e01 still noted as refused"
# --rows: only the named entries are listed, with the numbers they have without --rows; ranges stay inside
run --rows 1..3 | grep -v '^#' | awk -F'\t' '$1 ~ /^[0-9]+$/ {printf "%s ", $1}' | grep -qx '1 2 3 ' || fail "--rows 1..3 lists other entries"
[ "$(run --rows 3 | awk -F'\t' '$1 ~ /^[0-9]+$/' | cut -f1-4)" = "$(row 3 | cut -f1-4)" ] || fail "--rows 3 changes entry 3's numbers"
run --rows 1..3 | grep -q '^# rows 1\.\.3 of 5 entries: 8 cases' || fail "--rows header line"
run --rows 1..3 --sessions 2 | grep -v '^#' | awk -F'\t' 'NR > 1 {if (NR == 2 && $2 != 1) bad = 1; last = $3; n++} END {exit bad || last != 3 || n != 2}' || fail "--rows 1..3 --sessions 2 ranges"
run --rows 2..4 --session-budget 100000 | grep -v '^#' | awk -F'\t' 'NR == 2 {exit !($2 == 2 && $3 == 4)}' || fail "--rows 2..4 --session-budget range"
for bad in 3..1 x 1..9 7 1..; do
  rc=0; run --rows "$bad" > "$tmp/badout" 2> "$tmp/baderr" || rc=$?
  [ "$rc" = 2 ] || fail "--rows $bad exited $rc, expected 2"
  grep -q 'bad --rows' "$tmp/baderr" || fail "--rows $bad gave no message"
  [ ! -s "$tmp/badout" ] || fail "--rows $bad wrote output"
done

# --gles2: the 29-row full tree against the GLES2 mustpass, assumed rates, GLES3 slices and Pi 4 record not used
{
  for i in 1 2 3; do echo "dEQP-GLES2.functional.color_clear.c$i"; done
  for i in 1 2 3 4; do echo "dEQP-GLES2.functional.shaders.loops.s$i"; done
  for i in 1 2; do echo "dEQP-GLES2.functional.fbo.f$i"; done
} > "$tmp/mp2.txt"
{
  echo 'dEQP-GLES2.functional.color_clear.*'
  echo 'dEQP-GLES2.functional.shaders.loops.*'
  echo 'dEQP-GLES2.functional.fbo.*'
} > "$tmp/t2.txt"
run2() { python3 "$py" --gles2 --table "$tmp/t2.txt" --mustpass "$tmp/mp2.txt" --record "$tmp/rec" \
         --pi4-table "$tmp/pi4.txt" --gles2-results /nonexistent --group-rates --board-slices "$tmp/slices/*" "$@"; }
run2 > "$tmp/o2.tsv" 2> "$tmp/e2.txt" || fail "--gles2 run failed: $(cat "$tmp/e2.txt")"
grep -q '^# i.MX8MP dEQP-GLES2 sessions: 3 entries, 9 mustpass cases' "$tmp/o2.tsv" || fail "--gles2 header"
[ "$(awk -F'\t' '$1 == 1 {print $2, $3}' "$tmp/o2.tsv")" = "4 1.2" ] || fail "--gles2 shader row: $(awk -F'\t' '$1 == 1' "$tmp/o2.tsv")"
[ "$(awk -F'\t' '$1 == 2 {print $3}' "$tmp/o2.tsv")" = 1.5 ] || fail "--gles2 fbo seconds"
awk -F'\t' '$1 ~ /^[0-9]+$/ && $4 !~ /^assumed:/ {bad = 1} END {exit bad}' "$tmp/o2.tsv" || fail "--gles2 rate not marked assumed"
run2 --sessions 2 | grep -v '^#' | check_ranges 2 || fail "--gles2 --sessions coverage"
# times in the GLES2 results file give measured rates (seconds column, per entry)
printf '# index\tfilter\tbegun\tseconds\n0\tx\t3\t30\n' > "$tmp/res2.tsv"
run2 --gles2-results "$tmp/res2.tsv" | awk -F'\t' '$1 == 0 {print $3, $4}' | grep -qx '30.0 imx8mp-gles2:res2.tsv' || fail "--gles2 times not used"
# the real 29-row table and the GLES2 mustpass plan 29 entries; --rows 0..28 is the same plan
# (the Pi 4 record's cycles.txt and the GLES2 record's results.tsv, the tool's default records, are read from
# their frozen copies in tools/cts/testdata/imx8mp-gles3-sessions/, as everywhere below)
fix="$here/testdata/imx8mp-gles3-sessions"
rec="$fix/2026-10-31-pi4-gles3-a"
g2res="$fix/2026-10-03-imx8mp-gles2-29460f96/results.tsv"
pyr() { python3 "$py" --gles2 --record "$rec" --gles2-results "$g2res" "$@"; }
pyr > "$tmp/full2.tsv" 2> "$tmp/fe.txt" || fail "real --gles2 run: $(cat "$tmp/fe.txt")"
[ "$(grep -v '^#' "$tmp/full2.tsv" | awk -F'\t' '$1 ~ /^[0-9]+$/' | wc -l)" = 29 ] || fail "--gles2 did not list 29 rows"
pyr --rows 0..28 | grep -v '^# rows' | cmp -s - "$tmp/full2.tsv" || fail "--gles2 --rows 0..28 differs from --gles2"
pyr --sessions 1 | grep -v '^#' | awk -F'\t' 'NR == 2 {exit !($2 == 0 && $3 == 28 && $4 == 29)}' || fail "--gles2 one session over 29 rows"
# --x2: the eleven remaining X2 slices (and rows14-16) over the real table, the board name x2 in every command line.
# The committed slices name two campaign commits since the first 05769bf2 X2 slice
# (2026-11-imx8mp-gles3-x2-05769bf2-rows01-13), which the default --group-rates --board-slices glob refuses; these runs read the
# 9bc82915 slices, the campaign --x2-commit defaults to, as recorded on the day the X2 listing was written: their
# verdicts.txt and results.tsv (what the measured rates come from) frozen in tools/cts/testdata/imx8mp-gles3-sessions/,
# so a slice landing in tools/cts/log does not move the budgets checked here.
x2slices="$fix/*-imx8mp-gles3-9bc82915-rows*"
# the GLES3 table and mustpass list those slices ran against, frozen too (not the live ones)
FROZEN=$here/testdata/imx8mp-gles3-e2e/tools/cts
gzip -dc "$FROZEN/gles3-mustpass.txt.gz" > "$tmp/gles3-mustpass.txt" || fail "frozen mustpass"
px3() { python3 "$py" --table "$FROZEN/imx8mp-gles3-tree.txt" --mustpass "$tmp/gles3-mustpass.txt" "$@"; }
px3 --x2 --record "$rec" --group-rates --board-slices "$x2slices" > "$tmp/x2.tsv" 2> "$tmp/x2e.txt" || fail "--x2 run: $(cat "$tmp/x2e.txt")"
for d in rows52-57 rows58-61 rows62-67 rows68-75 rows76-83 rows84-94 rows95-107 rows108-117 rows118-122 rows123-128 rows129-133 rows14-16; do
  grep -q "^2026-11-imx8mp-gles3-x2-9bc82915-$d	" "$tmp/x2.tsv" || fail "--x2 lacks slice $d"
done
[ "$(grep -vc '^#' "$tmp/x2.tsv")" = 13 ] || fail "--x2: 12 slices and a header expected"
grep -v '^#' "$tmp/x2.tsv" | awk -F'\t' 'NR > 1 && $9 !~ /tools\/board\.sh x2 tree / {bad = 1} END {exit bad}' || fail "--x2 command line lacks 'board.sh x2'"
grep -v '^#' "$tmp/x2.tsv" | awk -F'\t' 'NR > 1 {c += $4; if ($7 % 300 || $7 <= $5) bad = 1} END {exit bad || c != 14351}' || fail "--x2 cases do not add to 14351 or a budget is off"
grep -q 'rows58-61' "$tmp/x2.tsv" && grep -q 'RISK' "$tmp/x2.tsv" || fail "--x2 lacks the risk advice"
px3 --x2 --record "$rec" --group-rates --board-slices "$x2slices" --x2-commit 05769bf2 --x2-month 2026-12 | grep -q '^2026-12-imx8mp-gles3-x2-05769bf2-rows52-57	' || fail "--x2-commit/--x2-month"
px3 --x2 --record "$rec" --group-rates --board-slices "$x2slices" --rows 0..3 > /dev/null 2>&1 && fail "--x2 --rows accepted"
# the existing default output is unchanged by the option (over the same frozen slices: the default glob of the live
# tools/cts/log names two campaign commits, which the tool refuses, so that run would test nothing)
out=$(python3 "$py" --record "$rec" --group-rates --board-slices "$x2slices") || fail "the default listing over the frozen slices exited nonzero"
grep_text "$out" -q 'Armadillo-X2 sessions' && fail "default output names the X2 listing"
# measured per-entry times: an entry with its own back_after in a committed slice is estimated as exactly that time
# and says so in rate_source; an entry without one keeps the group/assumed model and its source
sl="$tmp/log/2026-12-imx8mp-gles3-x2-0123abcd-rows01-01"
mkdir -p "$sl"
printf 'board.sh x2 e00 rc=0 verdict=done back_after=37s\n' > "$sl/verdicts.txt"
python3 "$py" --table "$tmp/table.txt" --mustpass "$tmp/mustpass.txt" --record "$tmp/rec" --pi4-table "$tmp/pi4.txt" \
  --gles2-results /nonexistent --board-slices "$tmp/log/*-imx8mp-gles3-*-rows*" > "$tmp/m.tsv" 2> "$tmp/me.txt" || fail "measured run: $(cat "$tmp/me.txt")"
mrow() { awk -F'\t' -v i="$1" '$1 == i' "$tmp/m.tsv" | cut -f"$2"; }
[ "$(mrow 0 3)" = 37.0 ] || fail "measured entry seconds: $(mrow 0 3)"
[ "$(mrow 0 4)" = entry:x2:rows01-01 ] || fail "measured entry source: $(mrow 0 4)"
[ "$(mrow 1 3)" = 44.0 ] || fail "unmeasured entry seconds moved: $(mrow 1 3)"
case "$(mrow 1 4)" in entry:*) fail "unmeasured entry claims a measured time";; esac
[ -n "$(mrow 1 4)" ] && [ "$(mrow 1 4)" != - ] || fail "unmeasured entry has no source"
# --group-rates: the same slices, the entry takes the pooled group rate (4 cases at 37/4 s) and its source is not 'entry:'
python3 "$py" --table "$tmp/table.txt" --mustpass "$tmp/mustpass.txt" --record "$tmp/rec" --pi4-table "$tmp/pi4.txt" \
  --gles2-results /nonexistent --group-rates --board-slices "$tmp/log/*-imx8mp-gles3-*-rows*" > "$tmp/g.tsv" || fail "--group-rates run"
[ "$(awk -F'\t' '$1 == 0 {print $4}' "$tmp/g.tsv")" = x2:rows01-01 ] || fail "--group-rates source"
# --x2 with the default --board-slices: a log directory holding slices of two campaign commits (as the tree does) is
# planned from --x2-commit's slices alone; without --x2 the same default still refuses the mix (exit 2)
mkdir -p "$tmp/cts/log"
cp "$py" "$tmp/cts/"
cp -r "$sl" "$tmp/cts/log/"
cp -r "$sl2" "$tmp/cts/log/"
runlog() { python3 "$tmp/cts/imx8mp-gles3-sessions.py" --table "$tmp/table.txt" --mustpass "$tmp/mustpass.txt" --record "$tmp/rec" \
             --pi4-table "$tmp/pi4.txt" --gles2-results /nonexistent "$@"; }
rc=0; runlog > /dev/null 2> "$tmp/dl.err" || rc=$?
[ "$rc" = 2 ] && grep -q 'campaign commits' "$tmp/dl.err" || fail "the default glob did not refuse two commits (rc $rc): $(cat "$tmp/dl.err")"
rc=0; runlog --x2 --x2-commit 9bc82915 > "$tmp/dl.out" 2> "$tmp/dl.err" || rc=$?
! grep -q 'campaign commits' "$tmp/dl.err" || fail "--x2 still reads the other commit's slices: $(cat "$tmp/dl.err")"
grep -q '05769bf2' "$tmp/dl.out" && fail "--x2 plan names the other commit's slices"
grep -q 'imx8mp-gles3-\*9bc82915-rows\*' "$tmp/dl.out" || fail "--x2 header lacks the narrowed glob: $(head -3 "$tmp/dl.out")"
# one-commit X2 campaign slices (imx8mp-gles3-slice.py --campaign): no verdicts.txt, no results.tsv; the verdict
# lines are in README.md, the counts in tally-results.tsv; both the '<date>-x2-gles3-<sha8>-rows..' name and the
# renamed '<date>-imx8mp-gles3-x2-<sha8>-rows..' name, with and without a '-MM' end row
for nm in 2026-12-13-x2-gles3-aaaaaaaa-rows01-03 2026-12-13-imx8mp-gles3-x2-aaaaaaaa-rows01-03; do
  rm -rf "$tmp/camp"
  mkdir -p "$tmp/camp/$nm" "$tmp/camp/2026-12-14-x2-gles3-aaaaaaaa-rows05"
  cat > "$tmp/camp/$nm/README.md" <<EOF
# synthetic campaign slice
board.sh x2 e00 rc=0 verdict=done boot=kexec-dev DEV resets=absent back_after=44s (kexec-dev)
board.sh x2 e02 rc=0 verdict=done boot=kexec-dev DEV resets=absent back_after=33s (kexec-dev)
EOF
  printf '# index\tfilter\tbegun\tpassed\tfailed\tnotsup\tother\tnoresult\tnames\n0\tx\t-\t3\t1\t0\t0\t-\tn\n' > "$tmp/camp/$nm/tally-results.tsv"
  cat > "$tmp/camp/2026-12-14-x2-gles3-aaaaaaaa-rows05/README.md" <<EOF
board.sh x2 e01 rc=0 verdict=done boot=kexec-dev DEV resets=absent back_after=22s (kexec-dev)
EOF
  runc() { python3 "$py" --table "$tmp/table.txt" --mustpass "$tmp/mustpass.txt" --record "$tmp/rec" \
           --pi4-table "$tmp/pi4.txt" --gles2-results /nonexistent --group-rates --board-slices "$tmp/camp/*" "$@"; }
  runc > "$tmp/outc.tsv" 2> "$tmp/errc.txt" || fail "campaign slice run ($nm): $(cat "$tmp/errc.txt")"
  [ -z "$(grep '^# note: skipped' "$tmp/outc.tsv")" ] || fail "campaign name skipped ($nm)"
  [ "$(awk -F'\t' '$1 == 0 {print $3, $4}' "$tmp/outc.tsv")" = "44.0 x2:rows01-03" ] || fail "campaign e00 ($nm): $(awk -F'\t' '$1 == 0' "$tmp/outc.tsv")"
  [ "$(awk -F'\t' '$1 == 1 {print $3, $4}' "$tmp/outc.tsv")" = "22.0 x2:rows05" ] || fail "campaign single-row e01 ($nm): $(awk -F'\t' '$1 == 1' "$tmp/outc.tsv")"
  runc --pages --page-seconds 90 | awk -F'\t' '$1 == 0 {print $3}' | grep -qx 134.0 || fail "campaign --pages ($nm): tally-results.tsv fraction"
done
echo "imx8mp-gles3-sessions-selftest: ok"
