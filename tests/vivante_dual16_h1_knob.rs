// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The lane-z knob's mode 6 (src/core/gpu/vivante/knobs_lane_z.rs,
//! `LANE_Z_PS_MSAA_CONFIG_INIT`, the test knob
//! `gc_debug_set_lane_z_literals(6)`): plan #443's dual16-study, hypothesis
//! H1 (arm A1). Mesa's `etna_reset_gpu_state` (etnaviv_context.c) writes
//! `PS_MSAA_CONFIG` = 0x6706f67f once per context, which writes the sample
//! mask and sample-coverage fields; yakogl's context init writes only
//! 0xffff6fff (alpha to coverage), so those fields keep their power-on
//! value. Under mode 6 the context init writes Mesa's word just before
//! yakogl's. A diagnostic A/B mode; on the DK its gl_test arm read exactly
//! as mode 0's (slice
//! tools/cts/log/2026-12-23-mp2-gltest-820b658f-lanezab).
//!
//! Pinned here:
//!
//! - mode 6 is the only mode that writes the word, on every row, and it
//!   compiles as mode 0;
//! - the word is Mesa's AND of five masks, every write mask clear;
//! - the context init's command words (`backend::emit_context_init`): under
//!   mode 6 exactly one more LOAD_STATE, `PS_MSAA_CONFIG` = 0x6706f67f, right
//!   after `SH_CONFIG` and right before the 0xffff6fff word, every other
//!   word the same; under modes 0-4 and unknown values the words of mode 0,
//!   byte for byte; under mode 5 mode 0's words but for the ST row's
//!   `SH_CONFIG` DUAL16 bit (tests/vivante_dual16_knob.rs), no extra word;
//! - the draw's shader state does not move under mode 6 (the `OTHER_MODES`
//!   of tests/vivante_dual16_knob.rs);
//! - the C setter accepts 6 and returns the previous mode (`test-knobs`).
//!
//!   cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,test-knobs --test vivante_dual16_h1_knob
//!   cargo test --no-default-features --features host-test,vivante-st,shaderc-online --test vivante_dual16_h1_knob
//!
//! gate: test host-test,gpu-vivante,shaderc-online,test-knobs every-declared
//! gate: test host-test,vivante-st,shaderc-online

#![cfg(all(feature = "host-test", feature = "gpu-vivante"))]

use yakogl::vivante::backend::{emit_context_init, PS_MSAA_CONFIG_MESA_INIT};
use yakogl::vivante::cmd::GcCmd;
use yakogl::vivante::knobs_lane_z::{
    dual16_sh_config_for, f20_literals_for, fs_zw_split_for, mode, ps_msaa_config_init, ps_msaa_config_init_for,
    s20_literals_for, set_mode, LANE_Z_DUAL16_SH_CONFIG, LANE_Z_FS_ZW_SPLIT, LANE_Z_LITERALS_CONSTANT_FILE,
    LANE_Z_LITERALS_CONSTANT_FILE_INT, LANE_Z_LITERALS_IMMEDIATE, LANE_Z_LITERALS_PROFILE, LANE_Z_PS_MSAA_CONFIG_INIT,
};
use yakogl::vivante::profile::{self, GCNANOULTRA31_VIP2_ST, PROFILES};
use yakogl::vivante::regs::*;

/// Every mode but 5 and 6 whose context init must be mode 0's, the unknown
/// values included.
const PLAIN_MODES: [i32; 8] = [
    LANE_Z_LITERALS_PROFILE,
    LANE_Z_LITERALS_IMMEDIATE,
    LANE_Z_LITERALS_CONSTANT_FILE,
    LANE_Z_LITERALS_CONSTANT_FILE_INT,
    LANE_Z_FS_ZW_SPLIT,
    7,
    -1,
    i32::MAX,
];

/// yakogl's own context-init `PS_MSAA_CONFIG`: alpha to coverage off.
const YAKOGL_WORD: u32 = 0xffff_6fff;

/// The built row is the ST one (`vivante-st`).
const ST_BUILD: bool = cfg!(feature = "vivante-st");

/// Puts the thread's knob back to what it was, even when a test panics.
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

