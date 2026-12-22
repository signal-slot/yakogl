// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! dEQP's TextureRenderer fragment shader compiles the same on the
//! STM32MP257F's row as on the i.MX8MP's, but for the ST row's fragment z/w
//! split, and carries no float literal. The DK's texture.* failures
//! therefore cannot come from the literal placement (the tex-filter study of
//! plan #375): the listing is texld, mul by a uniform, add of a uniform (the
//! bare variant: texld alone), no instruction source is an f20 immediate,
//! and the code words are the i.MX8MP's. On the ST row the `mul` writes
//! lanes z and w, which the board session dk-arith-mode3 traced the
//! colour-texture Fails to, so its default compile splits it
//! (`fs_mul_zw_split`, tests/vivante_st_zw_split_default.rs): the words are
//! the i.MX8MP's with the split applied.
//!
//! One build holds one profile, so (c) pins the i.MX8MP's words as constants
//! (taken from the default `gpu-vivante` compile, which this file also runs
//! under that feature set: a drift of either row's compile fails there).
//!
//! gate: test host-test,vivante-st,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]

use core::ffi::c_char;
use yakogl::shaderc::online::vivante::decode;
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT};

const SCALED: &str = "precision mediump float;\n\
    uniform sampler2D u_sampler;\n\
    uniform vec4 u_colorScale;\n\
    uniform vec4 u_colorBias;\n\
    varying vec2 v_texCoord;\n\
    void main() { gl_FragColor = texture2D(u_sampler, v_texCoord) * u_colorScale + u_colorBias; }\n";

const BARE: &str = "precision mediump float;\n\
    uniform sampler2D u_sampler;\n\
    varying vec2 v_texCoord;\n\
    void main() { gl_FragColor = texture2D(u_sampler, v_texCoord); }\n";

/// The i.MX8MP (GC7000UL) profile's code words of each variant. One build
/// holds one profile, so they are pinned as constants; the test's second gate
/// row (`gpu-vivante`) checks the i.MX8MP compile against them and the
/// `vivante-st` row checks the ST compile against the same words.
const SCALED_WORDS: &[u32] = &[
    0x07811018, 0x39001f20, 0x00000000, 0x00000000, 0x07811003, 0x39001804, 0x01c80040, 0x00000002, 0x07811001,
    0x39001804, 0x00000000, 0x20390018,
];
const BARE_WORDS: &[u32] = &[0x07811018, 0x39001f20, 0x00000000, 0x00000000];

struct Listing {
    words: Vec<u32>,
    temps: u16,
    ops: Vec<String>,
    /// Source register groups of every instruction, per source slot.
    groups: Vec<Vec<u8>>,
    immediates: usize,
}

fn compile(fs: &str) -> Listing {
    let (mut sh, mut log) = (ShcShader::ZERO, [0 as c_char; 1024]);
    let text = format!("{fs}\0");
    let f = yakogl::shaderc::online::SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
    let rc = unsafe { f(SHC_STAGE_FRAGMENT, text.as_ptr() as *const c_char, &mut sh, log.as_mut_ptr(), log.len()) };
    let msg: String = log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect();
    assert_eq!(rc, 0, "compile failed: {msg}");
    // SAFETY: the compile filled `usc` with `usc_dw` dwords.
    let words = unsafe { core::slice::from_raw_parts(sh.usc, sh.usc_dw as usize) }.to_vec();
    let (mut ops, mut groups, mut immediates) = (Vec::new(), Vec::new(), 0);
    for q in words.chunks(4) {
        let ins = decode::decode_instr(&q.try_into().expect("four dwords")).expect("decodes");
        ops.push(ins.op().name.to_string());
        let mut g = Vec::new();
        for n in 0..3 {
            let Some(s) = ins.src(n) else { continue };
            g.push(s.group);
            if s.is_immediate() {
                immediates += 1;
            }
        }
        groups.push(g);
    }
    Listing { words, temps: sh.temps, ops, groups, immediates }
}

/// One test, two compiles in a fixed order: the compile cache is
/// single-threaded by contract, so the two variants do not run as two
/// parallel tests.
#[test]
fn the_texture_renderer_shaders_are_the_same_code_on_both_rows_with_no_immediate() {
    use yakogl::shaderc::online::vivante::build::{RGROUP_UNIFORM_0, RGROUP_UNIFORM_1};
    let uniform = |g: u8| g == RGROUP_UNIFORM_0 || g == RGROUP_UNIFORM_1;

    let split = yakogl::vivante::profile::ACTIVE.fs_mul_zw_split;

    /* (a) the listing; on the ST row the mul's z and w are computed apart */
    let scaled = compile(SCALED);
    let add = if split {
        assert_eq!(scaled.ops, ["texld", "mul", "mul", "mov", "add"]);
        assert!(scaled.groups[2].iter().any(|&g| uniform(g)), "mul reads a uniform: {:?}", scaled.groups);
        4
    } else {
        assert_eq!(scaled.ops, ["texld", "mul", "add"]);
        2
    };
    assert!(scaled.groups[1].iter().any(|&g| uniform(g)), "mul reads a uniform: {:?}", scaled.groups);
    assert!(scaled.groups[add].iter().any(|&g| uniform(g)), "add reads a uniform: {:?}", scaled.groups);
    let bare = compile(BARE);
    assert_eq!(bare.ops, ["texld"]);

    /* (b) no f20 (or any) immediate source: nothing for the lane-z fault to misread */
    assert_eq!(scaled.immediates, 0, "{:?}", scaled.groups);
    assert_eq!(bare.immediates, 0, "{:?}", bare.groups);

    /* (c) the same words on either row, split on the ST row */
    if split {
        use yakogl::shaderc::online::arena::Arena;
        use yakogl::shaderc::online::vivante::zw_split::split_zw_encoded;
        let n = SCALED_WORDS.len() / 4;
        let mut want = SCALED_WORDS.to_vec();
        want.resize(n * 12, 0);
        let mut room = vec![0u8; 16 * (n + 2)];
        let tmp = u8::try_from(scaled.temps - 1).expect("a register number");
        let added = split_zw_encoded(&Arena::new(&mut room), &mut want, n, tmp, &mut []).expect("the split");
        want.truncate((n + added) * 4);
        assert_eq!(scaled.words, want, "{:08x?}", scaled.words);
    } else {
        assert_eq!(scaled.words, SCALED_WORDS, "{:08x?}", scaled.words);
    }
    assert_eq!(bare.words, BARE_WORDS, "{:08x?}", bare.words);
}
