#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# direct_images.sh: the direct-boot images (docs/notes/am62p-direct-boot.md,
# docs/notes/imx8mp-direct-boot.md): examples/triangle for each board's
# direct variant (the panel from cold, the boot-time marks), and this
# second-stage loader for each board with a payload linked in (a vector image
# from am62p-mkboot.py stage2-vectors, in the loader's own layout: the real
# payload needs the direct image, which the loader row does not build). The
# Verdin iMX95's (docs/notes/imx95-direct-boot.md, section 5): BL33 at
# 0x90200000 with the counted way back (BOOT_STAGE2_COUNT) and the board
# glue's WDOG3 arming linked. Each image by tools/zephyr_image.sh; the
# gate's row is in check.rows beside this script.
set -u
cd "$(dirname "$0")/../../../.." || exit 2
# The direct images and the loader link Rust built with -Z build-std
# (yakogl_add_rust_archive): a nightly, as the aarch64 cargo rows use.
export RUSTUP_TOOLCHAIN="${RUSTUP_TOOLCHAIN:-nightly}"
v=$PWD/build/stage2-check-images
rm -rf "$v"
python3 tools/am62p-mkboot.py stage2-vectors "$v" > /dev/null || exit 1
tools/zephyr_image.sh verdin_am62p/am62p54/a53/direct examples/triangle am62p-direct-triangle || exit $?
tools/zephyr_image.sh verdin_imx8mp/mimx8ml8/a53/direct examples/triangle imx8mp-direct-triangle || exit $?
tools/zephyr_image.sh verdin_am62p/am62p54/a53 boot_stage2 am62p-boot-stage2 \
  "-DBOOT_STAGE2_PAYLOAD=$v/ok-deflate-small.img" || exit $?
tools/zephyr_image.sh verdin_imx8mp/mimx8ml8/a53 boot_stage2 imx8mp-boot-stage2 \
  "-DBOOT_STAGE2_PAYLOAD=$v/ok-deflate-small.img" || exit $?
nm build/zephyr-werror/am62p-boot-stage2/zephyr/zephyr.elf | grep -q ' bs2_payload_start$' || {
  echo "the AM62P loader has no linked payload"
  exit 1
}
tools/zephyr_image.sh verdin_imx95/mimx9596/a55 boot_stage2 imx95-boot-stage2 \
  "-DBOOT_STAGE2_PAYLOAD=$v/ok-deflate-small.img" || exit $?
s95=$(nm --defined-only build/zephyr-werror/imx95-boot-stage2/zephyr/zephyr.elf) || exit 1
for s in bs2_payload_start bs2_count_run bs2_count_back yd_wdog32_arm verdin_imx95_reset; do
  grep -q " $s\$" <<<"$s95" || { echo "the Verdin iMX95 loader does not link $s"; exit 1; }
done
grep -q '^CONFIG_SRAM_BASE_ADDRESS=0x90200000$' build/zephyr-werror/imx95-boot-stage2/zephyr/.config ||
  { echo "the Verdin iMX95 loader is not linked at 0x90200000 (BL33)"; exit 1; }
