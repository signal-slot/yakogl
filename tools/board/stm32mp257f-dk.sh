# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# tools/board/stm32mp257f-dk.sh - the STM32MP257F-DK, for tools/board.sh: its
# facts (hook_stm32mp257f_dk_facts) and its own steps and functions. SOURCE
# it: board.sh sources every tools/board/*.sh after the arguments; at the top
# level it only defines functions and sets its own variables.
#
# stm32mp257f-dk is the STM32MP257F-DK (ST's U-Boot 2023.10, booted after
# TF-A v2.10 BL2/BL31 and OP-TEE 4.0). Its runs belong to its own runners;
# BOARD_BOOT picks one. uboot-sd, the default: tools/board-stm32mp2.sh
# (mp2_oneshot, below), the one-shot armed in the card's stored U-Boot
# environment (the yako_* variables and preboot, edited on the host and
# written back with dd) and loaded from the microSD's bootfs. Every verb of
# it (run [--expect-watchdog], probe, status, install, uninstall, disarm)
# is a call made with the board lease held and given back afterwards; its
# verdict line (boot=uboot-sd, a row) and its exit code (0, 2..8, 129/130/143)
# are the runner's, board.sh prints no line of its own. Its tree is the
# dEQP-GLES2 sweep (mp2_tree, below), one such run per shard. uboot-mmc and
# uboot-tftp: tools/board-stm32mp2-uboot.sh (mp2_uboot, below), typed at
# ST's U-Boot prompt (tools/mp2_uboot_console.py): nothing is armed in the
# stored U-Boot environment, bootcmd is never written, and BL2's IWDG bounds
# a hang at ~32 s (docs/notes/stm32mp257f-dk-uboot-boot.md, #1281).
# uboot-mmc stages the script and the image on the bootfs of the microSD ST's
# U-Boot booted from, uboot-tftp serves them once on UDP port 69 (ST's U-Boot
# has no CONFIG_TFTP_PORT, so NETBOOT_SERVER names no port). The runner keeps
# its rules — its image checks and environment guards, its board lock, its
# run directory and record under the log directory, its verdict line (a
# row, never DEV; tools/mp2_uboot_record_check.py reads the record). board.sh
# adds the image check against the DK's 0xa0000000..0xb0000000 window and
# the board lease only (the runner's board lock would refuse one held here,
# as nanopc-t6.sh). install and uninstall mean nothing for a route that arms
# nothing, and tree is refused there with a pointer to uboot-sd. The counted default
# (tools/board-stm32mp2-standalone.sh) is default and nodefault with any
# BOARD_BOOT, and its own status, install and uninstall with
# BOARD_BOOT=sd-default. BOARD_BOOT=standalone (the one-shot runner's old
# spelling, run and status only, without the lease) is refused, pointing to
# uboot-sd.

# ---- the STM32MP257F-DK's verbs, by BOARD_BOOT, before anything else
#   uboot-sd (the default; BOOTS below): run [--expect-watchdog], probe,
#     status, install, uninstall and disarm go to tools/board-stm32mp2.sh
#     under the board lease (mp2_oneshot, after the lease's code); tally
#     <rundir> is that runner's tally and diff <a> <b> is
#     tools/cts/mp2-p9-diff.py (both host-only, no lease; see mp2_hostread); tree
#     [sweep options] <zephyr.bin> <outdir> is exec'd to
#     tools/cts/mp2-deqp-sweep.sh (mp2_tree).
#   sd-default: the counted default's status, install and uninstall,
#     exec'd to tools/board-stm32mp2-standalone.sh.
#   default <image> <1-9|forever> and nodefault, with any BOARD_BOOT: the
#     same runner (--dry-run passed through, its exit code kept: 0 done,
#     2 usage, 3 refused). None of the Verdin/Pi machinery below
#     (yako_default, the U-Boot env code, take_lock) runs for them: the
#     runner owns the person gate for "forever" and its own board locking.
#   uboot-mmc, uboot-tftp: the typed U-Boot one-shot verbs (run, probe,
#     disarm, uboot-status; tree is refused with a pointer to uboot-sd) go on to the main
#     flow, whose DK branches hand them to tools/board-stm32mp2-uboot.sh
#     (mp2_uboot) with BOARD_BOOT.
# Every other verb, and a verb another backend owns, is refused with exit 2.

