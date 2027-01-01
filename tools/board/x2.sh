# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# tools/board/x2.sh - the Armadillo-X2 (i.MX 8M Plus, GC7000UL), for
# tools/board.sh: its facts (hook_x2_facts) and its own steps and functions.
# SOURCE it: board.sh sources every tools/board/*.sh after the arguments; at
# the top level it only defines functions and sets its own variables.
#
#   tools/board.sh [--dry-run] x2 stage <image> <logdir> [name]
#      every step of an x2 run up to the jump (image checks, readiness, the
#      tools and the image copied, the record cleared and read back, the
#      image's sha256 read back), then the tmpfs copies removed and one
#      "verdict=staged" line; kexec_zephyr is never run. x2 only (others: rc 2).
#   X2_STOP_APPS=1 tools/board.sh x2 run|stage <image> <logdir> [name]
#      the board's running podman containers stopped for this one run. The
#      readiness refuses a jump while a container runs ("something is running
#      (containers N)": a crash-route jump ends it without a shutdown); with
#      X2_STOP_APPS=1, once every other readiness word holds, step 2 lists the
#      running containers (podman ps --format '{{.Names}}'), prints and
#      records one undo line per container ("undo=podman start <name>" in
#      meta.txt) before anything changes, runs podman stop -t 5 <name> for
#      each, and reads the readiness again, which must say containers 0.
#      Their autostart (/etc/atmark/containers/*.conf, podman-atmark), their
#      config and the rootfs are never touched. After the jump the board
#      reboots into Linux; once ssh is back the runner reads podman ps and
#      records per container whether it runs again (app_back=...), and runs
#      the recorded undo once for one that does not. A refusal after the stop
#      and before the jump, and `stage` (no jump), run the undo the same way.
#      Unset or 0: unchanged, a running container refuses the run.
#   X2_STOP_CONTAINERS=1 tools/board.sh x2 run|stage <image> <logdir> [name]
#      the same opt-in under the name the X2 picture sessions use (plan 396):
#      it sets X2_STOP_APPS (both set and different: rc 2). Default off, the
#      refusal above unchanged. Before the first podman stop, one plain line
#      "UNDO: podman start <name>" per running container is printed (beside
#      meta.txt's undo=); only podman stop is run (never rm), nothing on the
#      board is written or persisted, and the reset that ends a kexec-dev run
#      brings autostarted containers back. tailscale, sshd and kernel modules
#      are never touched. The stopped names are meta.txt's apps_stopped= and
#      the verdict line's containers_stopped=<a,b>. --dry-run prints the list,
#      the UNDO line and the podman stop line, in that order, and runs none.
#      Every x2 record says board_measured=Armadillo-X2 (i.MX 8M Plus,
#      GC7000UL), stands in for the Verdin iMX8MP (the owner's rule of
#      2026-11-27: X2 runs stand in for the Verdin's).

# hook_x2_facts: what differs on this board from board.sh's defaults
hook_x2_facts() {
    # The Armadillo-X2: the same SoC and GPU as the Verdin i.MX8MP, under
    # Armadillo Base OS. kexec-dev (the default) is a development run;
    # uboot-mmc is the Verdin's one-shot from the eMMC through Atmark's U-Boot
    # (docs/notes/x2-uboot-boot.md; "the Armadillo-X2 from U-Boot" below).
    # The direct boot is an unrun plan: docs/notes/x2-direct-boot.md.
    BOOTS="kexec-dev uboot-mmc"
    # the eMMC is U-Boot's mmc 2, Linux's mmcblk2; /var/tmp is the btrfs
    # subvolume /tmp of partition 5 ("app"), which U-Boot reads with the
    # generic load (there is no btrfs ext4load)
    NB_MMC=2:5; MMC_PART=/dev/mmcblk2p5; NB_LOAD=load
    # driver/boards/atmark/armadillo_x2 a53_ddr_section: 256 MiB at 0x60000000,
    # the kernel's crashkernel=256M@0x60000000 reservation
    YAKO_ADDR=0x60000000; LOAD_END=0x70000000
    MARKER='gc_wdog_arm: armed'          # CONFIG_GC_BOARD_WDOG_SELF_ARM, as on the Verdin
    NB_WATCHDOG=WDOG1
    # root logs in and there is no sudo; the kernel has no SNVS LPGPR nvmem
    # driver (CONFIG_NVMEM_SNVS_LPGPR is not set), so the record is read
    # through /dev/mem by driver/tools/kexec-zephyr/snvs_lpgpr.c
    SU=
    REC_SINK=devmem
    # the loader, the record tool and the image: /tmp is a tmpfs there, so
    # nothing of a run outlives the reboot that ends it
    X2_DIR=/tmp/yakogl-kexec
    # where the two tools are built (per checkout, never committed)
    X2_TOOLS=${X2_TOOLS:-$REPO/driver/tools/kexec-zephyr}
    NO_CONSOLE_WHY="BOARD_UART was not set"
    END_RE_DEFAULT=
    LEGACY_RE='^(deqp: summary: |gl_test: all: )'
    TREE_RETRIES_DEFAULT=0
}

# x2: the permanent boot is U-Boot's, and kexec-dev (x2's default backend)
# has no boot loader behind it: default and nodefault need BOARD_BOOT=uboot-mmc;
# stage is the crash route's step list up to the jump, kexec-dev only
# hook_x2_verbs: default and nodefault are uboot-mmc's, stage kexec-dev's
hook_x2_verbs() {
    case "$BOOT:$VERB" in
    uboot-mmc:stage | kexec-dev:default | kexec-dev:nodefault)
        echo "board.sh x2: '$VERB' is not a $BOOT verb (default and nodefault: BOARD_BOOT=uboot-mmc; stage: kexec-dev)" >&2
        exit 2
        ;;
    esac
}

