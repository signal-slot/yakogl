// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_negzero_*` (plan #387, item
//! negzero-ref: the dEQP-GLES2 cases whose first board refusal was
//! `MaliError::NegZeroShared`, "a -0.0 that a comparison reads through a
//! variable"; see `docs/notes/mali-deqp-negzero.md`). One test per
//! reference:
//!
//! - shape `constglobal` (the refusal comes from global initialisers alone):
//!   `constglobal_fs` (`shaders.random.all_features.fragment.13`),
//!   `constglobal_vs` (`.vertex.10`), and `constglobal_reduced`, fragment.13's
//!   three constant globals that keep the refusal, with a constant colour;
//! - shape `mainbuiltin` (a compare in `main` reads values built from
//!   built-ins on constants): `mainbuiltin_vs` (`all_features.vertex.13`),
//!   `mainbuiltin_fs` (`.fragment.14`);
//! - shape `mainplain` (the same without built-ins: int and bool
//!   conversions, locals stored twice): `mainplain_vs`
//!   (`fragment_ops.interaction.basic_shader.91`), `mainplain_fs`
//!   (`shaders.random.comparison_ops.fragment.43`);
//! - `array_inout_fs`, `array_inout_vs`:
//!   `shaders.functions.array_arguments.copy_local_inout_on_call_{fragment,vertex}`
//!   (shape `array_inout`); at the tip their first refusal is the arithmetic
//!   one, no longer the -0.0 one.
//! - `fold_c1` .. `fold_c9` (no `c3`, `c6`): a compare of an attribute
//!   with `-1.5 * <a constant the rule folds exactly>` (`float(2 + 1)`,
//!   `abs(-2.0)`, a `const int` product, `sign(2.0)`, `max`, `floor`), as
//!   `?:` and as an `if`; made by plan #377 lower-negzero-r from spike
//!   negzero2's pairs (negzero N4, "exact fold", glsl.rs
//!   `Tree::exact_lane`).
//!
//! The dEQP pairs are verbatim from the `.qpa` of
//! `tools/mali/deqp-host-measure.sh` (VK-GL-CTS 93bca018).
//!
//! `constglobal_reduced` compiles byte-equal (the -0.0 rule walks constant
//! chains of any depth, folds `float()` of int and bool literals and reads a
//! local's reaching store in `main`'s block), and so does `mainplain_fs` since
//! the walk leaves out the dead values whose arithmetic it refused (`nir_fs.rs`
//! `ir_live`). The others are byte-equal on the shader NIR path only
//! ([`SNIR_LOWERED`]) and ignored on the old walks; there none stops at the -0.0 rule (the rule
//! folds `sqrt`, `inversesqrt`, `exp2`, `log2`, `sin` and `cos` of constants
//! through `mesa_fold`, so `mainbuiltin_fs`'s `log2(float(18.625))` and
//! `sqrt(float(6))` are known not to be -0.0); they stop at arithmetic after
//! it. `contract` checks every `deqp_negzero_*` reference on disk
//! (`mali_ref::assert_contract`): [`MATCHED`] stays byte-equal, and every other
//! one compiles or is refused as a gap, never a back-end defect or a panic. The
//! lowering removes the `ignore` and lists the reference in [`MATCHED`]
//! together.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_d mali_deqp_negzero::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn negzero_constglobal_fs() {
    mali_ref::assert_matches("deqp_negzero_constglobal_fs");
}

#[test]
fn negzero_constglobal_reduced() {
    mali_ref::assert_matches("deqp_negzero_constglobal_reduced");
}

#[test]
fn negzero_constglobal_vs() {
    mali_ref::assert_matches("deqp_negzero_constglobal_vs");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn negzero_mainbuiltin_vs() {
    mali_ref::assert_matches("deqp_negzero_mainbuiltin_vs");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn negzero_mainbuiltin_fs() {
    mali_ref::assert_matches("deqp_negzero_mainbuiltin_fs");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "compiles, not Mesa's, on the old walks")]
fn negzero_mainplain_vs() {
    mali_ref::assert_matches("deqp_negzero_mainplain_vs");
}

#[test]
fn negzero_mainplain_fs() {
    mali_ref::assert_matches("deqp_negzero_mainplain_fs");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn negzero_array_inout_fs() {
    mali_ref::assert_matches("deqp_negzero_array_inout_fs");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn negzero_array_inout_vs() {
    mali_ref::assert_matches("deqp_negzero_array_inout_vs");
}

#[test]
fn negzero_fold_c1() {
    mali_ref::assert_matches("deqp_negzero_fold_c1");
}

#[test]
fn negzero_fold_c2() {
    mali_ref::assert_matches("deqp_negzero_fold_c2");
}

#[test]
fn negzero_fold_c4() {
    mali_ref::assert_matches("deqp_negzero_fold_c4");
}

#[test]
fn negzero_fold_c5() {
    mali_ref::assert_matches("deqp_negzero_fold_c5");
}

#[test]
fn negzero_fold_c7() {
    mali_ref::assert_matches("deqp_negzero_fold_c7");
}

#[test]
fn negzero_fold_c8() {
    mali_ref::assert_matches("deqp_negzero_fold_c8");
}

#[test]
fn negzero_fold_c9() {
    mali_ref::assert_matches("deqp_negzero_fold_c9");
}

/// The references that compile byte-equal (their tests run).
const MATCHED: &[&str] = &[
    "deqp_negzero_constglobal_reduced",
    "deqp_negzero_fold_c1",
    "deqp_negzero_fold_c2",
    "deqp_negzero_fold_c4",
    "deqp_negzero_fold_c5",
    "deqp_negzero_fold_c7",
    "deqp_negzero_fold_c8",
    "deqp_negzero_fold_c9",
    "deqp_negzero_mainplain_fs",
];

/// Byte-equal on the shader NIR path only; the old walks refuse them or
/// compile other words.
#[cfg(mali_snir)]
const SNIR_LOWERED: &[&str] = &[
    "deqp_negzero_constglobal_fs",
    "deqp_negzero_mainbuiltin_vs",
    "deqp_negzero_mainbuiltin_fs",
    "deqp_negzero_mainplain_vs",
    "deqp_negzero_array_inout_fs",
    "deqp_negzero_array_inout_vs",
];
#[cfg(not(mali_snir))]
const SNIR_LOWERED: &[&str] = &[];

/// The contract of every `deqp_negzero_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_negzero_", &[MATCHED, SNIR_LOWERED].concat(), &[]);
}
