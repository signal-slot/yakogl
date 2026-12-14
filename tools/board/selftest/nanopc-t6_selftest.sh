#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# nanopc-t6_selftest.sh - tools/board.sh without a board: the NanoPC-T6: dry
# runs, and runs through a fake nanopc-t6.sh (T6_RUNNER) and an ssh that
# answers.
# No input key: what it reads is not traced (it runs board.sh), so it runs
# every time.
# gate-row: row: tools   board.sh self-test: nanopc-t6
# gate-row: run: no_board_env tools/board/selftest/nanopc-t6_selftest.sh
# gate-row: scope: tools drivers
#
#   tools/board/selftest/nanopc-t6_selftest.sh
#
# One part of the self-test of tools/board.sh and the files it sources
# (tools/board/selftest/lib.sh: the launcher, under sh and bash, and the rule
# that every check written here runs). Prints "nanopc-t6_selftest: N checks, F
# failed, M written but not run"; exit 0 only when F and M are 0.
. "$(dirname "${YK_SELFTEST_COPY:-$0}")/lib.sh"

# the NanoPC-T6 (kexec-dev only): the runner makes the jump and takes the
# board lock itself; board.sh takes the board lease (waiting no longer than
# the runner's lock: LOCK_WAIT 0) and names no UART path
out=$(BOARD_UART=/dev/ttyFAKE9 T6_HAND=selftest dry nanopc-t6 run "$S/img/nanopc-t6.bin" "$S/logs" 2>&1)
rc=$?
check "nanopc-t6 run: rc 0, kexec-dev the default, DEV, no sudo, the lease taken, the runner with --go, T6_HAND and the run directory" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "boot kexec-dev (DEV)" && ! hs "$out" | grep -q "sudo" &&
          hs "$out" | grep -q "take /var/tmp/yakogl-board.lease" &&
          hs "$out" | grep -qF "T6_HAND=selftest T6_RECORD_DIR=<rundir> bash driver/tools/kexec-zephyr/nanopc-t6.sh $S/img/nanopc-t6.bin --go 2>&1"'
check "nanopc-t6 run: board.sh takes no board lock of its own (the runner's would refuse), the runner's waits 0 s; no UART path printed" \
    eval '! hs "$out" | grep -q "^DRY host\$ \. driver/tools/kexec-zephyr/board_lock.sh" && hs "$out" | grep -q "board_lock.sh (LOCK_WAIT 0: refused while held)" &&
          hs "$out" | grep -q "T6_UART=<BOARD_UART>" && ! hs "$out" | grep -q "ttyFAKE9"'
out=$(dry nanopc-t6 run "$S/img/nanopc-t6.bin" "$S/logs" 2>&1)
check "nanopc-t6 run without T6_HAND: the dry run says the runner refuses" grep -qF "T6_HAND=<unset: the runner refuses>" <<HS
$out
HS
out=$(BOARD_SCREEN=cap-unit-t6 T6_HAND=selftest T6_CRASH=1 dry nanopc-t6 run "$S/img/nanopc-t6.bin" "$S/logs" 2>&1)
check "nanopc-t6 run with BOARD_SCREEN: the dry run hands it on as T6_SCREEN=<BOARD_SCREEN>, its name not printed" \
    eval 'hs "$out" | grep -qF "T6_UART= T6_SCREEN=<BOARD_SCREEN> T6_HAND=selftest" && ! hs "$out" | grep -q "cap-unit-t6" && ! hs "$out" | grep -q "neither BOARD_UART"'
out=$(BOARD_UART= T6_HAND=selftest dry nanopc-t6 run "$S/img/nanopc-t6.bin" "$S/logs" 2>&1)
check "nanopc-t6 run with neither BOARD_UART nor BOARD_SCREEN: the dry run says the runner refuses" \
    eval 'hs "$out" | grep -qF "neither BOARD_UART nor BOARD_SCREEN is set: the runner refuses"'
out=$(T6_HAND=selftest T6_CRASH=1 dry nanopc-t6 run "$S/img/nanopc-t6.bin" "$S/logs" 2>&1)
check "nanopc-t6 run with T6_CRASH=1: the runner with --go --crash (the crash route)" \
    eval 'hs "$out" | grep -qF "nanopc-t6.sh $S/img/nanopc-t6.bin --go --crash 2>&1"'