# ---- x2: every blocking command is bounded and every step logged ------------------
# A board session once hung for hours at an unknown step. On x2 each ssh, scp,
# console probe, the jump and the wait for ssh from a new boot run under
# `timeout` (TERM at the limit, KILL 10 s later), and each writes
#   <UTC ISO time> board.sh step=<name> start|ok|fail rc=<n>
# to stderr and to $BOARD_STEP_LOG when set. A limit that runs out (rc 124, or
# 137 after the KILL) says "step=<name> timed out" on stderr; the caller then
# refuses with its own message and a non-zero exit (die, or the record's
# not_back). Limits (whole seconds, > 0), overridable from the environment:
#   X2_SSH_TIMEOUT 60       one command on the board (b)
#   X2_SCP_TIMEOUT 300      one copy to the board (below, with x2_stage_tools)
#   X2_KEXEC_TIMEOUT 120    the jump (kexec_x2)
#   X2_CONSOLE_TIMEOUT 30   one probe of the console bridge
#   X2_PROBE_TIMEOUT 10     one ssh session while waiting for the board (x2_back)
#   X2_WAIT_BACK_MAX 1500   the wait for the record from a new boot, in seconds ...
#   X2_WAIT_BACK_TRIES 1000 ... and in tries (whichever ends first)
#   X2_ACT_TIMEOUT 120      another host command with an effect (act)
# ssh on these paths also has ServerAliveInterval=15 and ServerAliveCountMax=4
# (X2_SSH_ALIVE; SSH_OPTS has ConnectTimeout=10). The jump and scp keep their
# own, tighter keepalives (SSH_OPTS has none, so theirs are the first given).
# hook_x2_lib: x2's limits checked (X2_SCP_TIMEOUT too, the copies' bound),
# and the library's b and act bounded and logged
hook_x2_lib() {
    for v in X2_SSH_TIMEOUT X2_KEXEC_TIMEOUT X2_CONSOLE_TIMEOUT X2_PROBE_TIMEOUT X2_WAIT_BACK_MAX X2_WAIT_BACK_TRIES X2_ACT_TIMEOUT; do
        case ${!v-1} in '' | *[!0-9]* | 0) echo "board.sh: $v='${!v}': whole seconds (tries), not 0" >&2; exit 2 ;; esac
    done
    X2_SSH_ALIVE=(-o ServerAliveInterval=15 -o ServerAliveCountMax=4)
    # x2_step_log STEP start|ok|fail RC: one step line, stderr and BOARD_STEP_LOG
    x2_step_log() {
        local l
        l="$(date -u +%Y-%m-%dT%H:%M:%SZ) board.sh step=$1 $2 rc=$3"
        echo "$l" >&2
        [ -z "${BOARD_STEP_LOG:-}" ] || echo "$l" >> "$BOARD_STEP_LOG" 2>/dev/null || true
    }
    # x2_timed STEP SECONDS CMD...: CMD under timeout, logged; its exit status
    # (124 or 137: the limit ran out, said on stderr with the step's name)
    x2_timed() {
        local step=$1 lim=$2 rc=0
        shift 2
        x2_step_log "$step" start 0
        timeout -k 10 "$lim" "$@" || rc=$?
        if [ "$rc" = 0 ]; then
            x2_step_log "$step" ok 0
        else
            x2_step_log "$step" fail "$rc"
            case $rc in 124 | 137) echo "board.sh x2: step=$step timed out after ${lim}s" >&2 ;; esac
        fi
        return "$rc"
    }
    # x2_cmd_step COMMAND: a step's name from a board command, ssh-<first word's
    # file name> (no path, so no directory of the board is named)
    x2_cmd_step() {
        local w=${1#"${1%%[![:space:]]*}"}
        w=${w%%[[:space:]]*}
        w=${w##*/}
        w=$(printf '%s' "$w" | tr -c 'A-Za-z0-9_.-' '_')
        echo "ssh-${w:0:24}"
    }
    # ABOS's fw_printenv (libubootenv) prints "Environment OK, copy N" on
    # stdout before the variables, -n included (read on the board 2026-12-11:
    # "fw_printenv -n upgrade_available 2>/dev/null" gives that line, then 0).
    # A value read with -n would carry it: uninstall would write it back as
    # the first line of bootcmd. So a board command that names fw_printenv
    # runs with a board-side fw_printenv that drops that first line and keeps
    # the exit status (busybox ash's pipefail); a dry run prints the command
    # as it is.
    X2_FWP='fw_printenv() ( set -o pipefail; command fw_printenv "$@" | sed "1{/^Environment OK, copy [01]\$/d;}" ); '
    # the library's b and act (tools/uboot-netboot-lib.sh), bounded and logged
    b() {
        if [ "$DRY" = 1 ]; then echo "DRY board\$ $*"; return 0; fi
        local c=$1
        [[ $c != *fw_printenv* ]] || c=$X2_FWP$c
        x2_timed "$(x2_cmd_step "$1")" "${X2_SSH_TIMEOUT:-60}" ssh "${SSH_OPTS[@]}" "${X2_SSH_ALIVE[@]}" "$BOARD_HOST" "$c" "${@:2}"
    }
    # act: a command that bounds itself (`timeout [-k S] N CMD...`, the scp
    # copies) is named after CMD and given 30 s past its own limit; another
    # gets X2_ACT_TIMEOUT
    act() {
        if [ "$DRY" = 1 ]; then echo "DRY host\$ $*"; return 0; fi
        local lim=${X2_ACT_TIMEOUT:-120} step=$1 a=("$@") i=1
        if [ "$1" = timeout ]; then
            while [ "$i" -lt "${#a[@]}" ]; do
                case ${a[i]} in
                -k | -s) i=$((i + 2)) ;;
                -*) i=$((i + 1)) ;;
                *) break ;;
                esac
            done
            case ${a[i]:-} in [0-9]*) lim=$((${a[i]%%[!0-9]*} + 30)) ;; esac
            step=${a[i + 1]:-timeout}
        fi
        x2_timed "${step##*/}" "$lim" "$@"
    }
    case $X2_SCP_TIMEOUT in '' | *[!0-9]* | 0) echo "board.sh: X2_SCP_TIMEOUT='$X2_SCP_TIMEOUT': whole seconds, not 0" >&2; exit 2 ;; esac
}

# x2_resets CONSOLE: the Armadillo-X2's GC7000UL recoveries from the console.
# The X2's three-word records carry no reset field, so the console is the only
# place a recovery shows. One recovery starts with one
#   "recovering the GPU (<why>): fences A..B abandoned, C already done"
# line (driver/src/vivante/gc_render.c, gc_render_recover; the same start line
# tools/cts/imx8mp-console-scan.py counts as REC), printed before the reset is
# tried, so a reset that did not take counts too. The count is only a count
# when the console covers the image from the GPU's bring-up
# ("GC<id> bring-up milestone 1 complete", driver/drivers/gpu/
# gpu_vivante_gc_rust.c): before it no recovery can happen. Without that line
# (no console, an empty or NUL-only capture, a capture that began late) the
# recoveries were not read: "unread", never 0 and never "absent".
x2_resets() {
    local c=$1
    # grep reads a process substitution: under pipefail an early grep -q
    # exit would fail the pipe (end_seen's note)
    if [ -s "$c" ] && grep -aqE 'GC[0-9a-f]+ bring-up milestone 1 complete' < <(plain "$c" 2>/dev/null); then
        grep -acF 'recovering the GPU (' < <(plain "$c" 2>/dev/null)
    else
        echo unread
    fi
}

# ---- the Armadillo-X2 record: LPGPR1..3 through /dev/mem (snvs_lpgpr.c) -----------
# The X2's U-Boot keeps its boot count in LPGPR0, so an X2 image stores w0..w2
# in LPGPR1..3 and no w3 (CONFIG_GC_COMMON_RESULT_SNVS_KEEP_LPGPR0, gc_result.c),
# and Armadillo Base OS has no nvmem driver for the registers. The tool is the
# copy x2_stage_tools put into X2_DIR.
# lpgpr_words: the four registers, "l0 l1 l2 l3"; empty when the read failed
lpgpr_words() { b "$X2_DIR/snvs_lpgpr" 2>/dev/null | lpgpr_parse; }

