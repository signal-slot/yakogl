// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! dEQP-GLES2.functional.shaders.random.all_features.vertex.55 on the
//! Mali's shader NIR path (feature `mali-shader-nir`,
//! src/shaderc/online/mali/snir/, issue #11251,
//! docs/notes/mali-shader-nir.md). The program is
//! `deqp_snv55_af_vertex_55` (tools/mali/testdata, harvest id
//! a5e9a86144fb4a63), its reference Mesa 26.2.1's words drawn by
//! `tools/mali/deqp_ref.sh --instrument shim`.
//!
//! The case passed on the NanoPC-T6 at 78864907 (the old walks) and was
//! refused with the feature at b6411377 ("control flow ... is not lowered
//! yet"). That refusal is the old walks', not the path's: the path refuses
//! the program (below), so the product compiles it with the old walks
//! as before, and since 3cd91ea23 (vsfold) their `vs_fold_differs` guard
//! refuses a `frcp` of an `exp2` lane (`atan(exp2(..))`), which they
//! would compile with words that are not Mesa's. So the program needs the
//! path, and the path stops at a chain of steps, one after the other:
//!
//! 1. `atan` of a computed operand: Mesa's body is not translated
//!    (from_ir/call.rs, S10c); the bodies of plan #435 (`fsrcp-lower-b`,
//!    `atanmp-snir`) are not on main yet.
//! 2. `(7.625 + d) + -3.5 * log2(4.0)`: GLSL's `reassociate_constant`
//!    swaps the constant expression `-3.5 * 2.0` with `7.625`
//!    (glsl_const.rs `reassociated`, lowered here: [`LOWERED`]
//!    `deqp_snv55_moved_const`).
//! 3. `(vec4(ad, l, ac, 1.25) * z) * aa.agbr * ab` of a `const` vector
//!    `ab` and a chain with no constant: GLSL moves nothing, nor does the
//!    path (glsl_const.rs `reassociation` refuses no more:
//!    `deqp_snv55_const_chain`).
//! 4. `vec4(b, -4, 2.5, e).zxwy.wzyx.zywx`: a swizzle of a swizzle of a
//!    swizzle, which the front end records with no inner swizzle
//!    (lower.rs `set_splat`; statements.rs `chains`): not lowered here.
//! 5. a constant `if` condition's `!=` of `ivec3`s, which GLSL's
//!    do_if_simplification removes with the `if`: its reduction is dropped
//!    with it (int_bool.rs, lowered here: `deqp_snv55_const_reduction`).
//! 6. `if (i < cos(m).y)`: a built-in's call inside an `if`'s condition
//!    (GLSL keeps its `_retval`): not lowered here.
//!
//! Steps 2, 3 and 5 were measured on the program with step 1's bodies
//! and step 4's swizzle written as two (on a scratch tree; the program
//! then stops at step 6). [`each_lowered_pair_is_mesa_s_words_on_the_path_and_in_the_product`]
//! holds the shapes of 2, 3 and 5 byte-equal to Mesa;
//! [`the_program_is_mesa_s_words_or_refused_at_a_step_still_open`] the
//! program: refused at step 1, 4 or 6 (printed), never at a step lowered
//! here, and Mesa's words once the path compiles it.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_random_vertex55
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The shapes of the program the path compiles to Mesa's words.
const LOWERED: &[&str] = &[
    /* step 2: a constant expression GLSL's reassociate_constant moves */
    "deqp_snv55_moved_const",
    /* step 3: a `const` operand of a chain with no constant */
    "deqp_snv55_const_chain",
    /* step 5: a constant `if` condition's reduction, dropped */
    "deqp_snv55_const_reduction",
];

/// The program.
const PROGRAM: &str = "deqp_snv55_af_vertex_55";

/// The steps still open (the path's refusal text of each).
const OPEN: &[&str] = &[
    /* step 1 */
    "a call to atan (Mesa's body is not translated yet, S10c)",
    /* step 4 */
    "a value read through two different swizzles of swizzles",
    /* step 6 */
    "a built-in's call inside an if's condition",
];

/// The steps lowered here: the program never stops at one again.
const CLOSED: &[&str] = &[
    "a constant expression that is no literal in a sum or product with a constant",
    "a reduction (Ball, Bany) of no compare of its own",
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
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    for &name in LOWERED {
        mali_ref::assert_matches(name);
    }
}

#[test]
fn the_program_is_mesa_s_words_or_refused_at_a_step_still_open() {
    let _one = serial();
    match path_differences(PROGRAM) {
        Ok(d) if d.is_empty() => {
            println!("{PROGRAM}: the path gives Mesa's words; the product must too");
            mali_ref::assert_matches(PROGRAM);
        }
        Ok(d) => panic!("{PROGRAM}: the path compiles it, not to Mesa's words:\n  {}", d.join("\n  ")),
        Err(e) => {
            assert!(!CLOSED.iter().any(|c| e.contains(c)), "{PROGRAM}: the path refuses at a step lowered here: {e}");
            assert!(
                OPEN.iter().any(|o| e.contains(o)),
                "{PROGRAM}: the path refuses at a step this file does not name (add it to OPEN, or lower it): {e}"
            );
            println!("{PROGRAM}: the path refuses: {e}");
        }
    }
}