out=$(T6_HAND=selftest T6_CRASH=0 dry nanopc-t6 run "$S/img/nanopc-t6.bin" "$S/logs" 2>&1)
check "nanopc-t6 run with T6_CRASH=0: the normal route, no --crash" \
    eval 'hs "$out" | grep -qF "nanopc-t6.sh $S/img/nanopc-t6.bin --go 2>&1" && ! hs "$out" | grep -q -- "--crash"'
out=$(T6_HAND=selftest T6_CRASH=yes dry nanopc-t6 run "$S/img/nanopc-t6.bin" "$S/logs" 2>&1)
rc=$?
check "nanopc-t6 run with T6_CRASH neither 0 nor 1: rc 2, the value named, no board command" \
    eval '[ "$rc" = 2 ] && hs "$out" | grep -q "T6_CRASH=.yes." && ! hs "$out" | grep -q "^DRY"'
out=$(dry nanopc-t6 run "$S/img/nanopc-t6.bin" "$REPO/.t6-selftest-logs" 2>&1)
rc=$?
check "nanopc-t6 run with the log directory inside a checkout: rc 3 (the runner's record rule), no board command, nothing made" \
    eval '[ "$rc" = 3 ] && hs "$out" | grep -q "inside a git checkout" && ! hs "$out" | grep -q "^DRY" && [ ! -e "$REPO/.t6-selftest-logs" ]'
out=$(dry nanopc-t6 status 2>&1)
check "nanopc-t6 status: kexec_loaded, watchdog0 and the runner's staging directory" \
    eval 'hs "$out" | grep -q "kexec_loaded /sys/class/watchdog/watchdog0/state" && hs "$out" | grep -q "/tmp/yakogl-kexec"'
check "nanopc-t6 runs: nothing written on the host, no stub ran" eval '[ ! -e "$S/logs" ] && untouched'

echo "== 5. NanoPC-T6 runs through a fake nanopc-t6.sh (T6_RUNNER) and an ssh that answers"
# The fake runner: what board.sh handed it into $S/t6/args, then the record
# the real one writes (its line forms: nanopc-t6.sh's rec lines) for the way
# FAKE_T6 names; FAKE_T6_UART is the uart.log it leaves.
cat > "$S/fake-nanopc-t6.sh" <<'EOF'
echo "runner" >> "${FAKE_T6_ARGS%/*}/ssh.log"
printf 'argv=%s\nT6_RECORD_DIR=%s\nT6_UART=%s\nT6_SCREEN=%s\nT6_HAND=%s\nBOARD_HOST=%s\n' "$*" "$T6_RECORD_DIR" "$T6_UART" "$T6_SCREEN" "$T6_HAND" "$BOARD_HOST" > "$FAKE_T6_ARGS"
if [ "$FAKE_T6" = refused ]; then echo "nanopc-t6.sh: REFUSED: under the lock: remote sessions on the board" >&2; exit 3; fi
route=normal
case " $* " in *" --crash "*) route=crash ;; esac
r=$T6_RECORD_DIR/20261112-120000-t6
mkdir "$r"
rec() { printf '2026-11-12 12:%s %s\n' "$1" "$2" >> "$r/record.txt"; }
rec 00:00 "board $BOARD_HOST, boot_id 0; hand at the power switch: $T6_HAND; linux_wdt 1"
rec 00:01 "UART capture started (pid 1, read only): $T6_UART -> $r/uart.log"
cp "$FAKE_T6_UART" "$r/uart.log"
# with T6_SCREEN: a picture (bytes that look like an address and the unit's
# name, which redaction must leave alone) and a log line that names the unit
if [ -n "$T6_SCREEN" ]; then
    cp "$FAKE_T6_PIC" "$r/screen-003.jpg"
    echo "2026-11-12 12:00:03 screen-002.jpg: request failed (rc 1): $T6_SCREEN busy" > "$r/screen.log"
fi
echo "[ 1.0] a line of the old Linux" > "$r/linux-before.dmesg-w"
case $FAKE_T6 in
back)
    rec 00:05 "jumping (linux_wdt 1, route $route)"
    rec 00:42 "back in Armbian 37 s after the jump (boot_id 1, up 20.1 s)"
    echo "[ 1.0] a line of the new Linux" > "$r/linux-after.dmesg"
    exit 0 ;;
lost)
    rec 00:05 "jumping (linux_wdt 1, route $route)"
    rec 04:25 "no Armbian 260 s after the jump: the board needs $T6_HAND at its power switch"
    exit 1 ;;
