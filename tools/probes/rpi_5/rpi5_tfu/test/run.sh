#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# Host test of tile_core.c on a model TFU, under ASan/UBSan.
#
# gate-row: row: host    rpi_5 rpi5_tfu: each answer of the TFU gives its own verdict (model)
# gate-row: run: tools/probes/rpi_5/rpi5_tfu/test/run.sh
# gate-row: rowkey: key_host_cc_row tools/probes/rpi_5/rpi5_tfu driver/src/v3d third_party/mesa-26.2.1/include third_party/mesa-26.2.1/src/broadcom/cle third_party/mesa-26.2.1/src/broadcom/common third_party/mesa-26.2.1/src/util
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../../../.." && pwd)
v3d=$root/driver/src/v3d
mesa=$root/third_party/mesa-26.2.1
out=$(mktemp -d "${TMPDIR:-/tmp}/rpi5_tfu_test.XXXXXX")
trap 'rm -rf "$out"' EXIT
${CC:-cc} -std=c11 -Wall -Wextra -Werror -D_GNU_SOURCE -DHAVE_ENDIAN_H -g -O2 \
	-fsanitize=address,undefined -fno-sanitize-recover=undefined \
	-I"$here/../src" -I"$v3d" -I"$v3d/generated" \
	-I"$mesa/src/broadcom" -I"$mesa/src" -I"$mesa/include" \
	-o "$out/tile_core_test" "$here/tile_core_test.c" "$here/../src/tile_core.c" \
	"$v3d/v3d_tex.c" "$v3d/v3d_tiling_mesa.c" "$v3d/v3d_tfu71.c" -lm
"$out/tile_core_test" "$out/log"
