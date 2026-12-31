// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! programs of dEQP-GLES2 `shaders.random` (all_features, basic_expression,
//! comparison_ops, conditionals, exponential, scalar_conversion, swizzle,
//! texture, trigonometric; fixture names `<group>_<stage>_<n>`). They compile
//! to Mesa's words; no test pinned them.
//!
//! The fixtures are `tests/fixtures/mali_snir_pin_random/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the case is named in each `.license`), the
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_pin_random/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_pin_random
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", mali_snir))]
mod mali_ref;

use std::path::PathBuf;

/// Fixture `name` of `tests/fixtures/mali_snir_pin_random/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_pin_random");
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

/// The shader NIR path's own verdict on the program: `ok` or its refusal.
fn path_verdict(vs: &str, fs: &str) -> String {
    use yakogl::shaderc::online::mali::snir::{product, PassError};
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 16 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    match product::compile_program(product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None }, &a) {
        Ok(_) => String::from("ok"),
        Err(PassError::Refused { pass, shape }) => format!("{pass}: {shape}"),
        Err(PassError::Mali(e)) => format!("{e:?}"),
    }
}

/// The shader NIR path takes the program, and through the back end's entry
/// points it is Mesa's words in every region.
fn gives_mesas_words(name: &str) {
    let r = load(name);
    assert_eq!(path_verdict(&r.vs, &r.fs), "ok", "the shader NIR path takes the program");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("the pair is refused: {e}"));
    let d = mali_ref::differences(&r, &pair);
    assert!(d.is_empty(), "differs from its reference:\n{}", d.join("\n"));
}

/// The region of `texture_vertex_41` that is not Mesa's in a `report-es2`
/// build. This is a defect of the old walks, not a rule of ES 2.0:
/// `vs.varying` differs from word 0 (ours `LD_ATTR_IMM.f32 @r0`, Mesa's
/// `S32_TO_F32 r0, u6.w0`), and word 17, an `IADD_IMM`, holds 0x80000000
/// where Mesa's holds 0. `deqp_projw_vs_xyw_swz` (tests/mali_snir/projw.rs)
/// has the same vertex shader and the same defect.
const OLD_WALKS_DEFECT: &[&str] = &["vs.varying:"];

/// [`gives_mesas_words`] of a program whose vertex look-up has an explicit
/// level. In a build that reports ES 2.0 a sampler-state variant remaps that
/// level and the path leaves the program to the old walks (snir/product.rs):
/// there the verdict is that refusal and no other, and the product is still
/// compared with Mesa's words, but for the regions `defect` names.
fn with_a_remapped_level(name: &str, defect: &[&str]) {
    if !cfg!(feature = "report-es2") {
        return gives_mesas_words(name);
    }
    let r = load(name);
    let verdict = path_verdict(&r.vs, &r.fs);
    assert!(
        verdict.contains("a look-up whose level a sampler-state variant remaps (the ES 2.0 magnification switch)"),
        "the shader NIR path leaves the program to the old walks for its remapped level: {verdict}"
    );
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("the pair is refused: {e}"));
    let (known, d): (Vec<String>, Vec<String>) =
        mali_ref::differences(&r, &pair).into_iter().partition(|d| defect.iter().any(|region| d.starts_with(region)));
    assert!(d.is_empty(), "differs from its reference:\n{}", d.join("\n"));
    if known.is_empty() && !defect.is_empty() {
        println!("{name}: equal now: the old walks' defect can go from this test");
    }
}

#[test]
fn all_features_fragment_8() {
    gives_mesas_words("all_features_fragment_8");
}

#[test]
fn all_features_fragment_25() {
    gives_mesas_words("all_features_fragment_25");
}

#[test]
fn all_features_fragment_42() {
    gives_mesas_words("all_features_fragment_42");
}

#[test]
fn all_features_fragment_58() {
    gives_mesas_words("all_features_fragment_58");
}

#[test]
fn all_features_vertex_75() {
    gives_mesas_words("all_features_vertex_75");
}

#[test]
fn all_features_vertex_91() {
    gives_mesas_words("all_features_vertex_91");
}

#[test]
fn basic_expression_combined_8() {
    gives_mesas_words("basic_expression_combined_8");
}

#[test]
fn basic_expression_combined_24() {
    gives_mesas_words("basic_expression_combined_24");
}

#[test]
fn basic_expression_vertex_40() {
    gives_mesas_words("basic_expression_vertex_40");
}

#[test]
fn basic_expression_fragment_58() {
    gives_mesas_words("basic_expression_fragment_58");
}

#[test]
fn basic_expression_fragment_75() {
    gives_mesas_words("basic_expression_fragment_75");
}

#[test]
fn basic_expression_fragment_91() {
    gives_mesas_words("basic_expression_fragment_91");
}

#[test]
fn comparison_ops_fragment_3() {
    gives_mesas_words("comparison_ops_fragment_3");
}

#[test]
fn comparison_ops_vertex_9() {
    gives_mesas_words("comparison_ops_vertex_9");
}

#[test]
fn comparison_ops_vertex_16() {
    gives_mesas_words("comparison_ops_vertex_16");
}

