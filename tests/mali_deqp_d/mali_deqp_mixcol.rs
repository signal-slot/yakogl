// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_mixcol_*` (plan #387, item
//! mixcol-ref, `docs/notes/mali-deqp-mixcol.md`): the dEQP-GLES2 fragment
//! shaders whose first refusal at the tip (bee6896d, HOST-ONLY,
//! `tools/mali/deqp-host-measure.sh`) is still one of the mixprec or
//! colourpair texts:
//!
//! * `a fragment shader that mixes highp and mediump or lowp float values`
//!   (166 cases): a declared `highp` value written into the mediump colour
//!   (`hp_*`), a mediump int uniform read as a float (`int_uniform*`), and a
//!   mediump float converted to int (`f2i_*`);
//! * `a colour pair of a constant then a varying lane` (61) and `a colour
//!   pair of a varying lane and 0.0` (16): the pair as an operand of an
//!   operation, the operator harness's `color * 0.5 + 0.5` (`ck_scale`,
//!   `lz_scale`) and the random shaders' sums and products (`ck_rnd_*`,
//!   `lz_rnd*`).
//!
//! `ck_scale`, `ck_sum` and `lz_scale` are byte-equal ([`LOWERED`]): the pair
//! `MKVEC.v2i16` (a constant first) or `U16_TO_U32` (a load's lane and 0.0) as
//! the operation's operand. `f2i_seq` and `f2i_dead` are byte-equal since the
//! walk builds nothing for a dead value (`nir_fs.rs` `ir_live`: the sequence's
//! first operand, the dead `int d` and global `a`). `ck_rnd_other` and `lz_rnd`
//! are byte-equal on the shader NIR path only ([`SNIR_LOWERED`]); the old walks
//! refuse them, so there their tests are `#[ignore]`d. `contract` checks every
//! `deqp_mixcol_*` reference on disk (`mali_ref::assert_contract`): [`LOWERED`]
//! and [`MATCHED`] stay byte-equal, [`DIFFERS`] keeps compiling, and every
//! other one compiles or is refused as a gap, never a back-end defect or a
//! panic. The lowering that lifts one removes its `ignore` and lists it in the
//! same commit. The draws are `tools/mali/deqp_ref.sh --instrument shim`
//! (drm-shim, `--uniform-values`, GPU g610; the G310's words are the same,
//! `docs/notes/mali-g310-vs-g610.md`).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_d mali_deqp_mixcol::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references byte-equal now, their tests running.
const LOWERED: &[&str] = &["ck_scale", "ck_sum", "lz_scale"];

/// The references that compile byte-equal (their tests run): `hp_mat`, a
/// shader with no default precision whose floats are all declared highp
/// (mod.rs `FsPrecision::implicit_highp`), `hp_loop`, the highp counter
/// folded away with the unrolled loop (`nir_fs.rs` `folded_counter`), and
/// `f2i_seq`, the conversions of the sequence's dead first operand left out
/// of the walk (`nir_fs.rs` `ir_live`).
///
/// Since plan #387 item fclane-lower-1: `hp_scale` and `ck_scale_highp`, a
/// highp varying's lanes and arithmetic kept fp32 and narrowed where the
/// mediump `color` takes them (`nir_fs.rs` `Fs::hp32`); `int_uniform`, the
/// fp32 product of an int uniform's float with the varying's lane as
/// loaded (step MX4 of `docs/notes/mali-mixcol-lowering.md`); `f2i_rnd`,
/// whose products by 0.0 then fold as Mesa's.
///
/// Since plan #387 item mali-train-3c (mixprec2 M2-3): `hp_seq`.
///
/// Since plan #402's lower-mixprec3: `hp_bool`, the highp compare kept
/// fp32 (`FCMP_OR.f32`, nir_fs.rs `walk_nodes`); `lz_rnd_other`, a slot of
/// two variables converted where they are first read, the pair with its
/// odd lane low when that lane is read first (nir_fs.rs `select`'s flush).
///
/// Since plan #377's lower-mixprec2-g1: `int_uniform_struct`.
///
/// Since plan #377's lower-mixprec2-g2: `hp_param`, a mediump varying
/// stored raw to a highp parameter, its arithmetic kept fp32 and narrowed
/// where the mediump `g` takes it (nir_fs.rs `Fs::hp_root`).
const MATCHED: &[&str] = &[
    "hp_mat",
    "hp_loop",
    "f2i_seq",
    "hp_scale",
    "ck_scale_highp",
    "int_uniform",
    "f2i_rnd",
    "hp_seq",
    "hp_bool",
    "lz_rnd_other",
    "int_uniform_struct",
    "hp_param",
    /* plan #336's negzero-fold16: `n * float(m)`, `0.0 * -2.0` of two
     * globals, is a lone 16-bit `fmul` whose zero operand
     * nir_opt_algebraic folds to +0.0 (nir_fs.rs `fold_group16`), Mesa's
     * FAU half 0x0000 */
    "f2i_dead",
];

