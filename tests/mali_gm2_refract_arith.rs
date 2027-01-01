// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glmark2 refract (24) fs 3fae: the specular term beside its chain of
//! look-ups (plan #508 refract-3fae-arith), against the Mesa 26.2.1
//! drm-shim reference `tools/mali/testdata/gm2_refrtex_4`, byte for byte
//! (docs/notes/mali-fs-refract.md, "fs 3fae's specular term"):
//!
//! - `max(0.0, dot(..))` is the dot product's last `FMA.v2f16.clamp_0_inf`;
//! - `pow(h, 50.0)` of the fp16 lane is the fp32 expansion, widened and
//!   narrowed (`F16_TO_F32` .. `FEXP.f32`, `FADD.f32 r0.h0`), the exponent
//!   the fp32 immediate `0x42480000`;
//! - `reflect`'s `-2.0 * d` is `FADD.v2f16 d, d` and a `.neg` on its
//!   readers;
//! - `vec4(0.75) * h + c` is two `FMA.v2f16 u.w1, h.h00, <texel word>`.
//!
//! The chain's own steps (gm2_refrtex_1..3) are `tests/mali_gm2_refract_tex.rs`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_gm2_refract_arith
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

const VS: &str = "attribute highp vec4 a_pos; attribute highp vec3 a_n; \
                  varying vec3 vn; varying vec4 vp; varying vec4 mc; \
                  void main() { gl_Position = a_pos; vp = a_pos * 0.5; vn = a_n; mc = a_pos.yxzw * 0.25; }";
const HEAD: &str = "precision mediump float; uniform sampler2D m0; uniform sampler2D m1; uniform mediump float u; \
                    varying vec3 vn; varying vec4 vp; varying vec4 mc; void main() { \
                    vec3 e = normalize(-vp.xyz); vec3 nn = normalize(vn); \
                    vec3 r = refract(e, nn, 1.2);";

/// 3fae's whole shape: the chain of three look-ups and the specular term
/// added to the last texel.
#[test]
fn gm2_refrtex_4_matches_its_reference() {
    mali_ref::assert_matches("gm2_refrtex_4");
}

/// Forms beside a chain that the old walks refuse: a `max` inside a
/// coordinate, a `pow` the colour scales by a uniform, a `pow` whose base is
/// no clamped dot product. Mesa's words of each are gm2_refrarith_1..3
/// (tools/mali/deqp_ref.sh, `--uniform-values`). The shader NIR path compiles
/// all three and is byte-equal; the old walks refuse them as a gap or are
/// byte-equal too.
#[test]
fn forms_without_a_reference_stay_refused() {
    let bodies = [
        "gl_FragColor = texture2D(m0, max(r.st, 0.0)) + texture2D(m1, vp.xy * 0.5 + 0.5);",
        "float h = pow(max(0.0, dot(reflect(e, nn), e)), 50.0); \
         gl_FragColor = vec4(u) * h + texture2D(m0, r.st * 0.5 + 0.5) + texture2D(m1, vp.xy * 0.5 + 0.5);",
        "float h = pow(nn.x, 50.0); \
         gl_FragColor = vec4(0.75) * h + texture2D(m0, r.st * 0.5 + 0.5) + texture2D(m1, vp.xy * 0.5 + 0.5);",
    ];
    for (i, b) in bodies.into_iter().enumerate() {
        let name = format!("gm2_refrarith_{}", i + 1);
        let r = mali_ref::Reference::load(&name);
        assert_eq!(r.vs.trim(), VS, "{name}: the reference is the form's pair");
        assert_eq!(r.fs.trim(), format!("{HEAD} {b} }}"), "{name}: the reference is the form's pair");
        if cfg!(mali_snir) {
            mali_ref::assert_matches(&name);
        } else {
            mali_ref::assert_held(&name, "");
        }
    }
}
