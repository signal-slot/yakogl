#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Host test of src/flip_trial.c on a model LCDIF (test/flip_trial_test.c).
# The gate gives a *_selftest.sh its row (tools/check_selftests.py).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=$(mktemp -d "${TMPDIR:-/tmp}/flip_trial.XXXXXX")
trap 'rm -rf "$out"' EXIT
${CC:-cc} -std=c11 -Wall -Wextra -Werror -g -O1 \
	-fsanitize=address,undefined -fno-sanitize-recover=undefined \
	-I"$here/src" -o "$out/t" "$here/test/flip_trial_test.c" "$here/src/flip_trial.c" \
	"$here/src/late_lead.c"
"$out/t"
