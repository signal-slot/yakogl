// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000 (i.MX8MP): an R8 or RG8 texture drawn into and cleared as the
//! RGBA8888 surface it is held in (and an RG16F one in its RGBA16F store,
//! below) keeps 0 in the green and blue it lacks
//! (family `gc-narrow-target`, tools/cts/x2-gles3-families/; issue #24;
//! docs/notes/gc-narrow-colour-targets.md).
//!
//! The GL core holds an `R8` or `RG8` texture as RGBA8888 texels
//! (`es3_formats`), and the texture unit samples that store as A8B8G8R8
//! with the format's own swizzle (`texture::descriptor_swizzle`): green and
//! blue read the bytes as they are. They read 0, as ES 3.0 3.8.13 (table
//! 3.11) asks, only while nothing wrote them: the upload writes 0 there. The
//! pixel engine did write them: a draw stored the fragment's green and blue,
//! a clear the application's, and the next look-up of the texture showed
//! them (dEQP-GLES3 fbo.render.shared_colorbuffer{,_clear}.tex2d_{r8,rg8}
//! on the Armadillo-X2: the result is drawn by sampling the texture into the
//! window). A renderbuffer of these formats is the same store and is
//! narrowed the same way: the GL core's `fb_absent_channels_at` answers by
//! address for both. Nothing reads a renderbuffer's green and blue
//! (glReadPixels and glBlitFramebuffer fill the channels it lacks), so its
//! results do not move; only its OVERWRITE hint goes, as a texture's does.
//!
//! Mesa's etnaviv has the same texel bytes in a real R8 or G8R8 texture and
//! lets the sampler's swizzle read 0 for the absent channels
//! (`etnaviv_format.c` `get_texture_swiz`); here the binding carries the
//! store's class only, so the channels are kept at 0 where they are written:
//!
//! - a draw leaves them out of the target's COMPONENTS (RT0's
//!   PE_COLOR_FORMAT, a further target's PE_HALTI5_RT_COLORMASK), which
//!   costs the OVERWRITE hint as any masked channel does (`pe_overwrite`);
//! - a clear of one target writes 0 there: its value's green and blue are 0
//!   ([`clear_value`]), so the clear stays the resolve engine's fill or the
//!   whole-pixel quad it was;
//! - a clear of several targets (one value for all of them) leaves them out
//!   of that target's COMPONENTS instead, as a draw does.
//!
//! Which channels an attachment lacks is the GL core's answer, asked by the
//! target's address inside the draw (`gl::framebuffer::
//! bound_target_absent_channels`, as the PowerVR's frame does for its PBE
//! swizzle): 0 for an image with all four, an integer image, and an address
//! that is no colour attachment of the bound framebuffer (a mipmap level,
//! the back end's own surfaces). Alpha is `GlesDraw::target_alpha_bits`'s
//! already.
//!
//! An RG16F texture is the same case in the RGBA16F store the GL core holds
//! it in (four halves, `fb_target_format_n`): the texture unit samples the
//! halves as they are, so a draw or a clear that wrote blue showed it in the
//! next look-up (dEQP-GLES3 fbo.render.shared_colorbuffer{,_clear}.
//! tex2d_rg16f on the Armadillo-X2 at 622b54b4, where rbo_rg16f, which
//! nothing samples, and the RGB16F ones, which lack no blue, pass). Its blue
//! is kept at 0 the same way. RGB16F lacks alpha only, so nothing changes
//! for it; R16F has a surface of its own.

use crate::backend::{GlesDraw, GLES_SURF_RGBA16F, GLES_SURF_RGBA8888};

use super::backend::{attachment_format, hw_target_list};

/// Green and blue (bit 1 G, bit 2 B of a COMPONENTS mask).
const GREEN_BLUE: u8 = 0x6;

/// The address of draw slot `slot`'s image: RT0 is the draw's target.
fn slot_gpu(gl: &GlesDraw, slot: u8) -> u64 {
    if slot == 0 {
        gl.target_gpu
    } else {
        gl.targets[slot as usize].gpu
    }
}

