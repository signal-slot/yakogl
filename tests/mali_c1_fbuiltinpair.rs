// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against Mesa 26.2.1 for the
//! dEQP-GLES2 cases of tipmeasure-c1's contract F-BUILTINPAIR (plan #494,
//! item fix-c1-fbuiltinpair): the operator suite's vector built-in of a
//! mediump or lowp varying read through a swizzle (`in0 = v_in0.yzwx`,
//! `res = ceil(in0)`), whose two lanes of a colour word or of an operand
//! the pair graph refused at `vectorise`'s last arm (ColourForm).
//!
//! - `ceil` and `floor` of a vec3 or a vec4 (`nir_fs/builtin_pair.rs`):
//!   `nir_opt_vectorize` pairs the lanes that read one aligned pair of the
//!   load, whatever lanes of the result they are. Of `.yzwx` the first and
//!   the last lanes are one `FROUND.v2f16` on the varying's (y, x) and the
//!   middle two one on its (z, w), and each word of the colour is the
//!   `MKVEC.v2i16` of two halves; of `.zxy` the first lane is an
//!   operation of one lane and the other two one of two.
//! - `sign` of a vec2, a vec3 or a vec4 (item fix-c1-fsign16,
//!   `nir_fs/builtin_pair.rs`): each side's compares with 0.0 are paired
//!   by their sources as `ceil`'s lanes are, each side's `b2f` is the
//!   `MUX.v2i16` of the `MKVEC.v2i16` of two lanes' masks, then one
//!   `FADD.v2f16` per word of the result. The `0 < x` compares stand in
//!   the reverse order of their first lanes, the `x < 0` ones in that
//!   order.
//! - `mod` and `exp` of the same vectors are not lowered: their
//!   references are drawn and held to the contract
//!   ([`references_compile_or_are_gaps`]).
//!
//! The `deqp_c1_fbuiltinpair_*` references are the dEQP programs of the
//! host run (`$CONNECTED_DEPS_DIR/deqp-es2-programs-*`), drawn with
//! `tools/mali/deqp_ref.sh` (the shim, `--uniform-values`). The four
//! `deqp_fclres_*` ones are committed references of the same programs,
//! byte for byte (`ceil`, `mod`, `sign` and `exp` of a mediump vec4 or
//! vec3).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_c1_fbuiltinpair
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// One test per case: the test's name, then the reference
/// (`dEQP-GLES2.functional.shaders.operator.common_functions.` the case's
/// prefix).
macro_rules! pinned {
    ($($(#[$doc:meta])* $test:ident => $name:literal;)*) => {
        $(
            $(#[$doc])*
            #[test]
            fn $test() {
                mali_ref::assert_matches($name);
            }
        )*
        /// Every pinned reference.
        const LOWERED: &[&str] = &[$($name),*];
    };
}

pinned! {
    /// `ceil.lowp_vec3_fragment` (`v_in0.zxy`): `FROUND.v2f16.rtp r1,
    /// r1^.h00` of z, `FROUND.v2f16.rtp r0, r0^` of (x, y), then
    /// `MKVEC.v2i16 r1, r1^.h0, r0.h0` and `MKVEC.v2i16 r0, r0^.h1,
    /// u2.w1.h0`.
    ceil_vec3_lp => "deqp_c1_fbuiltinpair_ceil_lowp_vec3";
    /// `ceil.lowp_vec4_fragment` (`v_in0.yzwx`).
    ceil_vec4_lp => "deqp_c1_fbuiltinpair_ceil_lowp_vec4";
    /// `ceil.mediump_vec3_fragment`.
    ceil_vec3_mp => "deqp_c1_fbuiltinpair_ceil_mediump_vec3";
    /// `ceil.mediump_vec4_fragment`: `FROUND.v2f16.rtp r0, r0^.h10` of (y,
    /// x), `FROUND.v2f16.rtp r1, r1^` of (z, w), then `MKVEC.v2i16 r2,
    /// r0.h0, r1.h0` and `MKVEC.v2i16 r0, r1^.h1, r0^.h1`.
    ceil_vec4_mp => "deqp_fclres_ceil_vec4_mp";
    /// `floor.lowp_vec3_fragment`.
    floor_vec3_lp => "deqp_c1_fbuiltinpair_floor_lowp_vec3";
    /// `floor.lowp_vec4_fragment`.
    floor_vec4_lp => "deqp_c1_fbuiltinpair_floor_lowp_vec4";
    /// `floor.mediump_vec3_fragment`.
    floor_vec3_mp => "deqp_c1_fbuiltinpair_floor_mediump_vec3";
    /// `floor.mediump_vec4_fragment`: the same words with `FROUND.v2f16.rtn`.
    floor_vec4_mp => "deqp_c1_fbuiltinpair_floor_mediump_vec4";
    /// `sign.lowp_vec2_fragment` (`v_in0.wy`): each lane's two compares
    /// of one lane, `0 < x` of (w, y) and `x < 0` of (w, y), their masks'
    /// `MKVEC.v2i16` under one `MUX.v2i16` each, then one `FADD.v2f16`.
    sign_vec2_lp => "deqp_c1_fbuiltinpair_sign_lowp_vec2";
    /// `sign.lowp_vec3_fragment` (`v_in0.zxy`).
    sign_vec3_lp => "deqp_c1_fbuiltinpair_sign_lowp_vec3";
    /// `sign.lowp_vec4_fragment` (`v_in0.yzwx`).
    sign_vec4_lp => "deqp_c1_fbuiltinpair_sign_lowp_vec4";
    /// `sign.mediump_vec2_fragment`.
    sign_vec2_mp => "deqp_c1_fbuiltinpair_sign_mediump_vec2";
    /// `sign.mediump_vec3_fragment`: `FCMP_OR.v2f16.lt.m1 r2, 0x0, r0` of
    /// (x, y) and `r3, 0x0, r1.h00` of z, `MKVEC.v2i16 r3, r3^.h0, r2.h0`
    /// and `MUX.v2i16 r2, .., r2^.h11` of the last lane alone, the same
    /// for `x < 0`, then `FADD.v2f16` of each word.
    sign_vec3_mp => "deqp_c1_fbuiltinpair_sign_mediump_vec3";
    /// `sign.mediump_vec4_fragment` (`v_in0.yzwx`): `0 < x` of (z, w)
    /// first, then of (y, x); `x < 0` of (y, x) first, then of (z, w).
    sign_vec4_mp => "deqp_fclres_sign_vec4_mp";
}

/// Every `deqp_c1_fbuiltinpair_*` reference compiles byte-equal (the
/// pinned ones) or is refused as a gap: `mod` (one `FRCP.f16` and one
/// `FMA.v2f16` per lane, their `MKVEC.v2i16` under `FROUND.v2f16.rtn`)
/// and `exp` of a vec3 (each lane's `FEXP.f32`, narrowed in the result's
/// own pairs) have no node here yet.
#[test]
fn references_compile_or_are_gaps() {
    let prefix = "deqp_c1_fbuiltinpair_";
    let own: Vec<&str> = LOWERED.iter().copied().filter(|n| n.starts_with(prefix)).collect();
    mali_ref::assert_contract(prefix, &own, &[]);
}

/// A vector `floor` of the varying itself, its own pairs aligned
/// (gm2_terrarith_5's `floor(x) * 2.0 + 1.0`), is not this lowering's: it
/// keeps the refusal it had (Mesa's words around it are others).
#[test]
fn an_unswizzled_floor_keeps_its_refusal() {
    let r = mali_ref::Reference::load("gm2_terrarith_5");
    let e = mali_ref::compile_pair(&r.vs, &r.fs).err().expect("gm2_terrarith_5 is refused");
    assert!(mali_ref::is_gap(&e), "{e}");
}
