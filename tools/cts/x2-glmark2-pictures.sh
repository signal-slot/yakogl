#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The i.MX8MP glmark2 picture session (issue #17) on the Armadillo-X2, which
# stands in for the away Verdin iMX8MP (farm rule of 2026-11-27): the 33
# scenes of the imx8mp column of tools/cts/glmark2-pictures.txt, one image a
# scene (the X2 has no runtime scene selector: "-b <scene>" is baked in through
# CONFIG_GLMARK2_ARGS), one kexec-dev jump a scene, a screenshot of the panel
# (camera or HDMI KVM) while the image holds its last frame.
#
#   tools/cts/x2-glmark2-pictures.sh [--dry-run] list
#   tools/cts/x2-glmark2-pictures.sh [--dry-run] [--wall-minutes N] [--commit <rev>] build <out-dir> [SCENE...]
#   tools/cts/x2-glmark2-pictures.sh [--dry-run] [--wall-minutes N] run <img-dir> <record-dir> [SCENE...]
#
# SCENE      NN (1..33, as list numbers them) or a whole label; all when none.
# list       "<label> <scene info string>" per scene, in the column's order.
#            label = gmNN-<slug>: NN two digits, slug the info string
#            lowercased, every run of non-[a-z0-9] turned into '-', stripped
#            of '-', cut at 48 characters (the photograph slug of
#            imx8mp-glmark2-record-check.py and glmark2-fb.py), so a label
#            holds only [a-z0-9-] and is a safe directory name. The column
#            must hold 33 scenes (else exit 2).
# build      per scene, from <rev> (default HEAD), which must be an ancestor of
#            origin/main (board images are built only from commits on main;
#            else exit 3, before anything is built; HEAD with tracked changes
#            is refused too):
#              (cd $ZEPHYR_WS && west build -p always -b armadillo_x2/mimx8ml8/a53
#                -d <out-dir>/build-<label> <src>/driver/samples/zephyr/glmark2 --
#                -DZEPHYR_MODULES=<zephyr-modules.sh> -DGLMARK2_SRC=$GLMARK2_SRC
#                '-DCONFIG_GLMARK2_ARGS="-b <scene>"')
#            (the command of x2-glmark2-scenes.sh build_image()), with the
#            build directory named after the label, never the scene: a ':' in
#            a build path breaks cargo's LD_LIBRARY_PATH join, and 31 of the
#            33 scenes have one. <scene> is glmark2's -b form of the info
#            string ("[build] use-vbo=false" -> build:use-vbo=false,
#            "[jellyfish] <default>" -> jellyfish), with each ';' of an
#            effect2d kernel written '\;' (unescaped, CMake splits the value
#            as a list and the image runs another kernel). After the build the
#            .config line must read CONFIG_GLMARK2_ARGS="-b <scene>" exactly
#            and the image must carry the watchdog marker 'gc_wdog_arm: armed'
#            (board.sh x2 refuses an image without it); then only
#            <out-dir>/<label>/zephyr.bin and <out-dir>/<label>/zephyr.bin.sha256
#            (sha256sum's form) are kept and the build tree is removed (disk
#            is tight: one tree is a few GB). A failed build keeps
#            <out-dir>/<label>.log. <out-dir>/commit holds the 40-hex commit;
#            a label whose image and sha256 are there and agree, from the same
#            commit, is kept, not rebuilt; another commit in <out-dir> is
#            refused (exit 3). An <out-dir> path with ':', ';' or blanks is
#            refused. A --commit other than HEAD is checked out into
#            <out-dir>/tree-<sha8> (git worktree), removed at the end.
#            One line a scene: "<label> sha256=<64 hex> commit=<sha8>".
# run        per scene, in order:
#              X2_STOP_CONTAINERS=1 BOARD_BOOT=kexec-dev tools/board.sh x2 run \
#                <img-dir>/<label>/zephyr.bin <record>/runs <label>
#            (NETBOOT_NO_WATCHDOG and SEL unset; BOARD_HOST and BOARD_UART
#            from the environment only, never a file). board.sh captures the
#            console (BOARD_UART) into its run directory
#            (<record>/runs/<YYYYMMDD-HHMM>-<label>-<image sha8>/console.txt,
#            or console.raw from a serial bridge): this script reads that live
#            capture and never opens the UART itself (board.sh refuses a
#            device somebody holds, and a bridge takes one client). On the
#            first 'board: holding' line (driver/zephyr/lib/board/common/
#            board.c, CONFIG_YAKOGL_BOARD_HOLD_S=20 s after the 10 s scene)
#            it runs `$X2_SHOT_CMD <record>/photos/NN-<slug>.png` (X2_SHOT_CMD
#            is split into words; the command writes the PNG), or, when
#            X2_SHOT_CMD is unset, prints "shot-now NN <slug>" and waits
#            X2_SHOT_WAIT seconds (default 15) for a person to take it. After
#            board.sh ends, the scene's "glmark2-picture: <info>: ..." line of
#            the capture goes into <record>/console.txt (a line for the same
#            scene from an earlier run of this record is replaced) and one
#            line into <record>/scenes.txt:
#              NN <label> rc=<board.sh rc> holding=yes|no shot=<state> picture=yes|no
#            board.sh's output is shown and kept as <record>/runs/<label>.out,
#            with this host's paths replaced by <record>, <img-dir>, <repo>, ~.
#            A board that does not come back (board.sh rc 5 or 6) or a refused
#            run (rc 3) stops the session (exit 5 / 3, no retry); any other
#            not-done run (rc 4) is a line and the next scene goes on.
#            Finally imx8mp-glmark2-record-check.py's verdict on the record is
#            printed (it is not the exit status).
#            Before anything: BOARD_UART must be set (it is the hold cue and
#            the picture lines); <img-dir>/commit must be an ancestor of
#            origin/main (exit 3) and every selected image must match its
#            sha256 file (exit 3).
#            Before the first scene, step hdmi-check: one ssh to the board
#            (BOARD_HOST, or X2P_SSH_HOST) reads every
#            /sys/class/drm/card*-HDMI-A-* connector's status and the size of
#            its edid ("NAME STATUS EDID-BYTES" a line, the glob and not a
#            fixed card number, so a card that is not card1 is found). The
#            record's screenshots come from the KVM on that connector, so when
#            no connector there is 'connected' with a non-empty edid, every
#            scene would wait for a picture that cannot come: the run stops at
#            once (exit 2) naming the connectors, and says a person has to
#            reconnect the KVM. The check is not a step of the board's own
#            session: it runs once, before the first board.sh.
#            The record: <record-dir> itself when its name is
#            <YYYYMMDD-HHMM>-eye-<sha8> (a session resumed: its meta.txt must
#            name the same commit and images, else exit 3), otherwise a new
#            <record-dir>/<YYYYMMDD-HHMM>-eye-<sha8>/ (records/imx8mp/ is the
#            place, gitignored). sha8 is the first 8 digits of the sha256 of
#            <record>/images.sha256, the manifest "<sha256>  <label>" of every
#            image of <img-dir>: 33 images, one name. meta.txt:
#              board=x2
#              board_measured=Armadillo-X2 (i.MX 8M Plus, GC7000UL), stands in for the Verdin iMX8MP
#              commit=<40 hex>
#              route=x2-kexec-dev, hold cue 'board: holding' on the console
#              image_sha256_<label>=<64 hex>      (one per image)
#              image_sha256=<sha256 of images.sha256>   (last: the name's sha8)
#            the layout tools/cts/imx8mp-glmark2-record-check.py checks
#            (console lines, photos/NN-<slug>.png, sha8, board_measured,
#            redaction).
# --dry-run  list: as without. build: print the west line of each scene
#            (each word shell-quoted, so it pastes as it is) and build
#            nothing (no worktree, no zephyr-modules.sh; an unset ZEPHYR_WS or
#            GLMARK2_SRC is shown as <ZEPHYR_WS>, <GLMARK2_SRC>). run: create
#            no record, print the board.sh line of each scene, run board.sh
#            with --dry-run (it touches no board), print the shot hook call
#            it would make, read no console, and skip the hdmi-check.
# --wall-minutes N   the whole build or run ends after N minutes (default
#            X2_RUN_WALL, else 80); checked before every step, so between scenes:
#            every step's timeout is cut to the time left, and a step that
#            would start with none left is not started ("step wall timeout",
#            exit 7). A build resumes: the images it finished are kept.
#
# Every blocking step is bounded (seconds; each X2P_T_* variable overrides):
#   deps-env, modules, worktree-add, worktree-remove   X2P_T_TOOL    300
#   build-<label>     one west build                   X2P_T_BUILD   1800
#   hdmi-check        one ssh that reads the board's HDMI connectors   X2P_T_HDMI  30
#   board-<label>     one board.sh x2 run (its own waits: ssh 60 s a
#                     call, scp X2_SCP_TIMEOUT, return <= 1500 s, the
#                     lease LOCK_WAIT, passed as X2P_LOCK_WAIT, 120)  X2P_T_SCENE  2100
#   board-dry-<label> one board.sh --dry-run           X2P_T_DRY     60
#   shot-<NN>         one X2_SHOT_CMD                  X2P_T_SHOT    60
#   shot-wait-<NN>    the manual shot wait             X2_SHOT_WAIT  15
#   drain-<label>     board.sh's output pipe after it ended (an orphaned
#                     child holding it is killed)       X2P_T_DRAIN   30
#   record-check      imx8mp-glmark2-record-check.py   X2P_T_CHECK   120
# A step runs under timeout(1) in its own process group (TERM, then KILL 20 s
# later, to the whole group: board.sh's console capture goes with it). A step
# that runs out of time stops the build or run with exit 6 and a message naming
# it. The step log: one line a step and state,
#   <UTC time> step=<name> start|ok|fail rc=<n> elapsed=<s> [detail]
# (start: rc=-; a timeout: fail rc=124 with the detail "timeout ...") on
# stderr and appended to <record>/steps.log (run; lines from before the record
# exists are written when it is made) or <out-dir>/steps.log (build); a dry run
# prints them only. A run stopped by a timeout leaves the board as board.sh
# left it: its UNDO lines in <record>/runs/<label>.out restore any container
# X2_STOP_CONTAINERS stopped.
#
# Environment:
#   ZEPHYR_WS (or ZEPHYR_WORKSPACE), GLMARK2_SRC, WEST_VENV (or ZEPHYR_VENV),
#                    ZEPHYR_SDK_INSTALL_DIR: build; each one unset is taken
#                    from `tools/cts/deps-env.sh --present imx8mp` (the
#                    project's dependency layout)
#   BOARD_HOST, BOARD_UART   run: read by board.sh (BOARD_UART also required
#                    here; BOARD_HOST also names the board the hdmi-check
#                    reads its HDMI connectors over, unless X2P_SSH_HOST)
#   X2_SHOT_CMD, X2_SHOT_WAIT   run: the screenshot hook, the manual wait (above)
#   X2P_SSH, X2P_SSH_HOST   run: the ssh command (default ssh) and the host of
#                    the hdmi-check (default BOARD_HOST; for a run whose KVM
#                    watches another machine than the board board.sh runs)
#   X2P_REPO         the checkout (default: this script's)
#   X2P_MAIN_REF     the ref commits must be on (default origin/main)
#   X2P_PICTURES     the scene list (default tools/cts/glmark2-pictures.txt)
#   X2P_BOARD_SH, X2P_WEST, X2P_MODULES_SH, X2P_DEPS_ENV, X2P_RECORD_CHECK
#                    board.sh, west, zephyr-modules.sh, deps-env.sh, the
#                    record check and ssh (X2P_SSH; defaults: the checkout's,
#                    ssh; the self-test, tools/cts/x2-glmark2-pictures-
#                    selftest.sh, puts stubs here)
#   X2P_POLL         run: seconds between reads of the capture (default 1)
#   X2P_T_TOOL, X2P_T_BUILD, X2P_T_SCENE, X2P_T_DRY, X2P_T_SHOT, X2P_T_DRAIN,
#   X2P_T_CHECK, X2P_T_HDMI, X2P_LOCK_WAIT   the step bounds (above), whole
#                    seconds
#   X2_RUN_WALL      the wall in minutes when --wall-minutes is not given (80)
#   X2P_WALL_S       the wall in seconds, over --wall-minutes (self-test)
#
# Exit: 0 done; 2 usage, environment (BOARD_UART, BOARD_HOST) or the board's
# HDMI connector is not connected (hdmi-check: a person has to reconnect the
# KVM); 3 refused; 4 a build failed or a scene has no picture line; 5 the board
# did not come back; 6 a step timed out; 7 the --wall-minutes limit ran out.
set -uo pipefail

