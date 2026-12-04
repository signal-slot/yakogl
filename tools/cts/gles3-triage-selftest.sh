#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# Selftest of gles3-triage.py: the real am62p not-pass list and a synthetic one.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
tri="$here/gles3-triage.py"
tmp=$(mktemp -d "${TMPDIR:-/tmp}/gles3-triage.XXXXXX")
trap 'rm -rf "$tmp"' EXIT
fail() { echo "gles3-triage-selftest: FAIL: $*" >&2; exit 1; }

sum_cases() { awk '/^- cases: /{s+=$3}END{print s+0}'; }
nsec() { grep -c '^## ' || true; }

# 1. real list: group counts sum to the non-header rows, at several depths.
np="$root/docs/es3/am62p-gles3-notpass.tsv"
rows=$(grep -vc -e '^#' -e '^[[:space:]]*$' "$np")
for d in 2 4 6; do
  python3 -I "$tri" "$np" --host "$root/docs/es3/host-gles3-tip.tsv" \
    --table "$root/tools/cts/imx8mp-gles3-tree.txt" --depth "$d" >"$tmp/real$d.md"
  [ "$(sum_cases <"$tmp/real$d.md")" = "$rows" ] || fail "depth $d: sum != $rows"
done
[ "$(nsec <"$tmp/real2.md")" -le "$(nsec <"$tmp/real4.md")" ] || fail "depth 2 has more groups than depth 4"
grep -q '^- host-also-fails: ' "$tmp/real4.md" || fail "no host columns"
grep -q '^- table entries: e' "$tmp/real4.md" || fail "no table entries"

# 2. synthetic list with a synthetic host file and table.
cat >"$tmp/np.tsv" <<'T'
# header
Fail	dEQP-GLES3.functional.a.b.c.one	msg x
Fail	dEQP-GLES3.functional.a.b.c.two	msg x
NotSupported	dEQP-GLES3.functional.a.b.c.three
Fail	dEQP-GLES3.functional.a.b.d.four	Fail
Crash	dEQP-GLES3.functional.z.y.x.five	boom
NoResult	dEQP-GLES3.functional.z.y.w.six
Fail	dEQP-GLES3.functional.a.b.c.seven	msg x
Fail	dEQP-GLES3.functional.a.b.c.eight	msg x
Fail	dEQP-GLES3.functional.a.b.c.nine	msg x
Fail	dEQP-GLES3.functional.a.b.c.ten	msg x
T
printf 'gpu\tgroup\tpass\tfail\tnotsupported\tcrash\tother\nvivante\tfunctional.a\t5\t0\t0\t0\t0\nvivante\tfunctional.z\t0\t4\t0\t0\t0\n' >"$tmp/host.tsv"
printf '# t\ndEQP-GLES3.functional.a.*\ndEQP-GLES3.functional.z.*\n' >"$tmp/tree.txt"
python3 -I "$tri" "$tmp/np.tsv" --host "$tmp/host.tsv" --table "$tmp/tree.txt" >"$tmp/syn.md"
[ "$(nsec <"$tmp/syn.md")" = 4 ] || fail "synthetic: expected 4 groups, got $(nsec <"$tmp/syn.md")"
[ "$(sum_cases <"$tmp/syn.md")" = 10 ] || fail "synthetic: expected 10 cases"
sec=$(awk '/^## functional.a.b.c$/{f=1;next}/^## /{f=0}f' "$tmp/syn.md")
grep -q '^- cases: 7$' <<<"$sec" || fail "a.b.c count"
grep -q '^- board-only: 7$' <<<"$sec" || fail "a.b.c board-only"
grep -q 'e00 (7)' <<<"$sec" || fail "a.b.c entry"
[ "$(grep -c '^  - `' <<<"$sec")" = 5 ] || fail "a.b.c should list 5 examples"
sec=$(awk '/^## functional.z.y.x$/{f=1;next}/^## /{f=0}f' "$tmp/syn.md")
grep -q '^- host-also-fails: 1$' <<<"$sec" || fail "z.y.x host-also-fails"
grep -q 'e01 (1)' <<<"$sec" || fail "z.y.x entry"
python3 -I "$tri" "$tmp/np.tsv" --depth 2 >"$tmp/syn3.md"
[ "$(nsec <"$tmp/syn3.md")" = 2 ] || fail "synthetic depth 2: expected 2 groups"

