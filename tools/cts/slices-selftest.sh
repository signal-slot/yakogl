#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# tools/cts/slices.py on slices made here: check (a good slice and the
# malformed ones), cases (a dEQP console, a garbled T6 dEQP console and
# --mustpass, a gl_test console, the Mali
# runner's results.tsv, the i.MX8MP count table), state (newest commit wins, replaces= orders slices of
# one commit, commits made in the same second (ancestry), a variant stays apart, a listed=notpass rerun read over its scope's
# rows, testdata/slices-notpass-overlay, and against its own count table) and families (first rule wins, the
# message regex, unclassified, --mustpass) and the Armadillo-X2 record shapes
# (uboot-mmc: count table, stamped gl_test and glmark2 consoles, a gc_tiled_rt
# A/B gl_test console with per-arm CASE lines) and glmark2 consoles (hangs,
# several boots, repeated lists). Host only, a second or two.
# gate-row: row: tools   tools/cts/slices.py (check, cases, state, families)
# gate-row: run: tools/cts/slices-selftest.sh
set -u
here=$(cd "$(dirname "$0")" && pwd)
tool="$here/slices.py"
t=$(mktemp -d "${TMPDIR:-/tmp}/slices-selftest.XXXXXX")
trap 'rm -rf "$t"' EXIT
cd "$here/../.."
fail=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fail=1; }

B=$(git rev-parse HEAD~1)  # newer commit
# older commit: HEAD~2, which may share B's committer second (slices.py then goes by ancestry); a
# commit with a later clock than B's is passed over, the time being the first key
Bt=$(git log -1 --format=%ct "$B")
A=$(git log --format='%H %ct' "$B~1" | awk -v t="$Bt" '$2 <= t && !a { a = $1 } END { print a }')
[ -n "$A" ] || { echo "slices-selftest: no ancestor of HEAD~1 is as old as it (shallow clone?)" >&2; exit 1; }
spdx='# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.'

mk() {  # mk <dir> <commit> <date> <result> [extra key=value lines] ; cases from stdin when result=cases
  local d="$t/log/$1"; mkdir -p "$d"
  { echo "$spdx"; echo "# $1"; echo "board=pi4"; echo "set=gles3"; echo "commit=$2"
    echo "date=$3"; echo "result=$4"; [ -n "${5:-}" ] && printf '%s\n' "$5"; } > "$d/slice.txt"
  if [ "$4" = cases ]; then
    { echo "$spdx"; echo "# $1 cases"; printf 'case\tstatus\tvalue\tdetail\n'; cat; } > "$d/cases.tsv"
  fi
}

# --- check -----------------------------------------------------------------
printf 'dEQP-GLES3.a\tPass\t-\t\ndEQP-GLES3.b\tFail\t-\tImage comparison failed\ndEQP-GLES3.c\tFail\t-\tCompile failed\n' |
  mk "2026-11-01-pi4-gles3-${A:0:8}" "$A" 2026-11-01 cases
if python3 -I "$tool" check "$t/log/2026-11-01-pi4-gles3-${A:0:8}" >/dev/null; then ok "a good slice passes"; else bad "a good slice passes"; fi

expect_bad() {  # expect_bad <what> <word in the message> <dir>
  local out; out=$(python3 -I "$tool" check "$3" 2>&1) && { bad "$1: passed"; return; }
  case "$out" in *"$2"*) ok "$1";; *) bad "$1: $out";; esac
}
printf 'dEQP-GLES3.b\tPass\t-\t\ndEQP-GLES3.a\tPass\t-\t\n' | mk 2026-11-02-x "$A" 2026-11-02 cases
expect_bad "cases.tsv out of order" "not sorted" "$t/log/2026-11-02-x"
printf 'dEQP-GLES3.a\tPassed\t-\t\n' | mk 2026-11-03-x "$A" 2026-11-03 cases
expect_bad "an unknown status" "is not one of" "$t/log/2026-11-03-x"
printf 'dEQP-GLES3.a\tPass\t-\n' | mk 2026-11-04-x "$A" 2026-11-04 cases
expect_bad "three columns" "not 4" "$t/log/2026-11-04-x"
mk 2026-11-05-x "${A:0:8}" 2026-11-05 none
expect_bad "a short commit" "full 40-hex" "$t/log/2026-11-05-x"
mk 2026-11-06-x unknown 2026-11-06 cases </dev/null
expect_bad "commit=unknown with cases" "commit=unknown" "$t/log/2026-11-06-x"
mk 2026-11-07-x "$A" 2026-11-08 none
expect_bad "a name that is not the date" "does not start with date" "$t/log/2026-11-07-x"
mk "2026-12-08-pi4-gles3-run" "$A" 2026-12-08 none
expect_bad "a new slice named without its commit" "is not 2026-12-08-pi4-gles3-[<session>-]${A:0:8}" "$t/log/2026-12-08-pi4-gles3-run"
mk "2026-12-08-pi4-gles3-x2-${A:0:8}-rows1" "$A" 2026-12-08 none
if python3 -I "$tool" check "$t/log/2026-12-08-pi4-gles3-x2-${A:0:8}-rows1" >/dev/null; then ok "a board-variant word between the set and the sha8 is accepted"; else bad "a board-variant word between the set and the sha8 is accepted"; fi
mk "2026-12-08-pi4-gles3-x2-${B:0:8}-rows1" "$A" 2026-12-08 none
expect_bad "a variant name with another commit's sha8" "is not 2026-12-08-pi4-gles3-" "$t/log/2026-12-08-pi4-gles3-x2-${B:0:8}-rows1"
mk "2026-12-08-pi4-gles3-${B:0:8}-${A:0:8}-rows1" "$A" 2026-12-08 none
expect_bad "an 8-hex word before the sha8" "is not 2026-12-08-pi4-gles3-" "$t/log/2026-12-08-pi4-gles3-${B:0:8}-${A:0:8}-rows1"
# the i.MX8MP campaign measured on the Armadillo-X2 keeps the name <date>-imx8mp-gles3-x2-<sha8>-rows..: board=x2 is right there
x2n="2026-12-08-imx8mp-gles3-x2-${A:0:8}-rows01-13"
mk "$x2n" "$A" 2026-12-08 none
sed -i 's/^board=pi4/board=x2/' "$t/log/$x2n/slice.txt"
if python3 -I "$tool" check "$t/log/$x2n" >/dev/null; then ok "board=x2 in a *-imx8mp-gles3-x2-<sha8>-rows* slice is accepted"; else bad "board=x2 in a *-imx8mp-gles3-x2-<sha8>-rows* slice is accepted"; fi
sed -i 's/^board=x2/board=imx8mp/' "$t/log/$x2n/slice.txt"
if python3 -I "$tool" check "$t/log/$x2n" >/dev/null; then ok "board=imx8mp stays valid in that name"; else bad "board=imx8mp stays valid in that name"; fi
sed -i 's/^board=imx8mp/board=pi4/' "$t/log/$x2n/slice.txt"
expect_bad "any other board in that name" "is not 2026-12-08-pi4-gles3-" "$t/log/$x2n"
y="2026-12-08-pi4-gles3-x2-${A:0:8}-rows1"
mk "$y" "$A" 2026-12-08 none
sed -i 's/^board=pi4/board=x2/' "$t/log/$y/slice.txt"
expect_bad "board=x2 under another board's name" "is not 2026-12-08-x2-gles3-" "$t/log/$y"
rm -rf "$t/log/$x2n" "$t/log/$y"
rm -rf "$t"/log/2026-12-08-pi4-gles3-*
mk "2026-11-09-x" "$A" 2026-11-09 none "speed=fast"
expect_bad "an unknown key" "unknown key" "$t/log/2026-11-09-x"
printf 'glmark2 score\tPass\t46\tglmark2 Score\n' | mk 2026-11-10-x "$A" 2026-11-10 cases
expect_bad "a value without its unit" "no value= unit" "$t/log/2026-11-10-x"
rm -rf "$t"/log/2026-11-0[2-9]-x "$t"/log/2026-11-10-x "$t/log/2026-12-08-pi4-gles3-run"

