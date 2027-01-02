// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The back end's limits come from `profile::ACTIVE`: the helpers it routes
//! through return each profile's values, and with ACTIVE = GC7000UL the
//! reported GL limits are today's (the i.MX8MP behaviour does not change).
//! With the `vivante-st` feature ACTIVE is the STM32MP257F's row: the line
//! width range is the measured [1.0, 16.0] (Q11, record
//! 20261125-1540-q11-be8802a9) and the width a draw programs is clamped to it
//! (the stream itself is pinned in src/vivante/backend_tests.rs,
//! `a_wide_line_programs_half_the_active_parts_clamped_width` and
//! `a_line_above_the_range_programs_the_active_parts_clamp`).
//!
//! Features: `cargo test --no-default-features --features
//! host-test,gpu-vivante,shaderc-online --test vivante_st_profile` (the set
//! the gate gives tests/vivante_profile.rs), and `--features
//! host-test,vivante-st,shaderc-online` (tools/check.sh's `vivante-st` row).
//!
//! The lane-z literal knob (`vivante::knobs_lane_z`, the test knob
//! `gc_debug_set_lane_z_literals`): forced to immediates or to the constant
//! file, a fragment shader with 0.5 and 0.25 literals compiles that way on
//! either row, and the knob's default is the row's own placement
//! (`the_lane_z_knob_forces_each_placement`, which needs `shaderc-online`).
//!
//! gate: test host-test,vivante-st,shaderc-online

#![cfg(feature = "gpu-vivante")]

use yakogl::vivante::backend::{
    line_width_range_of, programmed_line_width, LINE_WIDTH_RANGE, NON_POWER_OF_TWO, READS_LANE_Z_LITERALS,
};
use yakogl::vivante::profile::{self, GC7000UL_IMX8MP, GCNANOULTRA31_VIP2_ST, PROFILES};
use yakogl::vivante::{regs, state};

/// The lane-z literal flag: true on the i.MX8MP's row, false on the ST row,
/// and the built part's flag is ACTIVE's (false with `vivante-st`, so the
/// online compile puts every float literal in the constant file;
/// src/shaderc/online/select.rs `lane_z_literal_tests`). The ST value comes
/// from a proposed f20 lane-z misread that the board refuted as the cause of
/// the DK's failures (docs/notes/stm32mp257f-dk-p9.md, "Cause of the DK-only
/// failures"), so it does not record a fault seen on the ST core.
#[test]
fn the_lane_z_literal_flag_is_each_rows_and_actives() {
    assert!(std::hint::black_box(GC7000UL_IMX8MP.reads_lane_z_literals));
    assert!(!std::hint::black_box(GCNANOULTRA31_VIP2_ST.reads_lane_z_literals));
    assert_eq!(READS_LANE_Z_LITERALS, profile::ACTIVE.reads_lane_z_literals);
    assert_eq!(READS_LANE_Z_LITERALS, !cfg!(feature = "vivante-st"));
}

#[test]
fn each_profile_gives_its_own_line_width_range() {
    for p in PROFILES {
        assert_eq!(line_width_range_of(p), p.line_width_range, "{:?}", p.name);
    }
    assert_eq!(line_width_range_of(&GC7000UL_IMX8MP), [1.0, 16.0]);
    /* measured on the DK (Q11), not Mesa's [1, 1] for an emulating core */
    assert_eq!(line_width_range_of(&GCNANOULTRA31_VIP2_ST), [1.0, 16.0]);
}

#[cfg(not(feature = "vivante-st"))]
#[test]
fn with_the_imx8mp_active_the_limits_are_todays() {
    assert_eq!(profile::ACTIVE, &GC7000UL_IMX8MP);
    assert_eq!(LINE_WIDTH_RANGE, [1.0, 16.0]);
    /* the GL width is programmed unclamped, as before the profile carried it */
    for w in [0.25, 1.0, 5.0, 16.0, 40.0] {
        assert_eq!(programmed_line_width(w), w);
    }
    assert!(std::hint::black_box(NON_POWER_OF_TWO));
    assert_eq!(regs::GC_NUM_CONSTANTS, profile::ACTIVE.constants);
    assert_eq!(state::GC_MAX_VARYINGS, profile::ACTIVE.varyings as usize);
    assert_eq!(state::GC_MAX_VERTEX_ELEMENTS, profile::ACTIVE.streams as usize);
    assert_eq!(state::GC_MAX_UNIFORM_DWORDS, profile::ACTIVE.constants as usize * 4);
}

