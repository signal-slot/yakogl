#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Host only, no board.
# gate-row: row: tools   imx8mp-gles3-compare-selftest.sh (the 9bc82915 comparison on synthetic lists, the cause map and the entry map)
# gate-row: run: no_board_env bash tools/cts/imx8mp-gles3-compare-selftest.sh
# gate-row: reads: tools/cts/imx8mp-gles3-causes.tsv tools/cts/imx8mp-gles3-compare.py
# gate-row:   tools/cts/imx8mp-gles3-merge.py tools/cts/imx8mp-gles3-tree.txt
# gate-row:   tools/cts/testdata/imx8mp-gles3-compare/** tools/cts/testdata/imx8mp-gles3-e2e/**
#
# Selftest of imx8mp-gles3-compare.py: synthetic lists, the cause map, the entry map, the real table.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
cmp="$here/imx8mp-gles3-compare.py"
tmp=$(mktemp -d "${TMPDIR:-/tmp}/imx8mp-gles3-compare.XXXXXX")
trap 'rm -rf "$tmp"' EXIT
fail() { echo "imx8mp-gles3-compare-selftest: FAIL: $*" >&2; exit 1; }
P=dEQP-GLES3.functional
t=$(printf '\t')

# board in the merge shape, host in the tsv shape
cat >"$tmp/board.txt" <<T
# header
e1:Fail $P.transform_feedback.a
e1:Fail $P.state_query.b
e2:NotSupported $P.fbo.blit.c
e2:Crash $P.texture.shadow.d
e3:Fail $P.weird.e
T
{
  printf '# header\n'
  printf 'Fail\t%s\tmsg\n' "$P.transform_feedback.a"
  printf 'NotSupported\t%s\n' "$P.state_query.b"
  printf 'NotSupported\t%s\n' "$P.fbo.blit.c"
  printf 'Timeout\t%s\n' "$P.texture.shadow.d"
  printf 'Fail\t%s\n' "$P.transform_feedback.hostonly"
  printf 'Fail\t%s\n' "$P.nocause.hostonly"
} >"$tmp/host.tsv"
{
  printf '# header\n'
  printf 'tf\t%s\tTF\n' "$P.transform_feedback.*"
  printf 'sq\t%s\tSQ\n' "$P.state_query.*"
  printf 'bl\t%s\tBL\n' "$P.fbo.blit.*"
  printf 'sh\t%s\tSH\n' "$P.texture.shadow.*"
} >"$tmp/causes.tsv"
cat >"$tmp/tree.txt" <<T
# header
$P.transform_feedback.*
$P.state_query.*,$P.fbo.*
$P.texture.*
T

python3 -I "$cmp" "$tmp/board.txt" "$tmp/host.tsv" --causes "$tmp/causes.tsv" --table "$tmp/tree.txt" --tsv >"$tmp/o.tsv"
grep -qx "host-predicted${t}tf${t}e0${t}Fail${t}$P.transform_feedback.a" "$tmp/o.tsv" || fail "host-predicted"
grep -qx "host-other${t}sq${t}e1${t}Fail${t}$P.state_query.b" "$tmp/o.tsv" || fail "host-other (Fail vs NotSupported)"
grep -qx "host-predicted${t}bl${t}e1${t}NotSupported${t}$P.fbo.blit.c" "$tmp/o.tsv" || fail "same outcome is predicted"
grep -qx "host-predicted${t}sh${t}e2${t}Crash${t}$P.texture.shadow.d" "$tmp/o.tsv" || fail "crash vs timeout is predicted"
grep -qx "board-only${t}unclassified${t}-${t}Fail${t}$P.weird.e" "$tmp/o.tsv" || fail "board-only, unclassified, no entry"
[ "$(wc -l <"$tmp/o.tsv")" = 5 ] || fail "tsv line count"

