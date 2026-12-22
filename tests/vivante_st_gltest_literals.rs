// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The shaders of the gl_test cases that failed on the STM32MP257F-DK (6, 11,
//! 182, 189; case 47 too, see below) compile without a lane-z f20 immediate
//! when the float literals go to the constant file (docs/notes/stm32mp257f-dk-p9.md,
//! "Cause of the DK-only failures"), and the same texts still use f20
//! immediates when the placement is the i.MX8MP's.
//!
//! The texts are the ES 1.00 twins of driver/tools/pvrlab/gl_test_shaders_es100.h
//! (the set gl_test.c takes when a compiler is online), embedded here. Case 47
//! draws with "#version 300 es" sources, which this build's ES 2.0 compiler
//! refuses at the version line, so no instruction of it can be inspected on
//! the host: the board run stays its check.
//!
//! The placement is forced with the lane-z knob (`vivante::knobs_lane_z`), so
//! one binary pins both behaviours on either row. One test compiles (the
//! compile cache is single-threaded by contract and the mode is per thread).
//!
//!   cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test vivante_st_gltest_literals
//!   cargo test --no-default-features --features host-test,vivante-st,shaderc-online --test vivante_st_gltest_literals
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,vivante-st,shaderc-online

#![cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]

use core::ffi::c_char;
use yakogl::shaderc::online::vivante::decode;
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};
use yakogl::vivante::knobs_lane_z::{self as knob, LANE_Z_LITERALS_CONSTANT_FILE, LANE_Z_LITERALS_IMMEDIATE};

const VS: &str = "#version 100\n\
attribute vec4 a_pos;\n\
attribute vec4 a_color;\n\
attribute vec2 a_uv;\n\
varying vec4 v_color;\n\
varying vec2 v_uv;\n\
void main() {\n\
    gl_Position = a_pos;\n\
    v_color = a_color;\n\
    v_uv = a_uv;\n\
}\n";
const FS: &str = "#version 100\n\
precision mediump float;\n\
varying vec4 v_color;\n\
varying vec2 v_uv;\n\
void main() { gl_FragColor = v_color * vec4(v_uv, 1.0, 1.0); }\n";
const UV_VS: &str = "#version 100\n\
attribute vec4 a_pos;\n\
attribute vec2 a_uv;\n\
varying vec2 v_uv;\n\
void main() {\n\
    gl_Position = a_pos;\n\
    v_uv = a_uv;\n\
}\n";
const TEXTURE_FS: &str = "#version 100\n\
precision mediump float;\n\
varying vec2 v_uv;\n\
uniform sampler2D u_tex;\n\
void main() { gl_FragColor = texture2D(u_tex, v_uv); }\n";
const PLAIN_VS: &str = "#version 100\n\
attribute vec4 a_pos;\n\
void main() { gl_Position = a_pos; }\n";
const VARYING_FS: &str = "#version 100\n\
precision mediump float;\n\
varying vec4 v;\n\
void main() { gl_FragColor = v; }\n";
const FSAT_FOLDED_FS: &str = "#version 100\n\
precision highp float;\n\
uniform float u_x, u_q, u_a, u_b;\n\
vec4 h(vec4 c) { return c * 0.5 + 0.25; }\n\
void main() {\n\
  gl_FragColor = h(vec4(clamp(u_x, 0.0, 1.0), min(max(u_q, 0.0), 1.0), max(min(u_a, 1.0), 0.0),\n\
                        min(1.0, max(0.0, u_a - 1.1))));\n\
}\n";
const FSAT_FOLDED_VS: &str = "#version 100\n\
attribute vec4 a_pos;\n\
uniform float u_x, u_q, u_a, u_b;\n\
varying vec4 v;\n\
vec4 h(vec4 c) { return c * 0.5 + 0.25; }\n\
void main() {\n\
  gl_Position = a_pos;\n\
  v = h(vec4(clamp(u_x, 0.0, 1.0), min(max(u_q, 0.0), 1.0), max(min(u_a, 1.0), 0.0),\n\
             min(1.0, max(0.0, u_a - 1.1))));\n\
}\n";
const FSAT_CTRL_FS: &str = "#version 100\n\
precision highp float;\n\
uniform float u_x, u_q, u_a, u_b;\n\
void main() {\n\
  float t = max(u_q, 0.0);\n\
  gl_FragColor = vec4(min(t, 1.0) * 0.5 + 0.25, t * 0.5, clamp(u_a, 0.0, 0.8) * 0.5 + 0.25,\n\
                      min(max(u_x, 0.2), 1.0) * 0.5 + 0.25);\n\
}\n";
const FSAT_CTRL_VS: &str = "#version 100\n\
attribute vec4 a_pos;\n\
uniform float u_x, u_q, u_a, u_b;\n\
varying vec4 v;\n\
void main() {\n\
  gl_Position = a_pos;\n\
  float t = max(u_q, 0.0);\n\
  v = vec4(min(t, 1.0) * 0.5 + 0.25, t * 0.5, clamp(u_a, 0.0, 0.8) * 0.5 + 0.25,\n\
           min(max(u_x, 0.2), 1.0) * 0.5 + 0.25);\n\
}\n";
const MULONE_ONE_FS: &str = "#version 100\n\
precision highp float;\n\
uniform float u_x, u_q, u_a, u_b;\n\
void main() { gl_FragColor = vec4(mat3(vec3(u_q, u_a, 0.0), vec3(u_a, u_a, u_q), vec3(u_b, -u_q, u_x)) * vec3(0.5, 0.5, 1.0), 1.0); }\n";
const MULONE_HALF_FS: &str = "#version 100\n\
precision highp float;\n\
uniform float u_x, u_q, u_a, u_b;\n\
void main() { gl_FragColor = vec4(mat3(vec3(u_q, u_a, 0.0), vec3(u_a, u_a, u_q), vec3(u_b, -u_q, u_x)) * vec3(0.5), 1.0); }\n";
const MULONE_MODS_FS: &str = "#version 100\n\
precision highp float;\n\
uniform float u_x, u_q, u_a, u_b;\n\
void main() {\n\
  gl_FragColor = vec4(abs(u_x - 2.0 * u_a) * 1.0, 1.0 * -(u_q - u_a),\n\
                      (u_b * 1.0) * u_q * 8.0, 1.0);\n\
}\n";

