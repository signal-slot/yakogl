#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
#   tools/cts/mali-deqp-tally-selftest.sh
#
# Host-only check of tools/cts/mali-deqp-tally.py on the synthetic slices of
# tools/cts/testdata/mali-deqp/: the good slices must cover, tally and match
# the pinned markdown, and each failing fixture (duplicate case, missing case,
# missing chunk field, non-ancestor commit, ...) must make
# its mode exit non-zero naming the rule. A rerun slice (meta.txt reruns=)
# replaces the Lost rows of the slice it names (rerun/ pair); a rerun of a
# non-Lost case or of a slice not given fails. A slice with refusals.tsv
# (refusals/) gives each named case its own refusal as the cause; a row naming
# a case the slice does not hold fails. A replaces= slice (replaces/) swaps
# whole chunks of the slices it names; a missing case or an absent slice
# fails.
# Verdin iMX95 Zephyr slices (imx95/: no ssh, no kmsg, a hang cut off by the
# lifetime, a board that did not return) tally and cover; a mix of T6 and
# iMX95 slices and a session or Lost reason outside the plan's fail.
# Nothing here is a real run.
# gate-row: row: tools   mali-deqp-tally-selftest.sh (NanoPC-T6 slices covered and tallied)
# gate-row: run: selftest_row tools/cts/mali-deqp-tally-selftest.sh
# gate-row: reads: tools/cts/mali-deqp-tally.py tools/cts/slices.py tools/cts/testdata/mali-deqp/**
# gate-row:   tools/selftest_checks.py
set -u

# The self-test exits non-zero when a check fails or a check line of it did
# not run (tools/selftest_checks.py): no count is pinned here.
HERE=$(dirname "$0")
OUT=$(python3 -I "$HERE/mali-deqp-tally.py" --self-test 2>&1)
RC=$?
printf '%s\n' "$OUT"
[ "$RC" -eq 0 ] || { echo "mali-deqp-tally-selftest: self-test exited $RC" >&2; exit 1; }
if grep -qxE '[1-9][0-9]* checks passed' <<<"$OUT"; then
    exit 0
fi
echo "mali-deqp-tally-selftest: no 'N checks passed' line" >&2
exit 1
