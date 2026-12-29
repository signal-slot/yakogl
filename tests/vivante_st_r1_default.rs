// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The ST row computes every `dp3` and `dp4` as a `mul`/`mad` chain in lane
//! x by default (src/core/gpu/vivante/profile.rs `dp_mul_mad`, read through
//! `vivante::knobs_lane_z::dp_mul_mad` by src/shaderc/online/codegen.rs; the
//! lowering is src/shaderc/online/vivante/dp_split.rs `lower_dp_encoded`).
//! The lane-z knob's mode 12 (`dp-mul-mad`, the same lowering) passed every
//! residual arithmetic dEQP-GLES2 case on the STM32MP257F-DK at both boot
//! levels, where the default compile failed them (session
//! dk-mode12-session, plan #443, slice
//! tools/cts/log/2026-12-23-mp2-gles2-32cf2fe3-mode12; issue #32328). So the
//! ST profile now compiles that way with no knob set and without
//! `test-knobs`, beside its fragment and vertex `mul`/`mad` splits
//! (tests/vivante_st_zw_split_default.rs, tests/vivante_st_vs_split_default.rs).
//!
//! Pinned here, with the knob at its default (mode 0):
//!
//! - the rows: the ST row lowers, the i.MX8MP's GC7000UL does not, and the
//!   built part's answer is ACTIVE's; the knob keeps its meaning (12 lowers
//!   on any row; 1-4, 10, 11 and 13 do not);
//! - a `vivante-st` build: dEQP's faceforward.highp_vec3_fragment,
//!   constant_expressions dot_vec4_fragment, matrix.mul
//!   uniform_highp_vec4_mat4_fragment and dynamic_highp_vec4_mat4_vertex
//!   keep no `dp3` or `dp4`, no fragment `mul`/`mad` writes lane z or w and
//!   no vertex `mul`/`mad` writes lane z or w of a temporary, and each
//!   program is the row's own literal arm (2, the constant file) with its
//!   split and then the lowering applied, in one spare register: the
//!   default changed nothing else;
//! - a non-ST build: the default is the GC7000UL's own compile (the literal
//!   arm 1, f20 immediates), its dot products kept, word for word.
//!
//!   cargo test --no-default-features --features host-test,vivante-st,shaderc-online --test vivante_st_r1_default
//!   cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test vivante_st_r1_default
//!
//! gate: test host-test,vivante-st,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]

use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::vivante::decode;
use yakogl::shaderc::online::vivante::dp_split::{lower_dp_encoded, DP_MUL_MAD_LINES};
use yakogl::shaderc::online::vivante::isa::Instr;
use yakogl::shaderc::online::vivante::vs_split::{split_vs_encoded, temporary_writes, Outputs};
use yakogl::shaderc::online::vivante::zw_split::{split_zw_encoded, zw_written};
use yakogl::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};
use yakogl::vivante::knobs_lane_z as knob;
use yakogl::vivante::profile::{self, GC7000UL_IMX8MP, GCNANOULTRA31_VIP2_ST};

/// The hardware's temporaries (`vivante::alloc::MAX_TEMPS`).
const MAX_TEMPS: u16 = 63;

fn decoded(words: &[u32]) -> Vec<Instr> {
    words.chunks(4).map(|q| decode::decode_instr(&q.try_into().expect("four dwords")).expect("decodes")).collect()
}

/// How many `dp3`s and `dp4`s a program has.
fn wide_dots(words: &[u32]) -> usize {
    decoded(words).iter().filter(|i| matches!(i.op().name, "dp3" | "dp4")).count()
}

/// How many `mul`s and `mad`s of a program write lane z or w (of any
/// register when `outputs` is `None`, of a temporary otherwise).
fn zw_writers(words: &[u32], outputs: Option<Outputs>) -> usize {
    let take: Vec<bool> = match outputs {
        None => vec![true; words.len() / 4],
        Some(outs) => {
            let mut room = vec![0u8; 16 * (words.len() / 4 + 2)];
            let arena = Arena::new(&mut room);
            temporary_writes(&arena, words, words.len() / 4, outs).expect("decodes").to_vec()
        }
    };
    decoded(words).iter().zip(take).filter(|(i, t)| *t && zw_written(i) != 0).count()
}

/// One compile: the program, its temporary count and its output registers.
type Compiled = (Vec<u32>, u16, Outputs);

