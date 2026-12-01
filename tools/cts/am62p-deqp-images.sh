#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Stage 2 of dEQP-GLES2 on Zephyr, Verdin AM62P: one driver/samples/zephyr/deqp
# image per line of a filter file, from this checkout as it is.
#
#   ZEPHYR_WS=... DEQP_WORK=... \
#       tools/cts/am62p-deqp-images.sh [--dry-run] <filters.txt> <out-dir> [tag]
#
# <filters.txt>  one image per line: the value of CONFIG_DEQP_CASE, i.e. dEQP's
#                --deqp-case, comma-separated patterns, for example
#                  dEQP-GLES2.functional.texture.size.*
#                Blank lines and lines starting with '#' are skipped.
#                tools/cts/am62p-full-tree.txt is the whole GLES2 tree in 17.
#                A line preceded by "# image <LABEL>:" (the form of
#                pi4-full-tree.txt and baseline-tree.txt) is built into
#                <out-dir>/<LABEL> and its verdict also goes to
#                <out-dir>/<LABEL>.built ("<LABEL> rc=<rc> sha256=<prefix>"),
#                which is what tools/board.sh looks for with such a label.
#                A marker "(with DEQP_GL_CONFIG_NAME=<name>)" on that line
#                builds the image with -DCONFIG_DEQP_GL_CONFIG_NAME="<name>",
#                dEQP's --deqp-gl-config-name: tools/cts/am62p-ms4-tree.txt's
#                MS4 row is rgba8888d24s8ms4, the 4x multisampled config the
#                multisample.* group needs (the other groups run on the
#                single-sampled one). Every other image gets an explicit empty
#                name, so a DEQP_GL_CONFIG_NAME left in the environment
#                (the Kconfig default reads it) cannot turn a sweep image
#                into a multisample one.
#                A marker "(with CONFIG_PVR_DEQP_MRT4=y)" on that line (tools/cts/am62p-pixel-cases.txt
#                rows PQ1 and PN1) builds the image with -DCONFIG_PVR_DEQP_MRT4=y, the
#                four-draw-buffer knob (driver/samples/zephyr/deqp/Kconfig); --dry-run
#                shows it as [CONFIG_PVR_DEQP_MRT4=y]. A row without the marker is built as before.
# <out-dir>      build directories go to <out-dir>/img<N>-<tag> (or <LABEL>)
# [tag]          defaults to the checkout's short hash
# --dry-run      print "<N> <dir name> <filter>" per image and build nothing
#                (needs none of the environment below)
# mustpass       with DEQP_MODULE=gles3 every row's patterns are replaced by the names
#                of the cases of tools/cts/gles3-mustpass.txt (MUSTPASS=<file> to name
#                another) that they match, so an image never compiles in or runs a
#                case outside the mustpass list. A case outside it can end a slice:
#                texture.units.all_units.only_cube.1 (not in the mustpass list) hits a
#                ResourceError (the unit-0..N cube set needs more than the 64 MiB C
#                heap), which on the AM62P stopped tree row 40 (img41, texture.vertex)
#                and left 174 mustpass cases without a result; no mustpass case needs
#                more than 64 MiB (the largest, all_units.only_cube.0, takes 59 MiB and
#                passes). A row that matches no mustpass case is refused. The name list
#                is longer than one argument may be, so it reaches the build as a
#                Kconfig fragment (EXTRA_CONF_FILE), not as a -D.
#                --dry-run prints the expanded list; --cases prints "<N> <case>" per case.
# TREE_ROWS      optional, as for tools/board.sh tree: 3,5-9 builds (and prints)
#                only those rows, counted from 0, so image N is row N-1 and
#                TREE_ROWS=7-16 is images 8-17. This is how an interrupted
#                sweep resumes: name the rows that have no "<dir name>.built"
#                (or "img<N> rc=0") yet, and append to <out-dir>/build.out
#                (">>") so the finished rows stay in it. A finished image
#                directory is rebuilt, never reused (west build -p always).
#
# Prints "img<N> rc=<rc> bin=<sha256 prefix>" per image (redirect stdout to
# <out-dir>/build.out), the line
# tools/board.sh am62p tree waits for (TREE_IMAGE_DIR), so a tree can start on image 1 while the
# later ones build. The build log of image N is <out-dir>/<dir name>.log.
#
# Needs (all from the environment; nothing is defaulted to a path on one
# machine):
#   ZEPHYR_WS     the west workspace: $ZEPHYR_WS/zephyr is ZEPHYR_BASE and
#                 $ZEPHYR_WS/modules/fs/fatfs the FatFs module
#   (CLUSTER_DIR is no longer used: the A53 board, SoC and the DSS/DSI/TISCI
#   drivers are in driver/. The module list comes from zephyr-modules.sh, which
#   leaves out a checkout of the full platform the workspace may still carry.)
#   DEQP_WORK     stage 1's output (tools/cts/cts-build-zephyr.sh WORK=):
#                 $DEQP_WORK/cts and $DEQP_WORK/build
#   ZEPHYR_TOOLCHAIN_VARIANT  (default zephyr) and the Zephyr SDK the
#                 workspace uses, found the usual way (ZEPHYR_SDK_INSTALL_DIR
#                 or the SDK's cmake package registration)
#   WEST_VENV     optional: a Python venv whose bin/ holds west; prepended to
#                 PATH when set
#   DEQP_MODULE   gles2 (default) or gles3: the dEQP package. gles3 needs a
#                 stage 1 built with MODULE=gles3 as DEQP_WORK, and builds
#                 the images with CONFIG_DEQP_REPORT_ES2=n (the context
#                 reports ES 3.0)
#   PVR_DEQP_MRT4  optional, 1: -DCONFIG_PVR_DEQP_MRT4=y for every image, as if each
#                 row carried the "(with CONFIG_PVR_DEQP_MRT4=y)" marker (unset or 0:
#                 only the marked rows get it); --dry-run shows it too
#   DEQP_PVR_NATIVE_3D  optional, 0 or 1: -DCONFIG_DEQP_PVR_NATIVE_3D=<v> for every
#                 image (unset: the Kconfig default -1, the library's default)
#   DEQP_PVR_NATIVE_ARRAY  optional, 0 or 1: -DCONFIG_DEQP_PVR_NATIVE_ARRAY=<v> for every
#                 image (unset: the Kconfig default -1, the library's default); an int
#                 option, so the value is the number 0 or 1, never y
#   DEQP_PVR_INSTANCE_DIVISOR  optional, 0 or 1: -DCONFIG_YAKOGL_PVR_INSTANCE_DIVISOR=y/n
#                 for every image (unset: the Kconfig default n): the PowerVR
#                 hardware instance divisors (P3, docs/notes/instanceid-per-draw.md,
#                 row "P3 (full path)"; the crate's pvr-instance-divisor feature).
#                 An image built with 1 is checked to keep the symbol in its
#                 resolved .config (check-deqp-images.py --pvr-instance-divisor):
#                 a dropped Kconfig dependency cannot leave a software-path
#                 image under the hardware arm's name.
#   YAKOGL_MSAA_FBO  optional, 0 or 1: -DCONFIG_YAKOGL_MSAA_FBO=n/y for every image
#                 (the crate's msaa-fbo feature: zephyr/Kconfig YAKOGL_MSAA_FBO,
#                 zephyr/CMakeLists.txt, capi/yakogl_capi.cmake). Unset: gles3
#                 images get y (GL_MAX_SAMPLES 4), gles2 images the Kconfig
#                 default n. 0 builds the 1x arm of a gles3 image, 1 the 4x arm
#                 of a gles2 image. The value in use is printed before image 1
#                 as "am62p-deqp-images: YAKOGL_MSAA_FBO=<0|1> (<set|default>)".
#   driver/src/fw/pvr_fw_blob.h in this checkout: generated from the board's
#                 firmware by driver/tools/mkfwblob.sh, never committed
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/../.." && pwd)
die() { echo "am62p-deqp-images: $*" >&2; exit 2; }
DRY=0
[ "${1:-}" = --dry-run ] && { DRY=1; shift; }
[ "${1:-}" = --cases ] && { DRY=2; shift; }
[ $# -ge 2 ] || die "usage: $0 [--dry-run] <filters.txt> <out-dir> [tag]"
FILTERS=$1; OUT=$2; TAG=${3:-$(git -C "$REPO" rev-parse --short=8 HEAD)}
[ -f "$FILTERS" ] || die "no filter file $FILTERS"
# in_rows INDEX SPEC: SPEC like 3,5-9 (empty: every row); tools/board.sh's rule
in_rows() {
    local i=$1 spec=${2:-} part a b parts=()
    [ -z "$spec" ] && return 0
    IFS=, read -ra parts <<<"$spec"
    for part in "${parts[@]}"; do
        a=${part%-*}; b=${part#*-}
        case "$a" in '' | *[!0-9]*) die "TREE_ROWS '$spec' is not like 3,5-9" ;; esac
        case "$b" in '' | *[!0-9]*) die "TREE_ROWS '$spec' is not like 3,5-9" ;; esac
    done
    for part in "${parts[@]}"; do
        a=${part%-*}; b=${part#*-}
        [ "$i" -ge "$a" ] && [ "$i" -le "$b" ] && return 0
    done
    return 1
}
# the rows run in a pipeline subshell, where die would end only the loop: refuse a bad spec here
in_rows 0 "${TREE_ROWS:-}" || :
# rows FILTERS: "<N>\t<dir name>\t<labelled 0|1>\t<render config or ->\t<mrt4 y or ->\t<filter>"
# per image, the label rule of tools/board.sh tree_rows (TREE_IMAGE_DIR)
rows() {
    # m starts as "-": an empty field would collapse under read's IFS=tab and shift the
    # filter into mrt4 (row 1 of an unlabelled table then built MRT4=y with an empty filter)
    awk -v tag="$TAG" '
        BEGIN { m = "-" }
        /^# image [A-Za-z0-9]+:/ { l = $3; sub(/:$/, "", l); c = ""; m = "-"
          if (index($0, "(with CONFIG_PVR_DEQP_MRT4=y)")) m = "y"
          if (match($0, /\(with DEQP_GL_CONFIG_NAME=[A-Za-z0-9_]+\)/)) {
              c = substr($0, RSTART + 6, RLENGTH - 7); sub(/^DEQP_GL_CONFIG_NAME=/, "", c) }
          next }
        /^[[:space:]]*(#|$)/ { next }
        { n++; lab = (l != "") ? l : "img" n "-" tag
          printf "%d\t%s\t%d\t%s\t%s\t%s\n", n, lab, (l != ""), (c != "" ? c : "-"), m, $0; l = ""; c = ""; m = "-" }' "$1"
}
# mustpass_rows: the rows() lines with field 6 narrowed to the mustpass cases it matches
# (gles3 only; the ES 2.0 rows pass through). dEQP's pattern: '*' wildcards, and a name
# without one also covers the cases under it.
MUSTPASS=${MUSTPASS:-$HERE/gles3-mustpass.txt}
mustpass_rows() {
    if [ "${DEQP_MODULE:-gles2}" != gles3 ]; then cat; return; fi
    [ -f "$MUSTPASS" ] || die "no mustpass list $MUSTPASS"
    python3 -I -c '
import re, sys
mp = [l.strip() for l in open(sys.argv[1]) if l.strip() and not l.startswith("#")]
for line in sys.stdin:
    f = line.rstrip("\n").split("\t", 5)
    pats = []
    for p in f[5].split(","):
        pats.append(re.compile("(?:" + ".*".join(map(re.escape, p.split("*"))) + ")(?:\\..*)?\\Z"))
    sel = [c for c in mp if any(r.match(c) for r in pats)]
    if not sel:
        sys.exit("am62p-deqp-images: row %s matches no mustpass case" % f[0])
    f[5] = ",".join(sel)
    print("\t".join(f))
' "$MUSTPASS"
}
if [ "$DRY" = 2 ]; then
    rows "$FILTERS" | mustpass_rows | while IFS=$'\t' read -r n _ _ _ _ filt; do
        in_rows $((n - 1)) "${TREE_ROWS:-}" || continue
        echo "$filt" | tr ',' '\n' | sed "s/^/$n /"
    done
    exit 0
fi
if [ "$DRY" = 1 ]; then
    rows "$FILTERS" | mustpass_rows | while IFS=$'\t' read -r n lab _ conf mrt4 filt; do
        in_rows $((n - 1)) "${TREE_ROWS:-}" || continue
        [ "${PVR_DEQP_MRT4:-0}" != 1 ] || mrt4=y
        out="$n $lab $filt"
        [ "$conf" = - ] || out="$out [DEQP_GL_CONFIG_NAME=$conf]"
        [ "$mrt4" = - ] || out="$out [CONFIG_PVR_DEQP_MRT4=y]"
        echo "$out"
    done
    exit 0
fi
: "${ZEPHYR_WS:?set ZEPHYR_WS to the west workspace (it holds zephyr/ and modules/)}"
[ -n "${CLUSTER_DIR:-}" ] && echo "am62p-deqp-images: CLUSTER_DIR is ignored (the board support is in driver/)" >&2
: "${DEQP_WORK:?set DEQP_WORK to stage 1 output (tools/cts/cts-build-zephyr.sh WORK=)}"
[ -d "$ZEPHYR_WS/zephyr" ] || die "$ZEPHYR_WS/zephyr does not exist"
[ -d "$ZEPHYR_WS/modules/fs/fatfs" ] || die "$ZEPHYR_WS/modules/fs/fatfs does not exist (west update)"
[ -d "$DEQP_WORK/cts" ] && [ -d "$DEQP_WORK/build" ] || die "$DEQP_WORK/cts or /build missing: run stage 1"
[ -f "$REPO/driver/src/fw/pvr_fw_blob.h" ] || \
    die "driver/src/fw/pvr_fw_blob.h missing: generate it with driver/tools/mkfwblob.sh (never commit it)"
[ -n "${WEST_VENV:-}" ] && PATH=$WEST_VENV/bin:$PATH
command -v west >/dev/null || die "west not on PATH (set WEST_VENV)"
for tool in python3 sha256sum git; do
    command -v "$tool" >/dev/null || die "$tool not on PATH"
done
[ -f "$HERE/check-deqp-images.py" ] || die "$HERE/check-deqp-images.py missing"
mkdir -p "$OUT"
OUT=$(cd "$OUT" && pwd)
export ZEPHYR_BASE=$ZEPHYR_WS/zephyr ZEPHYR_TOOLCHAIN_VARIANT=${ZEPHYR_TOOLCHAIN_VARIANT:-zephyr}
MODS=$("$HERE/zephyr-modules.sh" "$ZEPHYR_WS") || die "zephyr-modules.sh failed"
DEQP_MODULE=${DEQP_MODULE:-gles2}
# YAKOGL_MSAA_FBO: MSAA_KCONFIG is the y/n an explicit value asks for (empty: the
# module's own choice below), MSAA what is printed. One -D per image either way.
case "${YAKOGL_MSAA_FBO:-}" in
    '') MSAA_KCONFIG=; MSAA_HOW=default ;;
    0) MSAA_KCONFIG=n; MSAA_HOW=set ;;
    1) MSAA_KCONFIG=y; MSAA_HOW=set ;;
    *) die "YAKOGL_MSAA_FBO must be 0 or 1, not '$YAKOGL_MSAA_FBO'" ;;
