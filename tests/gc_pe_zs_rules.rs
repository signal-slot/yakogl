// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `src/vivante/pe_zs.rs` (the depth/stencil half of `PE_DEPTH_CONFIG`) for
//! draws, checked against etnaviv's rules in Mesa 26.2.1.
//!
//! Citations: `third_party/mesa-26.2.1/...` is the vendored tree. The etnaviv
//! driver and the state tracker are not vendored; `etnaviv_zsa.c`,
//! `etnaviv_state.c` and `etnaviv_translate.h` (all under
//! `src/gallium/drivers/etnaviv/`) and `st_atom_depth.c`
//! (`src/mesa/state_tracker/`) cite lines of the tarball that
//! `third_party/mesa-26.2.1/UPSTREAM` names (tag `mesa-26.2.1`, sha256
//! there), as tests/gc_early_z_rules.rs does.
//!
//! Scope: only the values pe_zs owns (`DISABLE_ZS`, `WRITE_ENABLE`, the depth
//! function), composed with the format bits into a whole word. The early-z
//! enable rules are tests/gc_early_z_rules.rs and the register addresses and
//! field encodings belong to the register-header test; neither is repeated.
//! Clears are tests/gc_pe_zs.rs. The backend runs depth late (no early Z),
//! so the model below gives etnaviv's `late_zs` / `late_z_test` with
//! `early_z_allowed` false (etnaviv_state.c:1025-1043).
//!
//! Where pe_zs differs from etnaviv the case is `#[ignore]`d with the reason.
//! Each such case is a missed `DISABLE_ZS` or a redundant depth write; none
//! of them changes a pixel.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante --test gc_pe_zs_rules
//! ```
//!
//! The gate runs the file plain, not every-declared: its #[ignore]d cases
//! are the documented differences from etnaviv.
//! gate: test host-test,gpu-vivante

#![cfg(all(feature = "host-test", feature = "gpu-vivante"))]

use yakogl::vivante::pe_zs::*;
use yakogl::vivante::regs::*;

/* gallium pipe_compare_func, third_party/mesa-26.2.1/src/gallium/include/pipe/p_defines.h:64-73
 * (NEVER 0 .. ALWAYS 7); etnaviv_state.c:1045-1047 maps it 1 to 1 into
 * DEPTH_FUNC ("compare funcs have 1 to 1 mapping"). */
const F_NEVER: u32 = 0;
const F_LESS: u32 = 1;
const F_EQUAL: u32 = 2;
const F_LEQUAL: u32 = 3;
const F_GREATER: u32 = 4;
const F_NOTEQUAL: u32 = 5;
const F_GEQUAL: u32 = 6;
const F_ALWAYS: u32 = 7;

/// Every function but EQUAL (see `equal_has_no_write`).
const FUNCS: [u32; 7] = [F_NEVER, F_LESS, F_LEQUAL, F_GREATER, F_NOTEQUAL, F_GEQUAL, F_ALWAYS];

/// The GL state of one draw on a target with a depth buffer.
#[derive(Clone, Copy, Debug)]
struct Gl {
    depth_test: bool,
    func: u32,
    mask: bool,
    /// GL_STENCIL_TEST on with a function other than ALWAYS (so
    /// `stencil_enabled` in etnaviv when the target has stencil bits).
    stencil: bool,
    /// Z16 target (no stencil bits); otherwise D24S8.
    d16: bool,
}

fn gl(depth_test: bool, func: u32, mask: bool, stencil: bool, d16: bool) -> Gl {
    Gl { depth_test, func, mask, stencil, d16 }
}

/// The format half of the word, etnaviv_state.c:418 and :428-432
/// (`depth_format | DEPTH_MODE_Z | UNK18`, not super-tiled here) with
/// etnaviv_translate.h:224-229 (Z16 -> D16, X8Z24 and S8_UINT_Z24 -> D24S8).
fn fmt(d16: bool) -> u32 {
    (if d16 { GC_PE_DEPTH_FORMAT_D16 } else { GC_PE_DEPTH_FORMAT_D24S8 }) | GC_PE_DEPTH_MODE_Z | GC_PE_DEPTH_UNK18
}

