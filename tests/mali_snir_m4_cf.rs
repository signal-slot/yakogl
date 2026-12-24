// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The M4 control-flow cases of `shaders.random.all_features` on the
//! Mali's shader NIR path (feature `mali-shader-nir`,
//! src/shaderc/online/mali/snir/, issue #11251,
//! docs/notes/mali-shader-nir.md; plan #494 item snir-m4-cf, gles2-triage
//! O12, contract C-M4-CF).
//!
//! The OK3572-C dEQP-GLES2 triage found these nine cases refused on the old
//! path at 5e05e7b79, and on the shader NIR path marked "M4 control flow"
//! with the translation stopping at cf.rs's "two built-ins' calls inside a
//! condition of more than one if". Each program has `if`s whose conditions
//! hold built-in calls (`exp2(tan(..)) + 0.001 >= ..`, `asin(asin(a))`,
//! `exp(log(y)) != exp2(cos(..))`, `e > tan(atan(e))`, ...). At this tip
//! they all translate and give Mesa's words: the calls of a `!` of one
//! `if`'s condition (b9e80d1e2), a condition's call made ahead of its
//! later constructor statements (f8e9ebbdc) and the constant built-ins of
//! literal arguments folded as Mesa does (snir-constfold) took the shapes
//! that stopped them. "M4 control flow" in tools/mali/snir_deqp.py's
//! `blockers` column is a class of the stage (it has an `if`, a loop or a
//! `discard`, snir/pipeline_tests.rs `BLOCKER_CLASSES`), not a stop.
//!
//! [`EQUAL`] pins the programs that are Mesa's words on the path and in
//! the product; [`OPEN`] would name a program with the first thing that is
//! not Mesa's (a refusal's text, or a stage's first differing word), so a
//! change of either state fails here and the list is updated with it.
//!
//! Each program is a reference pair `tools/mali/testdata/<name>.{vert,frag,
//! expect.json}` of the DEQP_ES2_PROGRAMS harvest (tools/cts/deps.toml),
//! drawn with `tools/mali/deqp_ref.sh <vert> <frag> <prefix> --instrument
//! shim` (Mesa 26.2.1, panfrost on the drm-shim, uniform values on); each
//! `.license` names its dEQP-GLES2 case.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_m4_cf
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The programs (dEQP-GLES2.functional.shaders.random.all_features.<case>)
/// that are Mesa's words on the path.
const EQUAL: &[&str] = &[
    /* fragment.10 */
    "deqp_snir_m4cf_f10",
    /* fragment.32: exp(log(y)) != exp2(cos(..)) in a nested if */
    "deqp_snir_m4cf_f32",
    /* fragment.37: exp2/cos inside an ivec3 ==, exp2(sqrt(a)) > .. log2(i) */
    "deqp_snir_m4cf_f37",
    /* fragment.53 */
    "deqp_snir_m4cf_f53",
    /* vertex.0: sqrt inside an ivec4 constructor of a nested if */
    "deqp_snir_m4cf_v0",
    /* vertex.39: b.bagr.p * asin(asin(a)) in a nested if */
    "deqp_snir_m4cf_v39",
    /* vertex.40: exp2(tan(..)) in two ifs */
    "deqp_snir_m4cf_v40",
    /* vertex.78: exp(..) != log(..) and e > tan(atan(e)) */
    "deqp_snir_m4cf_v78",
    /* vertex.94 */
    "deqp_snir_m4cf_v94",
];

/// The programs that are not yet, each with the start of the first thing
/// that is not Mesa's.
const OPEN: &[(&str, &str)] = &[];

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

/// The first thing of `name` that is not Mesa's on the path, or `None`.
/// The FAU words are the record's (mali::record fills them from the
/// program's layout after the path), not the path's.
fn first_difference(name: &str) -> Option<String> {
    let r = mali_ref::Reference::load(name);
    match program(&r.vs, &r.fs) {
        Ok(pair) => mali_ref::differences(&r, &pair).into_iter().find(|d| !d.contains(": FAU words ours")),
        Err(e) => Some(e),
    }
}

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

#[test]
fn each_equal_m4_cf_program_is_mesa_s_words_on_the_path() {
    let _one = serial();
    let bad: Vec<String> = EQUAL.iter().filter_map(|n| first_difference(n).map(|d| format!("{n}: {d}"))).collect();
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn each_equal_m4_cf_program_is_mesa_s_words_in_the_product() {
    let _one = serial();
    let mut bad = Vec::new();
    for name in EQUAL {
        match mali_ref::outcome(name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the product differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the product refuses: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn each_open_m4_cf_program_stops_where_this_list_says() {
    let _one = serial();
    let mut bad = Vec::new();
    for (name, first) in OPEN {
        match first_difference(name) {
            Some(d) if d.starts_with(first) => {}
            Some(d) => bad.push(format!("{name}: now `{d}` (the list says `{first}`)")),
            None => bad.push(format!("{name}: Mesa's words now: move it to EQUAL")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
