#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# Selftest of imx8mp-gles3-causes.py: the WDOG1 and Hang marker lines of a made-up slice README (the line format
# of imx8mp-gles3-slice.py, tools/cts/testdata/imx8mp-gles3-slice/) go to the cause ids of a made-up map by table
# entry or by last case, then to the committed map and table. Host only; writes under $TMPDIR.
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d "${TMPDIR:?TMPDIR must be set}/gles3-causes-selftest.XXXXXX")
trap 'rm -rf "$tmp"' EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }
tool="$here/imx8mp-gles3-causes.py"
T=$'\t'

# Made-up map: a non-event id first (never a candidate), hang and wdog1 ids.
cat > "$tmp/c.tsv" <<C
# made-up cause map
rc2-sized-formats${T}dEQP-GLES3.functional.*${T}not an event id
gc-hang-srgb-blend${T}dEQP-GLES3.functional.fragment_ops.blend.fbo_srgb.*${T}srgb blend hang
gc-hang-depth${T}dEQP-GLES3.functional.fragment_ops.depth.*${T}depth hang
gc-wdog1-filtering-3d${T}dEQP-GLES3.functional.texture.filtering.3d.*${T}3d filtering reset
gc-hang-filtering-3d${T}dEQP-GLES3.functional.texture.filtering.3d.*${T}3d filtering hang
gc-depth-fence-timeout${T}dEQP-GLES3.functional.fragment_ops.depth.*${T}depth fence timeout with recovery
C
# Made-up table: e00 srgb blend + depth, e01 shaders, e02 filtering.3d, e03 2d filtering.
cat > "$tmp/t.txt" <<'T'
# made-up table
dEQP-GLES3.functional.fragment_ops.blend.fbo_srgb.rgb_func_alpha_func.*,dEQP-GLES3.functional.fragment_ops.depth.*
dEQP-GLES3.functional.shaders.a.*
dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_*
dEQP-GLES3.functional.texture.filtering.2d.*
T
run() { python3 -I "$tool" "$@" --causes "$tmp/c.tsv" --table "$tmp/t.txt"; }
run_two() { python3 -I "$tool" "$@" --causes "$tmp/two.tsv" --table "$tmp/t.txt"; }

# One WDOG1 line and one Hang line, as imx8mp-gles3-slice.py writes them.
mkdir "$tmp/slice"
cat > "$tmp/slice/README.md" <<'R'
# made-up slice

## Resets and hangs

