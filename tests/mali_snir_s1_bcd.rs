// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The OK3572-C S1 not-pass programs of snir-map-s1's groups B, C and D
//! (dEQP-GLES2 `uniform_api.random.*`, plan #494, issues #27010 and
//! #11251) on the Mali's shader NIR path (feature `mali-shader-nir`,
//! src/shaderc/online/mali/snir/, docs/notes/mali-shader-nir.md).
//!
//! At 02d37ba7 the path refused each of them in the translation, before any
//! word, at one of three sites:
//!
//! - B, from_ir/tex.rs `look_ups`: "a look-up and a uniform of the block"
//!   (a stage with a look-up that also reads a uniform of the block). Now
//!   built (ba1548321, the fsproj_allf18 change): a sampler is no parameter
//!   of the block (st/mesa gives an opaque uniform no storage), so where
//!   Mesa declares it among the uniforms moves no word.
//! - C, from_ir/user_calls.rs `check_values`: "a call's argument the IR
//!   shares with a value made before the call". The front end makes one
//!   constant of equal literals, so two calls' constant arguments (and a
//!   literal of the body, `?: 0.0`) are one IR value. Now a constant
//!   argument is stored in each call's `param`, and a read of it with no
//!   parameter's read ready is the literal's own `const_temp`.
//! - D, from_ir/cf.rs `calls_in_conds`: "a built-in's call inside an if's
//!   condition" (`abs(a - b) < 0.05 ? 1.0 : 0.0` of dEQP's
//!   `compare_float`). Now built as GLSL has it: `<name>_retval = <body>`
//!   before the `if`, the condition reading the variable (`Tx::cond_retval`).
//!   A look-up's, an int's or a bool's call there is still refused by name,
//!   and so are two built-ins' calls in one condition (the order of their
//!   `_retval` statements is not built).
//!
//! The programs that are now Mesa's words in both stages are pinned, on the
//! path and in the product (the GL core's compile and link under
//! `mali-shader-nir`, `mali_ref::outcome`). The others stop at a later site
//! that belongs to other work; [`the_rest_pass_the_b_c_d_sites`] holds only
//! that none of them stops at B, C or D any more. Their state at this
//! commit (each refuses before any word, so none has a first differing
//! word yet):
//!
//! | reference | case | next stop |
//! |---|---|---|
//! | b_rnd0, b_rnd55 | random.0, random.55 | bi_emit_instr: a texture look-up in a vertex shader |
//! | b_rnd33, b_rnd96 | random.33, random.96 | bi_emit_instr: an intrinsic other than the vertex ones of step 1 |
//! | b_rnd47 | random.47 | glsl_to_nir: a struct or built-in uniform |
//! | c_rnd29, c_rnd72 | random.29, random.72 | glsl_to_nir: a structure holding a sampler and a value of the uniform block (snir-map-s1 group A) |
//! | c_rnd78 | random.78 | nir_opt_varyings: a code motion through a uniform array or structure element |
//! | d_rnd31 | random.31 | glsl_to_nir: a struct or built-in uniform |
//! | d_rnd60 | random.60 | Valhall: a uniform other than a float, vec2, vec3, vec4 or mat4 is not lowered yet |
//!
//! The references `deqp_snir_s1bcd_<group>_rnd<n>` (tools/mali/testdata/,
//! Mesa 26.2.1's G610 drm-shim, `--uniform-values`) were drawn with
//! `tools/mali/deqp_ref.sh <vert> <frag> tools/mali/testdata/deqp_snir_s1bcd_<group>_rnd<n> --instrument shim`
//! from the sources of `dEQP-GLES2.functional.uniform_api.random.<n>` in the
//! program set of tools/cts/deqp-es2-programs.sh.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_s1_bcd
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The programs that are Mesa's words in both stages: group B's
/// `uniform_api.random.5`, group D's `uniform_api.random.97`.
const EQUAL: &[&str] = &["deqp_snir_s1bcd_b_rnd5", "deqp_snir_s1bcd_d_rnd97"];

/// The other programs of the three groups (this file's head).
const REST: &[&str] = &[
    "deqp_snir_s1bcd_b_rnd0",
    "deqp_snir_s1bcd_b_rnd33",
    "deqp_snir_s1bcd_b_rnd47",
    "deqp_snir_s1bcd_b_rnd55",
    "deqp_snir_s1bcd_b_rnd96",
    "deqp_snir_s1bcd_c_rnd29",
    "deqp_snir_s1bcd_c_rnd72",
    "deqp_snir_s1bcd_c_rnd78",
    "deqp_snir_s1bcd_d_rnd31",
    "deqp_snir_s1bcd_d_rnd60",
];

/// The refusal texts of the three sites at 02d37ba7.
const SITES: &[&str] = &[
    "a look-up and a uniform of the block",
    "a call's argument the IR shares with a value made before the call",
    "a built-in's call inside an if's condition",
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

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

#[test]
fn the_equal_programs_are_mesa_s_words_on_the_path() {
    let _one = serial();
    for name in EQUAL {
        let r = mali_ref::Reference::load(name);
        let pair = program(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the path refuses: {e}"));
        let d: Vec<String> =
            mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect();
        assert!(d.is_empty(), "{name}: the path differs:\n  {}", d.join("\n  "));
    }
}

#[test]
fn the_equal_programs_are_mesa_s_words_in_the_product() {
    let _one = serial();
    for name in EQUAL {
        match mali_ref::outcome(name) {
            Ok(d) => assert!(d.is_empty(), "{name}: the product differs:\n  {}", d.join("\n  ")),
            Err(e) => panic!("{name}: the product refuses: {e}"),
        }
    }
}

/// None of the other programs stops at B, C or D; where one compiles, its
/// first differing word is printed (none does at this commit).
#[test]
fn the_rest_pass_the_b_c_d_sites() {
    let _one = serial();
    for name in REST {
        let r = mali_ref::Reference::load(name);
        match program(&r.vs, &r.fs) {
            Err(e) => {
                assert!(!SITES.iter().any(|s| e.contains(s)), "{name}: the path still stops at a B, C or D site: {e}");
                println!("{name}: refused later: {e}");
            }
            Ok(pair) => {
                let d: Vec<String> =
                    mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect();
                println!("{name}: {}", d.first().map_or("Mesa's words", |s| s.as_str()));
            }
        }
    }
}
