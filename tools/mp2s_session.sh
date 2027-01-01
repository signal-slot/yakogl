#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# mp2s_session.sh - the STM32MP257F-DK's standalone board session
# `default <image> N` as one driver (docs/notes/stm32mp257f-dk-standalone.md,
# "Board session procedure"). It stops at the first failing step.
#
#   tools/mp2s_session.sh [--dry-run] [--count N] [--image-line REGEX]
#                         [--image-name NAME] IMAGE
#
#   --count N          image boots, 1 to 9 (default 2); never `forever`
#   --image-line REGEX a Python regex for a line the image prints in every
#                      boot, given to tools/mp2s_record_check.py --image-line
#                      (default: that tool's, mp2_hello's banner). Searched in
#                      "<unix time> <line>": do not anchor it with ^. The
#                      image's end line proves that it ran to its end, e.g.
#                      'mp2: board: run over: PSCI SYSTEM_RESET at [0-9]+ ms'
#   --image-name NAME  the image's name in the record (letters, digits and
#                      . _ + -). Default: for a zephyr.bin still in its build
#                      directory (<build>/zephyr/zephyr.bin), the last part of
#                      APPLICATION_SOURCE_DIR in <build>/CMakeCache.txt (the
#                      sample's directory: mp2_hello, glmark2); else IMAGE's
#                      base name, other characters written as _. No directory
#                      of this machine is recorded
#
# Steps, in order:
#   precheck  read-only: the runner's printenv (the active copy of the SD
#             card's u-boot-env, read from the partition) into
#             tools/mp2s_guard.py --for standalone;
#             tools/mp2s_image_check.py IMAGE against the free space of /boot;
#             the device /boot is on (a disk whose device/type says SD; no
#             mmcblk index means the eMMC), then, each when present:
#             tools/mp2s_bootfs_check.py and tools/fwu_metadata.py check on
#             the card's metadata1 and metadata2 (read, never written)
#   capture   the runner's printenv, the sha256 of every file and the name of
#             every directory under /boot, and the boot id, before;
#             tools/mp2s_boot_manifest.py parses the listing
#   console   the passive console watch, started before anything can reboot;
#             one that ends at once (busy console) stops the session here
#   runner    install, default IMAGE N, the read-back (tools/mp2s_env_diff.py
#             --expect-default N), then the reboot (default reboots nothing)
#   console   the watch's end: anything but exit 0 is a FAIL
#   comeback  tools/mp2s_comeback.sh (else ssh answers within MP2S_BACK s)
#   record    tools/mp2s_record_check.py on the stamped log, and a console login
#             line in the raw log, waiting or automatic (the record check also
#             takes 'Reached target' for Linux, which is no login)
#   undo      the runner's nodefault, then uninstall
#   env       the runner's printenv again; tools/mp2s_env_diff.py BEFORE AFTER and
#             tools/mp2s_guard.py --for oneshot
#   manifest  the /boot listing again; tools/mp2s_boot_manifest.py
#             compare-records (else cmp): a file or a directory that was added,
#             removed or changed is a difference
# A helper that is not there prints `mp2s-session: skip tools/<name>: not
# present` and its check does not run (and is never reported as passed).
# Then one line per step (`mp2s-session: step <name>: ok|FAIL|not run`) and
# `mp2s-session: PASS` or `mp2s-session: FAIL <step>` last.
#
# fw_printenv is never used: the DK's Linux has no /etc/fw_env.config, so it
# stops with "Cannot initialize environment" (#1281). Every environment read
# is the runner's printenv verb, which reads the u-boot-env partition of the
# SD card /boot is on (found in lsblk of that card, never by partlabel).
#
# Stop rules (the note's step 8): nothing is retried, no reset resource is
# used, `forever` is never run. A failure while the board is in Linux with
# something staged runs nodefault and uninstall once. A board that may be
# mid-boot (the watch or the comeback failed) is NOT touched: no second power
# cycle, no reset resource, no other outside reset, no runner call, no ssh
# command of the driver after the failure. It prints one line
# `mp2s-session: NEEDS PERSON: <reason>` (also in session.txt), the card-in-a-PC
# undo to use (tools/mp2s_card_undo.sh --dry-run, then --yes, on the card's
# bootfs) and that the USB-C supply is checked first, then exits 3.
#
# Record: records/stm32mp257f-dk/<YYYYMMDD-HHMM>-standalone-<commit sha8>/
# (gitignored): env-before.txt, boot-before.txt, raw.log, console.log, the
# helpers' outputs, env-after.txt, boot-after.txt and session.txt, whose line
# `mp2s-session: image: <name>` tools/mp2s_report.py reads.
#
# Environment (nothing about a board is kept in this file):
#   BOARD_HOST   the board's Linux for ssh, from the lease (the runner's and
#                tools/mp2s_comeback.sh's variable); no default
#   BOARD_UART   the console, HOST:PORT or a device, from the lease; read only
#   BOARD_CONSOLE_LOG  instead of BOARD_UART, for a leased console (its serial
#                MCP server holds the device): a file that another reader
#                appends the console to, as in tools/board-stm32mp2.sh (its
#                header, "The console file"); BOARD_UART=file:<path> is the
#                same. The watch makes the file when absent, never truncates
#                or writes it, and counts only what is appended after it
#                starts. Keep appending until this driver exits. Exactly one
#                of BOARD_UART and BOARD_CONSOLE_LOG is set (empty: unset).
#   MP2S_SSH     the ssh command (default: ssh), given -o BatchMode=yes
#                -o ConnectTimeout=10; tools/mp2s_comeback.sh uses its own ssh
#   MP2S_RUNNER  the runner (default: tools/board-stm32mp2-standalone.sh)
#   MP2S_WATCH   the console watch (default: python3 -I
#                tools/mp2s_console_watch.py), called as `watch UART RAW
#                STAMPED --boots N --timeout S --linger 60` (UART is
#                file:<path> with BOARD_CONSOLE_LOG): exit 0 the
#                verdict ok, 1 another verdict (a timeout ends in one),
#                4 console busy or unreachable, 2 usage
#   MP2S_TIMEOUT watch timeout in seconds, from the watch's start. Give it
#                at least N x (the image's lifetime + 60 s of boot) + 300 s
#                (install, default and the last boot into Linux); the watch
#                ends 60 s after that Linux starts, so a generous value costs
#                time only when a run fails. Default: 900 without --image-line
#                (mp2_hello, seconds a boot); with it, N x 960 + 300, which
#                covers the glmark2 image's lifetime of 900 s
#                (CONFIG_YAKOGL_STM32MP2_LIFETIME_S). Set it for a longer one
#   MP2S_BACK    seconds to wait for ssh after the run (default 300)
#   MP2S_WATCH_SETTLE  seconds the watch must stay up before the runner
#                (default 3); a watch that ends sooner is seen at once
#   MP2S_RECORDS records root (default: records/stm32mp257f-dk)
#   MP2_SUDO     root prefix on the board (default "sudo -n ")
# MP2_NO_WATCHDOG (for the runner), when unset or empty, is 1 only for
# mp2_hello, which has no watchdog marker: no --image-line, and IMAGE does not
# contain 'gc_wdog_arm: armed'. Otherwise it is 0 and the runner's marker
# check applies. A value set by the caller is passed on.
# BOARD_PERSON_PRESENT is removed from the environment: no `forever` here.
# Exit: 0 PASS, 1 FAIL <step>, 2 usage, 3 NEEDS PERSON (the board did not come
# back: the console watch or the comeback check failed; stopped, never retried). Selftest: tools/mp2s_session_selftest.sh.
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/.." && pwd)
P="mp2s-session:"
COUNT=2
IMAGE_LINE=
WDOG_MARKER='gc_wdog_arm: armed'   # the runner's MARKER
USAGE="usage: tools/mp2s_session.sh [--dry-run] [--count 1-9] [--image-line REGEX] [--image-name NAME] IMAGE"
# a whole line: '<host> login: ' or '<host> login: <user> (automatic login)' (the DK's)
LOGIN_RE='^[[:alnum:]-]+ login:( ?| [[:alnum:]_.-]+ \(automatic login\))$'
STEPS="precheck capture console runner comeback record undo env manifest"
TAB=$'\t'

