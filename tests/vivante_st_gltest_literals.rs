// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The shaders of the five gl_test cases that failed on the STM32MP257F-DK
//! (6 `fbo`, 11 `persist`, 47 `es3inst`, 182 `fsat`, 189 `mulone`;
//! docs/notes/stm32mp257f-dk-p9.md, "Cause of the DK-only failures") compile
//! without an f20 float immediate when the constant file is the placement,
//! which is the `vivante-st` row's own, and with immediates on the i.MX8MP's.
//! Both placements are pinned through the lane-z knob
//! (`vivante::knobs_lane_z`), so the one feature set covers both halves; the
//! default (knob in profile mode) is checked against the built row's flag.
//!
//! The sources are copies of the strings in driver/tools/pvrlab/gl_test_shaders.h
//! (cases 6 and 11 use `gl_test_vs_src`/`gl_test_fs_src`, 47 the
//! `gl_test_es300_inst2_vs_src`/`gl_test_es300_vcolor_fs_src` pair, 182 the
//! `gl_test_fsat_*` and `gl_test_fma_*` ones, 189 the `gl_test_mulone_*`).
//!
//! The only test of this file, so the compile cache (single-threaded by
//! contract) is never raced; it never resets the compiler.
//!
//! gate: test host-test,vivante-st,shaderc-online

#![cfg(feature = "gpu-vivante")]

use core::ffi::c_char;
use yakogl::shaderc::online::vivante::decode;
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX, SHC_VIV_CONST_LITERAL};
use yakogl::vivante::backend::READS_LANE_Z_LITERALS;
use yakogl::vivante::knobs_lane_z::{
    self as knob, LANE_Z_LITERALS_CONSTANT_FILE, LANE_Z_LITERALS_IMMEDIATE, LANE_Z_LITERALS_PROFILE,
};

const VS_PLAIN: &str = "#version 100\nattribute vec4 a_pos;\nvoid main() { gl_Position = a_pos; }\n";

const VS_INST2: &str = "#version 300 es\n\
precision highp float;\n\
layout(location = 0) in vec4 pos;\n\
layout(location = 1) in vec2 offs;\n\
layout(location = 2) in vec4 icol;\n\
out vec4 v_col;\n\
void main()\n\
{\n\
    gl_Position = vec4(pos.xy * 0.25 + offs, 0.0, 1.0);\n\
    v_col = icol;\n\
}\n";

const FS_VCOLOR: &str = "#version 300 es\n\
precision mediump float;\n\
in vec4 v_col;\n\
layout(location = 0) out vec4 fragColor;\n\
void main()\n\
{\n\
    fragColor = v_col;\n\
}\n";

/* Cases 6 and 11 draw gl_test_vs_src / gl_test_fs_src, whose text is
 * `#version 450` (the offline PowerVR path); the online compiler takes
 * GLSL ES only, so these are the same two stages in ES 3.00 syntax. */
const VS_COLOR_UV: &str = "#version 300 es\n\
layout(location = 0) in vec4 a_pos;\n\
layout(location = 1) in vec4 a_color;\n\
layout(location = 2) in vec2 a_uv;\n\
out vec4 v_color;\n\
out vec2 v_uv;\n\
void main() {\n\
    gl_Position = a_pos;\n\
    v_color = a_color;\n\
    v_uv = a_uv;\n\
}\n";

const FS_COLOR_UV: &str = "#version 300 es\n\
precision mediump float;\n\
in vec4 v_color;\n\
in vec2 v_uv;\n\
layout(location = 0) out vec4 o_color;\n\
void main() { o_color = v_color * vec4(v_uv, 1.0, 1.0); }\n";

const FS_FSAT_CTRL: &str = "#version 100\n\
precision highp float;\n\
uniform float u_x, u_q, u_a, u_b;\n\
void main() {\n\
  float t = max(u_q, 0.0);\n\
  gl_FragColor = vec4(min(t, 1.0) * 0.5 + 0.25, t * 0.5, clamp(u_a, 0.0, 0.8) * 0.5 + 0.25,\n\
                      min(max(u_x, 0.2), 1.0) * 0.5 + 0.25);\n\
}\n";

const FS_FSAT_FOLDED: &str = "#version 100\n\
precision highp float;\n\
uniform float u_x, u_q, u_a, u_b;\n\
vec4 h(vec4 c) { return c * 0.5 + 0.25; }\n\
void main() {\n\
  gl_FragColor = h(vec4(clamp(u_x, 0.0, 1.0), min(max(u_q, 0.0), 1.0), max(min(u_a, 1.0), 0.0),\n\
                        min(1.0, max(0.0, u_a - 1.1))));\n\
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

const FS_MULONE_ONE: &str = "#version 100\n\
precision highp float;\n\
uniform float u_x, u_q, u_a, u_b;\n\
void main() { gl_FragColor = vec4(mat3(vec3(u_q, u_a, 0.0), vec3(u_a, u_a, u_q), vec3(u_b, -u_q, u_x)) * vec3(0.5, 0.5, 1.0), 1.0); }\n";

