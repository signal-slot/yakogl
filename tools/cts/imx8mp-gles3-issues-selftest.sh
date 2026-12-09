#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# One of the tools/cts/imx8mp-gles3-*-selftest.sh that
# tools/cts/cts-selftest.sh's gl3check rows do not run. Host only, no
# board.
# gate-row: row: tools   imx8mp-gles3-issues-selftest.sh (the cause-grouped issue lister on synthetic compare output)
# gate-row: run: no_board_env bash tools/cts/imx8mp-gles3-issues-selftest.sh
#
# Selftest of imx8mp-gles3-issues.py on synthetic compare output: grouping by cause, sort by count, the
# verdict filter, --examples, entry order, unknown causes, bad input. Host only; writes under $TMPDIR.
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d "${TMPDIR:?TMPDIR must be set}/gles3-issues-selftest.XXXXXX")
trap 'rm -rf "$tmp"' EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }
tool="$here/imx8mp-gles3-issues.py"
printf 'c1\tdEQP-GLES3.a.*\tAlpha thing\nc2\tdEQP-GLES3.b.*\tBeta thing\n' > "$tmp/causes.tsv"
cat > "$tmp/in.tsv" <<'IN'
board-only	c1	e12	Fail	dEQP-GLES3.a.x1
board-only	c1	e3	Crash	dEQP-GLES3.a.x2
board-only	c2	e7	Fail	dEQP-GLES3.b.y1
board-only	c2	e7	Fail	dEQP-GLES3.b.y2
board-only	c2	e8	Fail	dEQP-GLES3.b.y3
board-only	unclassified	e9	Fail	dEQP-GLES3.z.q
host-predicted	c1	e1	Fail	dEQP-GLES3.a.pred
host-other	c3	e2	Fail	dEQP-GLES3.o
IN
run() { python3 -I "$tool" "$tmp/in.tsv" --causes "$tmp/causes.tsv" "$@"; }

run --commit abcd1234 > "$tmp/out.md"
grep -q '^## GC7000UL: Beta thing: 3 dEQP-GLES3 cases fail on the board only$' "$tmp/out.md" || fail "beta title"
grep -q '^## GC7000UL: Alpha thing: 2 dEQP-GLES3 cases fail on the board only$' "$tmp/out.md" || fail "alpha title"
grep -q '^## GC7000UL: unclassified failures: 1 ' "$tmp/out.md" || fail "unclassified title"
b=$(grep -n 'Beta thing' "$tmp/out.md" | head -1 | cut -d: -f1)
a=$(grep -n 'Alpha thing' "$tmp/out.md" | head -1 | cut -d: -f1)
[ "$b" -lt "$a" ] || fail "not sorted by count"
grep -q 'Table entries: e3, e12$' "$tmp/out.md" || fail "entries not numerically sorted"
grep -q 'Table entries: e7, e8$' "$tmp/out.md" || fail "beta entries"
grep -q 'Campaign commit: abcd1234' "$tmp/out.md" || fail "commit"
grep -q 'docs/es3/board-recipe-imx8mp.md' "$tmp/out.md" || fail "reproduce line"
if grep -q 'pred\|dEQP-GLES3\.o' "$tmp/out.md"; then fail "other verdicts leaked"; fi
echo "ok: board-only blocks, sorted, entries, commit"

n=$(run --examples 1 | grep -c '^  - `' || true)
[ "$n" = 3 ] || fail "--examples 1 should print one example per cause (3), got $n"
if run --examples 0 | grep -q Examples; then fail "--examples 0 prints examples"; fi
run --verdict host-predicted | grep -q 'Alpha thing: 1 dEQP-GLES3 cases fail on the board only' || fail "--verdict"
echo "ok: --examples, --verdict"

