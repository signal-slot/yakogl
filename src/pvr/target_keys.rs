// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The per-target key list of a draw's colour targets and the mixed key of
//! it (docs/notes/pvr-int-mixed-targets.md, sections 2.1, 3 and 5). Pure: it
//! reads the draw's formats and gives the key or the refusal line the back
//! end logs.

use crate::backend::GlesDraw;
use crate::target_key::{gles_surf_mixed_target_key, shc_blend_key_mixed, shc_mixed_layout, SHC_MIXED_MAX_TARGETS};

/// A slot with no target (`gpu` 0) before the last present one.
pub const REFUSE_GL_NONE: &str =
    "yakogl/pvr: draw refused: a GL_NONE draw buffer between an integer colour attachment and another (not built)";
/// No longer returned: an SRGB8_ALPHA8 attachment beside an integer one has
/// its own slot (`target_key::SHC_TARGET_KEY_SRGB`, halves the PBE encodes).
/// The name stays for the log match.
pub const REFUSE_SRGB: &str =
    "yakogl/pvr: draw refused: an SRGB8_ALPHA8 colour attachment beside an integer one (not built)";
/// More targets than a mixed key carries (`SHC_MIXED_MAX_TARGETS`, four:
/// one per colour attachment, so no draw of `GLES_MAX_TARGETS` reaches this
/// line; it stays for a wider draw-buffer list).
pub const REFUSE_MIX_TARGETS: &str =
    "yakogl/pvr: draw refused: an integer colour attachment beside another colour attachment, past the draw buffers a mixed key carries";
/// A layout past the pixel's four output registers that the mixed key does
/// not spill (`shc_mixed_layout` gives none). Since the budget lift
/// (inv-mrt4-budget step 4) every spill of two, three or four targets has a
/// captured program (`target_key::spill_has_program`), so no list of
/// per-target keys reaches this line; it stays for a layout a later table
/// loses.
pub const REFUSE_FOUR_REGISTERS: &str =
    "yakogl/pvr: draw refused: integer and other colour attachments past the pixel's four output registers";
/// The list is not a mix (or a format has no per-target key): the line the
/// back end already logs.
pub const REFUSE_NOT_A_MIX: &str =
    "yakogl/pvr: draw refused: an integer colour attachment beside another colour attachment";
/// Several attachments of one integer layout whose packed dwords pass the
/// pixel's four output registers in a layout `mrt_layout::layout` does not
/// give (every list of up to four attachments has one and is drawn: two
/// RGBA32UI spill the second to a tile buffer).
pub const REFUSE_ONE_LAYOUT_PAST_FOUR: &str =
    "yakogl/pvr: draw refused: integer colour attachments of one layout past the pixel's four output registers";
/// Blending in a mix: the mixed key carries no blend.
pub const REFUSE_MIX_BLEND: &str =
    "yakogl/pvr: draw refused: blending with an integer colour attachment beside another (not built)";
/// A colour mask that keeps some channels in a mix: the mixed key carries no
/// colour mask.
pub const REFUSE_MIX_MASK: &str =
    "yakogl/pvr: draw refused: a colour mask that keeps some channels with an integer colour attachment beside another (not built)";
/// A colour clear (glClear or glClearBuffer, alone or fused into a draw) that
/// names an attachment of a four-target mix which the layout spills to a
/// tile buffer ([`draw_spilled_slots`]). The clear programs write output
/// registers, and the end-of-tile program stores a spilled attachment from
/// its tile buffer, which no clear fills: refused by name rather than
/// stored with the pixels the tile buffer held.
pub const REFUSE_SPILLED_CLEAR: &str =
    "yakogl/pvr: clear refused: a colour attachment of four that is spilled to a tile buffer (not built)";

