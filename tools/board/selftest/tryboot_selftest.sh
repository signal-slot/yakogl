#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# tryboot_selftest.sh - tools/board.sh without a board: the tryboot backend
# (pi4, reterminal, pi5): dry runs, the stock tryboot.txt put back, the pi5's
# scrubbed output and fake board, the Pi 5 probes' and images' end lines, and
# the console file (pi5, reterminal) with tools/console_unescape.py.
# No input key: what it reads is not traced (it runs board.sh), so it runs
# every time.
# gate-row: row: tools   board.sh self-test: tryboot
# gate-row: run: no_board_env tools/board/selftest/tryboot_selftest.sh
#
#   tools/board/selftest/tryboot_selftest.sh
#
# One part of the self-test of tools/board.sh and the files it sources
# (tools/board/selftest/lib.sh: the launcher, under sh and bash, and the rule
# that every check written here runs). Prints "tryboot_selftest: N checks, F
# failed, M written but not run"; exit 0 only when F and M are 0.
. "$(dirname "${YK_SELFTEST_COPY:-$0}")/lib.sh"

out=$(dry pi4 run "$S/img/pi4.bin" "$S/logs" 2>&1)
check "pi4: /boot/firmware free space read, tryboot.txt written and put back" \
    eval 'hs "$out" | grep -q "df -B1 --output=avail /boot/firmware" && trydry "$out"'
# the Pi's console behind a serial bridge (BOARD_UART=host:port): the bridge
# capture with its 'busy' retry, no stty and no /proc scan of a local device;
# a device path keeps both
out=$(BOARD_UART=bridge:40001 BOARD_HOST=user@host BOARD_HDMI_TIMINGS="1920 1 50 44 50 720 1 10 20 50 0 0 0 60 0 99070000 1" dry pi4 run "$S/img/pi4.bin" "$S/logs" 2>&1)
rc=$?
check "pi4 BOARD_UART=host:port: rc 0, the bridge capture ('busy' retried), console.txt derived from console.ts, no stty, no fd scan" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -qF "am62p_netboot_uart.py capture bridge:40001 <rundir>/console.raw <rundir>/console.ts &   # '"'"'busy'"'"' retried 12 x 10 s" &&
          hs "$out" | grep -q "derive <rundir>/console.txt" && ! hs "$out" | grep -q "stty" && ! hs "$out" | grep -q "/proc/<pid>/fd" &&
          hs "$out" | grep -qF "sudo reboot \"0 tryboot\"" && trydry "$out"'
out=$(BOARD_UART=bridge:40001 dry pi4 probe "$S/logs" 2>&1)
check "pi4 BOARD_UART=host:port probe: rc 0, no fd scan" eval '[ $? = 0 ] && ! hs "$out" | grep -q "/proc/<pid>/fd"'
out=$(BOARD_UART=/dev/ttyACM9 dry pi4 run "$S/img/pi4.bin" "$S/logs" 2>&1)
check "pi4 BOARD_UART=/dev/...: stty and the fd scan as before, no bridge capture" \
    eval 'hs "$out" | grep -qF "stty -F /dev/ttyACM9 115200 cs8 -cstopb -parenb raw -echo" && hs "$out" | grep -q "scan every /proc/<pid>/fd for /dev/ttyACM9" &&
          ! hs "$out" | grep -q "am62p_netboot_uart.py"'
check "pi4 bridge and device runs: nothing written on the host, no stub ran" eval '[ ! -e "$S/logs" ] && untouched'

# the reTerminal (reterminal, alias cm4; docs/notes/reterminal-cm4.md): the
# pi4 tryboot path with its own facts: no stock tryboot.txt (the run's own is
# removed, no backup), no USB disk, the pi4's bounds, its env names, every
# record measured on the reTerminal (CM4), and no host, address or console
# path in its output (scrubbed as the pi5's)
out=$(dry reterminal run "$S/img/reterminal.bin" "$S/logs" 2>&1); rc=$?
check "reterminal run: rc 0, the pi4 tryboot path with the reTerminal's facts (no stock tryboot.txt: the rm -f undo, no backup; the USB-disk check; 420/300 s; tryboot.txt printed, no arm_boost; board_measured)" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -qF "UNDO, from Linux (if the run stops before its clean-up): sudo rm -f /boot/firmware/yakogl-reterminal.bin /boot/firmware/tryboot.txt" &&
          ! hs "$out" | grep -q "tryboot.txt.yk-orig /boot/firmware/tryboot.txt &&" && ! hs "$out" | grep -qF "sudo cp -p /boot/firmware/tryboot.txt" &&
          hs "$out" | grep -qF "DRY board\$ lsblk -dnro TRAN 2>/dev/null | grep -cx usb; true" && hs "$out" | grep -q "df -B1 --output=avail /boot/firmware" &&
          hs "$out" | grep -qF "    kernel=yakogl-reterminal.bin" && hs "$out" | grep -qF "    arm_64bit=1" && ! hs "$out" | grep -q "hdmi_timings" && ! hs "$out" | grep -q "arm_boost" &&
          hs "$out" | grep -qF "sudo reboot \"0 tryboot\"" && hs "$out" | grep -q "<= 420 s; then 5 s more" && hs "$out" | grep -q "<= 300 s more" &&
          hs "$out" | grep -qF "meta.txt: board_measured=reTerminal (CM4: Compute Module 4, BCM2711, V3D 4.2)" &&
          hs "$out" | grep -q "^board.sh reterminal: reterminal: measured on the reTerminal (CM4" &&
          hs "$out" | grep -qF "stty -F <BOARD_UART>" && ! hs "$out" | grep -q "RETERMINAL_UART" &&
          hs "$out" | grep -qF "sudo rm -f /boot/firmware/tryboot.txt && sync" && [ ! -e "$S/logs" ] && untouched'
out2=$(dry cm4 run "$S/img/reterminal.bin" "$S/logs" 2>&1); rc=$?
check "cm4 run: rc 0, the reTerminal's run under its other name (board.sh reterminal, the same lines)" \
    eval '[ "$rc" = 0 ] && ! hs "$out2" | grep -q "board.sh cm4" &&
          [ "$(hs "$out2" | sed -E "s/[0-9]{8}-[0-9]{4}/T/g")" = "$(hs "$out" | sed -E "s/[0-9]{8}-[0-9]{4}/T/g")" ]'
out=$(dry reterminal probe "$S/logs" 2>&1); rc=$?
check "reterminal probe: rc 0, the pi4 pre-checks (lsblk, df, leftovers), no image, no reboot" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -qF "lsblk -dnro TRAN" && hs "$out" | grep -q "test ! -e /boot/firmware/yakogl-probe.bin" &&
          hs "$out" | grep -q "test ! -e /boot/firmware/config-linux.txt" && hs "$out" | grep -q "probe: the pre-checks passed" &&
          ! hs "$out" | grep -q "0 tryboot" && untouched'
out=$(dry cm4 status 2>&1); rc=$?
check "cm4 status: rc 0, the pi4's tryboot status read (boot_id, who, /boot/firmware, tryboot.txt)" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -qF "cat /proc/sys/kernel/random/boot_id; who; df -B1 --output=avail /boot/firmware" && untouched'
# its consoles: a bridge, rfc2217, a device and the file, each named <BOARD_UART>
out=$(RETERMINAL_UART=rt-bridge.invalid:40001 RETERMINAL_HOST=tester@rt-fake dry reterminal run "$S/img/reterminal.bin" "$S/logs" 2>&1); rc=$?
check "reterminal RETERMINAL_UART=host:port: rc 0, the bridge probe and capture, no stty, no fd scan; neither the bridge nor the host printed" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -qF "am62p_netboot_uart.py probe <BOARD_UART>" &&
          hs "$out" | grep -qF "am62p_netboot_uart.py capture <BOARD_UART> <rundir>/console.raw <rundir>/console.ts" &&
          ! hs "$out" | grep -q "stty\|/proc/<pid>/fd" && ! hs "$out" | grep -q "rt-bridge\|rt-fake\|tester@\|40001" && untouched'
