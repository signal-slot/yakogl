// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_vsconst2_*` reference (Mesa
//! 26.2.1 on drm-shim, plan #402 item `ref-vsconst2`,
//! `docs/notes/mali-deqp-vsconst2.md`) against the Mali online compiler. The
//! refusal is `MaliError::ConstantFold`, "a constant operation on or to a
//! value that is not a finite normal float". A refused reference is
//! `#[ignore]`d. `contract` checks every `deqp_vsconst2_*` reference on disk
//! (`mali_ref::assert_contract`): each of [`MATCHED`] stays byte-equal and
//! every other one compiles or is refused as a gap, never a back-end defect or
//! a panic.
//!
//! HOST-ONLY shapes at `7183f6713`: `deqp-host-measure.sh` was run over the
//! 259 board cases of the slices `2026-11-24-t6-gles2-S{1..4}-8ff01055`
//! whose text is this refusal. 19 cases still refuse with it first, all of
//! them fragment shaders and none a vertex shader. The unrolled loops of
//! `shaders.indexing` now stop at the constant-product refusal, which
//! `deqp_vsconst_*` pins.
//!
//! | Shape | Cases | Board | Stage, site, op | References |
//! |---|--:|---|---|---|
//! | `rcp0_atan`: `atan` of a zero lane at mediump; a 16-bit `frcp` of 0.0 reaches the fold | 3 (`shaders.random.trigonometric.fragment.{3,10}`, `all_features.fragment.40`) | Fail | FS, `nir_fs.rs:1400` (`fold_rcp16`, a zero operand) | existing: `deqp_constres_cfd_trig_fragment_3` (fragment.3) and `deqp_constres_cfd_allfeat_fragment_40` (fragment.40), byte-equal programs and words. New: `rcp0_atan_zero`, `rcp0_atan_vec4_lanes` (minimal pairs) and `rcp0_atan_uniform` (fragment.10, which no reference held) |
//! | `log2`, `log`, `pow`, `atan` of constants | 16 | Fail | FS, `nir.rs:2460` (the constant arm's `Fsin..Fddy` refusal) | covered: `deqp_cfold2_const_call_transcendental_{log2,pow,atan}` |
//!
//! On the shader NIR path (`cfg(mali_snir)`, the default build)
//! [`SNIR_LOWERED`] are byte-equal too and their tests run; the refusals,
//! differences and ignored tests described here and below are the old
//! walks'.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_e mali_deqp_vsconst2::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references the compiler makes byte-equal: the two minimal `atan`
/// pairs once `atan`'s `sign` of a constant lane folds (plan #494
/// fix-fs-constbuiltin, nir_fs/fold.rs `fold_sign`).
const MATCHED: &[&str] = &["deqp_vsconst2_rcp0_atan_vec4_lanes", "deqp_vsconst2_rcp0_atan_zero"];

/// The references the shader NIR path (`cfg(mali_snir)`, the default build)
/// compiles byte-equal to Mesa's and the old walks do not: their tests run
/// there and are ignored on the old walks, whose outcome the other lists and
/// the test comments describe.
const SNIR_LOWERED: &[&str] = &["rcp0_atan_uniform"];

/// `MATCHED`, and [`SNIR_LOWERED`] with the shader NIR path.
fn lowered() -> Vec<&'static str> {
    let snir: &[&str] = if cfg!(mali_snir) { SNIR_LOWERED } else { &[] };
    [MATCHED, snir].concat()
}

/// The contract of every `deqp_vsconst2_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_vsconst2_", &lowered(), &[]);
}

/// `atan(0.0)` alone in a mediump colour lane: a 16-bit `frcp` of 0.0 reaches
/// `fold_rcp16`, which folds it to an infinity (it refused it before plan
/// #377 lower-rcp16-zero). `atan(0.5)`, `atan(2.0)` and `asin` of
/// the same lanes do not reach it.
#[test]
fn rcp0_atan_zero() {
    mali_ref::assert_matches("deqp_vsconst2_rcp0_atan_zero");
}

/// `atan(vec4(0.3, 0.0, -6.0, 0.0))`: the zero lanes beside non-zero ones.
#[test]
fn rcp0_atan_vec4_lanes() {
    mali_ref::assert_matches("deqp_vsconst2_rcp0_atan_vec4_lanes");
}

/// `shaders.random.trigonometric.fragment.10`: the zero is a constant
/// `atan(float(false))` beside `atan(a.ragb)` of a uniform.
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn rcp0_atan_uniform() {
    mali_ref::assert_matches("deqp_vsconst2_rcp0_atan_uniform");
}
