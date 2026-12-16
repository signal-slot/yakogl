# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# tools/board/lib/uboot.sh - the U-Boot backends (uboot-tftp, uboot-mmc): the
# one-shot armed in U-Boot's environment, the eMMC staging, and default and
# nodefault. A part of tools/board.sh, sourced at its place there: its
# top-level lines run at that point of board.sh, with board.sh's variables and
# functions.

# ---- uboot-tftp (am62p, imx8mp) --------------------------------------------------
uboot_on_exit() {
    if [ "${ARMED:-0}" = 1 ]; then
        b 'sudo -n fw_setenv yako_once' && note "disarmed after a failure before the reboot" >&2
        [ "$BOOT" = uboot-tftp ] && rm -f "$NETBOOT_TFTP_ROOT/$UB_FILE"
    fi
    # an eMMC copy staged for a boot that never came is removed again
    if [ -n "${MMC_STAGED:-}" ] && [ "${REBOOTED:-0}" = 0 ]; then
        b "${SU}rm -f $MMC_STAGED $MMC_STAGED.part" && note "removed $MMC_STAGED (no reboot)" >&2
    fi
    # the directory made under /boot goes whenever it was made (a failed copy too)
    if [ "${REBOOTED:-0}" = 0 ]; then stage_dir_rm; arm_restore; fi
    stop_cap
    lease_release
    rm -rf "$TMP"
    [ -n "${BOARD_LOCK_WATCHDOG:-}" ] && kill "$BOARD_LOCK_WATCHDOG" 2>/dev/null
    return 0
}

# console_from_ts: console.txt ("HH:MM:SS line", the form deqp-uart-tally.py
# reads) from the bridge capture's "<unix time> line" rows.
# python3, not awk: strftime is a gawk-only extension, and a worker without
# gawk got an empty console.txt (POSIX awk has no strftime). The conversion is
# the gawk one's, row by row: the row's leading "<unix time>" (int(), so a
# fraction is truncated) becomes local "HH:MM:SS", the rest of the row follows
# verbatim (a row with no text after the timestamp keeps the separating
# space; a row that does not start with digits keeps its text and gets the
# time of epoch 0, as gawk's int() of a non-numeric $1 is 0).
console_from_ts() {
    [ -f "$RD/console.ts" ] || return 0
    python3 -I -c '
import re, sys, time
ts = re.compile(rb"^[0-9.]+ ?")   # the "<unix time> " prefix the old gawk sub removed
num = re.compile(rb"^[+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?")  # the numeric prefix of $1
out = sys.stdout.buffer
for row in sys.stdin.buffer:      # bytes: a serial capture need not be valid UTF-8
    if row[-1:] == b"\n":
        row = row[:-1]            # the awk $0 carries no trailing newline
    m = num.match(row.lstrip(b" \t"))   # $1: the first field, leading blanks skipped
    t = int(float(m.group())) if m else 0
    out.write(time.strftime("%H:%M:%S", time.localtime(t)).encode() + b" " + ts.sub(b"", row, 1) + b"\n")
' < "$RD/console.ts" > "$RD/console.txt"
}

# ---- the eMMC staging (uboot-mmc, and "default" on am62p/imx8mp) ------------------
# Linux writes the image into STAGE_DIR on the eMMC's user-area filesystem;
# U-Boot reads the same file with "ext4load mmc NB_MMC". On Torizon /var is a
# bind mount of a directory of the root filesystem
# (/ostree/deploy/<os>/var), so the path U-Boot sees is the mount's FSROOT
# plus the path below the mount point, both read from the board (findmnt).
#
# imx8mp with uboot-mmc (run, probe, stage, disarm, status): STAGE_DIR is
# /boot/yakogl. The runner then changes only a file it stages under /boot and
# removes again, the directory it makes for it, and its own yako_* variables;
# every one of these is announced by an "UNDO:" line before it is written.
# am62p and the default/nodefault verbs keep /var/yakogl.
STAGE_DIR=/var/yakogl
STAGE_BOOT=0
if [ "$BOARD" = imx8mp ] && [ "$BOOT" = uboot-mmc ]; then
    case "$VERB" in
    run | probe | stage | disarm | status | uboot-status) STAGE_DIR=/boot/yakogl STAGE_BOOT=1 ;;
    esac
fi
# ok3572-c: /userdata is the one partition a run may write
[ "$BOARD" != ok3572-c ] || STAGE_DIR=/userdata/yakogl

