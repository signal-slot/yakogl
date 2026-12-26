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
//! against Mesa 26.2.1's words; [`PROGRAMS`] pins it, and the product's
//! outcome beside it.
//!
//! The one stop lowered here: a load of the fp16 uniform block past the
//! FAU's 128 words (`uniform_api.random.21`). Mesa's `bi_opt_push_ubo`
//! leaves it an `LD_PKA` of `num_components * bit_size` bits, `.i16` for
//! one mediump float (fau.rs `keep_loads` with `fp16_loads`, the shader
//! NIR path's alone), and the record keeps the block for the frame to
//! upload (snir/product.rs `loaded_block`, as the old path's `keep_block`).
//!
//! Two checks:
//!
//! - the path (`product::compile_program` with the measure's 32 MiB
//!   scratch): [`Path::Mesa`] is Mesa's words in every region but the FAU
//!   words (the record fills them); [`Path::Refused`] stops at its text,
//!   and one that becomes Mesa's words is printed (to move it).
//! - the product (the GL core's compile and link, `mali_ref::compile_pair`,
//!   at the store's scratch): [`Product::Mesa`] is Mesa's in every region,
//!   the FAU words included. A [`Product::Gap`] is printed with its
//!   reason, not asserted: the store's 4 MiB scratch, which the path's
//!   runs pass on most of these programs (the old path then takes the
//!   program and refuses it), a bool uniform's FAU word (Mesa's `~0`
//!   for true) and other uniform values' FAU words (41, 82).
//!
//! The references: the ones of the same text drawn before under
//! tools/mali/testdata (`mali_ref::Reference::load`, with the uniform
//! values): `deqp_snir_suni_rnd<N>` (tests/mali_snir_struct_uniform.rs)
//! and, for the other eight, the copy each earlier item drew
//! (`deqp_snir_s1bcd_*`, `deqp_snsa_random_*`).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_uapi_random
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
use crate::mali_ref;

