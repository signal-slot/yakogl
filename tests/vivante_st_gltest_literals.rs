// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The shaders of the five gl_test cases that failed on the STM32MP257F-DK
//! (6, 11, 47, 182, 189; docs/notes/stm32mp257f-dk-p9.md, "Cause of the
//! DK-only failures") through the online compile (`SHC_ONLINE.compile`, what
//! `glCompileShader` calls). The DK reads an f20 float immediate wrongly in
//! lane z, so with the ST row (`vivante-st`) no instruction of these programs
//! carries an f20 immediate in any source (a source that reads lane z
//! included), and every float literal is a constant-file literal. With the
//! GC7000UL row (`gpu-vivante`) the same text keeps its f20 immediates: both
//! placements are pinned, the i.MX8MP's compile is unchanged.
//!
//! The sources are the ES 1.00 / ES 3.00 set a compiling gl_test image takes
//! (driver/tools/pvrlab/gl_test_shaders_es100.h), copied here as text:
//! case 6 and 11 `VS`/`FS` and `UV_VS`/`TEXTURE_FS`, case 47 the instanced
//! pair, case 182 the fsat programs, case 189 the mulone programs.
//!
//! The only test of this file that compiles, and it never resets the
//! compiler (tools/source_rules.py): each text is compiled once.
//!
//! gate: test host-test,vivante-st,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(feature = "gpu-vivante")]

use core::ffi::c_char;
use yakogl::shaderc::online::vivante::decode;
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};
use yakogl::vivante::backend::READS_LANE_Z_LITERALS;

const VS: &str = "\
        #version 100\n\
        /* Two-varying VS: colour + uv. ES 1.00 twin of gl_test_vs_src, the pair most\n\
         * gl_test cases draw with. Order is the twin's: a_pos 0, a_color 1, a_uv 2. */\n\
        attribute vec4 a_pos;\n\
        attribute vec4 a_color;\n\
        attribute vec2 a_uv;\n\
        varying vec4 v_color;\n\
        varying vec2 v_uv;\n\
        void main() {\n\
            gl_Position = a_pos;\n\
            v_color = a_color;\n\
            v_uv = a_uv;\n\
        }\n\
    ";
const FS: &str = "\
        #version 100\n\
        /* Two-varying FS: colour modulated by uv. ES 1.00 twin of gl_test_fs_src. */\n\
        precision mediump float;\n\
        varying vec4 v_color;\n\
        varying vec2 v_uv;\n\
        void main() { gl_FragColor = v_color * vec4(v_uv, 1.0, 1.0); }\n\
    ";
const UV_VS: &str = "\
        #version 100\n\
        /* UV-only VS. ES 1.00 twin of gl_test_uv_vs_src. */\n\
        attribute vec4 a_pos;\n\
        attribute vec2 a_uv;\n\
        varying vec2 v_uv;\n\
        void main() {\n\
            gl_Position = a_pos;\n\
            v_uv = a_uv;\n\
        }\n\
    ";
const TEXTURE_FS: &str = "\
        #version 100\n\
        /* Texture-sample FS. ES 1.00 twin of gl_test_texture_fs_src: the twin's\n\
         * descriptor-set sampler becomes a plain `uniform sampler2D`, and `texture()`\n\
         * becomes `texture2D()`, which is the ES 1.00 spelling. */\n\
        precision mediump float;\n\
        varying vec2 v_uv;\n\
        uniform sampler2D u_tex;\n\
        void main() { gl_FragColor = texture2D(u_tex, v_uv); }\n\
    ";
const ES300_INST_VS: &str = "\
        #version 300 es\n\
        precision highp float;\n\
        layout(location = 0) in vec4 pos;\n\
        layout(location = 1) in vec2 offs;\n\
        layout(location = 2) in vec4 icol;\n\
        out vec4 v_col;\n\
        void main()\n\
        {\n\
            gl_Position = vec4(pos.xy * 0.25 + offs, 0.0, 1.0);\n\
            /* the last instance proves gl_InstanceID: half its colour */\n\
            v_col = gl_InstanceID == 3 ? icol * 0.5 : icol;\n\
        }\n\
    ";
