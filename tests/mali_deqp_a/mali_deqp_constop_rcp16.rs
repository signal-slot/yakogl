// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The mediump reciprocal of a constant, `nir_fs.rs` `fold_rcp16` (plan #377
//! item lower-rcp16-zero, from spike-res7; docs/notes/mali-deqp-constop.md
//! section 12.1), against the Mesa 26.2.1 drm-shim references:
//!
//! - the reciprocal of a constant not exact in fp16 is the 16-bit fold of
//!   the rounded half (CONST_RCP16): `deqp_cfold2_zero_operand_rcp16`,
//!   `deqp_cfold2_const_other_rcp16` and `deqp_cfold2_random_mixed_rcp16`,
//!   byte for byte;
//! - the reciprocal of a zero half is the infinity of its sign, as IEEE half
//!   division and Mesa's `nir_opt_constant_folding` give it. `atan`'s range
//!   reduction makes such an `frcp(0.0)` from `atan` of a constant 0.0 lane
//!   (constop `random_mixed`, 7 dEQP-GLES2 cases at `14e7a742`:
//!   `shaders.random.all_features.fragment.40` and
//!   `shaders.random.trigonometric.fragment.{3,10,41,54,56,85}`). The fold
//!   no longer refuses it. Mesa keeps the zero lane vectorised with the FAU
//!   half infinity `7c00` and a run-time `CSEL`. The shader NIR path (the
//!   default Mali build) gives Mesa's words for such references
//!   (tests/mali_deqp_b/mali_deqp_constres.rs, mali_deqp_vsconst2.rs in
//!   tests/mali_deqp_e) and for `deqp_intrnd_trunc_atan_fs`
//!   (`shaders.random.trigonometric.fragment.31`, past its `int(a)`;
//!   tests/mali_deqp_c/mali_deqp_intrnd.rs). The old walks
//!   (`mali-old-walks`) refuse them at a later gap, which [`MOVED`] pins.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_a mali_deqp_constop_rcp16::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The fragment `atan` refusal (plan #367's fragment ARITH).
#[cfg(not(mali_snir))]
const ARITH: &str = "arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs)";

/// The refusal of a folded constant of no known precision class.
#[cfg(not(mali_snir))]
const PRECISION: &str = "a value whose precision class the front end does not know";

/// The `rcp(0)` references of `atan` of a constant zero lane the old walks
/// refuse past the fold, each with that refusal.
/// `deqp_vsconst2_rcp0_atan_zero` and `_vec4_lanes` compile byte-equal since
/// plan #494 fix-fs-constbuiltin folds `atan`'s `sign` of a constant
/// (tests/mali_deqp_e/mali_deqp_vsconst2.rs).
#[cfg(not(mali_snir))]
const MOVED: &[(&str, &str)] = &[
    ("deqp_constres_cfd_trig_fragment_3", PRECISION),
    ("deqp_constres_cfd_allfeat_fragment_40", ARITH),
    ("deqp_vsconst2_rcp0_atan_uniform", ARITH),
    ("deqp_intrnd_trunc_atan_fs", ARITH),
];

#[test]
fn rcp16_zero_operand_matches() {
    mali_ref::assert_matches("deqp_cfold2_zero_operand_rcp16");
}

#[test]
fn rcp16_const_other_matches() {
    mali_ref::assert_matches("deqp_cfold2_const_other_rcp16");
}

#[test]
fn rcp16_random_mixed_matches() {
    mali_ref::assert_matches("deqp_cfold2_random_mixed_rcp16");
}

/// Every `rcp(0)` reference passes the old walks' fold (it was refused with
/// "a constant operation on or to a value that is not a finite normal float")
/// and is refused at a later gap.
#[cfg(not(mali_snir))]
#[test]
fn rcp16_of_zero_is_folded() {
    let changed: Vec<String> = MOVED.iter().filter_map(|&(n, gap)| mali_ref::refusal_change(n, gap)).collect();
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}