# --- cases -----------------------------------------------------------------
c="$t/cases/2026-11-11-pi4-gles3-${B:0:8}"; mkdir -p "$c"
cat > "$c/S1.console.txt" <<'EOF'
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# a console
10:00:00 Test case 'dEQP-GLES3.b'..
10:00:00 deqp: Pass dEQP-GLES3.b
10:00:00   Pass (Pass)
10:00:01 Test case 'dEQP-GLES3.d'..
10:00:01 deqp: NotSupported dEQP-GLES3.d
10:00:01   NotSupported (ASTC not supported at x.cpp:1)
EOF
python3 -I "$tool" cases "$c" >/dev/null
if diff <(tail -n +5 "$c/cases.tsv") <(printf 'dEQP-GLES3.b\tPass\t-\t\ndEQP-GLES3.d\tNotSupported\t-\tASTC not supported at x.cpp:1\n') >/dev/null; then
  ok "cases from a dEQP console, with its message"; else bad "cases from a dEQP console: $(cat "$c/cases.tsv")"; fi
g="$t/cases/g"; mkdir -p "$g"
printf 'gl_test: case 7 tri: PASS\ngl_test: case 9 msaa: SKIP (no 4x)\ngl_test: case 12 blit: FAIL\n' > "$g/console.txt"
python3 -I "$tool" cases "$g" >/dev/null
if diff <(tail -n +5 "$g/cases.tsv") <(printf 'gl_test.12.blit\tFail\t-\t\ngl_test.7.tri\tPass\t-\t\ngl_test.9.msaa\tNotSupported\t-\tno 4x\n') >/dev/null; then
  ok "cases from a gl_test console"; else bad "cases from a gl_test console: $(cat "$g/cases.tsv")"; fi
m="$t/cases/m"; mkdir -p "$m"
printf 'case\tstatus\tdetail\ndEQP-GLES2.a\tPass\tPass\ndEQP-GLES2.b\tLost\tchunk-crash\n' > "$m/results.tsv"
python3 -I "$tool" cases "$m" >/dev/null
if diff <(tail -n +5 "$m/cases.tsv") <(printf 'dEQP-GLES2.a\tPass\t-\t\ndEQP-GLES2.b\tNoResult\t-\tchunk-crash\n') >/dev/null; then
  ok "cases from the Mali runner's results.tsv (Lost is NoResult)"; else bad "cases from results.tsv: $(cat "$m/cases.tsv")"; fi

# A NanoPC-T6 dEQP console garbled by its capture, as the 750dec0b slices
# have it: another writer's line spliced into a result line (the name's rest
# on the next line), a Test case line that lost its start or its middle (its
# result line intact), the lines between two cases lost (a result line after
# another case's Test case line), and a result line cut where the capture
# reconnected. Only the result lines that belong to the case opened last are
# read; the others are noted, never turned into a case. --mustpass leaves out
# a case the row's filter ran outside the list.
tc="$t/cases/2026-12-11-t6-gles2-S9-${B:0:8}"; mkdir -p "$tc"
cat > "$tc/T6S9R01.console.txt" <<'EOF'
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# a garbled T6 dEQP console (synthetic)
deqp: case filter 'dEQP-GLES2.functional.g.*'
Test case 'dEQP-GLES2.functional.g.a_vertex'..
deqp: Pass dEQP-GLES2.functional.g.a_vertex
  Pass (Pass)

Test case 'dEQP-GLES2.functional.g.b_fragment'..
deqp: Pass dEQP-GLES2.functional.g.b_fragyakogl-wdt: nanopc_t6 first feed at 1005 ms
ment
  Pass (Pass)

Test case 'dEQP-GLES2.functional.g.c_vertex'..
nal.g.d_vertex'..
deqp: Fail dEQP-GLES2.functional.g.d_vertex
  Fail (Failed to compile shader)

Test case 'dEQP-GLES2.functionag.e_vertex'..
deqp: Pass dEQP-GLES2.functional.g.e_vertex
  Pass (Pass)

Test case 'dEQP-GLES2.functional.g.f_vertex'..
  Pass (Pass)

deqp: Fail dEQP-GLES2.functional.g.h_vertex
  Fail (Failed to compile shader)

Test case 'dEQP-GLES2.functional.g.outside_list'..
deqp: Pass dEQP-GLES2.functional.g.outside_list
  Pass (Pass)

Test case 'dEQP-GLES2.functional.g.i_vertex'..
deqp: Pass dEQP-GLES2.functional.g
#### capture: the connection is dropped and opened again
EOF
printf 'dEQP-GLES2.functional.g.%s\n' a_vertex b_fragment c_vertex d_vertex e_vertex f_vertex h_vertex i_vertex > "$t/t6-mustpass.txt"
out=$(python3 -I "$tool" cases "$tc" --stdout 2>&1 >/dev/null)
python3 -I "$tool" cases "$tc" --mustpass "$t/t6-mustpass.txt" 2>/dev/null >/dev/null
want=$(printf 'dEQP-GLES2.functional.g.a_vertex\tPass\t-\t\ndEQP-GLES2.functional.g.d_vertex\tFail\t-\tFailed to compile shader\ndEQP-GLES2.functional.g.e_vertex\tPass\t-\t\n')
if diff <(tail -n +5 "$tc/cases.tsv") <(echo "$want") >/dev/null; then
  ok "cases from a garbled T6 dEQP console: only result lines of the opened case, the list's names"
else bad "garbled T6 console: $(cat "$tc/cases.tsv")"; fi
for n in g.b_fragyakogl-wdt: g.h_vertex g; do
  case "$out" in *"naming dEQP-GLES2.functional.$n belongs"*) ok "garbled T6 console: a note names the unread line $n";;
    *) bad "garbled T6 console: no note for $n: $out";; esac
done
case "$(sed -n 3p "$tc/cases.tsv")" in *"by tools/cts/slices.py cases --mustpass $t/t6-mustpass.txt") ok "cases --mustpass: the title names the list";;
  *) bad "cases --mustpass title: $(sed -n 3p "$tc/cases.tsv")";; esac
if python3 -I "$tool" cases "$tc" --stdout 2>/dev/null | grep -q 'g\.outside_list'; then
  ok "cases without --mustpass keeps a case outside the list"; else bad "cases without --mustpass dropped outside_list"; fi

x="$t/cases/x"; mkdir -p "$x"
printf '# index\tfilter\tbegun\tpassed\tfailed\tnotsup\tother\tnoresult\tfailing names (%s)\n' "';'-separated" > "$x/results.tsv"
printf '1\tdEQP-GLES2.functional.color_clear.*\t19\t17\t2\t0\t0\t0\tdEQP-GLES2.functional.color_clear.complex_rgba;dEQP-GLES2.functional.color_clear.complex_rgb\n' >> "$x/results.tsv"
printf 'deqp: QualityWarning dEQP-GLES2.functional.color_clear.complex_rgb\n' > "$x/e01.console.txt"
out=$(python3 -I "$tool" cases "$x")
if diff <(tail -n +5 "$x/cases.tsv") <(printf 'dEQP-GLES2.functional.color_clear.complex_rgb\tQualityWarning\t-\t\ndEQP-GLES2.functional.color_clear.complex_rgba\tFail\t-\t\n') >/dev/null &&
   case "$out" in *"needs listed=notpass"*) true;; *) false;; esac; then
  ok "cases from the i.MX8MP count table: named Fail, a console's status first, listed=notpass"
else bad "cases from the count table: $out $(cat "$x/cases.tsv")"; fi

# The Pi 5 consoles, as the Zephyr images print them (board.sh pi5's end lines:
# `deqp: summary: `, `v3d_deqp: build <id> INCOMPLETE`, `v3d_gl_test RECORD end`):
# a synthetic fixture each, with timestamps and CRLF as the leased console
# file has them. Redacted: no host, address or UART path.
p5="$t/cases/2026-12-08-pi5-gles2-${B:0:8}"; mkdir -p "$p5"
{ printf '# SPDX-License-Identifier: Apache-2.0\n# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.\n# a Pi 5 dEQP console (synthetic)\n'
  printf '%s\r\n' '12:00:00 v3d_deqp: build 0123abcd' \
    "12:00:01 Test case 'dEQP-GLES2.functional.a'.." '12:00:01 deqp: Pass dEQP-GLES2.functional.a' '12:00:01   Pass (Pass)' \
    "12:00:02 Test case 'dEQP-GLES2.functional.b'.." '12:00:02 deqp: Fail dEQP-GLES2.functional.b' '12:00:02   Fail (Image comparison failed)' \
    "12:00:03 Test case 'dEQP-GLES2.functional.c'.." '12:00:03 deqp: NotSupported dEQP-GLES2.functional.c' '12:00:03   NotSupported (no 16-bit float at x.cpp:1)' \
    '12:00:04 deqp: summary: 3 cases begun, 3 with a result, 0 without' \
    '12:00:04 v3d_deqp: build 0123abcd INCOMPLETE: 3 cases, P 1 F 1 R 0 N 1 other 0'
} > "$p5/TF.console.txt"
{ echo "$spdx"; echo "# $(basename "$p5")"; echo board=pi5; echo set=gles2; echo "commit=$B"; echo date=2026-12-08; echo result=cases; } > "$p5/slice.txt"
if python3 -I "$tool" cases "$p5" >/dev/null && python3 -I "$tool" check "$p5" >/dev/null &&
   diff <(tail -n +5 "$p5/cases.tsv") <(printf 'dEQP-GLES2.functional.a\tPass\t-\t\ndEQP-GLES2.functional.b\tFail\t-\tImage comparison failed\ndEQP-GLES2.functional.c\tNotSupported\t-\tno 16-bit float at x.cpp:1\n') >/dev/null; then
  ok "pi5 gles2 slice: cases from the rpi_5 dEQP console, then check"; else bad "pi5 gles2 slice: $(cat "$p5/cases.tsv" 2>&1)"; fi
