#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The common set's images for one board: one Zephyr image per row of
# tools/cts/common-tree.txt, from this checkout as it is.
#
#   tools/cts/common-images.sh [--dry-run] [--cases LIST] [--pipe] <am62p|pi4|reterminal|pi5|imx8mp> <table> <img-dir> [LABEL...]
#
# <table>    common-tree.txt's form: "# image <LABEL>: ..." and then one line
#            naming what to build (glmark2, gl_test).
# <img-dir>  one west build directory per row, <img-dir>/<LABEL>/, so the
#            image is <img-dir>/<LABEL>/zephyr/zephyr.bin: the layout
#            tools/board.sh tree reads with TREE_IMAGE_DIR=<img-dir>. A build
#            directory is reused when it is complete: it holds the marker
#            <LABEL>/.complete, which this script writes last, with this
#            checkout's HEAD and a hash of the row's cmake arguments (so of
#            --cases and --pipe), and the image's sha256 in it still matches
#            (the row is reported again from the marker, nothing is built). A
#            directory without the marker is an interrupted build and is
#            rebuilt from scratch. A complete one from another commit or built
#            with other arguments is refused (rc=exists), never reused: use
#            another <img-dir>. After each image
#            the line "<LABEL> rc=<rc> sha256=<hash or none> build=<ids>" goes
#            to <img-dir>/<LABEL>.built, the file board.sh tree waits for, so a
#            tree can start while later images still build.
# LABEL...   build only these rows (all when none).
# --cases LIST  the gl_test rows run just these cases (comma-separated case
#            numbers of driver/tools/pvrlab/gl_test.c, in order, on one
#            context) instead of the sample's default list: am62p
#            CONFIG_GL_TEST_CASES=LIST; pi4 CONFIG_V3D_GL_TEST_CASE=N for one
#            case (a fresh context), else CONFIG_V3D_GL_TEST_CASES=LIST. The
#            i.MX8MP's gl_test has no list option: refused there. A list of
#            one number is not a list: it becomes CONFIG_V3D_GL_TEST_CASE=N
#            (one case on a fresh context). pi4/reterminal/pi5 refuse a list
#            longer than the image's MAX_CASES (read from its main_*.c). Other
#            rows (glmark2) are unchanged.
# --pipe     compile with gcc's -pipe (-DEXTRA_CFLAGS=-pipe) on every row
# MSAA_FBO=1 (environment): every gl_test row also gets -DEXTRA_CONF_FILE=msaa-fbo.conf
#            (driver/samples/zephyr/gl_test/msaa-fbo.conf: the crate's msaa-fbo
#            feature, GL_MAX_SAMPLES 4, BOARD-UNVERIFIED). Unset or 0: the
#            commands are exactly as without the switch. The argument is part
#            of the row's args hash, so a directory built without it is not
#            reused with it. The i.MX8MP rows are built for the Verdin i.MX8MP,
#            which is away: run i.MX8MP images on the Armadillo-X2 (the x2
#            names of tools/cts/board-stage.sh).
# V3D_GL_TEST_MRT4=1 (environment, pi4, reterminal and pi5 only): every gl_test row also gets
#            -DCONFIG_V3D_GL_TEST_MRT4=y (the image calls v3d_debug_set_draw_targets(4) at
#            startup and case 245 'mrt4' runs; the symbol selects YAKOGL_TEST_KNOBS, see
#            driver/samples/zephyr/gl_test/Kconfig and docs/notes/mrt4-v3d-pvr.md). glmark2 rows
#            never get it. Unset or 0: the commands are exactly as without the switch. The
#            argument is part of the row's args hash, so a directory built without it is
#            refused (rc=exists), not reused. On am62p and imx8mp the script refuses it.
# V3D_GL_TEST_RECORD_AT_S=<s>, V3D_GL_TEST_HOLD_S=<s> (environment, pi4, reterminal and pi5
#            only): every gl_test row also gets -DCONFIG_V3D_GL_TEST_RECORD_AT_S=<s> (the
#            second after boot at which the image prints its record, 'RECORD ... INCOMPLETE'
#            and 'RECORD end', if the case list has not ended; Kconfig default 75) and/or
#            -DCONFIG_V3D_GL_TEST_HOLD_S=<s> (the watchdog's hold, Kconfig range 30..300,
#            default 200). A list with slow cases (25, 26, 90, 124) wants a later deadline.
#            Each is only the digits of a number; the hold must be 30..300 and not below the
#            record deadline (the other value is the Kconfig default when not given). Unset
#            or empty: the commands are exactly as without the knob. The arguments are part
#            of the row's args hash. On am62p and imx8mp the script refuses them.
# PVR_ARM_CONF=<file> (environment, am62p only; set by tools/cts/board-stage.sh
#            am62p common from PVR_ARM): an absolute path to an overlay conf
#            (Kconfig lines) added to the glmark2 and gl_test rows'
#            -DEXTRA_CONF_FILE (after msaa-fbo.conf on gl_test, ';' between).
#            Unset or empty: the commands are exactly as without it.
# --dry-run  print "<LABEL> <sample> <cmake arguments>" per row and build nothing
#            (needs none of the environment below). For a row whose build
#            directory exists it adds "<LABEL>: existing <dir>: reuse|other|
#            interrupted", what a real run would do with it.
#
# What each row builds, per board (the board names are the Zephyr board names
# west takes):
#   glmark2     driver/samples/zephyr/glmark2 (-DGLMARK2_SRC)
#   gl_test     driver/samples/zephyr/gl_test (the board's configuration of the
#               one sample) with its default case list
# and every image of a board gets that board's watchdog self-arm, because
# tools/board.sh refuses an image without its arm line:
#   am62p   CONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y, CONFIG_SOC_AM62PX_A53_FEED_INHERITED_WDT=n
#           ("rti_arm: armed"; the board layer implies the first, but gl_test's
#           board .conf turns the inherited feeder on, which the self-arm excludes)
#   imx8mp  CONFIG_GC_BOARD_WDOG_SELF_ARM=y ("gc_wdog_arm: armed"; selected by
#           the board layer, not by gl_test)
#   pi4, pi5  nothing ("board: PM watchdog resets", rpi_wdog.c, always built;
#           the Pi 5's gl_test case list is V3D_GL_TEST_CASES, as the Pi 4's).
#           pi5 adds -DYAKOGL_WERROR=ON to every row: the build line of the
#           board71 gl_test record (west build -p always -b rpi_5 ...
#           -DYAKOGL_WERROR=ON; the 7.1 table, gpu-v3d71, is the board conf's)
# An image that has neither its board's arm line nor the board layer's
# ("board: watchdog armed", tools/board.sh NEW_MARKER) is reported rc=no_marker:
# board.sh would refuse it at the board. On the AM62P and the Pi 4 an image
# without the printf format of a build line ("<name>: build ...%s") is reported
# rc=no_build_line: its console would not say which build ran.
#
# Environment (nothing defaults to a path on one machine):
#   ZEPHYR_WS        the west workspace ($ZEPHYR_WS/zephyr is ZEPHYR_BASE)
#   WEST_VENV        optional: a venv whose bin/ holds west
#   ZEPHYR_SDK_INSTALL_DIR, RUSTUP_TOOLCHAIN as for any sample with Rust in it
#   GLMARK2_SRC      the glmark2 checkout the glmark2 sample pins (its CMakeLists)
#   am62p: driver/src/fw/pvr_fw_blob.h in this checkout (driver/tools/mkfwblob.sh,
#          gitignored, never committed). When it is missing and PVR_FW_BLOB names
#          a readable file, that file is copied there before the first build
#          (as tools/land.sh does); an existing header is never overwritten.
#          With neither, the AM62P run stops before any build with one error
#          naming PVR_FW_BLOB. Other boards ignore both.
#   PVR_FW_BLOB      am62p: path of a generated pvr_fw_blob.h (see above)
#
#   tools/cts/common-images.sh --place-fw-blob <checkout>
#              only the AM62P firmware-header step above, on <checkout>
#              (no Zephyr; tools/cts/common-images-fw-blob-selftest.sh)
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/../.." && pwd)
die() { echo "common-images: $*" >&2; exit 2; }
# place_fw_blob CHECKOUT: make CHECKOUT/driver/src/fw/pvr_fw_blob.h exist for an
# AM62P build. An existing header is kept as it is; a missing one is copied from
# $PVR_FW_BLOB when that names a readable file; else one error naming PVR_FW_BLOB.
place_fw_blob() {
    local dst=$1/driver/src/fw/pvr_fw_blob.h src=${PVR_FW_BLOB:-}
    if [ -e "$dst" ]; then
        [ -f "$dst" ] && [ -r "$dst" ] || die "$dst exists but is not a readable file"
        return 0
    fi
    [ -n "$src" ] || die "driver/src/fw/pvr_fw_blob.h missing and PVR_FW_BLOB is not set: set PVR_FW_BLOB to a generated pvr_fw_blob.h (driver/tools/mkfwblob.sh; never commit it)"
    [ -f "$src" ] && [ -r "$src" ] || die "driver/src/fw/pvr_fw_blob.h missing and PVR_FW_BLOB=$src is not a readable file"
    mkdir -p "${dst%/*}" || die "cannot create ${dst%/*}"
    # -n: never overwrite, even if the header appeared meanwhile
    cp -n "$src" "$dst" && [ -s "$dst" ] || die "cannot copy PVR_FW_BLOB=$src to $dst"
    echo "common-images: copied PVR_FW_BLOB=$src to driver/src/fw/pvr_fw_blob.h"
}
if [ "${1:-}" = --place-fw-blob ]; then
    [ $# -eq 2 ] || die "usage: $0 --place-fw-blob <checkout>"
    place_fw_blob "$2"
    exit 0
fi
DRY=0 CASES= PIPE=0
PVR_ARM_CONF=${PVR_ARM_CONF:-}
while [ $# -gt 0 ]; do
    case "$1" in
    --dry-run) DRY=1; shift ;;
    --pipe) PIPE=1; shift ;;
    --cases) [ $# -ge 2 ] || die "--cases needs a list"; CASES=$2; shift 2 ;;
    --cases=*) CASES=${1#--cases=}; shift ;;
    -*) die "unknown option $1" ;;
    *) break ;;
    esac