# lpgpr_parse: the tool's output on stdin as "l0 l1 l2 l3"
lpgpr_parse() {
    sed -n 's/^0x303700[9][048c]: 0x\([0-9a-f]\{8\}\)$/\1/p' | xargs
}

# lpgpr_read: the record, "w0 w1 w2" (LPGPR1..3): w3 is not stored and no value
# stands in for it (yrec decodes three words with --words 3)
lpgpr_read() {
    # shellcheck disable=SC2046  # four words
    lpgpr_rec $(lpgpr_words)
}

# lpgpr_rec L0 L1 L2 L3: the record of the four registers; nothing without all four
lpgpr_rec() {
    [ $# = 4 ] || return 0
    echo "$2 $3 $4"
}

# lpgpr_clear: the record cleared (w1 = the selector when SEL is set) and read
# back; LPGPR0 is written back as it was read and must read back the same
lpgpr_clear() {
    local l got want new
    rec0_set
    # LPGPR1..3 = w0 w1 w2, as hexadecimal arguments (the tool reads a bare number as decimal)
    # shellcheck disable=SC2086  # three words
    new=$(printf ' 0x%s' $REC0)
    if [ "$DRY" = 1 ]; then
        b "$X2_DIR/snvs_lpgpr write <LPGPR0 as read>$new; $X2_DIR/snvs_lpgpr   # LPGPR0 is U-Boot's boot count: kept"
        return 0
    fi
    l=$(lpgpr_words)
    # shellcheck disable=SC2086  # four words
    set -- $l
    [ $# = 4 ] || die "cannot read the SNVS LPGPR words ($X2_DIR/snvs_lpgpr on the board)"
    want="$1 $REC0"
    b "$X2_DIR/snvs_lpgpr write 0x$1$new" > /dev/null || die "cannot write the SNVS record"
    got=$(lpgpr_words)
    [ "$got" = "$want" ] || die "SNVS LPGPR0..3 read back '$got', not '$want'"
}

# x2's copies to the board are bounded: scp under timeout (X2_SCP_TIMEOUT
# seconds, default 300; KILL 10 s after TERM), with keepalives so a link that
# stalls after the connect ends the copy instead of blocking it (SSH_OPTS has
# ConnectTimeout and BatchMode only)
X2_SCP_TIMEOUT=${X2_SCP_TIMEOUT:-300}

X2_SCP_ALIVE=(-o ServerAliveInterval=5 -o ServerAliveCountMax=3)

# x2_stage_tools TOOL...: the freestanding tools of driver/tools/kexec-zephyr into X2_DIR
x2_stage_tools() {
    local t files=()
    for t in "$@"; do files+=("$X2_TOOLS/$t"); done
    b "mkdir -p $X2_DIR" || die "cannot create $X2_DIR on the board"
    act timeout -k 10 "$X2_SCP_TIMEOUT" scp -q "${SSH_OPTS[@]}" "${X2_SCP_ALIVE[@]}" "${files[@]}" "$BOARD_HOST:$X2_DIR/" ||
        die "scp of $* failed or did not end within X2_SCP_TIMEOUT=$X2_SCP_TIMEOUT s"
}

# x2_back: is the board back after a jump (kexec_wait_back asks every 2 s)? Back
# is not "one ssh answered": right after a boot the connection that follows a
# good one may still be closed before the login. Back is that the sessions the
# return is waited for have worked on the new boot, in order:
#   1. a boot_id other than the one read before the jump (BOOT0);
#   2. the record tool in X2_DIR (the tmpfs went with the reboot), sent over the
#      session's stdin, so its exit status is ssh's own: 255 is the connection,
#      anything else but 0 is the command that ran on the board;
#   3. the tool's reading, the record, into KW_REC ("w0 w1 w2").
# Returns 1, not back yet: a session refused, closed or out of X2_PROBE_TIMEOUT.
# All three may run again; the jump is never part of them. Returns 0, back:
# also when a command ran on the board and failed, which no waiting mends: a
# failed 2 is said in KW_FAIL (the caller refuses with it), a failed 3 leaves
# KW_REC empty (a run without a record).
x2_back() {
    local out rc=0 f=$X2_DIR/snvs_lpgpr
    KW_FAIL=; KW_REC=
    out=$(x2_back_ssh 'cat /proc/sys/kernel/random/boot_id' < /dev/null 2>/dev/null) || return 1
    [ -n "$out" ] && [ "$out" != "$BOOT0" ] || return 1
    out=$(x2_back_ssh "mkdir -p $X2_DIR && cat > $f.part && chmod 755 $f.part && mv $f.part $f" < "$X2_TOOLS/snvs_lpgpr" 2>&1) || rc=$?
    case $rc in
    0) x2_step_log back-stage ok 0 ;;
    124 | 137 | 255) x2_step_log back-stage fail "$rc"; return 1 ;;
    *)
        x2_step_log back-stage fail "$rc"
        KW_FAIL="cannot create $X2_DIR on the board with snvs_lpgpr in it (exit $rc): $(tail -n 1 <<<"$out")"
        return 0
        ;;
    esac
    out=$(x2_back_ssh "$f" < /dev/null 2>/dev/null) || rc=$?
    case $rc in
    0) x2_step_log back-record ok 0 ;;
    124 | 137 | 255) x2_step_log back-record fail "$rc"; return 1 ;;
    *) x2_step_log back-record fail "$rc"; return 0 ;;
    esac
    # shellcheck disable=SC2046  # four words
    KW_REC=$(lpgpr_rec $(lpgpr_parse <<<"$out"))
}

# x2_back_ssh COMMAND: one session of x2_back, its stdin the caller's; a
# session that ignores TERM is killed 5 s later
x2_back_ssh() {
    timeout -k 5 "${X2_PROBE_TIMEOUT:-10}" ssh "${SSH_OPTS[@]}" "$BOARD_HOST" "$1"
}

# x2_kexec_ready STATE...: the readiness words of an Armadillo-X2 crash-route
# jump, "<openrc> <uptime> <kexec_zephyr> <containers> <crash window>
# <kexec_crash_loaded>"; prints nothing and returns 0 when the board is ours to
# use, else prints the reason and returns 1. The same conditions as
# imx8mp_kexec_ready, in Armadillo Base OS's terms:
#   - the boot finished: OpenRC is in the runlevel "default" and no openrc
#     process is still changing it ("settled"; the read waits up to 40 s);
#   - no jump in progress: no kexec_zephyr process and kexec_crash_loaded 0;
#   - nobody's application running: no podman container (a crash-route jump
#     ends it without a shutdown);
#   - the crash window present and large enough for the image.
# The uptime is recorded, not judged. The board has no remoteproc for the M7.
x2_kexec_ready() {
    local rl=${1:-?} nk=${3:-?} nc=${4:-?} cw=${5:-?} cl=${6:-?}
    [ "$rl" = settled ] || { echo "OpenRC is '$rl', not settled (runlevel default, no openrc process)"; return 1; }
    { [ "$nk" = 0 ] && [ "$cl" = 0 ]; } || { echo "a jump is in progress (kexec_zephyr $nk, kexec_crash_loaded $cl)"; return 1; }
    [ "$nc" = 0 ] || { echo "something is running (containers $nc)"; return 1; }
    { [[ $cw =~ ^[0-9]+$ ]] && [ "$footprint" -le "$cw" ]; } ||
        { echo "the image needs $footprint bytes and the crash window is '$cw'"; return 1; }
    return 0
}

