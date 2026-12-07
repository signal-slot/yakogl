#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# host_replay_row.sh <self-test>: the gate's row of selftest.sh here, named
# by the row (tools/check_selftests.py sees that a row runs it): the replay
# glue against a stand-in sample, fake_sample.c, per GPU (a clean run must
# pass and a FAKE_BAD=1 run must be reported). It builds the library per GPU
# into its output directory (about 500 MB, 2 min on a warm host), removed
# when it passed; a failed run keeps it, for the logs it names. The row is in
# tools/host-replay/check.rows (run without the board variables).
set -u
cd "$(dirname "$0")/../../.." || exit 2
[ $# -eq 1 ] || { echo "usage: tools/host-replay/selftest/host_replay_row.sh <self-test>" >&2; exit 2; }
out=build/host-replay-selftest
rm -rf "$out" || exit 1
"$1" "$out" || exit $?
rm -rf "$out"
