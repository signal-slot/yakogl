#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
#   tools/cts/x2-glmark2-scenes.sh [--dry-run] [--commit <rev>] [--conf KEY=VAL]... <outdir> <scene>...
#   tools/cts/x2-glmark2-scenes.sh --collect [--dry-run] [--commit <rev>] [--conf KEY=VAL]... <outdir> <scene>...
#
# Per-scene glmark2 PERF runs on the Armadillo-X2 (kexec-dev, a development
# run) in one command. For each scene: one glmark2 image for
# armadillo_x2/mimx8ml8/a53 with CONFIG_GLMARK2_ARGS="-b <scene>", run through
# `tools/board.sh x2 run` once without a selector and once per PERF page
# selector (SEL=0x1000, 0x1001, 0x1003, and 0x1004 when the sample's
# gm_perf_page.h has a page 4). The record words are decoded with
# `yakogl-tools record --words 3` (the X2 stores w0..w2 only, so a page shows
# v0..v3). One table at the end, one row a run:
#
#   scene  commit  selector  verdict line  record words  decoded  ms/frame
#
# --conf KEY=VAL (repeatable): passed to the west build as -DKEY=VAL. Only
# CONFIG_GLMARK2_GC_TILED_RT is accepted (the gc_tiled_rt test knob of
# docs/notes/gc-tiled-wire.md, session A); any other key is refused (exit 2).
# The table's commit column then reads <sha8>+tiled_rt (=VAL when VAL is not
# y), and the build and record directories of a scene get a -tiled_rt suffix,
# so an off and an on run share one <outdir>.
#
# ms/frame is page 0's v1 (the frame, t2 - t0, in us) / 1000; '-' elsewhere.
# These are X2 development numbers: they go into commit messages, docs/notes/
# and issue comments, never into tools/cts/RESULTS.md, STATUS.md or README.md.
#
# Refusals (exit 3, before any build or board step):
#   - HEAD (or --commit <rev>) is not an ancestor of origin/main;
#   - tracked changes in the work tree when building HEAD;
#   - an image without the watchdog marker 'gc_wdog_arm: armed'.
# NETBOOT_NO_WATCHDOG and BOARD_UART are unset for every board.sh call; board
# addresses (BOARD_HOST) come from the environment, never from here. The first
# run whose board does not come back (board.sh rc 5, or rc 6) stops the whole
# command (exit 5), without a retry: the board needs a person. A refused run
# (rc 3) stops it too. Any other not-done verdict (rc 4) is a row and the next
# run goes on.
#
# --dry-run: builds the images, then passes --dry-run to board.sh, which
# prints what it would do and touches nothing.
#
# Environment (all but ZEPHYR_WS and GLMARK2_SRC have a default):
#   ZEPHYR_WS        the west workspace (required)
#   GLMARK2_SRC      the glmark2 checkout of the sample (required)
#   BOARD_HOST       the X2 (read by board.sh)
#   X2SC_BOARD_SH    board.sh (default tools/board.sh of the checkout)
#   X2SC_WEST        west
#   X2SC_YAKOGL_TOOLS  the yakogl-tools binary (default YAKOGL_TOOLS, else
#                    built with cargo from the checkout)
#   X2SC_MODULES_SH  zephyr-modules.sh (default: the one beside this script)
#   X2SC_REPO        the checkout (default: this script's)
#   X2SC_MAIN_REF    the ref HEAD must be on (default origin/main)
#
# --collect: no build and no jump. It reads the record of an earlier jump that
# board.sh could not read itself (a run that ended verdict=not_back because
# ssh did not come back to this machine, e.g. a task machine's key dropped by
# the X2's reboot: docs/notes/x2-glmark2-slow-scenes.md, "Stop, 2026-11-27").
# The SNVS LPGPR1..3 are battery-backed and keep the image's record across the
# SoC reset until the next run clears or overwrites them, so only the newest
# jump can be collected. Give it the outdir, the scenes and the --commit and
# --conf of the run (they pick the scene directories and the commit column,
# as in a run). Among the run directories under <outdir>/<scene>[-tiled_rt]/
# it takes the one with the newest jump (meta.txt jump=ok, t_reboot), and:
#   - refuses (exit 3, the board not touched) when that run already has its
#     record (snvs.txt: nothing to collect), is not an x2 run, or its image
#     sha256 is not the one in <outdir>/build/<scene>[-tiled_rt]/ (the commit
#     column would be wrong);
#   - reads the board in one ssh call (read only): the board.sh lease
#     (/tmp/yakogl-board.lease), kexec_crash_loaded and the uptime. It refuses
#     (exit 3) while another run's lease has not expired or a crash image is
#     loaded, and unless the board's current boot began after the jump and
#     within X2SC_COLLECT_WINDOW seconds of it (default 900: the image's
#     watchdog cap of 600 s, then the reset, U-Boot and Linux): a later boot
#     means another jump may have rewritten the record since. The window
#     cannot see a second jump that rebooted inside it, so the session holds
#     target:x2 from its jump to its collect (no other run can jump between);
#   - then copies snvs_lpgpr to the tmpfs /tmp/yakogl-collect (not board.sh's
#     /tmp/yakogl-kexec), reads LPGPR0..3 once, removes the copy and checks it
#     is gone. Nothing is written to the registers, the eMMC or the board's
#     configuration.
# The record words go through the same decode as a run's. A record equal to
# the cleared one (meta.txt rec0=) is a row "record cleared, the image wrote
# none"; with a selector, w0 must be the PERF page of SEL (0x594b0cNN) or the
# row says so (exit 4, as a not-done run). The row is the run's table row with
# a "collected" verdict line, printed with the table header and appended to
# <outdir>/table-collect.tsv, and the run directory gets collect.txt (key=value,
# no addresses; board.sh's meta.txt and INDEX.txt are left as they are). A run
# that already has collect.txt prints that row again without touching the
# board. --dry-run prints the board commands and runs none.
# Collect environment: BOARD_HOST (required), X2SC_SNVS_LPGPR (default
# $X2_TOOLS/snvs_lpgpr, else driver/tools/kexec-zephyr/snvs_lpgpr: built on the
# worker, driver/tools/kexec-zephyr/README.md), X2SC_SSH and X2SC_SCP (default
# ssh and scp), X2SC_COLLECT_WINDOW.
#
# Row to add to tools/check.sh later (not added here: another plan owns it):
#   tools/cts/x2-glmark2-scenes-selftest.sh, in the host-script rows with the
#   other tools/cts/*-selftest.sh.
set -u

