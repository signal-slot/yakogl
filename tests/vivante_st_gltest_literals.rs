// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The shaders of the five gl_test cases that failed on the STM32MP257F-DK
//! (cases 6, 11, 47, 182 and 189; docs/notes/stm32mp257f-dk-p9.md, "Cause of
//! the DK-only failures") compile without an f20 float immediate when the
//! float literals go to the constant file (the ST row, `vivante-st`): no
//! source of any instruction is an f20 immediate, so none can be read with
//! the lane-z fault. Forced to immediates (the lane-z knob,
//! `vivante::knobs_lane_z`: what the i.MX8MP row does), the same shaders do
//! carry f20 immediates, so both placements are pinned. The shader texts are
//! the ES 1.00 / ES 3.00 sources of driver/tools/pvrlab/gl_test_shaders_es100.h
//! (copied, not included); each case's programs are named below.
//!
//! One test compiles everything: the compile cache is single-threaded by
//! contract and the knob is per thread, and the cache keys the mode.
//!
//! gate: test host-test,vivante-st,shaderc-online

#![cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]

use core::ffi::c_char;
use yakogl::shaderc::online::vivante::decode;
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};
use yakogl::vivante::knobs_lane_z::{self as knob, LANE_Z_LITERALS_CONSTANT_FILE, LANE_Z_LITERALS_IMMEDIATE};

const TWO_VARYING_VS: &str = "#version 100\n\
    attribute vec4 a_pos;\nattribute vec4 a_color;\nattribute vec2 a_uv;\n\
    varying vec4 v_color;\nvarying vec2 v_uv;\n\
    void main() {\n    gl_Position = a_pos;\n    v_color = a_color;\n    v_uv = a_uv;\n}\n";
const TWO_VARYING_FS: &str = "#version 100\nprecision mediump float;\n\
    varying vec4 v_color;\nvarying vec2 v_uv;\n\
    void main() { gl_FragColor = v_color * vec4(v_uv, 1.0, 1.0); }\n";
const UV_VS: &str = "#version 100\nattribute vec4 a_pos;\nattribute vec2 a_uv;\nvarying vec2 v_uv;\n\
    void main() {\n    gl_Position = a_pos;\n    v_uv = a_uv;\n}\n";
const TEXTURE_FS: &str = "#version 100\nprecision mediump float;\nvarying vec2 v_uv;\nuniform sampler2D u_tex;\n\
    void main() { gl_FragColor = texture2D(u_tex, v_uv); }\n";
const INST_VS: &str = "#version 300 es\nprecision highp float;\n\
    layout(location = 0) in vec4 pos;\nlayout(location = 1) in vec2 offs;\nlayout(location = 2) in vec4 icol;\n\
    out vec4 v_col;\nvoid main()\n{\n\
    gl_Position = vec4(pos.xy * 0.25 + offs, 0.0, 1.0);\n\
    v_col = gl_InstanceID == 3 ? icol * 0.5 : icol;\n}\n";
const VCOLOR_FS: &str = "#version 300 es\nprecision mediump float;\nin vec4 v_col;\n\
    layout(location = 0) out vec4 fragColor;\nvoid main()\n{\n    fragColor = v_col;\n}\n";
const PLAIN_VS: &str = "#version 100\nattribute vec4 a_pos;\nvoid main() { gl_Position = a_pos; }\n";
const VARYING_FS: &str = "#version 100\nprecision mediump float;\nvarying vec4 v;\nvoid main() { gl_FragColor = v; }\n";
const FSAT_FOLDED_FS: &str = "#version 100\nprecision highp float;\nuniform float u_x, u_q, u_a, u_b;\n\
    vec4 h(vec4 c) { return c * 0.5 + 0.25; }\nvoid main() {\n\
    gl_FragColor = h(vec4(clamp(u_x, 0.0, 1.0), min(max(u_q, 0.0), 1.0), max(min(u_a, 1.0), 0.0),\n\
    min(1.0, max(0.0, u_a - 1.1))));\n}\n";
