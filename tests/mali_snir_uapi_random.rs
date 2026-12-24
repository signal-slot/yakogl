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
//! upload (snir/product.rs `keep_ubo`, as the old path's `keep_block`).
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
//!   program and refuses it), and a bool uniform's FAU word (Mesa's
//!   `~0` for true).
//!
//! The references: `tools/mali/testdata/deqp_snir_suni_rnd<N>` where one
//! of the same text was drawn before (tests/mali_snir_struct_uniform.rs),
//! else `tests/fixtures/mali_snir_uapi_random/random_<N>.{vert,frag,
//! expect.json}`: the dEQP programs verbatim (the harvest's program named
//! in each `.license`), each `expect.json` drawn by
//! `tools/mali/corpus_diff.py --stage ref` (`tools/mali/deqp_ref.sh
//! --instrument shim`, the drm-shim draw with `--uniform-values`).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_uapi_random
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

const DIR: &str = "tests/fixtures/mali_snir_uapi_random";

/// Where a program's reference is.
#[derive(Clone, Copy)]
enum Source {
    /// `tools/mali/testdata/<name>`.
    Testdata(&'static str),
    /// [`DIR`]`/<name>`.
    Fixture(&'static str),
}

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

const SAMPLER_ARRAY_IN_STRUCT_ARRAY: &str = "a sampler array in an array of structures (an array of arrays)";
const SAMPLER_IN_NESTED_ARRAYS: &str = "a sampler in nested arrays of structures (an array of arrays)";
const UNREAD_STRUCT_SAMPLERS: &str = "a descriptor index no look-up reads below one that is read";
const STRUCT_ARRAY_SAMPLER_AND_VALUE: &str =
    "an array of structures holding a sampler and a value of the uniform block";
const UNREAD_SAMPLER_IN_STRUCT: &str = "a structure some of whose samplers no look-up of the stage reads";

/// Each refused case of the slice: `uniform_api.random.<N>`, its
/// reference, the path's outcome and the product's.
const PROGRAMS: &[(u32, Source, Path, Product)] = &[
    (3, Source::Testdata("deqp_snir_suni_rnd3"), Path::Refused(SAMPLER_ARRAY_IN_STRUCT_ARRAY), Product::Gap(PATH)),
    (8, Source::Testdata("deqp_snir_suni_rnd8"), Path::Mesa, Product::Gap(SCRATCH)),
    (13, Source::Testdata("deqp_snir_suni_rnd13"), Path::Mesa, Product::Gap(SCRATCH)),
    /* lowered here: fp16 uniforms past the FAU, LD_PKA.i16 */
    (21, Source::Testdata("deqp_snir_suni_rnd21"), Path::Mesa, Product::Gap(SCRATCH)),
    (23, Source::Testdata("deqp_snir_suni_rnd23"), Path::Refused(SAMPLER_IN_NESTED_ARRAYS), Product::Gap(PATH)),
    (24, Source::Testdata("deqp_snir_suni_rnd24"), Path::Refused(UNREAD_STRUCT_SAMPLERS), Product::Gap(PATH)),
    (25, Source::Testdata("deqp_snir_suni_rnd25"), Path::Mesa, Product::Gap(SCRATCH)),
    (29, Source::Fixture("random_29"), Path::Refused(STRUCT_ARRAY_SAMPLER_AND_VALUE), Product::Gap(PATH)),
    (33, Source::Fixture("random_33"), Path::Mesa, Product::Mesa),
    (37, Source::Fixture("random_37"), Path::Mesa, Product::Gap(BOOL_WORD)),
    (41, Source::Testdata("deqp_snir_suni_rnd41"), Path::Refused(UNREAD_STRUCT_SAMPLERS), Product::Gap(PATH)),
    (51, Source::Fixture("random_51"), Path::Mesa, Product::Gap(BOOL_WORD)),
    (72, Source::Fixture("random_72"), Path::Mesa, Product::Gap(BOOL_WORD)),
    (75, Source::Testdata("deqp_snir_suni_rnd75"), Path::Mesa, Product::Gap(SCRATCH)),
    (78, Source::Fixture("random_78"), Path::Mesa, Product::Mesa),
    (79, Source::Testdata("deqp_snir_suni_rnd79"), Path::Refused(SAMPLER_IN_NESTED_ARRAYS), Product::Gap(PATH)),
    (81, Source::Testdata("deqp_snir_suni_rnd81"), Path::Mesa, Product::Gap(SCRATCH)),
    (82, Source::Fixture("random_82"), Path::Refused(UNREAD_SAMPLER_IN_STRUCT), Product::Gap(PATH)),
    (96, Source::Fixture("random_96"), Path::Mesa, Product::Mesa),
];

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

/// The reference of `src`.
fn load(src: Source) -> mali_ref::Reference {
    let name = match src {
        Source::Testdata(name) => return mali_ref::Reference::load(name),
        Source::Fixture(name) => name,
    };
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(DIR);
    let read = |ext: &str| {
        let p = dir.join(format!("{name}.{ext}"));
        std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    };
    mali_ref::Reference {
        name: name.to_string(),
        vs: read("vert"),
        fs: read("frag"),
        json: read("expect.json"),
        uniform_values: true,
    }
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
    for &(n, src, path, _) in PROGRAMS {
        let r = load(src);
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
    for &(n, src, _, product) in PROGRAMS {
        let r = load(src);
        let got = mali_ref::compile_pair(&r.vs, &r.fs).map(|pair| mali_ref::differences(&r, &pair));
        match (product, got) {
            (Product::Mesa, Ok(d)) if d.is_empty() => {}
            (Product::Mesa, Ok(d)) => bad.push(format!("random.{n}: the product differs:\n  {}", d.join("\n  "))),
            (Product::Mesa, Err(e)) => bad.push(format!("random.{n}: the product refuses: {e}")),
            (Product::Gap(why), Ok(d)) if d.is_empty() => {
                println!("random.{n}: the product gives Mesa's words now ({why} no longer); pin it as Product::Mesa")
            }
            (Product::Gap(why), Ok(d)) => println!("random.{n}: the product differs ({why}): {}", d.len()),
            (Product::Gap(why), Err(e)) => println!("random.{n}: the product refuses ({why}): {e}"),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// [`PROGRAMS`] names every fixture of [`DIR`] once, and every case once.
#[test]
fn the_table_names_every_fixture_and_case_once() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(DIR);
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|f| f.strip_suffix(".expect.json").map(str::to_string))
        .collect();
    on_disk.sort();
    let mut named: Vec<String> = PROGRAMS
        .iter()
        .filter_map(|p| match p.1 {
            Source::Fixture(name) => Some(name.to_string()),
            Source::Testdata(_) => None,
        })
        .collect();
    named.sort();
    assert_eq!(named, on_disk, "PROGRAMS names each fixture once");
    let mut cases: Vec<u32> = PROGRAMS.iter().map(|p| p.0).collect();
    cases.sort_unstable();
    cases.dedup();
    assert_eq!(cases.len(), PROGRAMS.len(), "PROGRAMS names each case once");
}
