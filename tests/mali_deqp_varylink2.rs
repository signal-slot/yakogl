// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! `deqp_varylink2_*` references (`tools/mali/testdata/`): the dEQP-GLES2
//! shapes that still meet one of the varying layout refusals (`two varying
//! lanes of equal value`, `a varying lane computed from no attribute`, `a
//! gl_Position lane left unwritten`) first at cc89a1cf, after the lowering of
//! `docs/notes/mali-deqp-varylink.md`. Counts, Mesa's link per shape and the
//! proposed lowering are in `docs/notes/mali-deqp-varylink2.md`.
//!
//! `fract_vec2` is byte-equal (plan #387 item negzero-lower, step V1 = P2
//! of `docs/notes/mali-posvary-lowering.md`), and `swz_mixed`,
//! `mediump_vec4_yyw`, `mediump_vec3_bbg` and `mediump_vec4_aaag` (nir_fs.rs
//! `convert_inputs16`: equal lanes beside a distinct lane, the distinct
//! lanes paired by their place in the compacted slot), and `mat2`,
//! `mediump_vec4_abba`, `mediump_vec3_xyyx` and `float_to_mat4` (plan
//! #377's lower-equal-lanes: a mediump matrix varying's columns stored
//! whole, each converted where it is read; `docs/notes/mali-deqp-varylink.md`).
//! `prec_mixed`, `scalar_uniform`, `int_to_mat2`, `vec_uniform` and `loop_bcast` compile with other words than Mesa's
//! ([`DIFFERS`]; `loop_bcast`'s own test checks that it compiles with Mesa's
//! fragment program). Every other reference's test is `#[ignore]`d. `contract`
//! checks every `deqp_varylink2_*` reference on disk
//! (`mali_ref::assert_contract`): each of [`DIFFERS`] keeps compiling and
//! every other one compiles or is refused as a gap, never a back-end defect
//! or a panic; the lowering that reaches one
//! removes its ignore. Shape U (`a varying lane left unwritten`) and the
//! struct sampler lane are pinned by `tests/mali_deqp_varylink.rs`
//! (`deqp_varylink_unwritten`) and `varymerge_structsampler`, not here.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_varylink2
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references that compile with other words than Mesa's:
/// `prec_mixed`'s fragment sum `var.x + var.y + var.z + var.w` of the merged
/// `z` and `w` is two `FADD.v2f16` of `z` where Mesa makes one `FMA.v2f16
/// z, 2.0, x + y` (a rewrite of `(a + b) + b` no rule of ours makes);
/// `scalar_uniform`'s fragment shader compiles since plan #402's
/// lower-mixprec3, in 10 words where Mesa's are 9;
/// `int_to_mat2`'s fragment shader pairs the loaded lane with the
/// propagated 0.0 otherwise than Mesa (`U16_TO_U32` for column 0's `(x,
/// 0.0)`, `MKVEC.v2i16` for column 1's `(0.0, x)`).
/// `vec_uniform` links since plan #494 fix-halfswap-c1: its fragment
/// program is Mesa's, its vertex shader's varying program loads and stores
/// in another order than Mesa's.
/// `loop_bcast` compiles since plan #494 fix-varydup-loopphi: its vertex
/// shader's kept loop is fp32 with the loop cap, Mesa's fp16.
const DIFFERS: &[&str] = &["prec_mixed", "scalar_uniform", "int_to_mat2", "vec_uniform", "loop_bcast"];

/// `out0 = in0.grg`: Mesa merges lane 2 into lane 0 at the link and stores
/// two lanes (`VAR0.xy`); the fragment shader converts lanes 0 and 1 as a
/// pair and reads lane 2 as lane 0.
#[test]
fn swz_mixed() {
    mali_ref::assert_matches("deqp_varylink2_swz_mixed");
}

/// `out0 = in0.yyw`: Mesa merges lane 1 into lane 0 and compacts the slot,
/// storing y and w as `VAR0.xy`; the fragment shader converts lanes 0 and 2
/// as one pair (`V2F32_TO_V2F16`) and reads lane 1 as lane 0.
#[test]
fn mediump_vec4_yyw() {
    mali_ref::assert_matches("deqp_varylink2_mediump_vec4_yyw");
}

/// `out0 = in0.bbg`: lane 1 merged into lane 0, b and g stored as
/// `VAR0.xy`, lanes 0 and 2 converted as one pair.
#[test]
fn mediump_vec3_bbg() {
    mali_ref::assert_matches("deqp_varylink2_mediump_vec3_bbg");
}

/// `out0 = in0.aaag`: lanes 1 and 2 merged into lane 0, a and g stored as
/// `VAR0.xy`, lanes 0 and 3 converted as one pair.
#[test]
fn mediump_vec4_aaag() {
    mali_ref::assert_matches("deqp_varylink2_mediump_vec4_aaag");
}

