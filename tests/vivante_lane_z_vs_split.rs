// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The lane-z knob's mode 11 (src/core/gpu/vivante/knobs_lane_z.rs,
//! `LANE_Z_VS_ZW_SPLIT`, debug name `vs-zw-split`, the test knob
//! `gc_debug_set_lane_z_literals(11)`): mode 4, and no vertex-shader `mul`
//! or `mad` that writes a temporary writes lane z or w
//! (src/shaderc/online/vivante/vs_split.rs). Plan #443's vs-split, for the
//! DK-only vertex-stage Fails residual-study named (refract, side_effects,
//! faceforward, the dynamic-loop `_vertex` cases). The plan named it mode
//! 8; plan #548 had taken 7-9 and fs-dp-split 10. The board session
//! dk-residual-1011 confirmed it on the DK, and the ST row's profile now
//! splits vertex shaders by default (mode 0; pinned in
//! tests/vivante_st_vs_split_default.rs); mode 11 forces it on any row.
//!
//! Pinned here:
//!
//! - mode 11 splits vertex shaders on every row, and so does the ST row's
//!   default; the literal arms 1-3 and the fragment-only modes 4 and 10 do
//!   not on any row; mode 11 has mode 4's literal placement and fragment
//!   split;
//! - under mode 11 no `mul` or `mad` of a set of dEQP-like vertex shaders
//!   (refract, faceforward, a sequence with side effects, a dynamic loop)
//!   writes lane z or w of a register that is not an output; every write of
//!   an output register (the position, a varying) is the instruction mode 4
//!   has; the program is mode 4's with the vertex split applied, one
//!   temporary more, within the hardware's 63;
//! - mode 0 compiles the vertex shaders as the built row's own placement
//!   does, word for word, with their z/w writes on the i.MX8MP's row and
//!   with the vertex split (over the outputs too,
//!   tests/vivante_st_vs_out_split_default.rs, and the default dot-product
//!   lowering, tests/vivante_st_r1_default.rs) applied on the ST row; a fragment shader
//!   compiles under mode 11 as under mode 4;
//! - the rewrite leaves an instruction that writes an output register as it
//!   was and splits the same instruction on a temporary;
//! - the C setter accepts 11 (`test-knobs`).
//!
//!   cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,test-knobs --test vivante_lane_z_vs_split
//!   cargo test --no-default-features --features host-test,vivante-st,shaderc-online --test vivante_lane_z_vs_split
//!
//! gate: test host-test,gpu-vivante,shaderc-online,test-knobs every-declared
//! gate: test host-test,vivante-st,shaderc-online

#![cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]

use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::vivante::build::{Builder, Dst, Src, RGROUP_TEMP};
use yakogl::shaderc::online::vivante::dp_split::{lower_dp_encoded, DP_MUL_MAD_LINES};
use yakogl::shaderc::online::vivante::isa::Instr;
use yakogl::shaderc::online::vivante::vs_split::{split_vs_encoded, temporary_writes, Outputs};
use yakogl::shaderc::online::vivante::zw_split::zw_written;
use yakogl::shaderc::online::vivante::{decode, encode};
use yakogl::vivante::knobs_lane_z as knob;

/// The hardware's temporaries (`vivante::alloc::MAX_TEMPS`).
const MAX_TEMPS: u16 = 63;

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
/// temporary: of a register that is not an output, or of an output's
/// register before the output is written.
fn temporary_zw_writers(words: &[u32], outputs: Outputs) -> usize {
    let take = temporaries(words, outputs);
    decoded(words).iter().zip(take).filter(|(i, t)| *t && zw_written(i) != 0).count()
}

/// How many `mul`s and `mad`s write lane z or w of a register that is not
/// an output at all.
fn non_output_zw_writers(words: &[u32], outputs: Outputs) -> usize {
    decoded(words).iter().filter(|i| zw_written(i) != 0 && i.dst().is_some_and(|d| !outputs.has(d.reg))).count()
}

/// The writes of the outputs' z and w (the instructions that write lane z
/// or w of an output's register and are not temporary writes), as their
/// four dwords.
fn output_writes(words: &[u32], outputs: Outputs) -> Vec<[u32; 4]> {
    let take = temporaries(words, outputs);
    decoded(words)
        .iter()
        .zip(take)
        .filter(|(i, t)| {
            !*t && i.get("DST_USE") != Some(0) && i.dst().is_some_and(|d| outputs.has(d.reg) && d.write_mask & 0xc != 0)
        })
        .map(|(i, _)| encode::encode_instr(i))
        .collect()
}

