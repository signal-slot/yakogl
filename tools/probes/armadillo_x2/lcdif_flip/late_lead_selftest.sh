#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# gate-row: row: tools   lcdif_flip late arms, timing arithmetic (host cc)
# gate-row: run: selftest_row tools/probes/armadillo_x2/lcdif_flip/late_lead_selftest.sh
#
# Host test of the late arms: src/late_lead.c and the arm loop of
# src/flip_trial.c on a model LCDIF (test/late_lead_test.c).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=$(mktemp -d "${TMPDIR:-/tmp}/late_lead.XXXXXX")
trap 'rm -rf "$out"' EXIT
${CC:-cc} -std=c11 -Wall -Wextra -Werror -g -O1 \
	-fsanitize=address,undefined -fno-sanitize-recover=undefined \
	-I"$here/src" -o "$out/t" "$here/test/late_lead_test.c" "$here/src/flip_trial.c" \
	"$here/src/late_lead.c"
"$out/t"