p5g="$t/cases/2026-12-08-pi5-gltest-${B:0:8}"; mkdir -p "$p5g"
{ printf '# SPDX-License-Identifier: Apache-2.0\n# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.\n# a Pi 5 gl_test console (synthetic)\n'
  printf '%s\r\n' '12:00:00 v3d_gl_test: build 0123abcd' '12:00:05 gl_test: case 58 blend: PASS' \
    '12:00:09 v3d_gl_test: case 5 PASS' '12:00:09 v3d_gl_test: case 58 PASS' '12:00:09 v3d_gl_test: case 59 FAIL' \
    '12:00:09 v3d_gl_test: case 66 SKIP' '12:00:09 v3d_gl_test: case 67 no such case' \
    '12:00:09 v3d_gl_test: 2 of 3 cases passed (4000 ms)' '12:00:10 v3d_gl_test RECORD end, build 0123abcd'
} > "$p5g/GT.console.txt"
{ echo "$spdx"; echo "# $(basename "$p5g")"; echo board=pi5; echo set=gltest; echo "commit=$B"; echo date=2026-12-08; echo result=cases; } > "$p5g/slice.txt"
if python3 -I "$tool" cases "$p5g" >/dev/null && python3 -I "$tool" check "$p5g" >/dev/null &&
   diff <(tail -n +5 "$p5g/cases.tsv") <(printf 'gl_test.5\tPass\t-\t\ngl_test.58.blend\tPass\t-\t\ngl_test.59\tFail\t-\t\ngl_test.66\tNotSupported\t-\t\ngl_test.67\tNoResult\t-\tno such case\n') >/dev/null; then
  ok "pi5 gltest slice: cases from the board71 gl_test console (v3d_gl_test lines), then check"; else bad "pi5 gltest slice: $(cat "$p5g/cases.tsv" 2>&1)"; fi

# --- state -----------------------------------------------------------------
# B is newer than A: its b wins; c stays from A. A rerun of A's commit named
# "a-rerun" sorts before the first slice by name; replaces= puts it after.
printf 'dEQP-GLES3.b\tPass\t-\t\n' | mk "2026-11-02-pi4-gles3-${B:0:8}" "$B" 2026-11-02 cases
printf 'dEQP-GLES3.a\tFail\t-\tlate\n' | mk "2026-11-01-pi4-gles3-${A:0:8}-a-rerun" "$A" 2026-11-01 cases \
  "replaces=2026-11-01-pi4-gles3-${A:0:8}"
printf 'dEQP-GLES3.a\tCrash\t-\t\n' | mk "2026-11-03-pi4-gles3-${B:0:8}-knob" "$B" 2026-11-03 cases "variant=knob"
out=$(python3 -I "$tool" state --log "$t/log" --cases 2>&1)
want="pi4 gles3: 3 cases"
case "$out" in *"$want"*"Pass 1, Fail 2"*) ok "state: one line per board and set";; *) bad "state counts: $out";; esac
case "$out" in *"Fail	dEQP-GLES3.a	${A:0:8}	2026-11-01-pi4-gles3-${A:0:8}-a-rerun	late"*) ok "state: replaces= orders slices of one commit";; *) bad "replaces: $out";; esac
case "$out" in *"Pass	dEQP-GLES3.b	${B:0:8}"*) ok "state: the newer commit wins";; *) bad "newer commit: $out";; esac
case "$out" in *"pi4 gles3 variant=knob: 1 cases"*) ok "state: a variant is shown apart";; *) bad "variant: $out";; esac
printf 'dEQP-GLES3.a\n' > "$t/mustpass.txt"
# a commit whose slices every case of a newer run replaced is named, with its dates and slice count
t0=$t; t="$t0/hist"
printf 'dEQP-GLES3.a\tFail\t-\t\n' | mk "2026-11-01-pi4-gles3-${A:0:8}" "$A" 2026-11-01 cases
printf 'dEQP-GLES3.a\tFail\t-\t\n' | mk "2026-11-02-pi4-gles3-${A:0:8}-more" "$A" 2026-11-02 cases
printf 'dEQP-GLES3.a\tPass\t-\t\n' | mk "2026-11-05-pi4-gles3-${B:0:8}" "$B" 2026-11-05 cases
out=$(python3 -I "$tool" state --log "$t/log" 2>&1); t=$t0
case "$out" in *"commits: ${B:0:8}"*"earlier runs: ${A:0:8} (2026-11-01 .. 2026-11-02, 2 slices)"*) ok "state names the earlier runs a newer commit superseded";; *) bad "earlier runs: $out";; esac
case "$(python3 -I "$tool" state --log "$t/log")" in *"earlier runs"*) bad "earlier runs shown with none superseded";; *) ok "state: no earlier-runs line when nothing is superseded";; esac
out=$(python3 -I "$tool" state --log "$t/log" --variant "" --mustpass "$t/mustpass.txt")
case "$out" in *"1 cases of 1 in the list, 0 with no result"*) ok "state --mustpass";; *) bad "mustpass: $out";; esac
# a gl_test case named in one slice (gl_test.N.name) and unnamed in a newer
# one (gl_test.N) is one case in the state view
printf 'gl_test.5.tri\tFail\t-\t\n' | mk "2026-11-04-pi4-gles3-${A:0:8}-gt" "$A" 2026-11-04 cases
printf 'gl_test.5\tPass\t-\t\n' | mk "2026-11-05-pi4-gles3-${B:0:8}-gt" "$B" 2026-11-05 cases
for g in "2026-11-04-pi4-gles3-${A:0:8}-gt" "2026-11-05-pi4-gles3-${B:0:8}-gt"; do
  sed -i 's/^set=gles3/set=gltest/' "$t/log/$g/slice.txt"; done
out=$(python3 -I "$tool" state --log "$t/log" --board pi4 --set gltest --cases 2>&1)
case "$out" in *"pi4 gltest: 1 cases"*"Pass	gl_test.5	${B:0:8}"*) ok "state: gl_test.N and gl_test.N.name are one case";; *) bad "gl_test names: $out";; esac

# --cases: stdout is the table alone (two groups here, one case with a value,
# one case of the list in no slice), the view's other lines are on stderr
t="$t0/table"
printf 'dEQP-GLES3.a\tFail\t-\tmsg\ndEQP-GLES3.b\tPass\t12\t\n' | mk "2026-11-01-pi4-gles3-${A:0:8}" "$A" 2026-11-01 cases "value=fps"
printf 'dEQP-GLES3.a\tPass\t-\t\n' | mk "2026-11-02-pi4-gles3-${B:0:8}-knob" "$B" 2026-11-02 cases "variant=knob"
printf 'dEQP-GLES3.a\ndEQP-GLES3.b\ndEQP-GLES3.c\n' > "$t/mustpass.txt"
python3 -I "$tool" state --log "$t/log" --mustpass "$t/mustpass.txt" --cases Unnamed,Pass,Fail >"$t/table.out" 2>"$t/table.err"; t=$t0
# status, case, commit, slice, [value,] message; Unnamed: status, case, '-', '-'
if awk -F'\t' -v a="${A:0:8}" -v b="${B:0:8}" '
     $1 == "  Unnamed" { if (NF != 4 || $3 != "-" || $4 != "-") bad = 1; u++; next }
     { if (NF != ($2 == "dEQP-GLES3.b" ? 6 : 5) || ($3 != a && $3 != b)) bad = 1; n++ }
     END { exit bad || n != 3 || u != 3 }' "$t0/table/table.out"; then
  ok "state --cases: every stdout line is a table line with a commit"
