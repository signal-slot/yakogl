// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against Mesa 26.2.1 for the
//! dEQP-GLES2 cases of tipmeasure-c1's contract F-EXP2V (plan #494, item
//! fix-c1-fexp2v): `exp2` of a vec3 or vec4 varying read through the
//! operator suite's swizzle (`in0 = v_in0.zxy`, `v_in0.yzwx`), whose
//! `Fexp2` pairs the pair graph refused at `vectorise`'s `Fexp2` arm
//! (FsOperandForm: the two lanes are no aligned adjacent pair of the
//! load). `nir_fs/exp2_pair.rs` pairs the lanes as Mesa does:
//!
//! - mediump: `nir_opt_vectorize` pairs the fp16 `exp2`'s lanes over the
//!   load's aligned pairs, each lane `FMA_RSCALE.f32`, `F32_TO_S32`,
//!   `FEXP.f32` on the load's fp32 word, each pair narrowed by one
//!   `V2F32_TO_V2F16`, the colour words `MKVEC.v2i16` of the halves (a
//!   lane alone narrowed by `FADD.f32 .h0`);
//! - highp: each lane alone, narrowed by `FADD.f32 .h0`, the words
//!   `MKVEC.v2i16`. These two cases now stop at the next refusal, the
//!   mixed-precision gap: `Fs::fp16_operand` (`nir_fs/fs_reads.rs`) marks
//!   the shader mixed when a highp varying's lane is a mediump operation's
//!   operand ([`highp_cases_stop_at_mixed_precision`]).
//!
//! References: deqp_fsopform_x2_exp2_vec4 and
//! deqp_arith_op_exponential_exp2_fs_{mediump,highp} are committed; the
//! highp vec4 one, deqp_c1_fexp2v_highp_vec4, is the host run's program
//! (`$CONNECTED_DEPS_DIR/deqp-es2-programs-da11eb6b`) drawn with
//! `tools/mali/deqp_ref.sh --instrument shim`, which drew the committed
//! highp vec3 reference again byte for byte.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_c1_fexp2v
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// `exponential.exp2.mediump_vec4_fragment`, `exp2(v_in0.yzwx)`: lanes 0
/// and 3 one operation on the varying's (y, x), `V2F32_TO_V2F16 r0, r1^,
/// r0^`, lanes 1 and 2 one on (z, w), `V2F32_TO_V2F16 r1, r2^, r3^`, the
/// words `MKVEC.v2i16 r2, r1.h1, r0.h1` and `MKVEC.v2i16 r1, r0.h0,
/// r1^.h0`.
#[test]
fn mediump_vec4() {
    mali_ref::assert_matches("deqp_fsopform_x2_exp2_vec4");
}

/// `exponential.exp2.mediump_vec3_fragment`, `exp2(v_in0.zxy)`: lane 0
/// alone (`FADD.f32 r1.h0, r2^, 0x0.neg`), lanes 1 and 2 one operation on
/// (x, y), `V2F32_TO_V2F16 r0, r0^, r1^`, the words `MKVEC.v2i16 r1,
/// r1^.h0, r0.h0` and `MKVEC.v2i16 r2, r0^.h1, u2.w1.h0`.
#[test]
fn mediump_vec3() {
    mali_ref::assert_matches("deqp_arith_op_exponential_exp2_fs_mediump");
}

/// The highp references of the contract: `exponential.exp2.highp_vec3_fragment`
/// and `.highp_vec4_fragment`.
const HIGHP: &[&str] = &["deqp_arith_op_exponential_exp2_fs_highp", "deqp_c1_fexp2v_highp_vec4"];

/// The mixed-precision gap's message (`MaliError::MixedPrecision`).
const MIXED: &str = "mixes highp and mediump or lowp float values";

/// The highp cases pass `vectorise` now and stop at the mixed-precision
/// gap ([`MIXED`]); one that compiles byte-equal is progress, printed. Any
/// other refusal, or a compile that differs, fails.
#[test]
fn highp_cases_stop_at_mixed_precision() {
    let mut bad = Vec::new();
    for name in HIGHP {
        match mali_ref::outcome(name) {
            Err(e) if e.contains(MIXED) => {}
            Ok(d) if d.is_empty() => println!("{name}: compiles byte-equal now; pin it with assert_matches"),
            Ok(d) => bad.push(format!("{name}: compiles, differs: {}", d.join("; "))),
            Err(e) => bad.push(format!("{name}: refused otherwise: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Every `deqp_c1_fexp2v_*` reference compiles byte-equal or is refused as
/// a gap, never a defect.
#[test]
fn references_compile_or_are_gaps() {
    mali_ref::assert_contract("deqp_c1_fexp2v_", &[], &[]);
}