HERE=$(cd "$(dirname "$0")" && pwd)
REPO=${X2P_REPO:-$(cd "$HERE/../.." && pwd)}
MAIN_REF=${X2P_MAIN_REF:-origin/main}
PICTURES=${X2P_PICTURES:-$REPO/tools/cts/glmark2-pictures.txt}
BOARD_SH=${X2P_BOARD_SH:-$REPO/tools/board.sh}
WEST=${X2P_WEST:-west}
MODULES_SH=${X2P_MODULES_SH:-$HERE/zephyr-modules.sh}
DEPS_ENV=${X2P_DEPS_ENV:-$HERE/deps-env.sh}
RECORD_CHECK=${X2P_RECORD_CHECK:-$HERE/imx8mp-glmark2-record-check.py}
POLL=${X2P_POLL:-1}
ZBOARD=armadillo_x2/mimx8ml8/a53
MARKER='gc_wdog_arm: armed'
HOLD_RE='board: holding'
NSCENES=33
MEASURED='Armadillo-X2 (i.MX 8M Plus, GC7000UL), stands in for the Verdin iMX8MP'

die() { echo "x2-glmark2-pictures: $1" >&2; exit "${2:-2}"; }
say() { echo "x2-glmark2-pictures: $*"; }

# whole seconds, not 0, or exit 2
secs() { case $2 in '' | *[!0-9]* | 0) die "$1='$2': whole seconds, not 0" ;; esac; }
T_TOOL=${X2P_T_TOOL:-300}; secs X2P_T_TOOL "$T_TOOL"
T_BUILD=${X2P_T_BUILD:-1800}; secs X2P_T_BUILD "$T_BUILD"
T_SCENE=${X2P_T_SCENE:-2100}; secs X2P_T_SCENE "$T_SCENE"
T_DRY=${X2P_T_DRY:-60}; secs X2P_T_DRY "$T_DRY"
T_SHOT=${X2P_T_SHOT:-60}; secs X2P_T_SHOT "$T_SHOT"
T_DRAIN=${X2P_T_DRAIN:-30}; secs X2P_T_DRAIN "$T_DRAIN"
T_CHECK=${X2P_T_CHECK:-120}; secs X2P_T_CHECK "$T_CHECK"
T_HDMI=${X2P_T_HDMI:-30}; secs X2P_T_HDMI "$T_HDMI"
SSH=${X2P_SSH:-ssh}
LOCK_WAIT_X2=${X2P_LOCK_WAIT:-120}; secs X2P_LOCK_WAIT "$LOCK_WAIT_X2"
case ${X2_SHOT_WAIT:-15} in '' | *[!0-9]*) die "X2_SHOT_WAIT='${X2_SHOT_WAIT:-}': whole seconds" ;; esac

