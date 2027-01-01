#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Host only, no board.
# gate-row: row: tools   imx8mp-gles3-slice-selftest.sh (the slice README builder against its own fixture)
# gate-row: run: no_board_env bash tools/cts/imx8mp-gles3-slice-selftest.sh
#
# Self-test of imx8mp-gles3-slice.py. The README of the 9bc82915 rows17-34 slice is rebuilt from the fixture's
# README (tools/cts/testdata/imx8mp-gles3-slice/: a byte-for-byte copy of that slice's README.md, results.tsv
# and rows.md, so retiring the campaign's slice directories does not break this test), from the verdict lines
# taken out of that README (fed twice, as a session's run and tally both print them, with page
# lines and noise between) and its results.tsv; the result has the same verdict lines and passes
# imx8mp-gles3-merge.py --check --partial and imx8mp-gles3-redact.py --check. A one-row slice (rows58, entry
# 57) passes the same checks and times.py reads it. Refused: a short hash, a missing entry, two different lines
# for one entry, an entry outside the range, a missing record directory, a results.tsv without the entry
# (exit 2), and a line the redact check flags (exit 1); none of them prints or writes a README.
# An Armadillo-X2 slice (rows53-54 from the fixture's x2-lines.txt and x2-results.tsv: board.sh x2 lines, '-' in
# begun) says it was measured on the Armadillo-X2, names records/x2 and the X2 commands, passes merge --check
# --partial alone and beside the Verdin slice, takes --run-date for the Run lines, and lines of both boards in one
# slice are refused.
# Reset and hang rows (--scan, x2-faults-*.txt): marker-led README lines, counted by report.py's fault_events.
# A record's meta.txt (case 7: fake X2 records, a ping-less return and a refused jump) is copied as eNN.meta.txt
# with the reader keys only, redacted; times.py's fallback then times the ping-less entry from the copy.
# --campaign's entry table (case 10, in a scratch git repository holding copies of the tools): without --table it is
# --commit's, for a commit git cannot give the working tree's with one message, and an explicit --table wins.
# The table and the mustpass list the tools read are the frozen copies under tools/cts/testdata/imx8mp-gles3-e2e/
# tools/cts/ (the ones the fixture slices ran against), never the live ones.
# --variant WORD (case 11): variant=WORD in slice.txt in the --out and --campaign forms and a README line, the rest of
# the output the same bytes as without it; a bad word and a form without slice.txt are refused.
# Host only, no argument; scratch under $TMPDIR (else the current directory), never /tmp.
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
tool=$here/imx8mp-gles3-slice.py
merge=$here/imx8mp-gles3-merge.py
redact=$here/imx8mp-gles3-redact.py
slice=$here/testdata/imx8mp-gles3-slice
full=9bc82915e06367b46e3a62b644dbf2bb659d72ad
base=${TMPDIR:-$PWD}
case "$(cd "$base" && pwd -P)" in /tmp | /tmp/* | /var/tmp | /var/tmp/*) echo "slice-selftest: refusing scratch under /tmp; set TMPDIR" >&2; exit 2 ;; esac
tmp=$(mktemp -d "$base/gles3-slice-selftest.XXXXXX") || exit 2
trap 'rm -rf "$tmp"' EXIT
FROZEN=$here/testdata/imx8mp-gles3-e2e/tools/cts
TABLE=$FROZEN/imx8mp-gles3-tree.txt
MUST=$tmp/gles3-mustpass.txt
gzip -dc "$FROZEN/gles3-mustpass.txt.gz" > "$MUST" || exit 2
export TABLE MUST
nok=0 nfail=0
ok() { echo "ok: $*"; nok=$((nok + 1)); }
bad() { echo "FAIL: $*" >&2; nfail=$((nfail + 1)); }
run() { python3 -I "$tool" --table "$TABLE" --mustpass "$MUST" "$@"; }
# The frozen 9bc82915 record of e26 is truly short (500 of its 623 mustpass cases began, verdict=done), which
# merge.py --check refuses; complete_e26 makes a scratch copy of it whole for the checks of the slice's form.
complete_e26() { awk -F'\t' 'BEGIN { OFS = "\t" } $1 == 26 && $3 == 500 { $3 = 623; $4 += 123 } { print }' "$1" > "$1.e26" && mv "$1.e26" "$1"; }
vlines() { grep -E '^board\.sh imx8mp e[0-9]+ rc=' "$1"; }

# 1. the fixture rows17-34 slice (entries 16-33), rebuilt. Its README quotes e26 a second time (the rerun, with
# another uptime): the first line of each entry is the one in its fenced verdict block.
vlines "$slice/README.md" | awk '!seen[$3]++' > "$tmp/lines.txt"
{
	cat "$tmp/lines.txt"
	echo "imx8mp: e18 page 0 of 12"
	sed -n 's/^\(board\.sh imx8mp e18\) \(rc=.*\)$/\1-p0 \2/p' "$tmp/lines.txt"
	sed -n 's/^\(board\.sh imx8mp e18\) \(rc=.*\)$/\1-p1 \2/p' "$tmp/lines.txt"
	sed 's/^/  /' "$tmp/lines.txt"
} > "$tmp/stdout.txt"
mkdir -p "$tmp/a/runs/20261115-1010-e16-0123abcd"
for e in $(seq 17 33); do mkdir -p "$tmp/a/runs/20261115-1010-e$e-0123abcd"; done
if run --commit $full --rows 17-34 --date 2026-11-15 --lines "$tmp/stdout.txt" --results "$slice/results.tsv" \
	--records "$tmp/a/runs" --out "$tmp/a/slice" > "$tmp/a.log" 2>&1; then
	ok "rows17-34 written"
else
	bad "rows17-34 refused: $(cat "$tmp/a.log")"
fi
cp "$slice/results.tsv" "$slice/rows.md" "$tmp/a/slice/"
vlines "$tmp/a/slice/README.md" > "$tmp/out.txt"
cmp -s "$tmp/lines.txt" "$tmp/out.txt" && [ "$(wc -l < "$tmp/out.txt")" = 18 ] \
	&& ok "18 verdict lines, verbatim and in entry order" || bad "verdict lines differ from the committed README's"
grep -q "^commit $full\$" "$tmp/a/slice/README.md" && ok "40-hex commit line" || bad "no 40-hex commit line"
grep -q -- '-p[0-9]' "$tmp/out.txt" && bad "a page line was copied" || ok "page lines not copied"
grep -q '^| e18 | 0 | done | absent | 54s | 25s | 2 | ' "$tmp/a/slice/README.md" \
	&& ok "per-entry row: back_after, uptime, 2 pages" || bad "per-entry row of e18"
grep -q '^Records (gitignored): `records/imx8mp/runs`\.$' "$tmp/a/slice/README.md" \
	&& ok "records named by their last component" || bad "records line"
python3 -I "$merge" --table "$TABLE" --mustpass "$MUST" --notpass --partial "$tmp/a/slice" > "$tmp/n1.txt" 2>/dev/null
python3 -I "$merge" --table "$TABLE" --mustpass "$MUST" --notpass --partial "$slice" > "$tmp/n2.txt" 2>/dev/null
[ -s "$tmp/n1.txt" ] && cmp -s "$tmp/n1.txt" "$tmp/n2.txt" \
	&& ok "merge --notpass equals the committed slice's" || bad "merge --notpass differs from the committed slice's"
python3 -I "$merge" --table "$TABLE" --mustpass "$MUST" --check --partial "$tmp/a/slice" > "$tmp/m.txt" 2>&1
[ $? = 1 ] && grep -q '^FAIL: e26: begun 500 of 623 mustpass' "$tmp/m.txt" \
	&& ok "merge --check refuses the recorded short e26" || bad "merge --check passed a short e26: $(cat "$tmp/m.txt")"
complete_e26 "$tmp/a/slice/results.tsv"
python3 -I "$merge" --table "$TABLE" --mustpass "$MUST" --check --partial "$tmp/a/slice" > "$tmp/m.txt" 2>&1 \
	&& ok "merge --check --partial passes" || bad "merge --check: $(cat "$tmp/m.txt")"
python3 -I "$redact" --check "$tmp/a/slice/README.md" > "$tmp/r.txt" 2>&1 \
	&& ok "redact --check passes" || bad "redact --check: $(cat "$tmp/r.txt")"
ls -A "$tmp/a/slice" | grep -q '^\.\|\.part$' && bad "scratch left beside the README" || ok "no scratch left"
run --commit $full --rows 17-34 --date 2026-11-15 --lines - --results "$slice/results.tsv" \
	--records "$tmp/a/runs" < "$tmp/stdout.txt" > "$tmp/stdout.md" 2> "$tmp/s.log" \
	&& cmp -s "$tmp/stdout.md" "$tmp/a/slice/README.md" && ok "stdout form (lines on stdin) equals the written README" \
	|| bad "stdout form: $(cat "$tmp/s.log")"

# 2. a one-row slice, rows58 = entry 57 (no committed slice has it: e16's line renamed, a results.tsv with
# only row 57 filled and every other row '-', as board.sh tally writes it)
sed -n 's/^\(board\.sh imx8mp\) e16 /\1 e57 /p' "$tmp/lines.txt" > "$tmp/one.txt"
mkdir -p "$tmp/b"
awk -F'\t' 'BEGIN { OFS = "\t" } /^#/ { print; next }
	{ if ($1 == 57) print $1, $2, 134, 133, 1, 0, 0, 0, "dEQP-GLES3.x.y"; else print $1, $2, "-", "-", "-", "-", "-", "-", "-" }' \
	"$slice/results.tsv" > "$tmp/b/results.tsv"
run --commit $full --rows 58 --date 2026-11-15 --lines "$tmp/one.txt" --results "$tmp/b/results.tsv" --out "$tmp/b" \
	> "$tmp/b.log" 2>&1 && ok "rows58 written" || bad "rows58 refused: $(cat "$tmp/b.log")"
grep -q '^# i\.MX8MP dEQP-GLES3 table image es3-9bc82915, rows 58 (entry 57)$' "$tmp/b/README.md" \
	&& ok "rows58: the title names entry 57" || bad "rows58 title"
grep -q '^- e57: 1 failing: dEQP-GLES3\.x\.y$' "$tmp/b/README.md" && ok "rows58: not-pass list" || bad "rows58 not-pass list"
python3 -I "$merge" --table "$TABLE" --mustpass "$MUST" --check --partial "$tmp/b" > "$tmp/m.txt" 2>&1 \
	&& ok "rows58: merge --check --partial passes" || bad "rows58 merge --check: $(cat "$tmp/m.txt")"
python3 -I "$redact" --check "$tmp/b/README.md" > "$tmp/r.txt" 2>&1 \
	&& ok "rows58: redact --check passes" || bad "rows58 redact --check: $(cat "$tmp/r.txt")"
python3 -I "$here/imx8mp-gles3-times.py" --table "$TABLE" --mustpass "$MUST" --tsv "$tmp/b" 2>/dev/null | grep -q "	e57	68	" \
	&& ok "rows58: times.py reads 93s - 25s" || bad "rows58: times.py"

# 3. refusals: exit 2 (exit 1 for a redact hit), nothing printed and no README written
refuse() { # name want_rc args...
	local n=$1 want=$2 rc
	shift 2
	rm -rf "$tmp/c"
	run "$@" --out "$tmp/c" > "$tmp/o.txt" 2> "$tmp/e.txt"
	rc=$?
	if [ "$rc" = "$want" ] && [ ! -s "$tmp/o.txt" ] && [ ! -e "$tmp/c/README.md" ] && [ -s "$tmp/e.txt" ]; then
		ok "$n refused: rc $want, nothing written"
	else
		bad "$n: rc $rc (want $want), $(cat "$tmp/e.txt")"
	fi
}
refuse "short hash" 2 --commit 9bc82915 --rows 58 --date 2026-11-15 --lines "$tmp/one.txt"
refuse "upper-case hash" 2 --commit "$(tr a-f A-F <<< $full)" --rows 58 --date 2026-11-15 --lines "$tmp/one.txt"
refuse "missing entry" 2 --commit $full --rows 57-58 --date 2026-11-15 --lines "$tmp/one.txt"
sed 's/back_after=93s/back_after=94s/' "$tmp/one.txt" > "$tmp/rerun.txt"
refuse "duplicate entry" 2 --commit $full --rows 58 --date 2026-11-15 --lines "$tmp/one.txt" --lines "$tmp/rerun.txt"
refuse "entry outside the range" 2 --commit $full --rows 59 --date 2026-11-15 --lines "$tmp/one.txt"
refuse "bad rows" 2 --commit $full --rows 58-57 --date 2026-11-15 --lines "$tmp/one.txt"
refuse "no record directory" 2 --commit $full --rows 58 --date 2026-11-15 --lines "$tmp/one.txt" --records "$tmp/a/runs"
grep -v '^57	' "$tmp/b/results.tsv" > "$tmp/no57.tsv"
refuse "results without the entry" 2 --commit $full --rows 58 --date 2026-11-15 --lines "$tmp/one.txt" \
	--results "$tmp/no57.tsv"
addr="192.0.2"".7"
sed "s/\$/ host=$addr/" "$tmp/one.txt" > "$tmp/leak.txt"
refuse "an address in a line" 1 --commit $full --rows 58 --date 2026-11-15 --lines "$tmp/leak.txt"

# 4. the optional inputs: the default output is the same file as before (section 1's README, without them), and a
# draft with --artefacts, --preflight and --window has the What ran and Console sections, no path, and passes the
# redact check and merge --check --partial
pre=$tmp/ws"/out"
{
	printf '16443032 %064d %s/es3-9bc82915/zephyr/zephyr.bin\n' 1 "$pre"
	printf '38164 %064d %s/es3-9bc82915.table.conf\n' 2 "$pre"
	printf '132944 %064d %s/deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a\n' 3 "$pre"
	echo '# CONFIG_DEQP_REPORT_ES2 is not set'
	echo 'Memory region         Used Size  Region Size  %age Used'
	echo '             RAM:     222568 KB       256 MB     84.90%'
} > "$tmp/art.txt"
{ for i in 1 2 3; do echo "  ok   check $i ($pre/es3-9bc82915/zephyr/zephyr.bin)"; done; echo "preflight: all ok"; } > "$tmp/pre.txt"
run --commit $full --rows 17-34 --date 2026-11-15 --lines "$tmp/stdout.txt" --results "$slice/results.tsv" \
	--records "$tmp/a/runs" > "$tmp/plain.md" 2>&1
# the X2 campaign's slice name 2026-11-imx8mp-gles3-x2-<hash8>-rowsAA-BB is taken from --out; another --out is not
h8=${full:0:8}
for nm in 2026-11-imx8mp-gles3-x2-$h8-rows53-54 2026-11-28-imx8mp-gles3-$h8-rows53-54; do
	run --commit $full --rows 53-54 --date 2026-11-28 --lines "$slice/x2-lines.txt" --results "$slice/x2-results.tsv" \
		--out "$tmp/n/$nm" > "$tmp/n.log" 2>&1 || bad "x2 name $nm: refused: $(cat "$tmp/n.log")"
	grep -qF "\`$nm\`, rows 53-54 of" "$tmp/n/$nm/README.md" && grep -q '^commit '$full'$' "$tmp/n/$nm/README.md" \
		&& ok "x2: --out $nm names the slice and the README keeps the commit" || bad "x2: slice name $nm"
done
for nm in 2026-11-imx8mp-gles3-x2-$h8-rows53-55 2026-11-imx8mp-gles3-x2-0123abcd-rows53-54 scratch; do
	run --commit $full --rows 53-54 --date 2026-11-28 --lines "$slice/x2-lines.txt" --results "$slice/x2-results.tsv" \
		--out "$tmp/n/$nm" > "$tmp/n.log" 2>&1
	grep -qF '`2026-11-28-imx8mp-gles3-'$h8'-rows53-54`' "$tmp/n/$nm/README.md" \
		&& ok "x2: --out $nm (other rows, commit or form) is not taken as the name" || bad "x2: slice name for --out $nm"
done
run --commit $full --rows 58 --date 2026-11-15 --lines "$tmp/one.txt" --out "$tmp/n/2026-11-imx8mp-gles3-x2-$h8-rows58-58" > "$tmp/n.log" 2>&1
grep -qF '`2026-11-15-imx8mp-gles3-'$h8'-rows58-58`' "$tmp/n/2026-11-imx8mp-gles3-x2-$h8-rows58-58/README.md" \
	&& ok "Verdin: the slice name never comes from --out" || bad "Verdin: slice name taken from --out"
cmp -s "$tmp/plain.md" "$tmp/a/slice/README.md" && ok "default output unchanged without the new options" \
	|| bad "default output differs"
grep -q '^## What ran\|^## Console' "$tmp/plain.md" && bad "default output has the new sections" || ok "default has no new sections"
mkdir -p "$tmp/d"
run --commit $full --rows 17-34 --date 2026-11-15 --lines "$tmp/stdout.txt" --results "$slice/results.tsv" \
	--artefacts "$tmp/art.txt" --preflight "$tmp/pre.txt" --window 20:46/21:33 --out "$tmp/d" > "$tmp/d.log" 2>&1 \
	&& ok "draft with the new options written" || bad "draft with the new options refused: $(cat "$tmp/d.log")"
cp "$slice/results.tsv" "$slice/rows.md" "$tmp/d/"
d=$tmp/d/README.md
grep -q '^## What ran$' "$d" && grep -q '^## Console$' "$d" && ok "What ran and Console sections" || bad "sections missing"
grep -q 'not captured, recoveries not observed' "$d" && ok "console: not captured" || bad "console text"
grep -q '^Run 2026-11-15, 20:46-21:33 UTC' "$d" && ok "window written" || bad "window"
grep -q '^16443032 0*1 es3-9bc82915/zephyr/zephyr.bin$' "$d" && grep -q '^132944 0*3 deqp-stage1-gles3/build/' "$d" \
	&& ok "artefact lines cut below IMX8MP_OUT" || bad "artefact lines"
grep -q 'RAM:     222568 KB' "$d" && ok "memory line kept" || bad "memory line"
grep -q '3 `ok` lines, `preflight: all ok`' "$d" && ok "preflight result" || bad "preflight result"
grep -q 'TREE_ROWS=16-33 TREE_IMAGE=\$IMX8MP_OUT/es3-9bc82915/' "$d" && ok "commands with knob names" || bad "commands"
grep -qF "$pre" "$d" && bad "a path was copied" || ok "no path copied"
python3 -I "$redact" --check "$d" > "$tmp/r.txt" 2>&1 && ok "new-options draft passes redact --check" || bad "redact: $(cat "$tmp/r.txt")"
complete_e26 "$tmp/d/results.tsv"
python3 -I "$merge" --table "$TABLE" --mustpass "$MUST" --check --partial "$tmp/d" > "$tmp/m.txt" 2>&1 && ok "new-options draft: merge --check passes" \
	|| bad "new-options merge --check: $(cat "$tmp/m.txt")"
refuse "bad window" 2 --commit $full --rows 58 --date 2026-11-15 --lines "$tmp/one.txt" --window 25:00/26:00
refuse "empty artefacts" 2 --commit $full --rows 58 --date 2026-11-15 --lines "$tmp/one.txt" --artefacts "$tmp/pre.txt"

# 5. an Armadillo-X2 slice, rows53-54 (entries 52-53): the fixture's x2-lines.txt (board.sh x2 verdict lines, a page
# line, the run's "===" lines) and x2-results.tsv (three-word records: '-' in begun and noresult)
mkdir -p "$tmp/x/runs/20261128-0102-e52-89abcdef" "$tmp/x/runs/20261128-0109-e53-89abcdef"
run --commit $full --rows 53-54 --date 2026-11-16 --lines "$slice/x2-lines.txt" --results "$slice/x2-results.tsv" \
	--records "$tmp/x/runs" --out "$tmp/x/slice" > "$tmp/x.log" 2>&1 && ok "x2 rows53-54 written" \
	|| bad "x2 rows53-54 refused: $(cat "$tmp/x.log")"
cp "$slice/x2-results.tsv" "$tmp/x/slice/results.tsv"
x=$tmp/x/slice/README.md
grep -qF 'measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec)' "$x" \
	&& ok "x2: the README says measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL)" || bad "x2: no measured-on line"
grep -qx 'Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.' "$x" \
	&& ok "x2: the README states the board, not the Verdin" || bad "x2: no 'not the Verdin i.MX8MP' line"
grep -q 'not the Verdin i.MX8MP' "$tmp/a/slice/README.md" && bad "verdin: the X2 board line was written" \
	|| ok "verdin: no X2 board line"
grep -q "owner's decision of 2026-11-27" "$x" && ok "x2: the owner's decision named" || bad "x2: no owner's decision"
grep -q 'Toradex Verdin iMX8M Plus (GC7000UL): the slice' "$x" && bad "x2: the Verdin sentence was written" \
	|| ok "x2: no Verdin run sentence"
[ "$(grep -c '^board\.sh x2 e5[23] rc=0 verdict=done boot=kexec-dev DEV ' "$x")" = 2 ] \
	&& ok "x2: two verdict lines, verbatim" || bad "x2: verdict lines"
grep -q 'e53-p0' "$x" && bad "x2: a page line was copied" || ok "x2: page lines not copied"
grep -q '^| e53 | 0 | done | absent | 38s | - | 1 | - | 132 | 2 | 0 | 0 | - |$' "$x" \
	&& ok "x2: per-entry row (no uptime, one page, begun and none '-')" || bad "x2: per-entry row of e53"
grep -q '^Records (gitignored): `records/x2/runs`\.$' "$x" && ok "x2: records under records/x2" || bad "x2: records line"
python3 -I "$merge" --table "$TABLE" --mustpass "$MUST" --check --partial "$tmp/x/slice" > "$tmp/m.txt" 2>&1 \
	&& ok "x2: merge --check --partial passes" || bad "x2: merge --check: $(cat "$tmp/m.txt")"
python3 -I "$merge" --table "$TABLE" --mustpass "$MUST" --check --partial "$tmp/a/slice" "$tmp/x/slice" > "$tmp/m.txt" 2>&1 \
	&& ok "x2: a Verdin slice and an X2 slice of one commit merge" || bad "x2: Verdin+X2 merge --check: $(cat "$tmp/m.txt")"
python3 -I "$redact" --check "$x" > "$tmp/r.txt" 2>&1 && ok "x2: redact --check passes" || bad "x2: redact: $(cat "$tmp/r.txt")"
python3 -I "$here/imx8mp-gles3-times.py" --table "$TABLE" --mustpass "$MUST" --tsv "$tmp/x/slice" 2>/dev/null | grep -q "	e53	" \
	&& ok "x2: times.py reads the X2 lines" || bad "x2: times.py"
pre2=$tmp/ws2"/out"
{
	printf '16443032 %064d %s/x2/es3-9bc82915/zephyr/zephyr.bin\n' 1 "$pre2"
	printf '132944 %064d %s/deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a\n' 3 "$pre2"
} > "$tmp/art2.txt"
mkdir -p "$tmp/y"
run --commit $full --rows 53-54 --date 2026-11-16 --lines "$slice/x2-lines.txt" --results "$slice/x2-results.tsv" \
	--artefacts "$tmp/art2.txt" --preflight "$tmp/pre.txt" --window 01:00/01:15 --out "$tmp/y" > "$tmp/y.log" 2>&1 \
	&& ok "x2 draft with the new options written" || bad "x2 draft refused: $(cat "$tmp/y.log")"
y=$tmp/y/README.md
grep -q '^16443032 0*1 x2/es3-9bc82915/zephyr/zephyr.bin$' "$y" && ok "x2: artefact path cut below IMX8MP_OUT, x2/ kept" \
	|| bad "x2: artefact line"
grep -q 'imx8mp-gles3-artefacts.sh x2/es3-9bc82915' "$y" && grep -q 'imx8mp-gles3-preflight.sh --board x2 --commit' "$y" \
	&& ok "x2: artefacts and preflight commands name the X2" || bad "x2: artefacts/preflight command lines"
grep -q 'TREE_ROWS=52-53 TREE_IMAGE=\$IMX8MP_OUT/x2/es3-9bc82915/zephyr/zephyr.bin IMX8MP_BOARD=x2' "$y" \
	&& grep -q 'imx8mp-gles3-board.sh tree \$REC$' "$y" && grep -q 'records/x2/<YYYYMMDD-HHMM>-es3-9bc82915-rows53-54-<image sha8>' "$y" \
	&& ! grep -q 'BOARD_BOOT=uboot-mmc' "$y" \
	&& ok "x2: the run commands are the X2's" || bad "x2: run commands"
grep -qF "$pre2" "$y" && bad "x2: a path was copied" || ok "x2: no path copied"
{ cat "$tmp/one.txt"; cat "$slice/x2-lines.txt"; } > "$tmp/mixed.txt"
grep -q '^Run 2026-11-16, 01:00-01:15 UTC' "$y" && ok "x2: without --run-date the Run line takes --date" || bad "x2: Run line"
run --commit $full --rows 53-54 --date 2026-11-16 --run-date 2026-11-28 --lines "$slice/x2-lines.txt" --window 01:00/01:15 \
	--results "$slice/x2-results.tsv" > "$tmp/z.md" 2> "$tmp/z.log"
grep -q '^Run 2026-11-28, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL)' "$tmp/z.md" && grep -q '^Run 2026-11-28, 01:00-01:15 UTC' "$tmp/z.md" \
	&& grep -q '`2026-11-16-imx8mp-gles3-9bc82915-rows53-54`' "$tmp/z.md" \
	&& ok "x2: --run-date in the Run lines, --date in the slice name" || bad "x2: --run-date: $(cat "$tmp/z.log")"
refuse "bad run date" 2 --commit $full --rows 58 --date 2026-11-15 --run-date 28-11-2026 --lines "$tmp/one.txt"
refuse "lines of both boards" 2 --commit $full --rows 53-58 --date 2026-11-16 --lines "$tmp/mixed.txt"
# the X2 campaign's slice name 2026-11-imx8mp-gles3-x2-<hash8>-rowsAA-BB is taken from --out; another --out is not
h8=${full:0:8}
for nm in 2026-11-imx8mp-gles3-x2-$h8-rows53-54 2026-11-28-imx8mp-gles3-$h8-rows53-54; do
	run --commit $full --rows 53-54 --date 2026-11-28 --lines "$slice/x2-lines.txt" --results "$slice/x2-results.tsv" \
		--out "$tmp/n/$nm" > "$tmp/n.log" 2>&1 || bad "x2 name $nm: refused: $(cat "$tmp/n.log")"
	grep -qF "\`$nm\`, rows 53-54 of" "$tmp/n/$nm/README.md" && grep -q '^commit '$full'$' "$tmp/n/$nm/README.md" \
		&& ok "x2: --out $nm names the slice and the README keeps the commit" || bad "x2: slice name $nm"
done
for nm in 2026-11-imx8mp-gles3-x2-$h8-rows53-55 2026-11-imx8mp-gles3-x2-0123abcd-rows53-54 scratch; do
	run --commit $full --rows 53-54 --date 2026-11-28 --lines "$slice/x2-lines.txt" --results "$slice/x2-results.tsv" \
		--out "$tmp/n/$nm" > "$tmp/n.log" 2>&1
	grep -qF '`2026-11-28-imx8mp-gles3-'$h8'-rows53-54`' "$tmp/n/$nm/README.md" \
		&& ok "x2: --out $nm (other rows, commit or form) is not taken as the name" || bad "x2: slice name for --out $nm"
done
run --commit $full --rows 58 --date 2026-11-15 --lines "$tmp/one.txt" --out "$tmp/n/2026-11-imx8mp-gles3-x2-$h8-rows58-58" > "$tmp/n.log" 2>&1
grep -qF '`2026-11-15-imx8mp-gles3-'$h8'-rows58-58`' "$tmp/n/2026-11-imx8mp-gles3-x2-$h8-rows58-58/README.md" \
	&& ok "Verdin: the slice name never comes from --out" || bad "Verdin: slice name taken from --out"
cmp -s "$tmp/plain.md" "$tmp/a/slice/README.md" && ok "Verdin README unchanged by the X2 support" || bad "Verdin README changed"
# the name slices.py check holds an X2 slice to from 2026-12-07, <date>-x2-gles3-<hash8>-rowsAA-BB, is taken from --out
# like the older form, --out also gets a slice.txt (board=x2), and with results.tsv beside it `slices.py cases` and
# `slices.py check` accept the directory; the older forms write no slice.txt
nn=2026-12-08-x2-gles3-$h8-rows53-54
run --commit $full --rows 53-54 --date 2026-12-08 --lines "$slice/x2-lines.txt" --results "$slice/x2-results.tsv" \
	--out "$tmp/n/$nn" > "$tmp/n.log" 2>&1 && ok "x2: --out $nn written" || bad "x2: --out $nn refused: $(cat "$tmp/n.log")"
grep -qF "\`$nn\`" "$tmp/n/$nn/README.md" && grep -q "^commit $full\$" "$tmp/n/$nn/README.md" \
	&& ok "x2: --out $nn names the slice and the README keeps the commit" || bad "x2: slice name $nn"
grep -qx 'board=x2' "$tmp/n/$nn/slice.txt" && grep -qx "date=2026-12-08" "$tmp/n/$nn/slice.txt" \
	&& ok "x2: slice.txt board=x2 and the name's date" || bad "x2: slice.txt of $nn"
cp "$slice/x2-results.tsv" "$tmp/n/$nn/results.tsv"
python3 -I "$here/slices.py" cases "$tmp/n/$nn" > "$tmp/sc.txt" 2>&1 && python3 -I "$here/slices.py" check "$tmp/n/$nn" > "$tmp/sc.txt" 2>&1 \
	&& ok "x2: slices.py check accepts $nn" || bad "x2: slices.py check $nn: $(cat "$tmp/sc.txt")"
[ ! -e "$tmp/n/2026-11-imx8mp-gles3-x2-$h8-rows53-54/slice.txt" ] && ok "x2: the older name writes no slice.txt" || bad "x2: slice.txt beside the older name"
for bad_nm in 2026-12-08-x2-gles3-$h8-rows53-55 2026-12-08-x2-gles3-0123abcd-rows53-54; do
	run --commit $full --rows 53-54 --date 2026-12-08 --lines "$slice/x2-lines.txt" --results "$slice/x2-results.tsv" \
		--out "$tmp/n/$bad_nm" > "$tmp/n.log" 2>&1
	[ ! -e "$tmp/n/$bad_nm/slice.txt" ] && ok "x2: --out $bad_nm (other rows or commit) writes no slice.txt" || bad "x2: slice.txt for $bad_nm"
done

# 6. one reset row and one hang row (x2-faults-lines.txt: e52 ends on a WDOG1 window (back_after 612s, the scan's
# NO FINISH kind "watchdog end", with its last case), e53 is verdict=no_record): the README carries a marker-led line
# for each, `WDOG1 e52 ...` and `Hang: e53 ...`, and imx8mp-gles3-report.py counts 1 reset and 1 hang, none unknown.
# A done_with_resets row with a count is a GPU recovery, not a WDOG1 reset: a Recovery line, which report.py counts and
# causes.py attributes; a row that recovered and did not finish has both lines.
f=$tmp/f
run --commit $full --rows 53-54 --date 2026-11-16 --lines "$slice/x2-faults-lines.txt" --results "$slice/x2-results.tsv" \
	--scan "$slice/x2-faults-scan.txt" --out "$f" > "$tmp/f.log" 2>&1 && ok "fault slice written" || bad "fault slice refused: $(cat "$tmp/f.log")"
cp "$slice/x2-results.tsv" "$f/results.tsv"
grep -q '^- WDOG1 e52: .*back_after=612s.*; last case dEQP-GLES3\.functional\.state_query\.integers\.max_texture_size$' "$f/README.md" \
	&& ok "fault: WDOG1 e52 line with the last case" || bad "fault: WDOG1 e52 line"
grep -q '^- Hang: e53: .*verdict=no_record' "$f/README.md" && ok "fault: Hang e53 line" || bad "fault: Hang e53 line"
grep -qF 'measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec)' "$f/README.md" \
	&& ok "fault: still says measured on the Armadillo-X2" || bad "fault: no measured-on line"
cat > "$tmp/count.py" <<'PYEOF'
import importlib.util, sys
sp = importlib.util.spec_from_file_location('rep', sys.argv[1])
m = importlib.util.module_from_spec(sp)
sp.loader.exec_module(m)
resets, hangs, short, unnamed = m.fault_events([sys.argv[2]], [])
print(len(resets), len(hangs), len(unnamed))
PYEOF
[ "$(python3 -I "$tmp/count.py" "$here/imx8mp-gles3-report.py" "$f")" = "1 1 0" ] \
	&& ok "report.py counts 1 reset and 1 hang, none unknown" || bad "report.py count: $(python3 -I "$tmp/count.py" "$here/imx8mp-gles3-report.py" "$f" 2>&1)"
python3 -I "$redact" --check "$f/README.md" > "$tmp/r.txt" 2>&1 && ok "fault: redact --check passes" || bad "fault: redact: $(cat "$tmp/r.txt")"
python3 -I "$merge" --table "$TABLE" --mustpass "$MUST" --check --partial "$f" > "$tmp/m.txt" 2>&1 && bad "fault: merge --check passed a no_record row" \
	|| ok "fault: merge --check still refuses the not-clean row (as it must)"
sed -e '/ e52 /s/rc=0 verdict=done /rc=4 verdict=done_with_resets /' -e '/ e52 /s/resets=absent/resets=2/' \
	-e '/ e53 /s/rc=1 verdict=no_record /rc=0 verdict=done /' -e '/ e53 /s/resets=absent/resets=0/' \
	"$slice/x2-faults-lines.txt" > "$tmp/f2.txt"
run --commit $full --rows 53-54 --date 2026-11-16 --lines "$tmp/f2.txt" --results "$slice/x2-results.tsv" --out "$tmp/f2" \
	> "$tmp/f2.log" 2>&1 || bad "fault: recovery slice refused: $(cat "$tmp/f2.log")"
grep -q '^- Recovery e52: 2 GPU recoveries in the entry, which went on to its end (rc=4 verdict=done_with_resets resets=2 ' "$tmp/f2/README.md" \
	&& ! grep -q '^- WDOG1\|^- Hang\|ended on a WDOG1' "$tmp/f2/README.md" \
	&& ok "fault: a recovery count is a GPU recovery line, not a WDOG1 reset" || bad "fault: recovery line: $(grep '^- ' "$tmp/f2/README.md")"
[ "$(python3 -I "$tmp/count.py" "$here/imx8mp-gles3-report.py" "$tmp/f2")" = "1 0 0" ] \
	&& ok "report.py counts the recovery line as a reset" || bad "report.py count of a recovery line"
python3 -I "$here/imx8mp-gles3-causes.py" "$tmp/f2" > "$tmp/ca.txt" 2>&1
[ "$(cut -f1,2 "$tmp/ca.txt" | tr '\t' ' ')" = "Recovery e52" ] && ok "causes.py reads the line as Recovery" || bad "causes.py: $(cat "$tmp/ca.txt")"
run --commit $full --rows 53-54 --date 2026-11-16 --lines "$tmp/f2.txt" --scan "$slice/x2-faults-scan.txt" > "$tmp/f3.md" 2>&1
grep -q '^- Recovery e52: 2 GPU recoveries in the entry (' "$tmp/f3.md" && grep -q '^- WDOG1 e52: .*; last case dEQP-' "$tmp/f3.md" \
	&& ok "fault: recoveries and a watchdog stop of one entry give both lines" || bad "fault: both lines: $(grep '^- ' "$tmp/f3.md")"
grep -v 'NO FINISH' "$slice/x2-faults-scan.txt" > "$tmp/noscan.txt"
grep -q '^- WDOG1' <(run --commit $full --rows 53-54 --date 2026-11-16 --lines "$tmp/f2.txt" --scan "$tmp/noscan.txt" 2>&1) \
	&& bad "fault: WDOG1 line without a run that did not finish" || ok "fault: no WDOG1 line without a run that did not finish"
grep -q '^## Resets and hangs' "$tmp/x/slice/README.md" && bad "a clean slice has the fault section" || ok "a clean slice has no fault section"

# 7. each entry's board.sh meta.txt is copied beside the README as eNN.meta.txt, with its .license: the reader keys only, redacted.
# Fake X2 records: e52 came back without ping (back_after=?s in its verdict line; two run directories, the later
# counts), e53's jump was refused, both with lines a slice must not carry (a login, an address, a container, a
# console path). imx8mp-gles3-times.py then times e52 from the copy (88 s) and skips e53.
# The login and the address are put together here, so that this file holds neither (tools/release/redaction-scan.py
# reads every tracked file).
g=$tmp/g
glogin="root""@armadillo"
gaddr="10.20.30"; gaddr=$gaddr.40
mkdir -p "$g/runs/20261128-0050-e52-89abcdef" "$g/runs/20261128-0102-e52-89abcdef" "$g/runs/20261128-0109-e53-89abcdef" \
	"$g/runs/20261128-0120-e54-89abcdef" "$g/runs/20261128-0130-e99-89abcdef"
printf 't_reboot=5\njump=ok\nback=0\n' > "$g/runs/20261128-0050-e52-89abcdef/meta.txt"
{
	printf 'board=x2\nhost=%s\nconsole=serial device /dev/ttyUSB3: console.txt\ncontainers_stopped=demo_app\n' "$glogin"
	printf 't_reboot=100\njump=ok\nlost=1\nlost=12\nback=1\nt_back=190\nrc_cycle=0\nup=%s\n' "$gaddr"
	printf 'timeline=jump 0s, ping n/a (no reply from %s; a new boot_id over ssh is the return), ssh back 88s, route --crash\n' "$gaddr"
	printf 'ended=2026-11-28 01:05:00\n'
} > "$g/runs/20261128-0102-e52-89abcdef/meta.txt"
printf 'board=x2\njump=refused\nrefused_rc=3\nrefused=loader refused: %s kexec -p\nended=2026-11-28 01:09:30\n' "$glogin" \
	> "$g/runs/20261128-0109-e53-89abcdef/meta.txt"
printf 'jump=ok\nback=1\n' > "$g/runs/20261128-0130-e99-89abcdef/meta.txt"
sed -e '/ e52 /s/back_after=41s/back_after=?s/' -e '/ e53 /s/rc=0 verdict=done /rc=3 verdict=refused /' \
	-e '/ e53 /s/ back_after=38s//' "$slice/x2-lines.txt" | grep -v 'e53-p0' > "$tmp/g-lines.txt"
run --commit $full --rows 53-54 --date 2026-11-16 --lines "$tmp/g-lines.txt" --records "$g/runs" --out "$g/slice" \
	> "$tmp/g.log" 2>&1 && ok "meta: slice with records holding a meta.txt written" || bad "meta: refused: $(cat "$tmp/g.log")"
[ -f "$g/slice/e52.meta.txt" ] && [ -f "$g/slice/e53.meta.txt" ] && ok "meta: e52.meta.txt and e53.meta.txt copied" \
	|| bad "meta: no eNN.meta.txt copy"
[ "$(LC_ALL=C ls "$g/slice")" = "$(printf 'README.md\ne52.meta.txt\ne52.meta.txt.license\ne53.meta.txt\ne53.meta.txt.license')" ] \
	&& ok "meta: nothing else in the slice (no copy for a record without meta.txt or outside the rows, no scratch)" \
	|| bad "meta: slice holds: $(ls -A "$g/slice" | tr '\n' ' ')"
lic() { printf 'SPDX-License-Identifier: Apache-2.0\nSPDX-FileCopyrightText: 2026 Signal Slot, Inc.\nRun metadata of our i.MX8MP dEQP-GLES3 slice (rows 53-54 at %s, measured on the Armadillo-X2), written by tools/board.sh x2.\n' "${full:0:8}"; }
cmp -s <(lic) "$g/slice/e52.meta.txt.license" && cmp -s <(lic) "$g/slice/e53.meta.txt.license" \
	&& ok "meta: each copy has its .license (REUSE)" || bad "meta: .license: $(cat "$g/slice/e52.meta.txt.license")"
# --lines - (stdin, which can be read once): the .license still names the board of the lines
run --commit $full --rows 53-54 --date 2026-11-16 --lines - --records "$g/runs" --out "$g/stdin" < "$tmp/g-lines.txt" \
	> "$tmp/g.log" 2>&1 && cmp -s <(lic) "$g/stdin/e52.meta.txt.license" && cmp -s <(lic) "$g/stdin/e53.meta.txt.license" \
	&& ok "meta: lines on stdin give the same .license" || bad "meta: stdin: $(cat "$tmp/g.log" "$g/stdin/e52.meta.txt.license")"
[ "$(cut -d= -f1 "$g/slice/e52.meta.txt" | tr '\n' ' ')" = "t_reboot jump lost back t_back rc_cycle timeline " ] \
	&& grep -qx 'lost=12' "$g/slice/e52.meta.txt" && grep -qx 't_back=190' "$g/slice/e52.meta.txt" \
	&& grep -q '^timeline=.*ssh back 88s' "$g/slice/e52.meta.txt" \
	&& ok "meta: e52 holds the reader keys of the later run directory, the last value of each" || bad "meta: e52 keys: $(cat "$g/slice/e52.meta.txt")"
[ "$(cut -d= -f1 "$g/slice/e53.meta.txt" | tr '\n' ' ')" = "jump refused_rc refused " ] && grep -qx 'jump=refused' "$g/slice/e53.meta.txt" \
	&& grep -qx 'refused_rc=3' "$g/slice/e53.meta.txt" && ok "meta: e53 holds jump=refused, refused_rc and refused" \
	|| bad "meta: e53 keys: $(cat "$g/slice/e53.meta.txt")"
grep -qE "armadillo|${gaddr//./\\.}|ttyUSB|demo_app|^(board|host|console|up|ended)=" "$g/slice"/e5?.meta.txt \
	&& bad "meta: a copy holds a login, an address or a key no reader uses" || ok "meta: logins, addresses and unused keys are not copied"
python3 -I "$redact" --check "$g/slice/e52.meta.txt" "$g/slice/e53.meta.txt" > "$tmp/r.txt" 2>&1 \
	&& ok "meta: redact --check passes on the copies" || bad "meta: redact: $(cat "$tmp/r.txt")"
python3 -I "$redact" --check "$g/slice" > "$tmp/r.txt" 2>&1 && ok "meta: redact --check passes on the slice directory" \
	|| bad "meta: redact (directory): $(cat "$tmp/r.txt")"
python3 -I "$here/imx8mp-gles3-times.py" --table "$TABLE" --mustpass "$MUST" --tsv "$g/slice" > "$tmp/g-times.txt" 2> "$tmp/g-times.err"
grep -q "	e52	88	" "$tmp/g-times.txt" && ok "meta: times.py times the ping-less e52 from e52.meta.txt (88 s)" \
	|| bad "meta: times.py: $(cat "$tmp/g-times.txt" "$tmp/g-times.err")"
run --commit $full --rows 53-54 --date 2026-11-16 --lines "$tmp/g-lines.txt" --records "$g/runs" > "$tmp/g.md" 2>&1
[ -z "$(find "$g/runs" "$PWD" -maxdepth 1 -name 'e5?.meta.txt' 2>/dev/null)" ] && grep -q '^## Verdict lines' "$tmp/g.md" \
	&& ok "meta: without --out no copy is written" || bad "meta: a copy without --out"
[ -z "$(find "$tmp/a/slice" "$tmp/x/slice" -name '*.meta.txt')" ] && ok "meta: records without a meta.txt give no copy" \
	|| bad "meta: a copy from records without meta.txt"

# 7b. the Console section: with a console.txt or console.ts in a run directory and a numeric resets= in the verdict
# lines it says the console was read and gives the recoveries per entry; "not captured" only when no console exists.
k=$tmp/k
mkdir -p "$k/runs/20261128-0102-e52-89abcdef" "$k/runs/20261128-0109-e53-89abcdef"
: > "$k/runs/20261128-0102-e52-89abcdef/console.txt"
: > "$k/runs/20261128-0109-e53-89abcdef/console.ts"
kon() { # name lines: the Console section of a --window draft over the two run directories
	run --commit $full --rows 53-54 --date 2026-11-16 --lines "$2" --records "$k/runs" --window 01:00/01:15 \
		> "$k/$1.md" 2> "$k/$1.log" || bad "console $1: refused: $(cat "$k/$1.log")"
	sed -n '/^## Console$/,$p' "$k/$1.md" | sed -n '/^## Console$/p; /^## Console$/!{/^## /q; p}'
}
sed -e '/ e52 /s/resets=absent/resets=2/' -e '/ e53 /s/resets=absent/resets=0/' "$slice/x2-lines.txt" > "$k/read.txt"
kon read "$k/read.txt" > "$k/s.txt"
grep -q '^The console was read\. ' "$k/s.txt" && grep -qx 'e52 2, e53 0\.' "$k/s.txt" && ! grep -q 'not captured\|not claimed\|No zero' "$k/s.txt" \
	&& ok "console: read, recoveries per entry from the verdict lines" || bad "console read: $(cat "$k/s.txt")"
sed '/ e53 /s/resets=absent/resets=unread/' "$k/read.txt" | sed '/ e53 /s/resets=0/resets=unread/' > "$k/part.txt"
kon part "$k/part.txt" > "$k/s.txt"
grep -qx 'e52 2, e53 not counted (`resets=unread`)\.' "$k/s.txt" && grep -q '^No zero-recovery proof' "$k/s.txt" \
	&& ok "console: an entry without a count is not counted" || bad "console part: $(cat "$k/s.txt")"
kon kept "$slice/x2-lines.txt" > "$k/s.txt"
grep -q '^A console was kept, ' "$k/s.txt" && ! grep -q 'not captured\|The console was read' "$k/s.txt" \
	&& ok "console: kept but uncounted is not 'not captured'" || bad "console kept: $(cat "$k/s.txt")"
rm "$k"/runs/*/console.*
kon none "$slice/x2-lines.txt" > "$k/s.txt"
grep -q '^not captured, recoveries not observed' "$k/s.txt" && ok "console: none exists: not captured" || bad "console none: $(cat "$k/s.txt")"

