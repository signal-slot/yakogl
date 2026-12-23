#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# stm32mp257f-dk_selftest.sh - tools/board.sh without a board: the
# STM32MP257F-DK: its verbs reach its runners (stubs), the uboot-sd ones under
# the board lease.
# No input key: what it reads is not traced (it runs board.sh), so it runs
# every time.
# gate-row: row: tools   board.sh self-test: stm32mp257f-dk
# gate-row: run: no_board_env tools/board/selftest/stm32mp257f-dk_selftest.sh
#
#   tools/board/selftest/stm32mp257f-dk_selftest.sh
#
# One part of the self-test of tools/board.sh and the files it sources
# (tools/board/selftest/lib.sh: the launcher, under sh and bash, and the rule
# that every check written here runs). Prints "stm32mp257f-dk_selftest: N checks, F
# failed, M written but not run"; exit 0 only when F and M are 0.
. "$(dirname "${YK_SELFTEST_COPY:-$0}")/lib.sh"

# The STM32MP257F-DK: the counted default's verbs (default and nodefault with
# any BOARD_BOOT; status, install and uninstall with BOARD_BOOT=sd-default)
# are exec'd to tools/board-stm32mp2-standalone.sh (MP2S_STANDALONE_RUNNER
# names a stub here); the typed U-Boot one-shot verbs (run, probe, disarm,
# uboot-status with BOARD_BOOT=uboot-mmc|uboot-tftp) reach
# tools/board-stm32mp2-uboot.sh (MP2_RUNNER, a stub below); the default
# backend uboot-sd's verbs reach tools/board-stm32mp2.sh (MP2_ONESHOT_RUNNER,
# a stub further below) under the board lease; every other verb is refused
# with rc 2. The runners' own verbs are checked by their selftests; the stub
# records its argv and exits with MP2S_STUB_RC.
cat > "$S/mp2s-stub.sh" <<'STUB'
#!/bin/bash
printf 'ARGV:' >> "$MP2S_STUB_LOG"
printf ' [%s]' "$@" >> "$MP2S_STUB_LOG"
echo >> "$MP2S_STUB_LOG"
echo "stub runner ran"
exit "${MP2S_STUB_RC:-0}"
STUB
export MP2S_STANDALONE_RUNNER=$S/mp2s-stub.sh MP2S_STUB_LOG=$S/mp2s-stub.log
dkimg=$S/img/stm32mp257f-dk.bin
mp2s_case() { # mp2s_case "expected argv line" board.sh-args...
    : > "$MP2S_STUB_LOG"
    local want=$1
    shift
    "$B" "$@" > "$S/mp2s.out" 2>&1
    MP2S_RC=$?
    [ "$(cat "$MP2S_STUB_LOG")" = "ARGV:$want" ]
}
check "stm32mp257f-dk BOARD_BOOT=sd-default status reaches the runner as 'status', rc 0" \
    eval 'BOARD_BOOT=sd-default mp2s_case " [status]" stm32mp257f-dk status && [ "$MP2S_RC" = 0 ]'
check "stm32mp257f-dk BOARD_BOOT=sd-default install and uninstall reach the runner" \
    eval 'BOARD_BOOT=sd-default mp2s_case " [install]" stm32mp257f-dk install && BOARD_BOOT=sd-default mp2s_case " [uninstall]" stm32mp257f-dk uninstall'
check "stm32mp257f-dk default <image> 2 and forever reach the runner with their arguments" \
    eval 'mp2s_case " [default] [$dkimg] [2]" stm32mp257f-dk default "$dkimg" 2 && mp2s_case " [default] [$dkimg] [forever]" stm32mp257f-dk default "$dkimg" forever'
check "stm32mp257f-dk nodefault reaches the runner" \
    eval 'mp2s_case " [nodefault]" stm32mp257f-dk nodefault'
check "--dry-run is passed through to the runner for each of the five verbs (before the verb)" \
    eval 'BOARD_BOOT=sd-default mp2s_case " [--dry-run] [status]" --dry-run stm32mp257f-dk status &&
          BOARD_BOOT=sd-default mp2s_case " [--dry-run] [install]" --dry-run stm32mp257f-dk install &&
          BOARD_BOOT=sd-default mp2s_case " [--dry-run] [uninstall]" --dry-run stm32mp257f-dk uninstall &&
          mp2s_case " [--dry-run] [default] [$dkimg] [3]" --dry-run stm32mp257f-dk default "$dkimg" 3 &&
          mp2s_case " [--dry-run] [nodefault]" stm32mp257f-dk --dry-run nodefault'