DRY=0
IMG=
IMG_NAME=
usage() { echo "$P $USAGE" >&2; exit 2; }
while [ $# -gt 0 ]; do
    case "$1" in
    --dry-run) DRY=1 ;;
    --count) [ $# -ge 2 ] || usage; COUNT=$2; shift ;;
    --image-line) [ $# -ge 2 ] && [ -n "$2" ] || usage; IMAGE_LINE=$2; shift ;;
    --image-name) [ $# -ge 2 ] && [ -n "$2" ] || usage; IMG_NAME=$2; shift ;;
    -*) usage ;;
    *) [ -z "$IMG" ] || usage; IMG=$1 ;;
    esac
    shift
done
[ -n "$IMG" ] || usage
case $COUNT in
[1-9]) ;;
*) echo "$P --count is 1 to 9 (this driver never runs forever)" >&2; exit 2 ;;
esac
# the image's name for the record: a name, never a path
if [ -n "$IMG_NAME" ]; then
    case $IMG_NAME in
    *[!A-Za-z0-9._+-]*) echo "$P --image-name is letters, digits and . _ + -" >&2; exit 2 ;;
    esac
else
    dir=$(cd "$(dirname -- "$IMG")" 2>/dev/null && pwd)
    if [ "${IMG##*/}" = zephyr.bin ] && [ "${dir##*/}" = zephyr ] && [ -r "${dir%/*}/CMakeCache.txt" ]; then
        app=$(sed -n 's/^APPLICATION_SOURCE_DIR:[A-Z]*=//p' "${dir%/*}/CMakeCache.txt" | head -n 1)
        app=${app%/}
        IMG_NAME=${app##*/}
    fi
    [ -n "$IMG_NAME" ] || IMG_NAME=$(basename -- "$IMG")
    IMG_NAME=${IMG_NAME//[!A-Za-z0-9._+-]/_}
fi
RECORD_ARGS=()
if [ -n "$IMAGE_LINE" ]; then
    # refused here, not by the record check after the boots
    python3 -I -c 'import re, sys; re.compile(sys.argv[1])' "$IMAGE_LINE" 2>/dev/null ||
        { echo "$P --image-line is not a Python regex" >&2; exit 2; }
    RECORD_ARGS=("--image-line=$IMAGE_LINE")
fi

read -ra SSH <<<"${MP2S_SSH:-ssh}"
SSH+=(-o BatchMode=yes -o ConnectTimeout=10)
read -ra RUNNER <<<"${MP2S_RUNNER:-$HERE/board-stm32mp2-standalone.sh}"
read -ra WATCH <<<"${MP2S_WATCH:-python3 -I $HERE/mp2s_console_watch.py}"
if [ -n "$IMAGE_LINE" ]; then DEFAULT_TIMEOUT=$((COUNT * 960 + 300)); else DEFAULT_TIMEOUT=900; fi
TIMEOUT=${MP2S_TIMEOUT:-$DEFAULT_TIMEOUT}
BACK=${MP2S_BACK:-300}
SETTLE=${MP2S_WATCH_SETTLE:-3}
for n in "$TIMEOUT" "$BACK" "$SETTLE"; do
    case $n in '' | *[!0-9]*) echo "$P MP2S_TIMEOUT, MP2S_BACK and MP2S_WATCH_SETTLE are whole seconds" >&2; exit 2 ;; esac
done
DEFAULT_SUDO='sudo -n '
SUDO=${MP2_SUDO-$DEFAULT_SUDO}
PY=(python3 -I)
# the /boot listing: '<sha256>  ./file' lines, then '@dir<TAB>./directory' lines
# (tools/mp2s_boot_manifest.py reads both), so that an empty directory left
# behind shows
BOOT_LIST="cd /boot && find . -type f -exec ${SUDO}sha256sum -- {} + | LC_ALL=C sort -k 2 && ${SUDO}find . -type d | sed -n \"s/^\.\//@dir${TAB}&/p\" | LC_ALL=C sort"
if [ -z "${MP2_NO_WATCHDOG:-}" ]; then
    MP2_NO_WATCHDOG=0
    if [ -z "$IMAGE_LINE" ] && ! grep -aqF -e "$WDOG_MARKER" -- "$IMG" 2>/dev/null; then MP2_NO_WATCHDOG=1; fi
fi
export MP2_NO_WATCHDOG
unset BOARD_PERSON_PRESENT

if [ "$DRY" != 1 ]; then
    [ -n "${BOARD_HOST:-}" ] || { echo "$P set BOARD_HOST (from the lease; no default)" >&2; exit 2; }
    if [ -n "${BOARD_UART:-}" ] && [ -n "${BOARD_CONSOLE_LOG:-}" ]; then
        echo "$P set one of BOARD_UART and BOARD_CONSOLE_LOG, not both" >&2; exit 2
    fi
    [ -n "${BOARD_UART:-}${BOARD_CONSOLE_LOG:-}" ] ||
        { echo "$P set BOARD_UART or BOARD_CONSOLE_LOG (from the lease; no default)" >&2; exit 2; }
    [ -r "$IMG" ] || { echo "$P cannot read $IMG" >&2; exit 2; }
    export BOARD_HOST
fi

# the watch's console, and how it is printed (the address itself never is)
if [ -n "${BOARD_CONSOLE_LOG:-}" ]; then
    CONSOLE=file:$BOARD_CONSOLE_LOG
    CONSOLE_SHOWN='file:$BOARD_CONSOLE_LOG'
else
    CONSOLE=${BOARD_UART:-}
    CONSOLE_SHOWN='$BOARD_UART'
fi

SHA8=$(git -C "$ROOT" rev-parse --short=8 HEAD 2>/dev/null) || SHA8=00000000
REC=${MP2S_RECORDS:-$ROOT/records/stm32mp257f-dk}/$(date +%Y%m%d-%H%M)-standalone-$SHA8
RAW=$REC/raw.log
STAMPED=$REC/console.log
WPID=
NEEDS=      # the reason, once the board may be stranded (exit 3)
UNDO_OK=0   # 1: the board is in Linux with something staged: a failure runs the undo
declare -A ST
for s in $STEPS; do ST[$s]="not run"; done

say() { echo "$P $*"; }
show() { echo "+ $*"; }
# hrun CMD...: a host command, printed, run unless --dry-run
hrun() { show "$*"; [ "$DRY" = 1 ] && return 0; "$@"; }
# hcap FILE CMD...: a host command whose output goes to FILE (and the terminal)
hcap() {
    local f=$1 rc
    shift
    show "$* > $f"
    [ "$DRY" = 1 ] && return 0
    "$@" > "$f" 2>&1
    rc=$?
    cat "$f"
    return "$rc"
}
# bcap FILE CMD: a board command (one string) whose stdout goes to FILE
bcap() {
    show "ssh \$BOARD_HOST '$2' > $1"
    [ "$DRY" = 1 ] && return 0
    "${SSH[@]}" "$BOARD_HOST" "$2" > "$1" </dev/null
}
# rcap FILE: the runner's printenv (stdout only) into FILE
rcap() {
    show "${RUNNER[*]} printenv > $1"
    [ "$DRY" = 1 ] && return 0
    "${RUNNER[@]}" printenv > "$1"
}
# b CMD: a board command (one string), its stdout to ours
b() {
    show "ssh \$BOARD_HOST '$1'"
    [ "$DRY" = 1 ] && return 0
    "${SSH[@]}" "$BOARD_HOST" "$1" </dev/null
}
# have NAME: the helper tools/NAME is there; else the skip line
have() {
    test -x "$HERE/$1" && return 0
    say "skip tools/$1: not present"
    return 1
}

finish() {
    local s
    trap - EXIT
    if [ -n "$WPID" ]; then kill "$WPID" 2>/dev/null; wait "$WPID" 2>/dev/null; WPID=; fi
    {
        say "image: $IMG_NAME"
        for s in $STEPS; do say "step $s: ${ST[$s]}"; done
        if [ -n "$NEEDS" ]; then
            say "NEEDS PERSON: $NEEDS"
            say "undo with the card in a PC: tools/mp2s_card_undo.sh --dry-run, then --yes, on the card's bootfs partition"
            say "check the USB-C supply first (BL2 'Reset reason:' in raw.log: tools/mp2s_reset_reason.py); no reset, no retry"
        fi
        say "$1"
    } | if [ "$DRY" = 1 ] || [ ! -d "$REC" ]; then cat; else tee "$REC/session.txt"; fi
    [ "$1" = PASS ] && exit 0
    [ -n "$NEEDS" ] && exit 3
    exit 1
}
undo_after_failure() {
    say "undo after the failure: nodefault, then uninstall (once, no retry)"
    "${RUNNER[@]}" nodefault && "${RUNNER[@]}" uninstall && { ST[undo]="ok (after a failure)"; return; }
    ST[undo]=FAIL
    say "the undo failed: a person runs the runner's nodefault and uninstall"
}
fail() {
    ST[$1]=FAIL
    if [ -n "$WPID" ]; then kill "$WPID" 2>/dev/null; wait "$WPID" 2>/dev/null; WPID=; fi
    if [ "$UNDO_OK" = 1 ]; then
        undo_after_failure
    elif [ "$1" = console ] || [ "$1" = comeback ]; then
        if [ "${2:-}" != idle ]; then
            NEEDS="the board did not come back (step $1 failed); it may be mid-boot, nothing more is sent to it"
        fi
    fi
    finish "FAIL $1"
}
trap 'finish "FAIL interrupted"' INT TERM
trap '[ -z "$WPID" ] || kill "$WPID" 2>/dev/null' EXIT

if [ "$DRY" = 1 ]; then
    say "dry-run: every command is printed, nothing is run, nothing is written"
else
    mkdir -p "$REC" || { echo "$P cannot create $REC" >&2; exit 2; }
fi
echo "# record directory: $REC"
echo "# image name: $IMG_NAME"

# (1) precheck, read-only on the board: a refusal changes nothing
rcap "$REC/env-precheck.txt" || fail precheck
hrun "${PY[@]}" "$HERE/mp2s_guard.py" --for standalone --printenv "$REC/env-precheck.txt" || fail precheck
bcap "$REC/df.txt" "df -B1 --output=avail /boot | tail -n 1" || fail precheck
if [ "$DRY" = 1 ]; then
    FREE=FREE_BYTES
else
    FREE=$(tr -d ' \n' < "$REC/df.txt")
    case $FREE in '' | *[!0-9]*) say "cannot read the free space of /boot"; fail precheck ;; esac
