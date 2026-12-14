# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# tools/board/imx95.sh - the Toradex Verdin iMX95 (i.MX 95, Mali-G310), for
# tools/board.sh: its facts (hook_imx95_facts) and its own steps and
# functions. SOURCE it: board.sh sources every tools/board/*.sh after the
# arguments; at the top level it only defines functions and sets its own
# variables.
#
# imx95 is the Toradex Verdin iMX95 (i.MX 95, Mali-G310) on the Mallow, under
# Toradex's BSP: uboot-tftp is the i.MX8MP's hook route. uboot-mmc with the
# console from a file (BOARD_CONSOLE_LOG=<path>, which the farm's leased
# serial line writes; or BOARD_UART=file:<path>) is the eMMC one-shot of the
# hook already stored on the board: yako_once/yako_src/yako_file armed over
# ssh, the reboot, the console file followed, the record, the one-shot read
# back cleared (run, probe, tree, disarm; "The Verdin iMX95's eMMC one-shot"
# above run_uboot). Without a console file, uboot-mmc is the typed one-shot
# at U-Boot's "Verdin iMX95 # " prompt from the eMMC's root (mmc 0:2) through
# tools/imx95_uboot_console.py, with BOARD_UART required and nothing stored in
# U-Boot's environment (run_imx95_typed, below; disarm and tree refused
# there). install, uninstall, default and nodefault are refused on both
# uboot-mmc routes: neither writes bootcmd or a default. The image is loaded
# and entered at 0xd0000000 (its zephyr,sram), WDOG3 the watchdog the image
# arms. Its record is the image's last yk-record in the battery-backed BBNSM
# GPR4..7, which the image writes over SCMI to the System Manager and Linux
# reads back after the reset through the kernel's SCMI raw interface
# (tools/imx95_bbm_record.sh, piped to the board's sh; docs/standalone-boot.md,
# "The record without a console"). A kernel without that interface leaves
# the console (BOARD_UART) as the only record: a run refuses without one of
# the two. The console-file route has not run on a board yet (the hand
# sessions of 2026-12-06/08 armed the same one-shot by hand: the slice
# READMEs of tools/cts/log/*-imx95-*).

# hook_imx95_facts: what differs on this board from board.sh's defaults
hook_imx95_facts() {
    # The Toradex Verdin iMX95 on the Mallow (docs/standalone-boot.md,
    # "Toradex Verdin iMX95"; docs/notes/pre-study-imx95.md H2). uboot-mmc is
    # the eMMC one-shot of the stored hook with the console from a file
    # (IMX95_HOOK, run_uboot), else the typed one-shot at U-Boot's prompt
    # (run_imx95_typed, tools/imx95_uboot_console.py). uboot-tftp
    # still names the hook of tools/uboot-netboot-lib.sh (not run on a board).
    BOOTS="uboot-tftp uboot-mmc"
    # the eMMC is U-Boot's mmc 0, partition 1 FAT (the boot files), partition
    # 2 ext4, Linux's root /dev/mmcblk0p2 where /var is (answered on the board
    # on 2026-11-25, docs/standalone-boot.md); mmc_where reads the mount from
    # the board and refuses another
    NB_MMC=0:2; MMC_PART=/dev/mmcblk0p2
    # driver/boards/toradex/verdin_imx95/verdin_imx95_mimx9596_a55.dts
    # zephyr,sram (&dram): 512 MiB at 0xd0000000, the link, load and go address
    YAKO_ADDR=0xd0000000; LOAD_END=0xf0000000
    # driver/zephyr/lib/board/verdin_imx95/verdin_imx95_wdog.c, the WDOG3
    # self-arm's line ("verdin_imx95: WDOG3 armed: CS 0x%08x ..."); an image
    # with the board layer carries "board: watchdog armed" too
    MARKER='verdin_imx95: WDOG3 armed'
    NB_WATCHDOG=WDOG3
    # root logs in over ssh and the stock Linux (Toradex Reference Multimedia
    # Image, Yocto) has no sudo: no prefix; the shared helpers say ${SU}
    SU=
    REC_SINK=bbm
    REC_FILE=bbm.txt
    NO_CONSOLE_WHY="BOARD_UART was not set"
    END_RE_DEFAULT=
    LEGACY_RE=
    TREE_RETRIES_DEFAULT=0
}