# 3. pi4 row shape
printf '# h\nbuild/f-A1.txt:Fail dEQP-GLES3.functional.q.r.s.t\nNoResult dEQP-GLES3.functional.q.r.s.u\n' >"$tmp/pi4.txt"
python3 -I "$tri" "$tmp/pi4.txt" >"$tmp/pi4.md"
[ "$(sum_cases <"$tmp/pi4.md")" = 2 ] || fail "pi4 shape"

# 4. notpass --pi4 row shape: '<LABEL>.console.txt:<status> <case>' under its header.
cat >"$tmp/pi4n.txt" <<'T'
# Pi 4 dEQP-GLES3 at abcdef12: every case that is not Pass, per image of tools/cts/pi4-gles3-tree.txt
# rows: <record>:<status> <case>, sorted by case name   (<image>.console.txt = the UART console of the image, the records of d1; NoResult = the case never began)
# images run (2 of 91): A1 FO6* (*: cases of the image never began)
A1.console.txt:Fail dEQP-GLES3.functional.a.b.c.one
A1.console.txt:QualityWarning dEQP-GLES3.functional.a.b.c.two
A1.console.txt:NotSupported dEQP-GLES3.functional.a.b.c.three
FO6.console.txt:NoResult dEQP-GLES3.functional.z.y.x.four
FO6.console.txt:NoResult dEQP-GLES3.functional.z.y.x.five
FO6.console.txt:Fail dEQP-GLES3.functional.z.y.w.six
T
printf 'gpu\tgroup\tpass\tfail\tnotsupported\tcrash\tother\nv3d\tfunctional.a\t5\t0\t0\t0\t0\nv3d\tfunctional.z\t0\t4\t0\t0\t0\n' >"$tmp/hostv.tsv"
for extra in "" "--gpu v3d" "--gpu v3d --host $tmp/hostv.tsv"; do
  # shellcheck disable=SC2086
  python3 -I "$tri" "$tmp/pi4n.txt" $extra >"$tmp/pi4n.md"
  [ "$(sum_cases <"$tmp/pi4n.md")" = 6 ] || fail "pi4 console rows ($extra): expected 6 cases"
  sec=$(awk '/^## functional.z.y.x$/{f=1;next}/^## /{f=0}f' "$tmp/pi4n.md")
  grep -q '^- cases: 2$' <<<"$sec" || fail "pi4 console rows ($extra): NoResult rows of z.y.x"
done
sec=$(awk '/^## functional.z.y.w$/{f=1;next}/^## /{f=0}f' "$tmp/pi4n.md")
grep -q '^- host-also-fails: 1$' <<<"$sec" || fail "pi4 console rows: --gpu v3d host verdict"