fi
hrun "${PY[@]}" "$HERE/mp2s_image_check.py" "$IMG" --free-bytes "$FREE" || fail precheck
bcap "$REC/findmnt.txt" "findmnt -n -o SOURCE /boot" || fail precheck
bcap "$REC/lsblk.txt" "lsblk -P -o NAME,PKNAME,TYPE,FSTYPE,LABEL,PARTLABEL" || fail precheck
bcap "$REC/blkid.txt" "${SUDO}blkid" || fail precheck
if [ "$DRY" = 1 ]; then
    DISK=DISK
else
    SRC=$(tr -d ' \n' < "$REC/findmnt.txt")
    [[ $SRC =~ ^/dev/(mmcblk[0-9]+)p[0-9]+$ ]] || { say "/boot is on '$SRC', not a partition of an mmcblk disk"; fail precheck; }
    DISK=${BASH_REMATCH[1]}
fi
bcap "$REC/disk-type.txt" "cat /sys/block/$DISK/device/type" || fail precheck
if [ "$DRY" != 1 ] && [ "$(tr -d ' \n' < "$REC/disk-type.txt")" != SD ]; then
    say "/boot's disk is not the microSD (sysfs type is not SD)"
    fail precheck
fi
if have mp2s_bootfs_check.py; then
    hrun "${PY[@]}" "$HERE/mp2s_bootfs_check.py" --findmnt "$REC/findmnt.txt" --lsblk "$REC/lsblk.txt" \
        --blkid "$REC/blkid.txt" --disk-type "$REC/disk-type.txt" || fail precheck
