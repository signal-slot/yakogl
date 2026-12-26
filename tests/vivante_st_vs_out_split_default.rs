// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The ST row keeps vertex `mul`/`mad` results out of lanes z and w of its
//! output (varying) registers too by default
//! (src/core/gpu/vivante/profile.rs `vs_out_zw_split`, read through
//! `vivante::knobs_lane_z::vs_out_split` by src/shaderc/online/codegen.rs,
//! which then hands src/shaderc/online/vivante/vs_split.rs
//! `split_vs_encoded` no output registers). The lane-z knob's mode 13
//! (`vs-out-split`, the same split) read gl_test case 182's vertex saturate
//! right on every boot of the STM32MP257F-DK and passed the
//! sequence.side_effects vec4 vertex cases on high-level boots, where the
//! default compile failed them (session dk-mode13-session, plan #443,
//! slices tools/cts/log/2026-12-24-mp2-gltest-d19a6da4-mode13 and
//! 2026-12-24-mp2-gles2-d19a6da4-mode13). So the ST profile now compiles
//! that way with no knob set and without `test-knobs`, beside its vertex
//! split of the temporaries (tests/vivante_st_vs_split_default.rs) and its
//! dot-product lowering (tests/vivante_st_r1_default.rs).
//!
//! Pinned here, with the knob at its default (mode 0):
//!
//! - the rows: the ST row splits the outputs, the i.MX8MP's GC7000UL does
//!   not, and the built part's answer is ACTIVE's; the knob keeps its
//!   meaning (13 splits them on any row; 1-4 and 10-12 do not, so 11 and 12
//!   stay an A/B against 13 on one image);
//! - a `vivante-st` build: gl_test case 182's vertex shaders (the folded
//!   clamps and the controls) and a minimal VS whose `mul` writes a whole
//!   varying keep no `mul` or `mad` that writes lane z or w of any register,
//!   an output's included, and each program is the row's own literal arm
//!   (2, the constant file) with the vertex split over every register and
//!   then the dot-product lowering applied, in one spare register: the
//!   default changed nothing else;
//! - a non-ST build: the default is the GC7000UL's own compile (the literal
//!   arm 1, f20 immediates), word for word, its `mul`/`mad` writes of the
//!   outputs' z and w kept.
//!
//!   cargo test --no-default-features --features host-test,vivante-st,shaderc-online --test vivante_st_vs_out_split_default
//!   cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test vivante_st_vs_out_split_default
//!
//! gate: test host-test,vivante-st,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]

use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::vivante::decode;
use yakogl::shaderc::online::vivante::dp_split::{lower_dp_encoded, DP_MUL_MAD_LINES};
use yakogl::shaderc::online::vivante::isa::Instr;
use yakogl::shaderc::online::vivante::vs_split::{split_vs_encoded, Outputs};
use yakogl::shaderc::online::vivante::zw_split::zw_written;
use yakogl::shaderc::SHC_STAGE_VERTEX;
use yakogl::vivante::knobs_lane_z as knob;
use yakogl::vivante::profile::{self, GC7000UL_IMX8MP, GCNANOULTRA31_VIP2_ST};

/// The hardware's temporaries (`vivante::alloc::MAX_TEMPS`).
const MAX_TEMPS: u16 = 63;

fn decoded(words: &[u32]) -> Vec<Instr> {
    words.chunks(4).map(|q| decode::decode_instr(&q.try_into().expect("four dwords")).expect("decodes")).collect()
}

/// How many `mul`s and `mad`s write lane z or w of any register.
fn zw_writers(words: &[u32]) -> usize {
    decoded(words).iter().filter(|i| zw_written(i) != 0).count()
}