#[cfg(feature = "vivante-st")]
#[test]
fn with_the_st_part_active_the_limits_are_its_row() {
    assert_eq!(profile::ACTIVE, &GCNANOULTRA31_VIP2_ST);
    /* what the GL core reports (src/gl/state.rs GL_ALIASED_LINE_WIDTH_RANGE) */
    assert_eq!(LINE_WIDTH_RANGE, [1.0, 16.0]);
    assert!(std::hint::black_box(NON_POWER_OF_TWO));
    assert_eq!(regs::GC_NUM_CONSTANTS, profile::ACTIVE.constants);
    assert_eq!(state::GC_MAX_VARYINGS, profile::ACTIVE.varyings as usize);
    assert_eq!(state::GC_MAX_VERTEX_ELEMENTS, profile::ACTIVE.streams as usize);
    assert_eq!(state::GC_MAX_UNIFORM_DWORDS, profile::ACTIVE.constants as usize * 4);
    /* the widths the board drew, 1..16, are programmed as given; a width
     * outside the range is clamped to it (the GL core keeps it as set) */
    for w in 1..=16 {
        let w = w as f32;
        assert_eq!(programmed_line_width(w), w, "{w}");
    }
    assert_eq!(programmed_line_width(2.5), 2.5);
    for w in [16.5, 40.0, 1000.0] {
        assert_eq!(programmed_line_width(w), 16.0, "{w}");
    }
    assert_eq!(programmed_line_width(0.25), 1.0);
}