# x2_stage_steps: steps 2-4 of an x2 run, shared by run and stage: the board
# is ours to use, the tools and the record, the image staged and read back
# x2_ready_read KEY: the six readiness words into X2_ST, recorded as KEY
x2_ready_read() {
    local key=$1
    bget X2_ST 'i=0; while [ $i -lt 20 ] && { [ "$(rc-status -r 2>/dev/null)" != default ] || pgrep -x openrc >/dev/null; }; do sleep 2; i=$((i+1)); done; if [ "$(rc-status -r 2>/dev/null)" = default ] && ! pgrep -x openrc >/dev/null; then echo settled; else echo unsettled; fi; cut -d" " -f1 /proc/uptime; pgrep -x kexec_zephyr | wc -l; podman ps -q 2>/dev/null | wc -l; cat /sys/kernel/kexec_crash_size; cat /sys/kernel/kexec_crash_loaded' \
        "settled 999.0 0 0 $((LOAD_END - YAKO_ADDR)) 0" || die "board unreachable"
    # shellcheck disable=SC2086  # six words
    set -- $X2_ST
    meta "$key" "openrc ${1:-?} uptime ${2%.*}s kexec=${3:-?} containers=${4:-?} crash_window=${5:-?} crash_loaded=${6:-?}"
}

# the running containers' names, one a line (X2_STOP_APPS)
X2_PS_NAMES="podman ps --format '{{.Names}}'"

# x2_apps_stop COUNT: X2_STOP_APPS=1's stop of the COUNT running containers.
# Every undo line is printed and recorded (undo=podman start <name>) before
# the first podman stop; X2_APPS_STOPPED holds the names from then on, so a
# refusal (die) runs the undo. Only names podman itself allows are used.
x2_apps_stop() {
    local names n
    if [ "$DRY" = 1 ]; then
        echo "DRY board\$ $X2_PS_NAMES   # X2_STOP_APPS=1, when containers is not 0: each name's undo 'podman start <name>' printed and recorded first, then podman stop -t 5 <name> for each"
        echo "UNDO: podman start <name>   # one line per name listed, all before the first stop"
        echo "DRY board\$ podman stop -t 5 <name>   # for each name listed"
        return 0
    fi
    bget names "$X2_PS_NAMES" || die "cannot list the running containers ($X2_PS_NAMES)"
    # shellcheck disable=SC2086  # the names, one line
    names=$(echo $names)
    [ -n "$names" ] || die "podman ps counted $1 running container(s) but named none"
    for n in $names; do
        [[ $n =~ ^[A-Za-z0-9][A-Za-z0-9_.-]*$ ]] || die "the running container '$n' has a name podman would not give: nothing stopped"
    done
    meta apps_stopped "$names"
    for n in $names; do
        echo "UNDO: podman start $n"
        note "X2_STOP_APPS: undo: podman start $n"
        meta undo "podman start $n"
    done
    X2_APPS_STOPPED=$names
    for n in $names; do
        b "podman stop -t 5 $n" > /dev/null || die "podman stop -t 5 $n failed"
        meta app_stop "$n"
    done
}

# x2_apps_back WHEN NAMES: the containers X2_STOP_APPS stopped, read with
# podman ps after WHEN (the return, the refusal, the end of stage): each one
# running again is recorded as such; for one that is not, the recorded undo
# (podman start <name>) is run once and what it left recorded.
x2_apps_back() {
    local when=$1 running n rc
    [ -n "$2" ] || return 0
    if [ "$DRY" = 1 ]; then
        echo "DRY board\$ $X2_PS_NAMES   # after $when: each stopped container running again, or its undo 'podman start <name>' run once"
        return 0
    fi
    bget running "$X2_PS_NAMES" || running=
    for n in $2; do
        if grep -qxF "$n" <<<"$running"; then
            meta app_back "$n running again after $when"
            note "X2_STOP_APPS: $n is running again after $when"
            continue
        fi
        rc=0
        b "podman start $n" > /dev/null 2>&1 || rc=$?
        bget running "$X2_PS_NAMES" || running=
        if grep -qxF "$n" <<<"$running"; then
            meta app_back "$n not running after $when: undo run once (podman start $n, rc $rc), running now"
            note "X2_STOP_APPS: $n was not running after $when: podman start $n (rc $rc), running now"
        else
            meta app_back "$n not running after $when: undo run once (podman start $n, rc $rc), still not running"
            note "X2_STOP_APPS: $n was not running after $when and podman start $n (rc $rc) did not start it: start it by hand" >&2
        fi
    done
}

# ---- x2: X2_KEEP_KEY, the lease key across the reset ----------------------------
# The Armadillo-X2's / is an overlay over a tmpfs: a key connected puts into
# /root/.ssh/authorized_keys for one lease is gone after the reset that ends a
# kexec-dev run, so the runner's wait sees "Permission denied" and the run
# ends not_back (every lent-machine turn since 2026-11-29). X2_KEEP_KEY=1
# persists the live file (persist_file) just before the jump when it holds
# lines the persisted copy lacks, after keeping the persisted copy on the
# host (base64) and on the board's eMMC (X2_AK_ORIG: /var/log, since
# bootmisc empties /var/tmp at every boot) and printing the undo; once ssh
# is back the host's copy is put back byte for byte (sha256 checked) and
# the live file keeps the lease key. Unset or 0: nothing persisted, as before.
X2_AK=/root/.ssh/authorized_keys

X2_AKP=/live/rootfs/root/.ssh/authorized_keys # the persisted copy under the overlay

X2_AK_ORIG=/var/log/yakogl-authorized_keys.persisted

X2_AK_B64=

X2_AK_KEPT=0

X2_AK_SHA=

X2_AK_UNDO="t=/tmp/.yk-ak; cp $X2_AK \$t.live && cp $X2_AK_ORIG $X2_AK && persist_file $X2_AK; cp \$t.live $X2_AK; rm -f \$t.live $X2_AK_ORIG"

