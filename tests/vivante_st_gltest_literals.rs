// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The gl_test cases that failed on the STM32MP257F-DK (6, 11, 47, 182,
//! 189; docs/notes/stm32mp257f-dk-p9.md, "Cause of the DK-only failures")
//! compile, on the ST row, without an f20 float immediate: every float
//! literal is in the constant file, so no source can be read with the
//! lane-z fault (bits 8-10 set in lane z). The shader texts are copied from
//! driver/tools/pvrlab/gl_test_shaders.h (the programs each case links in
//! driver/tools/pvrlab/gl_test.c: `case_es3inst`, `case_fsat`, `case_mulone`).
//! Cases 6 and 11 link only `#version 450` texts (`gl_test_vs_src`,
//! `gl_test_fs_src`, ...), which the online GLSL ES compiler refuses (they
//! reach the board as precompiled blobs), so they are not in this file. The other half pins the placement the
//! i.MX8MP row keeps: the same texts compiled with the knob forced to
//! immediates still carry f20 sources, so both behaviours are pinned. The
//! knob (`vivante::knobs_lane_z`) is per thread in the host build and the
//! compile cache keys its mode, so one binary checks both placements; the
//! row's own default is checked against the one it should equal.
//!
//! Features: `cargo test --no-default-features --features
//! host-test,vivante-st,shaderc-online --test vivante_st_gltest_literals`
//! (the gpu-vivante set runs the same file: the default then is the
//! i.MX8MP's immediates).
//!
//! gate: test host-test,vivante-st,shaderc-online

#![cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]

use core::ffi::c_char;
use yakogl::shaderc::online::vivante::decode;
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};
use yakogl::vivante::backend::READS_LANE_Z_LITERALS;
use yakogl::vivante::knobs_lane_z::{
    self as knob, LANE_Z_LITERALS_CONSTANT_FILE, LANE_Z_LITERALS_IMMEDIATE, LANE_Z_LITERALS_PROFILE,
};

const ES300_INST_VS: &str = concat!(
    "#version 300 es\n",
    "precision highp float;\n",
    "layout(location = 0) in vec4 pos;\n",
    "layout(location = 1) in vec2 offs;\n",
    "layout(location = 2) in vec4 icol;\n",
    "out vec4 v_col;\n",
    "void main()\n",
    "{\n",
    "    gl_Position = vec4(pos.xy * 0.25 + offs, 0.0, 1.0);\n",
    "    /* the last instance proves gl_InstanceID: half its colour */\n",
    "    v_col = gl_InstanceID == 3 ? icol * 0.5 : icol;\n",
    "}\n",
);

const ES300_VCOLOR_FS: &str = concat!(
    "#version 300 es\n",
    "precision mediump float;\n",
    "in vec4 v_col;\n",
    "layout(location = 0) out vec4 fragColor;\n",
    "void main()\n",
    "{\n",
    "    fragColor = v_col;\n",
    "}\n",
);

const FMA_PLAIN_VS: &str =
    concat!("#version 100\n", "attribute vec4 a_pos;\n", "void main() { gl_Position = a_pos; }\n",);

const FSAT_FOLDED_FS: &str = concat!(
    "#version 100\n",
    "precision highp float;\n",
    "uniform float u_x, u_q, u_a, u_b;\n",
    "vec4 h(vec4 c) { return c * 0.5 + 0.25; }\n",
    "void main() {\n",
    "  gl_FragColor = h(vec4(clamp(u_x, 0.0, 1.0), min(max(u_q, 0.0), 1.0), max(min(u_a, 1.0), 0.0),\n",
    "                        min(1.0, max(0.0, u_a - 1.1))));\n",
    "}\n",
);

