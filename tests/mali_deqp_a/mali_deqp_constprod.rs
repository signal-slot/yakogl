// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_constprod_*` (plan #387, item
//! constprod-ref, `docs/notes/mali-deqp-constprod.md`), one test per
//! reference. `tests/mali_ref` does the compare; the references were drawn
//! with `tools/mali/deqp_ref.sh --instrument shim` (`--uniform-values`: each
//! uniform word of the FAU is the value gl_ref.py set).
//!
//! Each reference is the shader pair of one dEQP-GLES2 case, verbatim, the
//! smallest of the shape's cases. The ones the old walks (`mali-old-walks`) do
//! not give Mesa's words for are `#[ignore]`d there; the shader NIR path, the
//! default, gives them ([`SNIR_LOWERED`]).
//! `contract` checks every `deqp_constprod_*` reference on disk
//! (`mali_ref::assert_contract`): each of [`LOWERED`] stays byte-equal,
//! each of [`DIFFERS`] keeps compiling, and every other one compiles or is
//! refused as a gap, never a back-end defect or a panic. The lowering that
//! lifts one moves it, in the same commit, to [`LOWERED`] and drops the
//! `#[ignore]`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_a mali_deqp_constprod::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references that compile byte-equal, without the `deqp_constprod_`
/// prefix: each has a byte-compare test below, not ignored.
const LOWERED: &[&str] = &[
    /* plan #387 mali-train-4, kfold K4: built-ins on constants (`sqrt` of
     * a constant in the fragment walk, the vertex `mod` of constants) */
    "fma_foldcall_mod_vs",
    /* kfold K2 (mali-train-4): constant products of negated literals and
     * literal chains fold in glsl.rs `Tree::neg_products` */
    "chainlit_fs",
    "chainlit_vs",
    "neglit_pair_fs",
    "neglit_pair_vs",
    "foldcall_acos_fs",
    "alg_constmat_fs",
    /* `fmul(#a, fmul(b, #c))` is `fmul(fmul(a, c), b)` at fp32, in a
     * shader with no 16-bit tree and no invariant output (plan #367
     * lower-train-3 step 2; mali-vscprod-lowering.md form F3) */
    "constchain_attrib_vs",
    /* an invariant output's exact highp products are built as written,
     * none folded or fused (plan #435 cfold3-lower, CONST_FOLD G2; nir.rs
     * `Nir::alu`'s `fmul(#a, fmul(b, #c))` arm, `push_node`, `fuse`) */
    "constchain_loop_vs",
    /* vscprod VC1 (mali-train-5b): a highp attribute's lane times a
     * constant is narrowed where a mediump local takes it, so the mediump
     * `* 0.04` reads a half and no constant meets another; `degrees`'
     * factor is Mesa's literal 57.29578 */
    "constchain_degrees_vs",
    /* its constant chain is in a `gl_FragColor` store a later one replaces,
     * dead since plan #387 mali-train-3c (mixprec2 M2-1, nir_fs.rs
     * `replaced_stores`) */
    "constchain_fs",
    /* its constant `ffma`s and `sqrt` fold, and the fragment shader's one
     * fp16 `abs(b)` stands at its first reader's place (the defect of
     * deqp_irindex_val16_abs_fold) */
    "fma_foldcall_acos_vs",
    "fma_foldcall_atan_vs",
    "fma_foldcall_reflect_vs",
    "fma_foldcall_refract_vs",
    "fma_matmul_const_vs",
    "fma_matmul_mat_vs",
    /* plan #387 mali-train-5f, FM-K6c h: an attribute matrix (a local copy
     * of one) times a uniform matrix */
    "fma_mulassign_vs",
    /* its `ffma`s of three constants fold, a product by 1.0 or -1.0 among
     * them (plan #377 lower-constfold-transc, nir_fs.rs `all_const`) */
    "foldcall_reflect_fs",
    "litfirst_vs",
    /* `reflect` of highp floats, `ffma(-(N + N), I * N, I)` (plan #435
     * fmavs-lower-arith, nir.rs `is_reflect1`) */
    "fma_geom_reflect_vs",
    /* `-2.0 * a` of a mediump mat2: the negated literal every column reads
     * left to the walks, `fneg(fadd(a, a))` per column (plan #543
     * arithconst, tests/mali_arithconst2.rs) */
    "litfirst_mat_fs",
    "litfirst_mat_vs",
    /* plan #336 diff-row3: `atan(y, x)` of attribute lanes
     * (nir/opt_move.rs `move_all`, nir_atan2's order) */
    "fma_trig_atan2_vs",
    /* plan #336 diff-row8: `f * vec4(..)` of the mediump array's lanes and
     * `f = -1.0` is `fneg` per fp16 pair (nir/ops16.rs `vs_fmul16_input`,
     * nir_opt_algebraic.py's `fmul(a, -1.0)`) */
    "litfirst_array_vs",
];

/// The references that compile with other words than Mesa's: each has an
/// ignored byte-compare test. None since diff-row8.
const DIFFERS: &[&str] = &[];

