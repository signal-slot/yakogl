#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# matrix_selftest.sh - tools/board.sh without a board: every verb on every
# board and backend under --dry-run (the boards with no part of their own here:
# am62p, imx8mp, the Pis' default and the U-Boot backends' verbs), board.sh's
# pre-check of the board's sessions (common_prechecks), and the refusals that
# need no board.
# No input key: what it reads is not traced (it runs board.sh), so it runs
# every time.
# gate-row: row: tools   board.sh self-test: matrix
# gate-row: run: no_board_env tools/board/selftest/matrix_selftest.sh
# gate-row: scope: tools samples
#
#   tools/board/selftest/matrix_selftest.sh
#
# One part of the self-test of tools/board.sh and the files it sources
# (tools/board/selftest/lib.sh: the launcher, under sh and bash, and the rule
# that every check written here runs). Prints "matrix_selftest: N checks, F
# failed, M written but not run"; exit 0 only when F and M are 0.
. "$(dirname "${YK_SELFTEST_COPY:-$0}")/lib.sh"

echo "== 1. every verb on every board under --dry-run (stubs record any board, TFTP or bridge access)"
# board:backend:the backend's boot command, as the dry run prints it
COMBOS='pi4:tryboot:sudo reboot "0 tryboot"
reterminal:tryboot:sudo reboot "0 tryboot"
cm4:tryboot:sudo reboot "0 tryboot"
am62p:uboot-tftp:sync; sudo -n systemctl reboot
am62p:uboot-mmc:sync; sudo -n systemctl reboot
am62p:kexec-dev:kexec_run.sh
imx8mp:uboot-tftp:sync; sudo -n systemctl reboot
imx8mp:uboot-mmc:sync; sudo -n systemctl reboot
imx8mp:kexec-dev:kexec-zephyr 0x60000000 --crash
imx95:uboot-tftp:sync; sudo -n systemctl reboot
x2:kexec-dev:/tmp/yakogl-kexec/kexec_zephyr /tmp/yakogl-kexec/zephyr.bin 0x60000000 --crash
nanopc-t6:kexec-dev:bash driver/tools/kexec-zephyr/nanopc-t6.sh
pi5:tryboot:sudo reboot "0 tryboot"'
while IFS=: read -r board boot bootcmd <&3; do
    img="$S/img/$board.bin"
    for verb in status install uninstall disarm; do
        out=$(BOARD_BOOT=$boot dry "$board" "$verb" 2>&1)
        check "$board $boot $verb: rc 0" [ $? = 0 ]
    done
    out=$(BOARD_BOOT=$boot dry "$board" probe "$S/logs" 2>&1)
    rc=$?
    check "$board $boot probe: rc 0, DRY board lines, the lock" \
        eval '[ "$rc" = 0 ] && hs "$out" | grep -q "^DRY board" && hs "$out" | grep -q "board_lock.sh"'
    out=$(BOARD_BOOT=$boot dry "$board" run "$img" "$S/logs" 2>&1)
    rc=$?
    check "$board $boot run: rc 0, the image checked, the lock, the boot command '$bootcmd'" \
        eval '[ "$rc" = 0 ] && hs "$out" | grep -q "image sha256 $(sha256sum "$img" | cut -c1-16)" &&
              hs "$out" | grep -q "board_lock.sh" && hs "$out" | grep -qF "$bootcmd"'
    check "$board $boot run: nothing written on the host (no run directory)" [ ! -e "$S/logs" ]