const ES300_VCOLOR_FS: &str = "\
        #version 300 es\n\
        precision mediump float;\n\
        in vec4 v_col;\n\
        layout(location = 0) out vec4 fragColor;\n\
        void main()\n\
        {\n\
            fragColor = v_col;\n\
        }\n\
    ";
const FMA_PLAIN_VS: &str = "\
        #version 100\n\
        attribute vec4 a_pos;\n\
        void main() { gl_Position = a_pos; }\n\
    ";
const FSAT_FOLDED_FS: &str = "\
        #version 100\n\
        precision highp float;\n\
        uniform float u_x, u_q, u_a, u_b;\n\
        vec4 h(vec4 c) { return c * 0.5 + 0.25; }\n\
        void main() {\n\
          gl_FragColor = h(vec4(clamp(u_x, 0.0, 1.0), min(max(u_q, 0.0), 1.0), max(min(u_a, 1.0), 0.0),\n\
                                min(1.0, max(0.0, u_a - 1.1))));\n\
        }\n\
    ";
const FSAT_FOLDED_VS: &str = "\
        #version 100\n\
        attribute vec4 a_pos;\n\
        uniform float u_x, u_q, u_a, u_b;\n\
        varying vec4 v;\n\
        vec4 h(vec4 c) { return c * 0.5 + 0.25; }\n\
        void main() {\n\
          gl_Position = a_pos;\n\
          v = h(vec4(clamp(u_x, 0.0, 1.0), min(max(u_q, 0.0), 1.0), max(min(u_a, 1.0), 0.0),\n\
                     min(1.0, max(0.0, u_a - 1.1))));\n\
        }\n\
    ";
const FMA_VARYING_FS: &str = "\
        #version 100\n\
        precision mediump float;\n\
        varying vec4 v;\n\
        void main() { gl_FragColor = v; }\n\
    ";
const FSAT_CTRL_FS: &str = "\
        #version 100\n\
        precision highp float;\n\
        uniform float u_x, u_q, u_a, u_b;\n\
        void main() {\n\
          float t = max(u_q, 0.0);\n\
          gl_FragColor = vec4(min(t, 1.0) * 0.5 + 0.25, t * 0.5, clamp(u_a, 0.0, 0.8) * 0.5 + 0.25,\n\
                              min(max(u_x, 0.2), 1.0) * 0.5 + 0.25);\n\
        }\n\
    ";
const FSAT_CTRL_VS: &str = "\
        #version 100\n\
        attribute vec4 a_pos;\n\
        uniform float u_x, u_q, u_a, u_b;\n\
        varying vec4 v;\n\
        void main() {\n\
          gl_Position = a_pos;\n\
          float t = max(u_q, 0.0);\n\
          v = vec4(min(t, 1.0) * 0.5 + 0.25, t * 0.5, clamp(u_a, 0.0, 0.8) * 0.5 + 0.25,\n\
                   min(max(u_x, 0.2), 1.0) * 0.5 + 0.25);\n\
        }\n\
    ";
const MULONE_ONE_FS: &str = "\
        #version 100\n\
        precision highp float;\n\
        uniform float u_x, u_q, u_a, u_b;\n\
        void main() { gl_FragColor = vec4(mat3(vec3(u_q, u_a, 0.0), vec3(u_a, u_a, u_q), vec3(u_b, -u_q, u_x)) * vec3(0.5, 0.5, 1.0), 1.0); }\n\
    ";
const MULONE_HALF_FS: &str = "\
        #version 100\n\
        precision highp float;\n\
        uniform float u_x, u_q, u_a, u_b;\n\
        void main() { gl_FragColor = vec4(mat3(vec3(u_q, u_a, 0.0), vec3(u_a, u_a, u_q), vec3(u_b, -u_q, u_x)) * vec3(0.5), 1.0); }\n\
    ";