python3 -I "$cmp" "$tmp/board.txt" "$tmp/host.tsv" --causes "$tmp/causes.tsv" --table "$tmp/tree.txt" --examples 1 >"$tmp/o.md"
grep -q '^| tf | 1 | 0 | 0 | 1 | 1 |$' "$tmp/o.md" || fail "summary row tf (with host-only)"
grep -q '^| unclassified | 0 | 0 | 1 | 1 | 1 |$' "$tmp/o.md" || fail "summary row unclassified"
grep -q '^| \*\*total\*\* | 3 | 1 | 1 | 2 | 5 |$' "$tmp/o.md" || fail "summary total"
grep -qF "$P.weird.e (Fail, -)" "$tmp/o.md" || fail "example line"

# the same host list case-first, as docs/es3/host-gc-gles3-5454be1b/host-gc-gles3-notpass.tsv
# (column row, gpu column) and without the gpu column: the same output
{
  printf '# header\n'
  printf 'gpu\tcase\tstatus\tkind\tmessage\trc\towner\n'
  printf 'vivante\t%s\tFail\tgl-error\tmsg\t\t\n' "$P.transform_feedback.a"
  printf 'vivante\t%s\tNotSupported\trefusal\tmsg\t\t\n' "$P.state_query.b"
  printf 'vivante\t%s\tNotSupported\trefusal\t\t\t\n' "$P.fbo.blit.c"
  printf 'vivante\t%s\tTimeout\t\t\t\t\n' "$P.texture.shadow.d"
  printf 'vivante\t%s\tFail\tcompile\t\t\t\n' "$P.transform_feedback.hostonly"
  printf 'vivante\t%s\tFail\tcompile\t\t\t\n' "$P.nocause.hostonly"
} >"$tmp/host-cf.tsv"
grep -v -e '^gpu' "$tmp/host-cf.tsv" | sed "s/^vivante$t//" >"$tmp/host-cf2.tsv"
for h in host-cf host-cf2; do
  python3 -I "$cmp" "$tmp/board.txt" "$tmp/$h.tsv" --causes "$tmp/causes.tsv" --table "$tmp/tree.txt" --tsv >"$tmp/$h.o.tsv"
  cmp -s "$tmp/o.tsv" "$tmp/$h.o.tsv" || fail "$h: case-first host list reads differently (tsv)"
  python3 -I "$cmp" "$tmp/board.txt" "$tmp/$h.tsv" --causes "$tmp/causes.tsv" --table "$tmp/tree.txt" --examples 1 >"$tmp/$h.o.md"
  cmp -s "$tmp/o.md" "$tmp/$h.o.md" || fail "$h: case-first host list reads differently (markdown)"
done

# a host list mixing both layouts line by line reads each line by its own layout
{
  printf 'Fail\t%s\n' "$P.transform_feedback.a"
  printf 'vivante\t%s\tNotSupported\trefusal\n' "$P.state_query.b"
  printf '%s\tNotSupported\n' "$P.fbo.blit.c"
} >"$tmp/mixed.tsv"
python3 -I "$cmp" "$tmp/board.txt" "$tmp/mixed.tsv" --tsv >"$tmp/mixed.o.tsv"
grep -qx "host-predicted${t}unclassified${t}-${t}Fail${t}$P.transform_feedback.a" "$tmp/mixed.o.tsv" || fail "mixed: outcome-first line"
grep -qx "host-other${t}unclassified${t}-${t}Fail${t}$P.state_query.b" "$tmp/mixed.o.tsv" || fail "mixed: case-first line with gpu"
grep -qx "host-predicted${t}unclassified${t}-${t}NotSupported${t}$P.fbo.blit.c" "$tmp/mixed.o.tsv" || fail "mixed: case-first line"
grep -q '^Board not-pass cases: 5; host not-pass cases: 3$' \
  <(python3 -I "$cmp" "$tmp/board.txt" "$tmp/mixed.tsv") || fail "mixed: host count"