done 3<<HS
$COMBOS
HS
out=$(dry imx8mp run "$S/img/imx8mp.bin" "$S/logs" 2>&1)
check "imx8mp: the SNVS record cleared and read back before the boot" grep -q "od -A n -t x4 /sys/bus/nvmem" <<HS
$out
HS
out=$(SEL=0x8003 dry imx8mp run "$S/img/imx8mp.bin" "$S/logs" 2>&1)
check "imx8mp: SEL=0x8003 is written as w1 = 53458003" grep -q "00000000 53458003 00000000 00000000" <<HS
$out
HS
# the i.MX8MP console is opt-in (BOARD_UART): a bridge or a device is probed
# and captured into the run directory, unset leaves the run as it was
for boot in uboot-tftp uboot-mmc; do
    out=$(BOARD_BOOT=$boot dry imx8mp run "$S/img/imx8mp.bin" "$S/logs" 2>&1)
    check "imx8mp $boot run, no BOARD_UART: no probe, capture, stty or fd scan" \
        eval '! hs "$out" | grep -q "am62p_netboot_uart.py" && ! hs "$out" | grep -q "stty" && ! hs "$out" | grep -q "/proc/<pid>/fd"'
    out=$(BOARD_UART=bridge.invalid:1 BOARD_BOOT=$boot dry imx8mp run "$S/img/imx8mp.bin" "$S/logs" 2>&1)
    rc=$?
    check "imx8mp $boot run, BOARD_UART host:port: probe and TCP capture, no stty, no fd scan" \
        eval '[ "$rc" = 0 ] && hs "$out" | grep -q "am62p_netboot_uart.py probe bridge.invalid:1" &&
              hs "$out" | grep -q "am62p_netboot_uart.py capture bridge.invalid:1 <rundir>/console.raw <rundir>/console.ts" &&
              ! hs "$out" | grep -q "stty" && ! hs "$out" | grep -q "/proc/<pid>/fd"'
    out=$(BOARD_UART=/dev/ttyFAKE9 BOARD_BOOT=$boot dry imx8mp run "$S/img/imx8mp.bin" "$S/logs" 2>&1)
    rc=$?
    check "imx8mp $boot run, BOARD_UART a device: fd scan, stty and the line reader into console.txt, no bridge command" \
        eval '[ "$rc" = 0 ] && hs "$out" | grep -q "scan every /proc/<pid>/fd for /dev/ttyFAKE9" && hs "$out" | grep -q "stty -F /dev/ttyFAKE9" &&
              hs "$out" | grep -q "read /dev/ttyFAKE9 .* into <rundir>/console.txt" && ! hs "$out" | grep -q "am62p_netboot_uart.py"'
done

out=$(NETBOOT_ROUTE=typed dry am62p run "$S/img/am62p.bin" "$S/logs" 2>&1)
check "am62p typed route: nothing written to the env, the line typed" \
    eval 'hs "$out" | grep -q "am62p_netboot_uart.py typed" && ! hs "$out" | grep -q "fw_setenv -s"'
out=$(dry am62p run "$S/img/am62p-deqp.bin" "$S/logs" 2>&1)
check "am62p dEQP image: the run bound is 600 s watchdog + 60 s + 120 s boot = 780 s" \
    eval 'hs "$out" | grep -q "<= 780 s from the reboot"'
out=$(dry am62p run "$S/img/am62p.bin" "$S/logs" 2>&1)
check "am62p other image: the run bound stays 420 s" eval 'hs "$out" | grep -q "<= 420 s from the reboot"'
out=$(dry am62p run "$S/img/layer.bin" "$S/logs" 2>&1)
check "the board layer's 'board: watchdog armed' marker is accepted" [ $? = 0 ]
# /dev/pvrgpu went with pvrgpu.ko: no AM62P command may look for it (it was the
# run's holder check and the kexec-dev status line); the run must still reach
# the lock, so an early exit cannot pass this
out=$(dry am62p run "$S/img/am62p.bin" "$S/logs" 2>&1; BOARD_BOOT=kexec-dev dry am62p status 2>&1)
check "am62p: no /dev/pvrgpu command in run or kexec-dev status (pvrgpu.ko retired)" \
    eval '! hs "$out" | grep -q "/dev/pvrgpu" && hs "$out" | grep -q "board_lock.sh"'

# uboot-mmc (docs/standalone-boot.md): U-Boot loads the image from the eMMC,
# where Linux staged it; no TFTP server, no network. imx95's uboot-mmc is the
# typed one-shot (its own checks above): here only its default/nodefault (the
# hook route, uboot-tftp, the default backend)
for bm in am62p:0:1:/dev/mmcblk0p1 imx8mp:2:1:/dev/mmcblk2p1 imx95:0:2:/dev/mmcblk0p2; do
    IFS=: read -r board mdev mpart mlinux <<HS