/// One compile under the knob as it stands.
fn compile(stage: u32, text: &str) -> Compiled {
    use core::ffi::c_char;
    use yakogl::shaderc::SHC_VIV_NO_REG;
    let (mut sh, mut log) = (yakogl::shaderc::ShcShader::ZERO, [0 as c_char; 1024]);
    let text = format!("{text}\0");
    let f = yakogl::shaderc::online::SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
    let rc = unsafe { f(stage, text.as_ptr() as *const c_char, &mut sh, log.as_mut_ptr(), log.len()) };
    let msg: String = log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect();
    assert_eq!(rc, 0, "compile failed: {msg}");
    let outputs = Outputs::of(
        sh.viv
            .outputs()
            .iter()
            .map(|io| io.reg)
            .chain([sh.viv.vs_pos_out_reg, sh.viv.vs_pointsize_out_reg, sh.viv.ps_color_out_reg])
            .filter(|r| *r != SHC_VIV_NO_REG),
    );
    // SAFETY: the compile filled `usc` with `usc_dw` dwords.
    (unsafe { core::slice::from_raw_parts(sh.usc, sh.usc_dw as usize) }.to_vec(), sh.temps, outputs)
}

/// The ST row's default applied to its own literal arm's compile: the
/// stage's `mul`/`mad` split, then the dot-product lowering, both in the
/// first register above the allocator's count, counted once.
fn st_default_of(stage: u32, (words, temps, outputs): &Compiled) -> Compiled {
    let n = words.len() / 4;
    let tmp = u8::try_from(*temps).expect("a register number");
    let mut out = words.to_vec();
    out.resize(n * 4 * DP_MUL_MAD_LINES * 3, 0);
    let mut room = vec![0u8; 64 * (n + 2)];
    let arena = Arena::new(&mut room);
    let split = if stage == SHC_STAGE_VERTEX {
        /* the ST row splits the outputs' writes too (`vs_out_zw_split`) */
        let outs = if profile::ACTIVE.vs_out_zw_split { Outputs::default() } else { *outputs };
        split_vs_encoded(&arena, &mut out, n, tmp, outs, &mut []).expect("the vertex split")
    } else {
        split_zw_encoded(&arena, &mut out, n, tmp, &mut []).expect("the fragment split")
    };
    let lowered = lower_dp_encoded(&arena, &mut out, n + split, tmp, &mut []).expect("the lowering");
    out.truncate((n + split + lowered) * 4);
    (out, temps + u16::from(split + lowered > 0), *outputs)
}

#[test]
fn the_st_row_lowers_dot_products_and_the_imx8mp_row_does_not() {
    assert!(std::hint::black_box(GCNANOULTRA31_VIP2_ST.dp_mul_mad));
    assert!(!std::hint::black_box(GC7000UL_IMX8MP.dp_mul_mad));
    assert_eq!(profile::ACTIVE.dp_mul_mad, cfg!(feature = "vivante-st"));
    assert_eq!(knob::mode(), knob::LANE_Z_LITERALS_PROFILE, "no knob is set");
    assert_eq!(knob::dp_mul_mad(), profile::ACTIVE.dp_mul_mad, "the default is the row's");
    /* the knob keeps its meaning: 12 lowers on any row; the literal arms
     * and the split modes do not (an A/B against 12) */
    assert!(knob::dp_mul_mad_for(knob::LANE_Z_DP_MUL_MAD));
    for m in [
        1,
        2,
        3,
        knob::LANE_Z_FS_ZW_SPLIT,
        knob::LANE_Z_FS_DP_SPLIT,
        knob::LANE_Z_VS_ZW_SPLIT,
        knob::LANE_Z_VS_OUT_SPLIT,
    ] {
        assert!(!knob::dp_mul_mad_for(m), "mode {m}");
    }
    /* the modes that compile as mode 0 lower as the row does */
    for m in [-1, 0, 5, 6, 7, 8, 9, 14] {
        assert_eq!(knob::dp_mul_mad_for(m), profile::ACTIVE.dp_mul_mad, "mode {m}");
    }
    /* the ST default has both splits beside the lowering, as mode 12 does */
    if profile::ACTIVE.dp_mul_mad {
        assert!(knob::fs_zw_split() && knob::vs_zw_split());
    }
}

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

