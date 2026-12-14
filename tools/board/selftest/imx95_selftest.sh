#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# imx95_selftest.sh - tools/board.sh without a board: the Verdin iMX95: uboot-
# tftp, uboot-mmc's typed route and the console-file route, the BBM record, the
# load window against the DTS.
# No input key: what it reads is not traced (it runs board.sh), so it runs
# every time.
# gate-row: row: tools   board.sh self-test: imx95
# gate-row: run: no_board_env tools/board/selftest/imx95_selftest.sh
# gate-row: scope: tools drivers
#
#   tools/board/selftest/imx95_selftest.sh
#
# One part of the self-test of tools/board.sh and the files it sources
# (tools/board/selftest/lib.sh: the launcher, under sh and bash, and the rule
# that every check written here runs). Prints "imx95_selftest: N checks, F
# failed, M written but not run"; exit 0 only when F and M are 0.
. "$(dirname "${YK_SELFTEST_COPY:-$0}")/lib.sh"

# the Verdin iMX95 (uboot-tftp, uboot-mmc): the record is the BBM GPR4..7,
# cleared before the boot and read after it by tools/imx95_bbm_record.sh piped
# to the board's sh; with uboot-tftp the console is opt-in (BOARD_UART), as on
# the i.MX8MP; uboot-mmc is the typed one-shot (tools/imx95_uboot_console.py)
for boot in uboot-tftp uboot-mmc; do
    out=$(BOARD_BOOT=$boot dry imx95 run "$S/img/imx95.bin" "$S/logs" 2>&1)
    rc=$?
    check "imx95 $boot run: rc 0, the BBM record cleared before the stage and the reboot, read after the cycle" \
        eval '[ "$rc" = 0 ] && hs "$out" | grep -qF "sh -s -- clear   # stdin: tools/imx95_bbm_record.sh" &&
              hs "$out" | grep -qF "sh -s -- read   # stdin: tools/imx95_bbm_record.sh" &&
              [ "$(hs "$out" | grep -n -- "-- clear" | cut -d: -f1)" -lt "$(hs "$out" | grep -n "systemctl reboot" | cut -d: -f1)" ] &&
              [ "$(hs "$out" | grep -n "systemctl reboot" | cut -d: -f1)" -lt "$(hs "$out" | grep -n -- "-- read" | cut -d: -f1)" ] &&
              ! hs "$out" | grep -q "/sys/bus/nvmem\|snvs"'
done
out=$(BOARD_BOOT=uboot-tftp dry imx95 run "$S/img/imx95.bin" "$S/logs" 2>&1)
check "imx95 uboot-tftp run, no BOARD_UART: no probe, capture, stty or fd scan; the bound 600 s in all" \
    eval '! hs "$out" | grep -q "am62p_netboot_uart.py" && ! hs "$out" | grep -q "stty" && ! hs "$out" | grep -q "/proc/<pid>/fd" &&
          hs "$out" | grep -q "<= 600 s"'
out=$(BOARD_UART=bridge.invalid:1 BOARD_BOOT=uboot-tftp dry imx95 run "$S/img/imx95.bin" "$S/logs" 2>&1)
rc=$?
check "imx95 uboot-tftp run, BOARD_UART host:port: probe and TCP capture, no stty, no fd scan" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "am62p_netboot_uart.py probe bridge.invalid:1" &&
          hs "$out" | grep -q "am62p_netboot_uart.py capture bridge.invalid:1 <rundir>/console.raw <rundir>/console.ts" &&
          ! hs "$out" | grep -q "stty" && ! hs "$out" | grep -q "/proc/<pid>/fd"'
