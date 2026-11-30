#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# g310_equiv3/run.sh - G310v2 = G610 over the references of the residue items
# (ctrlres, fmares, varyres, texmiscres, posvaryres, varydup, newtext, mixres,
# constres; docs/notes/mali-g310-vs-g610.md, "Third extension"). Runs the
# standing check tools/mali/g310_check.sh on those prefixes; its per-reference
# lines are verdicts.txt. Needs CONNECTED_DEPS_DIR. Exit 1 if any differs.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
scratch="${TMPDIR:?set TMPDIR}/g310_equiv3.$$"
mkdir -p "$scratch"
trap 'rm -rf "$scratch"' EXIT
args=()
for p in ctrlres fmares varyres texmiscres posvaryres varydup newtext mixres constres; do
  args+=("deqp_${p}_*")
done
exec "$here/../g310_check.sh" --scratch "$scratch" "${args[@]}" "$@"
