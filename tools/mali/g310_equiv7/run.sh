#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# g310_equiv7/run.sh - G310v2 = G610 over the references merged after
# g310_equiv6: deqp_cflow2_*, deqp_defects_widelane_*, deqp_fclane3_*,
# deqp_fmavs_*, deqp_rest2_* and deqp_texlook_*. An explicit glob list, not
# --since. Runs the standing check tools/mali/g310_check.sh; its
# per-reference lines are verdicts.txt. Needs TMPDIR and
# CONNECTED_DEPS_DIR. Exit 1 if any differs.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
scratch="${TMPDIR:?set TMPDIR}/g310_equiv7.$$"
mkdir -p "$scratch"
trap 'rm -rf "$scratch"' EXIT
printf '# SPDX-License-Identifier: Apache-2.0\n# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.\n'
exec "$here/../g310_check.sh" --scratch "$scratch" 'deqp_cflow2_*' 'deqp_defects_widelane_*' \
  'deqp_fclane3_*' 'deqp_fmavs_*' 'deqp_rest2_*' 'deqp_texlook_*' "$@"
