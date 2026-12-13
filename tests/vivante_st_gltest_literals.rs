// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The five gl_test cases that failed on the STM32MP257F-DK (6, 11, 47, 182,
//! 189; docs/notes/stm32mp257f-dk-p9.md, "Cause of the DK-only failures")
//! compile without an f20 float immediate on the ST row, and still use them
//! on the i.MX8MP's row. The suspected fault: the DK reads an f20 immediate
//! with bits 8-10 set in lane z (0.5 -> 0.9375, 1.0 -> 1.875), so the ST
//! profile puts float literals in the constant file.
//!
//! The shaders are the ones the Vivante arm of driver/tools/pvrlab/gl_test.c
//! links for those cases (the ES 1.00 / ES 3.00 spellings from
//! gl_test_shaders_es100.h and gl_test_shaders.h), copied here as strings:
//!
//! - cases 6 and 11: the colour-times-uv pair and the texture pair;
//! - case 47: the instanced ES 3.00 pair (`pos.xy * 0.25`, `icol * 0.5`);
//! - case 182 (fsat): the folded and the control programs, in the fragment
//!   and in the vertex stage;
//! - case 189 (mulone): the three `0.5 * mat3` products and the modifiers.
//!
//! An immediate has no lane of its own: an instruction reads it in every
//! lane it writes, lane z included, so "no f20 immediate in any source" is
//! the check. The sources are read back from the encoded program, as in
//! tests/vivante_st_profile.rs. Both placements are compiled through the
//! lane-z knob (`vivante::knobs_lane_z`), which is per thread in the host
//! build; the row's own placement (the knob's default) is checked against
//! the one it must equal. One test compiles everything: the compile cache
//! is single-threaded by contract.
//!
//!   cargo test --no-default-features --features host-test,vivante-st,shaderc-online --test vivante_st_gltest_literals
//!
//! gate: test host-test,vivante-st,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]

use core::ffi::c_char;
use yakogl::shaderc::online::vivante::decode;
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};
use yakogl::vivante::backend::READS_LANE_Z_LITERALS;
use yakogl::vivante::knobs_lane_z::{self as knob, LANE_Z_LITERALS_CONSTANT_FILE, LANE_Z_LITERALS_IMMEDIATE};

const VS_COLOR_UV: &str = "#version 100\n\
    attribute vec4 a_pos;\n\
    attribute vec4 a_color;\n\
    attribute vec2 a_uv;\n\
    varying vec4 v_color;\n\
    varying vec2 v_uv;\n\
    void main() { gl_Position = a_pos; v_color = a_color; v_uv = a_uv; }\n";
const FS_COLOR_UV: &str = "#version 100\n\
    precision mediump float;\n\
    varying vec4 v_color;\n\
    varying vec2 v_uv;\n\
    void main() { gl_FragColor = v_color * vec4(v_uv, 1.0, 1.0); }\n";
const VS_UV: &str = "#version 100\n\
    attribute vec4 a_pos;\n\
    attribute vec2 a_uv;\n\
    varying vec2 v_uv;\n\
    void main() { gl_Position = a_pos; v_uv = a_uv; }\n";
const FS_TEXTURE: &str = "#version 100\n\
    precision mediump float;\n\
    varying vec2 v_uv;\n\
    uniform sampler2D u_tex;\n\
    void main() { gl_FragColor = texture2D(u_tex, v_uv); }\n";
const VS_INST: &str = "#version 300 es\n\
    precision highp float;\n\
    layout(location = 0) in vec4 pos;\n\
    layout(location = 1) in vec2 offs;\n\
    layout(location = 2) in vec4 icol;\n\
    out vec4 v_col;\n\
    void main()\n\
    {\n\
        gl_Position = vec4(pos.xy * 0.25 + offs, 0.0, 1.0);\n\
        v_col = gl_InstanceID == 3 ? icol * 0.5 : icol;\n\
    }\n";
const FS_VCOLOR: &str = "#version 300 es\n\
    precision mediump float;\n\
    in vec4 v_col;\n\
    layout(location = 0) out vec4 fragColor;\n\
    void main() { fragColor = v_col; }\n";
