// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A folded constant read through a swizzle (cause 2 of glmark2 terrain fs
//! `1637` in docs/notes/mali-fs-arith.md 5.10) on the shader NIR path
//! (feature `mali-shader-nir`, issue #11251; the owner's rule of
//! 2026-12-20 keeps new shapes out of the old walks), against the Mesa
//! 26.2.1 drm-shim references `tools/mali/testdata/gm2_terrconstswz_*`
//! (plan #508 snir-const-swizzle; the note's section 5.12).
//!
//! - [`TERRAIN`]: 1637's own reads, `C.yyy` and `C.xxx` of `const vec2 C
//!   = vec2(1.0 / 6.0, 1.0 / 3.0)`, `D.wyz` and `D.xzx` of `const vec4 D`.
//!   They read a `const` variable, not a folded value, and were Mesa's
//!   words before this change; they pin that.
//! - [`PRODUCTS`]: a folded vector read by a product with a uniform
//!   matrix (`u_m * exp2(c).zyx`, `exp2(c).zyx * u_m`, `u_m * exp2(c)`).
//!   The front end's terms read the folded value lane by lane, so
//!   glsl_const.rs `swizzled_reads` refused it ("a folded constant read
//!   through a swizzle"). GLSL keeps the swizzle on the folded constant and
//!   `do_mat_op_to_vec` stores it in a `mat_op_to_vec` temporary; the value
//!   is now that swizzled constant (`product_vectors`).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_gm2_terrain_constswz
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// 1637's swizzled reads of its `const` vectors, mediump fragment shaders:
/// `_1` the first corner's `dot(v, C.yyy)`, `dot(i, C.xxx)` and the
/// `k * C.xxx` offsets; `_2` `n_ * D.wyz - D.xzx` and the reads of `ns`.
const TERRAIN: [&str; 2] = ["gm2_terrconstswz_1", "gm2_terrconstswz_2"];

/// A folded vector a uniform matrix product reads, vertex shaders: `_3`
/// `u_m * exp2(vec3(..)).zyx`, `_4` `exp2(vec3(..)).zyx * u_m` (the
/// dots), `_5` `u_m * exp2(vec3(..))` (no swizzle in the source; the terms
/// still read one lane each), `_6` a `mat4` times `sqrt(vec4(..)).wzxy`.
const PRODUCTS: [&str; 4] = ["gm2_terrconstswz_3", "gm2_terrconstswz_4", "gm2_terrconstswz_5", "gm2_terrconstswz_6"];

/// The refusal this file is about.
const SITE: &str = "a folded constant read through a swizzle";

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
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

/// Each reference is Mesa's words on the path (every region but the FAU
/// words, which the product's record fills after the path) and through
/// the product (glLinkProgram takes the program on the shader NIR path) in
/// every region.
#[test]
fn each_reference_is_mesa_s_words_on_the_path_and_in_the_product() {
    let _one = serial();
    let mut bad = Vec::new();
    for name in TERRAIN.iter().chain(PRODUCTS.iter()) {
        let r = mali_ref::Reference::load(name);
        match program(&r.vs, &r.fs) {
            Ok(pair) => {
                let d: Vec<String> =
                    mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect();
                if !d.is_empty() {
                    bad.push(format!("{name}: the path differs:\n  {}", d.join("\n  ")));
                }
            }
            Err(e) => bad.push(format!("{name}: the path refuses: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    for name in TERRAIN.iter().chain(PRODUCTS.iter()) {
        mali_ref::assert_matches(name);
    }
}

/// A product that reads the folded vector in other than its own width
/// (`u_m * exp2(vec2(..)).yxy`: GLSL's temporary is a `vec3`, the value a
/// `vec2`) is not built: it stays at the refusal, by name.
#[test]
fn a_product_of_another_width_than_the_folded_vector_stays_refused() {
    let _one = serial();
    let vs = "attribute vec4 a_pos;\nuniform mat3 u_m;\nvarying vec3 w;\nvoid main()\n{\n    \
              w = u_m * exp2(vec2(1.0, 2.0)).yxy;\n    gl_Position = a_pos;\n}\n";
    let fs = "precision mediump float;\nvarying vec3 w;\nvoid main()\n{\n    gl_FragColor = vec4(w, 1.0);\n}\n";
    match program(vs, fs) {
        Err(e) => assert!(e.contains(SITE), "refused at another step: {e}"),
        Ok(_) => panic!("compiled; this test's shape is built now: give it a reference"),
    }
}
