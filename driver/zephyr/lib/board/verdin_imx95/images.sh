#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# images.sh <triangle|probes|gl_test|glmark2>: the Verdin iMX95's images (the
# i.MX 95, Mali-G310; the board driver/boards/toradex/verdin_imx95, this
# glue): built only, no board yet (docs/standalone-boot.md, "Toradex Verdin
# iMX95"). Each builds with the CSF firmware embedded (the T6's file;
# tools/zephyr_image.sh --mali-fw) and is checked as below. The gate's rows
# are in the check.rows of the images' sources.
#
#   triangle  examples/triangle for the Mali with the board layer, and the
#             image is what that section's U-Boot route would load: the RAM
#             footprint (the AArch64 header's image_size) inside zephyr,sram;
#             the GPU's bring-up in it (the firmware's line and the SCMI
#             power-on's lines, once each; no "STUB:" line about the GPU);
#             the screen in it on its default output, the X12 LVDS display
#             (CONFIG_YAKOGL_VERDIN_IMX95_DISPLAY and _DISPLAY_X12_LVDS, the
#             board layer's display lines once each and the X12 line,
#             verdin_imx95_lvds.c, yd_imx95_lvds_up linked, and no "no
#             display yet" refusal); and WDOG3's (verdin_imx95_wdog.c): its
#             armed line and the board layer's "board: watchdog armed" once
#             each, its arming entry (ip::wdog32's yd_wdog32_arm) linked, and
#             no "STUB:" line about the watchdog; and the record without a
#             console (CONFIG_YAKOGL_VERDIN_IMX95_RECORD_BBM,
#             verdin_imx95_record.c): its sink line once and the BBM store
#             (yd_imx95_bbm_record_store, soc::imx95::bbm) linked, the record
#             tools/board.sh imx95 reads back from Linux.
#   probes    every image under tools/probes/verdin_imx95/ (a directory with
#             a CMakeLists.txt and a prj.conf, as present; its README.md),
#             built for the A55 with -Werror on our C files: one row for all
#             of them, so a new probe needs no new row. Each image carries the
#             WDOG3 arming of the board glue (yd_wdog32_arm linked, "board:
#             watchdog armed" once) and its probe's verdict lines; imx95_wdog
#             alone is built with the feeding off.
#   gl_test   driver/samples/zephyr/gl_test with verdin_imx95.conf after the
#             board layer's app.conf (../common/verdin_imx95.cmake;
#             src/main_mali.c, the T6's main; docs/notes/pre-study-imx95.md,
#             B5): a read-back image the U-Boot route would load: the board
#             layer on, the display off (CONFIG_YAKOGL_VERDIN_IMX95_DISPLAY
#             not y, no display line in the file), the RAM footprint inside
#             zephyr,sram, the file smaller than the carve-out (the OSAL's
#             memory is .noinit, not in zephyr.bin), the build line, the GPU's
#             bring-up lines and WDOG3's armed line once each, and the
#             record's BBM sink (verdin_imx95_record.c) linked.
#   glmark2   glmark2-es2 (driver/samples/zephyr/glmark2 with
#             boards/verdin_imx95_mimx9596_a55.conf) from the glmark2 checkout
#             GLMARK2_SRC, for the Mali with the board layer and the panel on,
#             the RAM footprint inside zephyr,sram.
set -u
cd "$(dirname "$0")/../../../../.." || exit 2
image_triangle() {
  local dir=build/zephyr-werror/verdin_imx95-triangle bin footprint window line n
  tools/zephyr_image.sh --mali-fw verdin_imx95-triangle verdin_imx95/mimx9596/a55 examples/triangle verdin_imx95-triangle || return $?
  bin="$dir/zephyr/zephyr.bin"
  grep -q '^CONFIG_YAKOGL_GPU_MALI=y$' "$dir/zephyr/.config" || { echo "the image is not built for the Mali"; return 1; }
  grep -q '^CONFIG_YAKOGL_VERDIN_IMX95_DISPLAY=y$' "$dir/zephyr/.config" ||
    { echo "the image has no display (CONFIG_YAKOGL_VERDIN_IMX95_DISPLAY)"; return 1; }
  grep -q '^CONFIG_YAKOGL_VERDIN_IMX95_DISPLAY_X12_LVDS=y$' "$dir/zephyr/.config" ||
    { echo "the image's screen is not the X12 LVDS display (CONFIG_YAKOGL_VERDIN_IMX95_DISPLAY_X12_LVDS)"; return 1; }
  grep -q '^CONFIG_YAKOGL_VERDIN_IMX95_RECORD_BBM=y$' "$dir/zephyr/.config" ||
    { echo "the image keeps no record in the BBM GPRs (CONFIG_YAKOGL_VERDIN_IMX95_RECORD_BBM)"; return 1; }
  footprint=$(od -A n -t u8 -j 16 -N 8 "$bin" | tr -d ' ')
  window=$(sed -n 's/^CONFIG_SRAM_SIZE=//p' "$dir/zephyr/.config")
  [ -n "$window" ] && [ "$footprint" -le $((window * 1024)) ] || {
    echo "the image needs $footprint bytes of RAM, zephyr,sram has ${window:-?} KiB"
    return 1
  }
  for line in 'verdin_imx95: WDOG3 armed: CS 0x%08x' 'board: watchdog armed' \
    'verdin_imx95: CSF firmware %u bytes embedded' \
    'verdin_imx95: GPU on over SCMI: ' 'verdin_imx95: the SCMI power-on stopped: ' \
    'verdin_imx95: display up: ' 'verdin_imx95: display stopped: ' \
    'verdin_imx95: display: X12 LVDS' \
    'verdin_imx95: record sink: BBM GPR4..7 over SCMI (%s)'; do
    n=$(strings -n 20 "$bin" | grep -cF "$line") || true
    [ "$n" = 1 ] || { echo "zephyr.bin carries '$line' ${n:-0} times, not once"; return 1; }
  done
  n=$(strings -n 20 "$bin" | grep -c 'verdin_imx95: STUB: .*\(Mali\|watchdog\)') || true
  [ "${n:-0}" = 0 ] || { echo "zephyr.bin still carries a Mali or watchdog STUB line"; return 1; }
  n=$(strings -n 20 "$bin" | grep -c 'verdin_imx95: no display yet') || true
  [ "${n:-0}" = 0 ] || { echo "zephyr.bin still carries the no-display refusal"; return 1; }
  nm --defined-only "$dir/zephyr/zephyr.elf" | grep -q ' yd_wdog32_arm$' ||
    { echo "zephyr.elf does not link yd_wdog32_arm (WDOG3's arming)"; return 1; }
  nm --defined-only "$dir/zephyr/zephyr.elf" | grep -q ' yd_imx95_bbm_record_store$' ||
    { echo "zephyr.elf does not link yd_imx95_bbm_record_store (the record's BBM sink)"; return 1; }
  nm --defined-only "$dir/zephyr/zephyr.elf" | grep -q ' yd_imx95_lvds_up$' ||
    { echo "zephyr.elf does not link yd_imx95_lvds_up (the X12 picture)"; return 1; }
}