printf 'board-only\tc9\te1\tFail\tdEQP-GLES3.n\n' > "$tmp/u.tsv"
python3 -I "$tool" "$tmp/u.tsv" --causes "$tmp/causes.tsv" | grep -q '^## GC7000UL: c9: 1 ' || fail "unknown cause id"
printf 'bad line\n' > "$tmp/bad.tsv"
if python3 -I "$tool" "$tmp/bad.tsv" --causes "$tmp/causes.tsv" 2>/dev/null; then fail "bad input accepted"; fi
: > "$tmp/empty.tsv"
[ -z "$(python3 -I "$tool" "$tmp/empty.tsv" --causes "$tmp/causes.tsv")" ] || fail "empty input prints"
echo "ok: unknown cause, bad input, empty input"

# no-record / unexplained causes: stderr WARNING with the case count, exit 0; --strict exits 1; stdout unchanged.
printf 'board-only\tunexplained-ubo-no-record\te5\tFail\tdEQP-GLES3.u1\nboard-only\tunexplained-ubo-no-record\te5\tFail\tdEQP-GLES3.u2\nboard-only\tx-no-record\te6\tFail\tdEQP-GLES3.u3\nboard-only\tunexplained-no-record\te6\tFail\tdEQP-GLES3.u4\nboard-only\tc1\te1\tFail\tdEQP-GLES3.a.k\nhost-predicted\tunexplained-zz\te1\tFail\tdEQP-GLES3.p\n' > "$tmp/nr.tsv"
nr() { python3 -I "$tool" "$tmp/nr.tsv" --causes "$tmp/causes.tsv" "$@"; }
nr > "$tmp/nr.out" 2> "$tmp/nr.err" || fail "warning changed the exit status"
grep -q 'WARNING: cause unexplained-ubo-no-record has 2 case(s): triage must give' "$tmp/nr.err" || fail "no-record warning"
grep -q 'WARNING: cause x-no-record has 1 case' "$tmp/nr.err" || fail "-no-record suffix warning"
grep -q 'WARNING: cause unexplained-no-record has 1 case' "$tmp/nr.err" || fail "unexplained warning"
[ "$(grep -c WARNING "$tmp/nr.err")" = 3 ] || fail "warning count (other verdicts must not warn)"
if nr --strict >/dev/null 2>&1; then fail "--strict exit 0 with a no-record cause"; fi
nr --strict > "$tmp/nr2.out" 2>/dev/null || true; cmp -s "$tmp/nr2.out" "$tmp/nr.out" || fail "--strict changed stdout"
[ -z "$(run 2>&1 >/dev/null)" ] || fail "warning without a no-record cause"
run --strict >/dev/null || fail "--strict failed without a no-record cause"
echo "ok: no-record warning, --strict"

# Armadillo-X2 slices (--slices): the draft names the X2, the 8-hex commit and the slice directories; Verdin
# slices keep the plain text. board_of() comes from imx8mp-gles3-merge.py (three-word rows, begun '-').
x2d="$tmp/20261127-imx8mp-gles3-x2-c29a5ffe-rows01-13"; vd="$tmp/20261105-imx8mp-gles3-rows01-13"
mkdir "$x2d" "$vd"
printf '0\tdEQP-GLES3.a.*\t-\t10\t1\t0\t0\t-\tdEQP-GLES3.a.x1\n' > "$x2d/results.tsv"
printf 'slice\n' > "$x2d/README.md"
printf '0\tdEQP-GLES3.a.*\t11\t10\t1\t0\t0\t0\tdEQP-GLES3.a.x1\n' > "$vd/results.tsv"
printf 'slice\n' > "$vd/README.md"
run --commit c29a5ffe84f7d891fc84fe8b151b9eefedbb351d --slices "$x2d" > "$tmp/x2.md"
[ "$(grep -c 'measured on the Armadillo-X2 (e[0-9, e]*) (i.MX 8M Plus, GC7000UL) with tools/board.sh$' "$tmp/x2.md")" = 3 ] || fail "x2 line per draft"
grep -q 'Campaign commit: c29a5ffe$' "$tmp/x2.md" || fail "x2 8-hex commit"
grep -q 'Records: 20261127-imx8mp-gles3-x2-c29a5ffe-rows01-13$' "$tmp/x2.md" || fail "x2 records"
run --commit abcd1234 --slices "$vd" > "$tmp/vd.md"
run --commit abcd1234 > "$tmp/nos.md"
cmp -s "$tmp/vd.md" "$tmp/nos.md" || fail "Verdin slices changed the text"
if grep -q Armadillo "$tmp/vd.md"; then fail "Verdin draft names the X2"; fi
if run --slices "$x2d" >/dev/null 2>&1; then fail "x2 draft without a commit"; fi
echo "ok: Armadillo-X2 drafts, Verdin text unchanged"

