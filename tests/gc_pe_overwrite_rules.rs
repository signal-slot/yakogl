// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `src/vivante/pe_overwrite.rs`'s PE colour COMPONENTS and OVERWRITE choices
//! against etnaviv's (Mesa 26.2.1, `src/gallium/drivers/etnaviv/`). The
//! etnaviv driver is not under `third_party/` (only its headers are), so the
//! line numbers below are those of the mesa-26.2.1 release tarball in the
//! farm's dependency cache, the version and sha256 that
//! `third_party/mesa-26.2.1/UPSTREAM` names.
//!
//! What etnaviv does, transcribed below as `mesa_pe_color`:
//!
//! - `etnaviv_blend.c:72-78`: blending is on unless it is ONE/ZERO/ADD for
//!   both RGB and alpha (`pe_color`'s `blend` input is already after that
//!   reduction, so this file does not repeat it);
//! - `etnaviv_blend.c:56-57, 97`: `fo_allowed = !alpha_enable &&
//!   !logicop_enable` (ES has no logic op: always off here);
//! - `etnaviv_blend.c:136, 150-151`: `full_overwrite = fo_allowed &&
//!   util_format_colormask_full(desc, colormask)`, with
//!   `util/format/u_format.h:751-786`: only the channels whose swizzle is
//!   below 4 count, so B8G8R8X8 and B5G6R5 are full at 0x7 and R32_FLOAT at
//!   0x1;
//! - `etnaviv_blend.c:166-173`: COMPONENTS is the colour mask as given, for
//!   RT0 (`PE_COLOR_FORMAT`) and the others (`PE_HALTI5_RT_COLORMASK`);
//! - `etnaviv_state.c:287-293`: the framebuffer's word has every COMPONENTS
//!   bit and OVERWRITE only for a single-sample target; `:316-318` drops
//!   OVERWRITE for v1/v2 TS compression (no TS on this path);
//! - `etnaviv_emit.c:540-544`: the emitted RT0 word is the blend state's bits
//!   ANDed with the framebuffer's, so MSAA clears OVERWRITE and keeps
//!   COMPONENTS.
//!
//! Not covered, because `pe_color` has no input for them: the 128-bit
//! companion target (`etnaviv_blend.c:157-164`, yakogl refuses RGBA32I/UI on
//! the GC), the no-colour-buffer case (`etnaviv_blend.c:193-194`,
//! `etnaviv_state.c:401`: OVERWRITE alone) and TS compression. The register
//! words themselves are tests/gc_tiled_regs_mesa.rs's.
//!
//! Where `pe_overwrite.rs` differs from etnaviv the case is `#[ignore]` with
//! the reason; the module is not changed by this file.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante --test gc_pe_overwrite_rules
//! cargo test --no-default-features --features host-test,gpu-vivante --test gc_pe_overwrite_rules -- --ignored
//! ```
//!
//! The gate runs the file plain, not every-declared: its #[ignore]d cases
//! are the documented differences from etnaviv.
//! gate: test host-test,gpu-vivante

#![cfg(all(feature = "host-test", feature = "gpu-vivante"))]

use yakogl::vivante::pe_overwrite::{pe_color, PeColor, PeTarget};

/* ---- a transcription of etnaviv, independent of pe_overwrite.rs ---- */

/// A pipe format etnaviv renders, with `util_format_colormask`
/// (`u_format.h:751`) and the GL alpha width yakogl's core reports for it.
#[derive(Clone, Copy, Debug)]
struct Fmt {
    name: &'static str,
    /// channels whose swizzle is below 4, R = bit 0 .. A = bit 3
    channels: u32,
    /// `GlesDraw::target_alpha_bits` for the GL format behind it
    alpha_bits: u32,
}

/// With an alpha channel: `channels` 0xf.
const WITH_ALPHA: [Fmt; 4] = [
    Fmt { name: "B8G8R8A8_UNORM", channels: 0xf, alpha_bits: 8 },
    Fmt { name: "B4G4R4A4_UNORM", channels: 0xf, alpha_bits: 4 },
    Fmt { name: "B5G5R5A1_UNORM", channels: 0xf, alpha_bits: 1 },
    Fmt { name: "R16G16B16A16_FLOAT", channels: 0xf, alpha_bits: 16 },
];

/// The window etnaviv scans out: X8R8G8B8 (`etnaviv_format.c:165`).
const XRGB: Fmt = Fmt { name: "B8G8R8X8_UNORM", channels: 0x7, alpha_bits: 0 };

/// Without an alpha channel, as the GL core reports them (alpha_bits 0,
/// `gl/framebuffer.rs` `fb_target_alpha_bits_n`).
const NO_ALPHA: [Fmt; 4] = [
    XRGB,
    Fmt { name: "B5G6R5_UNORM", channels: 0x7, alpha_bits: 0 },
    Fmt { name: "R16_FLOAT", channels: 0x1, alpha_bits: 0 },
    Fmt { name: "R32_FLOAT", channels: 0x1, alpha_bits: 0 },
];

