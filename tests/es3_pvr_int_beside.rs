// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The draws of dEQP-GLES3 `fragment_out.random.*` with an integer colour
//! attachment beside an attachment of another layout: the ones the PowerVR
//! back end still refuses, each with its framebuffer and the line it is
//! refused with, and the ones past the pixel's four output registers, which
//! are drawn through tile buffers (plan #325 item mrt-frameload; RC1 and
//! RC14 of docs/es3-cts-failures.md; issue #313).
//!
//! The lists are the cases a host run of `fragment_out.` ended with
//! `glDrawElements: GL_INVALID_OPERATION` for (`GPU=powervr MODULE=gles3
//! tools/cts/host-deqp-run.sh dEQP-GLES3.functional.fragment_out.`, the CTS
//! at 93bca01, HOST-ONLY): fourteen at three draw buffers, and twenty
//! four-attachment ones that `backend::DRAW_TARGETS` 4 lets link (at three
//! they fail at the link: an output location past the draw buffers). The
//! run's fifteenth three-buffer case, random.65 (RGBA16F beside R8), has no
//! integer attachment and is not here. This file pins the answer of each, so
//! a list that changes its reason (or starts to be drawn) is seen:
//!
//! - **The four output registers**: a BXS-4-64 pixel has four 32-bit output
//!   registers and the attachments' dwords do not fit them in draw-buffer
//!   order (`mrt_layout::register_layout` refuses the list with
//!   `OutputRegs`). `mrt_layout::layout` spills the first attachment that
//!   does not fit and every one after it to tile buffers, each list with a
//!   captured end-of-tile program (`eot3_tb`, `eot2_tb1`, `eot3_tb12`).
//!   Lists of one integer layout are drawn that way (tests/pvr_int_spill.rs)
//!   and so are these eleven mixes: the mixed key has the same layout
//!   (`target_key::shc_mixed_layout`), and the draw is accepted under the
//!   variant of that key which spans the layout's registers and stores its
//!   spilled attachments. Without that variant it is refused
//!   (`REFUSE_NOT_A_MIX`), never drawn with another program's packing.
//! - **SRGB8_ALPHA8 in a mix** (`REFUSE_SRGB`): the sRGB class has no slot
//!   code in the mixed key (plan #368 item `pvr-srgb-mix`,
//!   docs/notes/pvr-blend-multi.md section 3).
//! - **A fourth draw buffer in a mix**: the mixed key carries four targets
//!   (`target_key::SHC_MIXED_MAX_TARGETS`, slot 3 at [26:30]; item mrt4-key
//!   of plan #325). The two of the sixteen lists that fit the pixel's four
//!   output registers have their key and are accepted under its variant;
//!   since the budget lift (inv-mrt4-budget step 4, item mrt4-budget-lift)
//!   the fourteen past them have their key too, their last targets spilled
//!   to tile buffers, and are accepted under the variant that stores them
//!   (they were refused by name, `REFUSE_FOUR_REGISTERS`, before).
//!
//! A mix inside the budget is drawn: the last test gives the lists of the
//! same group that are, with the program the key names.
//!
//! HOST-ONLY: the pure acceptance rule (`pvr::backend::int_targets_drawn`,
//! `pvr::target_keys`, `pvr::mrt_layout`); nothing is drawn.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_pvr_int_beside
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
//! gate: test host-test,gpu-powervr,shaderc-online,report-es2

#![cfg(all(feature = "host-test", feature = "gpu-powervr", feature = "shaderc-online"))]

use yakogl::backend::*;
use yakogl::pvr::backend::{int_targets_drawn, surf_out_dwords};
use yakogl::pvr::mrt_layout::{layout, register_layout, EotProgram, LayoutError};
use yakogl::pvr::target_keys::*;
use yakogl::shaderc::ShcShader;
use yakogl::target_key::{shc_blend_key_mixed_targets, shc_mixed_layout, shc_mixed_out_layout};

