#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# tools/host-replay/selftest/selftest.sh: the replay glue against a
# stand-in sample (fake_sample.c), per GPU. A clean run must pass and a
# FAKE_BAD=1 run must be reported. It builds the library per GPU into its
# output directory, removed when it passed; a failed run keeps it, for the
# logs it names. The directory is this row's own (mktemp), so another gate
# in the same checkout cannot remove it under a running row. The row runs
# without the board variables (no_board_env).
# gate-row: row: tools   host-replay selftest.sh (the replay glue against a stand-in sample, per GPU)
# gate-row: run: no_board_env tools/gate/rows/host-replay.sh
# gate-row: scope: samples pvr vivante v3d
# gate-row: reads: tools/host-replay/selftest/selftest.sh
set -u
out=$(mktemp -d build/host-replay-selftest.XXXXXX) || exit 1
tools/host-replay/selftest/selftest.sh "$out" || { echo "host-replay self-test failed; its files are kept in $out"; exit 1; }
rm -rf "$out"
