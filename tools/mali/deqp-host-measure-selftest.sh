#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Host only, no CTS, no library: the refusal extract of
# tools/mali/deqp-host-measure.sh over fixture logs written here (heredocs
# under $TMPDIR). A fake deqp-gles2 (DEQP_RUNNER) plays the host run of four
# real mustpass cases: one refused at the link with the library's text that
# lacks the word 'refused' (#11309, docs/es2-cts-failures.md M.1 row 15),
# two refused by the back end, whose only trace is a 'yakogl-mali-refusal:'
# line in the chunk's c_NNN.out (row 17: one of them logs an empty info log,
# the other never reads one), and one clean Pass. Checked: board.tsv keeps
# the link refusal, measure.tsv gives the link case stage and family 'link'
# (the reason as its shape, the varying's name left out) and the two back-end
# cases family 'back_end' with their line's reason - the first line of a
# case wins and a line before any 'Test case' line belongs to no case -
# summary.md counts three refusals, and only the clean case is not
# reproduced. The patterns are those of the board tools (mali-deqp-run.sh's
# qpa_refusal and LINK_REFUSAL, mali-deqp-tally.py's --per-case), which the
# extract now shares.
#
# A second fixture run has the GL library's 'yakogl-refusal:' console lines
# (src/gl/refusal.rs): the 'form=1' line (no refusal), a refusal only the
# console has (a probe dEQP does not log) and one that the case's info log has
# too, its console line cut. Checked: console-only.tsv and summary.md hold the
# first kind and keep it apart, and measure.tsv does not count it.
#
#   tools/mali/deqp-host-measure-selftest.sh   prints "...: N checks passed"
#
# Host only, a second.
# gate-row: row: tools   deqp-host-measure.sh refusal extract self-test (info logs and console lines on a fixture)
# gate-row: run: tools/mali/deqp-host-measure-selftest.sh
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/../.." && pwd)
MEASURE=$HERE/deqp-host-measure.sh
# shellcheck source=tools/selftest_checks.sh
. "$HERE/../selftest_checks.sh"
# real case names of tools/cts/gles2-mustpass.txt (--cases reads the list as
# it is; the --slice side checks them against the board's texts)
LINKC=dEQP-GLES2.functional.attribute_location.bind.float
BEC=dEQP-GLES2.functional.uniform_api.info_query.array_in_struct.sampler2D_samplerCube_vertex
NLOGC=dEQP-GLES2.functional.uniform_api.info_query.basic_struct.sampler2D_samplerCube_vertex
PASSC=dEQP-GLES2.info.version
LINK_TEXT="online shaderc: a Mali link whose stages place a varying at different offsets is not lowered yet ('v_b')"
BE1="mali: a vertex shader that reads more than one texture is not built yet"
BE2="mali: several colour targets of different sizes are not built yet"
STRAY="mali: a refusal before any Test case line"
export LINK_TEXT BE1 BE2 STRAY
base=${TMPDIR:-$REPO/build}
mkdir -p "$base"
tmp=$(mktemp -d "$base/deqp-host-measure-selftest-XXXXXX")
trap 'rm -rf "$tmp"' EXIT
passed=0 failed=0
check() { # <what> <command...>
  checks_ran
  local what=$1
  shift
  if "$@" > /dev/null 2>&1; then
    passed=$((passed + 1))
    echo "  ok    $what"
  else
    failed=$((failed + 1))
    echo "  FAIL  $what"
  fi
}