/// (case, stage, source)
const SHADERS: &[(u32, u32, &str)] = &[
    (6, SHC_STAGE_VERTEX, VS_COLOR_UV),
    (6, SHC_STAGE_FRAGMENT, FS_COLOR_UV),
    (47, SHC_STAGE_VERTEX, VS_INST2),
    (47, SHC_STAGE_FRAGMENT, FS_VCOLOR),
    (182, SHC_STAGE_FRAGMENT, FS_FSAT_CTRL),
    (182, SHC_STAGE_FRAGMENT, FS_FSAT_FOLDED),
    (182, SHC_STAGE_VERTEX, VS_FSAT_CTRL),
    (182, SHC_STAGE_VERTEX, VS_FSAT_FOLDED),
    (182, SHC_STAGE_FRAGMENT, FS_VARYING),
    (189, SHC_STAGE_FRAGMENT, FS_MULONE_HALF),
    (189, SHC_STAGE_FRAGMENT, FS_MULONE_MODS),
    (189, SHC_STAGE_FRAGMENT, FS_MULONE_ONE),
    (189, SHC_STAGE_VERTEX, VS_PLAIN),
];

/// One compile: the f20 float immediates of every source (the encoded
/// sources are read the way tests/vivante_st_profile.rs reads them) and the
/// literal constants in the constant file.
struct Out {
    words: Vec<u32>,
    f20: Vec<f32>,
    literals: Vec<u32>,
}

fn compile(stage: u32, src: &str) -> Out {
    let (mut sh, mut log) = (ShcShader::ZERO, [0 as c_char; 1024]);
    let text = format!("{src}\0");
    let f = yakogl::shaderc::online::SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
    let rc = unsafe { f(stage, text.as_ptr() as *const c_char, &mut sh, log.as_mut_ptr(), log.len()) };
    let msg: String = log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect();
    assert_eq!(rc, 0, "compile failed: {msg}\n{src}");
    // SAFETY: the compile filled `usc` with `usc_dw` dwords.
    let words = unsafe { core::slice::from_raw_parts(sh.usc, sh.usc_dw as usize) }.to_vec();
    let mut f20 = Vec::new();
    for q in words.chunks(4) {
        let ins = decode::decode_instr(&q.try_into().expect("four dwords")).expect("decodes");
        for n in 0..3 {
            let Some(s) = ins.src(n) else { continue };
            /* an immediate whose type field is 0 is an f20 */
            if s.is_immediate() && (s.amode >> 1) & 3 == 0 {
                f20.push(f32::from_bits(s.imm_payload_bits().expect("an immediate") << 12));
            }
        }
    }
    let n = sh.viv.const_count as usize;
    let mut literals = Vec::new();
    if n > 0 {
        // SAFETY: the shader's own count describes both regions.
        let kinds = unsafe { core::slice::from_raw_parts(sh.viv.const_contents, n) };
        let data = unsafe { core::slice::from_raw_parts(sh.viv.const_data, n) };
        literals = (0..n).filter(|&k| kinds[k] == SHC_VIV_CONST_LITERAL).map(|k| data[k]).collect();
    }
    Out { words, f20, literals }
}

fn compile_all() -> Vec<Out> {
    SHADERS.iter().map(|&(_, stage, src)| compile(stage, src)).collect()
}

#[test]
fn the_failing_gltest_shaders_place_literals_by_row() {
    assert_eq!(knob::mode(), LANE_Z_LITERALS_PROFILE);

    /* the constant file: no float literal is an instruction immediate, so no
     * source that reads lane z carries one */
    assert_eq!(knob::set_mode(LANE_Z_LITERALS_CONSTANT_FILE), LANE_Z_LITERALS_PROFILE);
    let cf = compile_all();
    for (&(case, _, src), o) in SHADERS.iter().zip(&cf) {
        assert!(o.f20.is_empty(), "case {case}: f20 immediates {:?} in\n{src}", o.f20);
    }
    /* the literals the failing cases name are constants instead */
    let has = |case: u32, v: f32| {
        SHADERS.iter().zip(&cf).any(|(&(c, _, _), o)| c == case && o.literals.contains(&v.to_bits()))
    };
    assert!(has(189, 0.5), "189 mulone: 0.5 in the constant file");
    assert!(has(189, 8.0), "189 mulone: 8.0 in the constant file");
    assert!(has(189, 1.0), "189 mulone: 1.0 in the constant file");
    assert!(has(182, 0.25), "182 fsat: 0.25 in the constant file");

    /* the i.MX8MP's placement: the same shaders still use immediates */
    assert_eq!(knob::set_mode(LANE_Z_LITERALS_IMMEDIATE), LANE_Z_LITERALS_CONSTANT_FILE);
    let imm = compile_all();
    let mut seen = Vec::new();
    for (&(case, _, _), o) in SHADERS.iter().zip(&imm) {
        seen.extend(o.f20.iter().map(|f| (case, f.to_bits())));
    }
    for (case, v) in [(189, 0.5f32), (189, 8.0), (182, 0.25), (182, 0.5)] {
        assert!(seen.contains(&(case, v.to_bits())), "case {case}: {v} is an f20 immediate on the i.MX8MP row");
    }
    for (a, b) in cf.iter().zip(&imm) {
        /* a shader with no float literal (a pass-through) is the same either way */
        assert_eq!(a.words != b.words, !b.f20.is_empty());
    }

    /* the default is the built row's own */
    assert_eq!(knob::set_mode(LANE_Z_LITERALS_PROFILE), LANE_Z_LITERALS_IMMEDIATE);
    let own = compile_all();
    let want = if READS_LANE_Z_LITERALS { &imm } else { &cf };
    for (a, b) in own.iter().zip(want) {
        assert_eq!(a.words, b.words);
    }
    assert_eq!(READS_LANE_Z_LITERALS, !cfg!(feature = "vivante-st"));
}
