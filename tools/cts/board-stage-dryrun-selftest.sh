#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# board-stage-dryrun-selftest.sh -- BOARD_STAGE_DRY_RUN=1 of tools/cts/board-stage.sh
# prints what the real run does and does nothing real. No board, no images, no
# deps layout: the stage runs in a scratch git repository whose board.sh,
# deps-env.sh, image builders, lossy check and ssh are stubs that log each call.
# The image listing is the real am62p-deqp-images.sh --dry-run (pure: it reads
# the table and the mustpass list).
#
#   bash tools/cts/board-stage-dryrun-selftest.sh
#
# Checks:
#   1. am62p gles3 dry run (TREE_ROWS, RUN_BOUND, RETURN_BOUND,
#      DEQP_PVR_NATIVE_3D=1): no stub is called, nothing is written; the
#      board.sh line carries the bounds, BOARD_MUSTPASS, TREE_ROWS and the -n3d1
#      directory; the image listing is scoped to the mustpass and its labels are
#      the img<N>-<TREE_TAG> board.sh resolves under TREE_IMAGE_DIR.
#   2. the real run with the same environment prints the same command lines and
#      calls the image builder and board.sh with exactly that environment.
#   3. the real run without bounds or BOARD_MUSTPASS gives board.sh 900, 240
#      and the GLES3 list; a caller's values are kept.
#   4. a bad TREE_ROWS fails the dry run (the build would refuse it).
#   9. stm32mp257f-dk common: the dry run prints the gl_test and the glmark2
#      build lines (800x600, -Werror) and the run line; the real run (stub
#      west and zephyr-modules.sh) calls west for both images; a missing
#      GLMARK2_SRC stops it before any build; an image without the watchdog
#      marker or outside the runner's load window stops it.
#   6. pi4 gles3: the dry run prints the pi4-deqp-images.sh line (DEQP_MODULE=gles3)
#      and the board.sh pi4 tree line (BOARD_MUSTPASS absolute, TREE_ROWS
#      passed, records/pi4/deqp-gles3-<sha8>), no stub called; the real run
#      calls both with that environment, no BOARD_BOOT; an incomplete stage 1
#      stops with exit 2; pi5 and stm32mp257f-dk gles3 are still refused.
#   7. PVR_ARM on am62p common: the dry run prints the overlay, the -<suffix>
#      build and record directories and the build line with PVR_ARM_CONF; the
#      real run writes the overlay, stage-notes.txt and calls the build with
#      PVR_ARM_CONF; unset the two command lines are the plain ones; bad values
#      and other boards or sets are refused.
#   8. am62p gles3 on a layout with no GLES2 stage 1: a present GLES3 stage 1
#      (sibling or GLES3_WORK) is used; a missing one is built from VK-GL-CTS
#      (exit 2 naming it when that is absent too).
#   5. the dry runs of the other sets (am62p common/deqp/ms4, imx8mp, pi4) stop
#      before the layout, the firmware copy, ssh and any build.
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/../.." && pwd)
SCR=$(mktemp -d "${TMPDIR:-$REPO/build}/board-stage-dryrun.XXXXXX") || exit 2
trap 'rm -rf "$SCR"' EXIT
fails=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fails=$((fails + 1)); }
check() { if eval "$2"; then ok "$1"; else bad "$1"; fi; }

# the scratch repository: the stage, the real tables and listing, stubs
R=$SCR/repo STUB=$SCR/bin LOG=$SCR/calls.log
mkdir -p "$R/tools/cts" "$STUB" "$SCR/work-gles3/cts" "$SCR/work-gles3/build/modules/gles3" "$SCR/work/build"
: > "$SCR/work-gles3/build/modules/gles3/libdeqp-gles3-package.a"
: > "$SCR/fwblob.h"
cp "$HERE/board-stage.sh" "$R/tools/cts/"
cp "$HERE/am62p-deqp-images.sh" "$R/tools/cts/am62p-deqp-images.real.sh"
for f in am62p-gles3-tree.txt pi4-gles3-tree.txt gles3-mustpass.txt am62p-full-tree.txt am62p-ms4-tree.txt; do
    cp "$HERE/$f" "$R/tools/cts/"
done
stub() { # stub PATH NAME: a script that logs its name, the environment it was given and its arguments
    cat > "$1" <<EOF
#!/bin/bash
{ printf '%s' "$2"
  for v in DEQP_MODULE YAKOGL_MSAA_FBO DEQP_PVR_NATIVE_3D DEQP_PVR_NATIVE_ARRAY DEQP_PVR_INSTANCE_DIVISOR DEQP_WORK TREE_ROWS \\
      BOARD_BOOT BOARD_MUSTPASS RUN_BOUND RETURN_BOUND TREE_IMAGE_DIR TREE_TAG PVR_ARM_CONF CTS WORK MODULE; do
      [ -z "\${!v+x}" ] || printf ' %s=%s' "\$v" "\${!v}"
  done
  printf ' --'; printf ' %s' "\$@"; echo; } >> "$LOG"
EOF
    chmod +x "$1"
}
stub "$R/tools/board.sh" board.sh
stub "$R/tools/cts/cts-common.sh" cts-common.sh
stub "$R/tools/cts/imx8mp-deqp-build.sh" imx8mp-deqp-build.sh
stub "$R/tools/cts/pi4-deqp-images.sh" pi4-deqp-images.sh
stub "$STUB/ssh" ssh
stub "$R/tools/cts/am62p-deqp-images.build.sh" am62p-deqp-images.sh
# the image builder: --dry-run is the real listing, a build is the stub
cat > "$R/tools/cts/am62p-deqp-images.sh" <<'EOF'
#!/bin/bash
d=$(dirname "$0")
[ "${1:-}" = --dry-run ] && exec "$d/am62p-deqp-images.real.sh" "$@"
exec "$d/am62p-deqp-images.build.sh" "$@"
EOF
stub "$R/tools/cts/cts-build-zephyr.sh" cts-build-zephyr.sh
printf '#!/bin/bash\necho modules\n' > "$R/tools/cts/zephyr-modules.sh"
# the layout: complete, so a stage that goes past the dry run would go on;
# NOGLES2=<dir> is a layout at <dir> that has no GLES2 stage 1 (check 8)
cat > "$R/tools/cts/deps-env.sh" <<EOF
#!/bin/bash
echo "deps-env.sh \$*" >> "$LOG"
if [ -n "\${NOGLES2:-}" ]; then
    [ "\$1" = --check ] && { echo "missing  DEQP_WORK  \$NOGLES2/deqp-stage1-am62p/build"; exit 1; }
    printf '%s\n' "ZEPHYR_WS=$SCR/ws" "WEST_VENV=" "DEQP_WORK=\$NOGLES2/deqp-stage1-am62p" "PVR_FW_BLOB=$SCR/fwblob.h"
    exit 0
