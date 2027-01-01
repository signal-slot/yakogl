# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# tools/board/imx8mn.sh - the NXP i.MX 8M Nano EVK (8MNANOD4-EVK, i.MX8MN,
# Vivante GC7000UL rev 0x6203), for tools/board.sh: its facts
# (hook_imx8mn_facts) and its own steps and functions. SOURCE it: board.sh
# sources every tools/board/*.sh after the arguments; at the top level it only
# defines functions and sets its own variables.
#
# imx8mn is the i.MX 8M Nano EVK under NXP's demo image (Linux 6.18.20_2.0.0,
# U-Boot lf_v2026.04 from eMMC boot partition 1; docs/notes/pre-study-imx8mn-evk.md).
# The farm reaches it through its serial console only: no ssh to its Linux is
# registered, and U-Boot has no USB. So every step of this runner goes through
# the console, and none through ssh:
#
#   tools/board.sh [--dry-run] imx8mn status
#   tools/board.sh [--dry-run] imx8mn probe <logdir>
#   tools/board.sh [--dry-run] imx8mn run <image> <logdir> [name]
#   tools/board.sh [--dry-run] imx8mn run --staged [--selector N] <image> <logdir> [name]
#   tools/board.sh [--dry-run] imx8mn linux
#   tools/board.sh imx8mn tally <rundir> | facts <NAME>...
#   tools/board.sh [--dry-run] imx8mn stage [--table] <zephyr.bin> [N] | arm [N] | disarm
#   TREE_IMAGE=<zephyr.bin> tools/board.sh [--dry-run] imx8mn tree [--jog] <table> <outdir>
#
# Its one backend is uboot-loady: the image is sent into RAM over the console
# with U-Boot's own `loady` (YMODEM), the one route of the note's section 5
# that needs no server on the farm and writes nothing to the board's storage.
# The console driver is the Python program below (IMX8MN_PY, run as
# imx8mn_py): it reaches U-Boot's prompt, types only the lines its allow-list
# takes, sends the image and reads the console into the run directory.
#
# The boot chain. Two are known, and the driver tells them apart by what the
# console shows:
#   the old one   U-Boot SPL, U-Boot ("Hit any key to stop autoboot", 2 s),
#                 NXP's Linux;
#   the jog one   (on the board since 2026-12-28,
#                 tools/cts/log/2026-12-28-imx8mn-display-b5b51ed7) U-Boot SPL,
#                 a small U-Boot that starts a Zephyr image, "the jog image",
#                 whose lines start "jog:". Only when keys arrive early does the
#                 small U-Boot print "jog: full U-Boot" and start a second, full
#                 U-Boot (bootdelay 0) that stops at its prompt. That U-Boot's
#                 bootcmd runs jog_boot, so `boot` there starts the jog image;
#                 NXP's Linux is `run linux_bootcmd`.
#
# Reaching the prompt. With IMX8MN_FROM=linux (the default) the driver sends
# Ctrl-C, then (only when nothing answered) one CR, and reads what the console
# is at:
#   a Linux login ("imx8mnevk login: ")  -> "root" (no password is asked), then
#   a root shell                         -> "reboot" (a clean reboot). On the
#                                            jog chain a warm reboot starts the
#                                            jog image: verdict=jog_started;
#   U-Boot's prompt ("u-boot=> ")        -> used as it is (no CR is ever sent
#                                            there: an empty line repeats the
#                                            last command);
#   "Hit any key to stop autoboot"       -> a space every 0.25 s until the
#                                            prompt shows;
#   the jog image (a line "jog: ...")    -> state=jog: rc 3, nothing typed; it
#                                            takes a power cycle with
#                                            IMX8MN_FROM=power;
#   nothing                              -> the board does not answer: rc 5,
#                                            nothing was typed but Ctrl-C/CR.
# With IMX8MN_FROM=power the session that holds the lease starts the command
# first and then calls its power tool (resource imx8m-nano-evk-power,
# power_cycle). The driver sends a space and Ctrl-C every 0.1 s, never a CR, from
# before the power cycle on: the console's output can arrive so late that keys
# sent only after "U-Boot SPL " miss the first U-Boot's short window. What the
# console shows is judged only from "U-Boot SPL " on (<= IMX8MN_WAIT s), so lines
# the jog image printed before the power cycle do not end the start. The keys
# stop at "jog: full U-Boot" (that U-Boot stops at its prompt by itself) or at the
# prompt, which must answer one more Ctrl-C. This works on both chains. The
# recorded cold starts of the jog chain were not all caught: when the jog image
# starts instead, the driver stops at once (event jog_started,
# verdict=jog_started, rc 5), and the session does the same again. This runner
# never switches power itself.
#   A console that drops before U-Boot SPL (events console_dropped,
# console_reopened) is opened again until IMX8MN_WAIT runs out, into the same
# record. The line "U-Boot SPL" may be lost in the drop, so on the new connection
# the two later lines that only a boot prints, "U-Boot 20<yy>." and "jog: full
# U-Boot", count as well (event boot_seen). Known gap: when those are lost too,
# the board may sit at its prompt or at the jog image and the start ends as
# no_autoboot; a prompt or a jog line alone may be from before the power cycle.
# A loss after that, and a console that cannot be opened at the start, end the run.
#
# Going to Linux from the prompt (the probe's end, a transfer that failed, the
# verb linux). Both ways NXP's Linux normally starts, "run linux_bootcmd" and the
# old chain's "boot", run U-Boot's boot scan, which takes an armed /boot.scr and
# so starts our image (docs/notes/pre-study-imx8mn-evk.md, section 2.2). So the
# read-only "fatls mmc 2:1" comes first (event boot_scr):
#   no /boot.scr    "printenv linux_bootcmd"; when it shows the variable, "run
#                   linux_bootcmd", otherwise "boot";
#   /boot.scr       the same boot without its scan: "printenv bsp_bootcmd", which
#                   must load NXP's kernel and name no script or scan, then "run
#                   sr_ir_v2_cmd" and "run bsp_bootcmd". /boot.scr and its count
#                   stay as they are: disarm removes them from that Linux;
#   no whole list, or another bsp_bootcmd: nothing is started (event
#                   linux_refused), the board stays at the prompt.
# A counted table's boots start from `reboot` (tree), not from here.
#
# linux: NXP's Linux at its login, which stage, arm, disarm and tree need. At a
# login or a root shell it is there already and nothing is typed (a reboot
# would lose it on the jog chain); otherwise the prompt is reached as above,
# Linux started and its login awaited (RETURN_BOUND). Writes nothing and keeps
# no record; rc 0 only with Linux up, 5 when the power must be cycled (again), 3
# when it was not started (the jog image runs, or linux_refused above).
#
# probe <logdir>: read-only. At the prompt it types version, bdinfo, printenv,
# mmc list, "mmc dev 2" (the eMMC, U-Boot's mmc 2) and mmc part, saves each
# answer into the run directory (uboot-read-<n>-<command>.txt, and
# uboot-reads.txt), then goes to Linux (above) and waits for its login prompt.
# No saveenv, no setenv, no write to storage; verdict=probe_ok when every read
# was answered, the boot was typed and Linux came back.
#
# run <image> <logdir> [name]: one boot of the image, nothing persistent
# written. At the prompt: "loady YAKO_ADDR" and the image sent by YMODEM-1K
# (measured over the bridge 6.1 KB/s, YMODEM's stop-and-wait: a 4 MiB image
# takes about 11 min; the transfer's bound is that rate with a margin, the
# driver's bound()), U-Boot's "## Total Size" must be
# the image's size, "crc32 YAKO_ADDR SIZE" must be the host's CRC-32, then
# "dcache off", "icache off", "go YAKO_ADDR". A size or CRC that does not match
# (or a transfer that fails: CAN sent) goes to Linux instead. After the go the
# console is read until U-Boot SPL starts again (the image's own reset:
# RUN_BOUND, 600 s) and the board is back (RETURN_BOUND, 300 s; the driver
# types nothing then): NXP's login (event linux_back) or, on the jog chain, the
# jog image (event jog_back); meta.txt's back_to says which. The run changes
# neither the boot chain nor U-Boot's environment, so any reset, the farm's
# power cycle included, starts what the board starts by itself: there is
# nothing to undo.
#
# run --staged [--selector N] <image> <logdir> [name]: the same run of the image
# `stage` left on the eMMC, without boot.scr: instead of the YMODEM transfer
# "fatload mmc 2:1 YAKO_ADDR /yakogl/zephyr.bin", whose "N bytes read" must be
# the size of <image> on the host, then the same crc32, caches and go. A file
# that is missing (verdict=staged_missing) or differs (size_mismatch,
# crc_mismatch) goes to Linux instead of the go. It only reads the eMMC:
# /yakogl/left is neither read nor counted. With --selector N (0..98) the dEQP
# table's entry N is given to the image as imx8mn-boot.cmd gives it: SNVS LPGPR1
# (0x30370094) = 0 and LPGPR2 (0x30370098) = 0x53450000 | N, by mw.l after the
# CRC, each read back by md.l; words that do not read back are
# verdict=selector_mismatch, no go. The image must be built with
# CONFIG_GC_COMMON_RESULT_SNVS_KEEP_LPGPR0 to see it. Without --selector the
# registers are not touched. So one staged table image runs one entry per power
# cycle. The watchdog check, the end line, the bounds after the go, the record
# and the verdict line are the run's; meta.txt has image_from (the eMMC) and
# selector.
#
# tree <table> <outdir> is for the old chain (boot.scr counts the entries, each
# image's reset starts the next). tree --jog <table> <outdir> is for the jog
# chain, where a reset starts the jog image: the image is staged once, boot.scr
# is never written, and every entry is one `run --staged --selector N` after a
# power cycle. This runner cannot switch the power: when its console is open and
# it waits for U-Boot SPL it prints, at the start of a line of its stdout,
#   imx8mn-power-cycle: entry=e03 cycle=1/5 within=300s
# and the session that holds the lease calls power_cycle once for each such line
# and for nothing else (entry=stage and entry=disarm: the way to NXP's Linux
# before the first entry and after the last). A cycle that does not start the
# image (the jog image came up, no SPL within IMX8MN_WAIT, ...) is followed by
# the next line, at most 5 (IMX8MN_CYCLES) an entry; an entry whose image
# started is never run again, a hang included. The same command with the same
# <outdir>, image and table continues a session that stopped (imx8mn_tree_jog).
#
# run, both forms: the image must arm a watchdog ("board: watchdog armed", the board layer's
# literal; NETBOOT_NO_WATCHDOG=1 overrides, deliberately): without one a hang
# holds the board until the power is cycled. The window YAKO_ADDR..LOAD_END
# (0x60000000..0x70000000, 256 MiB) lies in DRAM bank 1, clear of OP-TEE
# (0x56000000..0x57ffffff), the loadaddr 0x40400000 NXP's boot uses and
# U-Boot's relocated copy and frame buffer at the top of DRAM; the Zephyr
# board's zephyr,sram must be that window (the 'zephyr-board' item).
#
# The record: <logdir>/<YYYYMMDD-HHMM>-<name>-<sha8|probe>/ with meta.txt,
# console.raw (the console's bytes, the YMODEM replies included),
# console.ts ("<unix time> <line>"), console.txt (derived), events.log (the
# driver's steps, "imx8mn: <unix time> <event> [detail]"), the probe's reads,
# and INDEX.txt; the verdict line is verdict.sh's (boot=uboot-loady, a row),
# its boot_verdict the driver's scan of events.log, its records and result
# line read from the image's own part of the console (console.image.txt: from
# the 'go' to the next U-Boot SPL; console.txt stays whole). Write the log
# directory under records/ (gitignored); the slice for the tree is made from it.
#
# Environment (no default for a machine or an address):
#   BOARD_UART    the console: host:port of a raw TCP serial bridge (one
#                 client; "busy" is another client), rfc2217://host:port
#                 (negotiated through tools/uart_rfc2217.py at 115200 8N1), or
#                 a local serial device. IMX8MN_UART is read too. The farm's
#                 adapter serial-imx8m-nano carries the A53 console (UART2,
#                 ttymxc1, 115200 8N1) on its second interface. Never printed
#                 or recorded (<BOARD_UART>). The farm's console file mode
#                 (BOARD_UART=file:) is not taken: YMODEM needs the line.
#   IMX8MN_FROM   linux (default): reach U-Boot from what the console shows;
#                 power: send keys through a power cycle the session starts
#                 after this command, until the prompt
#   IMX8MN_WAIT   seconds from the reboot to the autoboot line, or with power
#                 from the start to U-Boot SPL (300)
#   RUN_BOUND, RETURN_BOUND  seconds from the go to the image's end line (a
#                 hang bound per image kind, imx8mn_kind: glmark2 800, dEQP
#                 720 (one entry a boot), gl_test and others 600; an
#                 override), RESET_GRACE
#                 (120) from the end line to U-Boot SPL, and from the boot or
#                 SPL to the login prompt or the jog image (300)
#   IMX8MN_CONSOLE_WAIT  seconds a console bridge that answers "busy" is tried
#                 again (0; tree --jog sets 30: it opens the console anew for
#                 every entry, and the bridge was seen busy 0.4 s after our own
#                 last connection closed,
#                 tools/cts/log/2026-12-27-imx8mn-gles2-6a32cc26)
#   IMX8MN_ASK    set by tree --jog for its steps: the entry and the cycle of the
#                 imx8mn-power-cycle line
#   BOARD_LOCK    the host lock (default /run/user/<uid>/yakogl-locks/
#                 board-imx8mn.lock); LOCK_WAIT, HOLD_MAX as board_lock.sh
#   NETBOOT_NO_WATCHDOG  1: run an image without the watchdog marker

# hook_imx8mn_facts: what differs on this board from board.sh's defaults
hook_imx8mn_facts() {
    # the console-only one-shot (the header above)
    BOOTS="uboot-loady"
    # no U-Boot hook and no staging on the eMMC: the image comes over the console
    NB_MMC=-
    # the load, link and go window: DRAM bank 1, 256 MiB (the header)
    YAKO_ADDR=0x60000000; LOAD_END=0x70000000
    # no board layer of this board yet: its literal is the board layer's
    MARKER='board: watchdog armed'
    NB_WATCHDOG="the image's watchdog"
    # root logs in on the console; there is no ssh and no sudo
    SU=
    NO_CONSOLE_WHY="BOARD_UART was not set"
    END_RE_DEFAULT=
    LEGACY_RE='^(deqp: summary: |gl_test: all: )'
    TREE_RETRIES_DEFAULT=0
    # U-Boot's eMMC (mmc 2: boot partition 1 holds the boot image, mmc 2:1
    # the FAT partition NXP's bootcmd loads from); the probe reads its table
    IMX8MN_MMC_DEV=2
}

# hook_imx8mn_verbs: the console route's verbs; every other one is refused
hook_imx8mn_verbs() {
    case "$VERB" in
    status | probe | run | linux | tally | stage | arm | disarm | tree) ;;
    *)
        echo "board.sh imx8mn: '$VERB' is refused: the i.MX 8M Nano EVK's route is the console one-shot (status, probe <logdir>, run [--staged [--selector N]] <image> <logdir> [name], linux, tally <rundir>, stage [--table] <zephyr.bin> [N], arm [N], disarm, TREE_IMAGE=<zephyr.bin> tree [--jog] <table> <outdir>); it writes no boot command, no default and no U-Boot environment (tools/board/imx8mn.sh)" >&2
        exit 2
        ;;
    esac
    case ${IMX8MN_FROM:-linux} in
    linux | power) ;;
    *) echo "board.sh imx8mn: IMX8MN_FROM='$IMX8MN_FROM': linux (the default) or power (wait for U-Boot SPL of a power cycle)" >&2; exit 2 ;;
    esac
}

# hook_imx8mn_dispatch: verdict.sh learns this backend; status, probe and run
# are this file's (no ssh: board.sh's cmd_run and cmd_status are not used)
hook_imx8mn_dispatch() {
    imx8mn_verdict_learn
    case "$VERB" in
    status) imx8mn_status; exit $? ;;
    linux) imx8mn_linux "$@"; exit $? ;;
    probe | run) imx8mn_run "$@"; exit $? ;;
    stage | arm | disarm) imx8mn_files "$@"; exit $? ;;
    tree) imx8mn_tree "$@"; exit $? ;;
    esac
}