$bm
HS
    # imx8mp stages under /boot/yakogl only; the other boards keep /var/yakogl (/boot is its own mount: U-Boot sees /yakogl);
    # imx95's /var is on its root (Toradex's BSP, no OSTree): U-Boot sees /var/yakogl
    if [ "$board" = imx8mp ]; then sd=/boot/yakogl ubd=/yakogl; elif [ "$board" = imx95 ]; then sd=/var/yakogl ubd=/var/yakogl; else sd=/var/yakogl ubd=/ostree/deploy/torizon/var/yakogl; fi
    if [ "$board" != imx95 ]; then
    out=$(BOARD_BOOT=uboot-mmc dry "$board" run "$S/img/$board.bin" "$S/logs" 2>&1)
    check "$board uboot-mmc run: staged in $sd on $mlinux, read back from the eMMC, no TFTP canary" \
        eval 'hs "$out" | grep -q "findmnt -n -v -o SOURCE,TARGET,FSROOT -T ${sd%/*}" &&
              hs "$out" | grep -q "cat > $sd/once-.*\.bin\.part" && hs "$out" | grep -q "drop_caches.*sha256sum $sd/once-" &&
              hs "$out$(BOARD_BOOT=uboot-mmc dry "$board" install 2>&1)" | grep -q "mmc_where\|mmc $mdev:$mpart\|$mlinux" &&
              ! hs "$out" | grep -q "curl\|canary\|TFTP_ROOT"'
    check "$board uboot-mmc run: armed yako_src=mmc with the file as U-Boot names it, removed after the cycle" \
        eval 'hs "$out" | grep -q "^    yako_src=mmc$" && hs "$out" | grep -q "^    yako_file=$ubd/once-.*\.bin$" &&
              hs "$out" | grep -q "rm -f $sd/once-" && ! hs "$out" | grep -q "yako_server"'
    if [ "$board" = imx8mp ]; then
        out=$(BOARD_BOOT=uboot-mmc dry "$board" run "$S/img/$board.bin" "$S/logs" 2>&1)
        check "imx8mp uboot-mmc run: only /boot/yakogl, never /var/yakogl; leftover refused and the mount read before the mkdir; UNDO lines before each write; the file and the directory removed" \
            eval '! hs "$out" | grep -q "/var/yakogl" && hs "$out" | grep -q "test ! -e /boot/yakogl" &&
                  [ "$(hs "$out" | grep -n "test ! -e /boot/yakogl" | head -1 | cut -d: -f1)" -lt "$(hs "$out" | grep -n "findmnt" | head -1 | cut -d: -f1)" ] &&
                  [ "$(hs "$out" | grep -n "findmnt" | head -1 | cut -d: -f1)" -lt "$(hs "$out" | grep -n "sudo -n mkdir /boot/yakogl" | head -1 | cut -d: -f1)" ] &&
                  [ "$(hs "$out" | grep -n "^UNDO: sudo -n rm -f /boot/yakogl/once-.*rmdir /boot/yakogl" | head -1 | cut -d: -f1)" -lt "$(hs "$out" | grep -n "sudo -n mkdir /boot/yakogl" | head -1 | cut -d: -f1)" ] &&
                  [ "$(hs "$out" | grep -n "^UNDO: .*fw_setenv yako_once" | head -1 | cut -d: -f1)" -lt "$(hs "$out" | grep -n "fw_setenv -s" | head -1 | cut -d: -f1)" ] &&
                  hs "$out" | grep "^UNDO: .*fw_setenv yako_once" | grep -q "yako_src.*yako_file" &&
                  hs "$out" | grep -q "rm -f /boot/yakogl/once-" && hs "$out" | grep -q "rmdir /boot/yakogl"'
        out=$(BOARD_BOOT=uboot-mmc dry imx8mp disarm 2>&1)
        check "imx8mp uboot-mmc disarm: only the runner's once-*.bin and its empty /boot/yakogl are removed" \
            eval 'hs "$out" | grep -q "rm -f /boot/yakogl/once-\*.bin" && hs "$out" | grep -q "rmdir /boot/yakogl" && ! hs "$out" | grep -q "/var/yakogl"'
        check "imx8mp uboot-mmc disarm: an UNDO line for yako_once comes before the fw_setenv; only /boot paths" \
            eval '[ "$(hs "$out" | grep -n "^UNDO: .*fw_setenv yako_once" | head -1 | cut -d: -f1)" -lt "$(hs "$out" | grep -n "^DRY board.*fw_setenv yako_once" | head -1 | cut -d: -f1)" ] &&
                  ! hs "$out" | grep -q "/var/yakogl" && ! hs "$out" | grep -o "/[a-z]*/yakogl" | grep -qv "^/boot/"'
        out=$(BOARD_BOOT=uboot-mmc dry imx8mp install 2>&1)
        check "imx8mp uboot-mmc install: an UNDO line for every variable it writes (bootcmd included) comes before the fw_setenv; nothing staged outside /boot" \
            eval '[ "$(hs "$out" | grep -n "^UNDO: .*fw_setenv bootcmd" | head -1 | cut -d: -f1)" -lt "$(hs "$out" | grep -n "^DRY board.*fw_setenv -s" | head -1 | cut -d: -f1)" ] &&
                  hs "$out" | grep "^UNDO: " | grep -q "fw_setenv yako_bootcmd_prev" && hs "$out" | grep "^UNDO: " | grep -q "fw_setenv yako_hook" &&
                  ! hs "$out" | grep -q "/var/yakogl" && ! hs "$out" | grep -qE "cat > |rm -f /"'
        out=$(BOARD_BOOT=uboot-mmc dry imx8mp uninstall 2>&1)
        check "imx8mp uboot-mmc uninstall: an UNDO line restoring bootcmd and the yako_* variables comes before the fw_setenv; nothing staged outside /boot" \
            eval '[ "$(hs "$out" | grep -n "^UNDO: .*fw_setenv bootcmd" | head -1 | cut -d: -f1)" -lt "$(hs "$out" | grep -n "^DRY board.*fw_setenv -s" | head -1 | cut -d: -f1)" ] &&
                  hs "$out" | grep "^UNDO: " | grep -q "fw_setenv yako_once" && hs "$out" | grep "^UNDO: " | grep -q "fw_setenv yako_default_left" &&
                  ! hs "$out" | grep -q "/var/yakogl" && ! hs "$out" | grep -qE "cat > |rm -f /"'
    fi
    out=$(BOARD_BOOT=uboot-mmc dry "$board" install 2>&1)
    check "$board install: yako_mmc loads with ext4load from mmc $mdev:$mpart; the hook runs yako_\${yako_src}, then the default" \
        eval 'hs "$out" | grep -qF "yako_mmc=if ext4load mmc $mdev:$mpart \${yako_addr} \${yako_file}; then" &&
              hs "$out" | grep -qF "run yako_\${yako_src};" && hs "$out" | grep -qF "if test -n \"\${yako_default}\"; then run yako_dflt; fi" &&
              hs "$out" | grep -qF "setexpr yako_default_left \${yako_default_left} - 1; if saveenv; then"'
    out=$(BOARD_BOOT=uboot-mmc dry "$board" probe "$S/logs" 2>&1)
    check "$board uboot-mmc probe: a real cycle, armed, nothing staged" \
        eval 'hs "$out" | grep -q "systemctl reboot" && hs "$out" | grep -q "^    yako_once=probe-" && ! hs "$out" | grep -q "cat > $sd"'
    fi
    out=$(dry "$board" default "$S/img/$board.bin" 2>&1)
    rc=$?
    check "$board default without a boot count: usage, rc 2" eval '[ "$rc" = 2 ] && ! hs "$out" | grep -q "^DRY board"'
    out=$(dry "$board" default "$S/img/$board.bin" forever 2>&1)
    rc=$?
    check "$board default forever without BOARD_PERSON_PRESENT=1: rc 3, nothing done, a count offered" \
        eval '[ "$rc" = 3 ] && hs "$out" | grep -q "BOARD_PERSON_PRESENT=1" && hs "$out" | grep -q "give a boot count" && ! hs "$out" | grep -q "^DRY board"'
    out=$(dry "$board" default "$S/img/$board.bin" 2 2>&1)
    rc=$?
    check "$board default 2 (no person needed): rc 0, the undo printed before any board command, staged and read back, yako_default and yako_default_left=2 in one write, no reboot" \
        eval '[ "$rc" = 0 ] && [ "$(hs "$out" | grep -n "UNDO" | head -1 | cut -d: -f1)" -lt "$(hs "$out" | grep -n "^DRY board" | head -1 | cut -d: -f1)" ] &&
              hs "$out" | grep -q "UNDO, without Linux: none needed: after 2 boots" &&
              hs "$out" | grep -q "cat > /var/yakogl/default.bin.part" && hs "$out" | grep -q "sha256sum /var/yakogl/default.bin" &&
              hs "$out" | grep -A2 "fw_setenv -s" | grep -q "^    yako_default=$([ "$board" = imx95 ] && echo /var/yakogl || echo /ostree/deploy/torizon/var/yakogl)/default.bin$" &&
              hs "$out" | grep -A3 "fw_setenv -s" | grep -q "^    yako_default_left=2$" &&
              hs "$out" | grep -q "fw_printenv -n yako_default_left" && ! hs "$out" | grep -q "systemctl reboot"'
    out=$(BOARD_PERSON_PRESENT=1 dry "$board" default "$S/img/$board.bin" forever 2>&1)
    rc=$?
    check "$board default forever with a person: rc 0, the count cleared, the U-Boot prompt undo printed" \
        eval '[ "$rc" = 0 ] && hs "$out" | grep -q "^    yako_default_left=$" && hs "$out" | grep -q "UNDO, without Linux (a person at the U-Boot prompt.*setenv yako_default; saveenv; boot"'
    out=$(dry "$board" default "$S/img/$board.bin" 10 2>&1)
    rc=$?
    check "$board default 10: rc 2 (1-9: U-Boot's setexpr counts in hex, test -gt in decimal)" eval '[ "$rc" = 2 ]'
    out=$(dry "$board" nodefault 2>&1)
    rc=$?
    check "$board nodefault: yako_default and its count removed in one write and read back, default.bin removed" \
        eval '[ "$rc" = 0 ] && hs "$out" | grep -q "^    yako_default=$" && hs "$out" | grep -q "^    yako_default_left=$" && hs "$out" | grep -q "rm -f /var/yakogl/default.bin"'
    if [ "$board" != imx95 ]; then
        out=$(BOARD_BOOT=uboot-mmc dry "$board" run "$S/img/$board.bin" "$S/logs" 2>&1; BOARD_BOOT=uboot-tftp dry "$board" run "$S/img/$board.bin" "$S/logs" 2>&1)
        check "$board run (both U-Boot backends) checks that no default is set" \
            eval '[ "$(hs "$out" | grep -c "yako_once and yako_default must be absent")" = 2 ]'
    else
        out=$(BOARD_BOOT=uboot-tftp dry "$board" run "$S/img/$board.bin" "$S/logs" 2>&1)
        check "imx95 uboot-tftp run checks that no default is set (the typed uboot-mmc route reads no env)" \
            eval '[ "$(hs "$out" | grep -c "yako_once and yako_default must be absent")" = 1 ]'
    fi