/// The lane-z literal knob through the public compile path
/// (`SHC_ONLINE.compile`, what `glCompileShader` calls): study-alpha's
/// `mul ..., 0.5` and `mad ..., 0.25` in one fragment shader. Forced to
/// immediates, 0.5 and 0.25 are f20 sources and no literal is in the constant
/// file; forced to the constant file, no source is an f20 immediate and both
/// values are literal constants. The default (mode 0) compiles to the forced
/// placement of the built row, word for word: the constant file with
/// `vivante-st` (with the row's fragment z/w split applied,
/// `fs_mul_zw_split`, tests/vivante_st_zw_split_default.rs), immediates on
/// the i.MX8MP. The compile cache keys the mode:
/// the same text compiled again under the other mode is compiled again, not
/// handed back. The only test of this file that compiles (the cache is
/// single-threaded by contract; the mode is per thread in the host build),
/// and it never resets the compiler (`forget_compiled`; tools/source_rules.py):
/// no other test of the binary compiles this text, so its first compile is
/// not a cache hit.
#[cfg(feature = "shaderc-online")]
#[test]
fn the_lane_z_knob_forces_each_placement() {
    use core::ffi::c_char;
    use yakogl::shaderc::online::vivante::decode;
    use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_VIV_CONST_LITERAL};
    use yakogl::vivante::knobs_lane_z::{
        self as knob, LANE_Z_LITERALS_CONSTANT_FILE, LANE_Z_LITERALS_IMMEDIATE, LANE_Z_LITERALS_PROFILE,
    };

    const FS: &str = "precision mediump float;\n\
        varying vec4 v_color;\n\
        varying vec4 v_uv;\n\
        void main() { gl_FragColor = v_color * 0.5 + v_uv * 0.25; }\n";

    /// One compile: the program's words, its f20 source values (sorted) and
    /// its literal constants.
    struct Out {
        words: Vec<u32>,
        temps: u16,
        f20: Vec<f32>,
        literals: Vec<u32>,
    }

    fn compile() -> Out {
        let (mut sh, mut log) = (ShcShader::ZERO, [0 as c_char; 1024]);
        let text = format!("{FS}\0");
        let f = yakogl::shaderc::online::SHC_ONLINE.compile.expect("the online back end compiles");
        // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
        let rc = unsafe { f(SHC_STAGE_FRAGMENT, text.as_ptr() as *const c_char, &mut sh, log.as_mut_ptr(), log.len()) };
        let msg: String = log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect();
        assert_eq!(rc, 0, "compile failed: {msg}");
        // SAFETY: the compile filled `usc` with `usc_dw` dwords.
        let words = unsafe { core::slice::from_raw_parts(sh.usc, sh.usc_dw as usize) }.to_vec();
        let mut f20 = Vec::new();
        for q in words.chunks(4) {
            let ins = decode::decode_instr(&q.try_into().expect("four dwords")).expect("decodes");
            for n in 0..3 {
                let Some(s) = ins.src(n) else { continue };
                /* an immediate whose type field is 0 is an f20 */
                if s.is_immediate() && (s.amode >> 1) & 3 == 0 {
                    f20.push(f32::from_bits(s.imm_payload_bits().expect("an immediate") << 12));
                }
            }
        }
        f20.sort_by(f32::total_cmp);
        f20.dedup();
        let n = sh.viv.const_count as usize;
        let mut literals = Vec::new();
        if n > 0 {
            // SAFETY: the shader's own count describes both regions.
            let kinds = unsafe { core::slice::from_raw_parts(sh.viv.const_contents, n) };
            let data = unsafe { core::slice::from_raw_parts(sh.viv.const_data, n) };
            literals = (0..n).filter(|&k| kinds[k] == SHC_VIV_CONST_LITERAL).map(|k| data[k]).collect();
        }
        Out { words, temps: sh.temps, f20, literals }
    }

    let (half, quarter) = (0.5f32.to_bits(), 0.25f32.to_bits());
    assert_eq!(knob::mode(), LANE_Z_LITERALS_PROFILE, "the knob starts at the profile's placement");

    assert_eq!(knob::set_mode(LANE_Z_LITERALS_IMMEDIATE), LANE_Z_LITERALS_PROFILE);
    let imm = compile();
    assert_eq!(imm.f20, [0.25, 0.5], "forced immediates: 0.5 and 0.25 are f20 sources");
    assert!(!imm.literals.contains(&half) && !imm.literals.contains(&quarter), "{:08x?}", imm.literals);

    /* the same text again, the cache not cleared: compiled for the new mode */
    assert_eq!(knob::set_mode(LANE_Z_LITERALS_CONSTANT_FILE), LANE_Z_LITERALS_IMMEDIATE);
    let cf = compile();
    assert!(cf.f20.is_empty(), "forced constant file: f20 sources {:?}", cf.f20);
    assert!(cf.literals.contains(&half) && cf.literals.contains(&quarter), "{:08x?}", cf.literals);
    assert_ne!(imm.words, cf.words);

    assert_eq!(knob::set_mode(LANE_Z_LITERALS_PROFILE), LANE_Z_LITERALS_CONSTANT_FILE);
    let profile = compile();
    let own = if READS_LANE_Z_LITERALS { &imm } else { &cf };
    if yakogl::vivante::profile::ACTIVE.fs_mul_zw_split {
        /* the ST row's default also splits the fragment mul/mad z/w lanes */
        use yakogl::shaderc::online::arena::Arena;
        use yakogl::shaderc::online::vivante::zw_split::split_zw_encoded;
        let n = own.words.len() / 4;
        let mut want = own.words.clone();
        want.resize(n * 12, 0);
        let mut room = vec![0u8; 16 * (n + 2)];
        let tmp = u8::try_from(own.temps).expect("a register number");
        let added = split_zw_encoded(&Arena::new(&mut room), &mut want, n, tmp, &mut []).expect("the split");
        want.truncate((n + added) * 4);
        assert_eq!(profile.words, want, "the default is the row's own placement, split");
    } else {
        assert_eq!(profile.words, own.words, "the default is the row's own placement");
    }
    assert_eq!(profile.literals, own.literals);
    assert_eq!(READS_LANE_Z_LITERALS, !cfg!(feature = "vivante-st"));
}

/// `GL_RENDERER` names the active row: the ST part's own chip on `vivante-st`,
/// the i.MX8MP's string byte for byte otherwise (state.rs `glGetString`).
#[test]
fn the_renderer_names_the_active_chip() {
    assert_eq!(GC7000UL_IMX8MP.renderer, b"Vivante GC7000UL (YakoGL)\0");
    assert_eq!(GCNANOULTRA31_VIP2_ST.renderer, b"Vivante GCNANOULTRA31_VIP2 (YakoGL)\0");
    let want: &[u8] = if cfg!(feature = "vivante-st") {
        b"Vivante GCNANOULTRA31_VIP2 (YakoGL)\0"
    } else {
        b"Vivante GC7000UL (YakoGL)\0"
    };
    assert_eq!(profile::ACTIVE.renderer, want);
    // SAFETY: glGetString returns a static NUL-terminated string.
    let got = unsafe { core::ffi::CStr::from_ptr(yakogl::gl::state::glGetString(0x1F01) as *const _) };
    assert_eq!(got.to_bytes_with_nul(), want);
}