# 5. cause families: 3- and 4-column rows, --apply, --check, family grouping.
printf '# rules\nRCx-a\tdEQP-GLES3.functional.a.*\nRCy-b\tdEQP-GLES3.functional.b.*,dEQP-GLES3.functional.c.*\tboom\n#9-wd\tdEQP-GLES3.functional.d.*\n' >"$tmp/rules.txt"
printf '# h\nFail\tdEQP-GLES3.functional.a.one\tm\nFail\tdEQP-GLES3.functional.b.two\tboom here\nNoResult\tdEQP-GLES3.functional.d.three\nFail\tdEQP-GLES3.functional.a.four\tm\tKEEP-me\n' >"$tmp/f3.tsv"
python3 -I "$tri" "$tmp/f3.tsv" --depth 2 >"$tmp/f3.md"            # 3/4-column rows parse
[ "$(sum_cases <"$tmp/f3.md")" = 4 ] || fail "family: mixed 3/4-column parse"
python3 -I "$tri" "$tmp/f3.tsv" --families "$tmp/rules.txt" --apply "$tmp/f4.tsv"
[ "$(grep -vc '^#' "$tmp/f4.tsv")" = 4 ] || fail "apply: row count"
[ "$(grep -c '^#' "$tmp/f4.tsv")" = 1 ] || fail "apply: header kept"
awk -F'\t' '!/^#/ && NF != 4 {exit 1}' "$tmp/f4.tsv" || fail "apply: not 4 columns"
grep -q "$(printf 'one\tm\tRCx-a$')" "$tmp/f4.tsv" || fail "apply: RCx-a"
grep -q "$(printf 'two\tboom here\tRCy-b$')" "$tmp/f4.tsv" || fail "apply: regex rule"
grep -q "$(printf 'three\t\t#9-wd$')" "$tmp/f4.tsv" || fail "apply: '#' family id"
grep -q "$(printf 'four\tm\tKEEP-me$')" "$tmp/f4.tsv" || fail "apply: existing family kept"
python3 -I "$tri" "$tmp/f4.tsv" >"$tmp/fam.md"                      # groups by family
[ "$(nsec <"$tmp/fam.md")" = 4 ] || fail "family grouping: expected 4 groups"
grep -q '^## RCx-a$' "$tmp/fam.md" || fail "family grouping: RCx-a heading"
grep -q '^- family: RCx-a (1)$' "$tmp/fam.md" || fail "family grouping: count"
python3 -I "$tri" "$tmp/f4.tsv" --depth 2 >"$tmp/famd.md"
grep -q '^## functional.a$' "$tmp/famd.md" || fail "--depth keeps path grouping"
python3 -I "$tri" "$tmp/f4.tsv" --check >"$tmp/chk.txt" || fail "check should pass"
[ "$(tail -n1 "$tmp/chk.txt")" = "$(printf 'total\t4')" ] || fail "check total line"
grep -qx "$(printf 'RCx-a\t1')" "$tmp/chk.txt" || fail "check first family"
# a row no rule matches is 'unassigned', and --check lists it and fails
printf 'Fail\tdEQP-GLES3.functional.z.nope\tm\n' >>"$tmp/f3.tsv"
python3 -I "$tri" "$tmp/f3.tsv" --families "$tmp/rules.txt" --apply "$tmp/f5.tsv"
grep -q "$(printf 'nope\tm\tunassigned$')" "$tmp/f5.tsv" || fail "apply: unassigned"
if python3 -I "$tri" "$tmp/f5.tsv" --check >"$tmp/o.txt" 2>"$tmp/e.txt"; then fail "check passed with unassigned"; fi
grep -q 'functional.z.nope' "$tmp/e.txt" || fail "check does not list the unassigned row"
# an empty family cell (3-column row) fails --check
if python3 -I "$tri" "$tmp/f3.tsv" --check >"$tmp/o.txt" 2>"$tmp/e.txt"; then fail "check passed with empty family"; fi
grep -q 'empty family' "$tmp/e.txt" || fail "check does not name the empty family"
# an empty outcome cell fails --check
printf '\tdEQP-GLES3.functional.a.x\tm\tRCx-a\n' >"$tmp/eo.tsv"
if python3 -I "$tri" "$tmp/eo.tsv" --check >"$tmp/o.txt" 2>"$tmp/e.txt"; then fail "check passed with empty outcome"; fi
grep -q 'empty outcome' "$tmp/e.txt" || fail "check does not name the empty outcome"
# the real list through the seeded rules: --apply gives 4 columns, --check sums or lists
python3 -I "$tri" "$np" --families "$here/am62p-gles3-families.txt" --apply "$tmp/real4.tsv"
awk -F'\t' '!/^#/ && NF != 4 {exit 1}' "$tmp/real4.tsv" || fail "real apply: not 4 columns"
if python3 -I "$tri" "$tmp/real4.tsv" --check >"$tmp/rc.txt" 2>/dev/null; then
  [ "$(tail -n1 "$tmp/rc.txt")" = "$(printf 'total\t%s' "$rows")" ] || fail "real check total"