# mmc_where: sets UB_DIR (STAGE_DIR as U-Boot names it) after checking that
# STAGE_DIR is on MMC_PART, the partition NB_MMC names; and MMC_FREE.
mmc_where() {
    local m src tgt root rel at=$STAGE_DIR mk="${SU}mkdir -p $STAGE_DIR && "
    if [ "$STAGE_BOOT" = 1 ]; then
        # nothing is written here: the mount is read at /boot (the directory
        # is made later, by mmc_stage), and a /boot/yakogl that exists is a
        # leftover the runner did not make in this run
        at=${STAGE_DIR%/*} mk=
        if [ "$DRY" = 1 ]; then
            echo "DRY board\$ test ! -e $STAGE_DIR   # a leftover refuses; nothing of /boot is touched before this"
        else
            b "test -e $STAGE_DIR" && die "$STAGE_DIR exists: a leftover of a run that did not clean up (or not the runner's): look at it, remove it by hand; nothing was written"
        fi
    fi
    bget m "${mk}set -- \$(findmnt -n -v -o SOURCE,TARGET,FSROOT -T $at) && echo \$(readlink -f \$1) \$2 \$3" \
        "$MMC_PART $(if [ "$STAGE_BOOT" = 1 ]; then echo '/boot /'; elif [ "$BOARD" = imx95 ]; then echo '/ /'; elif [ "$BOARD" = x2 ]; then echo '/var/tmp /tmp'; else echo '/var /ostree/deploy/torizon/var'; fi)" || die "cannot read the mount of $at on the board"
    read -r src tgt root <<<"$m"
    [ "$src" = "$MMC_PART" ] ||
        die "$at is on '$src', not $MMC_PART (U-Boot's mmc $NB_MMC): U-Boot would not find the image there (nothing was written)"
    [ -n "$root" ] && [ -n "$tgt" ] || die "findmnt gave no mount point or FSROOT for $STAGE_DIR ('$m')"
    if [ "$tgt" = / ]; then rel=$STAGE_DIR; else rel=${STAGE_DIR#"$tgt"}; fi
    UB_DIR=${root%/}$rel
    meta mmc_where "$STAGE_DIR = mmc $NB_MMC $UB_DIR ($src)"
    # POSIX df (-P): busybox's df (the X2's Armadillo Base OS) has no --output
    bget MMC_FREE "df -P -B1 $at | awk 'NR == 2 { print \$4 }'" 999999999999 || die "df on the board failed"
    MMC_FREE=${MMC_FREE// /}
    [[ $MMC_FREE =~ ^[0-9]+$ ]] || die "cannot read the free space of $STAGE_DIR ('$MMC_FREE')"
    [ "$MMC_FREE" -ge $((2 * IMG_SIZE)) ] || die "$STAGE_DIR has $MMC_FREE bytes free, less than twice the image ($IMG_SIZE)"
}

# stage_dir_rm: the directory the runner made under /boot is removed again
# (rmdir: it refuses a directory that still holds anything).
MMC_DIR_MADE=0
stage_dir_rm() {
    [ "$MMC_DIR_MADE" = 1 ] || return 0
    b "${SU}rmdir $STAGE_DIR" && MMC_DIR_MADE=0
}

# arm_undo VAR...: before the runner writes its own variables, the line that
# puts them back (their value now, or unset when they have none). The names and
# old values are also kept in ARM_VARS / ARM_OLD (reset by each call; call it
# directly, not in a subshell) for arm_restore.
ARM_VARS=()
ARM_OLD=()
arm_undo() {
    local v old u=
    ARM_VARS=()
    ARM_OLD=()
    for v in "$@"; do
        bget old "sudo -n fw_printenv -n $v 2>/dev/null" ''
        ARM_VARS+=("$v")
        ARM_OLD+=("$old")
        if [ -n "$old" ]; then u+="; sudo -n fw_setenv $v $(printf %q "$old")"; else u+="; sudo -n fw_setenv $v"; fi
    done
    echo "UNDO: ${u#; }"
}

# arm_restore: the variables arm_undo recorded are written back (am62p, not a
# dry run). The list is emptied, so a second call does nothing.
arm_restore() {
    local i v old bad=0
    [ "$BOARD" = am62p ] && [ "$DRY" = 0 ] && [ "${#ARM_VARS[@]}" -gt 0 ] || return 0
    for i in "${!ARM_VARS[@]}"; do
        v=${ARM_VARS[$i]}
        old=${ARM_OLD[$i]}
        if [ -n "$old" ]; then b "sudo -n fw_setenv $v $(printf %q "$old")" || bad=1; else b "sudo -n fw_setenv $v" || bad=1; fi
    done
    ARM_VARS=()
    ARM_OLD=()
    if [ "$bad" = 0 ]; then
        note "U-Boot variables put back as they were before the run" >&2
    else
        note "WARNING: putting the U-Boot variables back failed: run the UNDO: line printed before the arm write" >&2
    fi
    return 0
}

# imx8mp with uboot-mmc, install and uninstall: the library's one fw_setenv
# write (setenv_script) is preceded by an "UNDO:" line that puts every variable
# in the script back (its value now, or unset when it has none), as the run
# path's arm_undo does. A dry run reads nothing: bootcmd shows a placeholder.
if [ "$BOARD" = imx8mp ] && [ "$BOOT" = uboot-mmc ]; then
    case "$VERB" in
    install | uninstall)
        eval "setenv_script_plain() $(declare -f setenv_script | sed '1d')"
        setenv_script() {
            local v old u=
            for v in $(cut -d= -f1 "$1"); do
                bget old "sudo -n fw_printenv -n $v 2>/dev/null" ''
                if [ "$DRY" = 1 ] && [ "$v" = bootcmd ]; then
                    u+="; sudo -n fw_setenv bootcmd '<the bootcmd read from the board>'"
                elif [ -n "$old" ]; then u+="; sudo -n fw_setenv $v $(printf %q "$old")"; else u+="; sudo -n fw_setenv $v"; fi
            done
            echo "UNDO: ${u#; }"
            setenv_script_plain "$1"
        }
        ;;
    esac
fi

# mmc_stage FILE: IMG copied to STAGE_DIR/FILE, read back from the eMMC (the
# page cache dropped first) by sha256; sets MMC_STAGED. Removed on a mismatch.
mmc_stage() {
    local dst=$STAGE_DIR/$1 got
    if [ "$STAGE_BOOT" = 1 ]; then
        # the directory is the runner's own: undo printed, then made (no -p:
        # an existing one is a refusal); uboot_on_exit and the cleanup remove it
        echo "UNDO: ${SU}rm -f $dst.part $dst; ${SU}rmdir $STAGE_DIR"
        MMC_DIR_MADE=1
        b "${SU}mkdir $STAGE_DIR" || { MMC_DIR_MADE=0; die "cannot make $STAGE_DIR (nothing staged)"; }
    fi
    if [ "$DRY" = 1 ]; then
        echo "DRY board\$ ${SU}sh -c 'cat > $dst.part && sync && mv $dst.part $dst && sync' < $IMG"
    else
        timeout 900 ssh "${SSH_OPTS[@]}" "$BOARD_HOST" "${SU}sh -c 'cat > $dst.part && sync && mv $dst.part $dst && sync'" < "$IMG" ||
            { b "${SU}rm -f $dst.part $dst"; stage_dir_rm; die "copying the image to $dst failed"; }
    fi
    MMC_STAGED=$dst
    bget got "echo 3 | ${SU}tee /proc/sys/vm/drop_caches >/dev/null && sha256sum $dst" "$IMG_SHA  $dst"
    got=${got%% *}
    [ "$got" = "$IMG_SHA" ] || { b "${SU}rm -f $dst"; MMC_STAGED=; stage_dir_rm; die "the eMMC copy $dst reads back as '$got', not $IMG_SHA (removed)"; }
    meta staged "$dst on the eMMC, read back equal"
}

# imx8mp_capture_start SRC FILE: the i.MX8MP console into the run directory
# (BOARD_UART set): a bridge through bridge_capture (console.raw, console.ts;
# console.txt derived at the end), a local device read line by line into
# console.txt as pi4_capture_start does. Stopped by stop_cap.
imx8mp_capture_start() {
    local src=$1 file=$2
    if uart_is_bridge; then
        if ! bridge_capture; then
            [ "$src" = net ] && rm -f "$NETBOOT_TFTP_ROOT/$file"
            die "serial bridge BOARD_UART busy or unreachable after 12 tries (no reboot)"
        fi
        meta console "serial bridge: console.raw, console.ts; console.txt derived"
        return 0
    fi
    act stty -F "$BOARD_UART" 115200 cs8 -cstopb -parenb raw -echo || {
        [ "$src" = net ] && rm -f "$NETBOOT_TFTP_ROOT/$file"
        die "stty on BOARD_UART failed (no reboot)"
    }
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ read $BOARD_UART line by line into <rundir>/console.txt as 'HH:MM:SS line' &"
        return 0
    fi
    (
        exec 2>/dev/null
        while IFS= read -r line || [ -n "$line" ]; do
            printf '%(%H:%M:%S)T %s\n' -1 "${line//$'\r'/}"
        done < "$BOARD_UART" > "$RD/console.txt"
    ) &
    CAP=$!
    sleep 1
    meta console "serial device: console.txt"
}

# ---- The Verdin iMX95's eMMC one-shot (BOARD_BOOT=uboot-mmc, a console file) -------
# Why not the typed route on the farm: the Mallow's console reaches the farm
# as a serial bridge that takes one TCP client, and the serial-imx95 lease's
# serial server is that client, so tools/imx95_uboot_console.py got "busy:
# another client is connected" and could not open it. Typing the stop key
# through the server instead missed U-Boot's 1 s autoboot window (bootdelay
# 1; the server's round trip is longer), three times (the slice README of
# commit 9db51b573). The hand sessions of 2026-12-06 and 2026-12-08 started
# their images with the hook already stored on the board (bootcmd "run
# yako_hook; bootflow scan -b"): fw_setenv yako_file and yako_once over ssh,
# then the reboot; U-Boot's hook clears yako_once with its own saveenv before
# it loads anything. This route is that, unattended, through run_uboot's
# shared steps: the hook read and compared with tools/uboot-netboot-lib.sh's
# strings (check_install: a stale or absent hook refuses; this route never
# installs it, writes bootcmd or a default, or saves the environment itself),
# no one-shot or default pending, /var/yakogl on /dev/mmcblk0p2, the BBM
# record cleared, the image staged and read back, then one fw_setenv write
# (yako_once, yako_src=mmc, yako_file) read back, its UNDO line first, and
# the reboot. Nothing opens the console: the session agent appends what the
# leased serial line gives (tools/console_unescape.py) to BOARD_CONSOLE_LOG,
# and the run takes that file's bytes from its size before the reboot into
# console.raw and console.txt (as the pi5's file mode), until the scan of
# tools/imx95_uboot_console.py says Linux came from a new cycle (bounds:
# imx95_bounds). Then ssh from a new boot, the disarm read (yako_once must
# be empty: else it is cleared and the run is rc 6), the BBM record into
# bbm.txt, the staged copy removed, and the scan of console.raw is the boot
# verdict. A console file that stays silent is not retried: the bound runs
# out once and the verdict says what the scan saw (not_started).
run_uboot() {
    local file route typed_line net back left st pend kx rcc="" el up="" src er="" cyc
    # the Verdin iMX95 from the eMMC without a console file: the typed
    # one-shot, no hook (run_imx95_typed); with one, the hook's one-shot here
    if [ "$BOARD" = imx95 ] && [ "$BOOT" = uboot-mmc ] && [ "$IMX95_HOOK" = 0 ]; then run_imx95_typed; return; fi
    if [ "$BOARD" = ok3572-c ]; then run_ok3572_typed; return; fi
    # --dry-run stands in for what a real run would refuse without; only what
    # the backend reads: a uboot-mmc dry run sees no NETBOOT_* (set -u catches
    # a TFTP-only variable on the eMMC path, as on a board)
    # the i.MX8MP captures the console only when BOARD_UART is set (opt-in)
    UCAP=0
    case "$BOARD" in imx8mp | imx95 | x2) [ -n "${BOARD_UART:-}" ] && UCAP=1 ;; esac
    # the iMX95's console file is followed, never opened as a bridge or device
    if [ "$IMX95_HOOK" = 1 ]; then UCAP=0; fi
    if [ "$DRY" = 1 ]; then
        case "$BOARD" in imx8mp | imx95 | x2) ;; *) [ "$AM62P_RING" = 1 ] || BOARD_UART=${BOARD_UART:-BRIDGE:PORT} ;; esac
        if [ "$BOOT" = uboot-tftp ]; then
            NETBOOT_SERVER=${NETBOOT_SERVER:-HOST_IP}
            NETBOOT_TFTP_ROOT=${NETBOOT_TFTP_ROOT:-/TFTP_ROOT}; NETBOOT_TFTP_LOG=${NETBOOT_TFTP_LOG:-/TFTP_LOG}
        fi
    fi
    if [ "$BOOT" = uboot-tftp ]; then
        src=net
        : "${NETBOOT_SERVER:?set NETBOOT_SERVER=the address of this host on the board LAN}"
        : "${NETBOOT_TFTP_ROOT:?set NETBOOT_TFTP_ROOT=the root directory of the TFTP server}"
    else
        src=mmc
    fi
    if [ "$BOARD" = am62p ]; then
        if [ "$AM62P_RING" = 1 ]; then
            # the console is the image's RAM ring: no serial console is needed
            am62p_ring_config "$IMG"
        else
            : "${BOARD_UART:?set BOARD_UART (or UART_ADDR)=host:port of the serial bridge, BOARD_UART=file:<path> or BOARD_CONSOLE_LOG=<path> (the console file), or AM62P_IMAGE_CONSOLE=ramlog with AM62P_RAMLOG_ADDR and AM62P_RAMLOG_SIZE (the RAM ring of the image)}"
        fi
        # a dEQP image (its summary line is in the image) can run until the RTI's
        # 600 s bound (CONFIG_YAKOGL_AM62P_WDT_SECONDS, docs/notes/pvr-3d-mipmap-hang.md)
        # fires and the board reboots: the bound counts from the reboot, so it
        # is that bound + 60 s + the boot time (SPL, U-Boot, load: 120 s)
        run_bound=420
        if [ -n "${IMG:-}" ] && grep -aqF 'deqp: summary' "$IMG" 2>/dev/null; then run_bound=$((600 + 60 + 120)); fi
        RUN_BOUND=${RUN_BOUND:-$run_bound}; RETURN_BOUND=${RETURN_BOUND:-180}
        HOLD_MAX=${HOLD_MAX:-$((RUN_BOUND + RETURN_BOUND + 300))}
        route=${NETBOOT_ROUTE:-env}
        case "$route" in env | typed) ;; *) die "NETBOOT_ROUTE must be env or typed, not '$route'" 2 ;; esac
        [ "$route" = env ] || [ "$src" = net ] || die "NETBOOT_ROUTE=typed is a TFTP route; uboot-mmc arms through the env" 2
        # the console file mode reads the console and never writes to it
        [ "$route" = env ] || ! uart_is_file ||
            die "BOARD_UART=file: file mode cannot type; use NETBOOT_ROUTE=env (the default: the one-shot is armed in U-Boot's env over ssh, nothing is typed), or a bridge BOARD_UART for the typed route" 2
    elif [ "$IMX95_HOOK" = 1 ]; then
        # the typed route's bounds: the image's run, the boot allowance, ssh
        imx95_bounds
        route='env'
    else
        [ "$src" = mmc ] || : "${NETBOOT_TFTP_LOG:?set NETBOOT_TFTP_LOG=the --log file of the TFTP server}"
        RUN_BOUND=${RUN_BOUND:-600}
        HOLD_MAX=${HOLD_MAX:-$((RUN_BOUND + 300))}
        route=env
    fi
    TOKEN=$(printf '%s' "$NAME-${IMG_SHA:0:16}-$(date +%s)" | tr -c 'A-Za-z0-9._-' '_')
    if [ "$src" = net ]; then file="yakogl/$TOKEN.bin"; else file="once-$TOKEN.bin"; fi
    meta token "$TOKEN"
    meta route "$route"
    note "$NAME: route $route source $src token $TOKEN"

    # 2. the TFTP server answers on port 69 at the address U-Boot will use (on
    #    the i.MX8MP and the i.MX 95 its log is the one given); then the board
    [ "$src" = net ] && nb_tftp_canary "$NETBOOT_SERVER" "$NETBOOT_TFTP_ROOT" "$TOKEN"
    if [ "$BOARD" != am62p ] && [ "$src" = net ]; then
        if [ "$DRY" = 1 ]; then
            echo "DRY host\$ grep 'done .*file=yakogl/canary-$TOKEN ' $NETBOOT_TFTP_LOG   # the canary must be in the log"
        else
            grep -q "done .*file=yakogl/canary-$TOKEN " "$NETBOOT_TFTP_LOG" 2>/dev/null ||
                die "NETBOOT_TFTP_LOG=$NETBOOT_TFTP_LOG has no 'done' line for the canary: it is not the log of the server on $NETBOOT_SERVER:69"
        fi
    fi
    # the i.MX8MP's and the i.MX 95's console (opt-in): the bridge or the device is probed before the board is touched
    [ "$UCAP" = 1 ] && pi4_uart_free
    # the iMX95's console file: a readable regular file (made when absent)
    if [ "$IMX95_HOOK" = 1 ]; then console_file_check; fi
    # the am62p's console file: the same check (am62p_file_capture follows it)
    if [ "$BOARD" = am62p ] && uart_is_file; then console_file_check; fi
    take_lock
    bget st 'systemctl is-system-running --wait >/dev/null 2>&1; cat /proc/uptime' || die "the board's Linux does not answer"
    common_prechecks
    # am62p ring console: python3 on the board, the ring's magic cleared
    [ "$AM62P_RING" = 1 ] && am62p_ring_prep
    # x2: no update on trial, the env saved and every UNDO line printed before any change
    [ "$BOARD" = x2 ] && x2_uboot_prechecks "$file"
    if [ "$BOARD" = imx8mp ]; then
        bget kx 'cat /sys/kernel/kexec_loaded /sys/kernel/kexec_crash_loaded   # both must be 0' $'0\n0'
        kx=${kx//$'\n'/}
        [ "$kx" = 00 ] || die "a kexec image is loaded on the board (kexec_loaded, kexec_crash_loaded = '$kx'): someone else's jump is pending"
    fi
    if [ "$DRY" = 1 ]; then
        b 'sudo -n fw_printenv   # env route: the install must match the library; yako_once and yako_default must be absent'
    else
        if [ "$route" = env ]; then
            st=$(check_install)
            [ "$st" = ok ] || die "the U-Boot hook is not installed as tools/uboot-netboot-lib.sh writes it ($st; 'install' upgrades a stale one)"
        fi
        pend=$(b 'sudo -n fw_printenv -n yako_once 2>/dev/null')
        [ -z "$pend" ] || die "a one-shot is already pending (yako_once=$pend); find its owner, or 'disarm'"
        # with a default set, the boot after the image is the default image, not Linux
        pend=$(b 'sudo -n fw_printenv -n yako_default 2>/dev/null')
        [ -z "$pend" ] || die "a permanent default is set (yako_default=$pend): the board would not come back to Linux ('nodefault')"
    fi
    if [ "$src" = mmc ]; then
        mmc_where
        if [ "$DRY" = 1 ]; then
            b "ls $STAGE_DIR/once-*.bin 2>/dev/null   # must print nothing"
        else
            st=$(b "ls $STAGE_DIR/once-*.bin 2>/dev/null")
            [ -z "$st" ] || die "$STAGE_DIR holds a one-shot image of a run that did not clean up ($st): look at it, or 'disarm'"
        fi
    fi

    # 3. the i.MX8MP record: cleared (and the selector), read back; the
    #    i.MX 95's in the BBM GPRs
    [ "$BOARD" = imx8mp ] && snvs_clear
    [ "$REC_SINK" = bbm ] && bbm_clear
    # x2: LPGPR1..3 through the record tool in the tmpfs (LPGPR0 kept)
    [ "$BOARD" = x2 ] && { x2_stage_tools snvs_lpgpr; lpgpr_clear; }

    # From here on any exit runs uboot_on_exit: it disarms an armed env and
    # removes an eMMC copy whose boot never came (MMC_STAGED, REBOOTED).
    ARMED=0
    REBOOTED=0
    UB_FILE=$file
    trap uboot_on_exit EXIT

    # 4. stage: served once, then renamed .served by the server (TFTP), or
    #    written to the eMMC (mmc); read back
    if [ "$PROBE" = 1 ]; then
        note "probe: $file is deliberately not staged"
    elif [ "$src" = mmc ]; then
        mmc_stage "$file"
    else
        act cp "$IMG" "$NETBOOT_TFTP_ROOT/$file"
        if [ "$DRY" = 1 ]; then
            echo "DRY host\$ sha256sum $NETBOOT_TFTP_ROOT/$file   # must be $IMG_SHA"
        else
            [ "$(sha256sum "$NETBOOT_TFTP_ROOT/$file" | cut -d' ' -f1)" = "$IMG_SHA" ] ||
                { rm -f "$NETBOOT_TFTP_ROOT/$file"; die "the staged copy reads back different"; }
            meta staged "TFTP root $file, read back equal"
        fi
    fi

    # 5. the capture, before anything can print (AM62P; the i.MX8MP and the i.MX 95 only with BOARD_UART set)
    if [ "$UCAP" = 1 ]; then imx8mp_capture_start "$src" "$file"; fi
    # the iMX95's console file: its bytes from here on are this run's
    if [ "$IMX95_HOOK" = 1 ]; then console_file_start; fi
    if [ "$AM62P_RING" = 1 ]; then
        note "$NAME: no console capture: the console is the image's RAM ring, read after the cycle"
    elif [ "$BOARD" = am62p ] && uart_is_file; then
        # the leased console's file: followed, no bridge opened (env route only)
        am62p_file_capture "$src" "$file"
    elif [ "$BOARD" = am62p ]; then
        # the typed route's one command line (TFTP only): the installed hook's
        # yako_net with its three variables written out, then "boot" when the
        # fetch fails
        if [ "$route" = typed ]; then
            uart_is_rfc2217 && die "NETBOOT_ROUTE=typed types through the bridge protocol; an rfc2217:// BOARD_UART has no typed client (use the env route)" 2
            net=${YAKO_NET//'${yako_addr}'/$YAKO_ADDR}
            net=${net//'${yako_server}'/$NETBOOT_SERVER}
            net=${net//'${yako_file}'/$file}
            typed_line="echo yakogl-netboot: once=$TOKEN; echo yakogl-netboot: typed; $net; boot"
        fi
        if [ "$DRY" = 1 ] && [ "$route" = typed ]; then
            echo "DRY host\$ python3 tools/am62p_netboot_uart.py typed $(uart_shown) <rundir>/console.raw <rundir>/console.ts '<line>' 2> <rundir>/typed.log &"
            echo "    line (${#typed_line} bytes): $typed_line"
        elif [ "$DRY" = 1 ]; then
            echo "DRY host\$ python3 tools/$(uart_is_rfc2217 && echo uart_rfc2217.py || echo am62p_netboot_uart.py) capture $(uart_shown) <rundir>/console.raw <rundir>/console.ts &"
        else
            if [ "$route" = typed ]; then
                python3 "$HERE/am62p_netboot_uart.py" typed "$BOARD_UART" "$RD/console.raw" "$RD/console.ts" "$typed_line" \
                    2> "$RD/typed.log" &
            else
                uart_cli_set
                if uart_is_rfc2217; then
                    "${UART_CLI[@]}" capture "$BOARD_UART" "$RD/console.raw" "$RD/console.ts" "${UART_TAIL[@]}" 2> >(scrub >&2) &
                else
                    "${UART_CLI[@]}" capture "$BOARD_UART" "$RD/console.raw" "$RD/console.ts" &
                fi
            fi
            CAP=$!
            sleep 3
            if ! kill -0 "$CAP" 2>/dev/null; then
                CAP=
                # (an eMMC copy is removed by uboot_on_exit)
                [ "$src" = net ] && rm -f "$NETBOOT_TFTP_ROOT/$file"
                die "the UART capture ended at once (bridge busy or unreachable). A leased console's MCP holds the bridge: run with BOARD_UART=file:<path> (or BOARD_CONSOLE_LOG=<path>) and append the MCP's serial_read replies to that file through tools/console_unescape.py --json ('The am62p console file' in tools/board.sh's header)"
            fi
        fi
    fi

    # x2, X2_KEEP_KEY=1: the lease key persisted for the reboot (its UNDO
    # first); an exit before the reboot puts the persisted copy back
    [ "$BOARD" = x2 ] && x2_key_keep
    # 6. arm: one env write, read back. Until the reboot is issued, any exit
    #    disarms, so an armed env never outlives this script.
    if [ "$route" = env ]; then
        if [ "$src" = net ]; then
            printf 'yako_once=%s\nyako_src=net\nyako_file=%s\nyako_server=%s\n' "$TOKEN" "$file" "$NETBOOT_SERVER" > "$TMP/arm"
        else
            printf 'yako_once=%s\nyako_src=mmc\nyako_file=%s\n' "$TOKEN" "$UB_DIR/$file" > "$TMP/arm"
        fi
        if [ "$src" = net ]; then arm_undo yako_once yako_src yako_file yako_server; else arm_undo yako_once yako_src yako_file; fi
        [ "$BOARD" = x2 ] && x2_hook_says "$UB_DIR/$file"
        if [ "$DRY" = 0 ]; then ARMED=1; fi
        setenv_script "$TMP/arm" || die "fw_setenv (arm) failed" 5
        if [ "$DRY" = 0 ]; then
            back=$(b 'sudo -n fw_printenv -n yako_once')
            [ "$back" = "$TOKEN" ] || die "read-back of yako_once: '$back', not '$TOKEN'" 5
        fi
    else
        note "$NAME: typed route: nothing is written to the env"
    fi
    meta t_arm "$(date +%s)"

    # 7. reboot; the ssh session ends with it
    b 'sync; sudo -n systemctl reboot' || true
    ARMED=0   # the board owns the one-shot now; U-Boot clears it
    REBOOTED=1
    T_REBOOT=$(date +%s)
    meta t_reboot "$T_REBOOT"
    if [ "$DRY" = 1 ] && [ "$IMX95_HOOK" = 1 ]; then
        echo "DRY host\$ read the console file $(uart_shown)'s new bytes into <rundir>/console.raw and console.txt every 5 s until python3 -I tools/imx95_uboot_console.py scan <rundir>/console.raw --back (Linux from a new cycle): the image's run <= $RUN_BOUND s (RUN_BOUND) + $IMX95_BOOT_ALLOW s for the reboot, U-Boot and the load, <= $cyc s from the reboot; then ssh from a new boot, <= $RETURN_BOUND s more; the file read once more"
        b 'fw_printenv -n yako_once   # disarm: must print nothing (the hook cleared it before the load); else fw_setenv yako_once, rc 6'
        bbm_sh read
        echo "    (into <rundir>/bbm.txt: the record read back after the cycle)"
        [ "$PROBE" = 0 ] && b "rm -f $STAGE_DIR/$file   # disarm: the staged copy removed, read back absent"
        # shellcheck disable=SC2016  # $er is expanded (the outer quotes are double)
        echo "DRY host\$ python3 -I tools/imx95_uboot_console.py scan <rundir>/console.raw${er:+ --end-re '$er'}   # the boot verdict; the record (bbm.txt, else the console's yk-record: lines) the result"
        exit 0
    fi
    if [ "$DRY" = 1 ]; then
        if [ "$AM62P_RING" = 1 ]; then
            echo "DRY host\$ wait until ssh answers from a new boot (boot_id not the one read before the run), <= $((RUN_BOUND + RETURN_BOUND)) s from the reboot (RUN_BOUND $RUN_BOUND + RETURN_BOUND $RETURN_BOUND); an old boot_id until then is rc 5"
        elif [ "$BOARD" = am62p ]; then
            echo "DRY host\$ wait until a kernel starts after the cycle in <rundir>/console.ts (<= $RUN_BOUND s from the reboot), then ssh (<= $RETURN_BOUND s more)$(uart_is_file && echo "; then follow stopped, reading $(uart_shown) once more")"
        else
            echo "DRY host\$ wait until ssh answers from a new boot (uptime < time since the reboot), <= $RUN_BOUND s"
        fi
        b 'sudo -n fw_printenv -n yako_once   # must print nothing'
        if [ "$BOARD" = imx8mp ]; then
            b "sudo -n od -A n -t x4 $NV"
        fi
        [ "$REC_SINK" = bbm ] && bbm_sh read
        [ "$BOARD" = x2 ] && { x2_stage_tools snvs_lpgpr; b "$X2_DIR/snvs_lpgpr   # LPGPR1..3 into <rundir>/snvs.txt"; }
        if [ "$BOARD" != am62p ] && [ "$src" = net ]; then
            echo "DRY host\$ grep ' file=$file ' $NETBOOT_TFTP_LOG > <rundir>/tftp.txt"
        fi
        if [ "$AM62P_RING" = 1 ]; then
            echo "DRY board\$ sudo -n python3 - read $(am62p_ring_hex "$AM62P_RING_ADDR") $(am62p_ring_hex "$AM62P_RING_SIZE") < (the ring reader: mmap of /dev/mem) > <tmp>/ramlog.bin   # the region raw"
            echo "DRY host\$ python3 -I tools/probes/stm32mp257f_dk/ramlog/ramlog_decode.py <tmp>/ramlog.bin > <rundir>/console.txt   # exit 3 no ring (magic, version), 4 truncated; '[ramlog: N bytes lost]' wrapped: each a failure"
        fi
        if [ "$src" = mmc ] && [ "$PROBE" = 0 ]; then
            b "sudo -n rm -f $STAGE_DIR/$file"
            [ "$STAGE_BOOT" = 1 ] && b "sudo -n rmdir $STAGE_DIR"
        fi
        echo "DRY host\$ the verdict line from the run directory (yakogl-tools record)"
        exit 0
    fi

    # 8. the cycle is over
    if [ "$AM62P_RING" = 1 ]; then
        # no console to scan: ssh from a new boot (boot_id changed)
        am62p_ring_wait
    elif [ "$BOARD" = am62p ]; then
        # the capture's scan says the log has a kernel start after the first SPL,
        # and either no image ran or the image's reset came before it
        until python3 "$HERE/am62p_netboot_uart.py" scan "$RD/console.ts" --back 2>/dev/null; do
            if [ $(($(date +%s) - T_REBOOT)) -gt "$RUN_BOUND" ]; then break; fi
            sleep 5
        done
        until timeout 8 ssh "${SSH_OPTS[@]}" -o ConnectTimeout=5 "$BOARD_HOST" true 2>/dev/null; do
            if [ $(($(date +%s) - T_REBOOT)) -gt $((RUN_BOUND + RETURN_BOUND)) ]; then rcc=5; break; fi
            sleep 5
        done
    elif [ "$IMX95_HOOK" = 1 ]; then
        # the console file shows Linux from a new cycle (the scan's --back);
        # a file that stays silent is waited for once, up to the bound, and
        # recorded as such: the verdict then says not_started, never done
        until console_from_file; imx95_con scan "$RD/console.raw" --back 2>/dev/null; do
            if [ $(($(date +%s) - T_REBOOT)) -gt "$cyc" ]; then
                meta cycle "no Linux from a new cycle in the console file within $cyc s ($(stat -c %s "$RD/console.raw" 2>/dev/null || echo 0) bytes read)"
                break
            fi
            sleep 5
        done
        while :; do
            el=$(($(date +%s) - T_REBOOT))
            up=$(timeout 8 ssh "${SSH_OPTS[@]}" -o ConnectTimeout=5 "$BOARD_HOST" 'cut -d. -f1 /proc/uptime' 2>/dev/null)
            if [ -n "$up" ] && [ "$up" -lt "$el" ]; then break; fi
            if [ "$el" -gt $((cyc + RETURN_BOUND)) ]; then rcc=5; break; fi
            sleep 5
        done
        [ -n "$up" ] && meta up "$up"
    else
        # a NEW boot answers: its uptime is shorter than the time since the reboot
        while :; do
            sleep 5
            el=$(($(date +%s) - T_REBOOT))
            up=$(timeout 8 ssh "${SSH_OPTS[@]}" -o ConnectTimeout=5 "$BOARD_HOST" 'cut -d. -f1 /proc/uptime' 2>/dev/null)
            if [ -n "$up" ] && [ "$up" -lt "$el" ]; then break; fi
            if [ "$el" -gt "$RUN_BOUND" ]; then rcc=5; break; fi
        done
        [ -n "$up" ] && meta up "$up"
    fi
    meta t_back "$(date +%s)"

    # 9. the one-shot must be gone; then what the server and the record say
    if [ "$rcc" != 5 ]; then
        meta back 1
        [ "$BOARD" = x2 ] && { x2_key_restore "the return" || true; }
        left=$(b 'sudo -n fw_printenv -n yako_once 2>/dev/null')
        if [ -n "$left" ]; then
            note "yako_once is still '$left' after the cycle: disarming" >&2
            b 'sudo -n fw_setenv yako_once'
            rcc=6
        fi
        arm_restore
    fi
    [ -n "$rcc" ] && meta rc_cycle "$rcc"
    [ "$BOARD" = x2 ] && [ "$rcc" = 5 ] && x2_needs_person
    stop_cap
    if [ "$IMX95_HOOK" = 1 ]; then console_from_file final; fi
    if [ "$BOARD" = x2 ]; then
        x2_uboot_record
    elif [ "$BOARD" = imx8mp ] || [ "$BOARD" = imx95 ]; then
        if [ "$src" = net ]; then
            grep -F " file=$file " "$NETBOOT_TFTP_LOG" > "$RD/tftp.txt" 2>/dev/null
            [ -s "$RD/tftp.txt" ] || rm -f "$RD/tftp.txt"
        fi
        if [ "$BOARD" = imx8mp ]; then snvs_read > "$RD/$REC_FILE"; else bbm_read > "$RD/$REC_FILE"; fi
        [ -s "$RD/$REC_FILE" ] && [ "$(wc -w < "$RD/$REC_FILE")" = 4 ] || rm -f "$RD/$REC_FILE"
        if [ "$UCAP" = 1 ] && uart_is_bridge; then console_from_ts; fi
    elif [ "$AM62P_RING" = 1 ]; then
        # the ring, once Linux is back from a new boot
        if [ "$rcc" != 5 ]; then am62p_ring_read; else meta ramlog not_read; fi
    else
        console_from_ts
    fi
    if [ "$src" = net ] && [ -f "$NETBOOT_TFTP_ROOT/$file" ]; then
        note "the image was never fetched; removed from the TFTP root" >&2
        rm -f "$NETBOOT_TFTP_ROOT/$file"
    fi
    if [ -n "${MMC_STAGED:-}" ]; then
        if [ "$rcc" = 5 ]; then
            meta cleanup "not done: Linux not back ($MMC_STAGED left on the eMMC)"
        elif b "${SU}rm -f $MMC_STAGED && ! test -e $MMC_STAGED" && { [ "$STAGE_BOOT" = 0 ] || b "${SU}rmdir $STAGE_DIR && ! test -e $STAGE_DIR"; }; then
            meta cleanup "$MMC_STAGED removed (read back)"
        else
            meta cleanup "$MMC_STAGED NOT removed"
            note "warning: $MMC_STAGED was not removed" >&2
        fi
    fi
    finish
}

# ---- default / nodefault: the permanent boot (docs/standalone-boot.md) ---------------
uboot_default() {
    local st got w
    if [ "$DRY" = 0 ]; then
        st=$(check_install)
        [ "$st" = ok ] || die "the U-Boot hook is not installed as tools/uboot-netboot-lib.sh writes it ($st): 'install' first"
        st=$(b 'sudo -n fw_printenv -n yako_once 2>/dev/null')
        [ -z "$st" ] || die "a one-shot is pending (yako_once=$st); find its owner, or 'disarm'"
    else
        b 'sudo -n fw_printenv   # the install must match the library; yako_once must be absent'
    fi
    [ "$BOARD" = x2 ] && x2_uboot_prechecks default.bin yako_default yako_default_left
    mmc_where
    mmc_stage default.bin
    {
        printf 'yako_default=%s\n' "$UB_DIR/default.bin"
        # the count goes in the same write: never a moment with an unbounded default
        if [ "$BOOTS_N" = forever ]; then printf 'yako_default_left=\n'; else printf 'yako_default_left=%s\n' "$BOOTS_N"; fi
    } > "$TMP/default"
    setenv_script "$TMP/default" || die "fw_setenv failed; the env is as it was (one write)" 5
    w="$UB_DIR/default.bin"
    [ "$BOOTS_N" = forever ] || w+=$'\n'"$BOOTS_N"
    bget got 'sudo -n fw_printenv -n yako_default; sudo -n fw_printenv -n yako_default_left 2>/dev/null' "$w"
    [ "$got" = "$w" ] || die "read-back of yako_default and its count: '$got', not '$w'" 5
    if [ "$BOOTS_N" = forever ]; then
        note "default set: from the next boot on, U-Boot loads $UB_DIR/default.bin from mmc $NB_MMC at every boot. Nothing was rebooted."
    else
        note "default set for $BOOTS_N boots: U-Boot loads $UB_DIR/default.bin at each of the next $BOOTS_N boots, then deletes the default and boots Linux. Nothing was rebooted."
    fi
}

uboot_nodefault() {
    local got
    printf 'yako_default=\nyako_default_left=\n' > "$TMP/nodefault"
    setenv_script "$TMP/nodefault" || die "fw_setenv failed" 5
    bget got 'sudo -n fw_printenv -n yako_default 2>/dev/null' ''
    [ -z "$got" ] || die "yako_default is still '$got'" 5
    b "sudo -n rm -f $STAGE_DIR/default.bin"
    note "no default: U-Boot boots the saved bootcmd (Linux) again"
}