const FSAT_FOLDED_VS: &str =
    "#version 100\nattribute vec4 a_pos;\nuniform float u_x, u_q, u_a, u_b;\nvarying vec4 v;\n\
    vec4 h(vec4 c) { return c * 0.5 + 0.25; }\nvoid main() {\n  gl_Position = a_pos;\n\
    v = h(vec4(clamp(u_x, 0.0, 1.0), min(max(u_q, 0.0), 1.0), max(min(u_a, 1.0), 0.0),\n\
    min(1.0, max(0.0, u_a - 1.1))));\n}\n";
const FSAT_CTRL_FS: &str = "#version 100\nprecision highp float;\nuniform float u_x, u_q, u_a, u_b;\nvoid main() {\n\
    float t = max(u_q, 0.0);\n\
    gl_FragColor = vec4(min(t, 1.0) * 0.5 + 0.25, t * 0.5, clamp(u_a, 0.0, 0.8) * 0.5 + 0.25,\n\
    min(max(u_x, 0.2), 1.0) * 0.5 + 0.25);\n}\n";
const FSAT_CTRL_VS: &str = "#version 100\nattribute vec4 a_pos;\nuniform float u_x, u_q, u_a, u_b;\nvarying vec4 v;\n\
    void main() {\n  gl_Position = a_pos;\n  float t = max(u_q, 0.0);\n\
    v = vec4(min(t, 1.0) * 0.5 + 0.25, t * 0.5, clamp(u_a, 0.0, 0.8) * 0.5 + 0.25,\n\
    min(max(u_x, 0.2), 1.0) * 0.5 + 0.25);\n}\n";
const MULONE_ONE_FS: &str = "#version 100\nprecision highp float;\nuniform float u_x, u_q, u_a, u_b;\n\
    void main() { gl_FragColor = vec4(mat3(vec3(u_q, u_a, 0.0), vec3(u_a, u_a, u_q), vec3(u_b, -u_q, u_x)) * vec3(0.5, 0.5, 1.0), 1.0); }\n";
const MULONE_HALF_FS: &str = "#version 100\nprecision highp float;\nuniform float u_x, u_q, u_a, u_b;\n\
    void main() { gl_FragColor = vec4(mat3(vec3(u_q, u_a, 0.0), vec3(u_a, u_a, u_q), vec3(u_b, -u_q, u_x)) * vec3(0.5), 1.0); }\n";
const MULONE_MODS_FS: &str = "#version 100\nprecision highp float;\nuniform float u_x, u_q, u_a, u_b;\nvoid main() {\n\
    gl_FragColor = vec4(abs(u_x - 2.0 * u_a) * 1.0, 1.0 * -(u_q - u_a),\n\
    (u_b * 1.0) * u_q * 8.0, 1.0);\n}\n";

/// (case, stage, name, source): every shader the five cases link.
const SHADERS: &[(u32, u32, &str, &str)] = &[
    (6, SHC_STAGE_VERTEX, "fbo vs", TWO_VARYING_VS),
    (6, SHC_STAGE_FRAGMENT, "fbo fs", TWO_VARYING_FS),
    (6, SHC_STAGE_VERTEX, "fbo uv vs", UV_VS),
    (6, SHC_STAGE_FRAGMENT, "fbo texture fs", TEXTURE_FS),
    (11, SHC_STAGE_VERTEX, "persist vs", TWO_VARYING_VS),
    (11, SHC_STAGE_FRAGMENT, "persist fs", TWO_VARYING_FS),
    (47, SHC_STAGE_VERTEX, "es3inst vs", INST_VS),
    (47, SHC_STAGE_FRAGMENT, "es3inst fs", VCOLOR_FS),
    (182, SHC_STAGE_VERTEX, "fsat plain vs", PLAIN_VS),
    (182, SHC_STAGE_FRAGMENT, "fsat folded fs", FSAT_FOLDED_FS),
    (182, SHC_STAGE_VERTEX, "fsat folded vs", FSAT_FOLDED_VS),
    (182, SHC_STAGE_FRAGMENT, "fsat varying fs", VARYING_FS),
    (182, SHC_STAGE_FRAGMENT, "fsat ctrl fs", FSAT_CTRL_FS),
    (182, SHC_STAGE_VERTEX, "fsat ctrl vs", FSAT_CTRL_VS),
    (189, SHC_STAGE_VERTEX, "mulone plain vs", PLAIN_VS),
    (189, SHC_STAGE_FRAGMENT, "mulone one fs", MULONE_ONE_FS),
    (189, SHC_STAGE_FRAGMENT, "mulone half fs", MULONE_HALF_FS),
    (189, SHC_STAGE_FRAGMENT, "mulone mods fs", MULONE_MODS_FS),
];