/// The shader NIR path's outcome.
#[derive(Clone, Copy)]
enum Path {
    /// Mesa's words.
    Mesa,
    /// Refused, with this text (a later item's step).
    Refused(&'static str),
}

/// The product's outcome.
#[derive(Clone, Copy)]
enum Product {
    /// Mesa's words and FAU words.
    Mesa,
    /// Not yet: why.
    Gap(&'static str),
}

/// The store's scratch: the path's runs need more (the old path then
/// takes the program).
const SCRATCH: &str = "the path's runs need more than the store's scratch";
/// A bool uniform's FAU word: Mesa's true is `ffffffff`, ours 0.
const BOOL_WORD: &str = "a bool uniform's FAU word";
/// The path refuses the program.
const PATH: &str = "the path refuses it";
/// Mesa's words on the path; the product's FAU words (the uniform
/// values the record writes) differ from Mesa's.
const FAU_VALUES: &str = "the product's FAU words of the uniform values";

/// The path's stops of rnd3, rnd23 and rnd79 since their samplers in
/// nested arrays of structures are linked (tests/mali_snir_sampler_aoa.rs)
/// and the vectorizer keeps a block's accesses with no fixed limit: the
/// back end's instruction table and the uniform block's table of loads
/// (both a fixed size).
const LONG_PROGRAM: &str = "a program longer than the back end's 1536-instruction table";
const BLOCK_LOADS: &str = "more than 128 loads of the uniform block";

/// Each refused case of the slice: `uniform_api.random.<N>`, its
/// reference, the path's outcome and the product's.
const PROGRAMS: &[(u32, &str, Path, Product)] = &[
    (3, "deqp_snir_suni_rnd3", Path::Refused(LONG_PROGRAM), Product::Gap(PATH)),
    (8, "deqp_snir_suni_rnd8", Path::Mesa, Product::Gap(SCRATCH)),
    (13, "deqp_snir_suni_rnd13", Path::Mesa, Product::Gap(SCRATCH)),
    /* lowered here: fp16 uniforms past the FAU, LD_PKA.i16 */
    (21, "deqp_snir_suni_rnd21", Path::Mesa, Product::Gap(SCRATCH)),
    (23, "deqp_snir_suni_rnd23", Path::Refused(BLOCK_LOADS), Product::Gap(PATH)),
    /* 24, 41: Mesa's words on the path before this change
     * (tests/mali_snir_struct_sampler.rs) */
    (24, "deqp_snir_suni_rnd24", Path::Mesa, Product::Gap(SCRATCH)),
    (25, "deqp_snir_suni_rnd25", Path::Mesa, Product::Gap(SCRATCH)),
    /* with gl_ref.py's struct member values the product is Mesa's
     * words too (tests/mali_snir_ssv.rs) */
    (29, "deqp_snir_s1bcd_c_rnd29", Path::Mesa, Product::Gap(FAU_VALUES)),
    (33, "deqp_snir_s1bcd_b_rnd33", Path::Mesa, Product::Mesa),
    (37, "deqp_snsa_random_37", Path::Mesa, Product::Gap(BOOL_WORD)),
    (41, "deqp_snir_suni_rnd41", Path::Mesa, Product::Gap(FAU_VALUES)),
    (51, "deqp_snsa_random_51", Path::Mesa, Product::Gap(BOOL_WORD)),
    (72, "deqp_snir_s1bcd_c_rnd72", Path::Mesa, Product::Gap(BOOL_WORD)),
    (75, "deqp_snir_suni_rnd75", Path::Mesa, Product::Gap(SCRATCH)),
    (78, "deqp_snir_s1bcd_c_rnd78", Path::Mesa, Product::Mesa),
    (79, "deqp_snir_suni_rnd79", Path::Refused(LONG_PROGRAM), Product::Gap(PATH)),
    (81, "deqp_snir_suni_rnd81", Path::Mesa, Product::Gap(SCRATCH)),
    /* Mesa's words on the path before this change
     * (tests/mali_snir_sampler_struct.rs) */
    (82, "deqp_snsa_random_82", Path::Mesa, Product::Gap(FAU_VALUES)),
    (96, "deqp_snir_s1bcd_b_rnd96", Path::Mesa, Product::Mesa),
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
    Ok(mali_ref::differences(r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect())
}

#[test]
fn each_program_is_mesa_s_words_on_the_path_or_stops_where_pinned() {
    let _one = serial();
    let mut bad = Vec::new();
    for &(n, name, path, _) in PROGRAMS {
        let r = mali_ref::Reference::load(name);
        match (path, path_differences(&r)) {
            (_, Ok(d)) if d.is_empty() => {
                if let Path::Refused(_) = path {
                    println!("random.{n}: Mesa's words on the path now; pin it as Path::Mesa");
                }
            }
            (_, Ok(d)) => bad.push(format!("random.{n}: the path differs:\n  {}", d.join("\n  "))),
            (Path::Mesa, Err(e)) => bad.push(format!("random.{n}: the path refuses: {e}")),
            (Path::Refused(stop), Err(e)) if e.contains(stop) => println!("random.{n}: the path refuses: {e}"),
            (Path::Refused(stop), Err(e)) => println!("random.{n}: the path stops elsewhere than {stop:?}: {e}"),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn the_product_gives_mesa_s_words_where_pinned() {
    let _one = serial();
    let mut bad = Vec::new();
    for &(n, name, _, product) in PROGRAMS {
        let r = mali_ref::Reference::load(name);
        let got = mali_ref::compile_pair(&r.vs, &r.fs).map(|pair| mali_ref::differences(&r, &pair));
        match (product, got) {
            (Product::Mesa, Ok(d)) if d.is_empty() => {}
            (Product::Mesa, Ok(d)) => bad.push(format!("random.{n}: the product differs:\n  {}", d.join("\n  "))),
            (Product::Mesa, Err(e)) => bad.push(format!("random.{n}: the product refuses: {e}")),
            (Product::Gap(why), Ok(d)) if d.is_empty() => {
                println!("random.{n}: the product gives Mesa's words now ({why} no longer); pin it as Product::Mesa")
            }
            (Product::Gap(why), Ok(d)) => println!("random.{n}: the product differs ({why}):\n  {}", d.join("\n  ")),
            (Product::Gap(why), Err(e)) => println!("random.{n}: the product refuses ({why}): {e}"),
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
