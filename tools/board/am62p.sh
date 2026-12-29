# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# tools/board/am62p.sh - the Toradex Verdin AM62P (PowerVR BXS-4-64), for
# tools/board.sh: its facts (hook_am62p_facts) and its own steps and
# functions. SOURCE it: board.sh sources every tools/board/*.sh after the
# arguments; at the top level it only defines functions and sets its own
# variables.

# hook_am62p_facts: what differs on this board from board.sh's defaults
hook_am62p_facts() {
    BOOTS="uboot-tftp uboot-mmc kexec-dev"
    # the eMMC's first user-area partition (Torizon's ext4 root): U-Boot's
    # "mmc 0:1" (the stock bootcmd loads from it with ext4load), Linux's mmcblk0p1
    NB_MMC=0:1; MMC_PART=/dev/mmcblk0p1
    # the A53 board DTS: the image's link address up to the GPU carve-out (344 MiB)
    YAKO_ADDR=0x82000000; LOAD_END=0x97800000
    MARKER='rti_arm: armed'              # driver/zephyr/lib/board/am62p/rti_arm.c:235
    NB_WATCHDOG="the RTI"
    # no GPU_DEV: /dev/pvrgpu went with pvrgpu.ko (driver/tools/pvrlab/README.md),
    # so a holder check could never find one
    # RESET_RE stays empty: the PowerVR recovery lines are not one per recovery,
    # so pvr_resets reads the count from them (driver/rust/src/gpu/pvr/render.rs)
    # the gl_test sample's own end, "gl_test: OK|FAILED (rc=N)", ends a
    # single-case run too (it prints no "all:" line)
    # the two feeders' ends: the inherited feeder's and rti_arm's
    END_RE_DEFAULT='^deqp: summary|ZEPHYR FATAL ERROR|RTI feeder lifetime over|rti_arm: feeding bound of|^gl_test: all: |^gl_test: (OK|FAILED) \(rc='
    LEGACY_RE='^(deqp: summary: |gl_test: all: )'
    BOARD_UART=${BOARD_UART:-${UART_ADDR:-}}
    # BOARD_CONSOLE_LOG: the console file mode (BOARD_UART=file:<path>), as
    # the pi5's; it wins over BOARD_UART ("The am62p console file" in tools/board.sh's header)
    if [ -n "${BOARD_CONSOLE_LOG:-}" ]; then BOARD_UART="file:$BOARD_CONSOLE_LOG"; fi
    TREE_RETRIES_DEFAULT=0
}

# am62p_file_capture SRC FILE: the am62p's capture in the file mode (run_uboot
# step 5, in place of the bridge's): tools/am62p_netboot_uart.py follow
# writes the console file's bytes from its size now on into console.raw and
# console.ts in capture's format, so the phase scan, its --back wait and the
# resets count read them unchanged; CAP its PID, stopped by stop_cap (it reads
# the file once more then). SRC and FILE: the staged TFTP copy to remove when
# it cannot start (an eMMC copy is uboot_on_exit's).
am62p_file_capture() {
    local f
    f=$(uart_file)
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ python3 tools/am62p_netboot_uart.py follow $(uart_shown) <rundir>/console.raw <rundir>/console.ts --from <the file's size now> &   # no bridge is opened: the caller appends the console MCP's serial_read replies through tools/console_unescape.py"
        return 0
    fi
    CF_OFF=$(stat -c %s "$f" 2>/dev/null) || { [ "$1" = net ] && rm -f "$NETBOOT_TFTP_ROOT/$2"; die "BOARD_UART=file: cannot read the console file <BOARD_UART> (no reboot)"; }
    : > "$RD/console.raw"
    : > "$RD/console.ts"
    meta console_capture file
    meta console_file_start "$(date '+%F %T') offset $CF_OFF"
    meta console "console file (BOARD_UART=file:, the leased console's serial_read replies appended by the caller through tools/console_unescape.py), read from byte $CF_OFF by tools/am62p_netboot_uart.py follow: console.raw, console.ts stamped when it read them; console.txt derived"
    if [ -n "${BOARD_CONSOLE_LOG:-}" ]; then
        meta console_via "the farm's console connection (BOARD_CONSOLE_LOG, filled from the leased console's MCP)"
    fi
    python3 -I "$HERE/am62p_netboot_uart.py" follow "$f" "$RD/console.raw" "$RD/console.ts" --from "$CF_OFF" &
    CAP=$!
    sleep 1
    if ! kill -0 "$CAP" 2>/dev/null; then
        CAP=
        [ "$1" = net ] && rm -f "$NETBOOT_TFTP_ROOT/$2"
        die "tools/am62p_netboot_uart.py follow ended at once (the console file <BOARD_UART>)"
    fi
}

kexec_am62p() {
    local t0 rcc=""
    # 5. the capture (bridge_capture: 'busy' retried)
    bridge_capture || die "serial bridge BOARD_UART busy or unreachable after 12 tries"
    if [ "$DRY" != 1 ]; then
        trap 'stop_cap; lease_release; rm -rf "$TMP"; [ -n "${BOARD_LOCK_WATCHDOG:-}" ] && kill "$BOARD_LOCK_WATCHDOG" 2>/dev/null' EXIT
    fi
    # 4.+6. kexec_run.sh copies the image and the loader, releases the GPU
    #    modules, checks the RTI watchdog and jumps; it exits 0 once the jump is
    #    issued and non-zero when anything before it failed
    t0=$(date +%s)
    meta t_reboot "$t0"
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ BOARD_HOST=\$BOARD_HOST sh driver/tools/kexec-zephyr/kexec_run.sh $IMG > <rundir>/kexec.log"
        echo "DRY host\$ wait for the end line ($END_RE) or a result yk-record: line, <= $RUN_BOUND s; then ssh, <= $RETURN_BOUND s more"
        exit 0
    fi
    if ! BOARD_HOST=$BOARD_HOST sh "$REPO/driver/tools/kexec-zephyr/kexec_run.sh" "$IMG" > "$RD/kexec.log" 2>&1; then
        stop_cap
        meta jump failed
        console_from_ts
        finish
    fi
    meta jump ok
    # 7. the end (or the RTI feeder's lifetime over: no summary can follow), then Linux
    while [ $(($(date +%s) - t0)) -lt "$RUN_BOUND" ]; do
        console_from_ts
        if end_seen "$RD/console.txt"; then break; fi
        sleep 10
    done
    until timeout 6 ssh -o ConnectTimeout=4 -o BatchMode=yes "$BOARD_HOST" true 2>/dev/null; do
        sleep 5
        if [ $(($(date +%s) - t0)) -gt $((RUN_BOUND + RETURN_BOUND)) ]; then rcc=5; break; fi
    done
    meta t_back "$(date +%s)"
    if [ -n "$rcc" ]; then meta rc_cycle "$rcc"; else meta back 1; fi
    stop_cap
    console_from_ts
    finish
}
