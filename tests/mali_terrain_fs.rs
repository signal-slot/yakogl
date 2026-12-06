// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glmark2 terrain's (scene 22) fragment shaders on the Mali (plan #367
//! proto-terrain-fs, issues #32/#33): the tilt-shift look-ups of fs 8c86,
//! bbba, bdfd and e043 (TEX_MULTI's tilt-shift form, `nir_fs::tilt_steps`
//! and `tilt_pair`; docs/notes/mali-tilt-shift.md), against the Mesa 26.2.1
//! drm-shim references `tools/mali/testdata/gm2_texmulti_5` and `_6`, byte
//! for byte.
//!
//! The step `s = Step * abs(Tilt - v.y) / abs(1.0 - Tilt)` is one fp16
//! product (GLSL IR's constant reassociation, `fmul(a, 1.0)` folded), its
//! multiples paired (`FMA.v2f16` of a constant pair by `abs.h00`), each tap's
//! offset the vector `vec2(0.0, k * s)` (`MKVEC.v2i16`, or `U16_TO_U32` for
//! `vec2(k * s, 0.0)`) shared by the `+k` and `-k` taps: `FADD.v2f16` of the
//! converted varying and the vector, and `FMA.v2f16` of the vector by
//! `(1, -1)` plus the varying for a negated step.
//!
//! glmark2's own text is GPL-3.0 and never committed. The four terrain
//! shapes are original reductions with Mesa references of their own,
//! `gm2_tilt_1..4`: 9 taps at tilt 0.5 and 5 taps at tilt 0.0, vertical and
//! horizontal, with glmark2's centre tap `0.0 * st` and its trailing
//! `+ 0.0`. They were drawn with `--uniform-values`
//! (tools/mali/drm_shim_ref.sh, then pan_ref_diff.py extract --draw). Forms
//! outside the measured ones stay refused (TEX_MULTI).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_terrain_fs
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

const MULTI: &str = "a fragment shader texture look-up beside another";

const VS: &str = "attribute vec4 a_pos; attribute vec2 a_uv; varying vec2 v_uv; \
                  void main() { v_uv = a_uv; gl_Position = a_pos; }";

/// terrain's tilt-shift at tilt 0.5, 5 vertical taps (fs 8c86, bdfd's
/// shape): the step from `v_uv.y`, `(0.008, 0.016) * abs(0.5 - y)` as one
/// `FMA.v2f16`, the taps `-2s`, `-s` as `FMA.v2f16` by `(1, -1)`, the
/// centre at the varying, `+s`, `+2s` as `FADD.v2f16`.
#[test]
fn gm2_texmulti_5_tilt_vertical_matches_its_reference() {
    mali_ref::assert_matches("gm2_texmulti_5");
}

/// The tilt-shift at tilt 0.0, 3 horizontal taps (fs bbba, e043's shape):
/// `abs(0.0 - y)` is `abs(y)`, `vec2(s, 0.0)` is `U16_TO_U32`, and Mesa's
/// scheduler takes the centre look-up first.
#[test]
fn gm2_texmulti_6_tilt_horizontal_matches_its_reference() {
    mali_ref::assert_matches("gm2_texmulti_6");
}

/// The four terrain tilt-shift shapes, as glmark2's fs 8c86 (9 vertical
/// taps at tilt 0.5), bbba (9 horizontal at 0.5), bdfd (5 vertical at 0.0)
/// and e043 (5 horizontal at 0.0): the steps `s`..`4s` paired two by two,
/// each `+k`/`-k` pair of taps sharing its vector.
#[test]
fn gm2_tilt_terrain_shapes_match_their_references() {
    for n in ["gm2_tilt_1", "gm2_tilt_2", "gm2_tilt_3", "gm2_tilt_4"] {
        mali_ref::assert_matches(n);
    }
}

/// Forms beside the tilt-shift that no reference draws stay refused: a
/// step that is a uniform (gm2_texmulti_4's family, c549's `1.0 /
/// resolution.x` once its reciprocal lowers), a step the colour reads too,
/// an offset with both lanes stepped, a step from a function no reference
/// draws there.
#[test]
fn forms_without_a_reference_stay_refused() {
    let head = "precision mediump float; varying vec2 v_uv; uniform sampler2D s; uniform vec4 u; void main() {";
    let bodies = [
        "gl_FragColor = texture2D(s, v_uv) + texture2D(s, v_uv + vec2(u.x, 0.0));",
        "float t = 0.01 * abs(0.5 - v_uv.y); \
         gl_FragColor = texture2D(s, v_uv) + texture2D(s, v_uv + vec2(0.0, t)) * t;",
        "float t = 0.01 * abs(0.5 - v_uv.y); \
         gl_FragColor = texture2D(s, v_uv) + texture2D(s, v_uv + vec2(t, t));",
        "float t = 0.01 * floor(v_uv.y); \
         gl_FragColor = texture2D(s, v_uv) + texture2D(s, v_uv + vec2(0.0, t));",
    ];
    for b in bodies {
        let fs = format!("{head} {b} }}");
        match mali_ref::compile_pair(VS, &fs) {
            Ok(_) => panic!("{b}: compiles, but no reference draws it"),
            Err(e) => assert!(e.contains(MULTI) || e.contains("arithmetic other than"), "{b}: {e}"),
        }
    }
}