done
# a real uboot-mmc user sets no NETBOOT_* at all (the dry run fills them in
# only for uboot-tftp): every verb of the backend must run under set -u
# without them (2026-10-04: the AM62P probe died on NETBOOT_SERVER)
for board in am62p imx8mp; do
    out=$(for v in "probe $S/logs" "run $S/img/$board.bin $S/logs" status install uninstall disarm nodefault "default $S/img/$board.bin 2"; do
        # shellcheck disable=SC2086  # the verb and its arguments
        env -u NETBOOT_SERVER -u NETBOOT_TFTP_ROOT -u NETBOOT_TFTP_LOG -u NETBOOT_ROUTE BOARD_BOOT=uboot-mmc \
            PATH="$S/stub:$PATH" "$B" --dry-run "$board" $v > "$S/mmc-noenv.out" 2>&1
        echo "rc=$? $v"
        grep -E "unbound variable|NETBOOT" "$S/mmc-noenv.out"
    done)
    check "$board uboot-mmc, every verb with no NETBOOT_* set: rc 0 each, no unbound variable, no NETBOOT name printed" \
        eval '[ "$(hs "$out" | grep -c "^rc=0 ")" = 8 ] && ! hs "$out" | grep -q "unbound variable\|NETBOOT"'
done
# imx95's typed route: probe, run and status rc 0, the five refused verbs rc 2, none unbound
out=$(for v in "probe $S/logs" "run $S/img/imx95.bin $S/logs" status install uninstall disarm nodefault "default $S/img/imx95.bin 2"; do
    # shellcheck disable=SC2086  # the verb and its arguments
    env -u NETBOOT_SERVER -u NETBOOT_TFTP_ROOT -u NETBOOT_TFTP_LOG -u NETBOOT_ROUTE BOARD_BOOT=uboot-mmc \
        PATH="$S/stub:$PATH" "$B" --dry-run imx95 $v > "$S/mmc-noenv.out" 2>&1
    echo "rc=$? $v"
    grep -E "unbound variable|NETBOOT" "$S/mmc-noenv.out"
done)
check "imx95 uboot-mmc, every verb with no NETBOOT_* set: probe, run, status rc 0, the other five rc 2, no unbound variable, no NETBOOT name" \
    eval '[ "$(hs "$out" | grep -c "^rc=0 ")" = 3 ] && [ "$(hs "$out" | grep -c "^rc=2 ")" = 5 ] && ! hs "$out" | grep -q "unbound variable\|NETBOOT"'