fi

# 6. stale class. The shas are ones no repository has, so the dates decide and
#    the test does not depend on git: rows 0-1 built 2026-10-01, row 2 built
#    2026-12-01 (after every fix below).
fa=1111111111111111111111111111111111111111
fb=2222222222222222222222222222222222222222
printf '# t\ndEQP-GLES3.functional.s.*\ndEQP-GLES3.functional.t.*,dEQP-GLES3.functional.v.*\ndEQP-GLES3.functional.u.*\n' >"$tmp/stree.txt"
printf '# stale rules\nS-old\tdEQP-GLES3.functional.s.*\tbad pic\t%s@2026-11-27\nS-any\tdEQP-GLES3.functional.t.*\t-\t%s@2026-11-12\nS-new\tdEQP-GLES3.functional.u.*\t-\t%s@2026-11-27\nS-pend\tdEQP-GLES3.functional.v.*\t-\tpending:item\n' \
  "$fb" "$fb" "$fb" >"$tmp/stale.txt"
cat >"$tmp/sn.tsv" <<T
# rows 0-1: build $fa, run 2026-09-29/30
# rows 2-2: build $fa, run 2026-12-01
Fail	dEQP-GLES3.functional.s.a.one	bad picture here
Fail	dEQP-GLES3.functional.s.a.two	other message
NotSupported	dEQP-GLES3.functional.s.a.three	bad pic but not supported
Fail	dEQP-GLES3.functional.t.b.four	m
Fail	dEQP-GLES3.functional.u.c.five	m
Fail	dEQP-GLES3.functional.v.d.six	m
Fail	dEQP-GLES3.functional.w.e.seven	m
T
python3 -I "$tri" "$tmp/sn.tsv" --stale "$tmp/stale.txt" --tree "$tmp/stree.txt" --depth 3 >"$tmp/sn.md"
grep -qx -- '- stale: 2' "$tmp/sn.md" || fail "stale: total"
grep -qx -- '- open: 5' "$tmp/sn.md" || fail "stale: open total"
grep -qx -- '- total: 7' "$tmp/sn.md" || fail "stale: total line"
grep -qx -- "  - S-old: 1 (stale: expected flip on rerun ($fb))" "$tmp/sn.md" || fail "stale: message match"
grep -qx -- "  - S-any: 1 (stale: expected flip on rerun ($fb))" "$tmp/sn.md" || fail "stale: '-' regex"
grep -q 'S-new' "$tmp/sn.md" && fail "stale: a row built after the fix is stale"
grep -q 'S-pend' "$tmp/sn.md" && fail "stale: a pending fix marks a row stale"
sec=$(awk '/^## functional.s.a$/{f=1;next}/^## /{f=0}f' "$tmp/sn.md")
grep -qx -- "- stale: expected flip on rerun ($fb): S-old 1" <<<"$sec" || fail "stale: group line"
grep -qx -- '- open: 2' <<<"$sec" || fail "stale: message non-match and NotSupported stay open"
grep -q '^- suggested title: `dEQP-GLES3 functional.s.a: 2 Fail' <<<"$sec" || fail "stale: title counts open rows"
sec=$(awk '/^## functional.t.b$/{f=1;next}/^## /{f=0}f' "$tmp/sn.md")
grep -qx -- '- suggested title: none (every row stale)' <<<"$sec" || fail "stale: all-stale group title"
for g in u.c v.d w.e; do  # built after the fix, pending, no rule: open, no stale line
  sec=$(awk "/^## functional.$g\$/{f=1;next}/^## /{f=0}f" "$tmp/sn.md")
  grep -q '^- cases: 1$' <<<"$sec" || fail "stale: group $g missing"
  grep -q '^- stale' <<<"$sec" && fail "stale: group $g has a stale line"