# 8. --campaign: a one-commit Armadillo-X2 campaign slice, rows53-54 (entries 52-53), from synthetic consoles (one
# per run directory, `HH:MM:SS deqp: <Status> <case>` lines over the entries' mustpass cases, as board.sh keeps them)
# checked against the fixture's x2-results.tsv. The slice is named <date>-imx8mp-gles3-x2-<hash8>-rows53-54, passes
# slices.py check and merge --check --partial, matches the globs of the acceptance checks c1 (*-imx8mp-gles3-*-rows*)
# and c2 (--board imx8mp,x2 --set gles3), and makes the state one commit over an older listed=notpass slice whose
# Fail it passed. An incomplete or foreign console refuses the slice (exit 2, nothing written). No count is pinned:
# the expected numbers come from the table and the mustpass list.
cg=$tmp/camp
cfull=$(git -C "$here" rev-parse HEAD 2>/dev/null) || cfull=
[[ $cfull =~ ^[0-9a-f]{40}$ ]] || cfull=$full
c8=${cfull:0:8}
cname=2026-12-10-imx8mp-gles3-x2-$c8-rows53-54
mkdir -p "$cg/runs/20261210-0100-e52-$c8" "$cg/runs/20261210-0110-e53-$c8" "$cg/tally" "$cg/log"
cp "$slice/x2-results.tsv" "$cg/tally/results.tsv"
printf '| entry | begun |\n|---|---|\n' > "$cg/tally/rows.md"
cat > "$cg/con.py" <<'PYEOF'
# con.py HERE OUT ENTRY [fail=CASE] [drop=N] [pass=CASE] [foreign] [cut=N] [summary=+K] [twice=N]: a synthetic
# console of one entry; with ENTRY 'count:<e,e>' prints the mustpass cases of those entries instead
import importlib.util, os, sys
here, out, what = sys.argv[1:4]
sp = importlib.util.spec_from_file_location('m', os.path.join(here, 'imx8mp-gles3-merge.py'))
m = importlib.util.module_from_spec(sp)
sp.loader.exec_module(m)
table = m.load_table(os.environ['TABLE'])
ents = [int(e) for e in (what[6:] if what.startswith('count:') else what).split(',')]
per = dict(zip(ents, m.entry_cases([table[e] for e in ents], os.environ['MUST'])))
if what.startswith('count:'):
    print(sum(len(per[e]) for e in ents))
    sys.exit(0)