out=$(BOARD_UART=rfc2217://rt-adapter.invalid:4001 dry cm4 run "$S/img/reterminal.bin" "$S/logs" 2>&1); rc=$?
check "cm4 BOARD_UART=rfc2217://: rc 0, tools/uart_rfc2217.py probe and capture, the address never printed" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -qF "uart_rfc2217.py probe <BOARD_UART>" && hs "$out" | grep -qF "uart_rfc2217.py capture <BOARD_UART>" &&
          ! hs "$out" | grep -q "rt-adapter\|4001" && ! hs "$out" | grep -q stty && untouched'
out=$(RETERMINAL_UART=/dev/ttyFAKE7 dry reterminal run "$S/img/reterminal.bin" "$S/logs" 2>&1); rc=$?
check "reterminal RETERMINAL_UART=/dev/...: rc 0, the fd scan and stty as the pi4's, the device path never printed" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -qF "scan every /proc/<pid>/fd for <BOARD_UART>" && hs "$out" | grep -qF "stty -F <BOARD_UART>" &&
          ! hs "$out" | grep -q "ttyFAKE7" && ! hs "$out" | grep -q "am62p_netboot_uart.py" && untouched'
out=$(BOARD_UART="file:$S/rtcon/feed.console" dry reterminal run "$S/img/reterminal.bin" "$S/logs" 2>&1); rc=$?
check "reterminal BOARD_UART=file:: rc 0, the console file checked and followed, no probe, capture, stty or fd scan, the path never printed" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "test the console file <BOARD_UART>" && hs "$out" | grep -q "follow <BOARD_UART> from its size now" &&
          ! hs "$out" | grep -q "am62p_netboot_uart.py\|uart_rfc2217.py\|stty\|/proc/<pid>/fd" && ! hs "$out" | grep -q "rtcon\|feed.console" && untouched'
out=$(RETERMINAL_CONSOLE_LOG="$S/rtcon/log.console" RETERMINAL_UART=/dev/ttyFAKE7 dry cm4 probe "$S/logs" 2>&1); rc=$?
check "cm4 RETERMINAL_CONSOLE_LOG: the file mode, winning over RETERMINAL_UART (no stty, no fd scan, neither path printed)" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "test the console file <BOARD_UART>" && ! hs "$out" | grep -q "stty\|/proc/<pid>/fd" &&
          ! hs "$out" | grep -q "rtcon\|ttyFAKE7" && untouched'
# the farm's ssh host of the reTerminal is named as the board is ("reterminal"):
# the host is scrubbed, the board's own name stays (rt-bringup's record read
# board=<board-host> in meta.txt before)
out=$(RETERMINAL_HOST=tester@reterminal BOARD_UART="file:$S/rtcon/feed.console" dry reterminal run "$S/img/reterminal.bin" "$S/logs" 2>&1); rc=$?
check "reterminal with the ssh host reterminal: rc 0, board.sh reterminal and board=reterminal kept, the login not printed" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "^board.sh reterminal: reterminal: measured on the reTerminal (CM4" &&
          ! hs "$out" | grep -q "<board-host>" && ! hs "$out" | grep -q "tester@" && untouched'
out=$(RETERMINAL_END_RE='^rt: end' RETERMINAL_HDMI_TIMINGS="1920 1 88 44 148 1080 1 4 5 36 0 0 0 60 0 148500000 3" dry reterminal run "$S/img/reterminal.bin" "$S/logs" 2>&1); rc=$?
check "reterminal RETERMINAL_END_RE and RETERMINAL_HDMI_TIMINGS: the end line waited for, the hdmi lines in tryboot.txt" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -qF "wait for the end line (^rt: end)" && hs "$out" | grep -qF "    hdmi_timings=1920 1 88 44 148 1080 1 4 5 36 0 0 0 60 0 148500000 3"'
out=$(RETERMINAL_HDMI_TIMINGS=1920x1080 dry reterminal run "$S/img/reterminal.bin" "$S/logs" 2>&1); rc=$?
check "reterminal RETERMINAL_HDMI_TIMINGS=1920x1080: rc 3, refused before anything is staged" \
    eval '[ "$rc" = 3 ] && hs "$out" | grep -q "takes 17 integers" && ! hs "$out" | grep -q "tee /boot/firmware/tryboot.txt"'
# no console: refused (rc 3) before any board command and before a run directory
for v in run probe; do
    if [ "$v" = run ]; then set -- "$S/img/reterminal.bin" "$S/logs"; else set -- "$S/logs"; fi
    out=$(RETERMINAL_HOST=tester@rt-fake PATH="$S/stub:$PATH" "$B" cm4 "$v" "$@" 2>&1); rc=$?
    check "reterminal $v without BOARD_UART or a console file: rc 3, names RETERMINAL_UART and RETERMINAL_CONSOLE_LOG, no run directory, no stub ran, the host not printed" \
        eval '[ "$rc" = 3 ] && hs "$out" | grep -q "board.sh reterminal: no console: set BOARD_UART (or RETERMINAL_UART)" && hs "$out" | grep -q RETERMINAL_CONSOLE_LOG &&
              [ ! -e "$S/logs" ] && untouched && ! hs "$out" | grep -q "rt-fake\|tester@"'
done
out=$(dry reterminal default "$S/img/reterminal.bin" 2 2>&1); rc=$?
check "reterminal default with a boot count: rc 2 (the firmware has none), as the pi4's" eval '[ "$rc" = 2 ] && hs "$out" | grep -q "forever. only"'
out=$(BOARD_PERSON_PRESENT=1 dry cm4 default "$S/img/reterminal.bin" forever 2>&1); rc=$?
check "cm4 default forever: rc 0, the eMMC undo (rpiboot) printed, config.txt kept as config-linux.txt, no reboot" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "USB boot mode (rpiboot)" && hs "$out" | grep -q "config-linux.txt" && ! hs "$out" | grep -q "sudo reboot" && untouched'
out=$(dry reterminal nodefault 2>&1); rc=$?
check "reterminal nodefault: rc 0, config-linux.txt put back as config.txt" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -qF "sudo mv /boot/firmware/config-linux.txt /boot/firmware/config.txt"'

# the default's config.txt and a tryboot's tryboot.txt are the same lines (pi4_config), past the comment
BO=1 # the checks from here load board.sh functions: bash only
evalb "$(bsrc | sed -n '/^pi4_config() {/,/^}/p')"
evalb "$(sed -n '/^rpi_boot_config() {/,/^}/p' "$HERE/rpi5/boot-config.sh")"
BOARD=pi4
BOARD_HDMI_TIMINGS="1920 1 50 44 50 720 1 10 20 50 0 0 0 60 0 99070000 1"
check "pi4_config: [all], the kernel, arm_64bit, arm_boost (Linux's 1.8 GHz limit), the UART, and the panel's hdmi lines when set" \
    eval '[ "$(pi4_config k.bin | tr "\n" "|")" = "[all]|kernel=k.bin|arm_64bit=1|arm_boost=1|enable_uart=1|uart_2ndstage=1|hdmi_group=2|hdmi_mode=87|hdmi_timings=1920 1 50 44 50 720 1 10 20 50 0 0 0 60 0 99070000 1|" ]'
out=$(dry pi4 nodefault 2>&1)
rc=$?
check "pi4 nodefault: config-linux.txt put back as config.txt, the image removed" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "mv /boot/firmware/config-linux.txt /boot/firmware/config.txt"'
out=$(dry pi4 run "$S/img/pi4.bin" "$S/logs" 2>&1)
check "pi4 tryboot run refuses when a default is set (config-linux.txt)" grep -q "test ! -e /boot/firmware/config-linux.txt" <<HS
$out
HS

# pi5 (BCM2712): the pi4's tryboot sequence, the three differences of
# docs/notes/pre-study-rpi5.md section 4, the supply record, the longer bounds
out=$(BOARD_UART=/dev/ttyACM9 BOARD_HDMI_TIMINGS="1920 1 50 44 50 720 1 10 20 50 0 0 0 60 0 99070000 1" dry pi5 run "$S/img/pi5.bin" "$S/logs" 2>&1)
rc=$?
check "pi5 run: rc 0, tryboot.txt written and put back, the reboot is '0 tryboot', a default set refuses, config.txt not written" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -qF "sudo reboot \"0 tryboot\"" && trydry "$out" &&
          hs "$out" | grep -q "test ! -e /boot/firmware/config-linux.txt" && ! hs "$out" | grep -q "tee /boot/firmware/config.txt" &&
          hs "$out" | grep -qF "test -e /boot/firmware/tryboot.txt && echo 1 || echo 0"'
check "pi5 run: the console is only read (stty and the fd scan, no write to the device), printed as <BOARD_UART>" \
    eval 'hs "$out" | grep -qF "stty -F <BOARD_UART> 115200 cs8 -cstopb -parenb raw -echo" && hs "$out" | grep -q "scan every /proc/<pid>/fd for <BOARD_UART>" &&
          ! hs "$out" | grep -q "> <BOARD_UART>" && ! hs "$out" | grep -q "ttyACM9"'
check "pi5 run: get_throttled read before staging and after the board is back" \
    eval '[ "$(hs "$out" | grep -c "vcgencmd get_throttled")" = 2 ] &&
          [ "$(hs "$out" | grep -n "vcgencmd get_throttled" | head -1 | cut -d: -f1)" -lt "$(hs "$out" | grep -n "install -m 0755" | cut -d: -f1)" ]'
check "pi5 run: waits <= 420 s for the end, then 420 s more for Linux (a reboot is ~150 s to ssh)" \
    eval 'hs "$out" | grep -q "<= 420 s; then 5 s more" && hs "$out" | grep -q "(<= 420 s more)"'
out=$(dry pi5 run "$S/img/pi5-glmark2.bin" "$S/logs" 2>&1)
check "pi5 run of a glmark2 image: waits <= 720 s for the end, then 480 s more" \
    eval 'hs "$out" | grep -q "<= 720 s; then 5 s more" && hs "$out" | grep -q "(<= 480 s more)"'
check "pi5 run of a glmark2 image: the end regex has the score line and the gl_test end; an ordinary image's has no glmark2" \
    eval 'hs "$out" | grep -q "glmark2: score \[0-9\]+: )" && hs "$out" | grep -q "v3d_gl_test RECORD end" && ! dry pi5 run "$S/img/pi5.bin" "$S/logs" 2>&1 | grep -q "glmark2: score"'
# the load window: 288 MiB from 0x200000 (the glmark2 and dEQP tree images)
out=$(dry pi5 run "$S/img/pi5-288.bin" "$S/logs" 2>&1); rc=$?
check "pi5 run of a 288 MiB glmark2 image: rc 0 (it fits the load window)" eval '[ "$rc" = 0 ] && ! hs "$out" | grep -q "does not fit"'
out=$(dry pi5 run "$S/img/pi5-deqp-288.bin" "$S/logs" 2>&1); rc=$?
check "pi5 run of a 288 MiB dEQP image: rc 0, the end regex has the dEQP summary and build ends" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "deqp: summary: |v3d_deqp: build \[^ \]+ (DONE|STOPPED|INCOMPLETE END)"'
out=$(dry pi5 run "$S/img/pi5-289.bin" "$S/logs" 2>&1); rc=$?
check "pi5 run of a 289 MiB image: refused (does not fit the 288 MiB window)" eval '[ "$rc" != 0 ] && hs "$out" | grep -q "does not fit"'
out=$(RUN_BOUND=500 RETURN_BOUND=600 dry pi5 run "$S/img/pi5.bin" "$S/logs" 2>&1)
check "pi5 run: RUN_BOUND and RETURN_BOUND override the defaults" eval 'hs "$out" | grep -q "<= 500 s; then" && hs "$out" | grep -q "(<= 600 s more)"'
out=$(BOARD_HDMI_TIMINGS=1920x720 dry pi5 run "$S/img/pi5.bin" "$S/logs" 2>&1)
rc=$?
check "pi5 run: BOARD_HDMI_TIMINGS is not read (no refusal, rc 0)" eval '[ "$rc" = 0 ]'
# (the dry run's own default is a device, so a bridge in PI5_UART shows it was read)
out=$(PI5_UART=bridge.invalid:1 dry pi5 run "$S/img/pi5.bin" "$S/logs" 2>&1)
rc=$?
check "pi5 run: PI5_UART is read as BOARD_UART" eval '[ "$rc" = 0 ] && hs "$out" | grep -q "am62p_netboot_uart.py probe <BOARD_UART>"'
out=$(BOARD_UART=bridge:40001 dry pi5 probe "$S/logs" 2>&1)
rc=$?
check "pi5 probe on a bridge BOARD_UART: rc 0, no fd scan" eval '[ "$rc" = 0 ] && ! hs "$out" | grep -q "/proc/<pid>/fd"'
out=$(BOARD_BOOT=kexec-dev dry pi5 status 2>&1)
rc=$?
check "pi5 has no kexec-dev: rc 2" [ "$rc" = 2 ]
out=$(dry pi5 run "$S/img/nomarker.bin" "$S/logs" 2>&1)
rc=$?
check "pi5 run of an image without the watchdog marker: rc 3, REFUSED" eval '[ "$rc" = 3 ] && hs "$out" | grep -q REFUSED'
out=$(dry pi5 default "$S/img/pi5.bin" 2 2>&1)
rc=$?
check "pi5 default with a boot count: rc 2 (the firmware has none)" eval '[ "$rc" = 2 ] && hs "$out" | grep -q "pi5: the firmware has no boot count"'
out=$(dry pi5 default "$S/img/pi5.bin" forever 2>&1)
rc=$?
check "pi5 default forever without BOARD_PERSON_PRESENT=1: rc 3" eval '[ "$rc" = 3 ] && hs "$out" | grep -q BOARD_PERSON_PRESENT'
out=$(BOARD_PERSON_PRESENT=1 dry pi5 default "$S/img/pi5.bin" forever 2>&1)
check "pi5 default forever: rc 0, config.txt kept as config-linux.txt and names yakogl-default.bin, no reboot" \
    eval '[ $? = 0 ] && hs "$out" | grep -q "cp /boot/firmware/config.txt /boot/firmware/config-linux.txt" && hs "$out" | grep -q "tee /boot/firmware/config.txt" &&
          ! hs "$out" | grep -q "0 tryboot"'
out=$(dry pi5 nodefault 2>&1)
rc=$?
check "pi5 nodefault: config-linux.txt put back as config.txt" eval '[ "$rc" = 0 ] && hs "$out" | grep -q "mv /boot/firmware/config-linux.txt /boot/firmware/config.txt"'
BOARD=pi5
check "pi5_config: [all], kernel= the staged file, no arm_64bit, the UART lines, no hdmi lines (BOARD_HDMI_TIMINGS unset for pi5)" \
    eval '[ "$(BOARD_HDMI_TIMINGS= pi4_config k.bin | tr "\n" "|")" = "[all]|kernel=k.bin|enable_uart=1|uart_2ndstage=1|" ]'
# the undo (board.sh's own pi4_undo, read from its source, b a stub that prints
# the command): a pi5 card with no tryboot.txt before the run gets none after it
evalb "$(bsrc | sed -n '/^pi4_undo() {/,/^}/p')"
b() { echo "b: $*"; }
evalb "$(bsrc | sed -n '/^TRY_BAK=/p')"
note() { echo "note: $*"; }
out=$(STAGED=s.bin TRY_HAD=0 pi4_undo)
check "pi5 undo, no tryboot.txt before: image removed, tryboot.txt removed, nothing written" \
    eval 'hs "$out" | grep -qF "b: sudo rm -f /boot/firmware/s.bin" && hs "$out" | grep -qxF "b: sudo rm -f /boot/firmware/tryboot.txt && sync" && ! hs "$out" | grep -q "tee\|cp "'
out=$(STAGED=s.bin TRY_HAD=1 pi4_undo)
check "pi5 undo, a tryboot.txt before: the backup copied back (cp -p), compared (cmp), then removed; tryboot.txt not removed, no tee" \
    eval 'hs "$out" | grep -qF "b: sudo cp -p /boot/firmware/tryboot.txt.yk-orig /boot/firmware/tryboot.txt && sync && sudo cmp -s /boot/firmware/tryboot.txt.yk-orig /boot/firmware/tryboot.txt && sudo rm -f /boot/firmware/tryboot.txt.yk-orig && sync" &&
          ! hs "$out" | grep -qF "rm -f /boot/firmware/tryboot.txt &&" && ! hs "$out" | grep -q tee'
BOARD=pi4
out=$(STAGED=s.bin TRY_HAD=0 pi4_undo)
check "pi4 undo, no tryboot.txt before: the run's tryboot.txt removed, no put-back" \
    eval 'hs "$out" | grep -qxF "b: sudo rm -f /boot/firmware/tryboot.txt && sync" && ! hs "$out" | grep -q "cp "'
check "board.sh: no tryboot.txt goes back through a here-string or a captured PREV" \
    eval '! grep -qF "<<<\"\$PREV\"" "$B" "$HERE"/board/*.sh "$HERE"/board/lib/*.sh && ! grep -q "bget PREV" "$B" "$HERE"/board/*.sh "$HERE"/board/lib/*.sh'
unset -f b

# the stock tryboot.txt comes back byte for byte: board.sh's own tryboot helpers
# (pi4_prechecks, pi4_try_backup, pi4_undo, pi4_try_check, bget; read from its
# source) against a fake board, a b that runs the command here with
# /boot/firmware a directory of this test and sudo dropped, its output naming
# /boot/firmware again
evalb "$(bsrc | sed -n '/^TRY_DRY_SHA=/p')"
for f in bget pi4_prechecks pi4_try_backup pi4_try_check; do evalb "$(bsrc | sed -n "/^$f() {/,/^}/p")"; done
FW="$S/fw/boot-firmware"
b() {
    local c=$*
    c=$(printf '%s' "$c" | sed -e "s|/boot/firmware|$FW|g" -e 's|sudo ||g'; echo x)
    c=${c%x}
    bash -c "$c" 2>&1 | sed "s|$FW|/boot/firmware|g"
}
die() { echo "die: $1"; exit 3; }
meta() { :; }
pi4_timings_check() { :; }
pi4_uart_free() { :; }
uart_is_file() { return 1; }
DRY=0
IMG_SIZE=1
# fwcase BOARD STOCK (printf %b): the stock tryboot.txt backed up, the run's
# own written over it with an image staged, the undo, the read-back check;
# then the file equals the stock one byte for byte, no backup or image left
fwcase() {
    rm -rf "$S/fw"
    mkdir -p "$FW"
    printf '%b' "$2" > "$FW/tryboot.txt"
    cp -p "$FW/tryboot.txt" "$S/fw/stock"
    (
        BOARD=$1 TRY_HAD=1 STAGED=s.bin
        pi4_prechecks > /dev/null || exit 4
        pi4_try_backup > /dev/null || exit 5
        printf '# tools/board.sh: run\n[all]\nkernel=s.bin\n' > "$FW/tryboot.txt"
        : > "$FW/s.bin"
        pi4_undo > /dev/null || exit 6
        pi4_try_check || exit 7
    ) && cmp -s "$S/fw/stock" "$FW/tryboot.txt" && [ ! -e "$FW/tryboot.txt.yk-orig" ] && [ ! -e "$FW/s.bin" ]
}
# (the old capture and here-string changed both of the first two files)
check "fake board: the old \$(cat) and <<< put-back would change a file without a final newline and one with two" \
    eval '( for t in "[all]\nkernel=k.bin" "[all]\nkernel=k.bin\n\n"; do
                printf "%b" "$t" > "$S/fwold"; p=$(cat "$S/fwold"); hs "$p" | cat > "$S/fwnew"; ! cmp -s "$S/fwold" "$S/fwnew" || exit 1; done )'
