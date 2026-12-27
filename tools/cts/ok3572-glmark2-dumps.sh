#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The Forlinx OK3572-C's (RK3572, Mali-G310, back end gpu-mali) glmark2 scene
# pictures by eye: one frame-dump image per scene (CONFIG_GLMARK2_FRAME_DUMP=y,
# the scene alone in CONFIG_GLMARK2_ARGS; driver/docs/glmark2.md, "The frame
# dump"), chained at U-Boot's prompt with `tools/board.sh ok3572-c chain`
# (docs/notes/ok3572-c-uboot-route.md, "Many rows in one Linux session: the
# chain") and decoded to a PNG per scene with tools/cts/glmark2-fb.py. The image
# brings no display up (board_ok3572_c.c: 'screen none'), so the console is the
# only way to a picture. The port of tools/cts/pi5-glmark2-dumps.sh. The scenes
# are the sample's 33 default scenes, read from the pi5 column of
# tools/cts/glmark2-pictures.txt (the same scene strings in every full column;
# OK3572_DUMPS_COLUMN names another).
#
#   tools/cts/ok3572-glmark2-dumps.sh scenes
#   tools/cts/ok3572-glmark2-dumps.sh [--dry-run] [--snir] [--src DIR] [--scenes SEL] --build <img-dir>
#   tools/cts/ok3572-glmark2-dumps.sh [--dry-run] [--scenes SEL] [--batch N] --run <img-dir> <logdir>
#   tools/cts/ok3572-glmark2-dumps.sh [--dry-run] [--scenes SEL] --png <logdir> <png-dir>
#   tools/cts/ok3572-glmark2-dumps.sh --self-test
#
# --scenes SEL  comma list of scene numbers (1-33, as `scenes` lists them),
#            ranges (1-17), labels (gm01-build) or glmark2 -b arguments without
#            the "-b " (texture:texture-filter=mipmap); each must name one
#            scene. All scenes when not given.
# scenes     "<label> <scene info string> -b <glmark2 argument>" per scene.
# --build    one west build directory per scene, <img-dir>/<label>/, board
#            ok3572_c (boards/ok3572_c.conf of the sample), from this checkout
#            as it is (build it from an origin/main commit, clean; --src DIR
#            builds from another checkout): -DYAKOGL_WERROR=ON,
#            -DCONFIG_GLMARK2_FRAME_DUMP=y and -DCONFIG_GLMARK2_ARGS="-b <scene>"
#            (a `;` of an effect2d kernel is written `\;`: CMake drops an
#            unescaped one). --snir adds -DEXTRA_CONF_FILE=driver/samples/zephyr/
#            deqp/mali-shader-nir.conf (the shader NIR path); use another
#            <img-dir> for it. A directory that exists is refused, never
#            reused. <label>.commit is the checkout's HEAD. Environment as
#            tools/cts/common-images.sh: ZEPHYR_WS, GLMARK2_SRC, WEST_VENV,
#            ZEPHYR_SDK_INSTALL_DIR, RUSTUP_TOOLCHAIN.
# --run      the scenes' images through `tools/board.sh ok3572-c chain
#            <logdir> <image> <label>...`, --batch N scenes a chain (default
#            4: board.sh refuses a chain whose images and one more copy of the
#            largest do not fit /userdata's free space, rc 2, nothing written;
#            a smaller N then). Each chain's scenes are those without a run
#            directory <logdir>/*-<label>-*/ yet. A chain that stopped short
#            (rc 0 or 4, scenes left) is followed by the next from the first
#            scene without a record, as ok3572-deqp-images.sh --chain does; a
#            chain that recorded no scene, or any other rc (5: the board did
#            not come back, NEEDS-PERSON), stops the run. The board: BOARD_HOST
#            or the lease of resource:ok3572-c, the console from the
#            environment (BOARD_UART), never from a file. Nothing is written
#            on the board but what the chain writes, only under /userdata
#            (owner's limits of 2026-12-12, docs/notes/ok3572-c-standalone-boot.md).
#            Hold the ok3572-c, ok3572-c-console leases. <logdir> is
#            records/ok3572-c/... (gitignored): the console is never committed.
# --png      for each scene with a run directory in <logdir>, glmark2-fb.py
#            --scene <the glmark2 scene name> on its console.txt: <png-dir>/
#            <label>.png (the label is the scene's name: gm01-build.png). Exit
#            1 when a dump is damaged or missing (scenes listed): rerun that
#            scene, never patch pixels; a PNG of a damaged dump is renamed
#            <label>.damaged.png. Needs no board.
# --dry-run  print what --build, --run or --png would execute and do nothing.
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/../.." && pwd)
PICTURES=${PICTURES:-$HERE/glmark2-pictures.txt}
COLUMN=${OK3572_DUMPS_COLUMN:-pi5}
BATCH_DEFAULT=4
die() { echo "ok3572-glmark2-dumps: $*" >&2; exit 2; }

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

