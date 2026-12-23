// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Two translation stops on the Mali shader NIR path (feature
//! `mali-shader-nir`, issue #11251, docs/notes/mali-shader-nir.md; plan
//! #494, item snir-stmt-misc), both in the front end's glsl_to_nir
//! (src/shaderc/online/nir/from_ir/):
//!
//! - "a swizzle of a constant in a 16-bit tree" (precision.rs): a constant
//!   read through a swizzle in a lowered tree (`vec4(11.25, g, -3.5,
//!   -5.25).arbg * v`). Mesa 26.2.1's GLSL folds no swizzle of a constant
//!   (`do_common_optimization`, glsl_parser_extras.cpp:2577-2615, runs no
//!   constant folding pass), so glsl_to_nir reads the 16-bit constant and
//!   swizzles it, as the path already does for a 32-bit tree. The refusal
//!   is gone. A swizzle folded into one constant of the swizzled lanes was
//!   tried first: two programs (conditionals.fragment.10,
//!   all_features.fragment.15) then differ from Mesa's words.
//! - "an assignment to a variable nothing reads, of a call"
//!   (statements.rs `dropped`): a local of the source assigned a built-in's
//!   result or a look-up nothing reads (`a = atan(gl_FragColor).qtps;`,
//!   `a = texture2D(b, d * d, c);`). GLSL's dead code removes the
//!   assignment, then the inlined built-in's assignments to temporaries
//!   nothing reads (lower_builtins.cpp, opt_dead_code.cpp); an
//!   `ir_texture` is an r-value. The path took that only for a compiler
//!   temporary of built-ins' calls (tests/mali_snir_sncf2.rs); it now takes
//!   a local of the source too, and a look-up in the tree.
//!
//! The programs are every dEQP-GLES2 program of the DEQP_ES2_PROGRAMS
//! harvest (tools/cts/deps.toml) that stopped at either text at
//! 161b84fb9, measured with tools/mali/snir_deqp.py. [`SWIZZLE`] and
//! [`UNREAD_CALL`] now compile to Mesa's words; [`LEFT`] go past the stop
//! and stop later, at the step named; [`DIFFERS`] go past the stop and the
//! later one and compile to other words than Mesa's, parting in the region
//! named. Each is a reference pair under
//! `tools/mali/testdata/deqp_snir_stmisc_<program id>.*` (the harvest's
//! program id and a case that names it; Mesa 26.2.1's words drawn by
//! tools/mali/deqp_ref.sh through tools/mali/corpus_diff.py's ref stage).
//! The path, reached through `snir::product::compile_program`, must give
//! those words byte for byte in both stages. The FAU words are the
//! product's record's, made after the path, so they are not compared (as
//! tests/mali_snir_graft_swzk.rs).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_stmt_misc
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The programs that stopped at the swizzle of a constant in a 16-bit
/// tree: the case that names each in the harvest, the stage that stopped
/// and whether the old path compiles it.
const SWIZZLE: &[&str] = &[
    /* random.all_features.fragment.15, fs (old path: compiles) */
    "deqp_snir_stmisc_2a05aaa8e710e49c",
    /* random.all_features.fragment.26, fs (old path: refused) */
    "deqp_snir_stmisc_e4447aad04e21764",
    /* random.all_features.fragment.37, fs (old path: refused) */
    "deqp_snir_stmisc_e8d9c3f221d53b85",
    /* random.all_features.fragment.49, fs (old path: refused) */
    "deqp_snir_stmisc_0a9bde3e17acfea6",
    /* random.all_features.fragment.62, fs (old path: refused) */
    "deqp_snir_stmisc_d0cd906a58e1e182",
    /* random.all_features.fragment.83, fs (old path: compiles) */
    "deqp_snir_stmisc_e47d8bbf7cd16976",
    /* random.all_features.fragment.95, fs (old path: refused) */
    "deqp_snir_stmisc_f64670dc5816f9ef",
    /* random.conditionals.combined.0, fs (old path: compiles) */
    "deqp_snir_stmisc_3cdc150215fda661",
    /* random.conditionals.combined.10, fs (old path: compiles) */
    "deqp_snir_stmisc_f22508729a8cd0b5",
    /* random.conditionals.combined.14, fs (old path: refused) */
    "deqp_snir_stmisc_b317a2a5032bb68d",
    /* random.conditionals.combined.34, fs (old path: compiles) */
    "deqp_snir_stmisc_cf18cdbb1e0cb430",
    /* random.conditionals.combined.64, fs (old path: compiles) */
    "deqp_snir_stmisc_0f1e4e855970cad7",
    /* random.conditionals.combined.72, fs (old path: compiles) */
    "deqp_snir_stmisc_7e9b0ccc59d33831",
    /* random.conditionals.combined.85, fs (old path: compiles) */
    "deqp_snir_stmisc_bd66e465db6bb0a2",
    /* random.conditionals.combined.96, fs (old path: compiles) */
    "deqp_snir_stmisc_00a48ec80f1e92ab",
    /* random.conditionals.fragment.0, fs (old path: compiles) */
    "deqp_snir_stmisc_b92f9ba14a01ae23",
    /* random.conditionals.fragment.10, fs (old path: compiles) */
    "deqp_snir_stmisc_04e9496a069023ee",
    /* random.conditionals.fragment.14, fs (old path: refused) */
    "deqp_snir_stmisc_a03a08fc10d2e101",
    /* random.conditionals.fragment.34, fs (old path: compiles) */
    "deqp_snir_stmisc_f843b494bc909f63",
    /* random.conditionals.fragment.64, fs (old path: compiles) */
    "deqp_snir_stmisc_f2108d9b4343c5aa",
    /* random.conditionals.fragment.72, fs (old path: compiles) */
    "deqp_snir_stmisc_e9ada273d0592c24",
    /* random.conditionals.fragment.85, fs (old path: compiles) */
    "deqp_snir_stmisc_bd4b774c3d41a543",
    /* random.conditionals.fragment.96, fs (old path: compiles) */
    "deqp_snir_stmisc_f6b5f06e9c7f2b81",
    /* random.conditionals.vertex.0, vs (old path: compiles) */
    "deqp_snir_stmisc_ecfddc0c590b11f3",
    /* random.exponential.fragment.66, fs (old path: refused) */
    "deqp_snir_stmisc_658fa9e0ec825c51",
    /* random.exponential.fragment.73, fs (old path: refused) */
    "deqp_snir_stmisc_15b91921a693062f",
    /* random.swizzle.fragment.36, fs (old path: compiles) */
    "deqp_snir_stmisc_537eabcab6764892",
    /* random.swizzle.fragment.40, fs (old path: compiles) */
    "deqp_snir_stmisc_35baf91b2586b48d",
    /* random.swizzle.vertex.40, vs (old path: compiles) */
    "deqp_snir_stmisc_31b214c6b2ae588f",
    /* random.trigonometric.fragment.41, fs (old path: refused) */
    "deqp_snir_stmisc_b17f4c09e0919d2c",
    /* random.trigonometric.vertex.11, vs (old path: compiles) */
    "deqp_snir_stmisc_3512cafdc285af56",
    /* random.all_features.fragment.85, fs (old path: refused) */
    "deqp_snir_stmisc_fd4bc6079f8d8742",
    /* random.all_features.fragment.86, fs (old path: refused) */
    "deqp_snir_stmisc_1edd611ba9b7c39e",
    /* random.trigonometric.fragment.45, fs (old path: refused) */
    "deqp_snir_stmisc_a8ec358b837db0db",
    /* random.trigonometric.vertex.45, vs (old path: refused) */
    "deqp_snir_stmisc_a4f69654989ca3b0",
];

