#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# g310_equiv12/run.sh - G310v2 = G610 over the references added after
# g310_equiv11's end commit (c7b29ba68) up to 626559ff7: the explicit list
# below (git log --diff-filter=A of tools/mali/testdata/*.expect.json over
# c7b29ba68..626559ff7; tests/mali_ref added none, mod.rs only changed).
# Runs the standing check tools/mali/g310_check.sh; its per-reference lines
# are verdicts.txt. Needs TMPDIR and CONNECTED_DEPS_DIR. Exit 1 if any differs.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
scratch="${TMPDIR:?set TMPDIR}/g310_equiv12.$$"
mkdir -p "$scratch"
trap 'rm -rf "$scratch"' EXIT
refs=(
  deqp_discard_dynloop_always
  deqp_discard_dynloop_dynamic
  deqp_discard_dynloop_uniform
  deqp_snbody_acos_fs_highp_float
  deqp_snbody_acos_vs_mediump_float
  deqp_snbody_asin_fs_mediump_vec3
  deqp_snbody_asin_vs_highp_vec3
  deqp_snbody_atan_fs_highp_float
  deqp_snbody_atan_fs_mediump_atan2vec3
  deqp_snbody_atan_vs_highp_atan2float
  deqp_snbody_atan_vs_mediump_vec4
  deqp_snbody_faceforward_fs_mediump_vec2
  deqp_snbody_faceforward_vs_highp_vec2
  deqp_snbody_refract_fs_mediump_vec3
  deqp_snbody_refract_vs_highp_float
  deqp_snbody_tan_fs_highp_vec3
  deqp_snbody_tan_fs_mediump_float
  deqp_snbody_tan_vs_highp_float
  deqp_snbody_tan_vs_mediump_vec4
  deqp_sncf_af_fragment_10
  deqp_sncf_af_fragment_54
  deqp_sncf_af_fragment_63
  deqp_sncf_af_fragment_64
  deqp_sncf_af_fragment_92
  deqp_sncf_af_vertex_0
  deqp_sncf_af_vertex_1
  deqp_sncf_af_vertex_39
  deqp_sncf_af_vertex_40
  deqp_sncf_af_vertex_90
  deqp_sndyn_fs_mat4_uni
  deqp_sndyn_fs_struct_uni
  deqp_sndyn_fs_vec4_uni
  deqp_sndyn_vs_float_loop
  deqp_sndyn_vs_mat2_loop
  deqp_sndyn_vs_mat3_uni
  deqp_sndyn_vs_nested_calc
  deqp_sndyn_vs_struct_loop
  deqp_sndyn_vs_struct_uni
  deqp_sndyn_vs_varying_vec3
  deqp_sndyn_vs_vec3_uni
  deqp_sndyn_vs_vec4_loop
  deqp_snir206_clamp_mp_v4
  deqp_snir206_exp_hp_f
  deqp_snir206_exp_hp_v4
  deqp_snir206_exp_mp_v3
  deqp_snir206_log_hp_f
  deqp_snir206_log_vs_mp_v4
  deqp_snir206_mix_hp_v4f
  deqp_snir206_mix_lp_v4
  deqp_snir206_pow_hp_v4
  deqp_snir206_smooth_mp_v4
  deqp_snir_comb15_cc
  deqp_snir_geom_const_distance_float
  deqp_snir_geom_const_distance_vec3
  deqp_snir_geom_const_faceforward_float
  deqp_snir_geom_const_faceforward_vec2
  deqp_snir_geom_const_refract_float
  deqp_snir_geom_const_refract_vec4
  deqp_snir_geom_dist_highp_float
  deqp_snir_geom_dist_highp_vec4
  deqp_snir_geom_dist_mediump_vec2
  deqp_snir_geom_ffwd_highp_float
  deqp_snir_geom_ffwd_highp_vec2
  deqp_snir_geom_ffwd_mediump_vec3
  deqp_snir_geom_ffwd_mediump_vec4
  deqp_snir_geom_length_hp_float
  deqp_snir_geom_length_mp_float
  deqp_snir_geom_norm_highp_float
  deqp_snir_geom_norm_mediump_float
  deqp_snir_geom_reflect_hp_float
  deqp_snir_geom_reflect_mp_float
  deqp_snir_geom_refract_hp_float
  deqp_snir_geom_refract_hp_vec3
  deqp_snir_geom_refract_mp_vec2
  deqp_snir_geom_refract_mp_vec4
  deqp_snloc_fs_arr_float_dyn
  deqp_snloc_fs_arr_vec2_const
  deqp_snloc_fs_mat2_preinc
  deqp_snloc_fs_mat4_sub_loop
  deqp_snloc_fs_struct_arr_loop
  deqp_snloc_fs_struct_arr_nested
  deqp_snloc_vs_arr_float_arg
  deqp_snloc_vs_arr_vec3_loop
  deqp_snloc_vs_arr_vec4_loop
  deqp_snloc_vs_mat3_sub_loop
  deqp_snloc_vs_struct_arr_loop
  deqp_snloc_vs_struct_nested
  foldfs_deg_both_unif
  foldfs_deg_both_var
  foldfs_deg_lit
  foldfs_deg_unif
  foldfs_deg_var
)
printf '# SPDX-License-Identifier: Apache-2.0\n# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.\n'
exec "$here/../g310_check.sh" --scratch "$scratch" "${refs[@]}" "$@"
