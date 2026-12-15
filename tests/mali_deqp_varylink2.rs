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
//! `loop_bcast` is Mesa's words with the kept-loop cap's ([`CAPPED`]; VD3
//! of `docs/notes/mali-varydup-lowering.md`).
//! `prec_mixed`, `scalar_uniform` and `int_to_mat2` compile with other words than Mesa's
//! ([`DIFFERS`]). Every other reference's test is `#[ignore]`d. `contract`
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
const DIFFERS: &[&str] = &["prec_mixed", "scalar_uniform", "int_to_mat2"];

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
/// converted value three times (`VAR0.xyz`): the phi's lanes are keyed by
/// their component (VD3 of `docs/notes/mali-varydup-lowering.md`), and the
/// loop is Mesa's fp16 one (`tmp = coords.xy * vec2(1.0, 0.5)` one
/// `FMA.v2f16` of the narrowed pair and the word 0x38003C00, `res` an fp16
/// phi). Mesa keeps the loop, so the program carries the pass counter
/// (the kept-loop cap, a DELIBERATE deviation from Mesa): compared with
/// [`LOOP_BCAST`]'s edits on `vs.varying`, every other word byte for byte.
#[test]
fn loop_bcast() {
    let d = capped_outcome("deqp_varylink2_loop_bcast").unwrap_or_else(|e| panic!("loop_bcast: refused: {e}"));
    assert!(d.is_empty(), "loop_bcast: differs from Mesa's words with the cap's:\n{}", d.join("\n"));
}

/// One change the kept-loop cap makes to a Mesa 26.2.1 program, as
/// `src/shaderc/online/mali/tests.rs` `CapEdit` (and
/// `tests/mali_deqp_loopundef.rs`'s): positions are of the result, the
/// edits applied in order.
#[derive(Clone, Copy, Debug)]
enum CapEdit {
    /// A word of the cap inserted here: the pre-header's `IADD_IMM.i32
    /// .reconverge rc, 0x0, #0x1000`, the header's `IADD_IMM.i32 rc, rc^,
    /// #0xFFFFFFFF` and `ICMP_OR.s32.lt.m1 rs, rc, 0x0, 0x0`.
    Add(usize, u64),
    /// The reference's word here, rewritten: the counter's start taking
    /// the pre-header's `.reconverge`, the head test's third source `rs^`,
    /// a register the counter moved, a branch offset over the cap's words.
    Fix(usize, u64),
}

/// The words of the cap ([`CapEdit::Add`]), whatever their registers.
fn cap_word(w: u64) -> bool {
    let start = w & 0xffff_00ff_ffff_ffff == 0x5110_0000_0010_00c0;
    let step = w & 0xffff_00ff_ffff_ff00 == 0x0110_00ff_ffff_ff00;
    let stop = w & 0xffff_00ff_ffff_ff00 == 0x00f8_0004_80c0_c000;
    start || step || stop
}

/// `loop_bcast`'s `vs.varying` with the cap: its three words follow the
/// pre-header's start of `i` and move the registers of the head test and
/// the body's select up by one.
const LOOP_BCAST: &[CapEdit] = &[
    CapEdit::Fix(4, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
    CapEdit::Add(5, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
    CapEdit::Add(6, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
    CapEdit::Add(7, 0x00f8c40480c0c003), // ICMP_OR.s32.lt.m1 r4, r3, 0x0, 0x0
    CapEdit::Fix(8, 0x00f8c40280448b02), // ICMP_OR.s32.ge.m1 r4, r2, u5.w1, r4^ (Mesa: ICMP_OR.s32.ge.m1 r3, r2, u5.w1, 0x0)
    CapEdit::Fix(9, 0x501fc02000000544), // BRANCHZ.reconverge r4^.h0, offset:5 (Mesa: BRANCHZ.reconverge r3^.h0, offset:5)
    CapEdit::Fix(10, 0x00f8c4049cc0c402), // ICMP_OR.s32.lt.m1 r4, r2, 0x1000000.b3, 0x0 (Mesa: ICMP_OR.s32.lt.m1 r3, r2, 0x1000000.b3, 0x0)
    CapEdit::Fix(11, 0x00b9c40130440000), // MUX.v2i16 r4, r0.h11, r0.h00, r4^.h00 (Mesa: MUX.v2i16 r3, r0.h11, r0.h00, r3^.h00)
    CapEdit::Fix(12, 0x00a5c10000004441), // FADD.v2f16 r1, r1^.h00, r4^.h00 (Mesa: FADD.v2f16 r1, r1^.h00, r3^.h00)
    CapEdit::Fix(14, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
];

/// The references (full names) that keep a loop, each with the cap's
/// edits on its `vs.varying` words.
const CAPPED: &[(&str, &[CapEdit])] = &[("deqp_varylink2_loop_bcast", LOOP_BCAST)];

/// The words of `json`'s `vs.varying` region with `edits` applied, written
/// back into a copy of `json`.
fn capped_json(json: &str, edits: &[CapEdit]) -> String {
    let region = json.find("\"vs.varying\"").expect("a vs.varying region");
    let open = region + json[region..].find("\"words\": [").expect("its words") + "\"words\": [".len();
    let close = open + json[open..].find(']').expect("the end of its words");
    let mut words: Vec<u64> =
        json[open..close].split(',').filter_map(|x| u64::from_str_radix(x.trim().trim_matches('"'), 16).ok()).collect();
    for &e in edits {
        match e {
            CapEdit::Add(at, w) => {
                assert!(cap_word(w), "{e:?}: {w:016x} is not a word of the loop cap");
                words.insert(at, w);
            }
            CapEdit::Fix(at, w) => {
                assert_ne!(words[at], w, "{e:?}: the reference already has the word");
                words[at] = w;
            }
        }
    }
    let list: Vec<String> = words.iter().map(|w| format!("\n    \"{w:016x}\"")).collect();
    format!("{}{}\n   {}", &json[..open], list.join(","), &json[close..])
}

/// [`mali_ref::outcome`], against Mesa's words with the cap's edits for a
/// reference of [`CAPPED`].
fn capped_outcome(name: &str) -> mali_ref::Outcome {
    let r = mali_ref::Reference::load(name);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs)?;
    let r = match CAPPED.iter().find(|(n, _)| *n == name) {
        Some((_, edits)) => mali_ref::Reference { json: capped_json(&r.json, edits), ..r },
        None => r,
    };
    Ok(mali_ref::differences(&r, &pair))
}

/// `v_color = vec4(i + h, g, f, b)` with `g` a uniform: Mesa stores `g` as a
/// plain interpolated lane of the one smooth vec4, at word 3 (nir.rs
/// `fill`). The vertex shader compiles; the program's fragment shader reads
/// the load's lanes as `(x, w, y, z)`, a colour form not lowered.
#[test]
#[ignore = "refused as a gap; checked by contract"]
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

/// The contract of every `deqp_varylink2_*` reference
/// (`mali_ref::assert_contract_with`): each of [`CAPPED`] byte-equal to
/// Mesa's words with the cap's edits.
#[test]
fn contract() {
    let capped: Vec<&str> = CAPPED.iter().map(|(n, _)| *n).collect();
    mali_ref::assert_contract_with("deqp_varylink2_", &capped, DIFFERS, capped_outcome);
}