fi
if have fwu_metadata.py; then
    for m in metadata1 metadata2; do
        if [ "$DRY" = 1 ]; then
            dev=PART_$m
        else
            dev=$(sed -n "s/^NAME=\"\([^\"]*\)\" PKNAME=\"$DISK\" .* PARTLABEL=\"$m\"\$/\1/p" "$REC/lsblk.txt" | head -n 1)
            [[ $dev =~ ^${DISK}p[0-9]+$ ]] || { say "no $m partition on $DISK"; fail precheck; }
        fi
        bcap "$REC/fwu-$m.bin" "${SUDO}head -c 1048576 -- /dev/$dev" || fail precheck
    done
    hrun "${PY[@]}" "$HERE/fwu_metadata.py" check "$REC/fwu-metadata1.bin" "$REC/fwu-metadata2.bin" || fail precheck
fi
ST[precheck]=ok

# (2) capture, before
rcap "$REC/env-before.txt" || fail capture
# find -exec, not xargs -0: the DK's xargs is BusyBox's (no -0), and that
# pipeline lists nothing with exit 0; an empty listing is a failure here
bcap "$REC/boot-before.txt" "$BOOT_LIST" || fail capture
if [ "$DRY" != 1 ] && ! grep -q '  \./boot\.scr\.uimg$' "$REC/boot-before.txt"; then say "the /boot listing is empty or has no ./boot.scr.uimg"; fail capture; fi
# /boot has ST's extlinux directories: none listed means that part failed
if [ "$DRY" != 1 ] && ! grep -q "^@dir$TAB\./" "$REC/boot-before.txt"; then say "the /boot listing has no directory"; fail capture; fi
bcap "$REC/boot-id-before.txt" "cat /proc/sys/kernel/random/boot_id" || fail capture
if have mp2s_boot_manifest.py; then
    hrun "${PY[@]}" "$HERE/mp2s_boot_manifest.py" record --from "$REC/boot-before.txt" -o "$REC/manifest-before.txt" || fail capture