/// (gl_test case, stage, name, text)
const SHADERS: &[(u32, u32, &str, &str)] = &[
    (6, SHC_STAGE_VERTEX, "vs", VS),
    (6, SHC_STAGE_FRAGMENT, "fs", FS),
    (6, SHC_STAGE_VERTEX, "uv_vs", UV_VS),
    (6, SHC_STAGE_FRAGMENT, "texture_fs", TEXTURE_FS),
    (11, SHC_STAGE_VERTEX, "vs", VS),
    (11, SHC_STAGE_FRAGMENT, "fs", FS),
    (182, SHC_STAGE_VERTEX, "fma_plain_vs", PLAIN_VS),
    (182, SHC_STAGE_FRAGMENT, "fsat_folded_fs", FSAT_FOLDED_FS),
    (182, SHC_STAGE_VERTEX, "fsat_folded_vs", FSAT_FOLDED_VS),
    (182, SHC_STAGE_FRAGMENT, "fma_varying_fs", VARYING_FS),
    (182, SHC_STAGE_FRAGMENT, "fsat_ctrl_fs", FSAT_CTRL_FS),
    (182, SHC_STAGE_VERTEX, "fsat_ctrl_vs", FSAT_CTRL_VS),
    (189, SHC_STAGE_VERTEX, "fma_plain_vs", PLAIN_VS),
    (189, SHC_STAGE_FRAGMENT, "mulone_one_fs", MULONE_ONE_FS),
    (189, SHC_STAGE_FRAGMENT, "mulone_half_fs", MULONE_HALF_FS),
    (189, SHC_STAGE_FRAGMENT, "mulone_mods_fs", MULONE_MODS_FS),
];

/// Compile `text` and count its f20 float immediates: (all, those in an
/// instruction that writes lane z).
fn f20_immediates(stage: u32, text: &str, what: &str) -> (usize, usize) {
    let (mut sh, mut log) = (ShcShader::ZERO, [0 as c_char; 1024]);
    let text = format!("{text}\0");
    let f = yakogl::shaderc::online::SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
    let rc = unsafe { f(stage, text.as_ptr() as *const c_char, &mut sh, log.as_mut_ptr(), log.len()) };
    let msg: String = log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect();
    assert_eq!(rc, 0, "{what}: {msg}");
    // SAFETY: the compile filled `usc` with `usc_dw` dwords.
    let words = unsafe { core::slice::from_raw_parts(sh.usc, sh.usc_dw as usize) };
    let (mut all, mut z) = (0, 0);
    for q in words.chunks(4) {
        let ins = decode::decode_instr(&q.try_into().expect("four dwords")).expect("decodes");
        let writes_z = ins.dst().is_some_and(|d| d.write_mask & 4 != 0);
        for n in 0..3 {
            let Some(s) = ins.src(n) else { continue };
            /* an immediate whose type field is 0 is an f20 */
            if s.is_immediate() && (s.amode >> 1) & 3 == 0 {
                all += 1;
                z += writes_z as usize;
            }
        }
    }
    (all, z)
}

fn count(mode: i32) -> (usize, usize) {
    knob::set_mode(mode);
    let (mut all, mut z) = (0, 0);
    for (case, stage, name, text) in SHADERS {
        let (a, b) = f20_immediates(*stage, text, &format!("case {case} {name}"));
        if mode == LANE_Z_LITERALS_CONSTANT_FILE {
            assert_eq!((a, b), (0, 0), "case {case} {name}: an f20 immediate in the constant-file placement");
        }
        all += a;
        z += b;
    }
    (all, z)
}

#[test]
fn the_cases_use_the_constant_file_or_immediates_as_the_placement_says() {
    let start = knob::mode();
    /* the i.MX8MP's placement: the same texts still carry f20 immediates,
     * some in an instruction that writes lane z */
    let (all, z) = count(LANE_Z_LITERALS_IMMEDIATE);
    assert!(all > 0 && z > 0, "immediates placement: {all} f20 sources, {z} writing lane z");
    /* the ST row's: none at all */
    count(LANE_Z_LITERALS_CONSTANT_FILE);
    knob::set_mode(start);
}