/// dEQP-GLES2 shaders.constant_expressions.builtin_functions.geometric
/// dot_vec4_fragment, as the case passes it.
const FS_CONST_DOT4: &str = "#version 100\n\
    precision highp float;\n\
    precision highp int;\n\
    bool isOk (float a, float b, float eps) { return (abs(a-b) <= (eps*abs(b) + eps)); }\n\
    uniform float ref_out0;\n\
    float out0;\n\
    void main()\n\
    {\n\
    const float cval = dot(vec4(1.0), vec4(1.0));\n\
    out0 = cval;\n\
    bool RES = isOk(out0, ref_out0, 0.05);\n\
    gl_FragColor = vec4(RES, RES, RES, 1.0);\n\
    }\n";

/// dEQP-GLES2 shaders.matrix.mul.uniform_highp_vec4_mat4_fragment.
const FS_VEC4_MAT4: &str = "varying highp vec4 v_coords;\n\
    uniform highp mat4 u_in1;\n\
    void main (void)\n\
    {\n\
    highp vec4 res = v_coords * u_in1;\n\
    gl_FragColor = vec4(res.x, res.y, res.z+res.w, 1.0);\n\
    }\n";

/// dEQP-GLES2 shaders.matrix.mul.dynamic_highp_vec4_mat4_vertex.
const VS_VEC4_MAT4: &str = "attribute highp vec4 a_position;\n\
    varying mediump vec4 v_color;\n\
    attribute highp vec4 a_coords;\n\
    attribute highp mat4 a_mat4;\n\
    void main (void)\n\
    {\n\
    gl_Position = a_position;\n\
    highp vec4 res = a_coords * a_mat4;\n\
    v_color = vec4(res.x, res.y, res.z+res.w, 1.0);\n\
    }\n";

/// The only test of this file that compiles (the compile cache is
/// single-threaded by contract; the knob is per thread in the host build and
/// part of the cache key, so each compile below is a compile).
#[test]
fn the_default_compile_lowers_dot_products_on_the_st_row_only() {
    assert_eq!(knob::mode(), knob::LANE_Z_LITERALS_PROFILE, "the knob starts at the profile's");
    let st = profile::ACTIVE.dp_mul_mad;
    /* the row's own literal arm: the constant file on the ST row, f20
     * immediates on the i.MX8MP's; it neither splits nor lowers */
    let own = if profile::ACTIVE.reads_lane_z_literals {
        knob::LANE_Z_LITERALS_IMMEDIATE
    } else {
        knob::LANE_Z_LITERALS_CONSTANT_FILE
    };
    assert!(!knob::dp_mul_mad_for(own) && !knob::fs_zw_split_for(own) && !knob::vs_zw_split_for(own));

    for (name, stage, text) in [
        ("faceforward.highp_vec3_fragment", SHC_STAGE_FRAGMENT, FS_FACEFORWARD),
        ("constant dot_vec4_fragment", SHC_STAGE_FRAGMENT, FS_CONST_DOT4),
        ("uniform_highp_vec4_mat4_fragment", SHC_STAGE_FRAGMENT, FS_VEC4_MAT4),
        ("dynamic_highp_vec4_mat4_vertex", SHC_STAGE_VERTEX, VS_VEC4_MAT4),
    ] {
        let default = compile(stage, text);
        knob::set_mode(own);
        let plain = compile(stage, text);
        knob::set_mode(knob::LANE_Z_LITERALS_PROFILE);

        assert!(wide_dots(&plain.0) > 0, "{name}: the literal arm {own} has a dp3 or dp4");
        let (words, temps, outputs) = &default;
        if st {
            assert_eq!(wide_dots(words), 0, "{name}: no dp3 or dp4 on the ST row");
            let outs = if stage == SHC_STAGE_VERTEX { Some(*outputs) } else { None };
            assert_eq!(zw_writers(words, outs), 0, "{name}: no mul or mad the split forbids writes z or w");
            assert_eq!(default, st_default_of(stage, &plain), "{name}: arm {own}'s compile, split and lowered");
            assert!(*temps <= MAX_TEMPS, "{name}: {temps} temporaries");
        } else {
            assert_eq!(default, plain, "{name}: the i.MX8MP default is its own compile, word for word");
        }
    }
    assert_eq!(knob::mode(), knob::LANE_Z_LITERALS_PROFILE);
}