/// etnaviv's `PE_DEPTH_CONFIG` for a draw, depth late. Independent of pe_zs.
fn etnaviv_word(g: Gl) -> u32 {
    /* st_atom_depth.c:86-91: depth_enabled and depth_func from the GL test;
     * the write mask only with the test on and the function not EQUAL. */
    let depth_enabled = g.depth_test;
    let writemask = g.depth_test && g.func != F_EQUAL && g.mask;
    /* st_atom_depth.c:100: stencil only with stencil bits (none on Z16). */
    let stencil_on = g.stencil && !g.d16;
    /* etnaviv_zsa.c:48-49 */
    let z_test_enabled = depth_enabled && g.func != F_ALWAYS;
    let z_write_enabled = writemask;
    /* etnaviv_zsa.c:68-72: an enabled stencil with func != ALWAYS */
    let stencil_enabled = stencil_on;
    /* etnaviv_state.c:1025-1033 (early_zs not possible: late),
     * :1036-1042 (early_z_test not possible: late) */
    let late_zs = z_write_enabled || stencil_enabled;
    let late_z_test = z_test_enabled;
    /* etnaviv_state.c:1045-1051 */
    let zsa = pe_depth_func(if z_test_enabled { g.func } else { F_ALWAYS })
        | if z_write_enabled { GC_PE_DEPTH_WRITE_ENABLE } else { 0 }
        | if !late_zs && !late_z_test { GC_PE_DEPTH_DISABLE_ZS } else { 0 };
    fmt(g.d16) | zsa
}

/// pe_zs's answer for the same draw, composed into the same word.
fn pe_word(g: Gl) -> u32 {
    let o = pe_zs(ZsInput {
        depth_test: g.depth_test,
        depth_write: g.mask,
        stencil_test: g.stencil,
        has_depth_attachment: true,
        has_stencil_attachment: !g.d16,
        ..Default::default()
    });
    let func = match o.depth_func {
        ZsFunc::Always => F_ALWAYS,
        ZsFunc::Gl => g.func,
    };
    fmt(g.d16)
        | pe_depth_func(func)
        | if o.depth_write { GC_PE_DEPTH_WRITE_ENABLE } else { 0 }
        | if o.disable_zs { GC_PE_DEPTH_DISABLE_ZS } else { 0 }
}

/// The states glmark2 shadow, refract and terrain draw with (depth test
/// LESS or LEQUAL, write on or off, D16 or D24S8, stencil off), each with a
/// word worked out by hand: D24S8 0x10 (etnaviv_translate.h:227), D16 0
/// (:225), DEPTH_MODE_Z 0x1 and UNK18 0x40000 (etnaviv_state.c:431-432),
/// DEPTH_FUNC func << 8 and WRITE_ENABLE 0x1000 (etnaviv_state.c:1045-1048),
/// no DISABLE_ZS because the test is on (etnaviv_state.c:1036, :1050-1051).
#[test]
fn glmark2_states_hand_worked() {
    let cases = [
        (gl(true, F_LESS, true, false, false), 0x0004_1111u32),
        (gl(true, F_LEQUAL, true, false, false), 0x0004_1311),
        /* write off: test only (etnaviv_zsa.c:48 test, :49 no write) */
        (gl(true, F_LESS, false, false, false), 0x0004_0111),
        (gl(true, F_LEQUAL, false, false, false), 0x0004_0311),
        (gl(true, F_LESS, true, false, true), 0x0004_1101),
        (gl(true, F_LEQUAL, true, false, true), 0x0004_1301),
        (gl(true, F_LESS, false, false, true), 0x0004_0101),
        (gl(true, F_LEQUAL, false, false, true), 0x0004_0301),
    ];
    for (g, want) in cases {
        assert_eq!(etnaviv_word(g), want, "etnaviv model {g:?}");
        assert_eq!(pe_word(g), want, "pe_zs {g:?}");
    }
}