# imx8mn_verdict_learn: verdict_line (tools/board/lib/verdict.sh) gives a
# backend it does not know bv=unknown_boot; for uboot-loady that word is
# replaced by imx8mn_bv's, and everything after it (the record or the legacy
# result line, the resets, the line itself) stays verdict.sh's. Refused when
# verdict.sh no longer has the word (a silent miss would read every run as
# unknown_boot). records_console is redefined too (imx8mn_own_console).
imx8mn_verdict_learn() {
    local body
    body=$(declare -f verdict_line)
    [[ $body == *'bv=unknown_boot'* ]] ||
        die "tools/board/lib/verdict.sh's verdict_line has no 'bv=unknown_boot' any more: tools/board/imx8mn.sh (imx8mn_verdict_learn) must follow it" 2
    eval "${body/bv=unknown_boot/if [ \"\$boot\" = uboot-loady ]; then imx8mn_bv \"\$dir\"; else bv=unknown_boot; fi}"
    records_console() { imx8mn_own_console "$1"; }
}

# imx8mn_own_console DIR: the image's own part of DIR's console, written to
# DIR/console.image.txt, whose path is printed: from the typed 'go' to the first
# 'U-Boot SPL ' at a line's start after it (the image's reset, or the
# watchdog's), or to the end without one. After that reset the jog chain starts
# the jog image, which prints yk-record: lines of its own. Without a 'go' the
# file is empty. console.txt stays whole.
imx8mn_own_console() {
    local c=$1/console.txt
    [ -f "$c" ] || [ ! -f "$1/console.ts" ] || c=$1/console.ts
    if [ -f "$c" ]; then
        tr -d '\0' < "$c" | awk '
            /^([0-9][0-9:.]* )?u-boot=> go 0x/ { ran = 1 }
            ran && /^([0-9][0-9:.]* )?U-Boot SPL / { over = 1 }
            ran && !over' > "$1/console.image.txt"
    fi
    echo "$1/console.image.txt"
}

# imx8mn_bv DIR: verdict_line's bv (and rcc, verdict, scan, console, its
# locals) of an imx8mn run: the driver's scan of events.log, and the console
# cut to the image's own part, which is all that the records, the result line
# and the legacy scan are read from
imx8mn_bv() {
    local d=$1 p=()
    [ "$(mget probe "$d")" = 1 ] && p=(--probe)
    console=$(imx8mn_own_console "$d")
    scan=$(imx8mn_py scan "$d/events.log" "${p[@]+"${p[@]}"}" 2>/dev/null)
    bv=$(sed -n 's/^imx8mn-scan: verdict=\([a-z_]*\).*/\1/p' <<<"$scan")
    bv=${bv:-scan_failed}
    if [ "$(mget back "$d")" != 1 ]; then rcc=${rcc:-5}; fi
    if [ "${p[0]:-}" = --probe ]; then verdict=$bv; fi
}