/// etnaviv's RT0 COMPONENTS and OVERWRITE for a draw
/// (`etnaviv_blend.c:97, 150-151, 166-169`, `etnaviv_state.c:287-293`,
/// `etnaviv_emit.c:540-544`).
fn mesa_pe_color(colormask: u32, alpha_enable: bool, logicop: bool, fmt: Fmt, nr_samples: u32) -> PeColor {
    let fo_allowed = !alpha_enable && !logicop;
    let colormask_full = (!colormask & fmt.channels) == 0;
    let full_overwrite = fo_allowed && colormask_full;
    let fb_overwrite = nr_samples <= 1;
    PeColor { components: colormask & 0xf, overwrite: full_overwrite && fb_overwrite }
}

/// Every input of `pe_color` that etnaviv also has: the 16 colour masks,
/// blend off and on, single-sample and 4x.
fn sweep(mut f: impl FnMut(u32, bool, bool)) {
    for mask in 0..16 {
        for blend in [false, true] {
            for msaa in [false, true] {
                f(mask, blend, msaa);
            }
        }
    }
}

fn mesa(mask: u32, blend: bool, fmt: Fmt, msaa: bool) -> PeColor {
    mesa_pe_color(mask, blend, false, fmt, if msaa { 4 } else { 1 })
}

/* ---- named cases, worked out by hand from the cited lines ---- */

#[test]
fn rgba_full_mask_no_blend_overwrites() {
    // blend.c:150 fo_allowed and a full mask; state.c:292 single sample
    let c = pe_color(0xf, false, 8, PeTarget::Fbo, false);
    assert_eq!(c, PeColor { components: 0xf, overwrite: true });
}

#[test]
fn rgba_blend_keeps_components_drops_overwrite() {
    // blend.c:97: blending clears fo_allowed; COMPONENTS stays the mask
    let c = pe_color(0xf, true, 8, PeTarget::Fbo, false);
    assert_eq!(c, PeColor { components: 0xf, overwrite: false });
}

#[test]
fn rgba_partial_mask_does_not_overwrite() {
    // u_format.h:785: alpha is a channel of B8G8R8A8, so 0x7 is not full
    for mask in [0x7, 0xe, 0xd, 0xb, 0x1, 0x8] {
        let c = pe_color(mask, false, 8, PeTarget::Fbo, false);
        assert_eq!(c, PeColor { components: mask, overwrite: false }, "mask {mask:#x}");
    }
}

#[test]
fn rgba_msaa_drops_overwrite() {
    // state.c:292-293: no OVERWRITE in the framebuffer word for nr_samples > 1,
    // emit.c:543 ANDs it away; COMPONENTS__MASK (state.c:288) keeps the mask
    let c = pe_color(0xf, false, 8, PeTarget::Fbo, true);
    assert_eq!(c, PeColor { components: 0xf, overwrite: false });
}

#[test]
fn empty_mask_writes_nothing() {
    // blend.c:168: COMPONENTS(0); 0 is not full for a format with channels
    for target in [PeTarget::Fbo, PeTarget::Window] {
        for bits in [0, 8] {
            let c = pe_color(0, false, bits, target, false);
            assert_eq!(c, PeColor { components: 0, overwrite: false }, "{target:?} alpha_bits {bits}");
        }
    }
}

#[test]
fn window_rgb_mask_is_full_and_overwrites() {
    // u_format.h:761-765: X is not a channel of B8G8R8X8, so 0x7 is full
    for mask in [0x7, 0xf] {
        let c = pe_color(mask, false, 0, PeTarget::Window, false);
        assert!(c.overwrite, "mask {mask:#x}");
        assert_eq!(c.components & XRGB.channels, 0x7, "mask {mask:#x}");
    }
}

#[test]
fn window_blend_or_msaa_does_not_overwrite() {
    assert!(!pe_color(0x7, true, 0, PeTarget::Window, false).overwrite, "blend.c:97");
    assert!(!pe_color(0x7, false, 0, PeTarget::Window, true).overwrite, "state.c:292");
    assert!(!pe_color(0x3, false, 0, PeTarget::Window, false).overwrite, "u_format.h:785");
}

#[test]
fn mask_bits_above_alpha_are_ignored() {
    // the pipe colour mask is 4 bits (PIPE_MASK_RGBA); so is COMPONENTS
    for target in [PeTarget::Fbo, PeTarget::Window] {
        for bits in [0, 8] {
            sweep(|mask, blend, msaa| {
                assert_eq!(
                    pe_color(mask | 0xfff0, blend, bits, target, msaa),
                    pe_color(mask, blend, bits, target, msaa),
                    "{target:?} alpha_bits {bits} mask {mask:#x} blend {blend} msaa {msaa}"
                );
            });
        }
    }
}

