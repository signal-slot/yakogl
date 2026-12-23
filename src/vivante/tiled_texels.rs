// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2012-2015 Etnaviv Project
// The MIT part is derived from Mesa 26.2.1: the tile and untile loops are etna_texture_tile and
// etna_texture_untile in etnaviv_tiling.c, the level layout is setup_miptree in
// etnaviv_resource.c, both in src/gallium/drivers/etnaviv/ (Copyright (c) 2012-2015 Etnaviv
// Project). The upstream part stays under its licence (LICENSES/MIT.txt); our changes are
// Apache-2.0.
//! Tiling and untiling of a sub-rectangle of a 4x4-tiled GC7000 level, as
//! pure functions over byte slices (issue #24, docs/notes/gc-tiled-storage.md).
//!
//! Mesa's `etna_texture_tile` / `etna_texture_untile` (etnaviv_tiling.c) move
//! a rectangle between a linear buffer and a TILED level; this is the same
//! thing for texels of 1, 2, 4, 8 and 16 bytes. A tiled level is 4x4-texel
//! tiles, texels row-major inside a tile and tiles row-major across the
//! level, whose width is padded to a multiple of 4 (`level_w_padded`); the
//! height is padded to 4 as well. A texel (x, y) is at [`tiled_offset`].
//!
//! A 128-bit texel is stored as two G32R32 planes of 8-byte texels
//! (etnaviv_texture_desc.c:404-415): bytes 0-7 (R,G) in the first plane and
//! bytes 8-15 (B,A) in the second, which starts `plane1_offset` bytes on
//! ([`tile_rect_planes`], [`untile_rect_planes`]).
//!
//! The layout formulas of a whole chain ([`tiled_layout`],
//! [`volume_tiled_layout`]) live here too and [`super::tiled_copy`] calls
//! them, so there is one copy of them. A caller that owns the storage of a
//! level addresses a layer with [`stack_layer_offset`] or
//! [`volume_slice_offset`] and then a rectangle in it with these functions.
//!
//! Every slice access is bounds-checked; a rectangle or a buffer too small
//! panics instead of touching other bytes. No `unsafe`.

/// Where a level of a chain starts: a 64-byte boundary, as the linear
/// chain's levels do (`GC_TEXDESC_LOD_ALIGN`).
pub const LEVEL_ALIGN: usize = 64;

/// Bytes a texel of one G32R32 plane takes.
pub const PLANE_BPP: u32 = 8;

/// `v` rounded up to a multiple of 4 (a tile's edge).
pub const fn align4(v: u32) -> u32 {
    (v + 3) & !3
}

/// Level `l`'s size, one layer.
pub const fn level_dims(w: u32, h: u32, l: u32) -> (u32, u32) {
    let lw = w >> l;
    let lh = h >> l;
    (if lw == 0 { 1 } else { lw }, if lh == 0 { 1 } else { lh })
}

/// The tiled copy's layout: level `l` starts at `off[l]`, each of its layers
/// `align4(w_l) * align4(h_l) * bpp` bytes back to back. Returns the offsets
/// and the total.
pub fn tiled_layout(w: u32, h: u32, layers: u32, levels: u32, bpp: u32) -> ([usize; 16], usize) {
    let mut off = [0usize; 16];
    let mut at = 0usize;
    for (l, o) in off.iter_mut().enumerate().take(levels.min(16) as usize) {
        at = (at + LEVEL_ALIGN - 1) & !(LEVEL_ALIGN - 1);
        *o = at;
        let (lw, lh) = level_dims(w, h, l as u32);
        at += (align4(lw) * align4(lh) * bpp) as usize * layers as usize;
    }
    (off, at)
}