# imx8mn_uart: BOARD_UART (or IMX8MN_UART), checked; the dry run names it <BOARD_UART>
imx8mn_uart() {
    BOARD_UART=${BOARD_UART:-${IMX8MN_UART:-}}
    if [ "$DRY" = 1 ]; then IMX8MN_UART_SHOWN='<BOARD_UART>'; return 0; fi
    IMX8MN_UART_SHOWN='<BOARD_UART>'
    [ -n "$BOARD_UART" ] ||
        die "no console: set BOARD_UART (or IMX8MN_UART) to host:port of the serial bridge, rfc2217://host:port or a local serial device; nothing was done on the board" 2
    case "$BOARD_UART" in
    file:*) die "BOARD_UART=file: is not taken on imx8mn: the image goes over the console line by YMODEM, which a console file cannot carry" 2 ;;
    /* | rfc2217://?*:[0-9]* | [!/:]*:[0-9]*) ;;
    *) die "BOARD_UART: host:port, rfc2217://host:port or a device path (/dev/...)" 2 ;;
    esac
}

# imx8mn_lock: the host lock (board_lock.sh, bounded at both ends); the farm's
# lease of the console serialises the hosts, and the bridge takes one client
imx8mn_lock() {
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ . driver/tools/kexec-zephyr/board_lock.sh   # BOARD_LOCK=${BOARD_LOCK:-/run/user/<uid>/yakogl-locks/board-imx8mn.lock}, HOLD_MAX=$HOLD_MAX"
        return 0
    fi
    # a step of `tree` (stage, arm, disarm): the tree, our parent, holds the
    # lock for the whole session
    if [ -n "${IMX8MN_TREE_LOCK:-}" ] && [ "$IMX8MN_TREE_LOCK" = "$PPID" ]; then return 0; fi
    if [ -z "${BOARD_LOCK:-}" ]; then
        BOARD_LOCK=/run/user/$(id -u)/yakogl-locks/board-imx8mn.lock
        mkdir -p -m 700 "${BOARD_LOCK%/*}" 2>/dev/null || die "cannot make ${BOARD_LOCK%/*} for the board lock" 2
    fi
    # shellcheck source=/dev/null
    . "$REPO/driver/tools/kexec-zephyr/board_lock.sh"
}

# imx8mn_record_check: the board's present storage was recorded before any
# write (docs/notes/pre-study-imx8mn-evk.md: section 3, the storage record with
# the boot partition's sha256 list, and section 5, what each change undoes).
# IMX8MN_RECORD_NOTE names another file (the self-test).
imx8mn_record_check() {
    local note=${IMX8MN_RECORD_NOTE:-$REPO/docs/notes/pre-study-imx8mn-evk.md}
    [ -r "$note" ] && grep -q '^## 3\. Storage record' "$note" &&
        grep -q '^## 5\. What a later item may change' "$note" &&
        grep -Eq '^\| `tee\.bin` \| [0-9]+ \| `[0-9a-f]{64}` \|' "$note" ||
        die "REFUSED: the board's present storage contents are not recorded (section 3 with the boot partition's file list and sha256, and section 5, the restore section, of docs/notes/pre-study-imx8mn-evk.md): nothing was written" 3
}

# imx8mn_boot_scr SRC OUT: tools/board/imx8mn-boot.cmd as a U-Boot script
# image, written by tools/board/uimage.py (no u-boot-tools)
imx8mn_boot_scr() {
    python3 -I "$REPO/tools/board/uimage.py" -A arm64 -O linux -T script -C none -n yakogl -d "$1" "$2" > /dev/null || die "uimage.py failed on $1" 3
    [ -s "$2" ] || die "uimage.py made no boot.scr" 3
}

# imx8mn_files stage [--table] <zephyr.bin> [N] | arm [N] | disarm: the
# standalone files on the eMMC's FAT partition, written through NXP's root
# shell on the console in the order /yakogl/zephyr.bin, /yakogl/left (stage),
# /boot.scr (arm, last); disarm removes them in the reverse order. Each file:
# .part, sync, rename, sha256 read back; an UNDO: line before every write. No
# saveenv, no fw_setenv.
#   stage <zephyr.bin> [N]          the single-image form: N boots (1..99,
#                                   default 1) of the image, no selector
#   stage --table <zephyr.bin> N    the table form: N boots (1..99), boot k
#                                   (from 0) given selector k through SNVS
#                                   LPGPR1..2 (tools/board/imx8mn-boot.cmd)
#   arm [N]                         boot.scr; with N, only when the staged
#                                   count is N and untouched
# The bytes of each .part (or .gz) go over the console in checked segments of
# tools/board/console_xfer.py; a segment that arrives damaged is sent again.
# Before the first one the round trip is measured and the time expected printed.
# The lock's hold for stage is bound("stage") of the console driver:
# console_xfer.py's expected_seconds() for the bytes sent (the gzip's when it
# pays), with a margin.
imx8mn_files() {
    local zbin="" n=1 scr="" tmp="" rc=0 src=$HERE/board/imx8mn-boot.cmd table=0 expect=0 hold
    case $VERB in
    stage)
        if [ "${1:-}" = --table ]; then table=1; shift; [ $# = 2 ] || usage; fi
        { [ $# -ge 1 ] && [ $# -le 2 ]; } || usage
        zbin=$1; n=${2:-1}
        [[ $n =~ ^[1-9][0-9]?$ ]] || die "boots: 1 to 99, at most two digits (the count of boots, or of table entries, the script gives the image)" 2
        check_image "$zbin"
        ;;
    arm)
        [ $# -le 1 ] || usage
        expect=${1:-0}
        [[ $expect =~ ^[1-9][0-9]?$ ]] || [ $# = 0 ] || die "arm N: 1 to 99, the staged count of boots or entries" 2
        ;;
    *) [ $# = 0 ] || usage ;;
    esac
    imx8mn_record_check
    imx8mn_uart
    local opt=()
    [ -z "$zbin" ] || opt=(--zephyr "$zbin" --left "$n")
    [ "$table" = 0 ] || opt+=(--table)
    [ "$expect" = 0 ] || opt+=(--expect "$expect")
    if [ -n "$zbin" ]; then
        hold=$(imx8mn_py bound stage "$zbin") || die "cannot read $zbin" 2
        HOLD_MAX=${HOLD_MAX:-${hold% *}}
    fi
    HOLD_MAX=${HOLD_MAX:-600}
    [ -z "$zbin" ] || opt+=(--hold "$HOLD_MAX")
    if [ "$DRY" = 1 ]; then
        [ "$VERB" != arm ] || opt=(--scr /dev/null ${opt[@]+"${opt[@]}"})
        [ -z "$zbin" ] || echo "DRY host\$ HOLD_MAX=$HOLD_MAX   # the lock's hold: ${hold#* } bytes sent, console_xfer.py's expected time with the margin"
        echo "DRY host\$ python3 -I -c \"\$IMX8MN_PY\" files $VERB $IMX8MN_UART_SHOWN ${opt[*]}   # Ctrl-C, then the root shell of NXP's Linux (never U-Boot)"
        if [ "$VERB" != disarm ]; then
            echo "DRY host\$ python3 -I tools/board/uimage.py -A arm64 -O linux -T script -C none -n yakogl -d tools/board/imx8mn-boot.cmd <boot.scr>"
        fi
        imx8mn_py files "$VERB" "$IMX8MN_UART_SHOWN" --plan ${opt[@]+"${opt[@]}"} | sed 's/^/    /'
        echo "    nothing else is typed: no saveenv, no fw_setenv, nothing outside /yakogl and /boot.scr"
        return 0
    fi
    if [ "$VERB" != disarm ]; then
        tmp=$(mktemp -d "${TMPDIR:-/tmp}/imx8mn-scr.XXXXXX") || die "no temporary directory" 3
        scr=$tmp/boot.scr
        imx8mn_boot_scr "$src" "$scr" || { rm -rf "$tmp"; exit 3; }
        [ "$VERB" != arm ] || opt=(--scr "$scr" ${opt[@]+"${opt[@]}"})
    fi
    imx8mn_lock
    imx8mn_py files "$VERB" "$BOARD_UART" ${opt[@]+"${opt[@]}"} || rc=$?
    [ -z "$tmp" ] || rm -rf "$tmp"
    case $rc in
    4) die "the console is busy or unreachable: nothing was written" 3 ;;
    5) die "the console is silent: nothing was written" 5 ;;
    esac
    return "$rc"
}

# imx8mn_status: what the console is at (login, shell, uboot, autoboot, jog,
# silent), read with Ctrl-C (and one CR only when nothing answered); nothing
# else is typed and nothing is written
imx8mn_status() {
    imx8mn_uart
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ python3 -I -c \"\$IMX8MN_PY\" status $IMX8MN_UART_SHOWN   # Ctrl-C, then one CR only when nothing answered; prints state=login|shell|uboot|autoboot|jog|silent"
        return 0
    fi
    HOLD_MAX=${HOLD_MAX:-120}
    imx8mn_lock
    imx8mn_py status "$BOARD_UART"
}

# imx8mn_reach_plan WAIT: the dry run's lines on how the prompt is reached
imx8mn_reach_plan() {
    local up="a login gets 'root', a root shell 'reboot'"
    [ "$VERB" != linux ] || up="a login or a root shell is NXP's Linux, up already: nothing more is typed"
    if [ "${IMX8MN_FROM:-linux}" = power ]; then
        [ -z "${IMX8MN_ASK:-}" ] || echo "    prints 'imx8mn-power-cycle: $IMX8MN_ASK within=$1s' once the console is open"
        echo "    a space and Ctrl-C every 0.1 s, never a CR, from before U-Boot SPL (<= $1 s) to 'jog: full U-Boot' or the prompt: start this, then power_cycle through the lease's power tool"
        echo "    a console that drops before U-Boot SPL is opened again; only what comes from U-Boot SPL on is judged: the jog image instead of the prompt ends it at once (rc 5, power_cycle again)"
    else
        echo "    Ctrl-C (one CR only when nothing answered): $up; U-Boot's prompt is used as it is; the jog image is rc 3 and silence rc 5 (power_cycle through the lease's power tool, with IMX8MN_FROM=power)"
        echo "    'Hit any key to stop autoboot' (<= $1 s): a space every 0.25 s until the prompt"
    fi
}

# imx8mn_linux: NXP's Linux at its login (the header's "linux"); no record
imx8mn_linux() {
    local wait_s=${IMX8MN_WAIT:-300} from=${IMX8MN_FROM:-linux} lines st rc=0
    [ $# = 0 ] || usage
    RETURN_BOUND=${RETURN_BOUND:-300}
    HOLD_MAX=${HOLD_MAX:-$((60 + wait_s + RETURN_BOUND + 300))}
    imx8mn_uart
    if [ "$DRY" = 1 ]; then
        lines=$(imx8mn_py lines linux 2>&1) || die "the console driver refuses the lines: $lines" 2
        imx8mn_lock
        echo "DRY host\$ python3 -I -c \"\$IMX8MN_PY\" linux $IMX8MN_UART_SHOWN --from $from"
        imx8mn_reach_plan "$wait_s"
        while IFS= read -r st; do echo "    typed: $st"; done <<<"$lines"
        echo "    then the login of NXP's Linux (<= $RETURN_BOUND s)"
        echo "    nothing else is typed: no saveenv, no setenv, nothing written to the eMMC"
        return 0
    fi
    imx8mn_lock
    imx8mn_py linux "$BOARD_UART" --from "$from" --wait "$wait_s" --return-bound "$RETURN_BOUND" || rc=$?
    case $rc in
    0) return 0 ;;
    3) die "linux: stopped, nothing was typed that changes the board (the event above says why; state=jog takes a power_cycle with IMX8MN_FROM=power; linux_refused leaves the board at U-Boot's prompt)" 3 ;;
    4) die "the console is busy or unreachable: nothing was typed" 3 ;;
    5) die "the console is silent: power_cycle the board through the lease's power tool (imx8m-nano-evk-power), starting this command with IMX8MN_FROM=power first" 5 ;;
    8) die "the jog image started instead of U-Boot's prompt: power_cycle again through the lease's power tool (imx8m-nano-evk-power), starting this command with IMX8MN_FROM=power first" 5 ;;
    *) die "NXP's Linux did not come up (the events above say where it stopped): power_cycle through the lease's power tool (imx8m-nano-evk-power), starting this command with IMX8MN_FROM=power first" 5 ;;
    esac
}

# imx8mn_ev DIR WORD: the unix time of the first event WORD in DIR's events.log
imx8mn_ev() { sed -n "s/^imx8mn: \([0-9]*\)[0-9.]* $2\( .*\)*\$/\1/p" "$1/events.log" 2>/dev/null | sed -n 1p; }

# imx8mn_kind: KIND, KIND_END_RE (the image's own end line) and KIND_BOUND (s
# to wait for it from the go before calling it a hang), from the strings the
# image carries (its printk literals). The bound is about twice the longest
# recorded run of the kind (a margin for the 8M Nano's unrecorded rate), from
# the X2's records (same SoC and GPU; the 8M Nano has no whole-tree run of its
# own yet):
#   glmark2: 'glmark2: score N: R scenes ran, F failed, U unsupported' (the
#     sample's summary); 385 s whole 33-scene run: back_after=385s in
#     tools/cts/log/2026-12-09-imx8mp-glmark2-07d901c6/README.md -> 800 s
#   deqp: 'deqp: summary: ...' (driver/samples/zephyr/deqp/src/deqp_log.c); one
#     boot runs one entry of the tree (a whole tree is 29 boots, one per
#     entry: tools/cts/log/2026-12-09-x2-gles2-6b7e19ee/README.md, 2079 s of
#     back_after summed over the 29), and the image's watchdog ends any boot
#     at CONFIG_GC_BOARD_WDOG_SECONDS (600, the deqp conf) + 60 s of WDOG1's
#     timeout -> 720 s with 60 s of margin, the most one boot can take
#   gl_test: 'gl_test: all: ' or 'gl_test: OK|FAILED (rc=N)'; 47 s, back_after=47s
#     in tools/cts/log/2026-12-14-x2-gltest-02d37ba7/README.md; the 8M Nano's
#     own runs reached the reset within the old 600 s
#     (tools/cts/log/2026-12-25-imx8mn-gltest-9c390ea8) -> 600 s kept
#   other: no end line known, SPL only, 600 s as before
imx8mn_kind() {
    KIND=other; KIND_END_RE=; KIND_BOUND=600
    if [ -z "${IMG:-}" ] || [ ! -r "$IMG" ]; then return 0; fi
    if grep -aq 'glmark2: score ' "$IMG"; then
        KIND=glmark2; KIND_END_RE='glmark2: score [0-9]+: '; KIND_BOUND=800
    elif grep -aq 'deqp: summary: ' "$IMG"; then
        KIND=deqp; KIND_END_RE='deqp: summary: '; KIND_BOUND=720
    elif grep -aq 'gl_test: all: ' "$IMG"; then
        KIND=gl_test; KIND_END_RE='gl_test: (all: |(OK|FAILED) \(rc=)'; KIND_BOUND=600
    fi
}

# imx8mn_run [probe <logdir> | run [--staged [--selector N]] <image> <logdir> [name]]
imx8mn_run() {
    local sha8 mode crc="" rc st lines t wait_s xfer staged=0 sel="" how=()
    PROBE=0
    if [ "$VERB" = run ] && [ "${1:-}" = --staged ]; then
        staged=1; how=(--staged); shift
        if [ "${1:-}" = --selector ]; then
            sel=${2:-}
            { [[ $sel =~ ^(0|[1-9][0-9]?)$ ]] && [ "$sel" -le 98 ]; } || die "--selector '$sel': 0 to 98, a table's entry" 2
            how+=(--selector "$sel"); shift 2
        fi
    fi
    case ${1:-} in --*) die "$VERB: '$1' is not taken here: run [--staged [--selector N]] <image> <logdir> [name]" 2 ;; esac
    if [ "$VERB" = probe ]; then
        [ $# = 1 ] || usage
        PROBE=1; IMG=; LOGDIR=$1; NAME=probe; mode=probe
    else
        { [ $# -ge 2 ] && [ $# -le 3 ]; } || usage
        IMG=$1; LOGDIR=$2; NAME=${3:-$(basename "$IMG" .bin)}; mode=run
    fi
    [[ $NAME =~ ^[A-Za-z0-9_-]+$ ]] || die "name '$NAME': letters, digits, _ and - only" 2
    # no Linux host: redact_run's host names are empty (it skips them)
    BOARD_HOST=${BOARD_HOST:-}
    imx8mn_uart
    if [ "$PROBE" = 1 ]; then
        IMG_SHA=none; IMG_SIZE=0; footprint=none; sha8=probe
        IMG_BUILD="absent (probe: no image)"; IMG_ZEPHYR="absent (probe: no image)"
    else
        check_image "$IMG"
        sha8=${IMG_SHA:0:8}
        crc=$(python3 -I -c 'import sys, zlib; print("%08x" % (zlib.crc32(open(sys.argv[1], "rb").read()) & 0xffffffff))' "$IMG") ||
            die "cannot read $IMG" 2
    fi
    imx8mn_kind
    RUN_BOUND=${RUN_BOUND:-$KIND_BOUND}; RETURN_BOUND=${RETURN_BOUND:-300}
    RESET_GRACE=${RESET_GRACE:-120}
    # IMX8MN_WAIT: only the autoboot line's wait (U-Boot after a power cycle),
    # never the run's; an explicit override of its default
    wait_s=${IMX8MN_WAIT:-300}
    # the transfer's bound: the measured loady rate applied to the image's
    # bytes, with a margin (bound() of the console driver)
    xfer=$(imx8mn_py bound loady "$IMG_SIZE") || die "the console driver gives no transfer bound" 2
    xfer=${xfer% *}
    # the staged image is read from the eMMC in well under a second (3290928
    # bytes in 16 ms, tools/cts/log/2026-12-26-imx8mn-standalone-bf40577f)
    [ "$staged" = 0 ] || xfer=60
    HOLD_MAX=${HOLD_MAX:-$((60 + wait_s + xfer + RUN_BOUND + RESET_GRACE + RETURN_BOUND + 300))}
    lines=$(imx8mn_py lines "$mode" --addr "$YAKO_ADDR" --window "$(printf '0x%x' $((LOAD_END - YAKO_ADDR)))" \
        --size "$IMG_SIZE" --crc "${crc:-00000000}" --mmc-dev "$IMX8MN_MMC_DEV" "${how[@]+"${how[@]}"}" 2>&1) ||
        die "the console driver refuses the lines: $lines" 2
    RD="$LOGDIR/$(date +%Y%m%d-%H%M)-$NAME-$sha8"
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ mkdir -p $RD   # meta.txt, console.raw, console.ts, console.txt, events.log, INDEX.txt"
    else
        [ -e "$RD" ] && die "$RD exists: a record is never overwritten"
        mkdir -p "$RD" || die "cannot create $RD"
        RD_MADE=1
    fi
    meta board "$BOARD"
    meta boot "$BOOT"
    meta name "$NAME"
    meta probe "$PROBE"
    meta image "${IMG:+$(basename "$IMG")}"
    meta image_sha256 "$IMG_SHA"
    meta image_size "$IMG_SIZE"
    meta image_crc32 "${crc:-none}"
    if [ "$staged" = 1 ]; then
        meta image_from "the eMMC (mmc 2:1 /yakogl/zephyr.bin, fatload), not the console"
        meta selector "${sel:-none}"
    fi
    meta footprint "${footprint:-none}"
    meta image_build "$IMG_BUILD"
    meta image_zephyr "$IMG_ZEPHYR"
    meta from "${IMX8MN_FROM:-linux}"
    meta image_kind "$KIND"
    meta end_line "${KIND_END_RE:-none (SPL only)}"
    meta run_bound "$wait_s s to the autoboot line, $xfer s for the transfer, $RUN_BOUND s from the go to U-Boot SPL, $RETURN_BOUND s to the login"
    meta started "$(date '+%F %T')"
    note "$NAME: build ${BOARD_BUILD_ID:=$(build_describe)} boot $BOOT ($ROW) image sha256 ${IMG_SHA:0:16} footprint ${footprint:-none}"
    note "$NAME: image build: $IMG_BUILD; zephyr: $IMG_ZEPHYR"
    imx8mn_lock
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ python3 -I -c \"\$IMX8MN_PY\" session $mode $IMX8MN_UART_SHOWN <rundir>/console.raw <rundir>/console.ts${IMG:+ --image $IMG}${how[*]:+ ${how[*]}} --from ${IMX8MN_FROM:-linux} 2> <rundir>/events.log"
        imx8mn_reach_plan "$wait_s"
        echo "    at the prompt, each line checked against the allow-list again before its bytes are sent:"
        while IFS= read -r st; do echo "    typed: $st"; done <<<"$lines"
        if [ "$PROBE" = 1 ]; then
            echo "    each answer into <rundir>/uboot-read-<n>-<command>.txt and <rundir>/uboot-reads.txt; then the login of NXP's Linux (<= $RETURN_BOUND s)"
        else
            if [ "$staged" = 1 ]; then
                echo "    the image from the eMMC by 'fatload' (<= $xfer s); a missing file, a size or CRC-32 that is not the host's${sel:+, or a selector that does not read back} goes to Linux instead of the go"
            else
                echo "    the image by YMODEM-1K after 'loady' (<= $xfer s); a size or CRC-32 that is not the host's goes to Linux instead of the go"
            fi
            echo "    after the go: the image's end line (${KIND_END_RE:-none for kind $KIND}), <= $RUN_BOUND s ($KIND), then U-Boot SPL again (the image's reset, <= $RESET_GRACE s after it), then the login of NXP's Linux or the jog image (<= $RETURN_BOUND s), nothing typed"
        fi
        echo "    nothing else is typed: no saveenv, no setenv, nothing written to the eMMC; U-Boot's environment stays as it is"
        echo "DRY host\$ python3 -I -c \"\$IMX8MN_PY\" scan <rundir>/events.log$([ "$PROBE" = 1 ] && echo ' --probe')   # the boot verdict; the console's yk-record: or result line the result"
        exit 0
    fi
    rc=0
    imx8mn_py session "$mode" "$BOARD_UART" "$RD/console.raw" "$RD/console.ts" ${IMG:+--image "$IMG"} "${how[@]+"${how[@]}"}" \
        --addr "$YAKO_ADDR" --window "$(printf '0x%x' $((LOAD_END - YAKO_ADDR)))" --mmc-dev "$IMX8MN_MMC_DEV" \
        --from "${IMX8MN_FROM:-linux}" --wait "$wait_s" --xfer-bound "$xfer" --run-bound "$RUN_BOUND" \
        --return-bound "$RETURN_BOUND" --end-re "$KIND_END_RE" --reset-grace "$RESET_GRACE" --reads-dir "$RD" 2> "$RD/events.log" || rc=$?
    meta session_rc "$rc"
    case "$rc" in
    4) die "the console is busy (another client holds the bridge) or unreachable: nothing was typed" 3 ;;
    3) die "the console driver stopped before the board was changed: $(tail -1 "$RD/events.log")" 3 ;;
    esac
    # the times: the board was changed from the reboot (or the autoboot line, or
    # a power cycle's U-Boot SPL) on
    t=$(imx8mn_ev "$RD" reboot_typed); [ -n "$t" ] || t=$(imx8mn_ev "$RD" autoboot_seen)
    [ -n "$t" ] || t=$(imx8mn_ev "$RD" spl_seen); [ -n "$t" ] || t=$(imx8mn_ev "$RD" boot_seen)
    [ -n "$t" ] || t=$(imx8mn_ev "$RD" prompt)
    [ -n "$t" ] && meta t_reboot "$t"
    # back: NXP's login, or after the image's own reset (rc 0) the jog image
    st=linux; t=$(imx8mn_ev "$RD" linux_back)
    if [ -z "$t" ] && [ "$rc" = 0 ]; then st=jog; t=$(imx8mn_ev "$RD" jog_back); fi
    if [ -n "$t" ]; then
        meta t_back "$t"
        meta back 1
        meta back_to "$st"
    else
        meta rc_cycle 5
        if [ "$rc" = 8 ]; then
            note "the jog image started instead of U-Boot's prompt: nothing was run; power_cycle again through the lease's power tool (imx8m-nano-evk-power), starting the same command with IMX8MN_FROM=power first" >&2
        elif grep -q '^imx8mn: [0-9.]* linux_refused ' "$RD/events.log"; then
            note "NXP's Linux was not started, the board is at U-Boot's prompt: $(sed -n 's/^imx8mn: [0-9.]* linux_refused //p' "$RD/events.log" | tail -1)" >&2
        elif [ "$rc" = 5 ]; then
            note "the board does not answer on its console: power_cycle it through the lease's power tool (imx8m-nano-evk-power), starting the same command with IMX8MN_FROM=power first" >&2
        else
            note "NXP's Linux did not come back on the console: if the console stays silent, power_cycle through the lease's power tool (imx8m-nano-evk-power); nothing on the board needs undoing" >&2
        fi
    fi
    console_from_ts
    finish
}

# imx8mn_step STEP ARGS...: one standalone step (stage, arm, disarm) as its
# own board.sh call under the tree's lock (imx8mn_lock: IMX8MN_TREE_LOCK is
# its parent's pid); its hold is the tree's, so HOLD_MAX is not handed down
imx8mn_step() {
    echo "=== imx8mn tree: $* $(date '+%F %T')"
    IMX8MN_TREE_LOCK=$$ env -u HOLD_MAX "$SELF" "${DRYFLAG[@]+"${DRYFLAG[@]}"}" imx8mn "$@" < /dev/null
}

# imx8mn_tree_undo WHY: disarm (boot.scr, left, zephyr.bin removed through NXP's
# root shell), so U-Boot boots NXP's image again; nothing else is touched
imx8mn_tree_undo() {
    note "tree: $1: disarming"
    imx8mn_step disarm && return 0
    note "tree: the disarm did not finish: bring NXP's Linux up (tools/board.sh imx8mn linux, which does not run an armed boot.scr) and run tools/board.sh imx8mn disarm (left alone on the old chain, boot.scr counts itself down to Linux in at most the entries left; a board that stays silent is power_cycle'd through the lease's power tool, imx8m-nano-evk-power)" >&2
    return 1
}

# imx8mn_tree_open BOOT BOUNDS: the tree's record begun: tree.txt and the
# capture directory's meta.txt (this and the next work on imx8mn_tree's locals)
imx8mn_tree_open() {
    mkdir -p "$rd" || die "cannot create $rd"
    printf '%s\n' "$rows" > "$out/tree.txt"
    RD=$rd
    meta board "$BOARD"
    meta boot "$1"
    meta name tree
    meta measured_on "the i.MX 8M Nano EVK (8MNANOD4-EVK)"
    meta table "$table"
    meta entries "$n"
    meta image "$(basename "$IMG")"
    meta image_sha256 "$IMG_SHA"
    meta image_size "$IMG_SIZE"
    meta footprint "${fp:-none}"
    meta image_build "$IMG_BUILD"
    meta image_zephyr "$IMG_ZEPHYR"
    meta image_kind "$KIND"
    meta run_bound "$2"
    meta started "$(date '+%F %T')"
    note "tree: $n entries of $table, image sha256 ${IMG_SHA:0:16} footprint ${fp:-none}, build ${BOARD_BUILD_ID:=$(build_describe)}"
}

# imx8mn_tree_files [copies]: OUTDIR's eNN.console.txt and slice.txt from the
# capture's console.raw; copies: a run directory per entry too, for the gate
# (tree --jog has them: each entry's run made its own). src=1 when the split
# reported an entry.
imx8mn_tree_files() {
    python3 -I "$HERE/cts/imx8mn-console-split.py" --count "$n" "$rd/console.raw" "$out" || src=1
    for f in "$out"/e[0-9][0-9].console.txt; do
        [ -f "$f" ] || continue
        e=${f##*/}; e=${e%.console.txt}
        { printf '# SPDX-License-Identifier: Apache-2.0\n# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.\n'
          printf '# i.MX 8M Nano EVK console (UART2) of entry %s of %s: from "sample: build tree=" to "sample done", split by tools/cts/imx8mn-console-split.py\n' "$e" "$(basename "$table")"
          cat "$f"; } > "$f.tmp" && mv "$f.tmp" "$f"
        [ "${1:-}" = copies ] || continue
        mkdir -p "$out/$stamp-$e-$sha8" && cp "$f" "$out/$stamp-$e-$sha8/console.txt"
    done
    # slice.txt: the commit is the one the image's build line names
    id=$(sed -n 's/.*sample: build tree=\([0-9a-f]\{7,40\}\)\b.*/\1/p' "$out/e00.console.txt" 2>/dev/null | head -1)
    full=
    [ -z "$id" ] || full=$(git -C "$REPO" rev-parse -q --verify "$id^{commit}" 2>/dev/null)
    rel=${table#"$REPO"/}
    if [ -n "$full" ]; then
        {
            printf '# SPDX-License-Identifier: Apache-2.0\n# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.\n'
            printf '# %s-imx8mn-gles2-%s: what ran, against which commit, when (tools/cts/log/README.md, "The slice format")\n' "$day" "${full:0:8}"
            printf 'board=imx8mn\nset=gles2\ncommit=%s\ndate=%s\nresult=cases\nlisted=all\n' "$full" "$day"
            printf 'scope=entries 0-%d of %s, measured on the i.MX 8M Nano EVK\n' $((n - 1)) "$rel"
        } > "$out/slice.txt"
        note "tree: the slice is tools/cts/log/$day-imx8mn-gles2-${full:0:8}/: $out/slice.txt and $out/e*.console.txt (redacted), then tools/cts/slices.py cases and check"
    else
        note "tree: no slice.txt: the commit of e00's 'sample: build tree=' line (${id:-absent}) is not in this clone" >&2
    fi
}

# ---- tree --jog: one power cycle per entry -------------------------------------
# IMX8MN_CYCLES: the power cycles asked for one entry (or one way to Linux). 7 of
# 8 recorded cold starts were caught (tools/cts/log/2026-12-28-imx8mn-display-b5b51ed7).
IMX8MN_CYCLES=5

