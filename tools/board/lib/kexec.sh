# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# tools/board/lib/kexec.sh - the kexec-dev backend: development runs, never
# rows. A part of tools/board.sh, sourced at its place there: its top-level
# lines run at that point of board.sh, with board.sh's variables and
# functions.

# ---- kexec-dev (am62p, imx8mp, x2): development runs, never rows ------------------
run_kexec() {
    RUN_BOUND=${RUN_BOUND:-1500}; RETURN_BOUND=${RETURN_BOUND:-600}
    if [ "$BOARD" = am62p ]; then
        HOLD_MAX=${HOLD_MAX:-$((RUN_BOUND + RETURN_BOUND + 300))}
        if [ "$DRY" = 1 ]; then BOARD_UART=${BOARD_UART:-BRIDGE:PORT}; fi
        : "${BOARD_UART:?set BOARD_UART (or UART_ADDR)=host:port of the serial bridge}"
        uart_is_file && die "BOARD_UART=file: (the console file mode) is the U-Boot routes' (BOARD_BOOT=uboot-mmc or uboot-tftp); kexec-dev captures through the bridge" 2
        # kexec_run.sh copies this loader to the board; it is built per checkout
        # (driver/tools/kexec-zephyr/README.md) and never committed.
        [ "$DRY" = 1 ] || [ -x "$REPO/driver/tools/kexec-zephyr/kexec_zephyr" ] ||
            die "no loader $REPO/driver/tools/kexec-zephyr/kexec_zephyr (build it: driver/tools/kexec-zephyr/README.md)"
        take_lock
        common_prechecks
        kexec_am62p
    elif [ "$BOARD" = x2 ]; then
        HOLD_MAX=${HOLD_MAX:-$((1500 + 600 + 300))}
        local t
        # the loader and the record tool are copied by each run; they are built
        # per checkout (driver/tools/kexec-zephyr/README.md) and never committed
        for t in kexec_zephyr snvs_lpgpr; do
            [ "$DRY" = 1 ] || [ -x "$X2_TOOLS/$t" ] ||
                die "no $X2_TOOLS/$t (build it: driver/tools/kexec-zephyr/README.md)"
        done
        # X2_STOP_CONTAINERS: X2_STOP_APPS under the picture sessions' name
        if [ -n "${X2_STOP_CONTAINERS:-}" ]; then
            [ -z "${X2_STOP_APPS:-}" ] || [ "$X2_STOP_APPS" = "$X2_STOP_CONTAINERS" ] ||
                die "X2_STOP_CONTAINERS='$X2_STOP_CONTAINERS' and X2_STOP_APPS='$X2_STOP_APPS' differ: set one" 2
            case $X2_STOP_CONTAINERS in
            0 | 1) X2_STOP_APPS=$X2_STOP_CONTAINERS ;;
            *) die "X2_STOP_CONTAINERS='$X2_STOP_CONTAINERS': 1 (the running containers stopped for this run, each UNDO line printed first) or 0 (a running container refuses the run)" 2 ;;
            esac
        fi
        case ${X2_STOP_APPS:-0} in
        0 | 1) ;;
        *) die "X2_STOP_APPS='$X2_STOP_APPS': 1 (the running containers stopped for this run, each undo printed first) or 0 (a running container refuses the run)" 2 ;;
        esac
        case ${X2_KEEP_KEY:-0} in
        0 | 1) ;;
        *) die "X2_KEEP_KEY='$X2_KEEP_KEY': 1 (the lease key persisted for the reset, the persisted copy put back after the return) or 0 (nothing persisted)" 2 ;;
        esac
        # the console is opt-in (BOARD_UART): probed before the board is touched
        UCAP=0
        if [ "$VERB" != stage ]; then x2_console_prepare; fi
        take_lock
        common_prechecks
        kexec_x2
    elif [ "$BOARD" = nanopc-t6 ]; then
        # The board lease only: the runner takes the board lock (board_lock.sh)
        # itself, and would refuse one taken here. Its rule, that a jump never
        # waits onto a later session, holds for the lease too (LOCK_WAIT 0:
        # refused at once), and the lease outlives the runner's own hold (the
        # image's lifetime + its watchdog period + 600 s).
        LOCK_WAIT=${LOCK_WAIT:-0}
        HOLD_MAX=${HOLD_MAX:-$(($(t6_lifetime "$IMG") + 1200))}
        lease_take
        bget BHOSTNAME 'uname -n' DRY-HOSTNAME || die "cannot read the board's host name"
        kexec_t6
    else
        # 1500 s for the board to come back, 600 s of settling, the rest
        HOLD_MAX=${HOLD_MAX:-$((1500 + 600 + 300))}
        take_lock
        common_prechecks
        kexec_imx8mp
    fi
}