image_probes() {
  local d name n=0 dir bin c
  for d in tools/probes/verdin_imx95/*/; do
    d=${d%/}
    [ -f "$d/CMakeLists.txt" ] && [ -f "$d/prj.conf" ] || continue
    name=${d##*/}
    dir=build/zephyr-werror/verdin_imx95-$name
    bin=$dir/zephyr/zephyr.bin
    tools/zephyr_image.sh --mali-fw verdin_imx95-probes verdin_imx95/mimx9596/a55 "$d" "verdin_imx95-$name" ||
      { s=$?; echo "verdin_imx95 probe $name did not build"; return $s; }
    nm --defined-only "$dir/zephyr/zephyr.elf" | grep -q ' yd_wdog32_arm$' ||
      { echo "$name: zephyr.elf does not link yd_wdog32_arm (WDOG3's arming)"; return 1; }
    c=$(strings -n 20 "$bin" | grep -cF 'board: watchdog armed') || true
    [ "$c" = 1 ] || { echo "$name: zephyr.bin carries 'board: watchdog armed' ${c:-0} times, not once"; return 1; }
    c=$(strings -n 8 "$bin" | grep -cE "^$name: (PASS|FAIL)") || true
    [ "${c:-0}" -gt 0 ] || { echo "$name: zephyr.bin carries no '$name: PASS' or '$name: FAIL' line"; return 1; }
    if [ "$name" = imx95_wdog ]; then
      grep -q '^# CONFIG_YAKOGL_VERDIN_IMX95_WDOG_FEED is not set$' "$dir/zephyr/.config" ||
        { echo "imx95_wdog is built with WDOG3 fed: its pass is the unfed reset"; return 1; }
    elif grep -q '^# CONFIG_YAKOGL_VERDIN_IMX95_WDOG_FEED is not set$' "$dir/zephyr/.config"; then
      echo "$name is built with WDOG3 unfed: only imx95_wdog may be"; return 1
    fi
    n=$((n + 1))
  done
  [ "$n" -gt 0 ] || { echo "no verdin_imx95 probe image under tools/probes/verdin_imx95/"; return 1; }
}

