// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The lane-z knob's modes 8 and 9 (src/core/gpu/vivante/knobs_lane_z.rs,
//! `LANE_Z_VS_8B8_INIT`, `LANE_Z_USC_CONTROL_INIT`, the test knob
//! `gc_debug_set_lane_z_literals(8 | 9)`): plan #548's knob-modes-89 (issue
//! #29705 candidates 3 and 4, docs/notes/stm32mp257f-dk-lane-z.md section
//! 6.1). ST's galcore context buffer writes `VS_HALTI5_UNK008B8` (0x08B8) =
//! 0x330 on the DK (small batch off) and `GL_USC_CONTROL` (0x3884) =
//! 0x20000 (UNK16 2, L1 cache ratio 0); Mesa and yakogl never do. Diagnostic
//! A/B modes. The GPU keeps both registers and mode 0 writes neither, so a
//! mode 0 arm after mode 8 or 9 is not a clean baseline. The board slice
//! tools/cts/log/2026-12-30-mp2-gltest-b59d5578-splitsoff ran both modes,
//! mode 8 with its former value 0x300. The slice
//! tools/cts/log/2027-01-01-mp2-gltest-b4363be9-vsfs-ab ran 0x330: no effect
//! of mode 8 was seen.
//!
//! Pinned here:
//!
//! - modes 8 and 9 yield their word only on the ST row, no other mode does,
//!   and both compile as mode 0;
//! - the context init (`backend::emit_context_init`) under mode 8 or 9 on
//!   the ST build: exactly one more LOAD_STATE, right after `SH_CONFIG`,
//!   every other word mode 0's; on the GC7000 build the words of mode 0;
//! - other modes (0-7, unknown) write mode 0's words;
//! - the C setter accepts 8 and 9 and returns the previous mode
//!   (`test-knobs`).
//!
//!   cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,test-knobs --test vivante_usc_vs_knob
//!   cargo test --no-default-features --features host-test,vivante-st,shaderc-online --test vivante_usc_vs_knob
//!
//! gate: test host-test,gpu-vivante,shaderc-online,test-knobs every-declared
//! gate: test host-test,vivante-st,shaderc-online

#![cfg(all(feature = "host-test", feature = "gpu-vivante"))]

use yakogl::vivante::backend::emit_context_init;
use yakogl::vivante::cmd::GcCmd;
use yakogl::vivante::knobs_lane_z::{
    f20_literals_for, fs_zw_split_for, mode, s20_literals_for, set_mode, st_init_word, st_init_word_for,
    LANE_Z_FLOP_RESET, LANE_Z_LITERALS_PROFILE, LANE_Z_USC_CONTROL_INIT, LANE_Z_VS_8B8_INIT,
};
use yakogl::vivante::profile::{self, GCNANOULTRA31_VIP2_ST, PROFILES};
use yakogl::vivante::regs::*;

/// The built row is the ST one (`vivante-st`).
const ST_BUILD: bool = cfg!(feature = "vivante-st");

struct Knob(i32);
impl Knob {
    fn set(m: i32) -> Knob {
        Knob(set_mode(m))
    }
}
impl Drop for Knob {
    fn drop(&mut self) {
        set_mode(self.0);
    }
}

fn init_words(m: i32) -> Vec<u32> {
    let _k = Knob::set(m);
    let mut buf = vec![0u32; 1024];
    let mut c = GcCmd { words: buf.as_mut_ptr(), used: 0, cap: buf.len() as u32, overflow: false };
    emit_context_init(&mut c);
    assert!(!c.overflow);
    buf.truncate(c.used as usize);
    buf
}

/// (header index, register, value) from the LOAD_STATE commands.
fn load_states(words: &[u32]) -> Vec<(usize, u32, u32)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        if w & 0xf800_0000 == GC_OP_LOAD_STATE {
            let count = ((w >> 16) & 0x3ff) as usize;
            let base = (w & 0xffff) * 4;
            for k in 0..count {
                out.push((i, base + 4 * k as u32, words[i + 1 + k]));
            }
            i += 1 + count;
            i += i & 1;
        } else {
            i += 1;
        }
    }
    out
}

