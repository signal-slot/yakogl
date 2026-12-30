// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The ST row keeps fragment `mul`/`mad` results out of lanes z and w by
//! default (src/core/gpu/vivante/profile.rs `fs_mul_zw_split`, read through
//! `vivante::knobs_lane_z::fs_zw_split` by src/shaderc/online/codegen.rs).
//! On the STM32MP257F-DK a fragment `mul` or `mad` that writes lane z or w
//! gives a per-power-on excess; the lane-z knob's mode 4 (the same lowering,
//! src/shaderc/online/vivante/zw_split.rs) removed the DK's fragment
//! arithmetic, colour-texture and fragment_ops.interaction Fails on the
//! board (session dk-arith-mode3, plan #443;
//! docs/notes/stm32mp257f-dk-lane-z.md section 6.8), so the ST profile
//! compiles that way with no knob set and without `test-knobs`. With the
//! GPU's flop-reset job at the ring init no case needs it any more; it stays
//! because glmark2's terrain gains more from it than refract loses (slices
//! tools/cts/log/2026-12-30-mp2-glmark2-60ad6e9c-lanez-ladder-3 and -4; the
//! note's section 6.14).
//!
//! Pinned here, with the knob at its default (mode 0):
//!
//! - the rows: the ST row splits, the i.MX8MP's GC7000UL does not, and the
//!   built part's answer is ACTIVE's;
//! - a `vivante-st` build: no `mul` or `mad` of a set of fragment shaders (a
//!   vec4 colour multiply, dEQP's TextureRenderer, a shader of the
//!   fragment_ops.interaction.basic_shader kind, one with a loop) writes z
//!   or w, and each program is the unsplit constant-file compile (the
//!   literal arm 2, the ST row's compile before this default) with the split
//!   applied and one temporary more: the default changed nothing else;
//! - a non-ST build: the default is the GC7000UL's own unsplit compile (the
//!   literal arm 1, f20 immediates), with the `mul`s and `mad`s writing z
//!   and w as before, word for word;
//! - the fragment split does not reach a vertex shader: on the i.MX8MP's
//!   row its default compile is the row's own literal arm; the ST row's
//!   vertex shaders have their own split (`vs_mul_zw_split`), pinned in
//!   tests/vivante_st_vs_split_default.rs.
//!
//!   cargo test --no-default-features --features host-test,vivante-st,shaderc-online --test vivante_st_zw_split_default
//!   cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test vivante_st_zw_split_default
//!
//! gate: test host-test,vivante-st,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]

use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::vivante::decode;
use yakogl::shaderc::online::vivante::zw_split::{split_zw_encoded, zw_written};
use yakogl::vivante::knobs_lane_z as knob;
use yakogl::vivante::profile::{self, GC7000UL_IMX8MP, GCNANOULTRA31_VIP2_ST};

/// How many `mul`s and `mad`s of a program write lane z or w.
fn zw_writers(words: &[u32]) -> usize {
    words
        .chunks(4)
        .map(|q| decode::decode_instr(&q.try_into().expect("four dwords")).expect("decodes"))
        .filter(|i| zw_written(i) != 0)
        .count()
}

/// The split applied to a compile: the program with `temps` as the spare
/// register, and one temporary more.
fn split((words, temps): &(Vec<u32>, u16)) -> (Vec<u32>, u16) {
    let n = words.len() / 4;
    let mut out = words.to_vec();
    out.resize(n * 12, 0);
    let mut room = vec![0u8; 16 * (n + 2)];
    let arena = Arena::new(&mut room);
    let tmp = u8::try_from(*temps).expect("a register number");
    let added = split_zw_encoded(&arena, &mut out, n, tmp, &mut []).expect("the split");
    assert!(added > 0, "the program has a mul or mad that writes z or w");
    out.truncate((n + added) * 4);
    (out, temps + 1)
}

#[test]
fn the_st_row_splits_and_the_imx8mp_row_does_not() {
    assert!(std::hint::black_box(GCNANOULTRA31_VIP2_ST.fs_mul_zw_split));
    assert!(!std::hint::black_box(GC7000UL_IMX8MP.fs_mul_zw_split));
    assert_eq!(profile::ACTIVE.fs_mul_zw_split, cfg!(feature = "vivante-st"));
    assert_eq!(knob::mode(), knob::LANE_Z_LITERALS_PROFILE, "no knob is set");
    assert_eq!(knob::fs_zw_split(), profile::ACTIVE.fs_mul_zw_split, "the default is the row's");
    /* the knob keeps its meaning: 4 splits and 1-3 do not, on either row */
    assert!(knob::fs_zw_split_for(knob::LANE_Z_FS_ZW_SPLIT));
    for m in [1, 2, 3] {
        assert!(!knob::fs_zw_split_for(m), "mode {m}");
    }
}

/// A vec4 colour multiply.
const FS_COLOUR: &str = "precision mediump float;\n\
    varying vec4 v_color;\n\
    uniform vec4 u_scale;\n\
    void main() { gl_FragColor = v_color * u_scale; }\n";

