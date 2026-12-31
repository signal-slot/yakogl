// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_irindex_*` (plan #387, item
//! irindex-ref, `docs/notes/mali-deqp-irindex.md`): one reference per shape
//! of the dEQP-GLES2 fragment shaders whose first refusal is the back end's
//! `Defect(IrIndex)` (187 cases at `3497799a`, HOST-ONLY count). Each pair is
//! a representative case's, verbatim from the host measure's `.qpa`;
//! `tests/mali_ref` does the compare. The references were drawn with
//! `tools/mali/deqp_ref.sh --instrument shim` (the command is in the note).
//!
//! `pair_hi_unread` and `pair_lo_unread` (124 of the 187 cases) are byte-equal
//! ([`LOWERED`]): `convert_inputs16` converts the varying lanes a live node
//! reads, not those of a dead `bvec2(v)` lane. `load_mat3` compiles with other
//! words than Mesa's ([`DIFFERS`]) and the rest are refused (both on the
//! old walks). `contract` checks every `deqp_irindex_*`
//! reference on disk (`mali_ref::assert_contract`): [`LOWERED`] stays
//! byte-equal, [`DIFFERS`] keeps compiling, and every other one compiles or is
//! refused as a gap, never the defect `Defect(IrIndex)` or another back-end
//! defect, never a panic. A lowering moves a shape to [`LOWERED`] in the same
//! commit and drops the `#[ignore]`.
//!
//! What the comments of this module say is refused, ignored or other words
//! than Mesa's for a [`SNIR_LOWERED`] reference holds on the old walks
//! (`mali-old-walks`) only. On the default build, the shader NIR path, it is
//! Mesa's words and its test runs.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_c mali_deqp_irindex::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references the fix made byte-equal, without the `deqp_irindex_`
/// prefix: each has a byte-compare test below that is not ignored.
/// `load_vec3_cmp` since plan #402's lower-mixprec3: the compare of the
/// highp varying's lanes kept fp32 (nir_fs.rs `walk_nodes`).
/// `sqrt_op_value` since plan #377's lower-mixprec2-4c (M2-4c): `sqrt` of
/// a highp varying's value stays fp32 in a mediump shader (nir_fs.rs
/// `hp32_op`).
const LOWERED: &[&str] = &[
    "b2f16_pair",
    "load_vec3_cmp",
    "mat3_uniform_conv",
    "pair_hi_unread",
    "pair_lo_unread",
    "sqrt_op_value",
    "val16_abs_fold",
    /* plan #336 diff-row7: the `mat3` varying's loads and conversions all
     * at the global's copy `out0 = mat3(in0)` (nir_fs/vector16.rs
     * `convert_inputs16`, `Fs::var_to_global`) */
    "load_mat3",
];

/// The references that compile with other words than Mesa's.
const DIFFERS: &[&str] = &[];

/// Mesa's words on the shader NIR path (the default build) only: the old
/// walks refuse these pairs or compile them with other words, so their tests
/// are ignored there.
#[cfg(mali_snir)]
const SNIR_LOWERED: &[&str] = &["mat4_pair_unread"];
#[cfg(not(mali_snir))]
const SNIR_LOWERED: &[&str] = &[];

/// `vec2(bvec2(v))`: the two-lane `B2f.16` is one `MUX.v2i16` of the mask
/// (`emit.rs`), folded into its compare (`FCMP_OR.v2f16.ne.f1`).
#[test]
fn b2f16_pair() {
    mali_ref::assert_matches("deqp_irindex_b2f16_pair");
}

#[test]
fn load_mat3() {
    mali_ref::assert_matches("deqp_irindex_load_mat3");
}

#[test]
fn load_vec3_cmp() {
    mali_ref::assert_matches("deqp_irindex_load_vec3_cmp");
}

/// The uniform columns' products by one varying lane summed: factored as
/// Mesa's `fmul(a, fadd(b, c))` (`Fs::shared_factor`), the columns summed
/// first (`FADD.v2f16 r1, u2.w0, u2.w1`), then one product.
#[test]
fn mat3_uniform_conv() {
    mali_ref::assert_matches("deqp_irindex_mat3_uniform_conv");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
fn mat4_pair_unread() {
    mali_ref::assert_matches("deqp_irindex_mat4_pair_unread");
}

/// `bvec2(v).x`: the conversion is of the lanes a live node reads
/// (`convert_inputs16`), `v.x` alone (`FADD.f32 r0.h0, r0^, 0x0.neg`).
#[test]
fn pair_hi_unread() {
    mali_ref::assert_matches("deqp_irindex_pair_hi_unread");
}

/// `bvec2(v).yyyy`: `v.y` alone, as `pair_hi_unread`.
#[test]
fn pair_lo_unread() {
    mali_ref::assert_matches("deqp_irindex_pair_lo_unread");
}

#[test]
fn sqrt_op_value() {
    mali_ref::assert_matches("deqp_irindex_sqrt_op_value");
}

/// `abs(a - b) <= eps * abs(b) + eps` of `a` 0.0: the one fp16 `abs(b)`
/// stands at its first reader's place, the sum's (`nir_fs.rs` `walk`).
#[test]
fn val16_abs_fold() {
    mali_ref::assert_matches("deqp_irindex_val16_abs_fold");
}

/// The contract of every `deqp_irindex_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_irindex_", &[LOWERED, SNIR_LOWERED].concat(), DIFFERS);
}
