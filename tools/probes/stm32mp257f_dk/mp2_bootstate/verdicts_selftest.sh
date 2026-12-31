#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
#   sh tools/probes/stm32mp257f_dk/mp2_bootstate/verdicts_selftest.sh
#
# Feeds verdicts.py canned mp2_bootstate console logs and checks its summary
# line, its reasons and its exit status. The logs are made up in the shape of
# README.md's "What it prints", so the values in them are not a measurement
# (for board runs see docs/notes/stm32mp257f-dk-lane-z.md section 5):
#
#   high       a whole boot at the x1.875 level (exit 0), also with CR line
#              ends and with a prefix before each line
#   none       every pixel exact, the counter n/a (exit 0)
#   low        the x1.3125 level (exit 0)
#   mixed      one draw low, one high: level other (exit 0)
#   mismatch   the verdict says low, the counts say high (exit 3)
#   fail       the probe's FAIL line after its verdict (exit 3)
#   nopass     verdict and end line, no PASS (exit 3)
#   truncated  the log stops after the clock (exit 1)
#   failcut    FAIL and nothing after it (exit 3)
#   usage      no argument, an unreadable file (exit 2)
#
# Writes only under $TMPDIR. Prints one line per failed check and a last line
# "verdicts_selftest: N checks, M failed"; exits 0 when none failed.
#
# mp2_bootstate's console reader (verdicts.py) on canned logs: pass at each
# level, a verdict that disagrees with its counts, FAIL, cut short, usage.
# Host only, offline.
# gate-row: row: tools   mp2_bootstate verdicts.py on canned consoles (offline)
# gate-row: run: selftest_row tools/probes/stm32mp257f_dk/mp2_bootstate/verdicts_selftest.sh
set -u

here=$(cd "$(dirname "$0")" && pwd)
V="$here/verdicts.py"
tmp=$(mktemp -d "${TMPDIR:-/tmp}/mp2_bootstate_verdicts.XXXXXX") || exit 1
trap 'rm -rf "$tmp"' EXIT INT TERM

checks=0
failed=0

fail() {
  failed=$((failed + 1))
  echo "FAIL: $*"
}

# head_lines: what comes before the level's draws.
head_lines() {
  echo "bootstate: firmware state before the power-on"
  echo "bootstate: fw power-domain 0 state 0x40000000 (off)"
  echo "bootstate: fw perf domain 1 level 800000000"
  echo "bootstate: fw rc 0 have 0x3 err kind 0 step 0 a 0x0 b 0x0"
  echo "bootstate: power-on level found 800000000 set 800000000 (asked 0, 0 = the level found)"
  echo "bootstate: regs rcc-release hash 0x11111111 shown 28 changing 2"
  echo "mp2_bootstate: build 0123abcd, 1000 WAITs, lifetime 100000 ms"
  echo "bootstate: rcc gpucfgr 0x00000006 (reset released, gate on, sleep gate on)"
  echo "bootstate: rcc muxselcfgr 0x00005555"
  echo "bootstate: rcc pll3cfgr 0x01000100 0x00640005 0x00000000 0x00000200 0x00000000 0x00000001 0x00000001"
  echo "bootstate: rcc pll3 en 1 rdy 1 frefdiv 5 fbdiv 100 frac 0x000000 dsm 0 postdiv 1 1 (on) bypass 0"
  echo "bootstate: rcc pll3-khz hse 800000 hsi 1280000"
  echo "bootstate: id model 0x8000 rev 0x6205 customer 0x15 product 0x0 eco 0x0 identity 0x80006205 date 0x0 time 0x0"
  echo "bootstate: id feature 0xe0287cad"
  echo "bootstate: ctl clock_control 0x00000100"
  echo "bootstate: ctl fscale 64/64 dvfs-period 0 internal-dfs 0"
  echo "bootstate: regs hw-init hash 0x22222222 shown 30 changing 3"
  echo "bootstate: gpu-clock 800 (MHz; 800.000 MHz from 1000 WAITs x 65535 cycles in 3276750 ticks, empty 40 ticks, cntfrq 40000000 Hz)"
}

# frame <draw> <exact> <low> <high> <other>
frame() {
  echo "bootstate: $1 pixel (32,32) 0xff5a3050 want 0xff303050; frame exact $2 low $3 high $4 other $5"
}

# draws <half> <mods> <scaled> <bare>: each "exact low high other"
draws() {
  # shellcheck disable=SC2086
  frame half $1
  # shellcheck disable=SC2086
  frame mods $2
  # shellcheck disable=SC2086
  frame texel-scaled $3
  # shellcheck disable=SC2086
  frame texel-bare $4
}

tail_lines() { # <level> [counter] [alpha-got] [alpha-level]
  echo "bootstate: texel alpha scaled 0x${3:-80} want 0x80 level=${4:-none}"
  echo "bootstate: gpu-counter ${2:-800} (MHz; 800.000 MHz: total 65535000 cycles, idle 0, in 3276800 ticks)"
  echo "bootstate: verdict level=$1 found=800000000 set=800000000 clk=800 vgpu=n/a pd_before=off regs=22222222"
  echo "mp2_bootstate: PASS: readings complete"
  echo "mp2: mp2_bootstate done: PSCI SYSTEM_RESET at 15234 ms"
}

# expect <case> <file> <status> <grep -E pattern>...: the exit status, and
# each pattern on some output line.
expect() {
  _case=$1 _file=$2 _want=$3
  shift 3
  checks=$((checks + 1))
  _st=0
  python3 -I "$V" "$_file" >"$tmp/out" 2>&1 || _st=$?
  if [ "$_st" -ne "$_want" ]; then
    fail "$_case: exit $_st, want $_want; output:"
    sed 's/^/  /' "$tmp/out"
    return
  fi
  for _p in "$@"; do
    checks=$((checks + 1))
    grep -Eq -- "$_p" "$tmp/out" || fail "$_case: no line matches '$_p'; output: $(cat "$tmp/out")"
  done
}

