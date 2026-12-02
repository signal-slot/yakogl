#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# g310_equiv4/run.sh - G310v2 = G610 over the references added or changed
# since the parent of 92eb69749 (so its four texmiscres references count) under intvalvs, fsunires and texmiscres
# (docs/notes/mali-g310-vs-g610.md, "Fourth extension"). Runs the standing
# check tools/mali/g310_check.sh --since 92eb69749^; its per-reference lines
# are verdicts.txt. Needs CONNECTED_DEPS_DIR. Exit 1 if any differs.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
scratch="${TMPDIR:?set TMPDIR}/g310_equiv4.$$"
mkdir -p "$scratch"
trap 'rm -rf "$scratch"' EXIT
args=()
for p in intvalvs fsunires texmiscres; do
  args+=("deqp_${p}_*")
done
exec "$here/../g310_check.sh" --since 92eb69749^ --scratch "$scratch" "${args[@]}" "$@"
