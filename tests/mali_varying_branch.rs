// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A mediump fragment `if` on one lane of a varying on the Mali (plan #367
//! lower-train-3 step 7, proto-varying-branch), against the Mesa 26.2.1 drm-shim references
//! `tools/mali/testdata/vbranch_*`, byte for byte
//! (docs/notes/mali-varying-branch.md):
//!
//! - `if (v_uv.x > 0.5) c = c * 0.5;` is flattened to a select of the pair
//!   on the lane's compare: `FMA.v2f16 r1, r0, 0x38000000.h11, 0x0.neg`,
//!   `FCMP_OR.v2f16.lt.m1 r2, 0x38000000.h11, r0.h00, 0x0`, `MUX.v2i16 r0,
//!   r0^, r1^, r2^.h00`. The compare reads the lane through its half of the
//!   pair the colour converts whole (`V2F32_TO_V2F16 r0, r0^, r1^`) and
//!   stands after the sides' arithmetic, before its first select (Mesa's
//!   `nir_move_comparisons`).
//!
//! The shapes the old walks leave refused (the shader NIR path gives Mesa's
//! words), each a form Mesa makes in another way: a pair
//! of constants selected on the compare (one `MUX.v2i16` of two pushed
//! pairs), a compare of two varying lanes (folded back to
//! `FCMP_OR.f32`), and a compared lane converted alone (`FADD.f32 r1.h0`).
//!
//! The shaders are written for this test; no glmark2 text is copied.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_varying_branch
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

const OPERAND: &str = "a fragment shader operand of a form or in a place no reference draws";

/// `vec2 c = v_uv; if (v_uv.x > 0.5) c = c * 0.5;`: the product, the
/// compare on the converted pair's low half, the select.
#[test]
fn vbranch_1_a_branch_on_a_varying_lane_matches_its_reference() {
    mali_ref::assert_matches("vbranch_1");
}

/// The other sides: an else side of its own product (2), the pair's high
/// lane compared (3), a uniform's component as the bound (4), two pairs of
/// a vec4 on one compare (5), the side the pair swapped (6).
#[test]
fn vbranch_2_to_6_match_their_references() {
    for n in ["vbranch_2", "vbranch_3", "vbranch_4", "vbranch_5", "vbranch_6"] {
        mali_ref::assert_matches(n);
    }
}

/// The forms this lowering leaves the old walks refusing, at the operand
/// form; byte-equal on the shader NIR path.
#[test]
fn vbranch_7_to_9_stay_refused() {
    for n in ["vbranch_7", "vbranch_8", "vbranch_9"] {
        if cfg!(mali_snir) {
            mali_ref::assert_matches(n);
        } else {
            mali_ref::assert_gap_or_compiles_ref(n, OPERAND);
        }
    }
}