# mp2_tree [SWEEP OPTIONS] <zephyr.bin> <outdir>: the DK's dEQP-GLES2 sweep,
# tools/cts/mp2-deqp-sweep.sh, with "board.sh stm32mp257f-dk" as its runner.
# The sweep calls it once per shard ("run <bin> <dir> <name>"), and that run
# takes the board lease and gives it back (mp2_oneshot), as a single run does.
# The tree itself holds no lease: each shard's board.sh is another holder
# (host:pid), so a lease held here would make every shard wait for its own
# tree. Another run may therefore come between two shards. exec: the sweep's
# exit codes are this verb's (its header: 0 done, 1 the diff, a step or a
# shard failed, 2 usage, 3 the board needs a person, 130/143), a signal
# reaches the sweep itself, and its environment (RUN_BOUND, MP2_SDLOG,
# MP2_DEQP_EXCLUDE, ...) is the caller's. Only MP2_SWEEP_RUNNER is set here:
# another runner would drive the board without the lease.
mp2_tree() {
    local runner="$HERE/board.sh stm32mp257f-dk"
    # the sweep splits its runner string on white space and expands globs in it
    case "$HERE" in
    *[[:space:]*?[]*)
        echo "board.sh stm32mp257f-dk: tree: the checkout's path has white space or a glob character, which the sweep's runner string cannot carry: $HERE" >&2
        exit 2
        ;;
    esac
    if [ -n "${MP2_SWEEP_RUNNER:-}" ] && [ "$MP2_SWEEP_RUNNER" != "$runner" ]; then
        echo "board.sh stm32mp257f-dk: tree: MP2_SWEEP_RUNNER from the environment is not used: every shard runs through board.sh, under the board lease" >&2
    fi
    MP2_SWEEP_RUNNER=$runner exec bash "$HERE/cts/mp2-deqp-sweep.sh" "${DRYFLAG[@]+"${DRYFLAG[@]}"}" "$@"
}

# hook_stm32mp257f_dk_early: the DK's verbs by BOARD_BOOT, before the facts
hook_stm32mp257f_dk_early() {
    MP2_VERBS="the DK's verbs: BOARD_BOOT=uboot-sd (the default) run [--expect-watchdog], probe, status, install, uninstall, disarm, tools/board-stm32mp2.sh, and tree, tools/cts/mp2-deqp-sweep.sh; BOARD_BOOT=uboot-mmc|uboot-tftp run, probe, disarm, uboot-status, tools/board-stm32mp2-uboot.sh; the counted default: default and nodefault, and BOARD_BOOT=sd-default status, install, uninstall, tools/board-stm32mp2-standalone.sh"
    case "${BOARD_BOOT:-uboot-sd}:$VERB" in
    *:default | *:nodefault | sd-default:status | sd-default:install | sd-default:uninstall)
        exec bash "${MP2S_STANDALONE_RUNNER:-$HERE/board-stm32mp2-standalone.sh}" "${DRYFLAG[@]+"${DRYFLAG[@]}"}" "$VERB" "$@"
        ;;
    uboot-sd:tree) mp2_tree "$@" ;;
    uboot-sd:run | uboot-sd:probe | uboot-sd:status | uboot-sd:install | uboot-sd:uninstall | uboot-sd:disarm | uboot-sd:tally | uboot-sd:diff) ;;
    uboot-mmc:run | uboot-mmc:probe | uboot-mmc:disarm | uboot-mmc:uboot-status | uboot-mmc:tree) ;;
    uboot-tftp:run | uboot-tftp:probe | uboot-tftp:disarm | uboot-tftp:uboot-status | uboot-tftp:tree) ;;
    uboot-sd:* | uboot-mmc:* | uboot-tftp:* | sd-default:*)
        echo "board.sh stm32mp257f-dk: '$VERB' is not a BOARD_BOOT=${BOARD_BOOT:-uboot-sd} verb ($MP2_VERBS)" >&2
        exit 2
        ;;
    esac
}

# hook_stm32mp257f_dk_facts: what differs on this board from board.sh's defaults
hook_stm32mp257f_dk_facts() {
    # The STM32MP257F-DK: every run step is its own runner's,
    # tools/board-stm32mp2-uboot.sh (mp2_uboot, and the header paragraph at
    # the top of this file); its default route stages on the bootfs of the
    # microSD ST's U-Boot booted from.
    # uboot-sd, the default, is the env-armed one-shot runner
    # tools/board-stm32mp2.sh (mp2_oneshot); uboot-mmc and uboot-tftp the typed one.
    BOOTS="uboot-sd uboot-mmc uboot-tftp"
    # neither uboot-netboot-lib's hook nor board.sh's eMMC staging: the
    # typed line loads from ${boot_instance} or over TFTP, and nothing is
    # armed in the stored environment
    NB_MMC=-
    YAKO_ADDR=0xa0000000; LOAD_END=0xb0000000 # the DK's go window: 256 MiB, clear of U-Boot, the secure firmware and the distro loop's addresses
    MARKER='gc_wdog_arm: armed'                # driver/zephyr/lib/board/stm32mp2's arm literal, as on the Verdin
    NB_WATCHDOG="OP-TEE's watchdog"            # TF-A BL2 arms the IWDG (~32 s) before U-Boot runs; there is no SNVS sink, the console carries the result
    END_RE_DEFAULT='^mp2: .*: PSCI SYSTEM_RESET at [0-9]+ ms' # the board glue's line that ends every image (stm32mp2.c)
    LEGACY_RE=
    TREE_RETRIES_DEFAULT=0
}