/* The surfaces the GL core keeps dEQP's renderbuffers as
 * (`renderbuffer_surf_format`, src/gl/framebuffer.rs): GL_R8, GL_RG8,
 * GL_RGB8, GL_RGBA4, GL_RGB5_A1 and GL_RGB565 are RGBA8888 surfaces (the
 * RGBA8 class, one dword of bytes in the pixel's output registers), GL_RG16F
 * an RGBA16F one; every other format here is its own. */
const R8: u8 = GLES_SURF_RGBA8888;
const RG8: u8 = GLES_SURF_RGBA8888;
const RGB8: u8 = GLES_SURF_RGBA8888;
const RGBA4: u8 = GLES_SURF_RGBA8888;
const RGB5_A1: u8 = GLES_SURF_RGBA8888;
const RGB565: u8 = GLES_SURF_RGBA8888;
const RG16F: u8 = GLES_SURF_RGBA16F;
const SRGB: u8 = GLES_SURF_SRGB8_A8;

/// A draw of a triangle into `fmts`, one attachment each, no clear, no
/// blend, every channel written.
fn draw(fmts: &[u8]) -> GlesDraw {
    let mut d = GlesDraw::ZERO;
    d.target_gpu = 0x1000;
    d.target_format = fmts[0];
    d.target_w = 128;
    d.target_h = 64;
    d.num_targets = fmts.len() as u8;
    d.index_count = 3;
    d.color_write = true;
    d.color_mask = 0xf;
    for (i, &f) in fmts.iter().enumerate() {
        d.targets[i] = GlesDrawTarget { gpu: 0x1000 * (i as u64 + 1), w: 128, h: 64, format: f, out_shift: 0 };
    }
    d
}

fn dwords(fmts: &[u8]) -> Vec<u8> {
    fmts.iter().map(|&f| surf_out_dwords(f) as u8).collect()
}

/// What `mrt_layout::layout` (the walk with tile buffers) makes of a list
/// the registers refuse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Spill {
    /// The last attachment in tile buffer 0, emitted by `eot3_tb`.
    Eot3Tb,
    /// Two attachments, the second in tile buffer 0, emitted by `eot2_tb1`.
    Eot2Tb1,
    /// The last two attachments in tile buffers 0 and 1, emitted by
    /// `eot3_tb12`.
    Eot3Tb12,
}

/// `fragment_out.random.<n>`: the attachments and the spill of the list.
const PAST_FOUR_REGISTERS: &[(u32, &[u8], Spill)] = &[
    (9, &[GLES_SURF_R32I, GLES_SURF_R16I, GLES_SURF_RGBA32UI], Spill::Eot3Tb),
    (11, &[GLES_SURF_RG32I, GLES_SURF_RGBA32I], Spill::Eot2Tb1),
    (18, &[GLES_SURF_R32UI, GLES_SURF_RGBA32I], Spill::Eot2Tb1),
    (31, &[GLES_SURF_RG8UI, GLES_SURF_RGBA32UI, GLES_SURF_RG32I], Spill::Eot3Tb12),
    (50, &[GLES_SURF_R16UI, GLES_SURF_RGBA16UI, RG8], Spill::Eot3Tb),
    (53, &[GLES_SURF_RG8I, GLES_SURF_RGBA32UI], Spill::Eot2Tb1),
    (62, &[GLES_SURF_R16I, GLES_SURF_RG8I, GLES_SURF_RGBA32I], Spill::Eot3Tb),
    (85, &[GLES_SURF_RGBA8UI, GLES_SURF_RGBA16UI, GLES_SURF_RG8UI], Spill::Eot3Tb),
    (89, &[GLES_SURF_R32UI, GLES_SURF_RGBA32UI, GLES_SURF_RG16UI], Spill::Eot3Tb12),
    (92, &[GLES_SURF_RGBA16I, GLES_SURF_RGBA32I], Spill::Eot2Tb1),
    (97, &[GLES_SURF_RG8I, GLES_SURF_RG32I, GLES_SURF_RGBA8UI], Spill::Eot3Tb),
];

