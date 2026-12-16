// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_cf9_divpair_*` reference
//! (Mesa 26.2.1 on drm-shim, `tools/mali/deqp_ref.sh <vert> <frag> <prefix>
//! --instrument shim`, `.nir.sha` by `tools/mali/nir_refs.sh`) against the
//! Mali online compiler: a `vec4` of a swizzled varying divided by a float,
//! which was refused as `MaliError::ColourForm` (cause CF9 of plan #494,
//! item `fix-cf9-divpair`; the code is `divided_pair` and `mated_dividend`
//! in `src/shaderc/online/mali/nir_fs/lanes.rs`). Each pair is the
//! dEQP-GLES2 program verbatim, its `.license` names the case.
//!
//! dEQP's operator harness reads `in0 = v_in0.yzwx` and divides it by
//! `v_in1.x`. `fdiv(v, s.xxxx)` is `fmul(v, frcp(s))`, the reciprocal one
//! lane read by all four quotients. Of the four the first and the last
//! share the varying's (x, y), out of lane order, and the middle two its
//! (z, w): `vector_mates` pairs them so, and `divided_pair` admitted only a
//! load's first pair in order. Mesa multiplies each of the load's pairs by
//! the reciprocal's lane and swizzles the quotients after: `FRCP.f16 r0,
//! r0^.h00`, `FMA.v2f16 r1, r1^.h10, r0.h00, 0x0.neg`, `FMA.v2f16 r0, r2^,
//! r0^.h00, 0x0.neg`, then the colour's words `MKVEC.v2i16 r2, r0.h1, r1.h1`
//! and `MKVEC.v2i16 r0, r1.h0, r0^.h0`.
//!
//! | reference | dEQP-GLES2 case (`shaders.operator.binary_operator.`) | verdict |
//! |---|---|---|
//! | `div_vec4_float_mp` | `div.mediump_vec4_float_fragment` | byte-equal |
//! | `div_vec4_float_lp` | `div.lowp_vec4_float_fragment` | byte-equal |
//! | `div_assign_effect_vec4_float_mp` | `div_assign_effect.mediump_vec4_float_fragment` | compiles: the quotient's pairs are Mesa's, the scale after them is not (below) |
//! | `div_assign_result_vec4_float_lp` | `div_assign_result.lowp_vec4_float_fragment` | the same |
//!
//! The `div_assign_*` cases scale the quotient (`color * 0.25 + 0.50`).
//! Mesa reassociates the constant ahead of the divide (`fmul(fmul(a, b),
//! #c)` is `fmul(fmul(a, #c), b)`, nir_opt_algebraic.py's "Reassociate
//! constants"): `FMA.v2f16 r1, r1^.h10, 0x34000000.h11, 0x0.neg` on each of
//! the load's pairs, the two `MKVEC.v2i16`, then `FMA.v2f16 r2, r3^, r0.h00,
//! 0x38000000.h11` per colour word. The walk keeps the source's order: the
//! two quotients, the two `MKVEC.v2i16`, then `FMA.v2f16 r1, r2^,
//! 0x34000000.h11, 0x38000000.h11` per word, one word fewer. That
//! reassociation is the walk's, not `divided_pair`'s, and is left to a
//! follow-up; the other two `div_assign_*` cases (`effect.lowp`,
//! `result.mediump`) are these programs with the other precision word.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_cf9_divpair
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references that are byte-equal: each has a plain test below.
const MATCHED: &[&str] = &["div_vec4_float_lp", "div_vec4_float_mp"];

/// The references that compile with other words than Mesa's, for a cause
/// outside CF9 (the constant's reassociation ahead of the divide).
const DIFFERS: &[&str] = &["div_assign_effect_vec4_float_mp", "div_assign_result_vec4_float_lp"];

#[test]
fn div_vec4_float_mediump() {
    mali_ref::assert_matches("deqp_cf9_divpair_div_vec4_float_mp");
}

#[test]
fn div_vec4_float_lowp() {
    mali_ref::assert_matches("deqp_cf9_divpair_div_vec4_float_lp");
}

/// The scaled quotients compile, and nothing but the fragment program's
/// words differs from Mesa's: the vertex programs are equal.
#[test]
fn a_scaled_quotient_compiles_with_the_vertex_programs_equal() {
    for name in DIFFERS {
        let name = format!("deqp_cf9_divpair_{name}");
        let d = mali_ref::outcome(&name).unwrap_or_else(|e| panic!("{name}: refused: {e}"));
        let vs: Vec<&String> = d.iter().filter(|d| !d.starts_with("fs")).collect();
        assert!(vs.is_empty(), "{name}: the vertex programs differ:\n{vs:?}");
    }
}

/// The contract of every `deqp_cf9_divpair_*` reference
/// (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_cf9_divpair_", MATCHED, DIFFERS);
}
