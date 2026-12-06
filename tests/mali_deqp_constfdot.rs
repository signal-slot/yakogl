// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler's constant `fdot` fold against
//! Mesa 26.2.1 references (plan #377, item lower-constop-fdot; the design is
//! `docs/notes/mali-deqp-constop.md` section 14). The constop shape
//! `const_other`: `shaders.invariance.{highp,mediump,lowp}.common_subexpression_{0,3}`,
//! whose second program writes `v_unrelated = vec4(0.0)` in the vertex shader;
//! the link propagates the constant and the fragment shader's
//! `dot(v_unrelated, vec4(1.0))` is an `fdot4` of constants, which NIR folds
//! (nir_fs.rs `fold_fdot16`). The fragment shader is the same in all six
//! cases; the vertex shader differs by precision and constants.
//!
//! References: `deqp_constres_cdot_cse0_highp` and `_cdot_cse3_mediump`
//! (plan #387 constres-refs) and `deqp_res_const_other_{cse0_mediump,
//! cse0_lowp,cse3_highp,cse3_lowp}` (this item), each drawn with
//! `tools/mali/deqp_ref.sh --instrument shim` (G610 drm-shim,
//! `--uniform-values`). The four new pairs are the second program of each
//! case, formatted from `modules/gles2/functional/es2fShaderInvarianceTests.cpp`
//! at VK-GL-CTS 93bca01 (`.license` sidecars).
//!
//! Every reference's fragment program is compared ([`FRAGMENT`]: the pair
//! with the reference's vertex shader replaced by a highp one that writes
//! the same constant varying). Whole pairs that compile byte-equal are in
//! [`MATCHED`] (the two highp cases); the four mediump and lowp ones compile
//! with other vertex words than Mesa's and are pinned in [`VERTEX_DIFFERS`]
//! (`outcomes_pinned`): the mediump and lowp vertex walks, not this shape.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_constfdot
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// Every reference of the shape.
const ALL: &[&str] = &[
    "deqp_constres_cdot_cse0_highp",
    "deqp_constres_cdot_cse3_mediump",
    "deqp_res_const_other_cse0_mediump",
    "deqp_res_const_other_cse0_lowp",
    "deqp_res_const_other_cse3_highp",
    "deqp_res_const_other_cse3_lowp",
];

/// The references whose whole pair compiles byte-equal (each has its test).
const MATCHED: &[&str] = &["deqp_constres_cdot_cse0_highp", "deqp_res_const_other_cse3_highp"];

/// The references whose pair compiles with other vertex words than Mesa's,
/// the fragment program byte-equal ([`fragment`]): the mediump and lowp
/// vertex shaders, which Mesa's lower_precision builds at 16 bits
/// (`V2F32_TO_V2F16`, then `FMA.v2f16`) and the vertex walk builds at fp32.
/// That is the vertex precision work (M3), not this shape.
const VERTEX_DIFFERS: &[&str] = &[
    "deqp_constres_cdot_cse3_mediump",
    "deqp_res_const_other_cse0_mediump",
    "deqp_res_const_other_cse0_lowp",
    "deqp_res_const_other_cse3_lowp",
];

/// A highp vertex shader writing the constant `v_unrelated` of every
/// reference's second program, for the fragment-only compare.
const PLAIN_VS: &str = "attribute highp vec4 a_input;\nvarying mediump vec4 v_unrelated;\nvoid main ()\n{\n    \
                        v_unrelated = vec4(0.0, 0.0, 0.0, 0.0);\n    gl_Position = a_input;\n}\n";

/// `invariance.highp.common_subexpression_0`: both shaders byte-equal. The
/// fragment program is 7 words: the colour from `u_color`'s FAU words and
/// the folded 0.0 lane.
#[test]
fn cse0_highp() {
    mali_ref::assert_matches("deqp_constres_cdot_cse0_highp");
}

/// `invariance.highp.common_subexpression_3`: both shaders byte-equal. The
/// vertex shader's `x * (a + b + c)` keeps Mesa's products of
/// `a_input.xxyx * 0.7` and `a_input.yxyz * 0.7` under the invariant
/// `gl_Position` (nir.rs `Nir::alu`: the inexact distributive rule is not
/// applied in exact arithmetic).
#[test]
fn cse3_highp() {
    mali_ref::assert_matches("deqp_res_const_other_cse3_highp");
}

/// The fragment program of every reference, byte-equal (the fold itself).
#[test]
fn fragment() {
    let mut bad = Vec::new();
    for name in ALL {
        let r = mali_ref::Reference::load(name);
        let pair = mali_ref::compile_pair(PLAIN_VS, &r.fs).unwrap_or_else(|e| panic!("{name}: refused: {e}"));
        bad.extend(
            mali_ref::differences(&r, &pair)
                .into_iter()
                .filter(|d| d.starts_with("fs"))
                .map(|d| format!("{name}: {d}")),
        );
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Each reference of [`VERTEX_DIFFERS`] compiles and differs in the vertex
/// regions only, the lists cover [`ALL`], and each of [`MATCHED`] is
/// byte-equal. One that becomes byte-equal moves to [`MATCHED`] with a test.
#[test]
fn outcomes_pinned() {
    let mut named: Vec<&str> = VERTEX_DIFFERS.iter().chain(MATCHED).copied().collect();
    named.sort();
    let mut all = ALL.to_vec();
    all.sort();
    assert_eq!(all, named, "a reference is neither pinned nor matched here");
    let mut changed = Vec::new();
    for name in VERTEX_DIFFERS {
        let r = mali_ref::Reference::load(name);
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) => {
                let d = mali_ref::differences(&r, &pair);
                if d.is_empty() {
                    changed.push(format!("{name}: now byte-equal; move it to MATCHED"));
                } else if let Some(x) = d.iter().find(|d| !d.starts_with("vs") && !d.starts_with("secondary")) {
                    changed.push(format!("{name}: differs outside the vertex regions: {x}"));
                }
            }
            Err(e) => changed.push(format!("{name}: now refused: {e}")),
        }
    }
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}
