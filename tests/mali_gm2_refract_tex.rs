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
//! `max`, `pow`) is compared in `tests/mali_gm2_refract_arith.rs`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_gm2_refract_tex
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-old-walks
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

#[cfg(not(mali_snir))]
const VS: &str = "attribute highp vec4 a_pos; attribute highp vec3 a_n; \
                  varying vec3 vn; varying vec4 vp; varying vec4 mc; \
                  void main() { gl_Position = a_pos; vp = a_pos * 0.5; vn = a_n; mc = a_pos.yxzw * 0.25; }";
#[cfg(not(mali_snir))]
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

/// gm2_refrtex_1 with the ratio a uniform (gm2_refrtex_5): the shader NIR
/// path builds `refract`'s own body and gives Mesa's words
/// (tests/mali_snir_refract_uniform.rs); the old walks have no form for it
/// and refuse it as a gap.
#[test]
fn gm2_refrtex_5_ratio_by_a_uniform() {
    #[cfg(mali_snir)]
    mali_ref::assert_matches("gm2_refrtex_5");
    #[cfg(not(mali_snir))]
    {
        let b = "vec3 r = refract(normalize(-vp.xyz), normalize(vn), u); \
                 gl_FragColor = texture2D(m0, r.st * 0.5 + 0.5) + texture2D(m1, vp.xy * 0.5 + 0.5);";
        match mali_ref::compile_pair(VS, &format!("{HEAD} {b} }}")) {
            Ok(_) => panic!("`{b}` compiles on the old walks"),
            Err(e) => assert!(mali_ref::is_gap(&e), "`{b}`: {e}"),
        }
    }
}

/// What the old walks refuse: a `refract` of `vec2`, a `max` inside a
/// coordinate, a `pow` that a uniform scales or whose base is no clamped dot
/// product, a `normalize` beside the look-ups that no coordinate reads. Each
/// is a form that the walks' own matching has no case for. The shader NIR
/// path has no such list: it compiles all five to Mesa's words
/// (tools/mali/testdata/v7/refract_look_up, tests/mali_snir/builtin_order.rs
/// for the G310 and snir/builtin_order_tests.rs for the G31).
#[cfg(not(mali_snir))]
#[test]
fn forms_the_old_walks_do_not_know_stay_refused() {
    let refract = "vec3 e = normalize(-vp.xyz); vec3 nn = normalize(vn); vec3 r = refract(e, nn, 1.2);";
    let bodies = [
        "vec2 r = refract(normalize(-vp.xy), normalize(vn.xy), 1.2); \
         gl_FragColor = texture2D(m0, r * 0.5 + 0.5) + texture2D(m1, vp.xy * 0.5 + 0.5);",
        "vec3 r = refract(normalize(-vp.xyz), normalize(vn), 1.2); \
         gl_FragColor = texture2D(m0, r.st * 0.5 + 0.5) + texture2D(m1, vp.xy * 0.5 + 0.5) * normalize(vn).x;",
        &format!("{refract} gl_FragColor = texture2D(m0, max(r.st, 0.0)) + texture2D(m1, vp.xy * 0.5 + 0.5);"),
        &format!(
            "{refract} float h = pow(max(0.0, dot(reflect(e, nn), e)), 50.0); \
             gl_FragColor = vec4(u) * h + texture2D(m0, r.st * 0.5 + 0.5) + texture2D(m1, vp.xy * 0.5 + 0.5);"
        ),
        &format!(
            "{refract} float h = pow(nn.x, 50.0); \
             gl_FragColor = vec4(0.75) * h + texture2D(m0, r.st * 0.5 + 0.5) + texture2D(m1, vp.xy * 0.5 + 0.5);"
        ),
    ];
    for b in bodies {
        let fs = format!("{HEAD} {b} }}");
        match mali_ref::compile_pair(VS, &fs) {
            Ok(_) => panic!("`{b}` compiles on the old walks"),
            Err(e) => assert!(mali_ref::is_gap(&e), "`{b}`: {e}"),
        }
    }
}