/// The vertex split applied to `words`: the new program and how many
/// instructions it gained.
fn split(words: &[u32], tmp: u8, outputs: Outputs, back_edges: &mut [usize]) -> (Vec<u32>, usize) {
    let n = words.len() / 4;
    let mut out = words.to_vec();
    out.resize(n * 12, 0);
    let mut room = vec![0u8; 16 * (n + 2)];
    let arena = Arena::new(&mut room);
    let added = split_vs_encoded(&arena, &mut out, n, tmp, outputs, back_edges).expect("the split");
    out.truncate((n + added) * 4);
    (out, added)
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

/// Mode 11 is mode 4 (mode 3's literal placement and the fragment split)
/// and the vertex split; the literal arms and the fragment-only modes never
/// split a vertex shader, and the other modes split as the built row does.
#[test]
fn only_mode_11_splits_vertex_shaders_and_it_is_mode_4_otherwise() {
    assert_eq!(knob::LANE_Z_VS_ZW_SPLIT, 11);
    assert!(knob::vs_zw_split_for(knob::LANE_Z_VS_ZW_SPLIT));
    let row = yakogl::vivante::profile::ACTIVE.vs_mul_zw_split;
    for m in -1..=14 {
        if m == knob::LANE_Z_VS_ZW_SPLIT || m == knob::LANE_Z_DP_MUL_MAD || m == knob::LANE_Z_VS_OUT_SPLIT {
            /* mode 12 is mode 11 with the dot-product lowering
             * (tests/vivante_lane_z_r1_lowering.rs), mode 13 mode 11 with
             * the outputs split too (tests/vivante_lane_z_vs_out_split.rs) */
            assert!(knob::vs_zw_split_for(m), "mode {m}");
            continue;
        }
        if [1, 2, 3, knob::LANE_Z_FS_ZW_SPLIT, knob::LANE_Z_FS_DP_SPLIT].contains(&m) {
            assert!(!knob::vs_zw_split_for(m), "mode {m} leaves vertex shaders as they are");
        } else {
            assert_eq!(knob::vs_zw_split_for(m), row, "mode {m} splits vertex shaders as the built row does");
        }
    }
    let (m4, m11) = (knob::LANE_Z_FS_ZW_SPLIT, knob::LANE_Z_VS_ZW_SPLIT);
    assert_eq!(knob::literal_mode_for(m11), m4, "mode 11 places literals as mode 4 does");
    for m in -1..=10 {
        assert_eq!(knob::literal_mode_for(m), m);
    }
    assert_eq!(knob::fs_zw_split_for(m11), knob::fs_zw_split_for(m4));
    assert!(knob::fs_zw_split_for(m11));
    /* what selection is handed under mode 11 */
    knob::set_mode(m11);
    let (f20, s20, fs, vs) = (knob::f20_literals(), knob::s20_literals(), knob::fs_zw_split(), knob::vs_zw_split());
    knob::set_mode(m4);
    let four = (knob::f20_literals(), knob::s20_literals(), knob::fs_zw_split(), knob::vs_zw_split());
    knob::set_mode(knob::LANE_Z_LITERALS_PROFILE);
    assert_eq!((f20, s20, fs), (four.0, four.1, four.2), "mode 11 is mode 4 for selection and the fragment split");
    assert!(!f20 && !s20 && fs && vs && !four.3);
    /* mode 0 splits vertex shaders on the ST row only */
    assert_eq!(knob::vs_zw_split_for(knob::LANE_Z_LITERALS_PROFILE), row);
}

/// The setter takes 11 and hands it back as the previous mode. Per thread
/// in the host build, so no other test's compile moves.
#[cfg(feature = "test-knobs")]
#[test]
fn the_c_setter_accepts_mode_11() {
    use knob::gc_debug_set_lane_z_literals as set;
    assert_eq!(knob::mode(), knob::LANE_Z_LITERALS_PROFILE);
    assert_eq!(set(knob::LANE_Z_VS_ZW_SPLIT), knob::LANE_Z_LITERALS_PROFILE);
    assert_eq!(knob::mode(), 11);
    assert!(knob::vs_zw_split() && knob::fs_zw_split());
    assert!(!knob::f20_literals() && !knob::s20_literals());
    assert_eq!(set(knob::LANE_Z_FS_ZW_SPLIT), knob::LANE_Z_VS_ZW_SPLIT);
    assert!(!knob::vs_zw_split());
    assert_eq!(set(knob::LANE_Z_LITERALS_PROFILE), knob::LANE_Z_FS_ZW_SPLIT);
    assert_eq!(knob::vs_zw_split(), yakogl::vivante::profile::ACTIVE.vs_mul_zw_split);
}

/// dEQP's shaders.builtin_functions.geometric refract_*_vertex kind: the
/// arithmetic in the vertex stage, the result through a varying.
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

/// dEQP's shaders.operator.sequence.side_effects.*_vertex kind: a sequence
/// whose operands assign.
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

/// dEQP's shaders.loops dynamic-iteration *_vertex kind: a loop whose count
/// is a uniform, so the compiler keeps it a loop. The loop's value is a
/// temporary: an accumulator the allocator put in the varying's own
/// register would be the varying's write, which the mode leaves as it is.
const VS_DYNAMIC_LOOP: &str = "attribute vec4 a_position;\n\
    attribute vec4 a_in0;\n\
    uniform vec4 u_scale;\n\
    uniform int u_n;\n\
    varying vec4 v_color;\n\
    void main() {\n\
    gl_Position = a_position * u_scale;\n\
    vec4 c = a_in0;\n\
    for (int i = 0; i < 40; i++) { if (i >= u_n) break; c = c * u_scale + a_in0.wzyx; }\n\
    v_color = c.wzyx + a_in0;\n\
    }\n";

/// A fragment shader with a vec4 multiply-add.
const FS: &str = "precision mediump float;\n\
    varying vec4 v_color;\n\
    uniform vec4 u_scale;\n\
    void main() { gl_FragColor = v_color * u_scale + v_color.wzyx; }\n";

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
fn under_mode_11_no_vertex_temporary_mul_or_mad_writes_z_or_w() {
    use yakogl::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};
    use yakogl::vivante::backend::READS_LANE_Z_LITERALS;

    assert_eq!(knob::mode(), knob::LANE_Z_LITERALS_PROFILE, "the knob starts at the profile's placement");
    let own = if READS_LANE_Z_LITERALS { knob::LANE_Z_LITERALS_IMMEDIATE } else { knob::LANE_Z_LITERALS_CONSTANT_FILE };

    for (name, text) in [
        ("refract", VS_REFRACT),
        ("faceforward", VS_FACEFORWARD),
        ("side_effects", VS_SIDE_EFFECTS),
        ("dynamic_loop", VS_DYNAMIC_LOOP),
    ] {
        let at = |m: i32| {
            knob::set_mode(m);
            compile(SHC_STAGE_VERTEX, text)
        };
        let zero = at(knob::LANE_Z_LITERALS_PROFILE);
        let placed = at(own);
        let four = at(knob::LANE_Z_FS_ZW_SPLIT);
        let eleven = at(knob::LANE_Z_VS_ZW_SPLIT);
        knob::set_mode(knob::LANE_Z_LITERALS_PROFILE);

        /* mode 0: the built row's own placement, word for word, unsplit
         * on the i.MX8MP's row and split on the ST row (`vs_mul_zw_split`) */
        assert!(temporary_zw_writers(&placed.0, placed.2) > 0, "{name}: mode {own} keeps a temporary z/w write");
        if yakogl::vivante::profile::ACTIVE.vs_mul_zw_split {
            let (words, temps, outs) = &placed;
            let tmp = u8::try_from(*temps).expect("a register number");
            /* over every register, the outputs' too, where the row splits
             * them (`vs_out_zw_split`, tests/vivante_st_vs_out_split_default.rs) */
            let row_outs = if yakogl::vivante::profile::ACTIVE.vs_out_zw_split { Outputs::default() } else { *outs };
            let (want, added) = split(words, tmp, row_outs, &mut []);
            assert!(added > 0, "{name}");
            /* and its dot products lowered (`dp_mul_mad`), in the same
             * spare register */
            let want = row_lowered(want, tmp);
            assert_eq!(zero, (want, temps + 1, *outs), "{name}: mode 0 is mode {own}'s compile, split");
        } else {
            assert_eq!(zero, placed, "{name}: mode 0 is mode {own}'s compile");
            assert!(temporary_zw_writers(&zero.0, zero.2) > 0, "{name}: mode 0 keeps a temporary z/w write");
        }

        /* mode 4 leaves the vertex shader alone: it has the instructions */
        let (words4, temps4, outs4) = &four;
        let (words11, temps11, outs11) = &eleven;
        assert!(temporary_zw_writers(words4, *outs4) > 0, "{name}: mode 4 has a temporary z/w mul or mad");
        assert_eq!(outs4, outs11, "{name}: the outputs stay where they were");

        /* mode 11: none on a temporary; the outputs' writes as they were */
        assert_eq!(temporary_zw_writers(words11, *outs11), 0, "{name}: mode 11 leaves no temporary z/w write");
        assert_eq!(non_output_zw_writers(words11, *outs11), 0, "{name}");
        assert_eq!(output_writes(words4, *outs4), output_writes(words11, *outs11), "{name}: output writes");

        /* mode 11 is mode 4 and the vertex split, one spare register */
        let tmp = u8::try_from(*temps4).expect("a register number");
        let (want, added) = split(words4, tmp, *outs4, &mut []);
        assert!(added > 0, "{name}");
        assert_eq!(words11, &want, "{name}: mode 11 is mode 4 with the vertex split applied");
        assert_eq!(*temps11, temps4 + 1, "{name}: one spare register");
        assert!(*temps11 <= MAX_TEMPS, "{name}: {temps11} temporaries");
        if name == "dynamic_loop" {
            let branches = |w: &[u32]| decoded(w).iter().filter(|i| i.get("TARGET").is_some()).count();
            assert!(branches(words11) > 0, "the loop shader keeps a branch");
            assert_eq!(branches(words11), branches(words4));
        }
    }

    /* a fragment shader compiles under mode 11 as under mode 4 */
    knob::set_mode(knob::LANE_Z_FS_ZW_SPLIT);
    let fs4 = compile(SHC_STAGE_FRAGMENT, FS);
    knob::set_mode(knob::LANE_Z_VS_ZW_SPLIT);
    let fs11 = compile(SHC_STAGE_FRAGMENT, FS);
    knob::set_mode(knob::LANE_Z_LITERALS_PROFILE);
    assert_eq!(fs4, fs11, "a fragment shader compiles the same under modes 4 and 11");
}