fi
[ "\$1" = --check ] && exit 0
printf '%s\n' "ZEPHYR_WS=$SCR/ws" "WEST_VENV=" "ZEPHYR_SDK_INSTALL_DIR=$SCR/sdk" "DEQP_WORK=$SCR/work" \\
    "PVR_FW_BLOB=$SCR/fwblob.h" "GLMARK2_SRC=$SCR/glmark2" "IMX8MP_OUT=$SCR/imx8mp" "DEQP_STAGE1=$SCR/s1"
EOF
printf '#!/usr/bin/env python3\n' > "$R/tools/cts/board-stage-lossy.py"
chmod +x "$R/tools/cts/"*.sh
(cd "$R" && git init -q && git add -A && git -c user.name=selftest -c user.email=selftest@invalid commit -qm scratch) || exit 2
H8=$(git -C "$R" rev-parse --short=8 HEAD)

# stage ENV... BOARD SET: run board-stage.sh BOARD SET in the scratch repository
# with only ENV (and the stubs first on PATH); output to $OUT, exit status to $RC
stage() {
    local env=("${@:1:$#-2}") args=("${@: -2}")
    : > "$LOG"
    OUT=$(cd "$R" && env -i PATH="$STUB:$PATH" HOME="$SCR" TMPDIR="$SCR" "${env[@]}" bash tools/cts/board-stage.sh "${args[@]}" 2>&1)
    RC=$?
}
# called NAME ARGS VAR=VAL...: the stub NAME was called once with ARGS and saw every VAR=VAL
called() {
    local name=$1 args=$2 line kv; shift 2
    [ "$(grep -c "^$name " "$LOG")" = 1 ] || { echo "  $name called $(grep -c "^$name " "$LOG") times"; return 1; }
    line=$(grep "^$name " "$LOG")
    [ "${line##* -- }" = "$args" ] || { echo "  $line"; return 1; }
    for kv in "$@"; do
        [[ " ${line% -- *} " == *" $kv "* ]] || { echo "  no $kv in: $line"; return 1; }
    done
}
cmdlines() { grep '^board-stage.sh\$ ' <<< "$1" | sed 's/DEQP_WORK=[^ ]*/DEQP_WORK=<w>/'; }
ENV3=(TREE_ROWS=39-45 RUN_BOUND=900 RETURN_BOUND=240 DEQP_PVR_NATIVE_3D=1)
BOARD=(BOARD_HOST=selftest@board.invalid BOARD_UART=bridge.invalid:0 GLES3_WORK="$SCR/work-gles3")
DIR=build/deqp/am62p-gles3-$H8-n3d1

# 1. the gles3 dry run
stage BOARD_STAGE_DRY_RUN=1 "${ENV3[@]}" "${BOARD[@]}" am62p gles3
DRY=$OUT
check "1 gles3 dry run exits 0" '[ "$RC" = 0 ]'
check "1 gles3 dry run calls no stub (board.sh, ssh, deps-env.sh, builders)" '[ ! -s "$LOG" ]'
check "1 gles3 dry run writes nothing (build/, records/, driver/)" '[ ! -e "$R/build" ] && [ ! -e "$R/records" ] && [ ! -e "$R/driver" ]'
check "1 board.sh line carries uboot-mmc, the GLES3 mustpass, the bounds, the -n3d1 directory, the tag and the rows" \
    'grep -qxF "board-stage.sh\$ BOARD_BOOT=uboot-mmc BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt RUN_BOUND=900 RETURN_BOUND=240 TREE_IMAGE_DIR=$DIR TREE_TAG=$H8 TREE_ROWS=39-45 tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt records/am62p/deqp-gles3-$H8-n3d1" <<< "$DRY"'
check "1 image line carries gles3, the native-3D arm, the rows and the resume redirect" \
    'grep -qxF "board-stage.sh\$ DEQP_MODULE=gles3 YAKOGL_MSAA_FBO= DEQP_PVR_NATIVE_3D=1 DEQP_PVR_INSTANCE_DIVISOR= TREE_ROWS=39-45 DEQP_WORK=$SCR/work-gles3 tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt $DIR $H8 >> $DIR/build.out" <<< "$DRY"'
listing=$(grep -E '^  [0-9]+ img' <<< "$DRY")
check "1 listing has the 7 images of rows 39-45, each scoped to the mustpass" \
    '[ "$(grep -c . <<< "$listing")" = 7 ] && [ "$(grep -c "\[mustpass: [0-9]* cases\]$" <<< "$listing")" = 7 ]'
check "1 listed labels are img<N>-<TREE_TAG> of rows 39-45 (what board.sh finds under the -n3d1 directory)" \
    '[ "$(awk "{print \$1, \$2}" <<< "$listing" | paste -sd" ")" = "$(for n in $(seq 40 46); do printf "%s img%s-%s\n" $n $n $H8; done | paste -sd" ")" ]'
