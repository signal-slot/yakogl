// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The ST row computes every `dp3` and `dp4` as a `mul`/`mad` chain in lane
//! x by default, in both stages (src/core/gpu/vivante/profile.rs
//! `dp_mul_mad`, read through `vivante::knobs_lane_z::dp_mul_mad` by
//! src/shaderc/online/codegen.rs; the lowering is
//! src/shaderc/online/vivante/dp_split.rs `lower_dp_encoded`). The lane-z
//! knob's mode 12 (`dp-mul-mad`, the same lowering) made the residual
//! arithmetic cases the two `mul`/`mad` splits leave on the STM32MP257F-DK
//! pass on both boot levels (board session dk-mode12-session, plan #443,
//! issue #32328): r1-study's H1, a `dp3`/`dp4` multiplies lanes z and w of
//! its sources in the ALU's own lanes z and w whatever lanes it writes. So
//! the ST profile now compiles that way with no knob set and without
//! `test-knobs`, as it does the fragment and the vertex splits
//! (tests/vivante_st_zw_split_default.rs, tests/vivante_st_vs_split_default.rs).
//!
//! Pinned here, with the knob at its default (mode 0):
//!
//! - the rows: the ST row lowers, the i.MX8MP's GC7000UL does not, and the
//!   built part's answer is ACTIVE's; the knob keeps its meaning (12 lowers
//!   on any row; the literal arms 1-3 and the split modes 4, 10, 11 and 13
//!   do not, so 11 against 12 stays an A/B on one image);
//! - a `vivante-st` build, on dEQP-GLES2 shapes of the R1 Fails at 7d917455
//!   (geometric.faceforward.highp_vec3_{fragment,vertex},
//!   constant_expressions dot_vec4_fragment,
//!   matrix.mul.uniform_highp_vec4_mat4_fragment,
//!   matrix.mul.dynamic_highp_vec4_mat4_vertex): no `dp3` or `dp4` is left,
//!   so none multiplies in lanes z or w; no fragment `mul`/`mad` and no
//!   vertex `mul`/`mad` on a temporary writes lane z or w, the lowering's
//!   lines included; and each program is the row's own literal arm (2, the
//!   constant file, no split) with the stage's split and then the lowering
//!   applied in the one spare register: the default changed nothing else;
//! - a non-ST build: the default is the GC7000UL's own compile (the literal
//!   arm 1, f20 immediates) word for word, dot products included.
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
use yakogl::vivante::knobs_lane_z as knob;
use yakogl::vivante::profile::{self, GC7000UL_IMX8MP, GCNANOULTRA31_VIP2_ST};

fn decoded(words: &[u32]) -> Vec<Instr> {
    words.chunks(4).map(|q| decode::decode_instr(&q.try_into().expect("four dwords")).expect("decodes")).collect()
}

/// How many `dp3`s and `dp4`s a program has.
fn wide_dots(words: &[u32]) -> usize {
    decoded(words).iter().filter(|i| matches!(i.op().name, "dp3" | "dp4") && i.get("DST_USE") != Some(0)).count()
}

/// How many `mul`s and `mad`s of a program write lane z or w of a register
/// the stage's split takes: every register in a fragment program, a
/// temporary in a vertex one (`vs_split::temporary_writes`).
fn zw_writers(words: &[u32], vertex: Option<Outputs>) -> usize {
    let take: Vec<bool> = match vertex {
        None => vec![true; words.len() / 4],
        Some(outputs) => {
            let mut room = vec![0u8; 16 * (words.len() / 4 + 2)];
            let arena = Arena::new(&mut room);
            temporary_writes(&arena, words, words.len() / 4, outputs).expect("decodes").to_vec()
        }
    };
    decoded(words).iter().zip(take).filter(|(i, t)| *t && zw_written(i) != 0).count()
}

/// One compile: the program, its temporary count and its output registers.
type Compiled = (Vec<u32>, u16, Outputs);

/// The ST row's default after allocation, applied to a compile of its own
/// literal arm: the stage's `mul`/`mad` split, then the dp3/dp4 lowering,
/// both in the first register above the allocator's count, counted once.
fn split_and_lower((words, temps, outputs): &Compiled, vertex: bool) -> Compiled {
    let n = words.len() / 4;
    let mut out = words.to_vec();
    out.resize(n * 4 * DP_MUL_MAD_LINES, 0);
    let tmp = u8::try_from(*temps).expect("a register number");
    let mut room = vec![0u8; 16 * (n + 2)];
    let split = {
        let arena = Arena::new(&mut room);
        if vertex {
            split_vs_encoded(&arena, &mut out, n, tmp, *outputs, &mut []).expect("the vertex split")
        } else {
            split_zw_encoded(&arena, &mut out, n, tmp, &mut []).expect("the fragment split")
        }
    };
    let mut room = vec![0u8; 16 * (n + split + 2)];
    let arena = Arena::new(&mut room);
    let lowered = lower_dp_encoded(&arena, &mut out, n + split, tmp, &mut []).expect("the lowering");
    assert!(lowered > 0, "the program has a dp3 or dp4");
    out.truncate((n + split + lowered) * 4);
    (out, temps + 1, *outputs)
}