# kexec_wait_back T0: after a crash-route jump at T0, Linux again: ping lost,
# ping back, ssh back (cap 1500 s: the image's watchdog cap is 600 s). Sets
# KW_LOST, KW_PB and KW_SB, seconds after T0 (empty: it never happened), and
# writes the run's lost and timeline facts.
kexec_wait_back() {
    local t0=$1 t ip=${BOARD_HOST#*@} bid noping= wmax=1500 plim=10 tries=0 tmax= pkill=()
    # x2: the limits come from the environment (X2_WAIT_BACK_MAX, X2_PROBE_TIMEOUT),
    # the tries are counted too (X2_WAIT_BACK_TRIES), and a probe that ignores
    # TERM is killed 5 s later
    if [ "$BOARD" = x2 ]; then wmax=${X2_WAIT_BACK_MAX:-1500}; plim=${X2_PROBE_TIMEOUT:-10}; tmax=${X2_WAIT_BACK_TRIES:-1000}; pkill=(-k 5); fi
    KW_LOST=; KW_PB=; KW_SB=
    while :; do
        t=$(($(date +%s) - t0))
        if [ "$t" -gt "$wmax" ]; then break; fi
        if [ -n "$tmax" ]; then
            [ "$tries" -lt "$tmax" ] || break
            tries=$((tries + 1))
        fi
        if ping -c1 -W1 "$ip" > /dev/null 2>&1; then
            [ -n "$KW_LOST" ] && [ -z "$KW_PB" ] && KW_PB=$t
            if [ -n "$KW_PB" ] && timeout "${pkill[@]}" "$plim" ssh -o BatchMode=yes -o ConnectTimeout=5 "$BOARD_HOST" true < /dev/null 2>/dev/null; then
                KW_SB=$t
                break
            fi
        else
            [ -z "$KW_LOST" ] && KW_LOST=$t
            # x2: a task machine that reaches the board through a forwarded
            # ssh port cannot ping it; while no ping came back, a boot_id
            # other than the one read before the jump (BOOT0) over ssh is the
            # return: "ping n/a" in the timeline, unless a ping now answers too
            if [ "$BOARD" = x2 ] && [ -z "$KW_PB" ]; then
                bid=$(timeout "${pkill[@]}" "$plim" ssh "${SSH_OPTS[@]}" -o ConnectTimeout=5 "$BOARD_HOST" 'cat /proc/sys/kernel/random/boot_id' < /dev/null 2>/dev/null) || bid=
                if [ -n "$bid" ] && [ "$bid" != "$BOOT0" ]; then
                    KW_SB=$t
                    if ping -c1 -W1 "$ip" > /dev/null 2>&1; then KW_PB=$t; else noping=1; fi
                    break
                fi
            fi
        fi
        sleep 2
    done
    meta lost "$KW_LOST"
    if [ -n "$noping" ]; then
        meta timeline "jump 0s, ping n/a (no reply; a new boot_id over ssh is the return), ssh back ${KW_SB}s, route --crash"
        return 0
    fi
    meta timeline "jump 0s, ping lost ${KW_LOST:-?}s, ping back ${KW_PB:-?}s, ssh back ${KW_SB:-?}s, route --crash"
}