opt = [(a.split('=', 1) + [''])[:2] for a in sys.argv[4:]]
fails = {v for k, v in opt if k == 'fail'}
passes = {v for k, v in opt if k == 'pass'}
o = {k: v for k, v in opt if k not in ('fail', 'pass')}
cases = per[int(what)]
if 'cut' in o:
    cases = cases[:int(o['cut'])]
lines, n = ['01:00:00 *** Booting Zephyr OS ***'], 0
for k, c in enumerate(cases):
    if 'drop' in o and k == int(o['drop']):
        continue
    st = 'Fail' if c in fails and c not in passes else 'Pass'
    # the address in a Fail message is joined at run time: an RFC 1918 literal in the tree is a redaction-scan finding
    lines += ["01:00:01 Test case '%s'.." % c, '01:00:01   %s (%s)' % (st, 'Got %s, expected 7' % '.'.join(('10', '20', '30', '40')) if st == 'Fail' else 'Pass'),
              '01:00:01 deqp: %s %s' % (st, c)]
    if 'twice' in o and k == int(o['twice']):
        lines.append('01:00:01 deqp: %s %s' % ('Fail' if st == 'Pass' else 'Pass', c))
    n += 1
if 'foreign' in o:
    lines.append('01:00:01 deqp: Pass dEQP-GLES3.functional.not_this_entry.x')
    n += 1
