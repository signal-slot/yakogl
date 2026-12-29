// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! dEQP-GLES2.functional.shaders.indexing.tmp_array.vec2_static_write_dynamic_loop_read_vertex
//! on the Mali (plan #543, item after-regress): Pass on the NanoPC-T6 at
//! 78864907, Fail (wrong colour, no refusal) at 9eaa091b.
//!
//! ```glsl
//! mediump vec2 arr[4];
//! arr[0] = vec2(coords); arr[1] = vec2(coords) * 0.5; ..
//! mediump vec2 res = vec2(0.0);
//! for (int i = 0; i < ui_four; i++) res += arr[i];
//! ```
//!
//! 67a30197 ("equal varying lanes of one value over a loop phi are stored
//! apart (VaryingDuplicate VD3)") narrows, before a kept vertex loop, a
//! mediump vec2 local that is the product of an attribute's pair and
//! constants to fp16 (nir/kept.rs), and a loop body that reads a local
//! holding fp16 lanes makes the sum's phi 16 bits. It took each element of
//! `arr` as such a local: `arr[1..3]` became fp16, `arr[0]` (the attribute
//! itself) stayed 32 bits, the run-time read selects among all four at 32
//! bits, and the sum `FADD.f32` went back into the 16-bit phi, whose next
//! pass read the fp32 bits' low half as an fp16 (`F16_TO_F32 r5, r5^.h0`
//! after `FADD.f32 r5, r5^, r10^`).
//!
//! The fix: an array's element (or a matrix's column) is not taken by
//! that narrowing (its reference, deqp_varylink2_loop_bcast of
//! tests/mali_deqp_varylink2.rs, is a vec2 local), so the loop is the
//! 32-bit one of 78864907 again; and a 16-bit scalar phi whose latch value
//! is a 32-bit lane is refused (nir/kept_end.rs), as a pair's phi already
//! was, instead of being built.
//!
//! The reference (`tools/mali/deqp_ref.sh --instrument shim`, the program
//! as the host dEQP run compiled it) is not byte-equal: Mesa unrolls the
//! loop (four iterations at most, `arr` has four elements) and sums at
//! fp16 with `MUX.v2i16`; that is a new shape, for the shader NIR path.
//! Its position program and fragment shader are byte-equal.
//!
//! With `mali-shader-nir` the shader NIR path takes the pair and gives
//! Mesa's words in every region, the varying program's fp16 sum included
//! (`V2F32_TO_V2F16`, `FMA.v2f16`, `MUX.v2i16`, `F16_TO_F32`, as in
//! expect.json): the 32-bit loop is a property of the old walks only, so
//! `compiles_with_a_32_bit_loop` holds without the feature and
//! `matches_mesa_with_the_shader_nir_path` with it.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_regress_tmparr
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_deqp_regress_tmparr
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-old-walks
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

#[cfg(not(mali_snir))]
use yakogl::shaderc::online::mali::isa;

const NAME: &str = "deqp_regress_tmparr";

/// The old walks keep the loop at 32 bits (Mesa's words are fp16 here).
#[cfg(not(mali_snir))]
#[test]
fn compiles_with_a_32_bit_loop() {
    let r = mali_ref::Reference::load(NAME);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{NAME}: refused: {e}"));
    let (offset, _, _) = pair.vs.secondary.expect("a varying program");
    let varying = &pair.vs.code[offset as usize / 8..];
    let f16: Vec<String> = varying
        .iter()
        .filter_map(|&w| {
            let mut s = String::new();
            isa::describe_word(w, &mut s).ok()?;
            s.to_ascii_lowercase().contains("f16").then_some(s)
        })
        .collect();
    assert!(f16.is_empty(), "{NAME}: the varying program has 16-bit operations:\n{}", f16.join("\n"));
}

/// The shader NIR path gives Mesa's words in every region, the varying
/// program's fp16 sum included.
#[cfg(mali_snir)]
#[test]
fn matches_mesa_with_the_shader_nir_path() {
    mali_ref::assert_matches(NAME);
}

#[test]
fn position_and_fragment_are_byte_equal() {
    let r = mali_ref::Reference::load(NAME);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{NAME}: refused: {e}"));
    let d = mali_ref::differences(&r, &pair);
    let other: Vec<&String> = d.iter().filter(|d| !d.starts_with("vs.varying") && !d.contains("FAU words")).collect();
    assert!(other.is_empty(), "{NAME}: differs from its reference:\n{other:?}");
    if d.is_empty() {
        println!("{NAME}: now byte-equal");
    }
}