/// The command words the context init writes under `m`.
fn init_words(m: i32) -> Vec<u32> {
    let _k = Knob::set(m);
    let mut buf = vec![0u32; 1024];
    let mut c = GcCmd { words: buf.as_mut_ptr(), used: 0, cap: buf.len() as u32, overflow: false };
    emit_context_init(&mut c);
    assert!(!c.overflow);
    buf.truncate(c.used as usize);
    buf
}

/// (register, value) pairs in stream order, from the LOAD_STATE commands,
/// with the index of each command's header word.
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
            i += i & 1; /* the pad word of an even count */
        } else {
            i += 1;
        }
    }
    out
}

#[test]
fn mode_6_is_the_only_mode_that_writes_mesas_word() {
    assert_eq!(LANE_Z_PS_MSAA_CONFIG_INIT, 6);
    assert!(ps_msaa_config_init_for(LANE_Z_PS_MSAA_CONFIG_INIT));
    assert!(!ps_msaa_config_init_for(LANE_Z_DUAL16_SH_CONFIG));
    for m in PLAIN_MODES {
        assert!(!ps_msaa_config_init_for(m), "mode {m}");
    }
    /* mode 6 is not mode 5: no dual16 bits on any row */
    for p in PROFILES {
        assert!(!dual16_sh_config_for(p, LANE_Z_PS_MSAA_CONFIG_INIT), "{:?}", p.name);
    }
}

#[test]
fn mode_6_compiles_as_mode_0() {
    let m = LANE_Z_PS_MSAA_CONFIG_INIT;
    assert_eq!(f20_literals_for(m), f20_literals_for(LANE_Z_LITERALS_PROFILE));
    assert_eq!(s20_literals_for(m), s20_literals_for(LANE_Z_LITERALS_PROFILE));
    assert_eq!(fs_zw_split_for(m), fs_zw_split_for(LANE_Z_LITERALS_PROFILE));
}

#[test]
fn the_word_is_mesas_context_init_word() {
    /* etnaviv_context.c, etna_reset_gpu_state */
    assert_eq!(PS_MSAA_CONFIG_MESA_INIT, 0x6fff_ffff & 0xf70f_ffff & 0xfff6_ffff & 0xffff_f6ff & 0xffff_ff7f);
    assert_eq!(PS_MSAA_CONFIG_MESA_INIT, 0x6706_f67f);
    assert_eq!(GC_PS_MSAA_CONFIG, 0x0000_1054);
    assert_eq!(YAKOGL_WORD, !(GC_PS_MSAA_ALPHA_TO_COVERAGE | GC_PS_MSAA_ALPHA_TO_COVERAGE_MASK));
    /* every write mask clear: each field is written */
    for mask in [
        GC_PS_MSAA_SAMPLE_MASK_MASK,
        GC_PS_MSAA_SAMPLE_MASK_ENABLE_MASK,
        GC_PS_MSAA_SAMPLE_COVERAGE_INVERT_MASK,
        GC_PS_MSAA_SAMPLE_COVERAGE_VALUE_MASK,
        GC_PS_MSAA_SAMPLE_COVERAGE_MASK,
    ] {
        assert_eq!(PS_MSAA_CONFIG_MESA_INIT & mask, 0, "mask {mask:#x}");
        assert_ne!(YAKOGL_WORD & mask, 0, "yakogl's word leaves mask {mask:#x} set");
    }
    assert_eq!(PS_MSAA_CONFIG_MESA_INIT & GC_PS_MSAA_SAMPLE_MASK_FIELD, 0xf);
    assert_eq!(PS_MSAA_CONFIG_MESA_INIT & GC_PS_MSAA_SAMPLE_MASK_ENABLE, 0);
    assert_eq!(PS_MSAA_CONFIG_MESA_INIT & GC_PS_MSAA_SAMPLE_COVERAGE_INVERT, 0);
    assert_eq!((PS_MSAA_CONFIG_MESA_INIT & GC_PS_MSAA_SAMPLE_COVERAGE_VALUE_FIELD) >> 20, 16);
    assert_eq!(PS_MSAA_CONFIG_MESA_INIT & GC_PS_MSAA_SAMPLE_COVERAGE, 0);
}