const FSAT_FOLDED_VS: &str = concat!(
    "#version 100\n",
    "attribute vec4 a_pos;\n",
    "uniform float u_x, u_q, u_a, u_b;\n",
    "varying vec4 v;\n",
    "vec4 h(vec4 c) { return c * 0.5 + 0.25; }\n",
    "void main() {\n",
    "  gl_Position = a_pos;\n",
    "  v = h(vec4(clamp(u_x, 0.0, 1.0), min(max(u_q, 0.0), 1.0), max(min(u_a, 1.0), 0.0),\n",
    "             min(1.0, max(0.0, u_a - 1.1))));\n",
    "}\n",
);

const FMA_VARYING_FS: &str = concat!(
    "#version 100\n",
    "precision mediump float;\n",
    "varying vec4 v;\n",
    "void main() { gl_FragColor = v; }\n",
);

const FSAT_CTRL_FS: &str = concat!(
    "#version 100\n",
    "precision highp float;\n",
    "uniform float u_x, u_q, u_a, u_b;\n",
    "void main() {\n",
    "  float t = max(u_q, 0.0);\n",
    "  gl_FragColor = vec4(min(t, 1.0) * 0.5 + 0.25, t * 0.5, clamp(u_a, 0.0, 0.8) * 0.5 + 0.25,\n",
    "                      min(max(u_x, 0.2), 1.0) * 0.5 + 0.25);\n",
    "}\n",
);

const FSAT_CTRL_VS: &str = concat!(
    "#version 100\n",
    "attribute vec4 a_pos;\n",
    "uniform float u_x, u_q, u_a, u_b;\n",
    "varying vec4 v;\n",
    "void main() {\n",
    "  gl_Position = a_pos;\n",
    "  float t = max(u_q, 0.0);\n",
    "  v = vec4(min(t, 1.0) * 0.5 + 0.25, t * 0.5, clamp(u_a, 0.0, 0.8) * 0.5 + 0.25,\n",
    "           min(max(u_x, 0.2), 1.0) * 0.5 + 0.25);\n",
    "}\n",
);

const MULONE_ONE_FS: &str = concat!(
    "#version 100\n",
    "precision highp float;\n",
    "uniform float u_x, u_q, u_a, u_b;\n",
    "void main() { gl_FragColor = vec4(mat3(vec3(u_q, u_a, 0.0), vec3(u_a, u_a, u_q), vec3(u_b, -u_q, u_x)) * vec3(0.5, 0.5, 1.0), 1.0); }\n",
);

const MULONE_HALF_FS: &str = concat!(
    "#version 100\n",
    "precision highp float;\n",
    "uniform float u_x, u_q, u_a, u_b;\n",
    "void main() { gl_FragColor = vec4(mat3(vec3(u_q, u_a, 0.0), vec3(u_a, u_a, u_q), vec3(u_b, -u_q, u_x)) * vec3(0.5), 1.0); }\n",
);

const MULONE_MODS_FS: &str = concat!(
    "#version 100\n",
    "precision highp float;\n",
    "uniform float u_x, u_q, u_a, u_b;\n",
    "void main() {\n",
    "  gl_FragColor = vec4(abs(u_x - 2.0 * u_a) * 1.0, 1.0 * -(u_q - u_a),\n",
    "                      (u_b * 1.0) * u_q * 8.0, 1.0);\n",
    "}\n",
);

/// (case, stage, name, text): every online-compilable program the cases link.
const PROGRAMS: &[(u32, u32, &str, &str)] = &[
    (47, SHC_STAGE_VERTEX, "es300_inst_vs", ES300_INST_VS),
    (47, SHC_STAGE_FRAGMENT, "es300_vcolor_fs", ES300_VCOLOR_FS),
    (182, SHC_STAGE_VERTEX, "fma_plain_vs", FMA_PLAIN_VS),
    (182, SHC_STAGE_FRAGMENT, "fsat_folded_fs", FSAT_FOLDED_FS),
    (182, SHC_STAGE_VERTEX, "fsat_folded_vs", FSAT_FOLDED_VS),
    (182, SHC_STAGE_FRAGMENT, "fma_varying_fs", FMA_VARYING_FS),
    (182, SHC_STAGE_FRAGMENT, "fsat_ctrl_fs", FSAT_CTRL_FS),
    (182, SHC_STAGE_VERTEX, "fsat_ctrl_vs", FSAT_CTRL_VS),
    (189, SHC_STAGE_VERTEX, "fma_plain_vs", FMA_PLAIN_VS),
    (189, SHC_STAGE_FRAGMENT, "mulone_one_fs", MULONE_ONE_FS),
    (189, SHC_STAGE_FRAGMENT, "mulone_half_fs", MULONE_HALF_FS),
    (189, SHC_STAGE_FRAGMENT, "mulone_mods_fs", MULONE_MODS_FS),
];

