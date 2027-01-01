// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The constant products left in glmark2 after the first lowering trains
//! (plan #367 lower-train-3 step 2, proto-constprod-left: jellyfish vs 08a2;
//! phong fs 8a64 and refract fs 3fae's fragment half is step 1,
//! tests/mali_fea0.rs), against the Mesa 26.2.1 drm-shim references
//! `tools/mali/testdata/gm2_cprod_*`, drawn without `--uniform-values`
//! (`drm_shim_ref.sh run`, every uniform word 0: [`mali_ref::assert_matches_unset`]):
//!
//! - vertex `fmul(#a, fmul(b, #c))` is `fmul(fmul(a, c), b)`
//!   (nir_opt_algebraic.py:2406): jellyfish's `t / 15.0 * 15.0` is `t`
//!   (gm2_cprod_4), `t / 15.0 * 30.0` is `t * 2.0` (gm2_cprod_5). Only in a
//!   shader with no tree Mesa computes at 16 bits and not in an invariant
//!   output's exact arithmetic (`Nir::medium_build`, `exact_build`): the
//!   dEQP references of those shapes keep their refusal on the old walks
//!   (tests/mali_deqp_nir/mali_deqp_vscprod.rs).
//! - a vertex dot product's term `a * -b` is fused as `ffma(fneg(b), a, acc)`,
//!   the negated factor first (gm2_cprod_6's `dot(n, -eye)`).
//!
//! gm2_cprod_4 and _6 are byte-equal. gm2_cprod_5 compiles to Mesa's 58
//! words with the two operands of one `FADD.f32` exchanged (word 1), the
//! same sum bit for bit: pinned at that word
//! (docs/notes/mali-constprod-lowering.md section 9). gm2_cprod_2 (phong's
//! lighting) is byte-equal on the shader NIR path; the old walks are past the
//! constant products and refuse it at a later family: pinned here, so the
//! item that lowers it there updates this file.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_constprod_left
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-old-walks
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// jellyfish 08a2's `sin(t / 15.0 * 15.0 + ..)`: 1/15 at fp32 times 15.0 is
/// 1.0, so the sine's argument reads `t` itself (`FMA.f32 r3, r1,
/// 0x38000000.h1, u11.w0`).
#[test]
fn gm2_cprod_4_a_constant_times_a_product_with_a_constant_matches_its_reference() {
    mali_ref::assert_matches_unset("gm2_cprod_4");
}

/// `t / 15.0 * 30.0` is `t * 2.0`, which the distributive rule takes with
/// `pos.y / 0.5`: Mesa's `FADD.f32 r3, r1, u11.w0`, then `FADD.f32 r3, r3^,
/// r3^`. Ours is the same 58 words but for word 1, `FADD.f32 r3, u11.w0,
/// r1`: the two operands of the sum exchanged, the same result bit for bit
/// (an fp32 add is commutative). No other word, fact or region differs.
///
/// The shader NIR path (feature `mali-shader-nir`, plan #557
/// invariance-snir: a grafted local read in a later grafted local's
/// right-hand side, from_ir glsl_ir.rs `grafts`) takes the program: the
/// pair is its reference to the byte.
#[test]
fn gm2_cprod_5_differs_in_one_commutative_sum() {
    if cfg!(mali_snir) {
        mali_ref::assert_matches_unset("gm2_cprod_5");
        return;
    }
    let r = mali_ref::Reference::load_unset("gm2_cprod_5");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("gm2_cprod_5 is refused: {e}"));
    let d = mali_ref::differences(&r, &pair);
    if d.is_empty() {
        println!("gm2_cprod_5 is byte-equal now: pin it with assert_matches_unset");
        return;
    }
    let text = d.join("\n");
    assert!(
        d.iter().all(|l| l.starts_with("vs.position")),
        "gm2_cprod_5: a region other than vs.position differs:\n{text}"
    );
    assert_eq!(text.matches("*[").count(), 1, "gm2_cprod_5: more than one word differs:\n{text}");
    assert!(text.contains("*[ 1] ours 00a4c30000000196"), "gm2_cprod_5: the differing word moved:\n{text}");
    assert!(text.contains("ref  00a4c30000009601"), "gm2_cprod_5: the reference's word moved:\n{text}");
}

/// jellyfish 08a2's fresnel term, `dot(n, -eye)`: `FMA.f32 r0, r2^.neg, r5^,
/// r0^.neg`, the negated factor first.
#[test]
fn gm2_cprod_6_a_dot_with_a_negated_vector_matches_its_reference() {
    mali_ref::assert_matches_unset("gm2_cprod_6");
}

