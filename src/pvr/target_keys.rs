// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The per-target key list of a draw's colour targets and the mixed key of
//! it (docs/notes/pvr-int-mixed-targets.md, sections 2.1, 3 and 5). Pure: it
//! reads the draw's formats and gives the key or the refusal line the back
//! end logs.

use crate::backend::{gles_surf_int_layout, GlesDraw};
use crate::shaderc::{shc_blend_key_rt, ShcIntRt, SHC_RT_RGBA8};
use crate::target_key::{gles_surf_mixed_target_key, shc_blend_key_mixed, shc_mixed_layout, SHC_MIXED_MAX_TARGETS};

/// A slot with no target (`gpu` 0) before the last present one that
/// [`slot_target_keys`] does not list: the frame's own slot 0, a slot the
/// layout would spill to a tile buffer, or a slot among attachments that are
/// not drawn per target.
pub const REFUSE_GL_NONE: &str =
    "yakogl/pvr: draw refused: a GL_NONE draw buffer between an integer colour attachment and another (not built)";
/// The per-target key a slot with no target (a GL_NONE draw buffer between
/// two written ones, ES 3.0.6 section 4.2.1) is listed with: RGBA8's, one
/// pixel output register. `gl::draw::resolve_targets` hands such a slot over
/// as `gpu` 0, format 0 (`GLES_SURF_RGBA8888`), and the end-of-tile emit
/// counts one register for it and emits nothing (`backend::flush`'s emit
/// loop: "configured but never stored"); the program of the list's key
/// writes that register from the fragment output of the slot, if the shader
/// has one, and nothing reads it.
pub const GAP_SLOT_KEY: u32 = shc_blend_key_rt(SHC_RT_RGBA8);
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

/// The per-target keys of draw buffers 0.. and how many slots the list has
/// (up to the last present one). `Err` is the refusal line: a GL_NONE gap
/// [`slot_target_keys`] does not list, more than `SHC_MIXED_MAX_TARGETS`
/// targets, or a layout past four registers that the mixed key does not
/// spill.
pub fn draw_target_keys(d: &GlesDraw) -> Result<([u32; SHC_MIXED_MAX_TARGETS], usize), &'static str> {
    let n = (d.num_targets as usize).clamp(1, d.targets.len());
    // Target 0 is the frame's own (`target_*`), as `int_targets_drawn` reads it.
    let slot =
        |i: usize| if i == 0 { (d.target_gpu, d.target_format) } else { (d.targets[i].gpu, d.targets[i].format) };
    let mut slots = [None; crate::backend::GLES_MAX_TARGETS];
    for (i, s) in slots.iter_mut().enumerate().take(n) {
        *s = (slot(i).0 != 0).then_some(slot(i).1);
    }
    slot_target_keys(&slots[..n])
}