check "the runner's exit code passes through (2 and 3 kept)" \
    eval 'MP2S_STUB_RC=3 mp2s_case " [nodefault]" stm32mp257f-dk nodefault && [ "$MP2S_RC" = 3 ] &&
          BOARD_BOOT=sd-default MP2S_STUB_RC=2 mp2s_case " [status]" stm32mp257f-dk status && [ "$MP2S_RC" = 2 ]'
check "stm32mp257f-dk stage, gm, gm-lines, an unknown verb: rc 2, no runner run, the runners named" \
    eval 'ok=1; for v in stage gm gm-lines bogus; do
              : > "$MP2S_STUB_LOG"; "$B" stm32mp257f-dk $v x y > "$S/mp2s.out" 2>&1; rc=$?
              [ "$rc" = 2 ] && [ ! -s "$MP2S_STUB_LOG" ] && grep -q "board-stm32mp2.sh" "$S/mp2s.out" && grep -q "board-stm32mp2-uboot.sh" "$S/mp2s.out" || ok=0; done; [ "$ok" = 1 ]'
# the U-Boot one-shot verbs reach MP2_RUNNER (a stub), never the standalone runner
cat > "$S/mp2u-stub.sh" <<'STUB'
#!/bin/bash
printf 'ARGV BOOT=%s:' "$BOARD_BOOT" >> "$MP2U_STUB_LOG"
printf ' [%s]' "$@" >> "$MP2U_STUB_LOG"
echo >> "$MP2U_STUB_LOG"
exit 0
STUB
export MP2_RUNNER=$S/mp2u-stub.sh MP2U_STUB_LOG=$S/mp2u-stub.log
mp2u_case() { # mp2u_case BOOT "expected argv line" board.sh-args...
    local boot=$1 want=$2; shift 2
    : > "$MP2U_STUB_LOG"; : > "$MP2S_STUB_LOG"
    BOARD_BOOT=$boot "$B" "$@" > "$S/mp2u.out" 2>&1 || return 1
    [ "$(cat "$MP2U_STUB_LOG")" = "ARGV BOOT=$boot:$want" ] && [ ! -s "$MP2S_STUB_LOG" ]
}
check "stm32mp257f-dk --dry-run run <image> reaches the U-Boot runner with BOARD_BOOT=uboot-mmc" \
    eval 'mp2u_case uboot-mmc " [--dry-run] [run] [$dkimg] [$S/logs] [stm32mp257f-dk]" --dry-run stm32mp257f-dk run "$dkimg" "$S/logs"'
check "stm32mp257f-dk uboot-tftp: run reaches the U-Boot runner with BOARD_BOOT=uboot-tftp" \
    eval 'mp2u_case uboot-tftp " [--dry-run] [run] [$dkimg] [$S/logs] [stm32mp257f-dk]" --dry-run stm32mp257f-dk run "$dkimg" "$S/logs"'
check "stm32mp257f-dk disarm and uboot-status reach the U-Boot runner" \
    eval 'mp2u_case uboot-mmc " [--dry-run] [disarm]" --dry-run stm32mp257f-dk disarm && mp2u_case uboot-mmc " [--dry-run] [status]" --dry-run stm32mp257f-dk uboot-status'
check "stm32mp257f-dk probe reaches the U-Boot runner as its status read" \
    eval 'mp2u_case uboot-mmc " [--dry-run] [status]" --dry-run stm32mp257f-dk probe "$S/logs"'
check "stm32mp257f-dk BOARD_BOOT=sd-default install still reaches the standalone runner, not the U-Boot one" \
    eval ': > "$MP2U_STUB_LOG"; BOARD_BOOT=sd-default mp2s_case " [--dry-run] [install]" --dry-run stm32mp257f-dk install && [ ! -s "$MP2U_STUB_LOG" ]'
check "stm32mp257f-dk BOARD_BOOT=tryboot: rc 2, no runner run" \
    eval ': > "$MP2U_STUB_LOG"; BOARD_BOOT=tryboot "$B" --dry-run stm32mp257f-dk run "$dkimg" "$S/logs" > "$S/mp2u.out" 2>&1; rc=$?; [ "$rc" = 2 ] && [ ! -s "$MP2U_STUB_LOG" ]'