# selected SEL: "<label>TAB<-b argument>" per selected scene (SEL: comma list)
selected() {
    local rows s hit l info arg num lo hi
    rows=$(scene_rows)
    [ -n "$rows" ] || die "no '$COLUMN' scenes in $PICTURES"
    if [ -z "${1:-}" ]; then
        printf '%s\n' "$rows" | while IFS=$'\t' read -r l info arg; do printf '%s\t%s\n' "${l#*-}" "$arg"; done
        return 0
    fi
    local IFS=,
    for s in $1; do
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

# build_args LABEL ARG OUT: the west command's words, one per line
build_args() {
    local esc=${2//;/\\;}
    printf '%s\n' build -p always -b ok3572_c -d "$3/$1" "$SRC/driver/samples/zephyr/glmark2" -- \
        "-DZEPHYR_MODULES=${MODS:-<zephyr-modules>}" "-DYAKOGL_DIR=$SRC" \
        "-DGLMARK2_SRC=${GLMARK2_SRC:-<GLMARK2_SRC>}" -DYAKOGL_WERROR=ON \
        -DCONFIG_GLMARK2_FRAME_DUMP=y "-DCONFIG_GLMARK2_ARGS=\"$esc\""
    if [ "$SNIR" = 1 ]; then
        printf '%s\n' "-DEXTRA_CONF_FILE=$SRC/driver/samples/zephyr/deqp/mali-shader-nir.conf"
    fi
}

build_env() {
    : "${ZEPHYR_WS:?set ZEPHYR_WS to the west workspace (it holds zephyr/)}"
    [ -d "$ZEPHYR_WS/zephyr" ] || die "$ZEPHYR_WS/zephyr does not exist"
    [ -n "${WEST_VENV:-}" ] && PATH=$WEST_VENV/bin:$PATH
    command -v west > /dev/null || die "west not on PATH (set WEST_VENV)"
    [ -f "${GLMARK2_SRC:-}/src/default-benchmarks.h" ] || die "set GLMARK2_SRC to the glmark2 checkout"
    [ "$SNIR" = 0 ] || [ -f "$SRC/driver/samples/zephyr/deqp/mali-shader-nir.conf" ] || die "no mali-shader-nir.conf in $SRC"
    export ZEPHYR_BASE=$ZEPHYR_WS/zephyr
    MODS=$("$HERE/zephyr-modules.sh" "$ZEPHYR_WS") || die "zephyr-modules.sh failed"
    echo "ok3572-glmark2-dumps: build $(git -C "$SRC" rev-parse HEAD) ($(git -C "$SRC" status --porcelain | wc -l) changed paths)"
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
    [ $# -eq 1 ] || die "usage: $0 [--dry-run] [--snir] [--scenes SEL] --build <img-dir>"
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

# run_dir LOGDIR LABEL: the newest run directory of the scene, or nothing
run_dir() { ls -d "$1"/*-"$2"-* 2> /dev/null | grep -v '/chain-' | tail -1; }

# scene_name ARG: the glmark2 scene of a "-b <scene>[:<options>]" argument
scene_name() {
    local s=${1#-b }
    echo "${s%%:*}"
}

cmd_run() {
    [ $# -eq 2 ] || die "usage: $0 [--dry-run] [--scenes SEL] [--batch N] --run <img-dir> <logdir>"
    local img=$1 log=$2 sel l arg n=$BATCH i=0 args chain rc todo before after
    sel=$(selected "$SCENES") || exit 2
    [[ $n =~ ^[1-9][0-9]*$ ]] || die "--batch '$n': a number of scenes, 1 or more"
    local labels=()
    while IFS=$'\t' read -r l arg; do labels+=("$l"); done <<< "$sel"
    if [ "$DRY" = 1 ]; then
        while [ "$i" -lt ${#labels[@]} ]; do
            args=() chain=("${labels[@]:i:n}")
            for l in "${chain[@]}"; do args+=("$img/$l/zephyr/zephyr.bin" "$l"); done
            echo "tools/board.sh ok3572-c chain $log ${args[*]}"
            for l in "${chain[@]}"; do echo "  $l: image $img/$l/zephyr/zephyr.bin"; done
            i=$((i + n))
        done
        return 0
    fi
    [ -n "${BOARD_HOST:-}" ] || [ -n "${RESOURCE_OK3572_C_SSH:-}" ] || die "no board: set BOARD_HOST, or lease resource:ok3572-c (RESOURCE_OK3572_C_SSH)"
    [ -n "${BOARD_HOST:-}" ] || export BOARD_HOST=$RESOURCE_OK3572_C_SSH
    [ -n "${BOARD_UART:-}" ] || die "set BOARD_UART (the console of the leased ok3572-c-console)"
    mkdir -p "$log" || die "cannot create $log"
    for l in "${labels[@]}"; do
        [ -s "$img/$l/zephyr/zephyr.bin" ] || die "no image $img/$l/zephyr/zephyr.bin (--build first)"
    done
    while :; do
        todo=()
        for l in "${labels[@]}"; do
            [ -z "$(run_dir "$log" "$l")" ] || continue
            todo+=("$l")
            [ "${#todo[@]}" -lt "$n" ] || break
        done
        [ ${#todo[@]} != 0 ] || { echo "ok3572-glmark2-dumps: every scene has a run directory"; return 0; }
        args=()
        for l in "${todo[@]}"; do args+=("$img/$l/zephyr/zephyr.bin" "$l"); done
        before=0
        for l in "${labels[@]}"; do [ -z "$(run_dir "$log" "$l")" ] || before=$((before + 1)); done
        echo "=== chain ${todo[*]} $(date '+%F %T')"
        "$REPO/tools/board.sh" ok3572-c chain "$log" "${args[@]}" < /dev/null
        rc=$?
        after=0
        for l in "${labels[@]}"; do [ -z "$(run_dir "$log" "$l")" ] || after=$((after + 1)); done
        case $rc in
        0 | 4) ;;
        *) echo "ok3572-glmark2-dumps: chain of ${todo[*]} ended rc=$rc: stopped" >&2; return "$rc" ;;
        esac
        [ "$after" -gt "$before" ] || { echo "ok3572-glmark2-dumps: chain of ${todo[*]} recorded no scene: stopped" >&2; return 1; }
    done
}

# decode_one RUNDIR LABEL ARG PNGDIR: the scene's PNG; a refused dump's is
# renamed LABEL.damaged.png
decode_one() {
    local r=$1 l=$2 rc
    python3 -I "$HERE/glmark2-fb.py" "$r/console.txt" "$4/$l.png" --scene "$(scene_name "$3")"
    rc=$?
    if [ $rc -ne 0 ] && [ -e "$4/$l.png" ]; then mv -f "$4/$l.png" "$4/$l.damaged.png"; fi
    return $rc
}

cmd_png() {
    [ $# -eq 2 ] || die "usage: $0 [--dry-run] [--scenes SEL] --png <logdir> <png-dir>"
    local log=$1 pngs=$2 sel l arg r rc=0
    sel=$(selected "$SCENES") || exit 2
    [ "$DRY" = 1 ] || mkdir -p "$pngs" || die "cannot create $pngs"
    while IFS=$'\t' read -r l arg; do
        if [ "$DRY" = 1 ]; then
            echo "tools/cts/glmark2-fb.py $log/<run directory of $l>/console.txt $pngs/$l.png --scene $(scene_name "$arg")"
            continue
        fi
        r=$(run_dir "$log" "$l")
        [ -n "$r" ] && [ -s "$r/console.txt" ] || { echo "$l: no run directory with a console.txt in $log" >&2; rc=1; continue; }
        decode_one "$r" "$l" "$arg" "$pngs" || { echo "$l: damaged or missing dump, rerun it ($r)" >&2; rc=1; }
    done <<< "$sel"
    return $rc
}

self_test() {
    local out
    [ "$(scene_rows | wc -l)" -gt 0 ] || { echo "self-test: no scenes" >&2; return 1; }
    (selected build > /dev/null 2>&1) && { echo "self-test: bare scene name accepted" >&2; return 1; }
    (selected 3-1 > /dev/null 2>&1) && { echo "self-test: backwards range accepted" >&2; return 1; }
    [ "$(selected 1-3 | wc -l)" = 3 ] || { echo "self-test: range 1-3" >&2; return 1; }
    out=$(SNIR=1 SRC=$REPO build_args gm05-texture "-b texture:texture-filter=mipmap" /out | paste -sd' ' -)
    case $out in
    *"-b ok3572_c "*"-DCONFIG_GLMARK2_FRAME_DUMP=y"*'-DCONFIG_GLMARK2_ARGS="-b texture:texture-filter=mipmap"'*mali-shader-nir.conf) ;;
    *) echo "self-test: build line: $out" >&2; return 1 ;;
    esac
    echo "ok3572-glmark2-dumps self-test: ok"
}

DRY=0 SNIR=0 SRC=$REPO SCENES= BATCH=$BATCH_DEFAULT MODE=
while [ $# -gt 0 ]; do
    case "$1" in
    --dry-run) DRY=1; shift ;;
    --snir) SNIR=1; shift ;;
    --src) [ -d "${2:-}/driver/samples/zephyr/glmark2" ] || die "--src: '${2:-}' is not a yakogl checkout"
        SRC=$(cd "$2" && pwd); shift 2 ;;
    --scenes) [ -n "${2:-}" ] || die "--scenes needs a selection"; SCENES=$2; shift 2 ;;
    --batch) [ -n "${2:-}" ] || die "--batch needs a number"; BATCH=$2; shift 2 ;;
    --build | --run | --png) [ -z "$MODE" ] || die "one of --build, --run, --png"; MODE=${1#--}; shift ;;
    --self-test) self_test; exit $? ;;
    scenes) MODE=scenes; shift ;;
    -*) die "unknown option '$1'" ;;
    *) break ;;
    esac
done
[ -n "$MODE" ] || die "usage: $0 scenes | [--dry-run] [--snir] [--src DIR] [--scenes SEL] [--batch N] --build|--run|--png ... | --self-test"
case "$MODE" in
scenes) cmd_scenes ;;
build) cmd_build "$@" ;;
run) cmd_run "$@" ;;
png) cmd_png "$@" ;;
esac
