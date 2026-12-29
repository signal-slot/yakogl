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
//! three programs are Mesa's words too.
//!
//! A `deqp_gcfold_*` reference that [`EQUAL`] does not name is Mesa's words
//! or refused as a gap (`mali_ref::unlisted_changes`).
//!
//! The references are tests/mali_glsl_constfold.rs's
//! (`tools/mali/testdata/deqp_gcfold_*`, Mesa 26.2.1's drm-shim), reused.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_constfold
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
use crate::mali_ref;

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

/// The path's differences from Mesa's words, the FAU words left out.
fn path_differences(name: &str) -> mali_ref::Outcome {
    let r = mali_ref::Reference::load(name);
    let pair = program(&r.vs, &r.fs)?;
    Ok(mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect())
}

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> yakogl::shaderc::online::store::Serial {
    yakogl::shaderc::online::store::test_lock()
}

#[test]
fn equal_programs_are_mesa_s_words_on_the_path() {
    let _one = serial();
    let mut bad = Vec::new();
    for n in EQUAL {
        let name = format!("{PREFIX}{n}");
        match path_differences(&name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the path differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the path refuses: {e}")),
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

/// A `deqp_gcfold_*` reference that [`EQUAL`] does not name is Mesa's words
/// or refused as a gap, on the path and in the product.
#[test]
fn each_unlisted_reference_is_mesa_s_words_or_a_gap() {
    let _one = serial();
    let bad = mali_ref::unlisted_changes(PREFIX, EQUAL, &[], path_differences, mali_ref::outcome);
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