mkdir -p "$tmp/slice"
# the board slice: only the link refusal is in its refusals.tsv (a back-end
# refusal is not in an info log on the board either; --cases stands in for
# the whole tree there)
{
  printf 'case\tstatus\n'
  printf '%s\tFail\n' "$LINKC"
} > "$tmp/slice/results.tsv"
{
  printf 'case\ttext\n'
  printf '%s\t%s\n' "$LINKC" "$LINK_TEXT"
} > "$tmp/slice/refusals.tsv"
printf '%s\n' "$LINKC" "$BEC" "$NLOGC" "$PASSC" > "$tmp/cases.txt"
printf '%s\t%s\n' "$LINKC" link "$BEC" beref "$NLOGC" nolog "$PASSC" none > "$tmp/scenario.tsv"
cat > "$tmp/runner.sh" <<'EOF'
#!/bin/bash
# a fixture deqp-gles2: on the stream run_chunk keeps in c_NNN.out it prints
# dEQP's "Test case '<case>' .." lines and, for the back-end kinds, the
# library's 'yakogl-mali-refusal:' lines; in the .qpa it writes each case's
# result block (the link kind with the link refusal in the program's info
# log, the beref kind with an empty one, the nolog kind without any log).
list=$1 log=$2
kind() { awk -F'\t' -v c="$1" '$1 == c { print $2; exit }' "${SCENARIO:-/dev/null}"; }
printf 'yakogl-mali-refusal: -95 %s\n' "$STRAY"
while read -r c; do
  [ -n "$c" ] || continue
  echo "Test case '$c' .."
  k=$(kind "$c")
  st=Pass
  [ "$k" = none ] || st=Fail
  printf '#beginTestCaseResult %s\n' "$c" >> "$log"
  printf '<TestCaseResult Version="0.3.4" CasePath="%s"><Result StatusCode="%s">%s</Result></TestCaseResult>\n' "$c" "$st" "$st" >> "$log"
  case $k in
    link) printf '<ShaderProgram LinkStatus="false"><InfoLog>%s</InfoLog></ShaderProgram>\n' "$LINK_TEXT" >> "$log" ;;
    beref)
      printf '<ShaderProgram LinkStatus="false"><InfoLog></InfoLog></ShaderProgram>\n' >> "$log"
      printf 'yakogl-mali-refusal: -95 %s\n' "$BE1"
      printf 'yakogl-mali-refusal: -95 %s\n' "$BE2" ;;
    nolog) printf 'yakogl-mali-refusal: -95 %s\n' "$BE1" ;;
  esac
  printf '#endTestCaseResult\n' >> "$log"
done < "$list"
EOF
chmod +x "$tmp/runner.sh"
out=$tmp/out

check "the run stage over the fixture logs exits 0" \
  env DEQP_RUNNER="$tmp/runner.sh" SCENARIO="$tmp/scenario.tsv" \
  bash "$MEASURE" --out "$out" --slice "$tmp/slice" --cases "$tmp/cases.txt" --jobs 1 --chunk 10 --stage run
check "the extract stage over them exits 0" bash "$MEASURE" --out "$out" --stage extract
check "a link refusal without the word 'refused' reaches board.tsv (#11309, M.1 row 15)" \
  grep -qF 'varying at different offsets' "$out/board.tsv"
check "all four cases ran" \
  bash -c "[ \$(wc -l < '$out/cases.txt') = 4 ]"
check "the link case reads as a link refusal (stage 'link', family 'link')" \
  awk -F'\t' -v c="$LINKC" '$1 == c && $5 == "link" && $6 == "link" { found = 1 } END { exit !found }' "$out/measure.tsv"
check "its shape is the link's reason, the varying's name left out" \
  awk -F'\t' -v c="$LINKC" -v w='a Mali link whose stages place a varying at different offsets is not lowered yet' \
    '$1 == c && $7 == w { found = 1 } END { exit !found }' "$out/measure.tsv"
check "a back-end refusal in c_NNN.out gives family 'back_end' and its reason (M.1 row 17)" \
  awk -F'\t' -v c="$BEC" '$1 == c && $5 == "be" && $6 == "back_end" && index($8, "vertex shader that reads more than one texture") { found = 1 } END { exit !found }' "$out/measure.tsv"
check "a case that never read its info log is counted the same way" \
  awk -F'\t' -v c="$NLOGC" '$1 == c && $5 == "be" && $6 == "back_end" { found = 1 } END { exit !found }' "$out/measure.tsv"