/// The green and blue (bit 1, bit 2) the image of draw slot `slot` lacks,
/// given the channels its GL format lacks (`absent`, bit 0 R .. bit 3 A, as
/// `fb_absent_channels_at` answers): only for a four-channel surface that
/// holds a narrower format (RGBA8888, RGBA16F), 0 for every other.
pub fn lacking_green_blue(format: u8, absent: u8) -> u8 {
    if !narrowed(format) {
        return 0;
    }
    absent & GREEN_BLUE
}

/// Is `format` a surface whose green and blue are kept at 0 for a format
/// that lacks them: RGBA8888 (R8, RG8) and RGBA16F (RG16F)?
fn narrowed(format: u8) -> bool {
    matches!(format, GLES_SURF_RGBA8888 | GLES_SURF_RGBA16F)
}

/// [`lacking_green_blue`] of draw slot `slot`, asking the GL core.
pub fn slot_lacks(gl: &GlesDraw, slot: u8) -> u8 {
    let gpu = slot_gpu(gl, slot);
    let format = attachment_format(gl, slot);
    if gpu == 0 || !narrowed(format) {
        return 0;
    }
    lacking_green_blue(format, crate::gl::framebuffer::bound_target_absent_channels(gpu))
}

/// What each hardware target of the draw lacks, four bits a target in the
/// order of [`hw_target_list`]: the input `emit_pe_state` takes the masks
/// from, and so a part of its state group's key.
pub fn lacks_of(gl: &GlesDraw) -> u32 {
    let hw = hw_target_list(gl);
    hw.list().iter().enumerate().fold(0, |m, (rt, t)| m | u32::from(slot_lacks(gl, t.slot)) << (4 * rt.min(7)))
}

/// A target's COMPONENTS mask `mask` (bit 0 R .. bit 3 A) with the green
/// and blue its image lacks (`lacks`, [`slot_lacks`]) taken out. A clear of
/// one target keeps its mask: its value already has 0 there
/// ([`clear_value`]), and the whole-pixel write is kept.
pub fn components(mask: u32, lacks: u8, is_clear: bool, targets: usize) -> u32 {
    if is_clear && targets <= 1 {
        return mask;
    }
    mask & !u32::from(lacks)
}

/// The draw with the clear value's green and blue set to 0 where the one
/// target it clears lacks them ([`slot_lacks`]); `None` where nothing
/// changes (no colour clear, several targets, an image with both).
pub fn clear_value(gl: &GlesDraw) -> Option<GlesDraw> {
    if !gl.do_clear || hw_target_list(gl).n > 1 {
        return None;
    }
    let lacks = slot_lacks(gl, 0);
    if lacks == 0 {
        return None;
    }
    let mut d = *gl;
    for (k, v) in d.clear_rgba.iter_mut().enumerate() {
        if lacks & (1 << k) != 0 {
            *v = 0.0;
        }
    }
    Some(d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{GLES_SURF_R8UI, GLES_SURF_XRGB8888};

    #[test]
    fn only_green_and_blue_of_a_four_channel_surface() {
        /* R8: G, B, A absent; RG8: B, A; RGB8: A */
        assert_eq!(lacking_green_blue(GLES_SURF_RGBA8888, 0xe), 0x6);
        assert_eq!(lacking_green_blue(GLES_SURF_RGBA8888, 0xc), 0x4);
        assert_eq!(lacking_green_blue(GLES_SURF_RGBA8888, 0x8), 0);
        assert_eq!(lacking_green_blue(GLES_SURF_RGBA8888, 0), 0);
        /* RG16F in four halves: B, A absent; RGB16F: A */
        assert_eq!(lacking_green_blue(GLES_SURF_RGBA16F, 0xc), 0x4);
        assert_eq!(lacking_green_blue(GLES_SURF_RGBA16F, 0x8), 0);
        for other in [GLES_SURF_XRGB8888, GLES_SURF_R8UI] {
            assert_eq!(lacking_green_blue(other, 0xe), 0, "surface {other}");
        }
    }

    #[test]
    fn a_draw_masks_and_a_single_clear_does_not() {
        assert_eq!(components(0xf, 0x6, false, 1), 0x9);
        assert_eq!(components(0x7, 0x4, false, 1), 0x3);
        assert_eq!(components(0xf, 0x6, true, 1), 0xf);
        assert_eq!(components(0xf, 0x6, true, 2), 0x9);
        assert_eq!(components(0xf, 0, false, 1), 0xf);
    }
}