# imx8mn_tree_ev WORD [DETAIL...]: an event of the tree itself, in the capture's
# events.log, the form of the driver's
imx8mn_tree_ev() { printf 'imx8mn: %s %s\n' "$(date +%s.%3N)" "$*" >> "$rd/events.log"; }

# imx8mn_tree_rec NAME: the run directory of entry NAME, or 1
imx8mn_tree_rec() {
    local d
    for d in "$out"/*/; do
        if is_run_of "$1" "$d" "$sha8"; then echo "${d%/}"; return 0; fi
    done
    return 1
}

# imx8mn_tree_started NAME: entry NAME's image was started: the go was typed, so
# the entry has its record, whatever came of it
imx8mn_tree_started() {
    local d
    d=$(imx8mn_tree_rec "$1") && grep -Eq '^imx8mn: [0-9.]+ (typed )?go 0x' "$d/events.log" 2>/dev/null
}

# imx8mn_tree_free PREFIX [SUFFIX]: the first PREFIX-<i>SUFFIX that does not exist
imx8mn_tree_free() {
    local i=1
    while [ -e "$1-$i${2:-}" ]; do i=$((i + 1)); done
    echo "$1-$i${2:-}"
}

# imx8mn_tree_missed NAME CYCLE WHY: NAME's run directory holds no started image:
# out of the gate's way into the capture's missed/, and an event
imx8mn_tree_missed() {
    local to
    mkdir -p "$rd/missed"
    to=$(imx8mn_tree_free "$rd/missed/$1")
    mv "$(imx8mn_tree_rec "$1")" "$to" || die "cannot move $1's record to $to" 3
    imx8mn_tree_ev cycle_missed "$1 $2 $3 ${to#"$rd"/}"
}

# imx8mn_tree_linux WHY: NXP's Linux at its login: there already, or by power
# cycles (entry=WHY in the lines). 0; 3 no console, or Linux refused at the
# prompt (no power cycle changes what is on the eMMC); 7 the limit.
imx8mn_tree_linux() {
    local c log rc how
    for ((c = 0; c <= IMX8MN_CYCLES; c++)); do
        log=$(imx8mn_tree_free "$rd/linux-$1" .log)
        rc=0
        # stdout (the power-cycle line) stays the tree's own
        if [ "$c" = 0 ]; then
            IMX8MN_FROM=linux imx8mn_step linux 2> "$log" || rc=$?
        else
            IMX8MN_ASK="entry=$1 cycle=$c/$IMX8MN_CYCLES" IMX8MN_FROM=power imx8mn_step linux 2> "$log" || rc=$?
        fi
        sed 's/^/    /' "$log"
        if [ "$rc" = 0 ]; then imx8mn_tree_ev linux_up "$1 cycle $c/$IMX8MN_CYCLES"; return 0; fi
        how=$(sed -n 's/^imx8mn: [0-9.]* //p' "$log" | tail -1)
        if grep -q '^imx8mn: [0-9.]* console_failed ' "$log"; then imx8mn_tree_ev no_console "$1 $how"; return 3; fi
        if grep -q '^imx8mn: [0-9.]* linux_refused ' "$log"; then imx8mn_tree_ev linux_refused "$1 $how"; return 3; fi
        [ "$c" = 0 ] || imx8mn_tree_ev cycle_missed "$1 $c/$IMX8MN_CYCLES $how"
    done
    imx8mn_tree_ev cycle_limit "$1"
    note "tree: NXP's Linux not reached in $IMX8MN_CYCLES power cycles ($1)" >&2
    return 7
}

# imx8mn_tree_leave: from NXP's Linux back to the board's jog image
imx8mn_tree_leave() {
    imx8mn_py leave "$BOARD_UART" --return-bound "$RETURN_BOUND" 2>> "$rd/events.log" && { meta back_to jog; return 0; }
    note "tree: the jog image did not come up after the reboot ($(tail -1 "$rd/events.log")): a power_cycle starts it" >&2
    return 7
}

# imx8mn_tree_stage: the image on the eMMC, once; no boot.scr
imx8mn_tree_stage() {
    local rc=0
    imx8mn_tree_linux stage || return $?
    imx8mn_step stage --table "$IMG" "$n" || rc=$?
    case $rc in
    0)
        meta staged "$IMG_SHA"; meta disarmed no; meta back_to none
        imx8mn_tree_ev staged "$IMG_SHA"
        return 0
        ;;
    2 | 3)
        note "tree: stage refused (rc $rc): nothing was written. Files of an earlier session there: tools/board.sh imx8mn disarm removes them, then this command again" >&2
        return 3
        ;;
    esac
    note "tree: stage failed (rc $rc): disarming" >&2
    if imx8mn_step disarm; then imx8mn_tree_leave; else note "tree: the disarm did not finish: at NXP's Linux (tools/board.sh imx8mn linux) run tools/board.sh imx8mn disarm" >&2; fi
    return 6
}

# imx8mn_tree_entry K: entry K once: 0 its image started (its record stands,
# a hang, a crash or a Fail included); 3 no console or a refusal; 6 what is
# staged is not the image, or the image does not take the selector; 7 the limit
# of power cycles. 3, 6 (not staged) and 7: the entry has not run.
imx8mn_tree_entry() {
    local k=$1 name c d rc v got
    name=$(printf 'e%02d' "$k")
    for ((c = 1; c <= IMX8MN_CYCLES; c++)); do
        rc=0
        IMX8MN_ASK="entry=$name cycle=$c/$IMX8MN_CYCLES" IMX8MN_FROM=power \
            imx8mn_step run --staged --selector "$k" "$IMG" "$out" "$name" || rc=$?
        d=$(imx8mn_tree_rec "$name") || { imx8mn_tree_ev entry_refused "$name rc=$rc"; return 3; }
        if imx8mn_tree_started "$name"; then
            imx8mn_tree_ev entry_started "$name cycle $c/$IMX8MN_CYCLES rc=$rc ${d##*/}"
            got=$(sed -n 's/.*deqp: selector \([0-9][0-9]*\).*/\1/p' "$d/console.txt" | head -1)
            [ -n "$got" ] && [ "$got" != "$k" ] || return 0
            imx8mn_tree_ev selector_wrong "$name ran entry $got"
            note "tree: $name's image ran entry $got: it does not read the selector (CONFIG_GC_COMMON_RESULT_SNVS_KEEP_LPGPR0)" >&2
            return 6
        fi
        v=$(imx8mn_py scan "$d/events.log" | sed -n 's/^imx8mn-scan: verdict=\([a-z_]*\).*/\1/p')
        # a CRC line that could not be read is no difference
        if [ "$v" = crc_mismatch ] && grep -q ' crc_mismatch board=none ' "$d/events.log"; then v=crc_unread; fi
        imx8mn_tree_missed "$name" "$c/$IMX8MN_CYCLES" "${v:-unknown}"
        case $v in
        no_console) return 3 ;;
        staged_missing | size_mismatch | crc_mismatch)
            # no power cycle changes this; the next session stages again
            meta staged no
            note "tree: /yakogl/zephyr.bin on the eMMC is not the staged image ($v)" >&2
            return 6
            ;;
        esac
    done
    imx8mn_tree_ev cycle_limit "$name"
    note "tree: $name's image did not start in $IMX8MN_CYCLES power cycles" >&2
    return 7
}

# imx8mn_tree_session: a new session, or the one <outdir> holds continued: only
# with the image (sha256) and the table (its filters in order) it was started with
imx8mn_tree_session() {
    local d old=
    if [ ! -e "$out/tree.txt" ]; then
        [ "$DRY" = 1 ] || imx8mn_tree_open "U-Boot's prompt (run --staged, a power cycle per entry: tree --jog)" \
            "$wait_s s to U-Boot SPL of each power cycle, $RUN_BOUND + $RESET_GRACE s from the go to the reset, $RETURN_BOUND s to the jog image or the login"
        meta form jog
        return 0
    fi
    for d in "$out"/*/; do
        if [ "$(mget form "$d")" = jog ]; then old=${d%/}; fi
    done
    { [ -n "$old" ] && [ "$(mget done "$old")" != yes ]; } ||
        die "$out/tree.txt exists and is no unfinished tree --jog session: a tree record is never overwritten (name another OUTDIR)" 2
    [ "$(mget image_sha256 "$old")" = "$IMG_SHA" ] ||
        die "REFUSED: $out was started with another image (sha256 $(mget image_sha256 "$old" | cut -c1-16), now ${IMG_SHA:0:16}): a tree is one image's (name another OUTDIR)" 3
    [ "$(cut -f3- "$out/tree.txt")" = "$(cut -f3- <<<"$rows")" ] ||
        die "REFUSED: $out was started with another table than $table (name another OUTDIR)" 3
    rd=$old; RD=$rd
    stamp=${rd##*/}; stamp=${stamp%-tree-*}; day=${stamp:0:4}-${stamp:4:2}-${stamp:6:2}
    note "tree: continuing the session of $stamp"
}

