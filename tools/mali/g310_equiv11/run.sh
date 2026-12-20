#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# g310_equiv11/run.sh - G310v2 = G610 over the references added after
# g310_equiv10's commit (00f4bcc39) up to c7b29ba68: the explicit list below
# (git log --diff-filter=AM of tools/mali/testdata over 00f4bcc39..c7b29ba68;
# tests/mali_ref added none). Runs the standing check tools/mali/g310_check.sh;
# its per-reference lines are verdicts.txt. Needs TMPDIR and
# CONNECTED_DEPS_DIR. Exit 1 if any differs.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
scratch="${TMPDIR:?set TMPDIR}/g310_equiv11.$$"
mkdir -p "$scratch"
trap 'rm -rf "$scratch"' EXIT
refs=(
  deqp_snir_comb71_cmp_frag14
  deqp_snir_comb71_cond_comb54
  deqp_snir_comb71_cond_comb71
  deqp_snir_comb71_cond_frag71
  deqp_snir_comb71_expr_comb71
)
printf '# SPDX-License-Identifier: Apache-2.0\n# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.\n'
exec "$here/../g310_check.sh" --scratch "$scratch" "${refs[@]}" "$@"