# hook_imx95_verbs: uboot-mmc's two routes (IMX95_HOOK, board.sh) and the
# verbs neither has
hook_imx95_verbs() {
    [ "$BOOT" = uboot-mmc ] || return 0
    if [ -n "${BOARD_CONSOLE_LOG:-}" ]; then BOARD_UART="file:$BOARD_CONSOLE_LOG"; fi
    if [[ ${BOARD_UART:-} == file:?* ]]; then IMX95_HOOK=1; fi
    case "$VERB" in
    install | uninstall | default | nodefault)
        echo "board.sh imx95: '$VERB' is refused with BOARD_BOOT=uboot-mmc: its runs write no boot command and no default (the console-file route arms only the one-shot of the hook already on the board; the typed route stores nothing)" >&2
        exit 2
        ;;
    disarm | tree)
        if [ "$IMX95_HOOK" = 0 ]; then
            echo "board.sh imx95: '$VERB' is refused with BOARD_BOOT=uboot-mmc and no console file: the typed route (tools/imx95_uboot_console.py) arms nothing and runs one row at a time; set BOARD_CONSOLE_LOG=<the file the leased serial line writes> for the eMMC one-shot route, or remove a leftover once-*.bin under /var/yakogl by hand" >&2
            exit 2
        fi
        ;;
    esac
}

# ---- the i.MX 95 record: the BBNSM GPR4..7 over the SCMI raw interface -----------
# The image keeps its last record in the battery-backed GPRs through the System
# Manager (verdin_imx95_record.c); Linux reads and clears them with the same
# BBM messages through the kernel's SCMI raw debugfs interface:
# tools/imx95_bbm_record.sh, piped to the board's sh as root (nothing staged).
# BBM_OFF=1: this kernel has no raw interface and the console (BOARD_UART) is
# the run's record instead.
BBM_OFF=0

bbm_sh() { b "${SU}sh -s -- $1   # stdin: tools/imx95_bbm_record.sh" < "$HERE/imx95_bbm_record.sh"; }

# bbm_clear: the record zeroed (w0 first) and read back; without the raw
# interface, the console stands in when BOARD_UART is set, else a refusal
bbm_clear() {
    local got rc=0
    [ -z "${SEL:-}" ] || die "SEL: the i.MX 95 image reads no selector (board_selector is -1); unset SEL" 2
    rec0_set
    if [ "$DRY" = 1 ]; then
        bbm_sh clear
        echo "    (tools/imx95_bbm_record.sh: BBM_GPR_SET GPR4..7 = 0, GPR4 first, then the four read back: '$REC0')"
        return 0
    fi
    got=$(bbm_sh clear 2>"$TMP/bbm.err") || rc=$?
    if [ "$rc" = 3 ]; then
        if [ "${UCAP:-0}" = 1 ]; then
            BBM_OFF=1
            meta rec0 ""
            meta rec_sink "console only: $(tr '\n' ' ' < "$TMP/bbm.err")"
            note "no BBM record from Linux ($(cat "$TMP/bbm.err")): the console capture is the record" >&2
            return 0
        fi
        die "the record cannot be read back: $(cat "$TMP/bbm.err"). Set BOARD_UART to read the console instead"
    fi
    [ "$rc" = 0 ] || die "cannot clear the BBM record (rc $rc): $(cat "$TMP/bbm.err")"
    [ "$got" = "$REC0" ] || die "BBM record read back '$got', not '$REC0'"
    meta rec_sink "BBM GPR4..7 (SCMI raw)"
}

# bbm_read: the four words, "w0 w1 w2 w3", empty when the read failed
bbm_read() { [ "$BBM_OFF" = 1 ] || bbm_sh read 2>/dev/null | xargs; }