# uboot-mmc: the typed one-shot from the eMMC's root (mmc 0:2, /dev/mmcblk0p2).
# The helper types only the load line, the go line and the refusal line; no
# line of the run stores U-Boot's environment, writes the eMMC or a boot
# partition, or reads or writes the env from Linux (no hook on this route)
out=$(BOARD_UART=bridge.invalid:1 BOARD_BOOT=uboot-mmc dry imx95 run "$S/img/imx95.bin" "$S/logs" 2>&1)
rc=$?
md5=$(md5sum "$S/img/imx95.bin" | cut -d' ' -f1)
check "imx95 uboot-mmc run: the helper probes the bridge and runs oneshot on it with the staged file and the host's md5" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "imx95_uboot_console.py probe bridge.invalid:1" &&
          hs "$out" | grep -qE "imx95_uboot_console.py oneshot bridge.invalid:1 <rundir>/console.raw <rundir>/console.ts /var/yakogl/once-[A-Za-z0-9._-]+\.bin $md5 --part 0:2 --addr 0xd0000000 --window 0x20000000 2> <rundir>/typed.log &" &&
          ! hs "$out" | grep -q "am62p_netboot_uart.py\|stty"'
check "imx95 uboot-mmc run: the typed lines: ext4size, the window, ext4load and md5sum from mmc 0:2; go with the caches off; the refusal boots Linux" \
    eval 'hs "$out" | grep -qE "^    typed: if ext4size mmc 0:2 /var/yakogl/once-[^ ]+\.bin && itest \\\$\{filesize\} -lt 0x20000000 && ext4load mmc 0:2 0xd0000000 /var/yakogl/once-[^ ]+\.bin; then echo vi95z: loaded \\\$\{filesize\}; md5sum 0xd0000000 \\\$\{filesize\}; else " &&
          hs "$out" | grep -qxF "    typed: echo vi95z: go 0xd0000000; dcache off; icache flush; go 0xd0000000" &&
          hs "$out" | grep -qxF "    typed: echo vi95z: refused: the md5 at the prompt is not the host one; run bootcmd" &&
          [ "$(hs "$out" | grep -c "^    typed: ")" = 3 ]'
check "imx95 uboot-mmc run: no saveenv, env save, setenv, fw_setenv, fw_printenv, mmc write, mmc dev or update_uboot anywhere; the hook not checked" \
    eval '! hs "$out" | grep -qiE "saveenv|env save|setenv|fw_printenv|mmc write|mmc dev|ext4write|update_uboot|yako_once|yako_default"'
