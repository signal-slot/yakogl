// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The fragment colour output register of dEQP's `div` highp vec3 / vec4
//! fragment shaders, and the PS output state the back end programs for it
//! (docs/notes/stm32mp257f-dk-lane-z.md 6.3; plan #548 item st-colorout-test).
//!
//! Commit 965d678b9 (plan #421) moved the fragment colour output off `t1`
//! for vec3, clamp and radians-shaped shaders, while vec4 stayed on `t1`; the
//! DK's `div.highp_vec3_fragment` passed in P9 and fails in later sweeps. A
//! non-`t1` `ps_color_out_reg` is the suspect. This test is the host
//! reference for the note's board check (vec3 and vec4 in one boot): it
//! compiles both shaders, reads `ps_color_out_reg` of the compile, and
//! asserts it is what `vivante::shader::ps_target_words` puts in the low byte
//! of PS_OUTPUT_REG for a one-target RGBA8 draw (RT0 = `ps_color_out_reg`).
//! Both rows pin the register the code gives today: vec3 on `t2`, vec4 on `t1`
//! (`VEC3_REG`, `VEC4_REG`); both profiles give the same register.
//!
//! The shader texts are VK-GL-CTS es2fShaderOperatorTests.cpp's
//! ShaderRenderCase fragment template for `div` (`in0 / in1`, the swizzles of
//! `s_inSwizzles` / `s_outSwizzles`, scale 1.0, bias 0.0), highp.
//!
//! gate: test host-test,vivante-st,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]

use core::ffi::c_char;
use yakogl::backend::*;
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT};
use yakogl::vivante::shader::ps_target_words;

const VEC3: &str = "varying highp vec4 v_in0;\nvarying highp vec4 v_in1;\n\nvoid main()\n{\n\
    \thighp vec3 in0 = v_in0.zxy;\n\thighp vec3 in1 = v_in1.yzx;\n\thighp vec3 res = vec3(0.0);\n\n\
    \tres = in0 / in1;\n\n\
    \tmediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);\n\tcolor.xyz = res;\n\tgl_FragColor = color;\n}\n";

const VEC4: &str = "varying highp vec4 v_in0;\nvarying highp vec4 v_in1;\n\nvoid main()\n{\n\
    \thighp vec4 in0 = v_in0.yzwx;\n\thighp vec4 in1 = v_in1.wzyx;\n\thighp vec4 res = vec4(0.0);\n\n\
    \tres = in0 / in1;\n\n\
    \tmediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);\n\tcolor.xyzw = res;\n\tgl_FragColor = color;\n}\n";

/// The colour output register of the compile on both profiles today.
const VEC3_REG: u8 = 2;
const VEC4_REG: u8 = 1;

fn compile(fs: &str) -> ShcShader {
    let (mut sh, mut log) = (ShcShader::ZERO, [0 as c_char; 1024]);
    let text = format!("{fs}\0");
    let f = yakogl::shaderc::online::SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
    let rc = unsafe { f(SHC_STAGE_FRAGMENT, text.as_ptr() as *const c_char, &mut sh, log.as_mut_ptr(), log.len()) };
    let msg: String = log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect();
    assert_eq!(rc, 0, "compile failed: {msg}");
    sh
}

/// A one-target RGBA8 draw.
fn draw() -> GlesDraw {
    let mut d = GlesDraw::ZERO;
    d.targets[0] = GlesDrawTarget { gpu: 0x1000_0000, w: 20, h: 10, format: GLES_SURF_RGBA8888, out_shift: 0 };
    d.target_gpu = d.targets[0].gpu;
    d.target_w = 20;
    d.target_h = 10;
    d.target_format = GLES_SURF_RGBA8888;
    d.num_targets = 1;
    d
}

/// One test, two compiles in a fixed order (the compile cache is
/// single-threaded by contract).
#[test]
fn div_highp_vec3_and_vec4_colour_output_matches_the_programmed_ps_output() {
    for (name, src, want) in [("vec3", VEC3, VEC3_REG), ("vec4", VEC4, VEC4_REG)] {
        let sh = compile(src);
        let reg = sh.viv.ps_color_out_reg;
        assert_eq!(reg, want, "{name}: the compile's colour output register");
        let w = ps_target_words(&draw(), &sh.viv);
        assert_eq!(w.output_reg[0] & 0xff, reg as u32, "{name}: RT0 of PS_OUTPUT_REG is the compile's register");
        assert_eq!(w.output_reg[0] >> 8, 0, "{name}: no other target is routed");
        assert_eq!(w.targets, 1);
    }
}
