// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_cfoldr1_*` (plan #435, items
//! cfold-random-design and cfold-rand-r1): the CONST_FOLD random group R1
//! of the T6 GLES2 not-pass cases, whose first host refusal is the
//! constant-product fold of a vertex shader with a mediump value
//! (`MaliError::ArithConstant` where `Nir::alu` meets `medium_build`). The
//! pairs are verbatim from the `.qpa` of `tools/mali/deqp-host-measure.sh`
//! at VK-GL-CTS 93bca01 (`tools/mali/testdata/deqp_shapes/cfoldr1_*`);
//! every reference was drawn with `tools/mali/deqp_ref.sh --instrument
//! shim` (Mesa 26.2.1's G610 drm-shim). `tests/mali_ref` does the compare.
//!
//! The lowered shapes store a highp tree into the mediump varying
//! `v_color`: the store was the shader's only mediump value, and Mesa
//! computes the tree at fp32 and folds its constant products there
//! (`alu_sized::vs_medium_tree`). The references of [`SNIR_LOWERED`] have a
//! tree Mesa computes at 16 bits, or go on to another gap on the old walks:
//! the shader NIR path (`cfg(mali_snir)`, the default Mali build) gives
//! Mesa's words for them and their tests run there. On the old walks
//! (`mali-old-walks`) their tests are ignored: [`REFUSED`] pins the one the
//! old walks refuse (`mali_ref::refusal_change` prints a refusal that moves
//! or a byte-equal compile, and fails other words), and the others compile to
//! other words than Mesa's.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_a mali_deqp_cfold_r1::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references this lowering made byte-equal, without the
/// `deqp_cfoldr1_` prefix.
const LOWERED: &[&str] = &["cmp_vs17", "cmp_vs6", "expr_vs48", "scalconv_comb38", "scalconv_vs17", "scalconv_vs74"];

/// The references the shader NIR path (`cfg(mali_snir)`) compiles
/// byte-equal to Mesa's and the old walks do not.
const SNIR_LOWERED: &[&str] = &["expr_vs78", "scalconv_vs85", "inv_highp_loop4", "trig_vs82"];

/// The references of [`SNIR_LOWERED`] the old walks refuse, with their
/// whole `MaliError` message. The shader NIR path compiles them.
const REFUSED: &[(&str, &str)] = &[
    /* `uniform mediump` read in the folded tree: Mesa's words differ from
     * the fp32 fold (measured with the uniform left out of the gate) */
    ("expr_vs78", TEXT_CPROD),
];

const TEXT_CPROD: &str = "Valhall: a constant product in a shape Mesa's algebraic rules move or fold (a constant times a product with a constant, a negation of a negation, a constant in a fused multiply-add) is not lowered yet";

/// `e * d * vec4(...)` into `v_color`, overwritten after
/// (`random.comparison_ops.vertex.17`).
#[test]
fn cmp_vs17() {
    mali_ref::assert_matches("deqp_cfoldr1_cmp_vs17");
}

/// `random.comparison_ops.vertex.6` (the same program as
/// `random.scalar_conversion.vertex.6`).
#[test]
fn cmp_vs6() {
    mali_ref::assert_matches("deqp_cfoldr1_cmp_vs6");
}

/// `v_color = d * c * vec4(-0.25, b, a, a)` with `d` a constant
/// (`random.basic_expression.vertex.48`).
#[test]
fn expr_vs48() {
    mali_ref::assert_matches("deqp_cfoldr1_expr_vs48");
}

/// `random.scalar_conversion.combined.38`.
#[test]
fn scalconv_comb38() {
    mali_ref::assert_matches("deqp_cfoldr1_scalconv_comb38");
}

/// `random.scalar_conversion.vertex.17`: the folded tree is dead.
#[test]
fn scalconv_vs17() {
    mali_ref::assert_matches("deqp_cfoldr1_scalconv_vs17");
}

/// `random.scalar_conversion.vertex.74`.
#[test]
fn scalconv_vs74() {
    mali_ref::assert_matches("deqp_cfoldr1_scalconv_vs74");
}

/// `random.basic_expression.vertex.78`: a `uniform mediump` in the folded tree.
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused; pinned by refusals_pinned")]
fn expr_vs78() {
    mali_ref::assert_matches("deqp_cfoldr1_expr_vs78");
}

/// `random.scalar_conversion.vertex.85`: a mediump tree beside the folded product.
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: compiles to other words than Mesa's")]
fn scalconv_vs85() {
    mali_ref::assert_matches("deqp_cfoldr1_scalconv_vs85");
}

/// `invariance.highp.loop_4`: `v_unrelated * 1.3`, a mediump tree.
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: compiles to other words than Mesa's")]
fn inv_highp_loop4() {
    mali_ref::assert_matches("deqp_cfoldr1_inv_highp_loop4");
}

/// `random.trigonometric.vertex.82`: `atan` of a vec4 past the fold.
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: compiles to other words than Mesa's")]
fn trig_vs82() {
    mali_ref::assert_matches("deqp_cfoldr1_trig_vs82");
}

fn on_disk() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir("tools/mali/testdata")
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_prefix("deqp_cfoldr1_")?.strip_suffix(".expect.json").map(str::to_string))
        .collect();
    v.sort();
    v
}

/// Every `deqp_cfoldr1_*` reference has an outcome here, its trace is its
/// own and its pair is the `deqp_shapes/cfoldr1_*` pair; on the old walks
/// each of [`REFUSED`] is refused with its text or compiles to Mesa's words
/// (printed).
#[test]
fn refusals_pinned() {
    let mut listed: Vec<&str> = LOWERED.iter().chain(SNIR_LOWERED).copied().collect();
    listed.sort_unstable();
    assert_eq!(on_disk(), listed, "a deqp_cfoldr1_* reference has no outcome here");
    let mut bad = Vec::new();
    for name in &listed {
        let r = mali_ref::Reference::load(&format!("deqp_cfoldr1_{name}"));
        if !r.json.contains(&format!("\"trace\": \"deqp_cfoldr1_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_cfoldr1_{name}.trace"));
        }
        for (src, ext) in [(&r.vs, "vert"), (&r.fs, "frag")] {
            let p = format!("tools/mali/testdata/deqp_shapes/cfoldr1_{name}.{ext}");
            match std::fs::read_to_string(&p) {
                Ok(s) if s == *src => {}
                Ok(_) => bad.push(format!("{name}: {p} is not the reference's {ext}")),
                Err(e) => bad.push(format!("{p}: {e}")),
            }
        }
    }
    for (name, text) in REFUSED.iter().filter(|_| !cfg!(mali_snir)) {
        bad.extend(mali_ref::refusal_change(&format!("deqp_cfoldr1_{name}"), text));
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