/// `fragment_out.random.<n>`: an SRGB8_ALPHA8 attachment in the mix.
const SRGB_IN_A_MIX: &[(u32, &[u8])] = &[
    (1, &[GLES_SURF_RGBA8I, SRGB, GLES_SURF_RGB10_A2]),
    (64, &[GLES_SURF_RG8I, SRGB]),
    (69, &[SRGB, GLES_SURF_RG16UI]),
    /* four attachments */
    (17, &[GLES_SURF_R16I, SRGB, GLES_SURF_RG32UI, GLES_SURF_RGBA8UI]),
    (67, &[SRGB, GLES_SURF_RG16UI, GLES_SURF_RGB10_A2UI, GLES_SURF_R16I]),
    (86, &[RGB5_A1, SRGB, GLES_SURF_RG32I, GLES_SURF_R16I]),
    (96, &[GLES_SURF_R8I, RGB565, GLES_SURF_RGB10_A2UI, SRGB]),
];

/// `fragment_out.random.<n>` with four attachments, an integer one among
/// them and no sRGB one, and whether the list fits the four registers.
const FOUR_IN_A_MIX: &[(u32, &[u8], bool)] = &[
    (0, &[GLES_SURF_R32UI, GLES_SURF_RGBA32I, GLES_SURF_RGBA8I, GLES_SURF_RGB10_A2], false),
    (21, &[GLES_SURF_RG8I, GLES_SURF_RG32I, GLES_SURF_RG16I, GLES_SURF_RG16I], false),
    (24, &[RGBA4, GLES_SURF_R8UI, GLES_SURF_RG16I, GLES_SURF_RG16UI], true),
    (29, &[GLES_SURF_R16UI, GLES_SURF_RGBA32UI, GLES_SURF_RG32UI, GLES_SURF_RGBA16UI], false),
    (33, &[RGB8, GLES_SURF_RG16UI, RGB5_A1, GLES_SURF_RGBA16UI], false),
    (41, &[GLES_SURF_RG8UI, GLES_SURF_RGBA8UI, GLES_SURF_RGBA16I, GLES_SURF_R32I], false),
    (55, &[RGBA4, GLES_SURF_RG16I, GLES_SURF_R8I, GLES_SURF_RGBA32I], false),
    (56, &[GLES_SURF_RGBA8UI, GLES_SURF_RG8UI, GLES_SURF_RG8UI, GLES_SURF_RG32I], false),
    (66, &[RGB8, GLES_SURF_RG32UI, GLES_SURF_R16UI, GLES_SURF_RG32I], false),
    (70, &[GLES_SURF_RGBA8UI, GLES_SURF_R16UI, RGB5_A1, GLES_SURF_RGB10_A2], false),
    (71, &[RG16F, GLES_SURF_RGBA16I, RG16F, GLES_SURF_R16F], false),
    (72, &[GLES_SURF_RG16I, GLES_SURF_RGBA16I, GLES_SURF_RG32I, GLES_SURF_R16I], false),
    (82, &[GLES_SURF_R32UI, R8, GLES_SURF_RGB10_A2, GLES_SURF_RGBA16F], false),
    (88, &[RGBA4, GLES_SURF_R8I, GLES_SURF_RGBA16I, GLES_SURF_RG32I], false),
    (90, &[GLES_SURF_R16I, GLES_SURF_RGBA32UI, GLES_SURF_R16I, GLES_SURF_RGBA16I], false),
    (94, &[GLES_SURF_RGBA8888, GLES_SURF_R32I, GLES_SURF_R8I, GLES_SURF_RGBA8888], true),
];

