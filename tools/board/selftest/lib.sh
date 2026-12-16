# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# tools/board/selftest/lib.sh - what the parts of tools/board.sh's self-test
# (tools/board/selftest/*_selftest.sh) share: the launcher, the check
# functions, the fake images and the stubs. SOURCE it as a part's first
# command, by the part's own path (under the launcher's copy, $0 is the copy):
#
#   . "$(dirname "${YK_SELFTEST_COPY:-$0}")/lib.sh"
#
# and end the part with part_end. Each part runs on its own (its own gate
# row, its own scratch directory S); what one part sets up, another does not
# see.
#
# Runs under dash (sh) and bash. The checks that load board.sh's own (bash)
# functions run in a bash child, the others in the sh one; the totals are added
# (see the launcher below).
# Prints "<part>_selftest: N checks, F failed"; exit 0 only when F is 0 and
# every check written in the part ran: each "check" and "same" call notes the
# line it was called from, and at the end every line of the part that starts
# with such a call must be among them (a block that silently stops running
# leaves its lines out and fails). An end before the last line fails too,
# whatever its exit code. No count is kept by hand.

# the part's name, for its summary lines
YK_PART=$(basename "${YK_SELFTEST_COPY:-$0}" .sh)
set -u
# pipefail where the shell has it (bash, a recent dash)
(set -o pipefail) 2>/dev/null && set -o pipefail
# One locale for every check, whatever the host's: a LANG or LC_ALL that names
# a locale the host has not installed (LC_ALL=ja_JP.UTF-8 without it) makes
# every bash the checks start print "warning: setlocale: ..." on stderr, which
# lands in the 2>&1 outputs the checks compare
export LC_ALL=C
# The shell this runs under (dash has no LINENO and no arrays) cannot name the
# line a check was called from; so the file is first copied with each line that
# starts a check or same call prefixed by CKLINE=<its line number> (same line
# count), and that copy runs, in a child. SELF is the part in both.
#
# board.sh is a bash script and some checks load its functions into this shell
# (eval "$(sed -n '/^name() {/,/^}/p' board.sh)"): those regions are marked
# BO=1 .. BO=0 and their checks run in bash only. Under bash one child runs
# every check. Under another sh two runs follow each other, a POSIX one (the
# checks outside the BO regions) then a bash one (those inside); their counts
# add up, and so do the lines they ran for the "written but not run" check.
# One after the other, never at once: every check of a section runs under the
# same conditions a single shell gives it (the two children share the host, and
# with them every board lock file, fake-board state and timing; a CI runner
# runs the gate rows several at a time, and a check timed under that load is
# not the check's verdict). evalb is eval where the shell is bash and nothing
# where it is not.
if [ -z "${YK_SELFTEST_COPY-}" ]; then
    ST=$(mktemp -d) || exit 1
    trap 'rm -rf "$ST"' EXIT
    awk '{ if ($0 ~ /^[ \t]*(check|same) /) { match($0, /^[ \t]*/); print substr($0, 1, RLENGTH) "CKLINE=" NR " " substr($0, RLENGTH + 1) } else print }' "$0" > "$ST/part.sh"
    : > "$ST/ran"
    if [ -n "${BASH_VERSION-}" ]; then
        modes=all
    else
        modes="posix bash"
    fi
    for m in $modes; do
        case $m in
        posix) YK_SHELL=sh ;;
        *) YK_SHELL=bash ;;
        esac
        YK_SELFTEST_COPY=$0 YK_ST_DIR=$ST YK_ST_MODE=$m "$YK_SHELL" "$ST/part.sh" "$@" > "$ST/out.$m" 2>&1
    done
    n=0
    fails=0
    ended=1
    for m in $modes; do
        cat "$ST/out.$m"
        if [ -s "$ST/result.$m" ]; then
            read -r cn cf < "$ST/result.$m"
            n=$((n + cn))
            fails=$((fails + cf))
        else
            echo "$YK_PART: the $m run ended before its last line"
            ended=0
        fi
    done
    # every check written above ran (the header says why): the call lines of this
    # file against the lines noted by check and same
    notrun=0
    while IFS=: read -r line _; do
        grep -qx "$line" "$ST/ran" && continue
        echo "  FAIL  the check written at line $line did not run"
        notrun=$((notrun + 1))
    done <<HS