else bad "state --cases table: $(cat "$t0/table/table.out")"; fi
if grep -q '^pi4 gles3: 2 cases of 3 in the list' "$t0/table/table.err" &&
   grep -q '^pi4 gles3 variant=knob: 1 cases' "$t0/table/table.err" &&
   grep -q '^  commits: ' "$t0/table/table.err" && ! grep -qP '\t' "$t0/table/table.err"; then
  ok "state --cases: the summary of every group is on stderr"
else bad "state --cases summary: $(cat "$t0/table/table.err")"; fi

# variant=snir is no current state once a later default slice built with
# mali-shader-nir has every case of it
nir="lib=libGLESv2.so.2:0,features=report-es2+mali-shader-nir"
sv="2026-11-02-pi4-gles3-${A:0:8}-snir" dv="2026-11-03-pi4-gles3-${B:0:8}"
superseded() {  # superseded <dir> <variant commit> <default commit> <meta.txt line> <default cases>
  t="$t0/$1"
  printf 'dEQP-GLES3.a\tFail\t-\t\ndEQP-GLES3.b\tPass\t-\t\n' | mk "$sv" "$2" 2026-11-02 cases "variant=snir"
  printf '%b' "$5" | mk "$dv" "$3" 2026-11-03 cases
  echo "$4" > "$t/log/$dv/meta.txt"
  out=$(python3 -I "$tool" state --log "$t/log" --cases 2>&1); t=$t0
}
both='dEQP-GLES3.a\tPass\t-\t\ndEQP-GLES3.b\tPass\t-\t\n'
shown() {  # shown <what>: the variant stays a state of its own
  case "$out" in *superseded*) bad "$1: $out";;
    *"pi4 gles3 variant=snir: 2 cases"*) ok "$1";; *) bad "$1: $out";; esac
}
superseded sup "$A" "$B" "$nir" "$both"
case "$out" in *"variant=snir: "*) bad "state: a covered snir is not current: $out";;
  *"superseded variant=snir, not a current state: ${A:0:8} in $sv"*) ok "state: a covered snir is not current, a line names it";;
  *) bad "superseded line: $out";; esac
case "$out" in *"Fail	dEQP-GLES3.a"*) bad "state: superseded cases are mixed in: $out";; *) ok "state: no case of a superseded snir is listed";; esac
out=$(python3 -I "$tool" state --log "$t0/sup/log" --variant snir 2>&1)
shown "state: --variant snir prints a superseded snir"
superseded nofeat "$A" "$B" "lib=libGLESv2.so.2:0,features=report-es2" "$both"
shown "state: a default record without the feature leaves snir apart"
superseded oldw "$A" "$B" "lib=libGLESv2.so.2:0,features=report-es2+mali-old-walks" "$both"
shown "state: an old-walks default record leaves snir apart"
superseded miss "$A" "$B" "$nir" 'dEQP-GLES3.a\tPass\t-\t\n'
shown "state: a default record that misses a case leaves snir apart"
superseded nores "$A" "$B" "$nir" 'dEQP-GLES3.a\tPass\t-\t\ndEQP-GLES3.b\tNoResult\t-\t\n'
shown "state: a case the default record has no result for leaves snir apart"
superseded older "$B" "$A" "$nir" "$both"
shown "state: a default record older than snir leaves it apart"

# --- families --------------------------------------------------------------
printf '# rules\nimage\tdEQP-GLES3.*\tImage comparison\nlate\tdEQP-GLES3.a\n' > "$t/rules.txt"
out=$(python3 -I "$tool" families --log "$t/log" --board pi4 --set gles3 --rules "$t/rules.txt" --cases)
case "$out" in *"2 not-pass cases in 2 families"*"late"*"unclassified"*"dEQP-GLES3.c"*) ok "families: rules in order, the rest unclassified";;
  *) bad "families: $out";; esac
printf 'dEQP-GLES3.c\n' > "$t/mustpass-c.txt"
out=$(python3 -I "$tool" families --log "$t/log" --board pi4 --set gles3 --rules "$t/rules.txt" --mustpass "$t/mustpass-c.txt" --cases)
case "$out" in *"1 not-pass cases in 1 families"*"unclassified"*"dEQP-GLES3.c"*) ok "families --mustpass leaves out the cases outside the list";;
  *) bad "families --mustpass: $out";; esac
# a rule file may name the variant it applies to (@variant): only that variant's view uses it
mkdir -p "$t/fdir"
printf '@variant knob\ndEQP-GLES3.a\n' > "$t/fdir/knobonly.txt"
out=$(python3 -I "$tool" families --log "$t/log" --board pi4 --set gles3 --variant knob --rules "$t/fdir")
case "$out" in *"variant=knob"*"knobonly"*) ok "families: a @variant rule applies to its variant";; *) bad "@variant knob: $out";; esac
out=$(python3 -I "$tool" families --log "$t/log" --board pi4 --set gles3 --variant "" --rules "$t/fdir")
case "$out" in *knobonly*"rule matches no"*|*"unclassified"*) case "$out" in *"  knobonly"*) bad "@variant leaked: $out";; *) ok "families: a @variant rule leaves other variants alone";; esac;; *) bad "@variant other: $out";; esac
printf '@variant\ndEQP-GLES3.a\n' > "$t/fdir/knobonly.txt"
if python3 -I "$tool" families --log "$t/log" --board pi4 --set gles3 --rules "$t/fdir" >/dev/null 2>&1; then
  bad "families: a bare @variant is refused"; else ok "families: a bare @variant is refused"; fi

# --- the Armadillo-X2's records (BOARD_BOOT=uboot-mmc, tools/board.sh x2) ------
# The slices a sign-off session builds: board=x2 and the verdict lines say
# boot=uboot-mmc. The X2's console.txt lines carry an `HH:MM:SS ` stamp, its
# gl_test image prints gc_gl_test: lines beside the runner's, and a tree half
# with no failing case has a count table and no name to list.
x2dir() {  # x2dir <name> <set> [extra key=value]: a slice directory with its slice.txt
  local d="$t/x2/$1"; mkdir -p "$d"
  { echo "$spdx"; echo "# $1"; echo board=x2; echo "set=$2"; echo "commit=$B"; echo date=2026-12-09
    echo result=cases; [ -n "${3:-}" ] && echo "$3"; true; } > "$d/slice.txt"
}
cnt='# index\tfilter\tbegun\tpassed\tfailed\tnotsup\tother\tnoresult\tfailing names (%s-separated)\n'
xa="2026-12-09-x2-gles2-${B:0:8}-a"; x2dir "$xa" gles2 listed=notpass
printf "$cnt" "';'" > "$t/x2/$xa/results.tsv"
printf '1\tdEQP-GLES2.functional.color_clear.*\t19\t19\t0\t0\t0\t0\t-\n' >> "$t/x2/$xa/results.tsv"
printf 'board.sh x2 e01 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=absent\n' > "$t/x2/$xa/README.md"
if python3 -I "$tool" cases "$t/x2/$xa" >/dev/null && python3 -I "$tool" check "$t/x2/$xa" >/dev/null &&
   [ "$(tail -n +5 "$t/x2/$xa/cases.tsv" | wc -l)" = 0 ]; then
  ok "x2 gles2 half with no failing name: an empty cases.tsv of a listed=notpass slice, cases and check accept it"
else bad "x2 gles2 half with no failing name: $(python3 -I "$tool" cases "$t/x2/$xa" 2>&1) $(python3 -I "$tool" check "$t/x2/$xa" 2>&1)"; fi
xn="2026-12-09-x2-gles2-${B:0:8}-b"; x2dir "$xn" gles2
cp "$t/x2/$xa/results.tsv" "$t/x2/$xn/results.tsv"
: > "$t/x2/$xn/cases.tsv"; { echo "$spdx"; echo "# $xn"; printf 'case\tstatus\tvalue\tdetail\n'; } > "$t/x2/$xn/cases.tsv"
expect_bad "x2 count table in a slice not marked listed=notpass" "needs listed=notpass" "$t/x2/$xn"
xz="2026-12-09-x2-gles2-${B:0:8}-c"; x2dir "$xz" gles2 listed=notpass
printf "$cnt" "';'" > "$t/x2/$xz/results.tsv"
printf '1\tdEQP-GLES2.functional.color_clear.*\t-\t-\t-\t-\t-\t-\t-\n' >> "$t/x2/$xz/results.tsv"
if python3 -I "$tool" cases "$t/x2/$xz" >/dev/null 2>&1; then bad "x2 count table with no usable row: cases wrote a result"
else ok "x2 count table whose rows are all '-' (nothing ran) is not an all-pass result"; fi
# the tree record's console behind the table: a stamped NotSupported line is listed
printf '12:00:01 deqp: NotSupported dEQP-GLES2.functional.color_clear.complex_rgb\n' > "$t/x2/$xa/e01.console.txt"
printf "$cnt" "';'" > "$t/x2/$xa/results.tsv"
printf '1\tdEQP-GLES2.functional.color_clear.*\t19\t18\t0\t1\t0\t0\t-\n' >> "$t/x2/$xa/results.tsv"
python3 -I "$tool" cases "$t/x2/$xa" >/dev/null
if diff <(tail -n +5 "$t/x2/$xa/cases.tsv") <(printf 'dEQP-GLES2.functional.color_clear.complex_rgb\tNotSupported\t-\t\n') >/dev/null; then
  ok "x2 gles2 half: a stamped NotSupported console line of the table's entry is listed"