check "pi5 tryboot.txt without a final newline: restored byte-identical, no backup or image left" fwcase pi5 '[all]\nkernel=k.bin'
check "pi5 tryboot.txt with two final newlines: restored byte-identical, no backup or image left" fwcase pi5 '[all]\nkernel=k.bin\n\n'
check "pi5 tryboot.txt with one final newline: restored byte-identical, no backup or image left" fwcase pi5 '[all]\nkernel=k.bin\n'
check "pi4 tryboot.txt without a final newline: restored byte-identical, no backup or image left" fwcase pi4 '# stock\n[all]\ntryboot_a_b=1'
check "pi4 tryboot.txt with one final newline and a CR: restored byte-identical, no backup or image left" fwcase pi4 '[all]\r\nkernel=k.bin\n'
# a file not the stock one after the undo: the read-back check says so
rm -rf "$S/fw"; mkdir -p "$FW"; printf '[all]' > "$FW/tryboot.txt"
out=$(BOARD=pi5 TRY_HAD=1 STAGED=s.bin; pi4_try_backup > /dev/null; pi4_undo > /dev/null; printf '[all]\n' > "$FW/tryboot.txt"; pi4_try_check; echo "rc=$?")
check "a tryboot.txt that differs from the stock one by a newline after the undo: pi4_try_check fails" eval '[ "$out" = "rc=1" ]'
# a leftover backup of an earlier run refuses the start, and is left as it was
rm -rf "$S/fw"; mkdir -p "$FW"; printf 'ours\n' > "$FW/tryboot.txt"; printf 'stock' > "$FW/tryboot.txt.yk-orig"
out=$(BOARD=pi5 STAGED=s.bin; pi4_prechecks 2>&1); rc=$?
check "a leftover tryboot.txt.yk-orig refuses the start: rc 3, named, both files untouched" \
    eval '[ "$rc" = 3 ] && hs "$out" | grep -qF "die: /boot/firmware/tryboot.txt.yk-orig exists" &&
          [ "$(cat "$FW/tryboot.txt.yk-orig")" = stock ] && [ "$(cat "$FW/tryboot.txt")" = ours ]'
# TRY_HAD=0 (a pi5 card without tryboot.txt): no backup, the run's file removed
rm -rf "$S/fw"; mkdir -p "$FW"
out=$(BOARD=pi5 TRY_HAD=0 STAGED=s.bin
      pi4_try_backup; ls "$FW"; printf '[all]\n' > "$FW/tryboot.txt"; : > "$FW/s.bin"; pi4_undo; pi4_try_check; echo "rc=$?")