fi
ST[capture]=ok

# (3) the console watch, before anything can reboot
show "${WATCH[*]} watch $CONSOLE_SHOWN $RAW $STAMPED --boots $COUNT --timeout $TIMEOUT --linger 60 > $REC/console-verdict.txt &"
if [ "$DRY" != 1 ]; then
    "${WATCH[@]}" watch "$CONSOLE" "$RAW" "$STAMPED" --boots "$COUNT" \
        --timeout "$TIMEOUT" --linger 60 > "$REC/console-verdict.txt" 2>&1 &
    WPID=$!
    # it must stay up the whole settle time; one that ends is seen at once
    end=$((SECONDS + SETTLE))
    while [ "$SECONDS" -lt "$end" ] && kill -0 "$WPID" 2>/dev/null; do sleep 0.2; done
    if ! kill -0 "$WPID" 2>/dev/null; then
        rc=0
        wait "$WPID" || rc=$?
        WPID=
        cat "$REC/console-verdict.txt"
        say "the console watch ended before the run (exit $rc): nothing was changed"
        fail console idle
    fi
fi

# (4) the runner: install, default IMAGE N, the read-back, then the reboot
UNDO_OK=1
echo "# the runner gets MP2_NO_WATCHDOG=$MP2_NO_WATCHDOG and no BOARD_PERSON_PRESENT"
hcap "$REC/install.txt" "${RUNNER[@]}" install || fail runner
hcap "$REC/default.txt" "${RUNNER[@]}" default "$IMG" "$COUNT" || fail runner
rcap "$REC/env-default.txt" || fail runner
hrun "${PY[@]}" "$HERE/mp2s_env_diff.py" "$REC/env-before.txt" "$REC/env-default.txt" --expect-default "$COUNT" || fail runner
UNDO_OK=0   # from here the board may be mid-boot until it answers again
b "${SUDO}systemctl reboot"
ST[runner]=ok

