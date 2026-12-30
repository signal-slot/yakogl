#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
#   bash tools/probes/stm32mp257f_dk/mp2_bootstate_sweep/verdicts_selftest.sh
#
# Feeds verdicts.py canned mp2_bootstate_sweep console logs and checks its
# per-step lines, its boot line, its reasons and its exit status. The logs
# are made up in the shape of README.md's "What it prints" (no board has run
# the image yet), so the values in them are not a measurement:
#
#   good       a whole boot: boot high, rcc steps high, a level step none,
#              the boot's level high again (exit 0); also with CR line ends
#              and with a prefix before each line
#   parity     the x1.875 level in the odd column pairs only: level high,
#              even none, odd high (exit 0)
#   mismatch   a step line says low, its counts say high (exit 3)
#   sum        a variant's counts do not add up to reps x 2048 (exit 3)
#   order      a step number skipped (exit 3)
#   steps      PASS names another number of steps than the log has (exit 3)
#   rcfail     a re-init that failed (rc, level n/a), then FAIL (exit 3)
#   truncated  the log stops after two steps (exit 1)
#   usage      no argument, an unreadable file (exit 2)
#
# Writes only under $TMPDIR. Every line that calls expect or expect_usage
# must run (tools/selftest_checks.sh): no count of checks is kept here. The
# last line is "verdicts_selftest: N checks, M failed"; exit 0 when none
# failed.
#
# mp2_bootstate_sweep's console reader (verdicts.py) on canned logs: a whole
# sweep, a level in one column parity, a step that disagrees with its
# counts, counts that do not add up, steps out of order, a failed re-init,
# cut short, usage. Host only, offline. It sources the check helper
# tools/selftest_checks.sh, so a change of the helper reaches it.
# gate-row: row: tools   mp2_bootstate_sweep verdicts.py on canned consoles (offline)
# gate-row: run: selftest_row tools/probes/stm32mp257f_dk/mp2_bootstate_sweep/verdicts_selftest.sh
set -u

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
V="$here/verdicts.py"
tmp=$(mktemp -d "${TMPDIR:-$here}/mp2_bootstate_sweep_verdicts.XXXXXX") || exit 1
trap 'rm -rf "$tmp"' EXIT INT TERM
# shellcheck source=tools/selftest_checks.sh
. "$here/../../../selftest_checks.sh"
checks_sites expect expect_usage

checks=0
failed=0

fail() {
  failed=$((failed + 1))
  echo "FAIL: $*"
}

head_lines() {
  echo "bootstate: power-on level found 800000000 set 800000000 (asked 0, 0 = the level found)"
  echo "mp2_bootstate_sweep: build 0123abcd, 1000 WAITs, 10 repeats, lifetime 300000 ms"
  echo "bootstate: rcc gpucfgr 0x00000006 (reset released, gate on, sleep gate on)"
  echo "bootstate: id model 0x8000 rev 0x6205 customer 0x15 product 0x0 eco 0x0 identity 0x80006205 date 0x0 time 0x0"
  echo "bootstate: regs hw-init hash 0x22222222 shown 30 changing 3"
  echo "bootstate: step plan 2 levels, the boot's last"
}

# 10 repeats of 2048 pixels per column parity
all=20480
H="0/0/$all/0"    # every read at x1.875
N="$all/0/0/0"    # every read exact
L="0/$all/0/0"    # every read at x1.3125

# step <n> <action> <level> <even> <odd> [found] [rc]: one step line, the
# same counts for the three variants.
step() {
  echo "bootstate: step $1 $2: begin"
  echo "bootstate: step=$1 action=$2 rc=${7:-0} level=$3 found=${6:-800000000} set=${6:-800000000} clk=800 vgpu=n/a pd_before=off regs=22222222 counter=800 gpucfgr=0x00000006 pwrctl=0x00000000 fscale=64 reps=10 mul.even=$4 mul.odd=$5 mad.even=$4 mad.odd=$5 vary.even=$4 vary.odd=$5 lane.even=0/0/$all/0 lane.odd=0/0/$all/0"
}

end_lines() { # <steps>
  echo "mp2_bootstate_sweep: PASS: $1 steps"
  echo "mp2: mp2_bootstate_sweep done: PSCI SYSTEM_RESET at 41234 ms"
}

good_steps() {
  step 0 boot high "$H" "$H"
  step 1 rcc-reset high "$H" "$H"
  step 2 rcc-gate high "$H" "$H"
  step 3 mcg=1 high "$H" "$H"
  step 4 mcg=0 high "$H" "$H"
  step 5 level:400000000 none "$N" "$N" 400000000
  step 6 level:800000000 high "$H" "$H"
}

# expect <case> <file> <status> <grep -E pattern>...: the exit status, and
# each pattern on some output line.
expect() {
  checks_ran
  local case=$1 file=$2 want=$3 st=0 p
  shift 3
  checks=$((checks + 1))
  python3 -I "$V" "$file" >"$tmp/out" 2>&1 || st=$?
  if [ "$st" -ne "$want" ]; then
    fail "$case: exit $st, want $want; output:"
    sed 's/^/  /' "$tmp/out"
    return
  fi
  for p in "$@"; do
    checks=$((checks + 1))
    grep -Eq -- "$p" "$tmp/out" || fail "$case: no line matches '$p'; output: $(cat "$tmp/out")"
  done
}