out=$(NETBOOT_ROUTE=typed BOARD_BOOT=uboot-mmc dry am62p run "$S/img/am62p.bin" "$S/logs" 2>&1)
rc=$?
check "am62p uboot-mmc refuses the typed route (rc 2)" eval '[ "$rc" = 2 ] && hs "$out" | grep -q "typed is a TFTP route"'
# facts answers for the names hook_<board>_facts sets and for no other variable
out=$("$B" pi4 facts MARKER 2>&1); rc=$?
check "facts: a name the board's hook sets is printed (pi4 MARKER), rc 0" eval '[ "$rc" = 0 ] && [ "$out" = "MARKER=board: PM watchdog resets" ]'
out=$("$B" pi4 facts PATH 2>&1); rc=$?
check "facts: PATH (set in every environment, not the board's) is refused, rc 2" eval '[ "$rc" = 2 ] && hs "$out" | grep -q "not one of the board"'
out=$(NOTHING_X=1 "$B" pi4 facts NOTHING_X 2>&1); rc=$?
check "facts: an exported name no board file sets is refused, rc 2, its value not printed" eval '[ "$rc" = 2 ] && ! hs "$out" | grep -q "NOTHING_X=1"'
# BOARD_HDMI_TIMINGS is written into tryboot.txt as it is; a value the firmware
# cannot read left the board at the firmware for 15 h (#905). 17 integers, or rc 3
# before any board command.
out=$(BOARD_HDMI_TIMINGS=1920x720 dry pi4 run "$S/img/pi4.bin" "$S/logs" 2>&1)
rc=$?
check "pi4 run BOARD_HDMI_TIMINGS=1920x720: rc 3, names the 17 integers and #905, no tryboot.txt written, no reboot" \
    eval '[ "$rc" = 3 ] && hs "$out" | grep -q "17 integers" && hs "$out" | grep -q "#905" &&
          ! hs "$out" | grep -q "tee /boot/firmware/tryboot.txt" && ! hs "$out" | grep -q "reboot"'
