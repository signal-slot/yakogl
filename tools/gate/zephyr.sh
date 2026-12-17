# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The Zephyr images' rows: one function per image or group of images,
# each a west build with -DYAKOGL_WERROR=ON that the rows of the
# check.rows files name. A part of tools/check.sh, loaded among its rows.

# One Zephyr image per GPU, built with -DYAKOGL_WERROR=ON: our C files (the
# gl_test suite, the samples' main.c, the OSAL and the layout pins) compile
# without a warning. The cargo rows never compile them, so the i.MX8MP and
# AM62P gl_test images carried three unused-function warnings (cases 142,
# 145, 148, dispatched only on the V3D) that nothing reported. Zephyr's own
# files stay outside -Werror (tisci.c warns). ZEPHYR_WS is the west
# workspace; without one the rows are gaps. About 1 min an image on a warm
# host (56, 58 and 46 s measured), so not in --quick.
zephyr_werror_image() {
  local board="$1" sample="$2" dir="build/zephyr-werror/$3"
  shift 3
  local mods log="$dir.log" root="$PWD" src
  # An example (examples/<name>) or a probe (tools/probes/...) is named by its
  # path from the checkout; a sample by its name under driver/samples/zephyr;
  # ws:<path> is a path in the west workspace (ws:zephyr/samples/hello_world).
  case "$sample" in
    examples/* | tools/*) src="$root/$sample" ;;
    ws:*) src="$ZEPHYR_WS/${sample#ws:}" ;;
    *) src="$root/driver/samples/zephyr/$sample" ;;
  esac
  mods=$(PATH="$ZEPHYR_WS/.venv/bin:$PATH" tools/cts/zephyr-modules.sh "$ZEPHYR_WS") || return 1
  mkdir -p build/zephyr-werror
  row_private "$dir" # read by this row only, and built pristine (-p always)
  if ! (cd "$ZEPHYR_WS" && PATH="$ZEPHYR_WS/.venv/bin:$PATH" ZEPHYR_BASE="$ZEPHYR_WS/zephyr" \
    west build -p always -b "$board" -d "$root/$dir" "$src" -- \
    "-DZEPHYR_MODULES=$mods" "-DYAKOGL_DIR=$root" -DYAKOGL_WERROR=ON "$@") >"$log" 2>&1 </dev/null; then
    # The whole log is the row's output: build/check-fail/ keeps it in the
    # CI's artifact, and its end (the lines check.sh prints) is the linker's
    # or ninja's own message, which a grep for 'error:' dropped (issue #25613).
    cat "$log"
    echo "(the whole log: $log)"
    return 1
  fi
  # EGL's display on Zephyr is the board layer's: the OSAL's present hook
  # (src/osal/osal_internal.h, yakogl_zephyr_present) is in an image of the
  # GL library with the board layer (CONFIG_YAKOGL_BOARD) and in no other. An
  # image without the layer then has no present op and single-buffered
  # window surfaces; a default that only refused at each swap left EGL
  # double-buffering with no display. NO_PRESENT_CHECK=1 leaves it out for a
  # sample that makes no GL call (gc_triangle): the linker drops the hook there.
  [ "${NO_PRESENT_CHECK-}" = 1 ] && return 0
  local syms has=0 want=0
  syms=$(nm --defined-only "$dir/zephyr/zephyr.elf") || { echo "nm could not read $dir/zephyr/zephyr.elf"; return 1; }
  grep -q ' yakogl_zephyr_present$' <<<"$syms" && has=1
  grep -q '^CONFIG_YAKOGL=y$' "$dir/zephyr/.config" &&
    grep -q '^CONFIG_YAKOGL_BOARD=y$' "$dir/zephyr/.config" && want=1
  [ "$has" = "$want" ] || {
    echo "$dir: yakogl_zephyr_present defined: $has, the GL library with CONFIG_YAKOGL_BOARD: $want (they must agree)"
    return 1
  }
}
# gc_triangle makes no GL call, so no present hook is linked: its image rows
# leave that check out.
zephyr_triangle_image() { NO_PRESENT_CHECK=1 zephyr_werror_image "$@"; }
# Every Zephyr image under tools/probes/rpi_5/ (each directory with a
# CMakeLists.txt and a prj.conf, whichever probes are there: no fixed list;
# common/ has neither file), built for rpi_5 with -Werror on our C files. One
# row for all of them, so a new probe needs no new row. A probe with a
# gate-variants file beside its CMakeLists.txt is built once more for each
# line of it (<name> <extra west arguments...>), so a build option of a probe
# is held to -Werror without a second row.
zephyr_rpi5_probe_images() {
  local d name n=0 vname vargs
  for d in tools/probes/rpi_5/*/; do
    d=${d%/}
    [ -f "$d/CMakeLists.txt" ] && [ -f "$d/prj.conf" ] || continue
    name=${d##*/}
    zephyr_werror_image rpi_5 "$d" "rpi_5-$name" || { echo "rpi_5 probe $name did not build"; return 1; }
    n=$((n + 1))
    [ -f "$d/gate-variants" ] || continue
    while read -r vname vargs; do
      case "$vname" in '' | '#'*) continue ;; esac
      # shellcheck disable=SC2086 # vargs is a list of arguments
      zephyr_werror_image rpi_5 "$d" "rpi_5-$name-$vname" $vargs || { echo "rpi_5 probe $name variant $vname did not build"; return 1; }
    done <"$d/gate-variants"
  done
  [ "$n" -gt 0 ] || { echo "no rpi_5 probe image under tools/probes/rpi_5/"; return 1; }
}
# examples/triangle-rust for one board: it builds, and its main() is the
# Rust one. The kernel's weak main() (kernel/main_weak.c) also links, so an
# image whose link lost the Rust main would build and boot an empty main.
zephyr_triangle_rust_image() {
  local elf="build/zephyr-werror/$2/zephyr/zephyr.elf" syms
  zephyr_werror_image "$1" examples/triangle-rust "$2" || return 1
  syms=$(nm "$elf") || return 1
  grep -qE '^[0-9a-f]+ T main$' <<<"$syms" && grep -qE '^[0-9a-f]+ T triangle_rust_main$' <<<"$syms" || {
    grep -E ' (main|triangle_rust_main)$' <<<"$syms"
    echo "^ main() is not the Rust one (examples/triangle-rust/CMakeLists.txt)"
    return 1
  }
}
# The image without a compiler (the precompiled shaders of gl_test's ES 1.00
# set its whole back end): it builds, and neither the compiler nor the
# scratch region the OSAL lends it (zephyr_shaderc_scratch.c) is in it.
zephyr_precompiled_only_image() {
  local elf=build/zephyr-werror/am62p-precompiled-only/zephyr/zephyr.elf syms
  zephyr_werror_image verdin_am62p/am62p54/a53 gl_test am62p-precompiled-only \
    -DCONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y -DCONFIG_SOC_AM62PX_A53_FEED_INHERITED_WDT=n \
    -DCONFIG_YAKOGL_SHADERC_PRECOMPILED_ONLY=y '-DCONFIG_YAKOGL_PRECOMPILED_APPS="gl_test_es100"' || return 1
  syms=$(nm "$elf") || return 1
  grep -q 'shaderc11precompiled5alone15SHC_PRECOMPILED' <<<"$syms" || {
    echo "the image has no SHC_PRECOMPILED back end"
    return 1
  }
  if grep -E 'yakogl_shaderc_scratch|shc_online_|7shaderc6online' <<<"$syms" | head -5 | grep .; then
    echo "^ the compiler or its scratch region is in the image without a compiler"
    return 1
  fi
}
# The direct-boot images (docs/notes/am62p-direct-boot.md,
# docs/notes/imx8mp-direct-boot.md): examples/triangle for each board's direct
# variant (the panel from cold, the boot-time marks), and the second-stage
# loader for each board with a payload linked in (a vector image from
# am62p-mkboot.py stage2-vectors, in the loader's own layout: the real
# payload needs the direct image, which the loader row does not build).
zephyr_direct_images() {
  # The direct images and the loader link Rust built with -Z build-std
  # (yakogl_add_rust_archive): a nightly, as the aarch64 cargo rows above use.
  local RUSTUP_TOOLCHAIN="${RUSTUP_TOOLCHAIN:-nightly}"
  export RUSTUP_TOOLCHAIN
  local v="$PWD/build/stage2-check-images"
  rm -rf "$v"
  python3 tools/am62p-mkboot.py stage2-vectors "$v" > /dev/null || return 1
  zephyr_werror_image verdin_am62p/am62p54/a53/direct examples/triangle am62p-direct-triangle || return 1
  zephyr_werror_image verdin_imx8mp/mimx8ml8/a53/direct examples/triangle imx8mp-direct-triangle || return 1
  zephyr_werror_image verdin_am62p/am62p54/a53 boot_stage2 am62p-boot-stage2 \
    "-DBOOT_STAGE2_PAYLOAD=$v/ok-deflate-small.img" || return 1
  zephyr_werror_image verdin_imx8mp/mimx8ml8/a53 boot_stage2 imx8mp-boot-stage2 \
    "-DBOOT_STAGE2_PAYLOAD=$v/ok-deflate-small.img" || return 1
  nm build/zephyr-werror/am62p-boot-stage2/zephyr/zephyr.elf | grep -q ' bs2_payload_start$' || {
    echo "the AM62P loader has no linked payload"
    return 1
  }
  # The Verdin iMX95's (docs/notes/imx95-direct-boot.md, section 5): BL33 at
  # 0x90200000 with the counted way back (BOOT_STAGE2_COUNT) and the board
  # glue's WDOG3 arming linked.
  zephyr_werror_image verdin_imx95/mimx9596/a55 boot_stage2 imx95-boot-stage2 \
    "-DBOOT_STAGE2_PAYLOAD=$v/ok-deflate-small.img" || return 1
  local s95
  s95=$(nm --defined-only build/zephyr-werror/imx95-boot-stage2/zephyr/zephyr.elf) || return 1
  for s in bs2_payload_start bs2_count_run bs2_count_back yd_wdog32_start yd_wdog32_confirm verdin_imx95_reset; do
    grep -q " $s\$" <<<"$s95" || { echo "the Verdin iMX95 loader does not link $s"; return 1; }
  done
  grep -q '^CONFIG_SRAM_BASE_ADDRESS=0x90200000$' build/zephyr-werror/imx95-boot-stage2/zephyr/.config ||
    { echo "the Verdin iMX95 loader is not linked at 0x90200000 (BL33)"; return 1; }
}
# The NanoPC-T6 image (Z1): it builds, and its watchdog glue is in it: the
# EARLY hook resets the GIC's EOI mode, the report, the feeder, and the image
# carries the marker driver/tools/kexec-zephyr/nanopc-t6.sh requires. That
# WDT0 is armed before every init hook (from z_arm64_el1_plat_init, MMU off)
# is checked after every nanopc_t6 image's link, this one's included:
# driver/zephyr/lib/board/nanopc_t6/check_early_hooks.cmake.
zephyr_nanopc_t6_image() {
  local dir=build/zephyr-werror/nanopc_t6 syms marker
  zephyr_werror_image nanopc_t6 tools/probes/nanopc_t6/t6_hello nanopc_t6 || return 1
  syms=$(nm "$dir/zephyr/zephyr.elf") || return 1
  for s in yd_t6_early_arm __init_t6_gic_eoi_reset __init_t6_wdt_report __init_t6_wdt_feed_start; do
    grep -qE " $s\$" <<<"$syms" || { echo "zephyr.elf has no $s: the nanopc_t6 watchdog glue is not in the image"; return 1; }
  done
  marker=$(strings -n 20 "$dir/zephyr/zephyr.bin" | grep -c '^yakogl-wdt: nanopc_t6 WDT0 armed at boot; ') || true
  [ "$marker" = 1 ] || { echo "zephyr.bin carries the watchdog marker ${marker:-0} times, not once"; return 1; }
}
# Z3's probe (t6_fw) and Z4's (t6_submit) embed the CSF firmware,
# driver/src/fw/mali_csffw_blob.h (gitignored, never committed); $2 names
# the probe. With the board's file at <fw> the header is
# made from it first (driver/tools/mkmalifw.sh), and replaced only when its
# bytes differ, so a header from another file never builds the image; without
# the file an existing header is used, as the AM62P rows use pvr_fw_blob.h.
# The two rows may run at once (--jobs): each makes its own copy and renames
# it into place, so neither build reads a header half written by the other.
# zephyr_nanopc_t6_fw_image <fw> <name> [<sample> <dir>]: the probe
# tools/probes/nanopc_t6/<name> by default; <name> also names the row's own
# copy of the header.
zephyr_nanopc_t6_fw_image() {
  mali_csffw_header "$1" "$2" || return 1
  zephyr_werror_image nanopc_t6 "${3:-tools/probes/nanopc_t6/$2}" "${4:-nanopc_$2}"
}
# mali_csffw_header <fw> <name>: driver/src/fw/mali_csffw_blob.h made from
# <fw> when it is there, as above (<name> names this row's own copy).
mali_csffw_header() {
  local f="$1" probe="$2" h=driver/src/fw/mali_csffw_blob.h t="build/zephyr-werror/mali_csffw_blob.$2.h"
  if [ -f "$f" ]; then
    mkdir -p build/zephyr-werror
    bash driver/tools/mkmalifw.sh "$f" "$t" || return 1
    cmp -s "$t" "$h" || { mkdir -p "${h%/*}" && cp "$t" "$h.$probe.new" && mv "$h.$probe.new" "$h"; } || return 1
  fi
}
# A GL image on the NanoPC-T6's Mali, <fw> <sample> <build name> (gl_test:
# driver/samples/zephyr/gl_test, boards/nanopc_t6.conf; examples/triangle:
# the board layer, driver/zephyr/lib/board/nanopc_t6/app.conf): it builds
# with the firmware embedded (its link checks that WDT0 is armed before
# every init hook, check_early_hooks.cmake), and the image is one
# driver/tools/kexec-zephyr/nanopc-t6.sh would load: one
# watchdog marker, the RAM footprint (the AArch64 header's image_size) inside
# zephyr,sram (the window), and the file at most kexec_zephyr's 64 MiB
# (IMG_MAX). The file is also smaller than the carve-out: the OSAL's memory
# is .noinit (src/osal/zephyr_mali.c) and must not be in zephyr.bin, where
# the carve-out would count against IMG_MAX.
zephyr_nanopc_t6_mali_image() {
  local dir="build/zephyr-werror/$3" bin footprint size window marker carve
  zephyr_nanopc_t6_fw_image "$1" "${2##*/}" "$2" "$3" || return 1
  bin="$dir/zephyr/zephyr.bin"
  marker=$(strings -n 20 "$bin" | grep -c '^yakogl-wdt: nanopc_t6 WDT0 armed at boot; ') || true
  [ "$marker" = 1 ] || { echo "zephyr.bin carries the watchdog marker ${marker:-0} times, not once"; return 1; }
  footprint=$(od -A n -t u8 -j 16 -N 8 "$bin" | tr -d ' ')
  size=$(stat -c %s "$bin")
  window=$(sed -n 's/^CONFIG_SRAM_SIZE=//p' "$dir/zephyr/.config")
  [ -n "$window" ] && [ "$footprint" -le $((window * 1024)) ] || {
    echo "the image needs $footprint bytes of RAM, zephyr,sram has ${window:-?} KiB"
    return 1
  }
  [ "$size" -le $((64 << 20)) ] || { echo "zephyr.bin is $size bytes; kexec_zephyr reads at most 64 MiB"; return 1; }
  grep -q '^CONFIG_YAKOGL_GPU_MALI=y$' "$dir/zephyr/.config" || { echo "the image is not built for the Mali"; return 1; }
  carve=$(sed -n 's/^CONFIG_YAKOGL_MALI_CARVEOUT_BYTES=//p' "$dir/zephyr/.config")
  [ -n "$carve" ] && [ "$size" -lt "$carve" ] || {
    echo "zephyr.bin is $size bytes, not under the carve-out's ${carve:-?}: the file holds the GPU's memory"
    return 1
  }
}
# examples/triangle on the Verdin iMX95 (i.MX 95, Mali-G310; the board
# driver/boards/toradex/verdin_imx95, the glue driver/zephyr/lib/board/
# verdin_imx95): built only, no board yet (docs/standalone-boot.md, "Toradex
# Verdin iMX95"). It builds for the Mali with the board layer and the CSF
# firmware embedded (the T6's file, $1, made into the header as
# zephyr_nanopc_t6_fw_image does), and the image is what that section's
# U-Boot route would load: the RAM footprint (the AArch64 header's
# image_size) inside zephyr,sram; the GPU's bring-up in it (the firmware's
# line and the SCMI power-on's lines, once each; no "STUB:" line about the
# GPU); the screen in it on its default output, the X12 LVDS display
# (CONFIG_YAKOGL_VERDIN_IMX95_DISPLAY and _DISPLAY_X12_LVDS, the board
# layer's display lines once each and the X12 line, verdin_imx95_lvds.c,
# yd_imx95_lvds_up linked, and no "no display yet" refusal); and WDOG3's
# (driver/zephyr/lib/board/verdin_imx95/verdin_imx95_wdog.c): its armed line
# and the board layer's "board: watchdog armed" once each, its arming entry
# (ip::wdog32's yd_wdog32_start) linked, and no "STUB:" line about the watchdog;
# and the record without a console (CONFIG_YAKOGL_VERDIN_IMX95_RECORD_BBM,
# verdin_imx95_record.c): its sink line once and the BBM store
# (yd_imx95_bbm_record_store, soc::imx95::bbm) linked, the record
# tools/board.sh imx95 reads back from Linux (docs/standalone-boot.md).
zephyr_verdin_imx95_triangle_image() {
  local dir=build/zephyr-werror/verdin_imx95-triangle bin footprint window line n
  mali_csffw_header "$1" verdin_imx95-triangle || return 1
  zephyr_werror_image verdin_imx95/mimx9596/a55 examples/triangle verdin_imx95-triangle || return 1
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
  nm --defined-only "$dir/zephyr/zephyr.elf" | grep -q ' yd_wdog32_start$' ||
    { echo "zephyr.elf does not link yd_wdog32_start (WDOG3's arming)"; return 1; }
  nm --defined-only "$dir/zephyr/zephyr.elf" | grep -q ' yd_imx95_bbm_record_store$' ||
    { echo "zephyr.elf does not link yd_imx95_bbm_record_store (the record's BBM sink)"; return 1; }
  nm --defined-only "$dir/zephyr/zephyr.elf" | grep -q ' yd_imx95_lvds_up$' ||
    { echo "zephyr.elf does not link yd_imx95_lvds_up (the X12 picture)"; return 1; }
}
# Every Zephyr image under tools/probes/verdin_imx95/ (a directory with a
# CMakeLists.txt and a prj.conf: imx95_wdog, imx95_scmi, imx95_ident,
# imx95_fw, imx95_dsi_ids, imx95_lvds_ids as present;
# tools/probes/verdin_imx95/README.md),
# built for the Verdin iMX95's A55 with -Werror on our C files: built only,
# the board is not in the farm. One row for all of them, so a new probe needs
# no new row. imx95_fw embeds the CSF firmware ($1, made into the header as
# the triangle row does). Each image carries the WDOG3 arming of the board
# glue (yd_wdog32_start linked, "board: watchdog armed" once) and its probe's
# verdict lines; imx95_wdog alone is built with the feeding off.
zephyr_verdin_imx95_probe_images() {
  local d name n=0 dir bin c
  mali_csffw_header "$1" verdin_imx95-probes || return 1
  for d in tools/probes/verdin_imx95/*/; do
    d=${d%/}
    [ -f "$d/CMakeLists.txt" ] && [ -f "$d/prj.conf" ] || continue
    name=${d##*/}
    dir=build/zephyr-werror/verdin_imx95-$name
    bin=$dir/zephyr/zephyr.bin
    zephyr_werror_image verdin_imx95/mimx9596/a55 "$d" "verdin_imx95-$name" ||
      { echo "verdin_imx95 probe $name did not build"; return 1; }
    nm --defined-only "$dir/zephyr/zephyr.elf" | grep -q ' yd_wdog32_start$' ||
      { echo "$name: zephyr.elf does not link yd_wdog32_start (WDOG3's arming)"; return 1; }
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
# gl_test on the Verdin iMX95's Mali-G310 (driver/samples/zephyr/gl_test with
# verdin_imx95.conf after the board layer's app.conf, ../common/
# verdin_imx95.cmake; src/main_mali.c, the T6's main): built only, no board
# yet (docs/notes/pre-study-imx95.md, B5). It builds with the firmware
# embedded ($1, as the triangle row), and the image is a read-back image the
# U-Boot route would load: the board layer on, the display off
# (CONFIG_YAKOGL_VERDIN_IMX95_DISPLAY not y, no display line in the file), the
# RAM footprint (the AArch64 header's image_size) inside zephyr,sram, the file
# smaller than the carve-out (the OSAL's memory is .noinit, not in zephyr.bin),
# the build line, the GPU's bring-up lines and WDOG3's armed line once each,
# and the record's BBM sink (board-sh's verdin_imx95_record.c) linked.
zephyr_verdin_imx95_gltest_image() {
  local dir=build/zephyr-werror/verdin_imx95-gl_test bin footprint size window carve line n
  mali_csffw_header "$1" verdin_imx95-gl_test || return 1
  zephyr_werror_image verdin_imx95/mimx9596/a55 gl_test verdin_imx95-gl_test || return 1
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
# glmark2-es2 for the Verdin iMX95 (driver/samples/zephyr/glmark2 with
# boards/verdin_imx95_mimx9596_a55.conf): it builds with the firmware embedded
# ($1) from the glmark2 checkout GLMARK2_SRC, for the Mali with the board layer
# and the panel on, the RAM footprint inside zephyr,sram.
zephyr_verdin_imx95_glmark2_image() {
  local dir=build/zephyr-werror/verdin_imx95-glmark2 bin footprint window
  mali_csffw_header "$1" verdin_imx95-glmark2 || return 1
  zephyr_werror_image verdin_imx95/mimx9596/a55 glmark2 verdin_imx95-glmark2 "-DGLMARK2_SRC=$GLMARK2_SRC" || return 1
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
# The STM32MP257F-DK's return-trial image (mp2_hello, issues #7 and #1281)
# with the board layer's OP-TEE watchdog on (its prj.conf leaves it off, for
# the runner's MP2_NO_WATCHDOG=1 step): it builds, and it carries the layer's
# watchdog marker once (driver/zephyr/lib/board/stm32mp2/stm32mp2_wdog.c, the
# "gc_wdog_arm: armed" line tools/board-stm32mp2.sh refuses an image
# without). That the layer's early code is what the image runs is checked
# after every stm32mp2 image's link (stm32mp2/check_early_hooks.cmake).
zephyr_stm32mp2_hello_image() {
  local dir=build/zephyr-werror/stm32mp257f_dk-mp2_hello marker
  zephyr_werror_image stm32mp257f_dk/stm32mp257fxx/a35 tools/probes/stm32mp257f_dk/mp2_hello \
    stm32mp257f_dk-mp2_hello -DCONFIG_YAKOGL_STM32MP2_WDOG=y || return 1
  marker=$(strings -n 20 "$dir/zephyr/zephyr.bin" | grep -c '^gc_wdog_arm: armed OP-TEE arm,smc-wdt ') || true
  [ "$marker" = 1 ] || { echo "zephyr.bin carries the watchdog marker ${marker:-0} times, not once"; return 1; }
}