#[test]
fn the_context_init_follows_the_mode() {
    assert_eq!(mode(), LANE_Z_LITERALS_PROFILE);
    assert!(!ps_msaa_config_init());
    assert_eq!(ST_BUILD, *profile::ACTIVE == GCNANOULTRA31_VIP2_ST);

    /* mode 0: one PS_MSAA_CONFIG word, yakogl's, right after SH_CONFIG */
    let base = init_words(LANE_Z_LITERALS_PROFILE);
    let states = load_states(&base);
    let msaa: Vec<_> = states.iter().filter(|s| s.1 == GC_PS_MSAA_CONFIG).collect();
    assert_eq!(msaa.len(), 1);
    assert_eq!(msaa[0].2, YAKOGL_WORD);
    let at = states.iter().position(|s| s.1 == GC_PS_MSAA_CONFIG).unwrap();
    assert_eq!(states[at - 1].1, GC_SH_CONFIG);
    assert_eq!(states[at - 1].2, GC_SH_CONFIG_RTNE_ROUNDING);

    /* modes 0-4 and unknown values: mode 0's words, byte for byte */
    for m in PLAIN_MODES {
        assert_eq!(init_words(m), base, "mode {m}");
    }

    /* mode 5: no extra word; the ST row's SH_CONFIG DUAL16 only */
    let m5 = init_words(LANE_Z_DUAL16_SH_CONFIG);
    assert_eq!(m5.len(), base.len());
    for (k, (&w5, &w0)) in m5.iter().zip(base.iter()).enumerate() {
        if ST_BUILD && w0 == GC_SH_CONFIG_RTNE_ROUNDING && k > 0 && base[k - 1] & 0xffff == GC_SH_CONFIG / 4 {
            assert_eq!(w5, w0 | GC_SH_CONFIG_DUAL16, "word {k}: SH_CONFIG");
        } else {
            assert_eq!(w5, w0, "word {k}");
        }
    }

    /* mode 6: exactly one more LOAD_STATE, Mesa's word, in front of
     * yakogl's; on every row */
    {
        let _k = Knob::set(LANE_Z_PS_MSAA_CONFIG_INIT);
        assert!(ps_msaa_config_init());
    }
    let m6 = init_words(LANE_Z_PS_MSAA_CONFIG_INIT);
    let hdr = msaa[0].0;
    let cmd = 2; /* header and value: one state, no pad word */
    assert_eq!(m6.len(), base.len() + cmd);
    assert_eq!(m6[..hdr], base[..hdr], "the words before are mode 0's");
    assert_eq!(m6[hdr], base[hdr], "the same LOAD_STATE header");
    assert_eq!(m6[hdr + 1], PS_MSAA_CONFIG_MESA_INIT);
    assert_eq!(m6[hdr + cmd..], base[hdr..], "the words after are mode 0's");
    let s6 = load_states(&m6);
    let v6: Vec<u32> = s6.iter().filter(|s| s.1 == GC_PS_MSAA_CONFIG).map(|s| s.2).collect();
    assert_eq!(v6, [PS_MSAA_CONFIG_MESA_INIT, YAKOGL_WORD]);
    let at6 = s6.iter().position(|s| s.1 == GC_PS_MSAA_CONFIG).unwrap();
    assert_eq!(at6, at);
    assert_eq!(s6[at6 - 1].1, GC_SH_CONFIG);
    assert_eq!(s6[at6 - 1].2, GC_SH_CONFIG_RTNE_ROUNDING, "mode 6 sets no dual16 bit");
    assert_eq!(s6.len(), states.len() + 1);
}

/// The C setter takes mode 6 like any other and hands the previous mode
/// back; what the context init does under it is the test above.
#[cfg(feature = "test-knobs")]
#[test]
fn the_c_setter_accepts_mode_6() {
    use yakogl::vivante::knobs_lane_z::gc_debug_set_lane_z_literals;
    assert_eq!(mode(), LANE_Z_LITERALS_PROFILE);
    assert_eq!(gc_debug_set_lane_z_literals(LANE_Z_PS_MSAA_CONFIG_INIT), LANE_Z_LITERALS_PROFILE);
    assert_eq!(mode(), LANE_Z_PS_MSAA_CONFIG_INIT);
    assert!(ps_msaa_config_init());
    assert_eq!(gc_debug_set_lane_z_literals(LANE_Z_LITERALS_PROFILE), LANE_Z_PS_MSAA_CONFIG_INIT);
    assert!(!ps_msaa_config_init());
}
