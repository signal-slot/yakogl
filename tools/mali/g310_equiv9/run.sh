#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# g310_equiv9/run.sh - G310v2 = G610 over the references added after
# g310_equiv8's tip (ae5d758d8): the explicit list below (git log
# --diff-filter=AM of tools/mali/testdata/*.expect.json since that commit).
# Runs the standing check tools/mali/g310_check.sh; its per-reference lines
# are verdicts.txt. Needs TMPDIR and CONNECTED_DEPS_DIR. Exit 1 if any differs.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
scratch="${TMPDIR:?set TMPDIR}/g310_equiv9.$$"
mkdir -p "$scratch"
trap 'rm -rf "$scratch"' EXIT
refs=(
  deqp_fexp2w32_exp2_int
  deqp_fexp2w32_exp2_intprod
  deqp_fexp2w32_exp_int
  deqp_fexp2w32_exp_int_lane
  deqp_fexp2w32_exp_intprod
  deqp_fexp2w32_exponential_43
  deqp_fexp2w32_exponential_55
  deqp_fexp2w32_exponential_65
  deqp_fexp2w32_exponential_68
  deqp_fexp2w32_exponential_76
  deqp_fscubeharn_rtex139
  deqp_fscubeharn_rtex24
  deqp_fscubeharn_rtex86
  deqp_fscubeharn_sbasic_both
  deqp_fscubeharn_sbasic_frag
  deqp_fscubeharn_snest_both
  deqp_fscubeharn_snest_frag
  deqp_fscubeharn_ssia_both
  deqp_fscubeharn_ssia_frag
  deqp_fscubeharn_uapi48
  deqp_fscubeharn_uapi51
  deqp_hpcounter_fs_for_dyn_basic_highp_float
  deqp_hpcounter_fs_wh_uni_basic_highp_float
  deqp_return_rebal_prod
  deqp_return_rebal_sum
  deqp_return_rebal_sumexpr
)
printf '# SPDX-License-Identifier: Apache-2.0\n# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.\n'
exec "$here/../g310_check.sh" --scratch "$scratch" "${refs[@]}" "$@"