done
[ -z "$PVR_ARM_CONF" ] || [[ $PVR_ARM_CONF == /* && $PVR_ARM_CONF != *[\;\ ]* ]] || die "PVR_ARM_CONF must be an absolute path without spaces or ';': $PVR_ARM_CONF"
[ -z "$CASES" ] || [[ $CASES =~ ^[0-9]+(,[0-9]+)*$ ]] || die "--cases takes comma-separated case numbers, not '$CASES'"
[ $# -ge 3 ] || die "usage: $0 [--dry-run] [--cases LIST] [--pipe] <am62p|pi4|reterminal|pi5|imx8mp> <table> <img-dir> [LABEL...]"
BOARD=$1 TABLE=$2 OUT=$3
shift 3
[ -z "$PVR_ARM_CONF" ] || [ "$BOARD" = am62p ] || die "PVR_ARM_CONF is for the am62p only"
case "$BOARD" in
am62p)
    ZBOARD=verdin_am62p/am62p54/a53
    ARM=(-DCONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y -DCONFIG_SOC_AM62PX_A53_FEED_INHERITED_WDT=n)
    MARKER='rti_arm: armed' ;;
imx8mp)
    ZBOARD=verdin_imx8mp/mimx8ml8/a53
    ARM=(-DCONFIG_GC_BOARD_WDOG_SELF_ARM=y)
    MARKER='gc_wdog_arm: armed' ;;
pi4 | reterminal)   # a CM4: the Pi 4's images
    ZBOARD=rpi_4b
    ARM=()
    MARKER='board: PM watchdog resets' ;;
pi5)
    ZBOARD=rpi_5
    # the board71 gl_test record's build line (cf5b732e1): -Werror; gpu-v3d71
    # (CONFIG_YAKOGL_GPU_V3D71) comes from the samples' boards/rpi_5.conf
    ARM=(-DYAKOGL_WERROR=ON)
    MARKER='board: PM watchdog resets' ;;   # rpi_wdog.c, shared with the Pi 4
*) die "board must be am62p, pi4, reterminal, pi5 or imx8mp, not '$BOARD'" ;;
esac
[ "${V3D_GL_TEST_MRT4:-}" != 1 ] || case "$BOARD" in pi4 | reterminal | pi5) ;; *) die "V3D_GL_TEST_MRT4=1 is for the V3D boards (pi4, reterminal, pi5), not $BOARD" ;; esac
[ -z "$CASES" ] || [ "$BOARD" != imx8mp ] || die "--cases: gl_test has no case-list option (the i.MX8MP)"
# a list longer than the image parses is refused at boot (after about 7 minutes): refuse it here.
# The limit is MAX_CASES of the board's image source; am62p's main has a literal 64, no macro.
if [ -n "$CASES" ]; then
    case "$BOARD" in pi4 | reterminal) CSRC=main_rpi4.c ;; pi5) CSRC=main_rpi5.c ;; *) CSRC= ;; esac
    if [ -n "$CSRC" ]; then
        MAXC=$(sed -n 's/^#define MAX_CASES[[:space:]]\{1,\}\([0-9]\{1,\}\).*/\1/p' "$REPO/driver/samples/zephyr/gl_test/src/$CSRC")
        [[ $MAXC =~ ^[0-9]+$ ]] || die "cannot read MAX_CASES from driver/samples/zephyr/gl_test/src/$CSRC"
        NCASES=$(tr ',' '\n' <<<"$CASES" | wc -l)
        [ "$NCASES" -le "$MAXC" ] || die "--cases has $NCASES entries; the $BOARD gl_test image takes at most $MAXC (MAX_CASES in $CSRC): split the list"
    fi
fi
# the record deadline and the watchdog hold of the V3D gl_test image (Kconfig defaults 75 and 200)
REC_AT=${V3D_GL_TEST_RECORD_AT_S:-} HOLD=${V3D_GL_TEST_HOLD_S:-}
if [ -n "$REC_AT$HOLD" ]; then
    case "$BOARD" in pi4 | reterminal | pi5) ;; *) die "V3D_GL_TEST_RECORD_AT_S and V3D_GL_TEST_HOLD_S are for the V3D boards (pi4, reterminal, pi5), not $BOARD" ;; esac
    [ -z "$REC_AT" ] || [[ $REC_AT =~ ^[0-9]+$ ]] || die "V3D_GL_TEST_RECORD_AT_S must be a number of seconds, not '$REC_AT'"
    [ -z "$HOLD" ] || [[ $HOLD =~ ^[0-9]+$ ]] || die "V3D_GL_TEST_HOLD_S must be a number of seconds, not '$HOLD'"
    [ -z "$HOLD" ] || { [ $((10#$HOLD)) -ge 30 ] && [ $((10#$HOLD)) -le 300 ]; } || die "V3D_GL_TEST_HOLD_S must be 30..300 (the Kconfig range), not '$HOLD'"
    [ -z "$REC_AT" ] || REC_AT=$((10#$REC_AT))
    [ -z "$HOLD" ] || HOLD=$((10#$HOLD))
    if [ -n "$REC_AT$HOLD" ] && [ "${REC_AT:-75}" -gt "${HOLD:-200}" ]; then
        die "V3D_GL_TEST_RECORD_AT_S (${REC_AT:-75} s) is after V3D_GL_TEST_HOLD_S (${HOLD:-200} s): the watchdog would end the image first"
    fi
fi
NEW_MARKER='board: watchdog armed'
# the printf format of the build line the image prints first ("sample: build
# tree=%s ..." from the board layer's sample_glue.c, "v3d_gl_test: build %s", a log prefix the Pi 4 sample keeps),
# the line tools/board.sh's boot_build reads from the console; the i.MX8MP has
# no UART, so no line could reach a record there and the check is skipped
BUILD_FMT='[A-Za-z0-9_]+: build (tree=)?%s'
[ -f "$TABLE" ] || die "no table $TABLE"

# rows: "<LABEL>\t<what>" per row, in file order (board.sh tree_rows' label rule;
# a row without a label is refused: board.sh would name it img<N>-<tag>)
rows() {
    awk '/^# image [A-Za-z0-9]+:/ { l = $3; sub(/:$/, "", l); next }
         /^[[:space:]]*(#|$)/ { next }
         { if (l == "") { print "common-images: a row without a label: " $0 > "/dev/stderr"; exit 1 }
           print l "\t" $1; l = "" }' "$TABLE"
}
selected() {
    local want=" $* " l w
    rows | while IFS=$'\t' read -r l w; do
        { [ $# -eq 0 ] || [[ $want == *" $l "* ]]; } && printf '%s\t%s\n' "$l" "$w"
    done
}
# row_args WHAT: sets SAMPLE and ARGS (the row's cmake arguments, the board's arm included)
row_args() {
    ARGS=("-DYAKOGL_DIR=$REPO" "${ARM[@]}")
    if [ "$PIPE" = 1 ]; then ARGS+=("-DEXTRA_CFLAGS=-pipe"); fi
    case "$1" in
    glmark2) SAMPLE=glmark2; ARGS+=("-DGLMARK2_SRC=${GLMARK2_SRC:-<GLMARK2_SRC>}")
        [ -z "$PVR_ARM_CONF" ] || ARGS+=("-DEXTRA_CONF_FILE=$PVR_ARM_CONF") ;;
    gl_test) SAMPLE=gl_test
        if [ "${MSAA_FBO:-}" = 1 ] && [ -n "$PVR_ARM_CONF" ]; then ARGS+=("-DEXTRA_CONF_FILE=msaa-fbo.conf;$PVR_ARM_CONF")
        elif [ "${MSAA_FBO:-}" = 1 ]; then ARGS+=("-DEXTRA_CONF_FILE=msaa-fbo.conf")
        elif [ -n "$PVR_ARM_CONF" ]; then ARGS+=("-DEXTRA_CONF_FILE=$PVR_ARM_CONF"); fi
        if [ "${V3D_GL_TEST_MRT4:-}" = 1 ]; then ARGS+=("-DCONFIG_V3D_GL_TEST_MRT4=y"); fi
        if [ -n "$REC_AT" ]; then ARGS+=("-DCONFIG_V3D_GL_TEST_RECORD_AT_S=$REC_AT"); fi
        if [ -n "$HOLD" ]; then ARGS+=("-DCONFIG_V3D_GL_TEST_HOLD_S=$HOLD"); fi
        if [ -n "$CASES" ]; then
            case "$BOARD" in
            am62p) ARGS+=("-DCONFIG_GL_TEST_CASES=\"$CASES\"") ;;
            pi4 | reterminal | pi5) if [[ $CASES == *,* ]]; then ARGS+=("-DCONFIG_V3D_GL_TEST_CASES=\"$CASES\"")
                 else ARGS+=("-DCONFIG_V3D_GL_TEST_CASE=$CASES"); fi ;;
            esac
        fi ;;
    *) return 1 ;;
    esac
    return 0
}

HEAD_ID=$(git -C "$REPO" rev-parse HEAD 2>/dev/null || echo unknown)
# args_key: a hash of the row's cmake arguments (ARGS, set by row_args), so a
# build directory made with other arguments (another --cases, --pipe) is told apart
args_key() { printf '%s\n' "${ARGS[@]}" | sha256sum | cut -d' ' -f1; }
# marker_field NAME DIR: a field of DIR/.complete, "head=<HEAD> args=<key> sha256=<hash> build=<ids>"
marker_field() { tr ' ' '\n' < "$2/.complete" 2> /dev/null | sed -n "s/^$1=//p"; }
# existing_state DIR: interrupted (no .complete), reuse (complete at this HEAD
# with this row's arguments, and the image still matches its hash) or other.
# Needs row_args to have run for the row.
existing_state() {
    if [ ! -s "$1/.complete" ]; then echo interrupted
    elif [ "$(marker_field head "$1")" = "$HEAD_ID" ] && [ "$HEAD_ID" != unknown ] &&
        [ "$(marker_field args "$1")" = "$(args_key)" ] && [ -s "$1/zephyr/zephyr.bin" ] &&
        [ "$(sha256sum "$1/zephyr/zephyr.bin" | cut -d' ' -f1)" = "$(marker_field sha256 "$1")" ]; then echo reuse
    else echo other; fi
}

rows > /dev/null || exit 2
if [ "$DRY" = 1 ]; then
    selected "$@" | while IFS=$'\t' read -r l w; do
        row_args "$w" || { echo "$l: '$w' is not glmark2 or gl_test"; continue; }
        echo "$l $SAMPLE -b $ZBOARD ${ARGS[*]}"
        # an existing build directory: what a real run would do with it
        [ ! -e "$OUT/$l" ] || echo "$l: existing $OUT/$l: $(existing_state "$OUT/$l")"
    done
    exit 0
fi

# the AM62P firmware header first: its error is the one a fresh clone meets
if [ "$BOARD" = am62p ]; then
    place_fw_blob "$REPO"
fi
: "${ZEPHYR_WS:?set ZEPHYR_WS to the west workspace (it holds zephyr/)}"
[ -d "$ZEPHYR_WS/zephyr" ] || die "$ZEPHYR_WS/zephyr does not exist"
[ -n "${WEST_VENV:-}" ] && PATH=$WEST_VENV/bin:$PATH
command -v west > /dev/null || die "west not on PATH (set WEST_VENV)"
# each input a selected row needs, checked before the first build
need=$(selected "$@" | cut -f2 | sort -u)
if grep -qx glmark2 <<<"$need" && [ ! -f "${GLMARK2_SRC:-}/src/default-benchmarks.h" ]; then
    die "set GLMARK2_SRC to the glmark2 checkout (driver/samples/zephyr/glmark2/CMakeLists.txt)"
fi
export ZEPHYR_BASE=$ZEPHYR_WS/zephyr
MODS=$("$HERE/zephyr-modules.sh" "$ZEPHYR_WS") || die "zephyr-modules.sh failed"
mkdir -p "$OUT" || die "cannot create $OUT"
OUT=$(cd "$OUT" && pwd)
echo "common-images: build $(git -C "$REPO" describe --always --dirty 2>/dev/null || echo unknown) ($(git -C "$REPO" rev-parse HEAD 2>/dev/null || echo unknown)) board $BOARD"

fails=0
while IFS=$'\t' read -r l w; do
    B=$OUT/$l
    if ! row_args "$w"; then
        echo "$l rc=unknown_row sha256=none build=none" | tee "$OUT/$l.built"
        fails=$((fails + 1)); continue
    fi
    if [ -e "$B" ]; then
        case $(existing_state "$B") in
        interrupted)
            echo "common-images: $l: $B is an interrupted build (no .complete), rebuilt"
            rm -rf "$B" "$B.log" "$OUT/$l.built" ;;
        reuse)
            echo "common-images: $l: $B is complete at this commit with these arguments, reused"
            echo "$l rc=0 sha256=$(marker_field sha256 "$B") build=$(marker_field build "$B")" | tee "$OUT/$l.built"
            continue ;;
        *)
            echo "$l: $B exists from another commit or with other arguments, or changed since, not reused" >&2
            echo "$l rc=exists sha256=none build=none" | tee "$OUT/$l.built"
            fails=$((fails + 1)); continue ;;
        esac
    fi
    (cd "$ZEPHYR_WS" && west build -p always -b "$ZBOARD" -d "$B" "$REPO/driver/samples/zephyr/$SAMPLE" -- \
        "-DZEPHYR_MODULES=$MODS" "${ARGS[@]}") > "$B.log" 2>&1 < /dev/null
    rc=$? sha=none ids=none
    bin=$B/zephyr/zephyr.bin
    if [ "$rc" = 0 ] && [ -s "$bin" ]; then
        sha=$(sha256sum "$bin" | cut -d' ' -f1)
        # the build ids board.sh's image_build reads from the same build.ninja
        ids=$(grep -oE '(YAKOGL_SAMPLE_TREE|YAKOGL_SAMPLE_TABLE|V3D_BUILD|GC_BUILD_STAMP)=\\"[^\\"]*' "$B/build.ninja" |
            sed 's/\\"//' | sort -u | paste -sd, -)
        if ! grep -aqF "$MARKER" "$bin" && ! grep -aqF "$NEW_MARKER" "$bin"; then rc=no_marker
        elif [ "$BOARD" != imx8mp ] && ! grep -aqE "$BUILD_FMT" "$bin"; then rc=no_build_line; fi
    elif [ "$rc" = 0 ]; then
        rc=no_image
    fi
    if [ "$rc" = 0 ]; then
        echo "head=$HEAD_ID args=$(args_key) sha256=$sha build=${ids:-none}" > "$B/.complete"
    else
        fails=$((fails + 1))
    fi
    echo "$l rc=$rc sha256=$sha build=${ids:-none}" | tee "$OUT/$l.built"
done < <(selected "$@")
echo "common-images: $fails row(s) not built"
[ "$fails" = 0 ]