/// phong's lighting without its diffuse term: byte-equal on the shader NIR
/// path. The old walks are past the constant products
/// and, since plan #367 lower-train-4 (vec-div), past `vp.xyz / vp.w`'s
/// splat. Since lower-train-6 phong itself (with the diffuse dot) compiles
/// to Mesa's words (tests/mali_lower6_late.rs); this reduction keeps
/// FS_OPERAND: with no later dot Mesa fuses `dot(N, I)`'s last product and
/// pairs the negated ones, a form not lowered
/// (docs/notes/mali-lower6-dot.md, the guard).
#[test]
fn gm2_cprod_2_stops_at_its_next_family() {
    if cfg!(mali_snir) {
        mali_ref::assert_matches_unset("gm2_cprod_2");
        return;
    }
    let moved =
        mali_ref::refusal_change("gm2_cprod_2", "a fragment shader operand of a form or in a place no reference draws");
    assert!(moved.is_none(), "{}", moved.unwrap_or_default());
}

/// The old walks' fold guards, all three byte-equal on the shader NIR path:
/// a shader with a tree Mesa computes at 16 bits beside
/// the product (rnd_expr24: Mesa's mediump products are fp16 pairs, which
/// the fp32 walk behind the fold does not make) and the invariant outputs'
/// exact products that no fp16 arm takes (inv_loop3_lowp, inv_cse2_mediump)
/// keep the constant-product refusal. degrees_mediump_vec3,
/// inv_loop0_mediump and radians_highp_float are byte-equal since plan #387
/// mali-train-5b (step VC1; tests/mali_deqp_nir/mali_deqp_vscprod.rs). An exact highp
/// product is built as written since plan #435 cfold3-lower (CONST_FOLD G2:
/// deqp_constprod_constchain_loop_vs, tests/mali_deqp_a/mali_deqp_cfold3.rs).
#[test]
fn the_guarded_shapes_stay_refused() {
    let names = ["deqp_vscprod_rnd_expr24", "deqp_vscprod_inv_loop3_lowp", "deqp_vscprod_inv_cse2_mediump"];
    if cfg!(mali_snir) {
        names.iter().for_each(|n| mali_ref::assert_matches(n));
        return;
    }
    let text = "a constant product in a shape Mesa's algebraic rules move or fold";
    let moved: Vec<String> = names.iter().filter_map(|n| mali_ref::refusal_change(n, text)).collect();
    assert!(moved.is_empty(), "{}", moved.join("\n"));
}

/// The dEQP references of the fold's form F3 (mali-vscprod-lowering.md),
/// `(v / 10.0 + 1.0) / 2.0` and its lanes summed and halved, byte-equal
/// with it.
#[test]
fn the_deqp_references_of_the_fold_match() {
    for n in ["deqp_constprod_constchain_attrib_vs", "deqp_constprod_constchain_fs", "deqp_vscprod_attrib_mat4"] {
        mali_ref::assert_matches(n);
    }
}

/// No reference draws the vertex fold without a `sin` behind it: `pos * (t /
/// 15.0 * 15.0)` compiles to the words of `pos * t` (1/15 at fp32 times 15.0
/// is 1.0, and `fmul(a, 1.0)` is `a`).
#[test]
fn a_vertex_constant_times_a_product_with_a_constant_folds() {
    let vs = |e: &str| {
        format!(
            "attribute vec3 pos; uniform mat4 mvp; uniform float t; \
             void main() {{ float s = t / 15.0; gl_Position = mvp * vec4(pos * ({e}), 1.0); }}"
        )
    };
    let fs = "precision mediump float; void main() { gl_FragColor = vec4(1.0); }";
    let folded = mali_ref::compile_pair(&vs("s * 15.0"), fs).unwrap_or_else(|e| panic!("refused: {e}"));
    let plain = mali_ref::compile_pair(&vs("t"), fs).unwrap_or_else(|e| panic!("refused: {e}"));
    let d = mali_ref::word_diff("vs.position", &folded.vs.code, &plain.vs.code);
    assert!(d.is_none(), "{}", d.unwrap_or_default());
}

/// The neighbours of the arms this changes, byte-equal before and after:
/// the late `vec2(fneg@16(a), b)` rule where the pair is read by arithmetic
/// (deqp_constop_op_minus: `FMA.v2f16 r0, r0^, u2.w0, 0x0.neg` by
/// 0x3C00BC00), a mediump normalize and length, the double negation and the
/// negated products of both stages.
#[test]
fn the_neighbouring_references_still_match() {
    mali_ref::assert_matches("deqp_constop_op_minus_lowp_float_fs");
    mali_ref::assert_matches("deqp_constop_op_abs_mediump_float_fs");
    for n in [
        "fsvec_normalize_mediump",
        "fsvec_length_mediump",
        "fsvec_reflect_mediump",
        "algfold_negneg",
        "negmul_mediump_vector",
        "negmul_mediump_negvalue",
        "negmul_vs",
        "negmul_vs_neg",
        "negmul_vs_varying",
    ] {
        mali_ref::assert_matches(n);
    }
}