check "pi5 TRY_HAD=0: the undo printed, no backup made, the run's tryboot.txt removed, the check passes, the directory empty" \
    eval 'hs "$out" | grep -q "^note: UNDO, from Linux .*sudo rm -f /boot/firmware/s.bin /boot/firmware/tryboot.txt$" &&
          ! hs "$out" | grep -q "yk-orig" && [ "$(hs "$out" | tail -1)" = "rc=0" ] && [ -z "$(ls -A "$FW")" ]'
# a pi4 card without tryboot.txt (pi4-gm5): as the pi5, no backup, the run's file removed
rm -rf "$S/fw"; mkdir -p "$FW"
out=$(BOARD=pi4 TRY_HAD=0 STAGED=s.bin
      pi4_try_backup; ls "$FW"; printf '[all]\n' > "$FW/tryboot.txt"; : > "$FW/s.bin"; pi4_undo; pi4_try_check; echo "rc=$?")
check "pi4 TRY_HAD=0: the rm -f undo printed, no backup made, the run's tryboot.txt removed, the check passes, the directory empty" \
    eval 'hs "$out" | grep -q "^note: UNDO, from Linux .*sudo rm -f /boot/firmware/s.bin /boot/firmware/tryboot.txt$" &&
          ! hs "$out" | grep -q "yk-orig" && [ "$(hs "$out" | tail -1)" = "rc=0" ] && [ -z "$(ls -A "$FW")" ]'
unset -f b die meta note bget pi4_prechecks pi4_try_backup pi4_try_check pi4_undo pi4_timings_check pi4_uart_free uart_is_file fwcase
unset DRY IMG_SIZE

# pi5 with a fake board (pi5-fake): the dry run prints the tryboot.txt it would
# write, and nothing the pi5 prints names its host, an address or the UART
# (CLAUDE.md: they live in the environment only); the pi4 prints as before
mkdir -p "$S/img/rpi5_dtb/zephyr"
cp "$S/img/pi5.bin" "$S/img/rpi5_dtb/zephyr/zephyr.bin"
out=$(BOARD_HOST=tester@pi5-fake.example BOARD_UART=/dev/ttyFAKE5 dry pi5 run "$S/img/rpi5_dtb/zephyr/zephyr.bin" "$S/logs" 2>&1)
rc=$?
# the lines between the tee into tryboot.txt and the next DRY line
tb=$(hs "$out" | awk '/tee \/boot\/firmware\/tryboot.txt/ { on = 1; next } /^DRY / { on = 0 } on' | tr '\n' '|')
want='    # tools/board.sh: zephyr, one-shot boot (reboot "0 tryboot"); config.txt stays the Linux default|    [all]|    kernel=yakogl-zephyr.bin|    enable_uart=1|    uart_2ndstage=1|'
check "pi5-fake dry run of rpi5_dtb's zephyr.bin: rc 0, tryboot.txt printed after its write: the comment, [all], kernel=yakogl-zephyr.bin, the UART lines" \
    eval '[ "$rc" = 0 ] && [ "$tb" = "$want" ]'
check "pi5-fake dry run, BOARD_UART a device: no host name, user or UART path in the output" \
    eval '! hs "$out" | grep -q "pi5-fake\|tester@\|ttyFAKE5" && hs "$out" | grep -q "stty -F <BOARD_UART> "'
out=$(BOARD_HOST=tester@pi5-fake.example BOARD_UART=pi5-bridge.example:40005 dry pi5 run "$S/img/rpi5_dtb/zephyr/zephyr.bin" "$S/logs" 2>&1)
rc=$?
check "pi5-fake dry run, BOARD_UART a bridge: rc 0, the probe and the capture of <BOARD_UART>, no host or port" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "am62p_netboot_uart.py probe <BOARD_UART> " && hs "$out" | grep -q "am62p_netboot_uart.py capture <BOARD_UART> " &&
          ! hs "$out" | grep -q "pi5-fake\|pi5-bridge\|40005\|tester@"'
out=$(BOARD_HOST=tester@pi5-fake.example BOARD_UART=/dev/ttyFAKE5 dry pi4 run "$S/img/pi4.bin" "$S/logs" 2>&1)
check "pi4 with the same environment: the UART path printed as before, no tryboot.txt lines printed" \
    eval 'hs "$out" | grep -qF "stty -F /dev/ttyFAKE5 115200" && hs "$out" | grep -q "scan every /proc/<pid>/fd for /dev/ttyFAKE5" && ! hs "$out" | grep -q "^    kernel="'
check "pi5-fake dry runs: nothing written on the host, no stub ran" eval '[ ! -e "$S/logs" ] && untouched'

# not a dry run: an ssh that fails as a real one does, naming the host and its
# address; the pi5's refusal names neither, the pi4's is as it was
mkdir -p "$S/stub-fail"
printf '#!/bin/sh\necho "ssh: connect to host pi5-fake.example (100.64.7.9) port 22: Connection refused" >&2\nexit 255\n' > "$S/stub-fail/ssh"
chmod +x "$S/stub-fail/ssh"
for board in pi5 pi4; do
    LOCK="$S/fake-$board.lock" LOCK_WAIT=0 BOARD_HOST=tester@pi5-fake.example BOARD_UART=/dev/ttyFAKE5 PATH="$S/stub-fail:$PATH" \
        "$B" "$board" probe "$S/logs-fake-$board" > "$S/fake-$board.out" 2>&1
    echo "rc=$?" >> "$S/fake-$board.out"
done
check "pi5-fake, ssh refused: rc 3, ssh's own error printed with <board-host> and <address>, neither value anywhere" \
    eval 'grep -q "^rc=3$" "$S/fake-pi5.out" && grep -qF "connect to host <board-host> (<address>) port 22" "$S/fake-pi5.out" &&
          ! grep -q "pi5-fake\|100\.64\.7\.9\|tester@" "$S/fake-pi5.out"'
check "pi4, ssh refused: rc 3, ssh's error as it was (pi4 output unchanged)" \
    eval 'grep -q "^rc=3$" "$S/fake-pi4.out" && grep -qF "connect to host pi5-fake.example (100.64.7.9) port 22" "$S/fake-pi4.out"'
# the same two runs (#6838): the sentence is the lease's ssh, not another run's
# lease; the refusal is in the run's meta.txt and the tally reads it
for board in pi5 pi4; do
    rd=$(ls -d "$S/logs-fake-$board"/*/ 2>/dev/null | head -1)
    rd=${rd%/}
    check "$board, ssh refused: 'did not answer the lease's ssh (rc 255)', never 'leased to another run'; meta.txt keeps rc 3 and the sentence without the host or its address" \
        eval 'grep -qF "the board did not answer the lease'"'"'s ssh (rc 255) and LOCK_WAIT ran out: ssh: connect to host" "$S/fake-$board.out" &&
              ! grep -q "leased to another run" "$S/fake-$board.out" && grep -qx "refused_rc=3" "$rd/meta.txt" &&
              grep -q "^refused=the board did not answer the lease.s ssh (rc 255) and LOCK_WAIT ran out: ssh: connect to host <board-host> " "$rd/meta.txt" &&
              grep -q "^ended=" "$rd/meta.txt" && ! grep -rq "pi5-fake\|100\.64\.7\.9\|tester@" "$rd"'
    check "$board, ssh refused: the tally of its run says rc=3 verdict=refused (was rc=5 not_back), exit code 3" \
        eval 'says "$board" "$rd" "rc=3 verdict=refused boot=tryboot row boot_verdict=refused result=none " && { "$B" "$board" tally "$rd" > /dev/null 2>&1; [ $? = 3 ]; }'
done
# a lease that another run holds (the board answers, exit code 3): that sentence, with the lease
mkdir -p "$S/stub-held"
printf '#!/bin/sh\nprintf "holder=other-host:4242\\nrow=TF\\nexpires=9999999999\\n"\nexit 3\n' > "$S/stub-held/ssh"
chmod +x "$S/stub-held/ssh"
LOCK="$S/held-pi4.lock" LOCK_WAIT=0 BOARD_HOST=tester@pi5-fake.example BOARD_UART=/dev/ttyFAKE5 PATH="$S/stub-held:$PATH" \
    "$B" pi4 probe "$S/logs-held-pi4" > "$S/held-pi4.out" 2>&1
echo "rc=$?" >> "$S/held-pi4.out"
rd=$(ls -d "$S/logs-held-pi4"/*/ 2>/dev/null | head -1)
rd=${rd%/}
check "pi4, the lease held by another run: rc 3, 'the board is leased to another run' with the lease, kept in meta.txt, the tally rc=3 verdict=refused" \
    eval 'grep -q "^rc=3$" "$S/held-pi4.out" && grep -q "the board is leased to another run and LOCK_WAIT ran out: holder=other-host:4242 row=TF expires=9999999999" "$S/held-pi4.out" &&
          ! grep -q "did not answer" "$S/held-pi4.out" && grep -q "^refused=the board is leased to another run and LOCK_WAIT ran out: holder=other-host:4242 " "$rd/meta.txt" &&
          says pi4 "$rd" "rc=3 verdict=refused "'

BO=0

echo "== 3h. Pi 5 probes: the end line of each tools/probes/rpi_5 probe ends the run with its own verdict"
# each probe's last line as its source prints it (rpi5_ident's from its branch,
# 87694ec8); a FAIL line is the verdict failed, not done. rpi5_wdog's pass is the
# reset (the console goes quiet), and a read that faulted cuts rpi5_ident's line
# after "= ": neither is an end. The pi4 reads none of them. The v3d_triangle
# pair is the form docs/notes/pre-study-rpi5.md M5 states (inside/outside/edge
# read back to the tolerance of 3, its P6 done-when 'v3d_triangle: PASS'); the
# probe itself is its own item — fix these two lines when it lands, as its
# README's table names the end line.
p5=0
while IFS='|' read -r board line want <&3; do
    p5=$((p5 + 1))
    d="$S/pi5probes/20261108-1200-p5x$p5-0123abcd"
    mkrun "$d" board="$board" boot=tryboot "name=p5x$p5" probe=0 back=1 t_reboot=100 t_back=290
    printf '12:00:00 board: PM watchdog resets the SoC ~50 s after boot\n12:00:01 %s\n' "$(printf '%s' "$line" | sed 's/@@/\n12:00:02 /g')" > "$d/console.txt"
    check "$board console ending '$line': $want" says "$board" "$d" "$want"
