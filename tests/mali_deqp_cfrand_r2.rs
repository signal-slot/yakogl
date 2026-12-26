// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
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
//! Past that site the references compile byte-equal ([`LOWERED`]), compile
//! with other words than Mesa's ([`DIFFERS`]) or stop at another gap
//! ([`REFUSED`]). Those two lists are checked by
//! `mali_ref::unlowered_change`: Mesa's words or a gap (printed), other
//! words only for [`DIFFERS`].
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_cfrand_r2
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references this lowering made byte-equal, without the
/// `deqp_cfrand_r2_` prefix.
const LOWERED: &[&str] = &["trigonometric_vertex_34"];

/// The references that compile with other words than Mesa's, and what
/// differs.
const DIFFERS: &[(&str, &str)] = &[
    /* `int(l)` of a mediump uniform: Mesa converts the fp16 value to an
     * integer at once (`F16_TO_S32.rtz`), ours widens it first
     * (`F16_TO_F32`, `F32_TO_S32.rtz`), one word more in vs.varying; not a
     * glsl.rs shape */
    ("trigonometric_vertex_30", "vs.varying: 42 words ours, 41 reference"),
];

/// Every reference still refused past the R2 site, with its whole
/// `MaliError` message when written (printed only).
const REFUSED: &[(&str, &str)] = &[
    /* fragment transcendentals (`sin`, `atan`, `log`, `asin` of computed
     * lanes) */
    ("all_features_fragment_38", TEXT_ARITH),
    ("all_features_fragment_79", TEXT_ARITH),
    ("trigonometric_fragment_30", TEXT_ARITH),
    ("trigonometric_fragment_34", TEXT_ARITH),
    /* vertex `if`s around the kept stores */
    ("all_features_vertex_6", TEXT_CFLOW),
];

const TEXT_ARITH: &str = "Valhall: arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not lowered yet";

const TEXT_CFLOW: &str = "Valhall: control flow (if, a loop, a return before the end) is not lowered yet";

/// `v_color = f * vec4(e, d, 1.0, 1) * v_color` with `d = 1.5 *
/// asin(-0.75)` (`random.trigonometric.vertex.34`).
#[test]
fn trigonometric_vertex_34() {
    mali_ref::assert_matches("deqp_cfrand_r2_trigonometric_vertex_34");
}

/// `random.trigonometric.vertex.30`: `ivec2(int(p), asin(-0.875))`
/// compiled with the words [`DIFFERS`] says when written, or Mesa's, or
/// refused as a gap.
#[test]
fn trigonometric_vertex_30_differs() {
    for (name, first) in DIFFERS {
        let name = format!("deqp_cfrand_r2_{name}");
        mali_ref::assert_unlowered(&name, &mali_ref::outcome(&name), mali_ref::Product::Differs, first);
    }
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
/// own and its pair is the `deqp_shapes/cfrand_r2_*` pair; each of
/// [`REFUSED`] is refused as a gap or compiles to Mesa's words (printed).
#[test]
fn refusals_pinned() {
    let mut listed: Vec<&str> =
        LOWERED.iter().copied().chain(DIFFERS.iter().map(|(n, _)| *n)).chain(REFUSED.iter().map(|(n, _)| *n)).collect();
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
    for (name, text) in REFUSED {
        let name = format!("deqp_cfrand_r2_{name}");
        bad.extend(mali_ref::unlowered_change(&name, &mali_ref::outcome(&name), mali_ref::Product::Equal, text));
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
