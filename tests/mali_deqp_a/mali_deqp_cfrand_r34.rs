// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_cfrand_r3_*` and `deqp_cfrand_r4_*`
//! (plan #435, items cfrand-refs and cfrand-r34-lower): the CONST_FOLD
//! random groups R3 and R4 of the T6 GLES2 not-pass cases. The first host
//! refusal of each was in glsl.rs (`MaliError::ArithConstant`): for R3 the
//! mixed-width swap of `Tree::reassociate_constant`, for R4
//! `Tree::neg_chain`. The pairs are verbatim from the `.qpa`
//! (`tools/mali/testdata/deqp_shapes/cfrand_r3_*`, `cfrand_r4_*`); every
//! reference was drawn with `tools/mali/deqp_ref.sh --instrument shim`
//! (Mesa 26.2.1's G610 drm-shim). `tests/mali_ref` does the compare.
//!
//! Both groups are constant expressions the GLSL front end folds whole
//! before `do_algebraic` and NIR see them (ast_to_hir.cpp:4793-4873: a
//! global's initializer, a `const` variable):
//!
//! - R3, `exp(asin(0.0) * 1.25)` and `exp(-0.5 * e)` of a `const float e`:
//!   `exp`'s `x * log2(e)` read in a vector over a scalar product. glsl.rs
//!   now leaves such a tree whole (`Tree::const_tree`, which reads a local
//!   through its one store, `Tree::const_store`) instead of refusing the
//!   swap.
//! - R4, a negated literal times a product of a constant expression that
//!   is not of literals alone (`float(-16.0) * float(1) * sqrt(1.0) *
//!   (-1.25)`, `-3.75 * tan(vec2(-1, 0.5) * vec2(0, -1.25)).t`): glsl.rs
//!   now folds it to its literal (`Tree::fold_glsl_const`, GLSL's division
//!   for `tan`'s `sin / cos`), as it folds an `asin` of a negated literal
//!   (cfrand R2) once every lane folds.
//!
//! Past those sites the shader NIR path (`cfg(mali_snir)`, the default
//! Mali build) gives Mesa's words for every reference and their tests run
//! there. The old walks (`mali-old-walks`) do not, and the tests are ignored
//! there: [`REFUSED`] pins the ones the old walks refuse at a later gap
//! (`mali_ref::refusal_change` prints a refusal that moves or a byte-equal
//! compile, and fails other words),
//! and `r4_all_features_vertex_77` compiles to other words.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_a mali_deqp_cfrand_r34::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references, without the `deqp_cfrand_` prefix: the shader NIR path
/// (`cfg(mali_snir)`) compiles each byte-equal to Mesa's, the old walks
/// none.
const SNIR_LOWERED: &[&str] = &[
    "r3_all_features_vertex_17",
    "r3_all_features_vertex_94",
    "r4_all_features_fragment_48",
    "r4_all_features_vertex_77",
];

/// The references the old walks refuse past the R3/R4 site, with their
/// whole `MaliError` message there. The shader NIR path compiles them.
const REFUSED: &[(&str, &str)] = &[
    /* the nested `if`s around the kept stores */
    ("r3_all_features_vertex_17", TEXT_CFLOW),
    /* vertex transcendentals of computed values (`tan(asin(v_color))`,
     * `log2(s)` beside the `if`s) */
    ("r3_all_features_vertex_94", TEXT_ARITH),
    /* the colour's lanes from the block's `texture2DProj` and computed
     * values */
    ("r4_all_features_fragment_48", TEXT_FRAGCOLOR),
];

const TEXT_ARITH: &str = "Valhall: arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not lowered yet";

const TEXT_CFLOW: &str = "Valhall: control flow (if, a loop, a return before the end) is not lowered yet";

const TEXT_FRAGCOLOR: &str =
    "Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet";

/// `random.all_features.vertex.17`: nested `if`s around the kept stores.
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused; pinned by refusals_pinned")]
fn r3_all_features_vertex_17() {
    mali_ref::assert_matches("deqp_cfrand_r3_all_features_vertex_17");
}

/// `random.all_features.vertex.94`: `tan(asin(v_color))`, `log2(s)` and `if`s.
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused; pinned by refusals_pinned")]
fn r3_all_features_vertex_94() {
    mali_ref::assert_matches("deqp_cfrand_r3_all_features_vertex_94");
}

/// `random.all_features.fragment.48`: the colour's lanes from a `texture2DProj`
/// and computed values.
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused; pinned by refusals_pinned")]
fn r4_all_features_fragment_48() {
    mali_ref::assert_matches("deqp_cfrand_r4_all_features_fragment_48");
}

/// `random.all_features.vertex.77`; the old walks fold `exp(float(ae) * -0.5)`
/// one ulp apart and leave `exp` of a `float()` of a compare a select.
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: compiles to other words than Mesa's")]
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

/// Every `deqp_cfrand_r3_*` and `deqp_cfrand_r4_*` reference has an
/// outcome here, its trace is its own and its pair is the
/// `deqp_shapes/cfrand_*` pair; on the old walks each of [`REFUSED`] is
/// refused with its text or compiles to Mesa's words (printed).
#[test]
fn refusals_pinned() {
    let mut listed = SNIR_LOWERED.to_vec();
    listed.sort_unstable();
    assert_eq!(on_disk(), listed, "a deqp_cfrand_r3_*/r4_* reference has no outcome here");
    let mut bad = Vec::new();
    for name in &listed {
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
    for (name, text) in REFUSED.iter().filter(|_| !cfg!(mali_snir)) {
        bad.extend(mali_ref::refusal_change(&format!("deqp_cfrand_{name}"), text));
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// No reference of the groups stops at a glsl.rs constant-product refusal
/// any more: the sites this lowering lifted stay lifted.
#[test]
fn past_the_glsl_sites() {
    const ARITH_CONSTANT: &str = "Valhall: a constant product in a shape Mesa's algebraic rules move or fold";
    for name in on_disk() {
        if let Err(e) = mali_ref::outcome(&format!("deqp_cfrand_{name}")) {
            assert!(!e.starts_with(ARITH_CONSTANT), "{name}: refused at a constant product again: {e}");
        }
    }
}
