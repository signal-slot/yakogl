// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glmark2 refract (24) fs 3fae's chain of look-ups on the Mali (plan #508
//! fix-tex-refract, TEX_MULTI), against the Mesa 26.2.1 drm-shim references
//! `tools/mali/testdata/gm2_refrtex_*`, byte for byte
//! (docs/notes/mali-fs-refract.md, "fs 3fae's look-ups"):
//!
//! - a coordinate's two lanes through `refract()` are operations of two
//!   lanes, each made once and read by every coordinate (`nir_fs/
//!   coord_chain.rs` `pair_chain`); a one-lane step (the normalize's `FRSQ`,
//!   `refract`'s `d`, `k`, `sqrt(k)` and `t`, a divide's `FRCP`) is read as
//!   `.h00`; the select's two lanes on one mask are one `MUX.v2i16 r1, r1^,
//!   0x0, r2^.h00`;
//! - `refract(normalize(-v), ..)`: `eta * I - t * N` with the negation a
//!   source modifier (`FMA.v2f16 r3, r3^.neg, u2.w1, r4^.neg`);
//! - a second `refract` by the constant `1.0 / k` below one has no compare
//!   and no select, and its constants are `1.0 / k` folded in `float` and
//!   rounded once (0x3aab) and that half's square (0x398f).
//!
//! The specular term 3fae adds to the last texel (gm2_refrtex_4: `reflect`,
//! `max`, `pow`) is not a look-up form and stays refused, as arithmetic.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_gm2_refract_tex
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

const VS: &str = "attribute highp vec4 a_pos; attribute highp vec3 a_n; \
                  varying vec3 vn; varying vec4 vp; varying vec4 mc; \
                  void main() { gl_Position = a_pos; vp = a_pos * 0.5; vn = a_n; mc = a_pos.yxzw * 0.25; }";
const HEAD: &str = "precision mediump float; uniform sampler2D m0; uniform sampler2D m1; uniform mediump float u; \
                    varying vec3 vn; varying vec4 vp; varying vec4 mc; void main() {";

/// A look-up at `refract(normalize(-vp.xyz), normalize(vn), 1.2).st * 0.5 +
/// 0.5` beside one at `vp.xy * 0.5 + 0.5`: the select read once takes the
/// `* 0.5 + 0.5` (`MUX.v2i16 r1, r1^, 0x38000000.h11, r2^.h00`).
#[test]
fn gm2_refrtex_1_refract_coordinate_beside_a_varying_matches_its_reference() {
    mali_ref::assert_matches("gm2_refrtex_1");
}

/// The first two links: the distance at `mc.xyz / mc.w + r`, the divide's
/// reciprocal fused into the sum (`FMA.v2f16 r2, r2^, r3^.h00, r1`), then a
/// look-up at `vp.xyz + r * d`, `r.xy` one pair read by both.
#[test]
fn gm2_refrtex_2_two_links_match_their_reference() {
    mali_ref::assert_matches("gm2_refrtex_2");
}

/// The whole chain of three: the third look-up at `refract(q, n, 1.0 / k)`
/// of the second one's position and texel, with no compare and no select.
#[test]
fn gm2_refrtex_3_three_links_match_their_reference() {
    mali_ref::assert_matches("gm2_refrtex_3");
}

/// 3fae's whole shape: the chain compiles, and the specular term beside it
/// (`max`, `pow`) is the next refusal, arithmetic, not a look-up's.
#[test]
fn gm2_refrtex_4_stops_at_the_specular_arithmetic() {
    let moved = mali_ref::refusal_change("gm2_refrtex_4", "arithmetic other than +, -, *");
    assert!(moved.is_none(), "{}", moved.unwrap_or_default());
}

/// Forms of a chain that no reference draws stay refused: a ratio that is
/// a uniform, a `refract` of `vec2`, an operation beside the look-ups that
/// no coordinate reads.
#[test]
fn forms_without_a_reference_stay_refused() {
    let bodies = [
        "vec3 r = refract(normalize(-vp.xyz), normalize(vn), u); \
         gl_FragColor = texture2D(m0, r.st * 0.5 + 0.5) + texture2D(m1, vp.xy * 0.5 + 0.5);",
        "vec2 r = refract(normalize(-vp.xy), normalize(vn.xy), 1.2); \
         gl_FragColor = texture2D(m0, r * 0.5 + 0.5) + texture2D(m1, vp.xy * 0.5 + 0.5);",
        "vec3 r = refract(normalize(-vp.xyz), normalize(vn), 1.2); \
         gl_FragColor = texture2D(m0, r.st * 0.5 + 0.5) + texture2D(m1, vp.xy * 0.5 + 0.5) * normalize(vn).x;",
    ];
    for b in bodies {
        let fs = format!("{HEAD} {b} }}");
        match mali_ref::compile_pair(VS, &fs) {
            Ok(_) => panic!("`{b}` compiles, but no reference draws it"),
            Err(e) => assert!(mali_ref::is_gap(&e), "`{b}`: {e}"),
        }
    }
}