HERE=$(cd "$(dirname "$0")" && pwd)
REPO=${X2SC_REPO:-$(cd "$HERE/../.." && pwd)}
MAIN_REF=${X2SC_MAIN_REF:-origin/main}
BOARD_SH=${X2SC_BOARD_SH:-$REPO/tools/board.sh}
WEST=${X2SC_WEST:-west}
ZBOARD=armadillo_x2/mimx8ml8/a53
MARKER='gc_wdog_arm: armed'

die() { echo "x2-glmark2-scenes: $1" >&2; exit "${2:-2}"; }

ytools() {
    local bin=${X2SC_YAKOGL_TOOLS:-${YAKOGL_TOOLS:-}}
    if [ -z "$bin" ]; then
        (cd "$REPO" && cargo build -q -p yakogl-tools) >&2 || die "cannot build yakogl-tools"
        bin=$(cd "$REPO" && cargo metadata --no-deps --format-version 1 2> /dev/null |
            sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')/debug/yakogl-tools
        [ -x "$bin" ] || die "no yakogl-tools binary at $bin"
        X2SC_YAKOGL_TOOLS=$bin
    fi
    "$bin" "$@"
}

DRY=0 COMMIT=HEAD COLLECT=0
CONFS=() TAG= DSUF=
CONF_ALLOW=(CONFIG_GLMARK2_GC_TILED_RT)
while [ $# -gt 0 ]; do
    case $1 in
    --dry-run) DRY=1; shift ;;
    --collect) COLLECT=1; shift ;;
    --commit) [ $# -ge 2 ] || die "--commit needs a revision"; COMMIT=$2; shift 2 ;;
    --conf)
        [ $# -ge 2 ] || die "--conf needs KEY=VAL"
        [[ $2 =~ ^([A-Za-z0-9_]+)=([A-Za-z0-9_]+)$ ]] || die "--conf '$2': KEY=VAL, letters, digits and _ only"
        ckey=${BASH_REMATCH[1]} cval=${BASH_REMATCH[2]}
        case " ${CONF_ALLOW[*]} " in
        *" $ckey "*) ;;
        *) die "refused: --conf key '$ckey' is not in the allowlist (${CONF_ALLOW[*]})" ;;
        esac
        CONFS+=("-D$ckey=$cval")
        ctag=${ckey#CONFIG_GLMARK2_GC_}
        ctag=$(tr '[:upper:]' '[:lower:]' <<< "$ctag")
        [ "$cval" = y ] || ctag=$ctag=$cval
        TAG=$TAG+$ctag
        DSUF=$DSUF-${ctag//=/_}
        shift 2 ;;
    -h | --help) sed -n '5,/^set -u$/{/^set -u$/d;p;}' "$0"; exit 0 ;;
    --) shift; break ;;
    -*) die "unknown option $1" ;;
    *) break ;;
    esac