check "1 dry run names the bounds and the mustpass" 'grep -qxF "run bound: 900 s  return bound: 240 s  mustpass: tools/cts/gles3-mustpass.txt" <<< "$DRY"'

# 2. the real run with the same environment
stage "${ENV3[@]}" "${BOARD[@]}" am62p gles3
check "2 real run exits 0 (stubbed)" '[ "$RC" = 0 ] || { echo "$OUT"; false; }'
check "2 real run prints the dry run's command lines" '[ "$(cmdlines "$OUT")" = "$(cmdlines "$DRY")" ] || { diff <(cmdlines "$DRY") <(cmdlines "$OUT"); false; }'
check "2 image builder gets gles3, native 3D 1, the rows and the gles3 stage 1" \
    'called am62p-deqp-images.sh "tools/cts/am62p-gles3-tree.txt $DIR $H8" DEQP_MODULE=gles3 DEQP_PVR_NATIVE_3D=1 TREE_ROWS=39-45 DEQP_WORK=$SCR/work-gles3'
check "2 board.sh gets uboot-mmc, the bounds, the GLES3 mustpass, the -n3d1 directory, the tag and the rows" \
    'called board.sh "am62p tree tools/cts/am62p-gles3-tree.txt records/am62p/deqp-gles3-$H8-n3d1" BOARD_BOOT=uboot-mmc BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt RUN_BOUND=900 RETURN_BOUND=240 TREE_IMAGE_DIR=$DIR TREE_TAG=$H8 TREE_ROWS=39-45 DEQP_PVR_NATIVE_3D=1'
check "2 stage-notes.txt keeps the bounds and the mustpass" \
    'grep -qxF "RUN_BOUND=900 RETURN_BOUND=240 BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt" "$R/records/am62p/deqp-gles3-$H8-n3d1/stage-notes.txt"'
rm -rf "$R/build" "$R/records" "$R/driver"

# 3. defaults and the caller's values
stage "${BOARD[@]}" am62p gles3
check "3 without bounds or BOARD_MUSTPASS board.sh gets 900, 240 and the GLES3 list" \
    'grep -q "^board.sh .*BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt RUN_BOUND=900 RETURN_BOUND=240 TREE_IMAGE_DIR=build/deqp/am62p-gles3-$H8 TREE_TAG=$H8 -- am62p tree" "$LOG"'
rm -rf "$R/build" "$R/records" "$R/driver"
stage "${BOARD[@]}" RUN_BOUND=1000 RETURN_BOUND=300 BOARD_MUSTPASS=other.txt am62p gles3
check "3 the caller's bounds and BOARD_MUSTPASS are kept" \
    'grep -q "^board.sh .*BOARD_MUSTPASS=other.txt RUN_BOUND=1000 RETURN_BOUND=300 TREE_IMAGE_DIR=" "$LOG"'
rm -rf "$R/build" "$R/records" "$R/driver"

# 4. a bad row spec fails the dry run
stage BOARD_STAGE_DRY_RUN=1 TREE_ROWS=x am62p gles3
check "4 TREE_ROWS=x fails the dry run" '[ "$RC" != 0 ] && grep -q "not like 3,5-9" <<< "$OUT"'

# 4b. the native-array arm: named, passed and printed; unset changes nothing
stage BOARD_STAGE_DRY_RUN=1 TREE_ROWS=39-45 DEQP_PVR_NATIVE_3D=1 DEQP_PVR_NATIVE_ARRAY=1 DEQP_PVR_INSTANCE_DIVISOR=1 "${BOARD[@]}" am62p gles3
check "4b native-array dry run prints the arm and the -n3d1-narr1-idiv1 directory" \
    '[ "$RC" = 0 ] && grep -qxF "native array: 1" <<< "$OUT" && grep -qF "DEQP_PVR_NATIVE_ARRAY=1 TREE_ROWS=39-45" <<< "$OUT" && grep -qF "records/am62p/deqp-gles3-$H8-n3d1-narr1-idiv1" <<< "$OUT"'
stage BOARD_STAGE_DRY_RUN=1 DEQP_PVR_NATIVE_ARRAY=2 "${BOARD[@]}" am62p gles3
check "4b DEQP_PVR_NATIVE_ARRAY=2 is refused" '[ "$RC" != 0 ] && grep -q "must be 0 or 1" <<< "$OUT"'
stage BOARD_STAGE_DRY_RUN=1 "${BOARD[@]}" am62p gles3
check "4b unset: no native-array word anywhere in the dry run" '[ "$RC" = 0 ] && ! grep -qi "narr\|native.array" <<< "$OUT"'

# 5. the other sets' dry runs stop before anything real
for bw in "am62p common" "am62p deqp" "am62p ms4" "imx8mp common" "imx8mp deqp" "pi4 common" "pi4 deqp" "reterminal deqp" "cm4 deqp" "reterminal common" "cm4 common"; do
    # shellcheck disable=SC2086
    stage BOARD_STAGE_DRY_RUN=1 "${BOARD[@]}" BOARD_HDMI_TIMINGS="1 2 3" $bw
    check "5 $bw dry run exits 0, calls no stub and writes nothing" \
        '[ "$RC" = 0 ] && [ ! -s "$LOG" ] && [ ! -e "$R/driver" ] && [ ! -e "$R/build" ] && [ ! -e "$R/records" ] || { echo "$OUT"; cat "$LOG"; false; }'
    check "5 $bw dry run prints its commands" 'grep -q "^board-stage.sh\\$ " <<< "$OUT"'
done

