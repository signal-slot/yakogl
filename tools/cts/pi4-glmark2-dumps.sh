#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The Raspberry Pi 4's glmark2 scene pictures by eye, without a camera: one
# frame-dump image per scene (CONFIG_GLMARK2_FRAME_DUMP=y, the scene alone in
# CONFIG_GLMARK2_ARGS; driver/docs/glmark2.md, "The frame dump"), run on the
# board with tools/board.sh and decoded to a PNG with tools/cts/glmark2-fb.py.
# The scenes are the pi4 column of tools/cts/glmark2-pictures.txt (33).
#
#   tools/cts/pi4-glmark2-dumps.sh scenes
#   tools/cts/pi4-glmark2-dumps.sh [--dry-run] build <img-dir> [SCENE...]
#   tools/cts/pi4-glmark2-dumps.sh [--dry-run] run <img-dir> <records-dir> [SCENE...]
#   tools/cts/pi4-glmark2-dumps.sh [--dry-run] [--src DIR] ssh <img-dir> <records-dir> [SCENE...]
#   tools/cts/pi4-glmark2-dumps.sh --self-test | --self-test-ssh
#
# SCENE      a scene's number (1-33, as `scenes` lists them), its label
#            (gm01-build, ...) or its glmark2 -b argument without the "-b "
#            (texture:texture-filter=mipmap), an exact match that must name
#            one scene: all scenes when none.
# scenes     "<label> <scene info string> -b <glmark2 argument>" per scene.
# build      one west build directory per scene, <img-dir>/<label>/, board
#            rpi_4b, from this checkout as it is (build it from an origin/main
#            commit): the glmark2 sample with -DCONFIG_GLMARK2_FRAME_DUMP=y and
#            -DCONFIG_GLMARK2_ARGS="-b <scene>". A directory that exists is
#            refused, never reused. Environment as tools/cts/common-images.sh:
#            ZEPHYR_WS, GLMARK2_SRC, WEST_VENV, ZEPHYR_SDK_INSTALL_DIR,
#            RUSTUP_TOOLCHAIN.
# run        for each scene, `tools/board.sh pi4 run <img> <records-dir> <label>`
#            (a record <records-dir>/<YYYYMMDD-HHMM>-<label>-<sha8>/, the
#            records/pi4/ of .gitignore), then glmark2-fb.py --scene <the
#            glmark2 scene name> on <record>/console-live.txt: console.txt
#            (kept as it is) up to the image's "board: record" replay, which
#            reprints the dump's last rows cut short. PNG: <record>/<label>.png.
#            Exit 1 when a dump is damaged (rows listed): rerun that scene,
#            never patch pixels; a PNG of a damaged dump is renamed
#            <label>.damaged.png, so no bad PNG keeps the record's name.
#            Hold the target:rpi4 and target:rpi4-console leases.
# ssh        the same pictures without the serial bridge: only ssh to the Pi
#            4's Linux (target:rpi4 alone). The image mirrors its printk into
#            the RAM ring (CONFIG_YAKOGL_RAMLOG, driver/zephyr/lib/board/common/
#            ramlog.c) that tools/cts/pi4-ramlog/ reserves on the board, and
#            Linux reads the ring back after the PM watchdog reset, as
#            tools/cts/pi4-ring-session.sh does for the dEQP images. Per scene:
#              1. build <img-dir>/<label>/ as `build` does, plus the ring's
#                 three CONFIG_YAKOGL_RAMLOG* lines, when it does not exist;
#                 an existing one is used only when its .config has the ring
#                 at this address (a UART-only image is refused);
#              2. over ssh, clear the ring's magic word (python3 on /dev/mem,
#                 sudo -n);
#              3. BOARD_UART=file:<empty file under $TMPDIR> tools/board.sh pi4
#                 run <image> <records-dir> <label> (board.sh unchanged: it
#                 stages the image for tryboot, reboots, waits at most its
#                 RUN_BOUND + RETURN_BOUND for Linux and puts tryboot.txt
#                 back; its record <records-dir>/<YYYYMMDD-HHMM>-<label>-<sha8>/);
#              4. once ssh answers (at most PI4_DUMPS_SSH_WAIT s), read the
#                 ring into <record>/ramlog.bin and decode it into
#                 <record>/console-ring.txt (the image's own log), then
#                 console-live.txt and <record>/<label>.png as `run` does.
#            One line per scene in <record>/dump.txt and <records-dir>/
#            dumps-ssh.txt: "pi4-glmark2-dumps ssh <label> verdict=<v> ...",
#            v = png | damaged (the PNG, if any, is <label>.damaged.png) |
#            no_ring (no magic after the run) | wrapped (the ring lost the
#            log's start) | not_back. A board that does not come back
#            (board.sh rc 5, or ssh silent after it) is written to
#            <records-dir>/hang.txt with the scenes not run, and the chain
#            stops: nothing is retried. The ssh destination is BOARD_HOST
#            (or PI4_HOST, or the lease's RESOURCE_RPI4_SSH), from the
#            environment only; the ring is PI4_RAMLOG_ADDR (0x30000000) and
#            PI4_RAMLOG_SIZE (0x400000), tools/cts/pi4-ramlog/README.md.
#            Exit 0 every scene png; 1 one or more not; 2 usage; 3 refused
#            before a reboot (the chain stops); 5 the board did not come back.
# --src DIR  build and ssh: build the images from the checkout DIR (an
#            origin/main commit's worktree) instead of this one; the commit
#            goes into <img-dir>/<label>.commit and the record's dump.txt.
# --dry-run  print what build, run or ssh would execute and run nothing.
#
# pi4-glmark2-dumps.sh --self-test: the scene selection, the frame-dump
# decode and the build argument's `;` escaped as `\;` (CMake drops an
# unescaped one from a -D value; docs/notes/pi4-glmark2-pictures-by-eye.md,
# the effect2d scenes). Host only: no board, no build.
# gate-row: row: tools   pi4-glmark2-dumps.sh --self-test (an effect2d kernel's ; stays escaped in the build argument)
# gate-row: run: no_board_env tools/cts/pi4-glmark2-dumps.sh --self-test
#
# pi4-glmark2-dumps.sh --self-test-ssh: ssh mode runs every scene it is given: a
# board.sh and an ssh that read stdin must not eat the rest of the scene list
# (stubs; host only, no board).
# gate-row: row: tools   pi4-glmark2-dumps.sh ssh attempts every requested scene (stubbed board.sh and ssh read stdin)
# gate-row: run: no_board_env tools/cts/pi4-glmark2-dumps.sh --self-test-ssh
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/../.." && pwd)
PICTURES=${PICTURES:-$HERE/glmark2-pictures.txt}
die() { echo "pi4-glmark2-dumps: $*" >&2; exit 2; }

