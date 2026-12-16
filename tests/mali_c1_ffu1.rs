// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against Mesa 26.2.1 for the
//! dEQP-GLES2 cases of contract F-FU1 (plan #494, item fix-c1-ffu1;
//! `src/shaderc/online/mali/nir_fs/struct_uniform.rs`): a mediump fragment
//! shader that reads struct-member uniform words which are not next to each
//! other in the block.
//!
//! Mesa keeps a struct's float members fp32 and narrows each word it reads;
//! it pairs two narrowings only when the words are neighbours, whose loads
//! `nir_opt_load_store_vectorize` joins. The walk paired the two operands
//! of `val.b + val.a.x` anyway (`V2F32_TO_V2F16 r0, u2.w1, u2.w0`), so the
//! boolean-colour route refused the shader (`MaliError::FsUniform`). The
//! pair is now split into Mesa's two narrowings, the second operand's
//! first: `FADD.f32 r0.h0, u2.w0, 0x0.neg`, `FADD.f32 r1.h0, u2.w1,
//! 0x0.neg`, then `FADD.v2f16 r0, r1^.h00, r0^.h00`.
//!
//! - The six `shaders.linkage.uniform_struct*` programs are byte-equal,
//!   their FAU words compared with the members' values.
//! - The four `uniform_api.*.multiple_nested_structs_arrays.{fragment,both}`
//!   programs stay refused as `FsUniform`: their chain of checks reads
//!   member words the walk does not pair, and Mesa's program for them
//!   narrows the float words in joined pairs re-paired with `MKVEC.v2i16`,
//!   in a block laid out floats first. No lowering draws that yet.
//! - `uniform_api.random.23` no longer stops at the 64-uniform limit of
//!   `FsPrecision::fp32_uniforms`; its next refusal is the node table's
//!   (`MaliError::TooManyValues`).
//!
//! The `deqp_c1_ffu1_*` references are the dEQP programs of the host run
//! (`$CONNECTED_DEPS_DIR/deqp-es2-programs-*`), drawn with
//! `tools/mali/deqp_ref.sh` (the shim, `--uniform-values`) twice with the
//! same bytes. The others are committed references of the same programs,
//! byte for byte.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_c1_ffu1
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// `MaliError::FsUniform`'s text.
const FS_UNIFORM: &str = "a mediump fragment shader uniform other than";
/// `MaliError::TooManyValues`'s text.
const TOO_MANY_VALUES: &str = "a shader of more than";

/// The reference compiles byte-equal, its FAU words compared with the
/// values gl_ref.py set member by member (`mali_ref::differences_members`).
fn assert_matches_members(name: &str) {
    let r = mali_ref::Reference::load(name);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = mali_ref::differences_members(&r, &pair, true);
    assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
}

/// `shaders.linkage.uniform_struct_fragment_only_vec4_float`: `val.a.x +
/// val.b`, words 0 and 4.
#[test]
fn lk_struct_fo_vec4_float() {
    assert_matches_members("deqp_c1_ffu1_lk_struct_fo_vec4_float");
}

/// `shaders.linkage.uniform_struct_vec4_float`: `val.b + val.a.x`.
#[test]
fn lk_struct_vec4_float() {
    assert_matches_members("deqp_fsunires_lk_struct_vec4_float");
}

/// `shaders.linkage.uniform_struct_fragment_only_vec4`: `val.b.y +
/// val.a.x`, words 5 and 0.
#[test]
fn lk_struct_fo_vec4() {
    assert_matches_members("deqp_boolpix_lk_uniform_struct_fragment_only_vec4");
}

/// `shaders.linkage.uniform_struct_vec4`.
#[test]
fn lk_struct_vec4() {
    assert_matches_members("deqp_boolpix_lk_uniform_struct_vec4");
}

/// `shaders.linkage.uniform_struct_fragment_only_vec4_vec3`.
#[test]
fn lk_struct_fo_vec4_vec3() {
    assert_matches_members("deqp_fsunires_lk_struct_fo_vec4_vec3");
}

/// `shaders.linkage.uniform_struct_vec4_vec3`.
#[test]
fn lk_struct_vec4_vec3() {
    assert_matches_members("deqp_c1_ffu1_lk_struct_vec4_vec3");
}

/// `uniform_api.info_query.multiple_nested_structs_arrays.both`: still
/// refused (the module text's second bullet).
#[test]
fn info_multi_nested_both_is_refused() {
    mali_ref::assert_gap_or_compiles_ref("deqp_c1_ffu1_info_multi_nested_both", FS_UNIFORM);
}

/// `uniform_api.info_query.multiple_nested_structs_arrays.fragment`.
#[test]
fn info_multi_nested_fs_is_refused() {
    mali_ref::assert_gap_or_compiles_ref("deqp_fsunif2_multi_nested", FS_UNIFORM);
}

/// `uniform_api.value.initial.get_uniform.multiple_nested_structs_arrays.both`.
#[test]
fn initial_multi_nested_both_is_refused() {
    mali_ref::assert_gap_or_compiles_ref("deqp_c1_ffu1_initial_multi_nested_both", FS_UNIFORM);
}

/// `uniform_api.value.initial.get_uniform.multiple_nested_structs_arrays.fragment`.
#[test]
fn initial_multi_nested_fs_is_refused() {
    mali_ref::assert_gap_or_compiles_ref("deqp_fsunif7_initial_multi_nested_fs", FS_UNIFORM);
}

/// `uniform_api.random.23`: past the fp32 uniform mask, refused by the
/// node table.
#[test]
fn random_23_is_refused_by_the_node_table() {
    mali_ref::assert_gap_or_compiles_ref("deqp_unitype4_fs_struct_uniform", TOO_MANY_VALUES);
}
