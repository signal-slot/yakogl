#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# sdlog_gpt_test.sh: the GPT range check of ../sdlog_mp2.c on the host. The
# check decides whether the DK image may write its printk ring to raw sectors
# of the boot card (CONFIG_YAKOGL_STM32MP2_SDLOG); it has no Zephyr in it, so
# sdlog_gpt_test.c includes the file with MP2_SDLOG_GPT_ONLY and runs it on
# synthetic GPTs: the free range is accepted, and an overlap with a
# partition, a range that reaches the backup GPT, a bad header or entry-array
# CRC and the other malformed headers are refused (sdlog_gpt_test.c's header).
# Host only, under a second; the host C compiler is the one tool.
# gate-row: row: host    stm32mp2 sdlog GPT range check: free range accepted, overlaps and bad CRCs refused
# gate-row: run: driver/zephyr/lib/board/stm32mp2/host/sdlog_gpt_test.sh
# gate-row: rowkey: key_host_cc_row driver/zephyr/lib/board/stm32mp2/host/sdlog_gpt_test.sh
# gate-row:   driver/zephyr/lib/board/stm32mp2/host/sdlog_gpt_test.c driver/zephyr/lib/board/stm32mp2/sdlog_mp2.c
#
#   sdlog_gpt_test.sh [outdir]
#     outdir  default: a new directory under ${TMPDIR:-/tmp}
#
# Exit 0 when the test printed "stm32mp2_sdlog_gpt: N checks, 0 failed" with
# N above 0; 1 otherwise.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
out=${1:-$(mktemp -d "${TMPDIR:-/tmp}/mp2_sdlog_gpt.XXXXXX")}
mkdir -p "$out"
cc=${CC:-cc}

"$cc" -std=gnu11 -g -O1 -Wall -Wextra -Werror \
  -fsanitize=address,undefined -fno-sanitize-recover=undefined \
  -o "$out/sdlog_gpt_test" "$here/sdlog_gpt_test.c"

log=$("$out/sdlog_gpt_test") || { printf '%s\n' "$log"; exit 1; }
printf '%s\n' "$log"
grep -qE '^stm32mp2_sdlog_gpt: [1-9][0-9]* checks, 0 failed$' <<<"$log"
