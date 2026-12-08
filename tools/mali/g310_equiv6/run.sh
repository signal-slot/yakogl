#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# g310_equiv6/run.sh - G310v2 = G610 over the merged references
# deqp_fsopform_*, deqp_fmares2_* and deqp_fsarx_*, and over
# deqp_intval_uniapi_mixm16 and deqp_intval_uniapi_mixm16odd (g310_equiv5
# covered them; they are drawn again here so this run decides them on the
# same tip). An explicit glob list, not --since. Runs the standing check
# tools/mali/g310_check.sh; its per-reference lines are verdicts.txt. Needs
# CONNECTED_DEPS_DIR. Exit 1 if any differs.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
scratch="${TMPDIR:?set TMPDIR}/g310_equiv6.$$"
mkdir -p "$scratch"
trap 'rm -rf "$scratch"' EXIT
printf '# SPDX-License-Identifier: Apache-2.0\n# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.\n'
exec "$here/../g310_check.sh" --scratch "$scratch" 'deqp_fsopform_*' 'deqp_fmares2_*' 'deqp_fsarx_*' \
  'deqp_intval_uniapi_mixm16' 'deqp_intval_uniapi_mixm16odd' "$@"