check "a case keeps its first refusal line" \
  bash -c "! grep -q 'several colour targets' '$out/measure.tsv'"
check "a refusal line before any Test case line belongs to no case" \
  bash -c "! grep -q 'before any Test case' '$out/measure.tsv'"
check "the clean Pass case keeps no host family" \
  awk -F'\t' -v c="$PASSC" '$1 == c && $6 == "" { found = 1 } END { exit !found }' "$out/measure.tsv"
check "only the clean case is not reproduced, by 'no refusal on the host'" \
  bash -c "[ \$(wc -l < '$out/not-reproduced.tsv') = 2 ] && grep -q 'no refusal on the host (dEQP Pass)' '$out/not-reproduced.tsv'"
check "summary.md counts three refusals of the four cases" \
  grep -q '4 cases asked, 4 began on the host, 3 with a refusal on the host' "$out/summary.md"

# 'yakogl-refusal:' lines. CONC: refused only on the console (a passing case).
# BOTHC: the fragment shader's refusal in the info log and, cut, on the console.
# MIXC: that, and a second refusal only on the console.
CONC=dEQP-GLES2.info.vendor
BOTHC=dEQP-GLES2.info.renderer
MIXC=dEQP-GLES2.info.extensions
FS_TEXT='online shaderc: the code generator refused this fragment shader: Mali(Valhall: an integer or boolean value is not lowered yet)'
PROBE_TEXT='online shaderc: the code generator refused this vertex shader: Mali(Valhall: a probe shape is not lowered yet)'
export FS_TEXT PROBE_TEXT
cat > "$tmp/glrunner.sh" <<'EOF'
#!/bin/bash
list=$1 log=$2
kind() { awk -F'\t' -v c="$1" '$1 == c { print $2; exit }' "$SCENARIO"; }
probe() { # <shader name>
  printf 'yakogl-refusal: compile errno=-95 shader=%s stage=vertex bytes=90: %s\n' "$1" "$PROBE_TEXT"
}
printf 'yakogl-refusal: form=1\n'
while read -r c; do
  [ -n "$c" ] || continue
  echo "Test case '$c' .."
  k=$(kind "$c")
  printf '#beginTestCaseResult %s\n' "$c" >> "$log"
  printf '<TestCaseResult><Result StatusCode="Pass">Pass</Result></TestCaseResult>\n' >> "$log"
  case $k in
    both | mix)
      printf '<ShaderProgram LinkStatus="false"><InfoLog></InfoLog><VertexShader CompileStatus="true"><ShaderSource>void main() {}</ShaderSource><InfoLog></InfoLog></VertexShader><FragmentShader CompileStatus="false"><ShaderSource>void main() {}</ShaderSource><InfoLog>%s</InfoLog></FragmentShader></ShaderProgram>\n' "$FS_TEXT" >> "$log"
      printf 'yakogl-refusal: compile errno=-95 shader=2 stage=fragment bytes=14: %s\n' "${FS_TEXT%lowered yet)}" ;;
  esac
  case $k in
    conly) probe 3; probe 3 ;;
    mix) probe 4 ;;
  esac
  printf '#endTestCaseResult\n' >> "$log"
done < "$list"
EOF
chmod +x "$tmp/glrunner.sh"
printf '%s\n' "$CONC" "$BOTHC" "$MIXC" > "$tmp/gl-cases.txt"
printf '%s\t%s\n' "$CONC" conly "$BOTHC" both "$MIXC" mix > "$tmp/gl-scenario.tsv"
gl=$tmp/gl-out
check "the run stage with the library's console lines exits 0" \
  env DEQP_RUNNER="$tmp/glrunner.sh" SCENARIO="$tmp/gl-scenario.tsv" \
  bash "$MEASURE" --out "$gl" --slice "$tmp/slice" --cases "$tmp/gl-cases.txt" --jobs 1 --chunk 10 --stage run
