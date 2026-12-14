# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# tools/board/nanopc-t6.sh - the NanoPC-T6 (RK3588, Mali-G610), for
# tools/board.sh: its facts (hook_nanopc_t6_facts) and its own steps and
# functions. SOURCE it: board.sh sources every tools/board/*.sh after the
# arguments; at the top level it only defines functions and sets its own
# variables.
#
# nanopc-t6 is the NanoPC-T6 (RK3588, Mali-G610) under Armbian: it has
# kexec-dev only, and its run is its own runner's,
# driver/tools/kexec-zephyr/nanopc-t6.sh --go (kexec_t6, below; --go --crash,
# the runner's crash route, with T6_CRASH=1), with every
# rule of that runner as it is: the runner takes the board lock itself and
# refuses at once while it is held (LOCK_WAIT 0; the board lease here waits
# no longer), reads the board again under it, needs the person at the power
# switch (T6_HAND), only reads the debug UART, and writes its record into
# the run directory, which therefore must be outside any checkout. board.sh
# adds the image check, the board lease, the run directory with its verdict
# line and INDEX.txt, and for a probe image (tools/probes/nanopc_t6) the
# verdict of driver/tools/kexec-zephyr/t6-verdict.sh. The boot loader
# backend (uboot-mmc) is not here yet.

# hook_nanopc_t6_facts: what differs on this board from board.sh's defaults
hook_nanopc_t6_facts() {
    # The NanoPC-T6 (RK3588, Mali-G610) under Armbian: kexec-dev only, every
    # run a development run, the jump made by nanopc-t6.sh (kexec_t6). The
    # boot loader backend is not here yet (uboot-mmc, #4168).
    BOOTS="kexec-dev"
    NB_MMC=-
    # nanopc_t6.dts zephyr,sram: 256 MiB at 0x10000000 (nanopc-t6.sh's
    # window; board_lock_selftest.sh fails when this differs from the dts)
    YAKO_ADDR=0x10000000; LOAD_END=0x20000000
    # driver/zephyr/lib/board/nanopc_t6/nanopc_t6.c, t6_marker; the runner
    # checks the whole marker and the board layer's line again
    MARKER='yakogl-wdt: nanopc_t6 WDT0 armed at boot'
    NB_WATCHDOG=WDT0
    # root logs in (kexec_load needs CAP_SYS_BOOT): no sudo
    SU=
    BOARD_UART=${BOARD_UART:-${T6_UART:-}}
    BOARD_SCREEN=${BOARD_SCREEN:-${T6_SCREEN:-}}
    UART_VAR=T6_UART
    NO_CONSOLE_WHY="the runner left no uart.log"
    # the samples' result lines, and the board glue's reset line, which ends
    # every image ("t6: <why>: PSCI SYSTEM_RESET at N ms", nanopc_t6.c)
    END_RE_DEFAULT='^(deqp: summary: |gl_test: all: |gl_test: (OK|FAILED) \(rc=|t6: [^:]+: PSCI SYSTEM_RESET at )'
    LEGACY_RE='^(deqp: summary: |gl_test: all: )'
    TREE_RETRIES_DEFAULT=0
}

# t6_probe CONSOLE: "pass <probe>" or "fail <probe>" when the console is a
# NanoPC-T6 probe's (tools/probes/nanopc_t6: its "<probe>: build" line), as
# driver/tools/kexec-zephyr/t6-verdict.sh judges it against the lines the
# probe must print (T6_POOL_PA and T6_BACKING_PA, when set, reach its t6_mmu
# table); else nothing.
t6_probe() {
    local c=$1 p
    { [ "$BOARD" = nanopc-t6 ] && [ -s "$c" ]; } || return 0
    p=$(plain "$c" | sed -nE 's/^(t6_hello|t6_gpu|t6_mmu|t6_fw|t6_submit|t6_display|t6_cold): build .*/\1/p' | head -1)
    [ -n "$p" ] || return 0
    if bash "$REPO/driver/tools/kexec-zephyr/t6-verdict.sh" "$p" "$c" > /dev/null 2>&1; then
        echo "pass $p"
    else
        echo "fail $p"
    fi
}

# t6_outside_checkout LOGDIR: refuse a log directory inside a git checkout, unless the checkout ignores it (records/)
# (nanopc-t6.sh's T6_RECORD_DIR rule: the record holds the board's dmesg and
# the UART's bytes, which are never committed); LOGDIR need not exist yet
t6_outside_checkout() {
    local d=$1
    while [ ! -d "$d" ]; do d=$(dirname "$d"); done
    # a directory the checkout ignores (records/, gitignored) is never committed either
    if [ "$(git -C "$d" rev-parse --is-inside-work-tree 2>/dev/null)" = true ] &&
        ! git -C "$d" check-ignore -q -- "$(realpath -m "$1")" 2>/dev/null; then
        die "$1 is inside a git checkout and not ignored by it: nanopc-t6.sh writes its record there, and its record directory must be outside any checkout or ignored by it (records/)"
    fi
}

# t6_lifetime IMAGE: the seconds the image feeds WDT0 (its marker's lifetime_s), 0 without one
t6_lifetime() {
    local l
    l=$(grep -aoE 'yakogl-wdt: nanopc_t6 WDT0 armed at boot; top [0-9]+; lifetime_s [0-9]+' "$1" | head -1)
    echo "${l##* }" | grep -E '^[0-9]+$' || echo 0
}

