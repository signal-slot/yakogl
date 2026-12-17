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
//! The six `all` / `any` programs ([`EQUAL`]) are byte-equal. The four
//! `==` / `!=` programs ([`DIFFERS`]) compile, with Mesa's instructions,
//! but in another order: the existing `move_compares` model puts lane
//! n-2's `ICMP_OR.v2u16` before lane n-1's, where Mesa keeps lane n-1
//! first; and of `bvec2`, Mesa loads `a_in1` (read as `.yx`) as `.v4`, we
//! as `.v2`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_c1_vredbool
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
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
];

/// The programs that compile, not yet to Mesa's words.
const DIFFERS: &[&str] = &[
    "deqp_c1_vredbool_eq_bvec2",
    "deqp_c1_vredbool_ne_bvec2",
    "deqp_c1_vredbool_eq_bvec4",
    "deqp_c1_vredbool_ne_bvec4",
];

#[test]
fn all_and_any_of_a_bvec_local_match_mesa() {
    for name in EQUAL {
        mali_ref::assert_matches(name);
    }
}

/// Each `==` / `!=` program compiles: none is refused any more.
#[test]
fn bvec_equal_and_not_equal_compile() {
    for name in DIFFERS {
        let r = mali_ref::Reference::load(name);
        if let Err(e) = mali_ref::compile_pair(&r.vs, &r.fs) {
            panic!("{name}: refused: {e}");
        }
    }
}

#[test]
#[ignore = "the lanes' ICMP_OR order (move_compares) and, of bvec2, a_in1's load width differ from Mesa's"]
fn bvec_equal_and_not_equal_match_mesa() {
    for name in DIFFERS {
        mali_ref::assert_matches(name);
    }
}

/// A bvec4 whose two-lane chunks each read one narrowed pair keeps Mesa's
/// vector compares, whose lanes no `fmin` / `fmax` rule joins: a form
/// `vs_reduce_bvec` does not build, still refused (dEQP's `a_in0.wzyx`
/// of an older dEQP, deqp_vs16ref_ball_bvec4).
#[test]
fn a_bvec_of_whole_pair_compares_stays_refused() {
    let r = mali_ref::Reference::load("deqp_vs16ref_ball_bvec4");
    assert!(mali_ref::compile_pair(&r.vs, &r.fs).is_err());
}
