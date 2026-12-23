// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2012-2015 Etnaviv Project
// The MIT part is derived from Mesa 26.2.1: the level layout is setup_miptree in
// etnaviv_resource.c and the second plane's offset etna_resource_level_second_plane_offset in
// etnaviv_resource.h, both in src/gallium/drivers/etnaviv/ (Copyright (c) 2012-2015 Etnaviv
// Project). The upstream part stays under its licence (LICENSES/MIT.txt); our changes are
// Apache-2.0.
//! The storage layout of a GC7000 texture this back end owns: one TILED
//! resource with no linear copy, as Mesa's etnaviv keeps a sampler resource
//! (issue #24, docs/notes/gc-tiled-storage.md sections 1, 4 and 5).
//!
//! [`owned_layout`] is Mesa's `setup_miptree` (etnaviv_resource.c:311-345)
//! for one texture: level `l` is `w_l x h_l` texels padded to
//! `align(w_l, pad_x) x align(h_l, 4)`, its row pitch `padded_w * bpp`, its
//! layer stride `pitch * padded_h`; a cube has 6 layers and a 2D array its
//! layers at every level, a 3D level holds `max(depth >> l, 1)` slices, and
//! the next level starts `align(size_l, 64) * depth_l` on, `size_l` being
//! the level's layers times its layer stride. `pad_x` is 16 (Mesa's
//! `rs_align` padding, HALIGN SIXTEEN, the design's layout) or 4 (the 4x4 /
//! HALIGN FOUR fallback the note names, which is today's tiled twin's).
//!
//! A 128-bit level is laid out as its G32R32 twin's (Mesa's
//! `translate_format_128bit_to_64bit`): pitch and layer stride of 8-byte
//! texels, the level twice that size, plane 0 every layer's R,G halves and
//! plane 1 the B,A halves from [`Layout::second_plane_offset`]. A texture of
//! 8-byte or 16-byte texels starts on a page ([`Layout::align`] 4096), every
//! other on 64 bytes.
//!
//! [`write_rect`] and [`read_rect`] move a rectangle of one layer (cube
//! face, array layer or 3D slice) of one level between a linear buffer and
//! the storage, through [`super::tiled_texels`]; the bytes outside the
//! rectangle stay as they are. Pure functions over byte slices, no `unsafe`;
//! a rectangle or a buffer out of bounds panics.
//!
//! Nothing calls this module yet: the hooks of item gl-texel-hooks and the
//! allocation of item tiled-alloc-upload will.

use super::tiled_texels::{tile_rect, tile_rect_planes, untile_rect, untile_rect_planes, PLANE_BPP};

/// Levels a [`Layout`] holds at most (the GL core's chains hold 13).
pub const MAX_LEVELS: usize = 16;

/// Where a level starts: a 64-byte boundary from the base (Mesa's
/// `ETNA_PE_ALIGNMENT`, `GC_TEXDESC_LOD_ALIGN`), so the PE can render into it.
pub const LEVEL_ALIGN: u64 = 64;

/// The base of a texture of 8-byte or 16-byte texels: a page. The texture
/// unit misread a LINEAR RGBA16F texture off a page (`tiled_copy.rs`
/// `wide_texels`); the owned layout keeps every wide texture on one.
pub const WIDE_BASE_ALIGN: u32 = 4096;

/// The base of every other texture: a level's alignment.
pub const BASE_ALIGN: u32 = LEVEL_ALIGN as u32;

/// The texture's target, as far as the layout cares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// One layer at every level.
    Tex2D,
    /// Six faces at every level, in GL's face order.
    Cube,
    /// The array's layers at every level.
    Array2D,
    /// `max(depth >> l, 1)` slices at level `l`.
    Tex3D,
}

/// One level of a [`Layout`]. Byte quantities of a 128-bit level are those
/// of one 8-byte plane, except `size`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Level {
    /// Bytes from the base to the level's first layer (a multiple of 64).
    pub off: u32,
    /// The level's size in texels (`max(w >> l, 1)`, `max(h >> l, 1)`).
    pub width: u32,
    pub height: u32,
    /// The size the tiles cover: `align(width, pad_x)`, `align(height, 4)`.
    pub padded_width: u32,
    pub padded_height: u32,
    /// Bytes of one padded row of texels (`padded_width * bpp`; 8 bytes a
    /// texel for a 128-bit level): the PE and RS stride of the level.
    pub pitch: u32,
    /// Bytes from one layer (face, array layer, slice) of the level to the
    /// next: `pitch * padded_height`.
    pub layer_stride: u32,
    /// Layers of the level: 1, 6 for a cube, the array's layer count, or a
    /// 3D level's slices (`max(depth >> l, 1)`).
    pub layers: u32,
    /// Mesa's `mip->size`: one slice's worth of the level (all layers of a
    /// cube or an array, one slice of a 3D level), doubled for 128-bit.
    pub size: u32,
}

