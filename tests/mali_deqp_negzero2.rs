// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The last `NegZeroShared` case of dEQP-GLES2
//! (`shaders.random.conditionals.combined.48`; plan #543 item negzero,
//! issue #11251) against Mesa 26.2.1 references drawn with
//! `tools/mali/deqp_ref.sh --instrument shim` (G610 drm-shim,
//! `--uniform-values`). `tests/mali_ref` does the compare.
//!
//! `if ((float(h)) < float(false) * g)`, `g` a mediump uniform: glsl_to_nir
//! builds the product nsz and nnan (it stores to no invariant output), so
//! `fmul(a, 0.0)` is the literal `0.0` (nir_opt_algebraic.py:277), the
//! compare `1.0 < 0.0` folds to `false` and both `if`s go. The -0.0 rules
//! of `glsl.rs` took the product for a zero of either sign and refused the
//! compare. `Tree::zero_product_compares` now makes a product a compare
//! reads `+0.0` where Mesa's rule does: a `+0.0` factor in every lane, a
//! factor that never folds (an input, a uniform, an operation on them),
//! and no invariant output. Shapes (each refused before):
//!
//! - `if_dead`: the case's vertex `if` alone; `select`: the same compare
//!   in a `?:`; `attr`: an attribute against the product (`FCMP_OR.f32.lt
//!   r0, 0x0`); `highp`: a highp uniform's product; `fs`: the compare in a
//!   fragment shader; `negk`: a `-0.0` factor (`fneg(0.0)`: Mesa's product
//!   is `-0.0`, which a compare reads as `0.0`).
//! - `inv`: the product stored to an `invariant` varying is exact, keeps
//!   the zero's sign and NaN: no rule makes it `0.0`, and it stays refused
//!   by the -0.0 rules ([`invariant_kept`]).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_negzero2
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The text of `MaliError::NegZeroShared`.
const NEG_ZERO_SHARED: &str = "a -0.0 that a comparison reads through a variable";

/// The references the rule makes byte-equal, without the `deqp_negzero2_`
/// prefix.
const LOWERED: &[&str] = &["cond_combined_48", "if_dead", "select", "attr", "highp", "fs", "negk"];

/// The exact product the rule leaves alone.
const INVARIANT: &str = "deqp_negzero2_inv";

/// `random.conditionals.combined.48`, the whole pair.
#[test]
fn cond_combined_48() {
    mali_ref::assert_matches("deqp_negzero2_cond_combined_48");
}

/// The case's vertex `if` alone: no compare, no `if` is left.
#[test]
fn if_dead() {
    mali_ref::assert_matches("deqp_negzero2_if_dead");
}

/// `1.0 < float(false) * o ? 2.0 : o`: the varying is the uniform.
#[test]
fn select() {
    mali_ref::assert_matches("deqp_negzero2_select");
}

/// `n < float(false) * o`, `n` an attribute: the compare of `n` with 0.0.
#[test]
fn attr() {
    mali_ref::assert_matches("deqp_negzero2_attr");
}

/// `n < 0.0 * o`, `o` a highp uniform (the fp32 walk).
#[test]
fn highp() {
    mali_ref::assert_matches("deqp_negzero2_highp");
}

/// `g < float(false) * o` in a fragment shader.
#[test]
fn fs() {
    mali_ref::assert_matches("deqp_negzero2_fs");
}

/// `1.0 < -0.0 * o`: the `-0.0` factor's product, read by the compare.
#[test]
fn negk() {
    mali_ref::assert_matches("deqp_negzero2_negk");
}

/// The product of an invariant varying's statement is not made `0.0`: an
/// exact `fmul` keeps its sign, and none of Mesa's rules for it is
/// transcribed, so it is refused by the -0.0 rules, or, once lowered,
/// byte-equal (then a member of [`LOWERED`]).
#[test]
fn invariant_kept() {
    match mali_ref::outcome(INVARIANT) {
        Ok(d) => assert!(d.is_empty(), "{INVARIANT}: compiles, but differs from its reference:\n{}", d.join("\n")),
        Err(e) => assert!(e.contains(NEG_ZERO_SHARED), "{INVARIANT}: refused otherwise: {e}"),
    }
}

/// The contract of every `deqp_negzero2_*` reference; each pair also has
/// its `.license`.
#[test]
fn contract() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    for name in LOWERED.iter().map(|n| format!("deqp_negzero2_{n}")).chain([INVARIANT.to_string()]) {
        for ext in ["vert", "frag"] {
            assert!(dir.join(format!("{name}.{ext}.license")).is_file(), "{name}: no .{ext}.license");
        }
    }
    mali_ref::assert_contract("deqp_negzero2_", LOWERED, &[]);
}
