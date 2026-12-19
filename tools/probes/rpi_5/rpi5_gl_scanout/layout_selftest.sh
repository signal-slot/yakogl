#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
#   sh tools/probes/rpi_5/rpi5_gl_scanout/layout_selftest.sh
#
# Builds test/layout_test.c with the host's cc against the driver's
# driver/src/v3d/v3d_frame.c at V3D_CL_VER 71 (the include set of the Zephyr
# image: driver/src/v3d, its generated packers and the vendored Mesa headers;
# no Mesa build), with v3d_frame71_tri.c and rpi5_triangle's Mesa shaders, and
# runs it: the frame's tiling and tile memory at 1920x1080
# (docs/notes/rpi5-gl-scanout.md section 7), src/gl_layout.h's buffers and GPU
# VA window (section 4), and the triangle frame gl_frame.c builds (y0_top
# viewport) fitting its lists with the shader record of the Mesa header.
# Exit 0 when every check passed, 1 otherwise (also when it does not build),
# 77 when there is no host C compiler (tools/check.sh counts that as a gap).
# The binary goes to $TMPDIR, removed at the end; nothing is written into
# the repository.
#
# rpi5_gl_scanout's frame layout: test/layout_test.c built with the host cc
# against driver/src/v3d/v3d_frame.c at V3D_CL_VER 71, v3d_frame71_tri.c and
# tools/v3d/tri-shaders71, so a change of those reaches it too. Exit 77 (no
# host cc) is a gap.
# gate-row: row: tools   rpi5_gl_scanout frame layout at 1920x1080 (host cc, V3D 7.1)
# gate-row: run: selftest_row tools/probes/rpi_5/rpi5_gl_scanout/layout_selftest.sh
set -u
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../../.." && pwd)
mt=$root/third_party/mesa-26.2.1
cc=${CC:-cc}
tmp=$(mktemp -d "${TMPDIR:-/tmp}/rpi5_gl_layout.XXXXXX") || exit 1
trap 'rm -rf "$tmp"' EXIT INT TERM

if ! command -v "$cc" >/dev/null 2>&1; then
    echo "layout_selftest: no host C compiler ($cc): the layout was NOT checked"
    exit 77
fi

if ! "$cc" -std=c11 -O1 -Wall -Wextra -Werror -D_GNU_SOURCE -DHAVE_ENDIAN_H -DV3D_CL_VER=71 \
    -I"$here/src" -I"$root/driver/src/v3d" -I"$root/driver/src/v3d/generated" \
    -I"$mt/src/broadcom" -I"$mt/src" -I"$mt/include" \
    -I"$here/../rpi5_triangle/src" -I"$root/tools/v3d/tri-shaders71" -DRPI5_TRI_OURS=0 \
    "$here/test/layout_test.c" "$here/../rpi5_triangle/src/shaders.c" \
    "$root/driver/src/v3d/v3d_frame.c" "$root/driver/src/v3d/v3d_frame71_tri.c" -lm -o "$tmp/layout_test" \
    >"$tmp/build.log" 2>&1; then
    tail -20 "$tmp/build.log"
    echo "layout_selftest: the host build failed"
    exit 1
fi
"$tmp/layout_test"