# uboot-sd, the DK's default backend: run [--expect-watchdog], probe, status,
# install, uninstall and disarm call the env-armed one-shot runner (a stub
# through MP2_ONESHOT_RUNNER) with the arguments forwarded, the board lease
# taken first (the DRY lease line before the stub's line) and the runner's rc
# kept; no other runner runs. BOARD_BOOT=standalone, the old spelling, is
# refused on every board with a pointer to uboot-sd.
cat > "$S/mp2o-stub.sh" <<'STUB'
#!/bin/bash
printf 'ARGV:' >> "$MP2O_STUB_LOG"
printf ' [%s]' "$@" >> "$MP2O_STUB_LOG"
echo >> "$MP2O_STUB_LOG"
echo "stub one-shot runner ran"
exit "${MP2O_STUB_RC:-0}"
STUB
export MP2_ONESHOT_RUNNER=$S/mp2o-stub.sh MP2O_STUB_LOG=$S/mp2o-stub.log
mp2o_case() { # mp2o_case "expected argv line" board.sh-args... (BOARD_BOOT from the caller, unset = the default)
    local want=$1; shift
    : > "$MP2O_STUB_LOG"; : > "$MP2U_STUB_LOG"; : > "$MP2S_STUB_LOG"
    "$B" "$@" > "$S/mp2o.out" 2>&1
    MP2O_RC=$?
    [ "$(cat "$MP2O_STUB_LOG")" = "ARGV:$want" ] && [ ! -s "$MP2U_STUB_LOG" ] && [ ! -s "$MP2S_STUB_LOG" ]
}
# mp2o_lease_first: the run's first line is the DRY lease line, and the stub's
# line comes after it
mp2o_lease_first() {
    head -1 "$S/mp2o.out" | grep -q '^DRY board\$ take .*yakogl-board\.lease' &&
        [ "$(grep -n 'stub one-shot runner ran' "$S/mp2o.out" | cut -d: -f1)" = 2 ]
}
check "uboot-sd (the DK's default): --dry-run run forwards the image, the log directory, the name; the lease line first" \
    eval 'mp2o_case " [--dry-run] [run] [$dkimg] [$S/logs] [nm]" --dry-run stm32mp257f-dk run "$dkimg" "$S/logs" nm && [ "$MP2O_RC" = 0 ] && mp2o_lease_first'
check "uboot-sd: --dry-run run forwards --expect-watchdog; the lease line first" \
    eval 'mp2o_case " [--dry-run] [run] [--expect-watchdog] [$dkimg] [$S/logs]" --dry-run stm32mp257f-dk run --expect-watchdog "$dkimg" "$S/logs" && mp2o_lease_first'
check "uboot-sd: run --expect-watchdog forwards the flag and the runner's rc (0 for watchdog_reset, 4 otherwise), the lease line first" \
    eval 'mp2o_case " [--dry-run] [run] [--expect-watchdog] [$dkimg] [$S/logs] [wd]" --dry-run stm32mp257f-dk run --expect-watchdog "$dkimg" "$S/logs" wd && [ "$MP2O_RC" = 0 ] && mp2o_lease_first &&
          MP2O_STUB_RC=4 mp2o_case " [--dry-run] [run] [--expect-watchdog] [$dkimg] [$S/logs]" --dry-run stm32mp257f-dk run --expect-watchdog "$dkimg" "$S/logs" && [ "$MP2O_RC" = 4 ]'
check "uboot-sd: --dry-run probe, status, install, uninstall, disarm reach the one-shot runner; the lease line first" \
    eval 'mp2o_case " [--dry-run] [probe] [$S/logs]" --dry-run stm32mp257f-dk probe "$S/logs" && mp2o_lease_first &&
          mp2o_case " [--dry-run] [status]" --dry-run stm32mp257f-dk status && mp2o_lease_first &&
          mp2o_case " [--dry-run] [install]" --dry-run stm32mp257f-dk install && mp2o_lease_first &&
          mp2o_case " [--dry-run] [uninstall]" --dry-run stm32mp257f-dk uninstall && mp2o_lease_first &&
          mp2o_case " [--dry-run] [disarm]" --dry-run stm32mp257f-dk disarm && mp2o_lease_first'
check "uboot-sd named: the same route as the default" \
    eval 'BOARD_BOOT=uboot-sd mp2o_case " [--dry-run] [run] [$dkimg] [$S/logs]" --dry-run stm32mp257f-dk run "$dkimg" "$S/logs" && mp2o_lease_first'