# imx8mn_tree_jog: the tree on the jog boot chain (the header's "tree --jog"),
# from imx8mn_tree, with its checks made and its locals set. Never returns.
#   1. NXP's Linux, and stage --table once (no arm: boot.scr is never written);
#   2. per entry of the table without a record: imx8mn_tree_entry;
#   3. NXP's Linux, disarm (/yakogl removed), `reboot` to the jog image;
#   4. the entries' consoles joined in table order into the capture's, then
#      OUTDIR's files and stage 1 as the old form.
# OUTDIR is the old form's, but <YYYYMMDD-HHMM>-eNN-<sha8>/ is the entry's whole
# run record, and the capture directory's events.log has the tree's own events
# (staged, entry_started, cycle_missed <entry> <c>/5 <why>, cycle_limit, ...),
# with missed/ (the runs that started no image) and linux-*.log beside it.
# A session that stops before the end leaves /yakogl staged: the board does not
# boot it, and the same command goes on at the first entry without a record.
# Exit: 0, 1 as the old form; 2, 3 refused, or no console; 6 the staging or the
# disarm failed, or the image is not the one staged or takes no selector; 7 the
# power cycles ran out, or the jog image is not back.
imx8mn_tree_jog() {
    local k name have=0 left=() d
    export IMX8MN_CONSOLE_WAIT=${IMX8MN_CONSOLE_WAIT:-30}
    imx8mn_lock
    imx8mn_tree_session
    for ((k = 0; k < n; k++)); do
        if imx8mn_tree_started "$(printf 'e%02d' "$k")"; then have=$((have + 1)); else left+=("$k"); fi
    done
    if [ "$DRY" = 1 ]; then imx8mn_tree_jog_plan; exit 0; fi
    for d in "$out"/*/; do
        # a session was cut off here: a started image's run stands and gets its
        # verdict, any other is out of the way before the entry's next run
        name=${d%/}; name=${name##*/}
        [[ $name =~ ^[0-9]{8}-[0-9]{4}-(e[0-9][0-9])-$sha8$ ]] || continue
        name=${BASH_REMATCH[1]}
        if imx8mn_tree_started "$name"; then
            [ ! -f "$d/INDEX.txt" ] || continue
            imx8mn_tree_ev entry_interrupted "$name"
            # (BOARD_HOST: no Linux host to redact, as in imx8mn_run)
            (RD=${d%/}; BOARD_HOST=; meta interrupted yes; console_from_ts; finish)
        else
            imx8mn_tree_missed "$name" - interrupted
        fi
    done
    if [ ${#left[@]} -gt 0 ]; then
        if [ "$(mget staged)" != "$IMG_SHA" ]; then imx8mn_tree_stage || exit $?; fi
        for k in "${left[@]}"; do
            imx8mn_tree_entry "$k" || {
                rc=$?
                note "tree: stopped (rc $rc) with $have of $n entries recorded. The same command continues; to give up, bring NXP's Linux up (tools/board.sh imx8mn linux) and run tools/board.sh imx8mn disarm" >&2
                exit "$rc"
            }
            have=$((have + 1))
        done
    fi
    if [ "$(mget disarmed)" != yes ]; then
        if imx8mn_tree_linux disarm && imx8mn_step disarm; then
            meta disarmed yes; meta staged no
            imx8mn_tree_ev disarmed
        else
            drc=6
            note "tree: /yakogl is still on the eMMC: the same command tries the disarm again" >&2
        fi
    fi
    [ "$drc" != 0 ] || [ "$(mget back_to)" = jog ] || imx8mn_tree_leave || drc=7
    : > "$rd/console.raw"; : > "$rd/console.ts"
    for ((k = 0; k < n; k++)); do
        d=$(imx8mn_tree_rec "$(printf 'e%02d' "$k")")
        # (a newline between: a console cut off may end inside a line)
        { cat "$d/console.raw"; echo; } >> "$rd/console.raw"
        cat "$d/console.ts" >> "$rd/console.ts"
    done
    console_from_ts
    meta ended "$(date '+%F %T')"
    imx8mn_tree_files
    es2_stage1 "$out" || s1=1
    [ "$drc" = 0 ] || exit "$drc"
    meta done yes
    [ "$src" = 0 ] && [ "$s1" = 0 ] || exit 1
    echo TREE-EXIT
    exit 0
}

# imx8mn_tree_jog_plan: the dry run's steps
imx8mn_tree_jog_plan() {
    local k first=1
    echo "DRY host\$ python3 -I tools/imx8mn-image-preflight.py ${pre[*]} $elf $IMG   # footprint=$fp, passed"
    echo "DRY host\$ mkdir -p $rd; $out/tree.txt ($n rows), ${#left[@]} entries without a record; the lock's hold $HOLD_MAX s"
    if [ ${#left[@]} -gt 0 ] && [ "$(mget staged "$rd")" != "$IMG_SHA" ]; then
        echo "    NXP's Linux: up already, or by a power cycle (at most $IMX8MN_CYCLES):"
        IMX8MN_ASK="entry=stage cycle=1/$IMX8MN_CYCLES" IMX8MN_FROM=power imx8mn_step linux 2>&1 | sed 's/^/    /'
        imx8mn_step stage --table "$IMG" "$n" 2>&1 | sed 's/^/    /'
        echo "    no arm: /boot.scr is not written"
    fi
    for k in "${left[@]+"${left[@]}"}"; do
        if [ "$first" = 1 ]; then
            IMX8MN_ASK="entry=$(printf 'e%02d' "$k") cycle=1/$IMX8MN_CYCLES" IMX8MN_FROM=power \
                imx8mn_step run --staged --selector "$k" "$IMG" "$out" "$(printf 'e%02d' "$k")" 2>&1 | sed 's/^/    /'
            echo "    no image started (the jog image, no U-Boot SPL, ...): the same again, at most $IMX8MN_CYCLES power cycles; an image that started is never run again"
            first=0
        else
            printf '=== imx8mn tree: run --staged --selector %d %s %s e%02d   # power cycle asked: entry=e%02d; as above\n' "$k" "$IMG" "$out" "$k" "$k"
        fi
    done
    echo "    NXP's Linux: up already, or by a power cycle (at most $IMX8MN_CYCLES):"
    IMX8MN_ASK="entry=disarm cycle=1/$IMX8MN_CYCLES" IMX8MN_FROM=power imx8mn_step linux 2>&1 | sed 's/^/    /'
    imx8mn_step disarm 2>&1 | sed 's/^/    /'
    echo "DRY host\$ python3 -I -c \"\$IMX8MN_PY\" leave $IMX8MN_UART_SHOWN --return-bound $RETURN_BOUND   # 'reboot' at NXP's root shell: the board's jog image"
    echo "DRY host\$ python3 -I tools/cts/imx8mn-console-split.py --count $n <rundir>/console.raw $out   # the entries' consoles joined; $out/eNN.console.txt, slice.txt"
    echo "DRY host\$ es2_stage1 $out   # tools/cts/es2-tree-gate.py on tree.txt and the <stamp>-eNN-$sha8/console.txt records"
}

# imx8mn_tree TABLE OUTDIR: one whole table of the dEQP image TREE_IMAGE (its
# zephyr.elf beside it, or TREE_ELF), each entry one boot from the eMMC:
#   1. the footprint preflight (tools/imx8mn-image-preflight.py; refused: rc 3)
#      and check_image's marker and window;
#   2. stage --table <image> N (N the table's entries, 1..99; sent as gzip
#      when that is smaller), then arm N;
#   3. one console from `reboot` at NXP's root shell to NXP's login after the
#      last entry, nothing typed (the driver's tree): per entry IMX8MN_BOOT_S
#      (120 s; the recorded SPL-to-go is 2 s,
#      tools/cts/log/2026-12-26-imx8mn-standalone-bf40577f) to its
#      "yakogl: go", then RUN_BOUND (the dEQP kind's 720 s) + RESET_GRACE to
#      U-Boot SPL; the first boot IMX8MN_WAIT more for Linux's shutdown;
#   4. disarm, always (boot.scr has removed itself after the last entry; this
#      removes /yakogl, so the next stage finds nothing staged);
#   5. tools/cts/imx8mn-console-split.py --count N into OUTDIR/eNN.console.txt,
#      each given the three '#' lines of a committed .txt, a run directory
#      per entry for the gate (<YYYYMMDD-HHMM>-eNN-<sha8>/console.txt, a copy),
#      slice.txt for tools/cts/log/<date>-imx8mn-gles2-<sha8>/, and es2_stage1.
# Any failure from the first write on disarms; a stage refused before it wrote
# anything (rc 2 or 3: e.g. something already staged) is not undone, since the
# files there are not this tree's. Only /yakogl and /boot.scr of the FAT
# partition are ever written or removed; nothing else of the eMMC.
# OUTDIR (records/imx8mn/..., gitignored):
#   tree.txt                        the rows (tree_rows), the gate's table
#   <YYYYMMDD-HHMM>-tree-<sha8>/    the capture: meta.txt, console.raw,
#                                   console.ts, console.txt, events.log
#   eNN.console.txt                 entry NN, from "sample: build tree=" to
#                                   "sample done" (the slice's consoles)
#   <YYYYMMDD-HHMM>-eNN-<sha8>/     console.txt: the same, for es2-tree-gate.py
#   slice.txt                       the slice's keys (board=imx8mn, set=gles2,
#                                   listed=all), when the commit resolves
# Exit: 0 every entry ran and stage 1 passed; 1 stage 1 failed or the split
# reported an entry; 3 refused or nothing booted; 6 a boot went wrong or the
# disarm did not finish; 7 a bound ran out or Linux is not back.
#
# --jog: the jog chain's form, one power cycle per entry (imx8mn_tree_jog).
imx8mn_tree() {
    local jog=0
    if [ "${1:-}" = --jog ]; then jog=1; shift; fi
    [ $# = 2 ] || usage
    local table=$1 out=$2 rows n elf pf prc fp pre=() wait_s boot_s cap hold stamp sha8 rd rc=0 drc=0 src=0 s1=0 f e id full day rel
    [ -f "$table" ] || die "no table $table" 2
    IMG=${TREE_IMAGE:-}
    [ -n "$IMG" ] || die "imx8mn tree needs TREE_IMAGE=<zephyr.bin>: the one dEQP image, each boot's entry picked by its selector" 2
    [ -f "$IMG" ] || die "no image $IMG" 2
    elf=${TREE_ELF:-$(dirname "$IMG")/zephyr.elf}
    [ -f "$elf" ] || die "no $elf: the preflight reads the image's ELF (TREE_ELF names another)" 2
    rows=$(tree_rows "$table") || exit $?
    n=$(grep -c . <<<"$rows")
    { [ "$n" -ge 1 ] && [ "$n" -le 99 ]; } || die "the table $table has $n entries: the counted boot takes 1 to 99" 2
    check_image "$IMG"
    imx8mn_kind
    [ "$KIND" = deqp ] || die "tree: $IMG is not a dEQP image (no 'deqp: summary: ' among its strings): the table's boots are the dEQP sample's, an entry each from its selector" 2
    [ "${NETBOOT_NO_WATCHDOG:-0}" = 1 ] && pre=(--no-marker)
    pf=$(python3 -I "$HERE/imx8mn-image-preflight.py" "${pre[@]+"${pre[@]}"}" "$elf" "$IMG" 2>&1)
    prc=$?
    printf '%s\n' "$pf" >&2
    [ "$prc" = 0 ] || die "REFUSED: the image does not pass tools/imx8mn-image-preflight.py (exit $prc): nothing was written" 3
    fp=$(sed -n 's/^preflight: footprint=//p' <<<"$pf")
    RUN_BOUND=${RUN_BOUND:-$KIND_BOUND}; RESET_GRACE=${RESET_GRACE:-120}; RETURN_BOUND=${RETURN_BOUND:-300}
    wait_s=${IMX8MN_WAIT:-300}; boot_s=${IMX8MN_BOOT_S:-120}
    cap=$((wait_s + n * (boot_s + RUN_BOUND + RESET_GRACE) + boot_s + RETURN_BOUND))
    [ "$jog" = 0 ] || cap=$(((n + 2) * IMX8MN_CYCLES * (wait_s + 60 + RETURN_BOUND) + n * (60 + RUN_BOUND + RESET_GRACE + RETURN_BOUND)))
    hold=$(imx8mn_py bound stage "$IMG") || die "cannot read $IMG" 2
    # the lock's hold: the stage's bound, the arm, the capture, the disarm
    HOLD_MAX=${HOLD_MAX:-$((${hold% *} + 600 + cap + 600 + 300))}
    imx8mn_uart
    imx8mn_record_check
    stamp=$(date +%Y%m%d-%H%M); day=$(date +%F); sha8=${IMG_SHA:0:8}
    rd=$out/$stamp-tree-$sha8
    [ "$jog" = 0 ] || imx8mn_tree_jog
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ mkdir -p $out; write $out/tree.txt ($n rows); mkdir $rd"
        echo "DRY host\$ python3 -I tools/imx8mn-image-preflight.py ${pre[*]} $elf $IMG   # footprint=$fp, passed"
        imx8mn_lock
        imx8mn_step stage --table "$IMG" "$n" 2>&1 | sed 's/^/    /'
        imx8mn_step arm "$n" 2>&1 | sed 's/^/    /'
        echo "DRY host\$ python3 -I -c \"\$IMX8MN_PY\" tree $IMX8MN_UART_SHOWN <rundir>/console.raw <rundir>/console.ts --entries $n 2> <rundir>/events.log"
        echo "    at NXP's root shell 'reboot', then nothing typed: per entry <= $boot_s s to 'yakogl: go' (the first $((boot_s + wait_s)) s), <= $((RUN_BOUND + RESET_GRACE)) s to U-Boot SPL (deqp $RUN_BOUND s + $RESET_GRACE s)"
        echo "    after entry $((n - 1)): 'yakogl: no boots left' (<= $boot_s s) and NXP's login (<= $RETURN_BOUND s); the console's hold $cap s, the lock's $HOLD_MAX s"
        imx8mn_step disarm 2>&1 | sed 's/^/    /'
        echo "DRY host\$ python3 -I tools/cts/imx8mn-console-split.py --count $n <rundir>/console.raw $out   # $out/e00..e$(printf %02d $((n - 1))).console.txt"
        echo "DRY host\$ es2_stage1 $out   # tools/cts/es2-tree-gate.py on tree.txt and the <stamp>-eNN-$sha8/console.txt copies"
        exit 0
    fi
    [ -e "$out/tree.txt" ] && die "$out/tree.txt exists: a tree record is never overwritten (name another OUTDIR)" 2
    imx8mn_tree_open "boot.scr (standalone, the counted table form)" \
        "$wait_s s for Linux's shutdown, per entry $boot_s s to the go and $RUN_BOUND + $RESET_GRACE s to U-Boot SPL, $RETURN_BOUND s to the login"
    imx8mn_lock
    imx8mn_step stage --table "$IMG" "$n" || {
        rc=$?
        case $rc in 2 | 3) note "tree: stage refused (rc $rc): nothing of this tree was written" >&2; exit 3 ;; esac
        imx8mn_tree_undo "stage failed (rc $rc)"
        exit 6
    }
    imx8mn_step arm "$n" || { rc=$?; imx8mn_tree_undo "arm failed (rc $rc)"; exit 6; }
    echo "=== imx8mn tree: the console of $n boots $(date '+%F %T')"
    imx8mn_py tree "$BOARD_UART" "$rd/console.raw" "$rd/console.ts" --entries "$n" --wait "$wait_s" --boot-bound "$boot_s" \
        --run-bound "$RUN_BOUND" --reset-grace "$RESET_GRACE" --return-bound "$RETURN_BOUND" 2> "$rd/events.log" || rc=$?
    meta session_rc "$rc"
    meta t_back "$(imx8mn_ev "$rd" linux_back)"
    meta entries_reset "$(grep -c ' entry_reset ' "$rd/events.log")"
    console_from_ts
    [ ! -s "$rd/events.log" ] || sed 's/^/    /' "$rd/events.log"
    imx8mn_tree_undo "the console is done (rc $rc)" || drc=6
    meta disarmed "$([ "$drc" = 0 ] && echo yes || echo no)"
    case $rc in
    0) ;;
    3 | 4 | 5) note "tree: the board was not rebooted (rc $rc: $(tail -1 "$rd/events.log"))" >&2; exit 3 ;;
    *) note "tree: the console of the boots stopped (rc $rc): $(grep -E ' (fell_through|entry_wrong|extra_entry|boot_bound|run_bound|return_bound|console_lost) ' "$rd/events.log" | head -1)" >&2 ;;
    esac
    imx8mn_tree_files copies
    es2_stage1 "$out" || s1=1
    [ "$rc" = 0 ] || exit "$rc"
    [ "$drc" = 0 ] || exit "$drc"
    [ "$src" = 0 ] && [ "$s1" = 0 ] || exit 1
    echo TREE-EXIT
    exit 0
}

# (IMX8MN_TOOLS_DIR: where the driver finds uart_rfc2217.py and board/console_xfer.py)
imx8mn_py() { IMX8MN_TOOLS_DIR=$HERE python3 -I -c "$IMX8MN_PY" "$@"; }

# ---- the console driver -----------------------------------------------------------
# Standard library only, and two files of tools/: board/console_xfer.py (the
# files' bytes) and, for rfc2217://, uart_rfc2217.py.
#   status ADDR
#       state=login|shell|uboot|autoboot|jog|silent on stdout. Exit 0 for an
#       answer, 5 for silence, 4 busy or unreachable.
#   linux ADDR [--from linux|power] [--wait S] [--return-bound S]
#       NXP's Linux at its login (linux()); events on stderr. Exit as session.
#   lines linux | lines probe|run --addr A --window W --size N --crc C --mmc-dev D
#         [--staged [--selector N]]
#       the U-Boot lines the session would type, one per line; exit 2 if one
#       is refused. Opens nothing.
#   session probe|run ADDR RAW TS [--image F] --addr A --window W --mmc-dev D
#           --from linux|power --wait S --xfer-bound S --run-bound S
#           --return-bound S --reads-dir DIR [--end-re RE] [--reset-grace S]
#           [--staged [--selector N]]
#       (run: ends on RE, the image's own end line, then waits --reset-grace
#       for SPL; --run-bound is the bound for the end line or SPL, a hang)
#       the session (the header of tools/board/imx8mn.sh); events on stderr.
#       Exit 0 as asked; 3 stopped before the board was changed; 4 busy or
#       unreachable; 5 silent; 6 a step at the prompt failed, Linux started and
#       back; 7 the board not back (or no autoboot line, or no prompt); 8 the
#       jog image started instead of the prompt.
#   scan EVENTS [--probe]
#       "imx8mn-scan: verdict=<word> phases=<a,b,...>"; exit 0 for done or probe_ok.
#   check LINE...
#       exit 0 when every LINE may be typed at U-Boot's prompt, 2 if not.
#   bound loady SIZE | bound stage FILE
#       "<seconds> <bytes sent>": the transfer's bound for SIZE bytes over
#       loady, or the lock's hold for staging FILE (its gzip when that pays),
#       from LOADY_BPS or console_xfer.py's expected_seconds(), and MARGIN.
#       Opens nothing.
#   files stage|arm|disarm ADDR [--zephyr F --left N [--table]] [--scr F]
#         [--expect N] [--hold S] [--plan]
#       the standalone files (below); --plan prints the steps and opens nothing.
#   tree ADDR RAW TS --entries N [--wait S] [--boot-bound S] [--run-bound S]
#        [--reset-grace S] [--return-bound S]
#       at NXP's Linux with boot.scr armed for a table of N: `reboot`, then the
#       one console of the N boots and NXP's login, nothing typed (tree()).
#   leave ADDR [--return-bound S]
#       from NXP's Linux to the jog image by `reboot` (nothing typed when it
#       runs already). Exit as session.
read -r -d '' IMX8MN_PY <<'PY' || true
import argparse, binascii, importlib.util, os, re, select, socket, sys, time, zlib

WHO = "<BOARD_UART>"
TOOLS = os.environ.get("IMX8MN_TOOLS_DIR", "")
SOH, STX, EOT, ACK, NAK, CAN = 1, 2, 4, 6, 0x15, 0x18
# not crc32's "==> <value>", which a read can end inside
PROMPT = re.compile(rb"(?<!=)=> ?$")
LOGIN = re.compile(rb"login: ?$")
SHELL = re.compile(rb"[#$] ?$")
PW_ASKED = re.compile(rb"[Pp]assword[:] ?$")
AUTOBOOT = re.compile(rb"Hit any key to stop autoboot")
SPL = re.compile(rb"U-Boot SPL ")
# the jog chain's small U-Boot going on to the full one, which stops at its prompt
FULL = re.compile(rb"^jog: full U-Boot", re.M)
# the start of a later line that only a boot prints (wait_boot)
BOOTING = re.compile(rb"^(?=U-Boot 20\d\d\.|jog: full U-Boot)", re.M)
# a power start's keys: Ctrl-C last, so that the prompt it leaves is an empty one
KEYS = b" \x03"
# a whole line of the jog image; "jog: full U-Boot" is the small U-Boot going on
# to the full one and "jog: stopped" the full U-Boot's answer to a key that
# stopped its autoboot (its prompt follows), neither the image
JOG = re.compile(rb"^jog:(?! full U-Boot| stopped[\r\n])[^\r\n]*[\r\n]", re.M)
READY = re.compile(rb"Ready for binary \(ymodem\) download[^\n]*\n")
TOTAL = re.compile(rb"## Total Size\s*= 0x[0-9a-fA-F]+ = (\d+) Bytes")
CRC = re.compile(rb"==> ([0-9a-fA-F]{8})")
READ = re.compile(r"^(\d+) bytes read in ", re.M)
STAGED = "/yakogl/zephyr.bin"   # stage's file, on U-Boot's mmc 2:1
# the table selector's registers, SNVS LPGPR1 and LPGPR2 (imx8mn-boot.cmd)
SEL_W0, SEL_W1 = 0x30370094, 0x30370098
HEX = r"0x[0-9a-fA-F]{1,8}"
ALLOW = [re.compile("^" + p + "$") for p in (
    "version", "bdinfo", "printenv", "mmc list", "mmc dev [0-9]", "mmc part",
    "loady " + HEX, "crc32 " + HEX + " " + HEX, "dcache off", "icache off", "go " + HEX, "boot",
    "printenv linux_bootcmd", "run linux_bootcmd",
    # is /boot.scr there, and Linux without the scan that takes it (linux_way)
    "fatls mmc 2:1", "printenv bsp_bootcmd", "run sr_ir_v2_cmd", "run bsp_bootcmd",
    # run --staged: the one file, and the selector's two words (entries 0..98)
    "fatload mmc 2:1 " + HEX + " " + re.escape(STAGED), r"mw\.l 0x30370094 0",
    r"mw\.l 0x30370098 0x534500(?:[0-5][0-9a-f]|6[0-2])", r"md\.l 0x3037009[48] 1")]
BAD = re.compile(r"[;&|$'\"\\<>`(){}\t]")
# the two Linux lines (at the console's login and its root shell)
LINUX_LINES = ("root", "reboot")


def tool(name):
    """The module NAME.py of tools/, loaded by path (python3 -I has no path to it)."""
    spec = importlib.util.spec_from_file_location(os.path.basename(name), os.path.join(TOOLS, name + ".py"))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


XFER = tool("board/console_xfer")


def ev(word, detail=""):
    sys.stderr.write("imx8mn: %.3f %s%s\n" % (time.time(), word, (" " + detail) if detail else ""))
    sys.stderr.flush()


def check(line):
    if BAD.search(line) or "saveenv" in line or "setenv" in line:
        return False
    return any(r.match(line) for r in ALLOW)


def reads(dev):
    return ["version", "bdinfo", "printenv", "mmc list", "mmc dev %d" % dev, "mmc part"]


def sel_words(sel):
    """[(register, word)] that give the image the table's entry SEL."""
    return [] if sel is None else [(SEL_W0, 0), (SEL_W1, 0x53450000 | sel)]