# 5b. imx8mn (the i.MX 8M Nano EVK): builds only, its own output directory
for w in common deqp; do
    stage BOARD_STAGE_DRY_RUN=1 "${BOARD[@]}" imx8mn $w
    check "5b imx8mn $w dry run exits 0, calls no stub and writes nothing" \
        '[ "$RC" = 0 ] && [ ! -s "$LOG" ] && [ ! -e "$R/driver" ] && [ ! -e "$R/build" ] && [ ! -e "$R/records" ] || { echo "$OUT"; cat "$LOG"; false; }'
    check "5b imx8mn $w dry run names the imx8mn selection and only the imx8mn output directory" \
        'grep -qF "IMX8MP_BOARD=imx8mn tools/cts/imx8mp-" <<< "$OUT" && grep -qF "\$IMX8MP_OUT/imx8mn/" <<< "$OUT" && ! grep -qE "IMX8MP_OUT/(x2/|deqp-|gltest-|glmark2-)|armadillo|verdin|BOARD_HOST|BOARD_UART|tools/board.sh" <<< "$OUT"'
done
stage BOARD_STAGE_DRY_RUN=1 imx8mn common
check "5b imx8mn common dry run: gl_test and glmark2 images for the Nano's Zephyr board" \
    'grep -qF "imx8mp-gltest-build.sh gltest-$H8 0" <<< "$OUT" && grep -qF "west build -p always -b imx8m_nano_evk/mimx8mn6/a53 -d \$IMX8MP_OUT/imx8mn/glmark2-$H8" <<< "$OUT"'
stage BOARD_STAGE_DRY_RUN=1 imx8mn deqp
check "5b imx8mn deqp dry run: the whole dEQP-GLES2 table, one image" \
    'grep -qF "imx8mp-deqp-build.sh deqp-$H8 '"'"'dEQP-GLES2.info.*'"'"' --table tools/cts/imx8mp-full-tree.txt" <<< "$OUT" && grep -qF "imx8mn/deqp-$H8/zephyr/zephyr.bin" <<< "$OUT"'
stage BOARD_STAGE_DRY_RUN=1 "${BOARD[@]}" imx8mn glmark2
check "5b imx8mn glmark2 dry run exits 0, calls no stub and writes nothing" \
    '[ "$RC" = 0 ] && [ ! -s "$LOG" ] && [ ! -e "$R/driver" ] && [ ! -e "$R/build" ] && [ ! -e "$R/records" ] || { echo "$OUT"; cat "$LOG"; false; }'
check "5b imx8mn glmark2 dry run: the glmark2 image alone for the Nano's board, 800x600, 33 scenes, vivante-imx8mn, watchdog on" \
    'line=$(grep "^board-stage.sh\\$ west build" <<< "$OUT"); grep -qF -- "-b imx8m_nano_evk/mimx8mn6/a53 -d \$IMX8MP_OUT/imx8mn/glmark2-$H8 driver/samples/zephyr/glmark2" <<< "$line" && grep -qF -- "-DCONFIG_GC_BOARD_WDOG_SELF_ARM=y" <<< "$line" && grep -qF "CONFIG_YAKOGL_VIVANTE_IMX8MN=y" <<< "$line" && grep -qF "800x600, 33 scenes" <<< "$OUT" && grep -qF "imx8mn/glmark2-$H8/zephyr/zephyr.bin" <<< "$OUT" && ! grep -qE "gltest|deqp|IMX8MP_OUT/(x2/|glmark2-)|armadillo|verdin|BOARD_HOST|BOARD_UART|tools/board.sh" <<< "$OUT" || { echo "$OUT"; false; }'
stage BOARD_STAGE_DRY_RUN=1 "${BOARD[@]}" imx8mn display
check "5b imx8mn display dry run exits 0, calls no stub and writes nothing" \
    '[ "$RC" = 0 ] && [ ! -s "$LOG" ] && [ ! -e "$R/driver" ] && [ ! -e "$R/build" ] && [ ! -e "$R/records" ] || { echo "$OUT"; cat "$LOG"; false; }'
check "5b imx8mn display dry run: the display800 sample for the Nano's board, its output path and log, no GPU options" \
    'line=$(grep "^board-stage.sh\\$ west build" <<< "$OUT"); grep -qF -- "-b imx8m_nano_evk/mimx8mn6/a53 -d \$IMX8MP_OUT/imx8mn/display800-$H8 driver/samples/imx8mn_display800" <<< "$line" && grep -qF "imx8mn/display800-$H8/zephyr/zephyr.bin" <<< "$OUT" && grep -qF "imx8mn/display800-$H8.log" <<< "$OUT" && ! grep -qE "gltest|deqp|glmark2|VIVANTE|WDOG|IMX8MP_OUT/(x2/|display800)|armadillo|verdin|BOARD_HOST|BOARD_UART|tools/board.sh" <<< "$OUT" || { echo "$OUT"; false; }'
stage BOARD_STAGE_DRY_RUN=1 x2 glmark2
check "5b glmark2 is a stage of the imx8mn only (x2 glmark2 is refused, exit 2)" '[ "$RC" = 2 ] && [ ! -s "$LOG" ] && grep -q "imx8mn only" <<< "$OUT"'
for w in ms4 gles3; do
    stage BOARD_STAGE_DRY_RUN=1 imx8mn $w
    check "5b imx8mn $w is refused (exit 2)" '[ "$RC" = 2 ] && [ ! -s "$LOG" ] && grep -q "not staged for the imx8mn" <<< "$OUT"'