DRY=0 COMMIT=HEAD WALL_MIN=${X2_RUN_WALL:-80}
secs X2_RUN_WALL "$WALL_MIN"
while [ $# -gt 0 ]; do
    case $1 in
    --dry-run) DRY=1; shift ;;
    --wall-minutes)
        [ $# -ge 2 ] || die "--wall-minutes needs a number of minutes"
        secs --wall-minutes "$2"; WALL_MIN=$2; shift 2 ;;
    --commit) [ $# -ge 2 ] || die "--commit needs a revision"; COMMIT=$2; shift 2 ;;
    -h | --help) sed -n '5,180p' "$0"; exit 0 ;;
    -*) die "unknown option $1" ;;
    *) break ;;
    esac
done
[ $# -ge 1 ] || die "usage: x2-glmark2-pictures.sh [--dry-run] list | [--commit <rev>] build <out-dir> [SCENE...] | run <img-dir> <record-dir> [SCENE...]"
VERB=$1
shift
# X2P_WALL_S: the wall in seconds instead (the self-test's short walls)
WALL_S=$((WALL_MIN * 60))
if [ -n "${X2P_WALL_S:-}" ]; then secs X2P_WALL_S "$X2P_WALL_S"; WALL_S=$X2P_WALL_S; fi
WALL_END=$(( $(date +%s) + WALL_S ))
WALL_DESC="$WALL_MIN min"
[ -z "${X2P_WALL_S:-}" ] || WALL_DESC="$WALL_S s (X2P_WALL_S)"

# ---- the step log and the bounds ----------------------------------------------------
# fd 7: this script's stderr, where step lines go whatever a call redirects
exec 7>&2
STEPLOG='' STEP_BUF=''
declare -A STEP_T0=()
RUN_T0=$(date +%s)
# step NAME STATE [DETAIL]: one line
#   <UTC time> step=NAME start|ok|fail rc=<n> elapsed=<s>[ DETAIL]
# on stderr and appended to STEPLOG (kept in STEP_BUF until there is one; a dry
# run keeps none). STATE timeout is written "fail rc=124 ... timeout DETAIL";
# a fail takes its rc from STEP_RC (default 1); start has rc=- elapsed=0.
# elapsed counts from the step's start line (from the script's start for a
# step that has none: wall, interrupted, build).
step() {
    local line now st=$2 rc=0 d=${3:-} el
    now=$(date +%s)
    case $st in
    start) STEP_T0[$1]=$now; rc=- ;;
    ok) rc=0 ;;
    timeout) st=fail rc=124 d="timeout${d:+ $d}" ;;
    *) st=fail rc=${STEP_RC:-1} ;;
    esac
    el=$((now - ${STEP_T0[$1]:-$RUN_T0}))
    line="$(date -u -d "@$now" +%Y-%m-%dT%H:%M:%SZ) step=$1 $st rc=$rc elapsed=$el${d:+ $d}"
    echo "$line" >&7
    if [ -n "$STEPLOG" ]; then echo "$line" >> "$STEPLOG"; else STEP_BUF+=$line$'\n'; fi
}
# steplog_set FILE: the step log from now on, with the lines kept so far
steplog_set() {
    STEPLOG=$1
    [ "$DRY" = 1 ] && { STEPLOG=; return 0; }
    printf '%s' "$STEP_BUF" >> "$STEPLOG" || die "cannot write the step log"
    STEP_BUF=
}
# bound NAME SECS: T_LEFT = SECS cut to the wall's time left (WALL_CUT=1 when
# cut); with no time left the step is not started: "step NAME timeout" and
# "step wall timeout", exit 7
T_LEFT=0 WALL_CUT=0
bound() {
    local left=$((WALL_END - $(date +%s)))
    if [ "$left" -le 0 ]; then
        step "$1" timeout "not started: the wall limit of $WALL_DESC ran out"
        wall_out "$1"
    fi
    T_LEFT=$2 WALL_CUT=0
    if [ "$left" -lt "$2" ]; then T_LEFT=$left WALL_CUT=1; fi
}
# wall_out NAME: the wall limit ended the build or run at step NAME (exit 7)
wall_out() {
    step wall timeout "after $WALL_DESC, at step $1"
    die "the wall limit of $WALL_DESC ran out at step $1: stopped (the step log names every step)" 7
}
# A step runs in a session of its own (setsid): timeout(1) signals only its
# own process group, and a nested `timeout` inside the step (board.sh's ssh
# calls) makes another group that would outlive it, holding the step's output
# pipe and board_lock.sh's lock file. session_kill SID SIG: every process of
# the step's session; prints how many there were.
SETSID=(setsid --wait)
command -v setsid > /dev/null || SETSID=()
session_kill() {
    local n
    n=$(pgrep -s "$1" 2> /dev/null | grep -c .)
    [ "$n" = 0 ] || pkill "-$2" -s "$1" 2> /dev/null
    echo "$n"
}
# tmo NAME SECS CMD...: CMD under timeout(1) (TERM, KILL 20 s later), in a
# session of its own, bounded by the wall; its start and its end logged; on a
# timeout what is left of its session is killed. Returns CMD's status, 124 for
# a timeout. Redirections of the call apply to CMD only.
tmo() {
    local name=$1 rc=0
    bound "$name" "$2"
    shift 2
    step "$name" start "(<= ${T_LEFT} s)"
    # in the background and waited for, so that a signal to this script reaches
    # the step too (it is in a session of its own)
    local saved=$CUR_PIDS pid
    "${SETSID[@]}" timeout -k 20 "$T_LEFT" "$@" 7>&- &
    pid=$!
    CUR_PIDS="$pid${saved:+ $saved}"
    wait "$pid" || rc=$?
    CUR_PIDS=$saved
    case $rc in
    0) step "$name" ok ;;
    124 | 137)
        [ "${#SETSID[@]}" = 0 ] || session_kill "$pid" KILL > /dev/null
        step "$name" timeout "after $T_LEFT s"; rc=124 ;;
    *) STEP_RC=$rc step "$name" fail "rc $rc" ;;
    esac
    return $rc
}
# a signal (the caller's own timeout, ^C) ends the running step's session too
CUR_PIDS=
on_signal() {
    local p
    for p in $CUR_PIDS; do
        kill -TERM "$p" 2> /dev/null
        [ "${#SETSID[@]}" = 0 ] || session_kill "$p" TERM > /dev/null
    done
    STEP_RC=130 step interrupted fail "by a signal${CUR_PIDS:+, the running step stopped}"
    exit 130
}
trap on_signal INT TERM HUP
# timed_out NAME: a timeout of step NAME ends the build or run (exit 7 when the
# wall cut its bound, else 6)
timed_out() {
    [ "$WALL_CUT" = 1 ] && wall_out "$1"
    die "step $1 timed out: stopped (the step log names every step)" 6
}