/// A 3D texture laid out as Mesa lays out a volume
/// (etnaviv_resource.c:331-342): level `l` holds `max(depth >> l, 1)`
/// slices, each `align4(w_l) * align4(h_l) * bpp` bytes from the next, and
/// the level after it starts `align(layer_stride, 64) * depth_l` bytes on --
/// so level 2 of a 32x32x32 RGBA8 chain is at 128 KiB + 16 KiB, where
/// reserving the level-0 depth at level 1 put it at 128 KiB + 32 KiB. Level
/// 0 and level 1 start where [`tiled_layout`] puts them. Returns the offsets
/// and the total.
pub fn volume_tiled_layout(w: u32, h: u32, depth: u32, levels: u32, bpp: u32) -> ([usize; 16], usize) {
    let mut off = [0usize; 16];
    let mut at = 0usize;
    for (l, o) in off.iter_mut().enumerate().take(levels.min(16) as usize) {
        *o = at;
        let (lw, lh) = level_dims(w, h, l as u32);
        let layer = (align4(lw) * align4(lh) * bpp) as usize;
        let d = (depth >> l).max(1) as usize;
        at += ((layer + LEVEL_ALIGN - 1) & !(LEVEL_ALIGN - 1)) * d;
    }
    (off, at)
}

/// Byte offset of texel (x, y) inside one tiled layer `tw` texels wide
/// (a multiple of 4): 4x4 tiles row-major, texels row-major inside a tile.
pub const fn tiled_offset(x: u32, y: u32, tw: u32, bpp: u32) -> usize {
    let tile = (y / 4) * (tw / 4) + x / 4;
    ((tile * 16 + (y % 4) * 4 + x % 4) * bpp) as usize
}

/// Where layer `layer` of a level starts, for the layers of a stack (a
/// cube's faces, a 2D array's layers; [`tiled_layout`]): back to back,
/// `align4(lw) * align4(lh) * bpp` bytes each. `level_off` is the level's
/// start, `(lw, lh)` its size ([`level_dims`]).
pub const fn stack_layer_offset(level_off: usize, layer: u32, (lw, lh): (u32, u32), bpp: u32) -> usize {
    level_off + layer as usize * (align4(lw) * align4(lh) * bpp) as usize
}

/// Where slice `slice` of a volume's level starts ([`volume_tiled_layout`]):
/// the slices are `align4(lw) * align4(lh) * bpp` bytes rounded up to
/// [`LEVEL_ALIGN`] apart.
pub const fn volume_slice_offset(level_off: usize, slice: u32, (lw, lh): (u32, u32), bpp: u32) -> usize {
    let layer = (align4(lw) * align4(lh) * bpp) as usize;
    level_off + slice as usize * ((layer + LEVEL_ALIGN - 1) & !(LEVEL_ALIGN - 1))
}

/// Where the second (B,A) plane of a 128-bit level starts from the level's
/// start: after the first plane's `layers` layers, `align4(lw) * align4(lh) *
/// 8` bytes each (Mesa's `etna_resource_level_second_plane_offset`).
pub const fn plane1_offset(level_dims: (u32, u32), layers: u32) -> usize {
    (align4(level_dims.0) * align4(level_dims.1) * PLANE_BPP) as usize * layers as usize
}

/// Check a rectangle against a padded level width and return the tile
/// geometry both directions share.
fn check_rect(level_w_padded: u32, x: u32, y: u32, w: u32, h: u32, bpp: u32) {
    assert!(matches!(bpp, 1 | 2 | 4 | 8 | 16), "texel size {bpp} is not 1, 2, 4, 8 or 16");
    assert!(level_w_padded.is_multiple_of(4), "a tiled level is a multiple of 4 texels wide");
    assert!(
        x.checked_add(w).is_some_and(|e| e <= level_w_padded),
        "rectangle {x}+{w} is outside the {level_w_padded}-texel level"
    );
    assert!(y.checked_add(h).is_some(), "rectangle rows overflow");
}

