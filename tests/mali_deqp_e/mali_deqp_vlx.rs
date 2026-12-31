// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_vlx_*` reference (Mesa
//! 26.2.1 drm-shim, plan #387 item `vlx-refs`, `docs/notes/mali-vlx-lowering.md`)
//! against the Mali online compiler: the vertex-loop cases "VL-X" of
//! `docs/notes/mali-lowering-schedule.md` 5.6b that had no reference.
//!
//! VL-X is 26 cases: the 12 `loops.*_iterations.{sequence,function_call_inout}_vertex`
//! (all 12 already have references, [`ITERATIONS`], pinned by
//! `tests/mali_deqp_nir/mali_deqp_loops2.rs` and `tests/mali_deqp_nir/mali_deqp_vsloop3.rs`), the 10
//! `indexing.{tmp_array,matrix_subscript,vector_subscript}` `dynamic` write /
//! `dynamic_loop` read vertex cases, and the 6 `struct.{local,uniform}` (4 of which are NotSupported on the board)
//! `*dynamic_loop*_vertex` cases (two of them, [`SHARED`], have references already). The 10 references here are the shapes
//! `deqp_loops2_vs_idx_*` and `deqp_idxloc_*` did not draw: sources are
//! rebuilt from `es2fShaderIndexingTests.cpp` and `es2fShaderStructTests.cpp`
//! of VK-GL-CTS 05ca62d (templates and parameters line for line; the same
//! rebuild reproduces `deqp_loops2_vs_idx_{mat3_dynw_dlr,tmp_vec4_dynw_dlr,
//! vec3_dynsubw_dlr}` apart from the type, checked by diff).
//!
//! `contract` checks every `deqp_vlx_*` reference on disk
//! (`mali_ref::assert_contract`): each of [`DIFFERS`] keeps compiling and every
//! other one compiles or is refused as a gap, never a back-end defect or a
//! panic. The ones a lowering takes are `assert_matches` tests at the end,
//! `#[ignore]`d on the old walks. `vec_vec2_dynsubw_dlr` and
//! `vec_vec4_dynsubw_dlr` (X2, a kept loop) are Mesa's words with the kept-loop cap's, compared word for word
//! by `tests/mali_vs_loopcarry16.rs`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_e mali_deqp_vlx::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The 12 `*_iterations.{sequence,function_call_inout}_vertex` cases: their
/// references exist already (not redrawn here).
const ITERATIONS: &[&str] = &[
    "deqp_loops2_vs_for_dyn_sequence",
    "deqp_loops2_vs_wh_uni_sequence",
    "deqp_loops2_vs_do_dyn_sequence",
    "deqp_vsloop3_for_uni_sequence",
    "deqp_vsloop3_wh_dyn_sequence",
    "deqp_vsloop3_do_uni_sequence",
    "deqp_loops2_vs_for_uni_function_call_inout",
    "deqp_loops2_vs_wh_dyn_function_call_inout",
    "deqp_loops2_vs_do_uni_function_call_inout",
    "deqp_vsloop3_for_dyn_function_call_inout",
    "deqp_vsloop3_wh_uni_function_call_inout",
    "deqp_vsloop3_do_dyn_function_call_inout",
];

/// The two `struct.uniform.dynamic_loop_*_vertex` shapes are the sources of
/// references that exist already (byte-equal `.vert`): the nested array is
/// `deqp_vsloop2_struct_dyn_nested_array` (110 words, kept outer loop), the
/// struct array `deqp_posvaryres_struct_unif_dloop` (40 words, no loop, two
/// guarded uniform loads; ours is 22 words, see the note's section 4).
const SHARED: &[&str] = &["deqp_vsloop2_struct_dyn_nested_array", "deqp_posvaryres_struct_unif_dloop"];

/// References that the old walks compile to other words than Mesa's (Mesa's has the
/// loop unrolled to a compare-and-select ladder in fp16; the old walks keep
/// a loop in fp32).
const DIFFERS: &[&str] = &["mat2_dynw_dlr", "mat4_dynw_dlr", "tmp_vec2_dynw_dlr", "tmp_vec3_dynw_dlr"];

/// The references the shader NIR path (`cfg(mali_snir)`, the default build)
/// compiles byte-equal to Mesa's and the old walks do not: their tests run
/// there and are ignored on the old walks, whose outcome the other lists and
/// the test comments describe.
const SNIR_LOWERED: &[&str] = &[
    "mat2_dynw_dlr",
    "mat4_dynw_dlr",
    "tmp_vec2_dynw_dlr",
    "tmp_vec3_dynw_dlr",
    "struct_local_dynamic_loop_assignment",
    "struct_local_nested_dynamic_loop_assignment",
    "struct_local_dynamic_loop_nested_struct_array",
    "struct_local_dynamic_loop_struct_array",
];

/// The references of the `iterations` and shared cases exist.
#[test]
fn references_listed() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    for n in ITERATIONS.iter().chain(SHARED) {
        assert!(dir.join(format!("{n}.expect.json")).exists(), "{n}: the reference of an `iterations` case is gone");
    }
}

/// The contract of every `deqp_vlx_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    let lowered: &[&str] = if cfg!(mali_snir) { SNIR_LOWERED } else { &[] };
    mali_ref::assert_contract("deqp_vlx_", lowered, DIFFERS);
}

macro_rules! lowered {
    ($($fn:ident => $name:literal, $why:literal;)*) => {$(
        #[test]
        #[cfg_attr(not(mali_snir), ignore = $why)]
        fn $fn() {
            mali_ref::assert_matches(concat!("deqp_vlx_", $name));
        }
    )*};
}

lowered! {
    m_mat2_dynw_dlr => "mat2_dynw_dlr", "old walks: ladder in fp16, no loop (mali-vlx-lowering.md X1)";
    m_mat4_dynw_dlr => "mat4_dynw_dlr", "old walks: ladder in fp16, no loop (mali-vlx-lowering.md X1)";
    m_tmp_vec2_dynw_dlr => "tmp_vec2_dynw_dlr", "old walks: ladder in fp16, no loop (mali-vlx-lowering.md X1)";
    m_tmp_vec3_dynw_dlr => "tmp_vec3_dynw_dlr", "old walks: ladder in fp16, no loop (mali-vlx-lowering.md X1)";
    m_struct_local_assignment => "struct_local_dynamic_loop_assignment", "old walks: kept loop of CSELs, constant-only lane (mali-vlx-lowering.md X3)";
    m_struct_local_nested_assignment => "struct_local_nested_dynamic_loop_assignment", "old walks: kept loop of CSELs, constant-only lane (mali-vlx-lowering.md X3)";
    m_struct_local_nested_array => "struct_local_dynamic_loop_nested_struct_array", "old walks: kept loop of MUXes (mali-vlx-lowering.md X4)";
    m_struct_local_struct_array => "struct_local_dynamic_loop_struct_array", "old walks: unrolled, no loop (mali-vlx-lowering.md X5)";
}