# ---- the scenes -------------------------------------------------------------------
# rows: "<label>TAB<-b argument>TAB<info string>" per scene of the imx8mp column
rows() {
    awk -F' [|] ' '$1 == "imx8mp" {
        info = $2; n++
        s = tolower(info); gsub(/[^a-z0-9]+/, "-", s); sub(/^-+/, "", s); sub(/-+$/, "", s)
        s = substr(s, 1, 48)
        b = info; sub(/^\[/, "", b); sub(/\].*/, "", b)
        o = info; sub(/^\[[^]]*\] */, "", o)
        arg = (o == "<default>" || o == "") ? b : b ":" o
        printf "gm%02d-%s\t-b %s\t%s\n", n, s, arg, info
    }' "$PICTURES"
}
ROWS=$(rows) || die "cannot read $PICTURES"
[ "$(grep -c . <<< "$ROWS")" = "$NSCENES" ] ||
    die "$PICTURES: the imx8mp column has $(grep -c . <<< "$ROWS") scenes, not $NSCENES"

# select SCENE...: the selected rows (all when none), in the column's order
SEL_ROWS=
select_rows() {
    local s want=() l a i k
    if [ $# -eq 0 ]; then SEL_ROWS=$ROWS; return; fi
    for s in "$@"; do
        if [[ $s =~ ^[0-9]{1,2}$ ]] && [ "$((10#$s))" -ge 1 ] && [ "$((10#$s))" -le $NSCENES ]; then
            want+=("$(printf 'gm%02d' "$((10#$s))")")
        elif grep -q "^$s	" <<< "$ROWS" && [[ $s =~ ^gm[0-9]{2}-[a-z0-9-]+$ ]]; then
            want+=("${s:0:4}")
        else
            die "no scene '$s' (NN 1..$NSCENES or a label of 'list')"
        fi
    done
    SEL_ROWS=$(while IFS=$'\t' read -r l a i; do
        for k in "${want[@]}"; do [ "${l:0:4}" = "$k" ] && { printf '%s\t%s\t%s\n' "$l" "$a" "$i"; break; }; done
    done <<< "$ROWS")
}

# squote WORD...: the words, each quoted for a shell when it needs it
squote() {
    local w out=()
    for w in "$@"; do
        if [[ $w =~ ^[A-Za-z0-9_./=:,+@%-]+$ ]]; then out+=("$w"); else out+=("'${w//\'/\'\\\'\'}'"); fi
    done
    echo "${out[*]}"
}

# on_main SHA: SHA is an ancestor of MAIN_REF, or a refusal (exit 3)
on_main() {
    git -C "$REPO" rev-parse --verify -q "$MAIN_REF^{commit}" > /dev/null ||
        die "no $MAIN_REF in $REPO: cannot show that $1 is on it" 3
    git -C "$REPO" merge-base --is-ancestor "$1" "$MAIN_REF" 2> /dev/null ||
        die "refused: $1 is not an ancestor of $MAIN_REF (only images from a commit on main run on the board)" 3
}

# ---- list -------------------------------------------------------------------------
cmd_list() {
    [ $# -eq 0 ] || die "usage: x2-glmark2-pictures.sh list"
    local l a i
    while IFS=$'\t' read -r l a i; do echo "$l $i"; done <<< "$ROWS"
}

# ---- build ------------------------------------------------------------------------
# deps_fill: the build's variables that are unset, from deps-env.sh --present imx8mp
deps_fill() {
    local k v
    while IFS='=' read -r k v; do
        case $k in
        ZEPHYR_WS | ZEPHYR_WORKSPACE | GLMARK2_SRC | WEST_VENV | ZEPHYR_VENV | ZEPHYR_SDK_INSTALL_DIR)
            [ -n "${!k:-}" ] || export "$k=$v" ;;
        esac
    done < <(tmo deps-env "$T_TOOL" "$DEPS_ENV" --present imx8mp 2> /dev/null)
}

# west_words LABEL ARG: the west command of one scene, into WORDS
WORDS=()
west_words() {
    local a=${2//;/\\;}
    WORDS=(build -p always -b "$ZBOARD" -d "$OUT/build-$1" "$SRC/driver/samples/zephyr/glmark2" --
        "-DZEPHYR_MODULES=$MODS" "-DGLMARK2_SRC=${GLMARK2_SRC:-<GLMARK2_SRC>}"
        "-DCONFIG_GLMARK2_ARGS=\"$a\"")
}

cmd_build() {
    [ $# -ge 1 ] || die "usage: x2-glmark2-pictures.sh [--dry-run] [--commit <rev>] build <out-dir> [SCENE...]"
    OUT=$1
    shift
    select_rows "$@"
    [[ $OUT =~ [:\;[:space:]] ]] && die "out-dir '$OUT': no ':', ';' or blanks (cargo joins build paths into LD_LIBRARY_PATH)"
    local sha short l a i b want cfg got rc=0 tree='' venv ws r
    sha=$(git -C "$REPO" rev-parse --verify -q "$COMMIT^{commit}") || die "no commit $COMMIT in $REPO" 3
    on_main "$sha"
    short=${sha:0:8}
    if [ "$sha" = "$(git -C "$REPO" rev-parse HEAD)" ]; then
        git -C "$REPO" diff --quiet HEAD -- ||
            die "refused: tracked changes in $REPO; the images would not be the commit $short" 3
        SRC=$REPO
    else
        SRC='<out-dir>/tree-'$short
    fi
    [ "$DRY" = 1 ] || deps_fill
    ws=${ZEPHYR_WS:-${ZEPHYR_WORKSPACE:-}}
    if [ "$DRY" = 1 ]; then
        step build-plan ok "(dry run: nothing built; bounds: west ${T_BUILD} s a scene, wall $WALL_DESC)"
        MODS=$([ -n "$ws" ] && echo "<zephyr-modules.sh $ws>" || echo "<zephyr-modules>")
        [ "$SRC" = "$REPO" ] || { SRC=$OUT/tree-$short; echo "git -C $(squote "$REPO") worktree add --detach $(squote "$SRC") $short"; }
        while IFS=$'\t' read -r l a i; do
            west_words "$l" "$a"
            echo "west $(squote "${WORDS[@]}")   # in ${ws:-<ZEPHYR_WS>}; keep $OUT/$l/zephyr.bin(.sha256), rm -rf $OUT/build-$l"
        done <<< "$SEL_ROWS"
        return 0
    fi
    [ -n "$ws" ] && [ -d "$ws/zephyr" ] || die "set ZEPHYR_WS to the west workspace (it holds zephyr/)"
    [ -f "${GLMARK2_SRC:-}/src/default-benchmarks.h" ] || die "set GLMARK2_SRC to the glmark2 checkout"
    venv=${WEST_VENV:-${ZEPHYR_VENV:-}}
    [ -n "$venv" ] && [ -d "$venv/bin" ] && PATH=$venv/bin:$PATH
    command -v "$WEST" > /dev/null || die "$WEST not on PATH (set WEST_VENV or ZEPHYR_VENV)"
    export ZEPHYR_BASE=$ws/zephyr
    [ -n "${ZEPHYR_SDK_INSTALL_DIR:-}" ] && export ZEPHYR_SDK_INSTALL_DIR
    mkdir -p "$OUT" || die "cannot create $OUT"
    OUT=$(cd "$OUT" && pwd)
    [[ $OUT =~ [:\;[:space:]] ]] && die "out-dir '$OUT': no ':', ';' or blanks"
    if [ -e "$OUT/commit" ] && [ "$(head -n1 "$OUT/commit")" != "$sha" ]; then
        die "refused: $OUT holds images of $(head -c 8 "$OUT/commit"), not $short: use another out-dir" 3
    fi
    echo "$sha" > "$OUT/commit"
    steplog_set "$OUT/steps.log"
    MODS=$(tmo modules "$T_TOOL" "$MODULES_SH" "$ws" < /dev/null); r=$?
    [ "$r" = 7 ] && die "the wall limit of $WALL_DESC ran out before step modules: stopped" 7
    [ "$r" = 124 ] && timed_out modules
    [ "$r" = 0 ] || die "zephyr-modules.sh failed"
    if [ "$SRC" != "$REPO" ]; then
        tree=$OUT/tree-$short
        SRC=$tree
        if [ ! -e "$tree" ]; then
            tmo worktree-add "$T_TOOL" git -C "$REPO" worktree add --detach -q "$tree" "$sha" < /dev/null; r=$?
            [ "$r" = 124 ] && timed_out worktree-add
            [ "$r" = 0 ] || die "cannot check out $short"
        fi
    fi
    say "build $sha: $(grep -c . <<< "$SEL_ROWS") image(s) into $OUT"
    while IFS=$'\t' read -r l a i; do
        if [ -s "$OUT/$l/zephyr.bin" ] && [ -s "$OUT/$l/zephyr.bin.sha256" ] &&
            (cd "$OUT/$l" && sha256sum -c --status zephyr.bin.sha256); then
            echo "$l sha256=$(cut -d' ' -f1 "$OUT/$l/zephyr.bin.sha256") commit=$short (kept)"
            continue
        fi
        b=$OUT/build-$l
        rm -rf "${b:?}" "${OUT:?}/$l"
        west_words "$l" "$a"
        r=0
        (cd "$ws" && tmo "build-$l" "$T_BUILD" "$WEST" "${WORDS[@]}" > "$OUT/$l.log" 2>&1 < /dev/null) || r=$?
        if [ "$r" = 124 ] || [ "$r" = 7 ]; then
            # 7: the wall ran out before the step (the subshell logged it)
            echo "$l rc=timeout (see $OUT/$l.log)"; rm -rf "$b"
            [ -z "$tree" ] || timeout -k 10 60 git -C "$REPO" worktree remove --force "$tree" < /dev/null ||
                say "warning: worktree $tree not removed"
            [ "$r" = 7 ] && die "the wall limit of $WALL_DESC ran out before step build-$l: stopped" 7
            # the subshell's bound is not this shell's: was the wall what cut it?
            [ "$(date +%s)" -ge "$WALL_END" ] && wall_out "build-$l"
            die "step build-$l timed out: stopped (the step log names every step)" 6
        elif [ "$r" != 0 ]; then
            echo "$l rc=failed (see $OUT/$l.log)"; rm -rf "$b"; rc=4; continue
        fi
        want="CONFIG_GLMARK2_ARGS=\"$a\""
        cfg=$b/zephyr/.config
        got=$(grep -a '^CONFIG_GLMARK2_ARGS=' "$cfg" 2> /dev/null | tail -1)
        if [ ! -s "$b/zephyr/zephyr.bin" ]; then
            echo "$l rc=failed (no zephyr.bin; see $OUT/$l.log)"; rm -rf "$b"; rc=4; continue
        elif [ "$got" != "$want" ]; then
            echo "$l rc=failed (.config has '$got', not '$want')" | tee -a "$OUT/$l.log"; rm -rf "$b"; rc=4; continue
        elif ! grep -aqF "$MARKER" "$b/zephyr/zephyr.bin"; then
            echo "$l rc=refused (no watchdog marker '$MARKER')" | tee -a "$OUT/$l.log"; rm -rf "$b"; rc=4; continue
        fi
        mkdir -p "$OUT/$l"
        mv "$b/zephyr/zephyr.bin" "$OUT/$l/zephyr.bin"
        (cd "$OUT/$l" && sha256sum zephyr.bin > zephyr.bin.sha256)
        rm -rf "$b" "$OUT/$l.log"
        echo "$l sha256=$(cut -d' ' -f1 "$OUT/$l/zephyr.bin.sha256") commit=$short"
    done <<< "$SEL_ROWS"
    if [ -n "$tree" ]; then
        tmo worktree-remove "$T_TOOL" git -C "$REPO" worktree remove --force "$tree" < /dev/null || say "warning: worktree $tree not removed"
    fi
    STEP_RC=$rc step build "$([ "$rc" = 0 ] && echo ok || echo fail)"
    return $rc
}

# ---- run --------------------------------------------------------------------------
# scrub FILE...: this host's paths in place: <record>, <img-dir>, <repo>, ~
scrub() {
    local f
    for f in "$@"; do
        [ -f "$f" ] || continue
        REC_P=$REC IMG_P=$IMGD REPO_P=$REPO HOME_P=${HOME:-/nonexistent} perl -pi -e '
            s/\Q$ENV{REC_P}\E/<record>/g; s/\Q$ENV{IMG_P}\E/<img-dir>/g;
            s/\Q$ENV{REPO_P}\E/<repo>/g; s/\Q$ENV{HOME_P}\E/~/g' "$f"
    done
}

# new_run_dir LABEL-SHA8 BEFORE: the last run directory <record>/runs/*-LABEL-SHA8
# that is not one of the lines of BEFORE (the ones there before this run)
new_run_dir() {
    local d last=''
    for d in "$REC/runs/"*-"$1"; do
        [ -d "$d" ] || continue
        grep -qxF -- "$d" <<< "$2" || last=$d
    done
    echo "$last"
}

# shot_cmd NAME CMD...: the screenshot command under its bound (tmo)
shot_cmd() {
    local name=$1
    shift
    tmo "$name" "$T_SHOT" "$@" < /dev/null
}

# picture_line CONSOLE INFO: the scene's glmark2-picture line of a capture
# (console.txt "HH:MM:SS line" or console.raw), without the time and CRs
picture_line() {
    tr -d '\r' < "$1" | sed -E 's/^[0-9]{2}:[0-9]{2}:[0-9]{2} //' |
        grep -aF "glmark2-picture: $2: " | tail -1
}

# ---- the HDMI connector the record's screenshots come from -------------------------
# The board's command of the hdmi-check: every HDMI-A connector it has, one line
# each "NAME STATUS EDID-BYTES". The connector is found by glob, not by a fixed
# card number (the X2's HDMI is not always the same card). Its status says how
# the check ended: 0 when one of them is 'connected' with an edid of some
# bytes, 1 when the board has connectors but none of them is, 2 when it has no
# HDMI-A connector at all.
HDMI_PROBE='
n=0; ok=0
for c in /sys/class/drm/card*-HDMI-A-*; do
    [ -f "$c/status" ] || continue
    s=$(cat "$c/status" 2> /dev/null); s=${s:-unreadable}
    e=$(wc -c < "$c/edid" 2> /dev/null || echo 0)
    case $e in "" | *[!0-9]*) e=0 ;; esac
    printf "%s %s %s\n" "${c##*/}" "$s" "$e"
    n=$((n + 1))
    [ "$s" = connected ] && [ "$e" -gt 0 ] && ok=1
done
[ "$n" -gt 0 ] || exit 2
[ "$ok" = 1 ] || exit 1
'
# hdmi_check: step hdmi-check, before the first scene and its first screenshot.
# The KVM takes the record's pictures from the board's HDMI, and a connector
# that is not connected (an empty edid with it) means no picture can come for
# any of the scenes: the session would wait for a shot that never happens. So
# the run stops here, names the connectors and asks for a person.
hdmi_check() {
    local host=${X2P_SSH_HOST:-${BOARD_HOST:-}} out rc=0 name st ed desc='' found=0 good=0
    [ -n "$host" ] ||
        die "set BOARD_HOST (the board's Linux over ssh; X2P_SSH_HOST for another host): the hdmi-check reads the HDMI connector the KVM watches over it"
    out=$(tmo hdmi-check "$T_HDMI" "$SSH" -o BatchMode=yes -o ConnectTimeout=10 "$host" "$HDMI_PROBE" 2>&1) || rc=$?
    # 7: the wall ran out before the step, inside the command's subshell, which
    # has logged "step wall timeout" and said so already
    [ "$rc" = 7 ] && exit 7
    [ "$rc" = 124 ] && timed_out hdmi-check
    # what the board answered: one line per connector, and its own status (it
    # exits 0 only when one of them is connected with an edid). The lines are
    # read here too, so that an answer whose status and lines disagree cannot
    # start the session either.
    while read -r name st ed; do
        [[ $name =~ HDMI-A-[0-9-]+ ]] || continue
        found=$((found + 1))
        desc="${desc:+$desc, }$name $st, edid $ed B"
        if [ "$st" = connected ] && [ "$ed" -gt 0 ] 2> /dev/null; then good=1; fi
    done <<< "$out"
    if [ "$good" = 1 ] && [ "$rc" = 0 ]; then return 0; fi
    local why
    if [ "$found" = 0 ]; then
        case $rc in
        255) why="the board did not answer the hdmi-check (rc $rc${out:+, it said: $out})" ;;
        0 | 2) why="the board has no /sys/class/drm/card*-HDMI-A-* connector" ;;
        *) why="the hdmi-check failed on the board (rc $rc) and named no connector${out:+, it said: $out}" ;;
        esac
    else
        why="no HDMI connector of the board is connected with a non-empty edid: $desc"
    fi
    step run fail "(hdmi-check: $why)"
    die "$why. The pictures of this record come from the KVM on the board's HDMI, and no scene can be pictured while that is not so, so a person has to reconnect the KVM (and its cable) before the session starts. Stopped before the first scene, nothing was run" 2
}

cmd_run() {
    [ $# -ge 2 ] || die "usage: x2-glmark2-pictures.sh [--dry-run] run <img-dir> <record-dir> [SCENE...]"
    IMGD=$1
    local rdir=$2 sha l a i nn slug img isha8 manifest agg sha8 base stop=0 rc=0
    shift 2
    select_rows "$@"
    [ -d "$IMGD" ] || die "no image directory $IMGD"
    IMGD=$(cd "$IMGD" && pwd)
    sha=$(head -n1 "$IMGD/commit" 2> /dev/null)
    [[ $sha =~ ^[0-9a-f]{40}$ ]] || die "refused: $IMGD/commit holds no 40-hex commit (build the images with build)" 3
    git -C "$REPO" cat-file -e "$sha^{commit}" 2> /dev/null || die "refused: commit $sha is not in $REPO" 3
    on_main "$sha"
    # the selected images, each against its sha256
    while IFS=$'\t' read -r l a i; do
        [ -s "$IMGD/$l/zephyr.bin" ] || die "refused: no image $IMGD/$l/zephyr.bin" 3
        (cd "$IMGD/$l" && sha256sum -c --status zephyr.bin.sha256 2> /dev/null) ||
            die "refused: $IMGD/$l/zephyr.bin does not match its zephyr.bin.sha256" 3
    done <<< "$SEL_ROWS"
    # the manifest of every image in IMGD, in the column's order: the record's name
    manifest=$(while IFS=$'\t' read -r l a i; do
        [ -s "$IMGD/$l/zephyr.bin.sha256" ] && printf '%s  %s\n' "$(cut -d' ' -f1 "$IMGD/$l/zephyr.bin.sha256")" "$l"
    done <<< "$ROWS")
    agg=$(printf '%s\n' "$manifest" | sha256sum | cut -d' ' -f1)
    sha8=${agg:0:8}
    base=$(basename "$rdir")
    if [[ $base =~ ^[0-9]{8}-[0-9]{4}-eye-[0-9a-f]{8}$ ]]; then
        REC=$rdir
        [ "${base: -8}" = "$sha8" ] || die "refused: $rdir is the record of other images (sha8 ${base: -8}, these $sha8)" 3
    else
        REC=$rdir/$(date +%Y%m%d-%H%M)-eye-$sha8
    fi
    if [ "$DRY" = 1 ]; then
        echo "DRY record $REC   # not created: meta.txt (board=x2, board_measured=Armadillo-X2 ..., commit=${sha:0:8}..., image_sha256=$sha8...), images.sha256, console.txt, scenes.txt, photos/, runs/"
    else
        [ -n "${BOARD_UART:-}" ] || die "set BOARD_UART (the X2 console): its 'board: holding' line times the screenshot and its glmark2-picture lines are the record"
        if [ -e "$REC/meta.txt" ]; then
            grep -qx "commit=$sha" "$REC/meta.txt" && grep -qx "image_sha256=$agg" "$REC/meta.txt" ||
                die "refused: $REC/meta.txt names another commit or other images" 3
        else
            mkdir -p "$REC/photos" "$REC/runs" || die "cannot create $REC"
            printf '%s\n' "$manifest" > "$REC/images.sha256"
            {
                echo "board=x2"
                echo "board_measured=$MEASURED"
                echo "commit=$sha"
                echo "route=x2-kexec-dev, hold cue 'board: holding' on the console"
                printf '%s\n' "$manifest" | awk '{ print "image_sha256_" $2 "=" $1 }'
                echo "image_sha256=$agg"
            } > "$REC/meta.txt"
        fi
        mkdir -p "$REC/photos" "$REC/runs"
        REC=$(cd "$REC" && pwd)
        steplog_set "$REC/steps.log"
        say "record $REC"
    fi
    if [ "$DRY" = 1 ]; then
        say "hdmi-check skipped (a dry run reads no board)"
    else
        hdmi_check
    fi
    step run start "($(grep -c . <<< "$SEL_ROWS") scene(s), wall $WALL_DESC)"
    while IFS=$'\t' read -r l a i; do
        nn=${l:2:2}
        slug=${l:5}
        img=$IMGD/$l/zephyr.bin
        isha8=$(head -c 8 "$IMGD/$l/zephyr.bin.sha256")
        echo "== $nn $l ($i)"
        local -a envc=(env -u NETBOOT_NO_WATCHDOG -u SEL X2_STOP_CONTAINERS=1 BOARD_BOOT=kexec-dev LOCK_WAIT="$LOCK_WAIT_X2")
        if [ "$DRY" = 1 ]; then
            echo "X2_STOP_CONTAINERS=1 BOARD_BOOT=kexec-dev tools/board.sh --dry-run x2 run $img $REC/runs $l   # BOARD_HOST, BOARD_UART from the environment; LOCK_WAIT=$LOCK_WAIT_X2; <= $T_SCENE s"
            tmo "board-dry-$l" "$T_DRY" "${envc[@]}" "$BOARD_SH" --dry-run x2 run "$img" "$REC/runs" "$l" < /dev/null
            case $? in
            124) timed_out "board-dry-$l" ;;
            esac
            if [ -n "${X2_SHOT_CMD:-}" ]; then
                echo "on 'board: holding': $X2_SHOT_CMD $REC/photos/$nn-$slug.png"
            else
                echo "on 'board: holding': shot-now $nn $slug, then a wait of ${X2_SHOT_WAIT:-15} s"
            fi
            continue
        fi
        run_scene "$l" "$i" "$nn" "$slug" "$img" "$isha8"
        case $SCENE_RC in
        0 | 4) ;;
        timeout) stop=timeout ;;
        *) stop=$SCENE_RC ;;
        esac
        [ "$SCENE_PIC" = yes ] || rc=4
        [ "$stop" = 0 ] || break
    done <<< "$SEL_ROWS"
    if [ "$DRY" = 1 ]; then step run ok "(dry run)"; return 0; fi
    if [ "$stop" = timeout ]; then
        step run timeout "at step $SCENE_STEP"
        if [ "$SCENE_STEP" = "board-$SCENE_LABEL" ]; then
            say "step $SCENE_STEP timed out: stopped, no retry; the record check was not run. board.sh was stopped by the timeout: the board may need a person, and the UNDO lines in <record>/runs/$SCENE_LABEL.out restore any container X2_STOP_CONTAINERS stopped" >&2
        else
            say "step $SCENE_STEP timed out (the screenshot command): stopped after its scene, no retry; the record check was not run" >&2
        fi
        [ "$SCENE_WALL" = 1 ] && { step wall timeout "after $WALL_DESC, at step $SCENE_STEP"; return 7; }
        return 6
    fi
    if [ "$(date +%s)" -lt "$WALL_END" ]; then
        local chk
        chk=$(tmo record-check "$T_CHECK" python3 -I "$RECORD_CHECK" "$REC" < /dev/null)
        tail -1 <<< "$chk" | sed "s|$REC|<record>|"
    else
        step record-check timeout "not started: the wall limit of $WALL_DESC ran out"
    fi
    STEP_RC=$([ "$stop" = 0 ] && echo "$rc" || echo "$stop") step run "$([ "$stop" = 0 ] && [ "$rc" = 0 ] && echo ok || echo fail)" "(stop ${stop}, rc $rc)"
    case $stop in
    0) return $rc ;;
    3) say "a run was refused: stopped (nothing was retried)" >&2; return 3 ;;
    5 | 6) say "the board did not come back (rc $stop): stopped, no retry; it needs a person" >&2; return 5 ;;
    *) say "board.sh failed (rc $stop): stopped, no retry" >&2; return "$stop" ;;
    esac
}