nojump)
    rec 00:05 "jumping (linux_wdt 1, route $route)"
    rec 00:06 "linux-wdt: REFUSED on the board, no jump: linux-wdt: WDT0 CR 0x00000000 TORR 0x00000000 after the open: WDT_EN is not 1"
    exit 1 ;;
esac
EOF
mkdir -p "$S/okstub"
# ssh: every call logged, the board's host name for uname -n, else nothing and rc 0
printf '#!/bin/sh\necho "ssh $*" >> "%s/t6/ssh.log"\ncase "$*" in *"uname -n"*) echo t6fake-host ;; esac\nexit 0\n' "$S" > "$S/okstub/ssh"
chmod +x "$S/okstub/ssh"
mkdir -p "$S/t6"
# t6run CASE UART-LOG [VAR=VALUE...]: a nanopc-t6 run of the fake runner in its
# own log directory; T6_OUT its output, T6_RC its exit code, T6_RD the run directory
t6run() {
    local c=$1 u=$2
    shift 2
    T6_OUT=$(env BOARD_HOST=tester@t6fake-host BOARD_UART=/dev/ttyFAKE-T6 T6_HAND=selftest "$@" T6_RUNNER="$S/fake-nanopc-t6.sh" \
        FAKE_T6="$c" FAKE_T6_UART="$u" FAKE_T6_ARGS="$S/t6/args" FAKE_T6_PIC="$S/t6/pic.jpg" PATH="$S/okstub:$PATH" "$B" nanopc-t6 run "$S/img/nanopc-t6.bin" "$S/t6/$c-${u##*/}" 2>&1)
    T6_RC=$?
    T6_RD=$(ls -d "$S/t6/$c-${u##*/}"/*/ 2>/dev/null | head -1)
    T6_RD=${T6_RD%/}
}
KT="$REPO/driver/tools/kexec-zephyr/testdata"
t6run back "$KT/t6_hello-pass.uart"
check "nanopc-t6 back with t6_hello's passing record: rc 0, done, DEV, t6-verdict.sh's PASS, back after 37 s" \
    eval '[ "$T6_RC" = 0 ] && hs "$T6_OUT" | grep -q "^board.sh nanopc-t6 nanopc-t6 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=legacy:t6-verdict_t6_hello resets=absent record=absent back_after=37s (kexec-dev: a development run, never a row)$"'
check "nanopc-t6: the runner got --go, the run directory as T6_RECORD_DIR, BOARD_UART as T6_UART, T6_HAND" \
    eval 'grep -qx "argv=$S/img/nanopc-t6.bin --go" "$S/t6/args" && grep -qx "T6_RECORD_DIR=$T6_RD" "$S/t6/args" &&
          grep -qx "T6_UART=/dev/ttyFAKE-T6" "$S/t6/args" && grep -qx "T6_HAND=selftest" "$S/t6/args"'
check "nanopc-t6: the runner's record moved into the run directory (no <date>-t6 left), console.txt = uart.log, INDEX.txt lists them" \
    eval '[ -n "$T6_RD" ] && ! ls -d "$T6_RD"/*-t6 > /dev/null 2>&1 && cmp -s "$T6_RD/console.txt" "$KT/t6_hello-pass.uart" &&
          [ "$(grep -cE "  (uart.log|record.txt|linux-before.dmesg-w|linux-after.dmesg|kexec.log|meta.txt)$" "$T6_RD/INDEX.txt")" = 6 ]'
check "nanopc-t6: the record names neither the board's host nor the UART path (redacted), the hand stays" \
    eval '! grep -rq "t6fake-host\|ttyFAKE-T6" "$T6_RD" && grep -q "board tester@<board-host>," "$T6_RD/record.txt" &&
          grep -q "read only): <BOARD_UART> ->" "$T6_RD/record.txt" && grep -q "hand at the power switch: selftest" "$T6_RD/record.txt"'
check "nanopc-t6: the board lease taken before the runner and given back at the end; no other board command" \
    eval '[ "$(grep -c "^ssh .*yakogl-board.lease" "$S/t6/ssh.log")" = 2 ] && [ "$(grep -c "^ssh .*uname -n" "$S/t6/ssh.log")" = 1 ] &&
          [ "$(grep -c "^ssh " "$S/t6/ssh.log")" = 3 ] && tail -1 "$S/t6/ssh.log" | grep -q "^ssh .*rm -f /var/tmp/yakogl-board.lease" &&
          [ "$(grep -n "^ssh .*yakogl-board.lease" "$S/t6/ssh.log" | head -1 | cut -d: -f1)" -lt "$(grep -n "^runner$" "$S/t6/ssh.log" | cut -d: -f1)" ]'
check "nanopc-t6 tally of the run directory: the same verdict line" \
    says nanopc-t6 "$T6_RD" "rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=legacy:t6-verdict_t6_hello .*back_after=37s"
check "nanopc-t6: the normal route's jump line in the record" grep -q " jumping (linux_wdt 1, route normal)$" "$T6_RD/record.txt"
# (a copy under its own name: t6run names the log directory after the UART file)
cp "$KT/t6_hello-pass.uart" "$S/t6/hello-crash.uart"
t6run back "$S/t6/hello-crash.uart" T6_CRASH=1
check "nanopc-t6 with T6_CRASH=1: the runner got --go --crash, the record's jump line names the crash route, the same verdict" \
    eval 'grep -qx "argv=$S/img/nanopc-t6.bin --go --crash" "$S/t6/args" && grep -q " jumping (linux_wdt 1, route crash)$" "$T6_RD/record.txt" &&
          [ "$T6_RC" = 0 ] && hs "$T6_OUT" | grep -q "rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=legacy:t6-verdict_t6_hello .*back_after=37s"'
# the display probes' records are judged by their own tables too: t6_cold
# by a normal kexec (a run to the end, and one stopped after stage 4 as
# asked), t6_display by the crash route
t6run back "$KT/t6_cold-pass.uart"
check "nanopc-t6 back with t6_cold's passing record: rc 0, done, t6-verdict.sh's PASS" \
    eval '[ "$T6_RC" = 0 ] && hs "$T6_OUT" | grep -q "rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=legacy:t6-verdict_t6_cold "'
t6run back "$KT/t6_cold-stop4.uart"
check "nanopc-t6 back with t6_cold stopped after stage 4 as asked: rc 0, done (its table expects the stop)" \
    eval '[ "$T6_RC" = 0 ] && hs "$T6_OUT" | grep -q "rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=legacy:t6-verdict_t6_cold "'
t6run back "$KT/t6_display-pass.uart" T6_CRASH=1
check "nanopc-t6 back with t6_display's passing record by the crash route: rc 0, done, t6-verdict.sh's PASS" \
    eval '[ "$T6_RC" = 0 ] && hs "$T6_OUT" | grep -q "rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=legacy:t6-verdict_t6_display "'
t6run back "$KT/t6_mmu-differs.uart"
check "nanopc-t6 back with t6_mmu's differing record: failed rc 4, t6-verdict.sh's FAIL" \
    eval '[ "$T6_RC" = 4 ] && hs "$T6_OUT" | grep -q "rc=4 verdict=failed boot=kexec-dev DEV boot_verdict=complete result=legacy:t6-verdict_t6_mmu "'
t6run back "$KT/t6_submit-z3-stop.uart"
check "nanopc-t6 back with a t6_submit record that stopped in Z3: failed rc 4 (the probe's lines judge it, not an end line)" \
    eval '[ "$T6_RC" = 4 ] && hs "$T6_OUT" | grep -q "rc=4 verdict=failed .*result=legacy:t6-verdict_t6_submit "'
printf '%s\r\n' 'T6:C WDT0 armed, period 22369 ms' 'board: watchdog armed' 'gl_test: build 0123abcd' \
    'gl_test: all: 0 of 3 cases failed (3 passed; 0 timed out; first failure case -1 at index -1)' \
    't6: gl_test done: PSCI SYSTEM_RESET at 9000 ms (9 feeds)' > "$S/t6/gltest-pass.uart"
sed 's/all: 0 of 3 cases failed (3 passed/all: 1 of 3 cases failed (2 passed/' "$S/t6/gltest-pass.uart" > "$S/t6/gltest-fail.uart"
t6run back "$S/t6/gltest-pass.uart" BOARD_UART= T6_UART=/dev/ttyFAKE-T6
check "nanopc-t6 back with a gl_test set that passed: done rc 0, result=legacy:gl_test_all; T6_UART alone reaches the runner" \
    eval '[ "$T6_RC" = 0 ] && hs "$T6_OUT" | grep -q "rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=legacy:gl_test_all " &&
          grep -qx "T6_UART=/dev/ttyFAKE-T6" "$S/t6/args"'
t6run back "$S/t6/gltest-fail.uart"
check "nanopc-t6 back with a gl_test set with a failure: failed rc 4" \
    eval '[ "$T6_RC" = 4 ] && hs "$T6_OUT" | grep -q "rc=4 verdict=failed .*result=legacy:gl_test_all "'
# BOARD_SCREEN (or T6_SCREEN) reaches the runner as T6_SCREEN, BOARD_UART
# may be unset; the copies are redacted, the picture is not touched.
# (198.51.100.7 is a documentation address that redact_dir would rewrite in
# a text file: it leaves only 192.0.2.x alone)
printf '\377\330 198.51.100.7 cap-unit-t6 \000\001 tester@t6fake-host' > "$S/t6/pic.jpg"
cp "$S/t6/gltest-pass.uart" "$S/t6/screen-a.uart"
cp "$S/t6/gltest-pass.uart" "$S/t6/screen-b.uart"
t6run back "$S/t6/screen-a.uart" BOARD_UART= BOARD_SCREEN=cap-unit-t6 T6_CRASH=1
check "nanopc-t6 with BOARD_SCREEN and no BOARD_UART: the runner got T6_SCREEN and an empty T6_UART, done rc 0" \
    eval '[ "$T6_RC" = 0 ] && grep -qx "T6_SCREEN=cap-unit-t6" "$S/t6/args" && grep -qx "T6_UART=" "$S/t6/args"'
check "nanopc-t6 with BOARD_SCREEN: screen.log names <BOARD_SCREEN>, the picture is byte for byte the runner's" \
    eval 'grep -q "request failed (rc 1): <BOARD_SCREEN> busy" "$T6_RD/screen.log" && ! grep -rq "cap-unit-t6" "$T6_RD"/*.log "$T6_RD"/*.txt &&
          cmp -s "$S/t6/pic.jpg" "$T6_RD/screen-003.jpg"'
t6run back "$S/t6/screen-b.uart" BOARD_UART= T6_SCREEN=cap-unit-t6 T6_CRASH=1
check "nanopc-t6: T6_SCREEN alone reaches the runner" grep -qx "T6_SCREEN=cap-unit-t6" "$S/t6/args"
t6run lost "$KT/t6_hello-pass.uart"
check "nanopc-t6 jumped, Armbian not back within the runner's bound: not_back rc 5" \
    eval '[ "$T6_RC" = 5 ] && hs "$T6_OUT" | grep -q "rc=5 verdict=not_back boot=kexec-dev DEV boot_verdict=not_back "'
t6run nojump "$S/t6/gltest-pass.uart"
check "nanopc-t6 refused on the board (WDT_EN not 1), no jump: no_jump rc 4" \
    eval '[ "$T6_RC" = 4 ] && hs "$T6_OUT" | grep -q "rc=4 verdict=no_jump boot=kexec-dev DEV boot_verdict=no_jump "'
t6run refused "$KT/t6_hello-pass.uart"
check "nanopc-t6 runner refused before any change (rc 3, no record): rc 3, its line shown, no INDEX.txt, the lease given back" \
    eval '[ "$T6_RC" = 3 ] && hs "$T6_OUT" | grep -q "nanopc-t6.sh: REFUSED: under the lock" && hs "$T6_OUT" | grep -q "refused (rc 3) before it changed anything" &&
          [ ! -e "$T6_RD/INDEX.txt" ] && ! grep -rq "t6fake-host" "$T6_RD" && [ "$(tail -1 "$S/t6/ssh.log" | grep -c "rm -f /var/tmp/yakogl-board.lease")" = 1 ]'
check "nanopc-t6 runner refused: meta.txt keeps rc 3 and the sentence, no t_reboot; the tally says rc=3 verdict=refused (was rc=5 not_back), exit code 3 (#6838)" \
    eval 'grep -qx "refused_rc=3" "$T6_RD/meta.txt" && grep -q "^refused=nanopc-t6.sh refused (rc 3) before it changed anything on the board" "$T6_RD/meta.txt" &&
          grep -q "^ended=" "$T6_RD/meta.txt" && ! grep -q "^t_reboot=" "$T6_RD/meta.txt" &&
          says nanopc-t6 "$T6_RD" "rc=3 verdict=refused boot=kexec-dev DEV boot_verdict=refused result=none .*never a row" &&
          { "$B" nanopc-t6 tally "$T6_RD" > /dev/null 2>&1; [ $? = 3 ]; }'

check "no stub ran in any dry run (no board, TFTP root or bridge touched)" untouched

part_end