/// The per-target keys of a list of draw-buffer slots (`Some(GLES_SURF_*)`
/// for a slot with a target, `None` for one without: a GL_NONE draw buffer
/// or no attachment) and how many slots it has up to the last present one;
/// (zeroes, 0) with no target at all. The GL core's framebuffer check and
/// key (`gl::framebuffer::pvr_output_budget_ok`, `gl::target_keys`) and the
/// back end's draw ([`draw_target_keys`]) all ask this one rule.
///
/// A dense list gives each slot its format's key
/// (`gles_surf_mixed_target_key`). A list with a slot without a target
/// before its last present one is listed too, that slot as
/// [`GAP_SLOT_KEY`], when
///
/// - slot 0 is present (the frame's own target; a list that starts past
///   draw buffer 0 is `backend::shifted_list_drawn`'s),
/// - its present targets are drawn per target without the gap: a mix
///   (`shc_blend_key_mixed` of them) or several of one integer layout
///   (`backend::int_targets_drawn`). Attachments of one float or normalised
///   class keep their class's program, which needs no key, and
/// - the layout of the list (`shc_mixed_layout`) keeps every such slot in
///   the pixel's output registers. The end-of-tile program reads its k-th
///   spilled emit from tile buffer k (`mrt_layout`), and a slot without a
///   target has no emit, so one the layout spilled would take the tile
///   buffer of the target after it.
///
/// The targets past the registers are then spilled as a dense list's are,
/// and the framebuffer is complete: ES 3.0.6 section 4.4.4 ("Required
/// Framebuffer Formats") requires framebuffer objects of up to
/// MAX_COLOR_ATTACHMENTS colour attachments (at least 4, table 6.33) of any
/// required colour-renderable format (section 3.8.3, table 3.13), and
/// section 4.2.1 lets any draw buffer of the list be NONE.
///
/// `Err` is the refusal line: [`REFUSE_GL_NONE`] for a gap not listed,
/// [`REFUSE_MIX_TARGETS`] past `SHC_MIXED_MAX_TARGETS` slots,
/// [`REFUSE_NOT_A_MIX`] for a format with no per-target key (RGBA32F, RG32F,
/// R11F_G11F_B10F: colour-renderable only with GL_EXT_color_buffer_float,
/// which ES 3.0 does not require), [`REFUSE_FOUR_REGISTERS`] for a list with
/// no layout.
pub fn slot_target_keys(slots: &[Option<u8>]) -> Result<([u32; SHC_MIXED_MAX_TARGETS], usize), &'static str> {
    let Some(last) = slots.iter().rposition(Option::is_some) else {
        return Ok(([0; SHC_MIXED_MAX_TARGETS], 0));
    };
    let n = last + 1;
    let gaps = slots[..last].iter().any(Option::is_none);
    if gaps && slots[0].is_none() {
        return Err(REFUSE_GL_NONE);
    }
    if n > SHC_MIXED_MAX_TARGETS {
        return Err(if gaps { REFUSE_GL_NONE } else { REFUSE_MIX_TARGETS });
    }
    let mut keys = [0u32; SHC_MIXED_MAX_TARGETS];
    let mut dense = [0u32; SHC_MIXED_MAX_TARGETS];
    let mut present = 0;
    for (k, s) in keys.iter_mut().zip(&slots[..n]) {
        *k = match s {
            Some(f) => {
                let t = gles_surf_mixed_target_key(*f).ok_or(if gaps { REFUSE_GL_NONE } else { REFUSE_NOT_A_MIX })?;
                dense[present] = t;
                present += 1;
                t
            }
            None => GAP_SLOT_KEY,
        };
    }
    let lay = shc_mixed_layout(&keys[..n]);
    if !gaps {
        return if lay.is_some() { Ok((keys, n)) } else { Err(REFUSE_FOUR_REGISTERS) };
    }
    let dense = &dense[..present];
    let one_int_layout = ShcIntRt::of_key(dense[0]).is_some() && dense.iter().all(|&t| t == dense[0]);
    let kept = lay.is_some_and(|l| (0..n).all(|i| slots[i].is_some() || !l.is_spilled(n, i)));
    if kept && (one_int_layout || shc_blend_key_mixed(dense).is_some()) {
        Ok((keys, n))
    } else {
        Err(REFUSE_GL_NONE)
    }
}