else bad "x2 gles2 half with a NotSupported: $(cat "$t/x2/$xa/cases.tsv")"; fi

xg="2026-12-09-x2-gltest-${B:0:8}"; x2dir "$xg" gltest
{ printf '%s\n' "$spdx" '# an X2 gl_test console (synthetic)'
  printf '%s\n' '12:00:00 gc_gl_test: case 7 on the GC7000UL' \
    '12:00:01 gl_test: case 1 uniform: PASS' '12:00:02 gl_test: case 2 mrt: SKIP (no 4x msaa)' \
    '12:00:03 gl_test: case 3 blend: FAIL' \
    '12:00:04 gl_test: all: 1 of 3 cases failed (1 passed; 0 timed out; first failure case 3 at index 2; second failure case -1; 1 skipped, first skip case 2); precompiled hits 0' \
    '12:00:04 gc_gl_test: 1 of 3 cases passed; failures: first case 3, second case -1; 1 skipped, the first case 2'
} > "$t/x2/$xg/console.txt"
if python3 -I "$tool" cases "$t/x2/$xg" >/dev/null && python3 -I "$tool" check "$t/x2/$xg" >/dev/null &&
   diff <(tail -n +5 "$t/x2/$xg/cases.tsv") <(printf 'gl_test.1.uniform\tPass\t-\t\ngl_test.2.mrt\tNotSupported\t-\tno 4x msaa\ngl_test.3.blend\tFail\t-\t\n') >/dev/null; then
  ok "x2 gltest slice: cases from the stamped gl_test console (gc_gl_test: lines add no case), then check"
else bad "x2 gltest slice: $(cat "$t/x2/$xg/cases.tsv" 2>&1)"; fi

# a one-boot gc_tiled_rt A/B console: a row per case and arm; a case with no arm lines stays one row
xa2="2026-12-09-x2-gltest-${B:0:8}-ab"; x2dir "$xa2" gltest variant=tiledrtab
{ printf '%s\n' "$spdx" '# an X2 gl_test A/B console (synthetic)'
  printf '%s\n' '12:00:01 gl_test: case 3 depth: PASS' '12:00:01 I: gc_gl_test: CASE 3 arm=off PASS' \
    '12:00:01 yk-record: 594b0701 00000040' \
    '12:00:02 gl_test: case 44 es3hdr: FAIL' '12:00:02 I: gc_gl_test: CASE 44 arm=off FAIL' \
    '12:00:03 I: gc_gl_test: AB arm=off: 1 of 2 passed' \
    '12:00:04 gl_test: case 3 depth: PASS' '12:00:04 I: gc_gl_test: CASE 3 arm=on PASS' \
    '12:00:05 gl_test: case 44 es3hdr: PASS' '12:00:05 I: gc_gl_test: CASE 44 arm=on PASS' \
    '12:00:06 gl_test: case 9 plain: PASS'
} > "$t/x2/$xa2/console.txt"
if python3 -I "$tool" cases "$t/x2/$xa2" >/dev/null && python3 -I "$tool" check "$t/x2/$xa2" >/dev/null &&
   diff <(tail -n +5 "$t/x2/$xa2/cases.tsv") <(printf 'gl_test.3.depth gc_tiled_rt=off\tPass\t-\tarm=off\ngl_test.3.depth gc_tiled_rt=on\tPass\t-\tarm=on\ngl_test.44.es3hdr gc_tiled_rt=off\tFail\t-\tarm=off\ngl_test.44.es3hdr gc_tiled_rt=on\tPass\t-\tarm=on\ngl_test.9.plain\tPass\t-\t\n') >/dev/null; then
  ok "x2 gltest A/B console: one row per case and arm with arm= in the detail, an arm-less case as before"
else bad "x2 gltest A/B console: $(cat "$t/x2/$xa2/cases.tsv" 2>&1)"; fi

xm="2026-12-09-x2-glmark2-${B:0:8}"; x2dir "$xm" glmark2 value=ms
{ printf '%s\n' "$spdx" '# an X2 glmark2 console (synthetic)'
  printf '%s\n' '12:00:00 glmark2: window 800x600, stride 3200, 4 bytes a pixel' \
    '12:00:01 glmark2-mem: entry 0 before setup: [build] use-vbo=false: osal mem' \
    '12:00:11 [build] use-vbo=false:' \
    '12:00:11  FPS: 39 FrameTime: 25.751 ms' \
    '12:00:21 [build] use-vbo=true: FPS: 51 FrameTime: 19.656 ms' \
    '12:00:22 glmark2-mem: entry 2 before setup: [bump] bump-render=height: osal mem' \
    '12:00:23 [bump] bump-render=height: Set up failed' \
    '12:00:30                                   glmark2 Score: 46' \
    '12:00:30 glmark2: score 46: 2 scenes ran, 1 failed, 0 unsupported (3 list entries)'
} > "$t/x2/$xm/console.txt"
if python3 -I "$tool" cases "$t/x2/$xm" >/dev/null && python3 -I "$tool" check "$t/x2/$xm" >/dev/null &&
   diff <(tail -n +5 "$t/x2/$xm/cases.tsv") <(printf 'glmark2 [build] use-vbo=false\tPass\t25.751\t\nglmark2 [build] use-vbo=true\tPass\t19.656\t\nglmark2 [bump] bump-render=height\tFail\t-\tset up failed\nglmark2 score\tPass\t46\tglmark2 Score\n') >/dev/null; then
  ok "x2 glmark2 slice: stamped scene lines (one cut in two), the score, value=ms, then check"
else bad "x2 glmark2 slice: $(cat "$t/x2/$xm/cases.tsv" 2>&1)"; fi
# A scene whose GPU work was reset prints its FPS line all the same: it is a
# Fail without a value. A reset after a scene's line belongs to the next scene.
hung_lines() {  # hung_lines <fence> <reset>: the Vivante back end's lines of one recovered hang
  printf '%s\n' "E: fence $1 did not complete in 2000 ms (completed $(($1 - 1)))" \
    'E: === GC7000 stall dump: fence timeout ===' \
    "E: recover: GPU reset and re-initialised (reset $2); fences through $1 report a lost context" \
    'I: yakogl: GPU work lost: backend wait_kick returned -140; results that depended on it are withheld'
}
hang="$t/cases/hang"; mkdir -p "$hang"
{ printf '%s\n' '[build] use-vbo=false: FPS: 220 FrameTime: 4.545 ms'
  printf '%s' '[loop] fragment-loop=false:fragment-steps=5:vertex-steps=5:'
  hung_lines 100 1
  printf '%s\n' ' FPS: 109 FrameTime: 9.176 ms' '[pulsar] <default>: FPS: 173 FrameTime: 5.780 ms'
  hung_lines 200 2
  printf '%s\n' '[ideas] speed=duration: FPS: 147 FrameTime: 6.803 ms' '  glmark2 Score: 138' \
    'glmark2: 800x600, shown yes, GPU resets 2, GL errors recorded 0'
} > "$hang/console.txt"
hung() {  # hung <fence> <reset>: the detail of that hang
  printf 'GPU hang: fence %s did not complete in 2000 ms (completed %s); recover: GPU reset and re-initialised (reset %s); yakogl: GPU work lost: backend wait_kick returned -140' "$1" "$(($1 - 1))" "$2"
}
hang_row() { grep -F "glmark2 $1" "$hang/cases.tsv"; }
hrc=0; python3 -I "$tool" cases "$hang" >/dev/null || hrc=$?
if [ "$hrc" = 0 ] && [ "$(hang_row '[build]')" = "$(printf 'glmark2 [build] use-vbo=false\tPass\t4.545\t')" ] &&
   [ "$(hang_row '[pulsar]')" = "$(printf 'glmark2 [pulsar] <default>\tPass\t5.78\t')" ]; then
  ok "glmark2: a scene without a hang stays a Pass"; else bad "glmark2 clean scene: $(cat "$hang/cases.tsv" 2>&1)"; fi