done
# --no-stale, and an input without build headers, print what they printed before
python3 -I "$tri" "$tmp/sn.tsv" --stale "$tmp/stale.txt" --tree "$tmp/stree.txt" --depth 3 --no-stale >"$tmp/sn2.md"
grep -qi 'stale' "$tmp/sn2.md" && fail "--no-stale still prints stale"
grep -v '^# rows' "$tmp/sn.tsv" >"$tmp/sn3.tsv"
python3 -I "$tri" "$tmp/sn3.tsv" --stale "$tmp/stale.txt" --tree "$tmp/stree.txt" --depth 3 >"$tmp/sn3.md"
diff <(sed 's/sn3\.tsv/X/' "$tmp/sn3.md") <(sed 's/sn\.tsv/X/' "$tmp/sn2.md") >/dev/null || fail "no build headers: output changed"
# a bad rule line is refused
printf 'S-bad\tdEQP-GLES3.functional.s.*\t-\n' >"$tmp/bad.txt"
if python3 -I "$tri" "$tmp/sn.tsv" --stale "$tmp/bad.txt" --tree "$tmp/stree.txt" >/dev/null 2>&1; then fail "stale: rule without a commit accepted"; fi
# the real list through the built-in rules: stale and open totals, adding up
python3 -I "$tri" "$np" >"$tmp/real_s.md"
st=$(sed -n 's/^- stale: \([0-9]*\)$/\1/p' "$tmp/real_s.md")
op=$(sed -n 's/^- open: \([0-9]*\)$/\1/p' "$tmp/real_s.md" | head -n1)
[ -n "$st" ] && [ -n "$op" ] || fail "real list: no stale/open totals"
[ $((st + op)) = "$rows" ] || fail "real list: stale $st + open $op != $rows"
grep -qx -- "- total: $rows" "$tmp/real_s.md" || fail "real list: total line"

