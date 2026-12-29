// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The lane-z knob's mode 13 (src/core/gpu/vivante/knobs_lane_z.rs,
//! `LANE_Z_VS_OUT_SPLIT`, debug name `vs-out-split`, the test knob
//! `gc_debug_set_lane_z_literals(13)`): mode 11, and the vertex split
//! (src/shaderc/online/vivante/vs_split.rs) takes the output registers too,
//! so no vertex `mul` or `mad` writes lane z or w of any register. Plan
//! #443's vs-out-split, for vs-fsat-study's finding: the wrong vertex values
//! of the DK's gl_test case 182 (`fsat`, driver/tools/pvrlab/gl_test.c),
//! which change from boot to boot, come from vertex `mul`/`mad` writes to
//! lanes z/w of an output (varying) register, which mode 11 and the ST
//! row's default leave as they were. The saturate lowering is not touched.
//!
//! Pinned here:
//!
//! - mode 13 splits vertex shaders on every row, outputs included, with mode
//!   4's literal placement and fragment split; the literal arms and modes 4,
//!   10, 11 and 12 never split the outputs, the modes that compile as mode 0
//!   split them as the built row does; the cache keys mode 13 apart from mode 11 (a compile under
//!   one is never handed back under the other);
//! - case 182's two vertex shaders and a minimal VS whose `mul` writes the
//!   `.zw` of a varying (the last write of its register): under mode 11, and
//!   under mode 0 on the i.MX8MP's row, a `mul` or `mad` writes lane z or w
//!   of an output register (the ST row's mode 0 splits the outputs too since
//!   dk-mode13-session, tests/vivante_st_vs_out_split_default.rs), under
//!   mode 13 none writes lane z or w of any register; mode 13's
//!   program is mode 4's with the split applied over every register, one
//!   temporary more;
//! - the C setter accepts 13 (`test-knobs`).
//!
//!   cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,test-knobs --test vivante_lane_z_vs_out_split
//!   cargo test --no-default-features --features host-test,vivante-st,shaderc-online --test vivante_lane_z_vs_out_split
//!
//! gate: test host-test,gpu-vivante,shaderc-online,test-knobs every-declared
//! gate: test host-test,vivante-st,shaderc-online

#![cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]

use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::vivante::decode;
use yakogl::shaderc::online::vivante::isa::Instr;
use yakogl::shaderc::online::vivante::vs_split::{split_vs_encoded, Outputs};
use yakogl::shaderc::online::vivante::zw_split::zw_written;
use yakogl::vivante::knobs_lane_z as knob;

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

/// The vertex split applied to `words` with `outputs` left out: the new
/// program and how many instructions it gained.
fn split(words: &[u32], tmp: u8, outputs: Outputs) -> (Vec<u32>, usize) {
    let n = words.len() / 4;
    let mut out = words.to_vec();
    out.resize(n * 12, 0);
    let mut room = vec![0u8; 16 * (n + 2)];
    let arena = Arena::new(&mut room);
    let added = split_vs_encoded(&arena, &mut out, n, tmp, outputs, &mut []).expect("the split");
    out.truncate((n + added) * 4);
    (out, added)
}

/// Mode 13 is mode 11 with the outputs split too; the literal arms and
/// modes 4, 10, 11 and 12 never split them, and the modes that compile as
/// mode 0 split them as the built row does (the ST row only,
/// tests/vivante_st_vs_out_split_default.rs).
#[test]
fn only_mode_13_splits_vertex_outputs_and_it_is_mode_11_otherwise() {
    assert_eq!(knob::LANE_Z_VS_OUT_SPLIT, 13);
    let (m4, m11, m13) = (knob::LANE_Z_FS_ZW_SPLIT, knob::LANE_Z_VS_ZW_SPLIT, knob::LANE_Z_VS_OUT_SPLIT);
    assert!(knob::vs_out_split_for(m13));
    let never = [1, 2, 3, m4, knob::LANE_Z_FS_DP_SPLIT, m11, knob::LANE_Z_DP_MUL_MAD];
    let row = yakogl::vivante::profile::ACTIVE.vs_out_zw_split;
    for m in (-1..=14).chain([i32::MAX]).filter(|m| *m != m13) {
        if never.contains(&m) {
            assert!(!knob::vs_out_split_for(m), "mode {m} leaves the outputs' writes as they are");
        } else {
            assert_eq!(knob::vs_out_split_for(m), row, "mode {m} splits the outputs as the row does");
        }
    }
    assert!(knob::vs_zw_split_for(m13) && knob::fs_zw_split_for(m13), "both splits, as mode 11");
    assert!(!knob::fs_dp_split_for(m13) && !knob::dp_mul_mad_for(m13), "no dot-product mode");
    assert_eq!(knob::literal_mode_for(m13), m4);
    assert_eq!(knob::literal_mode_for(m13), knob::literal_mode_for(m11));
    for p in yakogl::vivante::profile::PROFILES {
        assert!(!knob::dual16_sh_config_for(p, m13) && !knob::flop_reset_for(p, m13));
        assert_eq!(knob::st_init_word_for(p, m13), None);
    }
    assert!(!knob::ps_msaa_config_init_for(m13));
    /* what selection and codegen are handed under mode 13 */
    knob::set_mode(m13);
    let got = (knob::f20_literals(), knob::s20_literals(), knob::fs_zw_split(), knob::vs_zw_split());
    let out = knob::vs_out_split();
    knob::set_mode(m11);
    let eleven = (knob::f20_literals(), knob::s20_literals(), knob::fs_zw_split(), knob::vs_zw_split());
    let out11 = knob::vs_out_split();
    knob::set_mode(knob::LANE_Z_LITERALS_PROFILE);
    assert_eq!(got, eleven, "mode 13 is mode 11 for selection and both splits");
    assert!(out && !out11);
    assert_eq!(knob::vs_out_split(), row, "mode 0 splits the outputs as the row does");
}

