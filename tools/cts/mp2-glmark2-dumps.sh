#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The STM32MP257F-DK's glmark2 scene pictures by eye: one frame-dump image per
# scene (CONFIG_GLMARK2_FRAME_DUMP=y, the scene alone in CONFIG_GLMARK2_ARGS;
# driver/docs/glmark2.md, "The frame dump"), run on the board with
# tools/board.sh stm32mp257f-dk (tools/board-stm32mp2.sh, uboot-sd) and decoded
# to a PNG with tools/cts/glmark2-fb.py. The port of tools/cts/pi5-glmark2-dumps.sh.
# The scenes are the 33 default scenes in the order of tools/cts/glmark2-pictures.txt
# (its host column lists them all; the DK's own reference pictures are its mp2
# column), numbered 1-33 and labelled gm01..gm33 as the pi5 script does.
#
#   tools/cts/mp2-glmark2-dumps.sh scenes
#   tools/cts/mp2-glmark2-dumps.sh [--dry-run] [--src DIR] build <img-dir> [SCENE...]
#   tools/cts/mp2-glmark2-dumps.sh [--dry-run] run <img-dir> <records-dir> [SCENE...]
#   tools/cts/mp2-glmark2-dumps.sh --self-test
#
# SCENE      a scene's number (1-33, as `scenes` lists them), a range (1-17), its
#            label (gm01-build, ...) or its glmark2 -b argument without the "-b "
#            (texture:texture-filter=mipmap); each must name one scene. All
#            scenes when none.
# scenes     "<label> <scene info string> -b <glmark2 argument>" per scene.
# build      one west build directory per scene, <img-dir>/<label>/, board
#            stm32mp257f_dk/stm32mp257fxx/a35 (gpu-vivante with vivante-st, from
#            the sample's boards/stm32mp257f_dk_stm32mp257fxx_a35.conf), from this
#            checkout as it is (build it from an origin/main commit): the glmark2
#            sample with -DYAKOGL_WERROR=ON, -DCONFIG_GLMARK2_SIZE="800x600" (the
#            Kconfig default, given all the same: the dump is the 800x600 window
#            of the other boards), -DCONFIG_GLMARK2_FRAME_DUMP=y and
#            -DCONFIG_GLMARK2_ARGS="-b <scene>" (the DK has a window: no
#            --off-screen). A directory that exists is refused, never reused.
#            Environment as tools/cts/common-images.sh: ZEPHYR_WS, GLMARK2_SRC,
#            WEST_VENV, ZEPHYR_SDK_INSTALL_DIR, RUSTUP_TOOLCHAIN.
# run        for each scene, `tools/board.sh stm32mp257f-dk run <img> <records-dir>
#            <label>` (a record <records-dir>/<YYYYMMDD-HHMM>-<label>-<sha8>/), then,
#            whatever the board's verdict, glmark2-fb.py --scene <the glmark2 scene
#            name> on <record>/console-live.txt (console.txt up to a "board: record"
#            replay line, if there is one). PNG: <record>/<label>.png. Each scene
#            gets one line with the two results apart, "<label>: picture: <ok |
#            damaged dump, rerun it | no dump>; board verdict: <word> (rc <n>)
#            (<record>)". The dump's console time counts in glmark2's own score,
#            which can round to 0, but the image's verdict does not depend on the
#            score (run_passes, driver/rust/src/board/glmark2_list.rs). A whole,
#            right picture can still stand beside a bad board verdict: the GPU
#            was reset in the run (a recovered hang: "glmark2: FAIL the GPU was
#            reset ..."); after the dump the image failed, met a fatal error or
#            reached its lifetime; the console has no end line (lost, or not
#            there within RUN_BOUND) or shows a PSCI reset that returned; or, by
#            the runner's exit code, the board did not come back (rc 5), the
#            one-shot was still set (rc 6, where the word can still be "done") or
#            a person is needed (rc 7).
#            Exit 1 when a picture or a verdict of any scene is bad
#            (a "<label>: bad: ..." line on stderr names which), and when a run
#            left no record or no console. A damaged dump has its rows listed:
#            rerun that scene, never patch pixels; its PNG is renamed
#            <label>.damaged.png.
#            Before the first scene, `tools/board.sh stm32mp257f-dk install` (a run
#            is refused without the U-Boot hook); after the last, `... uninstall`.
#            The script does neither.
#            What stops the run: the board runner's exit code 5 (the board did
#            not come back to Linux, or an environment write did not read back)
#            or 7 (a person is needed), with or without a record; the runner
#            says not to retry then (tools/board-stm32mp2.sh, "Exit codes"). The
#            scene's complete dump is still decoded and its result line printed,
#            no later scene is run, a "stopped: ...; not run: <labels>" line on
#            stderr names them, and the exit code is 1. Every other bad result
#            (a failed verdict, say, or a bad picture) goes on to the next
#            scene.
#            The console comes from the environment only:
#            BOARD_UART or BOARD_CONSOLE_LOG (see tools/board-stm32mp2.sh's header;
#            a file fed from the leased stm32mp257f-dk-console, which
#            tools/cts/imx8mp-glmark2-console-relay.py can do from the lease's
#            serial MCP server); the board's address is board.sh's. Hold the
#            stm32mp257f-dk and its console leases.
#            The HDMI picture, if it is to be compared: in an animated scene it is
#            two frames behind the dump (the dump is read before the scene's last
#            swap, and a swap shows the frame before the one it submits,
#            src/gl/egl.rs). It stands only while the dump runs, which may be a few
#            seconds, and the board resets soon after: ask for screenshots from the
#            dump's first second, and twice (a KVM reply may hold the frame of the
#            request before it).
#            RUN_BOUND (seconds from the reboot to the image's end line, which
#            board-stm32mp2.sh's default of 120 undercuts) is worked out, unless
#            RUN_BOUND is set: the console is the DK's usart2, current-speed 115200
#            in driver/boards/st/stm32mp257f_dk/stm32mp257f_dk_stm32mp257fxx_a35.dts
#            (read from the checkout; the script takes the number from there). At
#            8N1 a byte takes 10 bit times, so BAUD/10 bytes a second: 11520. The
#            rows are run-length coded where that is shorter (the sample's
#            src/gm_fb_row.h), so a dump of the 800x600 window takes from a few
#            seconds (flat backgrounds) to about a minute and a half, and longer
#            where few pixels repeat (terrain: about two and a half minutes); the
#            scene waits for it. The bound is for the worst case, no row shortened:
#            600 rows of 800 RGB pixels in base64, 1920000 bytes plus about 20 of
#            row number and crc16, taken as 1935000 bytes, 168 s at 11520 B/s. It
#            is that time plus a quarter (the UART is never saturated) plus the
#            120 s default, which holds the boot, the scene's set-up and 10 s, and
#            the end line: 330 s at 115200. It is under the image's lifetime
#            (CONFIG_YAKOGL_STM32MP2_LIFETIME_S=900 in the conf), which resets the
#            board whatever the run does. A slower console raises it, a faster one
#            lowers it.
# --src DIR  build: build the images from the checkout DIR (an origin/main
#            commit's worktree) instead of this one; the commit goes into
#            <img-dir>/<label>.commit.
# --dry-run  print what build or run would execute and run nothing.
#
# mp2-glmark2-dumps.sh --self-test: scene selection, ranges, the build and run
# command lines and the RUN_BOUND; tools/cts/mp2-glmark2-dumps-selftest.sh adds
# the run's decode and its two results, with a stand-in board.sh.
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/../.." && pwd)
PICTURES=${PICTURES:-$HERE/glmark2-pictures.txt}
die() { echo "mp2-glmark2-dumps: $*" >&2; exit 2; }

