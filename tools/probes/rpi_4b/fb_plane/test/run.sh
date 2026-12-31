#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# Host test of plane_core.c on a model display, under ASan/UBSan.
#
# gate-row: row: host    rpi_4b fb_plane: each answer of the firmware gives its own verdict (model)
# gate-row: run: tools/probes/rpi_4b/fb_plane/test/run.sh
# gate-row: rowkey: key_host_cc_row tools/probes/rpi_4b/fb_plane
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=$(mktemp -d "${TMPDIR:-/tmp}/fb_plane_test.XXXXXX")
trap 'rm -rf "$out"' EXIT
${CC:-cc} -std=c11 -Wall -Wextra -Werror -g -O1 \
	-fsanitize=address,undefined -fno-sanitize-recover=undefined \
	-I"$here/../src" -o "$out/plane_core_test" "$here/plane_core_test.c" "$here/../src/plane_core.c"
"$out/plane_core_test" >"$out/log" || { grep VERDICT "$out/log"; exit 1; }