/// The slots (bit `i`: draw buffer `i`) of a four-target mix that its layout
/// spills to tile buffers (`ShcMixedLayout::spilled_slots`, the budget lift);
/// 0 for every other list (fewer targets, not a mix, nothing spilled, or
/// refused).
pub fn draw_spilled_slots(d: &GlesDraw) -> u8 {
    let Ok((keys, n)) = draw_target_keys(d) else { return 0 };
    if n != SHC_MIXED_MAX_TARGETS || shc_blend_key_mixed(&keys[..n]).is_none() {
        return 0;
    }
    shc_mixed_layout(&keys[..n]).map_or(0, |l| l.spilled_slots(n))
}

/// The dense per-target keys of draw buffers 0.. and how many are present.
/// `Err` is the refusal line: a GL_NONE gap, an sRGB target, more than
/// `SHC_MIXED_MAX_TARGETS` targets, or a layout past four registers that the
/// mixed key does not spill (four targets past them).
pub fn draw_target_keys(d: &GlesDraw) -> Result<([u32; SHC_MIXED_MAX_TARGETS], usize), &'static str> {
    let n = (d.num_targets as usize).clamp(1, d.targets.len());
    // Target 0 is the frame's own (`target_*`), as `int_targets_drawn` reads it.
    let slot =
        |i: usize| if i == 0 { (d.target_gpu, d.target_format) } else { (d.targets[i].gpu, d.targets[i].format) };
    let Some(last) = (0..n).rev().find(|&i| slot(i).0 != 0) else {
        return Ok(([0; SHC_MIXED_MAX_TARGETS], 0));
    };
    if (0..last).any(|i| slot(i).0 == 0) {
        return Err(REFUSE_GL_NONE);
    }
    if last + 1 > SHC_MIXED_MAX_TARGETS {
        return Err(REFUSE_MIX_TARGETS);
    }
    let mut keys = [0u32; SHC_MIXED_MAX_TARGETS];
    for (i, k) in keys.iter_mut().enumerate().take(last + 1) {
        let Some(t) = gles_surf_mixed_target_key(slot(i).1) else {
            return Err(REFUSE_NOT_A_MIX);
        };
        *k = t;
    }
    if shc_mixed_layout(&keys[..=last]).is_none() {
        return Err(REFUSE_FOUR_REGISTERS);
    }
    Ok((keys, last + 1))
}

