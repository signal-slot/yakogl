// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The lane-z literal knob's integer mode (src/core/gpu/vivante/knobs_lane_z.rs,
//! `LANE_Z_LITERALS_CONSTANT_FILE_INT`, mode 3 of the test knob
//! `gc_debug_set_lane_z_literals`): the STM32MP257F-DK misreads an f20 float
//! immediate in lane z (docs/notes/stm32mp257f-dk-p9.md, "Cause of the
//! DK-only failures"); whether its s20 integer immediates are read right has
//! not been checked on the board. Mode 3 reads the wide-mask integer
//! literals from the constant file, so that one image can A/B them:
//!
//! - an integer or bool operand (`Sel::int_literal_src`, `ConstI32` /
//!   `ConstBool`);
//! - the s20 constants of the `B2i`, `I2b` and `Ineg` lowerings
//!   (`builtins::int_literal_of`).
//!
//! Not moved: the all-ones "true" a `cmp` writes (`builtins::compare`, src2
//! `-1:s20`). The suspected fault reads bits 8-10 set, and those bits of
//! all-ones are set already, so that immediate cannot show it.
//!
//! Off by default: the knob at 0 (and 1, 2) leaves those s20 immediates, so
//! no profile's compile changes (tests/fixtures/, tests/reference/ and
//! src/vivante/internal.rs are unchanged by the mode's existence). The ST
//! row is the one the mode is for; the GC7000UL's set runs the file too, to
//! pin that its default compile keeps the immediates.
//!
//!   cargo test --no-default-features --features host-test,vivante-st,shaderc-online --test vivante_st_int_literals
//!
//! gate: test host-test,vivante-st,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(feature = "gpu-vivante")]

use yakogl::vivante::knobs_lane_z::{
    f20_literals_for, s20_literals_for, LANE_Z_LITERALS_CONSTANT_FILE, LANE_Z_LITERALS_CONSTANT_FILE_INT,
    LANE_Z_LITERALS_IMMEDIATE, LANE_Z_LITERALS_PROFILE,
};

/// Only mode 3 takes the s20 immediates away; it also keeps mode 2's float
/// placement (the constant file), so the A/B against mode 2 differs in the
/// integers alone.
#[test]
fn only_the_int_mode_moves_the_integer_literals() {
    use yakogl::vivante::backend::READS_LANE_Z_LITERALS;
    for m in [LANE_Z_LITERALS_PROFILE, LANE_Z_LITERALS_IMMEDIATE, LANE_Z_LITERALS_CONSTANT_FILE, -1, 5, 7] {
        assert!(s20_literals_for(m), "mode {m} keeps the s20 immediates");
    }
    assert!(!s20_literals_for(LANE_Z_LITERALS_CONSTANT_FILE_INT));
    assert!(!f20_literals_for(LANE_Z_LITERALS_CONSTANT_FILE_INT));
    assert_eq!(f20_literals_for(5), READS_LANE_Z_LITERALS, "an unknown mode is the profile's");
}

