// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against Mesa 26.2.1 for the
//! dEQP-GLES2 cases of contracts F-ASINPAIR and F-ASIN (plan #494, item
//! fix-c1-fasincolour): `operator.angle_and_trigonometry.{asin,acos}` in a
//! fragment shader whose mediump `color` takes the result, which the pair
//! graph refused at `vectorise`'s and `lane_tree`'s last arms (ColourForm).
//!
//! The walk builds Mesa's `build_asin` whole at fp32 and narrows each lane
//! where `color` takes it (`nir_fs/asincos.rs`). Mesa's program is then a
//! highp shader's: the fp32 rows, each lane narrowed alone (`FADD.f32
//! rN.h0, rM^, 0x0.neg`), the words `MKVEC.v2i16` of two narrowed lanes or
//! of a lane and a constant half, `U16_TO_U32` of a lane beside 0.0. No
//! reference here has a `V2F32_TO_V2F16`. `nir_fs/asin_colour.rs` sends
//! such a colour down the highp selection's route of narrowed lanes
//! (`int_colour16`), places the expansion where its statement stands (its
//! last `bcsel` is no GLSL `?:`), keeps one lane of a varying a scalar
//! argument reads (`LD_VAR_BUF_IMM.f32 @r0`) and every lane of one a
//! swizzled vector reads (`.v4`), and counts `asin`'s last select over a
//! highp varying as the varying's fp32 island.
//!
//! The `deqp_c1_fasincolour_*` references are the dEQP programs of the
//! host run (`$CONNECTED_DEPS_DIR/deqp-es2-programs-da11eb6b`), drawn with
//! `tools/mali/deqp_ref.sh --instrument shim`. The other six are committed
//! references of the same programs, byte for byte.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_c1_fasincolour
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// One test per case: the test's name, then the reference
/// (`dEQP-GLES2.functional.shaders.operator.angle_and_trigonometry.` the
/// case's prefix).
macro_rules! pinned {
    ($($(#[$doc:meta])* $test:ident => $name:literal;)*) => {
        $(
            $(#[$doc])*
            #[test]
            fn $test() {
                mali_ref::assert_matches($name);
            }
        )*
        /// Every reference pinned byte-equal.
        const LOWERED: &[&str] = &[$($name),*];
    };
}

pinned! {
    /// `acos.mediump_float_fragment` (F-ASIN): one lane loaded
    /// (`LD_VAR_BUF_IMM.f32 @r0`), the narrowed lane `U16_TO_U32 r0, r0^.h0`.
    acos_mp_float => "deqp_arith_op_angle_acos_fs_mediump";
    /// `asin.mediump_float_fragment` (F-ASIN): the series' `CSEL.u32.eq`
    /// after the load.
    asin_mp_float => "deqp_arith_op_angle_asin_fs_mediump";
    /// `acos.mediump_vec2_fragment` (F-ASINPAIR): `color.yz = res`,
    /// `MKVEC.v2i16 r2, r0^.h0, r2^.h0` (1.0 the high half) and
    /// `MKVEC.v2i16 r0, 0x0.h0, r0^.h0`.
    acos_mp_vec2 => "deqp_fsarx_g_acos_vec2";
    /// `acos.mediump_vec3_fragment` (F-ASINPAIR).
    acos_mp_vec3 => "deqp_asincos_acos_mediump_vec3";
    /// `acos.mediump_vec4_fragment` (F-ASINPAIR): two `MKVEC.v2i16` of
    /// narrowed lanes.
    acos_mp_vec4 => "deqp_c1_fasincolour_acos_mediump_vec4";
    /// `asin.mediump_vec2_fragment` (F-ASINPAIR).
    asin_mp_vec2 => "deqp_c1_fasincolour_asin_mediump_vec2";
    /// `asin.mediump_vec3_fragment` (F-ASINPAIR).
    asin_mp_vec3 => "deqp_asincos_asin_mediump_vec3";
    /// `asin.mediump_vec4_fragment` (F-ASINPAIR).
    asin_mp_vec4 => "deqp_c1_fasincolour_asin_mediump_vec4";
}

/// The text of `MaliError::MixedPrecision`.
const MIXED: &str = "a fragment shader that mixes highp and mediump or lowp float values";

/// `asin` of a highp varying held by a `highp` local before the mediump
/// `color` takes it (`highp float res = asin(in0)`): the walk's check of
/// highp locals (`highp_locals_copy`, nir_fs/walk.rs) refuses the local
/// that holds the narrowed result, as it does `acos`'s. Item
/// fix-c1-fmixprec lets such a local through (`Fs::narrowed_kernel`);
/// with it these four compile byte-equal to their references (measured on
/// its commit 567523b10 with this item's). Until then they are that
/// refusal and nothing else; never a difference from Mesa.
const AFTER_MIXPREC: &[&str] = &[
    "deqp_arith_op_angle_asin_fs_highp",
    "deqp_c1_fasincolour_asin_highp_vec2",
    "deqp_c1_fasincolour_asin_highp_vec3",
    "deqp_c1_fasincolour_asin_highp_vec4",
];

/// `asin.highp_{float,vec2,vec3,vec4}_fragment` (F-ASIN, F-ASINPAIR):
/// byte-equal, or refused at the highp local alone ([`AFTER_MIXPREC`]).
#[test]
fn highp_asin_is_equal_or_its_local_is_refused() {
    let bad: Vec<String> = AFTER_MIXPREC
        .iter()
        .filter_map(|n| match mali_ref::outcome(n) {
            Ok(d) if d.is_empty() => None,
            Ok(d) => Some(format!("{n}: compiles, but differs from its reference:\n{}", d.join("\n"))),
            Err(e) if e.contains(MIXED) => None,
            Err(e) => Some(format!("{n}: {e}")),
        })
        .collect();
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Every `deqp_c1_fasincolour_*` reference compiles byte-equal (the
/// pinned ones) or is refused as a gap (the highp ones, above).
#[test]
fn references_compile_or_are_gaps() {
    let prefix = "deqp_c1_fasincolour_";
    let own: Vec<&str> = LOWERED.iter().copied().filter(|n| n.starts_with(prefix)).collect();
    mali_ref::assert_contract(prefix, &own, &[]);
}

/// An `asin` whose result an fp32 operation reads before the colour takes
/// it is no colour of narrowed lanes: the walk does not build the
/// expansion (`asincos`'s `stored_only`), and the shader keeps the walk's
/// refusal or compiles; never a back-end defect.
#[test]
fn asin_read_by_arithmetic_is_not_this_colour() {
    let r = mali_ref::Reference::load("deqp_c1_fasincolour_asin_mediump_vec2");
    let fs = r.fs.replace("res = asin(in0);", "res = asin(in0) * in0;");
    assert_ne!(fs, r.fs);
    if let Err(e) = mali_ref::compile_pair(&r.vs, &fs) {
        assert!(mali_ref::is_gap(&e), "{e}");
    }
}