x2_key_keep() {
    local n
    [ "${X2_KEEP_KEY:-0}" = 1 ] || return 0
    if [ "$DRY" = 1 ]; then
        echo "DRY board\$ grep -cvxF -f $X2_AKP $X2_AK   # live key lines the persisted copy lacks; none: nothing kept"
        echo "UNDO (board, as root): $X2_AK_UNDO"
        echo "DRY board\$ cp -p $X2_AKP $X2_AK_ORIG && persist_file $X2_AK && cmp -s $X2_AK $X2_AKP"
        return 0
    fi
    bget n "[ -f $X2_AKP ] && command -v persist_file > /dev/null && grep -cvxF -f $X2_AKP $X2_AK" || true
    case $n in
    '' | *[!0-9]*) die "X2_KEEP_KEY: cannot compare $X2_AK with $X2_AKP (or no persist_file on the board); nothing changed" 3 ;;
    0)
        meta key_keep "every live key already persisted: nothing kept"
        note "X2_KEEP_KEY: every live key is persisted already; nothing to keep"
        return 0
        ;;
    esac
    bget X2_AK_SHA "sha256sum < $X2_AKP | cut -d' ' -f1" || die "X2_KEEP_KEY: cannot read $X2_AKP; nothing changed" 3
    bget X2_AK_B64 "base64 < $X2_AKP | tr -d '\n'" || X2_AK_B64=
    [ -n "$X2_AK_B64" ] && [ -n "$X2_AK_SHA" ] || die "X2_KEEP_KEY: cannot read $X2_AKP; nothing changed" 3
    echo "UNDO (board, as root): $X2_AK_UNDO"
    b "cp -p $X2_AKP $X2_AK_ORIG && sync && persist_file $X2_AK && cmp -s $X2_AK $X2_AKP" > /dev/null ||
        { x2_key_restore "the failed keep"; die "X2_KEEP_KEY: persist_file failed (the persisted copy put back)" 3; }
    X2_AK_KEPT=1
    meta key_keep "$n live key line(s) persisted for the reset; persisted copy sha256 ${X2_AK_SHA:0:16} kept on the board"
    note "X2_KEEP_KEY: $n live key line(s) persisted for the reset; the persisted copy goes back after the return"
}

# x2_key_restore WHEN: the kept persisted copy back, byte for byte
x2_key_restore() {
    local got
    [ "$X2_AK_KEPT" = 1 ] || [ "${1:-}" = "the failed keep" ] || return 0
    [ -n "$X2_AK_B64" ] || return 1
    got=$(b "t=/tmp/.yk-ak; echo $X2_AK_B64 | base64 -d > \$t.orig && cp $X2_AK \$t.live && cp \$t.orig $X2_AK && persist_file $X2_AK; r=\$?; [ -f \$t.live ] && cp \$t.live $X2_AK; rm -f \$t.live \$t.orig; [ \$r = 0 ] && sha256sum < $X2_AKP | cut -d' ' -f1") || got=
    if [ -n "$X2_AK_SHA" ] && [ "$got" = "$X2_AK_SHA" ]; then
        b "rm -f $X2_AK_ORIG" > /dev/null || true
        X2_AK_KEPT=0
        meta key_restore "persisted copy back after $1 (sha256 ${got:0:16})"
        note "X2_KEEP_KEY: the persisted $X2_AK is back as it was after $1"
        return 0
    fi
    meta key_restore "NOT restored after $1 (sha256 '${got:-no answer}', want ${X2_AK_SHA:0:16})"
    note "X2_KEEP_KEY: the persisted $X2_AK is NOT back after $1: run the UNDO line above on the board" >&2
    return 1
}

x2_stage_steps() {
    local why rsha
    # 2. the board is ours to use (x2_kexec_ready)
    x2_ready_read board_state
    # shellcheck disable=SC2086  # six words
    set -- $X2_ST
    if [ "${X2_STOP_APPS:-0}" = 1 ]; then
        # every other word first: nothing is stopped on a board refused anyway
        why=$(x2_kexec_ready "${1:-?}" "${2:-?}" "${3:-?}" 0 "${5:-?}" "${6:-?}") || die "$why"
        if [ "$DRY" = 1 ] || [ "${4:-?}" != 0 ]; then
            [[ ${4:-?} =~ ^[0-9]+$ ]] || die "something is running (containers ${4:-?})"
            x2_apps_stop "$4"
            x2_ready_read board_state_stopped
        fi
    fi
    # shellcheck disable=SC2086  # six words
    why=$(x2_kexec_ready $X2_ST) || die "$why${X2_APPS_STOPPED:+ (after X2_STOP_APPS stopped $X2_APPS_STOPPED)}"
    # 3. the tools and the record, 4. stage and read back
    x2_stage_tools kexec_zephyr snvs_lpgpr
    lpgpr_clear
    act timeout -k 10 "$X2_SCP_TIMEOUT" scp -q "${SSH_OPTS[@]}" "${X2_SCP_ALIVE[@]}" "$IMG" "$BOARD_HOST:$X2_DIR/zephyr.bin" ||
        die "scp of the image failed or did not end within X2_SCP_TIMEOUT=$X2_SCP_TIMEOUT s"
    bget rsha "sync; sha256sum $X2_DIR/zephyr.bin" "$IMG_SHA  zephyr.bin"
    [ "${rsha%% *}" = "$IMG_SHA" ] || die "the staged image reads back as '${rsha%% *}'"
    meta staged "$X2_DIR/zephyr.bin, read back equal"
}

# x2_stage_finish: the end of `x2 stage`: the tmpfs copies removed, one verdict
# line; the jump is never made
x2_stage_finish() {
    local rec stopped=$X2_APPS_STOPPED
    if [ "$DRY" = 1 ]; then
        b "$X2_DIR/snvs_lpgpr   # the record read back"
        b "rm -rf $X2_DIR   # cleanup: the tmpfs copies"
        [ "${X2_STOP_APPS:-0}" != 1 ] || x2_apps_back "the stage" "<the stopped containers>"
        echo "verdict=staged board=x2 sha256=$IMG_SHA record=<LPGPR1..3 as read> kexec=not-called (dry run)"
        exit 0
    fi
    trap 'lease_release; rm -rf "$TMP"; [ -n "${BOARD_LOCK_WATCHDOG:-}" ] && kill "$BOARD_LOCK_WATCHDOG" 2>/dev/null' EXIT
    rec=$(lpgpr_read)
    b "rm -rf $X2_DIR" || die "cannot remove $X2_DIR on the board"
    meta cleaned "$X2_DIR removed"
    # no jump: the containers X2_STOP_APPS stopped are started again here
    X2_APPS_STOPPED=
    x2_apps_back "the stage" "$stopped"
    echo "verdict=staged board=x2 sha256=$IMG_SHA record=${rec:-unread} kexec=not-called"
    exit 0
}

# x2_console_prepare: the x2 console, before the board is touched. UCAP=1 when
# BOARD_UART answers (a bridge: probed, a held one retried for X2_CONSOLE_WAIT
# seconds, default 30, every 3 s). For a bridge that stays held or refused (the
# farm's serial tool holds its one connection), X2_CONSOLE_LOG=<file> (written
# by an outside tool) is read for the record instead; without it the run is
# refused (x2_console_refuse): a console asked for is part of the run. A local
# device keeps pi4_uart_free's checks. X2_CONSOLE_LOG alone (no BOARD_UART) is
# read the same way; neither set: the run has no console.
X2_CLOG=; X2_CLOG_OFF=0

