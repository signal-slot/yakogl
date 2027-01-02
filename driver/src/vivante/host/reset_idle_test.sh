#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
#
# reset_idle_test.sh: build and run reset_idle_test.c (its header says what it
# checks): the GPU reset a measurement asks for between two kicks does what a
# recovery's reset and init do, waits for the kicks in flight, is refused when
# they do not retire, and is not counted as a recovery. Host only, a simulated
# clock, under a second.
#
# gate-row: row: host    vivante requested GPU reset: idle, reset, init, next kick; refused with a kick in flight
# gate-row: run: driver/src/vivante/host/reset_idle_test.sh
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
out=$(mktemp -d "${TMPDIR:-/tmp}/reset_idle_test.XXXXXX")
trap 'rm -rf "$out"' EXIT

# Only what the test calls is linked, as in stall_dump_test.sh.
"${CC:-cc}" -std=gnu11 -O1 -Wall -Wextra -Werror -Wno-unused-parameter \
  -ffunction-sections -fdata-sections -Wl,--gc-sections \
  -I"$here/shim" -I"$here/.." \
  -DCONFIG_YAKOGL_DRV_GPU_VIVANTE_LOG_LEVEL=0 \
  -o "$out/reset_idle_test" "$here/reset_idle_test.c"
"$out/reset_idle_test"
