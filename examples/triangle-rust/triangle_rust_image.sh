#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# triangle_rust_image.sh <board> <name>: examples/triangle-rust for one board:
# it builds (tools/zephyr_image.sh), and its main() is the Rust one. The
# kernel's weak main() (kernel/main_weak.c) also links, so an image whose
# link lost the Rust main would build and boot an empty main. The gate's
# rows are in check.rows beside this script.
set -u
cd "$(dirname "$0")/../.." || exit 2
[ $# -eq 2 ] || { echo "usage: examples/triangle-rust/triangle_rust_image.sh <board> <name>" >&2; exit 2; }
elf=build/zephyr-werror/$2/zephyr/zephyr.elf
tools/zephyr_image.sh "$1" examples/triangle-rust "$2" || exit $?
syms=$(nm "$elf") || exit 1
grep -qE '^[0-9a-f]+ T main$' <<<"$syms" && grep -qE '^[0-9a-f]+ T triangle_rust_main$' <<<"$syms" || {
  grep -E ' (main|triangle_rust_main)$' <<<"$syms"
  echo "^ main() is not the Rust one (examples/triangle-rust/CMakeLists.txt)"
  exit 1
}
