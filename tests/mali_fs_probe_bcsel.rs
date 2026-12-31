// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A mediump fragment int select of computed arms (plan #494 item
//! fix-fs-probe-bcsel): dEQP-GLES2's fragment dynamic-loop probe
//! (`s_fragmentDynamicLoopsSupported` of VK-GL-CTS's gluContextInfo.cpp,
//! `int numIters = a < b ? int(3.0*b) : int(v_color.x);`), against the Mesa
//! 26.2.1 drm-shim reference `tools/mali/testdata/deqp_probe_bcsel`. When a
//! dynamic-loop case's own program fails, `ShaderLoopCase::init` asks this
//! probe and reports NotSupported ('Loop type is not supported') if it
//! fails too.
//!
//! The shader NIR path (feature `mali-shader-nir`, issue #11251) compiles
//! the probe to Mesa's words: both arms at 32 bits (`F16_TO_S32.rtz`,
//! `F32_TO_S32.rtz`), the fp16 compare's mask widened (`FCMP_OR.v2f16.lt.m1`,
//! `S16_TO_S32`) and one `CSEL.u32.eq`, then the kept loop with the pass
//! counter every back end adds (tests/mali_snir_loop_cap.rs). The old walks
//! refuse the select as Arithmetic at the Bcsel arm of
//! nir_fs/instr_int.rs, and stay so: a new shape is lowered on the shader
//! NIR path only (docs/notes/mali-shader-nir.md). Without the feature this
//! target only holds that the refusal is a gap, never a defect or a panic.
//! The `select_iteration_count` loops' twin of the select (`ub_true ?
//! one*ui_three : 0`, `IMUL.i32` then `CSEL.u32.eq`) is in
//! tests/mali_deqp_nir/mali_deqp_loops2.rs.
//!
//! The reference's vertex shader declares and writes `v_color` so that the
//! pair links. dEQP pairs the probe with its default vertex shader, which
//! does not declare it: Mesa's link fails there (`gl_nir_link_varyings`),
//! the shader NIR path gives the link error that names `v_color`
//! (tests/mali_link_missing_varying.rs) and the old walks refuse the
//! select, so the probe answers "not supported" as it does on Mesa, and a
//! dynamic-loop case is NotSupported only when its own program fails.
//! `deqp_pairing_does_not_link` holds that pair as refused.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_fs_probe_bcsel
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-old-walks
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The probe is Mesa's words but for the pass counter of its one kept loop.
#[cfg(mali_snir)]
#[test]
fn probe_is_mesa_with_the_loop_cap() {
    mali_ref::assert_capped("deqp_probe_bcsel", 1);
}

/// The old walks refuse the probe's select as a gap (or compile it).
#[cfg(not(mali_snir))]
#[test]
fn probe_is_a_gap_of_the_old_walks() {
    mali_ref::assert_gap_or_compiles_ref("deqp_probe_bcsel", "arithmetic other than");
}

/// dEQP's own pairing of the probe (`s_defaultVertexShader`, no `v_color`)
/// is refused, as Mesa's link refuses it: the link error that names the
/// varying, or the old walks' gap at the select, which comes before the link.
#[test]
fn deqp_pairing_does_not_link() {
    let vs = "attribute highp vec4 a_position;\nvoid main (void) {\n    gl_Position = a_position;\n}\n";
    let r = mali_ref::Reference::load("deqp_probe_bcsel");
    let text = if cfg!(mali_snir) {
        "fragment varying 'v_color' is not declared in the vertex shader"
    } else {
        "is not lowered yet"
    };
    mali_ref::assert_refused(vs, &r.fs, text);
}