/// Visit the runs of a rectangle: each is the texels of one row inside one
/// tile, as `(linear texel column in the rectangle, row in the rectangle,
/// run length, tiled texel offset of its first texel)`.
fn for_runs(level_w_padded: u32, (x, y, w, h): (u32, u32, u32, u32), mut f: impl FnMut(u32, u32, u32, usize)) {
    for ry in 0..h {
        let ty = y + ry;
        let mut rx = 0;
        while rx < w {
            let tx = x + rx;
            let n = (4 - tx % 4).min(w - rx);
            f(rx, ry, n, tiled_offset(tx, ty, level_w_padded, 1));
            rx += n;
        }
    }
}

/// Tile the rectangle (`x`, `y`, `w`, `h`) of a level from `src` into
/// `dst_level`, the start of one layer of the level (`level_w_padded`
/// texels wide, a multiple of 4). `src` holds the rectangle itself: row `r`
/// at `r * src_stride_bytes`, texels of `bpp` bytes (1, 2, 4, 8 or 16).
/// Texels outside the rectangle are left as they are. Panics when a slice
/// is too short.
#[allow(clippy::too_many_arguments)]
pub fn tile_rect(
    dst_level: &mut [u8],
    level_w_padded: u32,
    src: &[u8],
    src_stride_bytes: usize,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    bpp: u32,
) {
    check_rect(level_w_padded, x, y, w, h, bpp);
    let b = bpp as usize;
    for_runs(level_w_padded, (x, y, w, h), |rx, ry, n, t| {
        let from = ry as usize * src_stride_bytes + rx as usize * b;
        let to = t * b;
        dst_level[to..to + n as usize * b].copy_from_slice(&src[from..from + n as usize * b]);
    });
}

/// The other way: untile the rectangle (`x`, `y`, `w`, `h`) of the level at
/// `src_level` into `dst`, row `r` of the rectangle at `r * dst_stride_bytes`.
/// Bytes of `dst` outside the rectangle's rows are left as they are.
#[allow(clippy::too_many_arguments)]
pub fn untile_rect(
    dst: &mut [u8],
    dst_stride_bytes: usize,
    src_level: &[u8],
    level_w_padded: u32,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    bpp: u32,
) {
    check_rect(level_w_padded, x, y, w, h, bpp);
    let b = bpp as usize;
    for_runs(level_w_padded, (x, y, w, h), |rx, ry, n, t| {
        let to = ry as usize * dst_stride_bytes + rx as usize * b;
        let from = t * b;
        dst[to..to + n as usize * b].copy_from_slice(&src_level[from..from + n as usize * b]);
    });
}

/// [`tile_rect`] for 128-bit texels: the R,G half (bytes 0-7) of each texel
/// goes to the first plane at `dst_level`, the B,A half (bytes 8-15) to the
/// second plane `plane1_offset` bytes on ([`plane1_offset`]); both planes are
/// tiled as 8-byte texels. `src` is the rectangle's 16-byte texels.
#[allow(clippy::too_many_arguments)]
pub fn tile_rect_planes(
    dst_level: &mut [u8],
    plane1_offset: usize,
    level_w_padded: u32,
    src: &[u8],
    src_stride_bytes: usize,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
) {
    check_rect(level_w_padded, x, y, w, h, 16);
    let p = PLANE_BPP as usize;
    for_runs(level_w_padded, (x, y, w, h), |rx, ry, n, t| {
        for i in 0..n as usize {
            let from = ry as usize * src_stride_bytes + (rx as usize + i) * 16;
            let to = t * p + i * p;
            dst_level[to..to + p].copy_from_slice(&src[from..from + p]);
            dst_level[plane1_offset + to..plane1_offset + to + p].copy_from_slice(&src[from + p..from + 2 * p]);
        }
    });
}

