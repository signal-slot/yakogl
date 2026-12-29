#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The OK3572-C's glmark2 scene pictures by eye (issue #27010): one frame-dump
# image per scene (CONFIG_GLMARK2_FRAME_DUMP=y, the scene alone in
# CONFIG_GLMARK2_ARGS; driver/docs/glmark2.md, "The frame dump"). The board's
# Zephyr image brings no display up (board_ok3572_c.c: 'screen none'), so the
# picture is the dump the image prints on the console, decoded to a PNG with
# tools/cts/glmark2-fb.py. The images run several to a Linux session, chained
# at U-Boot's prompt (tools/board.sh ok3572-c chain; docs/notes/
# ok3572-c-uboot-route.md, "Many rows in one Linux session: the chain"), as
# tools/cts/ok3572-deqp-images.sh --run --chain does for dEQP. The scenes are
# the default ones of the sample (33, glmark2's default-benchmarks.h); their
# list is the scene column of tools/cts/glmark2-pictures.txt (host), the same
# for every board.
#
#   tools/cts/ok3572-glmark2-dumps.sh scenes
#   tools/cts/ok3572-glmark2-dumps.sh [OPTIONS] --build <img-dir>
#   tools/cts/ok3572-glmark2-dumps.sh [OPTIONS] --run <img-dir> <logdir>
#   tools/cts/ok3572-glmark2-dumps.sh [OPTIONS] --png <logdir> <png-dir>
#
# OPTIONS
#   --dry-run       print the plan (every west build line, every chain with its
#                   images and labels, every decode) and build nothing, touch no
#                   board, need no toolchain
#   --scenes SEL    comma-separated scenes, each a number (1-33, as `scenes`
#                   lists them), a range (1-17), a label (gm01-build) or a
#                   glmark2 -b argument without "-b " (texture:texture-filter=
#                   mipmap); each must name one scene. All scenes by default.
#   --old-walks     the old walks' image: -DEXTRA_CONF_FILE=<this checkout>/
#                   driver/samples/zephyr/deqp/old-walks.conf
#                   (CONFIG_YAKOGL_MALI_SHADER_NIR=n, the old walks alone; the
#                   fragment of this checkout, so a --src of any commit takes
#                   it); name its slice ...-oldwalks. Without it the image
#                   takes the shader NIR path, the default of every Mali build
#                   (zephyr/Kconfig); --build checks each image's .config says
#                   which (a --src from before the path became the default
#                   builds the old walks: name --snir or --old-walks for it).
#   --snir          the shader NIR image by name:
#                   -DCONFIG_YAKOGL_MALI_SHADER_NIR=y, the default's image, and
#                   a --src from before the path became the default gets it
#                   too; kept so the command lines of that time still work.
#                   Its slice is named as the default's (no suffix).
#   --batch N       --run: rows per chain (default 8). board.sh refuses (rc 2,
#                   nothing written) a chain whose images and one more copy of
#                   the largest do not fit /userdata's free space: use a
#                   smaller N.
#   --src DIR       --build: build from the checkout DIR (an origin/main
#                   commit's worktree) instead of this one; the commit goes
#                   into <img-dir>/<label>.commit.
#
# --build    one west build directory per scene, <img-dir>/<label>/, board
#            ok3572_c (boards/ok3572_c.conf), -DYAKOGL_WERROR=ON,
#            -DCONFIG_GLMARK2_FRAME_DUMP=y and -DCONFIG_GLMARK2_ARGS="-b <scene>".
#            A directory that exists is refused, never reused. Environment as
#            tools/cts/common-images.sh: ZEPHYR_WS, GLMARK2_SRC, WEST_VENV,
#            ZEPHYR_SDK_INSTALL_DIR, RUSTUP_TOOLCHAIN. Build from one origin/main
#            commit.
# --run      the scenes in order, <batch> at a time: `tools/board.sh ok3572-c
#            chain <logdir> <img-dir>/<label>/zephyr/zephyr.bin <label>...`. A
#            scene without an image is skipped and named (exit 1). The console
#            comes from the environment only: BOARD_UART (board.sh's header);
#            hold the ok3572-c and ok3572-c-console leases. A batch that
#            fails stops the run (exit 1): the scenes with a run directory
#            are kept, rerun the others with --scenes. Nothing is written on
#            the board but what the chain writes, and that only under
#            /userdata (the owner's board limits of 2026-12-12,
#            docs/notes/ok3572-c-standalone-boot.md).
# --png      for each scene with a run directory <logdir>/<YYYYMMDD-HHMM>-
#            <label>-<sha8>/ (the newest), glmark2-fb.py over its console.txt
#            to <png-dir>/<label>.png (a scene's own name in the file). Exit 1
#            when a dump is damaged or missing (a damaged picture is renamed
#            <label>.damaged.png): rerun that scene, never patch pixels.
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/../.." && pwd)
PICTURES=${PICTURES:-$HERE/glmark2-pictures.txt}
OLD_WALKS_CONF=driver/samples/zephyr/deqp/old-walks.conf
die() { echo "ok3572-glmark2-dumps: $*" >&2; exit 2; }