out=$(BOARD_HDMI_TIMINGS="1920 1 50 44 50 720 1 10 20 50 0 0 0 60 0 99070000" dry pi4 run "$S/img/pi4.bin" "$S/logs" 2>&1)
rc=$?
check "pi4 run BOARD_HDMI_TIMINGS with 16 fields: rc 3, nothing staged" \
    eval '[ "$rc" = 3 ] && hs "$out" | grep -q "17 integers" && ! hs "$out" | grep -q "tee /boot/firmware"'
out=$(BOARD_PERSON_PRESENT=1 BOARD_HDMI_TIMINGS=1920x720 dry pi4 default "$S/img/pi4.bin" forever 2>&1)
rc=$?
check "pi4 default forever BOARD_HDMI_TIMINGS=1920x720: rc 3, config.txt not written" \
    eval '[ "$rc" = 3 ] && hs "$out" | grep -q "17 integers" && ! hs "$out" | grep -q "tee /boot/firmware/config.txt"'
out=$(BOARD_HDMI_TIMINGS="1920 1 50 44 50 720 1 10 20 50 0 0 0 60 0 99070000 1" dry pi4 run "$S/img/pi4.bin" "$S/logs" 2>&1)
rc=$?
check "pi4 run with the lab's 17-field BOARD_HDMI_TIMINGS: rc 0, tryboot.txt written and put back (its lines: the pi4_config check below)" \
    eval '[ "$rc" = 0 ] && trydry "$out"'
out=$(dry pi4 default "$S/img/pi4.bin" 2 2>&1)
rc=$?
check "pi4 default with a boot count: rc 2 (the firmware has none)" eval '[ "$rc" = 2 ] && hs "$out" | grep -q "forever. only"'
out=$(dry pi4 default "$S/img/pi4.bin" forever 2>&1)
rc=$?
check "pi4 default forever without BOARD_PERSON_PRESENT=1: rc 3" eval '[ "$rc" = 3 ] && hs "$out" | grep -q BOARD_PERSON_PRESENT'
out=$(BOARD_PERSON_PRESENT=1 BOARD_HDMI_TIMINGS="1920 1 50 44 50 720 1 10 20 50 0 0 0 60 0 99070000 1" dry pi4 default "$S/img/pi4.bin" forever 2>&1)
rc=$?
check "pi4 default forever: rc 0, the SD-card undo printed first, config.txt kept as config-linux.txt, config.txt names yakogl-default.bin, no reboot" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "UNDO, without Linux (a person): the SD card" &&
          hs "$out" | grep -q "cp /boot/firmware/config.txt /boot/firmware/config-linux.txt" &&
          hs "$out" | grep -q "sha256sum /boot/firmware/yakogl-default.bin" && hs "$out" | grep -q "tee /boot/firmware/config.txt" &&
          ! hs "$out" | grep -q "0 tryboot"'

