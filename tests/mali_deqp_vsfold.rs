//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_vsfold_all_features_vertex_*`
//! (plan #435, items vsfold-refs and vsfold-lower): the dEQP-GLES2
//! `random.all_features.vertex.*` cases that the guard of
//! `src/shaderc/online/mali/nir/steps.rs` `vs_fold_differs` refuses.
//! These programs have an `if` with a side over the GL front end's
//! peephole limit, which bifrost's limit flattens. The pairs are verbatim
//! from the dEQP programs dump (`tools/mali/testdata/deqp_shapes/
//! vsfold_all_features_vertex_*`); `tests/mali_ref` does the compare.
//!
//! The vertex walk now folds what Mesa folds (nir/steps.rs):
//! `flog2(fexp2(a))` and `fexp2(flog2(a))` are `a`
//! (nir_opt_algebraic.py:1867-1868, `vs_fold_exp_log`), and a compare of
//! `a + #b` with `#c` is the compare of `a` with `c - b`, again for each
//! sum, then an `fneg` swapped to the other side (:866-871, :765-770,
//! `vs_fold_cmp`). With those folds `vertex.50` is byte-equal. `vertex.55`
//! (plan #562 item vsfold-v55-fix, issue #30512) is the program those
//! folds' guard refused that compiled before them: its `atan(exp2(..))`
//! has the `frcp` of an `fexp2` value, which the walk now makes Mesa's
//! `fexp2(fneg(a))` (:1890, `vs_fold_rcp_exp`), with no `fabs` of either
//! (nir_range_analysis.c `fexp2`, trig.rs `vs_not_negative`). The others
//! still differ at another shape, so the guard refuses them there (it names
//! each shape):
//!
//! - `vertex.13`: `atan`'s `frcp` of an `exp2` lane, which Mesa makes
//!   `fexp2(fneg(a))`;
//! - `vertex.45`: `sqrt(sqrt(..))` of a vector, which Mesa lowers on the
//!   vector (every `FRSQ`, then every `FRCP`);
//! - `vertex.76`: the constant lane of `log(exp2(log(vec4(12.875, z, y,
//!   x))))`, Mesa's `x * (ln 2 * ln 2)` against the walk's `(x * ln 2) *
//!   ln 2`;
//! - `vertex.90`: its compare is Mesa's `FCMP_OR.f32.ge` of 7.501 now, but
//!   the flattened side's order is not (`t + e` before `113 - e`);
//!   `vertex.7` has the same compare shape and waits on that arm too.
//!
//! A refused one is refused there, or compiles byte-equal to Mesa. A
//! program that compiles with other words than Mesa's fails the test (that
//! would break route.sh compare rule 2).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_vsfold
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

const PREFIX: &str = "deqp_vsfold_all_features_vertex_";

/// The guard's refusal: the flattened `if` stays control flow.
const CONTROL_FLOW: &str = "control flow (if, a loop, a return before the end) is not lowered yet";

/// Refused by the guard at the shape it names, or byte-equal.
fn refused_or_equal(n: u32) {
    let name = format!("{PREFIX}{n}");
    match mali_ref::outcome(&name) {
        Err(e) => assert!(e.contains(CONTROL_FLOW), "{name}: refused elsewhere than the guard: {e}"),
        Ok(d) if d.is_empty() => println!("{name}: compiles byte-equal now; move it to the byte-compared tests"),
        Ok(d) => panic!("{name}: compiles with other words than Mesa's:\n{}", d.join("\n")),
    }
}

/// `if (exp2(sqrt(o)) > ..)` beside a folded `log2`/`exp2` pair: Mesa's
/// words with the folds.
#[test]
fn vertex_50() {
    mali_ref::assert_matches("deqp_vsfold_all_features_vertex_50");
}

/// `atan(exp2(vec4(d, 1.375, b, 1) * ..))`, an `frcp` of the `fexp2`
/// value itself: Mesa's words with `fexp2(fneg(a))`.
#[test]
fn vertex_55() {
    mali_ref::assert_matches("deqp_vsfold_all_features_vertex_55");
}

/// `(f + 2.0) - a.b + 0.001 >= 4.5`: waits on vertex.90's arm.
#[test]
fn vertex_7() {
    refused_or_equal(7);
}

/// `atan(vec4(g, exp2(f * e), ..))`: `frcp(fexp2(a))`.
#[test]
fn vertex_13() {
    refused_or_equal(13);
}

/// `sqrt(sqrt(log2(exp(a))))`: the vector `fsqrt` lowering.
#[test]
fn vertex_45() {
    refused_or_equal(45);
}

/// `log2(log(exp2(log(vec4(12.875, z, y, x)))))`: the constant lane's
/// product.
#[test]
fn vertex_76() {
    refused_or_equal(76);
}

/// `(5.25 - b) + 0.001 >= -2.25`: the flattened side's order.
#[test]
fn vertex_90() {
    refused_or_equal(90);
}