#[test]
fn comparison_ops_vertex_23() {
    gives_mesas_words("comparison_ops_vertex_23");
}

#[test]
fn comparison_ops_fragment_31() {
    gives_mesas_words("comparison_ops_fragment_31");
}

#[test]
fn comparison_ops_fragment_39() {
    gives_mesas_words("comparison_ops_fragment_39");
}

#[test]
fn comparison_ops_fragment_46() {
    gives_mesas_words("comparison_ops_fragment_46");
}

#[test]
fn conditionals_fragment_7() {
    gives_mesas_words("conditionals_fragment_7");
}

#[test]
fn conditionals_combined_21() {
    gives_mesas_words("conditionals_combined_21");
}

#[test]
fn conditionals_vertex_34() {
    gives_mesas_words("conditionals_vertex_34");
}

#[test]
fn conditionals_fragment_49() {
    gives_mesas_words("conditionals_fragment_49");
}

#[test]
fn conditionals_vertex_63() {
    gives_mesas_words("conditionals_vertex_63");
}

#[test]
fn conditionals_vertex_77() {
    gives_mesas_words("conditionals_vertex_77");
}

#[test]
fn conditionals_vertex_92() {
    gives_mesas_words("conditionals_vertex_92");
}

#[test]
fn exponential_fragment_7() {
    gives_mesas_words("exponential_fragment_7");
}

#[test]
fn exponential_fragment_21() {
    gives_mesas_words("exponential_fragment_21");
}

#[test]
fn exponential_vertex_35() {
    gives_mesas_words("exponential_vertex_35");
}

#[test]
fn exponential_vertex_49() {
    gives_mesas_words("exponential_vertex_49");
}

#[test]
fn exponential_fragment_64() {
    gives_mesas_words("exponential_fragment_64");
}

#[test]
fn exponential_fragment_78() {
    gives_mesas_words("exponential_fragment_78");
}

#[test]
fn exponential_vertex_92() {
    gives_mesas_words("exponential_vertex_92");
}

#[test]
fn scalar_conversion_fragment_8() {
    gives_mesas_words("scalar_conversion_fragment_8");
}

#[test]
fn scalar_conversion_combined_24() {
    gives_mesas_words("scalar_conversion_combined_24");
}

#[test]
fn scalar_conversion_fragment_39() {
    gives_mesas_words("scalar_conversion_fragment_39");
}

#[test]
fn scalar_conversion_vertex_52() {
    gives_mesas_words("scalar_conversion_vertex_52");
}

#[test]
fn scalar_conversion_fragment_66() {
    gives_mesas_words("scalar_conversion_fragment_66");
}

#[test]
fn scalar_conversion_vertex_79() {
    gives_mesas_words("scalar_conversion_vertex_79");
}

#[test]
fn scalar_conversion_fragment_93() {
    gives_mesas_words("scalar_conversion_fragment_93");
}

#[test]
fn swizzle_fragment_3() {
    gives_mesas_words("swizzle_fragment_3");
}

#[test]
fn swizzle_vertex_10() {
    gives_mesas_words("swizzle_vertex_10");
}

#[test]
fn swizzle_fragment_18() {
    gives_mesas_words("swizzle_fragment_18");
}

#[test]
fn swizzle_fragment_26() {
    gives_mesas_words("swizzle_fragment_26");
}

#[test]
fn swizzle_fragment_33() {
    gives_mesas_words("swizzle_fragment_33");
}

#[test]
fn swizzle_vertex_39() {
    gives_mesas_words("swizzle_vertex_39");
}

#[test]
fn swizzle_fragment_46() {
    gives_mesas_words("swizzle_fragment_46");
}

#[test]
fn texture_vertex_7() {
    with_a_remapped_level("texture_vertex_7", &[]);
}

#[test]
fn texture_fragment_23() {
    gives_mesas_words("texture_fragment_23");
}

#[test]
fn texture_vertex_41() {
    with_a_remapped_level("texture_vertex_41", OLD_WALKS_DEFECT);
}

#[test]
fn texture_fragment_68() {
    gives_mesas_words("texture_fragment_68");
}

#[test]
fn texture_fragment_101() {
    gives_mesas_words("texture_fragment_101");
}

#[test]
fn texture_fragment_133() {
    gives_mesas_words("texture_fragment_133");
}

#[test]
fn trigonometric_vertex_6() {
    gives_mesas_words("trigonometric_vertex_6");
}

#[test]
fn trigonometric_fragment_22() {
    gives_mesas_words("trigonometric_fragment_22");
}

#[test]
fn trigonometric_fragment_36() {
    gives_mesas_words("trigonometric_fragment_36");
}

#[test]
fn trigonometric_fragment_49() {
    gives_mesas_words("trigonometric_fragment_49");
}

#[test]
fn trigonometric_vertex_63() {
    gives_mesas_words("trigonometric_vertex_63");
}

#[test]
fn trigonometric_vertex_77() {
    gives_mesas_words("trigonometric_vertex_77");
}

#[test]
fn trigonometric_vertex_90() {
    gives_mesas_words("trigonometric_vertex_90");
}