if [ "$(hang_row '[loop]')" = "$(printf 'glmark2 [loop] fragment-loop=false:fragment-steps=5:vertex-steps=5\tFail\t-\t%s' "$(hung 100 1)")" ]; then
  ok "glmark2: a scene whose GPU work was reset is a Fail"; else bad "glmark2 hung scene: $(hang_row '[loop]')"; fi
if [ "$(hang_row '[ideas]')" = "$(printf 'glmark2 [ideas] speed=duration\tFail\t-\t%s' "$(hung 200 2)")" ]; then
  ok "glmark2: a reset between two scenes belongs to the later one"; else bad "glmark2 reset between scenes: $(hang_row '[ideas]')"; fi
{ hung_lines 300 3; echo 'glmark2: 800x600, shown yes, GPU resets 4, GL errors recorded 0'; } >> "$hang/console.txt"
out=$(python3 -I "$tool" cases "$hang" 2>&1) && out="exit 0: $out"
case "$out" in "exit 0:"*) bad "glmark2 reset outside a scene: $out";;
  *"(reset 3)"*"outside any scene"*"counts 4 GPU resets, the scenes show 2"*) ok "glmark2: a reset outside any scene and an uncounted one are problems";;
  *) bad "glmark2 reset outside a scene: $out";; esac

# A list that repeats its scenes: a hang in any pass, its result line cut by
# the hang's lines or not, is that scene's Fail with the pass and the fence.
rep="$t/cases/hang-repeat"; mkdir -p "$rep"
loop='[loop] fragment-loop=false:fragment-steps=5:vertex-steps=5'
{ for e in 0 1 2 3 4 5; do
    printf 'glmark2-mem: entry %s before setup: osal(gc) mem\n' "$e"
    case $e in
      0|2|4) printf '%s\n' '[build] use-vbo=false: FPS: 220 FrameTime: 4.545 ms'
             printf '%s\n' 'glmark2-frame: [build] use-vbo=false: 100 frames' ;;
      3) printf '%s:' "$loop"; hung_lines 100 1; printf '%s\n' ' FPS: 109 FrameTime: 9.176 ms' ;;
      5) hung_lines 200 2; printf '%s: FPS: 110 FrameTime: 9.100 ms\n' "$loop" ;;
      *) printf '%s:\n' "$loop"; printf '%s\n' ' FPS: 143 FrameTime: 6.995 ms'
         printf 'glmark2-frame: %s: 100 frames\n' "$loop" ;;
    esac
  done
  printf '%s\n' '  glmark2 Score: 138' 'glmark2: 800x600, shown yes, GPU resets 2, GL errors recorded 0'
} > "$rep/console.txt"
out=$(python3 -I "$tool" cases "$rep" --stdout 2>/dev/null)
want=$(printf 'glmark2 %s\tFail\t-\tGPU hang in 2 of 3 passes: pass 2 (entry 3): %s; pass 3 (entry 5): %s' "$loop" \
  "$(hung 100 1 | sed 's/^GPU hang: //')" "$(hung 200 2 | sed 's/^GPU hang: //')")
if [ "$(printf '%s\n' "$out" | grep -F 'glmark2 [loop]')" = "$want" ] &&
   [ "$(printf '%s\n' "$out" | grep -F 'glmark2 [build]')" = "$(printf 'glmark2 [build] use-vbo=false\tPass\t4.545\t')" ]; then
  ok "glmark2: a hang in a later pass of a repeated scene fails that scene's one row"
else bad "glmark2 repeated scene: $out"; fi
err=$(python3 -I "$tool" cases "$rep" --stdout 2>&1 >/dev/null)
case "$err" in *"outside any scene"*|*"GPU resets, the scenes show"*) bad "glmark2 repeated scene leaves a hang unplaced: $err";;
  *) ok "glmark2: every hang of a repeated list is placed in a scene";; esac
# the same console behind ISO 8601 stamps: the later pass's cut line is rejoined
iso="$t/cases/hang-repeat-iso"; mkdir -p "$iso"
sed 's/^/2026-12-06T22:04:41.697+09:00 /' "$rep/console.txt" > "$iso/console.txt"
got=$(python3 -I "$tool" cases "$iso" --stdout 2>/dev/null)
if [ "$(printf '%s\n' "$got" | grep -F 'glmark2 [loop]')" = "$want" ]; then
  ok "glmark2: a cut line of a later pass is read behind an ISO timestamp"
else bad "glmark2 repeated scene, ISO timestamps: $got"; fi

# A slice of several boots: console.txt gives the frame times and the score,
# every console is read for hangs (console-2.txt sorts before console.txt, and
# is not the one read for the values). The entry lines name no scene, as the
# sample prints them.
boot() {  # boot <ms of build> <score> <entry of loop to hang, or -> : one boot of build, loop, build, loop
  local e hung=0
  for e in 0 1 2 3; do
    printf 'glmark2-mem: entry %s before setup: osal(gc) mem: pool live 1\n' "$e"
    case $e in
      0|2) printf '[build] use-vbo=false: FPS: 220 FrameTime: %s ms\n' "$1" ;;
      *) printf '%s:' "$loop"
         if [ "$e" = "$3" ]; then hung=1; printf '\n'; hung_lines 400 1; fi
         printf '%s\n' ' FPS: 143 FrameTime: 6.995 ms' ;;
    esac
    printf 'glmark2-mem: entry %s end: osal(gc) mem: pool live 1\n' "$e"
  done
  printf '  glmark2 Score: %s\nglmark2: score %s: 4 scenes ran, 0 failed, 0 unsupported (4 list entries)\n' "$2" "$2"
  printf 'glmark2: 800x600, shown yes, GPU resets %s, GL errors recorded 0\n' "$hung"
}
two="$t/cases/two-boots"; mkdir -p "$two"
boot 4.545 138 - > "$two/console.txt"
boot 9.999 99 3 > "$two/console-2.txt"
out=$(python3 -I "$tool" cases "$two" --stdout 2>"$t/two.err"); rc=$?
if [ "$rc" = 0 ] && [ ! -s "$t/two.err" ] &&
   [ "$(printf '%s\n' "$out" | grep -F 'glmark2 [loop]')" = "$(printf 'glmark2 %s\tFail\t-\tconsole-2.txt: GPU hang in 1 of 2 passes: pass 2 (entry 3): %s' "$loop" "$(hung 400 1 | sed 's/^GPU hang: //')")" ] &&
   [ "$(printf '%s\n' "$out" | grep -F 'glmark2 [build]')" = "$(printf 'glmark2 [build] use-vbo=false\tPass\t4.545\t')" ] &&
   [ "$(printf '%s\n' "$out" | grep -F 'glmark2 score')" = "$(printf 'glmark2 score\tPass\t138\tglmark2 Score')" ]; then
  ok "glmark2: a hang in a second boot is the scene's Fail, naming the console; values are console.txt's"
else bad "glmark2 hang in a second boot (rc=$rc): $out $(cat "$t/two.err")"; fi
case "$(printf '%s\n' "$out" | sed -n 3p)" in *"from console.txt (frame times and score; GPU hangs from all 2 glmark2 consoles)"*)
  ok "glmark2: the title names the console of the values";; *) bad "glmark2 two boots title: $out";; esac

# A complete repeated list reads cleanly; a pass missing from it is reported.
full="$t/cases/repeat-full"; mkdir -p "$full"
boot 4.545 138 - > "$full/console.txt"
boot 4.545 138 - | grep '^glmark2: score' >> "$full/console.txt"  # the closing block prints it again
if out=$(python3 -I "$tool" cases "$full" --stdout 2>&1) && [ "$(printf '%s\n' "$out" | grep -c 'Pass')" = 3 ] &&
   python3 -I "$here/glmark2-ms.py" "$full/console.txt" >/dev/null 2>&1; then
  ok "glmark2: a complete repeated list reads cleanly"; else bad "glmark2 complete repeated list: $out"; fi
miss="$t/cases/repeat-miss"; mkdir -p "$miss"
boot 4.545 138 - | awk '/^\[build\]/ && ++n == 2 { next } { print }' > "$miss/console.txt"
out=$(python3 -I "$tool" cases "$miss" --stdout 2>&1 >/dev/null) && out="exit 0: $out"
case "$out" in "exit 0:"*) bad "glmark2 missing pass: $out";;
  *"pass without a result line: entry 2"*"summary says 4 scenes ran, 3 result lines read"*) ok "glmark2: a missing pass of a repeated list is reported";;
  *) bad "glmark2 missing pass: $out";; esac