# --gpu: a host list with several gpus keeps only the named gpu's rows; no --gpu warns
{
  cat "$tmp/host-cf.tsv"
  printf 'v3d\t%s\tFail\tx\n' "$P.weird.e"
  printf 'powervr\t%s\tFail\tx\n' "$P.nocause.other"
} >"$tmp/host-multi.tsv"
python3 -I "$cmp" "$tmp/board.txt" "$tmp/host-multi.tsv" --causes "$tmp/causes.tsv" --table "$tmp/tree.txt" --tsv --gpu vivante >"$tmp/g.tsv" 2>"$tmp/g.err"
cmp -s "$tmp/o.tsv" "$tmp/g.tsv" || fail "--gpu vivante differs from the vivante-only list"
[ ! -s "$tmp/g.err" ] || fail "--gpu given: stderr not empty"
python3 -I "$cmp" "$tmp/board.txt" "$tmp/host-multi.tsv" --gpu vivante | grep -q 'host not-pass cases: 6$' || fail "--gpu vivante host count"
python3 -I "$cmp" "$tmp/board.txt" "$tmp/host-multi.tsv" --tsv >"$tmp/n.tsv" 2>"$tmp/n.err"
grep -q 'gpu column and --gpu is not given' "$tmp/n.err" || fail "no --gpu: no warning"
grep -qx "host-predicted${t}unclassified${t}-${t}Fail${t}$P.weird.e" "$tmp/n.tsv" || fail "no --gpu keeps every gpu's rows"
python3 -I "$cmp" "$tmp/board.txt" "$tmp/host-multi.tsv" --tsv --gpu v3d >"$tmp/v.tsv" 2>"$tmp/v.err"
[ ! -s "$tmp/v.err" ] || fail "--gpu v3d warned"
grep -qx "host-predicted${t}unclassified${t}-${t}Fail${t}$P.weird.e" "$tmp/v.tsv" || fail "--gpu v3d row"
grep -q '^board-only' "$tmp/v.tsv" || fail "--gpu v3d drops the other gpus"
# lists without a gpu column: no warning, --gpu changes nothing
python3 -I "$cmp" "$tmp/board.txt" "$tmp/host-cf2.tsv" --tsv 2>"$tmp/w.err" >/dev/null
[ ! -s "$tmp/w.err" ] || fail "no gpu column: warned"
python3 -I "$cmp" "$tmp/board.txt" "$tmp/host-cf2.tsv" --causes "$tmp/causes.tsv" --table "$tmp/tree.txt" --tsv --gpu vivante 2>&1 | cmp -s - "$tmp/o.tsv" || fail "--gpu on a list without gpu column"

# a line that fits neither layout is refused, naming the file and line
printf 'Fail\t%s\n' "$P.transform_feedback.a" >"$tmp/bad0.tsv"
printf 'Fail\tnot-a-case\n' >>"$tmp/bad0.tsv"                       # no dEQP-GLES3. case
printf '%s\tMaybe\n' "$P.x" >"$tmp/bad1.tsv"                        # no status word
printf 'vivante\t%s\n' "$P.x" >"$tmp/bad2.tsv"                       # no outcome at all
printf 'gpu\tcase\tkind\n' >"$tmp/bad3.tsv"                         # not the column row
printf 'Fail\tdEQP-GLES2.functional.x\n' >"$tmp/bad4.tsv"             # another module
for b in bad0:2 bad1:1 bad2:1 bad3:1 bad4:1; do
  f=${b%:*}
  if python3 -I "$cmp" "$tmp/board.txt" "$tmp/$f.tsv" >"$tmp/bad.out" 2>"$tmp/bad.err"; then fail "$f: accepted"; fi
  grep -q "$f.tsv:${b#*:}: neither" "$tmp/bad.err" || fail "$f: no file:line error ($(cat "$tmp/bad.err"))"
  [ ! -s "$tmp/bad.out" ] || fail "$f: output on a refused list"
done

# the record-prefixed shape on both sides
python3 -I "$cmp" "$tmp/board.txt" "$tmp/board.txt" --tsv >"$tmp/self.tsv"
[ "$(cut -f1 "$tmp/self.tsv" | sort -u)" = host-predicted ] || fail "self compare"