/// dEQP's TextureRenderer program for a 2D float texture (glsTextureTestUtil):
/// the colour-texture class.
const FS_TEXTURE: &str = "precision mediump float;\n\
    varying vec2 v_texCoord;\n\
    uniform sampler2D u_sampler;\n\
    uniform vec4 u_colorScale;\n\
    uniform vec4 u_colorBias;\n\
    void main() { gl_FragColor = texture2D(u_sampler, v_texCoord) * u_colorScale + u_colorBias; }\n";

/// Of the fragment_ops.interaction.basic_shader kind.
const FS_INTERACTION: &str = "precision mediump float;\n\
    varying vec4 v_a;\n\
    varying vec4 v_b;\n\
    uniform vec4 u_c;\n\
    uniform float u_d;\n\
    void main() {\n\
    vec4 e = v_a * u_c + v_b;\n\
    float f = e.z * u_d;\n\
    vec3 g = v_b.zwx * e.wzy;\n\
    gl_FragColor = vec4(g * f, e.w * v_a.z * 0.5);\n\
    }\n";

/// A loop and a conditional, with a float literal.
const FS_LOOP: &str = "precision mediump float;\n\
    varying vec4 v_color;\n\
    uniform vec4 u_scale;\n\
    uniform int u_n;\n\
    void main() {\n\
    vec4 c = v_color;\n\
    for (int i = 0; i < 40; i++) { if (i >= u_n) break; c = c * u_scale + v_color.wzyx; }\n\
    if (c.x > 0.5) c *= u_scale.zzww;\n\
    gl_FragColor = c;\n\
    }\n";

/// A vertex shader with a vec4 multiply, a multiply-add and a literal.
const VS: &str = "attribute vec4 a_position;\n\
    attribute vec4 a_color;\n\
    uniform vec4 u_scale;\n\
    uniform vec4 u_bias;\n\
    varying vec4 v_color;\n\
    void main() { gl_Position = a_position * u_scale; v_color = a_color * u_scale * 0.5 + u_bias; }\n";

/// One compile under the knob as it stands: the program and its temporary
/// count.
fn compile(stage: u32, text: &str) -> (Vec<u32>, u16) {
    use core::ffi::c_char;
    let (mut sh, mut log) = (yakogl::shaderc::ShcShader::ZERO, [0 as c_char; 1024]);
    let text = format!("{text}\0");
    let f = yakogl::shaderc::online::SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
    let rc = unsafe { f(stage, text.as_ptr() as *const c_char, &mut sh, log.as_mut_ptr(), log.len()) };
    let msg: String = log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect();
    assert_eq!(rc, 0, "compile failed: {msg}");
    // SAFETY: the compile filled `usc` with `usc_dw` dwords.
    (unsafe { core::slice::from_raw_parts(sh.usc, sh.usc_dw as usize) }.to_vec(), sh.temps)
}

/// The only test of this file that compiles (the compile cache is
/// single-threaded by contract; the knob is per thread in the host build and
/// part of the cache key, so each compile below is a compile).
#[test]
fn the_default_compile_splits_fragment_shaders_on_the_st_row_only() {
    use yakogl::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

    assert_eq!(knob::mode(), knob::LANE_Z_LITERALS_PROFILE, "the knob starts at the profile's");
    let st = profile::ACTIVE.fs_mul_zw_split;
    /* the row's own literal arm: the constant file on the ST row, f20
     * immediates on the i.MX8MP's */
    let own = if profile::ACTIVE.reads_lane_z_literals {
        knob::LANE_Z_LITERALS_IMMEDIATE
    } else {
        knob::LANE_Z_LITERALS_CONSTANT_FILE
    };
    let under = |mode: i32, stage: u32, text: &str| {
        let was = knob::set_mode(mode);
        let out = compile(stage, text);
        knob::set_mode(was);
        out
    };

    for (name, text) in
        [("colour", FS_COLOUR), ("texture", FS_TEXTURE), ("interaction", FS_INTERACTION), ("loop", FS_LOOP)]
    {
        let default = compile(SHC_STAGE_FRAGMENT, text);
        let unsplit = under(own, SHC_STAGE_FRAGMENT, text);
        assert!(zw_writers(&unsplit.0) > 0, "{name}: the literal arm {own} keeps a mul or mad writing z or w");
        if st {
            assert_eq!(zw_writers(&default.0), 0, "{name}: no fragment mul or mad writes z or w on the ST row");
            assert_eq!(default, split(&unsplit), "{name}: the ST default is arm {own}'s compile, split");
        } else {
            assert_eq!(default, unsplit, "{name}: the i.MX8MP default is its own unsplit compile, word for word");
        }
    }

    let vs = compile(SHC_STAGE_VERTEX, VS);
    if !profile::ACTIVE.vs_mul_zw_split {
        assert!(zw_writers(&vs.0) > 0, "the vertex shader has a mul or mad that writes z or w");
        assert_eq!(vs, under(own, SHC_STAGE_VERTEX, VS), "the fragment split leaves a vertex shader alone");
    }
    assert_eq!(knob::mode(), knob::LANE_Z_LITERALS_PROFILE);
}