/// The programs that stopped at the assignment of a call nothing reads.
const UNREAD_CALL: &[&str] = &[
    /* random.all_features.fragment.13, fs (old path: refused) */
    "deqp_snir_stmisc_16248ac06d16f99f",
    /* random.all_features.fragment.94, fs (old path: refused) */
    "deqp_snir_stmisc_87437e297f110f71",
    /* random.all_features.vertex.6, vs (old path: refused) */
    "deqp_snir_stmisc_774ab64198823237",
    /* random.exponential.fragment.68, fs (old path: refused) */
    "deqp_snir_stmisc_296304ebb96e5ade",
    /* random.exponential.vertex.49, vs (old path: compiles) */
    "deqp_snir_stmisc_6951c6f248edf8a8",
    /* random.exponential.vertex.68, vs (old path: refused) */
    "deqp_snir_stmisc_84e04902c8501012",
    /* random.texture.fragment.108, fs (old path: compiles) */
    "deqp_snir_stmisc_baf26c9f93a9584a",
    /* random.texture.fragment.109, fs (old path: compiles) */
    "deqp_snir_stmisc_4006441586fa9a09",
    /* random.texture.fragment.115, fs (old path: compiles) */
    "deqp_snir_stmisc_2cb9ed21af54cf7e",
    /* random.texture.fragment.125, fs (old path: compiles) */
    "deqp_snir_stmisc_b5c87c53d09cdd7f",
    /* random.texture.fragment.78, fs (old path: compiles) */
    "deqp_snir_stmisc_896ea1b008765874",
    /* random.trigonometric.fragment.34, fs (old path: refused) */
    "deqp_snir_stmisc_3399d3c2683c3f92",
    /* random.trigonometric.fragment.49, fs (old path: compiles) */
    "deqp_snir_stmisc_699d28f0a27dc434",
    /* random.trigonometric.fragment.77, fs (old path: refused) */
    "deqp_snir_stmisc_0b70a1e9149b6619",
    /* random.trigonometric.vertex.34, vs (old path: compiles) */
    "deqp_snir_stmisc_11ba8df1fd5a7c20",
    /* random.trigonometric.vertex.49, vs (old path: compiles) */
    "deqp_snir_stmisc_3dbccb2ce4f7aafb",
    /* random.trigonometric.vertex.77, vs (old path: compiles) */
    "deqp_snir_stmisc_208acfdd5285de53",
    /* random.all_features.fragment.79, fs (old path: refused) */
    "deqp_snir_stmisc_7b9be00f31b68f3c",
];

