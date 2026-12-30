// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A mediump fragment product or sum with a non-const int's float among its
//! leaves is computed at fp32, as Mesa 26.2.1 does (plan #494 item
//! fix-dg-global, after design-dg-global).
//!
//! GLSL's lower_precision cannot lower an int (`can_lower_type`,
//! lower_precision.cpp:153-182: the int16 cap is off), assigning a
//! non-constant int's float makes the constructor's temporary highp
//! (`visit_leave(ir_assignment)`, :585-608), and a child that cannot be
//! lowered makes its parent so (`pop_stack_entry`, :224-283). So `vec4(f,
//! e, float(dg), c) * b + a` of an `int dg = -2` is four fp32 lanes in lane
//! order (`FADD.f32` of `-b.x - 0.5`, the `fmul(-1)` an fneg, then
//! `FMA.f32`s), each narrowed (`FADD.f32 rN.h0, rN^, 0x0.neg`) before the
//! halves are packed (`MKVEC.v2i16`), and the vertex shader stores `k.y`
//! alone. With a `const int` the front end folds the constructor's
//! constants and the tree stays mediump (tests/mali_link_cond_frag2.rs).
//! The walk's arm is nir_fs/int_high.rs.
//!
//! The references:
//! - `deqp_dg_global_cond2`: dEQP-GLES2.functional.shaders.random.
//!   conditionals.fragment.2 with `int dg = -2;` added and read by the last
//!   store in place of `d` (design-dg-global's reproduction).
//! - `deqp_varyload_cond36` (already in the tree, ignored as differing in
//!   tests/mali_deqp_e/mali_deqp_varyload.rs): shaders.random.conditionals.fragment.36
//!   (`vec4(-0.75, int(e), -0.75, float(d)) * vec4(c, b, 0, a)` of `int c`,
//!   `int e`): a product by a zero is +0.0 (`fmul(nsz)`), not -0.0.
//! - `deqp_varyres_rnd_swz36` (likewise, tests/mali_deqp_e/mali_deqp_varyres.rs):
//!   shaders.random.swizzle.fragment.36, the same last store after six
//!   others.
//! - `deqp_fsopform_mb_inter_45` (refused as FsOperandForm before,
//!   tests/mali_deqp_nir/mali_deqp_fsopform.rs): fragment_ops.interaction.basic_shader.45,
//!   `gl_FragColor * vec4(d, c, b, a)` of `int c`, `int d`.
//! - `deqp_dg_global_scf11`: shaders.random.scalar_conversion.fragment.11
//!   (`vec4(-2.0, f, e, d) * c + gl_FragColor`, read again by the mediump
//!   `b * gl_FragColor * a`) and `deqp_dg_global_swz8`: shaders.random.
//!   swizzle.fragment.8 (`d - gl_FragColor - vec4(c, b, -6.5, a).tpqs`, an
//!   fp16 operand Mesa widens, some lanes folded back to fp16): forms the
//!   arm does not take yet, which compile as before (ignored below).
//!
//! The new dEQP programs are verbatim from the program set of
//! `tools/cts/deqp-es2-programs.sh`; each new reference was drawn with
//! `tools/mali/deqp_ref.sh --instrument shim` (Mesa 26.2.1's G610
//! drm-shim, `--uniform-values`). Each pair goes through `mali_ref::route`
//! (glCompileShader of each stage, `compile_vs_linked`, `link`) and every
//! region is compared with the reference.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_dg_global
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The pair `name` links, and its vertex shader, varying program and
/// fragment shader are Mesa's words, FAU words and facts.
fn byte_equal(name: &str) {
    let r = mali_ref::Reference::load(name);
    let route = mali_ref::route(&r.vs, &r.fs);
    let pair = match &route.program {
        Ok(p) => p,
        Err(e) => panic!("{name}: refused at {:?}: {}", e.step, e.log),
    };
    let d = mali_ref::differences(&r, pair);
    assert!(d.is_empty(), "{name}: differs from Mesa:\n{}", d.join("\n"));
}

/// conditionals.fragment.2's last store with a non-const global int: the
/// four lanes are fp32, and the vertex shader stores `k.y` alone.
#[test]
fn cond2_global_int_is_fp32() {
    byte_equal("deqp_dg_global_cond2");
}

/// conditionals.fragment.36: the zero products are +0.0 constant lanes
/// beside the one fp32 lane.
#[test]
fn conditionals_fragment_36() {
    byte_equal("deqp_varyload_cond36");
}

/// swizzle.fragment.36: the same store after six the last replaces.
#[test]
fn swizzle_fragment_36() {
    byte_equal("deqp_varyres_rnd_swz36");
}

/// fragment_ops.interaction.basic_shader.45: the colour's own local times
/// a constructor of two int globals' floats and two varying lanes.
#[test]
fn basic_shader_45() {
    byte_equal("deqp_fsopform_mb_inter_45");
}

/// scalar_conversion.fragment.11: the fp32 lane read again by a mediump
/// product. Not taken by the arm yet (int_high.rs `to_colour`).
#[test]
#[ignore = "a mediump reader of the fp32 result: not lowered yet (fix-dg-global hand-off)"]
fn scalar_conversion_fragment_11() {
    byte_equal("deqp_dg_global_scf11");
}

/// swizzle.fragment.8: an fp16 operand of the highp sum. Not taken by the
/// arm yet (int_high.rs's operand rule).
#[test]
#[ignore = "an fp16 operand of the highp tree: not lowered yet (fix-dg-global hand-off)"]
fn swizzle_fragment_8() {
    byte_equal("deqp_dg_global_swz8");
}

/// The two forms left compile as before (the fp16 walk's words, which the
/// board passes), not refused.
#[test]
fn forms_left_still_compile() {
    for name in ["deqp_dg_global_scf11", "deqp_dg_global_swz8"] {
        let r = mali_ref::Reference::load(name);
        if let Err(e) = &mali_ref::route(&r.vs, &r.fs).program {
            panic!("{name}: refused at {:?}: {}", e.step, e.log);
        }
    }
}