done
# the image builders' own dry runs with the imx8mn selection: the Zephyr board, the Cargo profile's Kconfig
# symbol, the watchdog marker's option, and the output directory imx8mn/ under IMX8MP_OUT, no other
mkdir -p "$SCR/o/imx8mn" "$SCR/o/x2"
GT=$(IMX8MP_BOARD=imx8mn DRYRUN=1 IMX8MP_OUT="$SCR/o" "$HERE/imx8mp-gltest-build.sh" gltest-$H8 0 2>&1)
DQ=$(IMX8MP_BOARD=imx8mn DRYRUN=1 IMX8MP_OUT="$SCR/o" "$HERE/imx8mp-deqp-build.sh" deqp-$H8 'dEQP-GLES2.info.*' --table "$HERE/imx8mp-full-tree.txt" 2>&1)
for out in GT DQ; do
    check "5b imx8mn $out builder dry run: the Nano's board, vivante-imx8mn, no display, UART2 console, WDOG1 self-arm, only $SCR/o/imx8mn/" \
        'line=$(grep "^west build" <<< "${!out}"); grep -qF -- "-b imx8m_nano_evk/mimx8mn6/a53 -d $SCR/o/imx8mn/" <<< "$line" && grep -qF -- "-DCONFIG_YAKOGL_VIVANTE_IMX8MN=y" <<< "$line" && grep -qF -- "-DCONFIG_YAKOGL_DRV_DISPLAY_IMX8MP=n" <<< "$line" && grep -qF -- "-DCONFIG_UART_CONSOLE=y" <<< "$line" && grep -qF -- "-DCONFIG_GC_BOARD_WDOG_SELF_ARM=y" <<< "$line" && ! grep -qF "$SCR/o/x2" <<< "$line" && ! grep -qE "$SCR/o/(deqp|gltest|glmark2)" <<< "$line" || { echo "${!out}"; false; }'
done
check "5b imx8mn gl_test builder dry run: boards/imx8mp.conf after prj_sweep.conf" 'grep -qF -- "prj_sweep.conf\\;boards/imx8mp.conf" <<< "$GT"'
check "5b imx8mn dEQP builder dry run: the table fragment is under imx8mn/" 'grep -qF "$SCR/o/imx8mn/deqp-$H8.table.conf" <<< "$DQ"'
XB=$(IMX8MP_BOARD=x2 DRYRUN=1 IMX8MP_OUT="$SCR/o" "$HERE/imx8mp-gltest-build.sh" gltest-$H8 0 2>&1)
check "5b x2 builder dry run is unchanged: its board, its directory, no Nano symbol" \
    'grep -qF -- "-b armadillo_x2/mimx8ml8/a53 -d $SCR/o/x2/" <<< "$XB" && ! grep -q "IMX8MN\|nano" <<< "$XB"'
IMX8MP_BOARD=imx8mq DRYRUN=1 IMX8MP_OUT="$SCR/o" "$HERE/imx8mp-gltest-build.sh" gltest-$H8 0 > /dev/null 2>&1
check "5b an unknown IMX8MP_BOARD is still refused (exit 2)" '[ $? = 2 ]'
# nothing of these dry runs wrote an image directory
check "5b the builders' dry runs wrote no image or log under imx8mn/ or x2/" '[ -z "$(ls -A "$SCR/o/imx8mn")" ] && [ -z "$(ls -A "$SCR/o/x2")" ]'

# 6. the reterminal (alias cm4): records/reterminal, its own board word; only deqp
stage BOARD_STAGE_DRY_RUN=1 "${BOARD[@]}" cm4 deqp
check "6 cm4 dry run names board.sh reterminal tree and records/reterminal" \
    '[ "$RC" = 0 ] && grep -qF "tools/board.sh reterminal tree" <<< "$OUT" && grep -qF "records/reterminal/deqp-" <<< "$OUT"'
for bw in reterminal cm4; do
    stage BOARD_STAGE_DRY_RUN=1 "${BOARD[@]}" $bw common
    check "6 $bw common dry run names cts-common.sh reterminal build, run and records/reterminal/common-" \
        '[ "$RC" = 0 ] && grep -qF "tools/cts/cts-common.sh reterminal build" <<< "$OUT" && grep -qF "tools/cts/cts-common.sh reterminal run" <<< "$OUT" && grep -qF "records/reterminal/common-" <<< "$OUT" && grep -qF "measured on the reTerminal" <<< "$OUT"'
done
stage BOARD_STAGE_DRY_RUN=1 "${BOARD[@]}" reterminal gles3
check "6 reterminal gles3 is still refused" '[ "$RC" != 0 ] && grep -q "only .common. " <<< "$OUT"'
OUT=$(cd "$R" && env -i PATH="$STUB:$PATH" bash tools/cts/board-stage.sh 2>&1); RC=$?
check "6 usage (no arguments) names reterminal" '[ "$RC" = 2 ] && grep -q "reterminal" <<< "$OUT"'
# 6. pi4 gles3
P4B=build/deqp/pi4-gles3-$H8 P4R=records/pi4/deqp-gles3-$H8 MP=$R/tools/cts/gles3-mustpass.txt
stage BOARD_STAGE_DRY_RUN=1 TREE_ROWS=3-5 "${BOARD[@]}" pi4 gles3
P4DRY=$OUT
check "6 pi4 gles3 dry run exits 0, calls no stub, writes nothing" \
    '[ "$RC" = 0 ] && [ ! -s "$LOG" ] && [ ! -e "$R/build" ] && [ ! -e "$R/records" ] && [ ! -e "$R/driver" ] || { echo "$OUT"; false; }'
check "6 pi4 gles3 dry run prints the image line (DEQP_MODULE=gles3, the stage 1, the tree, the directory)" \
    'grep -qxF "board-stage.sh\$ DEQP_MODULE=gles3 TREE_ROWS=3-5 DEQP_WORK=$SCR/work-gles3 tools/cts/pi4-deqp-images.sh tools/cts/pi4-gles3-tree.txt $P4B" <<< "$P4DRY"'
