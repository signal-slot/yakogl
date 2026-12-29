// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_cfold4_*` (plan #435, item
//! cfold4-refs): more shapes of the CONST_FOLD family of the T6 GLES2 host
//! refusals, a constant product in a shape Mesa's algebraic rules move or
//! fold (`MaliError::ArithConstant`), most of them the `shaders.indexing`
//! chains `coords = coords * 0.5` and `coords = coords.yzwx * 0.5`. The
//! pairs are verbatim from the `.qpa`
//! (`tools/mali/testdata/deqp_shapes/cfold4_*`); every reference was drawn
//! with `tools/mali/deqp_ref.sh --instrument shim` (Mesa 26.2.1's G610
//! drm-shim). `tests/mali_ref` does the compare.
//!
//! `contract` checks every `deqp_cfold4_*` reference on disk
//! (`mali_ref::assert_contract`): each of [`LOWERED`] stays byte-equal, each
//! of [`DIFFERS`] keeps compiling, and every other one compiles or is
//! refused as a gap, never a back-end defect or a panic. The lowering step
//! that lifts one moves it to [`LOWERED`] or [`DIFFERS`] and gives it its
//! own test.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_cfold4
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references a lowering step made byte-equal, without the
/// `deqp_cfold4_` prefix.
const LOWERED: &[&str] = &[
    /* the chain of a vec4 local, every loop unrolled, the reads static:
     * fp16 on the narrowed pairs the chain started from, each constant
     * times a product with a constant folded, the folded one first
     * (nir/chain16.rs `vs_vchain16`) */
    "idx_tmp_vec4_dyn_staticloop",
    /* plan #494 fix-fs-ffma2: a constant matrix plus or minus a highp
     * float, its columns summed: the zero lanes folded once the sums are
     * scalar, `fadd(a, fadd(a, b))` as `ffma(a, 2.0, b)` and `a + a + a + a`
     * as `fmul(a, 4.0)` (nir_fs/fold.rs `Fs::scalar_sums`) */
    "mat_add_const_mat4",
    /* plan #494 fix-fs-cfold-chain16: the vertex shader's chain
     * (`vs_vchain16`), and the fragment shader's unrolled `res += var[i]`
     * loads each vec4 element in its pass and converts it there, before
     * the pass's sum (nir_fs/conversions.rs `unrolled_element`; its test
     * is tests/mali_deqp_cfold4_a.rs) */
    "idx_varying_vec4_dyn_staticloop",
    // an invariant output's sum of two swizzles of the attribute
    // (tests/mali_deqp_cfold4_c.rs)
    "inv_highp_cse2",
];

/// The references that compile with other words than Mesa's (hazards).
const DIFFERS: &[&str] = &[];

/// `coords = coords * 0.5` into a vec4 array in a loop bounded by a
/// uniform, summed in a static loop
/// (`indexing.tmp_array.vec4_dynamic_loop_write_static_loop_read_vertex`).
#[test]
fn idx_tmp_vec4_dyn_staticloop() {
    mali_ref::assert_matches("deqp_cfold4_idx_tmp_vec4_dyn_staticloop");
}

/// A constant mat4 plus a highp float, four swizzled columns summed
/// (`matrix.add.const_highp_mat4_float_fragment`).
#[test]
fn mat_add_const_mat4() {
    mali_ref::assert_matches("deqp_cfold4_mat_add_const_mat4");
}

/// Every `deqp_cfold4_*` reference keeps its outcome's side of the contract.
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_cfold4_", LOWERED, DIFFERS);
}
