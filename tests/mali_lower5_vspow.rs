// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A highp vertex `pow(a, 2.0)` on the Mali (plan #367 lower-train-5, the
//! family VS_POW2 of glmark2 jellyfish vs 08a2's light falloff), against the
//! Mesa 26.2.1 drm-shim references `tools/mali/testdata/gm2_vspow_1..4`
//! (docs/notes/mali-lower5-vspow.md).
//!
//! `nir_opt_algebraic.py:1883` rewrites `fpow(a, 2.0)` to `fmul(a, a)`; the
//! front end's `exp2(log2(a) * 2.0)` (nir.rs, the `Fexp2` arm) is that
//! product, fused with its reader as any other product is.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_lower5_vspow
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

const ALGEBRAIC: &str = "a shape Mesa's algebraic rules rewrite without a reference";

/// jellyfish's falloff: `pow(max(1.0 - distance(lp, p) / r, 0.0), 2.0)`
/// times an attribute's lanes.
#[test]
fn gm2_vspow_1_matches_its_reference() {
    mali_ref::assert_matches("gm2_vspow_1");
}

/// `pow(pos.y, 2.0) + k`: the product fused into the sum's `FMA.f32`.
#[test]
fn gm2_vspow_2_matches_its_reference() {
    mali_ref::assert_matches("gm2_vspow_2");
}

/// `pow(1.0 - pos.x, 2.0)` scaled by a uniform's lanes.
#[test]
fn gm2_vspow_3_matches_its_reference() {
    mali_ref::assert_matches("gm2_vspow_3");
}

/// `pow(y, 2.0)` of a mediump local copied from an attribute's lane, stored
/// to a mediump varying: Mesa's product is fp32 here as well.
#[test]
fn gm2_vspow_4_matches_its_reference() {
    mali_ref::assert_matches("gm2_vspow_4");
}

const FS: &str = "precision mediump float; varying float vd; void main() { gl_FragColor = vec4(vd); }";

/// The exponents Mesa rewrites only as inexact (`~fpow`: 3.0, 4.0) have no
/// reference: still refused.
#[test]
fn other_rewritten_exponents_stay_refused() {
    for e in ["3.0", "4.0"] {
        let vs = format!(
            "attribute vec4 pos; uniform mat4 mvp; varying float vd; \
             void main() {{ vd = pow(pos.y, {e}); gl_Position = mvp * pos; }}"
        );
        mali_ref::assert_refused(&vs, FS, ALGEBRAIC);
    }
}
