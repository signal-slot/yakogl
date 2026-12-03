#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# g310_equiv5/run.sh - G310v2 = G610 over the references merged after
# g310_equiv5a's set: the ten deqp_vrinflow_* (vrinflow-refs, c2881b0d9) and
# the four deqp_intval_uniapi_* (texmixed, mixvec, mixm16, mixm16odd; 261a751e1).
# An explicit glob list, not --since. Runs the standing check
# tools/mali/g310_check.sh; its per-reference lines are verdicts.txt. Needs
# CONNECTED_DEPS_DIR. Exit 1 if any differs.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
scratch="${TMPDIR:?set TMPDIR}/g310_equiv5.$$"
mkdir -p "$scratch"
trap 'rm -rf "$scratch"' EXIT
printf '# SPDX-License-Identifier: Apache-2.0\n# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.\n'
exec "$here/../g310_check.sh" --scratch "$scratch" 'deqp_vrinflow_*' 'deqp_intval_uniapi_*' "$@"