# scene_rows: "<NN>-<label>TAB<info string>TAB-b <argument>" per default scene
scene_rows() {
    awk -F' [|] ' '$1 == "host" {
        info = $2; n++
        b = info; sub(/^\[/, "", b); sub(/\].*/, "", b)
        o = info; sub(/^\[[^]]*\] */, "", o)
        arg = (o == "<default>" || o == "") ? b : b ":" o
        printf "%02d-gm%02d-%s\t%s\t-b %s\n", n, n, b, info, arg
    }' "$PICTURES"
}

cmd_scenes() {
    local l info arg
    scene_rows | while IFS=$'\t' read -r l info arg; do echo "${l#*-} $info $arg"; done
}

# selected SCENE...: "<label>TAB<-b argument>" per selected scene
selected() {
    local rows s hit l info arg num lo hi
    rows=$(scene_rows)
    [ -n "$rows" ] || die "no scenes in $PICTURES"
    if [ $# -eq 0 ]; then
        printf '%s\n' "$rows" | while IFS=$'\t' read -r l info arg; do printf '%s\t%s\n' "${l#*-}" "$arg"; done
        return 0
    fi
    for s in "$@"; do
        if [[ $s =~ ^([0-9]+)-([0-9]+)$ ]]; then
            lo=$((10#${BASH_REMATCH[1]})) hi=$((10#${BASH_REMATCH[2]}))
            [ "$lo" -le "$hi" ] || die "range '$s' runs backwards"
            hit=$(printf '%s\n' "$rows" | while IFS=$'\t' read -r l info arg; do
                num=$((10#${l%%-*}))
                if [ "$num" -ge "$lo" ] && [ "$num" -le "$hi" ]; then printf '%s\t%s\n' "${l#*-}" "$arg"; fi
            done)
            [ -n "$hit" ] || die "range '$s' names no scene (scenes lists them)"
            printf '%s\n' "$hit"
            continue
        fi
        num=
        [[ $s =~ ^[0-9]+$ ]] && num=$(printf %02d "$((10#$s))")
        hit=$(printf '%s\n' "$rows" | while IFS=$'\t' read -r l info arg; do
            if [ "${l%%-*}" = "$num" ] || [ "${l#*-}" = "$s" ] || [ "${arg#-b }" = "$s" ]; then printf '%s\t%s\n' "${l#*-}" "$arg"; fi
        done)
        [ -n "$hit" ] || die "no scene '$s' (scenes lists them)"
        [ "$(printf '%s\n' "$hit" | wc -l)" = 1 ] || die "'$s' names several scenes (scenes lists them)"
        printf '%s\n' "$hit"
    done
}

# build_args LABEL ARG OUT: the west command's words, one per line. ARG's `;`
# go in escaped as `\;`: CMake reads a `;` in a -D value as a list separator
# and drops it (docs/notes/pi4-glmark2-pictures-by-eye.md, effect2d scenes).
build_args() {
    local esc=${2//;/\\;}
    printf '%s\n' build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 -d "$3/$1" "$SRC/driver/samples/zephyr/glmark2" -- \
        "-DZEPHYR_MODULES=${MODS:-<zephyr-modules>}" "-DYAKOGL_DIR=$SRC" \
        "-DGLMARK2_SRC=${GLMARK2_SRC:-<GLMARK2_SRC>}" -DYAKOGL_WERROR=ON \
        '-DCONFIG_GLMARK2_SIZE="800x600"' -DCONFIG_GLMARK2_FRAME_DUMP=y "-DCONFIG_GLMARK2_ARGS=\"$esc\""
}

build_env() {
    : "${ZEPHYR_WS:?set ZEPHYR_WS to the west workspace (it holds zephyr/)}"
    [ -d "$ZEPHYR_WS/zephyr" ] || die "$ZEPHYR_WS/zephyr does not exist"
    [ -n "${WEST_VENV:-}" ] && PATH=$WEST_VENV/bin:$PATH
    command -v west > /dev/null || die "west not on PATH (set WEST_VENV)"
    [ -f "${GLMARK2_SRC:-}/src/default-benchmarks.h" ] || die "set GLMARK2_SRC to the glmark2 checkout"
    export ZEPHYR_BASE=$ZEPHYR_WS/zephyr
    MODS=$("$HERE/zephyr-modules.sh" "$ZEPHYR_WS") || die "zephyr-modules.sh failed"
    echo "mp2-glmark2-dumps: build $(git -C "$SRC" rev-parse HEAD) ($(git -C "$SRC" status --porcelain | wc -l) changed paths)"
}

build_one() {
    local out=$1 l=$2 arg=$3 words
    mapfile -t words < <(build_args "$l" "$arg" "$out")
    if (cd "$ZEPHYR_WS" && west "${words[@]}") > "$out/$l.log" 2>&1 < /dev/null &&
        [ -s "$out/$l/zephyr/zephyr.bin" ]; then
        git -C "$SRC" rev-parse HEAD > "$out/$l.commit"
        echo "$l rc=0 sha256=$(sha256sum "$out/$l/zephyr/zephyr.bin" | cut -d' ' -f1) args=$arg"
    else
        echo "$l rc=failed (see $out/$l.log)"; return 1
    fi
}

cmd_build() {
    [ $# -ge 1 ] || die "usage: $0 [--dry-run] build <img-dir> [SCENE...]"
    local out=$1 sel rc=0 l arg
    shift
    sel=$(selected "$@") || exit 2
    if [ "$DRY" = 1 ]; then
        while IFS=$'\t' read -r l arg; do
            [ -e "$out/$l" ] && echo "$l: $out/$l exists, a real run refuses it"
            echo "west $(build_args "$l" "$arg" "$out" | paste -sd' ' -)"
        done <<< "$sel"
        return 0
    fi
    build_env
    mkdir -p "$out" || die "cannot create $out"
    out=$(cd "$out" && pwd)
    while IFS=$'\t' read -r l arg; do
        if [ -e "$out/$l" ]; then echo "$l: $out/$l exists, not reused" >&2; rc=1; continue; fi
        build_one "$out" "$l" "$arg" || rc=1
    done <<< "$sel"
    return $rc
}

# run_bound: RUN_BOUND for one scene's dump (see the header); RUN_BOUND if set
DUMP_BYTES=1935000 BASE_BOUND=120
board_baud() {
    sed -n 's/^[[:space:]]*current-speed = <\([0-9]*\)>;.*/\1/p' \
        "$SRC/driver/boards/st/stm32mp257f_dk/stm32mp257f_dk_stm32mp257fxx_a35.dts" | head -1
}
run_bound() {
    local baud dump
    if [ -n "${RUN_BOUND:-}" ]; then echo "$RUN_BOUND"; return 0; fi
    baud=$(board_baud)
    [ -n "$baud" ] && [ "$baud" -gt 0 ] || die "no console baud in the board's dts"
    dump=$(((DUMP_BYTES * 10 + baud - 1) / baud))
    echo $((dump + dump / 4 + BASE_BOUND))
}

# live_part CONSOLE: up to the first "board: record" replay line, if any
live_part() { awk '/board: record/ { exit } { print }' "$1"; }

# scene_name ARG: the glmark2 scene of a "-b <scene>[:<options>]" argument
scene_name() {
    local s=${1#-b }
    echo "${s%%:*}"
}

# decode_live RECORD LABEL ARG: RECORD/console-live.txt, then RECORD/LABEL.png;
# a PNG of a refused dump is renamed LABEL.damaged.png
decode_live() {
    local r=$1 l=$2 rc
    live_part "$r/console.txt" > "$r/console-live.txt"
    python3 "$HERE/glmark2-fb.py" "$r/console-live.txt" "$r/$l.png" --scene "$(scene_name "$3")"
    rc=$?
    if [ $rc -ne 0 ] && [ -e "$r/$l.png" ]; then mv -f "$r/$l.png" "$r/$l.damaged.png"; fi
    return $rc
}

# run_one IMAGE RECORDS LABEL ARG: one board run and its picture, the two results
# reported apart; 1 when either is bad; STOP gets the reason when no further
# scene may run
run_one() {
    local img=$1 rec=$2 l=$3 arg=$4 before r brc=0 prc word picture bad=
    # only a record this run made: a refused run leaves none, and an older one
    # of the same scene is not its picture
    before=$(ls -d "$rec"/*-"$l"-* 2> /dev/null)
    RUN_BOUND=$(run_bound) "$REPO/tools/board.sh" stm32mp257f-dk run "$img" "$rec" "$l" < /dev/null || brc=$?
    case $brc in
    5) STOP="$l: board rc 5, the board did not come back or an environment write did not read back" ;;
    7) STOP="$l: board rc 7, a person is needed" ;;
    esac
    r=$(ls -d "$rec"/*-"$l"-* 2> /dev/null | grep -vxF -e "${before:-/}" | tail -1)
    [ -n "$r" ] || { echo "$l: bad: the board run failed (rc $brc) and left no record" >&2; return 1; }
    [ -s "$r/console.txt" ] || { echo "$l: bad: no console.txt in the record (board rc $brc) ($r)" >&2; return 1; }
    decode_live "$r" "$l" "$arg"
    prc=$?
    case $prc in
    0) picture=ok ;;
    2) picture="no dump" bad=picture ;;
    *) picture="damaged dump, rerun it" bad=picture ;;
    esac
    word=$(sed -n 's/^verdict: .* verdict=\([^ ]*\) .*/\1/p' "$r/INDEX.txt" 2> /dev/null | head -1)
    [ "$brc" = 0 ] || bad="${bad:+$bad and }board verdict"
    echo "$l: picture: $picture; board verdict: ${word:-unknown} (rc $brc) ($r)"
    [ -z "$bad" ] || { echo "$l: bad: $bad" >&2; return 1; }
}

cmd_run() {
    [ $# -ge 2 ] || die "usage: $0 [--dry-run] run <img-dir> <records-dir> [SCENE...]"
    local img=$1 rec=$2 sel rc=0 l arg STOP= left=
    shift 2
    sel=$(selected "$@") || exit 2
    if [ "$DRY" != 1 ] && [ -z "${BOARD_UART:-}" ] && [ -z "${BOARD_CONSOLE_LOG:-}" ]; then
        die "set BOARD_UART or BOARD_CONSOLE_LOG (the leased stm32mp257f-dk-console)"
    fi
    while IFS=$'\t' read -r l arg; do
        if [ "$DRY" = 1 ]; then
            echo "RUN_BOUND=$(run_bound) tools/board.sh stm32mp257f-dk run $img/$l/zephyr/zephyr.bin $rec $l"
            echo "awk '/board: record/ { exit } { print }' $rec/<record of $l>/console.txt > $rec/<record of $l>/console-live.txt"
            echo "tools/cts/glmark2-fb.py $rec/<record of $l>/console-live.txt $rec/<record of $l>/$l.png --scene $(scene_name "$arg")"
            continue
        fi
        if [ -n "$STOP" ]; then left="$left $l"; continue; fi
        [ -s "$img/$l/zephyr/zephyr.bin" ] || { echo "$l: no image $img/$l/zephyr/zephyr.bin" >&2; rc=1; continue; }
        run_one "$img/$l/zephyr/zephyr.bin" "$rec" "$l" "$arg" || rc=1
    done <<< "$sel"
    [ -z "$STOP" ] || echo "mp2-glmark2-dumps: stopped: $STOP; not run:${left:- none}" >&2
    return $rc
}

self_test() {
    local out all n
    n=$(scene_rows | wc -l)
    all=$(cmd_scenes)
    [ "$n" -gt 0 ] || { echo "self-test: no scenes" >&2; return 1; }
    grep -q ' -b terrain$' <<< "$all" || { echo "self-test: terrain's argument missing" >&2; return 1; }
    (selected build > /dev/null 2>&1) && { echo "self-test: bare scene name accepted" >&2; return 1; }
    (selected nosuch:scene > /dev/null 2>&1) && { echo "self-test: unknown SCENE accepted" >&2; return 1; }
    (selected 3-1 > /dev/null 2>&1) && { echo "self-test: backwards range accepted" >&2; return 1; }
    [ "$(selected 1-3 | wc -l)" = 3 ] || { echo "self-test: range 1-3" >&2; return 1; }
    [ "$(selected 2 gm05-texture | wc -l)" = 2 ] || { echo "self-test: SCENE list" >&2; return 1; }
    out=$(DRY=0 SRC=$REPO build_args gm05-texture "-b texture:texture-filter=mipmap" /out | paste -sd' ' -)
    case $out in
    *"-b stm32mp257f_dk/stm32mp257fxx/a35 "*'-DCONFIG_GLMARK2_SIZE="800x600"'*"-DCONFIG_GLMARK2_FRAME_DUMP=y"*'-DCONFIG_GLMARK2_ARGS="-b texture:texture-filter=mipmap"'*) ;;
    *) echo "self-test: build line: $out" >&2; return 1 ;;
    esac
    out=$(selected 13 | cut -f2)
    out=$(SRC=$REPO build_args gm13-x "$out" /out | paste -sd' ' -)
    grep -qF '\;' <<< "$out" || { echo "self-test: effect2d ; not escaped: $out" >&2; return 1; }
    out=$(DRY=1 cmd_run /img /rec 1)
    grep -q '^RUN_BOUND=[0-9]* tools/board.sh stm32mp257f-dk run /img/gm01-build/zephyr/zephyr.bin /rec gm01-build$' <<< "$out" ||
        { echo "self-test: run line: $out" >&2; return 1; }
    python3 "$HERE/glmark2-fb.py" --self-test > /dev/null || return 1
    echo "mp2-glmark2-dumps self-test: ok"
}

DRY=0 SRC=$REPO
while [ $# -gt 0 ]; do
    case "$1" in
    --dry-run) DRY=1; shift ;;
    --src) [ -d "${2:-}/driver/samples/zephyr/glmark2" ] || die "--src: '${2:-}' is not a yakogl checkout"
        SRC=$(cd "$2" && pwd); shift 2 ;;
    --self-test) self_test; exit $? ;;
    *) break ;;
    esac
done
[ $# -ge 1 ] || die "usage: $0 scenes | [--dry-run] [--src DIR] build|run ... | --self-test"
verb=$1
shift
case "$verb" in
scenes) cmd_scenes ;;
build) cmd_build "$@" ;;
run) cmd_run "$@" ;;
*) die "unknown command '$verb'" ;;
esac