check "uboot-sd: the runner's rc is kept (3, 5, 7) and board.sh prints no verdict line of its own" \
    eval 'ok=1; for r in 3 5 7; do
              MP2O_STUB_RC=$r mp2o_case " [--dry-run] [run] [$dkimg] [$S/logs]" --dry-run stm32mp257f-dk run "$dkimg" "$S/logs" || ok=0
              [ "$MP2O_RC" = $r ] && ! grep -q "verdict=" "$S/mp2o.out" || ok=0; done; [ "$ok" = 1 ]'
check "uboot-sd: uboot-status, stage, an unknown verb: rc 2, no runner run, naming uboot-sd and the other runners" \
    eval 'ok=1; for v in uboot-status stage bogus; do
              : > "$MP2O_STUB_LOG"; : > "$MP2U_STUB_LOG"; : > "$MP2S_STUB_LOG"
              "$B" --dry-run stm32mp257f-dk $v x y > "$S/mp2o.out" 2>&1; rc=$?
              [ "$rc" = 2 ] && [ ! -s "$MP2O_STUB_LOG" ] && [ ! -s "$MP2U_STUB_LOG" ] && [ ! -s "$MP2S_STUB_LOG" ] &&
                  grep -q "uboot-sd" "$S/mp2o.out" && grep -q "board-stm32mp2-uboot.sh" "$S/mp2o.out" || ok=0; done; [ "$ok" = 1 ]'
check "uboot-sd: default and nodefault still reach the standalone runner, not the one-shot runner" \
    eval ': > "$MP2O_STUB_LOG"; BOARD_BOOT=uboot-sd mp2s_case " [--dry-run] [nodefault]" --dry-run stm32mp257f-dk nodefault && [ ! -s "$MP2O_STUB_LOG" ] &&
          BOARD_BOOT=uboot-sd mp2s_case " [--dry-run] [default] [$dkimg] [2]" --dry-run stm32mp257f-dk default "$dkimg" 2 && [ ! -s "$MP2O_STUB_LOG" ]'
check "sd-default: run, probe, disarm refused (rc 2), no runner run" \
    eval 'ok=1; for v in run probe disarm; do
              : > "$MP2O_STUB_LOG"; : > "$MP2S_STUB_LOG"
              BOARD_BOOT=sd-default "$B" --dry-run stm32mp257f-dk $v "$dkimg" "$S/logs" > "$S/mp2o.out" 2>&1; rc=$?
              [ "$rc" = 2 ] && [ ! -s "$MP2O_STUB_LOG" ] && [ ! -s "$MP2S_STUB_LOG" ] || ok=0; done; [ "$ok" = 1 ]'
check "uboot-mmc and uboot-tftp: status, install, uninstall refused (rc 2), no runner run" \
    eval 'ok=1; for bt in uboot-mmc uboot-tftp; do for v in status install uninstall; do
              : > "$MP2O_STUB_LOG"; : > "$MP2U_STUB_LOG"; : > "$MP2S_STUB_LOG"
              BOARD_BOOT=$bt "$B" --dry-run stm32mp257f-dk $v > "$S/mp2o.out" 2>&1; rc=$?
              [ "$rc" = 2 ] && [ ! -s "$MP2O_STUB_LOG" ] && [ ! -s "$MP2U_STUB_LOG" ] && [ ! -s "$MP2S_STUB_LOG" ] || ok=0; done; done; [ "$ok" = 1 ]'
check "BOARD_BOOT=standalone is refused (rc 2) on the DK and every other board, pointing to uboot-sd, no runner run" \
    eval 'ok=1; for b in stm32mp257f-dk pi4 pi5 am62p imx8mp x2 nanopc-t6 bogus; do for v in run status; do
              : > "$MP2O_STUB_LOG"; : > "$MP2U_STUB_LOG"; : > "$MP2S_STUB_LOG"
              BOARD_BOOT=standalone "$B" --dry-run $b $v "$dkimg" "$S/logs" > "$S/mp2o.out" 2>&1; rc=$?
              [ "$rc" = 2 ] && [ ! -s "$MP2O_STUB_LOG" ] && [ ! -s "$MP2U_STUB_LOG" ] && [ ! -s "$MP2S_STUB_LOG" ] &&
                  grep -q "BOARD_BOOT=uboot-sd" "$S/mp2o.out" || ok=0; done; done; [ "$ok" = 1 ]'