esac
case "$DEQP_MODULE" in
    gles2) MODARGS="-DDEQP_MODULE=gles2${MSAA_KCONFIG:+ -DCONFIG_YAKOGL_MSAA_FBO=$MSAA_KCONFIG}"
           MSAA_KCONFIG=${MSAA_KCONFIG:-n} ;;
    # DEQP_REPORT_ES2=n only drops the sample's select: the library's own
    # default (y) must be turned off too, or the image reports ES 2.0 and
    # dEQP-GLES3 dies at its first query (GL_NUM_EXTENSIONS, INVALID_ENUM)
    # CONFIG_YAKOGL_MSAA_FBO=y: the crate's msaa-fbo feature, so the PowerVR reports
    # GL_MAX_SAMPLES 4 (ES 3.0 requires >= 4; state_query, implementation_limits,
    # multisample, fbo.msaa). Only the gles3 images: the ES 2.0 common set is unchanged.
    # YAKOGL_MSAA_FBO=0 builds the 1x arm instead (GL_MAX_SAMPLES 1).
    gles3) MSAA_KCONFIG=${MSAA_KCONFIG:-y}
           MODARGS="-DDEQP_MODULE=gles3 -DCONFIG_DEQP_REPORT_ES2=n -DCONFIG_YAKOGL_REPORT_ES2=n -DCONFIG_YAKOGL_MSAA_FBO=$MSAA_KCONFIG" ;;
    *) die "DEQP_MODULE must be gles2 or gles3, not '$DEQP_MODULE'" ;;
