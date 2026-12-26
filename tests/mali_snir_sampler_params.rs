// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Samplers as parameters of functions and in arrays of structures on the
//! Mali's shader NIR path (feature `mali-shader-nir`, issue #31625,
//! docs/notes/mali-shader-nir.md).
//!
//! `dEQP-GLES2.functional.shaders.struct.uniform.sampler_in_function_arg_*`
//! and `sampler_in_array_function_arg_*` stopped at "a sampler parameter".
//! glsl_to_nir passes such a parameter as the dereference of the argument
//! (glsl_to_nir.cpp:1829-1832), no variable of the callee, and the front
//! end here names the uniform at each look-up, so the parameter has nothing
//! to store (from_ir/user_calls.rs).
//!
//! `uniform_api.random.3`, `.23` and `.79` (tests/mali_snir_uapi_random.rs,
//! now stopped on arch 10 by the back end's instruction table alone) hold
//! samplers in nested arrays. Mesa keeps the structure one variable
//! through the link: `update_array_sizes` shortens an array of structures
//! to its last element read, `get_next_index` (gl_nir_link_uniforms.c:
//! 797-829) reserves an index for every element of every array around a
//! member at the member's first meeting, and gl_nir_lower_samplers_as_deref
//! splits the read member out, whose element's index is linear with the
//! innermost array fastest (nir_lower_samplers.c:44-85). lower_samplers.rs
//! `opaque_indices` and link_uniforms.rs `update_array_sizes` do the same
//! with a structure array kept as a variable beside its split samplers.
//!
//! The references are Mesa 26.2.1's words on the G610 drm-shim, drawn with
//! `tools/mali/deqp_ref.sh <vert> <frag> <prefix> --instrument shim --zero-uniforms`:
//! the four dEQP programs and small shapes of the same rules (each
//! `.license` says which). The arch-7 compile of the same programs is held
//! to Mesa's G31 bytes in src/shaderc/online/mali/snir/
//! product_bifrost_tests.rs (tools/mali/testdata/v7/samplers/).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_sampler_params
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// Each reference and whether it is taken: arch 10's record
/// refuses an array's element no look-up reads below one that is read
/// (snir/product.rs `Samplers::of`).
const PROGRAMS: &[(&str, bool)] = &[
    ("deqp_snir_sampar_sin_vert", true),
    ("deqp_snir_sampar_sin_frag", true),
    ("deqp_snir_sampar_sinarr_vert", true),
    ("deqp_snir_sampar_sinarr_frag", true),
    ("deqp_snir_sampar_plain", true),
    ("deqp_snir_sampar_arrelem", false),
    ("deqp_snir_sampar_structval", true),
    ("deqp_snir_sampar_arrval", true),
    ("deqp_snir_sampar_arrsam", true),
    ("deqp_snir_sampar_nested", true),
    ("deqp_snir_sampar_nestedtrim", true),
    ("deqp_snir_sampar_unusedval", true),
    ("deqp_snir_sampar_cross", true),
    ("deqp_snir_sampar_after", true),
];

/// The refusal of the program [`PROGRAMS`] marks.
const UNREAD_ELEMENT: &str = "a descriptor index no look-up reads below one that is read";

/// The path's program of `vs` and `fs`, or its refusal's text.
fn program(vs: &str, fs: &str) -> Result<mali_ref::Pair, String> {
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 64 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    let src = product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None };
    let p = match product::compile_program(src, &a) {
        Ok(p) => p,
        Err(PassError::Refused { pass, shape }) => return Err(format!("{pass}: {shape}")),
        Err(PassError::Mali(e)) => return Err(format!("{e:?}")),
    };
    let stage = |c: &yakogl::shaderc::online::mali::StageCode<'_>| mali_ref::Stage {
        code: c.code.to_vec(),
        work_reg_count: c.info.work_reg_count,
        preload: c.info.preload,
        secondary: c.info.secondary.map(|s| (s.offset, s.preload, s.work_reg_count)),
        no_psiz: c.info.no_psiz_offset,
        fau: c.info.fau.to_vec(),
        uniforms: Vec::new(),
    };
    Ok(mali_ref::Pair { vs: stage(&p.vs), fs: stage(&p.fs) })
}

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

/// The differences but the FAU words: the references hold every uniform 0
/// (`--zero-uniforms`).
fn words(r: &mali_ref::Reference, pair: &mali_ref::Pair) -> Vec<String> {
    mali_ref::differences(r, pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect()
}

#[test]
fn each_program_is_mesa_s_words_on_the_path() {
    let _one = serial();
    let mut bad = Vec::new();
    for &(name, taken) in PROGRAMS {
        let r = mali_ref::Reference::load(name);
        match program(&r.vs, &r.fs).map(|p| words(&r, &p)) {
            Ok(d) if d.is_empty() && taken => {}
            Ok(d) if d.is_empty() => bad.push(format!("{name}: the path takes it now")),
            Ok(d) => bad.push(format!("{name}: the path differs:\n  {}", d.join("\n  "))),
            Err(e) if !taken && e.contains(UNREAD_ELEMENT) => {}
            Err(e) => bad.push(format!("{name}: the path refuses: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn each_program_is_mesa_s_words_in_the_product() {
    let _one = serial();
    let mut bad = Vec::new();
    for &(name, taken) in PROGRAMS {
        let r = mali_ref::Reference::load(name);
        match mali_ref::compile_pair(&r.vs, &r.fs).map(|p| words(&r, &p)) {
            Ok(d) if d.is_empty() && taken => {}
            Ok(d) if d.is_empty() => bad.push(format!("{name}: the product takes it now")),
            Ok(d) => bad.push(format!("{name}: the product differs:\n  {}", d.join("\n  "))),
            Err(e) if !taken && e.to_string().contains(UNREAD_ELEMENT) => {}
            Err(e) => bad.push(format!("{name}: the product refuses: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