- WDOG1 e02: the entry ended on a WDOG1 reset (rc=0 verdict=done_with_resets resets=1 back_after=612s)
- Hang: e00: the entry hung (rc=1 verdict=no_record resets=absent back_after=1500s); last case dEQP-GLES3.functional.fragment_ops.blend.fbo_srgb.rgb_func_alpha_func.src.one
R
out=$(run "$tmp/slice") || fail "exit status on the made-up slice"
[ "$out" = "WDOG1${T}e02${T}gc-wdog1-filtering-3d${T}WDOG1 e02: the entry ended on a WDOG1 reset (rc=0 verdict=done_with_resets resets=1 back_after=612s)
Hang${T}e00${T}gc-hang-srgb-blend${T}Hang: e00: the entry hung (rc=1 verdict=no_record resets=absent back_after=1500s); last case dEQP-GLES3.functional.fragment_ops.blend.fbo_srgb.rgb_func_alpha_func.src.one" ] ||
  fail "made-up slice: $out"
[ "$(run "$tmp/slice/README.md")" = "$out" ] || fail "a README path and its slice directory differ"

# By entry without a case: every overlapping hang id of the entry, in map order; the last case picks one.
printf -- '- Hang: e00: the entry hung (x)\n- Hang: e00: the entry hung (x); last case dEQP-GLES3.functional.fragment_ops.depth.depth_test_func.less\n' > "$tmp/e00.md"
out=$(run "$tmp/e00.md") || fail "e00"
echo "$out" | sed -n 1p | grep -q "^Hang${T}e00${T}gc-hang-srgb-blend,gc-hang-depth${T}" || fail "e00 by entry: $out"
echo "$out" | sed -n 2p | grep -q "^Hang${T}e00${T}gc-hang-depth${T}" || fail "e00 by case: $out"
# A case no event id matches falls back to the entry.
printf -- '- Hang: e02: the entry hung (x); last case dEQP-GLES3.functional.other.x\n' > "$tmp/fb.md"
run "$tmp/fb.md" | grep -q "^Hang${T}e02${T}gc-hang-filtering-3d${T}" || fail "case fallback to entry"
# A Hang line never takes a wdog1 id; a WDOG1 line with no wdog1 id falls back to the hang ids.
printf -- '- Hang: e02: x\n- WDOG1 e00: x\n' > "$tmp/k.md"
out=$(run "$tmp/k.md") || fail "kinds"
echo "$out" | sed -n 1p | grep -q "^Hang${T}e02${T}gc-hang-filtering-3d${T}" || fail "Hang took a wdog1 id: $out"
echo "$out" | sed -n 2p | grep -q "^WDOG1${T}e00${T}gc-hang-srgb-blend,gc-hang-depth${T}" || fail "WDOG1 fallback: $out"
# Only non-event ids overlap: unclassified. Other lines are ignored.
printf 'text\n- Hang: e01: the entry hung (x)\n- e01 passed\n' > "$tmp/u.md"
[ "$(run "$tmp/u.md")" = "Hang${T}e01${T}unclassified${T}Hang: e01: the entry hung (x)" ] || fail "unclassified"
# A slice without a marker line (the 5b091df8 X2 slices) is read from its records: README verdict lines, the console
# scan's `recoveries N`, an eNN.console.txt and the Crash/Timeout/InternalError/ResourceError cases of cases.tsv.
ns="$here/testdata/imx8mp-gles3-causes/nomarker"
out=$(run "$ns") || fail "slice without marker"
n=$(echo "$out" | wc -l)
[ "$n" -ge 1 ] || fail "no events: $out"
ev() { echo "$out" | grep -E "^$1${T}$2${T}" || true; }
[ "$(ev WDOG1 e01 | cut -f3)" = "unclassified" ] || fail "no-marker WDOG1 e01 (the duplicate line counts once): $out"
[ "$(ev WDOG1 e01 | wc -l)" = 1 ] || fail "duplicate verdict line counted twice"
[ "$(ev Hang e02 | grep -c 'verdict=no_record')" = 1 ] || fail "no-marker no_record Hang e02: $out"
# e00's prose recoveries take the recovery id; e01's console file wins and has no recovery id for it
[ "$(ev Recovery e00 | cut -f3)" = "gc-depth-fence-timeout" ] || fail "no-marker Recovery e00: $out"
[ "$(ev Recovery e01 | cut -f3)" = "unclassified" ] || fail "no-marker Recovery e01 from its console: $out"
grep -q 'e01.console.txt' <<<"$(ev Recovery e01)" || fail "console file not read"
grep -q "^Hang${T}e01${T}[^${T}]*${T}Hang e01: a case ended InternalError (e01.console.txt)" <<<"$out" || fail "console InternalError: $out"
# cases.tsv: a Timeout case goes to the table entry its glob matches and names its id by the case; a case no entry holds is skipped
grep -q "^Hang${T}e02${T}gc-hang-filtering-3d${T}Hang e02: a case ended Timeout (cases.tsv)" <<<"$out" || fail "cases.tsv Timeout: $out"
! grep -q 'other.q' <<<"$out" || fail "case outside the table read"
# not_back and refused are no event; done is none
for k in e00 e03 e04; do [ -z "$(ev WDOG1 $k)" ] || fail "WDOG1 $k"; [ -z "$(ev Hang $k)" ] || fail "Hang $k"; done
[ -z "$(ev Recovery e03)" ] || fail "recoveries 0 read as an event"
# A README path of the slice reads the same records; a marker line in the README keeps the marker reading alone.
[ "$(run "$ns/README.md")" = "$out" ] || fail "README path and slice directory differ"
cp -r "$ns" "$tmp/mixed"
printf '\n- Hang: e00: the entry hung (x)\n' >> "$tmp/mixed/README.md"
[ "$(run "$tmp/mixed" | wc -l)" = 1 ] || fail "markers and records both read"
# A done_stopped entry and a done_with_resets entry that the cause map covers (an accepted-shortfall row, an id with a
# recover word) print their ids; an entry the map does not cover (e02) stays unclassified.
mp="$here/testdata/imx8mp-gles3-causes/mapped"
out=$(python3 -I "$tool" "$mp" --causes "$mp/causes.tsv" --table "$mp/table.txt") || fail "mapped slice"
grep -q "^Stop${T}e00${T}gc-made-up-stop${T}" <<<"$out" || fail "stop not mapped: $out"
grep -q "^WDOG1${T}e01${T}gc-made-up-recover${T}" <<<"$out" || fail "reset not mapped: $out"
grep -q "^WDOG1${T}e02${T}unclassified${T}" <<<"$out" || fail "unmapped reset: $out"
# One entry declared for two commits: the row of the commit the slice names; a slice naming none takes both; a
# commit with no row leaves the stop unclassified.
printf 'accepted-shortfall\te00\tgc-stop-old\t5b091df8\tr\naccepted-shortfall\te00\tgc-stop-new\t622b54b4\tr\n' > "$tmp/two.tsv"
stop="board.sh x2 e00 rc=4 verdict=done_stopped boot=kexec-dev resets=0 back_after=1s"
for c in 5b091df8:gc-stop-old 622b54b4:gc-stop-new 0123abcd:unclassified none:gc-stop-old,gc-stop-new; do
  mkdir "$tmp/two-${c%:*}"
  { [ "${c%:*}" = none ] || echo "commit ${c%:*}"; echo "$stop"; } > "$tmp/two-${c%:*}/README.md"
  out=$(run_two "$tmp/two-${c%:*}") || fail "two commits of e00 (${c%:*})"
  [ "$(cut -f1-3 <<<"$out")" = "Stop${T}e00${T}${c#*:}" ] || fail "two commits of e00 (${c%:*}): $out"
done
# Refusals: an entry outside the table, a missing README, a malformed map line, no argument.
printf -- '- Hang: e04: x\n' > "$tmp/o.md"
if run "$tmp/o.md" >/dev/null 2>&1; then fail "entry outside the table accepted"; fi
if run "$tmp/missing.md" >/dev/null 2>&1; then fail "missing README accepted"; fi
printf 'gc-hang-x\n' > "$tmp/bad.tsv"
if python3 -I "$tool" "$tmp/slice" --causes "$tmp/bad.tsv" --table "$tmp/t.txt" >/dev/null 2>&1; then
  fail "malformed map accepted"; fi
if python3 -I "$tool" >/dev/null 2>&1; then fail "no argument accepted"; fi

# The committed map holds no hang, wdog1 or abort id: no board session recorded such an event, so a
# Hang or WDOG1 line of a slice README gets 'unclassified' until a recorded event earns an id.
printf -- '- WDOG1 e58: the entry ended on a WDOG1 reset (x)\n- Hang: e13: the entry hung (x)\n' > "$tmp/r.md"
out=$(python3 -I "$tool" "$tmp/r.md") || fail "committed map"
echo "$out" | sed -n 1p | grep -q "^WDOG1${T}e58${T}unclassified${T}" || fail "committed e58: $out"
echo "$out" | sed -n 2p | grep -q "^Hang${T}e13${T}unclassified${T}" || fail "committed e13: $out"
if awk -F'\t' '!/^#/ && NF>=3 {print $1}' "$here/imx8mp-gles3-causes.tsv" | grep -qE '(^|-)(hang|wdog1|abort)(-|$)'; then
  fail "committed map: an event id without a recorded event"; fi

# The committed map holds no rc7-srgb line: an earlier gc-srgb-target line carries each of its two globs
# identically and the first match wins, so no case can reach it. The blend.fbo_srgb cause of entries
# 13-15 is gc-srgb-blend-fbo (a Fail by image compare on the X2, not a hang) and reads as measured.
awk -F'\t' '
  $1 == "rc7-srgb" { back++ }
  $1 == "gc-srgb-target" && $2 == "dEQP-GLES3.functional.fragment_ops.blend.fbo_srgb.*" { blend_shadow++ }
  $1 == "gc-srgb-target" && $2 == "dEQP-GLES3.functional.fbo.*srgb8_alpha8*" { fbo_shadow++ }
  $1 == "gc-srgb-blend-fbo" { lines++; if ($3 ~ /predicted|not measured/) bad++ }
  END { exit !(back == 0 && blend_shadow && fbo_shadow && lines && bad == 0) }' \
  "$here/imx8mp-gles3-causes.tsv" ||
  fail "committed map: an rc7-srgb line is back, a gc-srgb-target shadow is gone, or gc-srgb-blend-fbo is missing or predicts"

echo "imx8mp-gles3-causes-selftest: ok"
