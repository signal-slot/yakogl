// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The dEQP-GLES2 programs of the `deqp_gcfold_*` references (constant
//! built-ins of literal arguments, tests/mali_glsl_constfold.rs on the old
//! path) on the Mali's shader NIR path (feature `mali-shader-nir`,
//! src/shaderc/online/mali/snir/, issue #11251, docs/notes/mali-shader-nir.md);
//! plan #494 item snir-constfold.
//!
//! The path folds a built-in call of constant arguments where Mesa's GLSL
//! front end does (ast_function.cpp:656-665), with glibc's bits for the
//! functions Mesa takes from libm (nir/glsl_const.rs `fold`,
//! nir/fold_libm.rs), so the `trig_*`, `nested_builtin_funcs_fragment` and
//! `rnd_trigonometric_fragment_6` programs are Mesa's words with no change
//! of this item.
//!
//! `random.all_features.{fragment,combined}.8` stopped in glsl_const
//! (`reassociation`) on `n * float(-0.5) * (float(m)) * m`, `m` a `const
//! float`: GLSL's `reassociate_constant` takes the variable's read for a
//! constant (its `constant_expression_value`) and moves it, where
//! `glsl::passes_nir` moves literals only. glsl_const.rs `reassociated` now
//! makes such a read, in a sum or product that `reassociate_constant`
//! walks, the literal of the variable's value, as `reassociated_int` does
//! for an integer's; both programs are Mesa's words in both stages.
//!
//! `random.all_features.{fragment,combined}.83` (a swizzle of a constant
//! in a 16-bit tree) and `random.trigonometric.combined.6` (an assignment
//! of a call nothing reads, in its vertex shader) stopped outside the
//! constant fold; 0e9df86a5 (snir-stmt-misc) lowered both shapes, and the
//! three programs are Mesa's words too. No program is left refused; the
//! REFUSED list stays for a reference that may be added.
//!
//! The references are tests/mali_glsl_constfold.rs's
//! (`tools/mali/testdata/deqp_gcfold_*`, Mesa 26.2.1's drm-shim), reused.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_constfold
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::product;

const PREFIX: &str = "deqp_gcfold_";

/// The programs the path compiles to Mesa's words.
const EQUAL: &[&str] = &[
    "nested_builtin_funcs_fragment",
    "rnd_all_features_combined_8",
    "rnd_all_features_combined_83",
    "rnd_all_features_fragment_8",
    "rnd_all_features_fragment_83",
    "rnd_trigonometric_combined_6",
    "rnd_trigonometric_fragment_6",
    "trig_cos_float_fragment",
    "trig_cos_vec2_fragment",
    "trig_cos_vec3_fragment",
    "trig_cos_vec4_fragment",
    "trig_sin_float_fragment",
    "trig_sin_vec2_fragment",
    "trig_sin_vec3_fragment",
    "trig_sin_vec4_fragment",
    "trig_tan_float_fragment",
    "trig_tan_vec2_fragment",
    "trig_tan_vec3_fragment",
    "trig_tan_vec4_fragment",
];

/// The programs the path still refuses, each with its stop when written
/// (printed only; a refusal must be a gap, its text is not compared).
const REFUSED: &[(&str, &str)] = &[];

/// The path's program of `vs` and `fs`, or its refusal's text.
fn program(vs: &str, fs: &str) -> Result<mali_ref::Pair, String> {
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 64 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    let src = product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None };
    let p = match product::compile_program(src, &a) {
        Ok(p) => p,
        Err(e) => return Err(mali_ref::path_refusal(e)),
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

/// Every `deqp_gcfold_*` reference is listed once.
#[test]
fn every_reference_is_listed() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{dir}: {e}"))
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| Some(n.strip_prefix(PREFIX)?.strip_suffix(".expect.json")?.to_string()))
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> = EQUAL.iter().chain(REFUSED.iter().map(|(n, _)| n)).map(|n| n.to_string()).collect();
    listed.sort();
    assert_eq!(listed, on_disk, "the lists and the references differ");
}

#[test]
fn equal_programs_are_mesa_s_words_on_the_path() {
    let _one = serial();
    let mut bad = Vec::new();
    for n in EQUAL {
        let name = format!("{PREFIX}{n}");
        let r = mali_ref::Reference::load(&name);
        match program(&r.vs, &r.fs) {
            Err(e) => bad.push(format!("{name}: the path refuses: {e}")),
            Ok(pair) => {
                let d: Vec<String> =
                    mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect();
                if !d.is_empty() {
                    bad.push(format!("{name}: the path differs:\n  {}", d.join("\n  ")));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn equal_programs_are_mesa_s_words_in_the_product() {
    let _one = serial();
    let mut bad = Vec::new();
    for n in EQUAL {
        let name = format!("{PREFIX}{n}");
        match mali_ref::outcome(&name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the product differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the product refuses: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn refused_programs_are_mesa_s_words_or_a_gap() {
    let _one = serial();
    let mut bad = Vec::new();
    for (n, stop) in REFUSED {
        let name = format!("{PREFIX}{n}");
        let r = mali_ref::Reference::load(&name);
        let got = program(&r.vs, &r.fs).map(|pair| {
            mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect()
        });
        bad.extend(mali_ref::unlowered_change(&name, &got, mali_ref::Product::Equal, stop));
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