/// The layout of an owned texture: bytes and base alignment to allocate and
/// every level's place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub kind: Kind,
    /// Bytes a texel takes in the texture's format: 1, 2, 4, 8 or 16.
    pub bpp: u32,
    /// The horizontal padding of every level: 16 or 4.
    pub pad_x: u32,
    /// Bytes the storage takes.
    pub bytes: u32,
    /// The alignment of the storage's base: [`WIDE_BASE_ALIGN`] for 8-byte
    /// and 16-byte texels, [`BASE_ALIGN`] otherwise.
    pub align: u32,
    /// Levels in `level`, from 1 to [`MAX_LEVELS`].
    pub levels: u8,
    pub level: [Level; MAX_LEVELS],
}

impl Layout {
    /// Bytes a texel takes in one plane of the storage: `bpp`, or 8 for a
    /// 128-bit texture.
    pub const fn plane_bpp(&self) -> u32 {
        if self.bpp == 16 {
            PLANE_BPP
        } else {
            self.bpp
        }
    }

    /// Where level `level`'s second (B,A) plane starts, from the level's
    /// start: half the level (Mesa's `etna_resource_level_second_plane_offset`,
    /// `size * depth / 2`, etnaviv_resource.h:91-94), so after plane 0's
    /// `layers` layers. `None` for a texture that is not 128-bit.
    pub fn second_plane_offset(&self, level: u8) -> Option<u32> {
        let lv = self.level_at(level);
        (self.bpp == 16).then_some(lv.layer_stride * lv.layers)
    }

    /// Bytes from the base to layer `layer` of level `level` (plane 0 of a
    /// 128-bit level).
    pub fn layer_offset(&self, level: u8, layer: u32) -> usize {
        let lv = self.level_at(level);
        assert!(layer < lv.layers, "layer {layer} of a level of {} layers", lv.layers);
        lv.off as usize + layer as usize * lv.layer_stride as usize
    }

    fn level_at(&self, level: u8) -> &Level {
        assert!(level < self.levels, "level {level} of a {}-level layout", self.levels);
        &self.level[level as usize]
    }
}

const fn align_up(v: u64, a: u64) -> u64 {
    v.div_ceil(a) * a
}

/// The layout of an owned texture of `kind`, `bpp` bytes a texel (1, 2, 4,
/// 8 or 16), `w x h` texels at level 0, `levels` levels and `pad_x` (16 or
/// 4) horizontal padding. `layers` is the array's layer count of an
/// [`Kind::Array2D`] and the depth of a [`Kind::Tex3D`]; a [`Kind::Tex2D`]
/// has 1 and a [`Kind::Cube`] 6, whatever `layers` says. `None` when an
/// argument is outside those sets (a zero size, no level, more than
/// [`MAX_LEVELS`]) or the storage would not fit 32 bits.
pub fn owned_layout(kind: Kind, bpp: u32, w: u32, h: u32, layers: u32, levels: u8, pad_x: u32) -> Option<Layout> {
    if !matches!(bpp, 1 | 2 | 4 | 8 | 16)
        || !matches!(pad_x, 4 | 16)
        || w == 0
        || h == 0
        || levels == 0
        || levels as usize > MAX_LEVELS
    {
        return None;
    }
    let (array_size, depth) = match kind {
        Kind::Tex2D => (1, 1),
        Kind::Cube => (6, 1),
        Kind::Array2D => (layers, 1),
        Kind::Tex3D => (1, layers),
    };
    if array_size == 0 || depth == 0 {
        return None;
    }
    let plane_bpp = if bpp == 16 { PLANE_BPP } else { bpp } as u64;
    let mut level = [Level::default(); MAX_LEVELS];
    let mut at = 0u64;
    for (l, lv) in level.iter_mut().enumerate().take(levels as usize) {
        let lw = (w >> l).max(1);
        let lh = (h >> l).max(1);
        let ld = (depth >> l).max(1);
        let pw = align_up(lw as u64, pad_x as u64);
        let ph = align_up(lh as u64, 4);
        let pitch = pw * plane_bpp;
        let layer_stride = pitch * ph;
        let size = array_size as u64 * layer_stride * if bpp == 16 { 2 } else { 1 };
        *lv = Level {
            off: u32::try_from(at).ok()?,
            width: lw,
            height: lh,
            padded_width: pw as u32,
            padded_height: ph as u32,
            pitch: u32::try_from(pitch).ok()?,
            layer_stride: u32::try_from(layer_stride).ok()?,
            layers: if kind == Kind::Tex3D { ld } else { array_size },
            size: u32::try_from(size).ok()?,
        };
        /* align levels to 64 bytes to be able to render to them */
        at += align_up(size, LEVEL_ALIGN) * ld as u64;
    }
    Some(Layout {
        kind,
        bpp,
        pad_x,
        bytes: u32::try_from(at).ok()?,
        align: if bpp >= 8 { WIDE_BASE_ALIGN } else { BASE_ALIGN },
        levels,
        level,
    })
}