# A pass that hung and printed no result line: the hang is its scene's, not the
# next entry's.
none="$t/cases/no-result"; mkdir -p "$none"
{ printf 'glmark2-mem: entry 0 before setup: osal(gc) mem\n[build] use-vbo=false: FPS: 220 FrameTime: 4.545 ms\n'
  printf 'glmark2-mem: entry 1 before setup: osal(gc) mem\n%s:\n' "$loop"; hung_lines 500 1
  printf 'glmark2-mem: entry 2 before setup: osal(gc) mem\n[pulsar] <default>: FPS: 173 FrameTime: 5.780 ms\n'
  printf '  glmark2 Score: 138\nglmark2: 800x600, shown yes, GPU resets 1, GL errors recorded 0\n'
} > "$none/console.txt"
out=$(python3 -I "$tool" cases "$none" --stdout 2>"$t/none.err"); rc=$?
if [ "$rc" = 1 ] && grep -qF "in $loop (entry 1), which printed no result" "$t/none.err" &&
   [ "$(printf '%s\n' "$out" | grep -F 'glmark2 [loop]')" = "$(printf 'glmark2 %s\tFail\t-\t%s' "$loop" "$(hung 500 1)")" ] &&
   [ "$(printf '%s\n' "$out" | grep -F 'glmark2 [pulsar]')" = "$(printf 'glmark2 [pulsar] <default>\tPass\t5.78\t')" ]; then
  ok "glmark2: a hung pass without a result line is its scene's Fail and a problem"
else bad "glmark2 pass without a result line (rc=$rc): $out $(cat "$t/none.err")"; fi

# An A/B image: each arm's count is its own, the summary is the last arm's, and
# glmark2-result: repeats upstream's line with its own rounding.
ab="$t/cases/arms"; mkdir -p "$ab"
{ for arm in off on; do
    printf 'glmark2-mem: entry 0 arm=%s before setup: osal(gc) mem\n[build] use-vbo=false: FPS: 220 FrameTime: 4.545 ms\n' "$arm"
    printf 'glmark2-result: arm=%s [build] use-vbo=false: FPS: 220 FrameTime: 4.546 ms\n' "$arm"
    printf 'glmark2: arm=%s: score 220, ran 1, failed 0, unsupported 0\n' "$arm"
  done
  printf '  glmark2 Score: 220\nglmark2: score 220: 1 scenes ran, 0 failed, 0 unsupported (1 list entries)\n'
} > "$ab/console.txt"
if out=$(python3 -I "$tool" cases "$ab" --stdout 2>&1); then ok "glmark2: an A/B console's two arms read cleanly"
else bad "glmark2 A/B console: $out"; fi

mkdir -p "$t/x2log"; cp -r "$t/x2/$xn" "$t/x2/$xm" "$t/x2/$xg" "$t/x2/$xz" "$t/x2log/" 2>/dev/null; rm -rf "$t/x2log"/*-c "$t/x2log"/*-b
cp -r "$t/x2/$xa" "$t/x2log/"
out=$(python3 -I "$tool" state --log "$t/x2log" --board x2 --set gles2 2>&1)
case "$out" in *"x2 gles2 (not-pass cases only"*"NotSupported 1"*) ok "state --board x2 --set gles2 reads a listed=notpass X2 slice";; *) bad "x2 state gles2: $out";; esac
out=$(python3 -I "$tool" state --log "$t/x2log" --board x2 --set glmark2 2>&1)
case "$out" in *"x2 glmark2: "*"Fail 1"*) ok "state --board x2 --set glmark2";; *) bad "x2 state glmark2: $out";; esac

# --- the reTerminal (a CM4 running the Pi 4's V3D 4.2 work): board=reterminal ---
rn="2026-12-08-reterminal-gles3-${B:0:8}-rows00-15"; mkdir -p "$t/rt/$rn"
{ echo "$spdx"; echo "# $rn (measured on the reTerminal, CM4)"; echo board=reterminal; echo set=gles3
  echo "commit=$B"; echo date=2026-12-08; echo result=cases; } > "$t/rt/$rn/slice.txt"
{ echo "$spdx"; echo "# $rn cases"; printf 'case\tstatus\tvalue\tdetail\n'
  printf 'dEQP-GLES3.a\tPass\t-\t\ndEQP-GLES3.b\tFail\t-\tImage comparison failed\n'; } > "$t/rt/$rn/cases.tsv"
if python3 -I "$tool" check "$t/rt/$rn" >/dev/null; then ok "a reterminal gles3 slice passes check"; else bad "reterminal slice: $(python3 -I "$tool" check "$t/rt/$rn" 2>&1)"; fi
out=$(python3 -I "$tool" state --log "$t/rt" --board reterminal --set gles3 2>&1)
case "$out" in *"reterminal gles3"*"Fail 1"*) ok "state --board reterminal --set gles3 shows it";; *) bad "reterminal state: $out";; esac
cn="2026-12-08-cm4-gles3-${B:0:8}-rows00-15"; cp -r "$t/rt/$rn" "$t/rt/$cn"; sed -i 's/^board=reterminal/board=cm4/' "$t/rt/$cn/slice.txt"
expect_bad "a slice whose board is cm4 (the alias, not a slice board)" "board=cm4" "$t/rt/$cn"
rm -rf "$t/rt/$cn"

# --- a listed=notpass rerun newer than a listed=all slice (testdata/slices-notpass-overlay) ---
# The rerun's scope= names row 9 of the i.MX8MP GLES3 tree: over that row it is a
# whole result, so a case of the row it does not name passed at its commit and
# replaces the older slice's Fail; a case it names keeps its own status; a case
# of row 10 (not rerun) stays from the older slice. A rerun whose scope names
# no tree rows, a row the tree lacks, or rows that miss a case it names is refused.
ov="$here/testdata/slices-notpass-overlay/log"
P=dEQP-GLES3.functional.fbo
out=$(python3 -I "$tool" state --log "$ov" --board x2 --set gles3 --cases 2>&1); rc=$?
if [ "$rc" = 0 ] &&
   grep -q "^  Pass	$P.completeness.renderable.texture.color0.depth24_stencil8	bbbbbbbb	" <<<"$out" &&
   grep -q "^  Fail	$P.completeness.renderable.texture.color0.r16i	bbbbbbbb	" <<<"$out" &&
   grep -q "^  Fail	$P.msaa.2_samples.depth24_stencil8	aaaaaaaa	" <<<"$out" &&
   grep -q "^  commits: bbbbbbbb (.*), aaaaaaaa (" <<<"$out" &&
   grep -q "bbbbbbbb-rerun names only its not-pass cases (listed=notpass); its scope= is rows 9 of" <<<"$out" &&
   ! grep -q "some slices name only" <<<"$out"; then
  ok "state reads a listed=notpass rerun over its scope's rows: unnamed cases pass, row 10 stays, the output says why"
else bad "notpass overlay (rc=$rc): $out"; fi
if python3 -I "$tool" check "$ov"/*/ >/dev/null; then ok "the notpass-overlay fixture slices pass check"
else bad "notpass-overlay fixture: $(python3 -I "$tool" check "$ov"/*/ 2>&1)"; fi
ovr="2026-12-11-x2-gles3-bbbbbbbb-rerun"
overlay_refused() {  # overlay_refused <what> <word in the message> <sed on the rerun's slice.txt> [case line to add]
  rm -rf "$t/ov"; cp -r "$ov" "$t/ov"; sed -i "$3" "$t/ov/$ovr/slice.txt"
  [ -n "${4:-}" ] && printf '%s\n' "$4" >> "$t/ov/$ovr/cases.tsv"
  local o; o=$(python3 -I "$tool" state --log "$t/ov" --board x2 --set gles3 2>&1) && { bad "$1: exit 0"; return; }
  case "$o" in *"$2"*) ok "$1";; *) bad "$1: $o";; esac
}
overlay_refused "a newer listed=notpass slice whose scope names no tree rows is refused" "is newer than" \
  's/^scope=.*/scope=a rerun of some fbo cases/'
overlay_refused "a newer listed=notpass slice whose scope names a row the tree lacks is refused" "has rows 1-" \
  's/^scope=rows 9 /scope=rows 9, 999 /'