$(grep -nE '^[[:space:]]*(check|same) ' "$0")
HS
    echo "$YK_PART: $n checks, $fails failed, $notrun written but not run"
    [ "$fails" = 0 ] && [ "$notrun" = 0 ] && [ "$ended" = 1 ]
    exit
fi
SELF=$YK_SELFTEST_COPY
MODE=$YK_ST_MODE
BO=0
evalb() { [ -z "${BASH_VERSION-}" ] || eval "$1"; }
HERE=$(cd "$(dirname "$SELF")/../.." && pwd)
REPO=$(cd "$HERE/.." && pwd)
B="$HERE/board.sh"
# bsrc: board.sh's text, with the files it sources from tools/board/ (where the
# checks below read its functions and facts)
bsrc() { cat "$B" "$HERE"/board/*.sh "$HERE"/board/lib/*.sh; }
TD="$HERE/testdata"

S=$(mktemp -d)
trap 'rm -rf "$S"' EXIT
n=0
fails=0
ran=$YK_ST_DIR/ran # the lines of this file a check or a same was called from, one per line, of every run
# (the description is not called d: an eval'd check reads the caller's $d)
# gold SECTION: the lines of one section of tools/testdata/old-runner-outputs.txt
gold() { awk -v h="### $1" '$0 == h { on = 1; next } /^### / { on = 0 } on' "$TD/old-runner-outputs.txt"; }
# mine: this run counts the check being called (a BO region's in bash only)
mine() {
    case $MODE in
    posix) [ "$BO" = 0 ] ;;
    bash) [ "$BO" = 1 ] ;;
    *) true ;;
    esac
}
check() { # check DESCRIPTION COMMAND...: a failure prints what COMMAND left in $S/why
    mine || return 0
    local what=$1
    shift
    n=$((n + 1))
    echo "${CKLINE-}" >> "$ran"
    : > "$S/why"
    if "$@"; then
        echo "  PASS  $what"
    else
        echo "  FAIL  $what"
        cat "$S/why"
        fails=$((fails + 1))
    fi
}
same() { # same DESCRIPTION FILE-A FILE-B: the files are equal (the diff printed when not)
    mine || return 0
    local what=$1
    n=$((n + 1))
    echo "${CKLINE-}" >> "$ran"
    if [ -s "$2" ] && cmp -s "$2" "$3"; then
        echo "  PASS  $what"
    else
        echo "  FAIL  $what"
        diff "$2" "$3" | head -20 | sed 's/^/        /'
        fails=$((fails + 1))
    fi
}
# hs TEXT: TEXT and a newline, for a pipe into a grep -q: the writer ignores
# SIGPIPE (a grep that has matched leaves early; under pipefail that would fail the pipe)
hs() { trap '' PIPE; printf '%s\n' "$1" 2>/dev/null || :; }
field() { sed -n "s/.* $1=\([^ ]*\).*/\1/p" | head -1; }
# says BOARD DIR PATTERN: board.sh's tally of DIR matches PATTERN (captured
# first: under pipefail a pipe would take board.sh's own exit status 4 or 5)
says() {
    local o
    o=$("$B" "$1" tally "$2" 2>&1)
    hs "$o" | grep -q -- "$3"
}

# one describe for every board.sh call below (board.sh takes it from BOARD_BUILD_ID)
BOARD_BUILD_ID=$(git -C "$REPO" describe --always --dirty 2>/dev/null || echo unknown)
export BOARD_BUILD_ID
echo "$YK_PART: build $BOARD_BUILD_ID"
# yakogl-tools once, for every board.sh call below
(cd "$REPO" && cargo build -q -p yakogl-tools) || { echo "$YK_PART: cannot build yakogl-tools"; exit 1; }
td=$(cd "$REPO" && cargo metadata --no-deps --format-version 1 | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')
export YAKOGL_TOOLS=$td/debug/yakogl-tools
[ -x "$YAKOGL_TOOLS" ] || { echo "$YK_PART: no $YAKOGL_TOOLS"; exit 1; }
# nothing of the operator's environment reaches the runs
unset BOARD_HOST BOARD_UART BOARD_BOOT PI4_HOST PI4_UART PI5_HOST PI5_UART UART_ADDR NETBOOT_SERVER NETBOOT_TFTP_ROOT \
    NETBOOT_TFTP_LOG NETBOOT_ROUTE NETBOOT_NO_WATCHDOG SEL TREE_IMAGE TREE_IMAGE_DIR TREE_TAG TREE_ROWS \
    TREE_PREV LOCK BOARD_LOCK RUN_BOUND RETURN_BOUND BOARD_END_RE PI4_END_RE PI4_HDMI_TIMINGS BOARD_HDMI_TIMINGS \
    DEQP_CASELIST T6_UART T6_HAND T6_CRASH T6_RUNNER T6_RECORD_DIR T6_POOL_PA T6_BACKING_PA \
    MP2_SUDO MP2_KNOWN_HOSTS MP2_NO_WATCHDOG MP2_REBOOT_GRACE MP2U_CONSOLE MP2U_POLL MP2_RUNNER MP2S_STANDALONE_RUNNER
# the reTerminal's (reterminal, alias cm4) names too
unset RETERMINAL_HOST RETERMINAL_UART RETERMINAL_CONSOLE_LOG RETERMINAL_END_RE RETERMINAL_HDMI_TIMINGS BOARD_CONSOLE_LOG OK3572_EXPECT

# ---- fake images: the AArch64 Image header, image_size, a marker ------------
mkimg() { # mkimg FILE FOOTPRINT MARKER
    local le
    le=$(printf '%016x' "$2" | awk '{ for (i = 15; i >= 1; i -= 2) printf "\\0%03o", index("0123456789abcdef", substr($0, i, 1)) * 16 + index("0123456789abcdef", substr($0, i + 1, 1)) - 17 }')
    {
        head -c 16 /dev/zero
        printf '%b' "$le"
        head -c 32 /dev/zero
        printf 'ARMd'
        head -c 1000 /dev/zero
        printf '%s\0*** Booting Zephyr OS build selftest ***\0' "$3"
    } > "$1"
}
mkdir -p "$S/img"
mkimg "$S/img/pi4.bin" 4194304 'board: PM watchdog resets the SoC ~50 s after boot'
# the reTerminal (CM4) runs the rpi_4b images: the same image under its two names
cp "$S/img/pi4.bin" "$S/img/reterminal.bin"
cp "$S/img/pi4.bin" "$S/img/cm4.bin"
mkimg "$S/img/pi5.bin" 4194304 'board: PM watchdog resets the SoC ~50 s after boot'
mkimg "$S/img/pi5-glmark2.bin" 4194304 'board: PM watchdog resets the SoC ~50 s after boot glmark2: upstream'
mkimg "$S/img/pi5-288.bin" $((288 * 1024 * 1024)) 'board: PM watchdog resets the SoC ~50 s after boot glmark2: upstream'
mkimg "$S/img/pi5-deqp-288.bin" $((288 * 1024 * 1024)) 'board: PM watchdog resets the SoC ~50 s after boot deqp: summary v3d_deqp: build'
mkimg "$S/img/pi5-289.bin" $((289 * 1024 * 1024)) 'board: PM watchdog resets the SoC ~50 s after boot'
mkimg "$S/img/am62p.bin" 4194304 'rti_arm: armed preload 0xef'
mkimg "$S/img/am62p-deqp.bin" 4194304 'rti_arm: armed preload 0xef deqp: summary'
mkimg "$S/img/imx8mp.bin" 4194304 'gc_wdog_arm: armed'
mkimg "$S/img/imx95.bin" 4194304 'verdin_imx95: WDOG3 armed: CS 0x%08x TOVAL 0x%04x'
mkimg "$S/img/imx95-glmark2.bin" 4194304 'verdin_imx95: WDOG3 armed: CS 0x%08x glmark2: upstream'
mkimg "$S/img/imx95-huge.bin" $((512 * 1024 * 1024 + 4096)) 'verdin_imx95: WDOG3 armed: CS 0x%08x'
mkimg "$S/img/x2.bin" 4194304 'gc_wdog_arm: armed'
mkimg "$S/img/stm32mp257f-dk.bin" 4194304 'gc_wdog_arm: armed'
mkimg "$S/img/nanopc-t6.bin" 4194304 'yakogl-wdt: nanopc_t6 WDT0 armed at boot; top 13; lifetime_s 60; alive_s 5; proof 0; load 0x10000000'
mkimg "$S/img/layer.bin" 4194304 'board: watchdog armed'
mkimg "$S/img/nomarker.bin" 4194304 'nothing arms here'
mkimg "$S/img/huge.bin" $((512 * 1024 * 1024)) 'rti_arm: armed'

# ---- stubs: any of these running is a failure of --dry-run --------------------
mkdir -p "$S/stub"
for c in ssh scp curl ping fuser flock stty sudo kexec; do
    printf '#!/bin/sh\necho "%s $*" >> "%s/touched"\nexit 99\n' "$c" "$S" > "$S/stub/$c"
    chmod +x "$S/stub/$c"
done
dry() { PATH="$S/stub:$PATH" "$B" --dry-run "$@"; }
untouched() { [ ! -s "$S/touched" ]; }


# trydry OUTPUT: a tryboot dry run's tryboot.txt steps: the undo printed before
# the stock file is backed up on the board (cp -p to tryboot.txt.yk-orig), the
# run's file written once (tee), the stock one copied back and compared with
# cmp before the backup goes; a leftover backup refuses the start
trydry() {
    local u c
    u=$(hs "$1" | grep -n "UNDO, from Linux .*sudo cp -p /boot/firmware/tryboot.txt.yk-orig /boot/firmware/tryboot.txt" | head -1 | cut -d: -f1)
    c=$(hs "$1" | grep -nF "sudo cp -p /boot/firmware/tryboot.txt /boot/firmware/tryboot.txt.yk-orig && sync" | head -1 | cut -d: -f1)
    [ -n "$u" ] && [ -n "$c" ] && [ "$u" -lt "$c" ] &&
        [ "$(hs "$1" | grep -c "tee /boot/firmware/tryboot.txt")" = 1 ] &&
        hs "$1" | grep -qF "sudo cp -p /boot/firmware/tryboot.txt.yk-orig /boot/firmware/tryboot.txt && sync && sudo cmp -s /boot/firmware/tryboot.txt.yk-orig /boot/firmware/tryboot.txt && sudo rm -f /boot/firmware/tryboot.txt.yk-orig" &&
        hs "$1" | grep -qF "test ! -e /boot/firmware/tryboot.txt.yk-orig"
}

# mkrun DIR KEY=VALUE...: a run directory's meta.txt, as tools/board.sh run leaves it
mkrun() {
    local d=$1
    shift
    mkdir -p "$d"
    printf '%s\n' "$@" > "$d/meta.txt"
}

# a two-row dEQP table (the tree dry runs of tree, matrix and x2)
printf '# a table\ndEQP-GLES2.functional.a.*\ndEQP-GLES2.functional.b.*\n' > "$S/am.txt"

# a build directory with its build.ninja (image_build; the verdict and tryboot parts)
mkdir -p "$S/bd-t6/zephyr"
cp "$S/img/am62p.bin" "$S/bd-t6/zephyr/zephyr.bin"
printf 'build x: phony\n  DEFINES = -DT6_DEQP_BUILD=\\"v0.1.0-7-g0123abcd\\" -DKERNEL\n  FLAGS = -DDEQP_BUILD=/w/build -DNOT_A_BUILD_ID=\\"x\\"\n' > "$S/bd-t6/build.ninja"

# part_end: the last line of a part: its counts, for the launcher
part_end() { echo "$n $fails" > "$YK_ST_DIR/result.$MODE"; }