# Per-entry boards: slices of both boards; each cause names the board of the slice that recorded each entry.
# Dash placeholder rows (a slice that did not run the entry) do not count.
mx="$tmp/2026-11-imx8mp-gles3-x2-c29a5ffe-rows07-13"; mv="$tmp/2026-11-imx8mp-gles3-9bc82915-rows01-13"
mkdir "$mx" "$mv"
printf '3\tdEQP-GLES3.a.*\t5\t4\t1\t0\t0\t0\t-\n7\tdEQP-GLES3.b.*\t5\t4\t1\t0\t0\t0\t-\n8\tdEQP-GLES3.b.*\t-\t-\t-\t-\t-\t-\t-\n' > "$mv/results.tsv"
printf '7\tdEQP-GLES3.b.*\t-\t4\t1\t0\t0\t0\t-\n8\tdEQP-GLES3.b.*\t-\t4\t1\t0\t0\t0\t-\n12\tdEQP-GLES3.a.*\t-\t4\t1\t0\t0\t0\t-\n' > "$mx/results.tsv"
printf 'slice\n' > "$mv/README.md"; printf 'slice\n' > "$mx/README.md"
run --commit c29a5ffe --slices "$mv" "$mx" > "$tmp/mix.md"
grep -q 'Board: measured on the Verdin i.MX8MP (e3) and the Armadillo-X2 (e12) (i.MX' "$tmp/mix.md" || fail "mixed cause c1 board"
grep -q 'Board: measured on the Verdin i.MX8MP (e7) and the Armadillo-X2 (e7, e8) (i.MX' "$tmp/mix.md" || fail "mixed cause c2 board"
run --commit c29a5ffe --slices "$mv" "$mx" | grep -c '^- Board:' | grep -qx 3 || fail "board line per draft"
grep -q 'Board: measured on a board not named by --slices (e9)' "$tmp/mix.md" || fail "unplaced entry"
echo "ok: per-entry board labels, mixed cause"

