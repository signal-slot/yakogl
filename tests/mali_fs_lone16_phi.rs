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
//! [`COMPILES`] compile now, their first words (the narrowing included) are
//! Mesa's. They are not CapEdit-equal yet: the pair's `MUX` stands before the
//! lone lane's mask in ours and after it in Mesa's, and the latch copy of the
//! pair's high half is `MOV.i32` where Mesa has `U16_TO_U32 .h1` (see the
//! handoff of item fix-fs-lone16-phi). `limits_vec3_dynamic` (a select on a
//! uniform index) and `undef_vec3_dldl_fs` (two kept loops in sequence) are
//! other causes and stay refused.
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
const COMPILES: &[(&str, usize)] = &[("deqp_loops_limits_vec3_direct", 5), ("deqp_loops_limits_vec3_component", 5)];

#[test]
fn compiles_with_the_narrowing() {
    for &(name, same) in COMPILES {
        let r = mali_ref::Reference::load(name);
        let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: refused: {e}"));
        let d = mali_ref::differences(&r, &pair);
        let text = d.join("\n");
        let first = text.lines().find(|l| l.starts_with("*[")).expect("a difference past the leading words");
        let at: usize = first[2..first.find(']').unwrap()].trim().parse().unwrap();
        assert!(at >= same, "{name}: differs at word {at}, before the narrowing's {same}:\n{}", d.join("\n"));
    }
}