/// The references only the shader NIR path (`cfg(mali_snir)`, the default
/// Mali build) compiles byte-equal; on the old walks (`mali-old-walks`) their
/// tests are ignored.
const SNIR_LOWERED: &[&str] = &["fma_invariance_vs", "reassoc_mixed_vs"];

#[test]
fn alg_constmat_fs() {
    mali_ref::assert_matches("deqp_constprod_alg_constmat_fs");
}

#[test]
fn chainlit_fs() {
    mali_ref::assert_matches("deqp_constprod_chainlit_fs");
}

#[test]
fn chainlit_vs() {
    mali_ref::assert_matches("deqp_constprod_chainlit_vs");
}

#[test]
fn constchain_attrib_vs() {
    mali_ref::assert_matches("deqp_constprod_constchain_attrib_vs");
}

#[test]
fn constchain_degrees_vs() {
    mali_ref::assert_matches("deqp_constprod_constchain_degrees_vs");
}

/// random.comparison_ops.fragment.38
#[test]
fn constchain_fs() {
    mali_ref::assert_matches("deqp_constprod_constchain_fs");
}

/// invariance.highp.loop_0
#[test]
fn constchain_loop_vs() {
    mali_ref::assert_matches("deqp_constprod_constchain_loop_vs");
}

#[test]
fn fma_foldcall_acos_vs() {
    mali_ref::assert_matches("deqp_constprod_fma_foldcall_acos_vs");
}

#[test]
fn fma_foldcall_atan_vs() {
    mali_ref::assert_matches("deqp_constprod_fma_foldcall_atan_vs");
}

#[test]
fn fma_foldcall_mod_vs() {
    mali_ref::assert_matches("deqp_constprod_fma_foldcall_mod_vs");
}

#[test]
fn fma_foldcall_reflect_vs() {
    mali_ref::assert_matches("deqp_constprod_fma_foldcall_reflect_vs");
}

#[test]
fn fma_foldcall_refract_vs() {
    mali_ref::assert_matches("deqp_constprod_fma_foldcall_refract_vs");
}

/// operator.geometric.reflect.highp_float_vertex.
#[test]
fn fma_geom_reflect_vs() {
    mali_ref::assert_matches("deqp_constprod_fma_geom_reflect_vs");
}

#[test]
fn fma_geom_refract_vs() {
    mali_ref::assert_matches("deqp_constprod_fma_geom_refract_vs");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks compile other words than Mesa's")]
fn fma_invariance_vs() {
    mali_ref::assert_matches("deqp_constprod_fma_invariance_vs");
}

#[test]
fn fma_matmul_const_vs() {
    mali_ref::assert_matches("deqp_constprod_fma_matmul_const_vs");
}

#[test]
fn fma_matmul_dynamic_vs() {
    mali_ref::assert_matches("deqp_constprod_fma_matmul_dynamic_vs");
}

#[test]
fn fma_matmul_mat_vs() {
    mali_ref::assert_matches("deqp_constprod_fma_matmul_mat_vs");
}

/// matrix.mul_assign.dynamic_highp_mat2_vertex: byte-equal since K6c highp (plan #387 mali-train-5f).
#[test]
fn fma_mulassign_vs() {
    mali_ref::assert_matches("deqp_constprod_fma_mulassign_vs");
}

#[test]
fn fma_random_trig_vs() {
    mali_ref::assert_matches("deqp_constprod_fma_random_trig_vs");
}

#[test]
fn fma_trig_acos_vs() {
    mali_ref::assert_matches("deqp_constprod_fma_trig_acos_vs");
}

#[test]
fn fma_trig_atan2_vs() {
    mali_ref::assert_matches("deqp_constprod_fma_trig_atan2_vs");
}

#[test]
fn foldcall_acos_fs() {
    mali_ref::assert_matches("deqp_constprod_foldcall_acos_fs");
}

#[test]
fn foldcall_reflect_fs() {
    mali_ref::assert_matches("deqp_constprod_foldcall_reflect_fs");
}

#[test]
fn litfirst_array_vs() {
    mali_ref::assert_matches("deqp_constprod_litfirst_array_vs");
}

#[test]
fn litfirst_mat_fs() {
    mali_ref::assert_matches("deqp_constprod_litfirst_mat_fs");
}

#[test]
fn litfirst_mat_vs() {
    mali_ref::assert_matches("deqp_constprod_litfirst_mat_vs");
}

#[test]
fn litfirst_vs() {
    mali_ref::assert_matches("deqp_constprod_litfirst_vs");
}

#[test]
fn neglit_pair_fs() {
    mali_ref::assert_matches("deqp_constprod_neglit_pair_fs");
}

#[test]
fn neglit_pair_vs() {
    mali_ref::assert_matches("deqp_constprod_neglit_pair_vs");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap")]
fn reassoc_mixed_vs() {
    mali_ref::assert_matches("deqp_constprod_reassoc_mixed_vs");
}

/// The contract of every `deqp_constprod_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    let snir = if cfg!(mali_snir) { SNIR_LOWERED } else { &[] };
    let lowered = [LOWERED, snir].concat();
    let differs: Vec<&str> = DIFFERS.iter().copied().filter(|n| !snir.contains(n)).collect();
    mali_ref::assert_contract("deqp_constprod_", &lowered, &differs);
}