done
[ $# -ge 2 ] || die "usage: x2-glmark2-scenes.sh [--collect] [--dry-run] [--commit <rev>] [--conf KEY=VAL]... <outdir> <scene>..."
OUT=$1
shift
SCENES=("$@")
for s in "${SCENES[@]}"; do
    [[ $s =~ ^[A-Za-z0-9_:=.-]+$ ]] || die "scene '$s': letters, digits and _:=.- only"
done

# ---- --collect: an earlier jump's record, read without a jump -------------------
# mget KEY DIR: a fact of a board.sh run (meta.txt, key=value; the last wins)
mget() { sed -n "s/^$1=//p" "$2/meta.txt" 2> /dev/null | tail -1; }
# hide: BOARD_HOST and its host part replaced, for anything printed or written
hide() {
    local h hh
    h=$(printf '%s' "${BOARD_HOST:-}" | sed 's/[][\\.*^$|]/\\&/g')
    hh=$(printf '%s' "${BOARD_HOST#*@}" | sed 's/[][\\.*^$|]/\\&/g')
    if [ -n "$h" ]; then sed -e "s|$h|<BOARD_HOST>|g" -e "s|$hh|<board-host>|g"; else cat; fi
}
collect_main() {
    local scene d t nt=0 run= rscene= f name sel label rec0 img bimg bsha rsha
    local -a ssh=(${X2SC_SSH:-ssh} -o BatchMode=yes -o ConnectTimeout=10)
    local -a scp=(${X2SC_SCP:-scp} -q -o BatchMode=yes -o ConnectTimeout=10)
    local tool=${X2SC_SNVS_LPGPR:-${X2_TOOLS:-$REPO/driver/tools/kexec-zephyr}/snvs_lpgpr}
    local win=${X2SC_COLLECT_WINDOW:-900} cdir=/tmp/yakogl-collect
    local h0 h1 st lease_exp bnow crash up boot dt l words w0 w1 w2 dec ms v1 vline rc=0
    SHA=$(git -C "$REPO" rev-parse --verify -q "$COMMIT^{commit}") || die "no commit $COMMIT in $REPO" 3
    SHORT=$(git -C "$REPO" rev-parse --short=8 "$SHA")
    [[ $win =~ ^[0-9]+$ ]] || die "X2SC_COLLECT_WINDOW '$win': seconds"
    [ -d "$OUT" ] || die "no outdir $OUT"
    OUT=$(cd "$OUT" && pwd)
    # the newest jump among the scenes' run directories
    for scene in "${SCENES[@]}"; do
        for d in "$OUT/${scene//[:=]/_}$DSUF"/*/; do
            d=${d%/}
            [ -f "$d/meta.txt" ] || continue
            [ "$(mget jump "$d")" = ok ] || continue
            t=$(mget t_reboot "$d")
            [[ $t =~ ^[0-9]+$ ]] || continue
            if [ "$t" -gt "$nt" ]; then nt=$t run=$d rscene=$scene; fi
        done
    done
    [ -n "$run" ] || die "no run with a jump (meta.txt jump=ok) under $OUT for: ${SCENES[*]}" 3
    name=$(mget name "$run")
    sel=$(mget sel "$run")
    label=${sel:-none}
    echo "x2-glmark2-scenes: collect: the newest jump is ${run#"$OUT"/} ($rscene, ${label}), jumped at $nt" >&2
    if [ -f "$run/collect.txt" ]; then
        echo "x2-glmark2-scenes: collect: already collected; its row again, the board not touched" >&2
        printf 'scene\tcommit\tselector\tverdict line\trecord words\tdecoded\tms/frame\n'
        sed -n 's/^row=//p' "$run/collect.txt" | tail -1 | sed 's/\\t/\t/g'
        return 0
    fi
    [ "$(mget board "$run")" = x2 ] || die "refused: ${run##*/} is not an x2 run" 3
    [ ! -s "$run/snvs.txt" ] || die "refused: ${run##*/} came back and has its record (snvs.txt): nothing to collect" 3
    rsha=$(mget image_sha256 "$run")
    bimg=$OUT/build/${rscene}$DSUF/zephyr/zephyr.bin
    [ -s "$bimg" ] || die "refused: no image $bimg to tie ${run##*/} to the commit $SHORT$TAG" 3
    bsha=$(sha256sum "$bimg" | cut -d' ' -f1)
    [ -n "$rsha" ] && [ "$rsha" = "$bsha" ] ||
        die "refused: ${run##*/}'s image sha256 '${rsha:0:16}' is not the outdir's build '${bsha:0:16}' (--commit/--conf of another run?)" 3
    [ -n "${BOARD_HOST:-}" ] || die "set BOARD_HOST to the X2 (root@...)"
    rec0=$(mget rec0 "$run")
    if [ "$DRY" = 1 ]; then
        echo "DRY board\$ cat /tmp/yakogl-board.lease; date +%s; cat /sys/kernel/kexec_crash_loaded; cut -d' ' -f1 /proc/uptime   # refused while leased, a crash image loaded, or a boot outside [jump, jump + ${win}s]"
        echo "DRY host\$ scp $tool <BOARD_HOST>:$cdir/   # after mkdir -p $cdir"
        echo "DRY board\$ $cdir/snvs_lpgpr; rm -rf $cdir; test ! -e $cdir   # LPGPR0..3 read once, nothing written"
        echo "DRY host\$ row and $OUT/table-collect.tsv, ${run#"$OUT"/}/collect.txt"
        return 0
    fi
    [ -x "$tool" ] || die "no snvs_lpgpr at $tool (build it on the worker: driver/tools/kexec-zephyr/README.md)"
    # 1. the board, read only: lease, crash image, uptime
    h0=$(date +%s)
    st=$(timeout 60 "${ssh[@]}" "$BOARD_HOST" \
        "e=\$(sed -n 's/^expires=//p' /tmp/yakogl-board.lease 2>/dev/null); echo \${e:-0}; date +%s; cat /sys/kernel/kexec_crash_loaded; cut -d. -f1 /proc/uptime" \
        < /dev/null 2> >(hide >&2)) || die "the board did not answer the read (ssh); nothing was changed" 3
    h1=$(date +%s)
    # shellcheck disable=SC2086  # four words
    set -- $st
    [ $# = 4 ] && [[ "$1$2$3$4" =~ ^[0-9]+$ ]] || die "the board's read is not four numbers: $(tr '\n' ' ' <<< "$st" | hide)" 3
    lease_exp=$1 bnow=$2 crash=$3 up=$4
    [ "$lease_exp" -le "$bnow" ] || die "refused: the board is leased to another run (until $lease_exp, now $bnow on its clock)" 3
    [ "$crash" = 0 ] || die "refused: a crash image is loaded on the board (kexec_crash_loaded $crash): a run is under way" 3
    # the boot's start on this host's clock (the uptime is the board's own monotonic count)
    boot=$(((h0 + h1) / 2 - up))
    dt=$((boot - nt))
    [ "$dt" -ge -60 ] || die "refused: the board's boot began ${dt#-}s before the jump: it did not reboot since (no record of this run)" 3
    [ "$dt" -le "$win" ] || die "refused: the board's boot began ${dt}s after the jump, past ${win}s: a later boot, another jump may have rewritten the record" 3
    # 2. the record: the tool to the tmpfs, one read, the copy removed
    timeout 60 "${ssh[@]}" "$BOARD_HOST" "mkdir -p $cdir" < /dev/null 2> >(hide >&2) || die "cannot create $cdir on the board" 3
    timeout 120 "${scp[@]}" "$tool" "$BOARD_HOST:$cdir/snvs_lpgpr" < /dev/null 2> >(hide >&2) || die "scp of snvs_lpgpr failed" 3
    l=$(timeout 60 "${ssh[@]}" "$BOARD_HOST" "$cdir/snvs_lpgpr; rm -rf $cdir; test ! -e $cdir && echo removed" < /dev/null 2> >(hide >&2))
    grep -qx removed <<< "$l" || echo "x2-glmark2-scenes: collect: $cdir may be left on the board's tmpfs (it goes with the next reboot)" >&2
    words=$(sed -n 's/^0x303700[9][048c]: 0x\([0-9a-f]\{8\}\)$/\1/p' <<< "$l" | xargs)
    # shellcheck disable=SC2086  # four words
    set -- $words
    [ $# = 4 ] || die "cannot read the SNVS LPGPR words (snvs_lpgpr printed: $(tr '\n' ' ' <<< "$l" | hide))" 3
    w0=$2 w1=$3 w2=$4
    words="$w0 $w1 $w2" dec=- ms=-
    if [ "$words" = "$rec0" ]; then
        vline="x2-glmark2-scenes collect $name rc=4 verdict=cleared record=$w0,$w1,$w2 boot_after_jump=${dt}s (the cleared record: the image wrote none; kexec-dev: a development run, never a row)"
        rc=4
    else
        dec=$(ytools record --words 3 $w0 $w1 $w2 2> /dev/null | tr '\n' ' ' | sed 's/ *$//')
        [ -n "$dec" ] || dec=-
        if [[ $dec =~ page\ ([0-9]+):\ ([0-9]+)\ ([0-9]+)\ ([0-9]+)\ ([0-9]+) ]]; then
            dec="page ${BASH_REMATCH[1]}: v0=${BASH_REMATCH[2]} v1=${BASH_REMATCH[3]} v2=${BASH_REMATCH[4]} v3=${BASH_REMATCH[5]}"
            if [ "${BASH_REMATCH[1]}" = 0 ] && [ -n "$sel" ]; then
                v1=${BASH_REMATCH[3]}
                ms=$(printf '%d.%03d' $((v1 / 1000)) $((v1 % 1000)))
            fi
        fi
        vline="x2-glmark2-scenes collect $name rc=0 verdict=collected record=$w0,$w1,$w2 boot_after_jump=${dt}s (kexec-dev: a development run, never a row)"
        if [ -n "$sel" ] && [ "$((16#$w0))" != "$((0x594b0c00 | (sel & 0xff)))" ]; then
            vline="x2-glmark2-scenes collect $name rc=4 verdict=not_this_page record=$w0,$w1,$w2 boot_after_jump=${dt}s (w0 is not the PERF page of SEL=$sel; kexec-dev: a development run, never a row)"
            rc=4 dec=- ms=-
        fi
    fi
    local row
    row=$(printf '%s\t' "$rscene" "$SHORT$TAG" "$label" "$vline" "$words" "$dec" "$ms" | sed 's/\t$//')
    printf '%s\n' "$row" >> "$OUT/table-collect.tsv"
    {
        echo "collected=$(date '+%F %T')"
        echo "board_measured=Armadillo-X2 (i.MX 8M Plus, GC7000UL), stands in for the Verdin iMX8MP"
        echo "jump_t_reboot=$nt"
        echo "boot_after_jump=${dt}s"
        echo "uptime=${up}s"
        echo "lpgpr0=$1"
        echo "record=$words"
        echo "rec0=$rec0"
        echo "board_sh_verdict=$(sed -n 's/^verdict: //p' "$run/INDEX.txt" 2> /dev/null | tail -1)"
        echo "verdict=$vline"
        echo "row=${row//$'\t'/\\t}"
    } | hide > "$run/collect.txt"
    printf 'scene\tcommit\tselector\tverdict line\trecord words\tdecoded\tms/frame\n'
    printf '%s\n' "$row"
    return $rc
}
if [ "$COLLECT" = 1 ]; then
    collect_main
    exit $?
fi
[ -n "${ZEPHYR_WS:-}" ] || die "set ZEPHYR_WS to the west workspace"
[ -n "${GLMARK2_SRC:-}" ] || die "set GLMARK2_SRC to the glmark2 checkout"

# ---- the commit: on origin/main, or refused ----------------------------------
SHA=$(git -C "$REPO" rev-parse --verify -q "$COMMIT^{commit}") || die "no commit $COMMIT in $REPO" 3
git -C "$REPO" rev-parse --verify -q "$MAIN_REF^{commit}" > /dev/null ||
    die "no $MAIN_REF in $REPO: cannot show that $COMMIT is on it" 3
git -C "$REPO" merge-base --is-ancestor "$SHA" "$MAIN_REF" ||
    die "refused: $SHA is not an ancestor of $MAIN_REF (only images from a commit on main run on the board)" 3
SHORT=$(git -C "$REPO" rev-parse --short=8 "$SHA")
SRC=$REPO
if [ "$SHA" = "$(git -C "$REPO" rev-parse HEAD)" ]; then
    git -C "$REPO" diff --quiet HEAD -- ||
        die "refused: tracked changes in $REPO; the image would not be the commit $SHORT" 3
fi

mkdir -p "$OUT" || die "cannot create $OUT"
OUT=$(cd "$OUT" && pwd)
if [ "$SHA" != "$(git -C "$REPO" rev-parse HEAD)" ]; then
    SRC=$OUT/tree-$SHORT
    [ -e "$SRC" ] || git -C "$REPO" worktree add --detach -q "$SRC" "$SHA" || die "cannot check out $SHORT"
fi

PAGE4=0
if git -C "$REPO" show "$SHA:driver/samples/zephyr/glmark2/src/gm_perf_page.h" 2> /dev/null |
    grep -Eq '^#define[[:space:]]+GM_PERF_PAGES[[:space:]]+[5-9]'; then PAGE4=1; fi
SELS=("" 0x1000 0x1001 0x1003)
[ "$PAGE4" = 1 ] && SELS+=(0x1004)

# ---- one image a scene ---------------------------------------------------------
build_image() {
    local scene=$1 b=$OUT/build/$1$DSUF mods
    mods=$("${X2SC_MODULES_SH:-$HERE/zephyr-modules.sh}" "$ZEPHYR_WS") || die "zephyr-modules.sh failed"
    mkdir -p "$OUT/build"
    (cd "$ZEPHYR_WS" && "$WEST" build -p always -b "$ZBOARD" -d "$b" "$SRC/driver/samples/zephyr/glmark2" -- \
        "-DZEPHYR_MODULES=$mods" "-DGLMARK2_SRC=$GLMARK2_SRC" \
        "-DCONFIG_GLMARK2_ARGS=\"-b $scene\"" ${CONFS[@]+"${CONFS[@]}"}) > "$b.log" 2>&1 < /dev/null ||
        die "build of $scene failed (see $b.log)" 4
    [ -s "$b/zephyr/zephyr.bin" ] || die "build of $scene left no $b/zephyr/zephyr.bin" 4
    grep -aqF "$MARKER" "$b/zephyr/zephyr.bin" ||
        die "refused: the image of $scene has no watchdog marker '$MARKER'" 3
    IMG=$b/zephyr/zephyr.bin
}

ROWS=()
STOP=0
row() { ROWS+=("$(printf '%s\t' "$@")"); }

run_one() {
    local scene=$1 sel=$2 name rc line verdict rec words dec ms v1 label
    label=${sel:-none}
    if [ -n "$sel" ]; then name=${scene//[:=]/_}-p$((sel & 0xff)); else name=${scene//[:=]/_}-nosel; fi
    local logdir=$OUT/${scene//[:=]/_}$DSUF
    mkdir -p "$logdir"
    # no NETBOOT_NO_WATCHDOG, no BOARD_UART, whatever the caller exported
    local -a envc=(env -u NETBOOT_NO_WATCHDOG -u BOARD_UART -u SEL)
    [ -n "$sel" ] && envc+=("SEL=$sel")
    local -a dry=()
    [ "$DRY" = 1 ] && dry=(--dry-run)
    "${envc[@]}" "$BOARD_SH" ${dry[@]+"${dry[@]}"} x2 run "$IMG" "$logdir" "$name" < /dev/null > "$logdir/$name.out"
    rc=$?
    line=$(grep -a ' verdict=' "$logdir/$name.out" | tail -1)
    verdict=$(sed -n 's/.* verdict=\([^ ]*\).*/\1/p' <<< "$line")
    rec=$(sed -n 's/.* record=\([^ ]*\).*/\1/p' <<< "$line")
    words=- dec=- ms=-
    if [ -n "$rec" ] && [ "$rec" != absent ]; then
        words=${rec//,/ }
        # shellcheck disable=SC2086  # three hex words
        dec=$(ytools record --words 3 ${words//0x/} 2> /dev/null | tr '\n' ' ' | sed 's/ *$//')
        [ -n "$dec" ] || dec=-
        if [[ $dec =~ page\ ([0-9]+):\ ([0-9]+)\ ([0-9]+)\ ([0-9]+)\ ([0-9]+) ]]; then
            dec="page ${BASH_REMATCH[1]}: v0=${BASH_REMATCH[2]} v1=${BASH_REMATCH[3]} v2=${BASH_REMATCH[4]} v3=${BASH_REMATCH[5]}"
            if [ "${BASH_REMATCH[1]}" = 0 ] && [ -n "$sel" ]; then
                v1=${BASH_REMATCH[3]}
                ms=$(printf '%d.%03d' $((v1 / 1000)) $((v1 % 1000)))
            fi
        fi
    fi
    [ "$DRY" = 1 ] && [ -z "$line" ] && line="(dry-run, rc=$rc)"
    row "$scene" "$SHORT$TAG" "$label" "${line:-no verdict line, rc=$rc}" "$words" "$dec" "$ms"
    case $rc in
    0 | 4) ;;
    *) STOP=$rc ;;
    esac
}

for scene in "${SCENES[@]}"; do
    build_image "$scene"
    for sel in "${SELS[@]}"; do
        run_one "$scene" "$sel"
        [ "$STOP" = 0 ] || break 2
    done
done

# ---- the table -----------------------------------------------------------------
{
    printf 'scene\tcommit\tselector\tverdict line\trecord words\tdecoded\tms/frame\n'
    printf '%s\n' "${ROWS[@]}" | sed 's/\t$//'
} | tee "$OUT/table.tsv"

case $STOP in
0) exit 0 ;;
3) echo "x2-glmark2-scenes: a run was refused, stopped (nothing was retried)" >&2; exit 3 ;;
5 | 6) echo "x2-glmark2-scenes: the board did not come back (rc $STOP): stopped, no retry; it needs a person" >&2; exit 5 ;;
*) echo "x2-glmark2-scenes: board.sh failed (rc $STOP): stopped, no retry" >&2; exit "$STOP" ;;
esac
