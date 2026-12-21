// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The colour-output knob (`vivante::knob_colorout_t1`, plan #548 item
//! colorout-t1-option): with it on, dEQP's `div` highp vec3 fragment shader
//! writes its colour to `t1`, as the vec4 one does, and the PS output state
//! names `t1`; with it off (the default), both shaders keep the registers
//! tests/vivante_st_color_out.rs pins (vec3 `t2`, vec4 `t1`).
//!
//! The board question this serves is docs/notes/stm32mp257f-dk-lane-z.md
//! 6.3: whether the DK's `div.highp_vec3_fragment` fails because its colour
//! output is not in `t1`. A board session compares the two settings through
//! `gc_debug_set_colorout_t1` (a `test-knobs` build).
//!
//! The shader texts are those of tests/vivante_st_color_out.rs (VK-GL-CTS
//! es2fShaderOperatorTests.cpp's ShaderRenderCase fragment template for
//! `div`, highp).
//!
//! gate: test host-test,vivante-st,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]

use core::ffi::c_char;
use yakogl::backend::*;
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT};
use yakogl::vivante::knob_colorout_t1;
use yakogl::vivante::shader::ps_target_words;

const VEC3: &str = "varying highp vec4 v_in0;\nvarying highp vec4 v_in1;\n\nvoid main()\n{\n\
    \thighp vec3 in0 = v_in0.zxy;\n\thighp vec3 in1 = v_in1.yzx;\n\thighp vec3 res = vec3(0.0);\n\n\
    \tres = in0 / in1;\n\n\
    \tmediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);\n\tcolor.xyz = res;\n\tgl_FragColor = color;\n}\n";

const VEC4: &str = "varying highp vec4 v_in0;\nvarying highp vec4 v_in1;\n\nvoid main()\n{\n\
    \thighp vec4 in0 = v_in0.yzwx;\n\thighp vec4 in1 = v_in1.wzyx;\n\thighp vec4 res = vec4(0.0);\n\n\
    \tres = in0 / in1;\n\n\
    \tmediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);\n\tcolor.xyzw = res;\n\tgl_FragColor = color;\n}\n";

/// tests/vivante_st_color_out.rs's registers: the knob off.
const OFF_VEC3_REG: u8 = 2;
const OFF_VEC4_REG: u8 = 1;
/// The knob on: both in `t1`.
const ON_REG: u8 = 1;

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

/// The compile's colour output register, checked against RT0 of the PS
/// output state the back end programs for it.
fn colour_reg(name: &str, src: &str) -> u8 {
    let sh = compile(src);
    let reg = sh.viv.ps_color_out_reg;
    let w = ps_target_words(&draw(), &sh.viv);
    assert_eq!(w.output_reg[0] & 0xff, reg as u32, "{name}: RT0 of PS_OUTPUT_REG is the compile's register");
    assert_eq!(w.output_reg[0] >> 8, 0, "{name}: no other target is routed");
    assert_eq!(w.targets, 1, "{name}: one target");
    reg
}

/// One test, the compiles in a fixed order on one thread (the compile cache
/// is single-threaded by contract; the knob is per thread in a host-test
/// build and part of the cache key, so the off and on compiles of one text
/// are separate records).
#[test]
fn colour_output_in_t1_with_the_knob_and_as_before_without() {
    assert!(!knob_colorout_t1::on(), "the knob is off by default");
    for (name, src, want) in [("vec3", VEC3, OFF_VEC3_REG), ("vec4", VEC4, OFF_VEC4_REG)] {
        assert_eq!(colour_reg(name, src), want, "{name}, knob off: the register tests/vivante_st_color_out.rs pins");
    }
    let was = knob_colorout_t1::set(true);
    assert!(!was);
    let on: Vec<(&str, u8)> = [("vec3", VEC3), ("vec4", VEC4)].iter().map(|(n, s)| (*n, colour_reg(n, s))).collect();
    knob_colorout_t1::set(false);
    for (name, reg) in on {
        assert_eq!(reg, ON_REG, "{name}, knob on: the colour output and PS_OUTPUT_REG's RT0 are t1");
    }
    /* Off again: the records compiled before the knob are handed back. */
    assert_eq!(colour_reg("vec3", VEC3), OFF_VEC3_REG, "vec3, knob off again");
}
