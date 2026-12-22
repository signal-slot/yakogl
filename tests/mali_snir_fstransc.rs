// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali shader NIR path (feature `mali-shader-nir`, issue #11251,
//! docs/notes/mali-shader-nir.md) on the fragment transcendentals of
//! computed and constant lanes, `tools/mali/testdata/deqp_fstransc_*`
//! (Mesa 26.2.1's words, drawn by tools/mali/deqp_ref.sh; plan #435, item
//! fstransc2-snir). The old walk's test of the same references is
//! tests/mali_deqp_fstransc.rs.
//!
//! `exp(x)` and `log(x)` are one GLSL IR operation each (`ir_unop_exp`,
//! `ir_unop_log`, builtin_functions.cpp `UNOPA`), which glsl_to_nir makes
//! `fexp2(x * M_LOG2E)` and `flog2(x) * (1.0 / M_LOG2E)`, the constant a
//! `load_const` of x's bit size (glsl_to_nir.cpp:2177-2178,
//! `nir_fmul_imm`): the path builds them as built-in bodies (the exp
//! and log bodies of snir/builtins). `exp(c - vec4(-4, b, a,
//! -4))` then gives Mesa's `FADD_IMM.v2f16` of the constant pair and its
//! `.neg` sum through Mesa's passes, with nothing of its own.
//!
//! Each of [`LOWERED`] is Mesa's words through the path
//! (`snir::product::compile_program`; the FAU words are the product's
//! record's, made after the path, so they are left out there) and through
//! the product's route (`mali_ref::outcome`, the FAU words included). Each
//! of [`STAYS_REFUSED`] is refused by the path with its pinned text, or
//! moved on (printed, not a failure), and the product's route refuses it as
//! a gap or compiles it (`mali_ref::refusal_change`).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_fstransc
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

const PREFIX: &str = "deqp_fstransc_";

/// The references whose words are Mesa's on the path, without
/// [`PREFIX`].
const LOWERED: &[&str] = &[
    /* `cos(a + b)`: the sum's pairs widened, `bi_lower_fsincos_32` a lane */
    "cos_computed",
    /* `exp2(b + a)`: `bi_fexp_32` a lane, narrowed in pairs */
    "exp2_computed",
    /* `vec4(-3, c, 0, -1.5) + b * vec4(exp2(-2.0), 1, -1, -2)` */
    "exp2_const",
    /* `exp(c - vec4(-4, b, a, -4))`: `Body::Exp`, the difference's
     * constant pair `FADD_IMM.v2f16` and a `.neg` sum */
    "exp_computed",
    /* a highp `sin` chain in a loop over a mediump varying */
    "flush_finish_loop",
    /* `inversesqrt(a * b)` */
    "rsq_computed",
    /* `sin(a * b)` */
    "sin_computed",
    /* `a * sin(vec4(0.5, 1.0, 1.5, 2.0))`: GLSL's fold at fp32 */
    "sin_const",
    /* `sqrt(vec4(bool(c), a, b, a))` of a folded `log2(2.0) - log(2.0)` */
    "sqrt_computed",
    /* `sqrt(exp2(vec4(c, b, a, a)))` */
    "sqrt_exp2",
    /* `sqrt(d.yzwx)` of a varying */
    "sqrt_varying",
    /* `tan(sin(a))`: `Body::Tan`, Mesa's `sin(x) / cos(x)` */
    "tan_sin",
];

/// The references the path still refuses, without [`PREFIX`], and the
/// start of the path's refusal.
const STAYS_REFUSED: &[(&str, &str)] = &[];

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
    /* the FAU words and the uniform rows are the record's: not compared */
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

#[test]
fn each_lowered_reference_is_mesa_s_words_on_the_path() {
    let _one = serial();
    let mut bad = Vec::new();
    for name in LOWERED {
        let name = format!("{PREFIX}{name}");
        let r = mali_ref::Reference::load(&name);
        match program(&r.vs, &r.fs) {
            Ok(pair) => {
                let d: Vec<String> =
                    mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect();
                if !d.is_empty() {
                    bad.push(format!("{name}:\n  {}", d.join("\n  ")));
                }
            }
            Err(e) => bad.push(format!("{name}: refused: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn each_lowered_reference_is_mesa_s_words_on_the_product_s_route() {
    let _one = serial();
    let mut bad = Vec::new();
    for name in LOWERED {
        let name = format!("{PREFIX}{name}");
        match mali_ref::outcome(&name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: refused: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn each_refused_reference_keeps_its_refusal() {
    let _one = serial();
    let mut bad = Vec::new();
    for (name, text) in STAYS_REFUSED {
        let name = format!("{PREFIX}{name}");
        let r = mali_ref::Reference::load(&name);
        /* a path that takes it, or stops at another refusal, is printed:
         * the product's route below holds the regressions */
        match program(&r.vs, &r.fs) {
            Err(e) if e.starts_with(text) => {}
            Err(e) => println!("{name}: refused on the path with {e:?}, pinned {text:?}"),
            Ok(_) => println!("{name}: compiles on the path now: move it to LOWERED or say why not"),
        }
        if let Some(m) = mali_ref::refusal_change(&name, mali_ref::GAP_SUFFIX) {
            bad.push(m);
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// [`LOWERED`] and [`STAYS_REFUSED`] name every reference on disk once.
#[test]
fn lists_cover_the_references() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .expect("testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|f| f.strip_prefix(PREFIX)?.strip_suffix(".expect.json").map(str::to_string))
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> =
        LOWERED.iter().copied().chain(STAYS_REFUSED.iter().map(|&(n, _)| n)).map(str::to_string).collect();
    listed.sort();
    assert_eq!(on_disk, listed);
}
