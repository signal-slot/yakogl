// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The dEQP-GLES2 `uniform_api.random.N` programs the T6's shader NIR
//! slice tools/cts/log/2026-12-24-t6-gles2-f8e9ebbd-snir refused, on the
//! Mali's shader NIR path (feature `mali-shader-nir`, issue #11251,
//! docs/notes/mali-shader-nir.md).
//!
//! The slice's refusal text is the old path's (the product falls back to
//! the old path once the shader NIR path refuses). The shader NIR path's
//! own stop of each program was measured with tools/mali/snir_deqp.py
//! against Mesa 26.2.1's words. Every program of [`PROGRAMS`] is Mesa's
//! words now, on the path and in the product.
//!
//! The one stop lowered here: a load of the fp16 uniform block past the
//! FAU's 128 words (`uniform_api.random.21`). Mesa's `bi_opt_push_ubo`
//! leaves it an `LD_PKA` of `num_components * bit_size` bits, `.i16` for
//! one mediump float (fau.rs `keep_loads` with `fp16_loads`, the shader
//! NIR path's alone), and the record keeps the block for the frame to
//! upload (snir/product.rs `loaded_block`, as the old path's `keep_block`).
//!
//! Two checks, both required of every program:
//!
//! - the path (`product::compile_program` with the measure's 32 MiB
//!   scratch): Mesa's words in every region but the FAU words (the record
//!   fills them);
//! - the product (the GL core's compile and link, `mali_ref::compile_pair`,
//!   at the store's scratch): Mesa's in every region, the FAU words
//!   included.
//!
//! The references: the ones of the same text drawn before under
//! tools/mali/testdata (`mali_ref::Reference::load`, with the uniform
//! values): `deqp_snir_suni_rnd<N>` (tests/mali_snir/struct_uniform.rs)
//! and, for the other eight, the copy each earlier item drew
//! (`deqp_snir_s1bcd_*`, `deqp_snsa_random_*`).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir uapi_random::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", mali_snir))]
use crate::{es2, mali_ref};

/// Each refused case of the slice: `uniform_api.random.<N>` and its
/// reference.
const PROGRAMS: &[(u32, &str)] = &[
    (3, "deqp_snir_suni_rnd3"),
    (8, "deqp_snir_suni_rnd8"),
    (13, "deqp_snir_suni_rnd13"),
    /* lowered here: fp16 uniforms past the FAU, LD_PKA.i16 */
    (21, "deqp_snir_suni_rnd21"),
    (23, "deqp_snir_suni_rnd23"),
    /* 24, 41: Mesa's words on the path before this change
     * (tests/mali_snir/struct_sampler.rs) */
    (24, "deqp_snir_suni_rnd24"),
    (25, "deqp_snir_suni_rnd25"),
    /* with gl_ref.py's struct member values the product is Mesa's
     * words too (tests/mali_snir/ssv.rs) */
    (29, "deqp_snir_s1bcd_c_rnd29"),
    (33, "deqp_snir_s1bcd_b_rnd33"),
    (37, "deqp_snsa_random_37"),
    (41, "deqp_snir_suni_rnd41"),
    (51, "deqp_snsa_random_51"),
    (72, "deqp_snir_s1bcd_c_rnd72"),
    (75, "deqp_snir_suni_rnd75"),
    (78, "deqp_snir_s1bcd_c_rnd78"),
    (79, "deqp_snir_suni_rnd79"),
    (81, "deqp_snir_suni_rnd81"),
    /* Mesa's words on the path before this change
     * (tests/mali_snir/sampler_struct.rs) */
    (82, "deqp_snsa_random_82"),
    (96, "deqp_snir_s1bcd_b_rnd96"),
];

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> yakogl::shaderc::online::store::Serial {
    yakogl::shaderc::online::store::test_lock()
}

/// The shader NIR path's own program of `vs` and `fs` in the measure's
/// 32 MiB scratch (src/shaderc/online/mali/snir/deqp_measure_tests.rs),
/// or its refusal.
fn path_program(vs: &str, fs: &str) -> Result<mali_ref::Pair, String> {
    use yakogl::shaderc::online::mali::snir::{product, PassError};
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 32 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    let p = match product::compile_program(product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None }, &a) {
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
fn path_differences(r: &mali_ref::Reference) -> Result<Vec<String>, String> {
    let pair = path_program(&r.vs, &r.fs)?;
    let d = es2::compared(r, mali_ref::differences(r, &pair));
    Ok(d.into_iter().filter(|d| !d.contains(": FAU words ours")).collect())
}

#[test]
fn each_program_is_mesa_s_words_on_the_path() {
    let _one = serial();
    let mut bad = Vec::new();
    for &(n, name) in PROGRAMS {
        let r = mali_ref::Reference::load(name);
        match path_differences(&r) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("random.{n}: the path differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("random.{n}: the path refuses: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn the_product_gives_mesa_s_words() {
    let _one = serial();
    let mut bad = Vec::new();
    for &(n, name) in PROGRAMS {
        let r = mali_ref::Reference::load(name);
        match mali_ref::compile_pair(&r.vs, &r.fs).map(|pair| es2::compared(&r, mali_ref::differences(&r, &pair))) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("random.{n}: the product differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("random.{n}: the product refuses: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// [`PROGRAMS`] names every case once.
#[test]
fn the_table_names_every_case_once() {
    let mut cases: Vec<u32> = PROGRAMS.iter().map(|p| p.0).collect();
    cases.sort_unstable();
    cases.dedup();
    assert_eq!(cases.len(), PROGRAMS.len(), "PROGRAMS names each case once");
}
