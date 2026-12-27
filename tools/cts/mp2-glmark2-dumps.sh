#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The STM32MP257F-DK's glmark2 scene pictures by eye, without a camera: one
# frame-dump image per scene (CONFIG_GLMARK2_FRAME_DUMP=y, the scene alone in
# CONFIG_GLMARK2_ARGS; driver/docs/glmark2.md, "The frame dump"), run on the
# board with tools/board.sh stm32mp257f-dk (its default backend uboot-sd,
# tools/board-stm32mp2.sh) and decoded to a PNG with tools/cts/glmark2-fb.py.
# The port of tools/cts/pi5-glmark2-dumps.sh. The scenes are the default scenes
# in the order of tools/cts/glmark2-pictures.txt (33; its host column lists
# them, the DK has no column of its own yet: PICTURES_COLUMN names another).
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
#            boards/stm32mp257f_dk_stm32mp257fxx_a35.conf), from this checkout
#            as it is (build it from an origin/main commit): the glmark2 sample
#            with -DYAKOGL_WERROR=ON, -DCONFIG_GLMARK2_SIZE="800x600" (the
#            board conf's 1920x1080 is the display-bound default; 800x600 is
#            the size of the stage-5 criterion and of the other boards'
#            pictures), -DCONFIG_GLMARK2_FRAME_DUMP=y and
#            -DCONFIG_GLMARK2_ARGS="-b <scene>" (the DK has a window: no
#            --off-screen). A directory that exists is refused, never reused.
#            Environment as tools/cts/common-images.sh: ZEPHYR_WS, GLMARK2_SRC,
#            WEST_VENV, ZEPHYR_SDK_INSTALL_DIR, RUSTUP_TOOLCHAIN.
# run        for each scene, `tools/board.sh stm32mp257f-dk run <img> <records-dir>
#            <label>` (a record <records-dir>/<YYYYMMDD-HHMM>-<label>-<sha8>/),
#            then glmark2-fb.py --scene <the glmark2 scene name> on
#            <record>/console-live.txt (console.txt up to a "board: record"
#            replay line, if there is one). PNG: <record>/<label>.png. Exit 1
#            when a dump is damaged (rows listed): rerun that scene, never
#            patch pixels; a PNG of a damaged dump is renamed
#            <label>.damaged.png. The console comes from the environment only:
#            BOARD_UART (host:port, a serial device, or file:<console file> of
#            the leased stm32mp257f-dk-console, see tools/board-stm32mp2.sh's
#            header, "The console file") or BOARD_CONSOLE_LOG; the board's
#            address is board.sh's own environment. Hold the stm32mp257f-dk,
#            -console and -reset leases.
#            RUN_BOUND (seconds from the reboot to the image's end line,
#            tools/board-stm32mp2.sh; its default 120 is far too short) is
#            worked out, not widened blindly: the console is 115200 baud 8N1
#            (the runner's stty; the image sets no other speed), so 11520
#            bytes/s. One dump is H rows of 4*ceil(W*3/3) base64 characters
#            plus the row prefix (about 24 characters: "glmark2-fb: <row>
#            <crc16> "), plus the end lines: for 800x600, (3200+24)*600 = 1.93
#            MB, 168 s on the wire. RUN_BOUND = that +25 % (the console is
#            polled and the scene's own lines share the wire) + 120 s for
#            U-Boot's load, Zephyr's boot, the scene's set-up and its 10 s of
#            frames = 330 s (the script computes it from the size). That is
#            inside the image's lifetime of 900 s (the conf's
#            CONFIG_YAKOGL_STM32MP2_LIFETIME_S; RUN_BOUND counts from the
#            reboot, so it must stay below it). RUN_BOUND in the environment
#            wins; a dump cut short by it is damaged, not a pass.
# --src DIR  build: build the images from the checkout DIR (an origin/main
#            commit's worktree) instead of this one; the commit goes into
#            <img-dir>/<label>.commit.
# --dry-run  print what build or run would execute and run nothing.
#
# mp2-glmark2-dumps.sh --self-test: scene selection, ranges, the build and run
# command lines, RUN_BOUND and the decode (tools/cts/mp2-glmark2-dumps-selftest.sh
# runs it).
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/../.." && pwd)
PICTURES=${PICTURES:-$HERE/glmark2-pictures.txt}
COLUMN=${PICTURES_COLUMN:-host}
SIZE=800x600
BAUD=115200
die() { echo "mp2-glmark2-dumps: $*" >&2; exit 2; }

