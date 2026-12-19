//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_fstransc_*` (plan #435, items
//! fstransc-refs and fstransc-lower): fragment transcendentals of
//! computed and constant lanes. Mesa widens a mediump `fsin`, `fcos`,
//! `flog2`, `fexp2` to 32 bits (`bi_lower_bit_size`, bifrost_nir.c:35-48),
//! expands it (`bi_lower_fsincos_32`, bifrost_compile.c:2552; `bi_fexp_32`)
//! and narrows two lanes with one `V2F32_TO_V2F16`; a constant operand is
//! folded first (`nir_opt_constant_folding`, or the GLSL front end's fold
//! of a whole constant expression at fp32), with no instruction.
//! `tests/mali_ref` does the compare.
//!
//! `contract` checks every `deqp_fstransc_*` reference on disk
//! (`mali_ref::assert_contract`): each of [`LOWERED`] stays byte-equal,
//! every other one compiles or is refused as a gap. [`STAYS_REFUSED`]
//! names those the steps after fstransc-lower own.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_fstransc
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references that compile byte-equal, without the `deqp_fstransc_`
/// prefix.
const LOWERED: &[&str] =
    &["cos_computed", "exp2_computed", "rsq_computed", "sin_computed", "sin_const", "sqrt_computed", "sqrt_varying"];

/// The references that are not byte-equal yet, and why (the steps after
/// fstransc-lower own them).
const STAYS_REFUSED: &[&str] = &[
    /* `vec4(-3, c, 0, -1.5) + b * vec4(exp2(-2.0), 1, -1, -2)`: compiles;
     * the constant pairs are pushed FAU words and `MOV.i32`s where Mesa
     * makes `IADD_IMM.i32` immediates, the products in another order */
    "exp2_const",
    /* `exp(c - vec4(-4, b, a, -4))`: the difference's constant pair Mesa
     * draws as `FADD_IMM.v2f16` and a `.neg` sum; refused at the colour
     * (nir_fs/vectorise.rs) */
    "exp_computed",
    /* a highp `sin` chain in a loop over a mediump varying: the mixed
     * precision gate */
    "flush_finish_loop",
    /* `sqrt(exp2(vec4(c, b, a, a)))`: an operand form (a lane alone
     * first in a sum, a uniform first) */
    "sqrt_exp2",
    /* `tan(sin(a))`: `tan`'s quotient of a computed lane */
    "tan_sin",
];

/// `sin(a * b)` of a mediump varying and uniform: the product's pairs,
/// each half widened (`F16_TO_F32`), `bi_lower_fsincos_32`'s expansion a
/// lane (`FSIN_TABLE.u6`, `FCOS_TABLE.u6`, `FMA.f32.clamp_m1_1`), then
/// `V2F32_TO_V2F16` of the two.
#[test]
fn sin_computed() {
    mali_ref::assert_matches("deqp_fstransc_sin_computed");
}

/// `cos(a + b)`: as `sin_computed`, the sum's pairs.
#[test]
fn cos_computed() {
    mali_ref::assert_matches("deqp_fstransc_cos_computed");
}

/// `exp2(b + a)`: the sum's pairs widened, `bi_fexp_32` a lane
/// (`FMA_RSCALE.f32`, `F32_TO_S32`, `FEXP.f32`), narrowed in pairs.
#[test]
fn exp2_computed() {
    mali_ref::assert_matches("deqp_fstransc_exp2_computed");
}

/// `a * sin(vec4(0.5, 1.0, 1.5, 2.0))`: the front end's fold at fp32,
/// rounded once to fp16, a FAU constant.
#[test]
fn sin_const() {
    mali_ref::assert_matches("deqp_fstransc_sin_const");
}

/// `inversesqrt(a * b)`: `FRSQ.f16` a lane of the product.
#[test]
fn rsq_computed() {
    mali_ref::assert_matches("deqp_fstransc_rsq_computed");
}

/// `sqrt(vec4(bool(c), a, b, a))` with `const float b = log2(2.0) -
/// log(2.0)`: `b` folded by the front end at fp32 (0x386f's root, where a
/// 16-bit fold of the `log2` gives 0x386e).
#[test]
fn sqrt_computed() {
    mali_ref::assert_matches("deqp_fstransc_sqrt_computed");
}

/// `sqrt(d.yzwx)` of a varying.
#[test]
fn sqrt_varying() {
    mali_ref::assert_matches("deqp_fstransc_sqrt_varying");
}

/// Every `deqp_fstransc_*` reference: [`LOWERED`] byte-equal, the rest
/// compile or are refused as a gap, never a defect.
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_fstransc_", LOWERED, &[]);
}

/// [`STAYS_REFUSED`] and [`LOWERED`] name every reference on disk once.
#[test]
fn lists_cover_the_references() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .expect("testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|f| f.strip_prefix("deqp_fstransc_")?.strip_suffix(".expect.json").map(str::to_string))
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> = LOWERED.iter().chain(STAYS_REFUSED).map(|s| s.to_string()).collect();
    listed.sort();
    assert_eq!(on_disk, listed);
}