# scene_rows: "<NN>-<label>TAB<info string>TAB-b <argument>" per scene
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

# one_scene S ROWS: "<label>TAB<-b argument>" of the one scene S names
one_scene() {
    local s=$1 rows=$2 num= hit lo hi l info arg
    if [[ $s =~ ^([0-9]+)-([0-9]+)$ ]]; then
        lo=$((10#${BASH_REMATCH[1]})) hi=$((10#${BASH_REMATCH[2]}))
        [ "$lo" -le "$hi" ] || die "range '$s' runs backwards"
        hit=$(printf '%s\n' "$rows" | while IFS=$'\t' read -r l info arg; do
            num=$((10#${l%%-*}))
            if [ "$num" -ge "$lo" ] && [ "$num" -le "$hi" ]; then printf '%s\t%s\n' "${l#*-}" "$arg"; fi
        done)
        [ -n "$hit" ] || die "range '$s' names no scene (scenes lists them)"
        printf '%s\n' "$hit"
        return 0
    fi
    [[ $s =~ ^[0-9]+$ ]] && num=$(printf %02d "$((10#$s))")
    hit=$(printf '%s\n' "$rows" | while IFS=$'\t' read -r l info arg; do
        if [ "${l%%-*}" = "$num" ] || [ "${l#*-}" = "$s" ] || [ "${arg#-b }" = "$s" ]; then printf '%s\t%s\n' "${l#*-}" "$arg"; fi
    done)
    [ -n "$hit" ] || die "no scene '$s' (scenes lists them)"
    [ "$(printf '%s\n' "$hit" | wc -l)" = 1 ] || die "'$s' names several scenes (scenes lists them)"
    printf '%s\n' "$hit"
}

# selected SEL: "<label>TAB<-b argument>" per selected scene, in the order named
# (all scenes, in table order, for an empty SEL); a scene named twice is refused
selected() {
    local rows s out seen=$'\n' line l
    rows=$(scene_rows)
    [ -n "$rows" ] || die "no scenes in $PICTURES"
    if [ -z "$1" ]; then
        printf '%s\n' "$rows" | while IFS=$'\t' read -r l _ arg; do printf '%s\t%s\n' "${l#*-}" "$arg"; done
        return 0
    fi
    case "$1" in ,* | *, | *,,*) die "--scenes: an empty scene in '$1'" ;; esac
    local IFS=,
    for s in $1; do
        [ -n "$s" ] || die "--scenes: an empty scene in '$1'"
        out=$(one_scene "$s" "$rows") || exit 2
        while IFS= read -r line; do
            case "$seen" in *$'\n'"${line%%$'\t'*}"$'\n'*) die "scene ${line%%$'\t'*} named twice" ;; esac
            seen+="${line%%$'\t'*}"$'\n'
            printf '%s\n' "$line"
        done <<< "$out"
    done
}

# build_args LABEL ARG OUT: the west command's words, one per line. ARG's `;`
# go in escaped as `\;`: CMake reads a `;` in a -D value as a list separator
# and drops it (docs/notes/pi4-glmark2-pictures-by-eye.md, effect2d scenes).
build_args() {
    local esc=${2//;/\\;}
    printf '%s\n' build -p always -b ok3572_c -d "$3/$1" "$SRC/driver/samples/zephyr/glmark2" -- \
        "-DZEPHYR_MODULES=${MODS:-<zephyr-modules>}" "-DYAKOGL_DIR=$SRC" \
        "-DGLMARK2_SRC=${GLMARK2_SRC:-<GLMARK2_SRC>}" -DYAKOGL_WERROR=ON \
        -DCONFIG_GLMARK2_FRAME_DUMP=y "-DCONFIG_GLMARK2_ARGS=\"$esc\""
    if [ "$OLDWALKS" = 1 ]; then printf '%s\n' "-DEXTRA_CONF_FILE=$REPO/$OLD_WALKS_CONF"; fi
    if [ "$SNIR" = 1 ]; then printf '%s\n' -DCONFIG_YAKOGL_MALI_SHADER_NIR=y; fi
}

build_env() {
    : "${ZEPHYR_WS:?set ZEPHYR_WS to the west workspace (it holds zephyr/)}"
    [ -d "$ZEPHYR_WS/zephyr" ] || die "$ZEPHYR_WS/zephyr does not exist"
    [ -n "${WEST_VENV:-}" ] && PATH=$WEST_VENV/bin:$PATH
    command -v west > /dev/null || die "west not on PATH (set WEST_VENV)"
    [ -f "${GLMARK2_SRC:-}/src/default-benchmarks.h" ] || die "set GLMARK2_SRC to the glmark2 checkout"
    export ZEPHYR_BASE=$ZEPHYR_WS/zephyr
    MODS=$("$HERE/zephyr-modules.sh" "$ZEPHYR_WS") || die "zephyr-modules.sh failed"
    echo "ok3572-glmark2-dumps: build $(git -C "$SRC" rev-parse HEAD) ($(git -C "$SRC" status --porcelain | wc -l) changed paths)"
}

build_one() {
    local out=$1 l=$2 arg=$3 words
    mapfile -t words < <(build_args "$l" "$arg" "$out")
    if (cd "$ZEPHYR_WS" && west "${words[@]}") > "$out/$l.log" 2>&1 < /dev/null &&
        [ -s "$out/$l/zephyr/zephyr.bin" ]; then
        # the image is the one asked for: the old walks' .config without the
        # shader NIR path, the default's with it
        if [ "$OLDWALKS" = 1 ] && grep -qx 'CONFIG_YAKOGL_MALI_SHADER_NIR=y' "$out/$l/zephyr/.config"; then
            echo "$l rc=wrong_nir (--old-walks, but the .config says CONFIG_YAKOGL_MALI_SHADER_NIR=y)"; return 1
        fi
        if [ "$OLDWALKS" = 0 ] && ! grep -qx 'CONFIG_YAKOGL_MALI_SHADER_NIR=y' "$out/$l/zephyr/.config"; then
            echo "$l rc=wrong_nir (the .config lacks CONFIG_YAKOGL_MALI_SHADER_NIR=y, the default; a --src from before the path became the default: name --snir or --old-walks)"; return 1
        fi
        git -C "$SRC" rev-parse HEAD > "$out/$l.commit"
        echo "$l rc=0 sha256=$(sha256sum "$out/$l/zephyr/zephyr.bin" | cut -d' ' -f1) args=$arg"
    else
        echo "$l rc=failed (see $out/$l.log)"; return 1
    fi
}

cmd_build() {
    [ $# = 1 ] || die "usage: $0 [OPTIONS] --build <img-dir>"
    local out=$1 sel rc=0 l arg
    sel=$(selected "$SCENES") || exit 2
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

# chain_plan IMG LOGDIR: one line per chain, "<image> <label>..." words after
# "chain <logdir>", the selected scenes --batch at a time; the scenes with no
# image (a real run only) go to stderr
cmd_run() {
    [ $# = 2 ] || die "usage: $0 [OPTIONS] --run <img-dir> <logdir>"
    local img=$1 log=$2 sel l arg words=() n=0 rc=0 k=0
    sel=$(selected "$SCENES") || exit 2
    if [ "$DRY" != 1 ] && [ -z "${BOARD_UART:-}" ]; then
        die "set BOARD_UART (board.sh's header, 'The ok3572-c console'); hold the ok3572-c and ok3572-c-console leases"
    fi
    run_chain() {
        k=$((k + 1))
        if [ "$DRY" = 1 ]; then
            echo "chain $k: tools/board.sh ok3572-c chain $log ${words[*]}"
            return 0
        fi
        mkdir -p "$log" || die "cannot create $log"
        echo "ok3572-glmark2-dumps: chain $k: ${words[*]}"
        "$REPO/tools/board.sh" ok3572-c chain "$log" "${words[@]}" < /dev/null
    }
    while IFS=$'\t' read -r l arg; do
        if [ "$DRY" != 1 ] && [ ! -s "$img/$l/zephyr/zephyr.bin" ]; then
            echo "$l: no image $img/$l/zephyr/zephyr.bin" >&2; rc=1; continue
        fi
        words+=("$img/$l/zephyr/zephyr.bin" "$l")
        n=$((n + 1))
        if [ "$n" -ge "$BATCH" ]; then
            run_chain || { echo "chain $k failed: stopped" >&2; return 1; }
            words=() n=0
        fi
    done <<< "$sel"
    if [ "$n" -gt 0 ]; then run_chain || { echo "chain $k failed: stopped" >&2; return 1; }; fi
    return $rc
}

# scene_name ARG: the glmark2 scene of a "-b <scene>[:<options>]" argument
scene_name() {
    local s=${1#-b }
    echo "${s%%:*}"
}

cmd_png() {
    [ $# = 2 ] || die "usage: $0 [OPTIONS] --png <logdir> <png-dir>"
    local log=$1 png=$2 sel rc=0 l arg r r2
    sel=$(selected "$SCENES") || exit 2
    [ "$DRY" = 1 ] || mkdir -p "$png" || die "cannot create $png"
    while IFS=$'\t' read -r l arg; do
        if [ "$DRY" = 1 ]; then
            echo "python3 -I tools/cts/glmark2-fb.py $log/<run directory of $l>/console.txt $png/$l.png --scene $(scene_name "$arg")"
            continue
        fi
        r=$(ls -d "$log"/*-"$l"-* 2> /dev/null | tail -1)
        r2=$(ls -d "$log"/*-"$l"-* 2> /dev/null | wc -l)
        [ -n "$r" ] && [ -s "$r/console.txt" ] || { echo "$l: no run directory with a console.txt in $log" >&2; rc=1; continue; }
        [ "$r2" = 1 ] || echo "$l: $r2 run directories, the newest is used ($r)" >&2
        if ! python3 -I "$HERE/glmark2-fb.py" "$r/console.txt" "$png/$l.png" --scene "$(scene_name "$arg")"; then
            [ ! -e "$png/$l.png" ] || mv -f "$png/$l.png" "$png/$l.damaged.png"
            echo "$l: damaged or missing dump, rerun it ($r)" >&2; rc=1
        fi
    done <<< "$sel"
    return $rc
}

DRY=0 SRC=$REPO OLDWALKS=0 SNIR=0 SCENES= BATCH=8 MODE=
while [ $# -gt 0 ]; do
    case "$1" in
    --dry-run) DRY=1; shift ;;
    --old-walks) [ "$SNIR" = 0 ] || die "--old-walks and --snir together"; OLDWALKS=1; shift ;;
    --snir) [ "$OLDWALKS" = 0 ] || die "--old-walks and --snir together"; SNIR=1; shift ;;
    --scenes) [ $# -ge 2 ] || die "--scenes needs a selection"; SCENES=$2; shift 2 ;;
    --batch) [[ ${2:-} =~ ^[1-9][0-9]*$ ]] || die "--batch needs a number of scenes (1 or more)"; BATCH=$2; shift 2 ;;
    --src) [ -d "${2:-}/driver/samples/zephyr/glmark2" ] || die "--src: '${2:-}' is not a yakogl checkout"
        SRC=$(cd "$2" && pwd); shift 2 ;;
    --build | --run | --png) [ -z "$MODE" ] || die "$MODE and $1 together"; MODE=$1; shift ;;
    scenes) [ -z "$MODE" ] || die "scenes and $MODE together"; MODE=scenes; shift ;;
    -*) die "unknown option '$1'" ;;
    *) break ;;
    esac
done
[ -n "$MODE" ] || die "usage: $0 scenes | [OPTIONS] --build <img-dir> | --run <img-dir> <logdir> | --png <logdir> <png-dir>"
case "$MODE" in
scenes) cmd_scenes ;;
--build) cmd_build "$@" ;;
--run) cmd_run "$@" ;;
--png) cmd_png "$@" ;;
esac