# scene_rows: "<NN>-<label>TAB<info string>TAB-b <argument>" per scene
scene_rows() {
    awk -F' [|] ' -v col="$COLUMN" '$1 == col {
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
    [ -n "$rows" ] || die "no scenes in the $COLUMN column of $PICTURES"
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
        "-DCONFIG_GLMARK2_SIZE=\"$SIZE\"" -DCONFIG_GLMARK2_FRAME_DUMP=y "-DCONFIG_GLMARK2_ARGS=\"$esc\""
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

# run_bound: RUN_BOUND in seconds (see the header): the wire time of one dump at
# BAUD (10 bits a byte) +25 %, + 120 s of boot and set-up; RUN_BOUND wins
run_bound() {
    local w=${SIZE%x*} h=${SIZE#*x} bytes secs
    if [ -n "${RUN_BOUND:-}" ]; then echo "$RUN_BOUND"; return; fi
    bytes=$(( (4 * w + 24) * h + 400 ))
    secs=$(( (bytes * 10 + BAUD - 1) / BAUD ))
    echo $(( secs + secs / 4 + 120 ))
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

cmd_run() {
    [ $# -ge 2 ] || die "usage: $0 [--dry-run] run <img-dir> <records-dir> [SCENE...]"
    local img=$1 rec=$2 sel rc=0 l arg r
    shift 2
    sel=$(selected "$@") || exit 2
    if [ "$DRY" != 1 ] && [ -z "${BOARD_UART:-}" ] && [ -z "${BOARD_CONSOLE_LOG:-}" ]; then
        die "set BOARD_UART (or file:<console file> of the leased stm32mp257f-dk-console) or BOARD_CONSOLE_LOG"
    fi
    while IFS=$'\t' read -r l arg; do
        if [ "$DRY" = 1 ]; then
            echo "RUN_BOUND=$(run_bound) tools/board.sh stm32mp257f-dk run $img/$l/zephyr/zephyr.bin $rec $l"
            echo "awk '/board: record/ { exit } { print }' $rec/<record of $l>/console.txt > $rec/<record of $l>/console-live.txt"
            echo "tools/cts/glmark2-fb.py $rec/<record of $l>/console-live.txt $rec/<record of $l>/$l.png --scene $(scene_name "$arg")"
            continue
        fi
        [ -s "$img/$l/zephyr/zephyr.bin" ] || { echo "$l: no image $img/$l/zephyr/zephyr.bin" >&2; rc=1; continue; }
        RUN_BOUND=$(run_bound) "$REPO/tools/board.sh" stm32mp257f-dk run "$img/$l/zephyr/zephyr.bin" "$rec" "$l" < /dev/null || { echo "$l: board run failed" >&2; rc=1; continue; }
        r=$(ls -d "$rec"/*-"$l"-* 2> /dev/null | tail -1)
        [ -s "$r/console.txt" ] || { echo "$l: no console.txt in the record" >&2; rc=1; continue; }
        decode_live "$r" "$l" "$arg" || { echo "$l: damaged or missing dump, rerun it ($r)" >&2; rc=1; }
    done <<< "$sel"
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
    out=$(RUN_BOUND= run_bound)
    { [ "$out" -gt 168 ] && [ "$out" -lt 900 ]; } || { echo "self-test: RUN_BOUND $out outside the dump's wire time and the lifetime" >&2; return 1; }
    [ "$(RUN_BOUND=77 run_bound)" = 77 ] || { echo "self-test: RUN_BOUND override" >&2; return 1; }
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