/// The f20 immediate sources of one compiled program. An immediate has no
/// lane of its own: the payload is spread over the swizzle fields, so every
/// f20 immediate source is read in lane z as well. The test therefore asks for
/// none at all.
fn f20_immediates(stage: u32, src: &str) -> Vec<f32> {
    let (mut sh, mut log) = (ShcShader::ZERO, [0 as c_char; 1024]);
    let text = format!("{src}\0");
    let f = yakogl::shaderc::online::SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
    let rc = unsafe { f(stage, text.as_ptr() as *const c_char, &mut sh, log.as_mut_ptr(), log.len()) };
    let msg: String = log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect();
    assert_eq!(rc, 0, "compile failed: {msg}");
    // SAFETY: the compile filled `usc` with `usc_dw` dwords.
    let words = unsafe { core::slice::from_raw_parts(sh.usc, sh.usc_dw as usize) };
    let mut out = Vec::new();
    for q in words.chunks(4) {
        let ins = decode::decode_instr(&q.try_into().expect("four dwords")).expect("decodes");
        for n in 0..3 {
            let Some(s) = ins.src(n) else { continue };
            /* an immediate whose type field is 0 is an f20 */
            if s.is_immediate() && (s.amode >> 1) & 3 == 0 {
                out.push(f32::from_bits(s.imm_payload_bits().expect("an immediate") << 12));
            }
        }
    }
    out
}

fn compile_all() -> Vec<(u32, &'static str, Vec<f32>)> {
    SHADERS.iter().map(|&(case, stage, name, src)| (case, name, f20_immediates(stage, src))).collect()
}

#[test]
fn the_failing_gltest_shaders_carry_no_f20_literal_in_the_constant_file_placement() {
    /* the constant file: no f20 immediate in any source of any shader */
    knob::set_mode(LANE_Z_LITERALS_CONSTANT_FILE);
    for (case, name, imms) in compile_all() {
        assert!(imms.is_empty(), "gl_test case {case} {name}: f20 immediates {imms:?} with the constant file forced");
    }

    /* immediates: what the i.MX8MP row emits; each case has at least one
     * program that carries an f20 literal, so the check above is not empty */
    knob::set_mode(LANE_Z_LITERALS_IMMEDIATE);
    let imm = compile_all();
    for case in [6, 11, 47, 182, 189] {
        let n: usize = imm.iter().filter(|(c, ..)| *c == case).map(|(_, _, v)| v.len()).sum();
        assert!(n > 0, "gl_test case {case}: no f20 immediate with immediates forced");
    }

    /* the default is the built row's own placement */
    knob::set_mode(knob::LANE_Z_LITERALS_PROFILE);
    let own = compile_all();
    let st = cfg!(feature = "vivante-st");
    for ((case, name, got), (_, _, forced)) in own.iter().zip(&imm) {
        if st {
            assert!(got.is_empty(), "gl_test case {case} {name}: {got:?} on the ST row");
        } else {
            assert_eq!(got, forced, "gl_test case {case} {name}");
        }
    }
}
