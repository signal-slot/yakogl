// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! dEQP-GLES2.functional.shaders.random.all_features.fragment.18 on the
//! Mali's shader NIR path (feature `mali-shader-nir`, issue #11251,
//! docs/notes/mali-shader-nir.md): `texture2DProj(a, exp2(c * b))` of two
//! mediump uniform vectors, the colour of the program
//! (`tools/mali/testdata/deqp_fsproj_allf18`, Mesa 26.2.1 on the drm-shim,
//! drawn by tools/mali/deqp_ref.sh; the sources also in
//! `deqp_shapes/fsproj_allf18`).
//!
//! The old path compiles the pair with other words than Mesa's. The new
//! path refused it: a look-up in a stage that also reads a uniform of the
//! block, because the IR lists the samplers after the block's uniforms and
//! where Mesa declares the sampler among them is lost (#25284). That place
//! changes no word (src/shaderc/online/mali/snir/from_ir/tex.rs, its
//! head), so the path takes the program, and the product's words, facts
//! and FAU words are Mesa's.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_fsproj
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

const NAME: &str = "deqp_fsproj_allf18";

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

/// The path's program of `vs` and `fs` (`snir::product::compile_program`),
/// or its refusal's text.
fn path_program(vs: &str, fs: &str) -> Result<mali_ref::Pair, String> {
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 16 << 20];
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

/// The shader NIR path takes the pair, and its words and facts are
/// Mesa's (the FAU words are the record's, filled after the path, and
/// compared on the product's route below).
#[test]
fn the_path_takes_the_pair_with_mesa_s_words() {
    let _one = serial();
    let r = mali_ref::Reference::load(NAME);
    let pair = path_program(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{NAME}: refused on the path: {e}"));
    let d: Vec<String> =
        mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect();
    assert!(d.is_empty(), "{NAME}: differs from its reference:\n{}", d.join("\n"));
}

/// The program as glCompileShader and glLinkProgram build it is Mesa's in
/// every region, fact and FAU word.
#[test]
fn the_product_s_program_is_mesa_s() {
    let _one = serial();
    mali_ref::assert_matches(NAME);
}
