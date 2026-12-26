// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The ST row keeps vertex `mul`/`mad` results out of lanes z and w by
//! default (src/core/gpu/vivante/profile.rs `vs_mul_zw_split`, read through
//! `vivante::knobs_lane_z::vs_zw_split` by src/shaderc/online/codegen.rs).
//! The lane-z knob's mode 11 (`vs-zw-split`, the same lowering,
//! src/shaderc/online/vivante/vs_split.rs) removed the vertex-stage Fails
//! the fragment split leaves on the STM32MP257F-DK and broke nothing on the
//! board (session dk-residual-1011, plan #443;
//! docs/notes/stm32mp257f-dk-lane-z.md section 6.9), so the ST profile now
//! compiles that way with no knob set and without `test-knobs`, as it does
//! the fragment split (tests/vivante_st_zw_split_default.rs).
//!
//! Pinned here, with the knob at its default (mode 0):
//!
//! - the rows: the ST row splits vertex shaders, the i.MX8MP's GC7000UL does
//!   not, and the built part's answer is ACTIVE's; the knob keeps its
//!   meaning (11 splits on any row; 1-4 and 10 do not);
//! - a `vivante-st` build: no `mul` or `mad` of a set of vertex shaders with
//!   `mul`, `mad` and dot products (dEQP's refract, faceforward and
//!   side-effects kinds, a dynamic loop) writes lane z or w of a temporary,
//!   nor of an output register on a row that splits the outputs too
//!   (`vs_out_zw_split`, the ST row: tests/vivante_st_vs_out_split_default.rs;
//!   on a row that does not, every write of an output register is the one of
//!   the unsplit compile), and each program is the unsplit constant-file compile (the literal arm
//!   2, the ST row's vertex compile before this default) with the vertex
//!   split applied and one temporary more (and the default dot-product
//!   lowering in the same register, tests/vivante_st_r1_default.rs): the
//!   default changed nothing else;
//! - a non-ST build: the default is the GC7000UL's own unsplit compile (the
//!   literal arm 1, f20 immediates), with its temporary z/w writes as before,
//!   word for word.
//!
//!   cargo test --no-default-features --features host-test,vivante-st,shaderc-online --test vivante_st_vs_split_default
//!   cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test vivante_st_vs_split_default
//!
//! gate: test host-test,vivante-st,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]

use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::vivante::dp_split::{lower_dp_encoded, DP_MUL_MAD_LINES};
use yakogl::shaderc::online::vivante::isa::Instr;
use yakogl::shaderc::online::vivante::vs_split::{split_vs_encoded, temporary_writes, Outputs};
use yakogl::shaderc::online::vivante::zw_split::zw_written;
use yakogl::shaderc::online::vivante::{decode, encode};
use yakogl::vivante::knobs_lane_z as knob;
use yakogl::vivante::profile::{self, GC7000UL_IMX8MP, GCNANOULTRA31_VIP2_ST};

fn decoded(words: &[u32]) -> Vec<Instr> {
    words.chunks(4).map(|q| decode::decode_instr(&q.try_into().expect("four dwords")).expect("decodes")).collect()
}

/// Which instructions of a program write a temporary
/// (`vs_split::temporary_writes`).
fn temporaries(words: &[u32], outputs: Outputs) -> Vec<bool> {
    let mut room = vec![0u8; 16 * (words.len() / 4 + 2)];
    let arena = Arena::new(&mut room);
    temporary_writes(&arena, words, words.len() / 4, outputs).expect("decodes").to_vec()
}

/// How many `mul`s and `mad`s of a program write lane z or w of a
/// temporary.
fn temporary_zw_writers(words: &[u32], outputs: Outputs) -> usize {
    let take = temporaries(words, outputs);
    decoded(words).iter().zip(take).filter(|(i, t)| *t && zw_written(i) != 0).count()
}

/// The instructions that write lane z or w of an output's register and are
/// not temporary writes, as their four dwords.
fn output_writes(words: &[u32], outputs: Outputs) -> Vec<[u32; 4]> {
    let take = temporaries(words, outputs);
    decoded(words)
        .into_iter()
        .zip(take)
        .filter(|(i, t)| {
            !*t && i.get("DST_USE") != Some(0) && i.dst().is_some_and(|d| outputs.has(d.reg) && d.write_mask & 0xc != 0)
        })
        .map(|(i, _)| encode::encode_instr(&i))
        .collect()
}