check "6 pi4 gles3 dry run prints the board.sh line (rows, image dir, absolute mustpass, record; no BOARD_BOOT)" \
    'grep -qxF "board-stage.sh\$ TREE_ROWS=3-5 TREE_IMAGE_DIR=$P4B BOARD_MUSTPASS=$MP tools/board.sh pi4 tree tools/cts/pi4-gles3-tree.txt $P4R" <<< "$P4DRY" && ! grep -q BOARD_BOOT <<< "$P4DRY"'
stage BOARD_STAGE_DRY_RUN=1 pi4 gles3
check "6 pi4 gles3 dry run without TREE_ROWS or GLES3_WORK: no TREE_ROWS, <DEQP_WORK>-gles3" \
    '[ "$RC" = 0 ] && ! grep -q TREE_ROWS <<< "$OUT" && grep -qF "DEQP_WORK=<DEQP_WORK>-gles3 tools/cts/pi4-deqp-images.sh" <<< "$OUT" && grep -qxF "board-stage.sh\$ TREE_IMAGE_DIR=$P4B BOARD_MUSTPASS=$MP tools/board.sh pi4 tree tools/cts/pi4-gles3-tree.txt $P4R" <<< "$OUT"'
stage TREE_ROWS=3-5 "${BOARD[@]}" BOARD_HDMI_TIMINGS="1 2 3" pi4 gles3
check "6 pi4 gles3 real run prints the dry run's command lines" '[ "$RC" = 0 ] && [ "$(cmdlines "$OUT")" = "$(cmdlines "$P4DRY")" ] || { echo "$OUT"; false; }'
check "6 pi4 gles3 real run: image builder gets gles3, rows and the stage 1" \
    'called pi4-deqp-images.sh "tools/cts/pi4-gles3-tree.txt $P4B" DEQP_MODULE=gles3 TREE_ROWS=3-5 DEQP_WORK=$SCR/work-gles3'
check "6 pi4 gles3 real run: board.sh gets the rows, image dir and mustpass, no BOARD_BOOT" \
    'called board.sh "pi4 tree tools/cts/pi4-gles3-tree.txt $P4R" TREE_ROWS=3-5 TREE_IMAGE_DIR=$P4B BOARD_MUSTPASS=$MP && ! grep "^board.sh" "$LOG" | grep -q BOARD_BOOT'
check "6 pi4 gles3 real run clears no stale image over ssh" '! grep -q "^ssh " "$LOG"'
rm -rf "$R/build" "$R/records" "$R/driver"
stage "${BOARD[@]}" GLES3_WORK="$SCR/nowork" BOARD_HDMI_TIMINGS="1 2 3" pi4 gles3
check "6 pi4 gles3 with an incomplete stage 1 exits 2 naming it and builds nothing" \
    '[ "$RC" = 2 ] && grep -qF "$SCR/nowork" <<< "$OUT" && ! grep -q "^pi4-deqp-images.sh\|^board.sh" "$LOG"'
for bw in "pi5 gles3" "stm32mp257f-dk gles3"; do
    # shellcheck disable=SC2086
    stage BOARD_STAGE_DRY_RUN=1 "${BOARD[@]}" $bw
    check "6 $bw is still refused (exit 2)" '[ "$RC" = 2 ] && [ ! -s "$LOG" ]'
done
rm -rf "$R/build" "$R/records" "$R/driver"