/// The setter takes 13 and hands it back as the previous mode. Per thread
/// in the host build, so no other test's compile moves.
#[cfg(feature = "test-knobs")]
#[test]
fn the_c_setter_accepts_mode_13() {
    use knob::gc_debug_set_lane_z_literals as set;
    assert_eq!(knob::mode(), knob::LANE_Z_LITERALS_PROFILE);
    assert_eq!(set(knob::LANE_Z_VS_OUT_SPLIT), knob::LANE_Z_LITERALS_PROFILE);
    assert_eq!(knob::mode(), 13);
    assert!(knob::vs_out_split() && knob::vs_zw_split() && knob::fs_zw_split());
    assert_eq!(set(knob::LANE_Z_LITERALS_PROFILE), knob::LANE_Z_VS_OUT_SPLIT);
    assert!(!knob::vs_out_split());
}

/// gl_test case 182's vertex shader of the folded clamps
/// (tools/shaders/gltest/fsat_vs_folded.vert, as
/// gl_test_shaders_es100.h has it).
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

/// One compile under the knob as it stands: the program, its temporary
/// count and its output registers.
fn compile(stage: u32, text: &str) -> (Vec<u32>, u16, Outputs) {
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

/// The only test of this file that compiles (the cache is single-threaded by
/// contract; the mode is per thread in the host build), and it never resets
/// the compiler: no other test of the binary compiles these texts, and the
/// cache keys the mode, so each compile below is a compile.
#[test]
fn under_mode_13_no_vertex_mul_or_mad_writes_z_or_w_of_an_output() {
    use yakogl::shaderc::SHC_STAGE_VERTEX;

    assert_eq!(knob::mode(), knob::LANE_Z_LITERALS_PROFILE, "the knob starts at the profile's placement");
    for (name, text) in [("fsat_folded", VS_FSAT_FOLDED), ("fsat_ctrl", VS_FSAT_CTRL), ("minimal", VS_MIN)] {
        let at = |m: i32| {
            knob::set_mode(m);
            compile(SHC_STAGE_VERTEX, text)
        };
        let zero = at(knob::LANE_Z_LITERALS_PROFILE);
        let four = at(knob::LANE_Z_FS_ZW_SPLIT);
        let eleven = at(knob::LANE_Z_VS_ZW_SPLIT);
        let thirteen = at(knob::LANE_Z_VS_OUT_SPLIT);
        knob::set_mode(knob::LANE_Z_LITERALS_PROFILE);

        /* mode 11 keeps an output's z/w mul or mad, and so does mode 0 on
         * a row that does not split the outputs (the i.MX8MP's); the ST
         * row's mode 0 leaves none (tests/vivante_st_vs_out_split_default.rs) */
        if yakogl::vivante::profile::ACTIVE.vs_out_zw_split {
            assert_eq!(zw_writers(&zero.0), 0, "{name}: the ST default leaves no z/w mul or mad");
        } else {
            assert!(output_zw_writers(&zero.0, zero.2) > 0, "{name}: mode 0 writes an output's z/w with a mul or mad");
        }
        assert!(output_zw_writers(&eleven.0, eleven.2) > 0, "{name}: mode 11 leaves the outputs' writes");

        /* mode 13: none on any register, the outputs where they were */
        let (words13, temps13, outs13) = &thirteen;
        assert_eq!(zw_writers(words13), 0, "{name}: mode 13 leaves no z/w mul or mad");
        assert_eq!(*outs13, four.2, "{name}: the outputs stay where they were");
        assert_ne!(words13, &eleven.0, "{name}: the cache keys mode 13 apart from mode 11");

        /* mode 13 is mode 4 with the split over every register */
        let tmp = u8::try_from(four.1).expect("a register number");
        let (want, added) = split(&four.0, tmp, Outputs::default());
        assert!(added > 0, "{name}");
        assert_eq!(words13, &want, "{name}: mode 13 is mode 4 with the outputs split too");
        assert_eq!(*temps13, four.1 + 1, "{name}: one spare register");
        assert!(*temps13 <= MAX_TEMPS, "{name}: {temps13} temporaries");
    }
}