# (5) the watch's end, OpenSTLinux back, the record
show "wait for the console watch (0: verdict ok)"
if [ "$DRY" != 1 ]; then
    rc=0
    wait "$WPID" || rc=$?
    WPID=
    cat "$REC/console-verdict.txt"
    if [ "$rc" != 0 ]; then say "console watch exit $rc"; fail console; fi
fi
ST[console]=ok
if have mp2s_comeback.sh; then
    if [ "$DRY" = 1 ]; then BID=BOOT_ID_BEFORE; else BID=$(tr -d ' \n' < "$REC/boot-id-before.txt"); fi
    hcap "$REC/comeback.txt" "$HERE/mp2s_comeback.sh" --wait "$BACK" --before-boot-id "$BID" || fail comeback
else
    show "ssh \$BOARD_HOST true   # until it answers, at most $BACK s"
    if [ "$DRY" != 1 ]; then
        end=$((SECONDS + BACK))
        until "${SSH[@]}" "$BOARD_HOST" true </dev/null; do
            [ "$SECONDS" -lt "$end" ] || { say "the board did not answer ssh within $BACK s"; fail comeback; }
            sleep 5
        done
    fi
fi
UNDO_OK=1
ST[comeback]=ok
hcap "$REC/record-verdict.txt" "${PY[@]}" "$HERE/mp2s_record_check.py" "$STAMPED" --count "$COUNT" \
    ${RECORD_ARGS[@]+"${RECORD_ARGS[@]}"} || fail record
