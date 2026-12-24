// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A code motion through a uniform array or structure element on the
//! Mali's shader NIR path (feature `mali-shader-nir`, issue #11251,
//! docs/notes/mali-shader-nir.md; plan #494's gles2-triage O5,
//! C-OPTVAR-UELEM, issue #27010).
//!
//! `nir_opt_varyings`' backward code motion moves a fragment expression
//! of a varying and uniforms into the vertex shader. Before this test the
//! port refused it as soon as the expression read a structure's member or
//! an array's element ("a code motion through a uniform array or
//! structure element", nir/opt_varyings.rs `update_movable_flags`). It
//! now does what Mesa does (nir_opt_varyings.c): a member takes its
//! structure's flags and an element its array's and index's
//! (`update_movable_flags`, :3927-3998), the moved expression's input
//! loads include an element's index (`gather_used_input_loads`,
//! :4059-4079), and the clone in the vertex shader rebuilds the chain
//! from the variable (`clone_ssa_impl`, :2748-2787). A structure type is a
//! shader's own here, named by the uniform's path: the vertex shader's
//! structure of that name when it has the same fields, else a copy
//! (`import_type`).
//!
//! The programs are the dEQP-GLES2 harvest's (tools/cts/deps.toml
//! `DEQP_ES2_PROGRAMS`, VK-GL-CTS 93bca01) verbatim, each case named in
//! its `.license`; Mesa 26.2.1's words were drawn with
//! `tools/mali/deqp_ref.sh <vert> <frag> tools/mali/testdata/deqp_snir_optvu_<name> --instrument shim`
//! (`--zero-uniforms` for rnd37, whose structure holds samplers).
//! The references were drawn with gl_ref.py's member values
//! (`--uniform-values`), so they are compared with them
//! (`mali_ref::differences_members`, `members_set`).
//! [`LOWERED`] are Mesa's words on the path and in the product.
//! [`PATH_ONLY`] is Mesa's words on the path, and the product still
//! declines it with the old walks' refusal (gles2-triage O15,
//! C-PRODUCT-ROUTE, item product-route-find); empty since the path's
//! runs have the product's whole scratch (plan #435, item route-gap).
//! [`LATER`] pass the code motion now and stop at a later site, another
//! item's (gles2-triage O13 uniform kinds); their references are here for
//! the test that lowers them. A program of [`LATER`] that compiles is
//! compared with its reference, so the item that lifts its stop keeps
//! this test green when the words are Mesa's.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_optvar_uelem
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The refusal this test lifted.
const UELEM: &str = "a code motion through a uniform array or structure element";

/// Mesa's words on the path and in the product (`deqp_snir_optvu_<name>`):
/// `usp_<a>_<b>` is `shaders.linkage.uniform_struct_partial_<a>_<b>`,
/// `rnd<n>` `uniform_api.random.<n>`.
const LOWERED: &[&str] = &[
    "deqp_snir_optvu_usp_int_float",
    "deqp_snir_optvu_usp_vec2_int",
    "deqp_snir_optvu_rnd37",
    "deqp_snir_optvu_rnd74",
    "deqp_snir_optvu_rnd78",
    "deqp_snir_optvu_rnd8",
];

/// The references drawn with every uniform 0 (`deqp_ref.sh --zero-uniforms`).
const ZERO_UNIFORMS: &[&str] = &["deqp_snir_optvu_rnd37"];

/// Mesa's words on the path; the product's refusal (the old walks').
/// None now: rnd8's waited for the product's scratch
/// (tests/mali_snir_routegap.rs).
const PATH_ONLY: &[(&str, &str)] = &[];

/// Past the code motion, stopped at a later site (the text of the stop).
const LATER: &[(&str, &str)] = &[
    ("deqp_snir_optvu_rnd70", "a uniform other than a float, vec2, vec3, vec4 or mat4 is not lowered yet"),
    ("deqp_snir_optvu_rnd75", "a uniform other than a float, vec2, vec3, vec4 or mat4 is not lowered yet"),
];

/// The reference, with `uniform_values` as it was drawn ([`ZERO_UNIFORMS`]).
fn load(name: &str) -> mali_ref::Reference {
    let r = mali_ref::Reference::load(name);
    mali_ref::Reference { uniform_values: !ZERO_UNIFORMS.contains(&name), ..r }
}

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

/// The path's differences from the reference: every one but the FAU
/// words, which the product's record fills after the path.
fn path_differences(name: &str) -> Result<Vec<String>, String> {
    let r = load(name);
    let pair = program(&r.vs, &r.fs)?;
    Ok(mali_ref::differences_members(&r, &pair, true).into_iter().filter(|d| !d.contains(": FAU words ours")).collect())
}

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

#[test]
fn each_lowered_program_is_mesa_s_words_on_the_path_and_in_the_product() {
    let _one = serial();
    let mut bad = Vec::new();
    for &name in LOWERED {
        match path_differences(name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the path differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the path refuses: {e}")),
        }
        let r = load(name);
        match mali_ref::compile_pair(&r.vs, &r.fs).map(|pair| mali_ref::differences_members_but_cap(&r, &pair, true)) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the product differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the product refuses: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn the_path_only_program_is_mesa_s_words_on_the_path() {
    let _one = serial();
    let mut bad = Vec::new();
    for &(name, refusal) in PATH_ONLY {
        match path_differences(name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the path differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the path refuses: {e}")),
        }
        let r = load(name);
        match mali_ref::compile_pair(&r.vs, &r.fs).map(|pair| mali_ref::differences_members_but_cap(&r, &pair, true)) {
            Err(e) if e.contains(refusal) => {}
            Ok(d) if d.is_empty() => bad.push(format!("{name}: the product is Mesa's words now: move it to LOWERED")),
            Ok(d) => bad.push(format!("{name}: the product compiles and differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: a new product refusal (was `{refusal}`): {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The others pass the code motion and stop where their own item takes
/// them up; one that compiles is Mesa's words on the path (move it to
/// [`LOWERED`] when its product is too).
#[test]
fn the_later_programs_pass_the_code_motion() {
    let _one = serial();
    let mut bad = Vec::new();
    for &(name, stop) in LATER {
        let r = load(name);
        match program(&r.vs, &r.fs) {
            Err(e) if e.contains(UELEM) => bad.push(format!("{name}: still refused at the code motion: {e}")),
            Err(e) if e.contains(stop) => {}
            Err(e) => bad.push(format!("{name}: a new stop (was `{stop}`): {e}")),
            Ok(_) => match path_differences(name) {
                Ok(d) if d.is_empty() => {}
                Ok(d) => bad.push(format!("{name}: compiles on the path and differs:\n  {}", d.join("\n  "))),
                Err(e) => bad.push(format!("{name}: compiles once and is refused once: {e}")),
            },
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