/// A fragment shader whose integers reach every site the mode moves: `i + 3`
/// and `i * 5` (integer operands), `-i` (`Ineg`), `bool(j)` (`I2b`) and
/// `int(b)` (`B2i`). Under the default (mode 0) the integer constants are
/// s20 immediates; under mode 3 no source is an s20 or u20 immediate but
/// the compare's all-ones true value, the
/// values are literal constants, and the float literals stay in the
/// constant file as under mode 2. The default compile is mode 2's word for
/// word on the ST row (whose profile puts floats in the constant file), with
/// the row's fragment z/w split applied (`fs_mul_zw_split`, pinned in
/// tests/vivante_st_zw_split_default.rs), and mode 1's on the GC7000UL: the
/// mode's existence changes no default compile. The compile cache keys the mode, so the same text is compiled
/// anew under each. The only test of this file that compiles (the cache is
/// single-threaded by contract; the mode is per thread in the host build),
/// and it never resets the compiler (`forget_compiled`): no other test of
/// the binary compiles this text.
#[cfg(feature = "shaderc-online")]
#[test]
fn the_int_mode_puts_wide_mask_integers_in_the_constant_file() {
    use core::ffi::c_char;
    use yakogl::shaderc::online::vivante::decode;
    use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_VIV_CONST_LITERAL};
    use yakogl::vivante::backend::READS_LANE_Z_LITERALS;
    use yakogl::vivante::knobs_lane_z as knob;

    const FS: &str = "precision mediump float;\n\
        varying vec4 v_color;\n\
        void main() {\n\
        int i = int(v_color.x * 8.0);\n\
        int j = i + 3;\n\
        int k = -j;\n\
        bool b = bool(k);\n\
        int c = int(b) * 5;\n\
        gl_FragColor = v_color * float(c + k);\n\
        }\n";

    /// One compile: the program's words, its immediate sources by type
    /// (f20, s20, u20) and its literal constants.
    struct Out {
        words: Vec<u32>,
        temps: u16,
        f20: Vec<u32>,
        s20: Vec<i32>,
        u20: Vec<u32>,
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
        let (mut f20, mut s20, mut u20) = (Vec::new(), Vec::new(), Vec::new());
        for q in words.chunks(4) {
            let ins = decode::decode_instr(&q.try_into().expect("four dwords")).expect("decodes");
            for n in 0..3 {
                let Some(s) = ins.src(n) else { continue };
                if !s.is_immediate() {
                    continue;
                }
                let p = s.imm_payload_bits().expect("an immediate");
                match (s.amode >> 1) & 3 {
                    0 => f20.push(p << 12),
                    1 => s20.push(((p << 12) as i32) >> 12),
                    2 => u20.push(p),
                    _ => {}
                }
            }
        }
        s20.sort();
        s20.dedup();
        let n = sh.viv.const_count as usize;
        let mut literals = Vec::new();
        if n > 0 {
            // SAFETY: the shader's own count describes both regions.
            let kinds = unsafe { core::slice::from_raw_parts(sh.viv.const_contents, n) };
            let data = unsafe { core::slice::from_raw_parts(sh.viv.const_data, n) };
            literals = (0..n).filter(|&k| kinds[k] == SHC_VIV_CONST_LITERAL).map(|k| data[k]).collect();
        }
        Out { words, temps: sh.temps, f20, s20, u20, literals }
    }

    assert_eq!(knob::mode(), knob::LANE_Z_LITERALS_PROFILE, "the knob starts at the profile's placement");

    /* the default: the integer constants are s20 immediates */
    let profile = compile();
    for v in [0, 1, 3, 5] {
        assert!(profile.s20.contains(&v), "default: {v} is an s20 source; s20 {:?}", profile.s20);
    }

    /* mode 3: no integer immediate but the compares' all-ones, the values
     * in the constant file */
    assert_eq!(knob::set_mode(knob::LANE_Z_LITERALS_CONSTANT_FILE_INT), knob::LANE_Z_LITERALS_PROFILE);
    let int_cf = compile();
    assert_eq!(int_cf.s20, [-1], "mode 3: only the compares' true value is an s20 source");
    assert!(int_cf.u20.is_empty(), "mode 3: u20 {:?}", int_cf.u20);
    assert!(int_cf.f20.is_empty(), "mode 3: f20 sources {:08x?}", int_cf.f20);
    for v in [0u32, 1, 3, 5] {
        assert!(int_cf.literals.contains(&v), "mode 3: {v} is a literal constant; {:08x?}", int_cf.literals);
    }
    assert_ne!(int_cf.words, profile.words);

    /* the default is the profile's own float placement, word for word: the
     * integer immediates stay whichever way the floats go */
    let own = if READS_LANE_Z_LITERALS { knob::LANE_Z_LITERALS_IMMEDIATE } else { knob::LANE_Z_LITERALS_CONSTANT_FILE };
    assert_eq!(knob::set_mode(own), knob::LANE_Z_LITERALS_CONSTANT_FILE_INT);
    let forced = compile();
    if yakogl::vivante::profile::ACTIVE.fs_mul_zw_split {
        /* the ST row's default splits the fragment mul/mad z and w lanes;
         * the literals and immediates are mode 2's */
        use yakogl::shaderc::online::arena::Arena;
        use yakogl::shaderc::online::vivante::zw_split::split_zw_encoded;
        let n = forced.words.len() / 4;
        let mut want = forced.words.clone();
        want.resize(n * 12, 0);
        let mut room = vec![0u8; 16 * (n + 2)];
        let tmp = u8::try_from(forced.temps).expect("a register number");
        let added = split_zw_encoded(&Arena::new(&mut room), &mut want, n, tmp, &mut []).expect("the split");
        want.truncate((n + added) * 4);
        assert_eq!(profile.words, want, "the default is mode {own}'s compile, split");
        assert_eq!(profile.temps, forced.temps + u16::from(added != 0));
    } else {
        assert_eq!(forced.words, profile.words, "mode {own} is the default's compile");
    }
    assert_eq!(forced.literals, profile.literals);
    assert_eq!(forced.s20, profile.s20);

    assert_eq!(knob::set_mode(knob::LANE_Z_LITERALS_PROFILE), own);
    assert_eq!(READS_LANE_Z_LITERALS, !cfg!(feature = "vivante-st"));
}