# kexec_t6: the jump through nanopc-t6.sh --go (--go --crash with T6_CRASH=1:
# the route is the runner's, its checks and its "jumping (... route ...)"
# record line too), then its record taken into the
# run directory and read. Every check of the runner stays the runner's: the
# image's marker and window, the board's identity, root and kexec state,
# /proc/iomem and the GIC tables, the board lock (taken there, LOCK_WAIT 0),
# the state again under the lock (kexec_loaded, the GPU's users, remote
# sessions, the watchdog's users), T6_HAND, the UART (a readable tty nobody
# has open, set raw and read back, and a marker line the board writes to its
# console read back from it), the screen (BOARD_SCREEN as T6_SCREEN: a
# picture of the capture unit that shows the run's nonce, before the load)
# and the record directory; the copies read back; WDT_EN read back before the jump. The runner exits 3 for a refusal
# before anything changed, makes its record directory (<rundir>/<date>-t6)
# only after that, and writes there what happened: "jumping", then "back in
# Armbian N s after the jump", "no Armbian N s after the jump", "the same
# Linux still runs 60 s after the jump", or the board's own "REFUSED on the
# board, no jump".
kexec_t6() {
    local runner=${T6_RUNNER:-$REPO/driver/tools/kexec-zephyr/nanopc-t6.sh} rc rec recs jl back t0 n
    local go=(--go)
    [ "${T6_CRASH:-0}" != 1 ] || go+=(--crash)
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ BOARD_HOST=\$BOARD_HOST T6_UART=${BOARD_UART:+<BOARD_UART>} T6_SCREEN=${BOARD_SCREEN:+<BOARD_SCREEN>} T6_HAND=${T6_HAND:-<unset: the runner refuses>} T6_RECORD_DIR=<rundir> bash ${runner#"$REPO"/} $IMG ${go[*]} 2>&1 | tee <rundir>/kexec.log"
        [ -n "${BOARD_UART:-}${BOARD_SCREEN:-}" ] || echo "DRY host\$   # neither BOARD_UART nor BOARD_SCREEN is set: the runner refuses"
        echo "DRY host\$   # the runner: its board checks, board_lock.sh (LOCK_WAIT ${LOCK_WAIT}: refused while held), the board again under the lock, the record <rundir>/<date>-t6/, the jump, Armbian back (a new boot_id) within the image's bound + 180 s"
        echo "DRY host\$ move <rundir>/<date>-t6/* (uart.log, record.txt, linux-before.dmesg-w, linux-after.dmesg; with BOARD_SCREEN proof-NN.jpg, screen-SSS.jpg, screen.log) into <rundir>; console.txt = uart.log"
        exit 0
    fi
    trap 'lease_release; rm -rf "$TMP"' EXIT
    BOARD_HOST=$BOARD_HOST T6_UART=${BOARD_UART:-} T6_SCREEN=${BOARD_SCREEN:-} T6_HAND=${T6_HAND:-} T6_RECORD_DIR=$RD \
        bash "$runner" "$IMG" "${go[@]}" < /dev/null 2>&1 | tee "$RD/kexec.log"
    rc=${PIPESTATUS[0]}
    meta runner_rc "$rc"
    recs=("$RD"/*-t6)
    if [ ! -d "${recs[0]}" ]; then
        # no record: the runner stopped before it changed anything on the board
        # (rc 2: a usage error or a host failure, as the runner's die; else its refusal, rc 3)
        die "nanopc-t6.sh refused (rc $rc) before it changed anything on the board; its output: $RD/kexec.log" "$([ "$rc" = 2 ] && echo 2 || echo 3)"
    fi
    [ ${#recs[@]} = 1 ] || die "more than one runner record in $RD: ${recs[*]}" 4
    rec=${recs[0]}
    meta runner_record "${rec##*/}"
    # its files beside the run's own (the names differ: meta.txt, kexec.log)
    if ! mv "$rec"/* "$RD"/ || ! rmdir "$rec"; then die "cannot move the runner's record $rec into $RD" 4; fi
    [ ! -f "$RD/uart.log" ] || cp "$RD/uart.log" "$RD/console.txt"
    jl=$(grep -m1 -E '^[0-9-]{10} [0-9:]{8} jumping \(linux_wdt' "$RD/record.txt" 2>/dev/null)
    back=$(grep -m1 -E '^[0-9-]{10} [0-9:]{8} back in Armbian [0-9]+ s after the jump' "$RD/record.txt" 2>/dev/null)
    if [ -n "$jl" ]; then
        t0=$(date -d "${jl:0:19}" +%s)
        meta t_reboot "$t0"
    fi
    if [ -n "$jl" ] && [ -n "$back" ]; then
        n=$(sed -E 's/.* back in Armbian ([0-9]+) s after the jump.*/\1/' <<<"$back")
        meta jump ok
        meta back 1
        meta t_back $((t0 + n))
    elif [ -n "$jl" ] && ! grep -qE 'linux-wdt: REFUSED on the board, no jump|the same Linux still runs 60 s after the jump' "$RD/record.txt"; then
        # jumped, and Armbian did not come back within the runner's bound
        meta jump ok
        meta rc_cycle 5
    else
        # no jump: the board's refusal, a loader that returned, or the runner
        # stopped between its record and the jump (the copies, the registers)
        meta jump failed
        meta rc_cycle 4
    fi
    finish
}