# 6b. a TSV numbered against the old 46-row tree: its rows 39+ map onto the 49-row
#     tree. Old 39 = new 39-41 (shadow), old 40 = new 42-43 (vertex), old 41 = new 44
#     (wrap). Old 40 is built after the fix (open), old 39 and 41 before it (stale).
fc=3333333333333333333333333333333333333333
printf 'S-shadow\tdEQP-GLES3.functional.texture.shadow.*\t-\t%s@2026-11-27\nS-vertex\tdEQP-GLES3.functional.texture.vertex.*\t-\t%s@2026-11-27\nS-wrap\tdEQP-GLES3.functional.texture.wrap.*\t-\t%s@2026-11-27\n' "$fb" "$fb" "$fb" >"$tmp/r46stale.txt"
r46() {  # $1: extra header line
  {
    printf '# h\n%s\n' "$1"
    printf '# rows 0-38: build %s, run 2026-10-01\n# rows 39-39: build %s, run 2026-10-01\n' "$fa" "$fa"
    printf '# rows 40-40: build %s, run 2026-12-03\n# rows 41-41: build %s, run 2026-10-01\n' "$fc" "$fa"
    printf '# rows 42-45: build %s, run 2026-10-01\n' "$fa"
    printf 'Fail\tdEQP-GLES3.functional.texture.shadow.2d.a\tm\nFail\tdEQP-GLES3.functional.texture.vertex.2d.b\tm\n'
    printf 'Fail\tdEQP-GLES3.functional.texture.wrap.repeat.c\tm\n'
  }
}
r46 '# numbering: 46 rows' >"$tmp/r46.tsv"
python3 -I "$tri" "$tmp/r46.tsv" --stale "$tmp/r46stale.txt" --depth 4 >"$tmp/r46.md" || fail "46-row numbering: tool failed"
grep -qx -- '- stale: 2' "$tmp/r46.md" || fail "46-row numbering: shadow and wrap are stale, vertex is not"
grep -q 'S-vertex' "$tmp/r46.md" && fail "46-row numbering: vertex row read as the old build"
# undeclared, a whole 0..45 run is the 46-row tree; the same ranges declared 49 rows do not fit
r46 '' >"$tmp/r46u.tsv"
python3 -I "$tri" "$tmp/r46u.tsv" --stale "$tmp/r46stale.txt" --depth 4 >"$tmp/r46u.md" || fail "46-row inferred: tool failed"
diff <(grep -v "^Input:" "$tmp/r46.md") <(grep -v "^Input:" "$tmp/r46u.md") >/dev/null || fail "46-row inferred differs from declared"
r46 '# numbering: 49 rows' | sed 's/^# rows 42-45:/# rows 42-48:/' >"$tmp/r49.tsv"
python3 -I "$tri" "$tmp/r49.tsv" --stale "$tmp/r46stale.txt" --depth 4 >"$tmp/r49.md" || fail "49-row numbering: tool failed"
grep -q 'S-vertex' "$tmp/r49.md" || fail "49-row numbering was mapped as the 46-row one"
# ranges that fit both numberings, undeclared: fail loudly
printf '# h\n# rows 40-42: build %s, run 2026-10-01\nFail\tdEQP-GLES3.functional.texture.wrap.repeat.c\tm\n' "$fa" >"$tmp/amb.tsv"
if python3 -I "$tri" "$tmp/amb.tsv" --stale "$tmp/r46stale.txt" >"$tmp/amb.txt" 2>&1; then fail "ambiguous numbering accepted"; fi
grep -q 'numbering' "$tmp/amb.txt" || fail "ambiguous numbering: error does not name numbering"
# a declaration that does not fit the ranges
sed 's/^# numbering: 46 rows/# numbering: 46 rows/; s/^# rows 42-45:/# rows 42-48:/' "$tmp/r46.tsv" >"$tmp/bad46.tsv"
if python3 -I "$tri" "$tmp/bad46.tsv" --stale "$tmp/r46stale.txt" >/dev/null 2>&1; then fail "46-row declaration with row 48 accepted"; fi
# the native-3D default is merged (00d2b81d1), no longer pending: an old build's 3D row is stale
printf '# h\n# rows 22-22: build %s, run 2026-10-01\nFail\tdEQP-GLES3.functional.texture.filtering.3d.formats.rgba8_nearest\tm\n' "$fa" >"$tmp/d3.tsv"
python3 -I "$tri" "$tmp/d3.tsv" --depth 4 >"$tmp/d3.md" || fail "3d default: tool failed"
grep -qx -- '- stale: 1' "$tmp/d3.md" || fail "3d default: still pending, not stale"
grep -q 'pending' "$tmp/d3.md" && fail "3d default: output says pending"
# the real list reads rows 39+ as its header's builds name them: tree row 43 (vertex) is df957890's
python3 -I "$tri" "$np" >/dev/null || fail "real list: tool failed"

# 7. output-budget NotSupported: the message names the refusal, a Fail row keeps RC14-mrt.
printf '# h\nNotSupported\tdEQP-GLES3.functional.fragment_out.random.8\tFramebuffer not supported at es3fFragmentOutputTests.cpp:1\nNotSupported\tdEQP-GLES3.functional.fragment_out.random.9\tFramebuffer not supported\nFail\tdEQP-GLES3.functional.fragment_out.random.24\tImage comparison failed\n' >"$tmp/ob.tsv"
python3 -I "$tri" "$tmp/ob.tsv" --families "$here/am62p-gles3-families.txt" --apply "$tmp/ob4.tsv"
grep -q "$(printf 'random.8\tFramebuffer.*\tlegit-notsupported-pvr-output-budget$')" "$tmp/ob4.tsv" || fail "output budget: seed 8"
grep -q "$(printf 'random.9\tFramebuffer not supported\tlegit-notsupported-pvr-output-budget$')" "$tmp/ob4.tsv" || fail "output budget: other seed"
grep -q "$(printf 'random.24\tImage comparison failed\tRC14-mrt$')" "$tmp/ob4.tsv" || fail "output budget: Fail seed 24 keeps RC14-mrt"

