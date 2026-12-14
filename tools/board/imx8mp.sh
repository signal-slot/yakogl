# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# tools/board/imx8mp.sh - the Toradex Verdin iMX8MP (i.MX 8M Plus, GC7000UL),
# for tools/board.sh: its facts (hook_imx8mp_facts) and its own steps and
# functions. SOURCE it: board.sh sources every tools/board/*.sh after the
# arguments; at the top level it only defines functions and sets its own
# variables.

# hook_imx8mp_facts: what differs on this board from board.sh's defaults
hook_imx8mp_facts() {
    BOOTS="uboot-tftp uboot-mmc kexec-dev"
    # the eMMC is U-Boot's mmc 2 (its env's "mmc dev 2 1"; the distro boot
    # finds Torizon on partition 1) and Linux's mmcblk2
    NB_MMC=2:1; MMC_PART=/dev/mmcblk2p1
    # driver/boards/toradex/verdin_imx8mp a53_ddr_section: 256 MiB at 0x60000000
    YAKO_ADDR=0x60000000; LOAD_END=0x70000000
    MARKER='gc_wdog_arm: armed'          # CONFIG_GC_BOARD_WDOG_SELF_ARM
    NB_WATCHDOG=WDOG1
    NV=/sys/bus/nvmem/devices/30370000.snvs:snvs-lpgpr0/nvmem
    REC_SINK=nvmem
    END_RE_DEFAULT=
    LEGACY_RE=
    TREE_RETRIES_DEFAULT=60
}

# imx8mp_kexec_ready STATE...: the readiness words of an i.MX8MP crash-route
# jump, "<systemd> <uptime> <remoteproc0> <kexec_zephyr> <clients> <crash
# window> <kexec_crash_loaded>"; prints nothing and returns 0 when the board is
# ours to use, else prints the reason and returns 1. Each condition is the thing
# a wait used to stand for:
#   - systemd settled: is-system-running answered "running" or "degraded" (the
#     boot finished; "degraded" is a failed unit, recorded, not a refusal).
#     This replaces "uptime >= 180 s": the 2026-10-02 handoff's "uptime >= 3
#     min" named no mechanism, and the U-Boot route already waits on
#     is-system-running and nothing else.
#   - the M7 offline (remoteproc0), as before.
#   - no jump in progress: no kexec_zephyr process and kexec_crash_loaded 0.
#     This replaces "the staged ~/kexec/zephyr.bin is older than 200 s", which
#     also held back our own next run; the board lock (board_lock.sh) already
#     serialises board.sh's runs.
#   - nobody's GL client running, as before.
#   - the crash window present and large enough for the image (kexec_run.sh's
#     refusal).
# The uptime is recorded, not judged.
imx8mp_kexec_ready() {
    local sd=${1:-?} rp=${3:-?} nk=${4:-?} ng=${5:-?} cw=${6:-?} cl=${7:-?}
    case "$sd" in running | degraded) ;; *) echo "systemd is '$sd', not settled (is-system-running)"; return 1 ;; esac
    [ "$rp" = offline ] || { echo "remoteproc0 is $rp"; return 1; }
    { [ "$nk" = 0 ] && [ "$cl" = 0 ]; } || { echo "a jump is in progress (kexec_zephyr $nk, kexec_crash_loaded $cl)"; return 1; }
    [ "$ng" = 0 ] || { echo "something is running (clients $ng)"; return 1; }
    { [[ $cw =~ ^[0-9]+$ ]] && [ "$footprint" -le "$cw" ]; } ||
        { echo "the image needs $footprint bytes and the crash window is '$cw' (kexec_run.sh's refusal)"; return 1; }
    return 0
}

kexec_imx8mp() {
    local st why rsha t0 rec
    # 2. the board is ours to use (imx8mp_kexec_ready); is-system-running
    #    --wait returns when the boot has finished, bounded at 300 s
    bget st 'timeout 300 systemctl is-system-running --wait 2>/dev/null || true; cut -d" " -f1 /proc/uptime; cat /sys/class/remoteproc/remoteproc0/state; pgrep -c -x kexec_zephyr || true; n=0; for q in /proc/[0-9]*; do [ "${q#/proc/}" = "$$" ] && continue; c=$(tr "\0" " " < $q/cmdline 2>/dev/null) || continue; case "$c" in *"for q in /proc"*) ;; *gl_test*|*deqp*|*labrun*) n=$((n+1));; esac; done; echo $n; cat /sys/kernel/kexec_crash_size; cat /sys/kernel/kexec_crash_loaded' \
        "running 999.0 offline 0 0 $((LOAD_END - YAKO_ADDR)) 0" || die "board unreachable"
    # shellcheck disable=SC2086  # seven words
    set -- $st
    meta board_state "systemd ${1:-?} uptime ${2%.*}s remoteproc0=${3:-?} kexec=${4:-?} clients=${5:-?} crash_window=${6:-?} crash_loaded=${7:-?}"
    # shellcheck disable=SC2086  # seven words
    why=$(imx8mp_kexec_ready $st) || die "$why"
    # 3. the record, 4. stage and read back
    snvs_clear
    act scp -q -o BatchMode=yes "$IMG" "$BOARD_HOST:kexec/zephyr.bin" || die "scp failed"
    bget rsha 'sync; sha256sum ~/kexec/zephyr.bin' "$IMG_SHA  zephyr.bin"
    [ "${rsha%% *}" = "$IMG_SHA" ] || die "the staged image reads back as '${rsha%% *}'"
    meta staged "~/kexec/zephyr.bin, read back equal"
    # 6. jump through the board's own sudo wrapper, bounded
    t0=$(date +%s)
    meta t_reboot "$t0"
    if [ "$DRY" = 1 ]; then
        b 'sync; sync; sudo -n /usr/local/sbin/kexec-zephyr 0x60000000 --crash   # timeout 120'
        echo "DRY host\$ wait: ping lost, ping back, ssh back (<= 1500 s); then read the SNVS record and the uptime"
        exit 0
    fi
    timeout 120 ssh -o BatchMode=yes -o ConnectTimeout=5 -o ServerAliveInterval=3 -o ServerAliveCountMax=2 "$BOARD_HOST" \
        'sync; sync; sudo -n /usr/local/sbin/kexec-zephyr 0x60000000 --crash' < /dev/null >> "$RD/kexec.log" 2>&1 || true
    meta jump ok
    # 7. Linux: ping lost, ping back, ssh back
    kexec_wait_back "$t0"
    if [ -n "$KW_SB" ]; then
        meta back 1
        meta t_back "$(date +%s)"
        rec=$(snvs_read)
        [ -n "$rec" ] && echo "$rec" > "$RD/snvs.txt"
        meta up "$(b "cut -d' ' -f1 /proc/uptime")"
    else
        meta rc_cycle 5
    fi
    finish
}