def run_lines(addr, size, staged=False, sel=None):
    """The load, the CRC, the selector's writes and reads (none without SEL),
    the two caches, the go."""
    words = sel_words(sel)
    return (["fatload mmc 2:1 %s %s" % (addr, STAGED) if staged else "loady " + addr, "crc32 %s 0x%x" % (addr, size)] +
            ["mw.l 0x%x %s" % (r, "0x%x" % w if w else "0") for r, w in words] +
            ["md.l 0x%x 1" % r for r, _ in words] + ["dcache off", "icache off", "go " + addr])


# from the prompt to NXP's Linux (linux_way), each line with when it is typed
LINUX_WAY = (
    ("fatls mmc 2:1", ""),
    ("printenv linux_bootcmd", "no /boot.scr there"),
    ("run linux_bootcmd", "when it shows the variable"),
    ("boot", "when it does not"),
    ("printenv bsp_bootcmd", "/boot.scr there: Linux without the scan that runs it"),
    ("run sr_ir_v2_cmd", "then"),
    ("run bsp_bootcmd", "then"))


class Gone(Exception):
    pass


class Console:
    def __init__(self, addr, raw, ts):
        self.addr = addr
        self.raw = open(raw, "ab") if raw else None
        self.ts = open(ts, "ab") if ts else None
        self.buf = bytearray()
        self.line = bytearray()
        self.link = self.sock = None
        self.fd = None
        self.connect()

    def connect(self):
        addr, early = self.addr, b""
        if addr.startswith("/"):
            import termios, tty
            self.fd = os.open(addr, os.O_RDWR | os.O_NOCTTY | os.O_NONBLOCK)
            tty.setraw(self.fd)
            a = termios.tcgetattr(self.fd)
            a[4] = a[5] = termios.B115200
            termios.tcsetattr(self.fd, termios.TCSANOW, a)
        elif addr.startswith("rfc2217://"):
            link, got = tool("uart_rfc2217").open_link("imx8mn", argparse.Namespace(addr=addr, baud=115200), 5, 4)
            if link is None:
                raise Gone("busy" if got == 4 else "rfc2217 rc %s" % got)
            self.link, self.sock, early = link, link.sock, got
        else:
            host, _, port = addr.rpartition(":")
            try:
                self.sock = socket.create_connection((host, int(port)), timeout=5)
            except (OSError, ValueError) as e:
                raise Gone("unreachable (%s)" % (getattr(e, "strerror", None) or type(e).__name__))
            # a bridge that holds another client says "busy" and closes
            end = time.time() + 0.5
            while time.time() < end:
                r, _, _ = select.select([self.sock], [], [], 0.1)
                if not r:
                    continue
                try:
                    c = self.sock.recv(4096)
                except OSError:
                    c = b""
                if not c:
                    raise Gone("busy" if b"busy" in early else "accepted and closed at once")
                early += c
            if b"busy" in early:
                raise Gone("busy")
        if early:
            self.take(early)

    def reopen(self):
        """A new connection; buf and the record files go on, a cut line ended."""
        self.close()
        if self.sock:
            self.sock.close()
        if self.fd is not None:
            os.close(self.fd)
        self.link = self.sock = self.fd = None
        self.connect()

    def fileno(self):
        return self.fd if self.fd is not None else self.sock.fileno()

    def take(self, data):
        if self.raw:
            self.raw.write(data)
            self.raw.flush()
        self.buf += data
        for c in data:
            if c == 10:
                self.stamp()
            else:
                self.line.append(c)

    def stamp(self):
        if self.ts:
            self.ts.write(b"%.3f " % time.time() + bytes(self.line).replace(b"\r", b"").replace(b"\0", b"") + b"\n")
            self.ts.flush()
        self.line = bytearray()

    def poll(self, timeout):
        r, _, _ = select.select([self.fileno()], [], [], max(0.0, timeout))
        if not r:
            return b""
        try:
            c = os.read(self.fd, 4096) if self.fd is not None else self.sock.recv(4096)
        except BlockingIOError:
            return b""
        except OSError:
            c = b""
        if not c:
            raise Gone("the console closed")
        if self.link:
            c = self.link.feed(c)
        self.take(c)
        return c

    def send(self, b):
        if self.link:
            b = b.replace(b"\xff", b"\xff\xff")
        if self.fd is not None:
            os.write(self.fd, b)
        else:
            self.sock.sendall(b)

    def close(self):
        if self.line:
            self.stamp()

    def wait(self, pats, timeout, since):
        """The first of pats ([(name, regex, anchored)]) in the console from
        byte `since` on: (name, end of the match), or (None, None)."""
        end = time.time() + timeout
        scanned = since
        while True:
            for name, rx, anchored in pats:
                if anchored:
                    m = rx.search(bytes(self.buf[max(since, len(self.buf) - 128):]).replace(b"\0", b""))
                    if m:
                        return name, len(self.buf)
                else:
                    # searched in place, so that ^ knows the byte before
                    m = rx.search(self.buf, max(since, scanned - 256))
                    if m:
                        return name, m.end()
            scanned = len(self.buf)
            left = end - time.time()
            if left <= 0:
                return None, None
            self.poll(min(left, 0.5))

    def quiet(self, s):
        end = time.time() + s
        while time.time() < end:
            self.poll(end - time.time())


def open_console(addr, raw, ts):
    """Console(); a bridge that is busy is tried again for IMX8MN_CONSOLE_WAIT s."""
    end = None
    while True:
        try:
            return Console(addr, raw, ts)
        except Gone as e:
            end = end or time.time() + int(os.environ.get("IMX8MN_CONSOLE_WAIT") or 0)
            if str(e) != "busy" or time.time() >= end:
                raise
            ev("console_busy")
            time.sleep(2)


def typed(con, line, uboot=True):
    """Types LINE (checked again right before), its echo compared, then CR.
    Returns the console offset after the CR, or None."""
    if (uboot and not check(line)) or (not uboot and line not in LINUX_LINES):
        ev("refused", line)
        raise SystemExit(3)
    for _ in range(3):
        mark = len(con.buf)
        b = line.encode()
        for i in range(0, len(b), 8):
            con.send(b[i:i + 8])
            time.sleep(0.01)
        name, _ = con.wait([("echo", re.compile(re.escape(b)), False)], 3, mark)
        if name:
            # the event first: a session killed in between must not leave a go
            # that was sent and not recorded (tree --jog would run it again)
            ev("typed", line)
            con.send(b"\r")
            return len(con.buf)
        ev("echo_wrong", line)
        con.send(b"\x03")
        con.wait([("prompt", PROMPT, True)], 3, len(con.buf))
    return None


def command(con, line, bound=30):
    at = typed(con, line)
    if at is None:
        return False, ""
    name, _ = con.wait([("prompt", PROMPT, True)], bound, at)
    text = bytes(con.buf[at:]).replace(b"\r", b"").decode("utf-8", "replace")
    if name:
        text = text.rsplit("\n", 1)[0] + "\n" if "\n" in text else ""
    return bool(name), text


STATES = [("uboot", PROMPT, True), ("login", LOGIN, True), ("password", PW_ASKED, True),
          ("shell", SHELL, True), ("autoboot", AUTOBOOT, False), ("jog", JOG, False)]


def state(con):
    mark = len(con.buf)
    con.send(b"\x03")
    name, _ = con.wait(STATES, 3, mark)
    for t in (5, 10):
        if name:
            break
        con.send(b"\r")
        name, _ = con.wait(STATES, t, mark)
    # nothing new: a jog line that came as the console opened still counts
    return name or ("jog" if JOG.search(con.buf) else "silent")


def keys_to_prompt(con, at, keys, every, bound):
    """Sends KEYS every EVERY s until the prompt shows (from byte AT on) and
    answers a Ctrl-C: 0; 8 when the jog image starts instead, 7 for neither.
    "jog: full U-Boot" ends the keys: that U-Boot stops by itself.
    Never a CR: at the prompt an empty line repeats the last command."""
    end = time.time() + bound
    while time.time() < end:
        if keys and FULL.search(con.buf, at):
            ev("full_uboot", "no more keys")
            keys = b""
        if keys:
            con.send(keys)
        name, _ = con.wait([("prompt", PROMPT, True), ("jog", JOG, False), ("login", LOGIN, True)], every, at)
        if name == "prompt":
            con.quiet(0.3)
            con.send(b"\x03")
            if con.wait([("prompt", PROMPT, True)], 3, len(con.buf))[0]:
                ev("prompt")
                return 0
        elif name == "jog":
            return jog_started()
        elif name == "login":
            ev("no_prompt", "the keys did not stop U-Boot: NXP's Linux started")
            return 7
    ev("no_prompt", "keys sent for %d s, the prompt did not show" % bound)
    return 7


def jog_started():
    ev("jog_started", "the jog image started instead of U-Boot's prompt: power-cycle again with IMX8MN_FROM=power")
    return 8


def wait_boot(con, a, at):
    """KEYS every 0.1 s until the power cycle's boot shows after byte AT: the
    offset its output is judged from, or None within a.wait. A console lost on
    the way is opened again; what the lost one still held may hide the SPL line,
    so a later line of a boot (BOOTING) on the new one counts too."""
    end, pats, down = time.time() + a.wait, [("spl", SPL, False)], False
    while time.time() < end:
        try:
            if down:
                at = len(con.buf)
                con.reopen()
                down, pats = False, [("spl", SPL, False), ("boot", BOOTING, False)]
                ev("console_reopened")
            con.send(KEYS)
            name, pos = con.wait(pats, 0.1, at)
            if name:
                ev(name + "_seen", "" if name == "spl" else "its U-Boot SPL line was lost with the console")
                return pos
        except (Gone, OSError) as e:
            if not down:
                # no str(e) of an OSError: it can hold the address
                ev("console_dropped", str(e) if isinstance(e, Gone) else e.strerror or type(e).__name__)
            down = True
            time.sleep(0.5)
    ev("no_autoboot", "no U-Boot SPL within %d s%s" % (a.wait, ", the console is gone" if down else ""))
    return None


def reach_prompt(con, a, st=None):
    """0 at the prompt; or the session's exit code. ST: the state, when read."""
    if a.frm == "power":
        ev("waiting", "for U-Boot SPL of a power cycle, keys sent from now on")
        ask, at = os.environ.get("IMX8MN_ASK"), len(con.buf)
        if ask:
            # the session switches the power on this line (tree --jog)
            ev("power_cycle_asked", ask)
            print("imx8mn-power-cycle: %s within=%ds" % (ask, a.wait))
            sys.stdout.flush()
        at = wait_boot(con, a, at)
        return 7 if at is None else keys_to_prompt(con, at, KEYS, 0.1, 60)
    if st is None:
        st = state(con)
        ev("state", st)
    if st == "silent":
        return 5
    if st == "jog":
        ev("stopped", "the jog image runs and nothing was typed: a power cycle with IMX8MN_FROM=power is needed")
        return 3
    if st == "password":
        ev("stopped", "the console asks for a password, so nothing was typed")
        return 3
    if st == "uboot":
        ev("prompt")
        return 0
    if st == "autoboot":
        name, at = "autoboot", len(con.buf)
    else:
        if st == "login":
            mark = typed(con, "root", uboot=False)
            n, _ = con.wait([("shell", SHELL, True), ("password", PW_ASKED, True)], 30, mark or len(con.buf))
            if n != "shell":
                ev("stopped", "no root shell after the login: nothing changed")
                return 3
        if typed(con, "reboot", uboot=False) is None:
            ev("stopped", "the shell did not echo 'reboot'")
            return 3
        ev("reboot_typed")
        name, at = con.wait([("autoboot", AUTOBOOT, False), ("jog", JOG, False)], a.wait, len(con.buf))
    if name == "jog":
        return jog_started()
    if not name:
        ev("no_autoboot", "within %d s" % a.wait)
        return 7
    ev("autoboot_seen")
    return keys_to_prompt(con, at, b" ", 0.25, 15)


def get_byte(con, pend, allowed, timeout):
    end = time.time() + timeout
    while True:
        while pend:
            c = pend.pop(0)
            if c in allowed:
                return c
        left = end - time.time()
        if left <= 0:
            return None
        pend += con.poll(min(left, 1.0))


def block(kind, seq, payload):
    return bytes((kind, seq & 0xff, 0xff - (seq & 0xff))) + payload + binascii.crc_hqx(payload, 0).to_bytes(2, "big")


