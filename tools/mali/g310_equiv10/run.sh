#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# g310_equiv10/run.sh - G310v2 = G610 over the references added after
# g310_equiv9's commit (acf2243f8) up to 200f69ea0: the explicit list below
# (git log --diff-filter=AM of tools/mali/testdata/*.expect.json over
# acf2243f8..200f69ea0). Runs the standing check tools/mali/g310_check.sh;
# its per-reference lines are verdicts.txt. Needs TMPDIR and
# CONNECTED_DEPS_DIR. Exit 1 if any differs.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
scratch="${TMPDIR:?set TMPDIR}/g310_equiv10.$$"
mkdir -p "$scratch"
trap 'rm -rf "$scratch"' EXIT
refs=(
  deqp_c1_fsplitlanes_smoothstep_lowp_vec3
  deqp_c1_fsplitlanes_smoothstep_mediump_vec3
  deqp_c1_fsplitlanes_tan_highp_vec2
  deqp_c1_fsplitlanes_tan_highp_vec4
  deqp_c1_fsplitlanes_tan_lowp_vec2
  deqp_c1_fsplitlanes_tan_lowp_vec3
  deqp_c1_fsplitlanes_tan_lowp_vec4
  deqp_c1_fsplitlanes_tan_mediump_vec2
  deqp_c1_fsplitlanes_tan_mediump_vec3
  deqp_foldvs_deg_both
  deqp_foldvs_deg_lit
  deqp_foldvs_deg_user
  deqp_foldvs_deg_vec2
  deqp_fsopform_tw_rnd_cond42_combined
  deqp_fsopform_tw_rnd_cond42
  deqp_fsopform_tw_rnd_expr11_combined
  deqp_fsopform_tw_rnd_expr11
  deqp_fsopform_tw_rnd_expr15_combined
  deqp_fsopform_tw_rnd_expr15
  deqp_fsopform_tw_rnd_expr40_combined
  deqp_fsopform_tw_rnd_expr51_combined
  deqp_fsopform_tw_rnd_expr98_combined
  deqp_fsopform_tw_rnd_expr98
  deqp_fsopform_tw_rnd_sconv10_combined
  deqp_fsopform_tw_rnd_sconv10
  deqp_fsopform_tw_rnd_sconv1_combined
  deqp_fsopform_tw_rnd_sconv1
  deqp_fsopform_tw_rnd_sconv85_combined
  deqp_fsopform_tw_rnd_sconv85
  deqp_fspair_f2f16_1
  deqp_fspair_f2f16_2
  deqp_fspair_f2f32_1
  deqp_fspair_f2f32_2
  deqp_fspair_fexp2_1
  deqp_fspair_fexp2_2
  deqp_fspair_flog2_1
  deqp_fspair_flog2_2
  deqp_fspair_fsin_1
  deqp_fsrcp_trig0
  deqp_fsrcp_trig14
  deqp_fsrcp_trig17
  deqp_fsrcp_trig18
  deqp_fsrcp_trig39
  deqp_fsrcp_trig45
  deqp_fsrcp_trig63
  deqp_fsrcp_trig76
  deqp_fsrcp_trig99
  deqp_snirret_always_fs
  deqp_snirret_always_vs
  deqp_snirret_dynamic_vs
  deqp_snirret_never_vs
  deqp_vconstvary_cc15
  deqp_vconstvary_cc19
  deqp_vskern2_exp_vec3
  deqp_vskern2_exp_vec4
  deqp_vskern2_log_vec3
  deqp_vskern2_log_vec4
  deqp_vskern2_rnd_all67
  deqp_vskern2_rnd_exp10
  deqp_vskern2_rnd_exp17
  deqp_vskern2_rnd_exp52
  deqp_vskern2_rnd_exp86
  deqp_vskern2_rnd_trig86
  deqp_vskern2_tan_mediump_vec4
  fs55
  gm2snir_terrarith_floor_sel
  gm2snir_terrarith_floor_u
  gm2snir_terrtex_rcp_varying
)
printf '# SPDX-License-Identifier: Apache-2.0\n# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.\n'
exec "$here/../g310_check.sh" --scratch "$scratch" "${refs[@]}" "$@"
