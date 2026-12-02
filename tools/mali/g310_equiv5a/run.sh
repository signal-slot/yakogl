#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# g310_equiv5a/run.sh - G310v2 = G610 over the references merged since
# g310_equiv4 (its merge commit 01a7dd5dd): fcf2c, fcr4, ar4dyn, fr6u, tc5,
# vlx and irx. These were merged in parallel with, and several before,
# 01a7dd5dd in history order, so would select only 3 of
# them; the references are named by glob instead. g310_check.py tries the
# option sets itself, so the fcr4 references get --mat-columns
# (docs/notes/mali-fcr4-lowering.md). Runs tools/mali/g310_check.sh; its
# per-reference lines are verdicts.txt. Needs CONNECTED_DEPS_DIR and TMPDIR. Exit 1 if any differs.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
scratch="${TMPDIR:?set TMPDIR}/g310_equiv5a.$$"
mkdir -p "$scratch"
trap 'rm -rf "$scratch"' EXIT
args=()
for p in fcf2c fcr4 ar4dyn fr6u tc5 vlx irx; do
  args+=("deqp_${p}_*")
done
exec "$here/../g310_check.sh" --scratch "$scratch" "${args[@]}" "$@"