done 3<<'EOF'
pi5|rpi5_hello: counted 10 s in 10003 ms|rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:rpi5_hello_counted
pi5|rpi5_dtb: done|rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:rpi5_dtb_done
pi5|rpi5_dtb: FAIL: no GPU node in the device tree|rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=legacy:rpi5_dtb_fail
pi5|rpi5_ident: done|rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:rpi5_ident_done
pi5|rpi5_ident: CORE_IDENT0 @0x1002008000 = |rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none
pi5|v3d_clear: PASS (128x64 read back 0xff336699; 9 pages used incl. page table and scratch, cache: 1 sys_cache_data_flush_and_invd_range)|rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_clear_pass
pi5|v3d_clear: FAIL (render: no frame done in 1000 ms; 9 pages used incl. page table and scratch, cache: 1 sys_cache_data_flush_and_invd_range)|rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=legacy:v3d_clear_fail
pi5|v3d_triangle: PASS (64x64 read back, 0 of 4096 px wrong: 1440 inside, 2512 outside, 96 edge, tol 3; shaders mesa)|rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_triangle_pass
pi5|v3d_triangle: FAIL (17 of 4096 px differ by more than 3: 12 inside, 0 outside, 5 edge, first at 20,31; shaders mesa)|rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=legacy:v3d_triangle_fail
pi5|v3d_tfu: PASS (levels 0-6 checked, 0 px wrong: level 0 exact, levels 1-6 (1365 px) within 2 of the 2x2 box (max 1); done by TFUC in 40 us; IOC 0x00086061; HUB_IDENT1 0x00081117 bit 17 0)|rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_tfu_pass
pi5|v3d_tfu: FAIL (timeout: no TFUC and no CS count in 1000000 us, CS 0x00000000 SU 0x00000000 hub INT_STS 0x00000000; HUB_IDENT1 0x00081117)|rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=legacy:v3d_tfu_fail
pi5|v3d_tex: PASS 0 of 4096 px wrong@@v3d_cube: PASS seamless=yes 0 of 54 samples wrong@@rpi5_tex: done (both parts ran)|rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:rpi5_tex_pass
pi5|v3d_tex: FAIL 3 of 4096 px wrong@@v3d_cube: PASS seamless=yes 0 of 54 samples wrong@@rpi5_tex: done (both parts ran)|rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=legacy:v3d_tex_fail
pi5|v3d_tex: PASS 0 of 4096 px wrong@@v3d_cube: FAIL seamless=no 12 of 54 samples wrong@@rpi5_tex: done (both parts ran)|rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=legacy:v3d_cube_fail
pi5|v3d_tex: PASS 0 of 4096 px wrong@@rpi5_tex: done (both parts ran)|rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=legacy:v3d_cube_fail
pi5|v3d_tex: PASS 0 of 4096 px wrong|rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none
pi5|rpi5_tex: FAIL (no frame done)|rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=legacy:rpi5_tex_fail
pi5|rpi5_mbox: done (selftest)|rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:rpi5_mbox_done
pi5|rpi5_mbox: FAIL (selftest)|rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=legacy:rpi5_mbox_fail
pi5|rpi5_dispregs: done (selftest)|rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:rpi5_dispregs_done
pi5|rpi5_dispregs: FAIL (selftest)|rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=legacy:rpi5_dispregs_fail
pi5|rpi5_dlmap: done (selftest)|rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:rpi5_dlmap_done
pi5|rpi5_dlmap: FAIL (selftest)|rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=legacy:rpi5_dlmap_fail
pi5|rpi5_mbox: feeding stopped, reset expected (selftest)|rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none
pi5|rpi5_scanout16: PASS (selftest)|rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:rpi5_scanout16_pass
pi5|rpi5_scanout16: FAIL (selftest)|rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=legacy:rpi5_scanout16_fail
pi5|rpi5_scanout16: feeding stopped, reset expected (selftest)|rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none
pi5|rpi5_scanout32: PASS (selftest)|rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:rpi5_scanout32_pass
pi5|rpi5_scanout32: FAIL (selftest)|rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=legacy:rpi5_scanout32_fail
pi5|rpi5_scanout32: feeding stopped, reset expected (selftest)|rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none
pi5|rpi5_wdog: FAIL no reset|rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=legacy:rpi5_wdog_fail
pi5|rpi5_wdog: feeding stopped, reset expected within 10 s|rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none
pi4|v3d_clear: FAIL (render: no frame done in 1000 ms)|rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none
pi4|v3d_triangle: FAIL (17 of 4096 px differ by more than 3: 12 inside, 5 edge)|rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none
pi4|v3d_tfu: PASS (levels 0-6 checked, 0 px wrong)|rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none
pi4|rpi5_dtb: done|rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none
EOF

echo "== 3i2. Pi 5 dEQP tree image: DONE is done, INCOMPLETE and STOPPED are failed (the 288 MiB window is checked in the pi5 run section)"
# the dEQP verdict of a pi5 tree image: DONE is done, INCOMPLETE and STOPPED are failed, no end line is no_end_line
for e in DONE INCOMPLETE STOPPED NONE; do
    d="$S/pi5/deqp$e/20261127-1200-deqp$e-0123abcd"
    mkrun "$d" board=pi5 boot=tryboot "name=deqp$e" probe=0 back=1 t_reboot=100 t_back=370
    printf '12:00:00 v3d_deqp: build abc\n12:00:09 deqp: done: 10 passed, 0 failed, 0 not supported, 0 warnings, complete=1\n' > "$d/console.txt"
    [ "$e" = NONE ] || printf '12:00:10 v3d_deqp: build abc %s: 10 cases, P 10 F 0 R 0 N 0 other 0\n' "$e" >> "$d/console.txt"
done
# the INCOMPLETE record's run ends on its closing record (v3d_board.c take_closing)
printf '12:00:12 v3d_deqp: build abc INCOMPLETE END (dEQP ended after the record): 10 cases, P 10 F 0 R 0 N 0 other 0\n' \
    >> "$S/pi5/deqpINCOMPLETE/20261127-1200-deqpINCOMPLETE-0123abcd/console.txt"
check "pi5 dEQP image ending DONE: verdict=done, result legacy:v3d_deqp_DONE" says pi5 "$S/pi5/deqpDONE/20261127-1200-deqpDONE-0123abcd" "verdict=done .*result=legacy:v3d_deqp_DONE"
check "pi5 dEQP image ending INCOMPLETE: verdict=failed, named" says pi5 "$S/pi5/deqpINCOMPLETE/20261127-1200-deqpINCOMPLETE-0123abcd" "verdict=failed .*result=legacy:v3d_deqp_INCOMPLETE"
check "pi5 dEQP image ending STOPPED: verdict=failed, named" says pi5 "$S/pi5/deqpSTOPPED/20261127-1200-deqpSTOPPED-0123abcd" "verdict=failed .*result=legacy:v3d_deqp_STOPPED"
check "pi5 dEQP console with no end line: no_end_line" says pi5 "$S/pi5/deqpNONE/20261127-1200-deqpNONE-0123abcd" "verdict=no_end_line"
# a GM (glmark2) row of a pi5 tree: the dry run takes the 288 MiB image, prints the
# glmark2 end rule (the score line, 720 s / 480 s), and a run's done rule is the
# GLMARK2 record the image prints beside its score line (as the Pi 4's)
printf 'gm\t%s\n' "$S/img/pi5-288.bin" > "$S/pi5-gm-table.txt"
out=$(dry pi5 tree "$S/pi5-gm-table.txt" "$S/pi5-gm-tree" 2>&1); rc=$?
check "pi5 tree dry run, a GM row: rc 0, the glmark2 end rule (score line, <= 720 s, 480 s back), no refusal" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "glmark2: score \[0-9\]+: )" && hs "$out" | grep -q "<= 720 s; then" && hs "$out" | grep -q "(<= 480 s more)" && ! hs "$out" | grep -q "does not fit\|REFUSED"'
d="$S/pi5/gmrec/20261204-1200-gm-0123abcd"
mkrun "$d" board=pi5 boot=tryboot name=gm probe=0 back=1 t_reboot=100 t_back=700
printf '12:00:00 glmark2: score 201: 29 scenes ran, 0 failed, 4 unsupported (33 list entries)\n12:00:00 yk-record: 594b1201 000000c9 011d0004 03200258\n' > "$d/console.txt"
check "pi5 GM row with its passing GLMARK2 record: verdict=done, unsupported=4 beside it" says pi5 "$d" "verdict=done .*result=record:GLMARK2 .* unsupported=4"
printf '12:00:00 glmark2: score 201: 29 scenes ran, 1 failed, 3 unsupported (33 list entries)\n12:00:00 yk-record: 594b1201 000000c9 021d0003 03200258\n' > "$d/console.txt"
check "pi5 GM row with a failing GLMARK2 record: verdict=failed" says pi5 "$d" "verdict=failed .*result=record:GLMARK2"
d="$S/pi5/gmnorec/20261204-1200-gm-0123abcd"
mkrun "$d" board=pi5 boot=tryboot name=gm probe=0 back=1 t_reboot=100 t_back=700
printf '12:00:00 glmark2: score 201: 29 scenes ran, 0 failed, 4 unsupported (33 list entries)\n' > "$d/console.txt"
check "pi5 GM row with a score line and no record: not done (no_end_line, as the Pi 4: only the record is the verdict)" says pi5 "$d" "verdict=no_end_line"

