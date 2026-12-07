#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# tools/cts/slices.py on slices made here: check (a good slice and the
# malformed ones), cases (a dEQP console, a gl_test console, the Mali
# runner's results.tsv, the i.MX8MP count table), state (newest commit wins, replaces= orders slices of
# one commit, a variant stays apart) and families (first rule wins, the
# message regex, unclassified, --mustpass). Host only, a second or two.
set -u
here=$(cd "$(dirname "$0")" && pwd)
tool="$here/slices.py"
t=$(mktemp -d "${TMPDIR:-/tmp}/slices-selftest.XXXXXX")
trap 'rm -rf "$t"' EXIT
cd "$here/../.."
fail=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fail=1; }

A=$(git rev-parse HEAD~2)  # older commit
B=$(git rev-parse HEAD~1)  # newer commit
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
out=$(python3 -I "$tool" state --log "$t/log" --cases)
want="pi4 gles3: 3 cases"
case "$out" in *"$want"*"Pass 1, Fail 2"*) ok "state: one line per board and set";; *) bad "state counts: $out";; esac
case "$out" in *"Fail	dEQP-GLES3.a	${A:0:8}	2026-11-01-pi4-gles3-${A:0:8}-a-rerun	late"*) ok "state: replaces= orders slices of one commit";; *) bad "replaces: $out";; esac
case "$out" in *"Pass	dEQP-GLES3.b	${B:0:8}"*) ok "state: the newer commit wins";; *) bad "newer commit: $out";; esac
case "$out" in *"pi4 gles3 variant=knob: 1 cases"*) ok "state: a variant is shown apart";; *) bad "variant: $out";; esac
printf 'dEQP-GLES3.a\n' > "$t/mustpass.txt"
out=$(python3 -I "$tool" state --log "$t/log" --variant "" --mustpass "$t/mustpass.txt")
case "$out" in *"1 cases of 1 in the list, 0 with no result"*) ok "state --mustpass";; *) bad "mustpass: $out";; esac

# --- families --------------------------------------------------------------
printf '# rules\nimage\tdEQP-GLES3.*\tImage comparison\nlate\tdEQP-GLES3.a\n' > "$t/rules.txt"
out=$(python3 -I "$tool" families --log "$t/log" --board pi4 --set gles3 --rules "$t/rules.txt" --cases)
case "$out" in *"2 not-pass cases in 2 families"*"late"*"unclassified"*"dEQP-GLES3.c"*) ok "families: rules in order, the rest unclassified";;
  *) bad "families: $out";; esac
printf 'dEQP-GLES3.c\n' > "$t/mustpass-c.txt"
out=$(python3 -I "$tool" families --log "$t/log" --board pi4 --set gles3 --rules "$t/rules.txt" --mustpass "$t/mustpass-c.txt" --cases)
case "$out" in *"1 not-pass cases in 1 families"*"unclassified"*"dEQP-GLES3.c"*) ok "families --mustpass leaves out the cases outside the list";;
  *) bad "families --mustpass: $out";; esac

# --- the tree's own slices --------------------------------------------------
if python3 -I "$tool" check tools/cts/log/*/ >/dev/null; then ok "every slice under tools/cts/log is well formed"
else python3 -I "$tool" check tools/cts/log/*/ | grep -v ' 0 with problems'; bad "a slice under tools/cts/log is malformed"; fi

[ "$fail" = 0 ] && echo "slices-selftest: all passed" || echo "slices-selftest: FAILED"
exit "$fail"