/* ---- sweeps against the transcription ---- */

#[test]
fn formats_with_alpha_match_etnaviv() {
    // the window too: an ARGB window reports 8 alpha bits
    for fmt in WITH_ALPHA {
        for target in [PeTarget::Fbo, PeTarget::Window] {
            sweep(|mask, blend, msaa| {
                assert_eq!(
                    pe_color(mask, blend, fmt.alpha_bits, target, msaa),
                    mesa(mask, blend, fmt, msaa),
                    "{} {target:?} mask {mask:#x} blend {blend} msaa {msaa}",
                    fmt.name
                );
            });
        }
    }
}

#[test]
fn window_xrgb_overwrite_matches_etnaviv() {
    sweep(|mask, blend, msaa| {
        assert_eq!(
            pe_color(mask, blend, 0, PeTarget::Window, msaa).overwrite,
            mesa(mask, blend, XRGB, msaa).overwrite,
            "mask {mask:#x} blend {blend} msaa {msaa}"
        );
    });
}

#[test]
fn no_alpha_components_match_etnaviv_on_the_format_channels() {
    // every channel the format really has is written exactly as etnaviv does;
    // only the bits of channels it lacks (X, or G/B of R32F) may differ
    for fmt in NO_ALPHA {
        for target in [PeTarget::Fbo, PeTarget::Window] {
            sweep(|mask, blend, msaa| {
                assert_eq!(
                    pe_color(mask, blend, fmt.alpha_bits, target, msaa).components & fmt.channels,
                    mesa(mask, blend, fmt, msaa).components & fmt.channels,
                    "{} {target:?} mask {mask:#x} blend {blend} msaa {msaa}",
                    fmt.name
                );
            });
        }
    }
}

#[test]
fn no_alpha_fbo_with_rgba8_storage_never_writes_alpha() {
    // yakogl's own rule, where it parts from etnaviv on purpose (the next
    // ignored case): a GL_RGB colour attachment is stored and sampled as
    // RGBA8, so its alpha byte keeps the clear's 1
    sweep(|mask, blend, msaa| {
        let c = pe_color(mask, blend, 0, PeTarget::Fbo, msaa);
        assert_eq!(c, PeColor { components: mask & 0x7, overwrite: false }, "mask {mask:#x}");
    });
}

/* ---- where pe_overwrite.rs differs from etnaviv ---- */

#[test]
#[ignore = "differs from etnaviv by design: the Window arm writes COMPONENTS bit 3 (the X byte) \
            with OVERWRITE (0x7 -> 0xf) and drops it otherwise (0xf + blend -> 0x7), where \
            etnaviv_blend.c:166-169 passes the GL mask through; the display ignores the byte, \
            and backend.rs never passes PeTarget::Window today"]
fn window_xrgb_components_exact() {
    sweep(|mask, blend, msaa| {
        assert_eq!(
            pe_color(mask, blend, 0, PeTarget::Window, msaa).components,
            mesa(mask, blend, XRGB, msaa).components,
            "mask {mask:#x} blend {blend} msaa {msaa}"
        );
    });
}

#[test]
#[ignore = "differs from etnaviv by design (pe_overwrite.rs header): a GL_RGB texture or \
            renderbuffer is stored as RGBA8 and sampled without an alpha swizzle, so the draw \
            must not write the alpha byte; etnaviv stores it as B8G8R8X8 and sets OVERWRITE for \
            a full RGB mask (etnaviv_blend.c:150-151, u_format.h:785)"]
fn no_alpha_fbo_rgba8_storage_overwrite() {
    sweep(|mask, blend, msaa| {
        assert_eq!(
            pe_color(mask, blend, 0, PeTarget::Fbo, msaa).overwrite,
            mesa(mask, blend, XRGB, msaa).overwrite,
            "mask {mask:#x} blend {blend} msaa {msaa}"
        );
    });
}

#[test]
#[ignore = "differs from etnaviv: a target whose storage has no alpha byte (the RGB565 or \
            XRGB8888 default surface, reported as alpha_bits 0 and passed as PeTarget::Fbo by \
            backend.rs) never gets OVERWRITE, where etnaviv sets it once the mask covers the \
            format's channels (etnaviv_blend.c:150-151, u_format.h:785); a missed whole-pixel \
            write, not a wrong pixel"]
fn no_alpha_byte_storage_overwrite() {
    for fmt in NO_ALPHA {
        sweep(|mask, blend, msaa| {
            assert_eq!(
                pe_color(mask, blend, fmt.alpha_bits, PeTarget::Fbo, msaa).overwrite,
                mesa(mask, blend, fmt, msaa).overwrite,
                "{} mask {mask:#x} blend {blend} msaa {msaa}",
                fmt.name
            );
        });
    }
}