/// [`untile_rect`] for 128-bit texels: the inverse of [`tile_rect_planes`].
#[allow(clippy::too_many_arguments)]
pub fn untile_rect_planes(
    dst: &mut [u8],
    dst_stride_bytes: usize,
    src_level: &[u8],
    plane1_offset: usize,
    level_w_padded: u32,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
) {
    check_rect(level_w_padded, x, y, w, h, 16);
    let p = PLANE_BPP as usize;
    for_runs(level_w_padded, (x, y, w, h), |rx, ry, n, t| {
        for i in 0..n as usize {
            let to = ry as usize * dst_stride_bytes + (rx as usize + i) * 16;
            let from = t * p + i * p;
            dst[to..to + p].copy_from_slice(&src_level[from..from + p]);
            dst[to + p..to + 2 * p].copy_from_slice(&src_level[plane1_offset + from..plane1_offset + from + p]);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    /// A deterministic byte stream (xorshift), different for every seed.
    fn bytes(n: usize, seed: u32) -> Vec<u8> {
        let mut s = seed.wrapping_mul(2654435761) | 1;
        (0..n)
            .map(|_| {
                s ^= s << 13;
                s ^= s >> 17;
                s ^= s << 5;
                (s >> 8) as u8
            })
            .collect()
    }

    /// The texel-by-texel reference: Mesa's per-texel address.
    fn tile_by_texel(dst: &mut [u8], tw: u32, src: &[u8], stride: usize, (x, y, w, h): (u32, u32, u32, u32), bpp: u32) {
        let b = bpp as usize;
        for ry in 0..h {
            for rx in 0..w {
                let from = ry as usize * stride + rx as usize * b;
                let to = tiled_offset(x + rx, y + ry, tw, bpp);
                dst[to..to + b].copy_from_slice(&src[from..from + b]);
            }
        }
    }

    #[test]
    fn a_rectangle_round_trips_for_every_texel_size() {
        /* (level width, level height, x, y, w, h): odd sizes, a 63x63
         * rectangle in a 64 level, rectangles that start inside a tile */
        let cases = [
            (4u32, 4u32, 0u32, 0u32, 1u32, 1u32),
            (4, 4, 0, 0, 3, 3),
            (8, 8, 1, 1, 3, 5),
            (8, 8, 3, 2, 5, 6),
            (64, 64, 0, 0, 63, 63),
            (64, 64, 1, 1, 63, 63),
            (64, 64, 5, 7, 22, 9),
            (16, 4, 0, 3, 16, 1),
        ];
        for bpp in [1u32, 2, 4, 8, 16] {
            for (i, &(tw, th, x, y, w, h)) in cases.iter().enumerate() {
                let b = bpp as usize;
                let stride = w as usize * b + 3; /* a pitch wider than the rows */
                let src = bytes(stride * h as usize, i as u32 + bpp);
                let mut level = std::vec![0xa5u8; (tw * th) as usize * b];
                let untouched = level.clone();
                tile_rect(&mut level, tw, &src, stride, x, y, w, h, bpp);
                let mut want = untouched.clone();
                tile_by_texel(&mut want, tw, &src, stride, (x, y, w, h), bpp);
                assert_eq!(level, want, "{tw}x{th} {w}x{h}+{x}+{y} bpp {bpp}: tile");
                let mut back = std::vec![0u8; stride * h as usize];
                untile_rect(&mut back, stride, &level, tw, x, y, w, h, bpp);
                for r in 0..h as usize {
                    let row = r * stride..r * stride + w as usize * b;
                    assert_eq!(back[row.clone()], src[row], "{tw}x{th} {w}x{h}+{x}+{y} bpp {bpp}: row {r}");
                }
            }
        }
    }

    #[test]
    fn a_full_rectangle_is_the_whole_texture_tile() {
        /* tiled_copy's whole-layer tile writes this layout: compare its
         * address map texel by texel for a level cut by the edges */
        for (lw, lh) in [(1u32, 1u32), (3, 5), (17, 13), (64, 64)] {
            for bpp in [1u32, 2, 4, 8] {
                let tw = align4(lw);
                let src = bytes((lw * lh * bpp) as usize, lw * 31 + lh);
                let mut got = std::vec![0u8; (tw * align4(lh) * bpp) as usize];
                tile_rect(&mut got, tw, &src, (lw * bpp) as usize, 0, 0, lw, lh, bpp);
                let mut want = std::vec![0u8; got.len()];
                tile_by_texel(&mut want, tw, &src, (lw * bpp) as usize, (0, 0, lw, lh), bpp);
                assert_eq!(got, want, "{lw}x{lh} bpp {bpp}");
            }
        }
    }

    #[test]
    fn a_128_bit_rectangle_splits_into_two_planes_and_comes_back() {
        for (lw, lh, x, y, w, h) in
            [(8u32, 8u32, 0u32, 0u32, 8u32, 8u32), (8, 8, 1, 2, 5, 3), (4, 4, 0, 0, 1, 1), (64, 64, 0, 0, 63, 63)]
        {
            let tw = align4(lw);
            let stride = w as usize * 16 + 16;
            let src = bytes(stride * h as usize, lw + w);
            let plane = (tw * align4(lh) * PLANE_BPP) as usize;
            let mut level = std::vec![0u8; plane * 2];
            tile_rect_planes(&mut level, plane, tw, &src, stride, x, y, w, h);
            /* each plane is the 8-byte tile of its half */
            let (mut rg, mut ba) = (std::vec![0u8; plane], std::vec![0u8; plane]);
            let (mut srg, mut sba) = (std::vec![0u8; (w * h * 8) as usize], std::vec![0u8; (w * h * 8) as usize]);
            for r in 0..h as usize {
                for c in 0..w as usize {
                    let s = r * stride + c * 16;
                    srg[(r * w as usize + c) * 8..][..8].copy_from_slice(&src[s..s + 8]);
                    sba[(r * w as usize + c) * 8..][..8].copy_from_slice(&src[s + 8..s + 16]);
                }
            }
            tile_by_texel(&mut rg, tw, &srg, w as usize * 8, (x, y, w, h), 8);
            tile_by_texel(&mut ba, tw, &sba, w as usize * 8, (x, y, w, h), 8);
            assert_eq!(level[..plane], rg[..], "{lw}x{lh} plane 0");
            assert_eq!(level[plane..], ba[..], "{lw}x{lh} plane 1");
            let mut back = std::vec![0u8; stride * h as usize];
            untile_rect_planes(&mut back, stride, &level, plane, tw, x, y, w, h);
            for r in 0..h as usize {
                let row = r * stride..r * stride + w as usize * 16;
                assert_eq!(back[row.clone()], src[row], "{lw}x{lh} row {r}");
            }
        }
    }

    #[test]
    fn layer_addressing_follows_the_chain_layouts() {
        let (off, total) = tiled_layout(8, 8, 6, 3, 4);
        assert_eq!(off[0], 0);
        assert_eq!(stack_layer_offset(off[1], 2, level_dims(8, 8, 1), 4), off[1] + 2 * 4 * 4 * 4);
        assert!(stack_layer_offset(off[2], 5, level_dims(8, 8, 2), 4) + 4 * 4 * 4 <= total);
        let (voff, _) = volume_tiled_layout(8, 8, 4, 3, 1);
        /* a 1-byte 8x8 slice is 64 bytes; level 1 is 4x4 = 16 bytes, padded to 64 */
        assert_eq!(volume_slice_offset(voff[1], 1, level_dims(8, 8, 1), 1), voff[1] + 64);
        assert_eq!(plane1_offset((8, 8), 6), 8 * 8 * 8 * 6);
    }

    #[test]
    #[should_panic]
    fn a_rectangle_outside_the_level_panics() {
        let mut level = std::vec![0u8; 16];
        tile_rect(&mut level, 4, &[0u8; 64], 8, 2, 0, 3, 1, 1);
    }
}