#[test]
fn only_modes_8_and_9_on_the_st_row_write_a_word() {
    assert_eq!(LANE_Z_VS_8B8_INIT, 8);
    assert_eq!(LANE_Z_USC_CONTROL_INIT, 9);
    assert_eq!(GC_VS_HALTI5_UNK008B8, 0x8b8);
    assert_eq!(GC_GL_USC_CONTROL, 0x3884);
    for p in PROFILES {
        let is_st = p.model == GCNANOULTRA31_VIP2_ST.model
            && p.revision == GCNANOULTRA31_VIP2_ST.revision
            && p.product == GCNANOULTRA31_VIP2_ST.product
            && p.customer == GCNANOULTRA31_VIP2_ST.customer;
        for m in [-1, 0, 1, 2, 3, 4, 5, 6, 7, 10, i32::MAX] {
            assert_eq!(st_init_word_for(p, m), None, "{:?} mode {m}", p.name);
        }
        let w8 = st_init_word_for(p, LANE_Z_VS_8B8_INIT);
        let w9 = st_init_word_for(p, LANE_Z_USC_CONTROL_INIT);
        if is_st {
            assert_eq!(w8, Some((GC_VS_HALTI5_UNK008B8, 0x330)));
            assert_eq!(w9, Some((GC_GL_USC_CONTROL, 0x20000)));
        } else {
            assert_eq!((w8, w9), (None, None), "{:?}", p.name);
        }
    }
}

#[test]
fn modes_8_and_9_compile_as_mode_0() {
    for m in [LANE_Z_VS_8B8_INIT, LANE_Z_USC_CONTROL_INIT] {
        assert_eq!(f20_literals_for(m), f20_literals_for(LANE_Z_LITERALS_PROFILE));
        assert_eq!(s20_literals_for(m), s20_literals_for(LANE_Z_LITERALS_PROFILE));
        assert_eq!(fs_zw_split_for(m), fs_zw_split_for(LANE_Z_LITERALS_PROFILE));
    }
}

#[test]
fn the_context_init_follows_the_mode() {
    assert_eq!(mode(), LANE_Z_LITERALS_PROFILE);
    assert_eq!(st_init_word(), None);
    assert_eq!(ST_BUILD, *profile::ACTIVE == GCNANOULTRA31_VIP2_ST);
    let base = init_words(LANE_Z_LITERALS_PROFILE);
    let states = load_states(&base);
    let sh = states.iter().position(|s| s.1 == GC_SH_CONFIG).unwrap();
    for m in [-1, 1, 2, 3, 4, 100, i32::MAX] {
        assert_eq!(init_words(m), base, "mode {m}");
    }
    /* mode 7 opens the frame with the job; its context init is mode 0's */
    assert_eq!(init_words(LANE_Z_FLOP_RESET), base);

    for (m, reg, val) in
        [(LANE_Z_VS_8B8_INIT, GC_VS_HALTI5_UNK008B8, 0x330), (LANE_Z_USC_CONTROL_INIT, GC_GL_USC_CONTROL, 0x20000)]
    {
        let w = init_words(m);
        if !ST_BUILD {
            assert_eq!(w, base, "mode {m}: the GC7000 build writes mode 0's words");
            continue;
        }
        let hdr = states[sh + 1].0;
        let cmd = 2; /* header and value: one state, no pad word */
        assert_eq!(w.len(), base.len() + cmd, "mode {m}");
        assert_eq!(w[..hdr], base[..hdr], "mode {m}: the words before are mode 0's");
        assert_eq!(w[hdr], GC_OP_LOAD_STATE | (1 << 16) | (reg / 4), "mode {m}: header");
        assert_eq!(w[hdr + 1], val, "mode {m}: value");
        assert_eq!(w[hdr + cmd..], base[hdr..], "mode {m}: the words after are mode 0's");
        let s = load_states(&w);
        assert_eq!(s[sh].1, GC_SH_CONFIG);
        assert_eq!((s[sh + 1].1, s[sh + 1].2), (reg, val), "right after SH_CONFIG");
        assert_eq!(s.len(), states.len() + 1);
    }
}

/// The C setter takes 8 and 9 and hands the previous mode back.
#[cfg(feature = "test-knobs")]
#[test]
fn the_c_setter_accepts_modes_8_and_9() {
    use yakogl::vivante::knobs_lane_z::gc_debug_set_lane_z_literals as set;
    assert_eq!(mode(), LANE_Z_LITERALS_PROFILE);
    assert_eq!(set(LANE_Z_VS_8B8_INIT), LANE_Z_LITERALS_PROFILE);
    assert_eq!(mode(), 8);
    assert_eq!(set(LANE_Z_USC_CONTROL_INIT), 8);
    assert_eq!(mode(), 9);
    assert_eq!(st_init_word().is_some(), ST_BUILD);
    assert_eq!(set(LANE_Z_LITERALS_PROFILE), 9);
    assert_eq!(st_init_word(), None);
}