/// One compile: the program, its temporary count and its output registers.
type Compiled = (Vec<u32>, u16, Outputs);

/// The vertex split applied to a compile, `kept` the output registers it
/// leaves as they are: the program with its temporary count as the spare
/// register, and one temporary more.
fn split((words, temps, outputs): &Compiled, kept: Outputs) -> Compiled {
    let n = words.len() / 4;
    let mut out = words.to_vec();
    out.resize(n * 12, 0);
    let mut room = vec![0u8; 16 * (n + 2)];
    let arena = Arena::new(&mut room);
    let tmp = u8::try_from(*temps).expect("a register number");
    let added = split_vs_encoded(&arena, &mut out, n, tmp, kept, &mut []).expect("the split");
    assert!(added > 0, "the program has a temporary mul or mad that writes z or w");
    out.truncate((n + added) * 4);
    (out, temps + 1, *outputs)
}

/// The ST row's default dot-product lowering (mode 12's,
/// `ChipProfile::dp_mul_mad`) applied to `words` with `tmp` as the spare
/// register, when the built row has it; `words` as they are otherwise.
fn row_lowered(words: Vec<u32>, tmp: u8) -> Vec<u32> {
    if !yakogl::vivante::profile::ACTIVE.dp_mul_mad {
        return words;
    }
    let n = words.len() / 4;
    let mut out = words;
    out.resize(n * 4 * DP_MUL_MAD_LINES, 0);
    let mut room = vec![0u8; 16 * (n + 2)];
    let arena = Arena::new(&mut room);
    let added = lower_dp_encoded(&arena, &mut out, n, tmp, &mut []).expect("the lowering");
    out.truncate((n + added) * 4);
    out
}

#[test]
fn the_st_row_splits_vertex_shaders_and_the_imx8mp_row_does_not() {
    assert!(std::hint::black_box(GCNANOULTRA31_VIP2_ST.vs_mul_zw_split));
    assert!(!std::hint::black_box(GC7000UL_IMX8MP.vs_mul_zw_split));
    assert_eq!(profile::ACTIVE.vs_mul_zw_split, cfg!(feature = "vivante-st"));
    assert_eq!(knob::mode(), knob::LANE_Z_LITERALS_PROFILE, "no knob is set");
    assert_eq!(knob::vs_zw_split(), profile::ACTIVE.vs_mul_zw_split, "the default is the row's");
    /* the knob keeps its meaning: 11 splits; the literal arms 1-3 and the
     * fragment-only splits 4 and 10 do not, on either row */
    assert!(knob::vs_zw_split_for(knob::LANE_Z_VS_ZW_SPLIT));
    for m in [1, 2, 3, knob::LANE_Z_FS_ZW_SPLIT, knob::LANE_Z_FS_DP_SPLIT] {
        assert!(!knob::vs_zw_split_for(m), "mode {m}");
    }
    /* the modes that compile as mode 0 split as the row does */
    for m in [-1, 0, 5, 6, 7, 8, 9, 14] {
        assert_eq!(knob::vs_zw_split_for(m), profile::ACTIVE.vs_mul_zw_split, "mode {m}");
    }
}

/// dEQP's shaders.builtin_functions.geometric refract_*_vertex kind.
const VS_REFRACT: &str = "attribute vec4 a_position;\n\
    attribute vec4 a_in0;\n\
    attribute vec4 a_in1;\n\
    uniform float u_eta;\n\
    varying vec4 v_color;\n\
    void main() {\n\
    gl_Position = a_position;\n\
    vec4 r = refract(a_in0, normalize(a_in1), u_eta);\n\
    v_color = r * vec4(0.5) + vec4(0.5);\n\
    }\n";

/// dEQP's faceforward_*_vertex kind.
const VS_FACEFORWARD: &str = "attribute vec4 a_position;\n\
    attribute vec4 a_in0;\n\
    attribute vec4 a_in1;\n\
    attribute vec4 a_in2;\n\
    uniform vec4 u_scale;\n\
    varying vec4 v_color;\n\
    void main() {\n\
    gl_Position = a_position;\n\
    vec4 f = faceforward(a_in0 * u_scale, a_in1, a_in2);\n\
    vec4 g = f * u_scale;\n\
    v_color = g.wzyx + f;\n\
    }\n";

