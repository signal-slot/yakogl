# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# tools/board/lib/tryboot.sh - the tryboot backend (pi4, reterminal, pi5): the
# firmware boots the image once from the SD card; and the Pi's default and
# nodefault. A part of tools/board.sh, sourced at its place there: its
# top-level lines run at that point of board.sh, with board.sh's variables and
# functions.

# ---- tryboot (pi4) ----------------------------------------------------------------
pi4_uart_free() {
    local uart p f holders= rc try
    if uart_is_bridge; then
        # no device on this host: the bridge must accept a connection and not
        # answer "busy" (the capture retries "busy" later; this refuses early)
        if [ "$DRY" = 1 ]; then
            echo "DRY host\$ python3 tools/$(uart_is_rfc2217 && echo uart_rfc2217.py || echo am62p_netboot_uart.py) probe $(uart_shown)   # the bridge must accept and not be busy"
            return 0
        fi
        # rc 4/5: an earlier client may still hold the relay, so retry a few times;
        # rc 3 is a wrong route to the relay and retrying will not help
        uart_cli_set
        for try in 1 2 3 4 5; do
            rc=0
            if [ "$BOARD" = pi5 ] || [ "$BOARD" = reterminal ] || uart_is_rfc2217; then
                "${UART_CLI[@]}" probe "$BOARD_UART" "${UART_TAIL[@]}" 2> >(scrub >&2) || rc=$?
            else
                "${UART_CLI[@]}" probe "$BOARD_UART" || rc=$?
            fi
            [ "$rc" = 0 ] && return 0
            if [ "$rc" = 4 ] || [ "$rc" = 5 ]; then
                [ "$try" -lt 5 ] && sleep 3
            else
                break
            fi
        done
        case $rc in
        3) die "BOARD_UART bridge refused or unreachable (wrong route to the relay; retrying will not help)" ;;
        4) die "BOARD_UART bridge is busy (another client holds it) after $try tries$({ [ "$BOARD" = pi5 ] || [ "$BOARD" = reterminal ]; } && echo ". A leased console's MCP holds the bridge: run with BOARD_UART=file:<path> and append the MCP's serial_read replies to that file through tools/console_unescape.py --json (the procedure: 'The pi5 console file' in tools/board.sh's header)")" ;;
        5) die "BOARD_UART bridge accepted and closed at once, after $try tries" ;;
        *) die "BOARD_UART bridge probe failed (rc $rc)" ;;
        esac
    fi
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ scan every /proc/<pid>/fd for $(uart_shown) (nobody may hold it)"
        return 0
    fi
    [ -c "$BOARD_UART" ] || die "BOARD_UART is not a character device"
    uart=$(readlink -f "$BOARD_UART")
    UART_REAL=$uart
    # Who holds the UART: every fd of every process, resolved, compared exactly.
    for p in /proc/[0-9]*; do
        for f in "$p"/fd/*; do
            [ "$(readlink "$f" 2>/dev/null)" = "$uart" ] &&
                holders+=" ${p#/proc/}($(tr '\0' ' ' < "$p/cmdline" 2>/dev/null | cut -c1-60))"
        done
    done
    [ -z "$holders" ] || die "$uart is held by:$holders"
}

pi4_prechecks() {
    local avail
    pi4_timings_check
    if uart_is_file; then console_file_check; else pi4_uart_free; fi
    bget avail 'df -B1 --output=avail /boot/firmware | tail -1' 999999999999 || die "df on the board failed"
    avail=${avail// /}
    [[ $avail =~ ^[0-9]+$ ]] || die "cannot read the free space of /boot/firmware ('$avail')"
    # a full boot partition once left the board at the firmware splash, with no watchdog
    [ "$avail" -ge $((2 * IMG_SIZE)) ] || die "/boot/firmware has $avail bytes free, less than twice the image ($IMG_SIZE)"
    meta boot_firmware_free "$avail"
    # reterminal: its BOOT_ORDER (0xf15) tries USB before the eMMC, so a
    # bootable USB disk would win the tryboot and Linux's eMMC would not come
    # back by itself (docs/notes/reterminal-cm4.md): no USB disk may be attached
    if [ "$BOARD" = reterminal ]; then
        local usb
        bget usb 'lsblk -dnro TRAN 2>/dev/null | grep -cx usb; true' 0 || die "cannot read the board's block devices (lsblk)"
        usb=${usb// /}
        [[ $usb =~ ^[0-9]+$ ]] || die "cannot read the board's USB disks ('$usb')"
        [ "$usb" = 0 ] || die "a USB disk is attached ($usb, lsblk TRAN usb): the CM4's boot order tries USB before the eMMC, so the tryboot could boot it and Linux would not come back; detach it first"
    fi
    if [ "$DRY" = 1 ]; then
        b "test ! -e /boot/firmware/$STAGED   # a leftover of a run that did not clean up refuses"
        b "test ! -e $TRY_BAK   # a leftover backup of the stock tryboot.txt refuses"
        b "test ! -e /boot/firmware/config-linux.txt   # a permanent default refuses"
    else
        b "test ! -e /boot/firmware/$STAGED" || die "/boot/firmware/$STAGED exists (a run that did not clean up): look at it first"
        # the stock tryboot.txt of a run that did not put it back: which of the
        # two files is the stock one, only a person may say
        b "test ! -e $TRY_BAK" ||
            die "$TRY_BAK exists (a run that did not put the stock tryboot.txt back): compare it with tryboot.txt, put the stock one back by hand and remove the backup first"
        # after a tryboot the firmware boots config.txt: with a default set, that is not Linux
        b "test ! -e /boot/firmware/config-linux.txt" ||
            die "a permanent default is set (/boot/firmware/config-linux.txt exists): the board would not come back to Linux ('nodefault')"
    fi
}

# pi4_config KERNEL: the configuration that boots KERNEL, the same lines for a
# tryboot (tryboot.txt) and for the permanent default (config.txt)
pi4_config() {
    rpi_boot_config "$BOARD" "$1" "$BOARD_HDMI_TIMINGS"
}

# pi4_timings_check: BOARD_HDMI_TIMINGS goes into tryboot.txt / config.txt as it
# is, and the firmware stops before the kernel on a value it cannot parse (#905:
# "1920x720" left the board at the firmware for 15 h; the firmware logs nothing).
# The panel's hdmi_timings line has 17 integers (tools/cts/README.md, section 6).
# Refuse before any board command, so nothing is staged and no lease is taken.
pi4_timings_check() {
    [ -z "$BOARD_HDMI_TIMINGS" ] && return 0
    [[ $BOARD_HDMI_TIMINGS =~ ^[0-9]+(\ [0-9]+){16}$ ]] ||
        die "BOARD_HDMI_TIMINGS is '$BOARD_HDMI_TIMINGS': hdmi_timings takes 17 integers (h_active h_sync_pol h_front h_sync h_back v_active v_sync_pol v_front v_sync v_back v_off_a v_off_b pixel_rep frame_rate interlaced pixel_freq aspect; tools/cts/README.md section 6). A value the firmware cannot read leaves the board at the firmware splash (#905). Nothing was staged."
}

# The stock tryboot.txt comes back byte for byte: copied on the board to
# TRY_BAK before the run writes its own (pi4_try_backup), copied back with
# cp -p and compared with cmp before the backup goes (pi4_undo), and its
# sha256 read again after the run (pi4_try_check). A capture with $(...) and a
# put-back through a here-string changed a file without a final newline, or
# with several.
TRY_BAK=/boot/firmware/tryboot.txt.yk-orig
TRY_SHA=
TRY_DRY_SHA=0000000000000000000000000000000000000000000000000000000000000000

pi4_undo() {
    b "sudo rm -f /boot/firmware/$STAGED"
    # pi5: a card with no tryboot.txt before the run gets none after it (the
    # put-back below would leave an empty file the board never had; seen on
    # the Pi 5's stock card, 2026-11-19, and the Pi 4's, pi4-gm5).
    if [ "${TRY_HAD:-1}" = 0 ]; then
        b 'sudo rm -f /boot/firmware/tryboot.txt && sync'
        return
    fi
    # the backup goes only once the put-back compares equal to it; a backup
    # left behind refuses the next run (pi4_prechecks)
    b "sudo cp -p $TRY_BAK /boot/firmware/tryboot.txt && sync && sudo cmp -s $TRY_BAK /boot/firmware/tryboot.txt && sudo rm -f $TRY_BAK && sync" && return 0
    note "warning: the stock tryboot.txt was NOT put back from $TRY_BAK; by hand: sudo cp -p $TRY_BAK /boot/firmware/tryboot.txt && sudo cmp $TRY_BAK /boot/firmware/tryboot.txt && sudo rm -f $TRY_BAK" >&2
    return 1
}

# pi4_try_backup: before the run changes anything, the undo printed, then the
# stock tryboot.txt copied to TRY_BAK (cp -p) and the copy read back by its
# sha256 (TRY_SHA: the sha256sum line of tryboot.txt). A card without one
# (TRY_HAD=0) gets none back, as before.
pi4_try_backup() {
    local got
    TRY_SHA=
    if [ "${TRY_HAD:-1}" = 0 ]; then
        note "UNDO, from Linux (if the run stops before its clean-up): sudo rm -f /boot/firmware/$STAGED /boot/firmware/tryboot.txt"
        return 0
    fi
    note "UNDO, from Linux (if the run stops before its clean-up): sudo cp -p $TRY_BAK /boot/firmware/tryboot.txt && sudo cmp $TRY_BAK /boot/firmware/tryboot.txt && sudo rm -f $TRY_BAK /boot/firmware/$STAGED"
    bget TRY_SHA 'sudo sha256sum /boot/firmware/tryboot.txt' "$TRY_DRY_SHA  /boot/firmware/tryboot.txt" ||
        die "cannot read /boot/firmware/tryboot.txt (the run backs up the stock one first; nothing changed)"
    [[ $TRY_SHA =~ ^[0-9a-f]{64}\ \ /boot/firmware/tryboot.txt$ ]] ||
        die "sha256sum of /boot/firmware/tryboot.txt reads '$TRY_SHA' (nothing changed)"
    b "sudo cp -p /boot/firmware/tryboot.txt $TRY_BAK && sync" ||
        { b "sudo rm -f $TRY_BAK"; die "backing up tryboot.txt to $TRY_BAK failed (removed; nothing changed)"; }
    bget got "sudo sha256sum $TRY_BAK" "$TRY_DRY_SHA  $TRY_BAK"
    [ "${got%% *}" = "${TRY_SHA%% *}" ] ||
        { b "sudo rm -f $TRY_BAK"; die "the backup $TRY_BAK reads back as '${got%% *}', not ${TRY_SHA%% *} (removed; nothing changed)"; }
}

# pi4_try_check: after the clean-up, 0 when it read back as it should: neither
# the image nor the backup left, and tryboot.txt's sha256 as before the run
# (or no tryboot.txt, when the card had none)
pi4_try_check() {
    local left
    if [ "${TRY_HAD:-1}" = 0 ]; then
        # no tryboot.txt before: none after, so neither file may be listed
        left=$(b "ls /boot/firmware/$STAGED /boot/firmware/tryboot.txt 2>/dev/null")
        [ -z "$left" ]
    else
        left=$(b "ls /boot/firmware/$STAGED $TRY_BAK 2>/dev/null; sudo sha256sum /boot/firmware/tryboot.txt")
        [ -n "$TRY_SHA" ] && [ "$left" = "$TRY_SHA" ]
    fi
}

pi4_stage() {
    local tmpd got gottry
    TRY_HAD=1
    bget TRY_HAD 'test -e /boot/firmware/tryboot.txt && echo 1 || echo 0' "$TRY_HAD_DRY"
    [ "$TRY_HAD" = 0 ] || TRY_HAD=1
    pi4_try_backup
    TRY="# tools/board.sh: $NAME, one-shot boot (reboot \"0 tryboot\"); config.txt stays the Linux default
$(pi4_config "$STAGED")"
    # A fresh directory: a copy into a fixed /tmp name would write through a
    # symlink someone left there (tools/cts/README.md, "Deploying").
    bget tmpd 'mktemp -d' /tmp/DRY.board
    [[ $tmpd == /tmp/* ]] || { pi4_undo; die "mktemp -d on the board failed"; }
    b "cat > $tmpd/img" < "$IMG" || { b "rm -rf $tmpd"; pi4_undo; die "copy to the board failed"; }
    b "sudo install -m 0755 $tmpd/img /boot/firmware/$STAGED; r=\$?; rm -rf $tmpd; sync; exit \$r" ||
        { pi4_undo; die "install into /boot/firmware failed (removed again)"; }
    # a here-string, not "printf | b": under pipefail a printf whose reader
    # exits first (the dry run's b reads nothing) failed the step at random
    b 'sudo tee /boot/firmware/tryboot.txt >/dev/null && sync' <<<"$TRY" ||
        { pi4_undo; die "writing tryboot.txt failed (previous one put back)"; }
    # the pi5's dry run shows the file it would write (the firmware boots
    # kernel= from it; a line it cannot read leaves the board at the firmware)
    if [ "$DRY" = 1 ] && scrubbed; then sed 's/^/    /' <<<"$TRY" | scrub; fi
    bget got "sha256sum /boot/firmware/$STAGED" "$IMG_SHA  /boot/firmware/$STAGED"
    got=${got%% *}
    [ "$got" = "$IMG_SHA" ] || { pi4_undo; die "staged image reads back as '$got', not $IMG_SHA (removed again; no reboot)"; }
    bget gottry 'cat /boot/firmware/tryboot.txt' "$TRY"
    [ "$gottry" = "$TRY" ] || { pi4_undo; die "tryboot.txt reads back different (previous one put back; no reboot)"; }
    meta staged "/boot/firmware/$STAGED, read back equal"
}

pi4_capture_start() {
    if uart_is_bridge; then
        bridge_capture || { pi4_undo; die "serial bridge BOARD_UART busy or unreachable after 12 tries (staged image removed; no reboot)"; }
        meta console "serial bridge: console.raw, console.ts; console.txt derived"
        return 0
    fi
    act stty -F "$BOARD_UART" 115200 cs8 -cstopb -parenb raw -echo || { pi4_undo; die "stty on BOARD_UART failed"; }
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ read $(uart_shown) line by line into <rundir>/console.txt as 'HH:MM:SS line' &"
        return 0
    fi
    # One reader (two would split the bytes): every line, CRs and NULs dropped,
    # with the time it arrived.
    (
        exec 2>/dev/null
        while IFS= read -r line || [ -n "$line" ]; do
            printf '%(%H:%M:%S)T %s\n' -1 "${line//$'\r'/}"
        done < "$BOARD_UART" > "$RD/console.txt"
    ) &
    CAP=$!
    sleep 1
}

# throttled_record before|after: the Pi 5's supply is weak (USB-PD 3000 mA,
# "Undervoltage detected"), so vcgencmd get_throttled goes into meta.txt with
# every record: a GPU result that looks like a hardware fault is checked
# against it first. A read that fails is recorded as such; it stops nothing.
throttled_record() {
    local thr
    [ "$BOARD" = pi5 ] || return 0
    bget thr 'vcgencmd get_throttled 2>/dev/null' 'throttled=0x0' || thr=
    thr=${thr#throttled=}
    meta "throttled_$1" "${thr:-unreadable}"
}

run_tryboot() {
    local t0 ended=0 back=0 bid
    # pi5: a glmark2 image (its 'glmark2: upstream' line is in the image) runs
    # its scenes for minutes: 720 s to the end, 480 s back, and its score line
    # (glmark2: score N: ...) is an end; every other pi5 image keeps 420/420
    if [ "$BOARD" = pi5 ] && [ -n "${IMG:-}" ] && grep -aqF 'glmark2: upstream' "$IMG" 2>/dev/null; then
        RUN_BOUND_DEFAULT=720; RETURN_BOUND_DEFAULT=480
        [ -n "${BOARD_END_RE:-}" ] || END_RE="${END_RE%)}|glmark2: score [0-9]+: )"
    fi
    local bound=${RUN_BOUND:-$RUN_BOUND_DEFAULT} backs=${RETURN_BOUND:-$RETURN_BOUND_DEFAULT}
    HOLD_MAX=${HOLD_MAX:-$((bound + backs + 300))}
    STAGED="yakogl-$NAME.bin"
    take_lock
    common_prechecks
    pi4_prechecks
    throttled_record before
    pi4_stage
    if uart_is_file; then console_file_start; else pi4_capture_start; fi
    trap 'stop_cap; lease_release; rm -rf "$TMP"; [ -n "${BOARD_LOCK_WATCHDOG:-}" ] && kill "$BOARD_LOCK_WATCHDOG" 2>/dev/null' EXIT
    t0=$(date +%s)
    meta t_reboot "$t0"
    if [ "$DRY" = 1 ]; then b 'sudo reboot "0 tryboot"'; else b 'sudo reboot "0 tryboot"' > /dev/null 2>&1; fi
    if [ "$DRY" = 1 ]; then
        uart_is_bridge && echo "DRY host\$ derive <rundir>/console.txt ('HH:MM:SS line') from <rundir>/console.ts as it grows, and once more after the capture stops"
        uart_is_file && echo "DRY host\$ read the console file's new bytes into <rundir>/console.raw and console.txt every 2 s, and once more after the end (its last line too)"
        echo "DRY host\$ wait for the end line ($END_RE) or a result yk-record: line, <= $bound s; then $TAIL_S s more"
        [ "$BOARD" = pi5 ] && uart_is_file && [ -z "${BOARD_END_RE:-}" ] && echo "DRY host\$ the console file: after a line of $PI5_FILE_EARLY_RE the wait goes on to the image's last line ($PI5_FILE_LAST_RE), within the same $bound s; a timeout is said"
        echo "DRY host\$ stop the reader; wait for a boot_id other than the one read (<= $backs s more)"
        throttled_record after
        pi4_undo
        exit 0
    fi
    note "$NAME: tryboot at $(date +%T), waiting for the record's end (at most $bound s)"
    if [ "$BOARD" = pi5 ] && uart_is_file; then
        # the pi5's console file: to the image's last line, not its first end line
        console_file_wait "$t0" "$bound"
    else
        while [ $(($(date +%s) - t0)) -lt "$bound" ]; do
            uart_is_bridge && console_from_ts
            uart_is_file && console_from_file
            if end_seen "$RD/console.txt"; then ended=1; break; fi
            sleep 2
        done
    fi
    [ "$ended" = 1 ] && sleep "$TAIL_S"
    stop_cap
    uart_is_bridge && console_from_ts
    uart_is_file && console_from_file final
    meta end_seen "$ended"
    meta capture_stopped "$(date '+%F %T'), $(wc -l < "$RD/console.txt") lines"
    while [ $(($(date +%s) - t0)) -lt $((bound + backs)) ]; do
        bid=$(b 'cat /proc/sys/kernel/random/boot_id' 2>/dev/null) || bid=
        if [ -n "$bid" ] && [ "$bid" != "$BOOT0" ]; then back=1; break; fi
        sleep 10
    done
    meta back "$back"
    if [ "$back" = 1 ]; then
        meta t_back "$(date +%s)"
        throttled_record after
        pi4_undo
        if pi4_try_check; then
            meta cleanup "staged image removed, tryboot.txt put back (read back)"
        else
            meta cleanup "did NOT read back as expected"
            note "warning: clean-up did not read back as expected" >&2
        fi
    else
        meta cleanup "not done: Linux not back"
        scrubbed && note "the board did not answer within $((bound + backs)) s of the reboot: it has no remote power or reset, so a person must power-cycle it. Nothing was retried; no other run may take it until the owner says it is back." >&2
    fi
    finish
}

pi4_default() {
    local avail tmpd got cfg
    STAGED=yakogl-default.bin
    pi4_timings_check
    bget avail 'df -B1 --output=avail /boot/firmware | tail -1' 999999999999 || die "df on the board failed"
    avail=${avail// /}
    [[ $avail =~ ^[0-9]+$ ]] || die "cannot read the free space of /boot/firmware ('$avail')"
    [ "$avail" -ge $((2 * IMG_SIZE)) ] || die "/boot/firmware has $avail bytes free, less than twice the image ($IMG_SIZE)"
    if [ "$DRY" = 1 ]; then
        b 'test ! -e /boot/firmware/config-linux.txt   # a default already set refuses'
    else
        b 'test ! -e /boot/firmware/config-linux.txt' || die "a default is already set (/boot/firmware/config-linux.txt exists): 'nodefault' first"
    fi
    bget tmpd 'mktemp -d' /tmp/DRY.board
    [[ $tmpd == /tmp/* ]] || die "mktemp -d on the board failed"
    b "cat > $tmpd/img" < "$IMG" || { b "rm -rf $tmpd"; die "copy to the board failed"; }
    b "sudo install -m 0755 $tmpd/img /boot/firmware/$STAGED; r=\$?; rm -rf $tmpd; sync; exit \$r" ||
        { b "sudo rm -f /boot/firmware/$STAGED"; die "install into /boot/firmware failed (removed again)"; }
    bget got "sha256sum /boot/firmware/$STAGED" "$IMG_SHA  /boot/firmware/$STAGED"
    [ "${got%% *}" = "$IMG_SHA" ] || { b "sudo rm -f /boot/firmware/$STAGED"; die "the copy reads back as '${got%% *}', not $IMG_SHA (removed)"; }
    # Linux's config.txt is kept beside it, byte for byte, before config.txt changes
    b 'sudo cp /boot/firmware/config.txt /boot/firmware/config-linux.txt && sync && cmp /boot/firmware/config.txt /boot/firmware/config-linux.txt' ||
        { b "sudo rm -f /boot/firmware/$STAGED /boot/firmware/config-linux.txt"; die "keeping config.txt as config-linux.txt failed (nothing changed)"; }
    cfg="# tools/board.sh: the permanent default (docs/standalone-boot.md); Linux's is config-linux.txt
$(pi4_config "$STAGED")"
    b 'sudo tee /boot/firmware/config.txt >/dev/null && sync' <<<"$cfg" ||
        { pi4_nodefault; die "writing config.txt failed (Linux's put back)"; }
    bget got 'cat /boot/firmware/config.txt' "$cfg"
    [ "$got" = "$cfg" ] || { pi4_nodefault; die "config.txt reads back different (Linux's put back)"; }
    note "default set: from the next boot on, the firmware boots /boot/firmware/$STAGED, every boot. Nothing was rebooted."
}

pi4_nodefault() {
    if [ "$DRY" = 1 ]; then
        b 'test -e /boot/firmware/config-linux.txt   # no default set: nothing to undo'
    else
        b 'test -e /boot/firmware/config-linux.txt' || { note "no default set (no /boot/firmware/config-linux.txt)"; return 0; }
    fi
    b 'sudo mv /boot/firmware/config-linux.txt /boot/firmware/config.txt && sudo rm -f /boot/firmware/yakogl-default.bin && sync' ||
        die "restoring config.txt failed: look at /boot/firmware by hand" 5
    note "no default: config.txt is Linux's again"
}