/// The rewrite by itself: a `mul` that writes an output register is carried
/// word for word, the same `mul` on a temporary becomes three lines, and a
/// branch target follows.
#[test]
fn an_output_write_is_carried_and_a_temporary_is_split() {
    let t = |r: u16| Src::reg(RGROUP_TEMP, r);
    let mul = |d: u8| Builder::new("mul").dst(Dst::reg(d, 0xf)).src(0, t(1)).src(1, t(2)).build().expect("a mul");
    let branch = |to: u32| Builder::new("branch").set("TARGET", to).build().expect("a branch");
    /* 0: mul r3 (a temporary)   1: mul r4 (an output)   2: branch 1 */
    let program = [mul(3), mul(4), branch(1)];
    let words: Vec<u32> = program.iter().flat_map(encode::encode_instr).collect();
    let outputs = Outputs::of([4, 0]);
    let mut back_edges = [2usize];
    let (out, added) = split(&words, 5, outputs, &mut back_edges);
    assert_eq!(added, 2);
    let got = decoded(&out);
    let names: Vec<&str> = got.iter().map(|i| i.op().name).collect();
    assert_eq!(names, ["mul", "mul", "mov", "mul", "branch"]);
    assert_eq!(got[0].dst(), Some(Dst::reg(5, 0x3)));
    assert_eq!(got[1].dst(), Some(Dst::reg(3, 0x3)));
    assert_eq!(got[2].dst(), Some(Dst::reg(3, 0xc)));
    assert_eq!(out[12..16], words[4..8], "the output's mul is carried as it was");
    assert_eq!(got[4].get("TARGET"), Some(3), "the branch follows the output's mul");
    assert_eq!(back_edges, [4]);

    /* every register an output: nothing moves */
    let (same, none) = split(&words, 5, Outputs::of([3, 4]), &mut []);
    assert_eq!((same, none), (words, 0));
}