# no pipeline: grep -q ends at the first match, and under pipefail the writer
# that the closed pipe kills would fail the test
show "grep -aEq '$LOGIN_RE' <(tr -d '\\r' < $RAW)"
if [ "$DRY" != 1 ]; then
    grep -aEq "$LOGIN_RE" <(tr -d '\r' < "$RAW") || { say "no login prompt in raw.log"; fail record; }
fi
ST[record]=ok

# (6) undo, read again, compare
hcap "$REC/nodefault.txt" "${RUNNER[@]}" nodefault || { UNDO_OK=0; fail undo; }
hcap "$REC/uninstall.txt" "${RUNNER[@]}" uninstall || { UNDO_OK=0; fail undo; }
UNDO_OK=0
ST[undo]=ok
rcap "$REC/env-after.txt" || fail env
hcap "$REC/env-diff.txt" "${PY[@]}" "$HERE/mp2s_env_diff.py" "$REC/env-before.txt" "$REC/env-after.txt" || fail env
hrun "${PY[@]}" "$HERE/mp2s_guard.py" --for oneshot --printenv "$REC/env-after.txt" || fail env
ST[env]=ok
bcap "$REC/boot-after.txt" "$BOOT_LIST" || fail manifest
if have mp2s_boot_manifest.py; then
    hcap "$REC/boot-compare.txt" "${PY[@]}" "$HERE/mp2s_boot_manifest.py" compare-records \
        "$REC/boot-before.txt" "$REC/boot-after.txt" || fail manifest
else
    hrun cmp "$REC/boot-before.txt" "$REC/boot-after.txt" || fail manifest
fi
ST[manifest]=ok

if [ "$DRY" = 1 ]; then
    for s in $STEPS; do say "step $s: not run (dry-run)"; done
    say "dry-run: nothing was run"
    exit 0
fi
finish PASS
