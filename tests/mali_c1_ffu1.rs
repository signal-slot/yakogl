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
//!   programs are byte-equal (item fix-c1-ffu1-nested): their chain of
//!   float, int and bool member checks takes Mesa's join tree and order
//!   (`nir_fs/struct_uniform.rs` `member_checks`), its float words narrowed
//!   in Mesa's joined pairs and re-paired with `MKVEC.v2i16`; the `both`
//!   programs' vertex shaders too (`nir/narrowings.rs`
//!   `abs_pairs_together`: a member's lanes checked against 0.0).
//! - `uniform_api.random.23` is byte-equal on the shader NIR path
//!   (`cfg(mali_snir)`, the default build). The old walks no longer stop at
//!   the 64-uniform limit of `FsPrecision::fp32_uniforms`; their next refusal
//!   is the IR value table's (`nir/types.rs` `MAX_VALUES`,
//!   `MaliError::TooManyValues`).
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

/// `MaliError::TooManyValues`'s text.
#[cfg(not(mali_snir))]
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

/// `uniform_api.info_query.multiple_nested_structs_arrays.both`.
#[test]
fn info_multi_nested_both() {
    assert_matches_members("deqp_c1_ffu1_info_multi_nested_both");
}

/// `uniform_api.info_query.multiple_nested_structs_arrays.fragment`.
#[test]
fn info_multi_nested_fs() {
    assert_matches_members("deqp_fsunif2_multi_nested");
}

/// `uniform_api.value.initial.get_uniform.multiple_nested_structs_arrays.both`:
/// every member checked against 0 or `false`.
#[test]
fn initial_multi_nested_both() {
    assert_matches_members("deqp_c1_ffu1_initial_multi_nested_both");
}

/// `uniform_api.value.initial.get_uniform.multiple_nested_structs_arrays.fragment`.
#[test]
fn initial_multi_nested_fs() {
    assert_matches_members("deqp_fsunif7_initial_multi_nested_fs");
}

/// `uniform_api.random.23`: past the fp32 uniform mask.
#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "old walks: past the IR value table (MAX_VALUES); pinned by random_23_is_refused_by_the_value_table"
)]
fn random_23() {
    assert_matches_members("deqp_unitype4_fs_struct_uniform");
}

/// The refusal the old walks give [`random_23`]'s program.
#[cfg(not(mali_snir))]
#[test]
fn random_23_is_refused_by_the_value_table() {
    mali_ref::assert_gap_or_compiles_ref("deqp_unitype4_fs_struct_uniform", TOO_MANY_VALUES);
}