if 'cut' in o:
    lines.append('01:00:02 deqp: Pass dEQP-GLES3.functional.sta')     # the capture stopped mid-line
    open(out, 'w').write('\n'.join(lines))
else:
    lines.append('01:00:02 deqp: summary: %d cases begun, %d with a result, 0 without' % (n, n + int(o.get('summary', 0))))
    open(out, 'w').write('\n'.join(lines) + '\n')
PYEOF
con() { python3 -I "$cg/con.py" "$here" "$@"; }
f1=dEQP-GLES3.functional.state_query.texture.texture_2d_array_is_texture
f2=dEQP-GLES3.functional.state_query.texture.texture_2d_array_texture_base_level_gettexparameterf
e52c=$cg/runs/20261210-0100-e52-$c8/console.txt
e53c=$cg/runs/20261210-0110-e53-$c8/console.txt
good() { con "$e52c" 52; con "$e53c" 53 fail=$f1 fail=$f2; }
good
crun() { # out-dir args...: the tool in campaign form on the rows53-54 inputs
	local out=$1
	shift
	run --campaign --commit "$cfull" --rows 53-54 --date 2026-12-10 --lines "$slice/x2-lines.txt" --records "$cg/runs" \
		--results "$cg/tally/results.tsv" --out "$out" "$@"
}
cs=$cg/log/$cname
crun "$cs" > "$tmp/c8.log" 2>&1 && ok "campaign: rows53-54 written" || bad "campaign: refused: $(cat "$tmp/c8.log")"
[ "$(LC_ALL=C ls "$cs" | tr '\n' ' ')" = "README.md cases.tsv rows.md rows.md.license slice.txt tally-results.tsv tally-results.tsv.license " ] \
	&& ok "campaign: README, slice.txt, cases.tsv, the count table as tally-results.tsv, rows.md; no results.tsv, no scratch" \
	|| bad "campaign: the slice holds: $(ls -A "$cs" | tr '\n' ' ')"