const MULONE_MODS_FS: &str = "\
        #version 100\n\
        precision highp float;\n\
        uniform float u_x, u_q, u_a, u_b;\n\
        void main() {\n\
          gl_FragColor = vec4(abs(u_x - 2.0 * u_a) * 1.0, 1.0 * -(u_q - u_a),\n\
                              (u_b * 1.0) * u_q * 8.0, 1.0);\n\
        }\n\
    ";

/// The f20 float immediates of a compiled program, as (value, reads lane z).
fn f20_immediates(stage: u32, text: &str) -> Vec<(f32, bool)> {
    let (mut sh, mut log) = (ShcShader::ZERO, [0 as c_char; 2048]);
    let text = format!("{text}\0");
    let f = yakogl::shaderc::online::SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
    let rc = unsafe { f(stage, text.as_ptr() as *const c_char, &mut sh, log.as_mut_ptr(), log.len()) };
    let msg: String = log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect();
    assert_eq!(rc, 0, "compile failed: {msg}\n{text}");
    // SAFETY: the compile filled `usc` with `usc_dw` dwords.
    let words = unsafe { core::slice::from_raw_parts(sh.usc, sh.usc_dw as usize) };
    let mut out = Vec::new();
    for q in words.chunks(4) {
        let ins = decode::decode_instr(&q.try_into().expect("four dwords")).expect("decodes");
        for n in 0..3 {
            let Some(s) = ins.src(n) else { continue };
            /* an immediate whose type field is 0 is an f20 */
            if s.is_immediate() && (s.amode >> 1) & 3 == 0 {
                let v = f32::from_bits(s.imm_payload_bits().expect("an immediate") << 12);
                out.push((v, s.swizzle.contains(&2)));
            }
        }
    }
    out
}

#[test]
fn the_dks_failing_gltest_shaders_place_float_literals_as_the_row_says() {
    let vs = SHC_STAGE_VERTEX;
    let fs = SHC_STAGE_FRAGMENT;
    let shaders: [(&str, u32, &str); 15] = [
        ("VS (6, 11)", vs, VS),
        ("FS (6, 11)", fs, FS),
        ("UV_VS (6)", vs, UV_VS),
        ("TEXTURE_FS (6)", fs, TEXTURE_FS),
        ("ES300_INST_VS (47)", vs, ES300_INST_VS),
        ("ES300_VCOLOR_FS (47)", fs, ES300_VCOLOR_FS),
        ("FMA_PLAIN_VS (182, 189)", vs, FMA_PLAIN_VS),
        ("FSAT_FOLDED_FS (182)", fs, FSAT_FOLDED_FS),
        ("FSAT_FOLDED_VS (182)", vs, FSAT_FOLDED_VS),
        ("FMA_VARYING_FS (182)", fs, FMA_VARYING_FS),
        ("FSAT_CTRL_FS (182)", fs, FSAT_CTRL_FS),
        ("FSAT_CTRL_VS (182)", vs, FSAT_CTRL_VS),
        ("MULONE_ONE_FS (189)", fs, MULONE_ONE_FS),
        ("MULONE_HALF_FS (189)", fs, MULONE_HALF_FS),
        ("MULONE_MODS_FS (189)", fs, MULONE_MODS_FS),
    ];
    let mut all = Vec::new();
    for (name, stage, text) in shaders {
        let imms = f20_immediates(stage, text);
        if !READS_LANE_Z_LITERALS {
            /* the ST row: no f20 immediate in any source, lane z or not */
            assert!(imms.is_empty(), "{name}: f20 immediates {imms:?}");
        }
        all.extend(imms.into_iter().map(|(v, z)| (name, v, z)));
    }
    if READS_LANE_Z_LITERALS {
        /* the i.MX8MP row keeps its immediates, lane z reads included */
        assert!(!all.is_empty(), "the GC7000UL compile of these shaders has f20 immediates");
        assert!(all.iter().any(|(_, _, z)| *z), "some immediate is read in lane z: {all:?}");
    }
    assert_eq!(READS_LANE_Z_LITERALS, !cfg!(feature = "vivante-st"));
}
