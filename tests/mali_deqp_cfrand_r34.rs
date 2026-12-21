// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_cfrand_r3_*` and `deqp_cfrand_r4_*`
//! (plan #435, items cfrand-refs and cfrand-r34-lower): the CONST_FOLD
//! random groups R3 and R4 of the T6 GLES2 not-pass cases. The pairs are
//! verbatim from the `.qpa` (`tools/mali/testdata/deqp_shapes/cfrand_r3_*`,
//! `cfrand_r4_*`); every reference was drawn with `tools/mali/deqp_ref.sh
//! --instrument shim` (Mesa 26.2.1's G610 drm-shim). `tests/mali_ref` does
//! the compare.
//!
//! The first host refusal of each was in glsl.rs (`MaliError::ArithConstant`):
//! for R3 the mixed-width swap of `Tree::reassociate_constant`, for R4
//! `Tree::neg_chain`. Both are constant expressions the GLSL front end folds
//! whole before `do_algebraic` and NIR see them (ast_to_hir.cpp:4793-4873):
//!
//! - R3, `exp(asin(0.0) * 1.25)` and `exp(-0.5 * e)` of a `const float e`:
//!   `exp`'s `x * log2(e)` read in a vector over a scalar product. glsl.rs
//!   leaves such a tree whole (`Tree::const_tree`, which reads a local
//!   through its one store, `Tree::const_store`) instead of refusing the
//!   swap.
//! - R4, a negated literal times a product of a constant expression that
//!   is not of literals alone (`float(-16.0) * float(1) * sqrt(1.0) *
//!   (-1.25)`, `-3.75 * tan(vec2(-1, 0.5) * vec2(0, -1.25)).t`): glsl.rs
//!   folds it to its literal (`Tree::fold_glsl_const`, GLSL's division for
//!   `tan`'s `sin / cos`) once every lane folds.
//!
//! [`past_the_glsl_sites`] holds those sites lifted. Each reference has its
//! own byte-compare (`mali_ref::assert_matches`); the ones whose program is
//! not Mesa's yet are `#[ignore]`d with what stands between them and
//! Mesa's words, so a lowering that reaches one takes its `ignore` away
//! (`cargo test ... -- --ignored` runs them). None of those blockers is a
//! glsl.rs constant product.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_cfrand_r34
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// Every reference of the groups, without the `deqp_cfrand_` prefix; each
/// has its `assert_matches` test below.
const ALL: &[&str] = &[
    "r3_all_features_vertex_17",
    "r3_all_features_vertex_94",
    "r4_all_features_fragment_48",
    "r4_all_features_vertex_77",
];

/// `random.all_features.vertex.17`: `const float k = ... * exp(asin(0.0)
/// * 1.25)`, read under two nested `if`s.
#[test]
#[ignore = "not Mesa's words yet: the vertex shader's nested ifs (old path: control flow not lowered; shader NIR path: glsl_to_nir refuses the call to atan, Mesa's body not translated, S10c)"]
fn r3_all_features_vertex_17() {
    mali_ref::assert_matches("deqp_cfrand_r3_all_features_vertex_17");
}

/// `random.all_features.vertex.94`: `exp(float(-0.5) * (e))` of `const
/// float e = sqrt(..).p`.
#[test]
#[ignore = "not Mesa's words yet: vertex transcendentals of computed values, tan(asin(v_color)), log2 beside the ifs (old path: arithmetic not lowered; shader NIR path: glsl_to_nir refuses the call to atan, S10c)"]
fn r3_all_features_vertex_94() {
    mali_ref::assert_matches("deqp_cfrand_r3_all_features_vertex_94");
}

/// `random.all_features.fragment.48`: `const float ab = float(-16.0) *
/// float(1) * sqrt(1.0) * (-1.25) * ..`.
#[test]
#[ignore = "not Mesa's words yet: gl_FragColor from texture2DProj after computed lanes (old path: a gl_FragColor lane not lowered; shader NIR path: glsl_to_nir refuses an assignment to a variable nothing reads, of a call)"]
fn r4_all_features_fragment_48() {
    mali_ref::assert_matches("deqp_cfrand_r4_all_features_fragment_48");
}

/// `random.all_features.vertex.77`: `float ae = -3.75 * tan(..).t`, read
/// by `exp(float(ae) * -0.5)`.
#[test]
#[ignore = "not Mesa's words yet: old path compiles but folds exp(float(ae) * -0.5) as expf (0x3E845CB2), where NIR folds fexp2(x * log2e) (0x3E845CB3), and keeps exp of float(compare) as CSEL then FEXP where Mesa moves it into the select's constant arms; shader NIR path: glsl_to_nir refuses an assignment to a variable nothing reads, of a call"]
fn r4_all_features_vertex_77() {
    mali_ref::assert_matches("deqp_cfrand_r4_all_features_vertex_77");
}

/// The `deqp_cfrand_r3_*` and `deqp_cfrand_r4_*` references on disk,
/// without the `deqp_cfrand_` prefix.
fn on_disk() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir("tools/mali/testdata")
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_prefix("deqp_cfrand_")?.strip_suffix(".expect.json").map(str::to_string))
        .filter(|n| n.starts_with("r3_") || n.starts_with("r4_"))
        .collect();
    v.sort();
    v
}

/// Every `deqp_cfrand_r3_*` and `deqp_cfrand_r4_*` reference on disk is in
/// [`ALL`] (so it has its byte-compare), its trace is its own and its pair
/// is the `deqp_shapes/cfrand_*` pair.
#[test]
fn every_reference_has_its_compare() {
    let mut all: Vec<&str> = ALL.to_vec();
    all.sort_unstable();
    assert_eq!(on_disk(), all, "a deqp_cfrand_r3_*/r4_* reference has no assert_matches test here");
    let mut bad = Vec::new();
    for name in ALL {
        let r = mali_ref::Reference::load(&format!("deqp_cfrand_{name}"));
        if !r.json.contains(&format!("\"trace\": \"deqp_cfrand_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_cfrand_{name}.trace"));
        }
        for (src, ext) in [(&r.vs, "vert"), (&r.fs, "frag")] {
            let p = format!("tools/mali/testdata/deqp_shapes/cfrand_{name}.{ext}");
            match std::fs::read_to_string(&p) {
                Ok(s) if s == *src => {}
                Ok(_) => bad.push(format!("{p} is not the reference's {ext}")),
                Err(e) => bad.push(format!("{p}: {e}")),
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// No reference of the groups stops at a glsl.rs constant-product refusal
/// any more: the sites this lowering lifted stay lifted.
#[test]
fn past_the_glsl_sites() {
    const ARITH_CONSTANT: &str = "Valhall: a constant product in a shape Mesa's algebraic rules move or fold";
    for name in ALL {
        if let Err(e) = mali_ref::outcome(&format!("deqp_cfrand_{name}")) {
            assert!(!e.starts_with(ARITH_CONSTANT), "{name}: refused at a constant product again: {e}");
        }
    }
}
