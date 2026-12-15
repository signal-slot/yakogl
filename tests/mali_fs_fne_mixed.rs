// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against Mesa 26.2.1 for a
//! fragment float `!=` whose operands are not two varyings' lanes: a
//! varying's lane against a constant or a uniform, and an integer
//! uniform's float against a constant (plan #494 item fix-fs-fne-mixed;
//! `src/shaderc/online/mali/nir_fs/fne_mixed.rs`). The walk's `Fne` arm
//! refused them (dEQP-GLES2 shaders.random.conditionals.{fragment,
//! combined}.{5,20} and conditionals.fragment.{15,44}).
//!
//! The references `tools/mali/testdata/deqp_fne_mixed_*` are drawn with
//! `tools/mali/deqp_ref.sh --instrument shim`:
//!
//! - `cond15`: conditionals.fragment.15. `vec2(c, e) != vec2(d, c)`:
//!   `FCMP_OR.f32.ne.m1` of the constant's fp32 FAU word against the
//!   varying, then `S32_TO_F32` of the int uniform and its compare, the
//!   `bany` chained into it; `f != float(b)`: the varying narrowed and
//!   `FCMP_OR.v2f16.ne.f1` of the uniform's half.
//! - `cond20_cut`: conditionals.fragment.20's condition alone, `vec4(..)
//!   != b` as a float colour: four `FCMP_OR.f32.ne.m1` chained.
//! - `cond20`: conditionals.fragment.20 whole. Its `if` selects the fp32
//!   varying lanes and constants with `CSEL.u32.eq` on the 32-bit mask,
//!   a join the walk's `if` (`nir_fs/walk_if.rs`) does not lower yet: it
//!   stays refused as a gap, checked by the contract.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_fs_fne_mixed
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references the lowering made byte-equal, without the
/// `deqp_fne_mixed_` prefix.
const LOWERED: &[&str] = &["cond15", "cond20_cut"];

#[test]
fn cond15() {
    mali_ref::assert_matches("deqp_fne_mixed_cond15");
}

#[test]
fn cond20_cut() {
    mali_ref::assert_matches("deqp_fne_mixed_cond20_cut");
}

#[test]
#[ignore = "refused as a gap (the if's 32-bit select); checked by contract"]
fn cond20() {
    mali_ref::assert_matches("deqp_fne_mixed_cond20");
}

/// The same pair as `cond15`, drawn earlier for plan #387 (fsarx-refs).
#[test]
fn fsarx_cond15() {
    mali_ref::assert_matches("deqp_fsarx_fn_rnd_cond15");
}

#[test]
fn contract() {
    mali_ref::assert_contract("deqp_fne_mixed_", LOWERED, &[]);
}