overlay_refused "a newer listed=notpass slice naming a case outside its scope's rows is refused" "outside them" \
  's/^x/x/' "$P.msaa.2_samples.depth24_stencil8	Fail	-	"

# --- the rerun with its own count table: is an unnamed case a Pass? ---
# The same made-up rerun of row 9, now with a results.tsv for the row. Counts
# that agree with cases.tsv read as without a table; a not-pass result the
# table only counts leaves the row's unnamed cases Unresolved.
filt9=$(grep -v '^#' "$here/imx8mp-gles3-tree.txt" | sed -n 9p)
n9=$(python3 -I - "$here/imx8mp-gles3-merge.py" "$here" <<'EOF'
import importlib.util, sys
sp = importlib.util.spec_from_file_location("m", sys.argv[1]); m = importlib.util.module_from_spec(sp); sp.loader.exec_module(m)
t = m.load_table(sys.argv[2] + "/imx8mp-gles3-tree.txt")
print(len(m.entry_cases(t, sys.argv[2] + "/gles3-mustpass.txt")[8]))
EOF
)
named=$P.completeness.renderable.texture.color0.r16i
unnamed=$P.completeness.renderable.texture.color0.depth24_stencil8
counted() {  # counted <what> <status of the unnamed case> <passed> <failed> <notsup> <failing names>: row 9's counts
  rm -rf "$t/ov"; cp -r "$ov" "$t/ov"
  { printf "$cnt" "';'"; printf '8\t%s\t-\t%s\t%s\t%s\t0\t-\t%s\n' "$filt9" "$3" "$4" "$5" "$6"; } > "$t/ov/$ovr/results.tsv"
  row9_is "$1" "$2"
}
row9_is() {  # row9_is <what> <status of the unnamed case> [cases of row 9 named, default 1]: over $t/ov; the named Fail and row 10 never move
  local o; o=$(python3 -I "$tool" state --log "$t/ov" --board x2 --set gles3 --cases 2>&1)
  if grep -q "^  $2	$unnamed	bbbbbbbb	" <<<"$o" && grep -q "^  Fail	$named	bbbbbbbb	" <<<"$o" &&
     grep -q "^  Fail	$P.msaa.2_samples.depth24_stencil8	aaaaaaaa	" <<<"$o" &&
     { if [ "$2" = Pass ]; then ! grep -q Unresolved <<<"$o"
       else grep -q "Unresolved $((n9 - ${3:-1}))\$" <<<"$o" && grep -q "cases of rows 9 it does not name are Unresolved" <<<"$o" &&
            ! grep -q "^  Pass	.*	bbbbbbbb	" <<<"$o"; fi; }; then ok "$1"
  else bad "$1: $(grep -v "^  Unresolved	\|^  Pass	" <<<"$o")"; fi
}
rm -rf "$t/ov"; cp -r "$ov" "$t/ov"
row9_is "count table: a slice without one reads as before, its unnamed cases passed" Pass
counted "count table: counts that agree with cases.tsv, the unnamed cases passed" Pass $((n9 - 1)) 1 0 "$named"
counted "count table: a NotSupported counted and not named, the unnamed cases are Unresolved" Unresolved $((n9 - 2)) 1 1 "$named"
out=$(python3 -I "$tool" families --log "$t/ov" --board x2 --set gles3 --rules "$t/rules.txt" --tsv 2>"$t/fam.err")
if ! grep -q Unresolved <<<"$out" && grep -q "	$named	" <<<"$out" && grep -q "$((n9 - 1)) Unresolved cases are in no family" "$t/fam.err"; then
  ok "families: Unresolved cases are not in the not-pass list, a note counts them"; else bad "families with Unresolved: $out $(cat "$t/fam.err")"; fi
counted "count table: as many passes as unnamed cases, a not-pass result that may be outside the list: Unresolved" \
  Unresolved $((n9 - 1)) 1 11 "$named"
counted "count table: a failing name and a crc: word outside the list are told apart, the unnamed cases passed" \
  Pass $((n9 - 1)) 3 0 "$named;$P.outside.the_list;crc:118d"
# a CRC group `a,b` is one result with two candidates, both in cases.tsv; listed twice it is two
pair=$P.completeness.renderable.texture.color0.r8i
grouped() {  # grouped <what> <status of the unnamed case> <passed> <failed> <notsup> <failing names>: cases.tsv names the pair too
  local c="$t/ov/$ovr/cases.tsv"
  rm -rf "$t/ov"; cp -r "$ov" "$t/ov"
  { head -4 "$c"; { tail -n +5 "$c"; printf '%s\tFail\t-\t\n' "$pair"; } | LC_ALL=C sort; } > "$t/pair.tsv" && mv "$t/pair.tsv" "$c"
  { printf "$cnt" "';'"; printf '8\t%s\t-\t%s\t%s\t%s\t0\t-\t%s\n' "$filt9" "$3" "$4" "$5" "$6"; } > "$t/ov/$ovr/results.tsv"
  row9_is "$1" "$2" 2
}
grouped "count table: a CRC pair listed once is one result, a NotSupported beside it is not hidden: Unresolved" \
  Unresolved $((n9 - 2)) 1 1 "$named,$pair"
grouped "count table: a CRC pair listed once and nothing else, the unnamed cases passed" Pass $((n9 - 1)) 1 0 "$named,$pair"
grouped "count table: a CRC pair listed twice is two results, the unnamed cases passed" \
  Pass $((n9 - 2)) 2 0 "$named,$pair;$named,$pair"
grouped "count table: a CRC pair listed twice and a NotSupported: Unresolved" \
  Unresolved $((n9 - 3)) 2 1 "$named,$pair;$named,$pair"
counted "count table: a failing name outside the list does not stand for a list case without a result: Unresolved" \
  Unresolved $((n9 - 2)) 2 0 "$named;$P.outside.the_list"
counted "count table: fewer results than the row has cases, the unnamed cases are Unresolved" Unresolved $((n9 - 5)) 1 0 "$named"
counted "count table: no count for the row, the unnamed cases are Unresolved" Unresolved - - - -

# --- commits made in the same second --------------------------------------
# A repository of its own, so the times do not depend on the checkout's history: a copy of the
# tool inside it asks its git. The older commit's record has the later run date.
r="$t/sec"; mkdir -p "$r/tools/cts"; cp "$tool" "$r/tools/cts/slices.py"
sgit() {
  env -u GIT_DIR -u GIT_WORK_TREE GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@example.invalid \
    GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@example.invalid \
    GIT_AUTHOR_DATE='1700000000 +0000' GIT_COMMITTER_DATE='1700000000 +0000' \
    git -C "$r" -c commit.gpgsign=false -c core.hooksPath=/dev/null "$@"
}
sgit init -q
sgit commit -q --allow-empty -m older; old=$(sgit rev-parse HEAD)
sgit commit -q --allow-empty -m newer; new=$(sgit rev-parse HEAD)
sstate() {  # state of the two records, by the copy of the tool
  env -u GIT_DIR -u GIT_WORK_TREE python3 -I "$r/tools/cts/slices.py" state --log "$t/log" --cases 2>&1
}
rm -rf "$t/log"
printf 'dEQP-GLES3.a\tPass\t-\t\n' | mk "2026-11-04-pi4-gles3-${new:0:8}" "$new" 2026-11-04 cases
printf 'dEQP-GLES3.a\tFail\t-\t\n' | mk "2026-11-05-pi4-gles3-${old:0:8}" "$old" 2026-11-05 cases
out=$(sstate)
case "$out" in *"Pass	dEQP-GLES3.a	${new:0:8}"*) ok "state: of two commits of one second the descendant's record is newer";;
  *) bad "same second: $out";; esac
printf 'dEQP-GLES3.a\tFail\t-\t\n' | mk "2026-11-05-pi4-gles3-${old:0:8}" "$old" 2026-11-05 cases \
  "replaces=2026-11-04-pi4-gles3-${new:0:8}"
out=$(sstate)
case "$out" in *"Fail	dEQP-GLES3.a	${old:0:8}"*) ok "state: replaces= goes before the ancestry of one second";;
  *) bad "same second, replaces: $out";; esac

# --- the tree's own slices --------------------------------------------------
if python3 -I "$tool" check tools/cts/log/*/ >/dev/null; then ok "every slice under tools/cts/log is well formed"
else python3 -I "$tool" check tools/cts/log/*/ | grep -v ' 0 with problems'; bad "a slice under tools/cts/log is malformed"; fi

[ "$fail" = 0 ] && echo "slices-selftest: all passed" || echo "slices-selftest: FAILED"
exit "$fail"