/// Check a rectangle of layer `layer` of level `level` and return the level.
fn check(layout: &Layout, storage_len: usize, level: u8, layer: u32, rect: (u32, u32, u32, u32)) -> &Level {
    let (x, y, w, h) = rect;
    let lv = layout.level_at(level);
    assert!(layer < lv.layers, "layer {layer} of a level of {} layers", lv.layers);
    assert!(
        x.checked_add(w).is_some_and(|e| e <= lv.width) && y.checked_add(h).is_some_and(|e| e <= lv.height),
        "rectangle {w}x{h}+{x}+{y} is outside the {}x{} level",
        lv.width,
        lv.height
    );
    assert!(storage_len >= layout.bytes as usize, "storage of {storage_len} bytes for a {}-byte layout", layout.bytes);
    lv
}

/// Write the rectangle (`x`, `y`, `w`, `h`) of layer `layer` of level
/// `level` from `src`, whose row `r` starts at `r * src_pitch` and holds `w`
/// texels of `layout.bpp` bytes. A 128-bit texel's bytes 0-7 (R,G) go to
/// plane 0, bytes 8-15 (B,A) to plane 1. The bytes of `storage` outside the
/// rectangle are left as they are. Panics when the rectangle is outside the
/// level or a slice is too short.
#[allow(clippy::too_many_arguments)]
pub fn write_rect(
    layout: &Layout,
    storage: &mut [u8],
    level: u8,
    layer: u32,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    src: &[u8],
    src_pitch: usize,
) {
    let lv = *check(layout, storage.len(), level, layer, (x, y, w, h));
    if w == 0 || h == 0 {
        return;
    }
    let start = layout.layer_offset(level, layer);
    let dst = &mut storage[start..layout.bytes as usize];
    match layout.second_plane_offset(level) {
        Some(p1) => tile_rect_planes(dst, p1 as usize, lv.padded_width, src, src_pitch, x, y, w, h),
        None => tile_rect(dst, lv.padded_width, src, src_pitch, x, y, w, h, layout.bpp),
    }
}

/// Read the rectangle (`x`, `y`, `w`, `h`) of layer `layer` of level
/// `level` into `dst`, row `r` at `r * dst_pitch`, texels of `layout.bpp`
/// bytes (a 128-bit texel put together from its two planes). Bytes of `dst`
/// outside the rectangle's rows are left as they are. Panics as
/// [`write_rect`] does.
#[allow(clippy::too_many_arguments)]
pub fn read_rect(
    layout: &Layout,
    storage: &[u8],
    level: u8,
    layer: u32,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    dst: &mut [u8],
    dst_pitch: usize,
) {
    let lv = *check(layout, storage.len(), level, layer, (x, y, w, h));
    if w == 0 || h == 0 {
        return;
    }
    let start = layout.layer_offset(level, layer);
    let src = &storage[start..layout.bytes as usize];
    match layout.second_plane_offset(level) {
        Some(p1) => untile_rect_planes(dst, dst_pitch, src, p1 as usize, lv.padded_width, x, y, w, h),
        None => untile_rect(dst, dst_pitch, src, lv.padded_width, x, y, w, h, layout.bpp),
    }
}