exact4096="4096 0 0 0"
high4096="0 0 4096 0"
low4096="0 4096 0 0"

# high: the x1.875 level on three draws, the bare texel exact.
{ head_lines; draws "$high4096" "$high4096" "$high4096" "$exact4096"; tail_lines high; } >"$tmp/high.log"
expect high "$tmp/high.log" 0 \
  '^mp2_bootstate: boot result=pass level=high found=800000000 set=800000000 clk=800 counter=800 pll3-hse=800000 pll3-hsi=1280000 gpucfgr=0x00000006 model=0x8000 rev=0x6205 customer=0x15 fscale=64 vgpu=n/a pd_before=off regs=22222222 alpha=0x80/0x80/none$'
checks=$((checks + 1))
if grep -q '^mp2_bootstate: !' "$tmp/out"; then fail "high: a reason line on a good log"; fi

sed 's/$/\r/' "$tmp/high.log" >"$tmp/high-crlf.log"
expect high-crlf "$tmp/high-crlf.log" 0 'result=pass level=high .* regs=22222222 alpha=0x80/0x80/none$'

sed 's/^/[00:00:01.234] /' "$tmp/high.log" >"$tmp/high-prefix.log"
expect high-prefix "$tmp/high-prefix.log" 0 'result=pass level=high .* customer=0x15 '

# none: every pixel exact; the counter did not move.
{ head_lines; draws "$exact4096" "$exact4096" "$exact4096" "$exact4096"; tail_lines none n/a; } >"$tmp/none.log"
expect none "$tmp/none.log" 0 'result=pass level=none .* counter=n/a '

# low: the x1.3125 level, a few exact pixels beside it.
{ head_lines; draws "16 4080 0 0" "0 4096 0 0" "$low4096" "$exact4096"; tail_lines low; } >"$tmp/low.log"
expect low "$tmp/low.log" 0 'result=pass level=low '

# mixed: one draw low, one high: the probe's "other".
{ head_lines; draws "$low4096" "$high4096" "$exact4096" "$exact4096"; tail_lines other; } >"$tmp/mixed.log"
expect mixed "$tmp/mixed.log" 0 'result=pass level=other '

# mismatch: the verdict disagrees with the counts.
{ head_lines; draws "$high4096" "$high4096" "$high4096" "$exact4096"; tail_lines low; } >"$tmp/mismatch.log"
expect mismatch "$tmp/mismatch.log" 3 'result=fail level=low ' \
  '^mp2_bootstate: ! verdict level=low but the frames.* counts give high$'

# alpha: an excess beside the blue level, and a level word that disagrees.
{ head_lines; draws "$high4096" "$high4096" "$high4096" "$exact4096"; tail_lines high 800 99 excess; } >"$tmp/alpha.log"
expect alpha "$tmp/alpha.log" 0 'result=pass level=high .* alpha=0x99/0x80/excess$'
{ head_lines; draws "$high4096" "$high4096" "$high4096" "$exact4096"; tail_lines high 800 99 none; } >"$tmp/alpha-bad.log"
expect alpha-bad "$tmp/alpha-bad.log" 3 'result=fail ' \
  '^mp2_bootstate: ! alpha level=none but 0x99 against want 0x80 gives excess$'
# an older log without the alpha line: n/a.
{ head_lines; draws "$high4096" "$high4096" "$high4096" "$exact4096"; tail_lines high | grep -v 'texel alpha'; } >"$tmp/noalpha.log"
expect noalpha "$tmp/noalpha.log" 0 'result=pass level=high .* alpha=n/a$'

# fail: a step failed; the probe still prints its verdict and ends.
{
  head_lines
  echo "bootstate: verdict level=other found=800000000 set=800000000 clk=800 vgpu=n/a pd_before=off regs=22222222"
  echo "mp2_bootstate: FAIL: compile -22"
  echo "mp2: mp2_bootstate done: PSCI SYSTEM_RESET at 9000 ms"
} >"$tmp/fail.log"
expect fail "$tmp/fail.log" 3 'result=fail level=other ' '^mp2_bootstate: ! the probe failed: compile -22$'

# nopass: verdict and end line, but no PASS or FAIL.
{ head_lines; draws "$high4096" "$high4096" "$high4096" "$exact4096"; tail_lines high | grep -v PASS; } >"$tmp/nopass.log"
expect nopass "$tmp/nopass.log" 3 'result=fail ' '^mp2_bootstate: ! neither PASS nor FAIL'

# truncated: the log stops after the clock.
head_lines >"$tmp/trunc.log"
expect truncated "$tmp/trunc.log" 1 'result=incomplete level=n/a .* clk=n/a .* model=0x8000 ' \
  '^mp2_bootstate: ! no verdict and no end line'

# failcut: FAIL and nothing after it.
{ head_lines; echo "mp2_bootstate: FAIL: gpu-clock -116"; } >"$tmp/failcut.log"
expect failcut "$tmp/failcut.log" 3 'result=fail ' '! the probe failed: gpu-clock -116$'

# usage: no argument, an unreadable file.
checks=$((checks + 1))
st=0
python3 -I "$V" >/dev/null 2>&1 || st=$?
[ "$st" -eq 2 ] || fail "usage: no argument exited $st, want 2"
expect missing "$tmp/no-such.log" 2 'cannot read'

echo "verdicts_selftest: $checks checks, $failed failed"
[ "$failed" -eq 0 ]