/// `var = vec4(in0, 2.0*in0, -in0, -in0)`: Mesa merges `w` into `z` and
/// stores three lanes (`VAR0.xyz`).
#[test]
#[ignore = "compiles with other words than Mesa's: two FADD.v2f16 of the merged lane where Mesa makes FMA.v2f16 z, 2.0, x + y"]
fn prec_mixed() {
    mali_ref::assert_matches("deqp_varylink2_prec_mixed");
}

/// `out0 = mat2(in0)`: the matrix is one packed vec4; Mesa merges nothing
/// and stores all four lanes, the two 0.0 included; the fragment shader
/// converts each column right before its first reader.
#[test]
fn mat2() {
    mali_ref::assert_matches("deqp_varylink2_mat2");
}

/// `out0 = in0.abba`: lanes 0 and 3, and 1 and 2, equal. Mesa stores two
/// lanes (`VAR0.xy`); the fragment shader converts them as one pair and
/// reads lanes 2 and 3 from it.
#[test]
fn mediump_vec4_abba() {
    mali_ref::assert_matches("deqp_varylink2_mediump_vec4_abba");
}

/// `out0 = in0.xyyx` of a vec3 attribute: as `abba`, two lanes stored.
#[test]
fn mediump_vec3_xyyx() {
    mali_ref::assert_matches("deqp_varylink2_mediump_vec3_xyyx");
}

/// `out0 = mat4(in0)`: as `mat2`, sixteen lanes stored over four slots,
/// the diagonal four times and the twelve 0.0 too.
#[test]
fn float_to_mat4() {
    mali_ref::assert_matches("deqp_varylink2_float_to_mat4");
}

/// `out0 = mat2(int(a_in0))`: the `i2f` is one scalar, so Mesa's link
/// merges the diagonal and propagates the two 0.0: one lane stored
/// (`VAR0.x`), one `.f32` load. Compiles; the vertex program is Mesa's, the
/// fragment shader's fp16 pairs of the loaded lane with the propagated
/// 0.0 are not ([`DIFFERS`]).
#[test]
#[ignore = "compiles with other words than Mesa's: fp16 pairs of a lane and a propagated 0.0"]
fn int_to_mat2() {
    mali_ref::assert_matches("deqp_varylink2_int_to_mat2");
}

/// `v_color = vec3(res)` of a run-time loop's sum: Mesa stores the one
/// converted value three times (`VAR0.xyz`), and so does the vertex shader
/// here since plan #494's fix-varydup-loopphi (nir/walk.rs: a mediump value
/// a kept loop carries is keyed by its component). The fragment program is
/// Mesa's. The vertex programs are not ([`DIFFERS`]): the loop carries the
/// sum at fp32 where Mesa's is fp16 (`FMA.v2f16`, `MUX.v2i16`,
/// `FADD.v2f16`, then `F16_TO_F32`), and has the kept-loop cap's words.
#[test]
fn loop_bcast() {
    let r = mali_ref::Reference::load("deqp_varylink2_loop_bcast");
    let p = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("loop_bcast: the pair is refused: {e}"));
    let d = mali_ref::differences(&r, &p);
    assert!(
        d.iter().all(|l| l.starts_with("vs.")),
        "loop_bcast: the fragment program is not Mesa's:\n{}",
        d.join("\n")
    );
}

/// `v_color = vec4(i + h, g, f, b)` with `g` a uniform: Mesa stores `g` as a
/// plain interpolated lane of the one smooth vec4, at word 3 (nir.rs
/// `fill`). The program's fragment shader reads the load's lanes as `(x,
/// w, y, z)`: Mesa's two `MKVEC.v2i16` of the halves of the conversions
/// (nir_fs/halfswap.rs). Its vertex shader's varying program loads `i`
/// before the first store's address where Mesa loads it after ([`DIFFERS`]).
#[test]
#[ignore = "compiles with other words than Mesa's: the vertex varying program's order"]
fn vec_uniform() {
    mali_ref::assert_matches("deqp_varylink2_vec_uniform");
}

/// `a = 3.0 * n` beside interpolated varyings: the fragment shader reads
/// only `a`, which Mesa keeps as one flat lane (`ffma(x, 0.0, x)`). Both
/// stages compile since plan #402's lower-mixprec3, the fragment shader
/// in other words than Mesa's ([`DIFFERS`]).
#[test]
#[ignore = "compiles with other words than Mesa's"]
fn scalar_uniform() {
    mali_ref::assert_matches("deqp_varylink2_scalar_uniform");
}

/// `v_color = vec4(res, 0.0, 0.0, 1.0)` with `res` a loop over constants:
/// Mesa stores all four lanes, smooth.
#[test]
#[ignore = "refused as a gap; checked by contract"]
fn loop_uniform() {
    mali_ref::assert_matches("deqp_varylink2_loop_uniform");
}

/// `color.yz = fract(in0); color * 0.80 + 0.10`: `fract` of the highp copy
/// at fp32, narrowed where the mediump colour's `FMA.v2f16` reads it, and
/// the four lanes stored.
#[test]
fn fract_vec2() {
    mali_ref::assert_matches("deqp_varylink2_fract_vec2");
}

/// The contract of every `deqp_varylink2_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_varylink2_", &[], DIFFERS);
}