x2_console_prepare() {
    local rc=0 waited=0 wait=${X2_CONSOLE_WAIT:-30} why
    UCAP=0
    case $wait in '' | *[!0-9]*) die "X2_CONSOLE_WAIT='$wait': whole seconds" 2 ;; esac
    if [ -n "${BOARD_UART:-}" ]; then
        if ! uart_is_bridge; then UCAP=1; pi4_uart_free; return 0; fi
        uart_cli_set
        if [ "$DRY" = 1 ]; then
            echo "DRY host\$ python3 tools/$(uart_is_rfc2217 && echo uart_rfc2217.py || echo am62p_netboot_uart.py) probe $(uart_shown)   # held or refused: retried <= ${wait} s, then X2_CONSOLE_LOG if set, else refused (verdict-console=unavailable, rc 3)"
            UCAP=1; return 0
        fi
        while :; do
            rc=0
            if uart_is_rfc2217; then x2_timed console-probe "${X2_CONSOLE_TIMEOUT:-30}" "${UART_CLI[@]}" probe "$BOARD_UART" "${UART_TAIL[@]}" 2> >(scrub >&2) || rc=$?
            else x2_timed console-probe "${X2_CONSOLE_TIMEOUT:-30}" "${UART_CLI[@]}" probe "$BOARD_UART" 2> >(scrub >&2) || rc=$?; fi
            [ "$rc" = 0 ] && { UCAP=1; return 0; }
            [ "$waited" -ge "$wait" ] && break
            sleep 3; waited=$((waited + 3))
        done
        case $rc in
        3) why="the bridge refused the connection" ;;
        4) why="the bridge is busy (another client holds it)" ;;
        5) why="the bridge accepted and closed at once" ;;
        *) why="the bridge probe failed (rc $rc)" ;;
        esac
        why="$why, after ${waited} s"
    else
        why="BOARD_UART was not set"
    fi
    [ -z "${BOARD_UART:-}" ] || [ -n "${X2_CONSOLE_LOG:-}" ] || x2_console_refuse "$why"
    if [ -n "${X2_CONSOLE_LOG:-}" ]; then
        if [ "$DRY" = 1 ]; then
            echo "DRY host\$ console from X2_CONSOLE_LOG (a file an outside tool writes): the bytes it gains from the jump on become <rundir>/console.txt"
            return 0
        fi
        [ -f "$X2_CONSOLE_LOG" ] || die "X2_CONSOLE_LOG is not a file (the outside tool has not created it)"
        X2_CLOG=$X2_CONSOLE_LOG
        X2_CLOG_OFF=$(wc -c < "$X2_CLOG")
        [ -n "${BOARD_UART:-}" ] && note "console: $why; reading X2_CONSOLE_LOG instead (from byte $X2_CLOG_OFF)" >&2
        return 0
    fi
}

# x2_console_refuse WHY: BOARD_UART's console cannot be captured: one
# verdict-console=unavailable line, then the refusal (die, rc 3). Called before
# the jump only: the board stays on its Linux.
x2_console_refuse() {
    echo "verdict-console=unavailable board=x2 why=$1: refused before the jump"
    die "BOARD_UART is set and its console cannot be captured ($1): nothing jumped, the board stays on its Linux. A serial tool may hold the bridge (it serves one client, and a status query of that tool is enough): give the console lease back and take it again to free it. (Or X2_CONSOLE_LOG=<the file that tool fills>; or unset BOARD_UART for a run without a console.)"
}

