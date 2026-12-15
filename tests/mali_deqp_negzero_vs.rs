// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The vertex `NegZeroShared` cases of dEQP-GLES2
//! (`shaders.random.all_features.vertex.40`, `.46` and `.73`; plan #494 item
//! negzero-vs, ledger U-6; the CR-2 row of
//! `docs/notes/mali-constres-lowering.md`) against Mesa 26.2.1 references
//! drawn with `tools/mali/deqp_ref.sh --instrument shim` (G610 drm-shim,
//! `--uniform-values`). `tests/mali_ref` does the compare.
//!
//! The -0.0 rules of `glsl.rs` (`Tree::neg_zero_compares`) refused each case
//! where Mesa's folds leave no -0.0 at the compare:
//!
//! - `.73`: `exp2(atan(sqrt(acos(1.0))))` is `1.0`, but the fold of the
//!   front end's `atan` left it unknown: the expansion selects `x` or
//!   `rcp(x)` on `|x| <= 1.0`, and `rcp(0.0)` is no lane; then `ffma(|x|,
//!   p, 0.0)` of a zero `x` was a zero of unknown sign. A select on a known
//!   condition is now its arm, and a zero factor plus a zero addend is the
//!   IEEE zero (fused or not). Shape: `deqp_negzero_vs_atan0_select`.
//! - `.40`: `asin(exp(v_color).r) < h;` is an expression statement. Mesa
//!   drops it, so no rule meets it; the compare of a tree nothing reads is
//!   now left to the rest of the pipeline. Shape:
//!   `deqp_negzero_vs_unread_compare`.
//! - `.46` met the vertex arithmetic text first at the tip already.
//!
//! Each case in [`PAST`] either compiles byte-equal to its reference or
//! meets a gap that is not the -0.0 one; the shapes are byte-equal. `contract` checks every `deqp_negzero_vs_*` reference
//! (`mali_ref::assert_contract`).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_negzero_vs
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The text of `MaliError::NegZeroShared`: no case meets it any more.
const NEG_ZERO_SHARED: &str = "a -0.0 that a comparison reads through a variable";

/// The cases the -0.0 rules no longer stop and another gap may still stop.
/// Which gap it is belongs to the item that lifts it, not to this test: a
/// fold or a lowering elsewhere moves a case from one gap to the next.
/// vertex.40's reference is the constres one (plan #387), the same pair.
const PAST: &[&str] =
    &["deqp_constres_nzb_allfeat_vertex_40", "deqp_negzero_vs_allfeat_vertex_46", "deqp_negzero_vs_allfeat_vertex_73"];

/// The references the -0.0 rules make byte-equal, without the
/// `deqp_negzero_vs_` prefix.
const LOWERED: &[&str] = &["atan0_select", "unread_compare"];

/// The case is byte-equal to its reference, or refused by a gap that is not
/// the -0.0 one.
fn case(name: &str) {
    assert!(PAST.contains(&name), "{name}: a case of PAST");
    match mali_ref::outcome(name) {
        Ok(d) => assert!(d.is_empty(), "{name}: compiles, but differs from its reference:\n{}", d.join("\n")),
        Err(e) => {
            assert!(!e.contains(NEG_ZERO_SHARED), "{name}: refused by the -0.0 rules again: {e}");
            assert!(mali_ref::is_gap(&e), "{name}: refused by something other than a gap: {e}");
        }
    }
}

/// `random.all_features.vertex.40`: the unread compare.
#[test]
fn allfeat_vertex_40() {
    case("deqp_constres_nzb_allfeat_vertex_40");
}

/// `random.all_features.vertex.46`.
#[test]
fn allfeat_vertex_46() {
    case("deqp_negzero_vs_allfeat_vertex_46");
}

/// `random.all_features.vertex.73`: `atan(0.0)` in a compared product.
#[test]
fn allfeat_vertex_73() {
    case("deqp_negzero_vs_allfeat_vertex_73");
}

/// `e == (k + exp2(atan(sqrt(acos(1.0))))) * 2.0`: the product is `-0.75`,
/// no -0.0, and the compare is Mesa's `FCMP` against that constant.
#[test]
fn atan0_select() {
    mali_ref::assert_matches("deqp_negzero_vs_atan0_select");
}

/// `(v_color.x * -0.0) < h;` as a statement: Mesa drops it.
#[test]
fn unread_compare() {
    mali_ref::assert_matches("deqp_negzero_vs_unread_compare");
}

/// The contract of every `deqp_negzero_vs_*` reference; each pair also has
/// its `.license`.
#[test]
fn contract() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    for name in PAST.iter().map(|n| n.to_string()).chain(LOWERED.iter().map(|n| format!("deqp_negzero_vs_{n}"))) {
        for ext in ["vert", "frag"] {
            assert!(dir.join(format!("{name}.{ext}.license")).is_file(), "{name}: no .{ext}.license");
        }
    }
    mali_ref::assert_contract("deqp_negzero_vs_", LOWERED, &[]);
}