/// Depth test off: st_atom_depth.c:86-91 leaves depth_enabled and the write
/// mask zero, so DEPTH_FUNC ALWAYS, no WRITE_ENABLE and DISABLE_ZS
/// (etnaviv_state.c:1045-1051), whatever glDepthFunc and glDepthMask say.
#[test]
fn depth_test_off() {
    for d16 in [false, true] {
        for mask in [false, true] {
            for func in FUNCS.iter().copied().chain([F_EQUAL]) {
                let g = gl(false, func, mask, false, d16);
                let want = fmt(d16) | pe_depth_func(F_ALWAYS) | GC_PE_DEPTH_DISABLE_ZS;
                assert_eq!(etnaviv_word(g), want, "{g:?}");
                assert_eq!(pe_word(g), want, "{g:?}");
            }
        }
    }
}

/// Func ALWAYS with write off: etnaviv_zsa.c:48 makes `z_test_enabled`
/// false and nothing is written, so etnaviv sets DISABLE_ZS
/// (etnaviv_state.c:1050-1051): 0x01040711 on D24S8.
#[test]
fn always_write_off_etnaviv_word() {
    assert_eq!(etnaviv_word(gl(true, F_ALWAYS, false, false, false)), 0x0104_0711);
    assert_eq!(etnaviv_word(gl(true, F_ALWAYS, false, false, true)), 0x0104_0701);
}

/// pe_zs counts an enabled ALWAYS test as a test and keeps the ZS stage on:
/// 0x00040711 where etnaviv has 0x01040711. A missed saving, not a wrong
/// picture (ALWAYS passes every fragment).
#[test]
#[ignore = "defect: pe_zs leaves DISABLE_ZS clear for depth test ALWAYS + write off; etnaviv_zsa.c:48 gives z_test_enabled false and etnaviv_state.c:1050-1051 sets DISABLE_ZS"]
fn always_write_off_disables_zs() {
    for d16 in [false, true] {
        let g = gl(true, F_ALWAYS, false, false, d16);
        assert_eq!(pe_word(g), etnaviv_word(g), "{g:?}");
    }
}

/// Func ALWAYS with write on: the write needs the ZS stage
/// (etnaviv_state.c:1025, `late_zs`), the function stays ALWAYS
/// (:1045-1047), DISABLE_ZS clear. pe_zs agrees.
#[test]
fn always_write_on() {
    let g = gl(true, F_ALWAYS, true, false, false);
    assert_eq!(etnaviv_word(g), 0x0004_1711);
    assert_eq!(pe_word(g), 0x0004_1711);
}

/// Stencil on (D24S8) with a function other than ALWAYS: `stencil_enabled`
/// (etnaviv_zsa.c:68-72) needs the ZS stage (etnaviv_state.c:1025), so no
/// DISABLE_ZS even with the depth test off and no write.
#[test]
fn stencil_on() {
    for test in [false, true] {
        for mask in [false, true] {
            for func in [F_LESS, F_LEQUAL, F_ALWAYS] {
                let g = gl(test, func, mask, true, false);
                assert_eq!(pe_word(g), etnaviv_word(g), "{g:?}");
                assert_eq!(pe_word(g) & GC_PE_DEPTH_DISABLE_ZS, 0, "{g:?}");
            }
        }
    }
    /* depth off, stencil on: func ALWAYS, no write, ZS stage on */
    assert_eq!(pe_word(gl(false, F_LESS, false, true, false)), 0x0004_0711);
}