#[test]
fn lists_past_the_four_output_registers_spill_to_tile_buffers() {
    for &(case, fmts, spill) in PAST_FOUR_REGISTERS {
        let d = draw(fmts);
        let dw = dwords(fmts);
        /* the registers alone refuse the list */
        assert!(
            matches!(register_layout(&dw), Err(LayoutError::OutputRegs { .. })),
            "random.{case}: {dw:?} gives {:?}",
            register_layout(&dw)
        );
        /* what the tile buffers make of it */
        let l = layout(&dw).unwrap_or_else(|e| panic!("random.{case}: {dw:?} gives {e:?}"));
        let with_tb = match (l.program, l.tile_buffers) {
            (EotProgram::Eot3Tb, 1) => Spill::Eot3Tb,
            (EotProgram::Eot2Tb1, 1) => Spill::Eot2Tb1,
            (EotProgram::Eot3Tb12, 2) => Spill::Eot3Tb12,
            other => panic!("random.{case}: {dw:?} gives {other:?}"),
        };
        assert_eq!(with_tb, spill, "random.{case}");
        /* the mixed key's layout is the same one, and no register-only
         * layout exists */
        let (keys, n) = draw_target_keys(&d).unwrap_or_else(|e| panic!("random.{case}: {e}"));
        assert_eq!(n, fmts.len(), "random.{case}");
        assert_eq!(shc_mixed_out_layout(&keys[..n]), None, "random.{case}");
        let m = shc_mixed_layout(&keys[..n]).unwrap_or_else(|| panic!("random.{case}: no layout"));
        assert_eq!((m.span, m.spilled), (l.output_regs, l.tile_buffers), "random.{case}");
        /* drawn under the variant of its key that spans those registers
         * and stores those attachments, and under no other program */
        let mut fs = ShcShader::ZERO;
        fs.blend_key = draw_mixed_key(&d).unwrap_or_else(|e| panic!("random.{case}: {e}"));
        fs.num_outputs = m.span;
        fs.num_tile_buffers = m.spilled;
        assert_eq!(int_targets_drawn(&d, Some(&fs)), Ok(()), "random.{case}");
        assert_eq!(int_targets_drawn(&d, None), Err(REFUSE_NOT_A_MIX), "random.{case}");
        let stores_fewer = ShcShader { num_tile_buffers: m.spilled - 1, ..fs };
        assert_eq!(int_targets_drawn(&d, Some(&stores_fewer)), Err(REFUSE_NOT_A_MIX), "random.{case}");
        let spans_more = ShcShader { num_outputs: m.span + 1, ..fs };
        assert_eq!(int_targets_drawn(&d, Some(&spans_more)), Err(REFUSE_NOT_A_MIX), "random.{case}");
        /* the key carries no blend and no colour mask: refused by name */
        assert_eq!(int_targets_drawn(&GlesDraw { blend: true, ..d }, Some(&fs)), Err(REFUSE_MIX_BLEND));
        assert_eq!(int_targets_drawn(&GlesDraw { color_mask: 0b0111, ..d }, Some(&fs)), Err(REFUSE_MIX_MASK));
    }
}

#[test]
fn an_srgb_attachment_in_a_mix_is_keyed_as_rgba8() {
    /* the lists that carry an RGB10_A2 or four targets keep their own
     * answers; every one has a key, the sRGB slot's being RGBA8's */
    for &(case, fmts) in SRGB_IN_A_MIX {
        let d = draw(fmts);
        assert_ne!(draw_mixed_key(&d), Err(REFUSE_SRGB), "random.{case}");
    }
}

