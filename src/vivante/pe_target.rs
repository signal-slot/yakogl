// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The pure helpers of the pixel engine's tiled colour targets: the padded
//! size and stride of a 4x4-tiled target, where a 128-bit target's second
//! plane starts and how its write mask splits, and where one target of a
//! draw of several renders ([`Bound`], [`MAX_TARGETS`]). They hold no state
//! and touch no GPU memory.

use super::layout::{self, Layout};

/// Bytes a pixel of a 64-bit target, and of one plane of a 128-bit one.
pub const BPP: u32 = 8;

/// A tiled target's size in pixels: Mesa's TILED render-target padding on a
/// core without the BLT engine (`etna_layout_multiple`: paddingX 16,
/// paddingY 4).
pub const fn padded(w: u32, h: u32) -> (u32, u32) {
    (layout::aligned_width(Layout::Tiled, w, true), layout::aligned_height(Layout::Tiled, h, true))
}

/// PE_COLOR_STRIDE of a `w`-pixel-wide tiled target of 8-byte pixels: one
/// row of pixels of the padded width (Mesa's `level->stride`; only the RS
/// takes a tiled stride times 4).
pub const fn stride(w: u32) -> u32 {
    stride_bpp(w, BPP)
}

/// [`stride`] for pixels of `bpp` bytes (`layout::stride`).
pub const fn stride_bpp(w: u32, bpp: u32) -> u32 {
    layout::stride(Layout::Tiled, w, bpp, true)
}

/// Where the second (B,A) plane of a 128-bit target starts in its two-plane
/// image, `tw` pixels wide (a multiple of 4) and `h` tall: half-way, Mesa's
/// `etna_resource_level_second_plane_offset`. Asked of
/// [`super::tex_geom::second_plane_offset`], the texture side's rule.
pub fn plane_offset(tw: u32, h: u32) -> usize {
    let t =
        crate::backend::GlesTextureBind { width: tw, height: h, layers: 1, ..crate::backend::GlesTextureBind::ZERO };
    super::tex_geom::second_plane_offset(&t, 0)
}

/// The two planes' colour write masks of a 128-bit target from the GL
/// 4-bit RGBA mask (bit 0 R, 1 G, 2 B, 3 A): plane 0 holds (R,G) and takes
/// the low two bits, plane 1 holds (B,A) and takes the high two
/// (`backend::hw_target_mask`).
pub const fn plane_masks(mask: u8) -> (u8, u8) {
    (mask & 3, (mask >> 2) & 3)
}

/// GL attachments one draw describes at most ([`Bound`]). A 128-bit one
/// takes two hardware targets, so up to twice as many PE slots.
pub const MAX_TARGETS: usize = crate::backend::GLES_MAX_TARGETS;

/// Where a target of a draw of several renders: its level's GPU address,
/// the second (B,A) plane's for a 128-bit target (0 otherwise), and the
/// stride of its padded rows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Bound {
    pub gpu: u64,
    pub plane1: u64,
    pub stride: u32,
}

impl Bound {
    pub const ZERO: Bound = Bound { gpu: 0, plane1: 0, stride: 0 };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_target_is_padded_as_mesa_pads_a_tiled_render_target() {
        assert_eq!(padded(8, 8), (16, 8));
        assert_eq!(padded(55, 63), (64, 64));
        assert_eq!(padded(16, 4), (16, 4));
        assert_eq!(stride(8), 128);
        assert_eq!(stride(32), 256);
    }

    #[test]
    fn the_second_plane_starts_half_way() {
        assert_eq!(plane_offset(16, 8), 16 * 8 * 8);
        assert_eq!(plane_offset(4, 4), 128);
    }

    #[test]
    fn a_write_mask_splits_into_the_two_planes() {
        assert_eq!(plane_masks(0b1111), (3, 3));
        assert_eq!(plane_masks(0b0000), (0, 0));
        assert_eq!(plane_masks(0b0001), (1, 0), "R");
        assert_eq!(plane_masks(0b0010), (2, 0), "G");
        assert_eq!(plane_masks(0b0100), (0, 1), "B");
        assert_eq!(plane_masks(0b1000), (0, 2), "A");
        assert_eq!(plane_masks(0b1010), (2, 2));
        for m in 0..16u8 {
            let (a, b) = plane_masks(m);
            assert_eq!(a | b << 2, m);
        }
    }

    #[test]
    fn padded_and_stride_follow_layout_for_4_and_8_bytes() {
        for (w, h) in [(1u32, 1u32), (8, 8), (16, 4), (21, 10), (55, 63), (64, 64)] {
            assert_eq!(
                padded(w, h),
                (layout::aligned_width(Layout::Tiled, w, true), layout::aligned_height(Layout::Tiled, h, true))
            );
            for bpp in [4u32, 8] {
                assert_eq!(stride_bpp(w, bpp), layout::stride(Layout::Tiled, w, bpp, true));
                assert_eq!(stride_bpp(w, bpp), padded(w, h).0 * bpp);
            }
            assert_eq!(stride(w), stride_bpp(w, 8));
        }
        assert_eq!(stride_bpp(21, 4), 128);
        assert_eq!(stride_bpp(21, 8), 256);
    }
}
