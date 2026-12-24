#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Build uapi_pins.c against the vendored uAPI headers of Mesa 26.2.1,
# run it, and compare its output with uapi_pins.expected (the pins
# src/uapi.rs tests include).
#
#   tools/mali/panfrost/uapi_pins.sh
#
# The headers are third_party/mesa-26.2.1/include/drm-uapi/panfrost_drm.h
# and drm.h; no other copy is used. Without panfrost_drm.h in the tree the
# script says so and exits 2: nothing was compared.
# UAPI_PINS_UPDATE=1 rewrites uapi_pins.expected instead of comparing.
# The host build always runs. The aarch64 build runs too when
# aarch64-linux-gnu-gcc and qemu-aarch64 are on PATH, and both must agree;
# without them the script says that the aarch64 run was not made.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
inc=$(cd "$here/../../.." && pwd)/third_party/mesa-26.2.1/include/drm-uapi
if [ ! -f "$inc/panfrost_drm.h" ]; then
  echo "uapi_pins.sh: $inc/panfrost_drm.h is not in this tree (it is vendored by its own change); nothing compared" >&2
  exit 2
fi
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
gcc -Wall -Werror -I"$inc" -o "$tmp/host" "$here/uapi_pins.c"
"$tmp/host" > "$tmp/host.out"
[ -s "$tmp/host.out" ] || { echo "uapi_pins.sh: the host run printed nothing" >&2; exit 1; }
if command -v aarch64-linux-gnu-gcc >/dev/null && command -v qemu-aarch64 >/dev/null; then
  aarch64-linux-gnu-gcc -static -Wall -Werror -I"$inc" -o "$tmp/a64" "$here/uapi_pins.c"
  qemu-aarch64 "$tmp/a64" > "$tmp/a64.out"
  cmp "$tmp/a64.out" "$tmp/host.out" || { echo "uapi_pins.sh: aarch64 and host differ" >&2; exit 1; }
  echo "uapi_pins.sh: aarch64 (qemu-aarch64) and host agree"
else
  echo "uapi_pins.sh: no aarch64-linux-gnu-gcc or qemu-aarch64 on PATH: the aarch64 run was not made"
fi
if [ "${UAPI_PINS_UPDATE-}" = 1 ]; then
  cp "$tmp/host.out" "$here/uapi_pins.expected"
  echo "uapi_pins.sh: rewrote uapi_pins.expected ($(wc -l < "$tmp/host.out") lines)"
else
  diff "$tmp/host.out" "$here/uapi_pins.expected" && echo "uapi_pins.sh: $(wc -l < "$tmp/host.out") pins match uapi_pins.expected"
fi