# Event ids (hang, WDOG1, abort words): event title, every glob, table entries, Vivante area, record and
# commit placeholders; --events drafts the event ids without cases, entries from --table.
T=$'\t'
cat > "$tmp/ev-causes.tsv" <<EVC
c1${T}dEQP-GLES3.a.*${T}Alpha thing
gc-hang-srgb-blend${T}dEQP-GLES3.functional.fragment_ops.blend.fbo_srgb.*${T}srgb blend hang (no file named)
gc-hang-srgb-blend${T}dEQP-GLES3.functional.fragment_ops.depth.*${T}depth hang in the same slice
gc-wdog1-filtering-3d${T}dEQP-GLES3.functional.texture.filtering.3d.*${T}3d filtering reset (src/vivante/texture.rs:397-407)
gc-abort-ubo-random${T}dEQP-GLES3.functional.ubo.random.*${T}ubo abort (docs/notes/gc-ubo-const-limit.md)
EVC
cat > "$tmp/ev-table.txt" <<'EVT'
# comment line, not an entry
dEQP-GLES3.functional.fragment_ops.blend.default_framebuffer.*
dEQP-GLES3.functional.fragment_ops.blend.fbo_srgb.equation_src_func_dst_func.add_*
dEQP-GLES3.functional.fragment_ops.blend.fbo_srgb.rgb_func_alpha_func.*,dEQP-GLES3.functional.fragment_ops.depth.*
dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_*
dEQP-GLES3.functional.texture.filtering.3d.formats.*
dEQP-GLES3.functional.ubo.single_basic_type.*
EVT
cat > "$tmp/ev.tsv" <<'EVI'
board-only	gc-hang-srgb-blend	e2	NoResult	dEQP-GLES3.functional.fragment_ops.blend.fbo_srgb.rgb_func_alpha_func.src.one
board-only	gc-hang-srgb-blend	e1	NoResult	dEQP-GLES3.functional.fragment_ops.blend.fbo_srgb.equation_src_func_dst_func.add_zero_one
board-only	c1	e0	Fail	dEQP-GLES3.a.x1
EVI
ev() { python3 -I "$tool" "$tmp/ev.tsv" --causes "$tmp/ev-causes.tsv" --table "$tmp/ev-table.txt" "$@"; }
block() { awk -v id="$2" '/^## /{p=0} /^## /&&blk{exit} {if(p)print} /^- Cause id: /{if($4==id){p=1;blk=1}}' "$1"; }
head_of() { grep -B2 -x -- "- Cause id: $2" "$1" | head -1; }
ev > "$tmp/ev.md"
[ "$(head_of "$tmp/ev.md" gc-hang-srgb-blend)" = '## GC7000UL: GPU hang in fragment_ops.blend.fbo_srgb.*, fragment_ops.depth.*: 2 dEQP-GLES3 cases without a result on the board' ] ||
  fail "hang title: $(head_of "$tmp/ev.md" gc-hang-srgb-blend)"
block "$tmp/ev.md" gc-hang-srgb-blend > "$tmp/hang.txt"
for want in '- Event: GPU hang' '- Cause: srgb blend hang (no file named)' \
    '- Glob: `dEQP-GLES3.functional.fragment_ops.blend.fbo_srgb.*`' '- Glob: `dEQP-GLES3.functional.fragment_ops.depth.*`' \
    '- Table entries: e1, e2' '- Cases: 2' '- Verdict: board-only' \
    "- Vivante back-end area: src/vivante, file not named in the cause map: <area from the record's last case>" \
    '- Last case: <the case the console scan (imx8mp-console-scan) names last>' \
    '- Campaign commit: <campaign commit, 8 hex>'; do
  grep -qxF -- "$want" "$tmp/hang.txt" || fail "hang body lacks: $want"
done
grep -q '^- Records: <slice directory tools/cts/log/2026-11-16-imx8mp-gles3-<sha8>-rowsAA-BB .*records/imx8mp/<YYYYMMDD-HHMM>-<name>-<sha8>/>$' "$tmp/hang.txt" || fail "hang record placeholder"
grep -q '^## GC7000UL: Alpha thing: 1 dEQP-GLES3 cases fail on the board only$' "$tmp/ev.md" || fail "plain cause next to an event"
if grep -q 'gc-wdog1\|gc-abort' "$tmp/ev.md"; then fail "event ids without cases drafted without --events"; fi
ev --commit 05769bf2 | block /dev/stdin gc-hang-srgb-blend | grep -qx -- '- Campaign commit: 05769bf2' || fail "hang --commit"
echo "ok: hang id draft (gc-hang-srgb-blend): title, globs, entries, area, placeholders"

ev --events > "$tmp/eve.md"
[ "$(head_of "$tmp/eve.md" gc-wdog1-filtering-3d)" = '## GC7000UL: WDOG1 reset in texture.filtering.3d.*: predicted, not yet measured' ] ||
  fail "wdog1 title: $(head_of "$tmp/eve.md" gc-wdog1-filtering-3d)"