/// The programs that go past either stop and stop later: the text of
/// that stop.
const LEFT: &[(&str, &str)] = &[
    /* random.conditionals.combined.2, swizzle stop in the vs (old path: compiles) */
    (
        "deqp_snir_stmisc_20edff7fc9fa94f3",
        "a constant expression that is no literal in a sum or product with a constant",
    ),
    /* random.texture.vertex.2, swizzle stop in the vs (old path: compiles) */
    ("deqp_snir_stmisc_0b52d7399352ec8e", "bi_emit_instr: an intrinsic other than the vertex ones of step 1"),
    /* random.texture.vertex.3, swizzle stop in the vs (old path: compiles) */
    ("deqp_snir_stmisc_0ad5679eca98be56", "bi_emit_instr: an intrinsic other than the vertex ones of step 1"),
    /* random.texture.fragment.127, unread call stop in the fs (old path: compiles) */
    ("deqp_snir_stmisc_d0a2539fca7fdee6", "a look-up's argument of constants other than a literal (GLSL folds it)"),
];

/// The programs that go past either stop and past the later one, but not
/// to Mesa's words: the region where the words part.
const DIFFERS: &[(&str, &str)] = &[
    /* random.all_features.fragment.5, swizzle stop in the fs (old path:
     * refused), then `bi_emit_alu: inot` until the 16-bit inot of one lane
     * became a row (tests/mali_snir_boolvec.rs). texture2DProj's
     * coordinate adds `-6.625` and `-4.5` to the 16-bit `atan` lanes: Mesa
     * converts each lane and adds at 32 bits (`F16_TO_F32`, `FADD_IMM.f32`),
     * the path adds the pair at 16 bits (`FADD_IMM.v2f16`) and converts
     * after, so the program is one word shorter */
    ("deqp_snir_stmisc_c82bb72fd717c223", "fs.fragment"),
];