BO=1 # the checks from here load board.sh functions: bash only

# the board's sessions (common_prechecks): a session is ours when it comes from
# one of this host's addresses or from the address the board sees for our ssh
# (a task machine reaches the board through a forwarding address, which is none
# of its own). The function as board.sh has it, against a board that answers
# who with $1 and the seen command with $2; this host's addresses are 127.0.0.1
# and 192.0.2.10 (a stub ip). Every address here is a documentation one.
evalb "$(bsrc | sed -n '/^common_prechecks() {/,/^}/p')"
# shellcheck source=tools/board-session-lib.sh
[ -z "${BASH_VERSION-}" ] || . "$HERE/board-session-lib.sh"
fk_prechecks() { # fk_prechecks WHO SEEN: common_prechecks' output, then "rc=N"
    (
        fk_who=$1 fk_seen=$2 SU= GPU_DEV= BOARD_HOST=fake-board
        bget() {
            case $2 in
            who) printf -v "$1" '%s' "$fk_who" ;;
            "$(board_session_seen_cmd)") printf -v "$1" '%s' "$fk_seen" ;;
            *) printf -v "$1" '%s' "${3:-}" ;;
            esac
        }
        ip() { printf '1: lo    inet 127.0.0.1/8 scope host lo\n2: eth0    inet 192.0.2.10/24 scope global eth0\n'; }
        meta() { :; }
        die() { echo "die: $1"; exit 3; }
        common_prechecks
        echo "ok"
    ) 2>&1
    echo "rc=$?"
}
fk_fwd="pi       pts/0        2026-11-19 10:00 (198.51.100.7)"
fk_third="pi       pts/1        2026-11-19 10:01 (203.0.113.9)"
fk_own="pi       pts/2        2026-11-19 10:02 (192.0.2.10)"
out=$(fk_prechecks "$fk_fwd" 198.51.100.7)
check "sessions: our own ssh through a forwarding address (who's address = the address the board sees for us) is ours: rc 0" \
    eval 'hs "$out" | grep -qx "ok" && hs "$out" | grep -qx "rc=0"'