# 9. stm32mp257f-dk common: gl_test and glmark2
# stubs: west writes the image (STUB_NOMARK=<sample>: without the marker) and an
# "elf" of one allocated section (STUB_ADDR=<sample>:<hex address>), which the
# readelf stub prints
mkdir -p "$SCR/ws"
# a layout check that can report a missing entry (STUB_MISSING=<name>)
cp "$R/tools/cts/deps-env.sh" "$SCR/deps-env.sh.kept"
sed -i '1a [ "${1:-}" = --check ] && [ -n "${STUB_MISSING:-}" ] && { echo "missing  $STUB_MISSING  /absent"; exit 1; }' "$R/tools/cts/deps-env.sh"
printf '#!/bin/bash\necho stub-modules\n' > "$R/tools/cts/zephyr-modules.sh"
cat > "$STUB/west" <<EOF
#!/bin/bash
echo "west \$*" >> "$LOG"
while [ \$# -gt 0 ]; do case "\$1" in -d) d=\$2; shift 2 ;; --) break ;; *) s=\$1; shift ;; esac; done
s=\${s##*/}
mkdir -p "\$d/zephyr"
m='gc_wdog_arm: armed'; [ "\${STUB_NOMARK:-}" != "\$s" ] || m='no marker'
echo "\$m" > "\$d/zephyr/zephyr.bin"
a=a0000000; addr=\${STUB_ADDR:-}; [ "\${addr%%:*}" != "\$s" ] || a=\${addr#*:}
echo "  [ 1] text PROGBITS \$a 001000 001000 00 AX" > "\$d/zephyr/zephyr.elf"
EOF
printf '#!/bin/bash\ncat "${@: -1}"\n' > "$STUB/readelf"
chmod +x "$R/tools/cts/zephyr-modules.sh" "$STUB/west" "$STUB/readelf"
GT=build/common/stm32mp257f-dk-$H8 GM=build/common/stm32mp257f-dk-glmark2-$H8
RUNLINE="board-stage.sh: run it as one one-shot: RUN_BOUND=960 tools/board.sh stm32mp257f-dk run $GM/zephyr/zephyr.bin <logdir>"
WB='west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 -d'
stage BOARD_STAGE_DRY_RUN=1 stm32mp257f-dk common
check "9 DK common dry run exits 0, calls no stub, writes nothing" '[ "$RC" = 0 ] && [ ! -s "$LOG" ] && [ ! -e "$R/build" ]'
check "9 DK common dry run prints both build lines and the run line" \
    'grep -qF "$WB $GT driver/samples/zephyr/gl_test -- " <<< "$OUT" && grep -F "$WB $GM driver/samples/zephyr/glmark2 -- " <<< "$OUT" | grep -qF -- "-DGLMARK2_SRC=\$GLMARK2_SRC -DYAKOGL_WERROR=ON -DCONFIG_GLMARK2_SIZE=\"800x600\"" && grep -qxF "$RUNLINE" <<< "$OUT" || { echo "$OUT"; false; }'
stage stm32mp257f-dk common
check "9 DK common real run exits 0, touches no board" '[ "$RC" = 0 ] && ! grep -q "^ssh \|^board.sh" "$LOG" || { echo "$OUT"; false; }'
GMLINE="$WB $R/$GM $R/driver/samples/zephyr/glmark2 -- -DZEPHYR_MODULES=stub-modules -DYAKOGL_DIR=$R -DGLMARK2_SRC=$SCR/glmark2 -DYAKOGL_WERROR=ON -DCONFIG_GLMARK2_SIZE=\"800x600\""
check "9 DK common real run builds gl_test, then glmark2 with GLMARK2_SRC, 800x600, -Werror and no other knob" \
    '[ "$(grep -c "^west " "$LOG")" = 2 ] && grep "^west " "$LOG" | head -n 1 | grep -qF "$R/$GT $R/driver/samples/zephyr/gl_test -- " && [ "$(grep "^west " "$LOG" | tail -n 1)" = "$GMLINE" ] && grep -qxF "$RUNLINE" <<< "$OUT" && [ -s "$R/$GM/zephyr/zephyr.bin" ] && [ -e "$R/$GM.log" ] || { echo "$OUT"; cat "$LOG"; false; }'
rm -rf "$R/build"
stage STUB_MISSING=GLMARK2_SRC stm32mp257f-dk common
check "9 DK common without GLMARK2_SRC exits 2 naming it and builds nothing" \
    '[ "$RC" = 2 ] && grep -q "missing  GLMARK2_SRC" <<< "$OUT" && ! grep -q "^west " "$LOG" && [ ! -e "$R/build" ] || { echo "$OUT"; false; }'
for s in gl_test glmark2; do
    stage STUB_NOMARK=$s stm32mp257f-dk common
    check "9 DK common: a $s image without the watchdog marker exits 1" \
        '[ "$RC" = 1 ] && grep -qF "no \"gc_wdog_arm: armed\"" <<< "$OUT" && ! grep -q "run it as" <<< "$OUT" || { echo "$OUT"; false; }'
    stage STUB_ADDR=$s:b0000000 stm32mp257f-dk common
    check "9 DK common: a $s image outside the load window exits 2" \
        '[ "$RC" = 2 ] && grep -qF "DK $s image does not fit" <<< "$OUT" && ! grep -q "run it as" <<< "$OUT" || { echo "$OUT"; false; }'
done
rm -rf "$R/build"
cp "$SCR/deps-env.sh.kept" "$R/tools/cts/deps-env.sh"
rm -f "$STUB/west" "$STUB/readelf"

# 7. PVR_ARM
ARM='rering:CONFIG_YAKOGL_DRV_GPU_PVR_RERING_EVERY_MS=y,CONFIG_X_MS=10'
CB=build/common/am62p-$H8-rering CR=records/am62p/common-$H8-rering OV=$R/$CB.conf
stage BOARD_STAGE_DRY_RUN=1 "${BOARD[@]}" am62p common
PLAIN=$OUT
check "7 unset: the plain build and run lines, no arm word" \
    '[ "$RC" = 0 ] && grep -qxF "board-stage.sh\$ tools/cts/cts-common.sh am62p build build/common/am62p-$H8" <<< "$PLAIN" && grep -qxF "board-stage.sh\$ tools/cts/cts-common.sh am62p run build/common/am62p-$H8 records/am62p/common-$H8" <<< "$PLAIN" && ! grep -qi "PVR_ARM\|overlay" <<< "$PLAIN"'
stage BOARD_STAGE_DRY_RUN=1 "${BOARD[@]}" PVR_ARM="$ARM" am62p common
check "7 dry run: overlay lines, arm directories, PVR_ARM_CONF on the build; nothing called or written" \
    '[ "$RC" = 0 ] && [ ! -s "$LOG" ] && [ ! -e "$R/build" ] && [ ! -e "$R/records" ] && grep -qxF "  CONFIG_YAKOGL_DRV_GPU_PVR_RERING_EVERY_MS=y" <<< "$OUT" && grep -qxF "  CONFIG_X_MS=10" <<< "$OUT" && grep -qxF "board-stage.sh\$ env PVR_ARM_CONF=$OV tools/cts/cts-common.sh am62p build $CB" <<< "$OUT" && grep -qxF "board-stage.sh\$ tools/cts/cts-common.sh am62p run $CB $CR" <<< "$OUT" || { echo "$OUT"; false; }'
ARMDRY=$OUT
stage "${BOARD[@]}" PVR_ARM="$ARM" BOARD_HDMI_TIMINGS="1 2 3" am62p common
check "7 real run: the dry run's command lines, build gets PVR_ARM_CONF, run the arm record" \
    '[ "$RC" = 0 ] && [ "$(cmdlines "$OUT")" = "$(cmdlines "$ARMDRY")" ] && grep -q "^cts-common.sh .*PVR_ARM_CONF=$OV -- am62p build $CB$" "$LOG" && grep -q "^cts-common.sh .* -- am62p run $CB $CR$" "$LOG" || { echo "$OUT"; cat "$LOG"; false; }'
check "7 real run: overlay holds the two lines; stage-notes.txt names the arm" \
    '[ "$(cat "$OV")" = "CONFIG_YAKOGL_DRV_GPU_PVR_RERING_EVERY_MS=y
CONFIG_X_MS=10" ] && grep -qxF "PVR_ARM=$ARM" "$R/$CR/stage-notes.txt"'
rm -rf "$R/build" "$R/records" "$R/driver"
stage "${BOARD[@]}" BOARD_HDMI_TIMINGS="1 2 3" am62p common
check "7 real run unset: the build gets no PVR_ARM_CONF and no overlay is written" \
    '[ "$RC" = 0 ] || { echo "$OUT"; false; }; ! grep -q PVR_ARM_CONF "$LOG" && ! ls "$R"/build/common/*.conf > /dev/null 2>&1 && [ "$(cmdlines "$OUT")" = "$(cmdlines "$PLAIN")" ] || { diff <(cmdlines "$PLAIN") <(cmdlines "$OUT"); false; }'
rm -rf "$R/build" "$R/records" "$R/driver"
for bad in "nocolon" "Bad_Suf:CONFIG_A=y" "a:" "a:CONFIG_A" "a:FOO=y" "a:CONFIG_A=y;rm" "a:CONFIG_A=y,"; do
    stage BOARD_STAGE_DRY_RUN=1 "${BOARD[@]}" PVR_ARM="$bad" am62p common
    check "7 PVR_ARM='$bad' is refused" '[ "$RC" != 0 ] && grep -q "PVR_ARM" <<< "$OUT"'
done
for bw in "am62p deqp" "am62p gles3" "pi4 common" "imx8mp common" "x2 common"; do
    # shellcheck disable=SC2086
    stage BOARD_STAGE_DRY_RUN=1 "${BOARD[@]}" PVR_ARM="$ARM" BOARD_HDMI_TIMINGS="1 2 3" $bw
    check "7 PVR_ARM with $bw is refused" '[ "$RC" != 0 ] && grep -q "PVR_ARM is for" <<< "$OUT"'
done
# common-images.sh: the overlay in the glmark2 and gl_test rows (real listing, no build)
CI=$(MSAA_FBO=1 PVR_ARM_CONF=/o/arm.conf "$HERE/common-images.sh" --dry-run am62p "$HERE/common-tree.txt" "$SCR/img" 2>&1)
check "7 common-images.sh: both rows get the overlay, gl_test after msaa-fbo.conf" \
    '[ "$(grep -c "EXTRA_CONF_FILE=/o/arm.conf" <<< "$CI")" -ge 1 ] && grep -q "^GM glmark2 .*-DEXTRA_CONF_FILE=/o/arm.conf" <<< "$CI" && grep -q "^GT gl_test .*-DEXTRA_CONF_FILE=msaa-fbo.conf;/o/arm.conf" <<< "$CI" || { echo "$CI"; false; }'
CI=$(PVR_ARM_CONF=/o/arm.conf "$HERE/common-images.sh" --dry-run pi4 "$HERE/common-tree.txt" "$SCR/img" 2>&1)
check "7 common-images.sh refuses PVR_ARM_CONF for pi4" 'grep -q "am62p only" <<< "$CI"'

# 8. am62p gles3 with no GLES2 stage 1: only the gles3 one is asked for
NG=$SCR/nogles2 G3=$SCR/nogles2/deqp-stage1-am62p-gles3
NGB=(BOARD_HOST=selftest@board.invalid BOARD_UART=bridge.invalid:0 NOGLES2="$NG")
mkdir -p "$G3/build/modules/gles3"
: > "$G3/build/modules/gles3/libdeqp-gles3-package.a"
stage "${NGB[@]}" am62p gles3
check "8 GLES3 stage 1 present, no GLES2 tree: the sibling is reused and the images and board.sh run" \
    '[ "$RC" = 0 ] && grep -qF "reusing the gles3 stage 1 in $G3" <<< "$OUT" && grep -q "^am62p-deqp-images.sh .*DEQP_WORK=$G3 " "$LOG" && grep -q "^board.sh .* -- am62p tree " "$LOG" && ! grep -q "^cts-build-zephyr.sh " "$LOG" && [ ! -e "$NG/deqp-stage1-am62p" ] || { echo "$OUT"; cat "$LOG"; false; }'
rm -rf "$R/build" "$R/records" "$R/driver" "$G3"
stage "${NGB[@]}" GLES3_WORK="$SCR/work-gles3" am62p gles3
check "8 GLES3_WORK set, no GLES2 tree: it is used" \
    '[ "$RC" = 0 ] && grep -q "^am62p-deqp-images.sh .*DEQP_WORK=$SCR/work-gles3 " "$LOG" || { echo "$OUT"; false; }'
rm -rf "$R/build" "$R/records" "$R/driver"
stage "${NGB[@]}" am62p gles3
check "8 neither stage 1 nor VK-GL-CTS: exit 2 naming the checkout, nothing built or run" \
    '[ "$RC" = 2 ] && grep -qF "no VK-GL-CTS at $NG/VK-GL-CTS" <<< "$OUT" && ! grep -q "^am62p-deqp-images.sh\|^board.sh\|^cts-build-zephyr.sh" "$LOG" || { echo "$OUT"; false; }'
rm -rf "$R/build" "$R/records" "$R/driver"
mkdir -p "$NG/VK-GL-CTS"
stage "${NGB[@]}" am62p gles3
check "8 no stage 1 and no GLES2 tree: the gles3 one is built in the sibling from VK-GL-CTS" \
    '[ "$RC" = 0 ] && called cts-build-zephyr.sh "" CTS=$NG/VK-GL-CTS WORK=$G3 MODULE=gles3 && grep -q "^board.sh " "$LOG" && [ ! -e "$NG/deqp-stage1-am62p" ] || { echo "$OUT"; cat "$LOG"; false; }'
rm -rf "$R/build" "$R/records" "$R/driver"

if [ "$fails" = 0 ]; then echo "board-stage-dryrun-selftest: all ok"; exit 0; fi
echo "board-stage-dryrun-selftest: $fails failed"
exit 1
