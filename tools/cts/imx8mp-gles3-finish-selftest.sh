#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Host only, no board.
# gate-row: row: tools   imx8mp-gles3-finish-selftest.sh (the campaign finish script, partial run, against the committed notpass and compare lists)
# gate-row: run: no_board_env bash tools/cts/imx8mp-gles3-finish-selftest.sh
#
# imx8mp-gles3-finish-selftest.sh - runs imx8mp-gles3-finish.sh (--partial: the recorded slices are 56 of 133
# entries) into $TMPDIR and checks that the rows of its notpass.tsv other than NoResult are the cases and statuses
# the same slices' cases.tsv give (tools/cts/slices.py state over those slices alone), that compare.tsv has one row
# per such case, that report.md is dated from the earliest slice (or --date), and that no committed file changed.
#
# finish.sh runs in a scratch root under $TMPDIR: the live tool scripts and their cause and campaign files, the
# table and the mustpass list frozen in tools/cts/testdata/imx8mp-gles3-e2e/tools/cts/, and the data it reads as
# frozen in tools/cts/testdata/imx8mp-gles3-finish/ (the five 9bc82915 slices as recorded, with the files
# merge.py, report.py and slices.py read, and the HOST-ONLY not-pass list of 5454be1b, gzipped). Neither the
# slices under tools/cts/log, which grow, nor the list under docs/, nor the live table is read.
#
#   TMPDIR=<dir> sh tools/cts/imx8mp-gles3-finish-selftest.sh
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
FIX=$HERE/testdata/imx8mp-gles3-finish
: "${TMPDIR:?set TMPDIR to a directory (never /tmp)}"
[ -d "$TMPDIR" ] || { echo "TMPDIR is not a directory" >&2; exit 2; }
case $(cd "$TMPDIR" && pwd -P) in /tmp|/tmp/*|/var/tmp|/var/tmp/*) echo "TMPDIR must not be under /tmp" >&2; exit 2 ;; esac
O=$(mktemp -d "$TMPDIR/finish-selftest.XXXXXX") || exit 2
trap 'rm -rf "$O"' EXIT
fail=0
ck() { if cmp -s "$2" "$3"; then echo "ok   $1"; else echo "FAIL $1"; fail=1; fi; }
# the scratch root: the tools under test are the live scripts, every datum of the campaign the fixture's copy
R=$O/root
H=docs/es3/host-gc-gles3-5454be1b/host-gc-gles3-notpass.tsv
mkdir -p "$R/tools/cts" "$R/${H%/*}" || exit 2
for f in "$HERE"/imx8mp-*.py "$HERE"/imx8mp-*.sh "$HERE/slices.py" \
    "$HERE/imx8mp-gles3-causes.tsv"; do
  cp "$f" "$R/tools/cts/" || exit 2
done
# the fixtures' own frozen declaration (their slices are 9bc82915's): never the live tools/cts/imx8mp-gles3-campaign.txt,
# which names the campaign that is running now and moves with it
printf '# frozen declaration of the fixtures: the campaign of their slices\n9bc82915e06367b46e3a62b644dbf2bb659d72ad\n' \
  >"$R/tools/cts/imx8mp-gles3-campaign.txt" || exit 2
FROZEN=$HERE/testdata/imx8mp-gles3-e2e/tools/cts
cp "$FROZEN/imx8mp-gles3-tree.txt" "$R/tools/cts/" || exit 2
gzip -dc "$FROZEN/gles3-mustpass.txt.gz" >"$R/tools/cts/gles3-mustpass.txt" || exit 2
cp -r "$FIX/tools/cts/log" "$R/tools/cts/" || exit 2
gzip -dc "$FIX/$H.gz" >"$R/$H" || exit 2
# The frozen 9bc82915 record of e26 is truly short (500 of its 623 mustpass cases began, verdict=done), which
# merge.py --check refuses. That is asserted first; the scratch copy is then completed for the rest of the chain.
E26=$R/tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows17-34/results.tsv
if sh "$R/tools/cts/imx8mp-gles3-finish.sh" --partial --commit 9bc82915 "$O/short" >"$O/short.txt" 2>&1; then
  echo "FAIL the recorded short e26 passed"; fail=1
elif grep -q '^FAIL: e26: begun 500 of 623 mustpass' "$O/short/check.txt"; then echo "ok   the recorded short e26 stops the chain"
else echo "FAIL the short e26 run stopped for another reason"; fail=1; fi
awk -F'\t' 'BEGIN { OFS = "\t" } $1 == 26 && $3 == 500 { $3 = 623; $4 += 123 } { print }' "$E26" >"$O/e26.tsv" && cp "$O/e26.tsv" "$E26" || exit 2
# every file of the scratch root but Python's bytecode cache, which importing a tool may write
snap() { (cd "$R" && find . -name __pycache__ -prune -o -type f -print | LC_ALL=C sort | xargs md5sum); }
B=$(cd "$ROOT" && git status --porcelain docs 2>/dev/null | md5sum)
BR=$(snap | md5sum)
sh "$R/tools/cts/imx8mp-gles3-finish.sh" --partial --commit 9bc82915 "$O/out" >"$O/summary.txt" || { cat "$O/summary.txt"; echo "FAIL finish.sh exit"; exit 1; }
cat "$O/summary.txt"
# the full hash gives the 8-digit run's result
sh "$R/tools/cts/imx8mp-gles3-finish.sh" --partial --commit 9bc82915e06367b46e3a62b644dbf2bb659d72ad "$O/full" >"$O/full.txt" 2>&1 ||
  { cat "$O/full.txt"; echo "FAIL 40-digit commit run"; fail=1; }
for f in notpass.tsv compare.tsv issue-drafts.md report.md; do
  ck "a 40-digit --commit gives the same $f" "$O/out/$f" "$O/full/$f"
done
# a value that is not a hash is refused by name, and nothing is made
for v in not-a-hash 9bc8291; do
  sh "$R/tools/cts/imx8mp-gles3-finish.sh" --partial --commit "$v" "$O/refused" >"$O/refused.txt" 2>&1
  rc=$?
  if [ $rc -eq 2 ] && grep -qF "not a commit hash: '$v'" "$O/refused.txt" && grep -q '^usage: ' "$O/refused.txt" &&
    [ ! -e "$O/refused" ]; then
    echo "ok   --commit $v is refused"
  else
    echo "FAIL --commit $v: rc=$rc"; cat "$O/refused.txt"; fail=1
  fi
done
# no --commit: the default is the declared campaign commit, and compare prints no warning
DECL=$(grep -v '^[[:space:]]*\(#\|$\)' "$R/tools/cts/imx8mp-gles3-campaign.txt" | head -1 | tr -d '[:space:]' | cut -c1-8)
sh "$R/tools/cts/imx8mp-gles3-finish.sh" --partial "$O/def" >"$O/def.txt" 2>"$O/def.err" || { echo "FAIL default-commit run"; fail=1; }
ck "default commit ($DECL) gives the same compare.tsv" "$O/out/compare.tsv" "$O/def/compare.tsv"
grep -qi 'warn' "$O/def.err" && { echo "FAIL stderr has a warning"; fail=1; } || echo "ok   no warning on stderr"
[ "$(grep -c '^[1-6] ' "$O/summary.txt")" -eq 6 ] && echo "ok   six summary lines" || { echo "FAIL summary lines"; fail=1; }
mkdir "$O/log"
for d in "$R"/tools/cts/log/*-imx8mp-gles3-9bc82915-rows*; do ln -s "$d" "$O/log/"; done
python3 -I "$HERE/slices.py" state --log "$O/log" --board imx8mp,x2 --set gles3 --mustpass "$R/tools/cts/gles3-mustpass.txt" --cases |
  awk -F'\t' '/^  [A-Za-z]+\t/ { sub(/^  /, "", $1); print $2 "\t" $1 }' | LC_ALL=C sort >"$O/slices.txt"
grep -v '^#' "$O/out/notpass.tsv" | grep -v ':NoResult ' | sed 's/^e[0-9]*:\([A-Za-z]*\) \(.*\)$/\2	\1/' | LC_ALL=C sort >"$O/finish.txt"
[ -s "$O/slices.txt" ] && ck "notpass.tsv's rows other than NoResult == the slices' cases ($(wc -l <"$O/slices.txt" | tr -d ' '))" \
  "$O/finish.txt" "$O/slices.txt" || { echo "FAIL no case from the slices"; fail=1; }
grep -v '^#' "$O/out/compare.tsv" | cut -f5 | LC_ALL=C sort >"$O/compare-cases.txt"
cut -f1 "$O/slices.txt" | LC_ALL=C sort >"$O/slice-cases.txt"
ck "compare.tsv has one row per case of the slices" "$O/compare-cases.txt" "$O/slice-cases.txt"
# without --partial the four slices are an incomplete campaign: the chain stops at step 1
if sh "$R/tools/cts/imx8mp-gles3-finish.sh" --commit 9bc82915 "$O/strict" >"$O/strict.txt" 2>&1; then echo "FAIL strict run did not stop"; fail=1; else echo "ok   incomplete campaign stops without --partial"; fi
# --commit is not the declared commit: every step, the report's included, reads --commit's slices
W=$O/declared-other
cp -r "$R" "$W" || exit 2
printf '0123456789abcdef0123456789abcdef01234567\n' >"$W/tools/cts/imx8mp-gles3-campaign.txt" || exit 2
sh "$W/tools/cts/imx8mp-gles3-finish.sh" --partial --commit 9bc82915 "$O/other" >"$O/other.txt" 2>&1
if [ -s "$O/other/report.md" ] && cmp -s "$O/other/report.md" "$O/out/report.md"; then
  echo "ok   report.md is --commit's although another commit is declared"
else
  echo "FAIL report with another commit declared"; cat "$O/other.txt" "$O/other/report.err"; fail=1
fi
# the report's date: by default the earliest one in the selected slices' names, else --date. A copy of the scratch root
# whose slices carry days, the earliest on a directory that the selection does not list first
T=$O/dated
cp -r "$R" "$T" || exit 2
for r in 01-13:20 129-133:23 14-16:22 17-34:17 35-51:21; do
  mv "$T/tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows${r%:*}" \
    "$T/tools/cts/log/2026-11-${r#*:}-imx8mp-gles3-9bc82915-rows${r%:*}" || exit 2
done
dated() {  # dated <label> <date> <out dir> [finish.sh arguments]
  l=$1 want=$2 out=$3; shift 3
  sh "$T/tools/cts/imx8mp-gles3-finish.sh" --partial --commit 9bc82915 "$@" "$out" >"$out.txt" 2>&1
  if grep -qF "**i.MX8MP dEQP-GLES3, $want**" "$out/report.md"; then echo "ok   $l"
  else echo "FAIL $l"; cat "$out.txt"; grep -F 'dEQP-GLES3, ' "$out/report.md"; fail=1; fi
}
dated "report date defaults to the earliest slice's (2026-11-17)" 2026-11-17 "$O/date-def"
dated "--date overrides the slices' date" 2030-01-02 "$O/date-opt" --date 2030-01-02
# the campaign commit's table differs from the working tree's: a scratch repository whose commit holds a table of one
# entry, split in two afterwards; compare.tsv labels the failing case by the commit's table (e0, not e1)
S=$O/split
mkdir -p "$S/tools/cts/log" "$S/${H%/*}" || exit 2
cp "$R"/tools/cts/*.py "$R"/tools/cts/imx8mp-gles3-finish.sh "$R/tools/cts/imx8mp-gles3-causes.tsv" "$S/tools/cts/" || exit 2
printf 'gpu\tcase\tstatus\n' >"$S/$H"
printf 'dEQP-GLES3.a.*\n' >"$S/tools/cts/imx8mp-gles3-tree.txt"
printf 'dEQP-GLES3.a.0\ndEQP-GLES3.a.1\n' >"$S/tools/cts/gles3-mustpass.txt"
git -C "$S" init -q . && git -C "$S" add -A && git -C "$S" -c user.name=t -c user.email=t@t.invalid commit -q -m campaign || exit 2
BUILT=$(git -C "$S" rev-parse HEAD)
BUILT8=$(printf '%s' "$BUILT" | cut -c1-8)
printf 'dEQP-GLES3.a.0\ndEQP-GLES3.a.*\n' >"$S/tools/cts/imx8mp-gles3-tree.txt"
D=$S/tools/cts/log/2026-11-12-imx8mp-gles3-$BUILT8-rows01-01
mkdir "$D" || exit 2
printf 'commit %s\nboard.sh imx8mp e00 rc=0 verdict=done resets=absent\n' "$BUILT" >"$D/README.md"
printf '0\tdEQP-GLES3.a.*\t2\t1\t1\t0\t0\t0\tdEQP-GLES3.a.1\n' >"$D/results.tsv"
sh "$S/tools/cts/imx8mp-gles3-finish.sh" --partial --commit "$BUILT8" "$O/split-out" >"$O/split.txt" 2>&1
got=$(grep -v '^#' "$O/split-out/compare.tsv" 2>/dev/null | cut -f3,5)
if [ "$got" = "$(printf 'e0\tdEQP-GLES3.a.1')" ]; then
  echo "ok   compare.tsv labels by the campaign commit's table, not the split working tree's"
else
  echo "FAIL campaign commit's table: '$got'"; cat "$O/split.txt"; fail=1
fi
# the three directory forms imx8mp-gles3-acceptance.sh reads, one slice each, in a second scratch repository: every
# slice's failing case reaches compare.tsv
F=$O/forms
mkdir -p "$F/tools/cts/log" "$F/${H%/*}" || exit 2
cp "$R"/tools/cts/*.py "$R"/tools/cts/imx8mp-gles3-finish.sh "$R/tools/cts/imx8mp-gles3-causes.tsv" "$F/tools/cts/" || exit 2
printf 'gpu\tcase\tstatus\n' >"$F/$H"
printf 'dEQP-GLES3.a.*\ndEQP-GLES3.b.*\ndEQP-GLES3.c.*\n' >"$F/tools/cts/imx8mp-gles3-tree.txt"
printf 'dEQP-GLES3.%s\n' a.0 a.1 b.0 b.1 c.0 c.1 >"$F/tools/cts/gles3-mustpass.txt"
git -C "$F" init -q . && git -C "$F" add -A && git -C "$F" -c user.name=t -c user.email=t@t.invalid commit -q -m campaign || exit 2
BUILT=$(git -C "$F" rev-parse HEAD)
BUILT8=$(printf '%s' "$BUILT" | cut -c1-8)
slice() {  # slice <name form> <board> <entry> <group>
  D=$F/tools/cts/log/2026-11-12-$1-$BUILT8-rows0$(($3 + 1))-0$(($3 + 1))
  mkdir "$D" || exit 2
  printf 'commit %s\nmeasured on the %s\nboard.sh %s e0%s rc=0 verdict=done resets=0\n' "$BUILT" "$4" "$2" "$3" >"$D/README.md"
  printf '%s\tdEQP-GLES3.%s.*\t2\t1\t1\t0\t0\t0\tdEQP-GLES3.%s.1\n' "$3" "$5" "$5" >"$D/results.tsv"
}
slice imx8mp-gles3 imx8mp 0 'Verdin iMX8M Plus' a
slice imx8mp-gles3-x2 x2 1 Armadillo-X2 b
slice x2-gles3 x2 2 Armadillo-X2 c
sh "$F/tools/cts/imx8mp-gles3-finish.sh" --partial --commit "$BUILT8" "$O/forms-out" >"$O/forms.txt" 2>&1
got=$(grep -v '^#' "$O/forms-out/compare.tsv" 2>/dev/null | cut -f5 | LC_ALL=C sort | tr '\n' ' ')
if [ "$got" = "dEQP-GLES3.a.1 dEQP-GLES3.b.1 dEQP-GLES3.c.1 " ]; then
  echo "ok   finds the imx8mp-gles3, imx8mp-gles3-x2 and x2-gles3 slice directories"
else
  echo "FAIL slice directory forms: '$got'"; cat "$O/forms.txt"; fail=1
fi
# x2-<SHA8>: the X2's directories only, and every step (the report's too, with another commit declared) takes it
printf '0123456789abcdef0123456789abcdef01234567\n' >"$F/tools/cts/imx8mp-gles3-campaign.txt" || exit 2
sh "$F/tools/cts/imx8mp-gles3-finish.sh" --partial --commit "x2-$BUILT8" "$O/x2-out" >"$O/x2.txt" 2>&1
got=$(grep -v '^#' "$O/x2-out/compare.tsv" 2>/dev/null | cut -f5 | LC_ALL=C sort | tr '\n' ' ')
if [ "$got" = "dEQP-GLES3.b.1 dEQP-GLES3.c.1 " ] && grep -qF 'Armadillo-X2' "$O/x2-out/report.md"; then
  echo "ok   --commit x2-<SHA8> reads the X2's slices in every step"
else
  echo "FAIL --commit x2-<SHA8>: '$got'"; cat "$O/x2.txt" "$O/x2-out/report.err"; fail=1
fi
sh "$F/tools/cts/imx8mp-gles3-finish.sh" --partial --commit "x2-$BUILT" "$O/x2-full" >"$O/x2-full.txt" 2>&1 ||
  { cat "$O/x2-full.txt"; echo "FAIL x2- 40-digit commit run"; fail=1; }
for f in compare.tsv issue-drafts.md report.md; do
  ck "--commit x2-<40 digits> gives x2-<SHA8>'s $f" "$O/x2-out/$f" "$O/x2-full/$f"
done
A=$(cd "$ROOT" && git status --porcelain docs 2>/dev/null | md5sum)
AR=$(snap | md5sum)
[ "$A" = "$B" ] && [ "$AR" = "$BR" ] && echo "ok   no committed file changed" || { echo "FAIL docs changed"; fail=1; }
[ $fail -eq 0 ] && echo "imx8mp-gles3-finish-selftest: ok" || echo "imx8mp-gles3-finish-selftest: FAILED"
exit $fail
