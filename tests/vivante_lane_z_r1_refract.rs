// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Lane-z knob mode 12 (`LANE_Z_DP_MUL_MAD`, src/core/gpu/vivante/
//! knobs_lane_z.rs; the lowering is src/shaderc/online/vivante/dp_split.rs)
//! against the two dEQP-GLES2 programs plan #443's refract-study named next
//! to the R1 class: `geometric.faceforward.highp_vec3_fragment` (the
//! listing has `dp3 t2.x, t3.wyzw, t2.yzxy`) and
//! `geometric.refract.highp_vec3_float_fragment` (`dp3 t5.x, t2.yzxy,
//! t1.zxyz`). Both fail on the STM32MP257F-DK for R1's reason: a dot product
//! multiplies its sources' lanes z and w in the ALU's lanes z and w even
//! when it writes only `.x`.
//!
//! Pinned here, for each program on the ST profile's compile:
//!
//! - under mode 11 (both splits, no lowering) the program has at least one
//!   `dp3` (the lowering is what removes it);
//! - under mode 12 it has no `dp3` and no `dp4`, and neither has the ST
//!   row's default compile (mode 0), which lowers them too
//!   (`ChipProfile::dp_mul_mad`, tests/vivante_st_r1_default.rs); on a
//!   row without the lowering (the i.MX8MP's, the `gpu-vivante` row) mode 0
//!   keeps as many `dp3`s and `dp4`s as mode 11.
//!
//! The GLSL is the fragment shader the dEQP case builds (the shader-case
//! template with the case's expression), written out here.
//!
//!   cargo test --no-default-features --features host-test,vivante-st,shaderc-online --test vivante_lane_z_r1_refract
//!
//! gate: test host-test,vivante-st,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]

use yakogl::shaderc::online::vivante::decode;
use yakogl::shaderc::online::vivante::isa::Instr;
use yakogl::shaderc::SHC_STAGE_FRAGMENT;
use yakogl::vivante::knobs_lane_z as knob;

/// dEQP-GLES2 shaders.builtin_functions.geometric.faceforward.highp_vec3_fragment.
const FS_FACEFORWARD: &str = "precision mediump float;\n\
    varying highp vec4 v_coords;\n\
    void main (void)\n\
    {\n\
    highp vec3 in0 = v_coords.xyz;\n\
    highp vec3 in1 = v_coords.wzy;\n\
    highp vec3 in2 = v_coords.yxw;\n\
    highp vec3 res = faceforward(in0, in1, in2);\n\
    gl_FragColor = vec4(res, 1.0);\n\
    }\n";

/// dEQP-GLES2 shaders.builtin_functions.geometric.refract.highp_vec3_float_fragment.
const FS_REFRACT: &str = "precision mediump float;\n\
    varying highp vec4 v_coords;\n\
    void main (void)\n\
    {\n\
    highp vec3 in0 = v_coords.xyz;\n\
    highp vec3 in1 = v_coords.wzy;\n\
    highp float in2 = v_coords.x;\n\
    highp vec3 res = refract(in0, in1, in2);\n\
    gl_FragColor = vec4(res, 1.0);\n\
    }\n";

fn dp3s(words: &[u32]) -> (usize, usize) {
    let mut n = (0, 0);
    for q in words.chunks(4) {
        let i: Instr = decode::decode_instr(&q.try_into().expect("four dwords")).expect("decodes");
        match i.op().name {
            "dp3" => n.0 += 1,
            "dp4" => n.1 += 1,
            _ => {}
        }
    }
    n
}

/// One compile under `mode`, the knob put back to the profile's afterwards.
fn compile_under(mode: i32, text: &str) -> Vec<u32> {
    use core::ffi::c_char;
    knob::set_mode(mode);
    let (mut sh, mut log) = (yakogl::shaderc::ShcShader::ZERO, [0 as c_char; 1024]);
    let text = format!("{text}\0");
    let f = yakogl::shaderc::online::SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
    let rc = unsafe { f(SHC_STAGE_FRAGMENT, text.as_ptr() as *const c_char, &mut sh, log.as_mut_ptr(), log.len()) };
    knob::set_mode(knob::LANE_Z_LITERALS_PROFILE);
    let msg: String = log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect();
    assert_eq!(rc, 0, "compile failed: {msg}");
    // SAFETY: the compile filled `usc` with `usc_dw` dwords.
    unsafe { core::slice::from_raw_parts(sh.usc, sh.usc_dw as usize) }.to_vec()
}

/// The only test of this file that compiles (the cache is single-threaded by
/// contract; the mode is per thread in the host build and the cache keys it).
#[test]
fn mode_12_leaves_no_dp3_or_dp4_in_faceforward_and_refract() {
    assert_eq!(knob::mode(), knob::LANE_Z_LITERALS_PROFILE);
    for (name, text) in [("faceforward", FS_FACEFORWARD), ("refract", FS_REFRACT)] {
        let eleven = dp3s(&compile_under(knob::LANE_Z_VS_ZW_SPLIT, text));
        assert!(eleven.0 > 0, "{name}: mode 11 has a dp3");
        let twelve = dp3s(&compile_under(knob::LANE_Z_DP_MUL_MAD, text));
        assert_eq!(twelve, (0, 0), "{name}: mode 12 leaves no dp3 or dp4");
        let zero = dp3s(&compile_under(knob::LANE_Z_LITERALS_PROFILE, text));
        if yakogl::vivante::profile::ACTIVE.dp_mul_mad {
            assert_eq!(zero, (0, 0), "{name}: the ST default (mode 0) leaves no dp3 or dp4");
        } else {
            assert_eq!(zero, eleven, "{name}: a row without the lowering keeps its dot products under mode 0");
        }
    }
}
