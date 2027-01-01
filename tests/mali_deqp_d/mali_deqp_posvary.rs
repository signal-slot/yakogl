// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_posvary_*` (plan #387, item
//! posvary-ref, `docs/notes/mali-deqp-posvary.md`): the dEQP-GLES2 programs
//! whose vertex shader the compiler refuses with one of three texts at the
//! tip (HOST-ONLY, `tools/mali/deqp-host-measure.sh`, 42 cases):
//!
//! * `a varying lane computed from no attribute ...` (32 cases): a uniform
//!   expression stored in a varying beside lanes that come from attributes,
//!   and a loop whose only inputs are uniforms;
//! * `a gl_Position lane left unwritten` (6 cases): the text is misnamed, no
//!   gl_Position lane is unwritten (note section 4);
//! * `a varying lane left unwritten` (4 cases): a varying the vertex shader
//!   declares and never writes.
//!
//! The references of [`MATCHED`] are byte-equal, among them four `unwritten`,
//! the six `fract_*` (plan #387 item negzero-lower, steps P2 of
//! `docs/notes/mali-posvary-lowering.md`) and the two `tex_uniform_w*`
//! (step P4: a convergent lane in the interpolated vec4's free word).
//! [`SNIR_LOWERED`] are byte-equal on the shader NIR path only and ignored on
//! the old walks. `contract` checks every `deqp_posvary_*`
//! reference on disk (`mali_ref::assert_contract`): each of [`MATCHED`] stays
//! byte-equal, each of [`DIFFERS`] keeps compiling, and every other one
//! compiles or is refused as a gap, never a back-end defect or a panic. The
//! lowering that lifts one moves it to the byte-compare in the same commit
//! (`assert_matches`, the form of `tests/mali_deqp_c/mali_deqp_intval.rs`). The draws were made with
//! `--uniform-values` (`tools/mali/drm_shim_ref.sh run` and
//! `pan_ref_diff.py extract --draw`, the method of the note's section 3).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_d mali_deqp_posvary::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

#[cfg(not(mali_snir))]
const CONTROL_FLOW_AT_LINK: &str = "Valhall: control flow in a fragment shader that only a never-written varying's undef removes, linked with a vertex shader that writes that varying, is not lowered yet";
/// The references the compiler matches byte for byte, without the
/// `deqp_posvary_` prefix: a declared varying the vertex shader never
/// writes is an undef the link takes into the fragment shader's loads
/// (`link::VaryingConsts::push_undef`), no slot stored for it, and a
/// fragment shader alone refused for control flow that compiles with its
/// varyings as undefs leaves the refusal to the link (mali/mod.rs
/// `compile_linked_blocks`), which compiles it with the undef; `fract` of a
/// local copy, fp32 then narrowed into the mediump colour (highp) or fp16
/// throughout (mediump, lowp; nir.rs `vs_ffract16`); a uniform alpha beside
/// texel lanes, interpolated in the vec4's free word (nir.rs `fill`).
const MATCHED: &[&str] = &[
    "unwritten_not_declared",
    "unwritten_declared_unused",
    "unwritten_negative_vs",
    "unwritten_declared_dead_read",
    "fract_highp_vec2",
    "fract_highp_vec3",
    "fract_mediump_vec2",
    "fract_mediump_vec3",
    "fract_lowp_vec2",
    "fract_lowp_vec3",
    "tex_uniform_w",
    "tex_uniform_w_array",
    "flat_lane_vec4_v86",
    /* plan #336 diff-row6: the lazy conversions in the order of their
     * variables' first reads, `a` before `d` (nir_fs/selection.rs) */
    "flat_lane_vec4_c30",
    /* kfold K2 (plan #387 mali-train-4): its fragment shader's constant
     * product folds */
    "flat_sep_rnd13",
    "flat_sep_kau_bs26",
];

/// The references that compile with other words than Mesa's (hazards),
/// without the `deqp_posvary_` prefix: none.
const DIFFERS: &[&str] = &[];

/// Byte-equal on the shader NIR path only; the old walks refuse them.
#[cfg(mali_snir)]
const SNIR_LOWERED: &[&str] = &["flat_sep_vec4_bs51", "loop_phi_array"];
#[cfg(not(mali_snir))]
const SNIR_LOWERED: &[&str] = &[];

macro_rules! refused_ref {
    ($($name:ident, $why:literal;)*) => {$(
        #[test]
        #[cfg_attr(not(mali_snir), ignore = $why)]
        fn $name() {
            mali_ref::assert_matches(concat!("deqp_posvary_", stringify!($name)));
        }
    )*};
}

refused_ref! {
    flat_sep_vec4_bs51, "refused as a gap; checked by contract";
    loop_phi_array, "refused as a gap; checked by contract";
}

/// A declared varying never written (shape `unwritten`) that the fragment
/// shader does not declare.
#[test]
fn unwritten_not_declared() {
    mali_ref::assert_matches("deqp_posvary_unwritten_not_declared");
}