# ---- the STM32MP257F-DK: its own runner, tools/board-stm32mp2-uboot.sh --------------
# mp2_uboot VERB... hands the verb to the DK runner (--dry-run with board.sh's,
# BOARD_BOOT with the backend board.sh validated); everything else is the
# runner's (the header of tools/board-stm32mp2-uboot.sh). mp2_lease is the
# board lease for a DK run: the runner takes the board lock itself and would
# refuse one held here (as nanopc-t6.sh does), so board.sh gives it the lease
# and no lock. 2100 s is the runner's own hold (300 s of wait bounds — 120 s
# run, 180 s return — 900 s of staging, 300 s of margin) with the console
# read, the record and the verdict line added.
mp2_uboot() {
    local runner=${MP2_RUNNER:-$HERE/board-stm32mp2-uboot.sh}
    [ -f "$runner" ] || die "no $runner" 2
    if [ "$DRY" = 1 ]; then BOARD_BOOT=$BOOT bash "$runner" --dry-run "$@"
    else BOARD_BOOT=$BOOT bash "$runner" "$@"; fi
}

mp2_lease() {
    HOLD_MAX=${HOLD_MAX:-2100}
    lease_take
}

# ---- the STM32MP257F-DK's backend uboot-sd: tools/board-stm32mp2.sh ----------------
# mp2_oneshot VERB ARGS...: the env-armed one-shot runner (MP2_ONESHOT_RUNNER
# names another, the self-test's stub) called, not exec'd, for run
# [--expect-watchdog], probe, status, install, uninstall and disarm, with the
# board lease taken first (mp2_lease, LEASE as the typed route uses it) and
# given back after the runner returns (lease_release; the EXIT trap
# lease_take sets gives it back on any other exit). The runner takes its own
# board lock (board_lock.sh, on this host) as for the typed route, so
# board.sh takes the lease and no lock. Everything else is the runner's: its
# image checks, its run directory and record, its verdict line
# (boot=uboot-sd, a row), its exit code (0 done, 2 usage, 3 refused, 4..8 as
# its header says), passed on unchanged. The lease's hold is the runner's
# own HOLD_MAX (its wait bound with MP2_HOLD_S, 900 s of staging, 300 s)
# plus 600 s for the console read, the record and the verdict line: 2100 s
# with the runner's default bounds, as mp2_lease's. An exported HOLD_MAX
# is both the lease's and the runner's.
# TERM, INT and HUP are passed on to the runner, whose undo then runs, and the
# lease is given back only after it has ended. The tree's sweep signals this
# process alone, not its process group; bash without these traps would drop an
# INT, or die of a TERM with the runner still on the board. For that the
# runner is a background job (set -m: its own process group, default signals),
# with no stdin, which a background job must not read from a terminal.
MP2_PID=   # the runner: empty, "starting", or its pid
MP2_SIGS=  # the signals that came while it ran
mp2_on_signal() { # mp2_on_signal NAME RC
    case "$MP2_PID" in
    '')
        # no runner: a lease being taken may be ours on the board already
        # (lease_release removes only our own)
        LEASE_HELD=1
        lease_release
        exit "$2"
        ;;
    starting) MP2_SIGS+=" $1" ;;
    *) MP2_SIGS+=" $1"; kill -s "$1" "$MP2_PID" 2>/dev/null ;;
    esac
}
mp2_oneshot() {
    local verb=$1 runner=${MP2_ONESHOT_RUNNER:-$HERE/board-stm32mp2.sh} rc a wd=0 wait pos=() s
    shift
    [ -f "$runner" ] || die "no $runner" 2
    for a in "$@"; do
        case "$a" in
        --expect-watchdog) wd=1 ;;
        *) pos+=("$a") ;;
        esac
    done
    if [ -z "${HOLD_MAX:-}" ]; then
        # whole seconds only (the runner refuses anything else with rc 2;
        # a value it refuses counts as its default here)
        mp2_s() { case "$1" in '' | *[!0-9]*) echo "$2" ;; *) echo "$1" ;; esac; }
        if [ "$wd" = 1 ]; then wait=$(mp2_s "${WDOG_BOUND:-}" 120)
        else wait=$(($(mp2_s "${RUN_BOUND:-}" 120) + $(mp2_s "${RETURN_BOUND:-}" 180))); fi
        HOLD_MAX=$((wait + $(mp2_s "${MP2_HOLD_S:-}" 0) + 900 + 300 + 600))
    fi
    # the lease's row: the run's name, else the verb (the runner names the run itself)
    NAME=$verb
    [ "$verb" = run ] && [ -n "${pos[2]:-}" ] && NAME=${pos[2]}
    # usage, as the runner says it (need_board's own exit is no documented code)
    [ "$DRY" = 1 ] || [ -n "${BOARD_HOST:-}" ] || die "set BOARD_HOST=user@host of the board" 2
    need_board
    trap 'mp2_on_signal TERM 143' TERM
    trap 'mp2_on_signal INT 130' INT
    trap 'mp2_on_signal HUP 129' HUP
    mp2_lease
    # lease_take's EXIT trap replaced the library's: both kept
    trap 'lease_release; rm -rf "$TMP"' EXIT
    MP2_PID=starting
    set -m
    bash "$runner" "${DRYFLAG[@]+"${DRYFLAG[@]}"}" "$verb" "$@" < /dev/null &
    set +m
    MP2_PID=$!
    # a signal that came before the pid was known
    for s in $MP2_SIGS; do kill -s "$s" "$MP2_PID" 2>/dev/null; done
    # a signal ends the wait, not the runner: wait again for its own exit code
    while :; do
        s=$MP2_SIGS
        wait "$MP2_PID"
        rc=$?
        [ "$s" != "$MP2_SIGS" ] || break
    done
    MP2_PID=
    lease_release
    return "$rc"
}