check "imx95 uboot-mmc run: staged under /var/yakogl and read back before the helper starts; the helper before the reboot; the record read after it, then the stage removed" \
    eval 'l() { hs "$out" | grep -n -- "$1" | head -1 | cut -d: -f1; }
          [ "$(l "sha256sum /var/yakogl/once-")" -lt "$(l "imx95_uboot_console.py oneshot")" ] &&
          [ "$(l "imx95_uboot_console.py oneshot")" -lt "$(l "systemctl reboot")" ] &&
          [ "$(l "systemctl reboot")" -lt "$(l "-- read   # stdin")" ] &&
          [ "$(l "-- read   # stdin")" -lt "$(l "rm -f /var/yakogl/once-")" ] && hs "$out" | grep -q "into <rundir>/bbm.txt"'
check "imx95 uboot-mmc run: the bound 600 s from the go, 900 s from the reboot, ssh 180 s more; HOLD_MAX 1380; the scan without an end regex" \
    eval 'hs "$out" | grep -qF "the image'"'"'s run <= 600 s (RUN_BOUND) + 300 s for the reboot, U-Boot and the load, <= 900 s from the reboot; then ssh from a new boot, <= 180 s more" &&
          hs "$out" | grep -q "HOLD_MAX=1380," && hs "$out" | grep -qxF "DRY host\$ python3 -I tools/imx95_uboot_console.py scan <rundir>/console.ts   # the boot verdict; the record (bbm.txt, else the console'"'"'s yk-record: lines) the result"'
out=$(BOARD_UART=bridge.invalid:1 BOARD_BOOT=uboot-mmc dry imx95 run "$S/img/imx95-glmark2.bin" "$S/logs" 2>&1)
rc=$?
check "imx95 uboot-mmc glmark2 image: rc 0, the bound 1200 s, 1500 s from the reboot, HOLD_MAX 1980, the score line the scan's end regex" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -qF "<= 1200 s (RUN_BOUND) + 300 s for the reboot, U-Boot and the load, <= 1500 s from the reboot" &&
          hs "$out" | grep -q "HOLD_MAX=1980," &&
          hs "$out" | grep -qF "imx95_uboot_console.py scan <rundir>/console.ts --end-re '"'"'glmark2: score [0-9]+: '"'"'   # the boot verdict" &&
          ! hs "$out" | grep -qiE "saveenv|setenv|fw_printenv|mmc write"'
out=$(RUN_BOUND=700 BOARD_UART=bridge.invalid:1 BOARD_BOOT=uboot-mmc dry imx95 run "$S/img/imx95-glmark2.bin" "$S/logs" 2>&1)
check "imx95 uboot-mmc glmark2 image: RUN_BOUND set wins over the 1200 s" grep -qF "<= 700 s (RUN_BOUND) + 300 s" <<HS
$out
HS
out=$(BOARD_UART=/dev/ttyFAKE9 BOARD_BOOT=uboot-mmc dry imx95 run "$S/img/imx95.bin" "$S/logs" 2>&1)
rc=$?
check "imx95 uboot-mmc run, BOARD_UART a device: the fd scan, no stty (the helper sets the line), oneshot on the device" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "scan every /proc/<pid>/fd for /dev/ttyFAKE9" && ! hs "$out" | grep -q "stty" &&
          hs "$out" | grep -q "imx95_uboot_console.py oneshot /dev/ttyFAKE9 "'
out=$(BOARD_BOOT=uboot-mmc dry imx95 run "$S/img/imx95.bin" "$S/logs" 2>&1)
rc=$?
check "imx95 uboot-mmc run, no BOARD_UART: the dry run names <BOARD_UART>, no address" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "imx95_uboot_console.py oneshot <BOARD_UART> "'
out=$(BOARD_UART=rfc2217://bridge.invalid:1 BOARD_BOOT=uboot-mmc dry imx95 run "$S/img/imx95.bin" "$S/logs" 2>&1)
rc=$?
check "imx95 uboot-mmc run, an rfc2217:// BOARD_UART: rc 2 (no typed client), no reboot, the address not printed" \
    eval '[ "$rc" = 2 ] && hs "$out" | grep -q "no typed client" && ! hs "$out" | grep -q "systemctl reboot\|bridge.invalid"'
out=$(BOARD_UART=bridge.invalid:1 BOARD_BOOT=uboot-mmc dry imx95 probe "$S/logs" 2>&1)
rc=$?
check "imx95 uboot-mmc probe: rc 0, nothing staged, the md5 of nothing, the typed lines, the reboot" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "deliberately not staged" && ! hs "$out" | grep -q "cat > /var/yakogl" &&
          hs "$out" | grep -q "oneshot bridge.invalid:1 .* d41d8cd98f00b204e9800998ecf8427e " && hs "$out" | grep -qF "systemctl reboot" &&
          ! hs "$out" | grep -qiE "saveenv|setenv|fw_printenv|mmc write"'
for verb in install uninstall disarm nodefault; do
    out=$(BOARD_BOOT=uboot-mmc dry imx95 "$verb" 2>&1)
    rc=$?
    check "imx95 uboot-mmc $verb: rc 2, refused (the typed route stores nothing)" \
        eval '[ "$rc" = 2 ] && hs "$out" | grep -q "refused with BOARD_BOOT=uboot-mmc" && ! hs "$out" | grep -q "^DRY"'
done
out=$(BOARD_BOOT=uboot-mmc dry imx95 default "$S/img/imx95.bin" 3 2>&1)
rc=$?
check "imx95 uboot-mmc default: rc 2, refused" eval '[ "$rc" = 2 ] && hs "$out" | grep -q "refused with BOARD_BOOT=uboot-mmc" && ! hs "$out" | grep -q "^DRY"'
out=$(BOARD_BOOT=uboot-mmc dry imx95 tree "$S/img/imx95.bin" "$S/logs" 2>&1)
rc=$?
check "imx95 uboot-mmc tree: rc 2, refused" eval '[ "$rc" = 2 ] && hs "$out" | grep -q "refused with BOARD_BOOT=uboot-mmc" && ! hs "$out" | grep -q "^DRY"'
# uboot-mmc with the console from a file (BOARD_CONSOLE_LOG, or
# BOARD_UART=file:): the eMMC one-shot of the hook stored on the board, armed
# over ssh, the console file followed (no bridge, device or typed client), the
# record, the one-shot read back cleared and the stage removed
CF=$S/imx95-console.log
out=$(BOARD_CONSOLE_LOG=$CF BOARD_BOOT=uboot-mmc dry imx95 run "$S/img/imx95.bin" "$S/logs" 2>&1)
rc=$?
check "imx95 uboot-mmc run, BOARD_CONSOLE_LOG: rc 0, no typed client, bridge, stty or fd scan; the console file checked and followed, its path not printed" \
    eval '[ "$rc" = 0 ] && ! hs "$out" | grep -q "imx95_uboot_console.py oneshot\|imx95_uboot_console.py probe\|am62p_netboot_uart.py\|uart_rfc2217.py\|stty\|/proc/<pid>/fd" &&
          hs "$out" | grep -qF "DRY host\$ test the console file <BOARD_UART>: made empty when absent, never truncated; no bridge or device is opened" &&
          hs "$out" | grep -qF "DRY host\$ follow <BOARD_UART> from its size now" && ! hs "$out" | grep -qF "$CF"'
check "imx95 uboot-mmc run, BOARD_CONSOLE_LOG: the hook read, the record cleared, the stage read back, the file followed, the UNDO, one arm write, the reboot" \
    eval 'l() { hs "$out" | grep -n -- "$1" | head -1 | cut -d: -f1; }
          [ "$(l "fw_printenv   # env route: the install must match the library")" -lt "$(l "-- clear   # stdin")" ] &&
          [ "$(l "-- clear   # stdin")" -lt "$(l "sha256sum /var/yakogl/once-")" ] &&
          [ "$(l "sha256sum /var/yakogl/once-")" -lt "$(l "follow <BOARD_UART>")" ] &&
          [ "$(l "follow <BOARD_UART>")" -lt "$(l "^UNDO: fw_setenv yako_once; fw_setenv yako_src; fw_setenv yako_file$")" ] &&
          [ "$(l "^UNDO: fw_setenv yako_once")" -lt "$(l "fw_setenv -s /dev/stdin")" ] &&
          [ "$(l "fw_setenv -s /dev/stdin")" -lt "$(l "sync; systemctl reboot")" ]'
check "imx95 uboot-mmc run, BOARD_CONSOLE_LOG: the arm is yako_once, yako_src=mmc and yako_file under /var/yakogl (mmc 0:2's root) only" \
    eval 'hs "$out" | sed -n "/fw_setenv -s \/dev\/stdin/,/^    EOF/p" > "$S/imx95-arm" &&
          grep -qE "^    yako_once=imx95-[0-9a-f]{16}-[0-9]+$" "$S/imx95-arm" && grep -qx "    yako_src=mmc" "$S/imx95-arm" &&
          grep -qE "^    yako_file=/var/yakogl/once-imx95-[0-9a-f]{16}-[0-9]+\.bin$" "$S/imx95-arm" &&
          [ "$(grep -c "^    yako_" "$S/imx95-arm")" = "$(grep -c "^    yako_once=\|^    yako_src=\|^    yako_file=" "$S/imx95-arm")" ]'
check "imx95 uboot-mmc run, BOARD_CONSOLE_LOG: no bootcmd, saveenv, default or hook string written; no sudo (root logs in)" \
    eval '! hs "$out" | grep -qiE "bootcmd=|saveenv|env save|yako_default=|yako_hook=|yako_mmc=|setenv bootcmd|mmc write|sudo"'
check "imx95 uboot-mmc run, BOARD_CONSOLE_LOG: after the reboot the console file is read until Linux from a new cycle, then the disarm read, the BBM record, the stage removed and the scan of console.raw" \
    eval 'l() { hs "$out" | grep -n -- "$1" | head -1 | cut -d: -f1; }
          [ "$(l "sync; systemctl reboot")" -lt "$(l "read the console file <BOARD_UART>.s new bytes into <rundir>/console.raw")" ] &&
          hs "$out" | grep -q "until python3 -I tools/imx95_uboot_console.py scan <rundir>/console.raw --back" &&
          [ "$(l "read the console file <BOARD_UART>")" -lt "$(l "fw_printenv -n yako_once   # disarm")" ] &&
          [ "$(l "fw_printenv -n yako_once   # disarm")" -lt "$(l "-- read   # stdin")" ] &&
          [ "$(l "-- read   # stdin")" -lt "$(l "rm -f /var/yakogl/once-")" ] &&
          [ "$(l "rm -f /var/yakogl/once-")" -lt "$(l "scan <rundir>/console.raw   # the boot verdict")" ] &&
          hs "$out" | grep -q "into <rundir>/bbm.txt"'
check "imx95 uboot-mmc run, BOARD_CONSOLE_LOG: the typed route's bounds (600 s from the go, 900 s from the reboot, ssh 180 s more; HOLD_MAX 1380)" \
    eval 'hs "$out" | grep -qF "the image'"'"'s run <= 600 s (RUN_BOUND) + 300 s for the reboot, U-Boot and the load, <= 900 s from the reboot; then ssh from a new boot, <= 180 s more" &&
          hs "$out" | grep -q "HOLD_MAX=1380,"'
out=$(BOARD_CONSOLE_LOG=$CF BOARD_BOOT=uboot-mmc dry imx95 run "$S/img/imx95-glmark2.bin" "$S/logs" 2>&1)
rc=$?
check "imx95 uboot-mmc glmark2 image, BOARD_CONSOLE_LOG: rc 0, the bound 1200 s, the score line the scan's end regex" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -qF "<= 1200 s (RUN_BOUND) + 300 s" &&
          hs "$out" | grep -qF "scan <rundir>/console.raw --end-re '"'"'glmark2: score [0-9]+: '"'"'   # the boot verdict"'
out=$(BOARD_UART=file:$CF BOARD_BOOT=uboot-mmc dry imx95 run "$S/img/imx95.bin" "$S/logs" 2>&1)
rc=$?
check "imx95 uboot-mmc run, BOARD_UART=file:<path>: the same route as BOARD_CONSOLE_LOG" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "fw_setenv -s /dev/stdin" && hs "$out" | grep -qF "follow <BOARD_UART>" &&
          ! hs "$out" | grep -q "imx95_uboot_console.py oneshot"'
out=$(BOARD_CONSOLE_LOG=$CF BOARD_BOOT=uboot-mmc dry imx95 probe "$S/logs" 2>&1)
rc=$?
check "imx95 uboot-mmc probe, BOARD_CONSOLE_LOG: rc 0, nothing staged, the arm names the absent file, the reboot, no rm" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "deliberately not staged" && ! hs "$out" | grep -q "cat > /var/yakogl" &&
          hs "$out" | grep -qE "^    yako_file=/var/yakogl/once-probe-" && hs "$out" | grep -qF "systemctl reboot" &&
          ! hs "$out" | grep -q "rm -f /var/yakogl/once-"'
printf 'r1\t%s\nr2\t%s\n' "$S/img/imx95.bin" "$S/img/imx95.bin" > "$S/imx95-tree.txt"
out=$(BOARD_CONSOLE_LOG=$CF BOARD_BOOT=uboot-mmc dry imx95 tree "$S/imx95-tree.txt" "$S/logs" 2>&1)
rc=$?
check "imx95 uboot-mmc tree, BOARD_CONSOLE_LOG: rc 0, every row armed, rebooted, its console file read, its record read and disarmed, in that order; then the tally" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "tools/board.sh imx95 tally" &&
          rows=$(hs "$out" | grep -c "^=== r[0-9]* (") && [ "$rows" = "$(grep -c . "$S/imx95-tree.txt")" ] &&
          hs "$out" | awk '"'"'
              /^=== r[0-9]+ \(/ { row = $2; st[row] = 0; next }
              row == "" { next }
              /fw_setenv -s \/dev\/stdin/ && st[row] == 0 { st[row] = 1 }
              /sync; systemctl reboot/ && st[row] == 1 { st[row] = 2 }
              /read the console file <BOARD_UART>/ && st[row] == 2 { st[row] = 3 }
              /fw_printenv -n yako_once   # disarm/ && st[row] == 3 { st[row] = 4 }
              /-- read   # stdin: tools\/imx95_bbm_record.sh/ && st[row] == 4 { st[row] = 5 }
              /rm -f \/var\/yakogl\/once-.*# disarm/ && st[row] == 5 { st[row] = 6 }
              END { n = 0; for (r in st) { n++; if (st[r] != 6) exit 1 } exit (n == 0) }'"'"''
out=$(BOARD_CONSOLE_LOG=$CF BOARD_BOOT=uboot-mmc dry imx95 disarm 2>&1)
rc=$?
check "imx95 uboot-mmc disarm, BOARD_CONSOLE_LOG: rc 0, the run's own once-*.bin removed and yako_once cleared, without sudo" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -qF "DRY board\$ rm -f /var/yakogl/once-*.bin" && hs "$out" | grep -qxF "DRY board\$ fw_setenv yako_once" &&
          ! hs "$out" | grep -q "sudo"'
out=$(BOARD_CONSOLE_LOG=$CF BOARD_BOOT=uboot-mmc dry imx95 status 2>&1)
rc=$?
check "imx95 uboot-mmc status, BOARD_CONSOLE_LOG: rc 0, the hook's env read (no sudo), the stage directory, the BBM record" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "^DRY board\$ fw_printenv bootcmd .*yako_hook.*yako_once" && hs "$out" | grep -q "ls -l /var/yakogl" &&
          hs "$out" | grep -qF "sh -s -- read   # stdin: tools/imx95_bbm_record.sh" && ! hs "$out" | grep -q "sudo"'
for verb in install uninstall nodefault; do
    out=$(BOARD_CONSOLE_LOG=$CF BOARD_BOOT=uboot-mmc dry imx95 "$verb" 2>&1)
    rc=$?
    check "imx95 uboot-mmc $verb, BOARD_CONSOLE_LOG: rc 2, refused (no bootcmd or default is written)" \
        eval '[ "$rc" = 2 ] && hs "$out" | grep -q "refused with BOARD_BOOT=uboot-mmc" && ! hs "$out" | grep -q "^DRY"'
done
out=$(BOARD_CONSOLE_LOG=$CF BOARD_BOOT=uboot-mmc dry imx95 default "$S/img/imx95.bin" 3 2>&1)
rc=$?
check "imx95 uboot-mmc default, BOARD_CONSOLE_LOG: rc 2, refused" eval '[ "$rc" = 2 ] && hs "$out" | grep -q "refused with BOARD_BOOT=uboot-mmc" && ! hs "$out" | grep -q "^DRY"'
check "imx95 uboot-mmc, BOARD_CONSOLE_LOG: the console file was never made or written by a dry run" [ ! -e "$CF" ]
# the verdict of the console-file route, from its files: the scan of console.raw
# (the hook's lines), the record from the console's yk-record line, a probe's
# failed load, a one-shot left armed (rc 6)
mkhook() { # mkhook DIR PROBE RC_CYCLE LINE...: a run directory of the route
    mkdir -p "$1"
    printf 'board=imx95\nboot=uboot-mmc\nname=%s\nprobe=%s\nroute=env\nconsole_capture=file\nt_reboot=1700000001\nt_back=1700000100\nup=60\nback=1\n' \
        "$(basename "$1")" "$2" > "$1/meta.txt"
    [ -z "$3" ] || echo "rc_cycle=$3" >> "$1/meta.txt"
    d=$1
    shift 3
    printf '%s\r\n' "$@" > "$d/console.raw"
    printf '11:00:00 %s\n' "$@" > "$d/console.txt"
}
H95A='U-Boot SPL 2024.04-7.8.0+git.b7c747d8c084 (Jan 01 2025 - 00:00:00 +0000)'
H95B='U-Boot 2024.04-7.8.0+git.b7c747d8c084 (Jan 01 2025 - 00:00:00 +0000)'
H95K='Starting kernel ...'
mkhook "$S/imx95hook/gl_test" 0 '' 'reboot: Restarting system' "$H95A" "$H95B" 'yakogl-netboot: once=gl_test-0123456789abcdef-1' \
    'yakogl-netboot: cleared' 'yakogl-netboot: go 0xd0000000' 'verdin_imx95: WDOG3 armed: CS 0x00002900' '*** Booting Zephyr OS build v4.0 ***' \
    'gl_test: all: 0 of 50 cases failed (50 passed; 0 timed out)' 'yk-record: 594b0201 00000001 00000000 00000000' \
    'verdin_imx95: board: run over: PSCI SYSTEM_RESET at 46123 ms' "$H95A" "$H95B" "$H95K"
out=$("$B" imx95 tally "$S/imx95hook/gl_test" 2>&1)
rc=$?
check "imx95 uboot-mmc console-file replay: the hook's cycle reads done, the record the console's yk-record line, rc 0" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:APP .*record=594b0201,00000001,00000000,00000000"'
mkhook "$S/imx95hook/probe" 1 '' "$H95A" "$H95B" 'yakogl-netboot: once=probe-none-1' 'yakogl-netboot: cleared' \
    '** File not found /var/yakogl/once-probe-none-1.bin **' 'yakogl-netboot: mmc load failed, booting Linux' "$H95K"
out=$("$B" imx95 tally "$S/imx95hook/probe" 2>&1)
rc=$?
check "imx95 uboot-mmc console-file replay: a probe's failed load and Linux back read probe_ok, rc 0" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "rc=0 verdict=probe_ok "'
mkhook "$S/imx95hook/left" 0 6 "$H95A" "$H95B" "$H95K"
out=$("$B" imx95 tally "$S/imx95hook/left" 2>&1)
rc=$?
check "imx95 uboot-mmc console-file replay: the hook never fired and yako_once was left (disarmed): rc 6, no_prompt" \
    eval '[ "$rc" = 6 ] && hs "$out" | grep -q "rc=6 verdict=no_prompt boot=uboot-mmc row boot_verdict=no_prompt"'
mkhook "$S/imx95hook/silent" 0 ''
: > "$S/imx95hook/silent/console.raw"
: > "$S/imx95hook/silent/console.txt"
out=$("$B" imx95 tally "$S/imx95hook/silent" 2>&1)
rc=$?
check "imx95 uboot-mmc console-file replay: a console file that stayed silent reads not_started (rc 4), never done" \
    eval '[ "$rc" = 4 ] && hs "$out" | grep -q "verdict=not_started boot=uboot-mmc row boot_verdict=not_started"'
for verb in install uninstall disarm; do
    out=$(BOARD_BOOT=uboot-tftp dry imx95 "$verb" 2>&1)
    check "imx95 uboot-tftp $verb: still rc 0 (the hook route)" [ $? = 0 ]
done
out=$(SEL=0x8003 dry imx95 run "$S/img/imx95.bin" "$S/logs" 2>&1)
rc=$?
check "imx95 run with SEL: rc 2 (the image reads no selector), nothing written, no reboot" \
    eval '[ "$rc" = 2 ] && hs "$out" | grep -q "reads no selector" && ! hs "$out" | grep -q "fw_setenv\|systemctl reboot"'
out=$(dry imx95 run "$S/img/imx95-huge.bin" "$S/logs" 2>&1)
rc=$?
check "imx95 run of an image past 0xd0000000 + 512 MiB (zephyr,sram): rc 3, refused before the board" \
    eval '[ "$rc" = 3 ] && hs "$out" | grep -q "does not fit 0xd0000000..0xf0000000" && ! hs "$out" | grep -q "^DRY board"'
out=$(BOARD_BOOT=uboot-mmc dry imx95 run "$S/img/imx95.bin" "$S/logs" 2>&1)
check "imx95 uboot-mmc run: root logs in on the board's Linux (no sudo): no 'sudo' in any command, the stage made and removed as root" \
    eval '! hs "$out" | grep -q "sudo" && hs "$out" | grep -qF "mkdir -p /var/yakogl" && hs "$out" | grep -q "rm -f /var/yakogl/once-"'
out=$(dry imx95 run "$S/img/imx8mp.bin" "$S/logs" 2>&1)
rc=$?
check "imx95 run of an image without WDOG3's armed line: rc 3, REFUSED naming WDOG3" \
    eval '[ "$rc" = 3 ] && hs "$out" | grep -q "REFUSED: .*verdin_imx95: WDOG3 armed.*WDOG3"'
out=$(BOARD_BOOT=kexec-dev dry imx95 status 2>&1)
rc=$?
check "imx95 has no kexec-dev: rc 2" [ "$rc" = 2 ]
out=$(BOARD_BOOT=uboot-mmc dry imx95 status 2>&1)
rc=$?
check "imx95 uboot-mmc status: rc 0, the staging directory on /dev/mmcblk0p2's mount, then the raw interface and the BBM record; no env read (no hook)" \
    eval '[ "$rc" = 0 ] && ! hs "$out" | grep -q "fw_printenv" && hs "$out" | grep -q "ls -l /var/yakogl" &&
          hs "$out" | grep -qF "sh -s -- probe   # stdin: tools/imx95_bbm_record.sh" &&
          hs "$out" | grep -qF "sh -s -- read   # stdin: tools/imx95_bbm_record.sh"'
out=$(BOARD_BOOT=uboot-tftp dry imx95 status 2>&1)
check "imx95 uboot-tftp status: the hook (fw_printenv), then the BBM record" \
    eval 'hs "$out" | grep -q "fw_printenv" && hs "$out" | grep -qF "sh -s -- read   # stdin: tools/imx95_bbm_record.sh"'
out=$(BOARD_BOOT=uboot-tftp dry imx95 install 2>&1)
check "imx95 uboot-tftp install: yako_addr 0xd0000000, the hook's ext4load from mmc 0:2 (the root, /dev/mmcblk0p2), go at the load address with the caches off" \
    eval 'hs "$out" | grep -q "^    yako_addr=0xd0000000$" &&
          hs "$out" | grep -qF "yako_mmc=if ext4load mmc 0:2 \${yako_addr} \${yako_file}; then echo yakogl-netboot: go \${yako_addr}; dcache off; icache off; go \${yako_addr}; fi"'
check "imx95 runs: nothing written on the host, no stub ran" eval '[ ! -e "$S/logs" ] && untouched'
# the window is the board's DTS's zephyr,sram (the dram node): a window changed
# there alone would leave board.sh refusing an image that fits, or passing one
# that runs past what the image links
reg=$(awk '/^\tdram: memory@/ { n = 1 } n && /reg = / { print; exit }' "$REPO/driver/boards/toradex/verdin_imx95/verdin_imx95_mimx9596_a55.dts" |
    sed -n 's/^\t\treg = <\(0x[0-9a-f]*\) DT_SIZE_M(\([0-9]*\))>;$/\1 \2/p')
win=$(awk '/^hook_imx95_facts\(\) \{/ { n = 1 } n && /YAKO_ADDR=0x[0-9a-f]+; LOAD_END=0x[0-9a-f]+$/ { print $1, $2; exit }' "$B" "$HERE"/board/*.sh)
check "imx95: board.sh's YAKO_ADDR and LOAD_END ('$win') are the DTS's dram reg ('$reg')" \
    eval '[ -n "$reg" ] && [ "$win" = "YAKO_ADDR=$(printf "0x%08x" "${reg% *}"); LOAD_END=$(printf "0x%08x" $(( ${reg% *} + (${reg#* } << 20) )))" ]'

check "no stub ran in any dry run (no board, TFTP root or bridge touched)" untouched

part_end
