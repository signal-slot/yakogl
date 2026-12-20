// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glmark2-es2's cel and ideas programs (the `deqp_glcel_*` references,
//! tools/mali/testdata/<name>.expect.json, Mesa 26.2.1's words) on the
//! Mali's shader NIR path (feature `mali-shader-nir`,
//! src/shaderc/online/mali/snir/, issue #11251,
//! docs/notes/mali-shader-nir.md).
//!
//! The path grafts a local read once inside a look-up's coordinate, as
//! GLSL's `do_tree_grafting` does into an `ir_texture`'s operand after the
//! built-in is inlined (snir/from_ir/glsl_ir.rs `grafts`, call.rs
//! `Tx::remake`): `vec2 curPos = gl_FragCoord.xy / 32.0;
//! texture2D(tex, curPos)` makes `deqp_glcel_ideas_logo_shadow` Mesa's
//! words. The same graft into the parameter of a built-in with a body
//! read once (`dot(reflection, eye_direction)` inside `pow`), no graft of
//! a local stored before a call of the shader's own (the call ends GLSL's
//! basic block), and a mediump vector constructor of fewer lanes returned
//! (a 16-bit `vec_ctor` returned through a 32-bit `lowerp`,
//! snir/from_ir/user_calls.rs) make `deqp_glcel_ideas_logo` Mesa's words.
//!
//! - [`LOWERED`]: the path compiles the program to Mesa's words, and the
//!   product (the GL core's compile and link, `mali_ref::outcome`) is
//!   byte-equal to the reference in every region, the FAU words included.
//! - [`REFUSED`]: the product refuses the program at the gap it names
//!   (`mali_ref::refusal_change`: a gap that closes or moves is printed,
//!   not a failure); the path refuses it at a step of its own, or, when it
//!   compiles the program, gives Mesa's words.
//! - [`PATH_REFUSED`]: the product gives Mesa's words (through the old
//!   walks); the path refuses the program at a step of its own, or gives
//!   Mesa's words.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_glcel
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The programs the path compiles to Mesa's words.
const LOWERED: &[&str] = &[
    "deqp_glcel_ideas_lamp_unlit",
    /* a mediump vec3 of a vec4 returned (a 16-bit vec_ctor through a
     * 32-bit lowerp), a local stored before a call and read once in
     * pow's argument (no graft across the call's block edge), and a
     * local read once inside dot inside pow's argument (grafted) */
    "deqp_glcel_ideas_logo",
    "deqp_glcel_ideas_logo_flat",
    /* a local read once in texture2D's coordinate, grafted */
    "deqp_glcel_ideas_logo_shadow",
    "deqp_glcel_ideas_paper",
    "deqp_glcel_ideas_table",
    "deqp_glcel_ideas_under_table",
];

/// The programs the product still refuses, each with the product's gap;
/// the path's own step, when the test was written, in the comment.
const REFUSED: &[(&str, &str)] = &[
    /* the path: in the VS, a built-in's argument with a shared value
     * (`normalize(vec3(NormalMatrix * vec4(normal, 1.0)))`: a matrix
     * product inside a call's argument); in the FS, a built-in's call
     * inside an if's condition */
    ("deqp_glcel_cel", "a fragment shader operand of a form or in a place no reference draws"),
    /* the path: a call of a mediump result inside a branch (its 16-bit
     * _retval; not built) */
    ("deqp_glcel_ideas_lamp_lit", "a fragment colour of more than 255 vectorised operations and operands"),
];

/// The programs the product compiles to Mesa's words that the path still
/// refuses; its step, when the test was written, in the comment.
const PATH_REFUSED: &[&str] = &[
    /* the product's shader NIR program: a flat varying (the frame's
     * provoking-vertex rule) */
    "deqp_glcel_ideas_text",
];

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
    let r = mali_ref::Reference::load(name);
    let pair = program(&r.vs, &r.fs)?;
    Ok(mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect())
}

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

/// The path refuses `name` (printed) or gives Mesa's words; a program it
/// compiles to other words is in `bad`.
fn path_stays_or_matches(name: &str, bad: &mut Vec<String>) {
    match path_differences(name) {
        Err(e) => println!("{name}: the path refuses: {e}"),
        Ok(d) if d.is_empty() => println!("{name}: the path gives Mesa's words now; move it to LOWERED"),
        Ok(d) => bad.push(format!("{name}: the path compiles it, not to Mesa's words:\n  {}", d.join("\n  "))),
    }
}

#[test]
fn each_lowered_pair_is_mesa_s_words_on_the_path_and_in_the_product() {
    let _one = serial();
    let mut bad = Vec::new();
    for &name in LOWERED {
        match path_differences(name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the path differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the path refuses: {e}")),
        }
        match mali_ref::outcome(name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the product differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the product refuses: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn each_refused_pair_stays_at_a_gap_or_gives_mesa_s_words() {
    let _one = serial();
    let mut bad = Vec::new();
    for &(name, gap) in REFUSED {
        if let Some(m) = mali_ref::refusal_change(name, gap) {
            bad.push(m);
        }
        path_stays_or_matches(name, &mut bad);
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn each_path_refused_pair_is_mesa_s_words_in_the_product() {
    let _one = serial();
    let mut bad = Vec::new();
    for &name in PATH_REFUSED {
        match mali_ref::outcome(name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the product differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the product refuses: {e}")),
        }
        path_stays_or_matches(name, &mut bad);
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