# ---- imx95 uboot-mmc: the typed one-shot from the eMMC ---------------------------------
# The route the board sessions typed by hand (docs/standalone-boot.md, "Toradex
# Verdin iMX95"), driven by tools/imx95_uboot_console.py: Linux stages the image
# under /var/yakogl on the eMMC's root (U-Boot's mmc 0:2, /dev/mmcblk0p2, read
# back by sha256); the BBM record is cleared (tools/imx95_bbm_record.sh); the
# helper captures BOARD_UART (host:port of a bridge, or a local device: a run
# needs it, the helper types the route), catches the "Verdin iMX95 # " prompt
# of the reboot and types only the one-shot's load line (ext4size, the window,
# ext4load, md5sum) and, when U-Boot's md5 is the host's, the go line ("dcache
# off; icache flush; go 0xd0000000"), else a refusal that boots Linux. No hook
# and no env variable: U-Boot's stored environment, its boot command and the
# boot partitions are never written (the helper refuses any such line before
# the console is opened; install, uninstall, disarm, default, nodefault and
# tree are refused on this route; with a console file the run is the eMMC
# one-shot route above run_uboot instead). The helper's scan is the boot verdict; once
# the console shows Linux from a new cycle and ssh answers from a new boot,
# the BBM record is read back into bbm.txt and the staged image removed.
# Bounds: RUN_BOUND (600; 1200 for a glmark2 image, whose lifetime is 1200 s:
# driver/samples/zephyr/glmark2/boards/verdin_imx95_mimx9596_a55.conf) is the
# image's, IMX95_BOOT_ALLOW (300 s: Linux's shutdown, SPL, U-Boot, the load and
# md5 of up to 256 MiB) is added for the cycle, counted from the reboot, then
# RETURN_BOUND (180) for ssh. A glmark2 image (its 'glmark2: upstream' line)
# needs its score line as well (IMX95_GLMARK2_RE, the scan's --end-re).
IMX95_CON=$HERE/imx95_uboot_console.py

IMX95_BOOT_ALLOW=300

IMX95_GLMARK2_RE='glmark2: score [0-9]+: '

IMX95_BACK=0

imx95_con() { python3 -I "$IMX95_CON" "$@"; }

# imx95_scan DIR: the helper's scan of DIR's console.ts (with the run's end_re):
# sets bv (its verdict word), scan (its line) and IMX95_BACK (1: Linux came
# back from the cycle)
imx95_scan() {
    local d=$1 er log=$1/console.ts
    # the console-file route keeps the bytes as they came (console.raw)
    [ -f "$log" ] || log=$d/console.raw
    er=$(mget end_re "$d")
    if [ -n "$er" ]; then
        scan=$(imx95_con scan "$log" --end-re "$er" 2>/dev/null)
    else
        scan=$(imx95_con scan "$log" 2>/dev/null)
    fi
    bv=$(sed -n 's/^imx95-scan: verdict=\([a-z_]*\) .*/\1/p' <<<"$scan" | head -1)
    bv=${bv:-scan_failed}
    if imx95_con scan "$log" --back 2>/dev/null; then IMX95_BACK=1; else IMX95_BACK=0; fi
}

# imx95_uart_free: BOARD_UART is a bridge that accepts and is not busy (the
# helper's own probe), or a local device nobody holds (pi4_uart_free's scan)
imx95_uart_free() {
    local rc try
    [[ $BOARD_UART == rfc2217://* ]] && die "BOARD_UART: tools/imx95_uboot_console.py types through a host:port bridge or a local device; an rfc2217:// console has no typed client" 2
    if ! uart_is_bridge; then pi4_uart_free; return; fi
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ python3 -I tools/imx95_uboot_console.py probe $(uart_shown)   # the bridge must accept and not be busy"
        return 0
    fi
    for try in 1 2 3 4 5; do
        rc=0
        imx95_con probe "$BOARD_UART" || rc=$?
        [ "$rc" = 0 ] && return 0
        if [ "$rc" = 4 ] || [ "$rc" = 5 ]; then [ "$try" -lt 5 ] && sleep 3; else break; fi
    done
    case $rc in
    3) die "BOARD_UART bridge refused or unreachable" ;;
    4) die "BOARD_UART bridge is busy (another client holds it) after $try tries" ;;
    *) die "BOARD_UART bridge probe failed (rc $rc) after $try tries" ;;
    esac
}

# imx95_bounds: the bounds of an imx95 uboot-mmc run (both routes) into
# RUN_BOUND, RETURN_BOUND, HOLD_MAX and the caller's cyc (seconds from the
# reboot to Linux in the console) and er (the scan's end regex, a glmark2
# image's score line); meta run_bound and end_re
imx95_bounds() {
    RUN_BOUND_DEFAULT=600
    if [ -n "${IMG:-}" ] && grep -aqF 'glmark2: upstream' "$IMG" 2>/dev/null; then
        RUN_BOUND_DEFAULT=1200
        er=${BOARD_END_RE:-$IMX95_GLMARK2_RE}
    elif [ -n "${BOARD_END_RE:-}" ]; then
        er=$BOARD_END_RE
    fi
    RUN_BOUND=${RUN_BOUND:-$RUN_BOUND_DEFAULT}; RETURN_BOUND=${RETURN_BOUND:-180}
    cyc=$((RUN_BOUND + IMX95_BOOT_ALLOW))
    HOLD_MAX=${HOLD_MAX:-$((cyc + RETURN_BOUND + 300))}
    meta run_bound "$RUN_BOUND s from the go, $cyc s from the reboot to Linux in the console, then $RETURN_BOUND s for ssh"
    if [ -n "$er" ]; then meta end_re "$er"; fi
}