/// The f20 float immediates of one compile, in source order.
fn f20_sources(stage: u32, text: &str) -> Result<Vec<f32>, String> {
    let (mut sh, mut log) = (ShcShader::ZERO, [0 as c_char; 1024]);
    let text = format!("{text}\0");
    let f = yakogl::shaderc::online::SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
    let rc = unsafe { f(stage, text.as_ptr() as *const c_char, &mut sh, log.as_mut_ptr(), log.len()) };
    let msg: String = log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect();
    if rc != 0 {
        return Err(msg);
    }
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
    Ok(out)
}

/// Every program under the placement `mode` forces: its case, its name and
/// its f20 sources. A program the online compile refuses is listed with its
/// log, so the test names it.
fn compile_all(mode: i32) -> Vec<(u32, &'static str, Result<Vec<f32>, String>)> {
    let was = knob::set_mode(mode);
    let out = PROGRAMS.iter().map(|&(case, stage, name, text)| (case, name, f20_sources(stage, text))).collect();
    knob::set_mode(was);
    out
}

/// On the ST row's placement (the constant file) no program of these
/// cases has an f20 source, so none is read with lane z's extra bits.
#[test]
fn the_cases_carry_no_f20_immediate_in_the_constant_file() {
    for (case, name, r) in compile_all(LANE_Z_LITERALS_CONSTANT_FILE) {
        let f20 = r.unwrap_or_else(|log| panic!("case {case} {name}: {log}"));
        assert!(f20.is_empty(), "case {case} {name}: f20 sources {f20:?}");
    }
}

/// The i.MX8MP's placement: the same texts forced to immediates still use
/// f20 sources (the literals of the cases), and
/// at least one program of every case does, so the check above has
/// something to rule out.
#[test]
fn the_same_texts_use_f20_immediates_where_the_row_reads_them() {
    let all = compile_all(LANE_Z_LITERALS_IMMEDIATE);
    for case in [47, 182, 189] {
        let mut any = false;
        for (c, name, r) in all.iter().filter(|(c, ..)| *c == case) {
            let f20 = r.as_ref().unwrap_or_else(|log| panic!("case {c} {name}: {log}"));
            any |= !f20.is_empty();
        }
        assert!(any, "case {case}: no program carries an f20 immediate");
    }
}

/// The built row's own default is the placement it should have: no f20
/// source with `vivante-st`, the immediates of the i.MX8MP otherwise.
#[test]
fn the_default_is_the_rows_own_placement() {
    assert_eq!(knob::mode(), LANE_Z_LITERALS_PROFILE);
    let own =
        compile_all(if READS_LANE_Z_LITERALS { LANE_Z_LITERALS_IMMEDIATE } else { LANE_Z_LITERALS_CONSTANT_FILE });
    let default = compile_all(LANE_Z_LITERALS_PROFILE);
    for ((case, name, a), (_, _, b)) in own.iter().zip(&default) {
        assert_eq!(a.as_ref().map(Vec::len), b.as_ref().map(Vec::len), "case {case} {name}");
    }
    assert_eq!(READS_LANE_Z_LITERALS, !cfg!(feature = "vivante-st"));
}