# 8. tree rows 7-9 (the precision matrix reruns on ab961f4e): a case with a result is
# never RC16-resourceerror-image7, which is only for a precision case that never ran.
PM=dEQP-GLES3.functional.shaders.builtin_functions.precision
OR='Shader output 0 is outside acceptable range'
{ printf '# h\n'
  printf 'Fail\t%s.transpose.highp_fragment.mat3\t%s\n' "$PM" "$OR"
  printf 'Fail\t%s.outerproduct.lowp_vertex.mat2x4\t%s\n' "$PM" "$OR"
  printf 'Fail\t%s.matrixcompmult.mediump_fragment.mat3x2\t%s\n' "$PM" "$OR"
  printf 'Fail\t%s.transpose.highp_fragment.mat4x3\t%s\n' "$PM" "$OR"
  printf 'QualityWarning\t%s.outerproduct.highp_vertex.mat2x3\tShader output 0 has low-quality shader precision\n' "$PM"
  printf 'Fail\t%s.matrixcompmult.lowp_fragment.mat4\tShader compilation failed at glsBuiltinPrecisionTests.cpp:4967\n' "$PM"
  printf 'NoResult\t%s.transpose.lowp_vertex.mat3\n' "$PM"
  printf 'Fail\t%s.sinh.highp_fragment.vec2\twrong\n' "$PM"
  printf 'Fail\tdEQP-GLES3.functional.fbo.invalidate.whole.unbind_blit_msaa_depth\tImage comparison failed\n'
  printf 'Fail\tdEQP-GLES3.functional.fragment_out.random.27\tglDrawElements: glGetError() returned GL_INVALID_OPERATION at es3fFragmentOutputTests.cpp:810\n'
} >"$tmp/r79.tsv"
python3 -I "$tri" "$tmp/r79.tsv" --families "$here/am62p-gles3-families.txt" --apply "$tmp/r79o.tsv" >/dev/null
fam() { awk -F'\t' -v c="$1" '$2==c {print $4}' "$tmp/r79o.tsv"; }
for c in transpose.highp_fragment.mat3 outerproduct.lowp_vertex.mat2x4 matrixcompmult.mediump_fragment.mat3x2 \
    transpose.highp_fragment.mat4x3 outerproduct.highp_vertex.mat2x3; do
  [ "$(fam "$PM.$c")" = pvr-int-outputs-past-4-regs ] || fail "rows 7-9: $c is $(fam "$PM.$c")"
done
[ "$(fam "$PM.matrixcompmult.lowp_fragment.mat4")" = pvr-draw-targets-3 ] || fail "rows 7-9: mat4 link refusal"
[ "$(fam "$PM.transpose.lowp_vertex.mat3")" = RC16-resourceerror-image7 ] || fail "rows 7-9: NoResult is RC16"
[ "$(fam "$PM.sinh.highp_fragment.vec2")" = uninvestigated-shaders-builtin-precision ] || fail "precision with a result: not RC16"
[ "$(fam dEQP-GLES3.functional.fbo.invalidate.whole.unbind_blit_msaa_depth)" = pvr-msaa-ds-resolve-blit ] || fail "row 2: msaa depth resolve blit"
[ "$(fam dEQP-GLES3.functional.fragment_out.random.27)" = pvr-int-mix-past-4-regs ] || fail "row 4: random seed refused at :810"
# the real list with its family column cleared: no precision matrix row is RC16
awk -F'\t' 'BEGIN{OFS="\t"} /^#/{print;next} NF{print $1,$2,$3}' "$np" >"$tmp/r79real.tsv"
python3 -I "$tri" "$tmp/r79real.tsv" --families "$here/am62p-gles3-families.txt" --apply "$tmp/r79real4.tsv" >/dev/null
n=$(awk -F'\t' '$2 ~ /precision\.(matrixcompmult|outerproduct|transpose)\./ && $4 == "RC16-resourceerror-image7"' "$tmp/r79real4.tsv" | wc -l)
[ "$n" = 0 ] || fail "real list: $n precision matrix row(s) map to RC16"

echo "gles3-triage-selftest: ok"