# mp2_hostread: tally and diff read files on this host only: no lease, no board.
#   tally <rundir>  -> tools/board-stm32mp2.sh tally <rundir> (its verdict line, its rc)
#   diff <rundir>   -> a gl_test run directory: tools/cts/mp2-gltest-diff.py
#                      --baseline <i.MX8MP gl_test console> <rundir>/console.txt
#   diff <a> <b>    -> tools/cts/mp2-p9-diff.py --baseline <a> <b>; a directory
#                      argument means its results.tsv. Exit code kept.
mp2_hostread() {
    local verb=$1 runner=${MP2_ONESHOT_RUNNER:-$HERE/board-stm32mp2.sh} tool=${MP2_DIFF_TOOL:-$HERE/cts/mp2-p9-diff.py} f a=() x
    shift
    case "$verb" in
    tally)
        [ $# -eq 1 ] || die "usage: board.sh stm32mp257f-dk tally <rundir>" 2
        [ -f "$runner" ] || die "no $runner" 2
        bash "$runner" tally "$1"
        ;;
    diff)
        # one argument, a gl_test run directory (its console.txt has gl_test
        # verdict lines): its verdicts against the i.MX8MP gl_test baseline,
        # by tools/cts/mp2-gltest-diff.py (the mp2-gltest-diff: line)
        if [ $# -eq 1 ] && [ -d "$1" ] && [ ! -f "$1/results.tsv" ] && [ -f "$1/console.txt" ] &&
            grep -q 'gl_test: case [0-9]' "$1/console.txt"; then
            local gt=${MP2_GLTEST_DIFF_TOOL:-$HERE/cts/mp2-gltest-diff.py} base=${MP2_GLTEST_BASELINE:-$HERE/cts/log/2026-12-09-imx8mp-gltest-07d901c6/console.txt}
            [ -f "$gt" ] || die "no $gt" 2
            [ -f "$base" ] || die "no gl_test baseline $base (MP2_GLTEST_BASELINE)" 2
            python3 -I "$gt" --baseline "$base" "$1/console.txt"
            return $?
        fi
        [ $# -eq 2 ] || die "usage: board.sh stm32mp257f-dk diff <results-a> <results-b>" 2
        [ -f "$tool" ] || die "no $tool" 2
        for x in "$1" "$2"; do
            f=$x
            [ -d "$x" ] && f=$x/results.tsv
            a+=("$f")
        done
        python3 -I "$tool" --baseline "${a[0]}" "${a[1]}"
        ;;
    esac
}

# hook_stm32mp257f_dk_dispatch: uboot-sd's verbs (tree went in the early hook) go to its runner
# (tally and diff host-only: mp2_hostread; the others under the lease: mp2_oneshot)
hook_stm32mp257f_dk_dispatch() {
    [ "$BOOT" = uboot-sd ] || return 0
    if [ "$VERB" = tally ] || [ "$VERB" = diff ]; then
        mp2_hostread "$VERB" "$@"
        exit $?
    fi
    mp2_oneshot "$VERB" "$@"
    exit $?
}