#[test]
fn the_st_row_lowers_dot_products_and_the_imx8mp_row_does_not() {
    assert!(std::hint::black_box(GCNANOULTRA31_VIP2_ST.dp_mul_mad));
    assert!(!std::hint::black_box(GC7000UL_IMX8MP.dp_mul_mad));
    assert_eq!(profile::ACTIVE.dp_mul_mad, cfg!(feature = "vivante-st"));
    assert_eq!(knob::mode(), knob::LANE_Z_LITERALS_PROFILE, "no knob is set");
    assert_eq!(knob::dp_mul_mad(), profile::ACTIVE.dp_mul_mad, "the default is the row's");
    /* the knob keeps its meaning: 12 lowers; the literal arms and the split
     * modes do not, on either row */
    assert!(knob::dp_mul_mad_for(knob::LANE_Z_DP_MUL_MAD));
    for m in [
        knob::LANE_Z_LITERALS_IMMEDIATE,
        knob::LANE_Z_LITERALS_CONSTANT_FILE,
        knob::LANE_Z_LITERALS_CONSTANT_FILE_INT,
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

/// The same case's _vertex program.
const VS_FACEFORWARD: &str = "attribute highp vec4 a_position;\n\
    attribute highp vec4 a_coords;\n\
    varying mediump vec4 v_color;\n\
    void main (void)\n\
    {\n\
    gl_Position = a_position;\n\
    highp vec3 in0 = a_coords.xyz;\n\
    highp vec3 in1 = a_coords.wzy;\n\
    highp vec3 in2 = a_coords.yxw;\n\
    highp vec3 res = faceforward(in0, in1, in2);\n\
    v_color = vec4(res, 1.0);\n\
    }\n";

/// The shape of dEQP-GLES2 constant_expressions.builtin_functions.geometric
/// dot_vec4_fragment: the constant's operands come in through uniforms here,
/// so the compile has the dot product to make whether or not it folds the
/// case's literal one.
const FS_DOT_VEC4: &str = "#version 100\n\
    precision highp float;\n\
    precision highp int;\n\
    bool isOk (float a, float b, float eps) { return (abs(a-b) <= (eps*abs(b) + eps)); }\n\
    uniform vec4 u_a;\n\
    uniform vec4 u_b;\n\
    uniform float ref_out0;\n\
    float out0;\n\
    void main()\n\
    {\n\
    float cval = dot(u_a, u_b);\n\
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

/// The only test of this file that compiles (the compile cache is
/// single-threaded by contract; the knob is per thread in the host build and
/// part of the cache key, so each compile below is a compile).
#[test]
fn the_default_compile_lowers_dp3_and_dp4_on_the_st_row_only() {
    use yakogl::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

    assert_eq!(knob::mode(), knob::LANE_Z_LITERALS_PROFILE, "the knob starts at the profile's");
    let st = profile::ACTIVE.dp_mul_mad;
    /* the row's own literal arm: the constant file on the ST row, f20
     * immediates on the i.MX8MP's; neither splits nor lowers */
    let own = if profile::ACTIVE.reads_lane_z_literals {
        knob::LANE_Z_LITERALS_IMMEDIATE
    } else {
        knob::LANE_Z_LITERALS_CONSTANT_FILE
    };
    assert!(!knob::dp_mul_mad_for(own) && !knob::fs_zw_split_for(own) && !knob::vs_zw_split_for(own));

    for (name, stage, text) in [
        ("faceforward.highp_vec3_fragment", SHC_STAGE_FRAGMENT, FS_FACEFORWARD),
        ("faceforward.highp_vec3_vertex", SHC_STAGE_VERTEX, VS_FACEFORWARD),
        ("constant_expressions dot_vec4_fragment", SHC_STAGE_FRAGMENT, FS_DOT_VEC4),
        ("matrix.mul vec4*mat4 fragment", SHC_STAGE_FRAGMENT, FS_VEC4_MAT4),
        ("matrix.mul vec4*mat4 vertex", SHC_STAGE_VERTEX, VS_VEC4_MAT4),
    ] {
        let vertex = stage == SHC_STAGE_VERTEX;
        let default = compile(stage, text);
        knob::set_mode(own);
        let plain = compile(stage, text);
        knob::set_mode(knob::LANE_Z_LITERALS_PROFILE);

        assert!(wide_dots(&plain.0) > 0, "{name}: the literal arm {own} keeps a dp3 or dp4");
        assert_eq!(default.2, plain.2, "{name}: the outputs stay where they were");
        if st {
            let (words, temps, outputs) = &default;
            let take = vertex.then_some(*outputs);
            assert_eq!(wide_dots(words), 0, "{name}: no dp3 or dp4 multiplies in lanes z and w on the ST row");
            assert_eq!(zw_writers(words, take), 0, "{name}: no mul or mad the split takes writes lane z or w");
            assert_eq!(default, split_and_lower(&plain, vertex), "{name}: arm {own}'s compile, split and lowered");
            assert!(*temps <= 63, "{name}: {temps} temporaries");
        } else {
            assert_eq!(default, plain, "{name}: the i.MX8MP default is its own compile, word for word");
        }
    }
    assert_eq!(knob::mode(), knob::LANE_Z_LITERALS_PROFILE);
}
