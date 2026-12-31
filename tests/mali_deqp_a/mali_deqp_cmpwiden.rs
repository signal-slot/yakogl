// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_cmpwiden_*` reference
//! (Mesa 26.2.1 on drm-shim, `tools/mali/deqp_ref.sh <vert> <frag> <prefix>
//! --instrument shim`, `.nir.sha` by `tools/mali/nir_refs.sh`) against the
//! Mali online compiler: a mediump fragment shader's float compare of an
//! integer's float with a computed fp16 operand (plan #494 item
//! `sf-cmp-widen`, design-smallfam contract C-f1).
//!
//! `float(l) <= j + 0.001` of `dEQP-GLES2.functional.shaders.random.
//! conditionals.fragment.24` (and `combined.24`, the same fragment source)
//! was refused as `MaliError::IntValue` in `nir_fs/instr_float.rs`: the
//! compare is fp32 (lower_precision lowers no conversion from an integer)
//! and an fp16 operand was widened only when read through a local. Mesa
//! widens the computed operand right after its operation, the edge of the
//! lowered tree: `FADD.v2f16 r0, r0^.h00, u2.w1`, `F16_TO_F32 r0,
//! r0^.h0`, `S32_TO_F32 r1, u2.w0`, `FCMP_OR.f32.ge.m1 r0, r0^, r1^`.
//!
//! | reference | shape | verdict on the old walks (`mali-old-walks`) |
//! |---|---|---|
//! | `sel` | the compare alone, `vec4(float(l) <= j + 0.001 ? 1.0 : 0.0)` | byte-equal |
//! | `cmp` | the compare as fragment.24's `if`, its side `gl_FragColor = i.zywx` | refused: control flow (`walk_if16` takes no if on a 32-bit compare mask; Mesa's `CSEL.u32.eq` of the fp32 varying lanes) |
//!
//! `fragment.24` itself is `deqp_fsint3_rnd_cond24` (`tests/mali_deqp_c/mali_deqp_fsint3.rs`):
//! drawn again here with `--instrument shim`, its `.expect.json` is
//! byte-equal to the committed one but for the `trace` name, so it is not
//! committed twice. Its compare compiles now; it is refused next at the same
//! `if` as `cmp` (its sides `FMA.v2f16` products widened, `CSEL.u32.eq`,
//! narrowed again).
//!
//! The shader NIR path, the default, gives Mesa's words for `cmp` and for
//! `deqp_fsint3_rnd_cond24`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_a mali_deqp_cmpwiden::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references that are byte-equal: each has a plain test below.
const MATCHED: &[&str] = &["sel"];

/// The references only the shader NIR path (`cfg(mali_snir)`, the default
/// Mali build) compiles byte-equal; on the old walks (`mali-old-walks`) their
/// tests are ignored.
const SNIR_LOWERED: &[&str] = &["cmp"];

/// `vec4(float(l) <= j + 0.001 ? 1.0 : 0.0)`: the widened compare, then
/// `MUX.v2i16` of the two constants.
#[test]
fn sel() {
    mali_ref::assert_matches("deqp_cmpwiden_sel");
}

/// `if (float(l) <= j + 0.001) gl_FragColor = i.zywx;`
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap")]
fn cmp() {
    mali_ref::assert_matches("deqp_cmpwiden_cmp");
}

/// `random.conditionals.fragment.24`, the reference of `mali_deqp_fsint3`.
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap")]
fn cond24() {
    mali_ref::assert_matches("deqp_fsint3_rnd_cond24");
}

/// The contract of every `deqp_cmpwiden_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    let snir = if cfg!(mali_snir) { SNIR_LOWERED } else { &[] };
    let lowered = [MATCHED, snir].concat();
    mali_ref::assert_contract("deqp_cmpwiden_", &lowered, &[]);
}