/// A declared varying never written, declared and not read by the fragment
/// shader.
#[test]
fn unwritten_declared_unused() {
    mali_ref::assert_matches("deqp_posvary_unwritten_declared_unused");
}

/// A declared varying never written, the vertex half of a negative case.
#[test]
fn unwritten_negative_vs() {
    mali_ref::assert_matches("deqp_posvary_unwritten_negative_vs");
}

/// A declared varying never written, read by the fragment shader under a
/// uniform `if`: the program's fragment shader takes the undef and the
/// select folds to `vec4(1.0)`, Mesa's 7 words; the fragment shader alone,
/// refused for control flow, is compiled with its varying as an undef and
/// its refusal left to the link (mali/mod.rs `compile_linked_blocks`,
/// `MaliShader::undef_inputs`).
#[test]
fn unwritten_declared_dead_read() {
    mali_ref::assert_matches("deqp_posvary_unwritten_declared_dead_read");
}

/// The sources of `unwritten_declared_dead_read` with a vertex shader that
/// writes `var`. Mesa drew no reference for this edited pair.
fn dead_read_written() -> (String, String) {
    let r = mali_ref::Reference::load("deqp_posvary_unwritten_declared_dead_read");
    let vs = r.vs.replace("gl_Position = dEQP_Position;", "gl_Position = dEQP_Position;\n    var = dEQP_Position.x;");
    assert_ne!(vs, r.vs, "the reference's vertex shader changed");
    (vs, r.fs)
}

/// The same fragment shader beside a vertex shader that writes `var`: the
/// old walks' link has no undef to fold, so it refuses the program when it
/// builds the program's vertex shader (mali/mod.rs `program_reads`,
/// `MaliError::ControlFlowAtLink`).
#[cfg(not(mali_snir))]
#[test]
fn unwritten_dead_read_written_refused_at_link() {
    let (vs, fs) = dead_read_written();
    mali_ref::assert_gap_or_compiles(&vs, &fs, CONTROL_FLOW_AT_LINK);
}

/// The same pair compiles on the shader NIR path; its words are compared
/// with nothing.
#[cfg(mali_snir)]
#[test]
fn unwritten_dead_read_written_compiles() {
    let (vs, fs) = dead_read_written();
    mali_ref::compile_pair(&vs, &fs).unwrap_or_else(|e| panic!("the pair is refused: {e}"));
}

macro_rules! matched_ref {
    ($($(#[$doc:meta])* $name:ident;)*) => {$(
        $(#[$doc])*
        #[test]
        fn $name() {
            mali_ref::assert_matches(concat!("deqp_posvary_", stringify!($name)));
        }
    )*};
}

matched_ref! {
    /// A uniform copy beside an attribute vec4 (shape `flat_sep`).
    flat_sep_rnd13;
    /// `flat_sep`: uniform-only lanes beside attribute lanes.
    flat_sep_kau_bs26;
    /// `fract` of a highp local copy (`a_in0.wy`): `FROUND.f32.rtn` and
    /// `FADD.f32` per lane, narrowed where the mediump colour's fp16
    /// `FMA.v2f16` reads it (`FADD.f32 r0.h0, r0^, 0x0.neg`).
    fract_highp_vec2;
    /// The same of `a_in0.zxy`.
    fract_highp_vec3;
    /// `fract` of a mediump local copy at fp16: each lane narrowed alone,
    /// `FROUND.v2f16.rtn r2, r1.h00` per lane, their `MKVEC.v2i16`, then
    /// `FADD.v2f16 r1, r1^.h00, r2.neg.h00` per lane.
    fract_mediump_vec2;
    /// The same of `a_in0.zxy`: x and y one `V2F32_TO_V2F16` and one
    /// `FROUND.v2f16.rtn r3, r0`, z alone, the load `.v4`.
    fract_mediump_vec3;
    /// lowp: the words of mediump.
    fract_lowp_vec2;
    /// lowp: the words of mediump.
    fract_lowp_vec3;
    /// Texel rgb and a uniform alpha: the alpha is a convergent lane in
    /// the interpolated vec4's free word, stored as it is (no `FMA x, 0,
    /// x`), one `.v4` load.
    tex_uniform_w;
    /// The same through a sampler array.
    tex_uniform_w_array;
    /// `vec4(c, c, b, a - 5.0)`: the uniform `c` (its two lanes one value)
    /// moved after the interpolated `b` and `a - 5.0` (word 2, stored as it
    /// is), one `.v3` load, `IADD.v2u16 r1, r2^.h00, 0x0` its word.
    flat_lane_vec4_v86;
    /// `shaders.random.basic_expression.combined.30`: the uniform-only
    /// lanes moved out, the `.v3` load's `FADD.f32 r2.h0` of `a` before the
    /// `V2F32_TO_V2F16` of `d.xy`, as Mesa's `f2f16 %2.z`, `f2f16 %2.xy`.
    flat_lane_vec4_c30;
}

/// The contract of every `deqp_posvary_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_posvary_", &[MATCHED, SNIR_LOWERED].concat(), DIFFERS);
}