/// An output's register that holds a temporary first (dEQP's faceforward:
/// `mul r4` feeds the instruction that writes the varying): the `mul` is a
/// temporary's write when what follows overwrites its z and w before any
/// branch, and the output's write when a branch or a partial overwrite
/// comes first.
#[test]
fn an_output_register_holding_a_temporary_first_is_split_only_when_plainly_dead() {
    let t = |r: u16| Src::reg(RGROUP_TEMP, r);
    let mul = |d: u8| Builder::new("mul").dst(Dst::reg(d, 0xf)).src(0, t(1)).src(1, t(2)).build().expect("a mul");
    let add =
        |d: u8, mask: u8| Builder::new("add").dst(Dst::reg(d, mask)).src(0, t(4)).src(2, t(2)).build().expect("an add");
    let branch = |to: u32| Builder::new("branch").set("TARGET", to).build().expect("a branch");
    let outputs = Outputs::of([4]);
    let words = |p: &[Instr]| -> Vec<u32> { p.iter().flat_map(encode::encode_instr).collect() };

    /* overwritten whole, in two writes: split */
    let p = words(&[mul(4), add(4, 0x3), add(4, 0xc)]);
    assert_eq!(temporaries(&p, outputs), [true, false, false]);
    assert_eq!(split(&p, 5, outputs, &mut []).1, 2);

    /* z and w left: the output's write */
    let p = words(&[mul(4), add(4, 0x7)]);
    assert_eq!(temporaries(&p, outputs), [false, false]);
    assert_eq!(split(&p, 5, outputs, &mut []).1, 0);

    /* a branch before the overwrite: the output's write */
    let p = words(&[mul(4), branch(3), add(4, 0xf)]);
    assert_eq!(temporaries(&p, outputs), [false, false, false]);
    assert_eq!(split(&p, 5, outputs, &mut []).1, 0);
}
