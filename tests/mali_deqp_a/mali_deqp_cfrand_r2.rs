// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_cfrand_r2_*` (plan #435, items
//! cfrand-refs and cfrand-r2-lower): the CONST_FOLD random group R2 of the
//! T6 GLES2 not-pass cases, whose first host refusal was glsl.rs
//! `Tree::neg_products` (`MaliError::ArithConstant`, the `hoist_operand` of
//! a literal-first product). The pairs are verbatim from the `.qpa`
//! (`tools/mali/testdata/deqp_shapes/cfrand_r2_*`); every reference was
//! drawn with `tools/mali/deqp_ref.sh --instrument shim` (Mesa 26.2.1's
//! G610 drm-shim). `tests/mali_ref` does the compare.
//!
//! Every case of the group is one shape: `asin` of a negated literal
//! (`asin(-0.875)`, `asin(-0.5)`, `asin(-0.0)`), whose small-argument arm
//! the front end gives as `fmul(fneg(c), ffma(c * c, 1/6, 1.0))`, the fneg
//! read by the `fabs` and `fsign` of the other arm too, so it could not be
//! moved. The GLSL front end folds the whole built-in call of literals
//! before NIR, and no rule of NIR sees the product; glsl.rs now leaves a
//! negated literal times a constant expression to the walk's folds when
//! the fneg has no place to move (`Tree::const_tree`; a fneg that can move,
//! `-2.0 * cos(0.0)` of deqp_c1_vredchain_rnd_all_features_vertex_52, is
//! moved as before).
//!
//! Past that site the shader NIR path (`cfg(mali_snir)`, the default Mali
//! build) gives Mesa's words for every reference. The old walks
//! (`mali-old-walks`) do for [`LOWERED`] alone: the tests of
//! [`SNIR_LOWERED`] are ignored there, [`REFUSED`] pins the ones the old
//! walks refuse (`mali_ref::unlowered_change`: Mesa's words or a gap,
//! printed), and `trigonometric_vertex_30` compiles to other words.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_a mali_deqp_cfrand_r2::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references this lowering made byte-equal, without the
/// `deqp_cfrand_r2_` prefix.
const LOWERED: &[&str] = &["trigonometric_vertex_34"];

/// The references the shader NIR path (`cfg(mali_snir)`) compiles
/// byte-equal to Mesa's and the old walks do not.
const SNIR_LOWERED: &[&str] = &[
    "all_features_fragment_38",
    "all_features_fragment_79",
    "all_features_vertex_6",
    "trigonometric_fragment_30",
    "trigonometric_fragment_34",
    "trigonometric_vertex_30",
];

/// The references of [`SNIR_LOWERED`] the old walks refuse past the R2
/// site, with their whole `MaliError` message there (printed only). The
/// shader NIR path compiles them.
const REFUSED: &[(&str, &str)] = &[
    /* fragment transcendentals (`sin`, `atan`, `log`, `asin` of computed
     * lanes), or what the walk meets first */
    ("all_features_fragment_38", TEXT_INT),
    ("all_features_fragment_79", TEXT_ARITH),
    ("trigonometric_fragment_30", TEXT_FRAGCOLOR),
    ("trigonometric_fragment_34", TEXT_ARITH),
    /* a constant that is not finite, beside the vertex `if`s */
    ("all_features_vertex_6", TEXT_NONFINITE),
];

const TEXT_ARITH: &str = "Valhall: arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not lowered yet";

const TEXT_INT: &str = "Valhall: an integer or boolean value is not lowered yet";

const TEXT_FRAGCOLOR: &str =
    "Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet";

const TEXT_NONFINITE: &str =
    "Valhall: a constant operation on or to a value that is not a finite normal float is not lowered yet";

/// `v_color = f * vec4(e, d, 1.0, 1) * v_color` with `d = 1.5 *
/// asin(-0.75)` (`random.trigonometric.vertex.34`).
#[test]
fn trigonometric_vertex_34() {
    mali_ref::assert_matches("deqp_cfrand_r2_trigonometric_vertex_34");
}

/// `random.trigonometric.vertex.30`: `ivec2(int(p), asin(-0.875))`; the old
/// walks widen the fp16 value before the conversion, one word more.
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: compiles to other words than Mesa's")]
fn trigonometric_vertex_30() {
    mali_ref::assert_matches("deqp_cfrand_r2_trigonometric_vertex_30");
}

/// `random.all_features.fragment.38`.
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused; pinned by refusals_pinned")]
fn all_features_fragment_38() {
    mali_ref::assert_matches("deqp_cfrand_r2_all_features_fragment_38");
}

/// `random.all_features.fragment.79`.
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused; pinned by refusals_pinned")]
fn all_features_fragment_79() {
    mali_ref::assert_matches("deqp_cfrand_r2_all_features_fragment_79");
}

/// `random.all_features.vertex.6`: vertex `if`s around the kept stores.
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused; pinned by refusals_pinned")]
fn all_features_vertex_6() {
    mali_ref::assert_matches("deqp_cfrand_r2_all_features_vertex_6");
}

/// `random.trigonometric.fragment.30`.
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused; pinned by refusals_pinned")]
fn trigonometric_fragment_30() {
    mali_ref::assert_matches("deqp_cfrand_r2_trigonometric_fragment_30");
}

/// `random.trigonometric.fragment.34`.
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused; pinned by refusals_pinned")]
fn trigonometric_fragment_34() {
    mali_ref::assert_matches("deqp_cfrand_r2_trigonometric_fragment_34");
}

fn on_disk() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir("tools/mali/testdata")
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_prefix("deqp_cfrand_r2_")?.strip_suffix(".expect.json").map(str::to_string))
        .collect();
    v.sort();
    v
}

/// Every `deqp_cfrand_r2_*` reference has an outcome here, its trace is its
/// own and its pair is the `deqp_shapes/cfrand_r2_*` pair; on the old walks
/// each of [`REFUSED`] is refused as a gap or compiles to Mesa's words
/// (printed).
#[test]
fn refusals_pinned() {
    let mut listed: Vec<&str> = LOWERED.iter().chain(SNIR_LOWERED).copied().collect();
    listed.sort_unstable();
    assert_eq!(on_disk(), listed, "a deqp_cfrand_r2_* reference has no outcome here");
    let mut bad = Vec::new();
    for name in &listed {
        let r = mali_ref::Reference::load(&format!("deqp_cfrand_r2_{name}"));
        if !r.json.contains(&format!("\"trace\": \"deqp_cfrand_r2_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_cfrand_r2_{name}.trace"));
        }
        for (src, ext) in [(&r.vs, "vert"), (&r.fs, "frag")] {
            let p = format!("tools/mali/testdata/deqp_shapes/cfrand_r2_{name}.{ext}");
            match std::fs::read_to_string(&p) {
                Ok(s) if s == *src => {}
                Ok(_) => bad.push(format!("{name}: {p} is not the reference's {ext}")),
                Err(e) => bad.push(format!("{p}: {e}")),
            }
        }
    }
    for (name, text) in REFUSED.iter().filter(|_| !cfg!(mali_snir)) {
        let name = format!("deqp_cfrand_r2_{name}");
        bad.extend(mali_ref::unlowered_change(&name, &mali_ref::outcome(&name), mali_ref::Product::Equal, text));
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