# Armadillo-X2 slices: merge.py --notpass of three-word records ('-' in begun and noresult) names the board;
# compare.py shows the line under its heading and at the top of --tsv, and reads the rows as before.
MP=$here/imx8mp-gles3-merge.py
mkdir "$tmp/x2" "$tmp/x2/s"
X=dEQP-GLES3.functional
printf '%s\n' "$X.transform_feedback.*" "$X.state_query.*,$X.fbo.*" >"$tmp/x2/table.txt"
printf '%s\n' "$X.transform_feedback.a" "$X.transform_feedback.b" "$X.state_query.b" "$X.fbo.blit.c" >"$tmp/x2/must.txt"
c40=0123456789abcdef0123456789abcdef01234567
{
  printf '# synthetic\n\norigin/main %s\n' "$c40"
  printf 'Run 2026-11-28, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL)\n'
  printf 'board.sh x2 e00 rc=0 verdict=done boot=kexec-dev D boot_verdict=complete result=record:R resets=absent record=x,y,z back_after=40s\n'
  printf 'board.sh x2 e01 rc=0 verdict=done boot=kexec-dev D boot_verdict=complete result=record:R resets=absent record=x,y,z back_after=40s\n'
} >"$tmp/x2/s/README.md"
printf '0\t%s\t-\t1\t1\t0\t0\t-\t%s\n' "$X.transform_feedback.*" "$X.transform_feedback.b" >"$tmp/x2/s/results.tsv"
printf '1\t%s\t-\t1\t0\t1\t1\t-\t-\n' "$X.state_query.*,$X.fbo.*" >>"$tmp/x2/s/results.tsv"
printf '%s\tNotSupported\n%s\tQualityWarning\n' "$X.state_query.b" "$X.fbo.blit.c" >"$tmp/x2/s/cases.tsv"
mv "$tmp/x2/s" "$tmp/x2/2026-11-imx8mp-gles3-x2-01234567-rows01-02"
python3 -I "$MP" --table "$tmp/x2/table.txt" --mustpass "$tmp/x2/must.txt" --notpass "$tmp/x2"/2026-11-*/ >"$tmp/x2.np" 2>"$tmp/x2.err" \
  || fail "x2: merge.py --notpass failed: $(cat "$tmp/x2.err")"
grep -qx '# measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL)' "$tmp/x2.np" || fail "x2: merge does not name the board"
grep -q 'e0:Fail' "$tmp/x2.np" || fail "x2: no Fail row"
python3 -I "$cmp" "$tmp/x2.np" "$tmp/host.tsv" --causes "$tmp/causes.tsv" --table "$tmp/tree.txt" >"$tmp/x2.md" || fail "x2: compare"
sed -n 1,3p "$tmp/x2.md" | grep -qx 'measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL)' || fail "x2: markdown names no board"
grep -q '^# i.MX8MP board vs HOST-ONLY GC7000UL$' "$tmp/x2.md" || fail "x2: heading"
python3 -I "$cmp" "$tmp/x2.np" "$tmp/host.tsv" --causes "$tmp/causes.tsv" --table "$tmp/tree.txt" --tsv >"$tmp/x2.tsv"
[ "$(sed -n 1p "$tmp/x2.tsv")" = '# measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL)' ] || fail "x2: tsv header"
grep -qx "host-predicted${t}tf${t}e0${t}Fail${t}$X.transform_feedback.b" "$tmp/x2.tsv" && fail "x2: b is not on the host list, must be board-only"
grep -qx "board-only${t}tf${t}e0${t}Fail${t}$X.transform_feedback.b" "$tmp/x2.tsv" || fail "x2: board-only Fail row"
grep -qx "host-predicted${t}sq${t}e1${t}NotSupported${t}$X.state_query.b" "$tmp/x2.tsv" || fail "x2: NotSupported row"
# the Verdin-only output has no board line and no Verdin column
if grep -qi 'armadillo' "$tmp/o.md" "$tmp/o.tsv"; then fail "Verdin-only output names the X2"; fi
if grep -q 'verdin' "$tmp/o.md"; then fail "Verdin column without --verdin"; fi
# --verdin: the X2 board against the Verdin slices, a column used only then
printf 'e1:Fail %s\ne1:Fail %s\n' "$X.transform_feedback.a" "$X.state_query.b" >"$tmp/verdin.np"
python3 -I "$cmp" "$tmp/x2.np" "$tmp/host.tsv" --causes "$tmp/causes.tsv" --table "$tmp/tree.txt" --verdin "$tmp/verdin.np" >"$tmp/xv.md" \
  || fail "x2: --verdin"
