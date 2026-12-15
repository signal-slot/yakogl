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
//! Each case either compiles byte-equal to its reference or meets its next
//! refusal, pinned in [`NEXT`] with its site and owner; the shapes are
//! byte-equal. `contract` checks every `deqp_negzero_vs_*` reference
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

/// The text of `MaliError::Arithmetic`.
const ARITHMETIC: &str = "arithmetic other than +, -, * and a dot or matrix product";

/// Each case's reference and the refusal it meets after the -0.0 rules.
/// The item that lifts one makes the case byte-equal (or moves the pin) here.
/// - vertex.40: `nir/walk.rs`, `fold::fold_float` of `sin(1.125)` (the
///   vertex built-in folds, U4: fix-vs-foldfloat). Its reference is the
///   constres one (plan #387), the same pair.
/// - vertex.46, .73: `nir/reduce.rs`, a vertex `==` of float vectors
///   (`Ball` of `Feq`, three lanes: U3, fix-vs-reduce).
const NEXT: &[(&str, &str)] = &[
    ("deqp_constres_nzb_allfeat_vertex_40", ARITHMETIC),
    ("deqp_negzero_vs_allfeat_vertex_46", ARITHMETIC),
    ("deqp_negzero_vs_allfeat_vertex_73", ARITHMETIC),
];

/// The references the -0.0 rules make byte-equal, without the
/// `deqp_negzero_vs_` prefix.
const LOWERED: &[&str] = &["atan0_select", "unread_compare"];

/// The case is never refused by the -0.0 rules again: it compiles (its
/// verdict against the reference printed) or is refused by another gap
/// (the pinned next one, or a move printed).
fn case(name: &str) {
    let (_, next) = NEXT.iter().find(|(n, _)| *n == name).expect("a case of NEXT");
    match mali_ref::outcome(name) {
        Ok(d) if d.is_empty() => println!("{name}: compiles byte-equal"),
        Ok(d) => println!("{name}: compiles, differs from its reference: {}", d[0]),
        Err(e) => {
            assert!(!e.contains(NEG_ZERO_SHARED), "{name}: refused by the -0.0 rules again: {e}");
            assert!(mali_ref::is_gap(&e), "{name}: refused with no gap's message: {e}");
            if !e.contains(next) {
                println!("{name}: refused at another gap than {next:?}: {e}");
            }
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
    for name in NEXT.iter().map(|(n, _)| n.to_string()).chain(LOWERED.iter().map(|n| format!("deqp_negzero_vs_{n}"))) {
        for ext in ["vert", "frag"] {
            assert!(dir.join(format!("{name}.{ext}.license")).is_file(), "{name}: no .{ext}.license");
        }
    }
    mali_ref::assert_contract("deqp_negzero_vs_", LOWERED, &[]);
}
