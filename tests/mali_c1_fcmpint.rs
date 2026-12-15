// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `dEQP-GLES2.functional.fragment_ops.interaction.basic_shader.91`
//! against Mesa 26.2.1 (`tools/mali/testdata/deqp_fsint3_basic91`, drawn
//! for `tests/mali_deqp_fsint3.rs`): a mediump fragment shader's float
//! compare of a varying's lane with an integer's float (plan #494 item
//! `fix-c1-fcmpint`, tipmeasure-c1 contract F-CMPINT).
//!
//! `vec4(c, o, c, n) == vec4(m, l, a, k)` holds `c == float(a)`. The
//! compare is fp32 (lower_precision lowers no conversion from an integer);
//! its other operand, the 32-bit lane of the mediump varying `c`, was
//! refused as `MaliError::IntValue` in `nir_fs/instr_float.rs`. Mesa reads
//! it as `f2f32(f2fmp(c))` (the reference's SSA NIR: `16 %77 = f2fmp %76`,
//! `32 %78 = f2f32 %77`), which `nir_fs/cmp_int.rs` builds. The `ball`'s
//! `iand` with the front end's false lanes (`o == l`, `n == k`) is false
//! (`iand(a, 0)`, nir_opt_algebraic.py), so the `if` is dead, as in Mesa's
//! program (no compare of `c`, no load of it).
//!
//! The program compiles; it is not byte-equal yet. Mesa keeps the colour's
//! two products, `(b, -0.5) * (q.xy * p.xy)` and `(-1.0, -0.0) * (q.zw *
//! p.zw)` (`FMA.v2f16` by `u2.w1`, then by the `MKVEC.v2i16` of `b` and
//! `-0.5`; `FMA.v2f16` by `u3.w0`, then by `u4.w0`), where the fragment walk
//! folds each lane's constants (`fmul(#a, fmul(b, #c))`, `nir_fs/
//! fs_rules.rs`): the product is read back from `gl_FragColor` between the
//! two multiplies. That fold is not this contract's.
//!
//! `sf-cmp-widen`'s references (`tests/mali_deqp_cmpwiden.rs`) are
//! unchanged by this arm: their operand is a computed fp16 value.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_c1_fcmpint
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// `basic_shader.91`: both stages byte-equal to Mesa's.
#[test]
#[ignore = "compiles, differs: the colour's constant products are folded per lane; checked by contract"]
fn basic91() {
    mali_ref::assert_matches("deqp_fsint3_basic91");
}

/// `basic_shader.91` compiles (no refusal); byte-equal is printed as an
/// improvement (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_fsint3_basic91", &[], &["deqp_fsint3_basic91"]);
}