def ymodem(con, pend, name, data, bound):
    """YMODEM-1K to U-Boot's loady. True when every block was acknowledged."""
    end = time.time() + bound
    if get_byte(con, pend, {0x43}, 60) is None:
        ev("ymodem_failed", "no 'C' from loady")
        return False
    hdr = (name.encode() + b"\0" + str(len(data)).encode() + b"\0").ljust(128, b"\0")
    blocks = [block(SOH, 0, hdr)]
    for i in range(0, len(data), 1024):
        blocks.append(block(STX, i // 1024 + 1, data[i:i + 1024].ljust(1024, b"\x1a")))
    for n, pkt in enumerate(blocks):
        for _ in range(10):
            if time.time() > end:
                ev("ymodem_failed", "the transfer bound ran out at block %d" % n)
                return False
            con.send(pkt)
            r = get_byte(con, pend, {ACK, NAK, CAN}, 10)
            if r == ACK:
                break
            if r == CAN:
                ev("ymodem_failed", "U-Boot cancelled at block %d" % n)
                return False
        else:
            ev("ymodem_failed", "block %d not acknowledged" % n)
            return False
        if n == 0 and get_byte(con, pend, {0x43}, 10) is None:
            ev("ymodem_failed", "no 'C' after the header block")
            return False
    con.send(bytes((EOT,)))
    r = get_byte(con, pend, {ACK, NAK}, 10)
    if r == NAK:
        con.send(bytes((EOT,)))
        r = get_byte(con, pend, {ACK}, 10)
    if r != ACK:
        ev("ymodem_failed", "EOT not acknowledged")
        return False
    if get_byte(con, pend, {0x43}, 3) is not None:
        con.send(block(SOH, 0, b"\0" * 128))
        get_byte(con, pend, {ACK}, 5)
    ev("ymodem_sent", "bytes=%d blocks=%d" % (len(data), len(blocks) - 1))
    return True


def boot_scr(con):
    """Whether /boot.scr is on the eMMC's FAT partition: True, False, or None
    when U-Boot's list did not come whole (its own count of files is checked)."""
    good, text = command(con, "fatls mmc 2:1")
    names = re.findall(r"^ *(?:\d+|<SYM>)   (\S.*?) *$", text, re.M)
    total = re.search(r"^(\d+) file\(s\), \d+ dir\(s\)", text, re.M)
    if any(n.lower() == "boot.scr" for n in names):
        found = True
    else:
        found = False if good and total and int(total.group(1)) == len(names) else None
    ev("boot_scr", {True: "present", False: "absent", None: "unknown"}[found])
    return found


def linux_way(con):
    """The lines that start NXP's Linux from the prompt and never an armed
    /boot.scr (LINUX_WAY), or None: refused, the event says why. With /boot.scr
    there they are linux_bootcmd's own steps without its `bootflow scan`."""
    armed = boot_scr(con)
    if armed is None:
        ev("linux_refused", "U-Boot did not list the eMMC's FAT partition (fatls mmc 2:1), so /boot.scr may be armed and starting Linux could start its image: "
           "nothing was started. Ask again; if the list never comes whole, read it by hand at the prompt")
        return None
    if not armed:
        good, text = command(con, "printenv linux_bootcmd")
        # the jog chain has the variable, and its `boot` starts the jog image
        return ["run linux_bootcmd" if good and re.search(r"^linux_bootcmd=\S", text, re.M) else "boot"]
    good, text = command(con, "printenv bsp_bootcmd")
    m = re.search(r"^bsp_bootcmd=(.*)$", text, re.M)
    if not good or not m or "run loadimage" not in m.group(1) or re.search(r"script|bootflow|source|jog|linux_bootcmd|run bootcmd", m.group(1)):
        ev("linux_refused", "/boot.scr is armed on the eMMC's FAT partition, and bsp_bootcmd is not the known way to NXP's Linux without it: nothing was started. "
           "The way out: at this prompt 'fatrm mmc 2:1 /boot.scr' by hand, then tools/board.sh imx8mn linux and disarm")
        return None
    return ["run sr_ir_v2_cmd", "run bsp_bootcmd"]


def start_linux(con, a, way):
    """Types linux_way()'s lines and waits for the login."""
    for line in way[:-1]:
        if not command(con, line)[0]:
            ev("step_failed", line)
            return False
    line = way[-1]
    at = typed(con, line)
    if at is None:
        con.send(b"\x03")
        con.quiet(0.5)
        con.send(line.encode() + b"\r")
        at = len(con.buf)
        ev("typed_blind", line)
    ev("boot_typed", line)
    return linux_back(con, a, at)


def boot_linux(con, a):
    """From the prompt to NXP's Linux and its login; False also when refused."""
    way = linux_way(con)
    return way is not None and start_linux(con, a, way)


def came_back(con, a, at):
    """What the board comes up with: "linux" (NXP's login), "jog" (the jog
    image), or None within the return bound."""
    name, _ = con.wait([("linux", LOGIN, True), ("jog", JOG, False)], a.return_bound, at)
    if name:
        ev(name + "_back")
    else:
        ev("return_bound", "no login and no jog image within %d s" % a.return_bound)
    return name


def linux_back(con, a, at):
    return came_back(con, a, at) == "linux"


def load_loady(con, a, line, data):
    """The image over the console: True when U-Boot has all its bytes."""
    at = typed(con, line)
    if at is None:
        return False
    name, pos = con.wait([("ready", READY, False)], 10, at)
    if not name:
        ev("loady_failed", "no 'Ready for binary' line")
        return False
    ev("loady_ready")
    pend = bytearray(con.buf[pos:])
    sent = ymodem(con, pend, os.path.basename(a.image), data, a.xfer_bound)
    if not sent:
        con.send(bytes((CAN,)) * 5)
        con.quiet(2)
        con.send(b"\x03")
    name, _ = con.wait([("prompt", PROMPT, True)], 15, len(con.buf) - len(pend))
    m = TOTAL.search(bytes(con.buf[pos:]))
    if not sent or not name or not m:
        ev("load_failed", "sent=%s prompt=%s total=%s" % (sent, bool(name), m.group(1).decode() if m else "none"))
        return False
    return size_is(int(m.group(1)), data)


def load_staged(con, a, line, data):
    """The image `stage` left on the eMMC: True when U-Boot read as many bytes."""
    good, text = command(con, line, a.xfer_bound)
    if not good:
        ev("load_failed", "no prompt after the fatload within %d s" % a.xfer_bound)
        return False
    m = READ.search(text)
    if not m:
        ev("staged_missing", "U-Boot read no %s from mmc 2:1: %s" % (STAGED, " ".join(text.split())[:200] or "no answer"))
        return False
    return size_is(int(m.group(1)), data)


def size_is(got, data):
    if got != len(data):
        ev("size_mismatch", "board=%d host=%d" % (got, len(data)))
    return got == len(data)


def selector(con, lines, words):
    """Types the selector's writes and reads (run_lines): True when every word
    reads back, or there is none to write."""
    for line in lines[:len(words)]:
        if not command(con, line)[0]:
            ev("step_failed", line)
            return False
    for line, (reg, word) in zip(lines[len(words):], words):
        good, text = command(con, line)
        m = re.search(r"^%08x: ([0-9a-f]{8})\b" % reg, text, re.M)
        if not good or not m or int(m.group(1), 16) != word:
            ev("selector_mismatch", "0x%x board=%s host=%08x" % (reg, m.group(1) if m else "none", word))
            return False
    if words:
        ev("selector_ok", "%08x/%08x" % tuple(w for _, w in words))
    return True


def session(a):
    data = b""
    if a.mode == "run":
        data = open(a.image, "rb").read()
        if len(data) > int(a.window, 16):
            ev("stopped", "the image does not fit the window")
            return 3
    try:
        con = open_console(a.uart, a.raw, a.ts)
    except Gone as e:
        ev("console_failed", str(e))
        return 4
    ev("console_open")
    try:
        rc = reach_prompt(con, a)
        if rc:
            return rc
        if a.mode == "probe":
            out, ok = [], True
            for i, line in enumerate(reads(a.mmc_dev), 1):
                good, text = command(con, line)
                ok = ok and good
                ev("read", "%d %s %s" % (i, line.replace(" ", "-"), "answered" if good else "unanswered"))
                f = os.path.join(a.reads_dir, "uboot-read-%d-%s.txt" % (i, line.replace(" ", "-")))
                with open(f, "w") as o:
                    o.write(text)
                out.append("imx8mn-read: %d %s %s" % (i, line, "answered" if good else "unanswered"))
            way = linux_way(con)
            back = way is not None and start_linux(con, a, way)
            out.append("imx8mn-reads: verdict=%s boot=%s linux=%s" % ("answered" if ok else "unanswered", "typed" if way else "refused", "back" if back else "not_back"))
            with open(os.path.join(a.reads_dir, "uboot-reads.txt"), "w") as o:
                o.write("\n".join(out) + "\n")
            if not back:
                return 7
            return 0 if ok else 6
        # run: the load and its size, the CRC, the selector, the go
        lines = run_lines(a.addr, len(data), a.staged, a.selector)
        if not (load_staged if a.staged else load_loady)(con, a, lines[0], data):
            return 6 if boot_linux(con, a) else 7
        ev("size_ok", "bytes=%d" % len(data))
        good, text = command(con, lines[1])
        m = CRC.search(text.encode())
        host = "%08x" % (zlib.crc32(data) & 0xffffffff)
        if not good or not m or m.group(1).decode().lower() != host:
            ev("crc_mismatch", "board=%s host=%s" % (m.group(1).decode() if m else "none", host))
            return 6 if boot_linux(con, a) else 7
        ev("crc_ok", host)
        if not selector(con, lines[2:-3], sel_words(a.selector)):
            return 6 if boot_linux(con, a) else 7
        for line in lines[-3:-1]:
            good, _ = command(con, line)
            if not good:
                ev("step_failed", line)
                return 6 if boot_linux(con, a) else 7
        at = typed(con, lines[-1])
        if at is None:
            ev("step_failed", lines[-1])
            return 6 if boot_linux(con, a) else 7
        ev("go", a.addr)
        # the run is over when the image prints its own end line (a.end_re);
        # run_bound is only how long to wait for it before calling it a hang
        pats = [("spl", SPL, False)]
        if a.end_re:
            pats.insert(0, ("end", re.compile(a.end_re.encode()), False))
        name, at2 = con.wait(pats, a.run_bound, at)
        if name == "end":
            ev("end_line", "after the go, by the image's own end line")
            name, at2 = con.wait([("spl", SPL, False)], a.reset_grace, at2)
            if not name:
                ev("run_bound", "end line seen, no U-Boot SPL within %d s after it" % a.reset_grace)
                return 7
        elif not name:
            ev("run_bound", "no end line and no U-Boot SPL within %d s of the go" % a.run_bound)
            return 7
        ev("reset_seen")
        return 0 if came_back(con, a, at2) else 7
    except Gone as e:
        ev("console_lost", str(e))
        return 7
    finally:
        con.close()


# ---- tree: one continuous console of a counted table's boots --------------
# The lines boot.scr (tools/board/imx8mn-boot.cmd) prints: the entry and its
# selector before each go, the go, and "booting Linux" when it falls through
# (at "00": the table is done and boot.scr removed itself).
T_ENTRY = re.compile(rb"yakogl: entry 0x([0-9a-fA-F]+) selector 0x5345([0-9a-fA-F]{4})")
T_GO = re.compile(rb"yakogl: go 0x")
T_FALL = re.compile(rb"yakogl: [^\r\n]*booting Linux")
T_NOBOOTS = re.compile(rb"yakogl: no boots left")


def reboot_linux(con, st):
    """`reboot` at NXP's login or root shell (state ST): 0 typed, 3 nothing changed."""
    if st == "login":
        mark = typed(con, "root", uboot=False)
        if con.wait([("shell", SHELL, True)], 30, mark or len(con.buf))[0] != "shell":
            ev("stopped", "no root shell after the login: nothing changed")
            return 3
    elif st != "shell":
        ev("stopped", "the console is at %s, not at NXP's Linux: nothing changed" % st)
        return 3
    if typed(con, "reboot", uboot=False) is None:
        ev("stopped", "the shell did not echo 'reboot'")
        return 3
    ev("reboot_typed")
    return 0


def tree(a):
    """At NXP's Linux (boot.scr armed for a table of a.entries): `reboot`, then
    nothing typed; each boot's go within its boot bound, its reset (U-Boot SPL)
    within the run bound, and after the last entry boot.scr's own disarm and
    NXP's login. Exit 0 every entry ran in order and Linux is back; 3 nothing
    changed (not at Linux); 4 busy; 5 silent; 6 a boot went wrong (fell through
    to Linux, an entry out of order, one boot too many), Linux back; 7 a bound
    ran out or Linux is not back."""
    try:
        con = open_console(a.uart, a.raw, a.ts)
    except Gone as e:
        ev("console_failed", str(e))
        return 4
    ev("console_open")
    bad = False
    try:
        st = state(con)
        ev("state", st)
        if st == "silent":
            return 5
        rc = reboot_linux(con, st)
        if rc:
            return rc
        at = len(con.buf)
        for k in range(a.entries):
            # the first boot also waits for Linux to shut down (a.wait)
            bound = a.boot_bound + (a.wait if k == 0 else 0)
            name, pos = con.wait([("go", T_GO, False), ("fall", T_FALL, False), ("login", LOGIN, True)], bound, at)
            if name != "go":
                if name is None:
                    ev("boot_bound", "entry %d: no go within %d s" % (k, bound))
                    return 7
                line = bytes(con.buf[at:pos]).rsplit(b"\n", 1)[-1].strip().decode("utf-8", "replace")
                ev("fell_through", "before entry %d: %s" % (k, line or "NXP's login"))
                if name == "login":
                    ev("linux_back")
                    return 6
                return 6 if linux_back(con, a, pos) else 7
            m = None
            for m in T_ENTRY.finditer(bytes(con.buf[at:pos])):
                pass
            if m is None or int(m.group(1), 16) != k or int(m.group(2), 16) != k:
                bad = True
                ev("entry_wrong", "boot %d: %s" % (k, m.group(0).decode() if m else "no 'yakogl: entry' line before the go"))
            ev("entry_go", "%d" % k)
            name, at = con.wait([("spl", SPL, False)], a.run_bound + a.reset_grace, pos)
            if not name:
                ev("run_bound", "entry %d: no U-Boot SPL within %d s of the go" % (k, a.run_bound + a.reset_grace))
                return 7
            ev("entry_reset", "%d" % k)
        name, pos = con.wait([("done", T_NOBOOTS, False), ("go", T_GO, False), ("fall", T_FALL, False)], a.boot_bound, at)
        if name == "go":
            ev("extra_entry", "a go after entry %d: boot.scr counts more than %d entries" % (a.entries - 1, a.entries))
            return 6
        if name is None:
            ev("boot_bound", "no 'yakogl: no boots left' within %d s of the last reset" % a.boot_bound)
            return 7
        if name == "fall":
            bad = True
            ev("fell_through", "after the last entry, without 'no boots left' (boot.scr not removed)")
        else:
            ev("disarmed_self", "boot.scr removed itself after %d entries" % a.entries)
        if not linux_back(con, a, pos):
            return 7
        return 6 if bad else 0
    except Gone as e:
        ev("console_lost", str(e))
        return 7
    finally:
        con.close()


def status(a):
    try:
        con = open_console(a.uart, None, None)
    except Gone as e:
        print("imx8mn-status: console %s" % ("busy" if str(e) == "busy" else "unreachable"))
        return 4
    try:
        st = state(con)
    except Gone:
        st = "silent"
    print("imx8mn-status: state=%s" % st)
    return 5 if st == "silent" else 0


def linux(a):
    """NXP's Linux at its login: there already (nothing typed), or started from
    U-Boot's prompt. Exit as session()."""
    try:
        con = open_console(a.uart, None, None)
    except Gone as e:
        ev("console_failed", str(e))
        return 4
    ev("console_open")
    try:
        st = None
        if a.frm != "power":
            st = state(con)
            ev("state", st)
        if st not in ("login", "shell"):
            rc = reach_prompt(con, a, st)
            if rc:
                return rc
            way = linux_way(con)
            if way is None:
                return 3
            if not start_linux(con, a, way):
                return 7
            st = "login"
        print("imx8mn-linux: state=%s" % st)
        return 0
    except Gone as e:
        ev("console_lost", str(e))
        return 7
    finally:
        con.close()


def leave(a):
    """From NXP's Linux to the jog image: a warm reboot starts it."""
    try:
        con = open_console(a.uart, None, None)
    except Gone as e:
        ev("console_failed", str(e))
        return 4
    try:
        st = state(con)
        ev("state", st)
        if st == "silent":
            return 5
        if st == "jog":
            ev("jog_back")
            return 0
        rc = reboot_linux(con, st)
        return rc or (0 if came_back(con, a, len(con.buf)) == "jog" else 7)
    except Gone as e:
        ev("console_lost", str(e))
        return 7
    finally:
        con.close()


def scan(a):
    seen, phases = {}, []
    try:
        rows = open(a.events, errors="replace").read().splitlines()
    except OSError:
        rows = []
    for row in rows:
        p = row.split(" ", 3)
        if len(p) < 3 or p[0] != "imx8mn:":
            continue
        w = p[2]
        if w not in seen:
            phases.append(w)
        seen[w] = p[3] if len(p) > 3 else ""
    st = seen.get("state", "")
    unanswered = any(r.endswith(" unanswered") for r in rows if " read " in r)
    if "console_failed" in seen:
        v = "no_console"
    elif "refused" in seen or "stopped" in seen:
        v = "stopped"
    elif st == "silent":
        v = "no_answer"
    elif "jog_started" in seen:
        v = "jog_started"
    elif "no_autoboot" in seen:
        v = "no_autoboot"
    elif "prompt" not in seen:
        v = "no_prompt"
    elif a.probe:
        ok = "read" in seen and not unanswered and "boot_typed" in seen and "linux_back" in seen
        v = "probe_ok" if ok else "probe_failed"
    elif "go" not in seen:
        v = next((w for w in ("selector_mismatch", "crc_mismatch", "size_mismatch", "staged_missing", "load_failed", "loady_failed", "step_failed") if w in seen), "no_go")
    elif "reset_seen" not in seen:
        v = "no_reset"
    elif "linux_back" not in seen and "jog_back" not in seen:
        v = "not_back"
    else:
        v = "done"
    print("imx8mn-scan: verdict=%s phases=%s" % (v, ",".join(phases) or "none"))
    return 0 if v in ("done", "probe_ok") else 1


# ---- the files: stage, arm, disarm (docs/standalone-boot.md) ----------------
# Through NXP's Linux root shell on the console. The partition is where NXP's
# image mounts it. Only the lines of lallow() are typed; no saveenv, no
# fw_setenv, nothing outside these four paths.
MNT = "/run/media/boot-mmcblk2p1"
DIR = MNT + "/yakogl"
F_ZEPH, F_LEFT, F_SCR = DIR + "/zephyr.bin", DIR + "/left", MNT + "/boot.scr"
RC = "; echo yk-rc=$?"
_F = "(?:%s)" % "|".join(re.escape(x) for x in (F_ZEPH, F_LEFT, F_SCR))
_FP = _F + "(?:\\.part|\\.gz)?"
LALLOW = [re.compile("^(?:" + p + ")" + re.escape(RC) + "$") for p in (
    "stty -?echo|stty echo|sync", "echo 3 > /proc/sys/vm/drop_caches",
    "test -s " + re.escape(MNT + "/tee.bin"), "test -[sd] " + _F, "test ! -e " + _F,
    "test -d " + re.escape(DIR), "mkdir -p " + re.escape(DIR), "rmdir " + re.escape(DIR),
    "grep -qx -e [0-9]{2} -e [0-9]{2}/[0-9]{2} " + re.escape(F_LEFT),
    "command -v gunzip", "gunzip -c " + _F + "\\.gz > " + _F + "\\.part",
    "mv " + _F + "\\.part " + _F, "sha256sum " + _F, "rm -f " + _FP,
    # the transfer's lines, for the file on its way only, never the final name
    *XFER.line_forms(_F + "(?:\\.part|\\.gz)"))]


def lcheck(line):
    return any(r.match(line) for r in LALLOW)


class Stop(Exception):
    pass


def lrun(con, body, bound=60):
    """One line at the root shell; (rc, text). A line outside lallow() is refused."""
    line = body + RC
    if not lcheck(line):
        ev("refused", body[:80])
        raise SystemExit(3)
    mark = len(con.buf)
    b = line.encode() + b"\r"
    for i in range(0, len(b), 256):
        con.send(b[i:i + 256])
        time.sleep(0.02)
    name, pos = con.wait([("rc", re.compile(rb"yk-rc=(\d+)\r?\n"), False)], bound, mark)
    if not name:
        raise Stop("no answer to %s" % body[:60])
    text = bytes(con.buf[mark:pos]).replace(b"\r", b"").decode("utf-8", "replace")
    rc = int(re.findall(r"yk-rc=(\d+)\n", text)[-1])
    con.wait([("prompt", SHELL, True)], 15, pos)
    return rc, text


def undo(text):
    print("UNDO: " + text)
    sys.stdout.flush()


def plan(op, zeph=b"", left=b"", scr=b""):
    """The steps: ("chk", line, why) | ("do", line, undo) | ("put", path, data, undo)."""
    tee = ("chk", "test -s %s/tee.bin" % MNT, "the boot partition is not mounted or is not NXP's")
    if op == "stage":
        return [tee, ("chk", "test ! -e " + F_ZEPH, "already staged: disarm first"),
                ("chk", "test ! -e " + F_SCR, "a boot.scr is there: disarm first"),
                ("do", "mkdir -p " + DIR, "rmdir %s; sync" % DIR),
                ("put", F_ZEPH, zeph, "rm -f %s; sync" % F_ZEPH),
                ("put", F_LEFT, left, "rm -f %s; sync" % F_LEFT)]
    if op == "arm":
        return [tee, ("chk", "test -s " + F_ZEPH, "no staged image: stage first"),
                ("chk", "test -s " + F_LEFT, "no boot count: stage first"),
                ("chk", "test ! -e " + F_SCR, "already armed"),
                ("put", F_SCR, scr, "rm -f %s; sync" % F_SCR)]
    return [tee] + [("do", "rm -f " + f, "none: this removes it; stage and arm put it back")
                    for f in (F_SCR, F_LEFT, F_ZEPH)] + [("rmdir", "rmdir " + DIR, "mkdir -p %s" % DIR)]


GZ_MIN, GZ_GAIN = 4096, 0.9   # compress when the gzip is under 90 % of the image

# What the bounds come from (bound()):
#   LOADY_BPS: image bytes a second over loady (YMODEM-1K, stop-and-wait over
#     the bridge): 3202 blocks in 539 s, tools/cts/log/2026-12-25-imx8mn-gltest-9c390ea8
#   stage: console_xfer.py's expected_seconds(), with STAGE_RTT seconds a round
#     trip. The hold is set before the console is open, so STAGE_RTT is an upper
#     estimate, not a measurement: a 600-byte line and its answer took 0.24 s
#     (3290928 bytes in 1340 s, tools/cts/log/2026-12-26-imx8mn-standalone-bf40577f).
# Each bound is the time of the bytes actually sent (the gzip's, when stage
# compresses) times MARGIN (for stage, the segments sent again), plus a fixed
# part for what is not the transfer.
LOADY_BPS, STAGE_RTT, MARGIN = 6100, 1.0, 1.5
LOADY_FIXED, STAGE_FIXED = 120, 600


def wire_bytes(data):
    gz = gz_pays(data)
    return len(data) if gz is None else len(gz)


def bound(kind, n):
    """Seconds for N bytes sent: loady (the transfer) or stage (the lock's hold)."""
    if kind == "loady":
        return int(n * MARGIN / LOADY_BPS) + LOADY_FIXED
    return int(XFER.expected_seconds(n, STAGE_RTT) * MARGIN) + STAGE_FIXED


def gz_pays(data):
    """gzip -9 of data (mtime 0, so the bytes are the same every run) when it is clearly smaller, else None."""
    import gzip
    if len(data) < GZ_MIN:
        return None
    gz = gzip.compress(data, 9, mtime=0)
    return gz if len(gz) < GZ_GAIN * len(data) else None


def gzinfo(data):
    gz = gz_pays(data)
    return "" if gz is None else ", sent as %d gzip bytes unpacked by gunzip on the board" % len(gz)


def send(con, dest, wire):
    """The bytes to dest by console_xfer.py, the time they should take told first."""
    start = time.monotonic()
    lrun(con, "echo yk-sync=0")
    rtt = time.monotonic() - start
    print("imx8mn-files: sending %d bytes to %s: about %d s (round trip %.2f s)" % (
        len(wire), dest, round(XFER.expected_seconds(len(wire), rtt)), rtt))
    sys.stdout.flush()
    start = time.monotonic()
    try:
        again = XFER.send_file(con, dest, wire, allow=lcheck, note=lambda text: ev("resend", text))
    except XFER.XferError as e:
        raise Stop(str(e))
    except OSError as e:
        raise Gone("the console closed (%s)" % type(e).__name__)
    ev("sent", "%s %d bytes in %d s, segments sent again: %d" % (dest, len(wire), time.monotonic() - start, again))


def put(con, path, data):
    import hashlib
    wire, dest = data, path + ".part"
    gz = gz_pays(data)
    if gz is not None:
        rc, _ = lrun(con, "command -v gunzip")
        if rc:
            ev("gz", "no gunzip on the board: sending %s uncompressed" % path)
        else:
            # the gzip goes to path.gz, the board unpacks it to path.part; the
            # sha256 read back below is of the unpacked file
            wire, dest = gz, path + ".gz"
            ev("gz", "%s %d bytes sent as %d gzip bytes" % (path, len(data), len(gz)))
    send(con, dest, wire)
    if wire is not data:
        rc, _ = lrun(con, "gunzip -c %s.gz > %s.part" % (path, path), 120)
        if rc:
            raise Stop("gunzip of %s.gz failed (corrupt transfer or no space)" % path)
        rc, _ = lrun(con, "rm -f %s.gz" % path)
        if rc:
            raise Stop("cannot remove %s.gz" % path)
    for line in ("sync", "mv %s.part %s" % (path, path), "sync", "echo 3 > /proc/sys/vm/drop_caches"):
        rc, _ = lrun(con, line)
        if rc:
            raise Stop("'%s' failed" % line[:40])
    rc, text = lrun(con, "sha256sum " + path)
    m = re.search(r"^([0-9a-f]{64})  " + re.escape(path) + r"$", text, re.M)
    want = hashlib.sha256(data).hexdigest()
    if rc or not m or m.group(1) != want:
        raise Stop("read-back sha256 of %s is %s, host %s" % (path, m.group(1) if m else "none", want))
    ev("written", "%s bytes=%d sha256=%s" % (path, len(data), want))
    print("imx8mn-files: %s %d bytes sha256 %s read back" % (path, len(data), want))


def left_bytes(n, table):
    """/yakogl/left as imx8mn-boot.cmd reads it: "LL\\n", or "NN/NN\\n" for a table of N."""
    return (("%02d/%02d\n" % (n, n)) if table else ("%02d\n" % n)).encode()


def files(a):
    rd = lambda f: open(f, "rb").read() if f else b""
    zeph, scr = rd(a.zephyr), rd(a.scr)
    steps = plan(a.op, zeph, left_bytes(a.left, a.table), scr)
    if a.op == "arm" and a.expect:
        # the staged count is the one this arm is for (fresh: nothing counted yet)
        steps.insert(3, ("chk", "grep -qx -e %02d -e %02d/%02d %s" % (a.expect, a.expect, a.expect, F_LEFT),
                         "the staged boots are not %d: stage again" % a.expect))
    if a.plan:
        for s in steps:
            if s[0] == "put":
                print("UNDO: %s\nwrite %s (%d bytes%s: .part, sync, rename, sync, sha256 read back)" % (s[3], s[1], len(s[2]), gzinfo(s[2])))
            elif s[0] == "chk":
                print("check: %s (%s)" % (s[1], s[2]))
            else:
                print("UNDO: %s\nrun: %s" % (s[2], s[1]))
        return 0
    try:
        con = open_console(a.uart, None, None)
    except Gone as e:
        ev("console_failed", str(e))
        return 4
    ev("console_open")
    changed = quiet = False
    try:
        st = state(con)
        ev("state", st)
        if st == "silent":
            return 5
        if st == "login":
            mark = typed(con, "root", uboot=False)
            if con.wait([("shell", SHELL, True)], 30, mark or len(con.buf))[0] != "shell":
                ev("stopped", "no root shell after the login: nothing changed")
                return 3
        elif st != "shell":
            ev("stopped", "the console is at %s, not at NXP's Linux: nothing changed (tools/board.sh imx8mn linux starts it)" % st)
            return 3
        quiet = True
        lrun(con, "stty -echo")
        # the lock's hold (--hold, from bound()) was set for the gzip's bytes:
        # a board without gunzip would get the raw image, so check before any write
        if a.op == "stage" and a.hold and gz_pays(zeph) is not None and lrun(con, "command -v gunzip")[0]:
            need = bound("stage", len(zeph))
            if need > a.hold:
                ev("stopped", "no gunzip on the board, and the raw image needs about %d s, more than the hold of %d s" % (need, a.hold))
                print("imx8mn-files: stage REFUSED: no gunzip on the board; the raw image needs HOLD_MAX=%d; nothing written" % need)
                return 3
        for s in steps:
            if s[0] == "chk":
                rc, _ = lrun(con, s[1])
                if rc:
                    ev("stopped", "%s: %s" % (s[1].split(" ")[0], s[2]) if not changed else "%s failed" % s[1])
                    return 6 if changed else 3
                continue
            if s[0] == "rmdir":
                if lrun(con, "test -d " + DIR)[0]:
                    continue
            undo(s[3] if s[0] == "put" else s[2])
            changed = True
            if s[0] == "put":
                put(con, s[1], s[2])
            else:
                rc, _ = lrun(con, s[1])
                if rc:
                    raise Stop("'%s' failed" % s[1])
        if a.op == "disarm":
            for f in (F_SCR, F_LEFT, F_ZEPH):
                if lrun(con, "test ! -e " + f)[0]:
                    raise Stop("%s is still there" % f)
        lrun(con, "sync")
        print("imx8mn-files: %s done" % a.op)
        ev("done", a.op)
        return 0
    except Stop as e:
        ev("failed", str(e))
        print("imx8mn-files: %s FAILED: %s; the UNDO lines above say how to return" % (a.op, e))
        return 6 if changed else 3
    except Gone as e:
        ev("console_lost", str(e))
        return 6 if changed else 3
    finally:
        # only at the shell whose echo went off: at U-Boot or a silent console
        # it is a line typed at the wrong prompt, and a minute's wait for its rc
        if quiet:
            try:
                lrun(con, "stty echo")
            except BaseException:
                pass
        con.close()


def main(argv):
    p = argparse.ArgumentParser(prog="imx8mn console driver")
    sub = p.add_subparsers(dest="cmd", required=True)
    s = sub.add_parser("status")
    s.add_argument("uart")
    s = sub.add_parser("linux")
    s.add_argument("uart")
    s.add_argument("--from", dest="frm", choices=("linux", "power"), default="linux")
    s.add_argument("--wait", type=int, default=300)
    s.add_argument("--return-bound", type=int, default=300)
    s = sub.add_parser("leave")
    s.add_argument("uart")
    s.add_argument("--return-bound", type=int, default=300)
    s = sub.add_parser("lines")
    s.add_argument("mode", choices=("probe", "run", "linux"))
    s.add_argument("--addr", default="0x0")
    s.add_argument("--window", default="0x0")
    s.add_argument("--size", type=int, default=0)
    s.add_argument("--crc", default="00000000")
    s.add_argument("--mmc-dev", type=int, default=2)
    s.add_argument("--staged", action="store_true")
    s.add_argument("--selector", type=int, choices=range(99), metavar="0..98")
    s = sub.add_parser("session")
    s.add_argument("mode", choices=("probe", "run"))
    s.add_argument("uart")
    s.add_argument("raw")
    s.add_argument("ts")
    s.add_argument("--image")
    s.add_argument("--addr", required=True)
    s.add_argument("--window", required=True)
    s.add_argument("--mmc-dev", type=int, default=2)
    s.add_argument("--staged", action="store_true")
    s.add_argument("--selector", type=int, choices=range(99), metavar="0..98")
    s.add_argument("--from", dest="frm", choices=("linux", "power"), default="linux")
    s.add_argument("--wait", type=int, default=300)
    s.add_argument("--xfer-bound", type=int, default=600)
    s.add_argument("--run-bound", type=int, default=600)
    s.add_argument("--end-re", default="")
    s.add_argument("--reset-grace", type=int, default=120)
    s.add_argument("--return-bound", type=int, default=300)
    s.add_argument("--reads-dir", default=".")
    s = sub.add_parser("tree")
    s.add_argument("uart")
    s.add_argument("raw")
    s.add_argument("ts")
    s.add_argument("--entries", type=int, required=True)
    s.add_argument("--wait", type=int, default=300)
    s.add_argument("--boot-bound", type=int, default=120)
    s.add_argument("--run-bound", type=int, default=720)
    s.add_argument("--reset-grace", type=int, default=120)
    s.add_argument("--return-bound", type=int, default=300)
    s = sub.add_parser("files")
    s.add_argument("op", choices=("stage", "arm", "disarm"))
    s.add_argument("uart")
    s.add_argument("--zephyr")
    s.add_argument("--scr")
    s.add_argument("--left", type=int, default=1)
    s.add_argument("--table", action="store_true")
    s.add_argument("--expect", type=int, default=0)
    s.add_argument("--hold", type=int, default=0)
    s.add_argument("--plan", action="store_true")
    s = sub.add_parser("bound")
    s.add_argument("kind", choices=("loady", "stage"))
    s.add_argument("what", help="loady: the image's size in bytes; stage: the image file")
    s = sub.add_parser("scan")
    s.add_argument("events")
    s.add_argument("--probe", action="store_true")
    s = sub.add_parser("check")
    s.add_argument("line", nargs="+")
    a = p.parse_args(argv)
    if a.cmd == "check":
        bad = [l for l in a.line if not check(l)]
        for l in bad:
            print("refused: %r" % l, file=sys.stderr)
        return 2 if bad else 0
    if a.cmd == "lines":
        if not re.match("^" + HEX + "$", a.addr) or not re.match("^" + HEX + "$", a.window):
            print("refused: --addr and --window are hex", file=sys.stderr)
            return 2
        if a.mode == "run" and not 0 < a.size <= int(a.window, 16):
            print("refused: the image's %d bytes do not fit the window %s" % (a.size, a.window), file=sys.stderr)
            return 2
        lines = {"probe": reads(a.mmc_dev), "run": run_lines(a.addr, a.size, a.staged, a.selector), "linux": []}[a.mode]
        for l in lines + [w for w, _ in LINUX_WAY]:
            if not check(l):
                print("refused: %r" % l, file=sys.stderr)
                return 2
        for l in lines:
            if l.startswith("crc32 "):
                l += "   (must answer ==> %s)" % a.crc
            elif l.startswith("fatload "):
                l += "   (must answer %d bytes read)" % a.size
            elif l.startswith("md.l "):
                l += "   (must answer %08x)" % dict(sel_words(a.selector))[int(l.split()[1], 16)]
            print(l)
        way = list(LINUX_WAY)
        if a.mode == "run":
            way[0] = (way[0][0], "instead of the go, when %sthe size or the CRC-32 is not the host's%s" % (
                "the file is missing, " if a.staged else "", ", or the selector does not read back" if a.selector is not None else ""))
        for l, when in way:
            print(l + ("   (%s)" % when if when else ""))
        return 0
    if a.cmd == "status":
        return status(a)
    if a.cmd == "linux":
        return linux(a)
    if a.cmd == "leave":
        return leave(a)
    if a.cmd == "files":
        if not 1 <= a.left <= 99 or not 0 <= a.expect <= 99 or (a.op == "stage" and not a.zephyr) or (a.op == "arm" and not a.scr):
            print("files: stage needs --zephyr, arm --scr, --left and --expect 1..99", file=sys.stderr)
            return 2
        return files(a)
    if a.cmd == "bound":
        n = wire_bytes(open(a.what, "rb").read()) if a.kind == "stage" else int(a.what)
        print("%d %d" % (bound(a.kind, n), n))
        return 0
    if a.cmd == "scan":
        return scan(a)
    if a.cmd == "tree":
        if not 1 <= a.entries <= 99:
            print("tree: --entries 1..99", file=sys.stderr)
            return 2
        return tree(a)
    if a.selector is not None and not a.staged:
        print("session: --selector needs --staged", file=sys.stderr)
        return 2
    if a.mode == "run" and not a.image:
        print("session run needs --image", file=sys.stderr)
        return 2
    return session(a)


sys.exit(main(sys.argv[1:]))
PY