/// The references that compile with other words than Mesa's (none since
/// plan #336's negzero-fold16 made `f2i_dead` byte-equal).
const DIFFERS: &[&str] = &[];

/// Byte-equal on the shader NIR path only; the old walks refuse them.
#[cfg(mali_snir)]
const SNIR_LOWERED: &[&str] = &["ck_rnd_other", "lz_rnd"];
#[cfg(not(mali_snir))]
const SNIR_LOWERED: &[&str] = &[];

#[test]
fn mixcol_hp_scale() {
    mali_ref::assert_matches("deqp_mixcol_hp_scale");
}

#[test]
fn mixcol_hp_bool() {
    mali_ref::assert_matches("deqp_mixcol_hp_bool");
}

#[test]
fn mixcol_hp_mat() {
    mali_ref::assert_matches("deqp_mixcol_hp_mat");
}

#[test]
fn mixcol_hp_param() {
    mali_ref::assert_matches("deqp_mixcol_hp_param");
}

#[test]
fn mixcol_hp_loop() {
    mali_ref::assert_matches("deqp_mixcol_hp_loop");
}

/// Byte-equal since plan #387 mali-train-3c (mixprec2 M2-3): its highp
/// locals hold an integer's fp32 conversion, and the replaced first stores
/// hold nothing (nir_fs.rs `highp_locals_copy`, `replaced_stores`).
#[test]
fn mixcol_hp_seq() {
    mali_ref::assert_matches("deqp_mixcol_hp_seq");
}

#[test]
fn mixcol_int_uniform() {
    mali_ref::assert_matches("deqp_mixcol_int_uniform");
}

/// Byte-equal since plan #377's lower-mixprec2-g1 (mixprec2 G1): an int
/// read as a float beside two mediump float members Mesa widens
/// (`F16_TO_F32 r, u.w0.h0`), the sum fp32 and narrowed at the mediump
/// local's store (nir_fs.rs `int_sum_colour16`).
#[test]
fn mixcol_int_uniform_struct() {
    mali_ref::assert_matches("deqp_mixcol_int_uniform_struct");
}

#[test]
fn mixcol_f2i_seq() {
    mali_ref::assert_matches("deqp_mixcol_f2i_seq");
}

#[test]
fn mixcol_f2i_rnd() {
    mali_ref::assert_matches("deqp_mixcol_f2i_rnd");
}

#[test]
fn mixcol_f2i_dead() {
    mali_ref::assert_matches("deqp_mixcol_f2i_dead");
}

#[test]
fn mixcol_ck_scale() {
    mali_ref::assert_matches("deqp_mixcol_ck_scale");
}

#[test]
fn mixcol_ck_scale_highp() {
    mali_ref::assert_matches("deqp_mixcol_ck_scale_highp");
}

#[test]
fn mixcol_ck_sum() {
    mali_ref::assert_matches("deqp_mixcol_ck_sum");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn mixcol_ck_rnd_other() {
    mali_ref::assert_matches("deqp_mixcol_ck_rnd_other");
}

#[test]
fn mixcol_lz_scale() {
    mali_ref::assert_matches("deqp_mixcol_lz_scale");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn mixcol_lz_rnd() {
    mali_ref::assert_matches("deqp_mixcol_lz_rnd");
}

#[test]
fn mixcol_lz_rnd_other() {
    mali_ref::assert_matches("deqp_mixcol_lz_rnd_other");
}

/// The contract of every `deqp_mixcol_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_mixcol_", &[LOWERED, MATCHED, SNIR_LOWERED].concat(), DIFFERS);
}
