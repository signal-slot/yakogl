#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# zephyr_image.sh [--no-present-check] [--mali-fw <copy>] <board> <sample> <name> [<cmake argument>...]
#
# One Zephyr image of the gate (the `zephyr` rows of the check.rows files
# beside the images' sources), built with -DYAKOGL_WERROR=ON into
# build/zephyr-werror/<name>: our C files (the gl_test suite, the samples'
# main.c, the OSAL and the layout pins) compile without a warning. The cargo
# rows never compile them, so the i.MX8MP and AM62P gl_test images carried
# three unused-function warnings (cases 142, 145, 148, dispatched only on the
# V3D) that nothing reported. Zephyr's own files stay outside -Werror
# (tisci.c warns). About 1 min an image on a warm host (56, 58 and 46 s
# measured), so the rows are not in --quick. No input key: an image's inputs
# include the west workspace and the Zephyr SDK, thousands of files outside
# the checkout, and a module edited in place moves no revision a key could
# read; so the images are built every time.
#
# <sample>: an example (examples/<name>) or a probe (tools/probes/...) by its
# path from the checkout; ws:<path> a path in the west workspace
# (ws:zephyr/samples/hello_world); else a sample under driver/samples/zephyr.
#
# --no-present-check: EGL's display on Zephyr is the board layer's: the
# OSAL's present hook (src/osal/osal_internal.h, yakogl_zephyr_present) is in
# an image of the GL library with the board layer (CONFIG_YAKOGL_BOARD) and
# in no other. An image without the layer then has no present op and
# single-buffered window surfaces; a default that only refused at each swap
# left EGL double-buffering with no display. The option leaves that check
# out for a sample that makes no GL call (gc_triangle): the linker drops the
# hook there.
#
# --mali-fw <copy>: the image embeds the Mali-G610's CSF firmware,
# driver/src/fw/mali_csffw_blob.h (gitignored, never committed), made from
# the board's file at MALI_CSFFW (tools/cts/deps.toml; when unset,
# deps-env.sh's place for it) by driver/tools/mkmalifw.sh first, and
# replaced only when its bytes differ, so a header from another file never
# builds the image; without the file an existing header is used, as the
# AM62P rows use pvr_fw_blob.h. Without either, exit 77: the row is a gap
# naming the file. Rows may run at once (--jobs): each makes its own copy
# (<copy> names it) and renames it into place, so no build reads a header
# half written by another.
#
# Environment: ZEPHYR_WS, the west workspace (by its real path: given through
# a symbolic link, Zephyr's CMake sees linker snippets under the real
# ZEPHYR_BASE as foreign files; zephyr/linker_snippets.cmake rewrites them
# now, and the real path is still what is passed); MALI_CSFFW;
# YAKOGL_CHECK_ROW_PRIVATE (tools/check.sh: the file that lists what only
# this row reads, removed after it passed under YAKOGL_CHECK_PRUNE=1).
set -u
cd "$(dirname "$0")/.." || exit 2
present_check=1
mali_copy=
while :; do
  case "${1-}" in
  --no-present-check) present_check=0; shift ;;
  --mali-fw) mali_copy=${2:?--mali-fw needs a copy name}; shift 2 ;;
  *) break ;;
  esac
done
[ $# -ge 3 ] || { echo "usage: tools/zephyr_image.sh [--no-present-check] [--mali-fw <copy>] <board> <sample> <name> [<cmake argument>...]" >&2; exit 2; }
board=$1 sample=$2 dir=build/zephyr-werror/$3
shift 3
[ -n "${ZEPHYR_WS-}" ] && [ -d "$ZEPHYR_WS/zephyr" ] ||
  { echo "zephyr_image.sh: no west workspace at ZEPHYR_WS='${ZEPHYR_WS-}' (set ZEPHYR_WS)"; exit 77; }
ZEPHYR_WS=$(readlink -f "$ZEPHYR_WS")
root=$PWD
mkdir -p build/zephyr-werror || exit 1

if [ -n "$mali_copy" ]; then
  fw=${MALI_CSFFW:-$(tools/cts/deps-env.sh --layout)/mali-csffw/mali_csffw.bin}
  h=driver/src/fw/mali_csffw_blob.h
  if [ -f "$fw" ]; then
    t=build/zephyr-werror/mali_csffw_blob.$mali_copy.h
    bash driver/tools/mkmalifw.sh "$fw" "$t" || exit 1
    cmp -s "$t" "$h" || { mkdir -p "${h%/*}" && cp "$t" "$h.$mali_copy.new" && mv "$h.$mali_copy.new" "$h"; } || exit 1
  elif [ ! -f "$h" ]; then
    echo "zephyr_image.sh: $fw is missing (the board's CSF firmware, from which driver/tools/mkmalifw.sh makes $h:" \
      "tools/cts/deps-env.sh --build MALI_CSFFW fetches it, or name the board's file in MALI_CSFFW): not built"
    exit 77
  fi
fi

case "$sample" in
examples/* | tools/*) src="$root/$sample" ;;
ws:*) src="$ZEPHYR_WS/${sample#ws:}" ;;
*) src="$root/driver/samples/zephyr/$sample" ;;
esac
mods=$(PATH="$ZEPHYR_WS/.venv/bin:$PATH" tools/cts/zephyr-modules.sh "$ZEPHYR_WS") || exit 1
# read by this row only, and built pristine (-p always)
[ -z "${YAKOGL_CHECK_ROW_PRIVATE-}" ] || echo "$dir" >> "$YAKOGL_CHECK_ROW_PRIVATE"
log=$dir.log
if ! (cd "$ZEPHYR_WS" && PATH="$ZEPHYR_WS/.venv/bin:$PATH" ZEPHYR_BASE="$ZEPHYR_WS/zephyr" \
  west build -p always -b "$board" -d "$root/$dir" "$src" -- \
  "-DZEPHYR_MODULES=$mods" "-DYAKOGL_DIR=$root" -DYAKOGL_WERROR=ON "$@") >"$log" 2>&1 </dev/null; then
  grep -E 'error:|Error ' "$log" | head -20
  echo "(the whole log: $log)"
  exit 1
fi
[ "$present_check" = 1 ] || exit 0
has=0 want=0
syms=$(nm --defined-only "$dir/zephyr/zephyr.elf") || { echo "nm could not read $dir/zephyr/zephyr.elf"; exit 1; }
grep -q ' yakogl_zephyr_present$' <<<"$syms" && has=1
grep -q '^CONFIG_YAKOGL=y$' "$dir/zephyr/.config" &&
  grep -q '^CONFIG_YAKOGL_BOARD=y$' "$dir/zephyr/.config" && want=1
[ "$has" = "$want" ] || {
  echo "$dir: yakogl_zephyr_present defined: $has, the GL library with CONFIG_YAKOGL_BOARD: $want (they must agree)"
  exit 1
}