/// How many `mul`s and `mad`s write lane z or w of an output register.
fn output_zw_writers(words: &[u32], outputs: Outputs) -> usize {
    decoded(words).iter().filter(|i| zw_written(i) != 0 && i.dst().is_some_and(|d| outputs.has(d.reg))).count()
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

/// The ST row's vertex default applied to its own literal arm's compile:
/// the vertex split over every register (no output left out), then the
/// dot-product lowering, both in the first register above the allocator's
/// count, counted once.
fn st_default_of((words, temps, outputs): &Compiled) -> Compiled {
    let n = words.len() / 4;
    let tmp = u8::try_from(*temps).expect("a register number");
    let mut out = words.to_vec();
    out.resize(n * 4 * DP_MUL_MAD_LINES * 3, 0);
    let mut room = vec![0u8; 64 * (n + 2)];
    let arena = Arena::new(&mut room);
    let split = split_vs_encoded(&arena, &mut out, n, tmp, Outputs::default(), &mut []).expect("the vertex split");
    let lowered = lower_dp_encoded(&arena, &mut out, n + split, tmp, &mut []).expect("the lowering");
    out.truncate((n + split + lowered) * 4);
    (out, temps + u16::from(split + lowered > 0), *outputs)
}

#[test]
fn the_st_row_splits_vertex_outputs_and_the_imx8mp_row_does_not() {
    assert!(std::hint::black_box(GCNANOULTRA31_VIP2_ST.vs_out_zw_split));
    assert!(!std::hint::black_box(GC7000UL_IMX8MP.vs_out_zw_split));
    assert_eq!(profile::ACTIVE.vs_out_zw_split, cfg!(feature = "vivante-st"));
    assert_eq!(knob::mode(), knob::LANE_Z_LITERALS_PROFILE, "no knob is set");
    assert_eq!(knob::vs_out_split(), profile::ACTIVE.vs_out_zw_split, "the default is the row's");
    /* the knob keeps its meaning: 13 splits the outputs on any row; the
     * literal arms, the fragment-only modes and modes 11 and 12 do not (an
     * A/B against 13) */
    assert!(knob::vs_out_split_for(knob::LANE_Z_VS_OUT_SPLIT));
    for m in
        [1, 2, 3, knob::LANE_Z_FS_ZW_SPLIT, knob::LANE_Z_FS_DP_SPLIT, knob::LANE_Z_VS_ZW_SPLIT, knob::LANE_Z_DP_MUL_MAD]
    {
        assert!(!knob::vs_out_split_for(m), "mode {m}");
    }
    /* the modes that compile as mode 0 split the outputs as the row does */
    for m in [-1, 0, 5, 6, 7, 8, 9, 14] {
        assert_eq!(knob::vs_out_split_for(m), profile::ACTIVE.vs_out_zw_split, "mode {m}");
    }
    /* the ST default has the temporaries' split and the dot-product
     * lowering beside it; mode 13 has no lowering */
    if profile::ACTIVE.vs_out_zw_split {
        assert!(knob::vs_zw_split() && knob::fs_zw_split() && knob::dp_mul_mad());
    }
    assert!(!knob::dp_mul_mad_for(knob::LANE_Z_VS_OUT_SPLIT));
}

/// gl_test case 182's vertex shader of the folded clamps
/// (tools/shaders/gltest/fsat_vs_folded.vert, as gl_test_shaders_es100.h
/// has it).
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

/// gl_test case 182's vertex shader of the controls
/// (tools/shaders/gltest/fsat_vs_ctrl.vert).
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

/// The minimal shape: one `mul` whose result is the whole varying.
const VS_MIN: &str = "attribute vec4 a_pos;\n\
    attribute vec4 a_in0;\n\
    uniform vec4 u_scale;\n\
    varying vec4 v_color;\n\
    void main() {\n\
    gl_Position = a_pos;\n\
    v_color = a_in0 * u_scale;\n\
    }\n";

/// The only test of this file that compiles (the compile cache is
/// single-threaded by contract; the knob is per thread in the host build and
/// part of the cache key, so each compile below is a compile).
#[test]
fn the_default_compile_splits_vertex_outputs_on_the_st_row_only() {
    assert_eq!(knob::mode(), knob::LANE_Z_LITERALS_PROFILE, "the knob starts at the profile's");
    let st = profile::ACTIVE.vs_out_zw_split;
    /* the row's own literal arm: the constant file on the ST row, f20
     * immediates on the i.MX8MP's; it neither splits nor lowers */
    let own = if profile::ACTIVE.reads_lane_z_literals {
        knob::LANE_Z_LITERALS_IMMEDIATE
    } else {
        knob::LANE_Z_LITERALS_CONSTANT_FILE
    };
    assert!(!knob::vs_zw_split_for(own) && !knob::vs_out_split_for(own) && !knob::dp_mul_mad_for(own));

    for (name, text) in [("fsat_folded", VS_FSAT_FOLDED), ("fsat_ctrl", VS_FSAT_CTRL), ("minimal", VS_MIN)] {
        let default = compile(SHC_STAGE_VERTEX, text);
        knob::set_mode(own);
        let plain = compile(SHC_STAGE_VERTEX, text);
        knob::set_mode(knob::LANE_Z_LITERALS_PROFILE);

        assert!(
            output_zw_writers(&plain.0, plain.2) > 0,
            "{name}: the literal arm {own} writes an output's z/w with a mul or mad"
        );
        let (words, temps, outputs) = &default;
        assert_eq!(*outputs, plain.2, "{name}: the outputs stay where they were");
        if st {
            assert_eq!(output_zw_writers(words, *outputs), 0, "{name}: no output z/w mul or mad on the ST row");
            assert_eq!(zw_writers(words), 0, "{name}: no z/w mul or mad of any register on the ST row");
            assert_eq!(default, st_default_of(&plain), "{name}: arm {own}'s compile, split over every register");
            assert!(*temps <= MAX_TEMPS, "{name}: {temps} temporaries");
        } else {
            assert_eq!(default, plain, "{name}: the i.MX8MP default is its own compile, word for word");
            assert!(output_zw_writers(words, *outputs) > 0, "{name}: the i.MX8MP default keeps its output z/w writes");
        }
    }
    assert_eq!(knob::mode(), knob::LANE_Z_LITERALS_PROFILE);
}