esac
case "${DEQP_PVR_NATIVE_3D:-}" in
    '') ;;
    0 | 1) MODARGS="$MODARGS -DCONFIG_DEQP_PVR_NATIVE_3D=$DEQP_PVR_NATIVE_3D" ;;
    *) die "DEQP_PVR_NATIVE_3D must be 0 or 1, not '$DEQP_PVR_NATIVE_3D'" ;;
esac
case "${DEQP_PVR_NATIVE_ARRAY:-}" in
    '') ;;
    0 | 1) MODARGS="$MODARGS -DCONFIG_DEQP_PVR_NATIVE_ARRAY=$DEQP_PVR_NATIVE_ARRAY" ;;
    *) die "DEQP_PVR_NATIVE_ARRAY must be 0 or 1, not '$DEQP_PVR_NATIVE_ARRAY'" ;;
esac
IDIV=
case "${DEQP_PVR_INSTANCE_DIVISOR:-}" in
    '') ;;
    0) MODARGS="$MODARGS -DCONFIG_YAKOGL_PVR_INSTANCE_DIVISOR=n" ;;
    1) MODARGS="$MODARGS -DCONFIG_YAKOGL_PVR_INSTANCE_DIVISOR=y"; IDIV=y ;;
    *) die "DEQP_PVR_INSTANCE_DIVISOR must be 0 or 1, not '$DEQP_PVR_INSTANCE_DIVISOR'" ;;