echo "== 3i. Pi 5 gl_test image: the record's end, the per-case verdicts, the scrub (board71's six cases 5 58 59 66 67 102)"
# a synthetic list run in the shape of the Pi 4's (tools/testdata/pi4-tryboot-GT21-*:
# "gl_test: start (case=-1 ...)", one "gl_test: case N name: PASS|FAIL" per case,
# "gl_test: all: F of T cases failed (...)", then v3d_gl_test's frozen record
# "RECORD ..." and its last line "RECORD end, build ..."). No real address.
# gt5_con FAILCASE: the six cases with FAILCASE's line FAIL (none: all PASS);
# gt5_tail: the record, as the image prints it after the run.
gt5_con() {
    local n name nf=0 st
    printf '12:00:00 board: PM watchdog resets the SoC ~50 s after boot\n'
    printf '12:00:01 gl_test: start (case=-1 pretransform=0 ppp_ctrl=0x0 debug=0 no_coalesce=0)\n'
    for n in 5:scissor 58:clearscis 59:clearmask 66:clearvp 67:fbods 102:maskclear; do
        name=${n#*:}; st=PASS
        if [ "${n%%:*}" = "${1:-}" ]; then st=FAIL; nf=1; fi
        printf '12:00:02 gl_test: case %s %s: %s\n' "${n%%:*}" "$name" "$st"
    done
    printf '12:00:03 gl_test: all: %s of 6 cases failed (%s passed; 0 timed out; first failure case %s at index -1)\n' "$nf" "$((6 - nf))" "${1:--1}"
}
gt5_tail() {
    printf '12:00:03 v3d_gl_test RECORD (no screen: the UART), build 0123abcd, 8 s after boot: DONE\n'
    printf '12:00:03 gl_test: case 5 scissor: PASS\n'
    [ "${1:-}" = cut ] && return 0
    printf '12:00:03 v3d_gl_test RECORD end, build 0123abcd\n'
}
g5=0
while IFS='|' read -r kind want <&3; do
    g5=$((g5 + 1))
    d="$S/pi5gt/20261120-1200-g5x$g5-0123abcd"
    mkrun "$d" board=pi5 boot=tryboot "name=g5x$g5" probe=0 back=1 t_reboot=100 t_back=290
    case "$kind" in
    full) { gt5_con; gt5_tail; } > "$d/console.txt" ;;
    onefail) { gt5_con 66; gt5_tail; } > "$d/console.txt" ;;
    cut) { gt5_con; gt5_tail cut; } > "$d/console.txt" ;;
    esac
    check "pi5 gl_test image, $kind: $want" says pi5 "$d" "$want"
done 3<<'EOF'
full|rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end
onefail|rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end
cut|rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none
EOF
# one case alone (gl_test run with case=N): its own line, live and replayed, is the verdict
for v in pass fail; do
    d="$S/pi5gt1-$v/20261120-1200-c66-0123abcd"
    mkrun "$d" board=pi5 boot=tryboot name=c66 probe=0 back=1 t_reboot=100 t_back=290
    { printf '12:00:01 gl_test: start (case=66 pretransform=0 ppp_ctrl=0x0 debug=0 no_coalesce=0)\n'
      printf '12:00:02 gl_test: case 66 clearvp: %s\n' "$(echo $v | tr a-z A-Z)"
      printf '12:00:03 v3d_gl_test RECORD end, build 0123abcd\n'; } > "$d/console.txt"
done
check "pi5 gl_test case 66 alone: PASS is verdict done, FAIL is failed, both result=legacy:gl_test_case" \
    eval 'says pi5 "$S/pi5gt1-pass/20261120-1200-c66-0123abcd" "rc=0 verdict=done .*result=legacy:gl_test_case" &&
          says pi5 "$S/pi5gt1-fail/20261120-1200-c66-0123abcd" "rc=4 verdict=failed .*result=legacy:gl_test_case"'
# the end line is read from the console as plain(): with the record cut, end_seen is false
{ gt5_con; gt5_tail cut; } > "$S/pi5gt-cut.txt"
{ gt5_con; gt5_tail; } > "$S/pi5gt-full.txt"
eval "$(bsrc | sed -n '/^hook_pi5_facts() {/,/^    LEGACY_RE=/p' | sed -n "s/^    END_RE_DEFAULT=/END_RE=/p")"
BO=1 # the checks from here load board.sh functions: bash only
# plain, and redact_run with what it calls (the record checks below), as the
# verdict part's redaction section loads them
evalb "$(bsrc | sed -n '/^plain() /p; /^redact_run() {/,/^}/p; /^redact_dir() {/,/^}/p; /^redact_words() {/,/^}/p; /^uart_is_bridge() /p')"
evalb "$(bsrc | sed -n '/^end_seen() {/,/^}/p')"
check "pi5 end_seen: the record's end line is an end; the record cut before it, or the case lines and the all: line alone, are not" \
    eval 'end_seen "$S/pi5gt-full.txt" && ! end_seen "$S/pi5gt-cut.txt" && ! { gt5_con > "$S/pi5gt-nr.txt"; end_seen "$S/pi5gt-nr.txt"; }'
# the scrub: a gl_test console line holding the board's names comes out as the placeholders
evalb "$(bsrc | sed -n '/^scrub() {/,/^}/p')"
gt5_line='12:00:02 gl_test: case 5 scissor: PASS (relay pi5-bridge.example:40005 /dev/ttyFAKE5 tester@pi5-fake.example 10.20.30.40)'
sout=$(hs "$gt5_line" | BOARD=pi5 BOARD_UART=/dev/ttyFAKE5 UART_REAL= BOARD_HOST=tester@pi5-fake.example BHOSTNAME= scrub)
check "pi5 scrub: a gl_test case line keeps its verdict, the host, user, UART path and address are placeholders" \
    eval '! hs "$sout" | grep -q "pi5-fake\|tester@\|ttyFAKE5\|10\.20\.30\.40" && hs "$sout" | grep -q "gl_test: case 5 scissor: PASS" &&
          hs "$sout" | grep -q "<BOARD_HOST>\|<board-host>" && hs "$sout" | grep -q "<BOARD_UART>" && hs "$sout" | grep -q "<address>"'
sout=$(hs "$gt5_line" | BOARD=pi5 BOARD_UART=pi5-bridge.example:40005 UART_REAL= BOARD_HOST=tester@pi5-fake.example BHOSTNAME= scrub)
check "pi5 scrub, BOARD_UART a bridge: the bridge's host and port are placeholders too" \
    eval '! hs "$sout" | grep -q "pi5-bridge\|40005\|pi5-fake" && hs "$sout" | grep -q "gl_test: case 5 scissor: PASS"'
sout=$(hs "$gt5_line" | BOARD=pi4 BOARD_UART=/dev/ttyFAKE5 BOARD_HOST=tester@pi5-fake.example scrub)
check "scrub on the pi4 changes nothing" eval '[ "$sout" = "$gt5_line" ]'
# a saved record: redact_run keeps the verdict lines readable by the verdict after it
d="$S/pi5gt-red/20261120-1200-g5r-0123abcd"
mkrun "$d" board=pi5 boot=tryboot name=g5r probe=0 back=1 t_reboot=100 t_back=290
{ gt5_con; echo "12:00:03 console /dev/ttyFAKE5 on pi5-fake.example 10.20.30.40"; gt5_tail; } > "$d/console.txt"
BOARD=pi5 BOARD_UART=/dev/ttyFAKE5 UART_REAL= BOARD_HOST=tester@pi5-fake.example BHOSTNAME= redact_run "$d"
check "pi5 gl_test record redacted: no host, UART path or address left, and the verdict still reads done" \
    eval '! grep -q "pi5-fake\|ttyFAKE5\|10\.20\.30\.40" "$d/console.txt" &&
          says pi5 "$d" "rc=0 verdict=done .*result=legacy:gl_test_record_end"'
# the verdict reader of row N8 (tools/cts/pi5-gltest-verdicts.sh): called, its
# parse not redone here. The console is the redacted excerpt of board71b's run
# (records/rpi5/20261202-2103-gltest-49dea89a-17dcff80, image built at origin/main
# 49dea89a with the recording 7.1 library; the console came from the leased
# console's serial_read replies through board.sh's file mode): every line from
# the Zephyr banner to the end line but the "gl_test: px" pictures. All six
# cases PASS, the OSAL ran 27 jobs and the reader names no defect. The run's
# meta.txt fields that board.sh's verdict reads are given back to a record
# here, so board.sh pi5 tally gives the verdict line the run printed. The
# earlier excerpt (85afd0cf, 2026-11-27: the product build recorded no draw, six
# FAIL) is gone with it (docs/notes/v3d71-gl-table.md section 5). The --selftest
# keeps its synthetic fixture (tools/testdata/pi5-gltest-synthetic.console.txt):
# the refusal-path proof of the reader.
# gt5_con prints no record lines, so it is no input for this reader.
V5VERDICT="$HERE/cts/pi5-gltest-verdicts.sh"
gt5v_console="$TD/pi5-gltest-49dea89a.console.txt"
gt5v_self=$("$V5VERDICT" --selftest 2>&1); gt5v_self_rc=$?
gt5v_out=$("$V5VERDICT" "$gt5v_console" 2>"$S/pi5gt-verdicts.err"); gt5v_rc=$?
gt5v_end=$(grep -a 'v3d_gl_test RECORD end' "$gt5v_console" | tail -1)
gt5v_build=$(sed -n 's/^pi5-gltest-verdicts: build \([^:]*\): .*/\1/p' "$S/pi5gt-verdicts.err" | tail -1)
check "pi5 verdict reader --selftest: the fixture accepted, the three mutants rejected (dropped case, unnamed FAIL, no record end)" \
    eval '[ "$gt5v_self_rc" = 0 ] && hs "$gt5v_self" | grep -q "fixture accepted, 3 mutants rejected" && ! hs "$gt5v_self" | grep -q "selftest: FAIL"'
check "pi5 verdict reader on the recorded console (49dea89a): exit 0, exactly six verdict lines, in the order 5 58 59 66 67 102" \
    eval '[ "$gt5v_rc" = 0 ] && [ "$(hs "$gt5v_out" | grep -c .)" = 6 ] &&
          [ "$(hs "$gt5v_out" | cut -d" " -f4 | tr "\n" " ")" = "5 58 59 66 67 102 " ]'