# scene_rows: "<NN>-<label>TAB<info string>TAB-b <argument>" per pi4 scene
scene_rows() {
    awk -F' [|] ' '$1 == "pi4" {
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
    local rows s hit l info arg num
    rows=$(scene_rows)
    [ -n "$rows" ] || die "no pi4 scenes in $PICTURES"
    if [ $# -eq 0 ]; then
        printf '%s\n' "$rows" | while IFS=$'\t' read -r l info arg; do printf '%s\t%s\n' "${l#*-}" "$arg"; done
        return 0
    fi
    for s in "$@"; do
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
# (RING=1, the ssh verb: the RAM ring's three lines too). ARG's `;` go in
# escaped as `\;`: CMake reads a `;` in a -D value as a list separator and
# drops it, so an effect2d scene's kernel would reach the image broken
# (docs/notes/pi4-glmark2-pictures-by-eye.md, scenes 13-14).
build_args() {
    local esc=${2//;/\\\;}
    printf '%s\n' build -p always -b rpi_4b -d "$3/$1" "$SRC/driver/samples/zephyr/glmark2" -- \
        "-DZEPHYR_MODULES=${MODS:-<zephyr-modules>}" "-DYAKOGL_DIR=$SRC" \
        "-DGLMARK2_SRC=${GLMARK2_SRC:-<GLMARK2_SRC>}" \
        -DCONFIG_GLMARK2_FRAME_DUMP=y "-DCONFIG_GLMARK2_ARGS=\"$esc\""
    if [ "$RING" = 1 ]; then
        printf '%s\n' -DCONFIG_YAKOGL_RAMLOG=y "-DCONFIG_YAKOGL_RAMLOG_ADDR=$RAMLOG_ADDR" \
            "-DCONFIG_YAKOGL_RAMLOG_SIZE=$RAMLOG_SIZE"
    fi
}

# build_env: the west environment (ZEPHYR_BASE, PATH, MODS), checked
build_env() {
    : "${ZEPHYR_WS:?set ZEPHYR_WS to the west workspace (it holds zephyr/)}"
    [ -d "$ZEPHYR_WS/zephyr" ] || die "$ZEPHYR_WS/zephyr does not exist"
    [ -n "${WEST_VENV:-}" ] && PATH=$WEST_VENV/bin:$PATH
    command -v west > /dev/null || die "west not on PATH (set WEST_VENV)"
    [ -f "${GLMARK2_SRC:-}/src/default-benchmarks.h" ] || die "set GLMARK2_SRC to the glmark2 checkout"
    export ZEPHYR_BASE=$ZEPHYR_WS/zephyr
    MODS=$("$HERE/zephyr-modules.sh" "$ZEPHYR_WS") || die "zephyr-modules.sh failed"
    echo "pi4-glmark2-dumps: build $(git -C "$SRC" rev-parse HEAD) ($(git -C "$SRC" status --porcelain | wc -l) changed paths)"
}

# build_one OUT LABEL ARG: one scene's west build, OUT/LABEL/ (OUT absolute)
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

# live_part CONSOLE: CONSOLE up to (not including) the first line of the board
# layer's "board: record" replay (driver/zephyr/lib/board/rpi4/board_rpi4.c);
# the whole file when it has none
live_part() {
    awk '/board: record/ { exit } { print }' "$1"
}

# scene_name ARG: the glmark2 scene of a "-b <scene>[:<options>]" argument, as
# the dump's "glmark2-fb: <scene> <w>x<h> begin" line names it
scene_name() {
    local s=${1#-b }
    echo "${s%%:*}"
}

# decode_live RECORD LABEL ARG: RECORD/console-live.txt, then RECORD/LABEL.png
# for that scene; a PNG of a refused dump is renamed LABEL.damaged.png
# (from CONSOLE, the 4th argument, when given: the ssh verb's console-ring.txt)
decode_live() {
    local r=$1 l=$2 rc
    live_part "${4:-$r/console.txt}" > "$r/console-live.txt"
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
    while IFS=$'\t' read -r l arg; do
        if [ "$DRY" = 1 ]; then
            echo "tools/board.sh pi4 run $img/$l/zephyr/zephyr.bin $rec $l"
            echo "awk '/board: record/ { exit } { print }' $rec/<record of $l>/console.txt > $rec/<record of $l>/console-live.txt"
            echo "tools/cts/glmark2-fb.py $rec/<record of $l>/console-live.txt $rec/<record of $l>/$l.png --scene $(scene_name "$arg")"
            continue
        fi
        [ -s "$img/$l/zephyr/zephyr.bin" ] || { echo "$l: no image $img/$l/zephyr/zephyr.bin" >&2; rc=1; continue; }
        "$REPO/tools/board.sh" pi4 run "$img/$l/zephyr/zephyr.bin" "$rec" "$l" || { echo "$l: board run failed" >&2; rc=1; continue; }
        r=$(ls -d "$rec"/*-"$l"-* 2> /dev/null | tail -1)
        [ -s "$r/console.txt" ] || { echo "$l: no console.txt in the record" >&2; rc=1; continue; }
        decode_live "$r" "$l" "$arg" || { echo "$l: damaged or missing dump, rerun it ($r)" >&2; rc=1; }
    done <<< "$sel"
    return $rc
}

# ---- ssh: the RAM ring instead of the UART ----------------------------------
# The board side, as root on /dev/mem with word accesses only (the code of
# tools/cts/pi4-ring-session.sh's BOARD_PY): `clear` zeroes the ring's magic
# word and prints it before and after, `read` writes the region raw on stdout.
RING_PY='
import mmap, os, struct, sys
op, addr, size = sys.argv[1], int(sys.argv[2], 0), int(sys.argv[3], 0)
base = addr & ~(mmap.PAGESIZE - 1)
off = addr - base
fd = os.open("/dev/mem", os.O_RDWR | os.O_SYNC)
m = mmap.mmap(fd, off + size, mmap.MAP_SHARED, mmap.PROT_READ | mmap.PROT_WRITE, offset=base)
w = memoryview(m).cast("I")
i = off // 4
if op == "clear":
    was = w[i]
    w[i] = 0
    print("was=%08x now=%08x" % (was, w[i]))
elif op == "read":
    sys.stdout.buffer.write(struct.pack("<%dI" % (size // 4), *w[i:i + size // 4].tolist()))
else:
    sys.exit(2)
'
SSH=${PI4_DUMPS_SSH:-ssh}
BOARD_SH=${PI4_DUMPS_BOARD_SH:-$REPO/tools/board.sh}
SSH_WAIT=${PI4_DUMPS_SSH_WAIT:-300}
ring_py() { "$SSH" -o BatchMode=yes -o ConnectTimeout=10 "$HOST" -- sudo -n python3 - "$@" <<< "$RING_PY"; }
# ssh_up: Linux answers ssh within SSH_WAIT s
ssh_up() {
    local t0=$SECONDS
    while :; do
        "$SSH" -o BatchMode=yes -o ConnectTimeout=10 "$HOST" -- true < /dev/null > /dev/null 2>&1 && return 0
        [ $((SECONDS - t0)) -lt "$SSH_WAIT" ] || return 1
        sleep 5
    done
}

# ring_image_ok IMG-DIR LABEL: the image's .config has the ring at this address
ring_image_ok() {
    local c=$1/$2/zephyr/.config
    grep -qx 'CONFIG_YAKOGL_RAMLOG=y' "$c" 2> /dev/null &&
        [ "$(($(sed -n 's/^CONFIG_YAKOGL_RAMLOG_ADDR=//p' "$c")))" = "$((RAMLOG_ADDR))" ] &&
        [ "$(($(sed -n 's/^CONFIG_YAKOGL_RAMLOG_SIZE=//p' "$c")))" = "$((RAMLOG_SIZE))" ]
}

cmd_ssh() {
    [ $# -ge 2 ] || die "usage: $0 [--dry-run] [--src DIR] ssh <img-dir> <records-dir> [SCENE...]"
    local img=$1 rec=$2 sel rc=0 l arg r t brc out stale drc lost v line built need=0 left
    local -a labels=()
    shift 2
    sel=$(selected "$@") || exit 2
    RING=1
    [[ $RAMLOG_ADDR =~ ^(0x[0-9a-fA-F]+|[0-9]+)$ ]] && [[ $RAMLOG_SIZE =~ ^(0x[0-9a-fA-F]+|[0-9]+)$ ]] &&
        [ $((RAMLOG_ADDR % 4)) = 0 ] && [ $((RAMLOG_SIZE % 4)) = 0 ] && [ $((RAMLOG_SIZE)) -ge 32 ] ||
        die "PI4_RAMLOG_ADDR / PI4_RAMLOG_SIZE: 4-byte aligned numbers, the size at least 32"
    while IFS=$'\t' read -r l arg; do labels+=("$l"); done <<< "$sel"
    if [ "$DRY" = 1 ]; then
        while IFS=$'\t' read -r l arg; do
            if [ -e "$img/$l" ]; then echo "$l: use $img/$l when its .config has the ring at $RAMLOG_ADDR"
            else echo "west $(build_args "$l" "$arg" "$img" | paste -sd' ' -)"; fi
            echo "ssh <BOARD_HOST> sudo -n python3 (clear the ring's magic at $RAMLOG_ADDR)"
            echo "BOARD_UART=file:<empty file under \$TMPDIR> tools/board.sh pi4 run $img/$l/zephyr/zephyr.bin $rec $l"
            echo "ssh <BOARD_HOST> sudo -n python3 (read $RAMLOG_SIZE bytes at $RAMLOG_ADDR) > $rec/<record of $l>/ramlog.bin"
            echo "ramlog_decode.py $rec/<record of $l>/ramlog.bin > $rec/<record of $l>/console-ring.txt"
            echo "tools/cts/glmark2-fb.py $rec/<record of $l>/console-live.txt $rec/<record of $l>/$l.png --scene $(scene_name "$arg")"
        done <<< "$sel"
        return 0
    fi
    HOST=${BOARD_HOST:-${PI4_HOST:-${RESOURCE_RPI4_SSH:-}}}
    [ -n "$HOST" ] || die "set BOARD_HOST (or PI4_HOST; a lease gives RESOURCE_RPI4_SSH) to the Pi 4's user@host"
    export BOARD_HOST=$HOST
    [ -n "${TMPDIR:-}" ] && [ -d "$TMPDIR" ] || die "set TMPDIR to a directory outside the checkout (the empty console files go there)"
    [ -f "$RAMLOG_DECODE" ] || die "no decoder $RAMLOG_DECODE"
    [ ! -e "$rec/hang.txt" ] || { echo "pi4-glmark2-dumps: $rec/hang.txt exists: the board did not come back last time; look at it first" >&2; exit 3; }
    mkdir -p "$img" "$rec" || die "cannot create $img or $rec"
    img=$(cd "$img" && pwd)
    # 1. the images, all before the first reboot
    while IFS=$'\t' read -r l arg; do
        if [ -e "$img/$l" ]; then
            ring_image_ok "$img" "$l" || { echo "pi4-glmark2-dumps: $img/$l has no ring at $RAMLOG_ADDR (a UART image?); give another <img-dir>" >&2; exit 3; }
            [ -s "$img/$l/zephyr/zephyr.bin" ] || { echo "pi4-glmark2-dumps: no image $img/$l/zephyr/zephyr.bin" >&2; exit 3; }
        else
            need=1
        fi
    done <<< "$sel"
    if [ "$need" = 1 ]; then
        build_env
        while IFS=$'\t' read -r l arg; do
            [ -e "$img/$l" ] && continue
            build_one "$img" "$l" "$arg" || { echo "pi4-glmark2-dumps: $l did not build; nothing was rebooted" >&2; exit 3; }
        done <<< "$sel"
    fi
    t=$(mktemp -d "$TMPDIR/pi4-glmark2-dumps.XXXXXX") || die "mktemp under \$TMPDIR failed"
    # shellcheck disable=SC2064
    trap "rm -rf '$t'" EXIT
    local i=0
    # fd 3, not stdin: board.sh and ssh read stdin, and on the here-string
    # they ate the rest of the scene list (only the first scene ran)
    while IFS=$'\t' read -r l arg <&3; do
        i=$((i + 1))
        left=${labels[*]:$i}
        built=$(cat "$img/$l.commit" 2> /dev/null || echo unknown)
        echo "pi4-glmark2-dumps: ssh $l: clear the ring, run, read the ring"
        # 2. clear the ring's magic, so an earlier image's ring is never this one's
        ssh_up || { echo "pi4-glmark2-dumps: $l: ssh did not answer within $SSH_WAIT s before the run; nothing was rebooted" >&2; exit 3; }
        out=$(ring_py clear "$RAMLOG_ADDR" "$RAMLOG_SIZE" 2> "$t/clear.err") || true
        [[ $out =~ ^was=([0-9a-f]{8})\ now=00000000$ ]] ||
            { echo "pi4-glmark2-dumps: $l: clearing the ring failed ('$out'; $(head -c 200 "$t/clear.err")); nothing was rebooted" >&2; exit 3; }
        stale=0; [ "${BASH_REMATCH[1]}" = 474c4b59 ] && stale=1
        # 3. the run: board.sh unchanged, an empty console file
        : > "$t/console.$l"
        brc=0
        BOARD_UART="file:$t/console.$l" "$BOARD_SH" pi4 run "$img/$l/zephyr/zephyr.bin" "$rec" "$l" < /dev/null > "$t/board.$l" 2>&1 || brc=$?
        r=$(ls -d "$rec"/*-"$l"-* 2> /dev/null | tail -1)
        line="pi4-glmark2-dumps ssh $l board_rc=$brc built_from=$built stale=$stale"
        case "$brc" in
        0 | 4) ;;
        5)
            {
                echo "$l: board.sh rc=5: the board did not come back after this image; the chain stops here, nothing is retried"
                echo "board.sh: $(grep -a '^board\.sh pi4 ' "$t/board.$l" | tail -1)"
                echo "not run: ${left:-none}"
            } > "$rec/hang.txt"
            echo "$line verdict=not_back" | tee -a "$rec/dumps-ssh.txt"
            [ -d "$r" ] && echo "$line verdict=not_back" > "$r/dump.txt"
            echo "pi4-glmark2-dumps: $l: the board did not come back ($rec/hang.txt)" >&2
            exit 5
            ;;
        *)
            tail -5 "$t/board.$l" >&2
            echo "pi4-glmark2-dumps: $l: board.sh rc=$brc; the chain stops" >&2
            exit 3
            ;;
        esac
        [ -d "$r" ] || { echo "pi4-glmark2-dumps: $l: no record of board.sh under $rec" >&2; exit 3; }
        # 4. read the ring back once Linux answers
        if ! ssh_up; then
            { echo "$l: ssh did not answer within $SSH_WAIT s after board.sh rc=$brc; the chain stops here, nothing is retried"; echo "not run: ${left:-none}"; } > "$rec/hang.txt"
            echo "$line verdict=not_back" | tee -a "$rec/dumps-ssh.txt" > "$r/dump.txt"
            exit 5
        fi
        if ! ring_py read "$RAMLOG_ADDR" "$RAMLOG_SIZE" > "$r/ramlog.bin" 2> "$t/read.err" ||
            [ "$(stat -c %s "$r/ramlog.bin")" != "$((RAMLOG_SIZE))" ]; then
            echo "pi4-glmark2-dumps: $l: reading the ring failed ($(head -c 200 "$t/read.err"))" >&2
            exit 3
        fi
        drc=0
        python3 -I "$RAMLOG_DECODE" "$r/ramlog.bin" > "$t/dec" 2> "$t/dec.err" || drc=$?
        tr -d '\r\0' < "$t/dec" > "$r/console-ring.txt"
        lost=$(sed -nE 's/^\[ramlog: ([0-9]+) bytes lost\]$/\1/p' "$t/dec.err" | head -1)
        if [ "$drc" != 0 ]; then v=no_ring
        elif [ -n "$lost" ]; then v=wrapped
        elif decode_live "$r" "$l" "$arg" "$r/console-ring.txt" > "$t/fb" 2>&1; then v=png
        else v=damaged; fi
        line="$line ring_rc=$drc lost=${lost:-0} verdict=$v"
        [ "$v" = png ] && line="$line png=$l.png"
        echo "$line" > "$r/dump.txt"
        cat "$t/fb" >> "$r/dump.txt" 2> /dev/null
        echo "$line" | tee -a "$rec/dumps-ssh.txt"
        echo "pi4-glmark2-dumps: record $r"
        [ "$v" = png ] || rc=1
    done 3<<< "$sel"
    # a requested scene that was not attempted is a failure, not an exit 0
    [ "$i" = "${#labels[@]}" ] || { echo "pi4-glmark2-dumps: only $i of ${#labels[@]} requested scenes were run" >&2; return 3; }
    return $rc
}

# replay_test: a small dump, then the board record replay repeating its last
# rows cut short: the live part is accepted (the whole console is not); a
# damaged live part, or another scene's dump, is still refused
replay_test() {
    local d rc=0 r
    d=$(mktemp -d "${TMPDIR:-/tmp}/pi4-dumps.XXXXXX") || return 1
    python3 - "$HERE/glmark2-fb.py" "$d" <<'PY' || return 1
import base64, binascii, importlib.util, os, sys
sp = importlib.util.spec_from_file_location("fb", sys.argv[1])
fb = importlib.util.module_from_spec(sp)
sp.loader.exec_module(fb)
d, w, h = sys.argv[2], 8, 6
rows = [bytes((x * 5 + y * 9 + c) & 255 for x in range(w) for c in range(3)) for y in range(h)]
probes, c, cq, mean = fb.picture_value(w, h, rows)
pic = ("%dx%d; probes c %s00, tl %s00, tr %s00, bl %s00, br %s00; crc16 %04x, crc16q %04x; "
       "mean %d %d %d; black no" % ((w, h) + tuple(p.hex() for p in probes) + (c, cq) + tuple(mean)))
head = ["noise", "glmark2-fb: [texture] texture-filter=mipmap %dx%d begin" % (w, h)]
R = ["[0.1] glmark2-fb: %d %04x %s" % (y, fb.crc16(r), base64.b64encode(r).decode()) for y, r in enumerate(rows)]
tail = ["glmark2-fb: end crc32 %08x" % (binascii.crc32(b"".join(rows)) & 0xFFFFFFFF),
        "glmark2-picture: [texture] texture-filter=mipmap: " + pic]
replay = ["board: record, 99 s after boot", R[-2], R[-1][:30]]
bad = list(R)
bad[2] = bad[2][:30] + "A" + bad[2][31:]
for name, ls in (("ok", head + R + tail + replay), ("bad", head + bad + tail + replay)):
    os.mkdir(os.path.join(d, name))
    with open(os.path.join(d, name, "console.txt"), "w") as f:
        f.write("\n".join(ls) + "\n")
PY
    # the whole console is refused: the replay's rows are damaged copies
    python3 "$HERE/glmark2-fb.py" "$d/ok/console.txt" "$d/whole.png" > /dev/null 2>&1 && { echo "self-test: the replay does not damage the whole log" >&2; rc=1; }
    cp "$d/ok/console.txt" "$d/ok.orig"
    decode_live "$d/ok" gm-t "-b texture:texture-filter=mipmap" > /dev/null 2>&1 || { echo "self-test: live dump before a replay refused" >&2; rc=1; }
    [ -s "$d/ok/gm-t.png" ] || { echo "self-test: no PNG for the live dump" >&2; rc=1; }
    cmp -s "$d/ok.orig" "$d/ok/console.txt" || { echo "self-test: console.txt changed" >&2; rc=1; }
    decode_live "$d/ok" gm-s "-b shading" > /dev/null 2>&1 && { echo "self-test: another scene's dump accepted" >&2; rc=1; }
    decode_live "$d/bad" gm-t "-b texture:texture-filter=mipmap" > /dev/null 2>&1 && { echo "self-test: damaged live dump accepted" >&2; rc=1; }
    [ ! -e "$d/bad/gm-t.png" ] || { echo "self-test: damaged PNG kept under the record's name" >&2; rc=1; }
    rm -rf "$d"
    return $rc
}

# ssh_all_test: ssh mode attempts every scene it is given, with a board.sh and
# an ssh that read stdin (as the real ones may); no board
ssh_all_test() {
    local d bin lbl n rc=0
    d=$(mktemp -d "${TMPDIR:-/tmp}/pi4-dumps-ssh.XXXXXX") || return 1
    mkdir "$d/bin" "$d/tmp"
    printf '%s\n' '#!/bin/bash' 'cat > /dev/null' 'echo "$5" >> "$STUB_LOG"' \
        'mkdir -p "$4/20260101-$5-x"' > "$d/bin/board.sh"
    printf '%s\n' '#!/bin/bash' 'cat > /dev/null' 'case "$*" in' \
        '*" clear "*) echo "was=00000000 now=00000000" ;;' \
        '*" read "*) head -c 32 /dev/zero ;;' 'esac' > "$d/bin/ssh"
    chmod +x "$d/bin/board.sh" "$d/bin/ssh"
    local -a sc=()
    while read -r lbl _; do sc+=("$lbl"); done < <(cmd_scenes | head -3)
    for lbl in "${sc[@]}"; do
        mkdir -p "$d/img/$lbl/zephyr"
        printf '%s\n' CONFIG_YAKOGL_RAMLOG=y CONFIG_YAKOGL_RAMLOG_ADDR=0x30000000 CONFIG_YAKOGL_RAMLOG_SIZE=32 > "$d/img/$lbl/zephyr/.config"
        echo x > "$d/img/$lbl/zephyr/zephyr.bin"
    done
    STUB_LOG=$d/log PI4_DUMPS_SSH="$d/bin/ssh" PI4_DUMPS_BOARD_SH="$d/bin/board.sh" \
        PI4_RAMLOG_SIZE=32 BOARD_HOST=stub@stub TMPDIR=$d/tmp \
        "$HERE/pi4-glmark2-dumps.sh" ssh "$d/img" "$d/rec" "${sc[@]}" > "$d/out" 2>&1 < /dev/null || true
    n=$(wc -l < "$d/log" 2> /dev/null || echo 0)
    [ "$n" = "${#sc[@]}" ] || { echo "self-test: ssh mode attempted $n of ${#sc[@]} scenes" >&2; cat "$d/out" >&2; rc=1; }
    rm -rf "$d"
    return $rc
}

self_test() {
    local n out all
    n=$(scene_rows | wc -l)
    all=$(cmd_scenes)
    [ "$n" = 33 ] || { echo "self-test: $n pi4 scenes, expected 33" >&2; return 1; }
    grep -q ' -b terrain$' <<< "$all" || { echo "self-test: terrain's argument missing" >&2; return 1; }
    grep -q ' -b texture:texture-filter=mipmap$' <<< "$all" || { echo "self-test: mipmap's argument missing" >&2; return 1; }
    (selected build > /dev/null 2>&1) && { echo "self-test: bare scene name accepted" >&2; return 1; }
    [ "$(selected texture:texture-filter=mipmap 2> /dev/null)" = "$(selected gm05-texture 2> /dev/null)" ] || { echo "self-test: -b argument selection" >&2; return 1; }
    [ "$(selected texture:texture-filter=mipmap 2> /dev/null | wc -l)" = 1 ] || { echo "self-test: -b argument names several rows" >&2; return 1; }
    (selected nosuch:scene > /dev/null 2>&1) && { echo "self-test: unknown SCENE accepted" >&2; return 1; }
    [ "$(selected 5 gm33-loop 2> /dev/null | wc -l)" = 2 ] || { echo "self-test: SCENE selection" >&2; return 1; }
    out=$(DRY=1 cmd_build /nonexistent-dir 5)
    case $out in
    *"-DCONFIG_GLMARK2_FRAME_DUMP=y"*'-DCONFIG_GLMARK2_ARGS="-b texture:texture-filter=mipmap"'*) ;;
    *) echo "self-test: build line: $out" >&2; return 1 ;;
    esac
    # an effect2d kernel's `;` stays in the build argument, escaped: CMake
    # drops an unescaped one (docs/notes/pi4-glmark2-pictures-by-eye.md)
    out=$(DRY=1 cmd_build /nonexistent-dir 13)
    echo "self-test: scene 13 build: $out"
    grep -qF -- '-DCONFIG_GLMARK2_ARGS="-b effect2d:kernel=0,1,0\;1,-4,1\;0,1,0\;"' <<< "$out" ||
        { echo "self-test: scene 13 build argument lost its escaped ;: $out" >&2; return 1; }
    python3 "$HERE/glmark2-fb.py" --self-test > /dev/null || return 1
    replay_test || return 1
    echo "pi4-glmark2-dumps self-test: ok"
}

DRY=0 RING=0 SRC=$REPO
RAMLOG_ADDR=${PI4_RAMLOG_ADDR:-0x30000000}
RAMLOG_SIZE=${PI4_RAMLOG_SIZE:-0x400000}
RAMLOG_DECODE=$REPO/tools/probes/stm32mp257f_dk/ramlog/ramlog_decode.py
while [ $# -gt 0 ]; do
    case "$1" in
    --dry-run) DRY=1; shift ;;
    --src) [ -d "${2:-}/driver/samples/zephyr/glmark2" ] || die "--src: '${2:-}' is not a yakogl checkout"
        SRC=$(cd "$2" && pwd); shift 2 ;;
    --self-test) self_test; exit $? ;;
    --self-test-ssh) ssh_all_test; exit $? ;;
    *) break ;;
    esac
done
[ $# -ge 1 ] || die "usage: $0 scenes | [--dry-run] [--src DIR] build|run|ssh ... | --self-test"
verb=$1
shift
case "$verb" in
scenes) cmd_scenes ;;
build) cmd_build "$@" ;;
run) cmd_run "$@" ;;
ssh) cmd_ssh "$@" ;;
*) die "unknown command '$verb'" ;;
esac