# expect_usage <case> [args...]: exit 2, nothing on stdout.
expect_usage() {
  checks_ran
  local case=$1 st=0
  shift
  checks=$((checks + 1))
  python3 -I "$V" "$@" >"$tmp/out" 2>"$tmp/err" || st=$?
  [ "$st" -eq 2 ] || fail "$case: exit $st, want 2"
  [ ! -s "$tmp/out" ] || fail "$case: stdout not empty: $(cat "$tmp/out")"
}

# good: a whole boot.
{ head_lines; good_steps; end_lines 7; } >"$tmp/good.log"
expect good "$tmp/good.log" 0 \
  '^mp2_bootstate_sweep: step=0 action=boot rc=0 level=high even=high odd=high found=800000000 set=800000000 clk=800 counter=800 gpucfgr=0x00000006 pwrctl=0x00000000 fscale=64 regs=22222222 lane=even:0/0/20480/0,odd:0/0/20480/0$' \
  '^mp2_bootstate_sweep: step=5 action=level:400000000 rc=0 level=none even=none odd=none found=400000000 set=400000000 ' \
  '^mp2_bootstate_sweep: step=6 action=level:800000000 rc=0 level=high ' \
  '^mp2_bootstate_sweep: boot result=pass steps=7 model=0x8000 rev=0x6205 customer=0x15 first=high differ=1$'
if grep -q '^mp2_bootstate_sweep: !' "$tmp/out"; then fail "good: a reason line on a good log"; fi

sed 's/$/\r/' "$tmp/good.log" >"$tmp/good-crlf.log"
expect good-crlf "$tmp/good-crlf.log" 0 'boot result=pass steps=7 .* differ=1$'

sed 's/^/[00:00:01.234] /' "$tmp/good.log" >"$tmp/good-prefix.log"
expect good-prefix "$tmp/good-prefix.log" 0 'boot result=pass steps=7 .* customer=0x15 '

# parity: the high level in the odd column pairs only.
{ head_lines; step 0 boot high "$N" "$H"; end_lines 1; } >"$tmp/parity.log"
expect parity "$tmp/parity.log" 0 '^mp2_bootstate_sweep: step=0 action=boot rc=0 level=high even=none odd=high '

# mixed: low on the even pairs, high on the odd: level other.
{ head_lines; step 0 boot other "$L" "$H"; end_lines 1; } >"$tmp/mixed.log"
expect mixed "$tmp/mixed.log" 0 'step=0 action=boot rc=0 level=other even=low odd=high '

# mismatch: the step line disagrees with its counts.
{ head_lines; step 0 boot low "$H" "$H"; end_lines 1; } >"$tmp/mismatch.log"
expect mismatch "$tmp/mismatch.log" 3 'boot result=fail ' \
  '^mp2_bootstate_sweep: ! step 0 \(boot\): level=low but its counts give high$'

# sum: one parity short of reps x 2048.
{ head_lines; step 0 boot high "$H" "0/0/20479/0"; end_lines 1; } >"$tmp/sum.log"
expect sum "$tmp/sum.log" 3 '! step 0 \(boot\): mul.odd adds up to 20479, not 20480 \(reps 10\)$'

# order: step 1 missing.
{ head_lines; step 0 boot high "$H" "$H"; step 2 rcc-gate high "$H" "$H"; end_lines 2; } >"$tmp/order.log"
expect order "$tmp/order.log" 3 '! step 2 where step 1 was due$'

# steps: PASS names more steps than the log has.
{ head_lines; good_steps; end_lines 8; } >"$tmp/steps.log"
expect steps "$tmp/steps.log" 3 '! PASS says 8 steps but the log has 7 step lines$'

# rcfail: the re-init of step 1 failed; the probe prints the step and FAIL.
{
  head_lines
  step 0 boot high "$H" "$H"
  step 1 rcc-reset n/a n/a n/a n/a -110
  echo "mp2_bootstate_sweep: FAIL: reinit -110"
  echo "mp2: mp2_bootstate_sweep done: PSCI SYSTEM_RESET at 9000 ms"
} >"$tmp/rcfail.log"
expect rcfail "$tmp/rcfail.log" 3 '^mp2_bootstate_sweep: step=1 action=rcc-reset rc=-110 level=n/a even=n/a odd=n/a found=n/a ' \
  '! step 1 \(rcc-reset\): rc -110$' '! the probe failed: reinit -110$' 'boot result=fail steps=2 .* first=high differ=0$'

# truncated: the log stops after two steps.
{ head_lines; step 0 boot high "$H" "$H"; step 1 rcc-reset high "$H" "$H"; } >"$tmp/trunc.log"
expect truncated "$tmp/trunc.log" 1 'boot result=incomplete steps=2 ' \
  '! no PASS or FAIL and no end line: the log stops early$'

# usage: no argument, two arguments, an unreadable file.
expect_usage none
expect_usage two "$tmp/good.log" "$tmp/good.log"
expect_usage missing "$tmp/no-such.log"

echo "verdicts_selftest: $checks checks, $failed failed"
checks_end && [ "$failed" -eq 0 ]