out=$(fk_prechecks "$fk_fwd
$fk_third" 198.51.100.7)
check "sessions: a session from a third address is still refused: rc 3, the same message with that address" \
    eval 'hs "$out" | grep -qxF "die: the board has sessions from other machines (203.0.113.9); ask before taking it:" && hs "$out" | grep -qx "rc=3"'
out=$(fk_prechecks "$fk_fwd
$fk_own" '')
check "sessions: an empty seen address keeps the old rule: this host's address is ours, the forwarding one is refused" \
    eval 'hs "$out" | grep -qxF "die: the board has sessions from other machines (198.51.100.7); ask before taking it:" && hs "$out" | grep -qx "rc=3"'
out=$(fk_prechecks "$fk_own" '')
check "sessions: an empty seen address and only this host's address: rc 0" \
    eval 'hs "$out" | grep -qx "ok" && hs "$out" | grep -qx "rc=0"'
out=$(dry pi4 probe "$S/logs" 2>&1)
rc=$?
check "sessions: the pi4 dry run reads the address the board sees for our ssh, without sudo, right after who: rc 0" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -A1 -x "DRY board\\$ who" | grep -qxF "DRY board\$ $(board_session_seen_cmd)"'

# board.sh refuses an AM62P image without "rti_arm: armed"; the dEQP sample's
# AM62P images (the baseline's and the full tree's) must arm the RTI themselves
check "the dEQP sample's AM62P config arms the RTI itself (not the inherited feeder)" \
    eval 'f="$REPO/driver/samples/zephyr/deqp/boards/verdin_am62p_am62p54_a53.conf";
          grep -qx "CONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y" "$f" && ! grep -qx "CONFIG_SOC_AM62PX_A53_FEED_INHERITED_WDT=y" "$f"'
check "the dEQP sample's i.MX8MP config arms WDOG1 itself (board.sh needs gc_wdog_arm: armed)" \
    eval 'f="$REPO/driver/samples/zephyr/deqp/boards/verdin_imx8mp_mimx8ml8_a53.conf";
          grep -qx "CONFIG_GC_BOARD_WDOG_SELF_ARM=y" "$f" && ! grep -qx "CONFIG_GC_SAMPLE_WDOG_TIMER_FEED=y" "$f"'
check "no stub ran in any dry run (no board, TFTP root or bridge touched)" untouched
[ -s "$S/touched" ] && sed 's/^/        /' "$S/touched"

BO=0

echo "== 2. refusals that need no board"
out=$(dry am62p run "$S/img/nomarker.bin" "$S/logs" 2>&1)
rc=$?
check "an image without the watchdog marker: rc 3, REFUSED" eval '[ "$rc" = 3 ] && hs "$out" | grep -q REFUSED'
out=$(NETBOOT_NO_WATCHDOG=1 dry am62p run "$S/img/nomarker.bin" "$S/logs" 2>&1)
rc=$?
check "NETBOOT_NO_WATCHDOG=1 lets it through, with a WARNING" eval '[ "$rc" = 0 ] && hs "$out" | grep -q WARNING'
out=$(dry am62p run "$S/img/huge.bin" "$S/logs" 2>&1)
rc=$?
check "an image past the RAM window: rc 3" eval '[ "$rc" = 3 ] && hs "$out" | grep -q "does not fit"'
out=$(BOARD_BOOT=kexec-dev dry pi4 status 2>&1)
check "pi4 has no kexec-dev: rc 2" [ $? = 2 ]
out=$(BOARD_BOOT=uboot-tftp dry x2 status 2>&1)
check "x2 has no uboot-tftp: rc 2" [ $? = 2 ]
out=$(dry x2 default "$S/img/x2.bin" 2 2>&1)
rc=$?
check "x2 default under kexec-dev (x2's default backend): rc 2, BOARD_BOOT=uboot-mmc named, nothing done" \
    eval '[ "$rc" = 2 ] && hs "$out" | grep -q "BOARD_BOOT=uboot-mmc" && ! hs "$out" | grep -q "^DRY"'
for boot in uboot-tftp uboot-mmc tryboot; do
    out=$(BOARD_BOOT=$boot dry nanopc-t6 status 2>&1)
    check "nanopc-t6 has no $boot: rc 2" [ $? = 2 ]
done
out=$(dry nanopc-t6 default "$S/img/nanopc-t6.bin" 2 2>&1)
rc=$?
check "nanopc-t6 default: rc 2 (no boot loader backend), nothing done" eval '[ "$rc" = 2 ] && ! hs "$out" | grep -q "^DRY"'
out=$(dry nanopc-t6 run "$S/img/x2.bin" "$S/logs" 2>&1)
rc=$?
check "nanopc-t6 run of an image without the T6 watchdog marker (an i.MX8MP one): rc 3, REFUSED, no board command" \
    eval '[ "$rc" = 3 ] && hs "$out" | grep -q "REFUSED" && ! hs "$out" | grep -q "^DRY board"'
mkimg "$S/img/t6-big.bin" $((256 * 1024 * 1024 + 4096)) 'yakogl-wdt: nanopc_t6 WDT0 armed at boot; top 13; lifetime_s 60'
out=$(dry nanopc-t6 run "$S/img/t6-big.bin" "$S/logs" 2>&1)
rc=$?
check "nanopc-t6 run of an image past the 256 MiB window at 0x10000000: rc 3" eval '[ "$rc" = 3 ] && hs "$out" | grep -q "does not fit"'
out=$(dry x2 nodefault 2>&1)
check "x2 nodefault under kexec-dev: rc 2" [ $? = 2 ]
out=$(TREE_IMAGE=$S/img/pi4.bin dry pi4 tree "$S/am.txt" "$S/tree" 2>&1)
check "pi4 tree with TREE_IMAGE (a board without a selector): rc 2" [ $? = 2 ]
out=$(dry rpi5 status 2>&1)
check "an unknown board: rc 2" [ $? = 2 ]
out=$(dry pi4 run "$S/img/pi4.bin" "$S/logs" 'bad name' 2>&1)
check "a run name with a space: rc 2" [ $? = 2 ]
check "no stub ran" untouched

part_end
