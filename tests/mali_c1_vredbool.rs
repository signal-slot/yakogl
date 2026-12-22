// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Vertex `all` / `any` of a bvec local and `==` / `!=` of two bvec2 or
//! bvec4 of mediump compares (plan #494 item fix-c1-vredbool, contracts
//! V-RED-BVEC and V-RED-MASK of contracts-c1-rest): dEQP's
//! `shaders.operator.bool_compare.{all,any}.bvec{2,3,4}_vertex` were
//! refused as `Arithmetic` at the start of `nir/reduce.rs` `vs_reduce`
//! (the reduction's source is the local's load, not a compare), and
//! `shaders.operator.binary_operator.{equal,not_equal}.bvec{2,4}_vertex`
//! at its end (only a three-lane mask compare had an arm).
//!
//! `nir/reduce_bvec.rs` `vs_reduce_bvec` builds Mesa 26.2.1's chain of the
//! lanes' 16-bit masks, joined by the `fmin` / `fmax` rules of
//! nir_opt_algebraic.py; `nir/reduce_mask16.rs` `vs_reduce_mask16` builds
//! the two- and four-lane `ieq` / `ine` chain, the compares regrouped as
//! Mesa's vectorizer leaves them.
//!
//! Byte-compared against the drm-shim references
//! `tools/mali/testdata/deqp_c1_vredbool_*` (`tools/mali/deqp_ref.sh
//! --instrument shim`), whose sources are verbatim from the dEQP-GLES2
//! programs of VK-GL-CTS 93bca018 (`tools/cts/deqp-es2-programs.sh`):
//! `{all,any}_bvecN` is `bool_compare.{all,any}.bvecN_vertex`,
//! `{eq,ne}_bvecN` is `binary_operator.{equal,not_equal}.bvecN_vertex`.
//!
//! The six `all` / `any` programs and the two `bvec4` `==` / `!=` programs
//! ([`EQUAL`]) are byte-equal. The two `bvec2` ones ([`REFUSED`]) stop at
//! the walk's `Arithmetic` refusal: their `a_in1.yx` compare is a whole
//! chunk of an attribute's pair, and Mesa keeps that attribute's load
//! `.v4` (the `vec4` of its narrowed lanes outlives
//! `nir_opt_shrink_vectors`) where `nir/shrink.rs` loads the two lanes
//! read; `nir/reduce_mask16.rs` `whole_load_lost` leaves them refused
//! until `shrink` keeps such a load whole. Their compares and chain are
//! Mesa's otherwise.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_c1_vredbool
//! ```
//!
//! The two gate rows run the same file. Without `mali-shader-nir` the old
//! walks refuse the two `bvec2` programs and `deqp_vs16ref_ball_bvec4`,
//! and the refusal arms below check that. With the feature (the second gate
//! row) the shader NIR path gives Mesa's words: those three compile
//! byte-equal to their references, and the refusal arms do not run.
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The programs this lowering makes byte-equal.
const EQUAL: &[&str] = &[
    "deqp_c1_vredbool_all_bvec2",
    "deqp_c1_vredbool_all_bvec3",
    "deqp_c1_vredbool_all_bvec4",
    "deqp_c1_vredbool_any_bvec2",
    "deqp_c1_vredbool_any_bvec3",
    "deqp_c1_vredbool_any_bvec4",
    "deqp_c1_vredbool_eq_bvec4",
    "deqp_c1_vredbool_ne_bvec4",
];

/// The programs the old walks leave at their refusal (the shader NIR path
/// compiles them byte-equal): Mesa's `.v4` load of an
/// attribute whose pair alone is read.
const REFUSED: &[&str] = &["deqp_c1_vredbool_eq_bvec2", "deqp_c1_vredbool_ne_bvec2"];

/// `MaliError::Arithmetic`'s text: the old walks' refusal at the end of
/// `nir/reduce.rs` `vs_reduce`.
const ARITH: &str = "arithmetic other than +, -, * and a dot or matrix product";

#[test]
fn bvec_reductions_match_mesa() {
    for name in EQUAL {
        mali_ref::assert_matches(name);
    }
}

#[test]
fn bvec2_equal_of_an_attribute_pair_stays_refused() {
    for name in REFUSED {
        if cfg!(feature = "mali-shader-nir") {
            mali_ref::assert_matches(name);
            continue;
        }
        let r = mali_ref::Reference::load(name);
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Err(e) if e.contains(ARITH) => {}
            Err(e) => panic!("{name}: refused by another gap: {e}"),
            Ok(_) => panic!("{name}: compiles; byte-compare it and move it to EQUAL"),
        }
    }
}

/// A bvec4 whose two-lane chunks each read one narrowed pair keeps Mesa's
/// vector compares, whose lanes no `fmin` / `fmax` rule joins: a form
/// `vs_reduce_bvec` does not build, still refused (dEQP's `a_in0.wzyx`
/// of an older dEQP, deqp_vs16ref_ball_bvec4). The old walks refuse it; the
/// shader NIR path gives Mesa's words.
#[test]
fn a_bvec_of_whole_pair_compares_stays_refused() {
    if cfg!(feature = "mali-shader-nir") {
        mali_ref::assert_matches("deqp_vs16ref_ball_bvec4");
        return;
    }
    let r = mali_ref::Reference::load("deqp_vs16ref_ball_bvec4");
    assert!(mali_ref::compile_pair(&r.vs, &r.fs).is_err());
}