run_imx95_typed() {
    local file path md5 lines st el up="" rcc="" er="" cyc
    if [ "$DRY" = 1 ]; then BOARD_UART=${BOARD_UART:-'<BOARD_UART>'}; fi
    : "${BOARD_UART:?set BOARD_UART=host:port of the serial bridge of the console, or the local serial device: the typed one-shot is the route; or BOARD_CONSOLE_LOG=<path> for the eMMC one-shot route}"
    UCAP=1
    imx95_bounds
    TOKEN=$(printf '%s' "$NAME-${IMG_SHA:0:16}-$(date +%s)" | tr -c 'A-Za-z0-9._-' '_')
    file="once-$TOKEN.bin"
    if [ "$PROBE" = 1 ]; then
        md5=d41d8cd98f00b204e9800998ecf8427e   # nothing staged: U-Boot's load line refuses the missing file
    else
        md5=$(md5sum "$IMG" | cut -d' ' -f1)
    fi
    meta token "$TOKEN"
    meta route typed
    meta image_md5 "$md5"
    note "$NAME: route typed source mmc $NB_MMC token $TOKEN"

    # 2. the console, then the board
    imx95_uart_free
    take_lock
    bget st 'systemctl is-system-running --wait >/dev/null 2>&1; cat /proc/uptime' || die "the board's Linux does not answer"
    common_prechecks
    mmc_where
    if [ "$DRY" = 1 ]; then
        b "ls $STAGE_DIR/once-*.bin 2>/dev/null   # must print nothing"
    else
        st=$(b "ls $STAGE_DIR/once-*.bin 2>/dev/null")
        [ -z "$st" ] || die "$STAGE_DIR holds a one-shot image of a run that did not clean up ($st): look at it, remove it by hand"
    fi
    path=$UB_DIR/$file
    # the lines the helper will type, checked by it before anything changes
    lines=$(imx95_con lines "$path" "$md5" --part "$NB_MMC" --addr "$YAKO_ADDR" --window "$(printf '0x%x' $((LOAD_END - YAKO_ADDR)))" 2>&1) ||
        die "tools/imx95_uboot_console.py refuses the one-shot's lines: $lines" 2

    # 3. the record: cleared, read back (or the console only: no raw interface)
    bbm_clear

    ARMED=0
    REBOOTED=0
    UB_FILE=$file
    trap uboot_on_exit EXIT

    # 4. the stage: written to the eMMC, read back
    if [ "$PROBE" = 1 ]; then note "probe: $file is deliberately not staged"; else mmc_stage "$file"; fi

    # 5. the helper: the capture, the prompt, the typed lines
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ python3 -I tools/imx95_uboot_console.py oneshot $(uart_shown) <rundir>/console.raw <rundir>/console.ts $path $md5 --part $NB_MMC --addr $YAKO_ADDR --window $(printf '0x%x' $((LOAD_END - YAKO_ADDR))) 2> <rundir>/typed.log &"
        echo "    at the 'Verdin iMX95 # ' prompt the helper types the load line, then the go line when U-Boot's md5 is $md5, else the refusal line:"
        while IFS= read -r st; do echo "    typed: $st"; done <<<"$lines"
        echo "    nothing else is typed: U-Boot's stored environment, its boot command and the boot partitions stay as they are"
    else
        # python3 itself in the background (not the imx95_con function, whose
        # subshell would take stop_cap's SIGTERM and leave the helper running)
        python3 -I "$IMX95_CON" oneshot "$BOARD_UART" "$RD/console.raw" "$RD/console.ts" "$path" "$md5" --part "$NB_MMC" --addr "$YAKO_ADDR" \
            --window "$(printf '0x%x' $((LOAD_END - YAKO_ADDR)))" 2> "$RD/typed.log" &
        CAP=$!
        sleep 3
        if ! kill -0 "$CAP" 2>/dev/null; then
            wait "$CAP"; st=$?
            CAP=
            die "tools/imx95_uboot_console.py ended before the reboot (rc $st): $(tail -1 "$RD/typed.log" 2>/dev/null)"
        fi
        meta console "typed: console.raw, console.ts, typed.log (tools/imx95_uboot_console.py); console.txt derived"
    fi
    meta t_arm "$(date +%s)"

    # 6. reboot; the ssh session ends with it
    b "sync; ${SU}systemctl reboot" || true
    REBOOTED=1
    T_REBOOT=$(date +%s)
    meta t_reboot "$T_REBOOT"
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ wait until python3 -I tools/imx95_uboot_console.py scan <rundir>/console.ts --back (Linux from a new cycle): the image's run <= $RUN_BOUND s (RUN_BOUND) + $IMX95_BOOT_ALLOW s for the reboot, U-Boot and the load, <= $cyc s from the reboot; then ssh from a new boot, <= $RETURN_BOUND s more"
        echo "DRY host\$ kill -TERM <the helper>   # the capture ends"
        bbm_sh read
        echo "    (into <rundir>/bbm.txt: the record read back after the cycle)"
        [ "$PROBE" = 0 ] && b "${SU}rm -f $STAGE_DIR/$file"
        echo "DRY host\$ python3 -I tools/imx95_uboot_console.py scan <rundir>/console.ts${er:+ --end-re '$er'}   # the boot verdict; the record (bbm.txt, else the console's yk-record: lines) the result"
        exit 0
    fi

    # 7. the cycle is over: Linux in the console from a new cycle, then ssh
    until imx95_con scan "$RD/console.ts" --back 2>/dev/null; do
        if [ $(($(date +%s) - T_REBOOT)) -gt "$cyc" ]; then meta cycle "no Linux in the console within $cyc s"; break; fi
        if ! kill -0 "$CAP" 2>/dev/null; then meta cycle "the helper ended before Linux was in the console"; break; fi
        sleep 5
    done
    while :; do
        sleep 5
        el=$(($(date +%s) - T_REBOOT))
        up=$(timeout 8 ssh "${SSH_OPTS[@]}" -o ConnectTimeout=5 "$BOARD_HOST" 'cut -d. -f1 /proc/uptime' 2>/dev/null)
        if [ -n "$up" ] && [ "$up" -lt "$el" ]; then break; fi
        if [ "$el" -gt $((cyc + RETURN_BOUND)) ]; then rcc=5; break; fi
    done
    [ -n "$up" ] && meta up "$up"
    meta t_back "$(date +%s)"
    [ "$rcc" = 5 ] || meta back 1
    [ -n "$rcc" ] && meta rc_cycle "$rcc"
    stop_cap

    # 8. the record read back, the console derived, the stage removed
    if [ "$rcc" != 5 ]; then bbm_read > "$RD/$REC_FILE"; fi
    [ -s "$RD/$REC_FILE" ] && [ "$(wc -w < "$RD/$REC_FILE")" = 4 ] || rm -f "$RD/$REC_FILE"
    console_from_ts
    if [ -n "${MMC_STAGED:-}" ]; then
        if [ "$rcc" = 5 ]; then
            meta cleanup "not done: Linux not back ($MMC_STAGED left on the eMMC)"
        elif b "${SU}rm -f $MMC_STAGED && ! test -e $MMC_STAGED"; then
            meta cleanup "$MMC_STAGED removed (read back)"
        else
            meta cleanup "$MMC_STAGED NOT removed"
            note "warning: $MMC_STAGED was not removed" >&2
        fi
    fi
    finish
}

# ---- the Verdin iMX95 from U-Boot, root without sudo (BOARD_BOOT=uboot-mmc) ------------
# The stock Linux (Toradex Reference Multimedia Image) logs root in and has no
# sudo (SU is empty). The console-file route's shared steps (run_uboot,
# uboot_on_exit, arm_undo, check_install, setenv_script, nb_status,
# nb_disarm, cmd_setup) name "sudo -n ": each such function is redefined from
# its own text without the prefix, as the X2's block above does, so the shared
# paths stay the only ones. The typed route already says ${SU}.
# hook_imx95_dispatch: the Verdin iMX95's uboot-mmc forms of the shared functions
hook_imx95_dispatch() {
    [ "$BOOT" = uboot-mmc ] || return 0
    for imx95_f in $(declare -F | awk '{ print $3 }'); do
        imx95_body=$(declare -f "$imx95_f")
        case $imx95_body in
        *'sudo -n '*) eval "${imx95_body//sudo -n /}" ;;
        esac
    done
    unset imx95_f imx95_body
}
