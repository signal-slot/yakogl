#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# tools/board.sh, the one runner for the three boards (driver/docs/one-method.md
# section 4), without a board: every verb on every board and backend under
# --dry-run with ssh/scp/curl/ping/flock/stty/sudo stubbed (none may run), the
# refusals, and recorded AM62P captures, i.MX8MP records, Pi 4 records and
# i.MX8MP full-tree results replayed through its verdict, tally and diff, each
# against what the old runner prints for the same input. No input key: what
# it reads is not traced (it runs board.sh on every board and backend), so it
# runs every time.
# gate-row: row: tools   board.sh dry-run matrix and replays
# gate-row: run: no_board_env tools/board_selftest.sh
# gate-row: scope: tools
# gate-row: reads: .gitignore Cargo.lock Cargo.toml build.rs capi/Cargo.toml
# gate-row:   docs/es3/board-recipe-imx8mp.md driver/*/* driver/*/*/*/Kconfig.defconfig
# gate-row:   driver/*/*/*/Kconfig.verdin_am62p driver/*/*/*/Kconfig.verdin_imx8mp
# gate-row:   driver/*/*/*/Kconfig.verdin_imx95 driver/*/*/*/verdin_imx95_mimx9596_a55.dts
# gate-row:   driver/*/*/Kconfig driver/*/*/Kconfig.defconfig driver/*/*/Kconfig.soc
# gate-row:   driver/*/*/armadillo_x2/Kconfig.armadillo_x2 driver/*/*/armadillo_x2/Kconfig.defconfig
# gate-row:   driver/*/*/bcm2710/Kconfig driver/*/*/bcm2710/Kconfig.defconfig
# gate-row:   driver/*/*/bcm2710/Kconfig.soc driver/*/*/board/record.rs driver/*/*/board_lock.sh
# gate-row:   driver/*/*/errno_numbers.rs driver/*/*/gm-record/glmark2-pages.txt
# gate-row:   driver/*/*/gm-record/runs/*/snvs.txt driver/*/*/k3/Kconfig
# gate-row:   driver/*/*/k3/Kconfig.defconfig driver/*/*/k3/Kconfig.soc driver/*/*/k3/am62px/Kconfig
# gate-row:   driver/*/*/k3/am62px/Kconfig.defconfig driver/*/*/k3/am62px/Kconfig.soc
# gate-row:   driver/*/*/nanopc-t6.sh driver/*/*/nanopc_t6/Kconfig.nanopc_t6
# gate-row:   driver/*/*/ok3572_c/Kconfig.ok3572_c driver/*/*/rk3572/Kconfig
# gate-row:   driver/*/*/rk3572/Kconfig.defconfig driver/*/*/rk3572/Kconfig.soc
# gate-row:   driver/*/*/rpi_zero_2w/Kconfig.defconfig driver/*/*/rpi_zero_2w/Kconfig.rpi_zero_2w
# gate-row:   driver/*/*/runner/Cargo.toml driver/*/*/stm32mp257f_dk/Kconfig.stm32mp257f_dk
# gate-row:   driver/*/*/stm32mp2x_a35/Kconfig driver/*/*/stm32mp2x_a35/Kconfig.defconfig
# gate-row:   driver/*/*/stm32mp2x_a35/Kconfig.soc driver/*/*/t6-verdict.sh
# gate-row:   driver/*/*/testdata/*.uart driver/*/Kconfig driver/*/Kconfig.am62p
# gate-row:   driver/*/freestanding/assert.h driver/*/freestanding/inttypes.h
# gate-row:   driver/*/freestanding/math.h driver/*/freestanding/stdio.h
# gate-row:   driver/*/interrupt_controller/Kconfig.brcm driver/*/lib/board/*
# gate-row:   driver/*/lib/board/*/Kconfig driver/*/lib/board/*/app.conf
# gate-row:   driver/*/lib/board/*/yakogl_record.h driver/*/pvr/generated/csbgen/rogue/*.h
# gate-row:   driver/*/pvr/generated/csbgen_wrap.c driver/*/pvr_csbgen_rs.h driver/*/pvr_mesa.h
# gate-row:   driver/*/zephyr/*/* driver/*/zephyr/*/*/*.c driver/*/zephyr/*/*/*.conf
# gate-row:   driver/*/zephyr/*/*/deqp_archive.cpp driver/*/zephyr/*/*/deqp_archive.hpp
# gate-row:   driver/*/zephyr/*/*/deqp_data.h driver/*/zephyr/*/*/main.cpp
# gate-row:   driver/*/zephyr/*/*/verdin_am62p_am62p54_a53.overlay driver/*/zephyr/*/Kconfig
# gate-row:   driver/*/zephyr/*/loader/Cargo.toml examples/*/*/Cargo.toml examples/*/Cargo.toml
# gate-row:   examples/*/Kconfig examples/*/check/Cargo.toml include/*/egl.h include/*/gl2ext.h
# gate-row:   include/*/gl32.h src/* src/*/*.rs src/*/Cargo.toml src/*/genxml/Cargo.toml
# gate-row:   src/*/online/* src/*/online/*/*.rs src/*/online/*/isa/Cargo.toml tests/reference/**
# gate-row:   third_party/mesa-26.2.1/src/imagination/*/pvr_packet_helpers.h
# gate-row:   third_party/mesa-26.2.1/src/imagination/*/pvr_types.h tools/* tools/*/*
# gate-row:   tools/*/*/*/*.config tools/*/*/*/*/driver/zephyr/Kconfig tools/*/*/*/Kconfig
# gate-row:   tools/*/*/2026-10-03-imx8mp-gles2-29460f96/results.tsv tools/*/*/am62p-full-tree.txt
# gate-row:   tools/*/*/am62p-ms4-tree.txt tools/*/*/baseline-tree.txt tools/*/*/common-tree.txt
# gate-row:   tools/*/*/ok3572_hello/Kconfig tools/*/*/pi5-console/escaped.txt
# gate-row:   tools/*/*/pi5-console/expected.raw tools/*/*/pi5-console/replies.jsonl
# gate-row:   tools/*/Cargo.toml tools/*/boot-config.sh tools/*/internal/es/fbload.frag
# gate-row:   tools/*/panthor/Cargo.toml tools/*/src/*.rs zephyr/Kconfig
#
# board_selftest.sh - tools/board.sh without a board (tools/check.sh runs it).
#
#   tools/board_selftest.sh
#
# 1. Every verb on every board and backend under --dry-run (uboot-mmc, and
#    default/nodefault, included; the Armadillo-X2's kexec-dev too), against fake
#    images, with ssh, scp, curl, ping, fuser, flock, stty, sudo and kexec
#    replaced by stubs that only record that they were called: each verb must
#    exit 0 and print its board commands as "DRY ..." lines (the boot command
#    of its backend among them), and no stub may have run. The Pi 4 with
#    BOARD_UART a serial bridge's host:port captures through the bridge (no
#    stty, no fd scan), with a device path as before.
# 2. The refusals that need no board: an image without the watchdog marker,
#    one too big for the board's RAM window, a backend the board has not, an
#    unknown board, a bad run name. The pi5 against a fake board (pi5-fake):
#    its dry run prints the tryboot.txt it writes, and neither its output (dry,
#    or an ssh refusal) nor its record names the host, an address or the UART.
# 3. Replays of real captures through the verdict, tally and diff, each against
#    what the old runners printed for the same input. The old runners are gone
#    (Step 1, driver/docs/one-method.md section 5); what they printed was
#    captured by running them at c8436f0d into tools/testdata/old-runner-outputs.txt:
#    - AM62P: the three U-Boot captures of 2026-10-03 in tools/testdata
#      (tools/am62p_netboot_uart.py scan, which stays, and the old AM62P
#      runner's probe rule);
#    - i.MX8MP: SNVS records (the old netboot runner's "verdict"), under
#      uboot-tftp and kexec-dev;
#    - Pi 4: three records of the 29460f96 full tree in tools/testdata (the old
#      tryboot runner's end-line rule; the old Pi 4 tree runner's tally and
#      baseline diff; one of them as a bridge's console.ts, whose derived
#      console.txt must equal it), and row E of the a27d69c0 tree as the
#      bridge captured it (tools/testdata/pi4-tryboot-E-a27d69c0.uart.ts);
#    - i.MX8MP tree: tools/cts/log/2026-10-03-imx8mp-gles2-29460f96/results.tsv turned
#      back into records and tallied: results.tsv against the committed one,
#      rows.md, the TALLY line and the diff against the old tree runner's.
#      And a dEQP-GLES3 table image: records built from the known CRCs of
#      two GLES3 cases come back with those names (no crc:<hex> left).
#    - Pi 5: the recorded gl_test console of board71b's run in tools/testdata
#      (pi5-gltest-49dea89a.console.txt, a redacted excerpt) through the
#      verdict reader tools/cts/pi5-gltest-verdicts.sh: its --selftest (on its
#      synthetic fixture), the six case verdicts as the board gave them (all
#      six PASS on the recording 7.1 library, 27 GPU jobs), its record end line
#      against board.sh's pi5 end regex and board.sh pi5's verdict line of the
#      run (row N8 of docs/notes/rpi5-gate-rows.md).
# 4. The record's own status (no old runner read it): APP and PROBES records
#    with a pass, a fail and an undefined status, and the gl_test set's CASE
#    records (CASE_SET passed, failed and inconsistent; the earlier
#    CASE_SET_FAIL form), on the Pi 4 console and in the i.MX8MP SNVS: done,
#    failed (rc 4) and bad_record (rc 4). The end line of each Pi 5 probe
#    (tools/probes/rpi_5): its verdict, a FAIL line failed.
# 5. The NanoPC-T6 (kexec-dev through driver/tools/kexec-zephyr/nanopc-t6.sh)
#    with a fake runner (T6_RUNNER) and an ssh that answers: what board.sh
#    hands the runner (--go, and --crash after it only with T6_CRASH=1, the
#    run directory as T6_RECORD_DIR, BOARD_UART as T6_UART, BOARD_SCREEN as
#    T6_SCREEN, T6_HAND; the dry run names neither), the
#    runner's record taken into the run directory and
#    redacted (the capture unit's name too; its pictures byte for byte), and the verdict of each way a run ends: back with a probe's
#    record (t6-verdict.sh's PASS or FAIL, the testdata/ records), back with
#    a gl_test set, Armbian not back, no jump, a refusal before any change
#    (kept in meta.txt and tallied as verdict=refused with its exit code, as
#    the lease's refusals in 2 are).
# 6. The Armadillo-X2 (x2 run and stage) against a fake board, an ssh that
#    answers from a state directory (fake kexec_zephyr and snvs_lpgpr in
#    X2_TOOLS): a running container refuses the run without X2_STOP_APPS;
#    with X2_STOP_APPS=1 each undo line is in meta.txt before its podman stop,
#    the readiness read again says containers 0, and after the return each
#    stopped container is found running or its undo run once; a refusal after
#    the stop and the end of a stage undo it too; every x2 record names the
#    Armadillo-X2 as the board measured; SEL reaches LPGPR2 (4272, case 222's
#    dtpu page; 0x1000 and 0x1004, glmark2's PERF pages). X2_STOP_CONTAINERS
#    (the same opt-in): 0 keeps the refusal; 1 prints each "UNDO: podman start
#    <name>" line before that container's podman stop (the board sees it in
#    the output already) and names the stopped ones on the verdict line; the
#    dry run prints the UNDO line before the stop line and runs neither.
#    The x2 lease is /tmp/yakogl-board.lease (the X2's /var/tmp is its eMMC;
#    the imx8mp's stays /var/tmp); the loader's exit 1 or 3 is verdict=refused
#    at once with its message (no wait, no not_back, the stopped containers
#    started again); a board that never answers ping is back on a new boot_id
#    over ssh ("ping n/a" in the timeline), one whose ping answers keeps the
#    old timeline.
# 7. The pi5 console file (BOARD_UART=file:<path>, for a console the farm's
#    MCP holds): tools/console_unescape.py turns the fixture's serial_read
#    replies (tools/testdata/board/pi5-console/replies.jsonl) and its escaped
#    text (escaped.txt) into the console's bytes (expected.raw), refuses a gap
#    between replies and warns on a byte count that differs; a pi5 run against
#    a fake board (an ssh that answers from a directory standing in for
#    /boot/firmware) whose console file is appended in chunks after the
#    reboot, the way the session agent does, sees the end line, gives the
#    probe's verdict, marks the record console_capture=file, skips what the
#    file held before the capture and names the path nowhere; the dry run
#    opens no bridge or device; a busy bridge's refusal names the file mode
#    (pi5 only). BOARD_BUILD_DIR gives a copied image its build ids.
# 8. The Armadillo-X2 from U-Boot (BOARD_BOOT=uboot-mmc), under --dry-run:
#    probe, run, default and tree print the env backup (fw_printenv) and the
#    UNDO lines before any change, after reading upgrade_available (must be 0)
#    and /etc/fw_env.config; the hook loads with
#    "load mmc 2:5 0x60000000 /tmp/yakogl/<file>" and starts with
#    "go 0x60000000" (the file staged in /var/tmp/yakogl); install writes the
#    library's strings with the X2's guard (upgrade_available, setenv bootcount
#    before the hook's saveenv); an image without gc_wdog_arm is refused
#    (NETBOOT_NO_WATCHDOG=1 too), and one ending at 0x70000000; nodefault
#    removes the default in one write; no sudo, no systemctl.
# Runs under dash (sh) and bash. The checks that load board.sh's own (bash)
# functions run in a bash child, the others in the sh one; the totals are added
# (see the launcher below).
# Prints "board_selftest: N checks, F failed"; exit 0 only when F is 0 and
# every check written in this file ran: each "check" and "same" call notes the
# line it was called from, and at the end every line of this file that starts
# with such a call must be among them (a block that silently stops running
# leaves its lines out and fails). An end before the last line fails too,
# whatever its exit code. No count is kept by hand.
set -u
# pipefail where the shell has it (bash, a recent dash)
(set -o pipefail) 2>/dev/null && set -o pipefail
# One locale for every check, whatever the host's: a LANG or LC_ALL that names
# a locale the host has not installed (LC_ALL=ja_JP.UTF-8 without it) makes
# every bash the checks start print "warning: setlocale: ..." on stderr, which
# lands in the 2>&1 outputs the checks compare (2026-11-08: 7 checks failed so)
export LC_ALL=C
# The shell this runs under (dash has no LINENO and no arrays) cannot name the
# line a check was called from; so the file is first copied with each line that
# starts a check or same call prefixed by CKLINE=<its line number> (same line
# count), and that copy runs, in a child. SELF is this file in both.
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
    awk '{ if ($0 ~ /^[ \t]*(check|same) /) { match($0, /^[ \t]*/); print substr($0, 1, RLENGTH) "CKLINE=" NR " " substr($0, RLENGTH + 1) } else print }' "$0" > "$ST/board_selftest.sh"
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
        YK_SELFTEST_COPY=$0 YK_ST_DIR=$ST YK_ST_MODE=$m "$YK_SHELL" "$ST/board_selftest.sh" "$@" > "$ST/out.$m" 2>&1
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
            echo "board_selftest: the $m run ended before its last line"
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
    echo "board_selftest: $n checks, $fails failed, $notrun written but not run"
    [ "$fails" = 0 ] && [ "$notrun" = 0 ] && [ "$ended" = 1 ]
    exit
fi
SELF=$YK_SELFTEST_COPY
MODE=$YK_ST_MODE
BO=0
evalb() { [ -z "${BASH_VERSION-}" ] || eval "$1"; }
HERE=$(cd "$(dirname "$SELF")" && pwd)
REPO=$(cd "$HERE/.." && pwd)
B="$HERE/board.sh"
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
check() { # check DESCRIPTION COMMAND...
    mine || return 0
    local what=$1
    shift
    n=$((n + 1))
    echo "${CKLINE-}" >> "$ran"
    if "$@"; then echo "  PASS  $what"; else echo "  FAIL  $what"; fails=$((fails + 1)); fi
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
echo "board_selftest: build $BOARD_BUILD_ID"
# yakogl-tools once, for every board.sh call below
(cd "$REPO" && cargo build -q -p yakogl-tools) || { echo "board_selftest: cannot build yakogl-tools"; exit 1; }
td=$(cd "$REPO" && cargo metadata --no-deps --format-version 1 | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')
export YAKOGL_TOOLS=$td/debug/yakogl-tools
[ -x "$YAKOGL_TOOLS" ] || { echo "board_selftest: no $YAKOGL_TOOLS"; exit 1; }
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

echo "== 1. every verb on every board under --dry-run (stubs record any board, TFTP or bridge access)"
# board:backend:the backend's boot command, as the dry run prints it
COMBOS='pi4:tryboot:sudo reboot "0 tryboot"
reterminal:tryboot:sudo reboot "0 tryboot"
cm4:tryboot:sudo reboot "0 tryboot"
am62p:uboot-tftp:sync; sudo -n systemctl reboot
am62p:uboot-mmc:sync; sudo -n systemctl reboot
am62p:kexec-dev:kexec_run.sh
imx8mp:uboot-tftp:sync; sudo -n systemctl reboot
imx8mp:uboot-mmc:sync; sudo -n systemctl reboot
imx8mp:kexec-dev:kexec-zephyr 0x60000000 --crash
imx95:uboot-tftp:sync; sudo -n systemctl reboot
x2:kexec-dev:/tmp/yakogl-kexec/kexec_zephyr /tmp/yakogl-kexec/zephyr.bin 0x60000000 --crash
nanopc-t6:kexec-dev:bash driver/tools/kexec-zephyr/nanopc-t6.sh
pi5:tryboot:sudo reboot "0 tryboot"'
while IFS=: read -r board boot bootcmd <&3; do
    img="$S/img/$board.bin"
    for verb in status install uninstall disarm; do
        out=$(BOARD_BOOT=$boot dry "$board" "$verb" 2>&1)
        check "$board $boot $verb: rc 0" [ $? = 0 ]
    done
    out=$(BOARD_BOOT=$boot dry "$board" probe "$S/logs" 2>&1)
    rc=$?
    check "$board $boot probe: rc 0, DRY board lines, the lock" \
        eval '[ "$rc" = 0 ] && hs "$out" | grep -q "^DRY board" && hs "$out" | grep -q "board_lock.sh"'
    out=$(BOARD_BOOT=$boot dry "$board" run "$img" "$S/logs" 2>&1)
    rc=$?
    check "$board $boot run: rc 0, the image checked, the lock, the boot command '$bootcmd'" \
        eval '[ "$rc" = 0 ] && hs "$out" | grep -q "image sha256 $(sha256sum "$img" | cut -c1-16)" &&
              hs "$out" | grep -q "board_lock.sh" && hs "$out" | grep -qF "$bootcmd"'
    check "$board $boot run: nothing written on the host (no run directory)" [ ! -e "$S/logs" ]
done 3<<HS
$COMBOS
HS
out=$(dry imx8mp run "$S/img/imx8mp.bin" "$S/logs" 2>&1)
check "imx8mp: the SNVS record cleared and read back before the boot" grep -q "od -A n -t x4 /sys/bus/nvmem" <<HS
$out
HS
out=$(SEL=0x8003 dry imx8mp run "$S/img/imx8mp.bin" "$S/logs" 2>&1)
check "imx8mp: SEL=0x8003 is written as w1 = 53458003" grep -q "00000000 53458003 00000000 00000000" <<HS
$out
HS
# the i.MX8MP console is opt-in (BOARD_UART): a bridge or a device is probed
# and captured into the run directory, unset leaves the run as it was
for boot in uboot-tftp uboot-mmc; do
    out=$(BOARD_BOOT=$boot dry imx8mp run "$S/img/imx8mp.bin" "$S/logs" 2>&1)
    check "imx8mp $boot run, no BOARD_UART: no probe, capture, stty or fd scan" \
        eval '! hs "$out" | grep -q "am62p_netboot_uart.py" && ! hs "$out" | grep -q "stty" && ! hs "$out" | grep -q "/proc/<pid>/fd"'
    out=$(BOARD_UART=bridge.invalid:1 BOARD_BOOT=$boot dry imx8mp run "$S/img/imx8mp.bin" "$S/logs" 2>&1)
    rc=$?
    check "imx8mp $boot run, BOARD_UART host:port: probe and TCP capture, no stty, no fd scan" \
        eval '[ "$rc" = 0 ] && hs "$out" | grep -q "am62p_netboot_uart.py probe bridge.invalid:1" &&
              hs "$out" | grep -q "am62p_netboot_uart.py capture bridge.invalid:1 <rundir>/console.raw <rundir>/console.ts" &&
              ! hs "$out" | grep -q "stty" && ! hs "$out" | grep -q "/proc/<pid>/fd"'
    out=$(BOARD_UART=/dev/ttyFAKE9 BOARD_BOOT=$boot dry imx8mp run "$S/img/imx8mp.bin" "$S/logs" 2>&1)
    rc=$?
    check "imx8mp $boot run, BOARD_UART a device: fd scan, stty and the line reader into console.txt, no bridge command" \
        eval '[ "$rc" = 0 ] && hs "$out" | grep -q "scan every /proc/<pid>/fd for /dev/ttyFAKE9" && hs "$out" | grep -q "stty -F /dev/ttyFAKE9" &&
              hs "$out" | grep -q "read /dev/ttyFAKE9 .* into <rundir>/console.txt" && ! hs "$out" | grep -q "am62p_netboot_uart.py"'
done
# the Forlinx OK3572-C (uboot-mmc only): the typed one-shot from /userdata
# through tools/ok3572_uboot_console.py; nothing but /userdata is written,
# nothing is stored in U-Boot, and the helper's scan is the verdict
OKM='yakogl-wdt: ok3572_c WDT0 armed at boot; top 13; lifetime_s 60; load 0x60000000'
mkimg "$S/img/ok3572-c.bin" 4194304 "$OKM"
mkimg "$S/img/ok3572-c-huge.bin" $((256 * 1024 * 1024 + 4096)) "$OKM"
out=$(BOARD_UART=bridge.invalid:1 dry ok3572-c run "$S/img/ok3572-c.bin" "$S/logs" 2>&1)
rc=$?
md5=$(md5sum "$S/img/ok3572-c.bin" | cut -d' ' -f1)
size=$(wc -c < "$S/img/ok3572-c.bin" | tr -d ' ')
okl() { hs "$out" | grep -n -F -- "$1" | head -1 | cut -d: -f1; }
check "ok3572-c run: rc 0, the bridge probed, the helper's oneshot on it with the staged file, its size and the host's md5, at mmc 0:8 and 0x60000000" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "ok3572_uboot_console.py probe bridge.invalid:1" &&
          hs "$out" | grep -qE "ok3572_uboot_console.py oneshot bridge.invalid:1 <rundir>/console.raw <rundir>/console.ts /yakogl/once-[A-Za-z0-9._-]+\.bin $size $md5 --part 0:8 --addr 0x60000000 --window 0x10000000 "'
check "ok3572-c run: the typed lines are ext4load from mmc 0:8, md5sum of the loaded bytes, go, and reset, and no other" \
    eval 'hs "$out" | grep -qE "^    typed: ext4load mmc 0:8 0x60000000 /yakogl/once-[A-Za-z0-9._-]+\.bin$" &&
          hs "$out" | grep -qx "    typed: md5sum 0x60000000 0x$(printf %x "$size")" && hs "$out" | grep -qx "    typed: go 0x60000000" &&
          hs "$out" | grep -qx "    typed: reset" && [ "$(hs "$out" | grep -c "^    typed: ")" = "$(hs "$out" | grep -c "^    typed: \(ext4load\|md5sum\|go\|reset\)")" ]'
check "ok3572-c run: no saveenv, env, setenv, fw_setenv, mmc write, boot-area or download command anywhere, and no sudo" \
    eval '! hs "$out" | grep -qE "saveenv|env save|setenv|fw_setenv|fw_printenv|mmc write|mmc dev|rbrom|rockusb|fastboot|ums |download|sudo"'
check "ok3572-c run: /userdata read from /proc/mounts, the stage under /userdata/yakogl read back before the helper starts, the helper before the reboot, the stage removed after" \
    eval '[ "$(okl "/proc/mounts")" -lt "$(okl "cat > /userdata/yakogl/once-")" ] && [ "$(okl "sha256sum /userdata/yakogl/once-")" -lt "$(okl "ok3572_uboot_console.py oneshot")" ] &&
          [ "$(okl "ok3572_uboot_console.py oneshot")" -lt "$(okl "sync; reboot")" ] && [ "$(okl "sync; reboot")" -lt "$(okl "rm -f /userdata/yakogl/once-")" ]'
check "ok3572-c run: every board command writes under /userdata/yakogl or /var/tmp (a tmpfs there) only" \
    eval '! hs "$out" | grep "^DRY board" | grep -E "(>|mkdir|rm -f|mv|tee) " | grep -vE "/userdata/yakogl|yakogl-board.lease|drop_caches" | grep -q .'
check "ok3572-c run: the bounds from the image's lifetime_s (150 s from the go, 270 s from the reboot, ssh 180 s more), then NEEDS-PERSON" \
    eval 'hs "$out" | grep -q "<= 150 s (RUN_BOUND) + 120 s for the reboot, U-Boot and the load, <= 270 s from the reboot; then ssh from a new boot with kernel DRY-KERNEL, <= 180 s more" &&
          hs "$out" | grep -q "NEEDS-PERSON"'
check "ok3572-c run: nothing written on the host, no stub ran" eval '[ ! -e "$S/logs" ] && untouched'
out=$(dry ok3572-c run "$S/img/ok3572-c.bin" "$S/logs" 2>&1)
rc=$?
check "ok3572-c run, no BOARD_UART: the dry run names <BOARD_UART>, no address" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "ok3572_uboot_console.py oneshot <BOARD_UART> "'
out=$(BOARD_UART=rfc2217://bridge.invalid:1 dry ok3572-c run "$S/img/ok3572-c.bin" "$S/logs" 2>&1)
rc=$?
check "ok3572-c run, an rfc2217:// BOARD_UART: rc 2 (no typed client), no reboot" \
    eval '[ "$rc" = 2 ] && ! hs "$out" | grep -q "sync; reboot"'
out=$(BOARD_UART=bridge.invalid:1 dry ok3572-c probe "$S/logs" 2>&1)
rc=$?
check "ok3572-c probe: rc 0, nothing staged, the reboot, no rm" \
    eval '[ "$rc" = 0 ] && ! hs "$out" | grep -q "cat > /userdata\|rm -f /userdata" && hs "$out" | grep -q "sync; reboot"'
out=$(dry ok3572-c status 2>&1)
check "ok3572-c status: rc 0, the stage directory and the mount, no U-Boot environment read" \
    eval '[ $? = 0 ] && hs "$out" | grep -q "ls -l /userdata/yakogl" && ! hs "$out" | grep -q "fw_printenv"'
for verb in install uninstall disarm nodefault; do
    out=$(dry ok3572-c "$verb" 2>&1)
    rc=$?
    check "ok3572-c $verb: rc 2, refused (the typed route stores nothing)" \
        eval '[ "$rc" = 2 ] && hs "$out" | grep -q "is refused" && ! hs "$out" | grep -q "^DRY"'
done
out=$(dry ok3572-c default "$S/img/ok3572-c.bin" 3 2>&1)
rc=$?
check "ok3572-c default: rc 2, refused" eval '[ "$rc" = 2 ] && hs "$out" | grep -q "is refused" && ! hs "$out" | grep -q "^DRY"'
out=$(dry ok3572-c tree "$S/img/ok3572-c.bin" "$S/logs" 2>&1)
rc=$?
check "ok3572-c tree: rc 2, refused" eval '[ "$rc" = 2 ] && hs "$out" | grep -q "is refused" && ! hs "$out" | grep -q "^DRY"'
out=$(BOARD_BOOT=kexec-dev dry ok3572-c status 2>&1)
check "ok3572-c has no kexec-dev (the kernel has none): rc 2" [ $? = 2 ]
out=$(OK3572_EXPECT=maybe dry ok3572-c run "$S/img/ok3572-c.bin" "$S/logs" 2>&1)
check "ok3572-c OK3572_EXPECT=maybe: rc 2" [ $? = 2 ]
out=$(dry ok3572-c run "$S/img/ok3572-c-huge.bin" "$S/logs" 2>&1)
rc=$?
check "ok3572-c run of an image past 0x60000000 + 256 MiB (zephyr,sram): rc 3, refused before the board" \
    eval '[ "$rc" = 3 ] && hs "$out" | grep -q "does not fit 0x60000000..0x70000000" && ! hs "$out" | grep -q "^DRY board"'
out=$(dry ok3572-c run "$S/img/imx8mp.bin" "$S/logs" 2>&1)
rc=$?
check "ok3572-c run of an image without WDT0's marker: rc 3, REFUSED naming WDT0" \
    eval '[ "$rc" = 3 ] && hs "$out" | grep -q "REFUSED: .*ok3572_c WDT0 armed at boot.*WDT0"'
# the verdict, from a run directory's files: the helper's scan of console.ts
mkok() { # mkok DIR PROBE EXPECT RC_CYCLE LINE...: a run directory of the route
    mkdir -p "$1"
    printf 'board=ok3572-c\nboot=uboot-mmc\nname=%s\nprobe=%s\nroute=typed\nexpect=%s\nt_reboot=1700000001\nt_back=1700000050\nback=1\n' \
        "$(basename "$1")" "$2" "$3" > "$1/meta.txt"
    if [ -n "$4" ]; then echo "rc_cycle=$4" >> "$1/meta.txt"; else echo "up=9" >> "$1/meta.txt"; fi
    d=$1
    shift 4
    printf '1700000002.000 %s\n' "$@" > "$d/console.ts"
    printf '11:00:00 %s\n' "$@" > "$d/console.txt"
}
OKA='U-Boot SPL v5 (Jun 03 2026 - 17:21:06 +0800)'
OKB='U-Boot v5 (Jun 03 2026 - 17:21:06 +0800)'
OKK='Starting kernel ...'
OKG='## Starting application at 0x60000000 ...'
OKE='ok3572_c: ok3572_hello done: PSCI SYSTEM_RESET at 10020 ms (10 feeds)'
mkok "$S/ok3572/hello" 0 end '' "$OKA" "$OKB" '=> go 0x60000000' "$OKG" 'OK3572:A1 EL1, MMU off: arming WDT0' "$OKM" "$OKE" "$OKA" "$OKB" "$OKK"
out=$("$B" ok3572-c tally "$S/ok3572/hello" 2>&1)
rc=$?
check "ok3572-c replay: go, the marker, the image's PSCI end and Linux from a new cycle read done, rc 0" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end .*uptime=9s"'
mkok "$S/ok3572/wdt" 0 watchdog '' "$OKA" "$OKB" '=> go 0x60000000' "$OKG" 'OK3572:A1 EL1, MMU off: arming WDT0' "$OKM" "$OKA" "$OKB" "$OKK"
out=$("$B" ok3572-c tally "$S/ok3572/wdt" 2>&1)
rc=$?
check "ok3572-c replay, expect=watchdog: a new cycle without an end line reads done by the watchdog, rc 0" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "rc=0 verdict=done boot=uboot-mmc row boot_verdict=watchdog_reset result=console:watchdog_reset"'
mkok "$S/ok3572/wdt-unexpected" 0 end '' "$OKA" "$OKB" '=> go 0x60000000' "$OKG" 'OK3572:A1 EL1, MMU off: arming WDT0' "$OKM" "$OKA" "$OKB" "$OKK"
out=$("$B" ok3572-c tally "$S/ok3572/wdt-unexpected" 2>&1)
rc=$?
check "ok3572-c replay: the same console without the expectation reads watchdog_reset, rc 4" \
    eval '[ "$rc" = 4 ] && hs "$out" | grep -q "rc=4 verdict=watchdog_reset "'
mkok "$S/ok3572/wdt-ended" 0 watchdog '' "$OKA" "$OKB" '=> go 0x60000000' "$OKG" 'OK3572:A1 EL1, MMU off: arming WDT0' "$OKM" "$OKE" "$OKA" "$OKB" "$OKK"
out=$("$B" ok3572-c tally "$S/ok3572/wdt-ended" 2>&1)
rc=$?
check "ok3572-c replay, expect=watchdog: an image that ended by itself reads failed, rc 4" \
    eval '[ "$rc" = 4 ] && hs "$out" | grep -q "rc=4 verdict=failed "'
mkok "$S/ok3572/probe" 1 end '' "$OKA" "$OKB" '=> ext4load mmc 0:8 0x60000000 /yakogl/once-probe-none-1.bin' '** File not found /yakogl/once-probe-none-1.bin **' \
    '=> reset' 'resetting ...' "$OKA" "$OKB" "$OKK"
out=$("$B" ok3572-c tally "$S/ok3572/probe" 2>&1)
rc=$?
check "ok3572-c replay: a probe's failed load, the typed reset and Linux back read probe_ok, rc 0" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "rc=0 verdict=probe_ok "'
mkok "$S/ok3572/stranded" 0 end 5 "$OKA" "$OKB" '=> go 0x60000000' "$OKG"
out=$("$B" ok3572-c tally "$S/ok3572/stranded" 2>&1)
rc=$?
check "ok3572-c replay: no ssh from a new boot reads no_answer, rc 5" \
    eval '[ "$rc" = 5 ] && hs "$out" | grep -q "rc=5 verdict=no_answer "'
# ok3572-c reads: B1, U-Boot's prompt reads through the helper's reads mode
# (its fixed read-only commands, reset on every path); nothing staged
out=$(BOARD_UART=bridge.invalid:1 dry ok3572-c reads "$S/logs" 2>&1)
rc=$?
check "ok3572-c reads: rc 0, the bridge probed, the helper's reads mode on it into the run directory, then the reboot" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "ok3572_uboot_console.py probe bridge.invalid:1" &&
          hs "$out" | grep -q "ok3572_uboot_console.py reads bridge.invalid:1 <rundir>/console.raw <rundir>/console.ts <rundir> " &&
          [ "$(okl "ok3572_uboot_console.py reads")" -lt "$(okl "sync; reboot")" ] && ! hs "$out" | grep -q "oneshot"'
check "ok3572-c reads: the typed lines are the seven reads and reset last, and no other" \
    eval '[ "$(hs "$out" | sed -n "s/^    typed: //p" | tr "\n" "|")" = "version|coninfo|help|bdinfo|printenv|mmc list|mmc part|reset|" ]'
check "ok3572-c reads: nothing staged or removed, /userdata not read, no U-Boot environment write, no sudo" \
    eval '! hs "$out" | grep -qE "/userdata|/proc/mounts|ext4load|md5sum|go 0x|saveenv|setenv|env save|fw_setenv|mmc write|rockusb|fastboot|ums |sudo"'
check "ok3572-c reads: every board command writes nothing but the lease" \
    eval '! hs "$out" | grep "^DRY board" | grep -E "(>|mkdir|rm -f|mv|tee) " | grep -vE "yakogl-board.lease|drop_caches" | grep -q .'
check "ok3572-c reads: reset on every path said, the verdict reads_ok named, NEEDS-PERSON kept, nothing written on the host" \
    eval 'hs "$out" | grep -q "reset on every path" && hs "$out" | grep -q "verdict reads_ok" && hs "$out" | grep -q "NEEDS-PERSON" &&
          [ ! -e "$S/logs" ] && untouched'
out=$(BOARD_UART="file:$S/ok3572-console.log" dry ok3572-c reads "$S/logs" 2>&1)
rc=$?
check "ok3572-c reads, a console file: rc 0, the helper follows it (no reads mode, no bridge), the answers cut by reads-split" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "ok3572_uboot_console.py follow <BOARD_UART> " &&
          ! hs "$out" | grep -q "ok3572_uboot_console.py reads \|ok3572_uboot_console.py probe" &&
          hs "$out" | grep -q "ok3572_uboot_console.py reads-split <rundir>/console.ts <rundir>" && ! hs "$out" | grep -q "$S/ok3572-console.log"'
out=$(BOARD_UART=bridge.invalid:1 dry ok3572-c reads "$S/logs" setenv 2>&1)
rc=$?
check "ok3572-c reads with a word after the log directory: rc 2 (no command from the caller), nothing done" \
    eval '[ "$rc" = 2 ] && ! hs "$out" | grep -q "^DRY"'
# ok3572-c chain: the rows of a tree chained at U-Boot's prompt (one Linux
# boot: every image staged and read back, one reboot, the rows typed one
# after the other, the stage removed at the end)
mkimg "$S/img/ok3572-c-2.bin" 4194304 "$OKM two"
mkimg "$S/img/ok3572-c-3.bin" 4194304 "$OKM three"
out=$(BOARD_UART=bridge.invalid:1 dry ok3572-c chain "$S/logs" "$S/img/ok3572-c.bin" C1 "$S/img/ok3572-c-2.bin" C2 "$S/img/ok3572-c-3.bin" C3 2>&1)
rc=$?
check "ok3572-c chain: rc 0, three images staged and read back under /userdata/yakogl, after the leftover check, before the one reboot" \
    eval '[ "$rc" = 0 ] && [ "$(hs "$out" | grep -c "cat > /userdata/yakogl/once-C[123]-")" = 3 ] && [ "$(hs "$out" | grep -c "sha256sum /userdata/yakogl/once-C[123]-")" = 3 ] &&
          [ "$(hs "$out" | grep -c "sync; reboot")" = 1 ] && [ "$(okl "ls /userdata/yakogl/once-")" -lt "$(okl "cat > /userdata/yakogl/once-C1-")" ] &&
          [ "$(okl "sha256sum /userdata/yakogl/once-C3-")" -lt "$(okl "sync; reboot")" ]'
check "ok3572-c chain: each row typed ext4load of its own file, md5sum, go and reset, rows in order, nothing else typed" \
    eval '[ "$(hs "$out" | sed -n "s/^    typed: //p" | sed -E "s#/yakogl/once-(C[123])-[^ ]*#\1#; s/^(md5sum 0x60000000) 0x[0-9a-f]+$/\1/" | tr "\n" "|")" = "ext4load mmc 0:8 0x60000000 C1|md5sum 0x60000000|go 0x60000000|reset|ext4load mmc 0:8 0x60000000 C2|md5sum 0x60000000|go 0x60000000|reset|ext4load mmc 0:8 0x60000000 C3|md5sum 0x60000000|go 0x60000000|reset|" ]'
check "ok3572-c chain: row 1's helper before the reboot, rows 2 and 3 after it, the three files removed and read back after the last row" \
    eval '[ "$(okl "row 1 of 3")" -lt "$(okl "sync; reboot")" ] && [ "$(okl "sync; reboot")" -lt "$(okl "row 2 of 3")" ] && [ "$(okl "row 3 of 3")" -lt "$(okl "rm -f /userdata/yakogl/once-C1-")" ] &&
          hs "$out" | grep -q "rm -f /userdata/yakogl/once-C1-[^ ]* /userdata/yakogl/once-C2-[^ ]* /userdata/yakogl/once-C3-[^ ]* && ! ls /userdata/yakogl/once-\*.bin"'
check "ok3572-c chain: no saveenv, setenv, env, mmc write or download command, no sudo; board writes under /userdata/yakogl and the lease only; nothing on the host" \
    eval '! hs "$out" | grep -qE "saveenv|env save|setenv|fw_setenv|fw_printenv|mmc write|mmc dev|rockusb|fastboot|ums |sudo" &&
          ! hs "$out" | grep "^DRY board" | grep -E "(>|mkdir|rm -f|mv|tee) " | grep -vE "/userdata/yakogl|yakogl-board.lease|drop_caches" | grep -q . && [ ! -e "$S/logs" ] && untouched'
out=$(BOARD_UART=bridge.invalid:1 dry ok3572-c chain "$S/logs" "$S/img/ok3572-c.bin" C1 "$S/img/ok3572-c-2.bin" C1 2>&1)
rc=$?
check "ok3572-c chain naming a row twice: rc 2, nothing done" eval '[ "$rc" = 2 ] && ! hs "$out" | grep -q "^DRY"'
out=$(OK3572_EXPECT=watchdog BOARD_UART=bridge.invalid:1 dry ok3572-c chain "$S/logs" "$S/img/ok3572-c.bin" C1 2>&1)
rc=$?
check "ok3572-c chain with OK3572_EXPECT=watchdog (run's alone): rc 2, nothing done" eval '[ "$rc" = 2 ] && ! hs "$out" | grep -q "^DRY"'
out=$(BOARD_UART=bridge.invalid:1 dry x2 chain "$S/logs" "$S/img/x2.bin" C1 2>&1)
rc=$?
check "chain on another board: rc 2, the OK3572-C's verb named" eval '[ "$rc" = 2 ] && hs "$out" | grep -q "OK3572-C.s verb"'
# a chained row's record: its capture ends at its own end line (the next
# cycle is the next row's): done with chained=1, hang without
mkok "$S/ok3572/chained" 0 end '' "$OKA" "$OKB" '=> go 0x60000000' "$OKG" 'OK3572:A1 EL1, MMU off: arming WDT0' "$OKM" "$OKE"
echo chained=1 >> "$S/ok3572/chained/meta.txt"
out=$("$B" ok3572-c tally "$S/ok3572/chained" 2>&1)
rc=$?
check "ok3572-c replay, a chained row (chained=1): go, the marker and the end line read done, rc 0" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end"'
mkok "$S/ok3572/unchained" 0 end '' "$OKA" "$OKB" '=> go 0x60000000' "$OKG" 'OK3572:A1 EL1, MMU off: arming WDT0' "$OKM" "$OKE"
out=$("$B" ok3572-c tally "$S/ok3572/unchained" 2>&1)
check "ok3572-c replay, the same console of a run's row (no chained=1): hang, rc 4" \
    eval 'hs "$out" | grep -q "verdict=hang "'
BO=1 # ok3572_chain_space is board.sh's (bash)
evalb "$(sed -n '/^ok3572_chain_space() {/,/^}/p' "$B")"
STAGE_DIR=/userdata/yakogl
check "ok3572_chain_space: the images and one copy of the largest fit: 0; one byte short: 1, the bytes and --batch named" \
    eval 'ok3572_chain_space 3000 2000 1000 > /dev/null && ! ok3572_chain_space 2999 2000 1000 > /dev/null &&
          { why=$(ok3572_chain_space 2999 2000 1000); hs "$why"; } | grep -q "2999 bytes free, less than the chain.s images (2000 bytes) and the copy of the largest (1000): 3000; .*--batch N"'
BO=0
for board in pi5 x2 imx95 nanopc-t6; do
    out=$(BOARD_UART=bridge.invalid:1 dry "$board" reads "$S/logs" 2>&1)
    rc=$?
    check "$board reads: rc 2, the OK3572-C's verb, nothing done" \
        eval '[ "$rc" = 2 ] && hs "$out" | grep -q "OK3572-C" && ! hs "$out" | grep -q "^DRY"'
done
out=$(BOARD_BOOT=uboot-sd dry stm32mp257f-dk reads "$S/logs" 2>&1)
rc=$?
check "stm32mp257f-dk reads: rc 2, nothing done" eval '[ "$rc" = 2 ] && ! hs "$out" | grep -q "^DRY"'
# the reads' verdict: the helper's uboot-reads.txt, the typed reset and Linux back
mkreads() { # mkreads DIR VERDICT RC_CYCLE LINE...: a reads run directory
    d=$1 v=$2
    shift 2
    mkok "$d" 1 end "$@"
    echo "reads=1" >> "$d/meta.txt"
    printf 'ok3572-reads: version: answered, 15 bytes, uboot-read-1-version.txt\nok3572-reads: verdict=%s reset=typed\n' "$v" > "$d/uboot-reads.txt"
}
mkreads "$S/ok3572/reads" answered '' "$OKA" "$OKB" '=> version' 'U-Boot 2017.09' '=> reset' 'resetting ...' "$OKA" "$OKB" "$OKK"
out=$("$B" ok3572-c tally "$S/ok3572/reads" 2>&1)
rc=$?
check "ok3572-c reads replay: every read answered, reset typed, Linux back: reads_ok, rc 0" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "rc=0 verdict=reads_ok "'
mkreads "$S/ok3572/reads-short" incomplete '' "$OKA" "$OKB" '=> version' 'U-Boot 2017.09' '=> reset' 'resetting ...' "$OKA" "$OKB" "$OKK"
out=$("$B" ok3572-c tally "$S/ok3572/reads-short" 2>&1)
rc=$?
check "ok3572-c reads replay: a read not answered: reads_failed, rc 4" \
    eval '[ "$rc" = 4 ] && hs "$out" | grep -q "rc=4 verdict=reads_failed "'
mkreads "$S/ok3572/reads-notback" answered '' "$OKA" "$OKB" '=> version' 'U-Boot 2017.09' '=> reset'
out=$("$B" ok3572-c tally "$S/ok3572/reads-notback" 2>&1)
rc=$?
check "ok3572-c reads replay: no Linux from a new cycle in the console: reads_failed, rc 4" \
    eval '[ "$rc" = 4 ] && hs "$out" | grep -q "rc=4 verdict=reads_failed "'
mkreads "$S/ok3572/reads-stranded" answered 5 "$OKA" "$OKB" '=> version'
out=$("$B" ok3572-c tally "$S/ok3572/reads-stranded" 2>&1)
rc=$?
check "ok3572-c reads replay: no ssh from a new boot: no_answer, rc 5" \
    eval '[ "$rc" = 5 ] && hs "$out" | grep -q "rc=5 verdict=no_answer "'
# OK3572_IMAGE_CONSOLE=pstore: the console file to the go, the image's
# console read from the board's pstore after ssh answered from a new boot
out=$(BOARD_UART=file:$S/ok3572.console OK3572_IMAGE_CONSOLE=pstore dry ok3572-c run "$S/img/ok3572-c.bin" "$S/logs" 2>&1)
rc=$?
check "ok3572-c run, OK3572_IMAGE_CONSOLE=pstore: rc 0, no Linux awaited in the console file, pstore's console read after ssh from a new boot" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "DRY board\$ cat /sys/fs/pstore/console-ramoops-0" &&
          ! hs "$out" | grep -q "scan <rundir>/console.ts --back" && [ "$(okl "sync; reboot")" -lt "$(okl "console-ramoops-0")" ]'
out=$(OK3572_IMAGE_CONSOLE=pstore dry ok3572-c run "$S/img/ok3572-c.bin" "$S/logs" 2>&1)
check "ok3572-c run, OK3572_IMAGE_CONSOLE=pstore without the file mode: rc 2" [ $? = 2 ]
out=$(BOARD_UART=file:$S/ok3572.console OK3572_IMAGE_CONSOLE=uart dry ok3572-c run "$S/img/ok3572-c.bin" "$S/logs" 2>&1)
check "ok3572-c run, OK3572_IMAGE_CONSOLE=uart: rc 2" [ $? = 2 ]
OKP='OK3572:B console up (uart0 through the ns16550 driver)'
mkok "$S/ok3572/pstore" 0 end '' "$OKA" "$OKB" '=> go 0x60000000' "$OKG" 'OK3572:A1 EL1, MMU off: arming WDT0'
printf '%s\n' "$OKP" "$OKM" "$OKE" > "$S/ok3572/pstore/image-console.txt"
out=$("$B" ok3572-c tally "$S/ok3572/pstore" 2>&1)
rc=$?
check "ok3572-c replay, pstore: the console file to the go and the image's end in image-console.txt read done, rc 0" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end"'
mkok "$S/ok3572/pstore-wdt" 0 end '' "$OKA" "$OKB" '=> go 0x60000000' "$OKG" 'OK3572:A1 EL1, MMU off: arming WDT0'
printf '%s\n' "$OKP" "$OKM" 'deqp: Pass x' > "$S/ok3572/pstore-wdt/image-console.txt"
out=$("$B" ok3572-c tally "$S/ok3572/pstore-wdt" 2>&1)
rc=$?
check "ok3572-c replay, pstore: no end line in image-console.txt reads watchdog_reset, rc 4" \
    eval '[ "$rc" = 4 ] && hs "$out" | grep -q "verdict=watchdog_reset"'
mkok "$S/ok3572/pstore-linux" 0 end '' "$OKA" "$OKB" '=> go 0x60000000' "$OKG" 'OK3572:A1 EL1, MMU off: arming WDT0'
printf '%s\n' '[    1.777642] Booting Linux on physical CPU 0x0000000000' "$OKP" "$OKM" "$OKE" > "$S/ok3572/pstore-linux/image-console.txt"
out=$("$B" ok3572-c tally "$S/ok3572/pstore-linux" 2>&1)
rc=$?
check "ok3572-c replay, pstore: a Linux console in image-console.txt is not the image's: not done" \
    eval '[ "$rc" != 0 ] && ! hs "$out" | grep -q "verdict=done"'
# the Verdin iMX95 (uboot-tftp, uboot-mmc): the record is the BBM GPR4..7,
# cleared before the boot and read after it by tools/imx95_bbm_record.sh piped
# to the board's sh; with uboot-tftp the console is opt-in (BOARD_UART), as on
# the i.MX8MP; uboot-mmc is the typed one-shot (tools/imx95_uboot_console.py)
for boot in uboot-tftp uboot-mmc; do
    out=$(BOARD_BOOT=$boot dry imx95 run "$S/img/imx95.bin" "$S/logs" 2>&1)
    rc=$?
    check "imx95 $boot run: rc 0, the BBM record cleared before the stage and the reboot, read after the cycle" \
        eval '[ "$rc" = 0 ] && hs "$out" | grep -qF "sh -s -- clear   # stdin: tools/imx95_bbm_record.sh" &&
              hs "$out" | grep -qF "sh -s -- read   # stdin: tools/imx95_bbm_record.sh" &&
              [ "$(hs "$out" | grep -n -- "-- clear" | cut -d: -f1)" -lt "$(hs "$out" | grep -n "systemctl reboot" | cut -d: -f1)" ] &&
              [ "$(hs "$out" | grep -n "systemctl reboot" | cut -d: -f1)" -lt "$(hs "$out" | grep -n -- "-- read" | cut -d: -f1)" ] &&
              ! hs "$out" | grep -q "/sys/bus/nvmem\|snvs"'
done
out=$(BOARD_BOOT=uboot-tftp dry imx95 run "$S/img/imx95.bin" "$S/logs" 2>&1)
check "imx95 uboot-tftp run, no BOARD_UART: no probe, capture, stty or fd scan; the bound 600 s in all" \
    eval '! hs "$out" | grep -q "am62p_netboot_uart.py" && ! hs "$out" | grep -q "stty" && ! hs "$out" | grep -q "/proc/<pid>/fd" &&
          hs "$out" | grep -q "<= 600 s"'
out=$(BOARD_UART=bridge.invalid:1 BOARD_BOOT=uboot-tftp dry imx95 run "$S/img/imx95.bin" "$S/logs" 2>&1)
rc=$?
check "imx95 uboot-tftp run, BOARD_UART host:port: probe and TCP capture, no stty, no fd scan" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "am62p_netboot_uart.py probe bridge.invalid:1" &&
          hs "$out" | grep -q "am62p_netboot_uart.py capture bridge.invalid:1 <rundir>/console.raw <rundir>/console.ts" &&
          ! hs "$out" | grep -q "stty" && ! hs "$out" | grep -q "/proc/<pid>/fd"'
# uboot-mmc: the typed one-shot from the eMMC's root (mmc 0:2, /dev/mmcblk0p2).
# The helper types only the load line, the go line and the refusal line; no
# line of the run stores U-Boot's environment, writes the eMMC or a boot
# partition, or reads or writes the env from Linux (no hook on this route)
out=$(BOARD_UART=bridge.invalid:1 BOARD_BOOT=uboot-mmc dry imx95 run "$S/img/imx95.bin" "$S/logs" 2>&1)
rc=$?
md5=$(md5sum "$S/img/imx95.bin" | cut -d' ' -f1)
check "imx95 uboot-mmc run: the helper probes the bridge and runs oneshot on it with the staged file and the host's md5" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "imx95_uboot_console.py probe bridge.invalid:1" &&
          hs "$out" | grep -qE "imx95_uboot_console.py oneshot bridge.invalid:1 <rundir>/console.raw <rundir>/console.ts /var/yakogl/once-[A-Za-z0-9._-]+\.bin $md5 --part 0:2 --addr 0xd0000000 --window 0x20000000 2> <rundir>/typed.log &" &&
          ! hs "$out" | grep -q "am62p_netboot_uart.py\|stty"'
check "imx95 uboot-mmc run: the typed lines: ext4size, the window, ext4load and md5sum from mmc 0:2; go with the caches off; the refusal boots Linux" \
    eval 'hs "$out" | grep -qE "^    typed: if ext4size mmc 0:2 /var/yakogl/once-[^ ]+\.bin && itest \\\$\{filesize\} -lt 0x20000000 && ext4load mmc 0:2 0xd0000000 /var/yakogl/once-[^ ]+\.bin; then echo vi95z: loaded \\\$\{filesize\}; md5sum 0xd0000000 \\\$\{filesize\}; else " &&
          hs "$out" | grep -qxF "    typed: echo vi95z: go 0xd0000000; dcache off; icache flush; go 0xd0000000" &&
          hs "$out" | grep -qxF "    typed: echo vi95z: refused: the md5 at the prompt is not the host one; run bootcmd" &&
          [ "$(hs "$out" | grep -c "^    typed: ")" = 3 ]'
check "imx95 uboot-mmc run: no saveenv, env save, setenv, fw_setenv, fw_printenv, mmc write, mmc dev or update_uboot anywhere; the hook not checked" \
    eval '! hs "$out" | grep -qiE "saveenv|env save|setenv|fw_printenv|mmc write|mmc dev|ext4write|update_uboot|yako_once|yako_default"'
check "imx95 uboot-mmc run: staged under /var/yakogl and read back before the helper starts; the helper before the reboot; the record read after it, then the stage removed" \
    eval 'l() { hs "$out" | grep -n -- "$1" | head -1 | cut -d: -f1; }
          [ "$(l "sha256sum /var/yakogl/once-")" -lt "$(l "imx95_uboot_console.py oneshot")" ] &&
          [ "$(l "imx95_uboot_console.py oneshot")" -lt "$(l "systemctl reboot")" ] &&
          [ "$(l "systemctl reboot")" -lt "$(l "-- read   # stdin")" ] &&
          [ "$(l "-- read   # stdin")" -lt "$(l "rm -f /var/yakogl/once-")" ] && hs "$out" | grep -q "into <rundir>/bbm.txt"'
check "imx95 uboot-mmc run: the bound 600 s from the go, 900 s from the reboot, ssh 180 s more; HOLD_MAX 1380; the scan without an end regex" \
    eval 'hs "$out" | grep -qF "the image'"'"'s run <= 600 s (RUN_BOUND) + 300 s for the reboot, U-Boot and the load, <= 900 s from the reboot; then ssh from a new boot, <= 180 s more" &&
          hs "$out" | grep -q "HOLD_MAX=1380," && hs "$out" | grep -qxF "DRY host\$ python3 -I tools/imx95_uboot_console.py scan <rundir>/console.ts   # the boot verdict; the record (bbm.txt, else the console'"'"'s yk-record: lines) the result"'
out=$(BOARD_UART=bridge.invalid:1 BOARD_BOOT=uboot-mmc dry imx95 run "$S/img/imx95-glmark2.bin" "$S/logs" 2>&1)
rc=$?
check "imx95 uboot-mmc glmark2 image: rc 0, the bound 1200 s, 1500 s from the reboot, HOLD_MAX 1980, the score line the scan's end regex" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -qF "<= 1200 s (RUN_BOUND) + 300 s for the reboot, U-Boot and the load, <= 1500 s from the reboot" &&
          hs "$out" | grep -q "HOLD_MAX=1980," &&
          hs "$out" | grep -qF "imx95_uboot_console.py scan <rundir>/console.ts --end-re '"'"'glmark2: score [0-9]+: '"'"'   # the boot verdict" &&
          ! hs "$out" | grep -qiE "saveenv|setenv|fw_printenv|mmc write"'
out=$(RUN_BOUND=700 BOARD_UART=bridge.invalid:1 BOARD_BOOT=uboot-mmc dry imx95 run "$S/img/imx95-glmark2.bin" "$S/logs" 2>&1)
check "imx95 uboot-mmc glmark2 image: RUN_BOUND set wins over the 1200 s" grep -qF "<= 700 s (RUN_BOUND) + 300 s" <<HS
$out
HS
out=$(BOARD_UART=/dev/ttyFAKE9 BOARD_BOOT=uboot-mmc dry imx95 run "$S/img/imx95.bin" "$S/logs" 2>&1)
rc=$?
check "imx95 uboot-mmc run, BOARD_UART a device: the fd scan, no stty (the helper sets the line), oneshot on the device" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "scan every /proc/<pid>/fd for /dev/ttyFAKE9" && ! hs "$out" | grep -q "stty" &&
          hs "$out" | grep -q "imx95_uboot_console.py oneshot /dev/ttyFAKE9 "'
out=$(BOARD_BOOT=uboot-mmc dry imx95 run "$S/img/imx95.bin" "$S/logs" 2>&1)
rc=$?
check "imx95 uboot-mmc run, no BOARD_UART: the dry run names <BOARD_UART>, no address" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "imx95_uboot_console.py oneshot <BOARD_UART> "'
out=$(BOARD_UART=rfc2217://bridge.invalid:1 BOARD_BOOT=uboot-mmc dry imx95 run "$S/img/imx95.bin" "$S/logs" 2>&1)
rc=$?
check "imx95 uboot-mmc run, an rfc2217:// BOARD_UART: rc 2 (no typed client), no reboot, the address not printed" \
    eval '[ "$rc" = 2 ] && hs "$out" | grep -q "no typed client" && ! hs "$out" | grep -q "systemctl reboot\|bridge.invalid"'
out=$(BOARD_UART=bridge.invalid:1 BOARD_BOOT=uboot-mmc dry imx95 probe "$S/logs" 2>&1)
rc=$?
check "imx95 uboot-mmc probe: rc 0, nothing staged, the md5 of nothing, the typed lines, the reboot" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "deliberately not staged" && ! hs "$out" | grep -q "cat > /var/yakogl" &&
          hs "$out" | grep -q "oneshot bridge.invalid:1 .* d41d8cd98f00b204e9800998ecf8427e " && hs "$out" | grep -qF "systemctl reboot" &&
          ! hs "$out" | grep -qiE "saveenv|setenv|fw_printenv|mmc write"'
for verb in install uninstall disarm nodefault; do
    out=$(BOARD_BOOT=uboot-mmc dry imx95 "$verb" 2>&1)
    rc=$?
    check "imx95 uboot-mmc $verb: rc 2, refused (the typed route stores nothing)" \
        eval '[ "$rc" = 2 ] && hs "$out" | grep -q "refused with BOARD_BOOT=uboot-mmc" && ! hs "$out" | grep -q "^DRY"'
done
out=$(BOARD_BOOT=uboot-mmc dry imx95 default "$S/img/imx95.bin" 3 2>&1)
rc=$?
check "imx95 uboot-mmc default: rc 2, refused" eval '[ "$rc" = 2 ] && hs "$out" | grep -q "refused with BOARD_BOOT=uboot-mmc" && ! hs "$out" | grep -q "^DRY"'
out=$(BOARD_BOOT=uboot-mmc dry imx95 tree "$S/img/imx95.bin" "$S/logs" 2>&1)
rc=$?
check "imx95 uboot-mmc tree: rc 2, refused" eval '[ "$rc" = 2 ] && hs "$out" | grep -q "refused with BOARD_BOOT=uboot-mmc" && ! hs "$out" | grep -q "^DRY"'
# uboot-mmc with the console from a file (BOARD_CONSOLE_LOG, or
# BOARD_UART=file:): the eMMC one-shot of the hook stored on the board, armed
# over ssh, the console file followed (no bridge, device or typed client), the
# record, the one-shot read back cleared and the stage removed
CF=$S/imx95-console.log
out=$(BOARD_CONSOLE_LOG=$CF BOARD_BOOT=uboot-mmc dry imx95 run "$S/img/imx95.bin" "$S/logs" 2>&1)
rc=$?
check "imx95 uboot-mmc run, BOARD_CONSOLE_LOG: rc 0, no typed client, bridge, stty or fd scan; the console file checked and followed, its path not printed" \
    eval '[ "$rc" = 0 ] && ! hs "$out" | grep -q "imx95_uboot_console.py oneshot\|imx95_uboot_console.py probe\|am62p_netboot_uart.py\|uart_rfc2217.py\|stty\|/proc/<pid>/fd" &&
          hs "$out" | grep -qF "DRY host\$ test the console file <BOARD_UART>: made empty when absent, never truncated; no bridge or device is opened" &&
          hs "$out" | grep -qF "DRY host\$ follow <BOARD_UART> from its size now" && ! hs "$out" | grep -qF "$CF"'
check "imx95 uboot-mmc run, BOARD_CONSOLE_LOG: the hook read, the record cleared, the stage read back, the file followed, the UNDO, one arm write, the reboot" \
    eval 'l() { hs "$out" | grep -n -- "$1" | head -1 | cut -d: -f1; }
          [ "$(l "fw_printenv   # env route: the install must match the library")" -lt "$(l "-- clear   # stdin")" ] &&
          [ "$(l "-- clear   # stdin")" -lt "$(l "sha256sum /var/yakogl/once-")" ] &&
          [ "$(l "sha256sum /var/yakogl/once-")" -lt "$(l "follow <BOARD_UART>")" ] &&
          [ "$(l "follow <BOARD_UART>")" -lt "$(l "^UNDO: fw_setenv yako_once; fw_setenv yako_src; fw_setenv yako_file$")" ] &&
          [ "$(l "^UNDO: fw_setenv yako_once")" -lt "$(l "fw_setenv -s /dev/stdin")" ] &&
          [ "$(l "fw_setenv -s /dev/stdin")" -lt "$(l "sync; systemctl reboot")" ]'
check "imx95 uboot-mmc run, BOARD_CONSOLE_LOG: the arm is yako_once, yako_src=mmc and yako_file under /var/yakogl (mmc 0:2's root) only" \
    eval 'hs "$out" | sed -n "/fw_setenv -s \/dev\/stdin/,/^    EOF/p" > "$S/imx95-arm" &&
          grep -qE "^    yako_once=imx95-[0-9a-f]{16}-[0-9]+$" "$S/imx95-arm" && grep -qx "    yako_src=mmc" "$S/imx95-arm" &&
          grep -qE "^    yako_file=/var/yakogl/once-imx95-[0-9a-f]{16}-[0-9]+\.bin$" "$S/imx95-arm" &&
          [ "$(grep -c "^    yako_" "$S/imx95-arm")" = "$(grep -c "^    yako_once=\|^    yako_src=\|^    yako_file=" "$S/imx95-arm")" ]'
check "imx95 uboot-mmc run, BOARD_CONSOLE_LOG: no bootcmd, saveenv, default or hook string written; no sudo (root logs in)" \
    eval '! hs "$out" | grep -qiE "bootcmd=|saveenv|env save|yako_default=|yako_hook=|yako_mmc=|setenv bootcmd|mmc write|sudo"'
check "imx95 uboot-mmc run, BOARD_CONSOLE_LOG: after the reboot the console file is read until Linux from a new cycle, then the disarm read, the BBM record, the stage removed and the scan of console.raw" \
    eval 'l() { hs "$out" | grep -n -- "$1" | head -1 | cut -d: -f1; }
          [ "$(l "sync; systemctl reboot")" -lt "$(l "read the console file <BOARD_UART>.s new bytes into <rundir>/console.raw")" ] &&
          hs "$out" | grep -q "until python3 -I tools/imx95_uboot_console.py scan <rundir>/console.raw --back" &&
          [ "$(l "read the console file <BOARD_UART>")" -lt "$(l "fw_printenv -n yako_once   # disarm")" ] &&
          [ "$(l "fw_printenv -n yako_once   # disarm")" -lt "$(l "-- read   # stdin")" ] &&
          [ "$(l "-- read   # stdin")" -lt "$(l "rm -f /var/yakogl/once-")" ] &&
          [ "$(l "rm -f /var/yakogl/once-")" -lt "$(l "scan <rundir>/console.raw   # the boot verdict")" ] &&
          hs "$out" | grep -q "into <rundir>/bbm.txt"'
check "imx95 uboot-mmc run, BOARD_CONSOLE_LOG: the typed route's bounds (600 s from the go, 900 s from the reboot, ssh 180 s more; HOLD_MAX 1380)" \
    eval 'hs "$out" | grep -qF "the image'"'"'s run <= 600 s (RUN_BOUND) + 300 s for the reboot, U-Boot and the load, <= 900 s from the reboot; then ssh from a new boot, <= 180 s more" &&
          hs "$out" | grep -q "HOLD_MAX=1380,"'
out=$(BOARD_CONSOLE_LOG=$CF BOARD_BOOT=uboot-mmc dry imx95 run "$S/img/imx95-glmark2.bin" "$S/logs" 2>&1)
rc=$?
check "imx95 uboot-mmc glmark2 image, BOARD_CONSOLE_LOG: rc 0, the bound 1200 s, the score line the scan's end regex" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -qF "<= 1200 s (RUN_BOUND) + 300 s" &&
          hs "$out" | grep -qF "scan <rundir>/console.raw --end-re '"'"'glmark2: score [0-9]+: '"'"'   # the boot verdict"'
out=$(BOARD_UART=file:$CF BOARD_BOOT=uboot-mmc dry imx95 run "$S/img/imx95.bin" "$S/logs" 2>&1)
rc=$?
check "imx95 uboot-mmc run, BOARD_UART=file:<path>: the same route as BOARD_CONSOLE_LOG" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "fw_setenv -s /dev/stdin" && hs "$out" | grep -qF "follow <BOARD_UART>" &&
          ! hs "$out" | grep -q "imx95_uboot_console.py oneshot"'
out=$(BOARD_CONSOLE_LOG=$CF BOARD_BOOT=uboot-mmc dry imx95 probe "$S/logs" 2>&1)
rc=$?
check "imx95 uboot-mmc probe, BOARD_CONSOLE_LOG: rc 0, nothing staged, the arm names the absent file, the reboot, no rm" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "deliberately not staged" && ! hs "$out" | grep -q "cat > /var/yakogl" &&
          hs "$out" | grep -qE "^    yako_file=/var/yakogl/once-probe-" && hs "$out" | grep -qF "systemctl reboot" &&
          ! hs "$out" | grep -q "rm -f /var/yakogl/once-"'
printf 'r1\t%s\nr2\t%s\n' "$S/img/imx95.bin" "$S/img/imx95.bin" > "$S/imx95-tree.txt"
out=$(BOARD_CONSOLE_LOG=$CF BOARD_BOOT=uboot-mmc dry imx95 tree "$S/imx95-tree.txt" "$S/logs" 2>&1)
rc=$?
check "imx95 uboot-mmc tree, BOARD_CONSOLE_LOG: rc 0, every row armed, rebooted, its console file read, its record read and disarmed, in that order; then the tally" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "tools/board.sh imx95 tally" &&
          rows=$(hs "$out" | grep -c "^=== r[0-9]* (") && [ "$rows" = "$(grep -c . "$S/imx95-tree.txt")" ] &&
          hs "$out" | awk '"'"'
              /^=== r[0-9]+ \(/ { row = $2; st[row] = 0; next }
              row == "" { next }
              /fw_setenv -s \/dev\/stdin/ && st[row] == 0 { st[row] = 1 }
              /sync; systemctl reboot/ && st[row] == 1 { st[row] = 2 }
              /read the console file <BOARD_UART>/ && st[row] == 2 { st[row] = 3 }
              /fw_printenv -n yako_once   # disarm/ && st[row] == 3 { st[row] = 4 }
              /-- read   # stdin: tools\/imx95_bbm_record.sh/ && st[row] == 4 { st[row] = 5 }
              /rm -f \/var\/yakogl\/once-.*# disarm/ && st[row] == 5 { st[row] = 6 }
              END { n = 0; for (r in st) { n++; if (st[r] != 6) exit 1 } exit (n == 0) }'"'"''
out=$(BOARD_CONSOLE_LOG=$CF BOARD_BOOT=uboot-mmc dry imx95 disarm 2>&1)
rc=$?
check "imx95 uboot-mmc disarm, BOARD_CONSOLE_LOG: rc 0, the run's own once-*.bin removed and yako_once cleared, without sudo" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -qF "DRY board\$ rm -f /var/yakogl/once-*.bin" && hs "$out" | grep -qxF "DRY board\$ fw_setenv yako_once" &&
          ! hs "$out" | grep -q "sudo"'
out=$(BOARD_CONSOLE_LOG=$CF BOARD_BOOT=uboot-mmc dry imx95 status 2>&1)
rc=$?
check "imx95 uboot-mmc status, BOARD_CONSOLE_LOG: rc 0, the hook's env read (no sudo), the stage directory, the BBM record" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "^DRY board\$ fw_printenv bootcmd .*yako_hook.*yako_once" && hs "$out" | grep -q "ls -l /var/yakogl" &&
          hs "$out" | grep -qF "sh -s -- read   # stdin: tools/imx95_bbm_record.sh" && ! hs "$out" | grep -q "sudo"'
for verb in install uninstall nodefault; do
    out=$(BOARD_CONSOLE_LOG=$CF BOARD_BOOT=uboot-mmc dry imx95 "$verb" 2>&1)
    rc=$?
    check "imx95 uboot-mmc $verb, BOARD_CONSOLE_LOG: rc 2, refused (no bootcmd or default is written)" \
        eval '[ "$rc" = 2 ] && hs "$out" | grep -q "refused with BOARD_BOOT=uboot-mmc" && ! hs "$out" | grep -q "^DRY"'
done
out=$(BOARD_CONSOLE_LOG=$CF BOARD_BOOT=uboot-mmc dry imx95 default "$S/img/imx95.bin" 3 2>&1)
rc=$?
check "imx95 uboot-mmc default, BOARD_CONSOLE_LOG: rc 2, refused" eval '[ "$rc" = 2 ] && hs "$out" | grep -q "refused with BOARD_BOOT=uboot-mmc" && ! hs "$out" | grep -q "^DRY"'
check "imx95 uboot-mmc, BOARD_CONSOLE_LOG: the console file was never made or written by a dry run" [ ! -e "$CF" ]
# the verdict of the console-file route, from its files: the scan of console.raw
# (the hook's lines), the record from the console's yk-record line, a probe's
# failed load, a one-shot left armed (rc 6)
mkhook() { # mkhook DIR PROBE RC_CYCLE LINE...: a run directory of the route
    mkdir -p "$1"
    printf 'board=imx95\nboot=uboot-mmc\nname=%s\nprobe=%s\nroute=env\nconsole_capture=file\nt_reboot=1700000001\nt_back=1700000100\nup=60\nback=1\n' \
        "$(basename "$1")" "$2" > "$1/meta.txt"
    [ -z "$3" ] || echo "rc_cycle=$3" >> "$1/meta.txt"
    d=$1
    shift 3
    printf '%s\r\n' "$@" > "$d/console.raw"
    printf '11:00:00 %s\n' "$@" > "$d/console.txt"
}
H95A='U-Boot SPL 2024.04-7.8.0+git.b7c747d8c084 (Jan 01 2025 - 00:00:00 +0000)'
H95B='U-Boot 2024.04-7.8.0+git.b7c747d8c084 (Jan 01 2025 - 00:00:00 +0000)'
H95K='Starting kernel ...'
mkhook "$S/imx95hook/gl_test" 0 '' 'reboot: Restarting system' "$H95A" "$H95B" 'yakogl-netboot: once=gl_test-0123456789abcdef-1' \
    'yakogl-netboot: cleared' 'yakogl-netboot: go 0xd0000000' 'verdin_imx95: WDOG3 armed: CS 0x00002900' '*** Booting Zephyr OS build v4.0 ***' \
    'gl_test: all: 0 of 50 cases failed (50 passed; 0 timed out)' 'yk-record: 594b0201 00000001 00000000 00000000' \
    'verdin_imx95: board: run over: PSCI SYSTEM_RESET at 46123 ms' "$H95A" "$H95B" "$H95K"
out=$("$B" imx95 tally "$S/imx95hook/gl_test" 2>&1)
rc=$?
check "imx95 uboot-mmc console-file replay: the hook's cycle reads done, the record the console's yk-record line, rc 0" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:APP .*record=594b0201,00000001,00000000,00000000"'
mkhook "$S/imx95hook/probe" 1 '' "$H95A" "$H95B" 'yakogl-netboot: once=probe-none-1' 'yakogl-netboot: cleared' \
    '** File not found /var/yakogl/once-probe-none-1.bin **' 'yakogl-netboot: mmc load failed, booting Linux' "$H95K"
out=$("$B" imx95 tally "$S/imx95hook/probe" 2>&1)
rc=$?
check "imx95 uboot-mmc console-file replay: a probe's failed load and Linux back read probe_ok, rc 0" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "rc=0 verdict=probe_ok "'
mkhook "$S/imx95hook/left" 0 6 "$H95A" "$H95B" "$H95K"
out=$("$B" imx95 tally "$S/imx95hook/left" 2>&1)
rc=$?
check "imx95 uboot-mmc console-file replay: the hook never fired and yako_once was left (disarmed): rc 6, no_prompt" \
    eval '[ "$rc" = 6 ] && hs "$out" | grep -q "rc=6 verdict=no_prompt boot=uboot-mmc row boot_verdict=no_prompt"'
mkhook "$S/imx95hook/silent" 0 ''
: > "$S/imx95hook/silent/console.raw"
: > "$S/imx95hook/silent/console.txt"
out=$("$B" imx95 tally "$S/imx95hook/silent" 2>&1)
rc=$?
check "imx95 uboot-mmc console-file replay: a console file that stayed silent reads not_started (rc 4), never done" \
    eval '[ "$rc" = 4 ] && hs "$out" | grep -q "verdict=not_started boot=uboot-mmc row boot_verdict=not_started"'
for verb in install uninstall disarm; do
    out=$(BOARD_BOOT=uboot-tftp dry imx95 "$verb" 2>&1)
    check "imx95 uboot-tftp $verb: still rc 0 (the hook route)" [ $? = 0 ]
done
out=$(SEL=0x8003 dry imx95 run "$S/img/imx95.bin" "$S/logs" 2>&1)
rc=$?
check "imx95 run with SEL: rc 2 (the image reads no selector), nothing written, no reboot" \
    eval '[ "$rc" = 2 ] && hs "$out" | grep -q "reads no selector" && ! hs "$out" | grep -q "fw_setenv\|systemctl reboot"'
out=$(dry imx95 run "$S/img/imx95-huge.bin" "$S/logs" 2>&1)
rc=$?
check "imx95 run of an image past 0xd0000000 + 512 MiB (zephyr,sram): rc 3, refused before the board" \
    eval '[ "$rc" = 3 ] && hs "$out" | grep -q "does not fit 0xd0000000..0xf0000000" && ! hs "$out" | grep -q "^DRY board"'
out=$(BOARD_BOOT=uboot-mmc dry imx95 run "$S/img/imx95.bin" "$S/logs" 2>&1)
check "imx95 uboot-mmc run: root logs in on the board's Linux (no sudo): no 'sudo' in any command, the stage made and removed as root" \
    eval '! hs "$out" | grep -q "sudo" && hs "$out" | grep -qF "mkdir -p /var/yakogl" && hs "$out" | grep -q "rm -f /var/yakogl/once-"'
out=$(dry imx95 run "$S/img/imx8mp.bin" "$S/logs" 2>&1)
rc=$?
check "imx95 run of an image without WDOG3's armed line: rc 3, REFUSED naming WDOG3" \
    eval '[ "$rc" = 3 ] && hs "$out" | grep -q "REFUSED: .*verdin_imx95: WDOG3 armed.*WDOG3"'
out=$(BOARD_BOOT=kexec-dev dry imx95 status 2>&1)
rc=$?
check "imx95 has no kexec-dev: rc 2" [ "$rc" = 2 ]
out=$(BOARD_BOOT=uboot-mmc dry imx95 status 2>&1)
rc=$?
check "imx95 uboot-mmc status: rc 0, the staging directory on /dev/mmcblk0p2's mount, then the raw interface and the BBM record; no env read (no hook)" \
    eval '[ "$rc" = 0 ] && ! hs "$out" | grep -q "fw_printenv" && hs "$out" | grep -q "ls -l /var/yakogl" &&
          hs "$out" | grep -qF "sh -s -- probe   # stdin: tools/imx95_bbm_record.sh" &&
          hs "$out" | grep -qF "sh -s -- read   # stdin: tools/imx95_bbm_record.sh"'
out=$(BOARD_BOOT=uboot-tftp dry imx95 status 2>&1)
check "imx95 uboot-tftp status: the hook (fw_printenv), then the BBM record" \
    eval 'hs "$out" | grep -q "fw_printenv" && hs "$out" | grep -qF "sh -s -- read   # stdin: tools/imx95_bbm_record.sh"'
out=$(BOARD_BOOT=uboot-tftp dry imx95 install 2>&1)
check "imx95 uboot-tftp install: yako_addr 0xd0000000, the hook's ext4load from mmc 0:2 (the root, /dev/mmcblk0p2), go at the load address with the caches off" \
    eval 'hs "$out" | grep -q "^    yako_addr=0xd0000000$" &&
          hs "$out" | grep -qF "yako_mmc=if ext4load mmc 0:2 \${yako_addr} \${yako_file}; then echo yakogl-netboot: go \${yako_addr}; dcache off; icache off; go \${yako_addr}; fi"'
check "imx95 runs: nothing written on the host, no stub ran" eval '[ ! -e "$S/logs" ] && untouched'
# the window is the board's DTS's zephyr,sram (the dram node): a window changed
# there alone would leave board.sh refusing an image that fits, or passing one
# that runs past what the image links
reg=$(awk '/^\tdram: memory@/ { n = 1 } n && /reg = / { print; exit }' "$REPO/driver/boards/toradex/verdin_imx95/verdin_imx95_mimx9596_a55.dts" |
    sed -n 's/^\t\treg = <\(0x[0-9a-f]*\) DT_SIZE_M(\([0-9]*\))>;$/\1 \2/p')
win=$(awk '/^imx95\)/ { n = 1 } n && /YAKO_ADDR=0x[0-9a-f]+; LOAD_END=0x[0-9a-f]+$/ { print $1, $2; exit }' "$B")
check "imx95: board.sh's YAKO_ADDR and LOAD_END ('$win') are the DTS's dram reg ('$reg')" \
    eval '[ -n "$reg" ] && [ "$win" = "YAKO_ADDR=$(printf "0x%08x" "${reg% *}"); LOAD_END=$(printf "0x%08x" $(( ${reg% *} + (${reg#* } << 20) )))" ]'
# the Armadillo-X2 (kexec-dev only): root logs in, so no command goes through
# sudo; the loader and the record tool are copied to the tmpfs; the record is
# LPGPR1..3 through snvs_lpgpr, LPGPR0 (U-Boot's boot count) written back as read
out=$(dry x2 run "$S/img/x2.bin" "$S/logs" 2>&1)
check "x2 run: kexec-dev is the default backend, a DEV run, no sudo and no systemctl in any command" \
    eval 'hs "$out" | grep -q "boot kexec-dev (DEV)" && ! hs "$out" | grep -q "sudo" && ! hs "$out" | grep -q "systemctl"'
check "x2 run: both tools copied, the record cleared through snvs_lpgpr with LPGPR0 kept, the image read back" \
    eval 'hs "$out" | grep -q "scp .*/kexec_zephyr .*/snvs_lpgpr user@BOARD:/tmp/yakogl-kexec/" &&
          hs "$out" | grep -qF "snvs_lpgpr write <LPGPR0 as read> 0x00000000 0x00000000 0x00000000" &&
          hs "$out" | grep -q "sha256sum /tmp/yakogl-kexec/zephyr.bin" && ! hs "$out" | grep -q "/sys/bus/nvmem"'
out=$(SEL=0x8003 dry x2 run "$S/img/x2.bin" "$S/logs" 2>&1)
check "x2: SEL=0x8003 is written as w1 = 53458003 (LPGPR2)" grep -qF "write <LPGPR0 as read> 0x00000000 0x53458003 0x00000000" <<HS
$out
HS
out=$(dry x2 run "$S/img/x2.bin" "$S/logs" 2>&1)
check "x2 run, no BOARD_UART: no probe, capture, stty or fd scan" \
    eval '! hs "$out" | grep -q "am62p_netboot_uart.py" && ! hs "$out" | grep -q "stty" && ! hs "$out" | grep -q "/proc/<pid>/fd"'
out=$(BOARD_UART=bridge.invalid:1 dry x2 run "$S/img/x2.bin" "$S/logs" 2>&1)
rc=$?
check "x2 run, BOARD_UART host:port: probe and TCP capture before the jump, no stty, no fd scan" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "am62p_netboot_uart.py probe bridge.invalid:1" &&
          hs "$out" | grep -q "am62p_netboot_uart.py capture bridge.invalid:1 <rundir>/console.raw <rundir>/console.ts" &&
          ! hs "$out" | grep -q "stty" && ! hs "$out" | grep -q "/proc/<pid>/fd" &&
          [ "$(hs "$out" | grep -n "capture bridge.invalid:1" | cut -d: -f1)" -lt "$(hs "$out" | grep -n "kexec_zephyr /tmp" | cut -d: -f1)" ]'
out=$(BOARD_UART=/dev/ttyFAKE9 dry x2 run "$S/img/x2.bin" "$S/logs" 2>&1)
rc=$?
check "x2 run, BOARD_UART a device: fd scan, stty and the line reader into console.txt, no bridge command" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "scan every /proc/<pid>/fd for /dev/ttyFAKE9" && hs "$out" | grep -q "stty -F /dev/ttyFAKE9" &&
          hs "$out" | grep -q "read /dev/ttyFAKE9 .* into <rundir>/console.txt" && ! hs "$out" | grep -q "am62p_netboot_uart.py"'
out=$(dry x2 stage "$S/img/x2.bin" "$S/logs" 2>&1)
rc=$?
check "x2 stage dry run: rc 0, every step before the jump (tools, record cleared, image read back), no kexec_zephyr run" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "scp .*/kexec_zephyr .*/snvs_lpgpr user@BOARD:/tmp/yakogl-kexec/" &&
          hs "$out" | grep -qF "snvs_lpgpr write <LPGPR0 as read>" && hs "$out" | grep -q "sha256sum /tmp/yakogl-kexec/zephyr.bin" &&
          ! hs "$out" | grep -q "kexec_zephyr /tmp" && ! hs "$out" | grep -q "ping lost"'
check "x2 stage dry run: the tmpfs copies removed after the read-back, one verdict=staged line" \
    eval 'hs "$out" | grep -q "rm -rf /tmp/yakogl-kexec" && [ "$(hs "$out" | grep -c "^verdict=staged ")" = 1 ] &&
          [ "$(hs "$out" | grep -n "sha256sum" | cut -d: -f1)" -lt "$(hs "$out" | grep -n "rm -rf /tmp/yakogl-kexec" | cut -d: -f1)" ]'
out=$(dry imx8mp stage "$S/img/imx8mp.bin" "$S/logs" 2>&1)
rc=$?
check "imx8mp stage: rc 2 with an explanation, nothing done" eval '[ "$rc" = 2 ] && hs "$out" | grep -q "stage is for the Armadillo-X2" && ! hs "$out" | grep -q "^DRY"'
out=$(dry x2 status 2>&1)
check "x2 status: OpenRC's runlevel and the crash window, no remoteproc" \
    eval 'hs "$out" | grep -q "rc-status -r" && hs "$out" | grep -q "kexec_crash_size" && ! hs "$out" | grep -q "remoteproc"'
check "x2 runs: nothing written on the host, no stub ran" eval '[ ! -e "$S/logs" ] && untouched'
# the NanoPC-T6 (kexec-dev only): the runner makes the jump and takes the
# board lock itself; board.sh takes the board lease (waiting no longer than
# the runner's lock: LOCK_WAIT 0) and names no UART path
out=$(BOARD_UART=/dev/ttyFAKE9 T6_HAND=selftest dry nanopc-t6 run "$S/img/nanopc-t6.bin" "$S/logs" 2>&1)
rc=$?
check "nanopc-t6 run: rc 0, kexec-dev the default, DEV, no sudo, the lease taken, the runner with --go, T6_HAND and the run directory" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "boot kexec-dev (DEV)" && ! hs "$out" | grep -q "sudo" &&
          hs "$out" | grep -q "take /var/tmp/yakogl-board.lease" &&
          hs "$out" | grep -qF "T6_HAND=selftest T6_RECORD_DIR=<rundir> bash driver/tools/kexec-zephyr/nanopc-t6.sh $S/img/nanopc-t6.bin --go 2>&1"'
check "nanopc-t6 run: board.sh takes no board lock of its own (the runner's would refuse), the runner's waits 0 s; no UART path printed" \
    eval '! hs "$out" | grep -q "^DRY host\$ \. driver/tools/kexec-zephyr/board_lock.sh" && hs "$out" | grep -q "board_lock.sh (LOCK_WAIT 0: refused while held)" &&
          hs "$out" | grep -q "T6_UART=<BOARD_UART>" && ! hs "$out" | grep -q "ttyFAKE9"'
out=$(dry nanopc-t6 run "$S/img/nanopc-t6.bin" "$S/logs" 2>&1)
check "nanopc-t6 run without T6_HAND: the dry run says the runner refuses" grep -qF "T6_HAND=<unset: the runner refuses>" <<HS
$out
HS
out=$(BOARD_SCREEN=cap-unit-t6 T6_HAND=selftest T6_CRASH=1 dry nanopc-t6 run "$S/img/nanopc-t6.bin" "$S/logs" 2>&1)
check "nanopc-t6 run with BOARD_SCREEN: the dry run hands it on as T6_SCREEN=<BOARD_SCREEN>, its name not printed" \
    eval 'hs "$out" | grep -qF "T6_UART= T6_SCREEN=<BOARD_SCREEN> T6_HAND=selftest" && ! hs "$out" | grep -q "cap-unit-t6" && ! hs "$out" | grep -q "neither BOARD_UART"'
out=$(BOARD_UART= T6_HAND=selftest dry nanopc-t6 run "$S/img/nanopc-t6.bin" "$S/logs" 2>&1)
check "nanopc-t6 run with neither BOARD_UART nor BOARD_SCREEN: the dry run says the runner refuses" \
    eval 'hs "$out" | grep -qF "neither BOARD_UART nor BOARD_SCREEN is set: the runner refuses"'
out=$(T6_HAND=selftest T6_CRASH=1 dry nanopc-t6 run "$S/img/nanopc-t6.bin" "$S/logs" 2>&1)
check "nanopc-t6 run with T6_CRASH=1: the runner with --go --crash (the crash route)" \
    eval 'hs "$out" | grep -qF "nanopc-t6.sh $S/img/nanopc-t6.bin --go --crash 2>&1"'
out=$(T6_HAND=selftest T6_CRASH=0 dry nanopc-t6 run "$S/img/nanopc-t6.bin" "$S/logs" 2>&1)
check "nanopc-t6 run with T6_CRASH=0: the normal route, no --crash" \
    eval 'hs "$out" | grep -qF "nanopc-t6.sh $S/img/nanopc-t6.bin --go 2>&1" && ! hs "$out" | grep -q -- "--crash"'
out=$(T6_HAND=selftest T6_CRASH=yes dry nanopc-t6 run "$S/img/nanopc-t6.bin" "$S/logs" 2>&1)
rc=$?
check "nanopc-t6 run with T6_CRASH neither 0 nor 1: rc 2, the value named, no board command" \
    eval '[ "$rc" = 2 ] && hs "$out" | grep -q "T6_CRASH=.yes." && ! hs "$out" | grep -q "^DRY"'
out=$(dry nanopc-t6 run "$S/img/nanopc-t6.bin" "$REPO/.t6-selftest-logs" 2>&1)
rc=$?
check "nanopc-t6 run with the log directory inside a checkout: rc 3 (the runner's record rule), no board command, nothing made" \
    eval '[ "$rc" = 3 ] && hs "$out" | grep -q "inside a git checkout" && ! hs "$out" | grep -q "^DRY" && [ ! -e "$REPO/.t6-selftest-logs" ]'
out=$(dry nanopc-t6 status 2>&1)
check "nanopc-t6 status: kexec_loaded, watchdog0 and the runner's staging directory" \
    eval 'hs "$out" | grep -q "kexec_loaded /sys/class/watchdog/watchdog0/state" && hs "$out" | grep -q "/tmp/yakogl-kexec"'
check "nanopc-t6 runs: nothing written on the host, no stub ran" eval '[ ! -e "$S/logs" ] && untouched'
# The STM32MP257F-DK: the counted default's verbs (default and nodefault with
# any BOARD_BOOT; status, install and uninstall with BOARD_BOOT=sd-default)
# are exec'd to tools/board-stm32mp2-standalone.sh (MP2S_STANDALONE_RUNNER
# names a stub here); the typed U-Boot one-shot verbs (run, probe, disarm,
# uboot-status with BOARD_BOOT=uboot-mmc|uboot-tftp) reach
# tools/board-stm32mp2-uboot.sh (MP2_RUNNER, a stub below); the default
# backend uboot-sd's verbs reach tools/board-stm32mp2.sh (MP2_ONESHOT_RUNNER,
# a stub further below) under the board lease; every other verb is refused
# with rc 2. The runners' own verbs are checked by their selftests; the stub
# records its argv and exits with MP2S_STUB_RC.
cat > "$S/mp2s-stub.sh" <<'STUB'
#!/bin/bash
printf 'ARGV:' >> "$MP2S_STUB_LOG"
printf ' [%s]' "$@" >> "$MP2S_STUB_LOG"
echo >> "$MP2S_STUB_LOG"
echo "stub runner ran"
exit "${MP2S_STUB_RC:-0}"
STUB
export MP2S_STANDALONE_RUNNER=$S/mp2s-stub.sh MP2S_STUB_LOG=$S/mp2s-stub.log
dkimg=$S/img/stm32mp257f-dk.bin
mp2s_case() { # mp2s_case "expected argv line" board.sh-args...
    : > "$MP2S_STUB_LOG"
    local want=$1
    shift
    "$B" "$@" > "$S/mp2s.out" 2>&1
    MP2S_RC=$?
    [ "$(cat "$MP2S_STUB_LOG")" = "ARGV:$want" ]
}
check "stm32mp257f-dk BOARD_BOOT=sd-default status reaches the runner as 'status', rc 0" \
    eval 'BOARD_BOOT=sd-default mp2s_case " [status]" stm32mp257f-dk status && [ "$MP2S_RC" = 0 ]'
check "stm32mp257f-dk BOARD_BOOT=sd-default install and uninstall reach the runner" \
    eval 'BOARD_BOOT=sd-default mp2s_case " [install]" stm32mp257f-dk install && BOARD_BOOT=sd-default mp2s_case " [uninstall]" stm32mp257f-dk uninstall'
check "stm32mp257f-dk default <image> 2 and forever reach the runner with their arguments" \
    eval 'mp2s_case " [default] [$dkimg] [2]" stm32mp257f-dk default "$dkimg" 2 && mp2s_case " [default] [$dkimg] [forever]" stm32mp257f-dk default "$dkimg" forever'
check "stm32mp257f-dk nodefault reaches the runner" \
    eval 'mp2s_case " [nodefault]" stm32mp257f-dk nodefault'
check "--dry-run is passed through to the runner for each of the five verbs (before the verb)" \
    eval 'BOARD_BOOT=sd-default mp2s_case " [--dry-run] [status]" --dry-run stm32mp257f-dk status &&
          BOARD_BOOT=sd-default mp2s_case " [--dry-run] [install]" --dry-run stm32mp257f-dk install &&
          BOARD_BOOT=sd-default mp2s_case " [--dry-run] [uninstall]" --dry-run stm32mp257f-dk uninstall &&
          mp2s_case " [--dry-run] [default] [$dkimg] [3]" --dry-run stm32mp257f-dk default "$dkimg" 3 &&
          mp2s_case " [--dry-run] [nodefault]" stm32mp257f-dk --dry-run nodefault'
check "the runner's exit code passes through (2 and 3 kept)" \
    eval 'MP2S_STUB_RC=3 mp2s_case " [nodefault]" stm32mp257f-dk nodefault && [ "$MP2S_RC" = 3 ] &&
          BOARD_BOOT=sd-default MP2S_STUB_RC=2 mp2s_case " [status]" stm32mp257f-dk status && [ "$MP2S_RC" = 2 ]'
check "stm32mp257f-dk stage, gm, gm-lines, an unknown verb: rc 2, no runner run, the runners named" \
    eval 'ok=1; for v in stage gm gm-lines bogus; do
              : > "$MP2S_STUB_LOG"; "$B" stm32mp257f-dk $v x y > "$S/mp2s.out" 2>&1; rc=$?
              [ "$rc" = 2 ] && [ ! -s "$MP2S_STUB_LOG" ] && grep -q "board-stm32mp2.sh" "$S/mp2s.out" && grep -q "board-stm32mp2-uboot.sh" "$S/mp2s.out" || ok=0; done; [ "$ok" = 1 ]'
# the U-Boot one-shot verbs reach MP2_RUNNER (a stub), never the standalone runner
cat > "$S/mp2u-stub.sh" <<'STUB'
#!/bin/bash
printf 'ARGV BOOT=%s:' "$BOARD_BOOT" >> "$MP2U_STUB_LOG"
printf ' [%s]' "$@" >> "$MP2U_STUB_LOG"
echo >> "$MP2U_STUB_LOG"
exit 0
STUB
export MP2_RUNNER=$S/mp2u-stub.sh MP2U_STUB_LOG=$S/mp2u-stub.log
mp2u_case() { # mp2u_case BOOT "expected argv line" board.sh-args...
    local boot=$1 want=$2; shift 2
    : > "$MP2U_STUB_LOG"; : > "$MP2S_STUB_LOG"
    BOARD_BOOT=$boot "$B" "$@" > "$S/mp2u.out" 2>&1 || return 1
    [ "$(cat "$MP2U_STUB_LOG")" = "ARGV BOOT=$boot:$want" ] && [ ! -s "$MP2S_STUB_LOG" ]
}
check "stm32mp257f-dk --dry-run run <image> reaches the U-Boot runner with BOARD_BOOT=uboot-mmc" \
    eval 'mp2u_case uboot-mmc " [--dry-run] [run] [$dkimg] [$S/logs] [stm32mp257f-dk]" --dry-run stm32mp257f-dk run "$dkimg" "$S/logs"'
check "stm32mp257f-dk uboot-tftp: run reaches the U-Boot runner with BOARD_BOOT=uboot-tftp" \
    eval 'mp2u_case uboot-tftp " [--dry-run] [run] [$dkimg] [$S/logs] [stm32mp257f-dk]" --dry-run stm32mp257f-dk run "$dkimg" "$S/logs"'
check "stm32mp257f-dk disarm and uboot-status reach the U-Boot runner" \
    eval 'mp2u_case uboot-mmc " [--dry-run] [disarm]" --dry-run stm32mp257f-dk disarm && mp2u_case uboot-mmc " [--dry-run] [status]" --dry-run stm32mp257f-dk uboot-status'
check "stm32mp257f-dk probe reaches the U-Boot runner as its status read" \
    eval 'mp2u_case uboot-mmc " [--dry-run] [status]" --dry-run stm32mp257f-dk probe "$S/logs"'
check "stm32mp257f-dk BOARD_BOOT=sd-default install still reaches the standalone runner, not the U-Boot one" \
    eval ': > "$MP2U_STUB_LOG"; BOARD_BOOT=sd-default mp2s_case " [--dry-run] [install]" --dry-run stm32mp257f-dk install && [ ! -s "$MP2U_STUB_LOG" ]'
check "stm32mp257f-dk BOARD_BOOT=tryboot: rc 2, no runner run" \
    eval ': > "$MP2U_STUB_LOG"; BOARD_BOOT=tryboot "$B" --dry-run stm32mp257f-dk run "$dkimg" "$S/logs" > "$S/mp2u.out" 2>&1; rc=$?; [ "$rc" = 2 ] && [ ! -s "$MP2U_STUB_LOG" ]'
# uboot-sd, the DK's default backend: run [--expect-watchdog], probe, status,
# install, uninstall and disarm call the env-armed one-shot runner (a stub
# through MP2_ONESHOT_RUNNER) with the arguments forwarded, the board lease
# taken first (the DRY lease line before the stub's line) and the runner's rc
# kept; no other runner runs. BOARD_BOOT=standalone, the old spelling, is
# refused on every board with a pointer to uboot-sd.
cat > "$S/mp2o-stub.sh" <<'STUB'
#!/bin/bash
printf 'ARGV:' >> "$MP2O_STUB_LOG"
printf ' [%s]' "$@" >> "$MP2O_STUB_LOG"
echo >> "$MP2O_STUB_LOG"
echo "stub one-shot runner ran"
exit "${MP2O_STUB_RC:-0}"
STUB
export MP2_ONESHOT_RUNNER=$S/mp2o-stub.sh MP2O_STUB_LOG=$S/mp2o-stub.log
mp2o_case() { # mp2o_case "expected argv line" board.sh-args... (BOARD_BOOT from the caller, unset = the default)
    local want=$1; shift
    : > "$MP2O_STUB_LOG"; : > "$MP2U_STUB_LOG"; : > "$MP2S_STUB_LOG"
    "$B" "$@" > "$S/mp2o.out" 2>&1
    MP2O_RC=$?
    [ "$(cat "$MP2O_STUB_LOG")" = "ARGV:$want" ] && [ ! -s "$MP2U_STUB_LOG" ] && [ ! -s "$MP2S_STUB_LOG" ]
}
# mp2o_lease_first: the run's first line is the DRY lease line, and the stub's
# line comes after it
mp2o_lease_first() {
    head -1 "$S/mp2o.out" | grep -q '^DRY board\$ take .*yakogl-board\.lease' &&
        [ "$(grep -n 'stub one-shot runner ran' "$S/mp2o.out" | cut -d: -f1)" = 2 ]
}
check "uboot-sd (the DK's default): --dry-run run forwards the image, the log directory, the name; the lease line first" \
    eval 'mp2o_case " [--dry-run] [run] [$dkimg] [$S/logs] [nm]" --dry-run stm32mp257f-dk run "$dkimg" "$S/logs" nm && [ "$MP2O_RC" = 0 ] && mp2o_lease_first'
check "uboot-sd: --dry-run run forwards --expect-watchdog; the lease line first" \
    eval 'mp2o_case " [--dry-run] [run] [--expect-watchdog] [$dkimg] [$S/logs]" --dry-run stm32mp257f-dk run --expect-watchdog "$dkimg" "$S/logs" && mp2o_lease_first'
check "uboot-sd: run --expect-watchdog forwards the flag and the runner's rc (0 for watchdog_reset, 4 otherwise), the lease line first" \
    eval 'mp2o_case " [--dry-run] [run] [--expect-watchdog] [$dkimg] [$S/logs] [wd]" --dry-run stm32mp257f-dk run --expect-watchdog "$dkimg" "$S/logs" wd && [ "$MP2O_RC" = 0 ] && mp2o_lease_first &&
          MP2O_STUB_RC=4 mp2o_case " [--dry-run] [run] [--expect-watchdog] [$dkimg] [$S/logs]" --dry-run stm32mp257f-dk run --expect-watchdog "$dkimg" "$S/logs" && [ "$MP2O_RC" = 4 ]'
check "uboot-sd: --dry-run probe, status, install, uninstall, disarm reach the one-shot runner; the lease line first" \
    eval 'mp2o_case " [--dry-run] [probe] [$S/logs]" --dry-run stm32mp257f-dk probe "$S/logs" && mp2o_lease_first &&
          mp2o_case " [--dry-run] [status]" --dry-run stm32mp257f-dk status && mp2o_lease_first &&
          mp2o_case " [--dry-run] [install]" --dry-run stm32mp257f-dk install && mp2o_lease_first &&
          mp2o_case " [--dry-run] [uninstall]" --dry-run stm32mp257f-dk uninstall && mp2o_lease_first &&
          mp2o_case " [--dry-run] [disarm]" --dry-run stm32mp257f-dk disarm && mp2o_lease_first'
check "uboot-sd named: the same route as the default" \
    eval 'BOARD_BOOT=uboot-sd mp2o_case " [--dry-run] [run] [$dkimg] [$S/logs]" --dry-run stm32mp257f-dk run "$dkimg" "$S/logs" && mp2o_lease_first'
check "uboot-sd: the runner's rc is kept (3, 5, 7) and board.sh prints no verdict line of its own" \
    eval 'ok=1; for r in 3 5 7; do
              MP2O_STUB_RC=$r mp2o_case " [--dry-run] [run] [$dkimg] [$S/logs]" --dry-run stm32mp257f-dk run "$dkimg" "$S/logs" || ok=0
              [ "$MP2O_RC" = $r ] && ! grep -q "verdict=" "$S/mp2o.out" || ok=0; done; [ "$ok" = 1 ]'
check "uboot-sd: uboot-status, stage, an unknown verb: rc 2, no runner run, naming uboot-sd and the other runners" \
    eval 'ok=1; for v in uboot-status stage bogus; do
              : > "$MP2O_STUB_LOG"; : > "$MP2U_STUB_LOG"; : > "$MP2S_STUB_LOG"
              "$B" --dry-run stm32mp257f-dk $v x y > "$S/mp2o.out" 2>&1; rc=$?
              [ "$rc" = 2 ] && [ ! -s "$MP2O_STUB_LOG" ] && [ ! -s "$MP2U_STUB_LOG" ] && [ ! -s "$MP2S_STUB_LOG" ] &&
                  grep -q "uboot-sd" "$S/mp2o.out" && grep -q "board-stm32mp2-uboot.sh" "$S/mp2o.out" || ok=0; done; [ "$ok" = 1 ]'
check "uboot-sd: default and nodefault still reach the standalone runner, not the one-shot runner" \
    eval ': > "$MP2O_STUB_LOG"; BOARD_BOOT=uboot-sd mp2s_case " [--dry-run] [nodefault]" --dry-run stm32mp257f-dk nodefault && [ ! -s "$MP2O_STUB_LOG" ] &&
          BOARD_BOOT=uboot-sd mp2s_case " [--dry-run] [default] [$dkimg] [2]" --dry-run stm32mp257f-dk default "$dkimg" 2 && [ ! -s "$MP2O_STUB_LOG" ]'
check "sd-default: run, probe, disarm refused (rc 2), no runner run" \
    eval 'ok=1; for v in run probe disarm; do
              : > "$MP2O_STUB_LOG"; : > "$MP2S_STUB_LOG"
              BOARD_BOOT=sd-default "$B" --dry-run stm32mp257f-dk $v "$dkimg" "$S/logs" > "$S/mp2o.out" 2>&1; rc=$?
              [ "$rc" = 2 ] && [ ! -s "$MP2O_STUB_LOG" ] && [ ! -s "$MP2S_STUB_LOG" ] || ok=0; done; [ "$ok" = 1 ]'
check "uboot-mmc and uboot-tftp: status, install, uninstall refused (rc 2), no runner run" \
    eval 'ok=1; for bt in uboot-mmc uboot-tftp; do for v in status install uninstall; do
              : > "$MP2O_STUB_LOG"; : > "$MP2U_STUB_LOG"; : > "$MP2S_STUB_LOG"
              BOARD_BOOT=$bt "$B" --dry-run stm32mp257f-dk $v > "$S/mp2o.out" 2>&1; rc=$?
              [ "$rc" = 2 ] && [ ! -s "$MP2O_STUB_LOG" ] && [ ! -s "$MP2U_STUB_LOG" ] && [ ! -s "$MP2S_STUB_LOG" ] || ok=0; done; done; [ "$ok" = 1 ]'
check "BOARD_BOOT=standalone is refused (rc 2) on the DK and every other board, pointing to uboot-sd, no runner run" \
    eval 'ok=1; for b in stm32mp257f-dk pi4 pi5 am62p imx8mp x2 nanopc-t6 bogus; do for v in run status; do
              : > "$MP2O_STUB_LOG"; : > "$MP2U_STUB_LOG"; : > "$MP2S_STUB_LOG"
              BOARD_BOOT=standalone "$B" --dry-run $b $v "$dkimg" "$S/logs" > "$S/mp2o.out" 2>&1; rc=$?
              [ "$rc" = 2 ] && [ ! -s "$MP2O_STUB_LOG" ] && [ ! -s "$MP2U_STUB_LOG" ] && [ ! -s "$MP2S_STUB_LOG" ] &&
                  grep -q "BOARD_BOOT=uboot-sd" "$S/mp2o.out" || ok=0; done; done; [ "$ok" = 1 ]'
# tally and diff are host-only reads: tally <rundir> reaches the one-shot
# runner (stub) as 'tally <rundir>', diff <a> <b> reaches the diff tool (stub)
# as --baseline <a> <b>, a directory meaning its results.tsv; no lease line.
cat > "$S/mp2d-stub.py" <<'STUB'
import sys
print("diff stub ran:" + "".join(" [%s]" % a for a in sys.argv[1:]))
sys.exit(1)
STUB
export MP2_DIFF_TOOL=$S/mp2d-stub.py
mkdir -p "$S/mp2td/a" "$S/mp2td/b"
check "uboot-sd: tally <rundir> reaches the one-shot runner as 'tally', rc kept, no lease line" \
    eval 'mp2o_case " [tally] [$S/mp2td/a]" stm32mp257f-dk tally "$S/mp2td/a" && [ "$MP2O_RC" = 0 ] && ! grep -q "lease" "$S/mp2o.out" &&
          MP2O_STUB_RC=3 mp2o_case " [tally] [$S/mp2td/a]" stm32mp257f-dk tally "$S/mp2td/a" && [ "$MP2O_RC" = 3 ]'
check "uboot-sd: diff <a> <b> reaches the diff tool as --baseline <a> <b> (directories: results.tsv), rc kept, no runner run" \
    eval ': > "$MP2O_STUB_LOG"; "$B" stm32mp257f-dk diff "$S/mp2td/a" "$S/x.tsv" > "$S/mp2o.out" 2>&1; rc=$?
          [ "$rc" = 1 ] && grep -qxF "diff stub ran: [--baseline] [$S/mp2td/a/results.tsv] [$S/x.tsv]" "$S/mp2o.out" && [ ! -s "$MP2O_STUB_LOG" ]'
check "uboot-sd: tally and diff with the wrong number of arguments: rc 2, nothing run" \
    eval 'ok=1; : > "$MP2O_STUB_LOG"; "$B" stm32mp257f-dk tally > "$S/mp2o.out" 2>&1; [ $? = 2 ] || ok=0
          "$B" stm32mp257f-dk diff "$S/mp2td/a" > "$S/mp2o.out" 2>&1; [ $? = 2 ] || ok=0; ! grep -q "stub" "$S/mp2o.out" || ok=0; [ ! -s "$MP2O_STUB_LOG" ] && [ "$ok" = 1 ]'
unset MP2_DIFF_TOOL
unset MP2_ONESHOT_RUNNER MP2O_STUB_LOG
unset MP2_RUNNER MP2U_STUB_LOG
unset MP2S_STANDALONE_RUNNER
out=$(env -u BOARD_PERSON_PRESENT "$B" --dry-run stm32mp257f-dk default "$dkimg" forever 2>&1); rc=$?
check "the real runner, --dry-run default <img> forever without BOARD_PERSON_PRESENT: non-zero naming BOARD_PERSON_PRESENT" \
    eval '[ "$rc" != 0 ] && hs "$out" | grep -q BOARD_PERSON_PRESENT'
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
out=$(dry pi4 run "$S/img/pi4.bin" "$S/logs" 2>&1)
check "pi4: /boot/firmware free space read, tryboot.txt written and put back" \
    eval 'hs "$out" | grep -q "df -B1 --output=avail /boot/firmware" && trydry "$out"'
# the Pi's console behind a serial bridge (BOARD_UART=host:port): the bridge
# capture with its 'busy' retry, no stty and no /proc scan of a local device;
# a device path keeps both
out=$(BOARD_UART=bridge:40001 BOARD_HOST=user@host BOARD_HDMI_TIMINGS="1920 1 50 44 50 720 1 10 20 50 0 0 0 60 0 99070000 1" dry pi4 run "$S/img/pi4.bin" "$S/logs" 2>&1)
rc=$?
check "pi4 BOARD_UART=host:port: rc 0, the bridge capture ('busy' retried), console.txt derived from console.ts, no stty, no fd scan" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -qF "am62p_netboot_uart.py capture bridge:40001 <rundir>/console.raw <rundir>/console.ts &   # '"'"'busy'"'"' retried 12 x 10 s" &&
          hs "$out" | grep -q "derive <rundir>/console.txt" && ! hs "$out" | grep -q "stty" && ! hs "$out" | grep -q "/proc/<pid>/fd" &&
          hs "$out" | grep -qF "sudo reboot \"0 tryboot\"" && trydry "$out"'
out=$(BOARD_UART=bridge:40001 dry pi4 probe "$S/logs" 2>&1)
check "pi4 BOARD_UART=host:port probe: rc 0, no fd scan" eval '[ $? = 0 ] && ! hs "$out" | grep -q "/proc/<pid>/fd"'
out=$(BOARD_UART=/dev/ttyACM9 dry pi4 run "$S/img/pi4.bin" "$S/logs" 2>&1)
check "pi4 BOARD_UART=/dev/...: stty and the fd scan as before, no bridge capture" \
    eval 'hs "$out" | grep -qF "stty -F /dev/ttyACM9 115200 cs8 -cstopb -parenb raw -echo" && hs "$out" | grep -q "scan every /proc/<pid>/fd for /dev/ttyACM9" &&
          ! hs "$out" | grep -q "am62p_netboot_uart.py"'
check "pi4 bridge and device runs: nothing written on the host, no stub ran" eval '[ ! -e "$S/logs" ] && untouched'

# the reTerminal (reterminal, alias cm4; docs/notes/reterminal-cm4.md): the
# pi4 tryboot path with its own facts: no stock tryboot.txt (the run's own is
# removed, no backup), no USB disk, the pi4's bounds, its env names, every
# record measured on the reTerminal (CM4), and no host, address or console
# path in its output (scrubbed as the pi5's)
out=$(dry reterminal run "$S/img/reterminal.bin" "$S/logs" 2>&1); rc=$?
check "reterminal run: rc 0, the pi4 tryboot path with the reTerminal's facts (no stock tryboot.txt: the rm -f undo, no backup; the USB-disk check; 420/300 s; tryboot.txt printed; board_measured)" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -qF "UNDO, from Linux (if the run stops before its clean-up): sudo rm -f /boot/firmware/yakogl-reterminal.bin /boot/firmware/tryboot.txt" &&
          ! hs "$out" | grep -q "tryboot.txt.yk-orig /boot/firmware/tryboot.txt &&" && ! hs "$out" | grep -qF "sudo cp -p /boot/firmware/tryboot.txt" &&
          hs "$out" | grep -qF "DRY board\$ lsblk -dnro TRAN 2>/dev/null | grep -cx usb; true" && hs "$out" | grep -q "df -B1 --output=avail /boot/firmware" &&
          hs "$out" | grep -qF "    kernel=yakogl-reterminal.bin" && hs "$out" | grep -qF "    arm_64bit=1" && ! hs "$out" | grep -q "hdmi_timings" &&
          hs "$out" | grep -qF "sudo reboot \"0 tryboot\"" && hs "$out" | grep -q "<= 420 s; then 5 s more" && hs "$out" | grep -q "<= 300 s more" &&
          hs "$out" | grep -qF "meta.txt: board_measured=reTerminal (CM4: Compute Module 4, BCM2711, V3D 4.2)" &&
          hs "$out" | grep -q "^board.sh reterminal: reterminal: measured on the reTerminal (CM4" &&
          hs "$out" | grep -qF "stty -F <BOARD_UART>" && ! hs "$out" | grep -q "RETERMINAL_UART" &&
          hs "$out" | grep -qF "sudo rm -f /boot/firmware/tryboot.txt && sync" && [ ! -e "$S/logs" ] && untouched'
out2=$(dry cm4 run "$S/img/reterminal.bin" "$S/logs" 2>&1); rc=$?
check "cm4 run: rc 0, the reTerminal's run under its other name (board.sh reterminal, the same lines)" \
    eval '[ "$rc" = 0 ] && ! hs "$out2" | grep -q "board.sh cm4" &&
          [ "$(hs "$out2" | sed -E "s/[0-9]{8}-[0-9]{4}/T/g")" = "$(hs "$out" | sed -E "s/[0-9]{8}-[0-9]{4}/T/g")" ]'
out=$(dry reterminal probe "$S/logs" 2>&1); rc=$?
check "reterminal probe: rc 0, the pi4 pre-checks (lsblk, df, leftovers), no image, no reboot" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -qF "lsblk -dnro TRAN" && hs "$out" | grep -q "test ! -e /boot/firmware/yakogl-probe.bin" &&
          hs "$out" | grep -q "test ! -e /boot/firmware/config-linux.txt" && hs "$out" | grep -q "probe: the pre-checks passed" &&
          ! hs "$out" | grep -q "0 tryboot" && untouched'
out=$(dry cm4 status 2>&1); rc=$?
check "cm4 status: rc 0, the pi4's tryboot status read (boot_id, who, /boot/firmware, tryboot.txt)" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -qF "cat /proc/sys/kernel/random/boot_id; who; df -B1 --output=avail /boot/firmware" && untouched'
# its consoles: a bridge, rfc2217, a device and the file, each named <BOARD_UART>
out=$(RETERMINAL_UART=rt-bridge.invalid:40001 RETERMINAL_HOST=tester@rt-fake dry reterminal run "$S/img/reterminal.bin" "$S/logs" 2>&1); rc=$?
check "reterminal RETERMINAL_UART=host:port: rc 0, the bridge probe and capture, no stty, no fd scan; neither the bridge nor the host printed" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -qF "am62p_netboot_uart.py probe <BOARD_UART>" &&
          hs "$out" | grep -qF "am62p_netboot_uart.py capture <BOARD_UART> <rundir>/console.raw <rundir>/console.ts" &&
          ! hs "$out" | grep -q "stty\|/proc/<pid>/fd" && ! hs "$out" | grep -q "rt-bridge\|rt-fake\|tester@\|40001" && untouched'
out=$(BOARD_UART=rfc2217://rt-adapter.invalid:4001 dry cm4 run "$S/img/reterminal.bin" "$S/logs" 2>&1); rc=$?
check "cm4 BOARD_UART=rfc2217://: rc 0, tools/uart_rfc2217.py probe and capture, the address never printed" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -qF "uart_rfc2217.py probe <BOARD_UART>" && hs "$out" | grep -qF "uart_rfc2217.py capture <BOARD_UART>" &&
          ! hs "$out" | grep -q "rt-adapter\|4001" && ! hs "$out" | grep -q stty && untouched'
out=$(RETERMINAL_UART=/dev/ttyFAKE7 dry reterminal run "$S/img/reterminal.bin" "$S/logs" 2>&1); rc=$?
check "reterminal RETERMINAL_UART=/dev/...: rc 0, the fd scan and stty as the pi4's, the device path never printed" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -qF "scan every /proc/<pid>/fd for <BOARD_UART>" && hs "$out" | grep -qF "stty -F <BOARD_UART>" &&
          ! hs "$out" | grep -q "ttyFAKE7" && ! hs "$out" | grep -q "am62p_netboot_uart.py" && untouched'
out=$(BOARD_UART="file:$S/rtcon/feed.console" dry reterminal run "$S/img/reterminal.bin" "$S/logs" 2>&1); rc=$?
check "reterminal BOARD_UART=file:: rc 0, the console file checked and followed, no probe, capture, stty or fd scan, the path never printed" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "test the console file <BOARD_UART>" && hs "$out" | grep -q "follow <BOARD_UART> from its size now" &&
          ! hs "$out" | grep -q "am62p_netboot_uart.py\|uart_rfc2217.py\|stty\|/proc/<pid>/fd" && ! hs "$out" | grep -q "rtcon\|feed.console" && untouched'
out=$(RETERMINAL_CONSOLE_LOG="$S/rtcon/log.console" RETERMINAL_UART=/dev/ttyFAKE7 dry cm4 probe "$S/logs" 2>&1); rc=$?
check "cm4 RETERMINAL_CONSOLE_LOG: the file mode, winning over RETERMINAL_UART (no stty, no fd scan, neither path printed)" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "test the console file <BOARD_UART>" && ! hs "$out" | grep -q "stty\|/proc/<pid>/fd" &&
          ! hs "$out" | grep -q "rtcon\|ttyFAKE7" && untouched'
# the farm's ssh host of the reTerminal is named as the board is ("reterminal"):
# the host is scrubbed, the board's own name stays (rt-bringup's record read
# board=<board-host> in meta.txt before)
out=$(RETERMINAL_HOST=tester@reterminal BOARD_UART="file:$S/rtcon/feed.console" dry reterminal run "$S/img/reterminal.bin" "$S/logs" 2>&1); rc=$?
check "reterminal with the ssh host reterminal: rc 0, board.sh reterminal and board=reterminal kept, the login not printed" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "^board.sh reterminal: reterminal: measured on the reTerminal (CM4" &&
          ! hs "$out" | grep -q "<board-host>" && ! hs "$out" | grep -q "tester@" && untouched'
out=$(RETERMINAL_END_RE='^rt: end' RETERMINAL_HDMI_TIMINGS="1920 1 88 44 148 1080 1 4 5 36 0 0 0 60 0 148500000 3" dry reterminal run "$S/img/reterminal.bin" "$S/logs" 2>&1); rc=$?
check "reterminal RETERMINAL_END_RE and RETERMINAL_HDMI_TIMINGS: the end line waited for, the hdmi lines in tryboot.txt" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -qF "wait for the end line (^rt: end)" && hs "$out" | grep -qF "    hdmi_timings=1920 1 88 44 148 1080 1 4 5 36 0 0 0 60 0 148500000 3"'
out=$(RETERMINAL_HDMI_TIMINGS=1920x1080 dry reterminal run "$S/img/reterminal.bin" "$S/logs" 2>&1); rc=$?
check "reterminal RETERMINAL_HDMI_TIMINGS=1920x1080: rc 3, refused before anything is staged" \
    eval '[ "$rc" = 3 ] && hs "$out" | grep -q "takes 17 integers" && ! hs "$out" | grep -q "tee /boot/firmware/tryboot.txt"'
# no console: refused (rc 3) before any board command and before a run directory
for v in run probe; do
    if [ "$v" = run ]; then set -- "$S/img/reterminal.bin" "$S/logs"; else set -- "$S/logs"; fi
    out=$(RETERMINAL_HOST=tester@rt-fake PATH="$S/stub:$PATH" "$B" cm4 "$v" "$@" 2>&1); rc=$?
    check "reterminal $v without BOARD_UART or a console file: rc 3, names RETERMINAL_UART and RETERMINAL_CONSOLE_LOG, no run directory, no stub ran, the host not printed" \
        eval '[ "$rc" = 3 ] && hs "$out" | grep -q "board.sh reterminal: no console: set BOARD_UART (or RETERMINAL_UART)" && hs "$out" | grep -q RETERMINAL_CONSOLE_LOG &&
              [ ! -e "$S/logs" ] && untouched && ! hs "$out" | grep -q "rt-fake\|tester@"'
done
out=$(dry reterminal default "$S/img/reterminal.bin" 2 2>&1); rc=$?
check "reterminal default with a boot count: rc 2 (the firmware has none), as the pi4's" eval '[ "$rc" = 2 ] && hs "$out" | grep -q "forever. only"'
out=$(BOARD_PERSON_PRESENT=1 dry cm4 default "$S/img/reterminal.bin" forever 2>&1); rc=$?
check "cm4 default forever: rc 0, the eMMC undo (rpiboot) printed, config.txt kept as config-linux.txt, no reboot" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "USB boot mode (rpiboot)" && hs "$out" | grep -q "config-linux.txt" && ! hs "$out" | grep -q "sudo reboot" && untouched'
out=$(dry reterminal nodefault 2>&1); rc=$?
check "reterminal nodefault: rc 0, config-linux.txt put back as config.txt" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -qF "sudo mv /boot/firmware/config-linux.txt /boot/firmware/config.txt"'
out=$(NETBOOT_ROUTE=typed dry am62p run "$S/img/am62p.bin" "$S/logs" 2>&1)
check "am62p typed route: nothing written to the env, the line typed" \
    eval 'hs "$out" | grep -q "am62p_netboot_uart.py typed" && ! hs "$out" | grep -q "fw_setenv -s"'
out=$(dry am62p run "$S/img/am62p-deqp.bin" "$S/logs" 2>&1)
check "am62p dEQP image: the run bound is 600 s watchdog + 60 s + 120 s boot = 780 s" \
    eval 'hs "$out" | grep -q "<= 780 s from the reboot"'
out=$(dry am62p run "$S/img/am62p.bin" "$S/logs" 2>&1)
check "am62p other image: the run bound stays 420 s" eval 'hs "$out" | grep -q "<= 420 s from the reboot"'
out=$(dry am62p run "$S/img/layer.bin" "$S/logs" 2>&1)
check "the board layer's 'board: watchdog armed' marker is accepted" [ $? = 0 ]
# /dev/pvrgpu went with pvrgpu.ko: no AM62P command may look for it (it was the
# run's holder check and the kexec-dev status line); the run must still reach
# the lock, so an early exit cannot pass this
out=$(dry am62p run "$S/img/am62p.bin" "$S/logs" 2>&1; BOARD_BOOT=kexec-dev dry am62p status 2>&1)
check "am62p: no /dev/pvrgpu command in run or kexec-dev status (pvrgpu.ko retired)" \
    eval '! hs "$out" | grep -q "/dev/pvrgpu" && hs "$out" | grep -q "board_lock.sh"'

# uboot-mmc (docs/standalone-boot.md): U-Boot loads the image from the eMMC,
# where Linux staged it; no TFTP server, no network. imx95's uboot-mmc is the
# typed one-shot (its own checks above): here only its default/nodefault (the
# hook route, uboot-tftp, the default backend)
for bm in am62p:0:1:/dev/mmcblk0p1 imx8mp:2:1:/dev/mmcblk2p1 imx95:0:2:/dev/mmcblk0p2; do
    IFS=: read -r board mdev mpart mlinux <<HS
$bm
HS
    # imx8mp stages under /boot/yakogl only; the other boards keep /var/yakogl (/boot is its own mount: U-Boot sees /yakogl);
    # imx95's /var is on its root (Toradex's BSP, no OSTree): U-Boot sees /var/yakogl
    if [ "$board" = imx8mp ]; then sd=/boot/yakogl ubd=/yakogl; elif [ "$board" = imx95 ]; then sd=/var/yakogl ubd=/var/yakogl; else sd=/var/yakogl ubd=/ostree/deploy/torizon/var/yakogl; fi
    if [ "$board" != imx95 ]; then
    out=$(BOARD_BOOT=uboot-mmc dry "$board" run "$S/img/$board.bin" "$S/logs" 2>&1)
    check "$board uboot-mmc run: staged in $sd on $mlinux, read back from the eMMC, no TFTP canary" \
        eval 'hs "$out" | grep -q "findmnt -n -v -o SOURCE,TARGET,FSROOT -T ${sd%/*}" &&
              hs "$out" | grep -q "cat > $sd/once-.*\.bin\.part" && hs "$out" | grep -q "drop_caches.*sha256sum $sd/once-" &&
              hs "$out$(BOARD_BOOT=uboot-mmc dry "$board" install 2>&1)" | grep -q "mmc_where\|mmc $mdev:$mpart\|$mlinux" &&
              ! hs "$out" | grep -q "curl\|canary\|TFTP_ROOT"'
    check "$board uboot-mmc run: armed yako_src=mmc with the file as U-Boot names it, removed after the cycle" \
        eval 'hs "$out" | grep -q "^    yako_src=mmc$" && hs "$out" | grep -q "^    yako_file=$ubd/once-.*\.bin$" &&
              hs "$out" | grep -q "rm -f $sd/once-" && ! hs "$out" | grep -q "yako_server"'
    if [ "$board" = imx8mp ]; then
        out=$(BOARD_BOOT=uboot-mmc dry "$board" run "$S/img/$board.bin" "$S/logs" 2>&1)
        check "imx8mp uboot-mmc run: only /boot/yakogl, never /var/yakogl; leftover refused and the mount read before the mkdir; UNDO lines before each write; the file and the directory removed" \
            eval '! hs "$out" | grep -q "/var/yakogl" && hs "$out" | grep -q "test ! -e /boot/yakogl" &&
                  [ "$(hs "$out" | grep -n "test ! -e /boot/yakogl" | head -1 | cut -d: -f1)" -lt "$(hs "$out" | grep -n "findmnt" | head -1 | cut -d: -f1)" ] &&
                  [ "$(hs "$out" | grep -n "findmnt" | head -1 | cut -d: -f1)" -lt "$(hs "$out" | grep -n "sudo -n mkdir /boot/yakogl" | head -1 | cut -d: -f1)" ] &&
                  [ "$(hs "$out" | grep -n "^UNDO: sudo -n rm -f /boot/yakogl/once-.*rmdir /boot/yakogl" | head -1 | cut -d: -f1)" -lt "$(hs "$out" | grep -n "sudo -n mkdir /boot/yakogl" | head -1 | cut -d: -f1)" ] &&
                  [ "$(hs "$out" | grep -n "^UNDO: .*fw_setenv yako_once" | head -1 | cut -d: -f1)" -lt "$(hs "$out" | grep -n "fw_setenv -s" | head -1 | cut -d: -f1)" ] &&
                  hs "$out" | grep "^UNDO: .*fw_setenv yako_once" | grep -q "yako_src.*yako_file" &&
                  hs "$out" | grep -q "rm -f /boot/yakogl/once-" && hs "$out" | grep -q "rmdir /boot/yakogl"'
        out=$(BOARD_BOOT=uboot-mmc dry imx8mp disarm 2>&1)
        check "imx8mp uboot-mmc disarm: only the runner's once-*.bin and its empty /boot/yakogl are removed" \
            eval 'hs "$out" | grep -q "rm -f /boot/yakogl/once-\*.bin" && hs "$out" | grep -q "rmdir /boot/yakogl" && ! hs "$out" | grep -q "/var/yakogl"'
        check "imx8mp uboot-mmc disarm: an UNDO line for yako_once comes before the fw_setenv; only /boot paths" \
            eval '[ "$(hs "$out" | grep -n "^UNDO: .*fw_setenv yako_once" | head -1 | cut -d: -f1)" -lt "$(hs "$out" | grep -n "^DRY board.*fw_setenv yako_once" | head -1 | cut -d: -f1)" ] &&
                  ! hs "$out" | grep -q "/var/yakogl" && ! hs "$out" | grep -o "/[a-z]*/yakogl" | grep -qv "^/boot/"'
        out=$(BOARD_BOOT=uboot-mmc dry imx8mp install 2>&1)
        check "imx8mp uboot-mmc install: an UNDO line for every variable it writes (bootcmd included) comes before the fw_setenv; nothing staged outside /boot" \
            eval '[ "$(hs "$out" | grep -n "^UNDO: .*fw_setenv bootcmd" | head -1 | cut -d: -f1)" -lt "$(hs "$out" | grep -n "^DRY board.*fw_setenv -s" | head -1 | cut -d: -f1)" ] &&
                  hs "$out" | grep "^UNDO: " | grep -q "fw_setenv yako_bootcmd_prev" && hs "$out" | grep "^UNDO: " | grep -q "fw_setenv yako_hook" &&
                  ! hs "$out" | grep -q "/var/yakogl" && ! hs "$out" | grep -qE "cat > |rm -f /"'
        out=$(BOARD_BOOT=uboot-mmc dry imx8mp uninstall 2>&1)
        check "imx8mp uboot-mmc uninstall: an UNDO line restoring bootcmd and the yako_* variables comes before the fw_setenv; nothing staged outside /boot" \
            eval '[ "$(hs "$out" | grep -n "^UNDO: .*fw_setenv bootcmd" | head -1 | cut -d: -f1)" -lt "$(hs "$out" | grep -n "^DRY board.*fw_setenv -s" | head -1 | cut -d: -f1)" ] &&
                  hs "$out" | grep "^UNDO: " | grep -q "fw_setenv yako_once" && hs "$out" | grep "^UNDO: " | grep -q "fw_setenv yako_default_left" &&
                  ! hs "$out" | grep -q "/var/yakogl" && ! hs "$out" | grep -qE "cat > |rm -f /"'
    fi
    out=$(BOARD_BOOT=uboot-mmc dry "$board" install 2>&1)
    check "$board install: yako_mmc loads with ext4load from mmc $mdev:$mpart; the hook runs yako_\${yako_src}, then the default" \
        eval 'hs "$out" | grep -qF "yako_mmc=if ext4load mmc $mdev:$mpart \${yako_addr} \${yako_file}; then" &&
              hs "$out" | grep -qF "run yako_\${yako_src};" && hs "$out" | grep -qF "if test -n \"\${yako_default}\"; then run yako_dflt; fi" &&
              hs "$out" | grep -qF "setexpr yako_default_left \${yako_default_left} - 1; if saveenv; then"'
    out=$(BOARD_BOOT=uboot-mmc dry "$board" probe "$S/logs" 2>&1)
    check "$board uboot-mmc probe: a real cycle, armed, nothing staged" \
        eval 'hs "$out" | grep -q "systemctl reboot" && hs "$out" | grep -q "^    yako_once=probe-" && ! hs "$out" | grep -q "cat > $sd"'
    fi
    out=$(dry "$board" default "$S/img/$board.bin" 2>&1)
    rc=$?
    check "$board default without a boot count: usage, rc 2" eval '[ "$rc" = 2 ] && ! hs "$out" | grep -q "^DRY board"'
    out=$(dry "$board" default "$S/img/$board.bin" forever 2>&1)
    rc=$?
    check "$board default forever without BOARD_PERSON_PRESENT=1: rc 3, nothing done, a count offered" \
        eval '[ "$rc" = 3 ] && hs "$out" | grep -q "BOARD_PERSON_PRESENT=1" && hs "$out" | grep -q "give a boot count" && ! hs "$out" | grep -q "^DRY board"'
    out=$(dry "$board" default "$S/img/$board.bin" 2 2>&1)
    rc=$?
    check "$board default 2 (no person needed): rc 0, the undo printed before any board command, staged and read back, yako_default and yako_default_left=2 in one write, no reboot" \
        eval '[ "$rc" = 0 ] && [ "$(hs "$out" | grep -n "UNDO" | head -1 | cut -d: -f1)" -lt "$(hs "$out" | grep -n "^DRY board" | head -1 | cut -d: -f1)" ] &&
              hs "$out" | grep -q "UNDO, without Linux: none needed: after 2 boots" &&
              hs "$out" | grep -q "cat > /var/yakogl/default.bin.part" && hs "$out" | grep -q "sha256sum /var/yakogl/default.bin" &&
              hs "$out" | grep -A2 "fw_setenv -s" | grep -q "^    yako_default=$([ "$board" = imx95 ] && echo /var/yakogl || echo /ostree/deploy/torizon/var/yakogl)/default.bin$" &&
              hs "$out" | grep -A3 "fw_setenv -s" | grep -q "^    yako_default_left=2$" &&
              hs "$out" | grep -q "fw_printenv -n yako_default_left" && ! hs "$out" | grep -q "systemctl reboot"'
    out=$(BOARD_PERSON_PRESENT=1 dry "$board" default "$S/img/$board.bin" forever 2>&1)
    rc=$?
    check "$board default forever with a person: rc 0, the count cleared, the U-Boot prompt undo printed" \
        eval '[ "$rc" = 0 ] && hs "$out" | grep -q "^    yako_default_left=$" && hs "$out" | grep -q "UNDO, without Linux (a person at the U-Boot prompt.*setenv yako_default; saveenv; boot"'
    out=$(dry "$board" default "$S/img/$board.bin" 10 2>&1)
    rc=$?
    check "$board default 10: rc 2 (1-9: U-Boot's setexpr counts in hex, test -gt in decimal)" eval '[ "$rc" = 2 ]'
    out=$(dry "$board" nodefault 2>&1)
    rc=$?
    check "$board nodefault: yako_default and its count removed in one write and read back, default.bin removed" \
        eval '[ "$rc" = 0 ] && hs "$out" | grep -q "^    yako_default=$" && hs "$out" | grep -q "^    yako_default_left=$" && hs "$out" | grep -q "rm -f /var/yakogl/default.bin"'
    if [ "$board" != imx95 ]; then
        out=$(BOARD_BOOT=uboot-mmc dry "$board" run "$S/img/$board.bin" "$S/logs" 2>&1; BOARD_BOOT=uboot-tftp dry "$board" run "$S/img/$board.bin" "$S/logs" 2>&1)
        check "$board run (both U-Boot backends) checks that no default is set" \
            eval '[ "$(hs "$out" | grep -c "yako_once and yako_default must be absent")" = 2 ]'
    else
        out=$(BOARD_BOOT=uboot-tftp dry "$board" run "$S/img/$board.bin" "$S/logs" 2>&1)
        check "imx95 uboot-tftp run checks that no default is set (the typed uboot-mmc route reads no env)" \
            eval '[ "$(hs "$out" | grep -c "yako_once and yako_default must be absent")" = 1 ]'
    fi
done
# a real uboot-mmc user sets no NETBOOT_* at all (the dry run fills them in
# only for uboot-tftp): every verb of the backend must run under set -u
# without them (2026-10-04: the AM62P probe died on NETBOOT_SERVER)
for board in am62p imx8mp; do
    out=$(for v in "probe $S/logs" "run $S/img/$board.bin $S/logs" status install uninstall disarm nodefault "default $S/img/$board.bin 2"; do
        # shellcheck disable=SC2086  # the verb and its arguments
        env -u NETBOOT_SERVER -u NETBOOT_TFTP_ROOT -u NETBOOT_TFTP_LOG -u NETBOOT_ROUTE BOARD_BOOT=uboot-mmc \
            PATH="$S/stub:$PATH" "$B" --dry-run "$board" $v > "$S/mmc-noenv.out" 2>&1
        echo "rc=$? $v"
        grep -E "unbound variable|NETBOOT" "$S/mmc-noenv.out"
    done)
    check "$board uboot-mmc, every verb with no NETBOOT_* set: rc 0 each, no unbound variable, no NETBOOT name printed" \
        eval '[ "$(hs "$out" | grep -c "^rc=0 ")" = 8 ] && ! hs "$out" | grep -q "unbound variable\|NETBOOT"'
done
# imx95's typed route: probe, run and status rc 0, the five refused verbs rc 2, none unbound
out=$(for v in "probe $S/logs" "run $S/img/imx95.bin $S/logs" status install uninstall disarm nodefault "default $S/img/imx95.bin 2"; do
    # shellcheck disable=SC2086  # the verb and its arguments
    env -u NETBOOT_SERVER -u NETBOOT_TFTP_ROOT -u NETBOOT_TFTP_LOG -u NETBOOT_ROUTE BOARD_BOOT=uboot-mmc \
        PATH="$S/stub:$PATH" "$B" --dry-run imx95 $v > "$S/mmc-noenv.out" 2>&1
    echo "rc=$? $v"
    grep -E "unbound variable|NETBOOT" "$S/mmc-noenv.out"
done)
check "imx95 uboot-mmc, every verb with no NETBOOT_* set: probe, run, status rc 0, the other five rc 2, no unbound variable, no NETBOOT name" \
    eval '[ "$(hs "$out" | grep -c "^rc=0 ")" = 3 ] && [ "$(hs "$out" | grep -c "^rc=2 ")" = 5 ] && ! hs "$out" | grep -q "unbound variable\|NETBOOT"'
out=$(NETBOOT_ROUTE=typed BOARD_BOOT=uboot-mmc dry am62p run "$S/img/am62p.bin" "$S/logs" 2>&1)
rc=$?
check "am62p uboot-mmc refuses the typed route (rc 2)" eval '[ "$rc" = 2 ] && hs "$out" | grep -q "typed is a TFTP route"'
# BOARD_HDMI_TIMINGS is written into tryboot.txt as it is; a value the firmware
# cannot read left the board at the firmware for 15 h (#905). 17 integers, or rc 3
# before any board command.
out=$(BOARD_HDMI_TIMINGS=1920x720 dry pi4 run "$S/img/pi4.bin" "$S/logs" 2>&1)
rc=$?
check "pi4 run BOARD_HDMI_TIMINGS=1920x720: rc 3, names the 17 integers and #905, no tryboot.txt written, no reboot" \
    eval '[ "$rc" = 3 ] && hs "$out" | grep -q "17 integers" && hs "$out" | grep -q "#905" &&
          ! hs "$out" | grep -q "tee /boot/firmware/tryboot.txt" && ! hs "$out" | grep -q "reboot"'
out=$(BOARD_HDMI_TIMINGS="1920 1 50 44 50 720 1 10 20 50 0 0 0 60 0 99070000" dry pi4 run "$S/img/pi4.bin" "$S/logs" 2>&1)
rc=$?
check "pi4 run BOARD_HDMI_TIMINGS with 16 fields: rc 3, nothing staged" \
    eval '[ "$rc" = 3 ] && hs "$out" | grep -q "17 integers" && ! hs "$out" | grep -q "tee /boot/firmware"'
out=$(BOARD_PERSON_PRESENT=1 BOARD_HDMI_TIMINGS=1920x720 dry pi4 default "$S/img/pi4.bin" forever 2>&1)
rc=$?
check "pi4 default forever BOARD_HDMI_TIMINGS=1920x720: rc 3, config.txt not written" \
    eval '[ "$rc" = 3 ] && hs "$out" | grep -q "17 integers" && ! hs "$out" | grep -q "tee /boot/firmware/config.txt"'
out=$(BOARD_HDMI_TIMINGS="1920 1 50 44 50 720 1 10 20 50 0 0 0 60 0 99070000 1" dry pi4 run "$S/img/pi4.bin" "$S/logs" 2>&1)
rc=$?
check "pi4 run with the lab's 17-field BOARD_HDMI_TIMINGS: rc 0, tryboot.txt written and put back (its lines: the pi4_config check below)" \
    eval '[ "$rc" = 0 ] && trydry "$out"'
out=$(dry pi4 default "$S/img/pi4.bin" 2 2>&1)
rc=$?
check "pi4 default with a boot count: rc 2 (the firmware has none)" eval '[ "$rc" = 2 ] && hs "$out" | grep -q "forever. only"'
out=$(dry pi4 default "$S/img/pi4.bin" forever 2>&1)
rc=$?
check "pi4 default forever without BOARD_PERSON_PRESENT=1: rc 3" eval '[ "$rc" = 3 ] && hs "$out" | grep -q BOARD_PERSON_PRESENT'
out=$(BOARD_PERSON_PRESENT=1 BOARD_HDMI_TIMINGS="1920 1 50 44 50 720 1 10 20 50 0 0 0 60 0 99070000 1" dry pi4 default "$S/img/pi4.bin" forever 2>&1)
rc=$?
check "pi4 default forever: rc 0, the SD-card undo printed first, config.txt kept as config-linux.txt, config.txt names yakogl-default.bin, no reboot" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "UNDO, without Linux (a person): the SD card" &&
          hs "$out" | grep -q "cp /boot/firmware/config.txt /boot/firmware/config-linux.txt" &&
          hs "$out" | grep -q "sha256sum /boot/firmware/yakogl-default.bin" && hs "$out" | grep -q "tee /boot/firmware/config.txt" &&
          ! hs "$out" | grep -q "0 tryboot"'
# the default's config.txt and a tryboot's tryboot.txt are the same lines (pi4_config), past the comment
BO=1 # the checks from here load board.sh functions: bash only
evalb "$(sed -n '/^pi4_config() {/,/^}/p' "$B")"
evalb "$(sed -n '/^rpi_boot_config() {/,/^}/p' "$HERE/rpi5/boot-config.sh")"
BOARD=pi4
BOARD_HDMI_TIMINGS="1920 1 50 44 50 720 1 10 20 50 0 0 0 60 0 99070000 1"
check "pi4_config: [all], the kernel, arm_64bit, the UART, and the panel's hdmi lines when set" \
    eval '[ "$(pi4_config k.bin | tr "\n" "|")" = "[all]|kernel=k.bin|arm_64bit=1|enable_uart=1|uart_2ndstage=1|hdmi_group=2|hdmi_mode=87|hdmi_timings=1920 1 50 44 50 720 1 10 20 50 0 0 0 60 0 99070000 1|" ]'
out=$(dry pi4 nodefault 2>&1)
rc=$?
check "pi4 nodefault: config-linux.txt put back as config.txt, the image removed" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "mv /boot/firmware/config-linux.txt /boot/firmware/config.txt"'
out=$(dry pi4 run "$S/img/pi4.bin" "$S/logs" 2>&1)
check "pi4 tryboot run refuses when a default is set (config-linux.txt)" grep -q "test ! -e /boot/firmware/config-linux.txt" <<HS
$out
HS

# pi5 (BCM2712): the pi4's tryboot sequence, the three differences of
# docs/notes/pre-study-rpi5.md section 4, the supply record, the longer bounds
out=$(BOARD_UART=/dev/ttyACM9 BOARD_HDMI_TIMINGS="1920 1 50 44 50 720 1 10 20 50 0 0 0 60 0 99070000 1" dry pi5 run "$S/img/pi5.bin" "$S/logs" 2>&1)
rc=$?
check "pi5 run: rc 0, tryboot.txt written and put back, the reboot is '0 tryboot', a default set refuses, config.txt not written" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -qF "sudo reboot \"0 tryboot\"" && trydry "$out" &&
          hs "$out" | grep -q "test ! -e /boot/firmware/config-linux.txt" && ! hs "$out" | grep -q "tee /boot/firmware/config.txt" &&
          hs "$out" | grep -qF "test -e /boot/firmware/tryboot.txt && echo 1 || echo 0"'
check "pi5 run: the console is only read (stty and the fd scan, no write to the device), printed as <BOARD_UART>" \
    eval 'hs "$out" | grep -qF "stty -F <BOARD_UART> 115200 cs8 -cstopb -parenb raw -echo" && hs "$out" | grep -q "scan every /proc/<pid>/fd for <BOARD_UART>" &&
          ! hs "$out" | grep -q "> <BOARD_UART>" && ! hs "$out" | grep -q "ttyACM9"'
check "pi5 run: get_throttled read before staging and after the board is back" \
    eval '[ "$(hs "$out" | grep -c "vcgencmd get_throttled")" = 2 ] &&
          [ "$(hs "$out" | grep -n "vcgencmd get_throttled" | head -1 | cut -d: -f1)" -lt "$(hs "$out" | grep -n "install -m 0755" | cut -d: -f1)" ]'
check "pi5 run: waits <= 420 s for the end, then 420 s more for Linux (a reboot is ~150 s to ssh)" \
    eval 'hs "$out" | grep -q "<= 420 s; then 5 s more" && hs "$out" | grep -q "(<= 420 s more)"'
out=$(dry pi5 run "$S/img/pi5-glmark2.bin" "$S/logs" 2>&1)
check "pi5 run of a glmark2 image: waits <= 720 s for the end, then 480 s more" \
    eval 'hs "$out" | grep -q "<= 720 s; then 5 s more" && hs "$out" | grep -q "(<= 480 s more)"'
check "pi5 run of a glmark2 image: the end regex has the score line and the gl_test end; an ordinary image's has no glmark2" \
    eval 'hs "$out" | grep -q "glmark2: score \[0-9\]+: )" && hs "$out" | grep -q "v3d_gl_test RECORD end" && ! dry pi5 run "$S/img/pi5.bin" "$S/logs" 2>&1 | grep -q "glmark2: score"'
# the load window: 288 MiB from 0x200000 (the glmark2 and dEQP tree images)
out=$(dry pi5 run "$S/img/pi5-288.bin" "$S/logs" 2>&1); rc=$?
check "pi5 run of a 288 MiB glmark2 image: rc 0 (it fits the load window)" eval '[ "$rc" = 0 ] && ! hs "$out" | grep -q "does not fit"'
out=$(dry pi5 run "$S/img/pi5-deqp-288.bin" "$S/logs" 2>&1); rc=$?
check "pi5 run of a 288 MiB dEQP image: rc 0, the end regex has the dEQP summary and build ends" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "deqp: summary: |v3d_deqp: build \[^ \]+ (DONE|INCOMPLETE|STOPPED)"'
out=$(dry pi5 run "$S/img/pi5-289.bin" "$S/logs" 2>&1); rc=$?
check "pi5 run of a 289 MiB image: refused (does not fit the 288 MiB window)" eval '[ "$rc" != 0 ] && hs "$out" | grep -q "does not fit"'
out=$(RUN_BOUND=500 RETURN_BOUND=600 dry pi5 run "$S/img/pi5.bin" "$S/logs" 2>&1)
check "pi5 run: RUN_BOUND and RETURN_BOUND override the defaults" eval 'hs "$out" | grep -q "<= 500 s; then" && hs "$out" | grep -q "(<= 600 s more)"'
out=$(BOARD_HDMI_TIMINGS=1920x720 dry pi5 run "$S/img/pi5.bin" "$S/logs" 2>&1)
rc=$?
check "pi5 run: BOARD_HDMI_TIMINGS is not read (no refusal, rc 0)" eval '[ "$rc" = 0 ]'
# (the dry run's own default is a device, so a bridge in PI5_UART shows it was read)
out=$(PI5_UART=bridge.invalid:1 dry pi5 run "$S/img/pi5.bin" "$S/logs" 2>&1)
rc=$?
check "pi5 run: PI5_UART is read as BOARD_UART" eval '[ "$rc" = 0 ] && hs "$out" | grep -q "am62p_netboot_uart.py probe <BOARD_UART>"'
out=$(BOARD_UART=bridge:40001 dry pi5 probe "$S/logs" 2>&1)
rc=$?
check "pi5 probe on a bridge BOARD_UART: rc 0, no fd scan" eval '[ "$rc" = 0 ] && ! hs "$out" | grep -q "/proc/<pid>/fd"'
out=$(BOARD_BOOT=kexec-dev dry pi5 status 2>&1)
rc=$?
check "pi5 has no kexec-dev: rc 2" [ "$rc" = 2 ]
out=$(dry pi5 run "$S/img/nomarker.bin" "$S/logs" 2>&1)
rc=$?
check "pi5 run of an image without the watchdog marker: rc 3, REFUSED" eval '[ "$rc" = 3 ] && hs "$out" | grep -q REFUSED'
out=$(dry pi5 default "$S/img/pi5.bin" 2 2>&1)
rc=$?
check "pi5 default with a boot count: rc 2 (the firmware has none)" eval '[ "$rc" = 2 ] && hs "$out" | grep -q "pi5: the firmware has no boot count"'
out=$(dry pi5 default "$S/img/pi5.bin" forever 2>&1)
rc=$?
check "pi5 default forever without BOARD_PERSON_PRESENT=1: rc 3" eval '[ "$rc" = 3 ] && hs "$out" | grep -q BOARD_PERSON_PRESENT'
out=$(BOARD_PERSON_PRESENT=1 dry pi5 default "$S/img/pi5.bin" forever 2>&1)
check "pi5 default forever: rc 0, config.txt kept as config-linux.txt and names yakogl-default.bin, no reboot" \
    eval '[ $? = 0 ] && hs "$out" | grep -q "cp /boot/firmware/config.txt /boot/firmware/config-linux.txt" && hs "$out" | grep -q "tee /boot/firmware/config.txt" &&
          ! hs "$out" | grep -q "0 tryboot"'
out=$(dry pi5 nodefault 2>&1)
rc=$?
check "pi5 nodefault: config-linux.txt put back as config.txt" eval '[ "$rc" = 0 ] && hs "$out" | grep -q "mv /boot/firmware/config-linux.txt /boot/firmware/config.txt"'
BOARD=pi5
check "pi5_config: [all], kernel= the staged file, no arm_64bit, the UART lines, no hdmi lines (BOARD_HDMI_TIMINGS unset for pi5)" \
    eval '[ "$(BOARD_HDMI_TIMINGS= pi4_config k.bin | tr "\n" "|")" = "[all]|kernel=k.bin|enable_uart=1|uart_2ndstage=1|" ]'
# the undo (board.sh's own pi4_undo, read from its source, b a stub that prints
# the command): a pi5 card with no tryboot.txt before the run gets none after it
evalb "$(sed -n '/^pi4_undo() {/,/^}/p' "$B")"
b() { echo "b: $*"; }
evalb "$(sed -n '/^TRY_BAK=/p' "$B")"
note() { echo "note: $*"; }
out=$(STAGED=s.bin TRY_HAD=0 pi4_undo)
check "pi5 undo, no tryboot.txt before: image removed, tryboot.txt removed, nothing written" \
    eval 'hs "$out" | grep -qF "b: sudo rm -f /boot/firmware/s.bin" && hs "$out" | grep -qxF "b: sudo rm -f /boot/firmware/tryboot.txt && sync" && ! hs "$out" | grep -q "tee\|cp "'
out=$(STAGED=s.bin TRY_HAD=1 pi4_undo)
check "pi5 undo, a tryboot.txt before: the backup copied back (cp -p), compared (cmp), then removed; tryboot.txt not removed, no tee" \
    eval 'hs "$out" | grep -qF "b: sudo cp -p /boot/firmware/tryboot.txt.yk-orig /boot/firmware/tryboot.txt && sync && sudo cmp -s /boot/firmware/tryboot.txt.yk-orig /boot/firmware/tryboot.txt && sudo rm -f /boot/firmware/tryboot.txt.yk-orig && sync" &&
          ! hs "$out" | grep -qF "rm -f /boot/firmware/tryboot.txt &&" && ! hs "$out" | grep -q tee'
BOARD=pi4
out=$(STAGED=s.bin TRY_HAD=0 pi4_undo)
check "pi4 undo, no tryboot.txt before: the run's tryboot.txt removed, no put-back" \
    eval 'hs "$out" | grep -qxF "b: sudo rm -f /boot/firmware/tryboot.txt && sync" && ! hs "$out" | grep -q "cp "'
check "board.sh: no tryboot.txt goes back through a here-string or a captured PREV" \
    eval '! grep -qF "<<<\"\$PREV\"" "$B" && ! grep -q "bget PREV" "$B"'
unset -f b

# the stock tryboot.txt comes back byte for byte: board.sh's own tryboot helpers
# (pi4_prechecks, pi4_try_backup, pi4_undo, pi4_try_check, bget; read from its
# source) against a fake board, a b that runs the command here with
# /boot/firmware a directory of this test and sudo dropped, its output naming
# /boot/firmware again
evalb "$(sed -n '/^TRY_DRY_SHA=/p' "$B")"
for f in bget pi4_prechecks pi4_try_backup pi4_try_check; do evalb "$(sed -n "/^$f() {/,/^}/p" "$B")"; done
FW="$S/fw/boot-firmware"
b() {
    local c=$*
    c=$(printf '%s' "$c" | sed -e "s|/boot/firmware|$FW|g" -e 's|sudo ||g'; echo x)
    c=${c%x}
    bash -c "$c" 2>&1 | sed "s|$FW|/boot/firmware|g"
}
die() { echo "die: $1"; exit 3; }
meta() { :; }
pi4_timings_check() { :; }
pi4_uart_free() { :; }
uart_is_file() { return 1; }
DRY=0
IMG_SIZE=1
# fwcase BOARD STOCK (printf %b): the stock tryboot.txt backed up, the run's
# own written over it with an image staged, the undo, the read-back check;
# then the file equals the stock one byte for byte, no backup or image left
fwcase() {
    rm -rf "$S/fw"
    mkdir -p "$FW"
    printf '%b' "$2" > "$FW/tryboot.txt"
    cp -p "$FW/tryboot.txt" "$S/fw/stock"
    (
        BOARD=$1 TRY_HAD=1 STAGED=s.bin
        pi4_prechecks > /dev/null || exit 4
        pi4_try_backup > /dev/null || exit 5
        printf '# tools/board.sh: run\n[all]\nkernel=s.bin\n' > "$FW/tryboot.txt"
        : > "$FW/s.bin"
        pi4_undo > /dev/null || exit 6
        pi4_try_check || exit 7
    ) && cmp -s "$S/fw/stock" "$FW/tryboot.txt" && [ ! -e "$FW/tryboot.txt.yk-orig" ] && [ ! -e "$FW/s.bin" ]
}
# (the old capture and here-string changed both of the first two files)
check "fake board: the old \$(cat) and <<< put-back would change a file without a final newline and one with two" \
    eval '( for t in "[all]\nkernel=k.bin" "[all]\nkernel=k.bin\n\n"; do
                printf "%b" "$t" > "$S/fwold"; p=$(cat "$S/fwold"); hs "$p" | cat > "$S/fwnew"; ! cmp -s "$S/fwold" "$S/fwnew" || exit 1; done )'
check "pi5 tryboot.txt without a final newline: restored byte-identical, no backup or image left" fwcase pi5 '[all]\nkernel=k.bin'
check "pi5 tryboot.txt with two final newlines: restored byte-identical, no backup or image left" fwcase pi5 '[all]\nkernel=k.bin\n\n'
check "pi5 tryboot.txt with one final newline: restored byte-identical, no backup or image left" fwcase pi5 '[all]\nkernel=k.bin\n'
check "pi4 tryboot.txt without a final newline: restored byte-identical, no backup or image left" fwcase pi4 '# stock\n[all]\ntryboot_a_b=1'
check "pi4 tryboot.txt with one final newline and a CR: restored byte-identical, no backup or image left" fwcase pi4 '[all]\r\nkernel=k.bin\n'
# a file not the stock one after the undo: the read-back check says so
rm -rf "$S/fw"; mkdir -p "$FW"; printf '[all]' > "$FW/tryboot.txt"
out=$(BOARD=pi5 TRY_HAD=1 STAGED=s.bin; pi4_try_backup > /dev/null; pi4_undo > /dev/null; printf '[all]\n' > "$FW/tryboot.txt"; pi4_try_check; echo "rc=$?")
check "a tryboot.txt that differs from the stock one by a newline after the undo: pi4_try_check fails" eval '[ "$out" = "rc=1" ]'
# a leftover backup of an earlier run refuses the start, and is left as it was
rm -rf "$S/fw"; mkdir -p "$FW"; printf 'ours\n' > "$FW/tryboot.txt"; printf 'stock' > "$FW/tryboot.txt.yk-orig"
out=$(BOARD=pi5 STAGED=s.bin; pi4_prechecks 2>&1); rc=$?
check "a leftover tryboot.txt.yk-orig refuses the start: rc 3, named, both files untouched" \
    eval '[ "$rc" = 3 ] && hs "$out" | grep -qF "die: /boot/firmware/tryboot.txt.yk-orig exists" &&
          [ "$(cat "$FW/tryboot.txt.yk-orig")" = stock ] && [ "$(cat "$FW/tryboot.txt")" = ours ]'
# TRY_HAD=0 (a pi5 card without tryboot.txt): no backup, the run's file removed
rm -rf "$S/fw"; mkdir -p "$FW"
out=$(BOARD=pi5 TRY_HAD=0 STAGED=s.bin
      pi4_try_backup; ls "$FW"; printf '[all]\n' > "$FW/tryboot.txt"; : > "$FW/s.bin"; pi4_undo; pi4_try_check; echo "rc=$?")
check "pi5 TRY_HAD=0: the undo printed, no backup made, the run's tryboot.txt removed, the check passes, the directory empty" \
    eval 'hs "$out" | grep -q "^note: UNDO, from Linux .*sudo rm -f /boot/firmware/s.bin /boot/firmware/tryboot.txt$" &&
          ! hs "$out" | grep -q "yk-orig" && [ "$(hs "$out" | tail -1)" = "rc=0" ] && [ -z "$(ls -A "$FW")" ]'
# a pi4 card without tryboot.txt (pi4-gm5): as the pi5, no backup, the run's file removed
rm -rf "$S/fw"; mkdir -p "$FW"
out=$(BOARD=pi4 TRY_HAD=0 STAGED=s.bin
      pi4_try_backup; ls "$FW"; printf '[all]\n' > "$FW/tryboot.txt"; : > "$FW/s.bin"; pi4_undo; pi4_try_check; echo "rc=$?")
check "pi4 TRY_HAD=0: the rm -f undo printed, no backup made, the run's tryboot.txt removed, the check passes, the directory empty" \
    eval 'hs "$out" | grep -q "^note: UNDO, from Linux .*sudo rm -f /boot/firmware/s.bin /boot/firmware/tryboot.txt$" &&
          ! hs "$out" | grep -q "yk-orig" && [ "$(hs "$out" | tail -1)" = "rc=0" ] && [ -z "$(ls -A "$FW")" ]'
unset -f b die meta note bget pi4_prechecks pi4_try_backup pi4_try_check pi4_undo pi4_timings_check pi4_uart_free uart_is_file fwcase
unset DRY IMG_SIZE

# pi5 with a fake board (pi5-fake): the dry run prints the tryboot.txt it would
# write, and nothing the pi5 prints names its host, an address or the UART
# (CLAUDE.md: they live in the environment only); the pi4 prints as before
mkdir -p "$S/img/rpi5_dtb/zephyr"
cp "$S/img/pi5.bin" "$S/img/rpi5_dtb/zephyr/zephyr.bin"
out=$(BOARD_HOST=tester@pi5-fake.example BOARD_UART=/dev/ttyFAKE5 dry pi5 run "$S/img/rpi5_dtb/zephyr/zephyr.bin" "$S/logs" 2>&1)
rc=$?
# the lines between the tee into tryboot.txt and the next DRY line
tb=$(hs "$out" | awk '/tee \/boot\/firmware\/tryboot.txt/ { on = 1; next } /^DRY / { on = 0 } on' | tr '\n' '|')
want='    # tools/board.sh: zephyr, one-shot boot (reboot "0 tryboot"); config.txt stays the Linux default|    [all]|    kernel=yakogl-zephyr.bin|    enable_uart=1|    uart_2ndstage=1|'
check "pi5-fake dry run of rpi5_dtb's zephyr.bin: rc 0, tryboot.txt printed after its write: the comment, [all], kernel=yakogl-zephyr.bin, the UART lines" \
    eval '[ "$rc" = 0 ] && [ "$tb" = "$want" ]'
check "pi5-fake dry run, BOARD_UART a device: no host name, user or UART path in the output" \
    eval '! hs "$out" | grep -q "pi5-fake\|tester@\|ttyFAKE5" && hs "$out" | grep -q "stty -F <BOARD_UART> "'
out=$(BOARD_HOST=tester@pi5-fake.example BOARD_UART=pi5-bridge.example:40005 dry pi5 run "$S/img/rpi5_dtb/zephyr/zephyr.bin" "$S/logs" 2>&1)
rc=$?
check "pi5-fake dry run, BOARD_UART a bridge: rc 0, the probe and the capture of <BOARD_UART>, no host or port" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "am62p_netboot_uart.py probe <BOARD_UART> " && hs "$out" | grep -q "am62p_netboot_uart.py capture <BOARD_UART> " &&
          ! hs "$out" | grep -q "pi5-fake\|pi5-bridge\|40005\|tester@"'
out=$(BOARD_HOST=tester@pi5-fake.example BOARD_UART=/dev/ttyFAKE5 dry pi4 run "$S/img/pi4.bin" "$S/logs" 2>&1)
check "pi4 with the same environment: the UART path printed as before, no tryboot.txt lines printed" \
    eval 'hs "$out" | grep -qF "stty -F /dev/ttyFAKE5 115200" && hs "$out" | grep -q "scan every /proc/<pid>/fd for /dev/ttyFAKE5" && ! hs "$out" | grep -q "^    kernel="'
check "pi5-fake dry runs: nothing written on the host, no stub ran" eval '[ ! -e "$S/logs" ] && untouched'
# not a dry run: an ssh that fails as a real one does, naming the host and its
# address; the pi5's refusal names neither, the pi4's is as it was
mkdir -p "$S/stub-fail"
printf '#!/bin/sh\necho "ssh: connect to host pi5-fake.example (100.64.7.9) port 22: Connection refused" >&2\nexit 255\n' > "$S/stub-fail/ssh"
chmod +x "$S/stub-fail/ssh"
for board in pi5 pi4; do
    LOCK="$S/fake-$board.lock" LOCK_WAIT=0 BOARD_HOST=tester@pi5-fake.example BOARD_UART=/dev/ttyFAKE5 PATH="$S/stub-fail:$PATH" \
        "$B" "$board" probe "$S/logs-fake-$board" > "$S/fake-$board.out" 2>&1
    echo "rc=$?" >> "$S/fake-$board.out"
done
check "pi5-fake, ssh refused: rc 3, ssh's own error printed with <board-host> and <address>, neither value anywhere" \
    eval 'grep -q "^rc=3$" "$S/fake-pi5.out" && grep -qF "connect to host <board-host> (<address>) port 22" "$S/fake-pi5.out" &&
          ! grep -q "pi5-fake\|100\.64\.7\.9\|tester@" "$S/fake-pi5.out"'
check "pi4, ssh refused: rc 3, ssh's error as it was (pi4 output unchanged)" \
    eval 'grep -q "^rc=3$" "$S/fake-pi4.out" && grep -qF "connect to host pi5-fake.example (100.64.7.9) port 22" "$S/fake-pi4.out"'
# the same two runs (#6838): the sentence is the lease's ssh, not another run's
# lease; the refusal is in the run's meta.txt and the tally reads it
for board in pi5 pi4; do
    rd=$(ls -d "$S/logs-fake-$board"/*/ 2>/dev/null | head -1)
    rd=${rd%/}
    check "$board, ssh refused: 'did not answer the lease's ssh (rc 255)', never 'leased to another run'; meta.txt keeps rc 3 and the sentence without the host or its address" \
        eval 'grep -qF "the board did not answer the lease'"'"'s ssh (rc 255) and LOCK_WAIT ran out: ssh: connect to host" "$S/fake-$board.out" &&
              ! grep -q "leased to another run" "$S/fake-$board.out" && grep -qx "refused_rc=3" "$rd/meta.txt" &&
              grep -q "^refused=the board did not answer the lease.s ssh (rc 255) and LOCK_WAIT ran out: ssh: connect to host <board-host> " "$rd/meta.txt" &&
              grep -q "^ended=" "$rd/meta.txt" && ! grep -rq "pi5-fake\|100\.64\.7\.9\|tester@" "$rd"'
    check "$board, ssh refused: the tally of its run says rc=3 verdict=refused (was rc=5 not_back), exit code 3" \
        eval 'says "$board" "$rd" "rc=3 verdict=refused boot=tryboot row boot_verdict=refused result=none " && { "$B" "$board" tally "$rd" > /dev/null 2>&1; [ $? = 3 ]; }'
done
# a lease that another run holds (the board answers, exit code 3): that sentence, with the lease
mkdir -p "$S/stub-held"
printf '#!/bin/sh\nprintf "holder=other-host:4242\\nrow=TF\\nexpires=9999999999\\n"\nexit 3\n' > "$S/stub-held/ssh"
chmod +x "$S/stub-held/ssh"
LOCK="$S/held-pi4.lock" LOCK_WAIT=0 BOARD_HOST=tester@pi5-fake.example BOARD_UART=/dev/ttyFAKE5 PATH="$S/stub-held:$PATH" \
    "$B" pi4 probe "$S/logs-held-pi4" > "$S/held-pi4.out" 2>&1
echo "rc=$?" >> "$S/held-pi4.out"
rd=$(ls -d "$S/logs-held-pi4"/*/ 2>/dev/null | head -1)
rd=${rd%/}
check "pi4, the lease held by another run: rc 3, 'the board is leased to another run' with the lease, kept in meta.txt, the tally rc=3 verdict=refused" \
    eval 'grep -q "^rc=3$" "$S/held-pi4.out" && grep -q "the board is leased to another run and LOCK_WAIT ran out: holder=other-host:4242 row=TF expires=9999999999" "$S/held-pi4.out" &&
          ! grep -q "did not answer" "$S/held-pi4.out" && grep -q "^refused=the board is leased to another run and LOCK_WAIT ran out: holder=other-host:4242 " "$rd/meta.txt" &&
          says pi4 "$rd" "rc=3 verdict=refused "'
# the record: finish's redact_run on a pi5 run directory (the console path,
# the bridge, the host names, the addresses; INDEX.txt is written after it)
evalb "$(sed -n '/^redact_run() {/,/^}/p; /^redact_dir() {/,/^}/p; /^redact_words() {/,/^}/p; /^uart_is_bridge() /p' "$B")"
mkdir -p "$S/redact5" "$S/redact4"
printf '%s\n' "12:00:00 console /dev/ttyFAKE5 by-id /dev/serial/by-id/usb-fake-if00" "12:00:00 pi5-fake.example login: raspi5fake" \
    "12:00:00 eth0: 10.20.30.40 up" "12:00:00 relay pi5-bridge.example:40005 and pi5-bridge.example" > "$S/redact5/console.txt"
cp "$S/redact5/console.txt" "$S/redact4/console.txt"
BOARD=pi5 BOARD_UART=/dev/serial/by-id/usb-fake-if00 UART_REAL=/dev/ttyFAKE5 BOARD_HOST=tester@pi5-fake.example BHOSTNAME=raspi5fake redact_run "$S/redact5"
check "pi5 record redaction: the UART path and the device it resolves to are <BOARD_UART>, host names <board-host>, the address 192.0.2.1" \
    eval '[ "$(head -3 "$S/redact5/console.txt" | tr "\n" "|")" = "12:00:00 console <BOARD_UART> by-id <BOARD_UART>|12:00:00 <board-host> login: <board-host>|12:00:00 eth0: 192.0.2.1 up|" ]'
BOARD=pi5 BOARD_UART=pi5-bridge.example:40005 UART_REAL= BOARD_HOST=tester@pi5-fake.example BHOSTNAME=raspi5fake redact_run "$S/redact5"
check "pi5 record redaction, BOARD_UART a bridge: host:port <BOARD_UART>, the bridge's host alone <uart-bridge>" \
    eval '[ "$(sed -n 4p "$S/redact5/console.txt")" = "12:00:00 relay <BOARD_UART> and <uart-bridge>" ]'
BOARD=pi4 BOARD_UART=/dev/ttyFAKE5 UART_REAL= BOARD_HOST=tester@pi5-fake.example BHOSTNAME=raspi5fake redact_run "$S/redact4"
check "pi4 record redaction as before: host names and addresses, the UART path kept" \
    eval '[ "$(head -3 "$S/redact4/console.txt" | tr "\n" "|")" = "12:00:00 console /dev/ttyFAKE5 by-id /dev/serial/by-id/usb-fake-if00|12:00:00 <board-host> login: <board-host>|12:00:00 eth0: 192.0.2.1 up|" ]'
BOARD=pi4

# the board's sessions (common_prechecks): a session is ours when it comes from
# one of this host's addresses or from the address the board sees for our ssh
# (a task machine reaches the board through a forwarding address, which is none
# of its own). The function as board.sh has it, against a board that answers
# who with $1 and the seen command with $2; this host's addresses are 127.0.0.1
# and 192.0.2.10 (a stub ip). Every address here is a documentation one.
evalb "$(sed -n '/^common_prechecks() {/,/^}/p' "$B")"
# shellcheck source=tools/board-session-lib.sh
[ -z "${BASH_VERSION-}" ] || . "$HERE/board-session-lib.sh"
fk_prechecks() { # fk_prechecks WHO SEEN: common_prechecks' output, then "rc=N"
    (
        fk_who=$1 fk_seen=$2 SU= GPU_DEV= BOARD_HOST=fake-board
        bget() {
            case $2 in
            who) printf -v "$1" '%s' "$fk_who" ;;
            "$(board_session_seen_cmd)") printf -v "$1" '%s' "$fk_seen" ;;
            *) printf -v "$1" '%s' "${3:-}" ;;
            esac
        }
        ip() { printf '1: lo    inet 127.0.0.1/8 scope host lo\n2: eth0    inet 192.0.2.10/24 scope global eth0\n'; }
        meta() { :; }
        die() { echo "die: $1"; exit 3; }
        common_prechecks
        echo "ok"
    ) 2>&1
    echo "rc=$?"
}
fk_fwd="pi       pts/0        2026-11-19 10:00 (198.51.100.7)"
fk_third="pi       pts/1        2026-11-19 10:01 (203.0.113.9)"
fk_own="pi       pts/2        2026-11-19 10:02 (192.0.2.10)"
out=$(fk_prechecks "$fk_fwd" 198.51.100.7)
check "sessions: our own ssh through a forwarding address (who's address = the address the board sees for us) is ours: rc 0" \
    eval 'hs "$out" | grep -qx "ok" && hs "$out" | grep -qx "rc=0"'
out=$(fk_prechecks "$fk_fwd
$fk_third" 198.51.100.7)
check "sessions: a session from a third address is still refused: rc 3, the same message with that address" \
    eval 'hs "$out" | grep -qxF "die: the board has sessions from other machines (203.0.113.9); ask before taking it:" && hs "$out" | grep -qx "rc=3"'
out=$(fk_prechecks "$fk_fwd
$fk_own" '')
check "sessions: an empty seen address keeps the old rule: this host's address is ours, the forwarding one is refused" \
    eval 'hs "$out" | grep -qxF "die: the board has sessions from other machines (198.51.100.7); ask before taking it:" && hs "$out" | grep -qx "rc=3"'
out=$(fk_prechecks "$fk_own" '')
check "sessions: an empty seen address and only this host's address: rc 0" \
    eval 'hs "$out" | grep -qx "ok" && hs "$out" | grep -qx "rc=0"'
out=$(dry pi4 probe "$S/logs" 2>&1)
rc=$?
check "sessions: the pi4 dry run reads the address the board sees for our ssh, without sudo, right after who: rc 0" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -A1 -x "DRY board\\$ who" | grep -qxF "DRY board\$ $(board_session_seen_cmd)"'

# tree: the three table forms
mkdir -p "$S/pi4img/AA/zephyr" "$S/pi4img/BB/zephyr" "$S/amimg/img1-t/zephyr" "$S/amimg/img2-t/zephyr"
cp "$S/img/pi4.bin" "$S/pi4img/AA/zephyr/zephyr.bin"
cp "$S/img/pi4.bin" "$S/pi4img/BB/zephyr/zephyr.bin"
cp "$S/img/am62p.bin" "$S/amimg/img1-t/zephyr/zephyr.bin"
cp "$S/img/am62p.bin" "$S/amimg/img2-t/zephyr/zephyr.bin"
printf '# a table\n# image AA: one\ndEQP-GLES2.functional.a.*\n\n# image BB: two\ndEQP-GLES2.functional.b.*\n' > "$S/pi4.txt"
printf '# a table\ndEQP-GLES2.functional.a.*\ndEQP-GLES2.functional.b.*\n' > "$S/am.txt"
out=$(TREE_IMAGE_DIR=$S/pi4img dry pi4 tree "$S/pi4.txt" "$S/tree" 2>&1)
rc=$?
check "pi4 tree (# image labels): rc 0, rows AA and BB each booted" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "^=== AA " && hs "$out" | grep -q "^=== BB " && [ "$(hs "$out" | grep -c "0 tryboot\"$")" = 2 ]'
out=$(RETERMINAL_UART=rt-bridge.invalid:1 TREE_IMAGE_DIR=$S/pi4img dry cm4 tree "$S/pi4.txt" "$S/tree" 2>&1)
rc=$?
check "reterminal (cm4) tree (# image labels): rc 0, rows AA and BB each booted by tryboot through the bridge, records measured on the reTerminal, the bridge never printed" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "^=== AA " && hs "$out" | grep -q "^=== BB " && [ "$(hs "$out" | grep -c "0 tryboot\"$")" = 2 ] &&
          [ "$(hs "$out" | grep -c "board_measured=reTerminal (CM4")" = 2 ] && ! hs "$out" | grep -q "rt-bridge"'
out=$(BOARD_UART=/dev/ttyUSB9 TREE_IMAGE_DIR=$S/pi4img dry pi4 tree "$S/pi4.txt" "$S/tree" 2>&1)
rc=$?
check "pi4 tree, BOARD_UART a device: the /proc scan and the stty reader, no bridge command" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "scan every /proc/<pid>/fd for /dev/ttyUSB9" && hs "$out" | grep -q "stty -F /dev/ttyUSB9" && ! hs "$out" | grep -q "am62p_netboot_uart.py"'
out=$(BOARD_UART=bridge.invalid:1 TREE_IMAGE_DIR=$S/pi4img dry pi4 tree "$S/pi4.txt" "$S/tree" 2>&1)
rc=$?
check "pi4 tree, BOARD_UART host:port: probe and TCP capture commands, no stty, no /proc scan" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "am62p_netboot_uart.py probe bridge.invalid:1" &&
          hs "$out" | grep -q "am62p_netboot_uart.py capture bridge.invalid:1 <rundir>/console.raw <rundir>/console.ts" && ! hs "$out" | grep -q "stty" && ! hs "$out" | grep -q "/proc/<pid>/fd"'
out=$(TREE_IMAGE_DIR=$S/amimg TREE_TAG=t dry am62p tree "$S/am.txt" "$S/tree" 2>&1)
rc=$?
check "am62p tree (img<N>-<tag>): rc 0, rows img1-t and img2-t each booted" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "^=== img1-t " && hs "$out" | grep -q "^=== img2-t "'
out=$(TREE_IMAGE=$S/img/imx8mp.bin TREE_ROWS=1 dry imx8mp tree "$S/am.txt" "$S/tree" 2>&1)
rc=$?
check "imx8mp tree (one image, selector): rc 0, TREE_ROWS=1 runs only e01, with selector 1" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "^=== e01 .*selector 1" && ! hs "$out" | grep -q "^=== e00" && hs "$out" | grep -q "53450001"'
out=$(TREE_IMAGE=$S/img/x2.bin dry x2 tree "$S/am.txt" "$S/tree" 2>&1)
rc=$?
check "x2 tree (one image, selector): rc 0, both rows booted, the final line names tally" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "^=== e00 .*selector 0" && hs "$out" | grep -q "^=== e01 .*selector 1" && hs "$out" | grep -q "^DRY.*tally"'
check "x2 tree: row n writes w1 = 0x5345 | n into LPGPR2, LPGPR0 kept" \
    eval 'hs "$out" | grep -qF "write <LPGPR0 as read> 0x00000000 0x53450000 0x00000000" && hs "$out" | grep -qF "write <LPGPR0 as read> 0x00000000 0x53450001 0x00000000"'
check "x2 tree: no sudo" eval '! hs "$out" | grep -q "sudo"'
check "x2 tree wrote nothing on the host, no stub ran" eval '[ ! -e "$S/tree" ] && untouched'
check "tree wrote nothing on the host" [ ! -e "$S/tree" ]
out=$(BOARD_UART=bridge.invalid:1 TREE_IMAGE=$S/img/imx8mp.bin TREE_ROWS=1 dry imx8mp tree "$S/am.txt" "$S/tree" 2>&1)
rc=$?
check "imx8mp tree, BOARD_UART host:port: probe and TCP capture commands, no stty, no fd scan" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "am62p_netboot_uart.py probe bridge.invalid:1" &&
          hs "$out" | grep -q "am62p_netboot_uart.py capture bridge.invalid:1 <rundir>/console.raw <rundir>/console.ts" && ! hs "$out" | grep -q "stty" && ! hs "$out" | grep -q "/proc/<pid>/fd"'
out=$(TREE_IMAGE=$S/img/imx8mp.bin TREE_ROWS=1 dry imx8mp tree "$S/am.txt" "$S/tree" 2>&1)
check "imx8mp tree, no BOARD_UART: no probe or capture line" eval '! hs "$out" | grep -q "am62p_netboot_uart.py" && ! hs "$out" | grep -q "console.raw"'

# gm: the i.MX8MP's glmark2 pages (kind GM_PAGE), and their decode
out=$(dry imx8mp gm "$S/img/imx8mp.bin" "$S/gm" fps 2>&1)
rc=$?
check "imx8mp gm fps: rc 0, 11 boots gm-f00..gm-f10, the last with selector 0x40a, then gm-lines" \
    eval '[ "$rc" = 0 ] && [ "$(hs "$out" | grep -c "^=== gm-f[0-9][0-9] (")" = 11 ] && hs "$out" | grep -q "^=== gm-f10 .*selector 1034" &&
          hs "$out" | grep -q "5345040a" && hs "$out" | grep -q "tools/board.sh imx8mp gm-lines $S/gm"'
out=$(GM_ROWS=22 dry imx8mp gm "$S/img/imx8mp.bin" "$S/gm" pictures 2>&1)
rc=$?
check "imx8mp gm pictures, GM_ROWS=22: rc 0, only gm-p22a (selector 0x456) and gm-p22b (0x496)" \
    eval '[ "$rc" = 0 ] && [ "$(hs "$out" | grep -c "^=== gm-p[0-9][0-9][ab] (")" = 2 ] && hs "$out" | grep -q "^=== gm-p22a .*selector 1110" &&
          hs "$out" | grep -q "^=== gm-p22b .*selector 1174"'
out=$(dry pi4 gm "$S/img/pi4.bin" "$S/gm" fps 2>&1)
check "pi4 gm: refused (rc 2), the console board prints the lines itself" [ $? = 2 ]
check "gm wrote nothing on the host" [ ! -e "$S/gm" ]
# gm-lines on the synthetic page session of driver/rust/tests/gm-record (record.rs's encoders wrote it)
cp -r "$REPO/driver/rust/tests/gm-record/runs" "$S/gmruns"
"$B" imx8mp gm-lines "$S/gmruns" > /dev/null 2>&1
same "imx8mp gm-lines: the fixture's records decode to its glmark2-pages.txt" \
    "$REPO/driver/rust/tests/gm-record/glmark2-pages.txt" "$S/gmruns/glmark2-pages.txt"

# The baseline (tools/cts/cts-baseline.sh, tools/cts/baseline-tree.txt): the
# five labelled rows on every board, through the same tree runner.
# The tables the dry runs read are copies in tools/testdata/board_selftest/ (the live ones grow).
CB="$HERE/cts/cts-baseline.sh"
for lab in BI BP BN BQ BF; do
    # each board's own image (its watchdog marker), in a labelled directory
    # with the builder's verdict, as am62p-deqp-images.sh and
    # pi4-deqp-images.sh leave them
    mkdir -p "$S/amb/$lab/zephyr" "$S/pib/$lab/zephyr"
    cp "$S/img/am62p.bin" "$S/amb/$lab/zephyr/zephyr.bin"
    cp "$S/img/pi4.bin" "$S/pib/$lab/zephyr/zephyr.bin"
    echo "$lab rc=0 sha256=0 build=none" > "$S/amb/$lab.built"
    echo "$lab rc=0 sha256=0 build=none" > "$S/pib/$lab.built"
done
mkdir -p "$S/imb/baseline/zephyr" && cp "$S/img/imx8mp.bin" "$S/imb/baseline/zephyr/zephyr.bin"
out=$("$HERE/cts/am62p-deqp-images.sh" --dry-run "$TD/board_selftest/baseline-tree.txt" "$S/amb" t 2>&1)
check "baseline table: the AM62P builder names the five rows by label (BI BP BN BQ BF)" \
    eval '[ "$(hs "$out" | cut -d" " -f2 | tr "\n" " ")" = "BI BP BN BQ BF " ]'
out=$("$HERE/cts/am62p-deqp-images.sh" --dry-run "$TD/board_selftest/am62p-full-tree.txt" "$S/amb" t 2>&1)
check "an unlabelled table keeps img<N>-<tag> (am62p-full-tree.txt, 17 rows)" \
    eval '[ "$(hs "$out" | wc -l)" = 17 ] && [ "$(hs "$out" | head -1 | cut -d" " -f2)" = img1-t ] && [ "$(hs "$out" | tail -1 | cut -d" " -f2)" = img17-t ]'
out=$("$HERE/cts/am62p-deqp-images.sh" --dry-run "$TD/board_selftest/am62p-ms4-tree.txt" "$S/amb" t 2>&1)
check "the AM62P multisample table: one MS4 image carrying the rgba8888d24s8ms4 render config" \
    eval '[ "$out" = "1 MS4 dEQP-GLES2.functional.multisample.* [DEQP_GL_CONFIG_NAME=rgba8888d24s8ms4]" ]'
check "dEQP image recipes: symbols, conformance options, carve-outs, tables (check-deqp-images.py)" \
    python3 -I "$HERE/cts/check-deqp-images.py"
check "check-deqp-images.py self-test" python3 -I "$HERE/cts/check-deqp-images.py" --self-test
out=$(PATH="$S/stub:$PATH" "$CB" --dry-run am62p run "$S/amb" "$S/tree" 2>&1)
rc=$?
check "baseline am62p run: rc 0, the five labelled rows each booted" \
    eval '[ "$rc" = 0 ] && for l in BI BP BN BQ BF; do hs "$out" | grep -q "^=== $l " || exit 1; done'
out=$(PATH="$S/stub:$PATH" "$CB" --dry-run pi4 run "$S/pib" "$S/tree" 2>&1)
rc=$?
check "baseline pi4 run: rc 0, the five labelled rows each booted by tryboot" \
    eval '[ "$rc" = 0 ] && [ "$(hs "$out" | grep -c "0 tryboot\"$")" = 5 ] && hs "$out" | grep -q "^=== BF "'
out=$(PATH="$S/stub:$PATH" "$CB" --dry-run imx8mp run "$S/imb" "$S/tree" 2>&1)
rc=$?
check "baseline imx8mp run: rc 0, one image, rows e00..e04 by selector, none past e04" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "^=== e00 " && hs "$out" | grep -q "^=== e04 .*selector 4" && ! hs "$out" | grep -q "^=== e05"'
check "the baseline dry runs wrote nothing on the host" [ ! -e "$S/tree" ]
# The common set (tools/cts/cts-common.sh, tools/cts/common-tree.txt): five
# labelled rows, one image each, on every board through the same tree runner.
CC="$HERE/cts/cts-common.sh"
CT="$TD/board_selftest/common-tree.txt"
for b in am62p pi4 imx8mp; do
    for lab in GM GT; do
        mkdir -p "$S/cm-$b/$lab/zephyr"
        # each row its own bytes, so its run directory's sha8 names the image it booted
        { cat "$S/img/$b.bin"; printf '%s' "$lab"; } > "$S/cm-$b/$lab/zephyr/zephyr.bin"
        echo "$lab rc=0 sha256=0 build=none" > "$S/cm-$b/$lab.built"
    done
done
out=$("$HERE/cts/common-images.sh" --dry-run pi4 "$CT" "$S/cmb" 2>&1)
check "common table: the builder names GM GT, GT is gl_test on the Pi 4" \
    eval '[ "$(hs "$out" | cut -d" " -f1 | tr "\n" " ")" = "GM GT " ] && hs "$out" | grep -q "^GT gl_test -b rpi_4b "'
out=$("$HERE/cts/common-images.sh" --dry-run am62p "$CT" "$S/cmb" 2>&1)
check "common builder: every AM62P row self-arms the RTI without the inherited feeder; GT is gl_test" \
    eval '[ "$(hs "$out" | grep -c "RTI_SELF_ARM=y -DCONFIG_SOC_AM62PX_A53_FEED_INHERITED_WDT=n")" = 2 ] && hs "$out" | grep -q "^GT gl_test -b verdin_am62p/am62p54/a53 "'
out=$("$HERE/cts/common-images.sh" --dry-run imx8mp "$CT" "$S/cmb" 2>&1)
check "common builder: every i.MX8MP row self-arms WDOG1; GT is gl_test" \
    eval '[ "$(hs "$out" | grep -c "GC_BOARD_WDOG_SELF_ARM=y")" = 2 ] && hs "$out" | grep -q "^GT gl_test -b verdin_imx8mp/mimx8ml8/a53 "'
out=$("$HERE/cts/common-images.sh" --dry-run --cases 169,162 --pipe am62p "$CT" "$S/cmb" 2>&1)
check "common builder --cases/--pipe: AM62P gets CONFIG_GL_TEST_CASES on GT only, -pipe on both rows" \
    eval '[ "$(hs "$out" | grep -c "EXTRA_CFLAGS=-pipe")" = 2 ] && [ "$(hs "$out" | grep -c "CONFIG_GL_TEST_CASES=\"169,162\"")" = 1 ] && hs "$out" | grep "^GT " | grep -q "GL_TEST_CASES"'
out=$("$HERE/cts/common-images.sh" --dry-run --cases 169,162 pi4 "$CT" "$S/cmb" 2>&1)
out2=$("$HERE/cts/common-images.sh" --dry-run --cases 5 pi4 "$CT" "$S/cmb" 2>&1)
check "common builder --cases: Pi 4 takes a list as V3D_GL_TEST_CASES, one case as V3D_GL_TEST_CASE" \
    eval 'hs "$out" | grep -q "CONFIG_V3D_GL_TEST_CASES=\"169,162\"" && hs "$out2" | grep -q "CONFIG_V3D_GL_TEST_CASE=5" && ! hs "$out" | grep -q "EXTRA_CFLAGS"'
out=$("$HERE/cts/common-images.sh" --dry-run --cases 1 imx8mp "$CT" "$S/cmb" 2>&1); rc=$?
out2=$("$HERE/cts/common-images.sh" --dry-run --cases 1,x pi4 "$CT" "$S/cmb" 2>&1); rc2=$?
check "common builder --cases: refused on the i.MX8MP and for a non-number (rc 2)" \
    eval '[ "$rc" = 2 ] && [ "$rc2" = 2 ] && hs "$out" | grep -q "no case-list" && hs "$out2" | grep -q "comma-separated"'
# a build directory is reused only with the same HEAD and the same cmake arguments
mkdir -p "$S/cmr/GT/zephyr"
printf 'img' > "$S/cmr/GT/zephyr/zephyr.bin"
cm_sha=$(sha256sum "$S/cmr/GT/zephyr/zephyr.bin" | cut -d' ' -f1)
cm_head=$(git -C "$REPO" rev-parse HEAD)
cm_key() { # the args key of the builder for the given options: its own dry run's arguments
    "$HERE/cts/common-images.sh" --dry-run "$@" GT 2>&1 | sed -n '1s/^GT [^ ]* -b [^ ]* //p' | tr ' ' '\n' | sha256sum | cut -d' ' -f1
}
cm_mark() { echo "head=$cm_head args=$1 sha256=$cm_sha build=none" > "$S/cmr/GT/.complete"; }
cm_mark "$(cm_key pi4 "$CT" "$S/cmr")"
out=$("$HERE/cts/common-images.sh" --dry-run pi4 "$CT" "$S/cmr" GT 2>&1)
out2=$("$HERE/cts/common-images.sh" --dry-run --cases 169,162 pi4 "$CT" "$S/cmr" GT 2>&1)
out3=$("$HERE/cts/common-images.sh" --dry-run --pipe pi4 "$CT" "$S/cmr" GT 2>&1)
check "common builder: a complete build directory is reused only with the same arguments (--cases, --pipe change them)" \
    eval 'hs "$out" | grep -q "GT: existing .*: reuse$" && hs "$out2" | grep -q "GT: existing .*: other$" && hs "$out3" | grep -q "GT: existing .*: other$"'
printf '# image XX: x\nfoo\n' > "$S/cm-bad.txt"
printf 'glmark2\n' > "$S/cm-nolabel.txt"
out=$("$HERE/cts/common-images.sh" --dry-run pi4 "$S/cm-bad.txt" "$S/cmb" 2>&1)
out2=$("$HERE/cts/common-images.sh" --dry-run pi4 "$S/cm-nolabel.txt" "$S/cmb" 2>&1)
rc=$?
check "common builder: an unknown row is named, an unlabelled row refused (rc 2)" \
    eval 'hs "$out" | grep -q "^XX: .foo. is not glmark2" && [ "$rc" = 2 ] && hs "$out2" | grep -q "without a label"'
for b in am62p pi4 imx8mp; do
    out=$(PATH="$S/stub:$PATH" "$CC" --dry-run "$b" run "$S/cm-$b" "$S/tree" 2>&1)
    rc=$?
    check "common $b run: rc 0, the two labelled rows each booted from their own directory" \
        eval '[ "$rc" = 0 ] && hs "$out" | [ "$(grep -cE "^=== (GM|GT) \\(zephyr.bin")" = 2 ] &&
              [ "$(for l in GM GT; do hs "$out" | grep -c "^DRY host\$ mkdir -p .*-$l-$(sha256sum "$S/cm-$b/$l/zephyr/zephyr.bin" | cut -c1-8) "; done | tr "\n" " ")" = "1 1 " ]'
done
check "the common dry runs wrote nothing on the host" eval '[ ! -e "$S/tree" ] && [ ! -e "$S/cmb" ]'
# board.sh refuses an AM62P image without "rti_arm: armed"; the dEQP sample's
# AM62P images (the baseline's and the full tree's) must arm the RTI themselves
check "the dEQP sample's AM62P config arms the RTI itself (not the inherited feeder)" \
    eval 'f="$REPO/driver/samples/zephyr/deqp/boards/verdin_am62p_am62p54_a53.conf";
          grep -qx "CONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y" "$f" && ! grep -qx "CONFIG_SOC_AM62PX_A53_FEED_INHERITED_WDT=y" "$f"'
check "the dEQP sample's i.MX8MP config arms WDOG1 itself (board.sh needs gc_wdog_arm: armed)" \
    eval 'f="$REPO/driver/samples/zephyr/deqp/boards/verdin_imx8mp_mimx8ml8_a53.conf";
          grep -qx "CONFIG_GC_BOARD_WDOG_SELF_ARM=y" "$f" && ! grep -qx "CONFIG_GC_SAMPLE_WDOG_TIMER_FEED=y" "$f"'
check "no stub ran in any dry run (no board, TFTP root or bridge touched)" untouched
[ -s "$S/touched" ] && sed 's/^/        /' "$S/touched"

BO=0
echo "== 2. refusals that need no board"
out=$(dry am62p run "$S/img/nomarker.bin" "$S/logs" 2>&1)
rc=$?
check "an image without the watchdog marker: rc 3, REFUSED" eval '[ "$rc" = 3 ] && hs "$out" | grep -q REFUSED'
out=$(NETBOOT_NO_WATCHDOG=1 dry am62p run "$S/img/nomarker.bin" "$S/logs" 2>&1)
rc=$?
check "NETBOOT_NO_WATCHDOG=1 lets it through, with a WARNING" eval '[ "$rc" = 0 ] && hs "$out" | grep -q WARNING'
out=$(dry am62p run "$S/img/huge.bin" "$S/logs" 2>&1)
rc=$?
check "an image past the RAM window: rc 3" eval '[ "$rc" = 3 ] && hs "$out" | grep -q "does not fit"'
out=$(BOARD_BOOT=kexec-dev dry pi4 status 2>&1)
check "pi4 has no kexec-dev: rc 2" [ $? = 2 ]
out=$(BOARD_BOOT=uboot-tftp dry x2 status 2>&1)
check "x2 has no uboot-tftp: rc 2" [ $? = 2 ]
out=$(dry x2 default "$S/img/x2.bin" 2 2>&1)
rc=$?
check "x2 default under kexec-dev (x2's default backend): rc 2, BOARD_BOOT=uboot-mmc named, nothing done" \
    eval '[ "$rc" = 2 ] && hs "$out" | grep -q "BOARD_BOOT=uboot-mmc" && ! hs "$out" | grep -q "^DRY"'
for boot in uboot-tftp uboot-mmc tryboot; do
    out=$(BOARD_BOOT=$boot dry nanopc-t6 status 2>&1)
    check "nanopc-t6 has no $boot: rc 2" [ $? = 2 ]
done
out=$(dry nanopc-t6 default "$S/img/nanopc-t6.bin" 2 2>&1)
rc=$?
check "nanopc-t6 default: rc 2 (no boot loader backend), nothing done" eval '[ "$rc" = 2 ] && ! hs "$out" | grep -q "^DRY"'
out=$(dry nanopc-t6 run "$S/img/x2.bin" "$S/logs" 2>&1)
rc=$?
check "nanopc-t6 run of an image without the T6 watchdog marker (an i.MX8MP one): rc 3, REFUSED, no board command" \
    eval '[ "$rc" = 3 ] && hs "$out" | grep -q "REFUSED" && ! hs "$out" | grep -q "^DRY board"'
mkimg "$S/img/t6-big.bin" $((256 * 1024 * 1024 + 4096)) 'yakogl-wdt: nanopc_t6 WDT0 armed at boot; top 13; lifetime_s 60'
out=$(dry nanopc-t6 run "$S/img/t6-big.bin" "$S/logs" 2>&1)
rc=$?
check "nanopc-t6 run of an image past the 256 MiB window at 0x10000000: rc 3" eval '[ "$rc" = 3 ] && hs "$out" | grep -q "does not fit"'
out=$(dry x2 nodefault 2>&1)
check "x2 nodefault under kexec-dev: rc 2" [ $? = 2 ]
out=$(TREE_IMAGE=$S/img/pi4.bin dry pi4 tree "$S/am.txt" "$S/tree" 2>&1)
check "pi4 tree with TREE_IMAGE (a board without a selector): rc 2" [ $? = 2 ]
out=$(dry rpi5 status 2>&1)
check "an unknown board: rc 2" [ $? = 2 ]
out=$(dry pi4 run "$S/img/pi4.bin" "$S/logs" 'bad name' 2>&1)
check "a run name with a space: rc 2" [ $? = 2 ]
check "no stub ran" untouched

echo "== 2b. the copies' redaction (board.sh's own redact_dir, read from its source)"
BO=1 # the checks from here load board.sh functions: bash only
evalb "$(sed -n '/^redact_dir() {/,/^}/p' "$B")"
mkdir -p "$S/red"
printf '%s\n' 'DHCP client bound to address 10.11.12.13 (785 ms)' \
    'TFTP from server 10.11.12.1; our IP address is 10.11.12.13' 'verdin-imx8mp-00000000 login:' \
    'eth0 aa:bb:cc:dd:ee:0f up' 'twice 172.16.0.9 172.16.0.9' 'keep 192.0.2.7, U-Boot 2024.04 and pi4' > "$S/red/console.txt"
printf 'raw\0bytes 10.11.12.13\0\n' > "$S/red/console.raw"
printf '%s\n' 'DHCP client bound to address 192.0.2.1 (785 ms)' \
    'TFTP from server 192.0.2.2; our IP address is 192.0.2.1' '<board-host> login:' \
    'eth0 02:00:00:00:00:01 up' 'twice 192.0.2.3 192.0.2.3' 'keep 192.0.2.7, U-Boot 2024.04 and pi4' > "$S/red-want.txt"
redact_dir "$S/red" verdin-imx8mp-00000000 pi4
same "IPv4 -> 192.0.2.n per address, MAC, host name (>= 6 characters, whole word); 192.0.2.x, versions and 'pi4' kept" \
    "$S/red-want.txt" "$S/red/console.txt"
check "the binary capture is redacted too, NULs kept" eval '[ "$(tr -dc "\\000" < "$S/red/console.raw" | wc -c)" = 2 ] && grep -aq "192.0.2.1" "$S/red/console.raw"'
# PowerVR's GPU ID (BVNC) has an address's shape: a dotted number with a part
# above 255 is kept anywhere, and the one right after BVNC / GPU ID is kept
# whatever its parts; any other address, on another line or on the same one,
# is still rewritten, and so is an address one space after another
mkdir -p "$S/red-gpuid"
printf '%s\n' 'pvr: BVNC 36.53.104.796 on rgx' 'GPU ID: 33.15.11.3' 'bvnc=4.40.2.51 ok' \
    'bound to 198.51.100.3 198.51.100.5' 'BVNC 33.15.11.3 via 198.51.100.4' 'version 300.1.2.3 kept' \
    'no context 33.15.11.3' > "$S/red-gpuid/console.txt"
printf '%s\n' 'pvr: BVNC 36.53.104.796 on rgx' 'GPU ID: 33.15.11.3' 'bvnc=4.40.2.51 ok' \
    'bound to 192.0.2.1 192.0.2.2' 'BVNC 33.15.11.3 via 192.0.2.3' 'version 300.1.2.3 kept' \
    'no context 192.0.2.4' > "$S/red-gpuid-want.txt"
redact_dir "$S/red-gpuid"
same "GPU ID (BVNC) kept: a part above 255, or right after BVNC / GPU ID; every other address rewritten, on its line too" \
    "$S/red-gpuid-want.txt" "$S/red-gpuid/console.txt"

BO=0
echo "== 2b1. one gl_test case run alone is a result (board.sh single_case)"
# gl_test_run's start line names the case: N >= 0 and not 7 is one case, whose
# own PASS/FAIL/TIMEOUT line is the verdict; the set (7) and a list (-1) are not
BO=1 # the checks from here load board.sh functions: bash only
evalb "$(sed -n '/^plain() /p;/^single_case() {/,/^}/p' "$B")"
sc_con() { printf '11:39:10 gl_test: start (case=%s pretransform=0 ppp_ctrl=0x0 debug=0 no_coalesce=0)\n' "$1"; shift; printf '11:39:10 %s\n' "$@"; }
sc_con 176 "gl_test: case 176 mapbuf: PASS" "gl_test: OK (rc=0)" > "$S/sc-pass.txt"
sc_con 176 "gl_test: case 176 mapbuf: FAIL" "gl_test: FAILED (rc=-1)" > "$S/sc-fail.txt"
sc_con 25 "gl_test: case 25 stress: TIMEOUT" > "$S/sc-timeout.txt"
sc_con 7 "gl_test: case 1 uniform: PASS" > "$S/sc-setdied.txt"
sc_con -1 "gl_test: case 5 scissor: PASS" > "$S/sc-list.txt"
sc_con 176 "gl_test: case 17 ctx2: PASS" > "$S/sc-other.txt"
check "single_case: PASS is 'pass 176', FAIL and TIMEOUT are fail" \
    eval '[ "$(single_case "$S/sc-pass.txt")" = "pass 176" ] && [ "$(single_case "$S/sc-fail.txt")" = "fail 176" ] &&
          [ "$(single_case "$S/sc-timeout.txt")" = "fail 25" ]'
# every occurrence is read (v3d_gl_test's frozen record replays the live
# lines): a FAIL anywhere is fail, whichever copy comes last
sc_con 169 "gl_test: case 169 dstex: FAIL" "v3d_gl_test RECORD, build 0123abcd, 0 s after boot: DONE" \
    "gl_test: case 169 dstex: PASS" "v3d_gl_test RECORD end, build 0123abcd" > "$S/sc-failpass.txt"
sc_con 169 "gl_test: case 169 dstex: PASS" "v3d_gl_test RECORD, build 0123abcd, 0 s after boot: DONE" \
    "gl_test: case 169 dstex: FAIL" "v3d_gl_test RECORD end, build 0123abcd" > "$S/sc-passfail.txt"
sc_con 169 "gl_test: case 169 dstex: PASS" "v3d_gl_test RECORD, build 0123abcd, 0 s after boot: DONE" \
    "gl_test: case 169 dstex: PASS" "v3d_gl_test RECORD end, build 0123abcd" > "$S/sc-passpass.txt"
check "single_case: a live FAIL and a replayed PASS, and the inverse, are fail; PASS twice is pass" \
    eval '[ "$(single_case "$S/sc-failpass.txt")" = "fail 169" ] && [ "$(single_case "$S/sc-passfail.txt")" = "fail 169" ] &&
          [ "$(single_case "$S/sc-passpass.txt")" = "pass 169" ]'
check "single_case: the set that died after case 1, a list run, another case's line, no console: no result" \
    eval '[ -z "$(single_case "$S/sc-setdied.txt")" ] && [ -z "$(single_case "$S/sc-list.txt")" ] &&
          [ -z "$(single_case "$S/sc-other.txt")" ] && [ -z "$(single_case "$S/none")" ]'
# through board.sh's own verdict: a Pi 4 tryboot run that ended (v3d_gl_test's record end line)
for v in pass fail; do
    d="$S/scrun-$v/20261004-1200-c176-0123abcd"
    mkdir -p "$d"
    printf 'board=pi4\nboot=tryboot\nname=c176\nprobe=0\nback=1\nt_reboot=100\nt_back=200\n' > "$d/meta.txt"
    { cat "$S/sc-$v.txt"; echo "11:39:11 v3d_gl_test RECORD end, build 0123abcd"; } > "$d/console.txt"
done
check "board.sh tally: a single case's PASS is verdict done, its FAIL verdict failed, both result=legacy:gl_test_case" \
    eval 'says pi4 "$S/scrun-pass/20261004-1200-c176-0123abcd" "rc=0 verdict=done .*result=legacy:gl_test_case" &&
          says pi4 "$S/scrun-fail/20261004-1200-c176-0123abcd" "rc=4 verdict=failed .*result=legacy:gl_test_case"'
# the one verdict rule for a set or list (board.sh gl_test_set_verdict): any
# failed or timed-out case is failed; every case passed is done
evalb "$(sed -n '/^gl_test_set_verdict() {/,/^}/p' "$B")"
printf '10:00:01 gl_test: all: 0 of 40 cases failed (40 passed; 0 timed out; first failure case -1 at index -1)\n' > "$S/set-pass.txt"
printf '10:00:01 gl_test: all: 1 of 40 cases failed (39 passed; 0 timed out; first failure case 48 at index 31)\n' > "$S/set-fail.txt"
printf '10:00:01 gl_test: all: 0 of 40 cases failed (39 passed; 1 timed out; first failure case -1 at index -1)\n' > "$S/set-timeout.txt"
check "gl_test_set_verdict: 0 failed is done; 1 failed, or 1 timed out alone, is failed; no all: line is done (the result kind decides)" \
    eval '[ "$(gl_test_set_verdict "$S/set-pass.txt")" = done ] && [ "$(gl_test_set_verdict "$S/set-fail.txt")" = failed ] &&
          [ "$(gl_test_set_verdict "$S/set-timeout.txt")" = failed ] && [ "$(gl_test_set_verdict "$S/none")" = done ]'
BO=0
echo "== 2b2. the i.MX8MP crash route's readiness (board.sh imx8mp_kexec_ready)"
# what the fixed waits stood for, read from the board: systemd settled, the M7
# offline, no jump in progress, no client, the crash window; the uptime is not
# a gate (a board 12 s up whose boot has finished is ready)
BO=1 # the checks from here load board.sh functions: bash only
evalb "$(sed -n '/^imx8mp_kexec_ready() {/,/^}/p' "$B")"
footprint=1000
check "imx8mp readiness: settled at uptime 12 s is ready (no 180 s floor); 'degraded' too" \
    eval 'imx8mp_kexec_ready running 12.31 offline 0 0 268435456 0 && imx8mp_kexec_ready degraded 12.31 offline 0 0 268435456 0'
check "imx8mp readiness refuses: systemd starting, the M7 running, a jump loaded or running, a client, a small or absent crash window" \
    eval '! imx8mp_kexec_ready starting 999.0 offline 0 0 268435456 0 >/dev/null &&
          ! imx8mp_kexec_ready running 999.0 running 0 0 268435456 0 >/dev/null &&
          ! imx8mp_kexec_ready running 999.0 offline 0 0 268435456 1 >/dev/null &&
          ! imx8mp_kexec_ready running 999.0 offline 1 0 268435456 0 >/dev/null &&
          ! imx8mp_kexec_ready running 999.0 offline 0 1 268435456 0 >/dev/null &&
          ! imx8mp_kexec_ready running 999.0 offline 0 0 999 0 >/dev/null &&
          ! imx8mp_kexec_ready running 999.0 offline 0 0 "" 0 >/dev/null &&
          [ "$(imx8mp_kexec_ready starting 1 offline 0 0 268435456 0)" = "systemd is '\''starting'\'', not settled (is-system-running)" ]'
out=$(BOARD_BOOT=kexec-dev dry imx8mp run "$S/img/imx8mp.bin" "$S/logs" 2>&1)
check "imx8mp kexec-dev dry run: one readiness read, no uptime floor, no wait on the staged image's age" \
    eval 'hs "$out" | grep -q "systemctl is-system-running --wait" && hs "$out" | grep -q "kexec_crash_loaded" &&
          ! hs "$out" | grep -q "older than 200\|stat -c %Y"'
BO=0
echo "== 2b3. the Armadillo-X2 crash route's readiness (board.sh x2_kexec_ready)"
# the same conditions in Armadillo Base OS's terms: OpenRC settled, no jump in
# progress, no container, the crash window; no M7 word, the uptime not a gate
BO=1 # the checks from here load board.sh functions: bash only
evalb "$(sed -n '/^x2_kexec_ready() {/,/^}/p' "$B")"
footprint=1000
check "x2 readiness: settled at uptime 12 s is ready" x2_kexec_ready settled 12.31 0 0 268435456 0
check "x2 readiness refuses: OpenRC unsettled, a jump running or loaded, a container, a small or absent crash window" \
    eval '! x2_kexec_ready unsettled 999.0 0 0 268435456 0 >/dev/null &&
          ! x2_kexec_ready settled 999.0 1 0 268435456 0 >/dev/null &&
          ! x2_kexec_ready settled 999.0 0 0 268435456 1 >/dev/null &&
          ! x2_kexec_ready settled 999.0 0 1 268435456 0 >/dev/null &&
          ! x2_kexec_ready settled 999.0 0 0 999 0 >/dev/null &&
          ! x2_kexec_ready settled 999.0 0 0 "" 0 >/dev/null &&
          [ "$(x2_kexec_ready settled 1 0 2 268435456 0)" = "something is running (containers 2)" ]'
out=$(dry x2 run "$S/img/x2.bin" "$S/logs" 2>&1)
check "x2 kexec-dev dry run: one readiness read (rc-status, podman, the crash window), bounded under the 60 s of a board command" \
    eval '[ "$(hs "$out" | grep -c "rc-status -r")" = 1 ] && hs "$out" | grep -q "podman ps -q" && hs "$out" | grep -q "kexec_crash_size" &&
          hs "$out" | grep -q "\[ \$i -lt 20 \]"'
BO=0
echo "== 2c. the image's build id and the build line it printed (board.sh's own functions)"
BO=1 # the checks from here load board.sh functions: bash only
evalb "$(sed -n '/^plain() /p;/^image_build() {/,/^}/p;/^boot_build() {/,/^}/p' "$B")"
mkdir -p "$S/bd/zephyr"
cp "$S/img/am62p.bin" "$S/bd/zephyr/zephyr.bin"
printf 'build x: phony\n  DEFINES = -DYAKOGL_SAMPLE_TREE=\\"71145c16\\" -DYAKOGL_SAMPLE_TABLE=\\"1449eb0f\\"\n' > "$S/bd/build.ninja"
check "image_build: the ids of the build.ninja beside the image" \
    eval '[ "$(image_build "$S/bd/zephyr/zephyr.bin")" = "YAKOGL_SAMPLE_TABLE=1449eb0f YAKOGL_SAMPLE_TREE=71145c16" ]'
mkdir -p "$S/bd-t6/zephyr"
cp "$S/img/am62p.bin" "$S/bd-t6/zephyr/zephyr.bin"
printf 'build x: phony\n  DEFINES = -DT6_DEQP_BUILD=\\"v0.1.0-7-g0123abcd\\" -DKERNEL\n  FLAGS = -DDEQP_BUILD=/w/build -DNOT_A_BUILD_ID=\\"x\\"\n' > "$S/bd-t6/build.ninja"
check "image_build: a <NAME>_BUILD string define is the id (the NanoPC-T6's dEQP image), no other define" \
    eval '[ "$(image_build "$S/bd-t6/zephyr/zephyr.bin")" = "T6_DEQP_BUILD=v0.1.0-7-g0123abcd" ]'
check "image_build without a build.ninja: absent with the reason, never empty" \
    eval '[ "$(image_build "$S/img/am62p.bin")" = "absent (no build id in a build.ninja beside the image)" ]'
check "boot_build: the line a real capture printed at boot" \
    eval 'boot_build "$TD/am62p-netboot-rtiproof-20261003.uart.ts" | grep -q "sample: build tree=[0-9a-f]\{8\} table="'
# the Pi 4 firmware's last line has no newline, so the first Zephyr line (the
# board layer's PRE_KERNEL_2 build line) arrives glued to it (the common set's
# Pi 4 consoles, 2026-10-04); a printf format in the console is no build line
printf '08:12:29 MESS:00:00:06.208753:0: uart: Baud rate change done...\n08:12:29 MESS:00:00:06.210776:0:sample: build tree=abcdef12 table=12345678\n08:12:29 board: watchdog armed\n' > "$S/glued.txt"
printf '08:12:29 sample: build tree=%%s table=%%s\n08:12:29 slint: frame 1 (build + default state): rc 0, ok\n' > "$S/fmt.txt"
check "boot_build: a build line glued to the firmware's last line is found; a format string or '(build + ...' is not one" \
    eval '[ "$(boot_build "$S/glued.txt")" = "sample: build tree=abcdef12 table=12345678" ] &&
          [ "$(boot_build "$S/fmt.txt")" = "absent (the console has no build line)" ]'
# The AM62P's GPU recoveries (pvr_resets, driver/rust/src/gpu/pvr/render.rs): the
# run-end summary first (its N, not the raw counter C), else the HWR lines' last B
# minus the first A (one line may cover several recoveries), else 0 only for a run
# that reached its own end, absent for one cut short
evalb "$(sed -n '/^legacy_result() {/,/^}/p;/^pvr_resets() {/,/^}/p;/^ytools() {/,/^}/p' "$B")"
LEGACY_RE='^(deqp: summary: |gl_test: all: )'
END_GT='09:00:09 gl_test: all: 0 of 40 cases failed (40 passed; 0 timed out; first failure case -1 at index -1)'
printf '09:00:01 E: render: HWR during fence 46999 (counter 0 -> 2)\n%s\n' "$END_GT" > "$S/hwr2.txt"
printf '09:00:01 E: render: HWR during fence 100 (counter 0 -> 1)\n09:00:08 I: render freelists: 3 grow requests, 2 served, 1 unserved, 2072 KiB taken on demand; GPU recoveries 3 (HWR counter 3)\n%s\n' "$END_GT" > "$S/hwrsum.txt"
printf '09:00:01 E: render: HWR during fence 7 (counter 4 -> 5)\n09:00:02 E: render: HWR during fence 9 (counter 5 -> 6)\n' > "$S/hwrbase.txt"
printf '09:00:08 I: render freelists: 0 grow requests, 0 served, 0 unserved, 0 KiB taken on demand; GPU recoveries 2 (HWR counter 5)\n' > "$S/sumbase.txt"
printf '09:00:01 glmark2: window 800x600\n09:00:20 W: rti_arm: the sample stopped saying it is alive; the RTI resets the SoC\n' > "$S/cut.txt"
printf '09:00:01 glmark2: window 800x600\n09:00:02 *** ZEPHYR FATAL ERROR 0: CPU exception\n' > "$S/fatal.txt"
check "AM62P resets: a 'counter 0 -> 2' line reads 2 (one line, two recoveries)" eval '[ "$(pvr_resets "$S/hwr2.txt")" = 2 ]'
check "AM62P resets: the run-end summary wins over an earlier counter line (3, not 1)" eval '[ "$(pvr_resets "$S/hwrsum.txt")" = 3 ]'
check "AM62P resets: a counter that started above 0 counts from its start (4 -> 6: 2), the summary's N not its C (2, not 5)" \
    eval '[ "$(pvr_resets "$S/hwrbase.txt")" = 2 ] && [ "$(pvr_resets "$S/sumbase.txt")" = 2 ]'
check "AM62P resets: 0 only for a run that reached its end; cut short or fatal is absent" \
    eval 'printf "%s\n" "$END_GT" > "$S/end.txt"; [ "$(pvr_resets "$S/end.txt")" = 0 ] &&
          [ "$(pvr_resets "$S/cut.txt")" = absent ] && [ "$(pvr_resets "$S/fatal.txt")" = absent ] && [ "$(pvr_resets "$S/none")" = absent ]'
# The Armadillo-X2's GC7000UL recoveries (x2_resets, driver/src/vivante/gc_render.c):
# one "recovering the GPU (" line per recovery, counted only from a console that
# shows the GPU's bring-up; without one the count is unread, never 0 or absent
evalb "$(sed -n '/^plain() {/p;/^x2_resets() {/,/^}/p' "$B")"
X2_UP='07:48:16 I: GC7000 bring-up milestone 1 complete (Rust; core clock 800000000 Hz, carveout 0x80000000+128M)'
X2_REC1='07:48:16 E: recovering the GPU (fence timeout): fences 2690..2690 abandoned, 2689 already done'
X2_REC2='07:48:16 E: recover: GPU reset and re-initialised (reset 1); fences through 2690 report a lost context'
X2_SUM='07:48:16 deqp: summary: 189 cases begun, 189 with a result, 0 without'
printf '%s\n' "$X2_UP" "$X2_REC1" "$X2_REC2" "$X2_REC1" "$X2_REC2" "$X2_SUM" > "$S/x2rec2.txt"
printf '%s\n' "$X2_UP" "$X2_SUM" > "$S/x2rec0.txt"
printf '%s\n' "$X2_REC1" "$X2_REC2" "$X2_SUM" > "$S/x2late.txt"
printf '\0\0\0\0' > "$S/x2nul.txt"
check "x2 resets: two recoveries read 2 (the start line, not the 'recover:' end line, is counted)" eval '[ "$(x2_resets "$S/x2rec2.txt")" = 2 ]'
check "x2 resets: a console from the bring-up with no recovery reads 0" eval '[ "$(x2_resets "$S/x2rec0.txt")" = 0 ]'
check "x2 resets: no console, a NUL-only one, or one without the bring-up line is unread (never 0)" \
    eval '[ "$(x2_resets "$S/none")" = unread ] && [ "$(x2_resets "$S/x2nul.txt")" = unread ] && [ "$(x2_resets "$S/x2late.txt")" = unread ]'
check "boot_build: absent when the console has none, and without a console" \
    eval '[ "$(boot_build "$TD/pi4-tryboot-TF-29460f96.console.txt")" = "absent (the console has no build line)" ] &&
          boot_build "$S/none" | grep -q "^absent (no console"'

# ---- the replays ------------------------------------------------------------------
# mkrun DIR KEY=VALUE...: a run directory's meta.txt, as tools/board.sh run leaves it
mkrun() {
    local d=$1
    shift
    mkdir -p "$d"
    printf '%s\n' "$@" > "$d/meta.txt"
}

BO=0
echo "== 3a. AM62P U-Boot captures: board.sh's verdict against the old phase scan and probe rule"
while read -r cap token probe <&3; do
    if [ "$probe" = 1 ]; then d="$S/am62p/20261003-1200-$cap-probe"; else d="$S/am62p/20261003-1200-$cap-0123abcd"; fi
    mkrun "$d" board=am62p boot=uboot-tftp "name=$cap" "token=$token" "probe=$probe" back=1 t_reboot=100 t_back=170
    cp "$TD/am62p-netboot-$cap-20261003.uart.ts" "$d/console.ts"
    oldline=$(python3 "$HERE/am62p_netboot_uart.py" scan "$d/console.ts" --token "$token")
    old=$(hs " $oldline" | field verdict)
    new=$("$B" am62p tally "$d" | head -1)
    rcn=$(hs "$new" | field rc)
    if [ "$probe" = 1 ]; then
        # the old AM62P runner's probe rule (its "run|probe" step 9): the probe
        # passes (rc 0) only on fetch_failed with the DHCP and "File not found" lines
        oldrc=4
        if [ "$old" = fetch_failed ] && grep -aq 'DHCP client bound' "$d/console.ts" && grep -aq 'File not found' "$d/console.ts"; then oldrc=0; fi
        check "$cap: old verdict=$old rc=$oldrc; new boot_verdict=$(hs "$new" | field boot_verdict) verdict=$(hs "$new" | field verdict) rc=$rcn" \
            eval '[ "$(hs "$new" | field boot_verdict)" = "$old" ] && [ "$rcn" = "$oldrc" ] && [ "$(hs "$new" | field verdict)" = probe_ok ]'
    else
        # the boot verdict is the old runner's; the run's verdict is not: both
        # captures end "gl_test: all: 1 of 38 cases failed", which the old
        # runner called done and the one verdict rule (gl_test_set_verdict,
        # 2026-10-04) calls failed, as the i.MX8MP's CASE record of a set does
        check "$cap: old verdict=$old; new boot_verdict=$(hs "$new" | field boot_verdict), verdict=$(hs "$new" | field verdict) (1 of 38 failed) result=$(hs "$new" | field result) rc=$rcn" \
            eval '[ "$(hs "$new" | field boot_verdict)" = "$old" ] && [ "$old" = done ] && [ "$(hs "$new" | field verdict)" = failed ] &&
                  [ "$rcn" = 4 ] && [ "$(hs "$new" | field result)" = legacy:gl_test_all ]'
    fi
    echo "        old: $(printf "%s" "$oldline" | cut -c1-110)..."
    echo "        new: $new"
done 3<<'CAPS'
rtiproof rtiproof-691c3e985b1f068d-1791013366 0
selfarm selfarmC-f047d34c0b11cb05-1791013634 0
probe probe-none-1791009398 1
CAPS

# the same captures through the eMMC route: U-Boot's ext4load line in place of
# the TFTP lines (the rest of each capture unchanged)
d="$S/am62pm/20261003-1200-selfarm-0123abcd"
mkrun "$d" board=am62p boot=uboot-mmc name=selfarm token=selfarmC-f047d34c0b11cb05-1791013634 probe=0 back=1 t_reboot=100 t_back=170
# (lines 55-72: the network bring-up, DHCP and TFTP between "cleared" and the byte count)
sed -E '55,72d; s/ Bytes transferred = ([0-9]+) .*/ \1 bytes read in 360 ms (43 MiB\/s)/' \
    "$TD/am62p-netboot-selfarm-20261003.uart.ts" > "$d/console.ts"
check "am62p uboot-mmc, the selfarm capture with ext4load's line: boot_verdict done, verdict failed (1 of 38), as over TFTP" \
    eval 'grep -q " 16234368 bytes read in " "$d/console.ts" && ! grep -q "TFTP from" "$d/console.ts" &&
          says am62p "$d" "rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all"'
d="$S/am62pm/20261003-1200-probe-probe"
mkrun "$d" board=am62p boot=uboot-mmc name=probe token=probe-none-1791009398 probe=1 back=1 t_reboot=100 t_back=170
sed -E '55,73d; s/yakogl-netboot: fetch failed, booting Linux/yakogl-netboot: mmc load failed, booting Linux/' \
    "$TD/am62p-netboot-probe-20261003.uart.ts" > "$d/console.ts"
check "am62p uboot-mmc probe: U-Boot's 'mmc load failed' line -> boot_verdict load_failed, probe_ok rc 0" \
    eval 'grep -q "mmc load failed" "$d/console.ts" && ! grep -q "DHCP client" "$d/console.ts" &&
          says am62p "$d" "rc=0 verdict=probe_ok boot=uboot-mmc row boot_verdict=load_failed"'
sed -i 's/mmc load failed/fetch failed/' "$d/console.ts"
check "am62p uboot-mmc probe without the 'mmc load failed' line: probe_failed (TFTP's line is not evidence for the eMMC)" \
    says am62p "$d" "verdict=probe_failed"
d="$S/imxm/20261003-1200-m1-0123abcd"
mkrun "$d" board=imx8mp boot=uboot-mmc name=m1 probe=0 back=1 up=40 t_reboot=100 t_back=200 "rec0=00000000 00000000 00000000 00000000"
echo "594b0202 00000001 00000001 00000000" > "$d/snvs.txt"
check "imx8mp uboot-mmc: an APP pass record after the cycle -> done, a row, boot_verdict cycled, no tftp field" \
    eval 'says imx8mp "$d" "rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:APP" && ! says imx8mp "$d" "tftp="'
echo "00000000 00000000 00000000 00000000" > "$d/snvs.txt"
check "imx8mp uboot-mmc: the record still the cleared one -> no_record rc 4" says imx8mp "$d" "rc=4 verdict=no_record"
mkrun "$d" board=imx8mp boot=uboot-mmc name=probe probe=1 back=1 up=40 "rec0=00000000 00000000 00000000 00000000"
check "imx8mp uboot-mmc probe: back, the one-shot cleared, the record untouched -> probe_ok rc 0" says imx8mp "$d" "rc=0 verdict=probe_ok"
mkrun "$d" board=imx8mp boot=uboot-mmc name=probe probe=1 back=1 rc_cycle=6 up=40 "rec0=00000000 00000000 00000000 00000000"
check "imx8mp uboot-mmc probe: yako_once still set after the cycle (the hook never ran) -> not ok, rc 6" \
    says imx8mp "$d" "rc=6 verdict=probe_failed"
# the Verdin iMX95: the same verdicts from the BBM record (bbm.txt), and from
# the console's yk-record lines when the kernel had no raw interface
d="$S/imx95/20261121-1200-v1-0123abcd"
mkrun "$d" board=imx95 boot=uboot-mmc name=v1 probe=0 back=1 up=40 t_reboot=100 t_back=200 "rec0=00000000 00000000 00000000 00000000"
echo "594b0201 00000001 00000078 00000007" > "$d/bbm.txt"
check "imx95 uboot-mmc: an APP pass record in bbm.txt -> done, a row, boot_verdict cycled, the record shown, uptime" \
    eval 'says imx95 "$d" "rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:APP resets=absent record=594b0201,00000001,00000078,00000007 " &&
          says imx95 "$d" " uptime=40s"'
check "imx95: the i.MX8MP's snvs.txt is not the record (an APP pass there, bbm.txt cleared -> no_record)" \
    eval 'echo "594b0202 00000001 00000001 00000000" > "$d/snvs.txt"; echo "00000000 00000000 00000000 00000000" > "$d/bbm.txt";
          says imx95 "$d" "rc=4 verdict=no_record"'
echo "594b0201 00000002 00000001 00000000" > "$d/bbm.txt"
check "imx95 uboot-mmc: an APP fail record -> failed rc 4" says imx95 "$d" "rc=4 verdict=failed"
rm -f "$d/bbm.txt" "$d/snvs.txt"
check "imx95 uboot-mmc: no record read and no console -> no_record rc 4" says imx95 "$d" "rc=4 verdict=no_record"
printf '%s\n' "12:00:01 verdin_imx95: WDOG3 armed: CS 0x00002120" "12:00:09 yk-record: 594b0201 00000001 00000078 00000007" > "$d/console.txt"
mkrun "$d" board=imx95 boot=uboot-mmc name=v1 probe=0 back=1 up=40 t_reboot=100 t_back=200 "rec0=00000000 00000000 00000000 00000000" "rec0=" \
    "rec_sink=console only: imx95_bbm_record: no SCMI raw interface"
check "imx95 uboot-mmc without the raw interface: the console's yk-record line -> done" \
    says imx95 "$d" "rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:APP"
d="$S/imx95/20261121-1200-probe-probe"
mkrun "$d" board=imx95 boot=uboot-mmc name=probe probe=1 back=1 up=40 "rec0=00000000 00000000 00000000 00000000"
echo "00000000 00000000 00000000 00000000" > "$d/bbm.txt"
check "imx95 uboot-mmc probe: back, the one-shot cleared, the record untouched -> probe_ok rc 0" says imx95 "$d" "rc=0 verdict=probe_ok"
d="$S/imx95/20261121-1200-t1-0123abcd"
mkrun "$d" board=imx95 boot=uboot-tftp name=t1 probe=0 back=1 up=40 t_reboot=100 t_back=200 "rec0=00000000 00000000 00000000 00000000"
echo "1791000000.000 tftp: done peer=x file=yakogl/t1.bin bytes=4194304 sha256=0 seconds=1.500 mib_per_s=2.7" > "$d/tftp.txt"
echo "594b0201 00000001 00000078 00000007" > "$d/bbm.txt"
check "imx95 uboot-tftp: fetched (the server's log) and an APP pass -> done, tftp=done:4194304B/1.500s" \
    says imx95 "$d" "rc=0 verdict=done boot=uboot-tftp row boot_verdict=fetched result=record:APP .* tftp=done:4194304B/1.500s uptime=40s"

# the iMX95 typed one-shot (route=typed): tools/imx95_uboot_console.py's scan of
# console.ts is boot_verdict; the record is bbm.txt or the console's yk-record:
# lines; a glmark2 run (end_re) needs its score line too
mkts() { # mkts FILE LINE...: console.ts rows "<unix time> <line>", one second apart; @PRE95, @GO95 and @END95 stand for their lines
    local f=$1 t=1795000000 x
    shift
    : > "$f"
    for x in "$@"; do
        case "$x" in
        @PRE95) mkts_rows "$SPL95" "$UB95" 'Net:   eth0: ethernet@4ccb0000' 'Hit any key to stop autoboot:  0 ' 'Verdin iMX95 # if ext4size mmc 0:2 /var/yakogl/once-x.bin' ;;
        @GO95) mkts_rows 'vi95z: loaded 400000' 'md5 for d0000000 ... d03fffff ==> 0123456789abcdef0123456789abcdef' \
            'Verdin iMX95 # echo vi95z: go 0xd0000000; dcache off; icache flush; go 0xd0000000' 'vi95z: go 0xd0000000' \
            'verdin_imx95: WDOG3 armed: CS 0x00002900 -> 0x000021a1 (on), TOVAL 0x400 -> 0xea60, 60 s' '*** Booting Zephyr OS build v4.0 ***' ;;
        @END95) mkts_rows 'verdin_imx95: done: PSCI SYSTEM_RESET at 15677 ms' "$SPL95" "$UB95" 'Net:   eth0: ethernet@4ccb0000' 'Starting kernel ...' ;;
        *) mkts_rows "$x" ;;
        esac
    done
}
mkts_rows() { # the rows of the mkts call running: mkts_rows LINE...
    local x
    for x in "$@"; do echo "$t.000 $x" >> "$f"; t=$((t + 1)); done
}
SPL95='U-Boot SPL 2024.04-7.8.0+git.b7c747d8c084 (Jan 01 2025 - 00:00:00 +0000)'
UB95='U-Boot 2024.04-7.8.0+git.b7c747d8c084 (Jan 01 2025 - 00:00:00 +0000)'
d="$S/imx95/20261128-1200-o1-0123abcd"
mkrun "$d" board=imx95 boot=uboot-mmc route=typed name=o1 probe=0 back=1 up=40 t_reboot=100 t_back=200 "rec0=00000000 00000000 00000000 00000000"
mkts "$d/console.ts" @PRE95 @GO95 'gl_test: all: 0 of 50 cases failed (50 passed; 0 timed out)' @END95
echo "594b0201 00000001 00000078 00000007" > "$d/bbm.txt"
check "imx95 typed: go, armed, the image's end, Linux from a new cycle, an APP pass in bbm.txt -> done, boot_verdict done, uptime" \
    says imx95 "$d" "rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:APP .* uptime=40s"
rm -f "$d/bbm.txt"
mkrun "$d" board=imx95 boot=uboot-mmc route=typed name=o1 probe=0 back=1 up=40 t_reboot=100 t_back=200 "rec0=" \
    "rec_sink=console only: imx95_bbm_record: no SCMI raw interface"
mkts "$d/console.ts" @PRE95 @GO95 'yk-record: 594b0201 00000001 00000078 00000007' @END95
python3 -I -c 'import sys,time
for r in open(sys.argv[1]):
    t, _, x = r.rstrip("\n").partition(" ")
    print(time.strftime("%H:%M:%S", time.localtime(int(float(t)))), x)' "$d/console.ts" > "$d/console.txt"
check "imx95 typed, no raw interface: the console's yk-record line -> done" \
    says imx95 "$d" "rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:APP"
mkts "$d/console.ts" @PRE95 'vi95z: refused: /var/yakogl/once-x.bin missing, 0x20000000 bytes or more, or not loaded' 'Starting kernel ...'
: > "$d/console.txt"
check "imx95 typed: U-Boot's load line refused -> refused rc 4" says imx95 "$d" "rc=4 verdict=refused boot=uboot-mmc row boot_verdict=refused"
mkts "$d/console.ts" "$SPL95" "$UB95" 'Net:   eth0: ethernet@4ccb0000' 'Starting kernel ...'
check "imx95 typed: the prompt never caught -> no_prompt rc 4" says imx95 "$d" "rc=4 verdict=no_prompt"
mkts "$d/console.ts" @PRE95 @GO95 "$SPL95" "$UB95" 'Starting kernel ...'
check "imx95 typed: a new cycle after go without the image's end -> watchdog_reset rc 4" says imx95 "$d" "rc=4 verdict=watchdog_reset"
mkrun "$d" board=imx95 boot=uboot-mmc route=typed name=o1 probe=0 back=0 rc_cycle=5 t_reboot=100 t_back=2000 "rec0=00000000 00000000 00000000 00000000"
check "imx95 typed: Linux never answered ssh -> no_answer rc 5" says imx95 "$d" "rc=5 verdict=no_answer"
d="$S/imx95/20261128-1200-gm1-0123abcd"
mkrun "$d" board=imx95 boot=uboot-mmc route=typed name=gm1 probe=0 back=1 up=40 t_reboot=100 t_back=1600 "rec0=" \
    "rec_sink=console only: imx95_bbm_record: no SCMI raw interface" "end_re=glmark2: score [0-9]+: "
mkts "$d/console.ts" @PRE95 @GO95 @END95
check "imx95 typed glmark2: the image ended without its score line -> no_result rc 4" says imx95 "$d" "rc=4 verdict=no_result boot=uboot-mmc row boot_verdict=no_result"
mkts "$d/console.ts" @PRE95 @GO95 'glmark2: score 195: 33 scenes, 0 failed' 'yk-record: 594b0201 00000001 00000078 00000007' @END95
python3 -I -c 'import sys,time
for r in open(sys.argv[1]):
    t, _, x = r.rstrip("\n").partition(" ")
    print(time.strftime("%H:%M:%S", time.localtime(int(float(t)))), x)' "$d/console.ts" > "$d/console.txt"
check "imx95 typed glmark2: the score line and a pass record -> done" says imx95 "$d" "rc=0 verdict=done boot=uboot-mmc row boot_verdict=done"
d="$S/imx95/20261128-1200-probe-probe"
mkrun "$d" board=imx95 boot=uboot-mmc route=typed name=probe probe=1 back=1 up=40 t_reboot=100 t_back=200 "rec0=00000000 00000000 00000000 00000000"
mkts "$d/console.ts" @PRE95 'vi95z: refused: /var/yakogl/once-x.bin missing, 0x20000000 bytes or more, or not loaded' 'Starting kernel ...'
echo "00000000 00000000 00000000 00000000" > "$d/bbm.txt"
check "imx95 typed probe: the missing file refused at the prompt, Linux back, the record untouched -> probe_ok rc 0" says imx95 "$d" "rc=0 verdict=probe_ok"
mkts "$d/console.ts" "$SPL95" "$UB95" 'Starting kernel ...'
check "imx95 typed probe: the prompt never caught -> probe_failed rc 4" says imx95 "$d" "rc=4 verdict=probe_failed"

# a live run derives console.txt from the bridge's console.ts (board.sh's own console_from_ts)
BO=1 # the checks from here load board.sh functions: bash only
evalb "$(sed -n '/^console_from_ts() {/,/^}/p' "$B")"
RD="$S/am62p/20261003-1200-rtiproof-0123abcd"
console_from_ts
check "console_from_ts: one 'HH:MM:SS line' per console.ts row, the verdict unchanged with it" \
    eval '[ "$(wc -l < "$RD/console.txt")" = "$(wc -l < "$RD/console.ts")" ] &&
          grep -qE "^[0-9]{2}:[0-9]{2}:[0-9]{2} gl_test: all: 1 of 38" "$RD/console.txt" &&
          says am62p "$RD" "rc=4 verdict=failed .*result=legacy:gl_test_all"'

BO=0
echo "== 3b. i.MX8MP SNVS records: board.sh's verdict against the old netboot runner's (old-runner-outputs.txt)"
gold "imx8mp netboot runner: verdict <w0..w3>" > "$S/gold-verdict.txt"
i=0
while read -r w0 w1 w2 w3 ov orc; do
    i=$((i + 1))
    old="$ov $orc"
    for boot in uboot-tftp kexec-dev; do
        d="$S/imx/$boot/20261003-1200-r$i-0123abcd"
        mkrun "$d" board=imx8mp "boot=$boot" "name=r$i" probe=0 back=1 lost=3 up=40 t_reboot=100 t_back=200 \
            "rec0=00000000 00000000 00000000 00000000"
        echo "$w0 $w1 $w2 $w3" > "$d/snvs.txt"
        echo "1791000000.000 tftp: done peer=192.0.2.3:1024 file=yakogl/r$i.bin bytes=1048576 sha256=0 seconds=0.900 mib_per_s=1.1" > "$d/tftp.txt"
        new=$(BOARD_BOOT=$boot "$B" imx8mp tally "$d" | head -1)
        check "$boot $w0 $w1 $w2 $w3: old '$old'; new verdict=$(hs "$new" | field verdict) rc=$(hs "$new" | field rc)" \
            eval '[ "verdict=$(hs "$new" | field verdict) rc=$(hs "$new" | field rc)" = "$old" ]'
        [ "$i" = 3 ] && echo "        new: $new"
    done
done < "$S/gold-verdict.txt"
check "kexec-dev says DEV and never a row" grep -q " DEV .*never a row" <<HS
$new
HS
# the Armadillo-X2: the same record (w3 is not stored there: 00000000), kexec-dev only
d="$S/x2/20261106-1200-app-0123abcd"
mkrun "$d" board=x2 boot=kexec-dev name=app probe=0 back=1 lost=3 up=40 t_reboot=100 t_back=200 "rec0=00000000 00000000 00000000 00000000"
echo "594b0202 00000001 00000001 00000000" > "$d/snvs.txt"
check "x2 kexec-dev: an APP pass record after the jump -> done, DEV, boot_verdict complete" \
    says x2 "$d" "rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:APP .*never a row"
check "x2 kexec-dev: no console -> resets=unread (the record has no reset field), never absent or 0" \
    eval 'says x2 "$d" "rc=0 verdict=done .* resets=unread " && ! says x2 "$d" " resets=absent " && ! says x2 "$d" " resets=0 "'
printf '%s\n' "$X2_UP" "$X2_REC1" "$X2_REC2" > "$d/console.txt"
check "x2 kexec-dev: a pass record and a console with one GC7000UL recovery -> done_with_resets resets=1 rc 4" \
    says x2 "$d" "rc=4 verdict=done_with_resets .* resets=1 "
printf '%s\n' "$X2_UP" > "$d/console.txt"
check "x2 kexec-dev: a pass record and a console from the bring-up with no recovery -> done resets=0" \
    says x2 "$d" "rc=0 verdict=done .* resets=0 "
rm -f "$d/console.txt"
echo "00000000 00000000 00000000 00000000" > "$d/snvs.txt"
check "x2 kexec-dev: the record still the cleared one, no console -> no_record rc 4" says x2 "$d" "rc=4 verdict=no_record"
printf '10:00:01 gl_test: all: 0 of 40 cases failed (40 passed; 0 timed out; first failure case -1 at index -1)\n' > "$d/console.txt"
check "x2 kexec-dev: no record but the captured console's gl_test set line -> done, result=legacy:gl_test_all" \
    says x2 "$d" "rc=0 verdict=done .*result=legacy:gl_test_all"
mkrun "$d" board=x2 boot=kexec-dev name=app probe=0 back=1 up=40 t_reboot=100 t_back=200 "rec0=00000000 00000000 00000000 00000000"
check "x2 kexec-dev: the ping never lost (no jump) -> no_jump rc 4" says x2 "$d" "rc=4 verdict=no_jump"
mkrun "$d" board=x2 boot=kexec-dev name=app probe=0 lost=3 rc_cycle=5 t_reboot=100
check "x2 kexec-dev: Linux not back -> not_back rc 5" says x2 "$d" "rc=5 verdict=not_back"
# a run refused before its reboot (run_refused, #6838): its exit code and its
# message, never "the board did not come back"; a run that rebooted is not one
mkrun "$d" board=x2 boot=kexec-dev name=app probe=0 refused_rc=3 "refused=the board is leased to another run and LOCK_WAIT ran out: holder=other:1"
check "x2 kexec-dev: refused before the jump (refused_rc 3, no t_reboot) -> refused rc 3, the message on its own line, exit code 3" \
    eval 'says x2 "$d" "rc=3 verdict=refused boot=kexec-dev DEV boot_verdict=refused result=none .*never a row" &&
          says x2 "$d" "^  refused: the board is leased to another run and LOCK_WAIT ran out: holder=other:1$" &&
          { "$B" x2 tally "$d" > /dev/null 2>&1; [ $? = 3 ]; }'
mkrun "$d" board=x2 boot=kexec-dev name=app probe=0 refused_rc=2 "refused=no image"
check "x2 kexec-dev: refused with exit code 2 -> refused rc 2" says x2 "$d" "rc=2 verdict=refused "
mkrun "$d" board=x2 boot=kexec-dev name=app probe=0 lost=3 rc_cycle=5 t_reboot=100 refused_rc=3 "refused=a later refusal"
check "x2 kexec-dev: a refusal in a run that jumped (t_reboot) is not read: Linux not back stays not_back rc 5" \
    eval 'says x2 "$d" "rc=5 verdict=not_back" && ! says x2 "$d" "refused"'
mkrun "$d" board=x2 boot=kexec-dev name=app probe=0
check "x2 kexec-dev: meta.txt alone, no refusal kept -> not_back rc 5 (unchanged)" says x2 "$d" "rc=5 verdict=not_back"
# the TFTP and boot verdicts the old netboot runner gave without a record (its step 9)
d="$S/imx/x/20261003-1200-nr-0123abcd"
mkrun "$d" board=imx8mp boot=uboot-tftp name=nr probe=0 back=1 up=40 "rec0=00000000 00000000 00000000 00000000"
check "imx8mp: no TFTP line for the token -> no_request rc 4" says imx8mp "$d" "rc=4 verdict=no_request"
echo "1791000000.000 tftp: done peer=x file=yakogl/nr.bin bytes=10 sha256=0 seconds=0.1 mib_per_s=0" > "$d/tftp.txt"
echo "00000000 00000000 00000000 00000000" > "$d/snvs.txt"
check "imx8mp: fetched, the record still the cleared one -> no_record rc 4" says imx8mp "$d" "rc=4 verdict=no_record"
mkrun "$d" board=imx8mp boot=uboot-tftp name=nr probe=0 rc_cycle=5 up=4000 "rec0=00000000 00000000 00000000 00000000"
check "imx8mp: the same Linux still up -> no_reboot rc 5" says imx8mp "$d" "rc=5 verdict=no_reboot"
mkrun "$d" board=imx8mp boot=uboot-tftp name=probe probe=1 back=1 up=40 "rec0=00000000 00000000 00000000 00000000"
echo "1791000000.000 tftp: refused peer=x file=yakogl/p.bin cause=not_found" > "$d/tftp.txt"
check "imx8mp probe: not_found and the record untouched -> probe_ok rc 0" says imx8mp "$d" "rc=0 verdict=probe_ok"

echo "== 3c. Pi 4 records (29460f96 full tree): board.sh's verdict against the old tryboot runner's end-line rule"
# what the old runner's END_RE said for each record (complete = end line seen and Linux back)
endsec="pi4 tryboot runner: end line seen (its END_RE on the record): TF XT GT21 TF-without-its-end-lines"
check "old-runner-outputs.txt has the end-line section (4 records)" [ "$(gold "$endsec" | grep -c .)" = 4 ]
for L in TF XT GT21; do
    d="$S/pi4/full/20261003-1300-$L-0123abcd"
    mkrun "$d" board=pi4 boot=tryboot "name=$L" probe=0 back=1 t_reboot=100 t_back=370
    cp "$TD/pi4-tryboot-$L-29460f96.console.txt" "$d/console.txt"
    oldend=$(gold "$endsec" | awk -v l="$L" '$1 == l { print $2 }')
    new=$("$B" pi4 tally "$d" | head -1)
    check "$L: old end line seen=$oldend, Linux back (old runner: complete, rc 0); new verdict=$(hs "$new" | field verdict) result=$(hs "$new" | field result) resets=$(hs "$new" | field resets) rc=$(hs "$new" | field rc)" \
        eval '[ "$oldend" = 1 ] && [ "$(hs "$new" | field verdict)" = done ] && [ "$(hs "$new" | field rc)" = 0 ] && [ "$(hs "$new" | field resets)" = 0 ]'
done
# the same record captured through a serial bridge (BOARD_UART=host:port):
# console.ts rows "<unix time> line", console.txt derived by board.sh's own
# console_from_ts, line for line the device capture's, and the same verdict.
# The rows are made by python3, as console_from_ts reads them: gawk (mktime)
# is not on every gate host, and a missing gawk failed these two checks on
# hosts with only mawk (2026-10-12).
d="$S/pi4/bridge/20261003-1300-GT21-0123abcd"
mkrun "$d" board=pi4 boot=tryboot name=GT21 probe=0 back=1 t_reboot=100 t_back=370
python3 - "$TD/pi4-tryboot-GT21-29460f96.console.txt" > "$d/console.ts" <<'EOF'
import calendar, sys
# "HH:MM:SS line" -> "<unix time of 2026-10-03 HH:MM:SS UTC>.<row % 1000> line"
for n, line in enumerate(open(sys.argv[1], "rb"), 1):
    line = line.rstrip(b"\n")
    hms, _, rest = line.partition(b" ")
    h, m, s = (int(x) for x in hms.split(b":"))
    t = calendar.timegm((2026, 10, 3, h, m, s, 0, 0, 0))
    sys.stdout.buffer.write(b"%d.%03d %s\n" % (t, n % 1000, rest))
EOF
BO=1 # console_from_ts is board.sh's (bash)
mine && RD=$d TZ=UTC console_from_ts
same "pi4 bridge capture: console.txt derived from console.ts equals the device capture's" "$TD/pi4-tryboot-GT21-29460f96.console.txt" "$d/console.txt"
check "pi4 bridge capture: the same verdict as the device capture (done rc 0)" says pi4 "$d" "rc=0 verdict=done"
check "reterminal (and cm4) tally of the same record: the pi4's verdict, the line names the board and measured_on=reTerminal(CM4)" \
    eval 'says reterminal "$d" "^board.sh reterminal GT21 rc=0 verdict=done .* measured_on=reTerminal(CM4)$" &&
          says cm4 "$d" "^board.sh reterminal GT21 rc=0 verdict=done .* measured_on=reTerminal(CM4)$"'
BO=0
# a bridge capture holds the Linux shutdown and the lines after the end line:
# row E of the a27d69c0 tree (2026-10-10), whose live verdict was no_end_line
# though its console has both end lines ("plain | grep -q" under pipefail,
# racing its last write). Replayed with SIGPIPE ignored, as a runner started
# from a Python parent has it (EPIPE then fails the writer), ten times.
d="$S/pi4/bridge/20261010-1846-E-d54677f9"
mkrun "$d" board=pi4 boot=tryboot name=E probe=0 back=1 t_reboot=1791625623 t_back=1791625920
cp "$TD/pi4-tryboot-E-a27d69c0.uart.ts" "$d/console.ts"
RD=$d console_from_ts
bad=0
for i in 1 2 3 4 5 6 7 8 9 10; do
    o=$(python3 -c 'import os, signal, sys; signal.signal(signal.SIGPIPE, signal.SIG_IGN); os.execv(sys.argv[1], sys.argv[1:])' "$B" pi4 tally "$d" 2>&1 | head -1)
    hs "$o" | grep -q "rc=0 verdict=done .*result=legacy:" || bad=$((bad + 1))
done
check "pi4 bridge capture E (a27d69c0): verdict done in 10 of 10 tallies with SIGPIPE ignored ($bad not)" [ "$bad" = 0 ]
# deterministic: the end line followed by far more than a pipe's worth (64 KiB)
d="$S/pi4/tail/20261003-1300-TFtail-0123abcd"
mkrun "$d" board=pi4 boot=tryboot name=TFtail probe=0 back=1
{ cat "$TD/pi4-tryboot-TF-29460f96.console.txt"
  for i in $(seq 4000); do printf '12:00:00 [  OK  ] Stopped unit-%04d.service - a Linux line after the end\n' "$i"; done; } > "$d/console.txt"
# (with SIGPIPE ignored the cut-short writer also complains on stderr; the
# tally must print its verdict line and nothing else)
o=$(python3 -c 'import os, signal, sys; signal.signal(signal.SIGPIPE, signal.SIG_IGN); os.execv(sys.argv[1], sys.argv[1:])' "$B" pi4 tally "$d" 2>&1 >/dev/null)
check "pi4: the end line followed by 4000 more lines (> 64 KiB) is still the end: done, and nothing on stderr with SIGPIPE ignored" \
    eval 'says pi4 "$d" "rc=0 verdict=done" && [ -z "$o" ]'
d="$S/pi4/cut/20261003-1300-TFcut-0123abcd"
mkrun "$d" board=pi4 boot=tryboot name=TFcut probe=0 back=1
grep -v -e 'deqp: summary' -e 'v3d_deqp: build' "$TD/pi4-tryboot-TF-29460f96.console.txt" > "$d/console.txt"
oldend=$(gold "$endsec" | awk '$1 == "TFcut" { print $2 }')
check "TF without its end lines: old end line seen=$oldend (rc 1, partial); new no_end_line rc 4" \
    eval '[ "$oldend" = 0 ] && says pi4 "$d" "rc=4 verdict=no_end_line"'
mkrun "$d" board=pi4 boot=tryboot name=TFcut probe=0 back=0
check "Linux not back: old rc 1 'look at the board'; new not_back rc 5" says pi4 "$d" "rc=5 verdict=not_back"
f="$S/pi4/full/20261003-1300-TF-0123abcd/console.txt"
printf '12:00:00 osal(v3d): job 7: GPU reset (recovery 1)\n' >> "$f"
check "a GPU reset line turns done into done_with_resets (never a clean pass)" \
    says pi4 "${f%/*}" "verdict=done_with_resets .*resets=1"
sed -i '$d' "$f"
d="$S/pi4/yk/20261003-1300-yk-0123abcd"
mkrun "$d" board=pi4 boot=tryboot name=yk probe=0 back=1
printf '12:00:00 yk-record: 594b0e13 00000000 000012e8 00000000\n12:00:01 v3d_gl_test RECORD end, build x\n' > "$d/console.txt"
d2="$S/pi4/fp/20261003-1300-fp-0123abcd"
mkrun "$d2" board=pi4 boot=tryboot name=fp probe=0 back=1
printf '12:00:00 yk-record: 594b0f01 1a2b3c4d 00000002 04000258\n' > "$d2/console.txt"
check "a lone FINGERPRINT record is no result and no end: no_end_line" says pi4 "$d2" "verdict=no_end_line"
printf '12:00:01 yk-record: 594b0601 1234abcd 5678ef01 9abc2345\n12:00:01 yk-record: 594b0f02 1a2b3c4d 00000002 04000258\n' >> "$d2/console.txt"
check "PROBES then FINGERPRINT: the verdict is the PROBES record" says pi4 "$d2" "verdict=done .*result=record:PROBES"
check "a yk-record breadcrumb wins over the legacy end line: died_after=console_lcdif_read" \
    says pi4 "$d" "verdict=died_after=console_lcdif_read .*result=record:STAGE"
# a GLMARK2 record (the Pi 4's of 2026-10-03, ddd58c27): the unsupported
# scenes are their own count beside the verdict, never folded into it
d3="$S/pi4/gm2/20261003-2309-glmark2-0123abcd"
mkrun "$d3" board=pi4 boot=tryboot name=glmark2 probe=0 back=1
printf '23:16:00 glmark2: score 201: 29 scenes ran, 0 failed, 4 unsupported (33 list entries)\n23:16:00 yk-record: 594b1201 000000c9 021d0004 03200258\n' > "$d3/console.txt"
check "a GLMARK2 record: the verdict line says unsupported=4 beside the result" \
    says pi4 "$d3" "result=record:GLMARK2 .* unsupported=4"

# The record's own status (yakogl-tools record --line status=): a pass or a
# kind without one is done, a fail is failed (rc 4), an undefined value is
# bad_record. Each on the console (Pi 4) and in the SNVS (i.MX8MP).
st=0
while read -r want rc w0 w1 w2 w3 what <&3; do
    st=$((st + 1))
    d="$S/pi4/st/20261003-1300-st$st-0123abcd"
    mkrun "$d" board=pi4 boot=tryboot "name=st$st" probe=0 back=1
    printf '12:00:00 yk-record: 594b0401 ff403f80 35706c4e 04000258\n12:00:00 yk-record: %s %s %s %s\n' \
        "$w0" "$w1" "$w2" "$w3" > "$d/console.txt"
    check "pi4 console, PICTURE then $what: verdict=$want rc=$rc" says pi4 "$d" "rc=$rc verdict=$want .*result=record:"
    d="$S/imx/st/20261003-1200-st$st-0123abcd"
    mkrun "$d" board=imx8mp boot=uboot-tftp "name=st$st" probe=0 back=1 lost=3 up=40 t_reboot=100 t_back=200 \
        "rec0=00000000 00000000 00000000 00000000"
    echo "$w0 $w1 $w2 $w3" > "$d/snvs.txt"
    echo "1791000000.000 tftp: done peer=192.0.2.3:1024 file=yakogl/st$st.bin bytes=1048576 sha256=0 seconds=0.900 mib_per_s=1.1" > "$d/tftp.txt"
    check "imx8mp SNVS, $what: verdict=$want rc=$rc" says imx8mp "$d" "rc=$rc verdict=$want "
done 3<<'EOF_ST'
done 0 594b0202 00000001 00000001 00000000 APP status 1 (pass)
failed 4 594b0202 00000602 00000001 00000000 APP status 2 (fail, the triangle's check failure 6)
done 0 594b0601 08420882 00210842 98080883 PROBES tag 1 (pass)
failed 4 594b0602 08420882 00210842 98080883 PROBES tag 2 (fail)
bad_record 4 594b0202 00000003 00000001 00000000 APP status 3 (undefined)
done 0 594b010e ffff0107 ffff0030 00100030 CASE_SET 48 of 48 run, case 16 skipped by name (pass)
failed 4 594b010e 002c0107 ffff002f 00100030 CASE_SET 47 of 48 run, case 16 skipped, failing 44 (fail)
bad_record 4 594b010e 002c0107 ffff0030 00100030 CASE_SET a failure named while 48 of 48 passed (inconsistent)
failed 4 594b010e 0010ff06 0000002f 00000031 CASE_SET_FAIL the earlier set form, c4ccc966 (fail)
EOF_ST

echo "== 3c2. a console capture that lost result lines: done_lossy, Lost in capture (not NoResult)"
# tools/testdata/pi4-tryboot-F1rerun2-a27d69c0.console.txt: the deqp and v3d_deqp lines of the Pi 4's
# 2026-10-10 F1 rerun (a27d69c0). The image counted 1923 cases with a result, the TCP serial bridge
# delivered 1663 (the case numbering jumps #869 -> #1130).
dl="$S/pi4/lossy/20261010-2130-F1-a27d69c0"
mkrun "$dl" board=pi4 boot=tryboot name=F1 probe=0 back=1
cp "$TD/pi4-tryboot-F1rerun2-a27d69c0.console.txt" "$dl/console.txt"
check "pi4 F1 with 260 result lines lost in capture: verdict=done_lossy rc=4 lost=260 (not done)" \
    says pi4 "$dl" "rc=4 verdict=done_lossy boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 .* lost=260$"
"$B" pi4 tally "$S/pi4/lossy" > "$S/lossy-tally.txt" 2>&1
check "the tree tally prints the Lost in capture lines with the case numbers #870-#1130 and the image's counters" \
    eval 'grep -q "Lost in capture: 260 cases" "$S/lossy-tally.txt" && grep -q "case numbers #870-#1130" "$S/lossy-tally.txt" &&
          grep -q "1923 cases begun, 1923 with a result" "$S/lossy-tally.txt"'
check "the mustpass table has a lost column of 261 and calls none of them NoResult" \
    eval 'grep -q "fragment_ops *1662 *0 *0 *0 *0 *261 *0$" "$S/lossy-tally.txt" && ! grep -q "^NoResult dEQP" "$S/lossy-tally.txt" &&
          [ "$(grep -c "^Lost dEQP" "$S/lossy-tally.txt")" = 261 ]'
check "a complete dEQP record keeps verdict=done (TF)" says pi4 "$S/pi4/full/20261003-1300-TF-0123abcd" "verdict=done "

echo "== 3c3. a dEQP session that dEQP ended itself (complete=0): done_stopped, not done"
# stopped_console COMPLETE: the console of a session of two cases, as
# driver/samples/zephyr/deqp/src/main.cpp prints it; its "done" line says
# whether dEQP went through its whole case list (1) or ended early (0).
stopped_console() {
    local c
    for c in a b; do
        printf '%s\r\n' "Test case 'dEQP-GLES2.info.$c'.." "deqp: Pass dEQP-GLES2.info.$c" '  Pass (Pass)'
    done
    printf '%s\r\n' "deqp: done: 2 passed, 0 failed, 0 not supported, 0 warnings, complete=$1" \
        'deqp: summary: 2 cases begun, 2 with a result, 0 without'
}
for bb in pi4:tryboot nanopc-t6:kexec-dev; do
    b=${bb%%:*}
    for c in 0 1; do
        d="$S/stopped/$b/20261116-0400-c$c-0123abcd"
        mkrun "$d" "board=$b" "boot=${bb#*:}" "name=c$c" probe=0 back=1 t_reboot=100 t_back=130
        stopped_console "$c" > "$d/console.txt"
    done
    check "$b: a session dEQP ended early (complete=0) is done_stopped rc 4, its summary line still the result" \
        says "$b" "$S/stopped/$b/20261116-0400-c0-0123abcd" "rc=4 verdict=done_stopped .*result=legacy:deqp_summary "
    check "$b: the same session with complete=1 is done rc 0" \
        says "$b" "$S/stopped/$b/20261116-0400-c1-0123abcd" "rc=0 verdict=done .*result=legacy:deqp_summary "
done
# a stopped session of a lossy capture: the stop is named, the lost count stays on the line
ds="$S/stopped/pi4/20261116-0400-lossy-0123abcd"
mkrun "$ds" board=pi4 boot=tryboot name=lossy probe=0 back=1 t_reboot=100 t_back=130
stopped_console 0 | sed 's/2 cases begun, 2 with a result/5 cases begun, 5 with a result/' > "$ds/console.txt"
check "pi4: a stopped session whose capture also lost 3 result lines: done_stopped with lost=3 (not done_lossy)" \
    says pi4 "$ds" "rc=4 verdict=done_stopped .* lost=3$"
"$B" pi4 tally "$S/stopped/pi4" > "$S/stopped-tally.txt" 2>&1
check "the tree tally names the stopped sessions STOPPED and the complete one not" \
    eval '[ "$(grep -c "STOPPED: dEQP ended the session early (complete=0)" "$S/stopped-tally.txt")" = 2 ]'

echo "== 3d. Pi 4 tree tally and diff against the old Pi 4 tree runner's (old-runner-outputs.txt)"
"$B" pi4 tally "$S/pi4/full" > "$S/new-tally.txt" 2>&1
P="pi4 tree runner: tally (TF, XT)"
# the per-record lines name the file: compare from ": " on, for the dEQP records
gold "$P: per-record lines from ': '" > "$S/a"
grep -E '/20261003-1300-(TF|XT)-0123abcd/console.txt: ' "$S/new-tally.txt" | sed 's/^[^:]*: //' > "$S/b"
same "per-record dEQP verdicts (deqp-uart-tally.py) equal for TF and XT" "$S/a" "$S/b"
gold "$P: recoveries lines without the name" > "$S/a"
sed -nE '/^20261003-1300-(TF|XT)-0123abcd /s/^[^ ]* *//p' "$S/new-tally.txt" > "$S/b"
same "recoveries lines equal" "$S/a" "$S/b"
# (the Pi 4 tally's stage-1 block after the table is not a table row)
sed -n '/^== mustpass:/,$p' "$S/new-tally.txt" | sed '/^== stage 1/,$d' > "$S/blk"
# The old runner tallied the whole mustpass (17,136 of it "none": groups TF and
# XT never selected). The tally is scoped to the records' case filters now, so
# the golden's result-bearing rows are the reference: every group row with a
# result, column for column, must be ours, and ours has no "none" left.
gold "$P: the mustpass block's group table" |
    awk 'NF == 7 && $1 != "group" && $1 != "TOTAL" && ($2 + $3 + $4 + $5 + $6) > 0 { print $1, $2, $3, $4, $5, $6 }' > "$S/a"
awk 'NF == 7 && $1 != "group" && $1 != "TOTAL" { print $1, $2, $3, $4, $5, $6 }' "$S/blk" > "$S/b"
same "the scoped table's rows equal the old runner's result-bearing rows (pass/fail/n.s./QW/other)" "$S/a" "$S/b"
check "the scoped table: 29 in scope (the golden's 29 with a result), TOTAL none 0, the rest outside" \
    eval 'grep -q "^== mustpass: 29 cases in these records. case filters (17136 outside them" "$S/blk" &&
          grep -qE "^TOTAL +19 +1 +9 +0 +0 +0$" "$S/blk"'
# the diff: one case of TF changed (its first Fail made Pass)
cp -r "$S/pi4/full" "$S/pi4/full2"
sed -i '0,/deqp: Fail dEQP-GLES2/s//deqp: Pass dEQP-GLES2/' "$S/pi4/full2/20261003-1300-TF-0123abcd/console.txt"
gold "pi4 tree runner: tally <B> <baseline>: the per-case diff (TF's first Fail made Pass)" | tail -n +2 > "$S/a"
"$B" pi4 diff "$S/pi4/full" "$S/pi4/full2" | sed 's/ of .* against [^:]*:/:/' > "$S/b"
tail -n +2 "$S/b" > "$S/b2"
same "per-case diff names the old runner's case, and only it" "$S/a" "$S/b2"
check "the diff counts over the scope: 1 of 29 (the old runner said 1 of 17165)" \
    grep -qx "== per-case diff: 1 of 29 mustpass cases differ" "$S/b"
check "the diff names the changed case" grep -q "Fail -> Pass" "$S/b"

echo "== 3e. i.MX8MP tree: tools/cts/log/2026-10-03-imx8mp-gles2-29460f96/results.tsv as records, board.sh against the old tree runner (old-runner-outputs.txt)"
T="$S/imxtree"
mkdir -p "$T"
cp "$S/img/imx8mp.bin" "$S/one.bin"
sha8=$(sha256sum "$S/one.bin" | cut -c1-8)
awk -v img="$S/one.bin" '/^[[:space:]]*(#|$)/ { next } { printf "e%02d\t%s\t%d\t%s\n", n, img, n, $0; n++ }' \
    "$HERE/cts/imx8mp-full-tree.txt" > "$T/tree.txt"
TAB=$(printf '\t')
crc() { "$YAKOGL_TOOLS" record crc16 "$1"; }
# nth INDEX ARG...: the ARG at INDEX (from 0)
nth() { local n=$1; shift; shift "$n"; printf '%s' "$1"; }
# one kind DEQP record per row, and the DEQP_FAILS pages (six name checks each) of the named rows
while IFS=$TAB read -r idx filt begun pass fail ns other nr names; do
    case "$idx" in \#*) continue ;; esac
    e=$(printf 'e%02d' "$idx")
    d="$T/20261003-1400-$e-$sha8"
    mkrun "$d" board=imx8mp boot=uboot-tftp "name=$e" probe=0 back=1 up=40
    first=ffff
    [ "$names" != - ] && first=$(crc "${names%%;*}")
    printf '594b0801 %04x%04x %04x%04x %s%04x\n' "$fail" "$pass" "$other" "$ns" "$first" "$begun" > "$d/snvs.txt"
    : > "$d/INDEX.txt"
    [ "$names" = - ] && continue
    set -f
    oIFS=$IFS
    IFS=';'
    set -- $names
    IFS=$oIFS
    set +f
    nn=$#
    page=0
    while [ $((page * 6)) -lt "$nn" ]; do
        ws=
        for k in 0 2 4; do
            lo=ffff
            hi=ffff
            [ $((page * 6 + k)) -lt "$nn" ] && lo=$(crc "$(nth $((page * 6 + k)) "$@")")
            [ $((page * 6 + k + 1)) -lt "$nn" ] && hi=$(crc "$(nth $((page * 6 + k + 1)) "$@")")
            ws="$ws $hi$lo"
        done
        p="$T/20261003-1400-$e-p$page-$sha8"
        mkrun "$p" board=imx8mp boot=uboot-tftp "name=$e-p$page" probe=0 back=1
        printf '594b0a%02x%s\n' "$nn" "$ws" > "$p/snvs.txt"
        : > "$p/INDEX.txt"
        page=$((page + 1))
    done
done < "$HERE/cts/log/2026-10-03-imx8mp-gles2-29460f96/results.tsv"
"$B" imx8mp tally "$T" > "$S/new-imx.txt" 2>&1
same "board.sh results.tsv equals the committed tools/cts/log/2026-10-03-imx8mp-gles2-29460f96/results.tsv" \
    "$HERE/cts/log/2026-10-03-imx8mp-gles2-29460f96/results.tsv" "$T/results.tsv"
mkdir -p "$S/prevdir"
awk -F'\t' 'BEGIN { OFS = FS } !/^#/ && $1 == 1 { $4 = 18 } { print }' "$HERE/cts/log/2026-10-03-imx8mp-gles2-29460f96/results.tsv" > "$S/prevdir/results.tsv"
gold "imx8mp tree runner: rows.md" > "$S/a"
check "old-runner-outputs.txt has the old tree runner's rows.md (29 rows)" [ "$(grep -c '^| [0-9]' "$S/a")" = 29 ]
same "rows.md: board.sh equals the old tree runner's" "$S/a" "$T/rows.md"
gold "imx8mp tree runner: TALLY" > "$S/a"
grep '^TALLY' "$S/new-imx.txt" > "$S/b"
same "the TALLY line equal: $(cat "$S/b")" "$S/a" "$S/b"
gold "imx8mp tree runner: --prev (e01 passed 18): DIFF" > "$S/a"
"$B" imx8mp diff "$S/prevdir" "$T" | sed '1s/ against .*:/:/' > "$S/b"
same "the per-row diff equal ($(tail -1 "$S/b" | sed 's/^ *//'))" "$S/a" "$S/b"
check "the diff names the changed row e01" grep -q '^  e01 now' "$S/b"

echo "== 3f. i.MX8MP GLES3 table image: known CRCs come back as case names (docs/es3/board-recipe-imx8mp.md)"
# row 5 of tools/cts/imx8mp-gles3-tree.txt as a one-image selector tree, its
# records built from the CRCs of two known cases of that table entry: what
# the image of that entry writes (deqp_snvs.c). Nothing of the GLES2 default
# may be needed: the tally must name the failures, not print crc:<hex>.
T3="$S/imx3tree"
mkdir -p "$T3"
printf 'e00\t%s\t0\tdEQP-GLES3.functional.attribute_location.*\n' "$S/one.bin" > "$T3/tree.txt"
nA=dEQP-GLES3.functional.attribute_location.bind.float
nB=dEQP-GLES3.functional.attribute_location.bind.int
cA=$(crc "$nA")
cB=$(crc "$nB")
d3="$T3/20261003-1500-e00-$sha8"
mkrun "$d3" board=imx8mp boot=uboot-tftp name=e00 probe=0 back=1 up=40
printf '594b0801 00020001 00000000 %s0003\n' "$cA" > "$d3/snvs.txt"
: > "$d3/INDEX.txt"
p3="$T3/20261003-1500-e00-p0-$sha8"
mkrun "$p3" board=imx8mp boot=uboot-tftp name=e00-p0 probe=0 back=1
printf '594b0a02 %s%s ffffffff ffffffff\n' "$cB" "$cA" > "$p3/snvs.txt"
: > "$p3/INDEX.txt"
"$B" imx8mp tally "$T3" > "$S/new-imx3.txt" 2>&1
check "GLES3 table image: the tally names both failures ($nA; $nB), no crc: left" \
    eval 'grep -qF "$nA;$nB" "$T3/results.tsv" && ! grep -q "crc:" "$T3/results.tsv"'
check "record crc on a known GLES3 check ($cA) prints its name, no list and no prefix given" \
    eval 'o=$("$YAKOGL_TOOLS" record crc "$cA") && hs "$o" | grep -qxF "$nA"'
check "the decoded GLES3 row record names its first fail ($nA)" \
    eval 'o=$("$YAKOGL_TOOLS" record 594b0801 00020001 00000000 "${cA}0003") && hs "$o" | grep -qF "$nA"'

echo "== 3g. Armadillo-X2 tree: three-word records (LPGPR1..3, w3 never stored) decoded without a w3"
# the record of the same one-image selector tree on the X2: snvs.txt holds three words,
# a DEQP row record without its begun count (derived from the other four) and DEQP_FAILS
# pages of four names; no case is claimed to have begun without a result
TX="$S/x2tree"
mkdir -p "$TX"
printf 'e00\t%s\t0\tdEQP-GLES3.functional.attribute_location.*\n' "$S/one.bin" > "$TX/tree.txt"
x2n="float int ivec2 ivec3 ivec4"
xc0=; xc1=; xc2=; xc3=; xc4=
xi=0
for k in $x2n; do eval "xc$xi=\$(crc \"dEQP-GLES3.functional.attribute_location.bind.$k\")"; xi=$((xi + 1)); done
dx="$TX/20261106-1500-e00-$sha8"
mkrun "$dx" board=x2 boot=kexec-dev name=e00 probe=0 back=1 up=40
printf '594b0801 00050003 00000000\n' > "$dx/snvs.txt"
: > "$dx/INDEX.txt"
for pg in 0 1; do
    px="$TX/20261106-1500-e00-p$pg-$sha8"
    mkrun "$px" board=x2 boot=kexec-dev name=e00-p$pg probe=0 back=1
    if [ "$pg" = 0 ]; then printf '594b0a05 %s%s %s%s\n' "$xc1" "$xc0" "$xc3" "$xc2" > "$px/snvs.txt"
    else printf '594b0a05 ffff%s ffffffff\n' "$xc4" > "$px/snvs.txt"; fi
    : > "$px/INDEX.txt"
done
"$B" x2 tally "$TX" > "$S/new-x2.txt" 2>&1
check "x2 tally: begun is the sum (8), no-result is '-' (not 0), the five failing names come from two pages of four"     eval 'grep -qP "^0\tdEQP-GLES3.functional.attribute_location.\*\t8\t3\t5\t0\t0\t-\t" "$TX/results.tsv"'
check "x2 tally: all five names in results.tsv, none as crc:"     eval 'for k in $x2n; do grep -qF "dEQP-GLES3.functional.attribute_location.bind.$k" "$TX/results.tsv" || exit 1; done; ! grep -q "crc:" "$TX/results.tsv"'
check "x2 tally: the TALLY line has no-result 0 from the '-' (absent is not counted)" grep -q '^TALLY (1 entries): begun 8 passed 3 failed 5 notsup 0 other 0 noresult 0' "$S/new-x2.txt"
check "record --words 3 on that row prints w3 as '-', the line says begun=derived" \
    eval 'o=$("$YAKOGL_TOOLS" record --words 3 594b0801 00050003 00000000) && hs "$o" | grep -q " -$" &&
          o=$("$YAKOGL_TOOLS" record --words 3 --line 594b0801 00050003 00000000) && hs "$o" | grep -q "begun=derived tally=3,5,0,0,8"'
# the page count is page 0's own (its w0 low byte counts a Fail and any other status
# alike): e01 has no Fail and one other status, e02 lost its second page, e03 is e00 as
# a run directory before 15e7d174 wrote it (a stand-in fourth word 00000000, row and pages)
TY="$S/x2tree2"
mkdir -p "$TY"
printf 'e0%s\t%s\t%s\tdEQP-GLES3.functional.attribute_location.*\n' 1 "$S/one.bin" 1 2 "$S/one.bin" 2 3 "$S/one.bin" 3 > "$TY/tree.txt"
xpage() { mkrun "$TY/20261106-1600-$1-$sha8" board=x2 boot=kexec-dev "name=$1" probe=0 back=1 lost=3 up=40; echo "$2" > "$TY/20261106-1600-$1-$sha8/snvs.txt"; : > "$TY/20261106-1600-$1-$sha8/INDEX.txt"; }
xpage e01 '594b0801 00000002 00010000'
xpage e01-p0 "594b0a01 ffff$xc0 ffffffff"
xpage e02 '594b0801 00050003 00000000'
xpage e02-p0 "594b0a05 $xc1$xc0 $xc3$xc2"
xpage e03 '594b0801 00050003 00000000 00000000'
xpage e03-p0 "594b0a05 $xc1$xc0 $xc3$xc2 00000000"
xpage e03-p1 "594b0a05 ffff$xc4 ffffffff 00000000"
"$B" x2 tally "$TY" > "$S/new-x2b.txt" 2>&1
check "x2 tally: a row with 0 failed and 1 other reads its page: the name in results.tsv" \
    eval 'grep -qP "^1\t[^\t]*\t3\t2\t0\t0\t1\t-\tdEQP-GLES3.functional.attribute_location.bind.float$" "$TY/results.tsv"'
check "x2 tally: page 0 says five names (two pages of four), page 1 never finished: PAGE1-ABSENT after the four" \
    eval 'grep -qP "^2\t.*\t8\t3\t5\t0\t0\t-\t([^;\t]+;){4}PAGE1-ABSENT$" "$TY/results.tsv"'
check "x2 tally: the four-word form (w3 a stand-in 00000000) reads as three words: begun 8, no-result '-', five names, no crc:" \
    eval 'l=$(grep -P "^3\t" "$TY/results.tsv") && hs "$l" | grep -qP "\t8\t3\t5\t0\t0\t-\t" && ! hs "$l" | grep -q "crc:" &&
          for k in $x2n; do hs "$l" | grep -qF "bind.$k" || exit 1; done'
check "x2: the TALLY line counts the other status and no no-result; the four-word row's verdict is the three-word row's" \
    eval 'grep -q "^TALLY (3 entries): begun 19 passed 8 failed 10 notsup 0 other 1 noresult 0" "$S/new-x2b.txt" &&
          a=$("$B" x2 tally "$TY/20261106-1600-e02-$sha8" 2>&1); b=$("$B" x2 tally "$TY/20261106-1600-e03-$sha8" 2>&1)
          hs "$b" | grep -q "boot_verdict=complete .*record=594b0801,00050003,00000000 " && [ "$(hs "$a" | sed "s/e02/e03/g")" = "$b" ]'
# the page count is the entry's tally, not 40 pages and not the saturated w0 low byte: 300
# fails (w0 low byte 255) on the X2, four names a page, are 75 pages, each read in full
TW="$S/x2tree3"
mkdir -p "$TW"
printf 'e00\t%s\t0\tdEQP-GLES3.functional.attribute_location.*\n' "$S/one.bin" > "$TW/tree.txt"
mkrun "$TW/20261106-1700-e00-$sha8" board=x2 boot=kexec-dev name=e00 probe=0 back=1 up=40
echo '594b0801 012c0003 00000000' > "$TW/20261106-1700-e00-$sha8/snvs.txt"; : > "$TW/20261106-1700-e00-$sha8/INDEX.txt"
for pg in $(seq 0 74); do
    mkrun "$TW/20261106-1700-e00-p$pg-$sha8" board=x2 boot=kexec-dev name=e00-p$pg probe=0 back=1
    echo "594b0aff $xc0$xc1 $xc2$xc3" > "$TW/20261106-1700-e00-p$pg-$sha8/snvs.txt"; : > "$TW/20261106-1700-e00-p$pg-$sha8/INDEX.txt"
done
"$B" x2 tally "$TW" > /dev/null 2>&1
check "x2 tally: 300 fails with w0 saturated at 255 read all 75 pages (300 names), no PAGE-ABSENT" \
    eval 'l=$(grep -P "^0\t" "$TW/results.tsv") && [ "$(hs "$l" | tr ";" "\n" | grep -c "^dEQP\|bind\.\|,")" -ge 1 ] && ! hs "$l" | grep -q "ABSENT" && [ "$(hs "$l" | tr ";" "\n" | wc -l)" = 300 ]'
# the same count on the i.MX8MP: page 0 of six names says seven, page 1 never finished
TZ="$S/imxtree2"
mkdir -p "$TZ"
printf 'e00\t%s\t0\tdEQP-GLES3.functional.attribute_location.*\n' "$S/one.bin" > "$TZ/tree.txt"
mkrun "$TZ/20261003-1600-e00-$sha8" board=imx8mp boot=uboot-tftp name=e00 probe=0 back=1 up=40
printf '594b0801 00070001 00000000 %s0008\n' "$xc0" > "$TZ/20261003-1600-e00-$sha8/snvs.txt"
mkrun "$TZ/20261003-1600-e00-p0-$sha8" board=imx8mp boot=uboot-tftp name=e00-p0 probe=0 back=1
printf '594b0a07 %s%s %s%s ffff%s\n' "$xc1" "$xc0" "$xc3" "$xc2" "$xc4" > "$TZ/20261003-1600-e00-p0-$sha8/snvs.txt"
: > "$TZ/20261003-1600-e00-$sha8/INDEX.txt"
: > "$TZ/20261003-1600-e00-p0-$sha8/INDEX.txt"
"$B" imx8mp tally "$TZ" > /dev/null 2>&1
check "imx8mp tally: page 0 says seven names, page 1 never finished: PAGE1-ABSENT after the five" \
    eval 'grep -qP "\t([^;\t]+;){5}PAGE1-ABSENT$" "$TZ/results.tsv"'

echo "== 3h. Pi 5 probes: the end line of each tools/probes/rpi_5 probe ends the run with its own verdict"
# each probe's last line as its source prints it (rpi5_ident's from its branch,
# 87694ec8); a FAIL line is the verdict failed, not done. rpi5_wdog's pass is the
# reset (the console goes quiet), and a read that faulted cuts rpi5_ident's line
# after "= ": neither is an end. The pi4 reads none of them. The v3d_triangle
# pair is the form docs/notes/pre-study-rpi5.md M5 states (inside/outside/edge
# read back to the tolerance of 3, its P6 done-when 'v3d_triangle: PASS'); the
# probe itself is its own item — fix these two lines when it lands, as its
# README's table names the end line.
p5=0
while IFS='|' read -r board line want <&3; do
    p5=$((p5 + 1))
    d="$S/pi5probes/20261108-1200-p5x$p5-0123abcd"
    mkrun "$d" board="$board" boot=tryboot "name=p5x$p5" probe=0 back=1 t_reboot=100 t_back=290
    printf '12:00:00 board: PM watchdog resets the SoC ~50 s after boot\n12:00:01 %s\n' "$(printf '%s' "$line" | sed 's/@@/\n12:00:02 /g')" > "$d/console.txt"
    check "$board console ending '$line': $want" says "$board" "$d" "$want"
done 3<<'EOF'
pi5|rpi5_hello: counted 10 s in 10003 ms|rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:rpi5_hello_counted
pi5|rpi5_dtb: done|rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:rpi5_dtb_done
pi5|rpi5_dtb: FAIL: no GPU node in the device tree|rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=legacy:rpi5_dtb_fail
pi5|rpi5_ident: done|rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:rpi5_ident_done
pi5|rpi5_ident: CORE_IDENT0 @0x1002008000 = |rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none
pi5|v3d_clear: PASS (128x64 read back 0xff336699; 9 pages used incl. page table and scratch, cache: 1 sys_cache_data_flush_and_invd_range)|rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_clear_pass
pi5|v3d_clear: FAIL (render: no frame done in 1000 ms; 9 pages used incl. page table and scratch, cache: 1 sys_cache_data_flush_and_invd_range)|rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=legacy:v3d_clear_fail
pi5|v3d_triangle: PASS (64x64 read back, 0 of 4096 px wrong: 1440 inside, 2512 outside, 96 edge, tol 3; shaders mesa)|rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_triangle_pass
pi5|v3d_triangle: FAIL (17 of 4096 px differ by more than 3: 12 inside, 0 outside, 5 edge, first at 20,31; shaders mesa)|rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=legacy:v3d_triangle_fail
pi5|v3d_tfu: PASS (levels 0-6 checked, 0 px wrong: level 0 exact, levels 1-6 (1365 px) within 2 of the 2x2 box (max 1); done by TFUC in 40 us; IOC 0x00086061; HUB_IDENT1 0x00081117 bit 17 0)|rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_tfu_pass
pi5|v3d_tfu: FAIL (timeout: no TFUC and no CS count in 1000000 us, CS 0x00000000 SU 0x00000000 hub INT_STS 0x00000000; HUB_IDENT1 0x00081117)|rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=legacy:v3d_tfu_fail
pi5|v3d_tex: PASS 0 of 4096 px wrong@@v3d_cube: PASS seamless=yes 0 of 54 samples wrong@@rpi5_tex: done (both parts ran)|rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:rpi5_tex_pass
pi5|v3d_tex: FAIL 3 of 4096 px wrong@@v3d_cube: PASS seamless=yes 0 of 54 samples wrong@@rpi5_tex: done (both parts ran)|rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=legacy:v3d_tex_fail
pi5|v3d_tex: PASS 0 of 4096 px wrong@@v3d_cube: FAIL seamless=no 12 of 54 samples wrong@@rpi5_tex: done (both parts ran)|rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=legacy:v3d_cube_fail
pi5|v3d_tex: PASS 0 of 4096 px wrong@@rpi5_tex: done (both parts ran)|rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=legacy:v3d_cube_fail
pi5|v3d_tex: PASS 0 of 4096 px wrong|rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none
pi5|rpi5_tex: FAIL (no frame done)|rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=legacy:rpi5_tex_fail
pi5|rpi5_mbox: done (selftest)|rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:rpi5_mbox_done
pi5|rpi5_mbox: FAIL (selftest)|rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=legacy:rpi5_mbox_fail
pi5|rpi5_dispregs: done (selftest)|rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:rpi5_dispregs_done
pi5|rpi5_dispregs: FAIL (selftest)|rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=legacy:rpi5_dispregs_fail
pi5|rpi5_dlmap: done (selftest)|rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:rpi5_dlmap_done
pi5|rpi5_dlmap: FAIL (selftest)|rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=legacy:rpi5_dlmap_fail
pi5|rpi5_mbox: feeding stopped, reset expected (selftest)|rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none
pi5|rpi5_scanout16: PASS (selftest)|rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:rpi5_scanout16_pass
pi5|rpi5_scanout16: FAIL (selftest)|rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=legacy:rpi5_scanout16_fail
pi5|rpi5_scanout16: feeding stopped, reset expected (selftest)|rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none
pi5|rpi5_scanout32: PASS (selftest)|rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:rpi5_scanout32_pass
pi5|rpi5_scanout32: FAIL (selftest)|rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=legacy:rpi5_scanout32_fail
pi5|rpi5_scanout32: feeding stopped, reset expected (selftest)|rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none
pi5|rpi5_wdog: FAIL no reset|rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=legacy:rpi5_wdog_fail
pi5|rpi5_wdog: feeding stopped, reset expected within 10 s|rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none
pi4|v3d_clear: FAIL (render: no frame done in 1000 ms)|rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none
pi4|v3d_triangle: FAIL (17 of 4096 px differ by more than 3: 12 inside, 5 edge)|rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none
pi4|v3d_tfu: PASS (levels 0-6 checked, 0 px wrong)|rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none
pi4|rpi5_dtb: done|rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none
EOF

echo "== 3i2. Pi 5 dEQP tree image: DONE is done, INCOMPLETE and STOPPED are failed (the 288 MiB window is checked in the pi5 run section)"
# the dEQP verdict of a pi5 tree image: DONE is done, INCOMPLETE and STOPPED are failed, no end line is no_end_line
for e in DONE INCOMPLETE STOPPED NONE; do
    d="$S/pi5/deqp$e/20261127-1200-deqp$e-0123abcd"
    mkrun "$d" board=pi5 boot=tryboot "name=deqp$e" probe=0 back=1 t_reboot=100 t_back=370
    printf '12:00:00 v3d_deqp: build abc\n12:00:09 deqp: done: 10 passed, 0 failed, 0 not supported, 0 warnings, complete=1\n' > "$d/console.txt"
    [ "$e" = NONE ] || printf '12:00:10 v3d_deqp: build abc %s: 10 cases, P 10 F 0 R 0 N 0 other 0\n' "$e" >> "$d/console.txt"
done
check "pi5 dEQP image ending DONE: verdict=done, result legacy:v3d_deqp_DONE" says pi5 "$S/pi5/deqpDONE/20261127-1200-deqpDONE-0123abcd" "verdict=done .*result=legacy:v3d_deqp_DONE"
check "pi5 dEQP image ending INCOMPLETE: verdict=failed, named" says pi5 "$S/pi5/deqpINCOMPLETE/20261127-1200-deqpINCOMPLETE-0123abcd" "verdict=failed .*result=legacy:v3d_deqp_INCOMPLETE"
check "pi5 dEQP image ending STOPPED: verdict=failed, named" says pi5 "$S/pi5/deqpSTOPPED/20261127-1200-deqpSTOPPED-0123abcd" "verdict=failed .*result=legacy:v3d_deqp_STOPPED"
check "pi5 dEQP console with no end line: no_end_line" says pi5 "$S/pi5/deqpNONE/20261127-1200-deqpNONE-0123abcd" "verdict=no_end_line"
# a GM (glmark2) row of a pi5 tree: the dry run takes the 288 MiB image, prints the
# glmark2 end rule (the score line, 720 s / 480 s), and a run's done rule is the
# GLMARK2 record the image prints beside its score line (as the Pi 4's)
printf 'gm\t%s\n' "$S/img/pi5-288.bin" > "$S/pi5-gm-table.txt"
out=$(dry pi5 tree "$S/pi5-gm-table.txt" "$S/pi5-gm-tree" 2>&1); rc=$?
check "pi5 tree dry run, a GM row: rc 0, the glmark2 end rule (score line, <= 720 s, 480 s back), no refusal" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "glmark2: score \[0-9\]+: )" && hs "$out" | grep -q "<= 720 s; then" && hs "$out" | grep -q "(<= 480 s more)" && ! hs "$out" | grep -q "does not fit\|REFUSED"'
d="$S/pi5/gmrec/20261204-1200-gm-0123abcd"
mkrun "$d" board=pi5 boot=tryboot name=gm probe=0 back=1 t_reboot=100 t_back=700
printf '12:00:00 glmark2: score 201: 29 scenes ran, 0 failed, 4 unsupported (33 list entries)\n12:00:00 yk-record: 594b1201 000000c9 011d0004 03200258\n' > "$d/console.txt"
check "pi5 GM row with its passing GLMARK2 record: verdict=done, unsupported=4 beside it" says pi5 "$d" "verdict=done .*result=record:GLMARK2 .* unsupported=4"
printf '12:00:00 glmark2: score 201: 29 scenes ran, 1 failed, 3 unsupported (33 list entries)\n12:00:00 yk-record: 594b1201 000000c9 021d0003 03200258\n' > "$d/console.txt"
check "pi5 GM row with a failing GLMARK2 record: verdict=failed" says pi5 "$d" "verdict=failed .*result=record:GLMARK2"
d="$S/pi5/gmnorec/20261204-1200-gm-0123abcd"
mkrun "$d" board=pi5 boot=tryboot name=gm probe=0 back=1 t_reboot=100 t_back=700
printf '12:00:00 glmark2: score 201: 29 scenes ran, 0 failed, 4 unsupported (33 list entries)\n' > "$d/console.txt"
check "pi5 GM row with a score line and no record: not done (no_end_line, as the Pi 4: only the record is the verdict)" says pi5 "$d" "verdict=no_end_line"
echo "== 3i2b. Pi 4 dEQP tree image: DONE is done, INCOMPLETE and STOPPED are failed, named"
for e in DONE INCOMPLETE STOPPED; do
    d="$S/pi4/deqp$e/20261127-1200-deqp$e-0123abcd"
    mkrun "$d" board=pi4 boot=tryboot "name=deqp$e" probe=0 back=1
    printf '12:00:00 v3d_deqp: build abc\n12:00:09 deqp: done: 10 passed, 0 failed, 0 not supported, 0 warnings, complete=1\n' > "$d/console.txt"
    printf '12:00:10 v3d_deqp: build abc %s: 10 cases, P 10 F 0 R 0 N 0 other 0\n' "$e" >> "$d/console.txt"
done
check "pi4 dEQP image ending DONE: verdict=done" says pi4 "$S/pi4/deqpDONE/20261127-1200-deqpDONE-0123abcd" "verdict=done .*result=legacy:v3d_deqp_DONE"
check "pi4 dEQP image ending INCOMPLETE: verdict=failed, named" says pi4 "$S/pi4/deqpINCOMPLETE/20261127-1200-deqpINCOMPLETE-0123abcd" "verdict=failed .*result=legacy:v3d_deqp_INCOMPLETE"
check "pi4 dEQP image ending STOPPED: verdict=failed, named" says pi4 "$S/pi4/deqpSTOPPED/20261127-1200-deqpSTOPPED-0123abcd" "verdict=failed .*result=legacy:v3d_deqp_STOPPED"
echo "== 3i. Pi 5 gl_test image: the record's end, the per-case verdicts, the scrub (board71's six cases 5 58 59 66 67 102)"
# a synthetic list run in the shape of the Pi 4's (tools/testdata/pi4-tryboot-GT21-*:
# "gl_test: start (case=-1 ...)", one "gl_test: case N name: PASS|FAIL" per case,
# "gl_test: all: F of T cases failed (...)", then v3d_gl_test's frozen record
# "RECORD ..." and its last line "RECORD end, build ..."). No real address.
# gt5_con FAILCASE: the six cases with FAILCASE's line FAIL (none: all PASS);
# gt5_tail: the record, as the image prints it after the run.
gt5_con() {
    local n name nf=0 st
    printf '12:00:00 board: PM watchdog resets the SoC ~50 s after boot\n'
    printf '12:00:01 gl_test: start (case=-1 pretransform=0 ppp_ctrl=0x0 debug=0 no_coalesce=0)\n'
    for n in 5:scissor 58:clearscis 59:clearmask 66:clearvp 67:fbods 102:maskclear; do
        name=${n#*:}; st=PASS
        if [ "${n%%:*}" = "${1:-}" ]; then st=FAIL; nf=1; fi
        printf '12:00:02 gl_test: case %s %s: %s\n' "${n%%:*}" "$name" "$st"
    done
    printf '12:00:03 gl_test: all: %s of 6 cases failed (%s passed; 0 timed out; first failure case %s at index -1)\n' "$nf" "$((6 - nf))" "${1:--1}"
}
gt5_tail() {
    printf '12:00:03 v3d_gl_test RECORD (no screen: the UART), build 0123abcd, 8 s after boot: DONE\n'
    printf '12:00:03 gl_test: case 5 scissor: PASS\n'
    [ "${1:-}" = cut ] && return 0
    printf '12:00:03 v3d_gl_test RECORD end, build 0123abcd\n'
}
g5=0
while IFS='|' read -r kind want <&3; do
    g5=$((g5 + 1))
    d="$S/pi5gt/20261120-1200-g5x$g5-0123abcd"
    mkrun "$d" board=pi5 boot=tryboot "name=g5x$g5" probe=0 back=1 t_reboot=100 t_back=290
    case "$kind" in
    full) { gt5_con; gt5_tail; } > "$d/console.txt" ;;
    onefail) { gt5_con 66; gt5_tail; } > "$d/console.txt" ;;
    cut) { gt5_con; gt5_tail cut; } > "$d/console.txt" ;;
    esac
    check "pi5 gl_test image, $kind: $want" says pi5 "$d" "$want"
done 3<<'EOF'
full|rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end
onefail|rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end
cut|rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none
EOF
# one case alone (gl_test run with case=N): its own line, live and replayed, is the verdict
for v in pass fail; do
    d="$S/pi5gt1-$v/20261120-1200-c66-0123abcd"
    mkrun "$d" board=pi5 boot=tryboot name=c66 probe=0 back=1 t_reboot=100 t_back=290
    { printf '12:00:01 gl_test: start (case=66 pretransform=0 ppp_ctrl=0x0 debug=0 no_coalesce=0)\n'
      printf '12:00:02 gl_test: case 66 clearvp: %s\n' "$(echo $v | tr a-z A-Z)"
      printf '12:00:03 v3d_gl_test RECORD end, build 0123abcd\n'; } > "$d/console.txt"
done
check "pi5 gl_test case 66 alone: PASS is verdict done, FAIL is failed, both result=legacy:gl_test_case" \
    eval 'says pi5 "$S/pi5gt1-pass/20261120-1200-c66-0123abcd" "rc=0 verdict=done .*result=legacy:gl_test_case" &&
          says pi5 "$S/pi5gt1-fail/20261120-1200-c66-0123abcd" "rc=4 verdict=failed .*result=legacy:gl_test_case"'
# the end line is read from the console as plain(): with the record cut, end_seen is false
{ gt5_con; gt5_tail cut; } > "$S/pi5gt-cut.txt"
{ gt5_con; gt5_tail; } > "$S/pi5gt-full.txt"
eval "$(sed -n '/^pi5)/,/^    LEGACY_RE=/p' "$B" | sed -n "s/^    END_RE_DEFAULT=/END_RE=/p")"
BO=1 # the checks from here load board.sh functions: bash only
evalb "$(sed -n '/^end_seen() {/,/^}/p' "$B")"
check "pi5 end_seen: the record's end line is an end; the record cut before it, or the case lines and the all: line alone, are not" \
    eval 'end_seen "$S/pi5gt-full.txt" && ! end_seen "$S/pi5gt-cut.txt" && ! { gt5_con > "$S/pi5gt-nr.txt"; end_seen "$S/pi5gt-nr.txt"; }'
# the scrub: a gl_test console line holding the board's names comes out as the placeholders
evalb "$(sed -n '/^scrub() {/,/^}/p' "$B")"
gt5_line='12:00:02 gl_test: case 5 scissor: PASS (relay pi5-bridge.example:40005 /dev/ttyFAKE5 tester@pi5-fake.example 10.20.30.40)'
sout=$(hs "$gt5_line" | BOARD=pi5 BOARD_UART=/dev/ttyFAKE5 UART_REAL= BOARD_HOST=tester@pi5-fake.example BHOSTNAME= scrub)
check "pi5 scrub: a gl_test case line keeps its verdict, the host, user, UART path and address are placeholders" \
    eval '! hs "$sout" | grep -q "pi5-fake\|tester@\|ttyFAKE5\|10\.20\.30\.40" && hs "$sout" | grep -q "gl_test: case 5 scissor: PASS" &&
          hs "$sout" | grep -q "<BOARD_HOST>\|<board-host>" && hs "$sout" | grep -q "<BOARD_UART>" && hs "$sout" | grep -q "<address>"'
sout=$(hs "$gt5_line" | BOARD=pi5 BOARD_UART=pi5-bridge.example:40005 UART_REAL= BOARD_HOST=tester@pi5-fake.example BHOSTNAME= scrub)
check "pi5 scrub, BOARD_UART a bridge: the bridge's host and port are placeholders too" \
    eval '! hs "$sout" | grep -q "pi5-bridge\|40005\|pi5-fake" && hs "$sout" | grep -q "gl_test: case 5 scissor: PASS"'
sout=$(hs "$gt5_line" | BOARD=pi4 BOARD_UART=/dev/ttyFAKE5 BOARD_HOST=tester@pi5-fake.example scrub)
check "scrub on the pi4 changes nothing" eval '[ "$sout" = "$gt5_line" ]'
# a saved record: redact_run keeps the verdict lines readable by the verdict after it
d="$S/pi5gt-red/20261120-1200-g5r-0123abcd"
mkrun "$d" board=pi5 boot=tryboot name=g5r probe=0 back=1 t_reboot=100 t_back=290
{ gt5_con; echo "12:00:03 console /dev/ttyFAKE5 on pi5-fake.example 10.20.30.40"; gt5_tail; } > "$d/console.txt"
BOARD=pi5 BOARD_UART=/dev/ttyFAKE5 UART_REAL= BOARD_HOST=tester@pi5-fake.example BHOSTNAME= redact_run "$d"
check "pi5 gl_test record redacted: no host, UART path or address left, and the verdict still reads done" \
    eval '! grep -q "pi5-fake\|ttyFAKE5\|10\.20\.30\.40" "$d/console.txt" &&
          says pi5 "$d" "rc=0 verdict=done .*result=legacy:gl_test_record_end"'
# the verdict reader of row N8 (tools/cts/pi5-gltest-verdicts.sh): called, its
# parse not redone here. The console is the redacted excerpt of board71b's run
# (records/rpi5/20261202-2103-gltest-49dea89a-17dcff80, image built at origin/main
# 49dea89a with the recording 7.1 library; the console came from the leased
# console's serial_read replies through board.sh's file mode): every line from
# the Zephyr banner to the end line but the "gl_test: px" pictures. All six
# cases PASS, the OSAL ran 27 jobs and the reader names no defect. The run's
# meta.txt fields that board.sh's verdict reads are given back to a record
# here, so board.sh pi5 tally gives the verdict line the run printed. The
# earlier excerpt (85afd0cf, 2026-11-27: the product build recorded no draw, six
# FAIL) is gone with it (docs/notes/v3d71-gl-table.md section 5). The --selftest
# keeps its synthetic fixture (tools/testdata/pi5-gltest-synthetic.console.txt):
# the refusal-path proof of the reader.
# gt5_con prints no record lines, so it is no input for this reader.
V5VERDICT="$HERE/cts/pi5-gltest-verdicts.sh"
gt5v_console="$TD/pi5-gltest-49dea89a.console.txt"
gt5v_self=$("$V5VERDICT" --selftest 2>&1); gt5v_self_rc=$?
gt5v_out=$("$V5VERDICT" "$gt5v_console" 2>"$S/pi5gt-verdicts.err"); gt5v_rc=$?
gt5v_end=$(grep -a 'v3d_gl_test RECORD end' "$gt5v_console" | tail -1)
gt5v_build=$(sed -n 's/^pi5-gltest-verdicts: build \([^:]*\): .*/\1/p' "$S/pi5gt-verdicts.err" | tail -1)
check "pi5 verdict reader --selftest: the fixture accepted, the three mutants rejected (dropped case, unnamed FAIL, no record end)" \
    eval '[ "$gt5v_self_rc" = 0 ] && hs "$gt5v_self" | grep -q "fixture accepted, 3 mutants rejected" && ! hs "$gt5v_self" | grep -q "selftest: FAIL"'
check "pi5 verdict reader on the recorded console (49dea89a): exit 0, exactly six verdict lines, in the order 5 58 59 66 67 102" \
    eval '[ "$gt5v_rc" = 0 ] && [ "$(hs "$gt5v_out" | grep -c .)" = 6 ] &&
          [ "$(hs "$gt5v_out" | cut -d" " -f4 | tr "\n" " ")" = "5 58 59 66 67 102 " ]'
check "pi5 verdict reader on the recorded console: all six cases PASS as the board gave them (59 and 67 draw, no refusal), the record's six case lines say PASS and 6 of 6" \
    eval 'hs "$gt5v_out" | grep -qxF "pi5 gl_test: case 5 scissor: PASS" &&
          hs "$gt5v_out" | grep -qxF "pi5 gl_test: case 58 clearscis: PASS" &&
          hs "$gt5v_out" | grep -qxF "pi5 gl_test: case 59 clearmask: PASS" &&
          hs "$gt5v_out" | grep -qxF "pi5 gl_test: case 66 clearvp: PASS" &&
          hs "$gt5v_out" | grep -qxF "pi5 gl_test: case 67 fbods: PASS" &&
          hs "$gt5v_out" | grep -qxF "pi5 gl_test: case 102 maskclear: PASS" &&
          [ "$(grep -cE "^[0-9:]{8} v3d_gl_test: case (5|58|59|66|67|102) PASS$" "$gt5v_console")" = 6 ] &&
          grep -qE "^[0-9:]{8} v3d_gl_test: 6 of 6 cases passed " "$gt5v_console" &&
          ! grep -q "draw refused:" "$gt5v_console"'
check "pi5 recorded console: the OSAL ran the cases on the GPU (jobs 27 submitted, 27 completed; no failure, MMU fault or hang), so case 5's PASS answers U11 from the recording library" \
    eval 'grep -qE "^[0-9:]{8} osal\(v3d71\): jobs 27 submitted, 27 completed \(last rc 0\); .*failed 0; MMU faults 0; .*hung: none$" "$gt5v_console" &&
          ! grep -q "host-test only" "$gt5v_console"'
check "pi5 verdict reader: the console's 'v3d_gl_test RECORD end' line is there and its build id (49dea89a0) is the one in the reader's summary line (6 PASS, 0 refused, 0 defects)" \
    eval '[ -n "$gt5v_end" ] && [ "$gt5v_build" = 49dea89a0 ] &&
          grep -q "^pi5-gltest-verdicts: build $gt5v_build: 6 PASS, 0 refused by name, 0 SKIP, 0 defect(s)$" "$S/pi5gt-verdicts.err"'
check "board.sh pi5 END_RE_DEFAULT matches the reader's end line, plain as end_seen reads it: exactly one console line matches it, and it is that end line with the build id the reader read" \
    eval 'gt5v_re=$(grep -aE "$END_RE" <(plain "$gt5v_console")) &&
          [ "$(grep -acE "$END_RE" <(plain "$gt5v_console"))" = 1 ] &&
          [ "${gt5v_re##*build }" = "$gt5v_build" ]'
d="$S/pi5gt-49dea89a/20261202-2103-gltest-49dea89a-17dcff80"
mkrun "$d" board=pi5 boot=tryboot name=gltest-49dea89a probe=0 image_build=V3D_BUILD=49dea89a0 \
    console_capture=file t_reboot=1796245419 end_seen=1 back=1 t_back=1796245794
cp "$gt5v_console" "$d/console.txt"
check "board.sh pi5 tally of the recorded run (console file capture): the verdict line the board run printed" \
    eval '"$B" pi5 tally "$d" 2>&1 | grep -qxF "board.sh pi5 gltest-49dea89a rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end resets=0 record=absent back_after=375s"'

BO=0
echo "== 5. NanoPC-T6 runs through a fake nanopc-t6.sh (T6_RUNNER) and an ssh that answers"
# The fake runner: what board.sh handed it into $S/t6/args, then the record
# the real one writes (its line forms: nanopc-t6.sh's rec lines) for the way
# FAKE_T6 names; FAKE_T6_UART is the uart.log it leaves.
cat > "$S/fake-nanopc-t6.sh" <<'EOF'
echo "runner" >> "${FAKE_T6_ARGS%/*}/ssh.log"
printf 'argv=%s\nT6_RECORD_DIR=%s\nT6_UART=%s\nT6_SCREEN=%s\nT6_HAND=%s\nBOARD_HOST=%s\n' "$*" "$T6_RECORD_DIR" "$T6_UART" "$T6_SCREEN" "$T6_HAND" "$BOARD_HOST" > "$FAKE_T6_ARGS"
if [ "$FAKE_T6" = refused ]; then echo "nanopc-t6.sh: REFUSED: under the lock: remote sessions on the board" >&2; exit 3; fi
route=normal
case " $* " in *" --crash "*) route=crash ;; esac
r=$T6_RECORD_DIR/20261112-120000-t6
mkdir "$r"
rec() { printf '2026-11-12 12:%s %s\n' "$1" "$2" >> "$r/record.txt"; }
rec 00:00 "board $BOARD_HOST, boot_id 0; hand at the power switch: $T6_HAND; linux_wdt 1"
rec 00:01 "UART capture started (pid 1, read only): $T6_UART -> $r/uart.log"
cp "$FAKE_T6_UART" "$r/uart.log"
# with T6_SCREEN: a picture (bytes that look like an address and the unit's
# name, which redaction must leave alone) and a log line that names the unit
if [ -n "$T6_SCREEN" ]; then
    cp "$FAKE_T6_PIC" "$r/screen-003.jpg"
    echo "2026-11-12 12:00:03 screen-002.jpg: request failed (rc 1): $T6_SCREEN busy" > "$r/screen.log"
fi
echo "[ 1.0] a line of the old Linux" > "$r/linux-before.dmesg-w"
case $FAKE_T6 in
back)
    rec 00:05 "jumping (linux_wdt 1, route $route)"
    rec 00:42 "back in Armbian 37 s after the jump (boot_id 1, up 20.1 s)"
    echo "[ 1.0] a line of the new Linux" > "$r/linux-after.dmesg"
    exit 0 ;;
lost)
    rec 00:05 "jumping (linux_wdt 1, route $route)"
    rec 04:25 "no Armbian 260 s after the jump: the board needs $T6_HAND at its power switch"
    exit 1 ;;
nojump)
    rec 00:05 "jumping (linux_wdt 1, route $route)"
    rec 00:06 "linux-wdt: REFUSED on the board, no jump: linux-wdt: WDT0 CR 0x00000000 TORR 0x00000000 after the open: WDT_EN is not 1"
    exit 1 ;;
esac
EOF
mkdir -p "$S/okstub"
# ssh: every call logged, the board's host name for uname -n, else nothing and rc 0
printf '#!/bin/sh\necho "ssh $*" >> "%s/t6/ssh.log"\ncase "$*" in *"uname -n"*) echo t6fake-host ;; esac\nexit 0\n' "$S" > "$S/okstub/ssh"
chmod +x "$S/okstub/ssh"
mkdir -p "$S/t6"
# t6run CASE UART-LOG [VAR=VALUE...]: a nanopc-t6 run of the fake runner in its
# own log directory; T6_OUT its output, T6_RC its exit code, T6_RD the run directory
t6run() {
    local c=$1 u=$2
    shift 2
    T6_OUT=$(env BOARD_HOST=tester@t6fake-host BOARD_UART=/dev/ttyFAKE-T6 T6_HAND=selftest "$@" T6_RUNNER="$S/fake-nanopc-t6.sh" \
        FAKE_T6="$c" FAKE_T6_UART="$u" FAKE_T6_ARGS="$S/t6/args" FAKE_T6_PIC="$S/t6/pic.jpg" PATH="$S/okstub:$PATH" "$B" nanopc-t6 run "$S/img/nanopc-t6.bin" "$S/t6/$c-${u##*/}" 2>&1)
    T6_RC=$?
    T6_RD=$(ls -d "$S/t6/$c-${u##*/}"/*/ 2>/dev/null | head -1)
    T6_RD=${T6_RD%/}
}
KT="$REPO/driver/tools/kexec-zephyr/testdata"
t6run back "$KT/t6_hello-pass.uart"
check "nanopc-t6 back with t6_hello's passing record: rc 0, done, DEV, t6-verdict.sh's PASS, back after 37 s" \
    eval '[ "$T6_RC" = 0 ] && hs "$T6_OUT" | grep -q "^board.sh nanopc-t6 nanopc-t6 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=legacy:t6-verdict_t6_hello resets=absent record=absent back_after=37s (kexec-dev: a development run, never a row)$"'
check "nanopc-t6: the runner got --go, the run directory as T6_RECORD_DIR, BOARD_UART as T6_UART, T6_HAND" \
    eval 'grep -qx "argv=$S/img/nanopc-t6.bin --go" "$S/t6/args" && grep -qx "T6_RECORD_DIR=$T6_RD" "$S/t6/args" &&
          grep -qx "T6_UART=/dev/ttyFAKE-T6" "$S/t6/args" && grep -qx "T6_HAND=selftest" "$S/t6/args"'
check "nanopc-t6: the runner's record moved into the run directory (no <date>-t6 left), console.txt = uart.log, INDEX.txt lists them" \
    eval '[ -n "$T6_RD" ] && ! ls -d "$T6_RD"/*-t6 > /dev/null 2>&1 && cmp -s "$T6_RD/console.txt" "$KT/t6_hello-pass.uart" &&
          [ "$(grep -cE "  (uart.log|record.txt|linux-before.dmesg-w|linux-after.dmesg|kexec.log|meta.txt)$" "$T6_RD/INDEX.txt")" = 6 ]'
check "nanopc-t6: the record names neither the board's host nor the UART path (redacted), the hand stays" \
    eval '! grep -rq "t6fake-host\|ttyFAKE-T6" "$T6_RD" && grep -q "board tester@<board-host>," "$T6_RD/record.txt" &&
          grep -q "read only): <BOARD_UART> ->" "$T6_RD/record.txt" && grep -q "hand at the power switch: selftest" "$T6_RD/record.txt"'
check "nanopc-t6: the board lease taken before the runner and given back at the end; no other board command" \
    eval '[ "$(grep -c "^ssh .*yakogl-board.lease" "$S/t6/ssh.log")" = 2 ] && [ "$(grep -c "^ssh .*uname -n" "$S/t6/ssh.log")" = 1 ] &&
          [ "$(grep -c "^ssh " "$S/t6/ssh.log")" = 3 ] && tail -1 "$S/t6/ssh.log" | grep -q "^ssh .*rm -f /var/tmp/yakogl-board.lease" &&
          [ "$(grep -n "^ssh .*yakogl-board.lease" "$S/t6/ssh.log" | head -1 | cut -d: -f1)" -lt "$(grep -n "^runner$" "$S/t6/ssh.log" | cut -d: -f1)" ]'
check "nanopc-t6 tally of the run directory: the same verdict line" \
    says nanopc-t6 "$T6_RD" "rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=legacy:t6-verdict_t6_hello .*back_after=37s"
check "nanopc-t6: the normal route's jump line in the record" grep -q " jumping (linux_wdt 1, route normal)$" "$T6_RD/record.txt"
# (a copy under its own name: t6run names the log directory after the UART file)
cp "$KT/t6_hello-pass.uart" "$S/t6/hello-crash.uart"
t6run back "$S/t6/hello-crash.uart" T6_CRASH=1
check "nanopc-t6 with T6_CRASH=1: the runner got --go --crash, the record's jump line names the crash route, the same verdict" \
    eval 'grep -qx "argv=$S/img/nanopc-t6.bin --go --crash" "$S/t6/args" && grep -q " jumping (linux_wdt 1, route crash)$" "$T6_RD/record.txt" &&
          [ "$T6_RC" = 0 ] && hs "$T6_OUT" | grep -q "rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=legacy:t6-verdict_t6_hello .*back_after=37s"'
# the display probes' records are judged by their own tables too: t6_cold
# by a normal kexec (a run to the end, and one stopped after stage 4 as
# asked), t6_display by the crash route
t6run back "$KT/t6_cold-pass.uart"
check "nanopc-t6 back with t6_cold's passing record: rc 0, done, t6-verdict.sh's PASS" \
    eval '[ "$T6_RC" = 0 ] && hs "$T6_OUT" | grep -q "rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=legacy:t6-verdict_t6_cold "'
t6run back "$KT/t6_cold-stop4.uart"
check "nanopc-t6 back with t6_cold stopped after stage 4 as asked: rc 0, done (its table expects the stop)" \
    eval '[ "$T6_RC" = 0 ] && hs "$T6_OUT" | grep -q "rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=legacy:t6-verdict_t6_cold "'
t6run back "$KT/t6_display-pass.uart" T6_CRASH=1
check "nanopc-t6 back with t6_display's passing record by the crash route: rc 0, done, t6-verdict.sh's PASS" \
    eval '[ "$T6_RC" = 0 ] && hs "$T6_OUT" | grep -q "rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=legacy:t6-verdict_t6_display "'
t6run back "$KT/t6_mmu-differs.uart"
check "nanopc-t6 back with t6_mmu's differing record: failed rc 4, t6-verdict.sh's FAIL" \
    eval '[ "$T6_RC" = 4 ] && hs "$T6_OUT" | grep -q "rc=4 verdict=failed boot=kexec-dev DEV boot_verdict=complete result=legacy:t6-verdict_t6_mmu "'
t6run back "$KT/t6_submit-z3-stop.uart"
check "nanopc-t6 back with a t6_submit record that stopped in Z3: failed rc 4 (the probe's lines judge it, not an end line)" \
    eval '[ "$T6_RC" = 4 ] && hs "$T6_OUT" | grep -q "rc=4 verdict=failed .*result=legacy:t6-verdict_t6_submit "'
printf '%s\r\n' 'T6:C WDT0 armed, period 22369 ms' 'board: watchdog armed' 'gl_test: build 0123abcd' \
    'gl_test: all: 0 of 3 cases failed (3 passed; 0 timed out; first failure case -1 at index -1)' \
    't6: gl_test done: PSCI SYSTEM_RESET at 9000 ms (9 feeds)' > "$S/t6/gltest-pass.uart"
sed 's/all: 0 of 3 cases failed (3 passed/all: 1 of 3 cases failed (2 passed/' "$S/t6/gltest-pass.uart" > "$S/t6/gltest-fail.uart"
t6run back "$S/t6/gltest-pass.uart" BOARD_UART= T6_UART=/dev/ttyFAKE-T6
check "nanopc-t6 back with a gl_test set that passed: done rc 0, result=legacy:gl_test_all; T6_UART alone reaches the runner" \
    eval '[ "$T6_RC" = 0 ] && hs "$T6_OUT" | grep -q "rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=legacy:gl_test_all " &&
          grep -qx "T6_UART=/dev/ttyFAKE-T6" "$S/t6/args"'
t6run back "$S/t6/gltest-fail.uart"
check "nanopc-t6 back with a gl_test set with a failure: failed rc 4" \
    eval '[ "$T6_RC" = 4 ] && hs "$T6_OUT" | grep -q "rc=4 verdict=failed .*result=legacy:gl_test_all "'
# BOARD_SCREEN (or T6_SCREEN) reaches the runner as T6_SCREEN, BOARD_UART
# may be unset; the copies are redacted, the picture is not touched.
# (198.51.100.7 is a documentation address that redact_dir would rewrite in
# a text file: it leaves only 192.0.2.x alone)
printf '\377\330 198.51.100.7 cap-unit-t6 \000\001 tester@t6fake-host' > "$S/t6/pic.jpg"
cp "$S/t6/gltest-pass.uart" "$S/t6/screen-a.uart"
cp "$S/t6/gltest-pass.uart" "$S/t6/screen-b.uart"
t6run back "$S/t6/screen-a.uart" BOARD_UART= BOARD_SCREEN=cap-unit-t6 T6_CRASH=1
check "nanopc-t6 with BOARD_SCREEN and no BOARD_UART: the runner got T6_SCREEN and an empty T6_UART, done rc 0" \
    eval '[ "$T6_RC" = 0 ] && grep -qx "T6_SCREEN=cap-unit-t6" "$S/t6/args" && grep -qx "T6_UART=" "$S/t6/args"'
check "nanopc-t6 with BOARD_SCREEN: screen.log names <BOARD_SCREEN>, the picture is byte for byte the runner's" \
    eval 'grep -q "request failed (rc 1): <BOARD_SCREEN> busy" "$T6_RD/screen.log" && ! grep -rq "cap-unit-t6" "$T6_RD"/*.log "$T6_RD"/*.txt &&
          cmp -s "$S/t6/pic.jpg" "$T6_RD/screen-003.jpg"'
t6run back "$S/t6/screen-b.uart" BOARD_UART= T6_SCREEN=cap-unit-t6 T6_CRASH=1
check "nanopc-t6: T6_SCREEN alone reaches the runner" grep -qx "T6_SCREEN=cap-unit-t6" "$S/t6/args"
t6run lost "$KT/t6_hello-pass.uart"
check "nanopc-t6 jumped, Armbian not back within the runner's bound: not_back rc 5" \
    eval '[ "$T6_RC" = 5 ] && hs "$T6_OUT" | grep -q "rc=5 verdict=not_back boot=kexec-dev DEV boot_verdict=not_back "'
t6run nojump "$S/t6/gltest-pass.uart"
check "nanopc-t6 refused on the board (WDT_EN not 1), no jump: no_jump rc 4" \
    eval '[ "$T6_RC" = 4 ] && hs "$T6_OUT" | grep -q "rc=4 verdict=no_jump boot=kexec-dev DEV boot_verdict=no_jump "'
t6run refused "$KT/t6_hello-pass.uart"
check "nanopc-t6 runner refused before any change (rc 3, no record): rc 3, its line shown, no INDEX.txt, the lease given back" \
    eval '[ "$T6_RC" = 3 ] && hs "$T6_OUT" | grep -q "nanopc-t6.sh: REFUSED: under the lock" && hs "$T6_OUT" | grep -q "refused (rc 3) before it changed anything" &&
          [ ! -e "$T6_RD/INDEX.txt" ] && ! grep -rq "t6fake-host" "$T6_RD" && [ "$(tail -1 "$S/t6/ssh.log" | grep -c "rm -f /var/tmp/yakogl-board.lease")" = 1 ]'
check "nanopc-t6 runner refused: meta.txt keeps rc 3 and the sentence, no t_reboot; the tally says rc=3 verdict=refused (was rc=5 not_back), exit code 3 (#6838)" \
    eval 'grep -qx "refused_rc=3" "$T6_RD/meta.txt" && grep -q "^refused=nanopc-t6.sh refused (rc 3) before it changed anything on the board" "$T6_RD/meta.txt" &&
          grep -q "^ended=" "$T6_RD/meta.txt" && ! grep -q "^t_reboot=" "$T6_RD/meta.txt" &&
          says nanopc-t6 "$T6_RD" "rc=3 verdict=refused boot=kexec-dev DEV boot_verdict=refused result=none .*never a row" &&
          { "$B" nanopc-t6 tally "$T6_RD" > /dev/null 2>&1; [ $? = 3 ]; }'

echo "== 6. Armadillo-X2 runs against a fake board (an ssh that answers): X2_STOP_APPS, the X2 record line, SEL"
# The fake board keeps its state in FAKE_X2: running (the running containers'
# names), autostart (those the reboot after the jump starts again), lpgpr (the
# four SNVS words), log (every ssh command, and for each podman stop whether
# the run's meta.txt under FAKE_X2_LOGS held that container's undo line yet).
# Nothing is executed: each command is matched, as the real board would answer.
mkdir -p "$S/x2stub" "$S/x2tools"
cat > "$S/x2stub/ssh" <<'EOF'
#!/bin/sh
st=$FAKE_X2
for c; do cmd=$c; done
echo "ssh $cmd" >> "$st/log"
case $cmd in
*yakogl-board.lease*) exit 0 ;;
*'rc-status -r'*)
    if [ -e "$st/unsettled" ]; then echo unsettled; else echo settled; fi
    printf '100.0\n0\n%s\n268435456\n0\n' "$(grep -c . "$st/running")" ;;
"podman ps --format"*) cat "$st/running" ;;
"podman stop -t 5 "*)
    n=${cmd#podman stop -t 5 }
    if grep -qhx "undo=podman start $n" "$FAKE_X2_LOGS"/*/meta.txt 2>/dev/null; then w=recorded; else w=missing; fi
    echo "stop $n: undo $w before it" >> "$st/log"
    if grep -qx "UNDO: podman start $n" "$FAKE_X2_OUT" 2>/dev/null; then w=printed; else w=missing; fi
    echo "stop $n: UNDO line $w before it" >> "$st/log"
    grep -vxF "$n" "$st/running" > "$st/r.new"; mv "$st/r.new" "$st/running" ;;
"podman start "*)
    n=${cmd#podman start }
    grep -qxF "$n" "$st/running" || echo "$n" >> "$st/running" ;;
*"snvs_lpgpr write "*)
    w=${cmd#*snvs_lpgpr write }; w=${w%%;*}
    echo $w | sed 's/0x//g' > "$st/lpgpr" ;;
*/snvs_lpgpr)
    set -- $(cat "$st/lpgpr")
    printf '0x30370090: 0x%s\n0x30370094: 0x%s\n0x30370098: 0x%s\n0x3037009c: 0x%s\n' "$1" "$2" "$3" "$4" ;;
*sha256sum*) if [ -e "$st/badsha" ]; then echo "0000  zephyr.bin"; else echo "$FAKE_X2_SHA  zephyr.bin"; fi ;;
*kexec_zephyr*--crash*)
    # refuse1, refuse3: the loader refuses with that exit code, nothing jumps
    for r in 1 3; do
        [ -e "$st/refuse$r" ] || continue
        echo "refuse $r" >> "$st/log"
        echo "kexec_zephyr: the interrupt check refused: an unknown chip (fake)" >&2
        exit $r
    done
    echo "jump" >> "$st/log"; cp "$st/autostart" "$st/running"; echo fake-boot-id-2 > "$st/bootid" ;;
"uname -n") echo x2-fake.invalid ;;
*boot_id*) cat "$st/bootid" 2>/dev/null || echo fake-boot-id ;;
*/proc/uptime*) echo 30.0 ;;
esac
exit 0
EOF
printf '#!/bin/sh\necho "scp $*" >> "$FAKE_X2/log"\nexit 0\n' > "$S/x2stub/scp"
# ping: lost once (the jump), then back; never answered with the flag noping
# (a task machine that reaches the board through a forwarded ssh port)
printf '#!/bin/sh\n[ -e "$FAKE_X2/noping" ] && exit 1\n[ -e "$FAKE_X2/pinged" ] && exit 0\n: > "$FAKE_X2/pinged"\nexit 1\n' > "$S/x2stub/ping"
printf '#!/bin/sh\nexit 0\n' > "$S/x2tools/kexec_zephyr"
cp "$S/x2tools/kexec_zephyr" "$S/x2tools/snvs_lpgpr"
chmod +x "$S/x2stub/ssh" "$S/x2stub/scp" "$S/x2stub/ping" "$S/x2tools/kexec_zephyr" "$S/x2tools/snvs_lpgpr"
x2sha=$(sha256sum "$S/img/x2.bin" | cut -d' ' -f1)
# x2board RUNNING AUTOSTART [FLAG...]: a fresh fake board (names space-separated)
x2board() {
    rm -rf "$S/x2b"
    mkdir -p "$S/x2b"
    printf '%s\n' $1 | grep . > "$S/x2b/running"
    printf '%s\n' $2 | grep . > "$S/x2b/autostart"
    echo "0000000a 00000000 00000000 00000000" > "$S/x2b/lpgpr"
    shift 2
    for f in "$@"; do : > "$S/x2b/$f"; done
}
# x2run VERB NAME [VAR=VALUE...]: board.sh x2 VERB against the fake board, in its own
# log directory; X2_OUT its output, X2_RC its exit code, X2_RD the run directory
x2run() {
    local verb=$1 name=$2
    shift 2
    # the output goes to a file the fake board reads (the UNDO line before a stop)
    env BOARD_HOST=tester@x2-fake.invalid LOCK="$S/x2-$name.lock" LOCK_WAIT=0 X2_TOOLS="$S/x2tools" FAKE_X2="$S/x2b" \
        FAKE_X2_LOGS="$S/x2logs-$name" FAKE_X2_OUT="$S/x2out-$name" FAKE_X2_SHA="$x2sha" "$@" PATH="$S/x2stub:$PATH" \
        "$B" x2 "$verb" "$S/img/x2.bin" "$S/x2logs-$name" "$name" > "$S/x2out-$name" 2>&1
    X2_RC=$?
    X2_OUT=$(cat "$S/x2out-$name")
    X2_RD=$(ls -d "$S/x2logs-$name"/*/ 2>/dev/null | head -1)
    X2_RD=${X2_RD%/}
}
# line KEY=VALUE-PREFIX FILE: the first line number that starts so (0 when none)
line() { grep -n -m1 -F -- "$1" "$2" | cut -d: -f1 | grep . || echo 0; }
x2measured='board_measured=Armadillo-X2 (i.MX 8M Plus, GC7000UL), stands in for the Verdin iMX8MP'

x2board slint-launcher ""
x2run run noopt
check "x2, slint-launcher running, no X2_STOP_APPS: refused rc 3 'something is running (containers 1)', kept in meta.txt" \
    eval '[ "$X2_RC" = 3 ] && hs "$X2_OUT" | grep -q "board.sh x2: something is running (containers 1)$" &&
          grep -qx "refused=something is running (containers 1)" "$X2_RD/meta.txt" && grep -qx "refused_rc=3" "$X2_RD/meta.txt"'
check "x2, no X2_STOP_APPS: no container listed, stopped or started, nothing staged, the container still running" \
    eval '! grep -q "podman ps --format\|podman stop\|podman start\|^scp \|^jump" "$S/x2b/log" && grep -qx slint-launcher "$S/x2b/running"'
check "x2 record: meta.txt names the Armadillo-X2 as the board measured, standing in for the Verdin iMX8MP (a refused run too)" \
    eval 'grep -qxF "$x2measured" "$X2_RD/meta.txt" && grep -qx "board=x2" "$X2_RD/meta.txt"'

x2board slint-launcher ""
x2run run optin X2_STOP_APPS=1
check "x2, X2_STOP_APPS=1, slint-launcher running: the undo printed, the run jumps and comes back (no refusal)" \
    eval 'hs "$X2_OUT" | grep -q "board.sh x2: X2_STOP_APPS: undo: podman start slint-launcher$" && grep -qx jump "$S/x2b/log" &&
          ! grep -q "^refused" "$X2_RD/meta.txt" && grep -qx "back=1" "$X2_RD/meta.txt" && grep -qxF "$x2measured" "$X2_RD/meta.txt"'
check "x2, X2_STOP_APPS=1: undo=podman start slint-launcher is in meta.txt before podman stop runs (the board saw it there), before app_stop" \
    eval 'grep -qx "stop slint-launcher: undo recorded before it" "$S/x2b/log" &&
          [ "$(line "undo=podman start slint-launcher" "$X2_RD/meta.txt")" -gt 0 ] &&
          [ "$(line "undo=podman start slint-launcher" "$X2_RD/meta.txt")" -lt "$(line "app_stop=slint-launcher" "$X2_RD/meta.txt")" ] &&
          grep -qx "apps_stopped=slint-launcher" "$X2_RD/meta.txt"'
check "x2, X2_STOP_APPS=1: list, then stop -t 5, then the readiness read again says containers=0, then staging and the jump" \
    eval 'l=$(line "ssh podman ps --format" "$S/x2b/log"); s=$(line "ssh podman stop -t 5 slint-launcher" "$S/x2b/log");
          j=$(line "jump" "$S/x2b/log"); c=$(line "scp " "$S/x2b/log");
          [ "$l" -gt 0 ] && [ "$l" -lt "$s" ] && [ "$s" -lt "$c" ] && [ "$c" -lt "$j" ] &&
          grep -q "^board_state=openrc settled .* containers=1 " "$X2_RD/meta.txt" &&
          grep -q "^board_state_stopped=openrc settled .* containers=0 " "$X2_RD/meta.txt"'
check "x2, X2_STOP_APPS=1, no autostart: after the return slint-launcher is not running, the undo runs once and is recorded" \
    eval '[ "$(grep -c "^ssh podman start slint-launcher$" "$S/x2b/log")" = 1 ] &&
          [ "$(line "ssh podman start slint-launcher" "$S/x2b/log")" -gt "$(line "jump" "$S/x2b/log")" ] &&
          grep -qx "app_back=slint-launcher not running after the return: undo run once (podman start slint-launcher, rc 0), running now" "$X2_RD/meta.txt" &&
          grep -qx slint-launcher "$S/x2b/running"'
check "x2, X2_STOP_APPS=1: the record is redacted (no board host name), and no autostart or config command ran" \
    eval '! grep -rq "x2-fake.invalid" "$X2_RD" && ! grep -q "atmark\|rc-update\|rc-service\|set_autostart\|podman update" "$S/x2b/log"'

x2board slint-launcher slint-launcher
x2run run optback X2_STOP_APPS=1
check "x2, X2_STOP_APPS=1, the container autostarts: after the return it is running again, recorded, no undo run" \
    eval 'grep -qx "app_back=slint-launcher running again after the return" "$X2_RD/meta.txt" && ! grep -q "podman start" "$S/x2b/log"'

x2board "slint-launcher slint-home-automation" ""
x2run run opttwo X2_STOP_APPS=1
check "x2, X2_STOP_APPS=1, two containers: both undo lines recorded before the first stop, both stopped, both started after the return" \
    eval 'grep -qx "stop slint-launcher: undo recorded before it" "$S/x2b/log" && grep -qx "stop slint-home-automation: undo recorded before it" "$S/x2b/log" &&
          [ "$(line "undo=podman start slint-home-automation" "$X2_RD/meta.txt")" -lt "$(line "app_stop=slint-launcher" "$X2_RD/meta.txt")" ] &&
          [ "$(grep -c "^app_back=.* not running after the return: undo run once .* running now$" "$X2_RD/meta.txt")" = 2 ]'

x2board "" ""
x2run run optnone X2_STOP_APPS=1
check "x2, X2_STOP_APPS=1, nothing running (the board as the 11-27 probe read it): nothing listed, stopped or started; one readiness read" \
    eval '! grep -q "podman ps --format\|podman stop\|podman start" "$S/x2b/log" && grep -qx jump "$S/x2b/log" &&
          [ "$(grep -c "rc-status -r" "$S/x2b/log")" = 1 ] && ! grep -q "^undo=\|^app_" "$X2_RD/meta.txt"'

x2board slint-launcher "" unsettled
x2run run optunsettled X2_STOP_APPS=1
check "x2, X2_STOP_APPS=1, OpenRC unsettled: refused on that word before anything is stopped" \
    eval '[ "$X2_RC" = 3 ] && hs "$X2_OUT" | grep -q "OpenRC is .unsettled., not settled" && ! grep -q "podman ps --format\|podman stop" "$S/x2b/log" &&
          grep -qx slint-launcher "$S/x2b/running"'

x2board slint-launcher "" badsha
x2run run optbadsha X2_STOP_APPS=1
check "x2, X2_STOP_APPS=1, a refusal after the stop (the image reads back wrong): no jump, the undo runs and is recorded" \
    eval '[ "$X2_RC" = 3 ] && ! grep -qx jump "$S/x2b/log" && grep -q "^ssh podman start slint-launcher$" "$S/x2b/log" &&
          grep -qx "app_back=slint-launcher not running after the refusal: undo run once (podman start slint-launcher, rc 0), running now" "$X2_RD/meta.txt" &&
          grep -q "^refused=the staged image reads back as" "$X2_RD/meta.txt" && grep -qx slint-launcher "$S/x2b/running"'

x2board slint-launcher ""
x2run stage optstage X2_STOP_APPS=1
check "x2 stage, X2_STOP_APPS=1: stopped for the stage, started again at its end (no jump), verdict=staged" \
    eval '[ "$X2_RC" = 0 ] && hs "$X2_OUT" | grep -q "^verdict=staged board=x2 " && ! grep -qx jump "$S/x2b/log" &&
          grep -qx "app_back=slint-launcher not running after the stage: undo run once (podman start slint-launcher, rc 0), running now" "$X2_RD/meta.txt" &&
          grep -qx slint-launcher "$S/x2b/running"'

x2board "" ""
x2run run sel SEL=4272
check "x2 run, SEL=4272 (gl_test case 222's dtpu page): w1 = 534510b0 in LPGPR2, LPGPR0 kept, sel recorded" \
    eval 'grep -q "snvs_lpgpr write 0x0000000a 0x00000000 0x534510b0 0x00000000" "$S/x2b/log" && grep -qx "sel=4272" "$X2_RD/meta.txt"'
for sel in 0x1000 0x1004; do
    out=$(SEL=$sel dry x2 run "$S/img/x2.bin" "$S/logs" 2>&1)
    check "x2 dry run, SEL=$sel (a glmark2 PERF page): w1 = 5345${sel#0x} in LPGPR2" \
        eval 'hs "$out" | grep -qF "write <LPGPR0 as read> 0x00000000 0x5345${sel#0x} 0x00000000"'
done
out=$(X2_STOP_APPS=1 dry x2 run "$S/img/x2.bin" "$S/logs" 2>&1)
rc=$?
check "x2 dry run, X2_STOP_APPS=1: rc 0, the list and stop line before the second readiness read, the return check after the jump, the X2 record line" \
    eval '[ "$rc" = 0 ] && [ "$(hs "$out" | grep -c "rc-status -r")" = 2 ] &&
          hs "$out" | grep -qF "undo '"'"'podman start <name>'"'"' printed and recorded first, then podman stop -t 5 <name>" &&
          hs "$out" | grep -qF "after the return: each stopped container running again" &&
          hs "$out" | grep -qF "meta.txt: board_measured=Armadillo-X2 (i.MX 8M Plus, GC7000UL)"'
out=$(dry x2 run "$S/img/x2.bin" "$S/logs" 2>&1)
check "x2 dry run without X2_STOP_APPS: no container list, stop or return check" eval '! hs "$out" | grep -q "podman ps --format\|X2_STOP_APPS"'
out=$(X2_STOP_APPS=yes dry x2 run "$S/img/x2.bin" "$S/logs" 2>&1)
rc=$?
check "x2, X2_STOP_APPS=yes: rc 2, the two values named" eval '[ "$rc" = 2 ] && hs "$out" | grep -q "X2_STOP_APPS=.yes.: 1 "'

# X2_STOP_CONTAINERS: the same opt-in under the picture sessions' name
x2board slint-launcher ""
x2run run cnoopt X2_STOP_CONTAINERS=0
check "x2, X2_STOP_CONTAINERS=0, slint-launcher running: the refusal unchanged (rc 3, the same line and meta.txt), no UNDO line, nothing listed or stopped" \
    eval '[ "$X2_RC" = 3 ] && hs "$X2_OUT" | grep -q "board.sh x2: something is running (containers 1)$" &&
          grep -qx "refused=something is running (containers 1)" "$X2_RD/meta.txt" && ! hs "$X2_OUT" | grep -q "^UNDO" &&
          ! grep -q "podman ps --format\|podman stop\|podman start\|^scp \|^jump" "$S/x2b/log" && grep -qx slint-launcher "$S/x2b/running"'
x2board slint-launcher ""
x2run run conopt X2_STOP_CONTAINERS=1
check "x2, X2_STOP_CONTAINERS=1: 'UNDO: podman start slint-launcher' printed before podman stop ran (the board read it in the output), the run jumps and comes back" \
    eval 'hs "$X2_OUT" | grep -qx "UNDO: podman start slint-launcher" && grep -qx "stop slint-launcher: UNDO line printed before it" "$S/x2b/log" &&
          grep -qx "stop slint-launcher: undo recorded before it" "$S/x2b/log" && grep -qx jump "$S/x2b/log" && grep -qx "back=1" "$X2_RD/meta.txt"'
check "x2, X2_STOP_CONTAINERS=1: only podman stop (no rm, no autostart or config command), the names in meta.txt and on the verdict line" \
    eval '! grep -q "podman rm\|podman update\|atmark\|rc-update\|rc-service\|tailscale\|sshd\|modprobe\|rmmod" "$S/x2b/log" &&
          grep -qx "apps_stopped=slint-launcher" "$X2_RD/meta.txt" &&
          hs "$X2_OUT" | grep -q "^board.sh x2 conopt rc=.* containers_stopped=slint-launcher"'
x2board "slint-launcher slint-home-automation" ""
x2run run contwo X2_STOP_CONTAINERS=1
check "x2, X2_STOP_CONTAINERS=1, two containers: both UNDO lines before the first stop, the verdict line names both" \
    eval '[ "$(hs "$X2_OUT" | grep -n -m1 "^UNDO: podman start slint-home-automation$" | cut -d: -f1)" -gt 0 ] &&
          [ "$(grep -c "UNDO line printed before it" "$S/x2b/log")" = 2 ] &&
          hs "$X2_OUT" | grep -q " containers_stopped=slint-launcher,slint-home-automation"'
x2board "" ""
x2run run connone X2_STOP_CONTAINERS=1
check "x2, X2_STOP_CONTAINERS=1, nothing running: no UNDO line, nothing stopped, no containers_stopped on the verdict line" \
    eval '! hs "$X2_OUT" | grep -q "^UNDO" && ! grep -q "podman stop" "$S/x2b/log" && ! hs "$X2_OUT" | grep -q containers_stopped'
out=$(X2_STOP_CONTAINERS=1 dry x2 run "$S/img/x2.bin" "$S/logs" x 2>&1)
rc=$?
check "x2 dry run, X2_STOP_CONTAINERS=1: rc 0, the list, then the UNDO podman start line, then the podman stop line, then the second readiness read" \
    eval 'l=$(hs "$out" | grep -n -m1 "^DRY board\\$ podman ps --format" | cut -d: -f1); u=$(hs "$out" | grep -n -m1 "^UNDO: podman start <name>" | cut -d: -f1);
          p=$(hs "$out" | grep -n -m1 "^DRY board\\$ podman stop -t 5 <name>" | cut -d: -f1);
          [ "$rc" = 0 ] && [ -n "$l" ] && [ -n "$u" ] && [ -n "$p" ] && [ "$l" -lt "$u" ] && [ "$u" -lt "$p" ] && [ "$(hs "$out" | grep -c "rc-status -r")" = 2 ]'
out=$(X2_STOP_CONTAINERS=0 dry x2 run "$S/img/x2.bin" "$S/logs" x 2>&1)
check "x2 dry run, X2_STOP_CONTAINERS=0: no container list, UNDO, stop or return check" eval '! hs "$out" | grep -q "podman ps --format\|^UNDO\|podman stop"'
out=$(X2_STOP_CONTAINERS=yes dry x2 run "$S/img/x2.bin" "$S/logs" 2>&1)
rc=$?
check "x2, X2_STOP_CONTAINERS=yes: rc 2, the value named, no board command" eval '[ "$rc" = 2 ] && hs "$out" | grep -q "X2_STOP_CONTAINERS=.yes.: 1 " && ! hs "$out" | grep -q "^DRY board"'
out=$(X2_STOP_CONTAINERS=1 X2_STOP_APPS=0 dry x2 run "$S/img/x2.bin" "$S/logs" 2>&1)
rc=$?
check "x2, X2_STOP_CONTAINERS=1 with X2_STOP_APPS=0: rc 2, both named, no board command" eval '[ "$rc" = 2 ] && hs "$out" | grep -q "differ: set one" && ! hs "$out" | grep -q "^DRY board"'

# the lease off the eMMC: /tmp on the x2 (its /var/tmp is the eMMC), /var/tmp elsewhere unchanged
out=$(dry x2 run "$S/img/x2.bin" "$S/logs" 2>&1)
check "x2 dry run: the lease is /tmp/yakogl-board.lease (the tmpfs), never /var/tmp (the X2's eMMC)" \
    eval 'hs "$out" | grep -q "take /tmp/yakogl-board.lease" && ! hs "$out" | grep -q "/var/tmp"'
out=$(dry imx8mp run "$S/img/imx8mp.bin" "$S/logs" 2>&1)
check "imx8mp dry run: the lease stays /var/tmp/yakogl-board.lease" grep -q "take /var/tmp/yakogl-board.lease" <<HS
$out
HS
x2board "" ""
x2run run leasetmp
check "x2 run on the fake board: every lease command names /tmp/yakogl-board.lease, none /var/tmp" \
    eval 'grep -q "^ssh .*/tmp/yakogl-board.lease" "$S/x2b/log" && ! grep -q "/var/tmp" "$S/x2b/log"'

# the loader's refusal (exit 1 or 3): verdict=refused at once with its message, no wait, no not_back
for r in 1 3; do
    x2board "" "" "refuse$r"
    s0=$(date +%s)
    x2run run "refused$r"
    s1=$(date +%s)
    check "x2, the loader exits $r: rc 3 within seconds (no 1500 s wait), verdict=refused with the loader's message, no not_back" \
        eval '[ "$X2_RC" = 3 ] && [ $((s1 - s0)) -lt 60 ] && grep -qx "refuse '"$r"'" "$S/x2b/log" && ! grep -qx jump "$S/x2b/log" &&
              hs "$X2_OUT" | grep -q "rc=3 verdict=refused " && ! hs "$X2_OUT" | grep -q "not_back" &&
              hs "$X2_OUT" | grep -q "kexec_zephyr refused (exit '"$r"'): kexec_zephyr: the interrupt check refused: an unknown chip (fake)"'
    check "x2, the loader exits $r: meta.txt keeps refused_rc=3, the loader's message, jump=refused, no t_reboot and no back; tally says refused" \
        eval 'grep -qx "refused_rc=3" "$X2_RD/meta.txt" && grep -qx "jump=refused (exit '"$r"')" "$X2_RD/meta.txt" &&
              grep -q "^refused=kexec_zephyr refused (exit '"$r"'): kexec_zephyr: the interrupt check refused" "$X2_RD/meta.txt" &&
              ! grep -q "^t_reboot=\|^back=\|^rc_cycle=" "$X2_RD/meta.txt" &&
              { t=$("$B" x2 tally "$X2_RD" 2>&1); hs "$t" | grep -q "rc=3 verdict=refused "; }'
done
x2board slint-launcher "" refuse1
x2run run refusedapps X2_STOP_APPS=1
check "x2, X2_STOP_APPS=1, the loader refuses: the stopped container is started again (the refusal's undo)" \
    eval '[ "$X2_RC" = 3 ] && grep -q "^app_back=slint-launcher not running after the refusal: undo run once" "$X2_RD/meta.txt" &&
          grep -qx slint-launcher "$S/x2b/running"'

# no ping from this machine (a forwarded ssh port): the ssh reply with a new boot_id is the return
x2board "" "" noping
x2run run noping
check "x2, the board never answers ping: back through ssh (a new boot_id), the timeline says ping n/a, verdict not not_back" \
    eval 'grep -qx jump "$S/x2b/log" && grep -qx "back=1" "$X2_RD/meta.txt" && ! grep -q "^rc_cycle=" "$X2_RD/meta.txt" &&
          grep -q "^timeline=jump 0s, ping n/a (no reply; a new boot_id over ssh is the return), ssh back [0-9]*s, route --crash$" "$X2_RD/meta.txt" &&
          ! hs "$X2_OUT" | grep -q "not_back"'
x2board "" ""
x2run run pingok
check "x2, ping lost once and answering again at the ssh return: the timeline as before (ping lost, ping back, ssh back), no ping n/a" \
    grep -q "^timeline=jump 0s, ping lost [0-9]*s, ping back [0-9]*s, ssh back [0-9]*s, route --crash$" "$X2_RD/meta.txt"
check "x2 dry runs here: nothing written on the host, no stub ran" eval '[ ! -e "$S/logs" ] && untouched'

echo "== 7. the pi5 console file (BOARD_UART=file:<path>) and tools/console_unescape.py"
PC="$TD/board/pi5-console"
U() { python3 -I "$HERE/console_unescape.py" "$@"; }
U --json --since 1000 < "$PC/replies.jsonl" > "$S/unesc-json.raw" 2> "$S/unesc-json.err"
same "console-unescape --json: the fixture's three serial_read replies give the console's bytes (\xNN, CRLF, TAB, a backslash, UTF-8, a non-UTF-8 byte)" \
    "$PC/expected.raw" "$S/unesc-json.raw"
check "console-unescape --json: one summary line, from 1000 next 1341, 341 bytes, no warning" \
    eval '[ "$(cat "$S/unesc-json.err")" = "console-unescape: from 1000 next 1341, 341 bytes, more false, truncated false" ]'
U < "$PC/escaped.txt" > "$S/unesc-text.raw"
same "console-unescape (text): the output string as it reads inside the quotes gives the same bytes, the input's own newline dropped" \
    "$PC/expected.raw" "$S/unesc-text.raw"
out=$(sed -n '2,3p' "$PC/replies.jsonl" | U --json --since 1000 2>&1 > "$S/unesc-gap.raw"); rc=$?
check "console-unescape --json: replies that do not start at --since are a gap: rc 3, nothing written" \
    eval '[ "$rc" = 3 ] && hs "$out" | grep -q "gap: a reply starts at 1120, expected 1000" && [ ! -s "$S/unesc-gap.raw" ]'
out=$(sed -n '1p;3p' "$PC/replies.jsonl" | U --json 2>&1 > "$S/unesc-gap.raw"); rc=$?
check "console-unescape --json: a reply missing between two is a gap: rc 3, nothing written" \
    eval '[ "$rc" = 3 ] && hs "$out" | grep -q "gap: a reply starts at 1200, expected 1120" && [ ! -s "$S/unesc-gap.raw" ]'
out=$(printf '%s' '{"bytes":7,"from_offset":15,"next_offset":22,"output":"a\\x1b\\b"}' | U --json 2>&1 > "$S/unesc-lit.raw"); rc=$?
check "console-unescape --json: the console's own four characters \\x1b read as the byte, warned (7 bytes said, 4 written), rc 0" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "warning: the reply from 15 says 7 bytes, 4 written" && [ "$(od -An -tx1 "$S/unesc-lit.raw" | tr -d " ")" = "611b5c62" ]'

# the dry run: the file checked and followed, no bridge probe, no stty, no fd scan, the path never printed
out=$(BOARD_HOST=tester@pi5-fake.example BOARD_UART="file:$S/pi5con-dry/feed.console" dry pi5 run "$S/img/pi5.bin" "$S/logs" 2>&1); rc=$?
check "pi5 dry run, BOARD_UART=file:: rc 0, the console file checked and followed, no probe, capture, stty or fd scan, the path never printed" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "test the console file <BOARD_UART>" && hs "$out" | grep -q "follow <BOARD_UART> from its size now" &&
          ! hs "$out" | grep -q "am62p_netboot_uart.py\|stty\|/proc/<pid>/fd" && ! hs "$out" | grep -q "pi5con-dry\|feed.console\|pi5-fake" && untouched'
out=$(BOARD_UART="file:$S/pi5con-dry/feed.console" dry pi4 run "$S/img/pi4.bin" "$S/logs" 2>&1)
check "pi4 dry run, BOARD_UART=file:: the file mode as the pi5's (file checked and followed, no stty, no fd scan, the path never printed)" \
    eval 'hs "$out" | grep -q "test the console file <BOARD_UART>" && hs "$out" | grep -q "follow <BOARD_UART> from its size now" &&
          ! hs "$out" | grep -q "stty\|/proc/<pid>/fd" && ! hs "$out" | grep -q "pi5con-dry\|feed.console"'

# the busy bridge (the leased console's MCP holds it): the pi5's refusal names the file mode
# (board.sh is bash, its function holds arrays: the harness runs under bash)
cat > "$S/busy.sh" <<'HS'
eval "$(sed -n '/^pi4_uart_free() {/,/^}/p' "$2")"
BOARD=$1 BOARD_UART=bridge.invalid:40001 DRY=0
uart_is_file() { return 1; }
uart_is_bridge() { return 0; }
uart_is_rfc2217() { return 1; }
uart_cli_set() { UART_CLI=(sh -c 'exit 4' probe); UART_TAIL=(); }
scrub() { cat; }
sleep() { :; }
die() { echo "die: $1"; exit 3; }
pi4_uart_free
HS
busy() { # busy BOARD: pi4_uart_free against a bridge whose probe answers busy (rc 4)
    bash "$S/busy.sh" "$1" "$B" 2>&1
}
out=$(busy pi5); rc=$?
check "pi5, the bridge busy after 5 tries: rc 3, the message names BOARD_UART=file:, console_unescape.py and the procedure" \
    eval '[ "$rc" = 3 ] && hs "$out" | grep -q "die: BOARD_UART bridge is busy (another client holds it) after 5 tries. A leased console.s MCP holds the bridge: run with BOARD_UART=file:<path> .*tools/console_unescape.py --json .*The pi5 console file"'
out=$(busy pi4); rc=$?
check "pi4, the bridge busy: the message as before (no file mode named)" \
    eval '[ "$rc" = 3 ] && [ "$out" = "die: BOARD_UART bridge is busy (another client holds it) after 5 tries" ]'
unset -f pi4_uart_free busy

# an image copied out of its build tree: BOARD_BUILD_DIR names the build directory
BO=1 # image_build is board.sh's (bash)
check "image_build, BOARD_BUILD_DIR: the ids of that directory's build.ninja for an image copied out of it" \
    eval '[ "$(BOARD_BUILD_DIR="$S/bd-t6" image_build "$S/img/pi5.bin")" = "T6_DEQP_BUILD=v0.1.0-7-g0123abcd" ] &&
          [ "$(image_build "$S/img/pi5.bin")" = "absent (no build id in a build.ninja beside the image)" ]'
BO=0

# a file-mode run against a fake Pi 5: its ssh answers the reads and runs the
# firmware commands on a directory standing in for /boot/firmware (and one
# for its mktemp's /tmp directory; sudo dropped); the reboot only changes the
# boot_id. The test feeds the console
# file as the session agent does: the three replies through console_unescape.py,
# one at a time after the reboot, the second ending inside a line.
mkdir -p "$S/p5stub" "$S/p5b/fw" "$S/p5b/tmp" "$S/pi5con"
cat > "$S/p5stub/ssh" <<'STUB'
#!/bin/bash
st=$FAKE_P5
for c; do cmd=$c; done
echo "ssh $cmd" >> "$st/log"
case $cmd in
*yakogl-board.lease*) exit 0 ;;
*reboot*) echo rebooted >> "$st/log"; echo fake-boot-id-2 > "$st/bootid"; exit 0 ;;
*shutdown* | *poweroff*) exit 99 ;;
*boot_id*) cat "$st/bootid" ;;
"uname -n") echo pi5-fake-host ;;
who | *SSH_CONNECTION*) ;;
*vcgencmd*) echo throttled=0x0 ;;
*"df -B1"*) echo 999999999999 ;;
"mktemp -d") mkdir "$st/tmp/d.$$" && echo "/tmp/yk-fake-board/d.$$" ;;
*/boot/firmware* | */tmp/yk-fake-board/* | "sudo -n true" | true)
    cmd=${cmd//\/boot\/firmware/$st/fw}
    cmd=${cmd//\/tmp\/yk-fake-board/$st/tmp}
    cmd=${cmd//sudo -n /}
    cmd=${cmd//sudo /}
    exec bash -c "$cmd" ;;
*) echo "unknown $cmd" >> "$st/log"; exit 97 ;;
esac
exit 0
STUB
chmod +x "$S/p5stub/ssh"
echo fake-boot-id-1 > "$S/p5b/bootid"
feed="$S/pi5con/feed.console"
# what the file held before the capture (Linux's login prompt): not this run's
printf 'pi5-fake-host login: rpi5_mbox: done (stale, before the capture)\r\n' > "$feed"
env BOARD_HOST=tester@pi5-fake.example BOARD_UART="file:$feed" LOCK="$S/p5.lock" LOCK_WAIT=0 BOARD_TAIL_S=0 \
    RUN_BOUND=60 RETURN_BOUND=30 FAKE_P5="$S/p5b" PATH="$S/p5stub:$PATH" \
    "$B" pi5 run "$S/img/pi5.bin" "$S/p5logs" con71 > "$S/p5.out" 2>&1 &
p5pid=$!
for _ in $(seq 1 300); do grep -qx rebooted "$S/p5b/log" 2>/dev/null && break; kill -0 "$p5pid" 2>/dev/null || break; sleep 0.1; done
for i in 1 2 3; do
    sleep 1
    sed -n "${i}p" "$PC/replies.jsonl" | U --json >> "$feed" 2>/dev/null
done
wait "$p5pid"; p5rc=$?
P5_RD=$(ls -d "$S/p5logs"/*/ 2>/dev/null | head -1); P5_RD=${P5_RD%/}
check "pi5 file-mode run: rc 0, the reboot sent, the end seen, verdict done from the probe's end line (legacy:rpi5_mbox_done)" \
    eval '[ "$p5rc" = 0 ] && grep -qx rebooted "$S/p5b/log" && grep -qx "end_seen=1" "$P5_RD/meta.txt" &&
          grep -q "board.sh pi5 con71 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:rpi5_mbox_done " "$S/p5.out"'
check "pi5 file-mode run: console.raw is the fed bytes from the capture's start (the stale line before it skipped)" \
    cmp -s "$PC/expected.raw" "$P5_RD/console.raw"
check "pi5 file-mode run: console.txt holds every fed line stamped 'HH:MM:SS', CRs and NULs dropped, the split line whole, the stale line absent" \
    eval '[ "$(sed -E "s/^[0-9]{2}:[0-9]{2}:[0-9]{2} //" "$P5_RD/console.txt" | od -An -tx1 | tr -d " \n")" = "$(tr -d "\r\000" < "$PC/expected.raw" | od -An -tx1 | tr -d " \n")" ] &&
          [ "$(grep -ac "" "$P5_RD/console.txt")" = 7 ] && ! grep -aq stale "$P5_RD/console.txt" &&
          ! grep -avE "^[0-9]{2}:[0-9]{2}:[0-9]{2} " "$P5_RD/console.txt" | grep -aq .'
check "pi5 file-mode run: meta.txt marks the capture (console_capture=file, console_file_start with the offset the file had)" \
    eval 'grep -qx "console_capture=file" "$P5_RD/meta.txt" && grep -qE "^console_file_start=[0-9-]+ [0-9:]+ offset 66$" "$P5_RD/meta.txt" &&
          grep -q "^console=console file (BOARD_UART=file:" "$P5_RD/meta.txt"'
check "pi5 file-mode run: the tally of the record gives the same verdict" \
    says pi5 "$P5_RD" "rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:rpi5_mbox_done "
check "pi5 file-mode run: firmware put back (no tryboot.txt, no staged image), nothing unknown sent, no bridge or device command" \
    eval '[ -z "$(ls -A "$S/p5b/fw")" ] && ! grep -q "^unknown" "$S/p5b/log" && ! grep -q "am62p_netboot_uart\|stty" "$S/p5.out"'
check "pi5 file-mode run: neither the console file's path, the host nor the user in the output or the record" \
    eval '! grep -rqF "$S/pi5con" "$S/p5.out" "$P5_RD" && ! grep -rq "pi5-fake\|tester@" "$S/p5.out" "$P5_RD"'

echo "== 7b. the reTerminal's console file (BOARD_UART=file:<path>) grows while board.sh runs"
# the farm's reterminal-console is read by the agent's tool layer, which appends
# to a file as the board prints. The file already holds an old end line and an
# old 'verdict=done' (an earlier run): neither may satisfy this run; the run
# starts from the file's end. The writer appends CRLF chunks, one of them twice.
mkdir -p "$S/rtstub" "$S/rtcon2"
sed -e 's/^\*vcgencmd\*)/*lsblk*) echo 0; exit 0 ;;\n*vcgencmd*)/' "$S/p5stub/ssh" | sed 's/FAKE_P5/FAKE_RT/' > "$S/rtstub/ssh"
chmod +x "$S/rtstub/ssh"
rt_run() { # rt_run NAME FEED BOUND: the run in the background (RT_PID), a fresh fake board
    rm -rf "$S/rtb" "$S/rtlogs-$1"; mkdir -p "$S/rtb/fw" "$S/rtb/tmp"; echo fake-boot-id-1 > "$S/rtb/bootid"
    env BOARD_HOST=rt-fake.example RETERMINAL_CONSOLE_LOG="$2" LOCK="$S/rt.lock" LOCK_WAIT=0 BOARD_TAIL_S=0 \
        RUN_BOUND="$3" RETURN_BOUND=30 FAKE_RT="$S/rtb" PATH="$S/rtstub:$PATH" \
        "$B" reterminal run "$S/img/reterminal.bin" "$S/rtlogs-$1" "$1" > "$S/rt-$1.out" 2>&1 &
    RT_PID=$!
}
rt_wait_reboot() { for _ in $(seq 1 300); do grep -qx rebooted "$S/rtb/log" 2>/dev/null && break; kill -0 "$RT_PID" 2>/dev/null || break; sleep 0.1; done; }
stale='v3d_gl_test RECORD end verdict=done (stale, from an earlier run)'
# (a) nothing new is written: the old end line must not end the run
feed="$S/rtcon2/a.console"
printf 'rt-fake login:\r\n%s\r\n' "$stale" > "$feed"
rt_run RTA "$feed" 6; rt_wait_reboot
wait "$RT_PID"; rta_rc=$?
RTA_RD=$(ls -d "$S/rtlogs-RTA"/*/ 2>/dev/null | head -1); RTA_RD=${RTA_RD%/}
check "reterminal console file: an old end line and verdict=done before the run do not satisfy it (end_seen=0, console.txt empty of them)" \
    eval '[ -n "$RTA_RD" ] && grep -qx "end_seen=0" "$RTA_RD/meta.txt" && ! grep -aq "stale" "$RTA_RD/console.txt" && ! grep -q "verdict=done" "$S/rt-RTA.out"'
# (b) a writer appends CRLF chunks in the background, one chunk twice, the new end last
feed="$S/rtcon2/b.console"
printf 'rt-fake login:\r\n%s\r\n' "$stale" > "$feed"
rt_run RTB "$feed" 60; rt_wait_reboot
( sleep 1; printf 'board: PM watchdog resets\r\nv3d: starting\r\n' >> "$feed"
  sleep 1; printf 'v3d: chunk, repeated\r\n' >> "$feed"; printf 'v3d: chunk, repeated\r\n' >> "$feed"
  sleep 1; printf 'v3d_gl_test RECORD en' >> "$feed"; sleep 1; printf 'd verdict=done (new)\r\n' >> "$feed" ) &
wpid=$!
wait "$RT_PID"; rtb_rc=$?; wait "$wpid"
RTB_RD=$(ls -d "$S/rtlogs-RTB"/*/ 2>/dev/null | head -1); RTB_RD=${RTB_RD%/}
check "reterminal console file: the new end line (split across two appends, CRLF) ends the run: rc 0, end_seen=1, verdict done, the reboot sent" \
    eval '[ "$rtb_rc" = 0 ] && grep -qx rebooted "$S/rtb/log" && grep -qx "end_seen=1" "$RTB_RD/meta.txt" && grep -q "board.sh reterminal RTB rc=0 verdict=done " "$S/rt-RTB.out"'
check "reterminal console file: console.txt holds the new lines (CRs dropped, the repeated chunk twice, the split line whole) and not the old text" \
    eval '! grep -aq "stale" "$RTB_RD/console.txt" && ! grep -aq "login" "$RTB_RD/console.txt" && [ "$(grep -ac "v3d: chunk, repeated" "$RTB_RD/console.txt")" = 2 ] &&
          grep -aq "v3d_gl_test RECORD end verdict=done (new)$" "$RTB_RD/console.txt" && ! grep -aq "$(printf "\r")" "$RTB_RD/console.txt"'
check "reterminal console file: the path and the host are in neither the output nor the record" \
    eval '! grep -rqF "$S/rtcon2" "$S/rt-RTB.out" "$RTB_RD" && ! grep -rq "rt-fake" "$S/rt-RTB.out" "$RTB_RD"'

echo "== 8. Armadillo-X2 from U-Boot (BOARD_BOOT=uboot-mmc) under --dry-run"
# its own stubs: any of them running is a failure of --dry-run
mkdir -p "$S/x2u/stub"
for c in ssh scp curl ping fuser flock stty sudo kexec; do
    printf '#!/bin/sh\necho "%s $*" >> "%s/x2u/touched"\nexit 99\n' "$c" "$S" > "$S/x2u/stub/$c"
    chmod +x "$S/x2u/stub/$c"
done
x2u() { PATH="$S/x2u/stub:$PATH" BOARD_BOOT=uboot-mmc "$B" --dry-run x2 "$@"; }
# x2u_before OUT A B: the first line matching A comes before the first matching B
x2u_before() {
    local a b
    a=$(hs "$1" | grep -nE -- "$2" | head -1 | cut -d: -f1)
    b=$(hs "$1" | grep -nE -- "$3" | head -1 | cut -d: -f1)
    [ -n "$a" ] && [ -n "$b" ] && [ "$a" -lt "$b" ]
}
# what changes the board: a directory or a copy, the record's write, an env write, the reboot
# (the host's own run directory is not the board's)
x2u_change='^DRY board\$ .*(mkdir |snvs_lpgpr write|fw_setenv|cat > |reboot)|^DRY host\$ .*scp '
out=$(x2u probe "$S/x2u/logs" 2>&1)
rc=$?
check "x2 uboot-mmc probe: rc 0, the env backup (fw_printenv into the run directory) and the UNDO of the arm before any change" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "^DRY board\$ fw_printenv$" && hs "$out" | grep -q "^BACKUP: .*/env-before.txt$" &&
          x2u_before "$out" "^BACKUP: " "$x2u_change" &&
          x2u_before "$out" "^UNDO: fw_setenv yako_once; fw_setenv yako_src; fw_setenv yako_file$" "$x2u_change"'
check "x2 uboot-mmc probe: refuses unless upgrade_available is 0 and reads /etc/fw_env.config, both before the backup" \
    eval 'x2u_before "$out" "fw_printenv -n upgrade_available" "^BACKUP: " && x2u_before "$out" "cat /etc/fw_env.config" "^BACKUP: "'
check "x2 uboot-mmc probe: armed (yako_once=probe-...), nothing staged, ABOS's reboot, no sudo and no systemctl" \
    eval 'hs "$out" | grep -q "^    yako_once=probe-" && ! hs "$out" | grep -q "cat > " && hs "$out" | grep -q "^DRY board\$ sync; reboot$" &&
          ! hs "$out" | grep -q "sudo\|systemctl"'
mkimg "$S/img/x2-below.bin" $((0x10000000 - 4096)) 'gc_wdog_arm: armed'
out=$(x2u run "$S/img/x2.bin" "$S/x2u/logs" 2>&1)
rc=$?
check "x2 uboot-mmc run: rc 0, the hook loads it with 'load mmc 2:5 0x60000000 /tmp/yakogl/<file>' and starts it with go 0x60000000" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -qE "U-Boot at the next boot: if load mmc 2:5 0x60000000 /tmp/yakogl/once-x2-[0-9a-f]{16}-[0-9]+\.bin; then echo yakogl-netboot: go 0x60000000; dcache off; icache off; go 0x60000000; fi"'
check "x2 uboot-mmc run: staged in /var/tmp/yakogl (findmnt: /dev/mmcblk2p5, FSROOT /tmp), read back, armed with the file as U-Boot names it, removed after" \
    eval 'hs "$out" | grep -q "findmnt -n -v -o SOURCE,TARGET,FSROOT -T /var/tmp/yakogl" && hs "$out" | grep -q "cat > /var/tmp/yakogl/once-x2-.*\.bin\.part" &&
          hs "$out" | grep -q "drop_caches.*sha256sum /var/tmp/yakogl/once-x2-" && hs "$out" | grep -q "^    yako_src=mmc$" &&
          hs "$out" | grep -q "^    yako_file=/tmp/yakogl/once-x2-.*\.bin$" && hs "$out" | grep -q "^DRY board\$ rm -f /var/tmp/yakogl/once-x2-"'
check "x2 uboot-mmc run: the backup and the UNDO lines (env and staged file) before any change; the record through snvs_lpgpr, LPGPR0 kept; a row" \
    eval 'x2u_before "$out" "^BACKUP: " "$x2u_change" && x2u_before "$out" "^UNDO: fw_setenv yako_once" "$x2u_change" &&
          x2u_before "$out" "^UNDO: rm -f /var/tmp/yakogl/once-x2-" "$x2u_change" &&
          hs "$out" | grep -q "snvs_lpgpr write <LPGPR0 as read>" && hs "$out" | grep -q "boot uboot-mmc (row)" && ! hs "$out" | grep -q "sudo\|systemctl\|kexec_zephyr"'
out=$(x2u run "$S/img/nomarker.bin" "$S/x2u/logs" 2>&1; echo "rc=$?"; NETBOOT_NO_WATCHDOG=1 x2u run "$S/img/nomarker.bin" "$S/x2u/logs" 2>&1; echo "rc=$?")
check "x2 uboot-mmc run of an image without gc_wdog_arm: rc 3, REFUSED, NETBOOT_NO_WATCHDOG=1 too, no board command" \
    eval '[ "$(hs "$out" | grep -c "^rc=3$")" = 2 ] && [ "$(hs "$out" | grep -c "REFUSED: .*gc_wdog_arm: armed")" = 2 ] && ! hs "$out" | grep -q "^DRY board"'
mkimg "$S/img/x2-end.bin" $((0x10000000)) 'gc_wdog_arm: armed'
out=$(x2u run "$S/img/x2-end.bin" "$S/x2u/logs" 2>&1)
rc=$?
check "x2 uboot-mmc run of an image ending at 0x70000000: rc 3, REFUSED, no board command" \
    eval '[ "$rc" = 3 ] && hs "$out" | grep -q "REFUSED: .*ends at 0x70000000" && ! hs "$out" | grep -q "^DRY board"'
out=$(x2u run "$S/img/x2-below.bin" "$S/x2u/logs" 2>&1)
check "x2 uboot-mmc run of an image ending 4 KiB below 0x70000000: rc 0" [ $? = 0 ]
out=$(x2u install 2>&1)
check "x2 uboot-mmc install: yako_mmc is 'load mmc 2:5', yako_addr 0x60000000; the UNDO of every variable (bootcmd as read, never a bare removal) before the write" \
    eval 'hs "$out" | grep -qF "    yako_mmc=if load mmc 2:5 \${yako_addr} \${yako_file}; then echo yakogl-netboot: go \${yako_addr}; dcache off; icache off; go \${yako_addr}; fi" &&
          hs "$out" | grep -q "^    yako_addr=0x60000000$" && x2u_before "$out" "^UNDO: " "fw_setenv -s" &&
          hs "$out" | grep "^UNDO: " | grep -qF "fw_setenv bootcmd '"'"'<the bootcmd read from the board>'"'"'" &&
          hs "$out" | grep "^UNDO: " | grep -q "fw_setenv yako_hook" && ! hs "$out" | grep -q "sudo"'
x2u_hook=$(hs "$out" | sed -n 's/^    yako_hook=//p')
x2u_dflt=$(hs "$out" | sed -n 's/^    yako_dflt=//p')
check "x2 uboot-mmc install: the one-shot and the default act only while upgrade_available is 0; every saveenv of the hook's own boots follows setenv bootcount" \
    eval 'hs "$x2u_hook" | grep -qF "setenv yako_once; if test \"\${upgrade_available}\" = 0; then setenv bootcount; if saveenv; then echo yakogl-netboot: cleared; run yako_\${yako_src};" &&
          hs "$x2u_hook" | grep -qF "else echo yakogl-netboot: upgrade pending, booting Linux; saveenv; fi;" &&
          hs "$x2u_hook" | grep -qF "if test -n \"\${yako_default}\"; then if test \"\${upgrade_available}\" = 0; then run yako_dflt; fi; fi" &&
          [ "$(hs "$x2u_dflt" | grep -o "saveenv;" | wc -l)" = 2 ] && [ "$(hs "$x2u_dflt" | grep -o "setenv bootcount; [a-z ]*saveenv" | wc -l)" = 2 ] &&
          ! hs "$out" | grep -q "altbootcmd\|bootlimit\|upgrade_available=\|partconf\|mmcblk2boot\|0x30370090"'
out=$(x2u nodefault 2>&1)
rc=$?
check "x2 uboot-mmc nodefault: rc 0, its UNDO first, yako_default and its count removed in one write and read back, default.bin removed from /var/tmp/yakogl" \
    eval '[ "$rc" = 0 ] && x2u_before "$out" "^UNDO: fw_setenv yako_default; fw_setenv yako_default_left$" "fw_setenv -s" &&
          hs "$out" | grep -A2 "fw_setenv -s" | grep -q "^    yako_default=$" && hs "$out" | grep -A2 "fw_setenv -s" | grep -q "^    yako_default_left=$" &&
          hs "$out" | grep -q "fw_printenv -n yako_default" && hs "$out" | grep -q "^DRY board\$ rm -f /var/tmp/yakogl/default.bin$" && ! hs "$out" | grep -q "sudo"'
out=$(x2u default "$S/img/x2.bin" 2 2>&1)
rc=$?
check "x2 uboot-mmc default 2: rc 0, backup and UNDO before any change, staged as /var/tmp/yakogl/default.bin, yako_default=/tmp/yakogl/default.bin and its count in one write, no reboot" \
    eval '[ "$rc" = 0 ] && x2u_before "$out" "^BACKUP: .*/env-before-default-" "$x2u_change" &&
          x2u_before "$out" "^UNDO: fw_setenv yako_default; fw_setenv yako_default_left$" "$x2u_change" &&
          hs "$out" | grep -q "cat > /var/tmp/yakogl/default.bin.part" &&
          hs "$out" | grep -A2 "fw_setenv -s" | grep -q "^    yako_default=/tmp/yakogl/default.bin$" &&
          hs "$out" | grep -A3 "fw_setenv -s" | grep -q "^    yako_default_left=2$" && ! hs "$out" | grep -q "^DRY board.*reboot\|sudo"'
out=$(BOARD_PERSON_PRESENT=1 x2u default "$S/img/x2.bin" forever 2>&1)
rc=$?
check "x2 uboot-mmc default forever: rc 2 even with a person (no remote power control), nothing done" eval '[ "$rc" = 2 ] && ! hs "$out" | grep -q "^DRY"'
out=$(x2u stage "$S/img/x2.bin" "$S/x2u/logs" 2>&1)
check "x2 uboot-mmc stage: rc 2 (the crash route's verb)" [ $? = 2 ]
out=$(TREE_IMAGE=$S/img/x2.bin x2u tree "$S/am.txt" "$S/x2u/tree" 2>&1)
rc=$?
check "x2 uboot-mmc tree (one image, selector): rc 0, each row a U-Boot one-shot with its selector in LPGPR2, the final line names tally" \
    eval '[ "$rc" = 0 ] && [ "$(hs "$out" | grep -c "^DRY board\$ sync; reboot$")" = 2 ] &&
          hs "$out" | grep -q "0x00000000 0x53450000 0x00000000" && hs "$out" | grep -q "0x00000000 0x53450001 0x00000000" &&
          hs "$out" | tail -1 | grep -q "tally" && ! hs "$out" | grep -q "kexec_zephyr\|sudo"'
out=$(x2u status 2>&1)
check "x2 uboot-mmc status: the hook's variables and the staging directory's mount" \
    eval 'hs "$out" | grep -q "fw_printenv bootcmd bootdelay yako_hook" && hs "$out" | grep -q "findmnt -n -v -o SOURCE,TARGET,FSROOT -T /var/tmp"'
out=$(X2_KEEP_KEY=1 x2u probe "$S/x2u/logs" 2>&1)
rc=$?
check "x2 uboot-mmc probe, X2_KEEP_KEY=1: rc 0, the lease key compared and persisted, its UNDO first, all before the arm's write and the reboot" \
    eval '[ "$rc" = 0 ] && x2u_before "$out" "grep -cvxF -f /live/rootfs/root/.ssh/authorized_keys /root/.ssh/authorized_keys" "^UNDO \(board, as root\): " &&
          x2u_before "$out" "^UNDO \(board, as root\): " "persist_file /root/.ssh/authorized_keys && cmp" &&
          x2u_before "$out" "persist_file /root/.ssh/authorized_keys && cmp" "fw_setenv -s" &&
          x2u_before "$out" "persist_file /root/.ssh/authorized_keys && cmp" "^DRY board. sync; reboot$"'
out=$(x2u probe "$S/x2u/logs" 2>&1)
check "x2 uboot-mmc probe without X2_KEEP_KEY: nothing persisted" eval '! hs "$out" | grep -q "persist_file"'
out=$(X2_KEEP_KEY=yes x2u probe "$S/x2u/logs" 2>&1)
rc=$?
check "x2 uboot-mmc X2_KEEP_KEY=yes: rc 2, nothing done" eval '[ "$rc" = 2 ] && hs "$out" | grep -q "X2_KEEP_KEY=" && ! hs "$out" | grep -q "^DRY"'
check "x2 uboot-mmc dry runs: nothing written on the host, no stub ran" eval '[ ! -e "$S/x2u/logs" ] && [ ! -e "$S/x2u/tree" ] && [ ! -s "$S/x2u/touched" ]'

# ABOS's fw_printenv (libubootenv) prints "Environment OK, copy N" on stdout
# before the values, -n included: a fake board (ssh runs the command here
# under bash, fw_printenv and fw_setenv keep the env in a file) with an
# installed hook of another version, then a real uninstall. bootcmd must come
# back as it was, and no UNDO line or written value may carry that line.
mkdir -p "$S/x2f/stub" "$S/x2f/board"
cat > "$S/x2f/stub/ssh" <<'EOF'
#!/bin/bash
PATH="$X2F/board:$PATH" exec bash -c "${*: -1}"
EOF
cat > "$S/x2f/board/fw_printenv" <<'EOF'
#!/bin/bash
echo "Environment OK, copy 1"
if [ "${1:-}" = -n ]; then sed -n "s/^$2=//p" "$X2F/env"; echo; exit 0; fi
cat "$X2F/env"
EOF
cat > "$S/x2f/board/fw_setenv" <<'EOF'
#!/bin/bash
[ "$1" = -s ] || exit 9
cat "$2" >> "$X2F/written"
while IFS= read -r l; do
    n=${l%%=*}
    grep -v "^$n=" "$X2F/env" > "$X2F/env.new"; mv "$X2F/env.new" "$X2F/env"
    [ -n "${l#*=}" ] && printf '%s\n' "$l" >> "$X2F/env"
done < "$2"
exit 0
EOF
chmod +x "$S/x2f/stub/ssh" "$S/x2f/board/fw_printenv" "$S/x2f/board/fw_setenv"
# shellcheck disable=SC2016  # U-Boot's ${...}
printf '%s\n' 'bootcmd=run yako_hook; mmc dev ${mmcdev}; run rollback;' 'yako_bootcmd_prev=mmc dev ${mmcdev}; run rollback;' \
    'yako_hook=an older hook' 'upgrade_available=0' > "$S/x2f/env"
out=$(X2F="$S/x2f" PATH="$S/x2f/stub:$PATH" BOARD_HOST=tester@x2-fake.invalid BOARD_BOOT=uboot-mmc "$B" x2 uninstall 2>&1)
rc=$?
# shellcheck disable=SC2016
check "x2 uboot-mmc uninstall, fw_printenv saying 'Environment OK': rc 0, bootcmd back as it was, nothing written or printed with that line" \
    eval '[ "$rc" = 0 ] && grep -qxF '\''bootcmd=mmc dev ${mmcdev}; run rollback;'\'' "$S/x2f/env" && ! grep -q "yako_" "$S/x2f/env" &&
          ! grep -q "Environment OK" "$S/x2f/written" && hs "$out" | grep -q "^UNDO: " && ! hs "$out" | grep "^UNDO: " | grep -q "Environment OK"'

echo "$n $fails" > "$YK_ST_DIR/result.$MODE"