# tally and diff are host-only reads: tally <rundir> reaches the one-shot
# runner (stub) as 'tally <rundir>', diff <a> <b> reaches the diff tool (stub)
# as --baseline <a> <b>, a directory meaning its results.tsv; no lease line.
cat > "$S/mp2d-stub.py" <<'STUB'
import sys
print("diff stub ran:" + "".join(" [%s]" % a for a in sys.argv[1:]))
sys.exit(1)
STUB
export MP2_DIFF_TOOL=$S/mp2d-stub.py
mkdir -p "$S/mp2td/a" "$S/mp2td/b"
check "uboot-sd: tally <rundir> reaches the one-shot runner as 'tally', rc kept, no lease line" \
    eval 'mp2o_case " [tally] [$S/mp2td/a]" stm32mp257f-dk tally "$S/mp2td/a" && [ "$MP2O_RC" = 0 ] && ! grep -q "lease" "$S/mp2o.out" &&
          MP2O_STUB_RC=3 mp2o_case " [tally] [$S/mp2td/a]" stm32mp257f-dk tally "$S/mp2td/a" && [ "$MP2O_RC" = 3 ]'
check "uboot-sd: diff <a> <b> reaches the diff tool as --baseline <a> <b> (directories: results.tsv), rc kept, no runner run" \
    eval ': > "$MP2O_STUB_LOG"; "$B" stm32mp257f-dk diff "$S/mp2td/a" "$S/x.tsv" > "$S/mp2o.out" 2>&1; rc=$?
          [ "$rc" = 1 ] && grep -qxF "diff stub ran: [--baseline] [$S/mp2td/a/results.tsv] [$S/x.tsv]" "$S/mp2o.out" && [ ! -s "$MP2O_STUB_LOG" ]'
check "uboot-sd: tally and diff with the wrong number of arguments: rc 2, nothing run" \
    eval 'ok=1; : > "$MP2O_STUB_LOG"; "$B" stm32mp257f-dk tally > "$S/mp2o.out" 2>&1; [ $? = 2 ] || ok=0
          "$B" stm32mp257f-dk diff "$S/mp2td/a" > "$S/mp2o.out" 2>&1; [ $? = 2 ] || ok=0; ! grep -q "stub" "$S/mp2o.out" || ok=0; [ ! -s "$MP2O_STUB_LOG" ] && [ "$ok" = 1 ]'
# a gl_test run directory (console.txt with gl_test verdict lines): diff <rundir>
# reaches the gl_test diff tool with the baseline and its console.txt, rc kept
cat > "$S/mp2g-stub.py" <<'STUB'
import sys
print("gltest stub ran:" + "".join(" [%s]" % a for a in sys.argv[1:]))
sys.exit(1)
STUB
mkdir -p "$S/mp2td/g"
printf 'gl_test: case 1 clear: PASS\n' > "$S/mp2td/g/console.txt"
: > "$S/mp2g-base.log"
check "uboot-sd: diff <gl_test rundir> reaches mp2-gltest-diff with the baseline and the run's console.txt, rc kept, no runner run" \
    eval ': > "$MP2O_STUB_LOG"; MP2_GLTEST_DIFF_TOOL=$S/mp2g-stub.py MP2_GLTEST_BASELINE=$S/mp2g-base.log "$B" stm32mp257f-dk diff "$S/mp2td/g" > "$S/mp2o.out" 2>&1; rc=$?
          [ "$rc" = 1 ] && grep -qxF "gltest stub ran: [--baseline] [$S/mp2g-base.log] [$S/mp2td/g/console.txt]" "$S/mp2o.out" && [ ! -s "$MP2O_STUB_LOG" ]'
check "uboot-sd: diff <gl_test rundir> with the real tool and the in-tree baseline prints the mp2-gltest-diff: line" \
    eval 'mkdir -p "$S/mp2td/g2"; cp "$HERE/cts/log/2026-12-22-mp2-gltest-f2538b20/shard-0000-run1.console.txt" "$S/mp2td/g2/console.txt"
          "$B" stm32mp257f-dk diff "$S/mp2td/g2" > "$S/mp2o.out" 2>&1; grep -q "^mp2-gltest-diff: new" "$S/mp2o.out"'
unset MP2_DIFF_TOOL
unset MP2_ONESHOT_RUNNER MP2O_STUB_LOG
unset MP2_RUNNER MP2U_STUB_LOG
unset MP2S_STANDALONE_RUNNER
out=$(env -u BOARD_PERSON_PRESENT "$B" --dry-run stm32mp257f-dk default "$dkimg" forever 2>&1); rc=$?
check "the real runner, --dry-run default <img> forever without BOARD_PERSON_PRESENT: non-zero naming BOARD_PERSON_PRESENT" \
    eval '[ "$rc" != 0 ] && hs "$out" | grep -q BOARD_PERSON_PRESENT'

part_end