/// The two stops' texts, which no program here reaches any more.
const STOPS: &[&str] =
    &["a swizzle of a constant in a 16-bit tree", "an assignment to a variable nothing reads, of a call"];

/// The path's program of `vs` and `fs`, or its refusal's text.
fn program(vs: &str, fs: &str) -> Result<mali_ref::Pair, String> {
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("keep");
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

/// The differences from Mesa's words but the FAU words'.
fn differences(r: &mali_ref::Reference, pair: &mali_ref::Pair) -> Vec<String> {
    mali_ref::differences(r, pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect()
}

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

#[test]
fn every_reference_is_listed() {
    let mut on_disk: Vec<String> = std::fs::read_dir("tools/mali/testdata")
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.starts_with("deqp_snir_stmisc_"))
        .filter_map(|n| n.strip_suffix(".expect.json").map(str::to_string))
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> = SWIZZLE
        .iter()
        .chain(UNREAD_CALL)
        .copied()
        .chain(LEFT.iter().map(|l| l.0))
        .chain(DIFFERS.iter().map(|l| l.0))
        .map(str::to_string)
        .collect();
    listed.sort();
    assert_eq!(on_disk, listed, "a deqp_snir_stmisc_* reference is in no list, or a listed one is not on disk");
}

#[test]
fn each_program_is_mesa_s_words_on_the_path() {
    let _one = serial();
    let mut bad = Vec::new();
    for name in SWIZZLE.iter().chain(UNREAD_CALL) {
        let r = mali_ref::Reference::load(name);
        match program(&r.vs, &r.fs) {
            Ok(pair) => {
                let d = differences(&r, &pair);
                if !d.is_empty() {
                    bad.push(format!("{name}:\n  {}", d.join("\n  ")));
                }
            }
            Err(e) => bad.push(format!("{name}: refused: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// A program left stops at its later step, or, once another item lowers
/// that step, compiles to Mesa's words (then move it to its list); never
/// at either of the two stops again.
#[test]
fn each_program_left_stops_later() {
    let _one = serial();
    let mut bad = Vec::new();
    for &(name, stop) in LEFT {
        let r = mali_ref::Reference::load(name);
        match program(&r.vs, &r.fs) {
            Err(e) if STOPS.iter().any(|s| e.contains(s)) => bad.push(format!("{name}: back at the stop: {e}")),
            Err(e) if e.contains(stop) => {}
            Err(e) => bad.push(format!("{name}: refused at another step than `{stop}`: {e}")),
            Ok(pair) => {
                let d = differences(&r, &pair);
                if d.is_empty() {
                    eprintln!("{name}: Mesa's words now; move it to its list");
                } else {
                    bad.push(format!("{name}: compiles past `{stop}` to other words:\n  {}", d.join("\n  ")));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// A program that differs compiles, and parts from Mesa's words in its
/// region only, or, once another item makes the words equal, compiles to
/// Mesa's words (then move it to its list); never at either of the two
/// stops again.
#[test]
fn each_program_that_differs_parts_where_its_entry_says() {
    let _one = serial();
    let mut bad = Vec::new();
    for &(name, region) in DIFFERS {
        let r = mali_ref::Reference::load(name);
        match program(&r.vs, &r.fs) {
            Err(e) => bad.push(format!("{name}: refused: {e}")),
            Ok(pair) => {
                let d = differences(&r, &pair);
                if d.is_empty() {
                    eprintln!("{name}: Mesa's words now; move it to its list");
                } else if let Some(x) = d.iter().find(|x| !x.starts_with(region)) {
                    bad.push(format!("{name}: differs outside {region}:\n  {x}"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
