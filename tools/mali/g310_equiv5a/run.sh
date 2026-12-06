#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# g310_equiv5a/run.sh - G310v2 = G610 over the references of fcf2c, fcr4,
# ar4dyn, fr6u, tc5, vlx and irx, merged after the references g310_equiv4
# covers and not in any earlier run. An explicit list, not --since: most of
# these were committed before g310_equiv4's merge commit 01a7dd5dd. Runs the
# standing check tools/mali/g310_check.sh; its per-reference lines are
# verdicts.txt. gl_ref.py binds a matrix attribute one location per column
# itself (fcr4, docs/notes/mali-fcr4-lowering.md; #25295).
# Needs CONNECTED_DEPS_DIR. Exit 1 if any differs.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
scratch="${TMPDIR:?set TMPDIR}/g310_equiv5a.$$"
mkdir -p "$scratch"
trap 'rm -rf "$scratch"' EXIT
args=()
for p in fcf2c fcr4 ar4dyn fr6u tc5 vlx irx; do
  args+=("deqp_${p}_*")
done
printf '# SPDX-License-Identifier: Apache-2.0\n# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.\n'
exec "$here/../g310_check.sh" --scratch "$scratch" "${args[@]}" "$@"
