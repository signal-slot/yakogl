// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The pure helpers of the pixel engine's tiled colour targets: the padded
//! size and stride of a 4x4-tiled target, the 128-bit target's two planes
//! (offset, split, join, masks, clears), the multi-target description
//! ([`Target`], [`Bound`], [`MAX_TARGETS`]) and the SINGLE_BUFFER rule. They
//! hold no state and touch no GPU memory. Moved unchanged from
//! `wide_target.rs`, whose shadow table is going away (issue #24).

use super::layout::{self, Layout};

/// Bytes a pixel of a target the one-target path ([`wanted`]) takes.
pub const BPP: u32 = 8;

/// The shadow's size in pixels: Mesa's TILED render-target padding on a core
/// without the BLT engine (`etna_layout_multiple`: paddingX 16, paddingY 4).
pub const fn padded(w: u32, h: u32) -> (u32, u32) {
    (layout::aligned_width(Layout::Tiled, w, true), layout::aligned_height(Layout::Tiled, h, true))
}

/// PE_COLOR_STRIDE for a shadow of a `w`-pixel-wide target: one row of
/// pixels of the padded width (Mesa's `level->stride`; only the RS takes a
/// tiled stride times 4).
pub const fn stride(w: u32) -> u32 {
    stride_bpp(w, BPP)
}

/// [`stride`] for pixels of `bpp` bytes (`layout::stride`).
pub const fn stride_bpp(w: u32, bpp: u32) -> u32 {
    layout::stride(Layout::Tiled, w, bpp, true)
}

/// Byte offset of pixel (x, y) in a tiled surface `tw` pixels wide (a
/// multiple of 4): 4x4 tiles row-major, pixels row-major inside a tile.
pub const fn tiled_offset(x: u32, y: u32, tw: u32) -> usize {
    tiled_offset_bpp(x, y, tw, BPP)
}

/// [`tiled_offset`] for pixels of `bpp` bytes.
pub const fn tiled_offset_bpp(x: u32, y: u32, tw: u32, bpp: u32) -> usize {
    let tile = (y / 4) * (tw / 4) + x / 4;
    ((tile * 16 + (y % 4) * 4 + x % 4) * bpp) as usize
}

/// Bytes a texel of a 128-bit target takes in the linear storage.
pub const WIDE_BPP: usize = 16;

/// Where the second (B,A) plane of a 128-bit target starts in its two-plane
/// image, `tw` pixels wide (a multiple of 4) and `h` tall: half-way, Mesa's
/// `etna_resource_level_second_plane_offset`. Asked of
/// [`super::tiled_copy::second_plane_offset`], the texture side's rule.
pub fn plane_offset(tw: u32, h: u32) -> usize {
    let t =
        crate::backend::GlesTextureBind { width: tw, height: h, layers: 1, ..crate::backend::GlesTextureBind::ZERO };
    super::tiled_copy::second_plane_offset(&t, 0)
}

/// Bytes of the two-plane image of a `tw` x `h` 128-bit target.
pub fn planes_bytes(tw: u32, h: u32) -> usize {
    2 * plane_offset(tw, h)
}

/// A linear image of 16-byte pixels (R,G,B,A as four 32-bit words, rows
/// `pitch` bytes apart) into the two 4x4-tiled 8-byte planes Mesa renders a
/// 128-bit target into: bytes 0-7 of each pixel (R,G) tiled into the first
/// plane, bytes 8-15 (B,A) into the second at [`plane_offset`]. Mesa's
/// `etna_texture_tile_rgba32f` (etnaviv_tiling.c:137-158). `tw` is the tiled
/// width, at least `w` and a multiple of 4; the padding stays as `dst` had
/// it.
pub fn split_planes(src: &[u8], pitch: usize, (w, h): (u32, u32), tw: u32, dst: &mut [u8]) {
    let second = plane_offset(tw, h.next_multiple_of(4));
    for y in 0..h {
        for x in 0..w {
            let from = y as usize * pitch + x as usize * WIDE_BPP;
            let to = tiled_offset(x, y, tw);
            dst[to..to + 8].copy_from_slice(&src[from..from + 8]);
            dst[second + to..second + to + 8].copy_from_slice(&src[from + 8..from + 16]);
        }
    }
}

