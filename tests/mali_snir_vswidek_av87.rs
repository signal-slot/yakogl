// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `deqp_vswidek_av87` (dEQP-GLES2 random.all_features.vertex.87,
//! `v_color = asin(exp2(y).zwyx)` of a mediump uniform `vec4`;
//! tools/mali/testdata/deqp_vswidek_av87.{vert,frag,expect.json}, Mesa
//! 26.2.1's words) on the Mali's shader NIR path (feature
//! `mali-shader-nir`, src/shaderc/online/mali/snir/, issue #11251,
//! docs/notes/mali-shader-nir.md).
//!
//! The old walks refuse the program (`MaliError::FusedMultiplyAdd`:
//! Mesa's range analysis knows `exp2`'s result is not negative and folds
//! `build_asin`'s `|x|` and `sign(x)` of it, a vertex `asin` form the walk
//! does not build; tests/mali_vs_widekernel.rs pins that refusal on the
//! old path). The shader NIR path runs Mesa's own algebraic passes, so the
//! fold is Mesa's and the program compiles to Mesa's words:
//!
//! - [`path_gives_mesas_words`]: the path itself takes the program
//!   (`snir::product::compile_program`, not a fallback to the old walks)
//!   and its words, register counts and preloads equal the reference in
//!   both stages;
//! - [`product_is_byte_equal`]: the product (the GL core's compile and
//!   link, `mali_ref::assert_matches`) is byte-equal to the reference in
//!   every region, the FAU words included.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_vswidek_av87
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

const NAME: &str = "deqp_vswidek_av87";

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

/// The path compiles the program to Mesa's words: every difference but the
/// FAU words, which the product's record fills after the path.
#[test]
fn path_gives_mesas_words() {
    let _one = serial();
    let r = mali_ref::Reference::load(NAME);
    let pair = program(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{NAME}: the shader NIR path refuses it: {e}"));
    let d: Vec<String> =
        mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect();
    assert!(d.is_empty(), "{NAME}: the path's words are not Mesa's:\n{}", d.join("\n"));
}

/// The product route is byte-equal to the reference.
#[test]
fn product_is_byte_equal() {
    let _one = serial();
    mali_ref::assert_matches(NAME);
}
