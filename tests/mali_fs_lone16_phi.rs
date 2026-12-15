// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A lone fp16 lane carried through a kept fragment loop whose entry value is
//! a 32-bit varying lane (`shaders.indexing.vector_subscript.vec3_*
//! dynamic_loop_subscript_write_*`: `mediump vec3 coords = vec3(v_coords)`,
//! `tmp[i] = coords.x; coords = coords.yzx * 0.5`). Mesa narrows the lane
//! before the loop (`FADD.f32 r1.h0, r2^, 0x0.neg`, word 2 of
//! `deqp_loops_limits_vec3_direct`); the walk does the same
//! (nir_fs/walk_loop.rs, the lone-phi arm), where it refused as
//! `LoopMediump`.
//!
//! [`COMPILES`] compile now: their first words (the narrowing included) are
//! Mesa's, and the lone lane's latch value, the high half of the pair's
//! `FMA.v2f16`, is `U16_TO_U32 r1, rN^.h1` as Mesa's (the walk took the
//! whole register, `MOV.i32`, which carries the pair's low half: a wrong
//! value). They are NOT CapEdit-equal yet (the contract of item
//! fix-fs-lone16-phi is not met): the pre-RA schedule of the loop body
//! differs from Mesa's, whose body keeps the order of its NIR (the pair's
//! `MUX.v2i16` after the lone lane's, the step `IADD` last), where ours
//! reorders it for a lower peak; see the handoff. `limits_vec3_dynamic` (a
//! select on a uniform index) is another cause and stays refused.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_fs_lone16_phi
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references that compile since the narrowing, with the number of their
/// leading words that are Mesa's (through the narrowing and the zero pairs).
const COMPILES: &[(&str, usize)] = &[
    ("deqp_loops_limits_vec3_direct", 5),
    ("deqp_loops_limits_vec3_component", 5),
    ("deqp_loops_undef_vec3_dldl_fs", 3),
];

#[test]
fn compiles_with_the_narrowing() {
    for &(name, same) in COMPILES {
        let r = mali_ref::Reference::load(name);
        let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: refused: {e}"));
        let d = mali_ref::differences(&r, &pair);
        let text = d.join("\n");
        let first = text.lines().find(|l| l.starts_with("*[")).expect("a difference past the leading words");
        let at: usize = first[2..first.find(']').unwrap()].trim().parse().unwrap();
        assert!(at >= same, "{name}: differs at word {at}, before the narrowing's {same}:\n{text}");
        /* the latch copy of the high half is Mesa's `U16_TO_U32 .h1` */
        let ours = |l: &&str| l.contains("ours") && l.contains("U16_TO_U32") && l.contains(".h1");
        assert!(text.lines().any(|l| ours(&l)), "{name}: no `U16_TO_U32 .h1` of the lone lane's latch value:\n{text}");
    }
}