image_gl_test() {
  local dir=build/zephyr-werror/verdin_imx95-gl_test bin footprint size window carve line n
  tools/zephyr_image.sh --mali-fw verdin_imx95-gl_test verdin_imx95/mimx9596/a55 gl_test verdin_imx95-gl_test || return $?
  bin="$dir/zephyr/zephyr.bin"
  grep -q '^CONFIG_YAKOGL_GPU_MALI=y$' "$dir/zephyr/.config" || { echo "the image is not built for the Mali"; return 1; }
  grep -q '^CONFIG_YAKOGL_BOARD_VERDIN_IMX95=y$' "$dir/zephyr/.config" ||
    { echo "the image has no board layer (CONFIG_YAKOGL_BOARD_VERDIN_IMX95)"; return 1; }
  # the record's sink: board_finish() stores the last record through
  # board_sink_store(), which verdin_imx95_record.c makes the BBNSM GPR4..7
  grep -q '^CONFIG_YAKOGL_VERDIN_IMX95_RECORD_BBM=y$' "$dir/zephyr/.config" ||
    { echo "the image has no BBM record sink (CONFIG_YAKOGL_VERDIN_IMX95_RECORD_BBM)"; return 1; }
  nm --defined-only "$dir/zephyr/zephyr.elf" | grep -q ' yd_imx95_bbm_record_store$' ||
    { echo "zephyr.elf does not link yd_imx95_bbm_record_store (the record's BBM sink)"; return 1; }
  if grep -q '^CONFIG_YAKOGL_VERDIN_IMX95_DISPLAY=y$' "$dir/zephyr/.config"; then
    echo "the read-back image brings the display up (CONFIG_YAKOGL_VERDIN_IMX95_DISPLAY=y)"
    return 1
  fi
  footprint=$(od -A n -t u8 -j 16 -N 8 "$bin" | tr -d ' ')
  size=$(stat -c %s "$bin")
  window=$(sed -n 's/^CONFIG_SRAM_SIZE=//p' "$dir/zephyr/.config")
  [ -n "$window" ] && [ "$footprint" -le $((window * 1024)) ] || {
    echo "the image needs $footprint bytes of RAM, zephyr,sram has ${window:-?} KiB"
    return 1
  }
  carve=$(sed -n 's/^CONFIG_YAKOGL_MALI_CARVEOUT_BYTES=//p' "$dir/zephyr/.config")
  [ -n "$carve" ] && [ "$size" -lt "$carve" ] || {
    echo "zephyr.bin is $size bytes, not under the carve-out's ${carve:-?}: the file holds the GPU's memory"
    return 1
  }
  for line in 'vi95_gl_test: build %s' 'verdin_imx95: WDOG3 armed: CS 0x%08x' 'board: watchdog armed' \
    'verdin_imx95: CSF firmware %u bytes embedded' \
    'verdin_imx95: GPU on over SCMI: ' 'verdin_imx95: the SCMI power-on stopped: '; do
    n=$(strings -n 20 "$bin" | grep -cF "$line") || true
    [ "$n" = 1 ] || { echo "zephyr.bin carries '$line' ${n:-0} times, not once"; return 1; }
  done
  n=$(strings -n 20 "$bin" | grep -cF 'verdin_imx95: display up: ') || true
  [ "${n:-0}" = 0 ] || { echo "zephyr.bin carries the display's bring-up line: the panel is in the image"; return 1; }
}

image_glmark2() {
  local dir=build/zephyr-werror/verdin_imx95-glmark2 bin footprint window
  tools/zephyr_image.sh --mali-fw verdin_imx95-glmark2 verdin_imx95/mimx9596/a55 glmark2 verdin_imx95-glmark2 "-DGLMARK2_SRC=${GLMARK2_SRC-}" || return $?
  bin="$dir/zephyr/zephyr.bin"
  grep -q '^CONFIG_YAKOGL_GPU_MALI=y$' "$dir/zephyr/.config" || { echo "the image is not built for the Mali"; return 1; }
  grep -q '^CONFIG_YAKOGL_BOARD_VERDIN_IMX95=y$' "$dir/zephyr/.config" ||
    { echo "the image has no board layer (CONFIG_YAKOGL_BOARD_VERDIN_IMX95)"; return 1; }
  grep -q '^CONFIG_YAKOGL_VERDIN_IMX95_DISPLAY=y$' "$dir/zephyr/.config" ||
    { echo "the glmark2 image runs on the panel: CONFIG_YAKOGL_VERDIN_IMX95_DISPLAY is not y"; return 1; }
  footprint=$(od -A n -t u8 -j 16 -N 8 "$bin" | tr -d ' ')
  window=$(sed -n 's/^CONFIG_SRAM_SIZE=//p' "$dir/zephyr/.config")
  [ -n "$window" ] && [ "$footprint" -le $((window * 1024)) ] || {
    echo "the image needs $footprint bytes of RAM, zephyr,sram has ${window:-?} KiB"
    return 1
  }
}

case "${1-}" in
triangle) image_triangle ;;
probes) image_probes ;;
gl_test) image_gl_test ;;
glmark2) image_glmark2 ;;
*)
  echo "usage: driver/zephyr/lib/board/verdin_imx95/images.sh <triangle|probes|gl_test|glmark2>" >&2
  exit 2
  ;;
esac