const VS_PLAIN: &str = "#version 100\n\
    attribute vec4 a_pos;\n\
    void main() { gl_Position = a_pos; }\n";
const FS_FSAT_FOLDED: &str = "#version 100\n\
    precision highp float;\n\
    uniform float u_x, u_q, u_a, u_b;\n\
    vec4 h(vec4 c) { return c * 0.5 + 0.25; }\n\
    void main() {\n\
      gl_FragColor = h(vec4(clamp(u_x, 0.0, 1.0), min(max(u_q, 0.0), 1.0), max(min(u_a, 1.0), 0.0),\n\
                            min(1.0, max(0.0, u_a - 1.1))));\n\
    }\n";
const VS_FSAT_FOLDED: &str = "#version 100\n\
    attribute vec4 a_pos;\n\
    uniform float u_x, u_q, u_a, u_b;\n\
    varying vec4 v;\n\
    vec4 h(vec4 c) { return c * 0.5 + 0.25; }\n\
    void main() {\n\
      gl_Position = a_pos;\n\
      v = h(vec4(clamp(u_x, 0.0, 1.0), min(max(u_q, 0.0), 1.0), max(min(u_a, 1.0), 0.0),\n\
                 min(1.0, max(0.0, u_a - 1.1))));\n\
    }\n";
const FS_VARYING: &str = "#version 100\n\
    precision mediump float;\n\
    varying vec4 v;\n\
    void main() { gl_FragColor = v; }\n";
const FS_FSAT_CTRL: &str = "#version 100\n\
    precision highp float;\n\
    uniform float u_x, u_q, u_a, u_b;\n\
    void main() {\n\
      float t = max(u_q, 0.0);\n\
      gl_FragColor = vec4(min(t, 1.0) * 0.5 + 0.25, t * 0.5, clamp(u_a, 0.0, 0.8) * 0.5 + 0.25,\n\
                          min(max(u_x, 0.2), 1.0) * 0.5 + 0.25);\n\
    }\n";
const VS_FSAT_CTRL: &str = "#version 100\n\
    attribute vec4 a_pos;\n\
    uniform float u_x, u_q, u_a, u_b;\n\
    varying vec4 v;\n\
    void main() {\n\
      gl_Position = a_pos;\n\
      float t = max(u_q, 0.0);\n\
      v = vec4(min(t, 1.0) * 0.5 + 0.25, t * 0.5, clamp(u_a, 0.0, 0.8) * 0.5 + 0.25,\n\
               min(max(u_x, 0.2), 1.0) * 0.5 + 0.25);\n\
    }\n";
const FS_MULONE_ONE: &str = "#version 100\n\
    precision highp float;\n\
    uniform float u_x, u_q, u_a, u_b;\n\
    void main() { gl_FragColor = vec4(mat3(vec3(u_q, u_a, 0.0), vec3(u_a, u_a, u_q), vec3(u_b, -u_q, u_x)) * vec3(0.5, 0.5, 1.0), 1.0); }\n";
const FS_MULONE_HALF: &str = "#version 100\n\
    precision highp float;\n\
    uniform float u_x, u_q, u_a, u_b;\n\
    void main() { gl_FragColor = vec4(mat3(vec3(u_q, u_a, 0.0), vec3(u_a, u_a, u_q), vec3(u_b, -u_q, u_x)) * vec3(0.5), 1.0); }\n";
const FS_MULONE_MODS: &str = "#version 100\n\
    precision highp float;\n\
    uniform float u_x, u_q, u_a, u_b;\n\
    void main() {\n\
      gl_FragColor = vec4(abs(u_x - 2.0 * u_a) * 1.0, 1.0 * -(u_q - u_a),\n\
                          (u_b * 1.0) * u_q * 8.0, 1.0);\n\
    }\n";