/// The inverse of [`split_planes`]: the two tiled planes joined back into
/// interleaved 16-byte pixels (`etna_texture_untile_rgba32f`). Bytes of `dst`
/// outside the `w` x `h` pixels are left alone.
pub fn join_planes(src: &[u8], tw: u32, (w, h): (u32, u32), pitch: usize, dst: &mut [u8]) {
    let second = plane_offset(tw, h.next_multiple_of(4));
    for y in 0..h {
        for x in 0..w {
            let to = y as usize * pitch + x as usize * WIDE_BPP;
            let from = tiled_offset(x, y, tw);
            dst[to..to + 8].copy_from_slice(&src[from..from + 8]);
            dst[to + 8..to + 16].copy_from_slice(&src[second + from..second + from + 8]);
        }
    }
}

/// The two planes' colour write masks of a 128-bit target from the GL
/// 4-bit RGBA mask (bit 0 R, 1 G, 2 B, 3 A): plane 0 holds (R,G) and takes
/// the low two bits, plane 1 holds (B,A) and takes the high two
/// (`backend::hw_target_mask`).
pub const fn plane_masks(mask: u8) -> (u8, u8) {
    (mask & 3, (mask >> 2) & 3)
}

/// The two planes' 64-bit clear words of a 128-bit clear value, `rgba` the
/// raw bits of R,G,B,A (an integer's two's complement, a float's IEEE bits):
/// plane 0 is `g << 32 | r`, plane 1 is `a << 32 | b`, so the planes hold the
/// pixel's own bytes. Not called: the back end clears the planes with two
/// passes of the clear quad (`backend::emit_clear`).
pub const fn plane_clears(rgba: [u32; 4]) -> (u64, u64) {
    ((rgba[1] as u64) << 32 | rgba[0] as u64, (rgba[3] as u64) << 32 | rgba[2] as u64)
}

/// GL attachments one draw describes at most ([`Target`]). A 128-bit one
/// takes two hardware targets, so up to twice as many PE slots.
pub const MAX_TARGETS: usize = crate::backend::GLES_MAX_TARGETS;

/// One colour target of a draw, for the multi-target shadow. The caller
/// fills it: `GlesDrawTarget` carries no CPU view or pitch of the
/// attachments after the first, so only `target_of` builds one from a draw.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Target {
    /// The linear storage: GPU address and CPU view.
    pub gpu: u64,
    pub cpu: *mut u8,
    pub w: u32,
    pub h: u32,
    /// The linear storage's row pitch in bytes.
    pub pitch: u32,
    /// Bytes a pixel (`gles_surf_bytes_per_pixel`): 1, 2, 4, 8 or 16.
    pub bpp: u32,
}

/// PE_COLOR_STRIDE / PE_RT_CONFIG stride of a shadow of `t`: the padded
/// width in pixels of its size, for a 128-bit target of one 8-byte plane
/// (Mesa's 64-bit twin's `level->stride`).
pub const fn target_stride(t: &Target) -> u32 {
    let bpp = if t.bpp as usize == WIDE_BPP { BPP } else { t.bpp };
    stride_bpp(t.w, bpp)
}

/// PE_LOGIC_OP's SINGLE_BUFFER field for a draw into the shadows of
/// `targets`: 3 when one of them has pixels of 16 bits or fewer, else 2.
/// Mesa's rule for the one switch every target of a draw shares
/// (etnaviv_state.c:266-267 `util_format_get_blocksize(..) <= 2` sets
/// `target_16bpp` for any colour buffer, :538-539 `target_16bpp ? 3 : 2`).
pub fn single_buffer_of(targets: &[Target]) -> u32 {
    if targets.iter().any(|t| t.bpp <= 2) {
        3
    } else {
        2
    }
}

/// Where a target of a draw renders: its shadow's GPU address, the second
/// (B,A) plane's for a 128-bit target (0 otherwise), and the stride.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Bound {
    pub gpu: u64,
    pub plane1: u64,
    pub stride: u32,
}

impl Bound {
    pub const ZERO: Bound = Bound { gpu: 0, plane1: 0, stride: 0 };
}
