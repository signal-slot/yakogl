// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `matrixCompMult` on the Mali's shader NIR path (feature
//! `mali-shader-nir`, src/shaderc/online/mali/snir/, issue #11251): the
//! front end gives one `fmul` per column (lower.rs), which is Mesa's body
//! (builtin_functions.cpp `_matrixCompMult`: `z[i] = x[i] * y[i]`), and
//! the translation builds it as a matrix assignment's column operation
//! (snir/from_ir/locals.rs `column_op`). A mediump or lowp call is
//! lower_precision's lowered built-in (`map_builtin`): its parameters
//! mediump, each column the body reads converted where it is read, column
//! by column, not the whole matrix first as `lower_mat_op_to_vec` does
//! for an operator.
//!
//! The programs are dEQP-GLES2's
//! `shaders.matrix.matrixcompmult.dynamic_<precision>_<mat>_<stage>`, from
//! the DEQP_ES2_PROGRAMS harvest, with Mesa 26.2.1's words in
//! tools/mali/testdata/deqp_snir_matcm_*.expect.json (tools/mali/deqp_ref.sh
//! --instrument shim, `--uniform-values`, through tools/mali/corpus_diff.py's
//! ref stage). Each compiles to Mesa's words in both stages.
//!
//! Not here: the `mat4` fragment cases, whose vertex shader writes a
//! `mat4` varying that the path's `nir_lower_io_vars_to_temporaries`
//! refuses (snir/io_vs.rs, "an output of a matrix type"); the mediump one
//! is tests/mali_s3b_fu3.rs's `compmult`. The constant cases
//! (`constant_expressions.builtin_functions.matrix.compMult_*`), which
//! GLSL evaluates and snir/glsl_const.rs refuses by name.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_matcompmult
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

/// The references (`deqp_snir_matcm_<name>`), each byte-equal to Mesa's
/// words: `dyn_<precision>_<mat>_<stage>` is
/// `matrix.matrixcompmult.dynamic_<precision>_<mat>_<mat>_<stage>`.
const LOWERED: &[&str] = &[
    "dyn_lp_mat2_fs",
    "dyn_mp_mat2_fs",
    "dyn_hp_mat2_fs",
    "dyn_lp_mat3_fs",
    "dyn_mp_mat3_fs",
    "dyn_hp_mat3_fs",
    "dyn_lp_mat2_vs",
    "dyn_mp_mat2_vs",
    "dyn_hp_mat2_vs",
    "dyn_lp_mat3_vs",
    "dyn_mp_mat3_vs",
    "dyn_hp_mat3_vs",
    "dyn_lp_mat4_vs",
    "dyn_mp_mat4_vs",
    "dyn_hp_mat4_vs",
];

/// Every reference of the family compiles byte-equal to Mesa's; one on
/// disk that is not listed may compile or be refused as a gap.
#[test]
fn compmult_programs_are_mesa_words() {
    mali_ref::assert_contract("deqp_snir_matcm_", LOWERED, &[]);
}