/// (case, stage, name, source): every shader the five cases compile.
const SHADERS: &[(u32, u32, &str, &str)] = &[
    (6, SHC_STAGE_VERTEX, "vs color+uv", VS_COLOR_UV),
    (6, SHC_STAGE_FRAGMENT, "fs color*uv", FS_COLOR_UV),
    (6, SHC_STAGE_VERTEX, "vs uv", VS_UV),
    (6, SHC_STAGE_FRAGMENT, "fs texture", FS_TEXTURE),
    (11, SHC_STAGE_VERTEX, "vs color+uv", VS_COLOR_UV),
    (11, SHC_STAGE_FRAGMENT, "fs color*uv", FS_COLOR_UV),
    (47, SHC_STAGE_VERTEX, "vs instanced", VS_INST),
    (47, SHC_STAGE_FRAGMENT, "fs vcolor", FS_VCOLOR),
    (182, SHC_STAGE_VERTEX, "vs plain", VS_PLAIN),
    (182, SHC_STAGE_FRAGMENT, "fs fsat folded", FS_FSAT_FOLDED),
    (182, SHC_STAGE_VERTEX, "vs fsat folded", VS_FSAT_FOLDED),
    (182, SHC_STAGE_FRAGMENT, "fs varying", FS_VARYING),
    (182, SHC_STAGE_FRAGMENT, "fs fsat ctrl", FS_FSAT_CTRL),
    (182, SHC_STAGE_VERTEX, "vs fsat ctrl", VS_FSAT_CTRL),
    (189, SHC_STAGE_FRAGMENT, "fs mulone one", FS_MULONE_ONE),
    (189, SHC_STAGE_FRAGMENT, "fs mulone half", FS_MULONE_HALF),
    (189, SHC_STAGE_FRAGMENT, "fs mulone mods", FS_MULONE_MODS),
];

/// The f20 immediate values among the encoded program's sources.
fn f20_sources(stage: u32, src: &str) -> Vec<f32> {
    let (mut sh, mut log) = (ShcShader::ZERO, [0 as c_char; 1024]);
    let text = format!("{src}\0");
    let f = yakogl::shaderc::online::SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
    let rc = unsafe { f(stage, text.as_ptr() as *const c_char, &mut sh, log.as_mut_ptr(), log.len()) };
    let msg: String = log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect();
    assert_eq!(rc, 0, "compile failed: {msg}\n{src}");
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
    SHADERS.iter().map(|&(case, stage, name, src)| (case, name, f20_sources(stage, src))).collect()
}

#[test]
fn the_failing_gl_test_shaders_use_no_f20_immediate_on_the_st_row() {
    assert_eq!(knob::mode(), knob::LANE_Z_LITERALS_PROFILE, "the knob starts at the profile's placement");

    /* the i.MX8MP's placement: immediates, in every case's shaders */
    assert_eq!(knob::set_mode(LANE_Z_LITERALS_IMMEDIATE), knob::LANE_Z_LITERALS_PROFILE);
    let imm = compile_all();
    for case in [6, 11, 47, 182, 189] {
        let n: usize = imm.iter().filter(|(c, ..)| *c == case).map(|(_, _, v)| v.len()).sum();
        assert!(n > 0, "case {case}: the immediate placement carries f20 sources");
    }
    /* the literals the suspected fault bit: 0.5 and 1.0 */
    let all: Vec<f32> = imm.iter().flat_map(|(_, _, v)| v.iter().copied()).collect();
    assert!(all.contains(&0.5) && all.contains(&1.0), "{all:?}");

    /* the ST row's placement: none, in any shader of any case */
    assert_eq!(knob::set_mode(LANE_Z_LITERALS_CONSTANT_FILE), LANE_Z_LITERALS_IMMEDIATE);
    for (case, name, v) in compile_all() {
        assert!(v.is_empty(), "case {case} {name}: f20 immediates {v:?} in the constant-file placement");
    }

    /* the row's own placement is one of the two, the profile's */
    assert_eq!(knob::set_mode(knob::LANE_Z_LITERALS_PROFILE), LANE_Z_LITERALS_CONSTANT_FILE);
    let own = compile_all();
    if READS_LANE_Z_LITERALS {
        assert_eq!(own, imm, "the i.MX8MP's row keeps its immediates");
    } else {
        assert!(own.iter().all(|(_, _, v)| v.is_empty()), "the ST row's own compile has f20 immediates: {own:?}");
    }
    assert_eq!(READS_LANE_Z_LITERALS, !cfg!(feature = "vivante-st"));
}