esac
[ -f "$DEQP_WORK/build/modules/$DEQP_MODULE/libdeqp-$DEQP_MODULE-package.a" ] || die "$DEQP_WORK has no $DEQP_MODULE stage 1 (cts-build-zephyr.sh MODULE=$DEQP_MODULE)"

case "$MSAA_KCONFIG" in y) MSAA=1 ;; *) MSAA=0 ;; esac
echo "am62p-deqp-images: YAKOGL_MSAA_FBO=$MSAA ($MSAA_HOW)"
unset DEQP_GL_CONFIG_NAME
rows "$FILTERS" | mustpass_rows | while IFS=$'\t' read -r n lab labelled conf mrt4 filt; do
    in_rows $((n - 1)) "${TREE_ROWS:-}" || continue
    B=$OUT/$lab
    [ "$conf" = - ] && conf=
    ROWARGS=
    [ "${PVR_DEQP_MRT4:-0}" != 1 ] || mrt4=y
    # gles3: the mustpass name list is too long for one argument, so it goes as a fragment
    CASEARG="-DCONFIG_DEQP_CASE=\"$filt\""
    if [ "$DEQP_MODULE" = gles3 ]; then
        mkdir -p "$OUT"; printf 'CONFIG_DEQP_CASE="%s"\n' "$filt" > "$B.case.conf"
        CASEARG="-DEXTRA_CONF_FILE=$B.case.conf"
    fi
    [ "$mrt4" = - ] || ROWARGS=-DCONFIG_PVR_DEQP_MRT4=y
    (cd "$ZEPHYR_WS" && west build -p always -b verdin_am62p/am62p54/a53 -d "$B" \
        "$REPO/driver/samples/zephyr/deqp" -- "-DZEPHYR_MODULES=$MODS" \
        -DDEQP_SRC="$DEQP_WORK/cts" -DDEQP_BUILD="$DEQP_WORK/build" $MODARGS $ROWARGS \
        "-DCONFIG_DEQP_GL_CONFIG_NAME=\"$conf\"" \
        "$CASEARG") > "$B.log" 2>&1 < /dev/null && rc=0 || rc=$?
    # the resolved Kconfig must still be a conformance image (the compiler, REPORT_ES2, no
    # precompiled tier, the render config the row asks for); one that is not is not built
    if [ "$rc" = 0 ]; then
        python3 "$HERE/check-deqp-images.py" --config "$B/zephyr/.config" ${conf:+--ms4} \
            $([ "$DEQP_MODULE" = gles3 ] && echo --gles3) ${IDIV:+--pvr-instance-divisor} \
            >> "$B.log" 2>&1 || rc=not-conformance
    fi
    # the resolved .config must keep the arm that was asked for
    if [ "$rc" = 0 ]; then
        if grep -q "^CONFIG_YAKOGL_MSAA_FBO=y" "$B/zephyr/.config"; then got=1; else got=0; fi
        echo "yakogl-msaa-fbo: CONFIG_YAKOGL_MSAA_FBO resolved $got (asked $MSAA)" >> "$B.log"
        [ "$got" = "$MSAA" ] || rc=not-msaa-config
    fi
    # no zephyr.bin (a failed build) makes sha256sum fail; pipefail with set -e would end the sweep
    bin=$(sha256sum "$B/zephyr/zephyr.bin" 2>/dev/null | cut -c1-16) || bin=
    echo "img$n rc=$rc bin=${bin:-none}"
    # an if, not "[ ] &&": as the loop's last command a false test gave the script exit 1
    # before BUILD-EXIT after the last unlabelled row
    if [ "$labelled" = 1 ]; then echo "$lab rc=$rc sha256=${bin:-none}" > "$OUT/$lab.built"; fi
done
echo "BUILD-EXIT"