check "its extract stage exits 0" bash "$MEASURE" --out "$gl" --stage extract
check "a refusal seen only on the console is in console-only.tsv, once, as not otherwise refused" \
  awk -F'\t' -v c="$CONC" -v t="$PROBE_TEXT" '$1 == c { n++; ok = ($2 == "no" && $3 == "vs" && $4 == "-95" && $5 == t) } END { exit !(n == 1 && ok) }' "$gl/console-only.tsv"
check "it is not the case's first refusal: measure.tsv has no family for it" \
  awk -F'\t' -v c="$CONC" '$1 == c && $5 == "" && $6 == "" && $8 == "" { found = 1 } END { exit !found }' "$gl/measure.tsv"
check "a refusal in both places is the case's first refusal" \
  awk -F'\t' -v c="$BOTHC" '$1 == c && $6 == "intval" { found = 1 } END { exit !found }' "$gl/measure.tsv"
check "and is not counted again from the console (its line cut)" \
  awk -F'\t' -v c="$BOTHC" '$1 == c { found = 1 } END { exit found }' "$gl/console-only.tsv"
check "a second refusal of a refused case is console-only, marked as also refused" \
  awk -F'\t' -v c="$MIXC" '$1 == c { n++; ok = ($2 == "yes" && $3 == "vs") } END { exit !(n == 1 && ok) }' "$gl/console-only.tsv"
check "the form line is no refusal" bash -c "! grep -q 'form=1' '$gl/console-only.tsv' '$gl/summary.md'"
check "summary.md counts the first refusals without the console-only one" \
  grep -q '3 cases asked, 3 began on the host, 2 with a refusal on the host' "$gl/summary.md"
check "summary.md shows the console-only refusal in a section of its own" \
  bash -c "sed -n '/^### Console-only refusals/,/^### Not reproduced/p' '$gl/summary.md' | grep -qF '| a probe shape | vs | 1 | 1 | \`$CONC\` |'"
check "the family tables above that section do not hold it" \
  bash -c "! sed -n '/^| Family /,/^### Console-only refusals/p' '$gl/summary.md' | grep -q 'probe shape'"
check "a run without console lines has no such section" \
  bash -c "! grep -q 'Console-only' '$out/summary.md'"

# MALI_HOST_GPU: the identity the shim reports. A fake runner writes the two
# variables the script exports for the shim (host_osal.c reads them) into the
# case's log; no dEQP, no library.
cat > "$tmp/idrunner.sh" <<'EOF'
#!/bin/bash
echo "ident ${MALI_HOST_GPU_ID-unset} ${MALI_HOST_GPU_CORE_FEATURES-unset}" >> "$2"
EOF
chmod +x "$tmp/idrunner.sh"
printf '%s\n' "$PASSC" > "$tmp/one.txt"
idrun() { # <outdir> <env assignment...>
  local o=$1
  shift
  env "$@" DEQP_RUNNER="$tmp/idrunner.sh" bash "$MEASURE" --out "$o" --slice "$tmp/slice" \
    --cases "$tmp/one.txt" --jobs 1 --chunk 10 --stage run
}
check "the run stage with MALI_HOST_GPU unset exits 0" idrun "$tmp/id-default" -u MALI_HOST_GPU
check "unset: the shim gets the G610 identity (0xa8670005, core_features 0x0)" \
  grep -qx 'ident 0xa8670005 0x0' "$tmp/id-default/c_000.qpa"
check "unset: the run records the G610 in commit" grep -q '^gpu=g610 ' "$tmp/id-default/commit"
check "MALI_HOST_GPU=g610 exits 0" idrun "$tmp/id-g610" MALI_HOST_GPU=g610
check "g610: the shim gets the G610 identity" grep -qx 'ident 0xa8670005 0x0' "$tmp/id-g610/c_000.qpa"
check "MALI_HOST_GPU=g310v2 exits 0" idrun "$tmp/id-g310" MALI_HOST_GPU=g310v2
check "g310v2: the shim gets gpu_id 0xacb41000 and core_features 0x1" \
  grep -qx 'ident 0xacb41000 0x1' "$tmp/id-g310/c_000.qpa"