# run_scene LABEL INFO NN SLUG IMAGE IMAGE-SHA8: one board.sh run, the capture
# watched for the hold; SCENE_RC (board.sh's status, or "timeout") and
# SCENE_PIC set; SCENE_STEP, SCENE_LABEL and SCENE_WALL name a timeout
SCENE_RC=0 SCENE_PIC=no SCENE_STEP='' SCENE_LABEL='' SCENE_WALL=0
run_scene() {
    local l=$1 info=$2 nn=$3 slug=$4 img=$5 isha8=$6
    local rcf=$REC/runs/.$l.rc pidf=$REC/runs/.$l.pid outf=$REC/runs/$l.out before rd='' cons hold=no shot=none photo line srs
    local tb end bpid='' r shot_wall=0
    before=$(ls -d "$REC/runs/"*-"$l-$isha8" 2> /dev/null)
    rm -f "$rcf" "$pidf"
    SCENE_STEP=board-$l SCENE_LABEL=$l SCENE_WALL=0
    bound "board-$l" "$T_SCENE"
    tb=$T_LEFT
    SCENE_WALL=$WALL_CUT
    # the watch below ends by this time even when board.sh's status never comes
    end=$(($(date +%s) + tb + 30))
    step "board-$l" start "(<= $tb s)"
    (
        # timeout(1): TERM to board.sh's process group at tb s, KILL 20 s
        # later; in a session of its own (setsid), so that every child of it
        # (the console capture, board.sh's own nested timeouts) is killed
        # with the session after it ends (drain)
        "${SETSID[@]}" timeout -k 20 "$tb" env -u NETBOOT_NO_WATCHDOG -u SEL X2_STOP_CONTAINERS=1 BOARD_BOOT=kexec-dev \
            LOCK_WAIT="$LOCK_WAIT_X2" "$BOARD_SH" x2 run "$img" "$REC/runs" "$l" < /dev/null 7>&- &
        echo $! > "$pidf"
        wait $!
        echo $? > "$rcf"
    ) 2>&1 | tee "$outf" &
    local pipe=$!
    CUR_PIDS=$pipe
    photo=$REC/photos/$nn-$slug.png
    while :; do
        if [ -z "$bpid" ] && [ -s "$pidf" ]; then bpid=$(cat "$pidf"); CUR_PIDS="$bpid $pipe"; fi
        if [ -z "$rd" ]; then
            rd=$(new_run_dir "$l-$isha8" "$before")
        fi
        if [ -n "$rd" ] && [ "$hold" = no ]; then
            for cons in "$rd/console.txt" "$rd/console.raw"; do
                if [ -f "$cons" ] && grep -aq "$HOLD_RE" "$cons"; then hold=yes; break; fi
            done
            if [ "$hold" = yes ]; then
                if [ -n "${X2_SHOT_CMD:-}" ]; then
                    # shellcheck disable=SC2086  # X2_SHOT_CMD is words
                    r=0; shot_cmd "shot-$nn" $X2_SHOT_CMD "$photo" || r=$?
                    if [ "$r" = 0 ] && [ -s "$photo" ]; then shot=ok; elif [ "$r" = 124 ]; then shot=timeout shot_wall=$WALL_CUT; else shot=failed; fi
                    say "shot $nn $slug: $shot"
                else
                    echo "shot-now $nn $slug"
                    step "shot-wait-$nn" start "(${X2_SHOT_WAIT:-15} s)"
                    sleep "${X2_SHOT_WAIT:-15}"
                    if [ -s "$photo" ]; then shot=manual; else shot=missing; fi
                    step "shot-wait-$nn" ok "($shot)"
                fi
            fi
        fi
        [ -s "$rcf" ] && break
        if [ "$(date +%s)" -ge "$end" ]; then
            # board.sh's status never came (its subshell is gone or stuck)
            [ -n "$bpid" ] && kill -TERM "$bpid" 2> /dev/null
            echo 124 > "$rcf"
            break
        fi
        sleep "$POLL"
    done
    SCENE_RC=$(cat "$rcf")
    # the output pipe: tee ends when the last writer closes it. A child of
    # board.sh that outlived it (a console capture, a nested timeout and its
    # ssh) would hold the pipe for ever: what is left of board.sh's session is
    # ended now, and tee is waited for at most T_DRAIN s
    step "drain-$l" start "(<= $T_DRAIN s)"
    local left=0
    if [ -n "$bpid" ] && [ "${#SETSID[@]}" != 0 ]; then left=$(session_kill "$bpid" TERM); fi
    r=0
    while kill -0 "$pipe" 2> /dev/null && [ "$r" -lt "$T_DRAIN" ]; do
        sleep 1
        r=$((r + 1))
    done
    if kill -0 "$pipe" 2> /dev/null; then
        [ -n "$bpid" ] && [ "${#SETSID[@]}" != 0 ] && session_kill "$bpid" KILL > /dev/null
        kill -TERM "$pipe" 2> /dev/null
        step "drain-$l" timeout "after $T_DRAIN s: board.sh's output was still held open; killed ($left process(es) of its session were left when it ended)"
    else
        step "drain-$l" ok "($left process(es) of board.sh's session were left when it ended, ended now)"
    fi
    wait "$pipe" 2> /dev/null
    CUR_PIDS=
    rm -f "$rcf" "$pidf"
    case $SCENE_RC in
    124 | 137)
        step "board-$l" timeout "after $tb s"
        SCENE_RC=timeout ;;
    0) step "board-$l" ok ;;
    *) STEP_RC=$SCENE_RC step "board-$l" fail "rc $SCENE_RC" ;;
    esac
    [ -n "$rd" ] || rd=$(new_run_dir "$l-$isha8" "$before")
    line=
    if [ -n "$rd" ]; then
        if [ "$hold" = no ]; then
            for cons in "$rd/console.txt" "$rd/console.raw"; do
                [ -f "$cons" ] && grep -aq "$HOLD_RE" "$cons" && hold=late
            done
        fi
        if [ -f "$rd/meta.txt" ] && ! { grep -qx 'board=x2' "$rd/meta.txt" && grep -q '^board_measured=Armadillo-X2' "$rd/meta.txt"; }; then
            say "warning: $l: the run's meta.txt lacks board=x2 / board_measured=Armadillo-X2" >&2
        fi
        for cons in "$rd/console.txt" "$rd/console.raw"; do
            [ -f "$cons" ] && line=$(picture_line "$cons" "$info") && [ -n "$line" ] && break
        done
    fi
    srs=$REC/console.txt
    touch "$srs"
    grep -vF "glmark2-picture: $info: " "$srs" > "$srs.new"
    [ -n "$line" ] && echo "$line" >> "$srs.new"
    mv "$srs.new" "$srs"
    SCENE_PIC=no
    [ -n "$line" ] && SCENE_PIC=yes
    echo "$nn $l rc=$SCENE_RC holding=$hold shot=$shot picture=$SCENE_PIC" | tee -a "$REC/scenes.txt"
    scrub "$outf"
    # a screenshot command that timed out stops the session after its scene
    if [ "$shot" = timeout ] && [ "$SCENE_RC" != timeout ]; then
        SCENE_RC=timeout SCENE_STEP=shot-$nn SCENE_WALL=$shot_wall
    fi
}

case $VERB in
list) cmd_list "$@" ;;
build) cmd_build "$@" ;;
run) cmd_run "$@" ;;
*) die "unknown verb '$VERB' (list, build, run)" ;;
esac