cmp -s "$cs/tally-results.tsv" "$cg/tally/results.tsv" && ok "campaign: tally-results.tsv is the tally's results.tsv verbatim" \
	|| bad "campaign: tally-results.tsv differs"
python3 -I "$here/slices.py" check "$cs" > "$tmp/sc.txt" 2>&1 && ok "campaign: slices.py check passes" \
	|| bad "campaign: slices.py check: $(cat "$tmp/sc.txt")"
case "$cs" in */log/*-imx8mp-gles3-*-rows*) ok "campaign: the name matches c1's glob *-imx8mp-gles3-*-rows*" ;;
*) bad "campaign: the name misses c1's glob" ;; esac
for kv in board=x2 set=gles3 commit=$cfull date=2026-12-10 result=cases listed=all; do
	grep -qx "$kv" "$cs/slice.txt" || bad "campaign: slice.txt has no $kv"
done
grep -q '^scope=rows 53-54 of tools/cts/imx8mp-gles3-tree.txt (entries 52-53), measured on the Armadillo-X2' "$cs/slice.txt" \
	&& ok "campaign: slice.txt board=x2 listed=all, scope= says the Armadillo-X2" || bad "campaign: slice.txt scope"
grep -qF "measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL)" "$cs/README.md" && grep -qF "\`$cname\`, rows 53-54 of" "$cs/README.md" \
	&& grep -q 'tally-results.tsv' "$cs/README.md" && ok "campaign: the README says the Armadillo-X2, names the slice and tally-results.tsv" \
	|| bad "campaign: README"
want=$(con - count:52,53)
[ "$(tail -n +5 "$cs/cases.tsv" | wc -l)" = "$want" ] && [ "$(tail -n +5 "$cs/cases.tsv" | cut -f1 | sort -u | wc -l)" = "$want" ] \
	&& ok "campaign: cases.tsv lists every mustpass case of entries 52-53 once" || bad "campaign: cases.tsv case count"
grep -qP "^$f1\tFail\t-\tGot <addr>, expected 7\$" "$cs/cases.tsv" \
	&& ok "campaign: a failing case keeps its message, the address scrubbed" || bad "campaign: Fail row of $f1"
[ "$(cut -f2 "$cs/cases.tsv" | grep -c '^Fail$')" = "$(grep -P '^53\t' "$cg/tally/results.tsv" | cut -f5)" ] \
	&& ok "campaign: as many Fail rows as the record counts" || bad "campaign: Fail rows"
python3 -I "$merge" --table "$TABLE" --mustpass "$MUST" --check --partial "$cs" > "$tmp/m.txt" 2>&1 && grep -q 'measured on the Armadillo-X2' "$tmp/m.txt" \
	&& ok "campaign: merge --check --partial passes and names the Armadillo-X2" || bad "campaign: merge --check: $(cat "$tmp/m.txt")"
python3 -I "$redact" --check "$cs" > "$tmp/r.txt" 2>&1 && ok "campaign: redact --check passes on the slice" \
	|| bad "campaign: redact: $(cat "$tmp/r.txt")"
# --lines - in the campaign form (read once: the board check sees the x2 lines), with a meta.txt to copy
printf 'jump=ok\nback=1\n' > "$cg/runs/20261210-0100-e52-$c8/meta.txt"
run --campaign --commit "$cfull" --rows 53-54 --date 2026-12-10 --lines - --records "$cg/runs" --results "$cg/tally/results.tsv" \
	--out "$cg/stdin/$cname" < "$slice/x2-lines.txt" > "$tmp/c8.log" 2>&1 \
	&& grep -q "at $c8, measured on the Armadillo-X2), written by tools/board.sh x2\.$" "$cg/stdin/$cname/e52.meta.txt.license" \
	&& ok "campaign: lines on stdin written, the meta.txt copy with its .license" || bad "campaign: stdin: $(cat "$tmp/c8.log")"
rm -f "$cg/runs/20261210-0100-e52-$c8/meta.txt"
# an older listed=notpass slice (an unknown commit, an older date) with a Fail the campaign passed and one it failed
old=$cg/log/2026-11-16-imx8mp-gles3-aaaaaaaa-rows53-54
mkdir -p "$old"
{
	printf '# SPDX-License-Identifier: Apache-2.0\n# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.\n# old\n'
	printf 'board=x2\nset=gles3\ncommit=%s\ndate=2026-11-16\nresult=cases\nlisted=notpass\n' "$(printf 'a%.0s' $(seq 40))"
} > "$old/slice.txt"
{
	printf '# SPDX-License-Identifier: Apache-2.0\n# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.\n# old\ncase\tstatus\tvalue\tdetail\n'
	printf 'dEQP-GLES3.functional.state_query.floats.depth_range_getboolean\tFail\t-\t\n%s\tFail\t-\t\n' "$f1"
} > "$old/cases.tsv"
python3 -I "$here/slices.py" check "$old" > /dev/null 2>&1 || bad "campaign: the synthetic old slice is malformed"
python3 -I "$here/slices.py" state --log "$cg/log" --board imx8mp,x2 --set gles3 --cases Fail > "$tmp/st.txt" 2>&1
if grep -qx "  commits: $c8 ([0-9,]* cases)" "$tmp/st.txt" && ! grep -v '^  earlier runs: ' "$tmp/st.txt" | grep -q 'aaaaaaaa' && grep -qP "^  Fail\t$f1\t$c8\t" "$tmp/st.txt" \
	&& ! grep -q 'depth_range_getboolean' "$tmp/st.txt"; then
	ok "campaign: state over it and an older listed=notpass slice prints one commit; the old Fail it passed is gone"
else
	bad "campaign: state: $(cat "$tmp/st.txt")"
fi
# a hung entry: e53's console stops mid-line after some cases, and its record counts those: written, the rest NoResult
hc=$cg/hung
mkdir -p "$hc/runs/20261210-0100-e52-$c8" "$hc/runs/20261210-0110-e53-$c8" "$hc/tally"
cp "$e52c" "$hc/runs/20261210-0100-e52-$c8/"
k=40
con "$hc/runs/20261210-0110-e53-$c8/console.txt" 53 cut=$k
awk -F'\t' -v k=$k 'BEGIN { OFS = "\t" } $1 == 53 { $4 = k; $5 = 0; $9 = "-" } { print }' "$cg/tally/results.tsv" > "$hc/tally/results.tsv"
hs=$hc/$cname
run --campaign --commit "$cfull" --rows 53-54 --date 2026-12-10 --lines "$slice/x2-lines.txt" --records "$hc/runs" \
	--results "$hc/tally/results.tsv" --out "$hs" > "$tmp/h.log" 2>&1 && ok "campaign: a console cut short by a hang, record agreeing, written" \
	|| bad "campaign: hung entry refused: $(cat "$tmp/h.log")"
[ "$(grep -cP '\tNoResult\t-\tno result line in the entry' "$hs/cases.tsv")" = "$(( $(con - count:53) - k ))" ] \
	&& python3 -I "$here/slices.py" check "$hs" > /dev/null 2>&1 \
	&& ok "campaign: every mustpass case of the hung entry after the cut is NoResult, the slice passes check" \
	|| bad "campaign: hung entry NoResult rows"
# refusals: exit 2, the reason on stderr, nothing written
crefuse() { # name stderr-regex args...
	local n=$1 rx=$2 rc
	shift 2
	rm -rf "$cg/r"
	crun "$cg/r/$cname" "$@" > "$tmp/o.txt" 2> "$tmp/e.txt"
	rc=$?
	if [ "$rc" = 2 ] && grep -qE "$rx" "$tmp/e.txt" && [ ! -e "$cg/r/$cname/slice.txt" ] && [ ! -e "$cg/r/$cname/cases.tsv" ] \
		&& [ ! -e "$cg/r/$cname/README.md" ]; then
		ok "campaign: $n refused, nothing written"
	else
		bad "campaign: $n: rc $rc, $(cat "$tmp/e.txt")"
	fi
}
con "$e52c" 52 drop=3
crefuse "a console that lost a Pass line" 'e52: the console is not complete: its counts differ from the record: Pass'
con "$e52c" 52 summary=1
crefuse "a console whose deqp: summary disagrees" 'e52: the console has [0-9]+ result lines, its deqp: summary says'
con "$e52c" 52 foreign
crefuse "a result line outside the entry's filter" "e52: 1 result line\(s\) for cases outside the entry's filter"
con "$e52c" 52 twice=5
crefuse "one case with two statuses" 'e52: console .* is (Pass|Fail) at line'
good
con "$e53c" 53 fail=$f1
crefuse "a failing name the console has as Pass" "e53: the record names $f2 failing, the console has it Pass"
rm -f "$e53c"
crefuse "an entry without a console" 'e53: no console.txt in its run directory'
good
awk -F'\t' 'BEGIN { OFS = "\t" } $1 == 52 { for (i = 3; i <= 9; i++) $i = "-" } { print }' "$cg/tally/results.tsv" > "$tmp/dash.tsv"
rm -rf "$cg/r"
crun "$cg/r/$cname" --results "$tmp/dash.tsv" > /dev/null 2> "$tmp/e.txt"
[ $? = 2 ] && grep -q 'e52: no usable record' "$tmp/e.txt" && [ ! -e "$cg/r/$cname/slice.txt" ] \
	&& ok "campaign: an entry without a usable record refused" || bad "campaign: dash row: $(cat "$tmp/e.txt")"
rm -rf "$cg/r"
crun "$cg/r/2026-12-10-x2-gles3-$c8-rows53-55" > /dev/null 2> "$tmp/e.txt"
[ $? = 2 ] && grep -qF "must end in the slice name $cname" "$tmp/e.txt" && [ ! -e "$cg/r/2026-12-10-x2-gles3-$c8-rows53-55/README.md" ] \
	&& ok "campaign: another --out name refused" || bad "campaign: --out name: $(cat "$tmp/e.txt")"
rm -rf "$cg/r"
mkdir -p "$cg/r/$cname"
cp "$cg/tally/results.tsv" "$cg/r/$cname/"
crun "$cg/r/$cname" > /dev/null 2> "$tmp/e.txt"
[ $? = 2 ] && grep -q 'holds a results.tsv' "$tmp/e.txt" && [ ! -e "$cg/r/$cname/slice.txt" ] \
	&& ok "campaign: a results.tsv already in --out refused" || bad "campaign: results.tsv in --out: $(cat "$tmp/e.txt")"
rm -rf "$cg/r"
run --campaign --commit "$cfull" --rows 58 --date 2026-12-10 --lines "$tmp/one.txt" \
	--results "$cg/tally/results.tsv" --out "$cg/r/2026-12-10-imx8mp-gles3-x2-$c8-rows58" > /dev/null 2> "$tmp/e.txt"
[ $? = 2 ] && grep -q 'board.sh imx8mp lines' "$tmp/e.txt" && ok "campaign: Verdin verdict lines refused" \
	|| bad "campaign: Verdin lines: $(cat "$tmp/e.txt")"
run --campaign --commit "$cfull" --rows 53-54 --date 2026-12-10 --lines "$slice/x2-lines.txt" \
	--results "$cg/tally/results.tsv" --out "$cg/r/$cname" > /dev/null 2> "$tmp/e.txt"
[ $? = 2 ] && grep -q 'needs --records' "$tmp/e.txt" && ok "campaign: no --records refused" || bad "campaign: no records: $(cat "$tmp/e.txt")"

# 9. --rows as a comma list: the rows 53 and 55 (entries 52 and 54), a gap between them, one slice. The suffix is
# rows53p55, scope= and the README name the exact rows, slices.py check and merge --check --partial accept it, and an
# entry of the gap (e53), a list out of order or one with a repeated row is refused. The fixtures' e53 lines and
# consoles stand in for e54; no count is pinned.
nl=$cg/nc
mkdir -p "$nl/runs/20261210-0100-e52-$c8" "$nl/runs/20261210-0110-e54-$c8" "$nl/log"
sed 's/ e53/ e54/; s/^=== e53/=== e54/' "$slice/x2-lines.txt" > "$nl/lines.txt"
filt=$(python3 -I -c 'import importlib.util as u,sys
sp = u.spec_from_file_location("m", sys.argv[1] + "/imx8mp-gles3-merge.py"); m = u.module_from_spec(sp); sp.loader.exec_module(m)
print(m.load_table(sys.argv[2])[54])' "$here" "$TABLE")
awk -F'\t' -v n="$(con - count:54)" -v f="$filt" 'BEGIN { OFS = "\t" } $1 == 52 { r = $0 } $1 == 53 { for (i = 3; i <= 9; i++) $i = "-" } $1 == 54 { $0 = r; $1 = 54; $2 = f; $4 = n } { print }' \
	"$slice/x2-results.tsv" > "$nl/results.tsv"
con "$nl/runs/20261210-0100-e52-$c8/console.txt" 52
con "$nl/runs/20261210-0110-e54-$c8/console.txt" 54
nname=2026-12-10-imx8mp-gles3-x2-$c8-rows53p55
ns=$nl/log/$nname
nrun() { # out-dir rows: the campaign form on the list inputs
	local out=$1 rows=$2
	shift 2
	run --campaign --commit "$cfull" --rows "$rows" --date 2026-12-10 --lines "$nl/lines.txt" --records "$nl/runs" \
		--results "$nl/results.tsv" --out "$out" "$@"
}
nrun "$ns" 53,55 > "$tmp/n9.log" 2>&1 && ok "rows list: 53,55 written as $nname" || bad "rows list: refused: $(cat "$tmp/n9.log")"
python3 -I "$here/slices.py" check "$ns" > "$tmp/sc9.txt" 2>&1 && ok "rows list: slices.py check passes" \
	|| bad "rows list: slices.py check: $(cat "$tmp/sc9.txt")"
grep -q '^scope=rows 53, 55 of tools/cts/imx8mp-gles3-tree.txt (entries 52, 54), measured on the Armadillo-X2' "$ns/slice.txt" \
	&& ok "rows list: scope= names the exact rows and entries" || bad "rows list: scope: $(grep '^scope' "$ns/slice.txt")"
grep -qF "\`$nname\`, rows 53, 55 of" "$ns/README.md" \
	&& ok "rows list: the README names the rows" || bad "rows list: README"
grep -qE '^dEQP-GLES3\.' "$ns/cases.tsv" \
	&& ok "rows list: cases.tsv lists cases" || bad "rows list: cases.tsv lists no dEQP-GLES3 case: $(head -3 "$ns/cases.tsv")"
# The entry's name alone: the slice names the tree's commit, and a commit's hex may hold "e53".
e53='(^|[^0-9a-f])e53([^0-9a-f]|$)'
! grep -qE "$e53" "$ns/README.md" \
	&& ok "rows list: the entry between the rows is not in the slice" \
	|| bad "rows list: e53 in the slice: $(grep -nE "$e53" "$ns/README.md")"
python3 -I "$here/imx8mp-gles3-merge.py" --table "$TABLE" --mustpass "$MUST" --check --partial "$ns" > "$tmp/m9.txt" 2>&1 \
	&& ok "rows list: merge --check --partial passes" || bad "rows list: merge --check: $(cat "$tmp/m9.txt")"
rm -rf "$nl/r"
nrun "$nl/r/$nname" 55,53 > /dev/null 2> "$tmp/e9.txt"
[ $? = 2 ] && grep -q 'ranges must rise' "$tmp/e9.txt" && [ ! -e "$nl/r/$nname/slice.txt" ] \
	&& ok "rows list: an order that falls refused" || bad "rows list: order: $(cat "$tmp/e9.txt")"
nrun "$nl/r/$nname" 53,53 > /dev/null 2> "$tmp/e9.txt"
[ $? = 2 ] && grep -q 'ranges must rise' "$tmp/e9.txt" && ok "rows list: a repeated row refused" || bad "rows list: repeat: $(cat "$tmp/e9.txt")"
nrun "$nl/r/$nname" 53-54,55 > /dev/null 2> "$tmp/e9.txt"
[ $? = 2 ] && grep -q 'ranges must rise' "$tmp/e9.txt" && ok "rows list: touching ranges refused" || bad "rows list: touching: $(cat "$tmp/e9.txt")"
nrun "$nl/r/$nname" 53,,55 > /dev/null 2> "$tmp/e9.txt"
[ $? = 2 ] && grep -q 'comma list' "$tmp/e9.txt" && ok "rows list: an empty part refused" || bad "rows list: empty: $(cat "$tmp/e9.txt")"

# 10. --campaign without --table takes the entry table of --commit, not the working tree's. A scratch repository holds
# copies of the tools and two commits of the table: `ran` has the frozen table (the one the records ran), `moved` has
# entries 52 and 53 swapped. The inputs are section 8's rows53-54.
r=$tmp/repo
rt=$r/tools/cts
mkdir -p "$rt"
cp "$here"/*.py "$rt/"
awk '/^[[:space:]]*(#|$)/ { print; next } { n++ } n == 53 { held = $0; next } n == 54 { print; print held; next } { print }' \
	"$TABLE" > "$tmp/moved.txt"
g10() { env -u GIT_DIR -u GIT_WORK_TREE -u GIT_INDEX_FILE git -C "$r" -c user.name=selftest -c user.email=selftest \
	-c commit.gpgsign=false -c core.hooksPath=/dev/null "$@"; }
table_commit() { # table file: commit it as the tree's table, print the hash
	cp "$1" "$rt/imx8mp-gles3-tree.txt" && g10 add -A && g10 commit -qm table && g10 rev-parse HEAD
}
g10 init -q && ran=$(table_commit "$TABLE") && moved=$(table_commit "$tmp/moved.txt") \
	|| bad "table: the scratch repository was not made"
good
t10() { # name commit args...: the campaign form with the scratch repository's tool; sets ts (the slice), trc
	local n=$1 c=$2
	shift 2
	ts=$tmp/t10/$n/2026-12-10-imx8mp-gles3-x2-${c:0:8}-rows53-54
	python3 -I "$rt/imx8mp-gles3-slice.py" --mustpass "$MUST" --campaign --commit "$c" --rows 53-54 --date 2026-12-10 \
		--lines "$slice/x2-lines.txt" --records "$cg/runs" --results "$cg/tally/results.tsv" --out "$ts" "$@" \
		> "$tmp/t10.log" 2> "$tmp/t10.err"
	trc=$?
}
ncases() { grep -c '^dEQP-GLES3\.' "$ts/cases.tsv" 2>/dev/null; }
# the working tree has the moved table, the commit the frozen one
t10 older "$ran"
[ "$trc" = 0 ] && [ "$(ncases)" = "$want" ] && [ ! -s "$tmp/t10.err" ] \
	&& ok "table: --commit's table is taken, not the working tree's that differs" \
	|| bad "table: commit's table: rc $trc, $(cat "$tmp/t10.err")"
# the working tree has the frozen table, the commit the moved one: the record is not of that table
cp "$TABLE" "$rt/imx8mp-gles3-tree.txt"
t10 moved "$moved"
[ "$trc" = 2 ] && grep -q "filter is not the table's" "$tmp/t10.err" && [ ! -e "$ts/cases.tsv" ] \
	&& ok "table: a commit whose table does not fit the record is refused, whatever the working tree holds" \
	|| bad "table: moved commit: rc $trc, $(cat "$tmp/t10.err")"
t10 explicit "$moved" --table "$TABLE"
[ "$trc" = 0 ] && [ "$(ncases)" = "$want" ] && [ ! -s "$tmp/t10.err" ] \
	&& ok "table: an explicit --table wins over the commit's" || bad "table: --table: rc $trc, $(cat "$tmp/t10.err")"
unknown=$(printf 'a%.0s' $(seq 40))
t10 unknown "$unknown"
[ "$trc" = 0 ] && [ "$(ncases)" = "$want" ] && [ "$(wc -l < "$tmp/t10.err")" = 1 ] \
	&& grep -q "^slice: table: the working tree's tools/cts/imx8mp-gles3-tree.txt .*${unknown:0:8}" "$tmp/t10.err" \
	&& ok "table: an unknown commit takes the working tree's table, with one message" \
	|| bad "table: unknown commit: rc $trc, $(cat "$tmp/t10.err")"

# 11. --variant WORD: an image that is not the default build. Both forms that write slice.txt (--out with the x2 name,
# --campaign with either name) add variant=WORD there and one README line and change nothing else; slices.py check
# accepts the result. Without it slice.txt is as before. A word slices.py does not take, and a form that writes no
# slice.txt, are refused.
vdiff() { # label plain-slice variant-slice: the only differences are the variant= line and the README's line
	local f d same=1
	[ "$(LC_ALL=C ls "$2")" = "$(LC_ALL=C ls "$3")" ] || same=0
	for f in $(LC_ALL=C ls "$2"); do
		case "$f" in
		slice.txt) d=$(diff "$2/$f" "$3/$f" | grep '^[<>]'); [ "$d" = '> variant=msaa-fbo' ] || same=0 ;;
		README.md) d=$(diff "$2/$f" "$3/$f" | grep '^[<>]')
			[ "$d" = "$(printf '> The image was not the default build: `variant=msaa-fbo` in `slice.txt`.\n> ')" ] || same=0 ;;
		*) cmp -s "$2/$f" "$3/$f" || same=0 ;;
		esac
	done
	[ "$same" = 1 ] && ok "variant: $1: only the variant= line and the README line differ" \
		|| bad "variant: $1: $(diff -r "$2" "$3" | head -20)"
}
vchecked() { # label slice
	grep -qx 'variant=msaa-fbo' "$2/slice.txt" && grep -qF 'The image was not the default build: `variant=msaa-fbo`' "$2/README.md" \
		&& python3 -I "$here/slices.py" check "$2" > "$tmp/sc11.txt" 2>&1 \
		&& ok "variant: $1: variant=msaa-fbo written, slices.py check passes" || bad "variant: $1: $(cat "$tmp/sc11.txt" "$2/slice.txt")"
}
vn=2026-12-08-x2-gles3-$h8-rows53-54
xrun() { # out-dir args...: the --out form on the rows53-54 inputs
	local out=$1
	shift
	run --commit $full --rows 53-54 --date 2026-12-08 --lines "$slice/x2-lines.txt" --results "$slice/x2-results.tsv" \
		--out "$out" "$@"
}
xrun "$tmp/v/plain/$vn" > "$tmp/v.log" 2>&1 || bad "variant: plain --out form refused: $(cat "$tmp/v.log")"
xrun "$tmp/v/with/$vn" --variant msaa-fbo > "$tmp/v.log" 2>&1 || bad "variant: --out form refused: $(cat "$tmp/v.log")"
vdiff "--out form" "$tmp/v/plain/$vn" "$tmp/v/with/$vn"
cmp -s "$tmp/v/plain/$vn/slice.txt" <(printf '%s\n' '# SPDX-License-Identifier: Apache-2.0' '# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.' \
	"# $vn: what ran, against which commit, when (tools/cts/log/README.md, \"The slice format\")" \
	board=x2 set=gles3 commit=$full date=2026-12-08 result=cases listed=notpass \
	'scope=rows 53-54 of tools/cts/imx8mp-gles3-tree.txt (entries 52-53), measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL)') \
	&& ! grep -q 'not the default build' "$tmp/v/plain/$vn/README.md" \
	&& ok "variant: without the option the --out form's slice.txt is as before" || bad "variant: slice.txt without the option"
cp "$slice/x2-results.tsv" "$tmp/v/with/$vn/results.tsv"
python3 -I "$here/slices.py" cases "$tmp/v/with/$vn" > "$tmp/v.log" 2>&1 || bad "variant: slices.py cases: $(cat "$tmp/v.log")"
vchecked "--out form" "$tmp/v/with/$vn"
crun "$cg/v/$cname" --variant msaa-fbo > "$tmp/v.log" 2>&1 || bad "variant: --campaign refused: $(cat "$tmp/v.log")"
vdiff "--campaign form" "$cs" "$cg/v/$cname"
vchecked "--campaign form" "$cg/v/$cname"
grep -q '^variant=' "$cs/slice.txt" && bad "variant: a variant= line without the option" \
	|| ok "variant: without the option the --campaign form writes no variant="
xn=2026-12-10-x2-gles3-$c8-rows53-54
crun "$cg/v2/$xn" --variant msaa-fbo > "$tmp/v.log" 2>&1 || bad "variant: --campaign x2 name refused: $(cat "$tmp/v.log")"
vchecked "--campaign form, x2 name" "$cg/v2/$xn"
for w in '' MSAA 'msaa fbo' msaa_fbo -msaa $'msaa-fbo\n' $'a\nboard=pi4'; do
	refuse "variant word $(printf '%q' "$w")" 2 --commit $full --rows 58 --date 2026-11-15 --lines "$tmp/one.txt" "--variant=$w"
done
xrun "$tmp/v/bad/$vn" --variant MSAA > /dev/null 2> "$tmp/e.txt"
[ $? = 2 ] && grep -q 'must be a word' "$tmp/e.txt" && [ ! -e "$tmp/v/bad" ] \
	&& ok "variant: a bad word in the --out form is refused, nothing written" || bad "variant: bad word: $(cat "$tmp/e.txt")"
crun "$cg/vbad/$cname" --variant MSAA > /dev/null 2> "$tmp/e.txt"
[ $? = 2 ] && grep -q 'must be a word' "$tmp/e.txt" && [ ! -e "$cg/vbad" ] \
	&& ok "variant: a bad word in the --campaign form is refused, nothing written" || bad "variant: bad word: $(cat "$tmp/e.txt")"
refuse "--variant in a form without slice.txt" 2 --commit $full --rows 58 --date 2026-11-15 --lines "$tmp/one.txt" --variant msaa-fbo

echo "slice-selftest: $nok ok, $nfail failed"
[ "$nfail" = 0 ]