check "pi5 verdict reader on the recorded console: all six cases PASS as the board gave them (59 and 67 draw, no refusal), the record's six case lines say PASS and 6 of 6" \
    eval 'hs "$gt5v_out" | grep -qxF "pi5 gl_test: case 5 scissor: PASS" &&
          hs "$gt5v_out" | grep -qxF "pi5 gl_test: case 58 clearscis: PASS" &&
          hs "$gt5v_out" | grep -qxF "pi5 gl_test: case 59 clearmask: PASS" &&
          hs "$gt5v_out" | grep -qxF "pi5 gl_test: case 66 clearvp: PASS" &&
          hs "$gt5v_out" | grep -qxF "pi5 gl_test: case 67 fbods: PASS" &&
          hs "$gt5v_out" | grep -qxF "pi5 gl_test: case 102 maskclear: PASS" &&
          [ "$(grep -cE "^[0-9:]{8} v3d_gl_test: case (5|58|59|66|67|102) PASS$" "$gt5v_console")" = 6 ] &&
          grep -qE "^[0-9:]{8} v3d_gl_test: 6 of 6 cases passed " "$gt5v_console" &&
          ! grep -q "draw refused:" "$gt5v_console"'
check "pi5 recorded console: the OSAL ran the cases on the GPU (jobs 27 submitted, 27 completed; no failure, MMU fault or hang), so case 5's PASS answers U11 from the recording library" \
    eval 'grep -qE "^[0-9:]{8} osal\(v3d71\): jobs 27 submitted, 27 completed \(last rc 0\); .*failed 0; MMU faults 0; .*hung: none$" "$gt5v_console" &&
          ! grep -q "host-test only" "$gt5v_console"'
check "pi5 verdict reader: the console's 'v3d_gl_test RECORD end' line is there and its build id (49dea89a0) is the one in the reader's summary line (6 PASS, 0 refused, 0 defects)" \
    eval '[ -n "$gt5v_end" ] && [ "$gt5v_build" = 49dea89a0 ] &&
          grep -q "^pi5-gltest-verdicts: build $gt5v_build: 6 PASS, 0 refused by name, 0 SKIP, 0 defect(s)$" "$S/pi5gt-verdicts.err"'
check "board.sh pi5 END_RE_DEFAULT matches the reader's end line, plain as end_seen reads it: exactly one console line matches it, and it is that end line with the build id the reader read" \
    eval 'gt5v_re=$(grep -aE "$END_RE" <(plain "$gt5v_console")) &&
          [ "$(grep -acE "$END_RE" <(plain "$gt5v_console"))" = 1 ] &&
          [ "${gt5v_re##*build }" = "$gt5v_build" ]'
d="$S/pi5gt-49dea89a/20261202-2103-gltest-49dea89a-17dcff80"
mkrun "$d" board=pi5 boot=tryboot name=gltest-49dea89a probe=0 image_build=V3D_BUILD=49dea89a0 \
    console_capture=file t_reboot=1796245419 end_seen=1 back=1 t_back=1796245794
cp "$gt5v_console" "$d/console.txt"
check "board.sh pi5 tally of the recorded run (console file capture): the verdict line the board run printed" \
    eval '"$B" pi5 tally "$d" 2>&1 | grep -qxF "board.sh pi5 gltest-49dea89a rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end resets=0 record=absent back_after=375s"'

BO=0

echo "== 7. the pi5 console file (BOARD_UART=file:<path>) and tools/console_unescape.py"
PC="$TD/board/pi5-console"
U() { python3 -I "$HERE/console_unescape.py" "$@"; }
U --json --since 1000 < "$PC/replies.jsonl" > "$S/unesc-json.raw" 2> "$S/unesc-json.err"
same "console-unescape --json: the fixture's three serial_read replies give the console's bytes (\xNN, CRLF, TAB, a backslash, UTF-8, a non-UTF-8 byte)" \
    "$PC/expected.raw" "$S/unesc-json.raw"
check "console-unescape --json: one summary line, from 1000 next 1341, 341 bytes, no warning" \
    eval '[ "$(cat "$S/unesc-json.err")" = "console-unescape: from 1000 next 1341, 341 bytes, more false, truncated false" ]'
U < "$PC/escaped.txt" > "$S/unesc-text.raw"
same "console-unescape (text): the output string as it reads inside the quotes gives the same bytes, the input's own newline dropped" \
    "$PC/expected.raw" "$S/unesc-text.raw"
out=$(sed -n '2,3p' "$PC/replies.jsonl" | U --json --since 1000 2>&1 > "$S/unesc-gap.raw"); rc=$?
check "console-unescape --json: replies that do not start at --since are a gap: rc 3, nothing written" \
    eval '[ "$rc" = 3 ] && hs "$out" | grep -q "gap: a reply starts at 1120, expected 1000" && [ ! -s "$S/unesc-gap.raw" ]'
out=$(sed -n '1p;3p' "$PC/replies.jsonl" | U --json 2>&1 > "$S/unesc-gap.raw"); rc=$?
check "console-unescape --json: a reply missing between two is a gap: rc 3, nothing written" \
    eval '[ "$rc" = 3 ] && hs "$out" | grep -q "gap: a reply starts at 1200, expected 1120" && [ ! -s "$S/unesc-gap.raw" ]'
out=$(printf '%s' '{"bytes":7,"from_offset":15,"next_offset":22,"output":"a\\x1b\\b"}' | U --json 2>&1 > "$S/unesc-lit.raw"); rc=$?
check "console-unescape --json: the console's own four characters \\x1b read as the byte, warned (7 bytes said, 4 written), rc 0" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "warning: the reply from 15 says 7 bytes, 4 written" && [ "$(od -An -tx1 "$S/unesc-lit.raw" | tr -d " ")" = "611b5c62" ]'

# the dry run: the file checked and followed, no bridge probe, no stty, no fd scan, the path never printed
out=$(BOARD_HOST=tester@pi5-fake.example BOARD_UART="file:$S/pi5con-dry/feed.console" dry pi5 run "$S/img/pi5.bin" "$S/logs" 2>&1); rc=$?
check "pi5 dry run, BOARD_UART=file:: rc 0, the console file checked and followed, no probe, capture, stty or fd scan, the path never printed" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "test the console file <BOARD_UART>" && hs "$out" | grep -q "follow <BOARD_UART> from its size now" &&
          ! hs "$out" | grep -q "am62p_netboot_uart.py\|stty\|/proc/<pid>/fd" && ! hs "$out" | grep -q "pi5con-dry\|feed.console\|pi5-fake" && untouched'
out=$(BOARD_UART="file:$S/pi5con-dry/feed.console" dry pi4 run "$S/img/pi4.bin" "$S/logs" 2>&1)
check "pi4 dry run, BOARD_UART=file:: the file mode as the pi5's (file checked and followed, no stty, no fd scan, the path never printed)" \
    eval 'hs "$out" | grep -q "test the console file <BOARD_UART>" && hs "$out" | grep -q "follow <BOARD_UART> from its size now" &&
          ! hs "$out" | grep -q "stty\|/proc/<pid>/fd" && ! hs "$out" | grep -q "pi5con-dry\|feed.console"'

# the busy bridge (the leased console's MCP holds it): the pi5's refusal names the file mode
# (board.sh is bash, its function holds arrays: the harness runs under bash)
cat > "$S/busy.sh" <<'HS'
board=$1
shift
eval "$(cat "$@" | sed -n '/^pi4_uart_free() {/,/^}/p')"
BOARD=$board BOARD_UART=bridge.invalid:40001 DRY=0
uart_is_file() { return 1; }
uart_is_bridge() { return 0; }
uart_is_rfc2217() { return 1; }
uart_cli_set() { UART_CLI=(sh -c 'exit 4' probe); UART_TAIL=(); }
scrub() { cat; }
sleep() { :; }
die() { echo "die: $1"; exit 3; }
pi4_uart_free
HS
busy() { # busy BOARD: pi4_uart_free against a bridge whose probe answers busy (rc 4)
    bash "$S/busy.sh" "$1" "$B" "$HERE"/board/*.sh "$HERE"/board/lib/*.sh 2>&1
}
out=$(busy pi5); rc=$?
check "pi5, the bridge busy after 5 tries: rc 3, the message names BOARD_UART=file:, console_unescape.py and the procedure" \
    eval '[ "$rc" = 3 ] && hs "$out" | grep -q "die: BOARD_UART bridge is busy (another client holds it) after 5 tries. A leased console.s MCP holds the bridge: run with BOARD_UART=file:<path> .*tools/console_unescape.py --json .*The pi5 console file"'
out=$(busy pi4); rc=$?
check "pi4, the bridge busy: the message as before (no file mode named)" \
    eval '[ "$rc" = 3 ] && [ "$out" = "die: BOARD_UART bridge is busy (another client holds it) after 5 tries" ]'
unset -f pi4_uart_free busy

# an image copied out of its build tree: BOARD_BUILD_DIR names the build directory
BO=1 # image_build is board.sh's (bash)
evalb "$(bsrc | sed -n '/^plain() /p;/^image_build() {/,/^}/p;/^boot_build() {/,/^}/p')"
check "image_build, BOARD_BUILD_DIR: the ids of that directory's build.ninja for an image copied out of it" \
    eval '[ "$(BOARD_BUILD_DIR="$S/bd-t6" image_build "$S/img/pi5.bin")" = "T6_DEQP_BUILD=v0.1.0-7-g0123abcd" ] &&
          [ "$(image_build "$S/img/pi5.bin")" = "absent (no build id in a build.ninja beside the image)" ]'
BO=0

# a file-mode run against a fake Pi 5: its ssh answers the reads and runs the
# firmware commands on a directory standing in for /boot/firmware (and one
# for its mktemp's /tmp directory; sudo dropped); the reboot only changes the
# boot_id. The test feeds the console
# file as the session agent does: the three replies through console_unescape.py,
# one at a time after the reboot, the second ending inside a line.
mkdir -p "$S/p5stub" "$S/p5b/fw" "$S/p5b/tmp" "$S/pi5con"
cat > "$S/p5stub/ssh" <<'STUB'
#!/bin/bash
st=$FAKE_P5
for c; do cmd=$c; done
echo "ssh $cmd" >> "$st/log"
case $cmd in
*yakogl-board.lease*) exit 0 ;;
*reboot*) echo rebooted >> "$st/log"; echo fake-boot-id-2 > "$st/bootid"; exit 0 ;;
*shutdown* | *poweroff*) exit 99 ;;
*boot_id*) cat "$st/bootid" ;;
"uname -n") echo pi5-fake-host ;;
who | *SSH_CONNECTION*) ;;
*vcgencmd*) echo throttled=0x0 ;;
*"df -B1"*) echo 999999999999 ;;
"mktemp -d") mkdir "$st/tmp/d.$$" && echo "/tmp/yk-fake-board/d.$$" ;;
*/boot/firmware* | */tmp/yk-fake-board/* | "sudo -n true" | true)
    cmd=${cmd//\/boot\/firmware/$st/fw}
    cmd=${cmd//\/tmp\/yk-fake-board/$st/tmp}
    cmd=${cmd//sudo -n /}
    cmd=${cmd//sudo /}
    exec bash -c "$cmd" ;;
*) echo "unknown $cmd" >> "$st/log"; exit 97 ;;
esac
exit 0
STUB
chmod +x "$S/p5stub/ssh"
echo fake-boot-id-1 > "$S/p5b/bootid"
feed="$S/pi5con/feed.console"
# what the file held before the capture (Linux's login prompt): not this run's
printf 'pi5-fake-host login: rpi5_mbox: done (stale, before the capture)\r\n' > "$feed"
env BOARD_HOST=tester@pi5-fake.example BOARD_UART="file:$feed" LOCK="$S/p5.lock" LOCK_WAIT=0 BOARD_TAIL_S=0 \
    RUN_BOUND=60 RETURN_BOUND=30 FAKE_P5="$S/p5b" PATH="$S/p5stub:$PATH" \
    "$B" pi5 run "$S/img/pi5.bin" "$S/p5logs" con71 > "$S/p5.out" 2>&1 &
p5pid=$!
for _ in $(seq 1 300); do grep -qx rebooted "$S/p5b/log" 2>/dev/null && break; kill -0 "$p5pid" 2>/dev/null || break; sleep 0.1; done
for i in 1 2 3; do
    sleep 1
    sed -n "${i}p" "$PC/replies.jsonl" | U --json >> "$feed" 2>/dev/null
done
wait "$p5pid"; p5rc=$?
P5_RD=$(ls -d "$S/p5logs"/*/ 2>/dev/null | head -1); P5_RD=${P5_RD%/}
check "pi5 file-mode run: rc 0, the reboot sent, the end seen, verdict done from the probe's end line (legacy:rpi5_mbox_done)" \
    eval '[ "$p5rc" = 0 ] && grep -qx rebooted "$S/p5b/log" && grep -qx "end_seen=1" "$P5_RD/meta.txt" &&
          grep -q "board.sh pi5 con71 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:rpi5_mbox_done " "$S/p5.out"'