block "$tmp/eve.md" gc-wdog1-filtering-3d > "$tmp/wd.txt"
for want in '- Event: WDOG1 reset' '- Glob: `dEQP-GLES3.functional.texture.filtering.3d.*`' '- Cases: 0' \
    '- Table entries: e3, e4' '- Vivante back-end area: src/vivante/texture.rs:397-407' \
    '- Campaign commit: <campaign commit, 8 hex>'; do
  grep -qxF -- "$want" "$tmp/wd.txt" || fail "wdog1 body lacks: $want"
done
grep -q '^- Records: <' "$tmp/wd.txt" || fail "wdog1 record placeholder"
if grep -q 'Verdict\|Examples' "$tmp/wd.txt"; then fail "wdog1 draft without cases prints a verdict or examples"; fi
block "$tmp/eve.md" gc-abort-ubo-random > "$tmp/ab.txt"
grep -qxF -- '- Event: abort' "$tmp/ab.txt" || fail "abort kind"
grep -qxF -- '- Table entries: none of the table matches' "$tmp/ab.txt" || fail "abort entries"
grep -qxF -- '- Vivante back-end area: docs/notes/gc-ubo-const-limit.md' "$tmp/ab.txt" || fail "abort area"
[ "$(grep -c '^- Cause id: gc-hang-srgb-blend$' "$tmp/eve.md")" = 1 ] || fail "--events drafts a cased id twice"
if grep -q '^- Cause id: c1$' <(python3 -I "$tool" "$tmp/empty.tsv" --causes "$tmp/ev-causes.tsv" --table "$tmp/ev-table.txt" --events); then
  fail "--events drafts a non-event id"; fi
if ev --events --table "$tmp/nonexistent" >/dev/null 2>&1; then fail "--events with an unreadable table"; fi
ev --commit c29a5ffe84f7 --slices "$x2d" --events > "$tmp/evx2.md"
block "$tmp/evx2.md" gc-wdog1-filtering-3d | grep -qx -- '- Records: 20261127-imx8mp-gles3-x2-c29a5ffe-rows01-13' || fail "x2 wdog1 records"
echo "ok: WDOG1 id draft (gc-wdog1-filtering-3d) and abort id via --events, X2 records"

# The committed map and table: every event id gets a draft; the srgb hang and the 3d WDOG1 ids name their entries.
python3 -I "$tool" "$tmp/empty.tsv" --events > "$tmp/real.md"
block "$tmp/real.md" gc-gpu-hang-fbo-srgb-blend | grep -q '^- Table entries: .*e13, e14, e15$' || fail "committed srgb hang entries"
# The Cause line is the X2 measurement of entries 13-15 (rows14-16: no hang, every case has a result),
# not a predicted hang; a case without a result there is still a hang candidate, which is why the id stays.
block "$tmp/real.md" gc-gpu-hang-fbo-srgb-blend | grep -q '^- Cause: .*measured on the Armadillo-X2 at 9bc82915' ||
  fail "committed srgb hang draft: the Cause line is not the X2 rows14-16 measurement"
if block "$tmp/real.md" gc-gpu-hang-fbo-srgb-blend | sed -n 's/^- Cause: //p' | grep -qE 'predicted|not measured'; then
  fail "committed srgb hang draft still predicts a hang"
fi
block "$tmp/real.md" gc-wdog1-filtering-3d | grep -qx -- '- Table entries: e58, e59, e60, e61, e62, e63, e64, e65, e66' || fail "committed wdog1 entries"
for id in $(awk -F'\t' '!/^#/ && NF>=3 {print $1}' "$here/imx8mp-gles3-causes.tsv" | sort -u | grep -E '(^|-)(hang|wdog1|abort)(-|$)'); do
  grep -qx -- "- Cause id: $id" "$tmp/real.md" || fail "committed event id $id not drafted"
done
echo "ok: committed map, every event id drafted"