/// The mixed key of the draw's target list; `Err(REFUSE_NOT_A_MIX)` when the
/// list is not a mix (one target, or all the same integer layout).
pub fn draw_mixed_key(d: &GlesDraw) -> Result<u32, &'static str> {
    let (keys, n) = draw_target_keys(d)?;
    shc_blend_key_mixed(&keys[..n]).ok_or(REFUSE_NOT_A_MIX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::*;
    use crate::target_key::*;

    fn draw(fmts: &[u8]) -> GlesDraw {
        let mut d = GlesDraw::ZERO;
        d.target_gpu = 0x1000;
        d.target_format = fmts[0];
        d.num_targets = fmts.len() as u8;
        for (i, &f) in fmts.iter().enumerate() {
            d.targets[i] = GlesDrawTarget { gpu: 0x1000 * (i as u64 + 1), w: 64, h: 64, format: f, out_shift: 0 };
        }
        d
    }

    fn tk(f: u8) -> u32 {
        gles_surf_target_key(f).unwrap()
    }

    #[test]
    fn rgba8_beside_r32ui() {
        let d = draw(&[GLES_SURF_RGBA8888, GLES_SURF_R32UI]);
        let (k, n) = draw_target_keys(&d).unwrap();
        assert_eq!((n, k[0], k[1]), (2, tk(GLES_SURF_RGBA8888), tk(GLES_SURF_R32UI)));
        assert_eq!(draw_mixed_key(&d), Ok(shc_blend_key_mixed(&k[..2]).unwrap()));
    }

    #[test]
    fn two_integer_layouts() {
        let d = draw(&[GLES_SURF_R32UI, GLES_SURF_R32I]);
        assert_eq!(draw_mixed_key(&d), Ok(shc_blend_key_mixed(&[tk(GLES_SURF_R32UI), tk(GLES_SURF_R32I)]).unwrap()));
    }

    #[test]
    fn three_target_mix() {
        let d = draw(&[GLES_SURF_RGBA8888, GLES_SURF_R32I, GLES_SURF_RGBA16F]);
        let (k, n) = draw_target_keys(&d).unwrap();
        assert_eq!((n, k), (3, [tk(GLES_SURF_RGBA8888), tk(GLES_SURF_R32I), tk(GLES_SURF_RGBA16F), 0]));
        assert!(shc_blend_key_is_mixed(draw_mixed_key(&d).unwrap()));
    }

    #[test]
    fn gl_none_gap() {
        let mut d = draw(&[GLES_SURF_RGBA8888, GLES_SURF_R32UI, GLES_SURF_R32UI]);
        d.targets[1].gpu = 0;
        assert_eq!(draw_target_keys(&d), Err(REFUSE_GL_NONE));
        // a trailing empty slot is not a gap
        let mut d = draw(&[GLES_SURF_RGBA8888, GLES_SURF_R32UI, GLES_SURF_R32UI]);
        d.targets[2].gpu = 0;
        assert_eq!(draw_target_keys(&d).unwrap().1, 2);
    }

    #[test]
    fn srgb_beside_an_integer_target_takes_the_srgb_slot() {
        let d = draw(&[GLES_SURF_SRGB8_A8, GLES_SURF_R32UI]);
        let (k, n) = draw_target_keys(&d).unwrap();
        assert_eq!((n, k[0], k[1]), (2, SHC_TARGET_KEY_SRGB, tk(GLES_SURF_R32UI)));
        assert_ne!(draw_mixed_key(&d), draw_mixed_key(&draw(&[GLES_SURF_RGBA8888, GLES_SURF_R32UI])));
        assert!(draw_mixed_key(&d).is_ok());
        /* beside float classes alone the slot is RGBA8's */
        let f = draw(&[GLES_SURF_SRGB8_A8, GLES_SURF_RGBA16F]);
        assert_eq!(draw_mixed_key(&f), draw_mixed_key(&draw(&[GLES_SURF_RGBA8888, GLES_SURF_RGBA16F])));
    }

    #[test]
    fn past_four_registers() {
        /* the second of two spills to a tile buffer (`eot2_tb1`) */
        let d = draw(&[GLES_SURF_RGBA8888, GLES_SURF_RGBA32UI]);
        assert_eq!(draw_target_keys(&d).map(|l| l.1), Ok(2));
        assert!(draw_mixed_key(&d).is_ok());
        /* the last of three spills to a tile buffer (`eot3_tb`): the list
         * has its keys, and a mix of them its mixed key */
        let d = draw(&[GLES_SURF_RGBA16F, GLES_SURF_RGBA16F, GLES_SURF_RGBA16F]);
        assert_eq!(draw_target_keys(&d).map(|l| l.1), Ok(3));
        assert_eq!(draw_mixed_key(&d), Err(REFUSE_NOT_A_MIX));
        let d = draw(&[GLES_SURF_R32I, GLES_SURF_R16I, GLES_SURF_RGBA32UI]);
        assert!(draw_mixed_key(&d).is_ok());
        /* the two after an RGBA32UI both spill (`eot3_tb12`) */
        let d = draw(&[GLES_SURF_RGBA32UI, GLES_SURF_R32I, GLES_SURF_R16I]);
        assert!(draw_mixed_key(&d).is_ok());
    }

    #[test]
    fn four_target_mix() {
        // four one-register targets fit the registers and the four-slot key
        let d = draw(&[GLES_SURF_RGBA8888, GLES_SURF_RGBA8888, GLES_SURF_RGBA8888, GLES_SURF_R8UI]);
        let (k, n) = draw_target_keys(&d).unwrap();
        assert_eq!(
            (n, k),
            (4, [tk(GLES_SURF_RGBA8888), tk(GLES_SURF_RGBA8888), tk(GLES_SURF_RGBA8888), tk(GLES_SURF_R8UI)])
        );
        let key = draw_mixed_key(&d).unwrap();
        assert_eq!(shc_blend_key_mixed_targets(key), Some((k, 4)));
        // four classes, one register each
        let d = draw(&[GLES_SURF_R16F, GLES_SURF_R32UI, GLES_SURF_RGBA8888, GLES_SURF_R16I]);
        assert_eq!(draw_target_keys(&d).map(|l| l.1), Ok(4));
        assert!(draw_mixed_key(&d).is_ok());
        assert!(REFUSE_MIX_TARGETS.starts_with(REFUSE_NOT_A_MIX));
    }

    /// A four-target list past the four registers spills its last targets
    /// to tile buffers (the budget lift, inv-mrt4-budget step 4): it has its
    /// keys, a mix of them its mixed key, and the spilled slots are marked.
    #[test]
    fn four_targets_past_four_registers_spill() {
        let d = draw(&[GLES_SURF_RGBA8888, GLES_SURF_RGBA8888, GLES_SURF_RGBA8888, GLES_SURF_RGBA16F]);
        assert_eq!(draw_target_keys(&d).map(|l| l.1), Ok(4));
        assert!(draw_mixed_key(&d).is_ok());
        assert_eq!(draw_spilled_slots(&d), 0b1000);
        let d = draw(&[GLES_SURF_RGBA32UI, GLES_SURF_RGBA8888, GLES_SURF_R8UI, GLES_SURF_RGBA8888]);
        assert!(shc_blend_key_is_mixed(draw_mixed_key(&d).unwrap()));
        assert_eq!(draw_spilled_slots(&d), 0b1110);
        let d = draw(&[GLES_SURF_RGBA16F, GLES_SURF_RGBA16F, GLES_SURF_RGBA8888, GLES_SURF_RGBA8888]);
        assert_eq!(draw_spilled_slots(&d), 0b1100);
        /* one class everywhere: no mix, no spilled slots of a mix */
        let d = draw(&[GLES_SURF_RGBA16F; 4]);
        assert_eq!((draw_mixed_key(&d), draw_spilled_slots(&d)), (Err(REFUSE_NOT_A_MIX), 0));
        /* within the registers, and three targets: nothing marked */
        let d = draw(&[GLES_SURF_RGBA8888, GLES_SURF_RGBA8888, GLES_SURF_RGBA8888, GLES_SURF_R8UI]);
        assert_eq!(draw_spilled_slots(&d), 0);
        let d = draw(&[GLES_SURF_RGBA32UI, GLES_SURF_R32I, GLES_SURF_R16I]);
        assert_eq!(draw_spilled_slots(&d), 0);
    }

    #[test]
    fn float_classes_are_a_mix() {
        let k = [tk(GLES_SURF_RGBA8888), tk(GLES_SURF_RGBA16F)];
        assert_eq!(
            draw_mixed_key(&draw(&[GLES_SURF_RGBA8888, GLES_SURF_RGBA16F])),
            Ok(shc_blend_key_mixed(&k).unwrap())
        );
    }

    #[test]
    fn not_a_mix() {
        assert_eq!(draw_mixed_key(&draw(&[GLES_SURF_R32UI])), Err(REFUSE_NOT_A_MIX));
        assert_eq!(draw_mixed_key(&draw(&[GLES_SURF_R32UI, GLES_SURF_R32UI])), Err(REFUSE_NOT_A_MIX));
        assert_eq!(draw_mixed_key(&draw(&[GLES_SURF_RGBA8888, GLES_SURF_RGBA8888])), Err(REFUSE_NOT_A_MIX));
        // a format with no per-target key (past RGB10_A2)
        assert_eq!(draw_mixed_key(&draw(&[GLES_SURF_RGB10_A2 + 1, GLES_SURF_R32UI])), Err(REFUSE_NOT_A_MIX));
    }
}