/// dEQP's shaders.operator.sequence.side_effects.*_vertex kind.
const VS_SIDE_EFFECTS: &str = "attribute vec4 a_position;\n\
    attribute vec4 a_in0;\n\
    attribute vec4 a_in1;\n\
    uniform vec4 u_c;\n\
    varying vec4 v_color;\n\
    void main() {\n\
    gl_Position = a_position;\n\
    vec4 a = a_in0;\n\
    vec4 b = a_in1;\n\
    vec4 r = (a *= b, b = a * u_c + b, a * b.wzyx);\n\
    v_color = r * u_c + a;\n\
    }\n";

/// dEQP's shaders.loops dynamic-iteration *_vertex kind, with a float
/// literal.
const VS_DYNAMIC_LOOP: &str = "attribute vec4 a_position;\n\
    attribute vec4 a_in0;\n\
    uniform vec4 u_scale;\n\
    uniform int u_n;\n\
    varying vec4 v_color;\n\
    void main() {\n\
    gl_Position = a_position * u_scale;\n\
    vec4 c = a_in0;\n\
    for (int i = 0; i < 40; i++) { if (i >= u_n) break; c = c * u_scale + a_in0.wzyx * 0.5; }\n\
    v_color = c.wzyx + a_in0;\n\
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
fn the_default_compile_splits_vertex_shaders_on_the_st_row_only() {
    use yakogl::shaderc::SHC_STAGE_VERTEX;

    assert_eq!(knob::mode(), knob::LANE_Z_LITERALS_PROFILE, "the knob starts at the profile's");
    let st = profile::ACTIVE.vs_mul_zw_split;
    /* the row's own literal arm: the constant file on the ST row, f20
     * immediates on the i.MX8MP's; neither splits a vertex shader */
    let own = if profile::ACTIVE.reads_lane_z_literals {
        knob::LANE_Z_LITERALS_IMMEDIATE
    } else {
        knob::LANE_Z_LITERALS_CONSTANT_FILE
    };
    assert!(!knob::vs_zw_split_for(own));

    for (name, text) in [
        ("refract", VS_REFRACT),
        ("faceforward", VS_FACEFORWARD),
        ("side_effects", VS_SIDE_EFFECTS),
        ("dynamic_loop", VS_DYNAMIC_LOOP),
    ] {
        let default = compile(SHC_STAGE_VERTEX, text);
        knob::set_mode(own);
        let unsplit = compile(SHC_STAGE_VERTEX, text);
        knob::set_mode(knob::LANE_Z_LITERALS_PROFILE);

        let (words, temps, outputs) = &default;
        assert_eq!(*outputs, unsplit.2, "{name}: the outputs stay where they were");
        assert!(
            temporary_zw_writers(&unsplit.0, unsplit.2) > 0,
            "{name}: the literal arm {own} keeps a temporary mul or mad writing z or w"
        );
        if st {
            assert_eq!(temporary_zw_writers(words, *outputs), 0, "{name}: no temporary z/w write on the ST row");
            /* the ST row splits the outputs' writes too (`vs_out_zw_split`,
             * tests/vivante_st_vs_out_split_default.rs); a row that does not
             * leaves them as they were */
            let kept = if profile::ACTIVE.vs_out_zw_split {
                assert_eq!(temporary_zw_writers(words, Outputs::default()), 0, "{name}: no z/w write of any register");
                Outputs::default()
            } else {
                assert_eq!(
                    output_writes(words, *outputs),
                    output_writes(&unsplit.0, unsplit.2),
                    "{name}: the outputs' writes are as they were"
                );
                *outputs
            };
            /* and its dot products lowered in the same spare register
             * (`dp_mul_mad`, tests/vivante_st_r1_default.rs) */
            let (split_words, split_temps, split_outputs) = split(&unsplit, kept);
            let tmp = u8::try_from(unsplit.1).expect("a register number");
            let want = (row_lowered(split_words, tmp), split_temps, split_outputs);
            assert_eq!(default, want, "{name}: the ST default is arm {own}'s compile, split");
            assert!(*temps <= 63, "{name}: {temps} temporaries");
        } else {
            assert_eq!(default, unsplit, "{name}: the i.MX8MP default is its own unsplit compile, word for word");
        }
    }
    assert_eq!(knob::mode(), knob::LANE_Z_LITERALS_PROFILE);
}