/// Every combination of the inputs pe_zs sees agrees with etnaviv, except
/// the three ignored cases (ALWAYS without write, stencil on a Z16 target,
/// EQUAL with write; FUNCS leaves EQUAL out).
#[test]
fn sweep_equals_etnaviv() {
    let mut n = 0;
    for t in [false, true] {
        for m in [false, true] {
            for s in [false, true] {
                for d in [false, true] {
                    for f in FUNCS {
                        if t && f == F_ALWAYS && !m && !s {
                            continue; /* always_write_off_disables_zs */
                        }
                        if s && d {
                            continue; /* stencil_on_d16_is_off */
                        }
                        let g = gl(t, f, m, s, d);
                        assert_eq!(pe_word(g), etnaviv_word(g), "{g:?}");
                        n += 1;
                    }
                }
            }
        }
    }
    assert_eq!(n, 2 * 2 * 2 * 2 * 7 - 2 * 2 * 7 - 2);
}

/// No zsbuf: etnaviv_state.c:409 fails and :473 gives DEPTH_MODE_NONE; the
/// state tracker enables neither depth nor stencil then (st_atom_depth.c:86
/// `depthBits > 0`, :100 `stencilBits > 0`), so `late_zs` and `late_z_test`
/// are false and DISABLE_ZS is set (etnaviv_state.c:1050-1051), with func
/// ALWAYS and no write (:1045-1048).
#[test]
fn no_zsbuf_disables_zs() {
    for t in [false, true] {
        for m in [false, true] {
            for s in [false, true] {
                let o = pe_zs(ZsInput { depth_test: t, depth_write: m, stencil_test: s, ..Default::default() });
                assert_eq!(o, ZsOutput { disable_zs: true, depth_func: ZsFunc::Always, depth_write: false });
            }
        }
    }
}

/// st_atom_depth.c:90-91: with GL_EQUAL the write mask is not passed on, so
/// etnaviv has no WRITE_ENABLE. pe_zs writes. A redundant write (EQUAL only
/// passes fragments whose depth is already stored), not a wrong picture.
#[test]
#[ignore = "defect: pe_zs sets WRITE_ENABLE for GL_EQUAL with glDepthMask on; st_atom_depth.c:90-91 drops the write mask for EQUAL"]
fn equal_has_no_write() {
    let g = gl(true, F_EQUAL, true, false, false);
    assert_eq!(etnaviv_word(g), 0x0004_0211);
    assert_eq!(pe_word(g), etnaviv_word(g));
}

/// st_atom_depth.c:100 enables stencil only with stencil bits; a Z16 target
/// has none, so with the depth test off etnaviv sets DISABLE_ZS
/// (etnaviv_state.c:1050-1051). pe_zs counts `stencil_test` without a
/// stencil attachment and keeps the ZS stage on. A missed saving.
#[test]
#[ignore = "defect: pe_zs keeps the ZS stage for GL_STENCIL_TEST on a target without stencil; st_atom_depth.c:100 enables stencil only with stencilBits > 0"]
fn stencil_on_d16_is_off() {
    let g = gl(false, F_LESS, false, true, true);
    assert_eq!(etnaviv_word(g), 0x0104_0701);
    assert_eq!(pe_word(g), etnaviv_word(g));
}

/// etnaviv_zsa.c:68-86: stencil on with func ALWAYS and all operations KEEP
/// is not `stencil_enabled`, so with no depth use DISABLE_ZS is set. pe_zs
/// has no stencil function or operation input and keeps the ZS stage on. A
/// missed saving.
#[test]
#[ignore = "defect: pe_zs cannot see the stencil func/ops; stencil ALWAYS with all KEEP is not stencil_enabled (etnaviv_zsa.c:68-86), so etnaviv sets DISABLE_ZS"]
fn stencil_always_keep_is_no_stencil() {
    /* etnaviv: stencil_enabled false, so the word is that of depth off */
    let want = etnaviv_word(gl(false, F_ALWAYS, false, false, false));
    let o = pe_zs(ZsInput {
        stencil_test: true,
        has_depth_attachment: true,
        has_stencil_attachment: true,
        ..Default::default()
    });
    assert_eq!(o.disable_zs, want & GC_PE_DEPTH_DISABLE_ZS != 0);
}