/// Whether the back end draws a list of draw-buffer slots
/// ([`slot_target_keys`]'s) whose targets pass the pixel's four output
/// registers, the ones that do not fit through tile buffers: what
/// glCheckFramebufferStatus answers GL_FRAMEBUFFER_COMPLETE for
/// (`gl::framebuffer::pvr_output_budget_ok`). Drawn:
///
/// - one integer layout on every slot (`backend::int_targets_drawn`'s first
///   case; dEQP's shader executor writes a matrix a column an output), and
/// - a list with a mixed key (`shc_blend_key_mixed` of
///   [`slot_target_keys`]): attachments whose per-target keys differ, or
///   RGB10_A2 ones, with or without a GL_NONE draw buffer between them.
///
/// Not drawn, GL_FRAMEBUFFER_UNSUPPORTED (ES 3.0.6 section 4.4.4.2: "the
/// combination of internal formats of the attached images does not violate
/// an implementation-dependent set of restrictions"):
///
/// - several attachments of one float class past the registers (four
///   RGBA16F, RG16F or RGB16F) and a list with RGBA32F, RG32F or
///   R11F_G11F_B10F. None of those formats is colour-renderable in ES 3.0
///   (table 3.13; GL_EXT_color_buffer_half_float and
///   GL_EXT_color_buffer_float add them), so section 4.4.4's required
///   framebuffer formats do not cover them.
/// - still, though ES 3.0 requires them: a list past the registers whose
///   draw buffer 0 is NONE, and one with a NONE draw buffer the layout
///   would spill (a target before it already passes the registers).
pub fn spilled_slots_drawn(slots: &[Option<u8>]) -> bool {
    let Some(first) = slots.first().copied().flatten() else { return false };
    if let Some(l) = gles_surf_int_layout(first) {
        let rt = ShcIntRt { channels: l.channels, bits: l.bits, signed: l.signed };
        let per = [rt.dwords() as u8; super::mrt_layout::MAX_TARGETS];
        if slots.len() <= per.len()
            && slots.iter().all(|s| *s == Some(first))
            && super::mrt_layout::layout(&per[..slots.len()]).is_ok()
        {
            return true;
        }
    }
    slot_target_keys(slots).is_ok_and(|(keys, n)| n >= 2 && shc_blend_key_mixed(&keys[..n]).is_some())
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
        // a mix around the gap: the slot is one register stored nowhere
        let mut d = draw(&[GLES_SURF_RGBA8888, GLES_SURF_R32UI, GLES_SURF_R32UI]);
        d.targets[1].gpu = 0;
        assert_eq!(draw_target_keys(&d), Ok(([tk(GLES_SURF_RGBA8888), GAP_SLOT_KEY, tk(GLES_SURF_R32UI), 0], 3)));
        assert!(shc_blend_key_is_mixed(draw_mixed_key(&d).unwrap()));
        // one integer layout around it too: the gap's key makes it a mix
        let mut d = draw(&[GLES_SURF_RG32UI, GLES_SURF_RG32UI, GLES_SURF_RG32UI, GLES_SURF_RG32UI]);
        d.targets[1].gpu = 0;
        let (k, n) = draw_target_keys(&d).unwrap();
        assert_eq!((n, k[1]), (4, GAP_SLOT_KEY));
        assert_eq!(shc_mixed_layout(&k).map(|l| (l.start, l.span, l.spilled)), Some(([0, 2, 0, 0], 3, 2)));
        assert!(spilled_slots_drawn(&[Some(GLES_SURF_RG32UI), None, Some(GLES_SURF_RG32UI), Some(GLES_SURF_RG32UI)]));
        // refused: a gap the layout would spill, the frame's own slot, and
        // a gap among attachments of one class (no key needed there)
        let mut d = draw(&[GLES_SURF_RGBA32UI, GLES_SURF_R32UI, GLES_SURF_R32UI]);
        d.targets[1].gpu = 0;
        assert_eq!(draw_target_keys(&d), Err(REFUSE_GL_NONE));
        let mut d = draw(&[GLES_SURF_RGBA8888, GLES_SURF_R32UI, GLES_SURF_R32I]);
        d.target_gpu = 0;
        d.targets[0].gpu = 0;
        assert_eq!(draw_target_keys(&d), Err(REFUSE_GL_NONE));
        let mut d = draw(&[GLES_SURF_RGBA8888, GLES_SURF_RGBA8888, GLES_SURF_RGBA8888]);
        d.targets[1].gpu = 0;
        assert_eq!(draw_target_keys(&d), Err(REFUSE_GL_NONE));
        assert!(!spilled_slots_drawn(&[
            Some(GLES_SURF_RGBA32UI),
            Some(GLES_SURF_RGBA8888),
            None,
            Some(GLES_SURF_R32UI)
        ]));
        assert!(!spilled_slots_drawn(&[None, Some(GLES_SURF_RGBA32UI), Some(GLES_SURF_R32UI), Some(GLES_SURF_R32UI)]));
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