# x2_capture_start: the capture just before the jump. A bridge can be taken
# after the probe passed: then the same refusal. The capture client's errors
# name the bridge, so a bridge's stderr is redacted here.
x2_capture_start() {
    local re
    if ! uart_is_bridge || [ "$DRY" = 1 ]; then imx8mp_capture_start kexec ""; return; fi
    re=${BOARD_UART#rfc2217://}
    re=${re//./\\.}
    bridge_capture 2> >(sed "s#\(rfc2217://\)\?$re#<BOARD_UART>#g" >&2) ||
        x2_console_refuse "the bridge was free when probed, then busy or unreachable when the capture started"
    meta console "serial bridge: console.raw, console.ts; console.txt derived"
}

# x2_console_log_read: the lines X2_CONSOLE_LOG gained since the run began into
# console.txt ("HH:MM:SS line", stamped with the time of this read: the file
# carries none)
x2_console_log_read() {
    [ -n "$X2_CLOG" ] || return 0
    local now; now=$(date +%T)
    tail -c +"$((X2_CLOG_OFF + 1))" "$X2_CLOG" | tr -d '\r' | sed "s/^/$now /" > "$RD/console.txt"
    meta console "X2_CONSOLE_LOG: $(wc -l < "$RD/console.txt") lines read from the outside tool's file"
}

kexec_x2() {
    local t0 rc out why
    x2_stage_steps
    [ "$VERB" != stage ] || x2_stage_finish
    # 5. the console (opt-in), before anything can print
    if [ "$UCAP" = 1 ]; then x2_capture_start; fi
    if [ "$DRY" != 1 ]; then
        trap 'stop_cap; lease_release; rm -rf "$TMP"; [ -n "${BOARD_LOCK_WATCHDOG:-}" ] && kill "$BOARD_LOCK_WATCHDOG" 2>/dev/null' EXIT
    fi
    # 6. jump: the loader as root, bounded. From here a refusal no longer
    # undoes X2_STOP_APPS's stop: the return check after the reboot does.
    # X2_KEEP_KEY: the lease key persisted for the reset (its UNDO printed
    # first); a refusal here still undoes X2_STOP_APPS's stop
    x2_key_keep
    X2_APPS_JUMPED=$X2_APPS_STOPPED
    X2_APPS_STOPPED=
    t0=$(date +%s)
    if [ "$DRY" = 1 ]; then
        b "sync; sync; $X2_DIR/kexec_zephyr $X2_DIR/zephyr.bin $YAKO_ADDR --crash   # timeout 120"
        echo "DRY host\$   # the loader's exit 1 or 3 is its refusal (nothing jumped): verdict=refused at once with its message, no wait"
        echo "DRY host\$ wait: ping lost, ping back, ssh back (<= 1500 s; no ping reply: ping n/a): a new boot_id, snvs_lpgpr staged again and LPGPR1..3 read; then read the uptime"
        [ "${X2_STOP_APPS:-0}" != 1 ] || x2_apps_back "the return" "<the stopped containers>"
        exit 0
    fi
    rc=0
    out=$(x2_timed kexec-jump "${X2_KEXEC_TIMEOUT:-120}" bash -c 'exec ssh "$@" 2>&1' ssh "${SSH_OPTS[@]}" -o ServerAliveInterval=3 -o ServerAliveCountMax=2 "$BOARD_HOST" \
        "sync; sync; $X2_DIR/kexec_zephyr $X2_DIR/zephyr.bin $YAKO_ADDR --crash" < /dev/null) || rc=$?
    [ -z "$out" ] || printf '%s\n' "$out" >> "$RD/kexec.log"
    # the loader's refusal (kexec_zephyr.c: exit 1, or 3 when its undo failed):
    # the board did not jump, so no wait and no not_back; t_reboot stays
    # unwritten, so the record reads as a refusal (run_refused, verdict_line)
    case "$rc" in
    1 | 3)
        why="kexec_zephyr refused (exit $rc): $(grep . <<<"$out" | tail -n 3 | tr '\n' ' ')"
        why=${why% }
        note "$why" >&2
        meta jump "refused (exit $rc)"
        run_refused "$why" 3
        x2_apps_back "the refusal" "$X2_APPS_JUMPED"
        x2_key_restore "the refusal" || true
        stop_cap
        if [ "$UCAP" = 1 ] && uart_is_bridge; then console_from_ts; fi
        x2_console_log_read
        finish
        ;;
    esac
    meta t_reboot "$t0"
    meta jump ok
    # 7. Linux: ping lost, ping back, ssh back with the record read (x2_back)
    x2_step_log wait-back start 0
    kexec_wait_back "$t0"
    if [ -n "$KW_SB" ]; then x2_step_log wait-back ok 0
    else
        x2_step_log wait-back fail 124
        echo "board.sh x2: step=wait-back timed out (X2_WAIT_BACK_MAX=${X2_WAIT_BACK_MAX:-1500} s, X2_WAIT_BACK_TRIES=${X2_WAIT_BACK_TRIES:-1000}): no record read over ssh from a new boot" >&2
    fi
    if [ -n "$KW_SB" ]; then
        meta back 1
        meta t_back "$(date +%s)"
        [ -z "$KW_FAIL" ] || die "$KW_FAIL"
        [ -n "$KW_REC" ] && echo "$KW_REC" > "$RD/snvs.txt"
        meta up "$(b "cut -d' ' -f1 /proc/uptime")"
        # X2_STOP_APPS: the stopped containers again (their autostart, or the undo once)
        x2_apps_back "the return" "$X2_APPS_JUMPED"
        x2_key_restore "the return" || true
    else
        meta rc_cycle 5
        [ "$X2_AK_KEPT" != 1 ] ||
            meta key_restore "not run: Linux did not come back; the lease key stays persisted, the UNDO line above restores the copy"
        [ -z "$X2_APPS_JUMPED" ] ||
            meta app_back "not read: Linux did not come back; the undo lines above restore $X2_APPS_JUMPED"
    fi
    stop_cap
    if [ "$UCAP" = 1 ] && uart_is_bridge; then console_from_ts; fi
    x2_console_log_read
    finish
}

# ---- the Armadillo-X2 from U-Boot (BOARD_BOOT=uboot-mmc) ---------------------------
# The Verdin i.MX8MP's one-shot from the eMMC (run_uboot, uboot_default,
# uboot_nodefault, cmd_setup and tools/uboot-netboot-lib.sh), with the X2's
# values (docs/notes/x2-uboot-boot.md):
#  - the image is staged as /var/tmp/yakogl/<file> (findmnt: /dev/mmcblk2p5,
#    FSROOT /tmp, btrfs) and U-Boot reads it as
#    "load mmc 2:5 0x60000000 /tmp/yakogl/<file>", then
#    "dcache off; icache off; go 0x60000000"; the image's WDOG1 (10 s) brings
#    the board back to Armadillo Base OS by its reset;
#  - root logs in and there is no sudo, and OpenRC has no systemctl: every
#    shared function that names "sudo -n " or systemctl is redefined from its
#    own text without the prefix, with ABOS's "reboot" and without systemd's
#    is-system-running wait, so the shared paths stay the only ones;
#  - the hook keeps ABOS's update logic intact: the library's strings with
#    two changes put in (x2_derive refuses to run when the library's text has
#    moved): the one-shot and the default act only while upgrade_available
#    is 0 (no update on trial), and each of the hook's saveenv calls is preceded by
#    "setenv bootcount" (bootcount_inc has put bootcount=1 into the RAM env;
#    the rollback's own step), so the stored env stays as ABOS keeps it.
#    altbootcmd, bootlimit, upgrade_available, LPGPR0, the boot partitions'
#    loader and swupdate are never written;
#  - before the first change of a run, probe or default: upgrade_available
#    must read 0 and /etc/fw_env.config must name an eMMC boot partition, the
#    whole env is saved (fw_printenv; a run's into its run directory as
#    env-before.txt, default's into records/x2/netboot, mode 600) and the
#    UNDO lines (the fw_setenv calls that restore the variables, the rm of the
#    staged file) are printed; install and uninstall print the UNDO of their
#    one write the same way;
#  - the image must carry "gc_wdog_arm: armed" (NETBOOT_NO_WATCHDOG does not
#    apply: no power unit on the farm switches the X2) and end, its file and its
#    image_size alike, below 0x70000000;
#  - the record is LPGPR1..3 (snvs_lpgpr, as kexec-dev's), BOARD_UART the
#    optional console (a TCP serial bridge's host:port, or rfc2217://); a board
#    that does not come back within RUN_BOUND is NEEDS-PERSON, never retried.
# hook_x2_dispatch: the X2's uboot-mmc forms of the shared functions
hook_x2_dispatch() {
    [ "$BOOT" = uboot-mmc ] || return 0
    STAGE_DIR=/var/tmp/yakogl
    for x2_f in $(declare -F | awk '{ print $3 }'); do
        x2_body=$(declare -f "$x2_f")
        case $x2_body in
        *'sudo -n '* | *'systemctl '*)
            eval "$(sed 's/sudo -n //g; s/systemctl reboot/reboot/g; s/systemctl is-system-running --wait >\/dev\/null 2>&1; //g' <<<"$x2_body")" ;;
        esac
    done
    unset x2_f x2_body

    # X2_KEEP_KEY=1: the lease key across the reboot, as kexec-dev keeps it
    # (x2_key_keep before the arm, x2_key_restore once ssh is back; a lent
    # task machine's key is otherwise gone at the reboot and the run would
    # end NEEDS-PERSON with the board fine at its login). An exit before the
    # reboot puts the persisted copy back.
    case ${X2_KEEP_KEY:-0} in
    0 | 1) ;;
    *) echo "board.sh x2: X2_KEEP_KEY='$X2_KEEP_KEY': 1 (the lease key persisted for the reboot, the persisted copy put back after the return) or 0 (nothing persisted)" >&2; exit 2 ;;
    esac
    eval "x2_uboot_on_exit_shared() $(declare -f uboot_on_exit | sed 1d)"
    uboot_on_exit() {
        [ "${REBOOTED:-0}" = 1 ] || x2_key_restore "the refusal" || true
        x2_uboot_on_exit_shared
    }

    # x2_derive VAR OLD NEW: OLD, which must be in the library's string VAR, becomes NEW
    x2_derive() {
        local v=${!1}
        [[ $v == *"$2"* ]] ||
            { echo "board.sh x2: tools/uboot-netboot-lib.sh's $1 no longer has '$2': the X2's guard cannot be put in (nothing was done)" >&2; exit 2; }
        printf -v "$1" '%s' "${v//"$2"/"$3"}"
    }
    # shellcheck disable=SC2016  # U-Boot's ${...}, expanded at boot
    {
        x2_derive YAKO_HOOK \
            'if saveenv; then echo yakogl-netboot: cleared; run yako_${yako_src}; else echo yakogl-netboot: saveenv failed, booting Linux; fi;' \
            'if test "${upgrade_available}" = 0; then setenv bootcount; if saveenv; then echo yakogl-netboot: cleared; run yako_${yako_src}; else echo yakogl-netboot: saveenv failed, booting Linux; fi; else echo yakogl-netboot: upgrade pending, booting Linux; saveenv; fi;'
        x2_derive YAKO_HOOK 'then run yako_dflt; fi' 'then if test "${upgrade_available}" = 0; then run yako_dflt; fi; fi'
        x2_derive YAKO_DFLT 'if saveenv; then echo yakogl-netboot: default' 'setenv bootcount; if saveenv; then echo yakogl-netboot: default'
        x2_derive YAKO_DFLT 'setenv yako_default_left; saveenv;' 'setenv yako_default_left; setenv bootcount; saveenv;'
    }

    # the image: the watchdog marker always, and its end below LOAD_END
    eval "x2_check_image_shared() $(declare -f check_image | sed 1d)"
    check_image() {
        local end
        grep -aqF "$MARKER" "$1" 2>/dev/null ||
            die "REFUSED: $1 does not contain \"$MARKER\": it would not arm WDOG1, and no power unit on the farm switches the X2 (NETBOOT_NO_WATCHDOG does not apply to x2 uboot-mmc)"
        x2_check_image_shared "$1"
        end=$((YAKO_ADDR + (footprint > IMG_SIZE ? footprint : IMG_SIZE)))
        [ "$end" -lt $((LOAD_END)) ] ||
            die "REFUSED: $1 ends at $(printf 0x%x "$end") (file $IMG_SIZE bytes, image_size $footprint from $YAKO_ADDR): it must end below $LOAD_END"
    }

    # install, uninstall and nodefault: their one write's UNDO line first (each
    # variable's value now, or its removal when it has none; a dry run reads
    # nothing, so bootcmd shows a placeholder and never a bare removal)
    case "$VERB" in
    install | uninstall | nodefault)
        eval "x2_setenv_script_shared() $(declare -f setenv_script | sed 1d)"
        setenv_script() {
            local v old u=
            for v in $(cut -d= -f1 "$1"); do
                bget old "fw_printenv -n $v 2>/dev/null" ''
                if [ "$DRY" = 1 ] && [ "$v" = bootcmd ]; then
                    u+="; fw_setenv bootcmd '<the bootcmd read from the board>'"
                elif [ -n "$old" ]; then u+="; fw_setenv $v $(printf %q "$old")"; else u+="; fw_setenv $v"; fi
            done
            echo "UNDO: ${u#; }"
            x2_setenv_script_shared "$1"
        }
        ;;
    esac

    # x2_env_backup: the whole env before the first change, mode 600 (MACs and
    # serial numbers; a run directory's copy is redacted with the rest)
    x2_env_backup() {
        local dir=${RD:-} bak
        if [ -z "$dir" ] || [ "$dir" = "$TMP" ]; then
            dir=${NETBOOT_BACKUP_DIR:-$(cd "$(git -C "$REPO" rev-parse --path-format=absolute --git-common-dir)/.." && pwd)/$NB_RECORDS}
            bak=$dir/env-before-$VERB-$(date +%Y%m%d-%H%M%S).txt
        else
            bak=$dir/env-before.txt
        fi
        if [ "$DRY" = 1 ]; then
            b 'fw_printenv'
            echo "BACKUP: the env (fw_printenv) into $bak"
            return 0
        fi
        mkdir -p "$dir" && install -m 600 /dev/null "$bak" || die "cannot create $bak (nothing was written)"
        b 'fw_printenv' > "$bak" || die "cannot read the env (nothing was written)"
        grep -q '^bootcmd=' "$bak" || die "the env read has no bootcmd ($bak): refusing to build on it (nothing was written)"
        echo "BACKUP: the env (fw_printenv, $(wc -l < "$bak") lines) into $bak"
        meta env_backup "$bak"
    }

    # x2_uboot_prechecks FILE VAR...: no update on trial, the env where this
    # runner knows it, the env saved, then the UNDO of VAR... (the run's arm,
    # default's pair) and of the staged FILE (not for a probe: nothing staged)
    x2_uboot_prechecks() {
        local file=$1 ua cfg
        shift
        [ $# -gt 0 ] || set -- yako_once yako_src yako_file
        bget ua 'fw_printenv -n upgrade_available 2>/dev/null   # must be 0: no Armadillo Base OS update on trial' 0
        [ "$ua" = 0 ] ||
            die "upgrade_available is '$ua', not 0: an Armadillo Base OS update is on trial, and a boot ending in the image's watchdog reset would count against it (bootcount, rollback). Nothing was written"
        bget cfg 'cat /etc/fw_env.config   # the env copies: an eMMC boot partition' '/dev/mmcblk2boot1 0x3fe000 0x2000'
        grep -qE '^[[:space:]]*/dev/mmcblk2boot[01][[:space:]]' <<<"$cfg" ||
            die "/etc/fw_env.config names no eMMC boot partition: not the env this runner knows. Nothing was written"
        meta fw_env_config "$(grep -E '^[[:space:]]*/dev/' <<<"$cfg" | paste -sd';' -)"
        x2_env_backup
        arm_undo "$@"
        [ "${PROBE:-0}" = 1 ] || echo "UNDO: rm -f $STAGE_DIR/$file $STAGE_DIR/$file.part"
    }

    # x2_hook_says UFILE: what U-Boot runs at the next boot (yako_mmc written out)
    x2_hook_says() {
        local m=${YAKO_MMC//'${yako_addr}'/$YAKO_ADDR}
        m=${m//'${yako_file}'/$1}
        note "U-Boot at the next boot: $m"
    }

    # x2_needs_person: the X2 power cannot be switched from the farm, so no retry
    x2_needs_person() {
        meta needs_person "Linux did not come back within RUN_BOUND=$RUN_BOUND s; no power unit on the farm switches the X2"
        [ "$X2_AK_KEPT" != 1 ] ||
            meta key_restore "not run: Linux did not come back; the lease key stays persisted, the UNDO line above restores the copy"
        note "NEEDS-PERSON: Linux did not come back within $RUN_BOUND s and no power unit on the farm switches the X2: a person must power-cycle it. Do not retry." >&2
    }

    # x2_uboot_record: after the cycle, LPGPR1..3 into snvs.txt (the tool again:
    # /tmp went with the reboot), the console, and U-Boot's watchdog line
    x2_uboot_record() {
        local rec wdt
        if [ "${rcc:-}" != 5 ]; then
            x2_stage_tools snvs_lpgpr
            rec=$(lpgpr_read)
            [ -n "$rec" ] && echo "$rec" > "$RD/$REC_FILE"
        fi
        if [ "$UCAP" = 1 ] && uart_is_bridge; then console_from_ts; fi
        if [ -s "$RD/console.txt" ]; then
            wdt=$(grep -m1 -o 'WDT: *Started.*' "$RD/console.txt")
            meta uboot_wdt "${wdt:-absent (no 'WDT: Started' line in the console)}"
        fi
    }
}
