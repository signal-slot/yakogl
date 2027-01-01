#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
#
# build.sh - builds the capture library for the board's aarch64 Linux.
#
#   tools/vivante/galcore-capture/build.sh [outdir]
#     outdir     default: build/galcore-capture of the checkout (gitignored)
#     CROSS_GCC  an aarch64 Linux gcc. Default: the one of the dependency
#                layout (MALI_DEQP_TOOLCHAIN, made with `tools/cts/deps-env.sh
#                --build --board nanopc_t6 MALI_DEQP_TOOLCHAIN`), else
#                aarch64-linux-gnu-gcc on PATH
#
# Prints the library's path and the newest glibc symbol version it needs.
set -euo pipefail

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
root=$(cd "$here/../../.." && pwd)
out=${1:-$root/build/galcore-capture}
gcc=${CROSS_GCC:-}
if [ -z "$gcc" ]; then
	gcc=$("$root/tools/cts/deps-env.sh" --layout)/debian-trixie-arm64-cross/bin/aarch64-linux-gnu-gcc
	[ -x "$gcc" ] || gcc=aarch64-linux-gnu-gcc
fi
command -v "$gcc" >/dev/null || {
	echo "build.sh: no aarch64 Linux gcc: set CROSS_GCC, or make MALI_DEQP_TOOLCHAIN (see the header)" >&2
	exit 2
}
mkdir -p "$out"
lib=$out/libgalcore_capture.so
"$gcc" -std=gnu11 -O2 -Wall -Wextra -Werror -fPIC -shared -fvisibility=hidden \
	-Wl,-z,defs -o "$lib" "$here/galcore_capture.c" -ldl -lpthread
# e_machine of the ELF header: 183 is aarch64
[ "$(od -An -tu2 -j18 -N2 "$lib" | tr -d ' ')" = 183 ] || {
	echo "build.sh: $gcc did not build for aarch64" >&2
	exit 1
}
echo "$lib (needs $(grep -ao 'GLIBC_[0-9.]*' "$lib" | sort -uV | tail -1))"