check "pi5 file-mode run: console.raw is the fed bytes from the capture's start (the stale line before it skipped)" \
    cmp -s "$PC/expected.raw" "$P5_RD/console.raw"
check "pi5 file-mode run: console.txt holds every fed line stamped 'HH:MM:SS', CRs and NULs dropped, the split line whole, the stale line absent" \
    eval '[ "$(sed -E "s/^[0-9]{2}:[0-9]{2}:[0-9]{2} //" "$P5_RD/console.txt" | od -An -tx1 | tr -d " \n")" = "$(tr -d "\r\000" < "$PC/expected.raw" | od -An -tx1 | tr -d " \n")" ] &&
          [ "$(grep -ac "" "$P5_RD/console.txt")" = 7 ] && ! grep -aq stale "$P5_RD/console.txt" &&
          ! grep -avE "^[0-9]{2}:[0-9]{2}:[0-9]{2} " "$P5_RD/console.txt" | grep -aq .'
check "pi5 file-mode run: meta.txt marks the capture (console_capture=file, console_file_start with the offset the file had)" \
    eval 'grep -qx "console_capture=file" "$P5_RD/meta.txt" && grep -qE "^console_file_start=[0-9-]+ [0-9:]+ offset 66$" "$P5_RD/meta.txt" &&
          grep -q "^console=console file (BOARD_UART=file:" "$P5_RD/meta.txt"'
check "pi5 file-mode run: the tally of the record gives the same verdict" \
    says pi5 "$P5_RD" "rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:rpi5_mbox_done "
check "pi5 file-mode run: firmware put back (no tryboot.txt, no staged image), nothing unknown sent, no bridge or device command" \
    eval '[ -z "$(ls -A "$S/p5b/fw")" ] && ! grep -q "^unknown" "$S/p5b/log" && ! grep -q "am62p_netboot_uart\|stty" "$S/p5.out"'
check "pi5 file-mode run: neither the console file's path, the host nor the user in the output or the record" \
    eval '! grep -rqF "$S/pi5con" "$S/p5.out" "$P5_RD" && ! grep -rq "pi5-fake\|tester@" "$S/p5.out" "$P5_RD"'

echo "== 7b. the reTerminal's console file (BOARD_UART=file:<path>) grows while board.sh runs"
# the farm's reterminal-console is read by the agent's tool layer, which appends
# to a file as the board prints. The file already holds an old end line and an
# old 'verdict=done' (an earlier run): neither may satisfy this run; the run
# starts from the file's end. The writer appends CRLF chunks, one of them twice.
mkdir -p "$S/rtstub" "$S/rtcon2"
sed -e 's/^\*vcgencmd\*)/*lsblk*) echo 0; exit 0 ;;\n*vcgencmd*)/' "$S/p5stub/ssh" | sed 's/FAKE_P5/FAKE_RT/' > "$S/rtstub/ssh"
chmod +x "$S/rtstub/ssh"
rt_run() { # rt_run NAME FEED BOUND: the run in the background (RT_PID), a fresh fake board
    rm -rf "$S/rtb" "$S/rtlogs-$1"; mkdir -p "$S/rtb/fw" "$S/rtb/tmp"; echo fake-boot-id-1 > "$S/rtb/bootid"
    env BOARD_HOST=rt-fake.example RETERMINAL_CONSOLE_LOG="$2" LOCK="$S/rt.lock" LOCK_WAIT=0 BOARD_TAIL_S=0 \
        RUN_BOUND="$3" RETURN_BOUND=30 FAKE_RT="$S/rtb" PATH="$S/rtstub:$PATH" \
        "$B" reterminal run "$S/img/reterminal.bin" "$S/rtlogs-$1" "$1" > "$S/rt-$1.out" 2>&1 &
    RT_PID=$!
}
rt_wait_reboot() { for _ in $(seq 1 300); do grep -qx rebooted "$S/rtb/log" 2>/dev/null && break; kill -0 "$RT_PID" 2>/dev/null || break; sleep 0.1; done; }
stale='v3d_gl_test RECORD end verdict=done (stale, from an earlier run)'
# (a) nothing new is written: the old end line must not end the run
feed="$S/rtcon2/a.console"
printf 'rt-fake login:\r\n%s\r\n' "$stale" > "$feed"
rt_run RTA "$feed" 6; rt_wait_reboot
wait "$RT_PID"; rta_rc=$?
RTA_RD=$(ls -d "$S/rtlogs-RTA"/*/ 2>/dev/null | head -1); RTA_RD=${RTA_RD%/}
check "reterminal console file: an old end line and verdict=done before the run do not satisfy it (end_seen=0, console.txt empty of them)" \
    eval '[ -n "$RTA_RD" ] && grep -qx "end_seen=0" "$RTA_RD/meta.txt" && ! grep -aq "stale" "$RTA_RD/console.txt" && ! grep -q "verdict=done" "$S/rt-RTA.out"'
# (b) a writer appends CRLF chunks in the background, one chunk twice, the new end last
feed="$S/rtcon2/b.console"
printf 'rt-fake login:\r\n%s\r\n' "$stale" > "$feed"
rt_run RTB "$feed" 60; rt_wait_reboot
( sleep 1; printf 'board: PM watchdog resets\r\nv3d: starting\r\n' >> "$feed"
  sleep 1; printf 'v3d: chunk, repeated\r\n' >> "$feed"; printf 'v3d: chunk, repeated\r\n' >> "$feed"
  sleep 1; printf 'v3d_gl_test RECORD en' >> "$feed"; sleep 1; printf 'd verdict=done (new)\r\n' >> "$feed" ) &
wpid=$!
wait "$RT_PID"; rtb_rc=$?; wait "$wpid"
RTB_RD=$(ls -d "$S/rtlogs-RTB"/*/ 2>/dev/null | head -1); RTB_RD=${RTB_RD%/}
check "reterminal console file: the new end line (split across two appends, CRLF) ends the run: rc 0, end_seen=1, verdict done, the reboot sent" \
    eval '[ "$rtb_rc" = 0 ] && grep -qx rebooted "$S/rtb/log" && grep -qx "end_seen=1" "$RTB_RD/meta.txt" && grep -q "board.sh reterminal RTB rc=0 verdict=done " "$S/rt-RTB.out"'
check "reterminal console file: console.txt holds the new lines (CRs dropped, the repeated chunk twice, the split line whole) and not the old text" \
    eval '! grep -aq "stale" "$RTB_RD/console.txt" && ! grep -aq "login" "$RTB_RD/console.txt" && [ "$(grep -ac "v3d: chunk, repeated" "$RTB_RD/console.txt")" = 2 ] &&
          grep -aq "v3d_gl_test RECORD end verdict=done (new)$" "$RTB_RD/console.txt" && ! grep -aq "$(printf "\r")" "$RTB_RD/console.txt"'
check "reterminal console file: the path and the host are in neither the output nor the record" \
    eval '! grep -rqF "$S/rtcon2" "$S/rt-RTB.out" "$RTB_RD" && ! grep -rq "rt-fake" "$S/rt-RTB.out" "$RTB_RD"'

check "no stub ran in any dry run (no board, TFTP root or bridge touched)" untouched

part_end