check "g310v2: the run records the identity in commit" \
  grep -q '^gpu=g310v2 gpu_id=0xacb41000 core_features=0x1$' "$tmp/id-g310/commit"
check "an unknown identity stops with exit 2" \
  bash -c "MALI_HOST_GPU=g52 bash '$MEASURE' --stage extract --out '$tmp/id-bad' >/dev/null 2>&1; [ \$? = 2 ]"
check "the usage text names both identities" \
  bash -c "bash '$MEASURE' --help | grep -q g310v2 && bash '$MEASURE' --help | grep -q g610"

# MALI_SHADER_NIR: the cargo features the library build would pass and the
# line in commit. A fake cmake in PATH copies the generated project and stops;
# no library is built.
mkdir -p "$tmp/fakebin"
cat > "$tmp/fakebin/cmake" <<'EOF'
#!/bin/bash
# cmake -S <src> -B <build>: keep the generated project, then fail
[ "$1" = -S ] && cp "$2/CMakeLists.txt" "$FAKE_CMAKE_KEEP"
echo "fake cmake" >&2
exit 1
EOF
chmod +x "$tmp/fakebin/cmake"
libfeat() { # <keepfile> <env assignment...>
  local k=$1
  shift
  env "$@" FAKE_CMAKE_KEEP="$k" PATH="$tmp/fakebin:$PATH" bash "$MEASURE" --out "$tmp/lib-out" --stage lib > /dev/null 2>&1
  [ -s "$k" ]
}
check "unset: the library project is generated" libfeat "$tmp/feat-default.txt" -u MALI_SHADER_NIR
check "MALI_SHADER_NIR=1: the library project is generated" libfeat "$tmp/feat-snir.txt" MALI_SHADER_NIR=1
check "MALI_SHADER_NIR=0: the library project is generated" libfeat "$tmp/feat-zero.txt" MALI_SHADER_NIR=0
check "unset: the library features are the Mali list (the shader NIR path), no Mali path feature" \
  grep -qx '  FEATURES osal-linux gpu-mali shaderc-online no-shader-table report-es2' "$tmp/feat-default.txt"
check "MALI_SHADER_NIR=1 is the default: the same features" \
  grep -qx '  FEATURES osal-linux gpu-mali shaderc-online no-shader-table report-es2' "$tmp/feat-snir.txt"
check "MALI_SHADER_NIR=0: the library features add mali-old-walks" \
  grep -qx '  FEATURES osal-linux gpu-mali shaderc-online no-shader-table report-es2 mali-old-walks' "$tmp/feat-zero.txt"
check "another MALI_SHADER_NIR value stops with exit 2" \
  bash -c "MALI_SHADER_NIR=yes bash '$MEASURE' --out '$tmp/lib-bad' --stage lib >/dev/null 2>&1; [ \$? = 2 ]"
check "MALI_SHADER_NIR=0 exits 0 in the run stage" idrun "$tmp/id-old" MALI_SHADER_NIR=0
check "MALI_SHADER_NIR=0: the run records shader_nir=0 in commit, after the gpu= line" \
  bash -c "grep -A1 '^gpu=' '$tmp/id-old/commit' | tail -1 | grep -qx 'shader_nir=0'"
check "MALI_SHADER_NIR=0: the library line of commit names the feature and lib-oldwalks" \
  grep -q '^library=.*lib-oldwalks .*mali-old-walks' "$tmp/id-old/commit"
check "unset: commit has no shader_nir line and the library line names no Mali path feature" \
  bash -c "! grep -q 'shader_nir' '$tmp/id-default/commit' && ! grep -q 'mali-old-walks\|mali-shader-nir' '$tmp/id-default/commit'"

total=$((passed + failed))
# checks_end names each check line that did not run
if ! checks_end || [ "$failed" -ne 0 ]; then
  echo "deqp-host-measure-selftest: $failed of $total checks failed" >&2
  exit 1
fi
echo "deqp-host-measure-selftest: $total checks passed"