#[test]
fn a_fourth_draw_buffer_in_a_mix_is_keyed_within_and_past_the_registers() {
    for &(case, fmts, fits) in FOUR_IN_A_MIX {
        let d = draw(fmts);
        assert_eq!(fmts.len(), 4, "random.{case}");
        /* what the budget says of the list */
        assert_eq!(register_layout(&dwords(fmts)).is_ok(), fits, "random.{case}: {:?}", dwords(fmts));
        if fits {
            /* the four-slot key, and the draw under its variant */
            let key = draw_mixed_key(&d).unwrap_or_else(|e| panic!("random.{case}: {e}"));
            assert_eq!(shc_blend_key_mixed_targets(key).map(|t| t.1), Some(4), "random.{case}");
            assert_eq!(int_targets_drawn(&d, Some(&variant_of(&d))), Ok(()), "random.{case}");
            assert_eq!(int_targets_drawn(&d, None), Err(REFUSE_NOT_A_MIX), "random.{case}");
        } else {
            /* the budget lift: the key, the last targets spilled as
             * `mrt_layout::layout` spills them, and the draw under the
             * variant that stores them (random.70 and 82 too: RGB10_A2's own
             * key takes two dwords, `SHC_TARGET_KEY_RGB10A2`, item
             * rgb10a2-mrt, as its surface) */
            let key = draw_mixed_key(&d).unwrap_or_else(|e| panic!("random.{case}: {e}"));
            assert_eq!(shc_blend_key_mixed_targets(key).map(|t| t.1), Some(4), "random.{case}");
            let l = layout(&dwords(fmts)).unwrap_or_else(|e| panic!("random.{case}: {e:?}"));
            let (keys, n) = draw_target_keys(&d).unwrap_or_else(|e| panic!("random.{case}: {e}"));
            let m = shc_mixed_layout(&keys[..n]).unwrap_or_else(|| panic!("random.{case}: no layout"));
            assert_eq!((m.span, m.spilled), (l.output_regs, l.tile_buffers), "random.{case}");
            assert!(m.spilled > 0, "random.{case}");
            assert_eq!(draw_spilled_slots(&d), m.spilled_slots(4), "random.{case}");
            let fs = ShcShader { blend_key: key, num_outputs: m.span, num_tile_buffers: m.spilled, ..ShcShader::ZERO };
            assert_eq!(int_targets_drawn(&d, Some(&fs)), Ok(()), "random.{case}");
            assert_eq!(int_targets_drawn(&d, None), Err(REFUSE_NOT_A_MIX), "random.{case}");
        }
    }
    /* the two that fit are four one-dword attachments in registers 0-3 */
    let fitting = FOUR_IN_A_MIX.iter().filter(|r| r.2).map(|r| r.0).collect::<Vec<_>>();
    assert_eq!(fitting, [24, 94]);
}

/// A program of the list's mixed key spanning the registers its layout
/// takes: what the GL core hands the draw when the compiler built the
/// variant.
fn variant_of(d: &GlesDraw) -> ShcShader {
    let (keys, n) = draw_target_keys(d).expect("the list has per-target keys");
    let (_, span) = shc_mixed_out_layout(&keys[..n]).expect("the list fits the registers");
    let mut fs = ShcShader::ZERO;
    fs.blend_key = draw_mixed_key(d).expect("the list is a mix");
    fs.num_outputs = span;
    fs
}

#[test]
fn a_mix_inside_the_budget_is_drawn_with_its_variant() {
    /* fragment_out.random 2, 12, 16, 36 and 61, which the same run ends
     * without a GL error: two and three attachments within four registers
     */
    let inside: &[&[u8]] = &[
        &[RGB565, GLES_SURF_RGBA8UI],
        &[GLES_SURF_RG32I, GLES_SURF_R8I, RGB8],
        &[GLES_SURF_RGB10_A2UI, GLES_SURF_R16I, GLES_SURF_RGBA8I],
        &[GLES_SURF_R8UI, GLES_SURF_R16UI, GLES_SURF_R16F],
        &[GLES_SURF_R32I, GLES_SURF_RGBA16F],
    ];
    for fmts in inside {
        let d = draw(fmts);
        assert!(register_layout(&dwords(fmts)).is_ok(), "{fmts:?}");
        let fs = variant_of(&d);
        assert_eq!(int_targets_drawn(&d, Some(&fs)), Ok(()), "{fmts:?}");
        /* without the variant the draw is refused, never drawn with
         * another program's packing */
        assert_eq!(int_targets_drawn(&d, None), Err(REFUSE_NOT_A_MIX), "{fmts:?}");
        let mut other = fs;
        other.num_outputs += 1;
        assert_eq!(int_targets_drawn(&d, Some(&other)), Err(REFUSE_NOT_A_MIX), "{fmts:?}");
    }
}