grep -q '^| cause | .* | verdin | x2-only | board total |$' "$tmp/xv.md" || fail "x2: --verdin columns"
grep -q '^| tf | 0 | 0 | 1 | 2 | 1 | 1 | 1 |$' "$tmp/xv.md" || fail "x2: --verdin tf row ($(grep '^| tf' "$tmp/xv.md"))"
grep -q '^| sq | 1 | 0 | 0 | 0 | 1 | 0 | 1 |$' "$tmp/xv.md" || fail "x2: --verdin sq row ($(grep '^| sq' "$tmp/xv.md"))"
python3 -I "$cmp" "$tmp/x2.np" "$tmp/host.tsv" --causes "$tmp/causes.tsv" --table "$tmp/tree.txt" --verdin "$tmp/verdin.np" --tsv >"$tmp/xv.tsv"
grep -qx "board-only${t}tf${t}e0${t}Fail${t}$X.transform_feedback.b${t}x2-only" "$tmp/xv.tsv" || fail "x2: --verdin tsv x2-only"
grep -qx "host-predicted${t}sq${t}e1${t}NotSupported${t}$X.state_query.b${t}verdin-other" "$tmp/xv.tsv" || fail "x2: --verdin tsv verdin-other"
# a Verdin board list with --verdin: no board line, column present
python3 -I "$cmp" "$tmp/board.txt" "$tmp/host.tsv" --verdin "$tmp/verdin.np" >"$tmp/vv.md"
grep -qi 'armadillo' "$tmp/vv.md" && fail "Verdin board with --verdin names the X2"
grep -q '| verdin |' "$tmp/vv.md" || fail "Verdin board with --verdin: no column"

# real files: the AM62P not-pass list (made from its slices) against itself. The list is the one
# `slices.py families --board am62p --set gles3 --rules tools/cts/am62p-gles3-families --tsv` printed on
# 6b82475ed, frozen in tools/cts/testdata/imx8mp-gles3-compare/ (gzipped): the AM62P slices under
# tools/cts/log grow.
# The entry map is the frozen i.MX8MP table under tools/cts/testdata/imx8mp-gles3-e2e/tools/cts/, not the live one.
am="$tmp/am62p-notpass.tsv"
gzip -dc "$here/testdata/imx8mp-gles3-compare/am62p-notpass.tsv.gz" >"$am" && [ -s "$am" ] ||
  fail "real: the frozen AM62P families list"
n=$(grep -vc -e '^#' -e '^[[:space:]]*$' "$am")
python3 -I "$cmp" "$am" "$am" --causes "$here/imx8mp-gles3-causes.tsv" \
  --table "$here/testdata/imx8mp-gles3-e2e/tools/cts/imx8mp-gles3-tree.txt" --tsv >"$tmp/real.tsv"
[ "$(wc -l <"$tmp/real.tsv")" = "$n" ] || fail "real: line count"
[ "$(cut -f1 "$tmp/real.tsv" | sort -u)" = host-predicted ] || fail "real: not all host-predicted"
cut -f2 "$tmp/real.tsv" | grep -qvx unclassified || fail "real: no case is classified"
cut -f3 "$tmp/real.tsv" | grep -q '^e[0-9]' || fail "real: no entry mapped"
echo "imx8mp-gles3-compare-selftest: OK"
