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
//! HALIGN FOUR fallback the note names).
//!
//! A 128-bit level is laid out as its G32R32 twin's (Mesa's
//! `translate_format_128bit_to_64bit`): pitch and layer stride of 8-byte
//! texels, the level twice that size, plane 0 every layer's R,G halves and
//! plane 1 the B,A halves from [`Layout::second_plane_offset`]. A texture of
//! 8-byte or 16-byte texels starts on a page ([`Layout::align`] 4096), a
//! SUPER_TILED one too ([`SUPER_BASE_ALIGN`]), every other on 64 bytes.
//!
//! [`write_rect`] and [`read_rect`] move a rectangle of one layer (cube
//! face, array layer or 3D slice) of one level between a linear buffer and
//! the storage, through [`super::tiled_texels`]; the bytes outside the
//! rectangle stay as they are. Pure functions over byte slices;
//! a rectangle or a buffer out of bounds panics. The only `unsafe` is the
//! word load and the word store of the depth functions ([`load_word`],
//! [`store_word`]).
//!
//! [`layout_of`] says which textures are owned (steps A and B of the
//! note's section 1) and lays one out at [`PAD_X`]; the GL core asks it through
//! the `owned_layout` hook (hooks.rs) and moves an owned texture's texels
//! through `write_texels` and `read_texels`, which are [`write_rect`] and
//! [`read_rect`] on the storage; the descriptor of an owned binding is
//! [`super::owned_desc`]'s. There is no linear copy and no tiled twin of it.
//!
//! A depth texture's storage ([`depth_layout`], `GLES_TEXFMT_D24S8`) is
//! Mesa's SUPER_TILED D24S8 resource: `setup_miptree` with `paddingX =
//! paddingY = 64` (etnaviv_resource.c:311-343) and 4 bytes a texel, so
//! level `l` is padded to `align(w_l, 64) x align(h_l, 64)`, its pitch
//! `align(w_l, 64) * 4`, its layer stride `pitch * align(h_l, 64)`, and the
//! next level starts `align(layers * layer_stride, 64)` on; the base is on
//! a page ([`SUPER_BASE_ALIGN`]), so every level and layer is. A texel is where
//! the pixel engine writes it ([`super::layout::depth_offset`], 64x64
//! super-tiles of 4x4 tiles in [`super::layout::DEPTH_SUPER_ORDER`]);
//! [`write_depth_rect`] and [`read_depth_rect`] move the GL core's R32F
//! depth and its stencil bytes in and out of the D24S8 words
//! ([`TexelAspect`]). The GL core asks for it for every depth or
//! depth-stencil 2D texture, cube and 2D array (`gl::texture::owned_question`)
//! and binds such a texture as `GLES_TEXBIND_OWNED_DEPTH`.
//!
//! A multisampled depth or stencil image (a 4x renderbuffer, a 4x window's
//! depth) is the same layout asked for at twice the width and height: Mesa
//! lays a multisampled resource's level out at `width * xscale` x
//! `height * yscale` texels in its own allocation (`setup_miptree`'s
//! `msaa_xscale`, `msaa_yscale`; `translate_samples_to_xyscale` gives 2 x 2
//! for 4 samples). A pixel's four samples are the 2 x 2 block of texels at
//! (2x, 2y), the top-left one its first sample; the pixel engine draws into
//! it in place (`backend::owned_depth`), and the GL core reads sample 0 and
//! writes all four through the same rectangle functions
//! (gl/framebuffer.rs `ms_depth_scale`, `owned_read`, `owned_write`).
//!
//! Every build owns these textures: the hook in `crate::backend` gives the
//! answer whenever the installed table is the GC7000's (a host test on a
//! stand-in table keeps the linear chain). There is no switch.

use super::layout::{self as surf, SUPER_TILE};
use super::tiled_texels::{tile_rect, tile_rect_planes, untile_rect, untile_rect_planes, PLANE_BPP};
use crate::backend::{gles_texfmt_bytes, GlesTextureBind, TexelAspect, GLES_TEXBIND_OWNED_DEPTH, GLES_TEXFMT_D24S8};

/// The horizontal padding of every level of an owned texture: 16, Mesa's
/// `rs_align` TILED layout, sampled under HALIGN SIXTEEN. The one place that
/// says so: 4 here is the note's fallback (4x4, HALIGN FOUR) should the board refute the layer step of a layered chain under
/// SIXTEEN, which no record shows yet.
pub const PAD_X: u32 = 16;

/// The layout of a texture of GL type `type_` (`GLES_TEXTYPE_*`), storage
/// format `texfmt` (`GLES_TEXFMT_*`), `w x h` at level 0, `layers` (an
/// array's layers, a 3D texture's depth) and `levels` levels, when its
/// storage is one this back end owns; `None` for every other texture, whose
/// storage stays the GL core's linear chain. Steps A and B of
/// docs/notes/gc-tiled-storage.md section 1, Mesa's rule: every 2D texture,
/// cube, 2D array and 3D texture of an uncompressed colour format. A 2D
/// texture the vertex stage samples is therefore read from its own tiles
/// (the vertex stage reads no linear texture), with no tiled copy made per
/// draw (docs/notes/gc-terrain-tiled-copy.md).
///
/// Not owned: a block format. A `GLES_TEXFMT_R32F` texture is owned like
/// any other colour texture: a GL_R32F colour cube, 2D array or 2D texture
/// is one TILED resource (and a vertex stage samples it from there). R32F is also the class the GL core stores every depth
/// texture in; the question cannot tell the two apart, and need not: the
/// GL core asks about a depth or depth-stencil texture as
/// `GLES_TEXFMT_D24S8` (`gl::texture::owned_layout_of`), below.
///
/// The answer reads only its arguments, so it is the same for the
/// texture's whole life: [`bind_layout`] and the hooks
/// ask it again for a texture that was laid out by it.
///
/// `GLES_TEXFMT_D24S8` is the question for a depth texture: its
/// [`depth_layout`] (a 2D texture, a cube or a 2D array; no 3D texture).
pub fn layout_of(type_: u8, texfmt: u8, w: u32, h: u32, layers: u32, levels: u8) -> Option<Layout> {
    let kind = super::owned_desc::kind_of(type_)?;
    if texfmt == GLES_TEXFMT_D24S8 {
        return depth_layout(kind, w, h, layers, levels);
    }
    if super::texture::is_block_format(texfmt) {
        return None;
    }
    owned_layout(kind, gles_texfmt_bytes(texfmt), w, h, layers, levels, PAD_X)
}

/// The layout of the storage binding `b` names, laid out by [`layout_of`]
/// with `levels` levels (`b.owned` is the GL core's word that it was:
/// `GLES_TEXBIND_OWNED_DEPTH` a depth texture's, asked as
/// `GLES_TEXFMT_D24S8` whatever `b.format` says).
/// A level's place does not depend on the levels after it, so any `levels`
/// up to the texture's own gives those levels where the storage has them.
pub fn bind_layout(b: &GlesTextureBind, levels: u8) -> Option<Layout> {
    let texfmt = if b.owned == GLES_TEXBIND_OWNED_DEPTH { GLES_TEXFMT_D24S8 } else { b.format };
    layout_of(b.type_, texfmt, b.width, b.height, u32::from(b.layers.max(1)), levels)
}

/// The horizontal and vertical padding of a SUPER_TILED level: one 64x64
/// super-tile (Mesa's `etna_layout_multiple` for ETNA_LAYOUT_SUPER_TILED).
pub const SUPER_PAD: u32 = SUPER_TILE;

/// The layout of an owned depth texture: Mesa's SUPER_TILED D24S8
/// resource, [`owned_layout`] at 4 bytes a texel and [`SUPER_PAD`] (64x64
/// padding). A 2D texture, a cube or a 2D array (`layers` its layers);
/// `None` for a 3D texture, which has no depth format.
pub fn depth_layout(kind: Kind, w: u32, h: u32, layers: u32, levels: u8) -> Option<Layout> {
    if kind == Kind::Tex3D {
        return None;
    }
    owned_layout(kind, 4, w, h, layers, levels, SUPER_PAD)
}

/// Levels a [`Layout`] holds at most (the GL core's chains hold 13).
pub const MAX_LEVELS: usize = 16;

/// Where a level starts: a 64-byte boundary from the base (Mesa's
/// `ETNA_PE_ALIGNMENT`, `GC_TEXDESC_LOD_ALIGN`), so the PE can render into it.
pub const LEVEL_ALIGN: u64 = 64;

/// The base of a texture of 8-byte or 16-byte texels: a page. The texture
/// unit misread a LINEAR RGBA16F texture off a page (gl_test 44's probes on
/// the i.MX8MP); the owned layout keeps every wide texture on one.
pub const WIDE_BASE_ALIGN: u32 = 4096;

/// The base of a SUPER_TILED (depth) layout: a page, where Mesa's etnaviv
/// has every super-tiled surface (a resource is a buffer object of its own,
/// and a super-tiled level or layer is a multiple of 64x64 texels, 16 KiB,
/// from it; here too, since [`owned_layout`] steps by whole layers). Not 64
/// bytes: the rasteriser's early depth test and the pixel engine's late
/// depth/stencil stage place a pixel at different bytes of a super-tiled
/// surface whose base is 64 bytes off a 128-byte boundary, so depth one of
/// them wrote was read wrongly by the other. Measured on the Armadillo-X2
/// (GC7000UL), dEQP-GLES3 fbo.render: with a 64-byte base exactly the cases
/// whose depth image started at 64 modulo 128 and used both stages failed
/// their image comparison; they pass with early depth off, with a 128-byte
/// base and with a page (issue #24, tests/gc_owned_depth_pictures.rs).
pub const SUPER_BASE_ALIGN: u32 = 4096;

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
    /// The size the tiles cover: `align(width, pad_x)`, `align(height, 4)`
    /// (`align(height, 64)` in a super-tiled layout).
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
    /// The horizontal padding of every level: 16 or 4, or [`SUPER_PAD`]
    /// for a SUPER_TILED layout ([`Layout::is_super_tiled`]).
    pub pad_x: u32,
    /// Bytes the storage takes.
    pub bytes: u32,
    /// The alignment of the storage's base: [`WIDE_BASE_ALIGN`] for 8-byte
    /// and 16-byte texels, [`SUPER_BASE_ALIGN`] for a SUPER_TILED layout,
    /// [`BASE_ALIGN`] otherwise.
    pub align: u32,
    /// Levels in `level`, from 1 to [`MAX_LEVELS`].
    pub levels: u8,
    pub level: [Level; MAX_LEVELS],
}

impl Layout {
    /// Is the storage SUPER_TILED (64x64 super-tiles of 4x4 tiles, texels
    /// at [`super::layout::depth_offset`]) rather than 4x4 TILED?
    pub const fn is_super_tiled(&self) -> bool {
        self.pad_x == SUPER_PAD
    }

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
/// 4) horizontal padding; or a SUPER_TILED layout, `pad_x` [`SUPER_PAD`]
/// and the height padded to 64 too, of 1, 2, 4 or 8 bytes a texel
/// ([`depth_layout`]'s). `layers` is the array's layer count of an
/// [`Kind::Array2D`] and the depth of a [`Kind::Tex3D`]; a [`Kind::Tex2D`]
/// has 1 and a [`Kind::Cube`] 6, whatever `layers` says. `None` when an
/// argument is outside those sets (a zero size, no level, more than
/// [`MAX_LEVELS`]) or the storage would not fit 32 bits.
pub fn owned_layout(kind: Kind, bpp: u32, w: u32, h: u32, layers: u32, levels: u8, pad_x: u32) -> Option<Layout> {
    if !matches!(bpp, 1 | 2 | 4 | 8 | 16)
        || !matches!(pad_x, 4 | 16 | SUPER_PAD)
        || (pad_x == SUPER_PAD && bpp == 16)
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
        let ph = align_up(lh as u64, if pad_x == SUPER_PAD { SUPER_PAD as u64 } else { 4 });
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
        align: if bpp >= 8 {
            WIDE_BASE_ALIGN
        } else if pad_x == SUPER_PAD {
            SUPER_BASE_ALIGN
        } else {
            BASE_ALIGN
        },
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
    if layout.is_super_tiled() {
        let bpp = layout.bpp as usize;
        for_super_texels(layout, &lv, x, y, w, h, |at, i, j| {
            let from = j as usize * src_pitch + i as usize * bpp;
            dst[at..at + bpp].copy_from_slice(&src[from..from + bpp]);
        });
        return;
    }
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
    if layout.is_super_tiled() {
        let bpp = layout.bpp as usize;
        for_super_texels(layout, &lv, x, y, w, h, |at, i, j| {
            let to = j as usize * dst_pitch + i as usize * bpp;
            dst[to..to + bpp].copy_from_slice(&src[at..at + bpp]);
        });
        return;
    }
    match layout.second_plane_offset(level) {
        Some(p1) => untile_rect_planes(dst, dst_pitch, src, p1 as usize, lv.padded_width, x, y, w, h),
        None => untile_rect(dst, dst_pitch, src, lv.padded_width, x, y, w, h, layout.bpp),
    }
}

/// The bytes of a layer [`write_rect`] writes and [`read_rect`] reads for
/// the rectangle (`x`, `y`, `w`, `h`) of level `level`, as (offset from the
/// layer's start, length): the tiles of the rectangle's one row of tiles, or
/// every tile of the rows of tiles it spans. For the cache flush and
/// invalidate around the two; a 128-bit level has the same range in each
/// plane. (0, 0) for an empty rectangle. Panics when the level is not one of
/// the layout's.
pub fn touched(layout: &Layout, level: u8, x: u32, y: u32, w: u32, h: u32) -> (usize, usize) {
    let lv = layout.level_at(level);
    if w == 0 || h == 0 {
        return (0, 0);
    }
    if layout.is_super_tiled() {
        /* a row of super-tiles is 64 padded rows; a super-tile 64x64 texels */
        let tile = (SUPER_TILE * SUPER_TILE * layout.bpp) as usize;
        let tile_row = lv.pitch as usize * SUPER_TILE as usize;
        let (ty0, ty1) = ((y / SUPER_TILE) as usize, ((y + h - 1) / SUPER_TILE) as usize);
        let (start, end) = if ty0 == ty1 {
            let (tx0, tx1) = ((x / SUPER_TILE) as usize, ((x + w - 1) / SUPER_TILE) as usize);
            (ty0 * tile_row + tx0 * tile, ty0 * tile_row + (tx1 + 1) * tile)
        } else {
            (ty0 * tile_row, (ty1 + 1) * tile_row)
        };
        return (start, end.min(lv.layer_stride as usize) - start);
    }
    let tile = 16 * layout.plane_bpp() as usize;
    let tile_row = (lv.padded_width / 4) as usize * tile;
    let (ty0, ty1) = ((y / 4) as usize, ((y + h - 1) / 4) as usize);
    let (start, end) = if ty0 == ty1 {
        (ty0 * tile_row + (x / 4) as usize * tile, ty0 * tile_row + ((x + w - 1) / 4 + 1) as usize * tile)
    } else {
        (ty0 * tile_row, (ty1 + 1) * tile_row)
    };
    (start, end.min(lv.layer_stride as usize) - start)
}

/// Call `f(at, i, j)` for texel (`x + i`, `y + j`) of every row `j < h`
/// and column `i < w` of a SUPER_TILED level, `at` its byte offset from the
/// layer's start ([`super::layout::depth_offset`] at the level's pitch).
#[allow(clippy::too_many_arguments)]
fn for_super_texels(layout: &Layout, lv: &Level, x: u32, y: u32, w: u32, h: u32, mut f: impl FnMut(usize, u32, u32)) {
    for j in 0..h {
        for i in 0..w {
            f(surf::depth_offset(surf::Layout::SuperTiled, x + i, y + j, layout.bpp, lv.pitch), i, j);
        }
    }
}

/// Bytes one texel of [`TexelAspect`] `aspect` takes on the GL core's side
/// of [`write_depth_rect`] and [`read_depth_rect`]: 4 (an `f32` depth), 1
/// (a stencil byte) or 8 (both, `FLOAT_32_UNSIGNED_INT_24_8_REV`).
pub const fn depth_texel_bytes(aspect: TexelAspect) -> u32 {
    match aspect {
        TexelAspect::Depth => 4,
        TexelAspect::Stencil => 1,
        TexelAspect::Both => 8,
    }
}

/// The 24-bit unsigned normalised depth of `z`, rounded to nearest as GLES
/// 3.0 converts a float to a fixed-point format (`z * 0xffffff + 0.5`,
/// truncated; Mesa's clear path rounds too), with `z` clamped to [0, 1] first and NaN read as 0 (GL clamps a
/// depth written to a fixed-point format).
pub fn z24_of(z: f32) -> u32 {
    let z = if z.is_nan() { 0.0 } else { z.clamp(0.0, 1.0) };
    ((z as f64 * f64::from(0xff_ffffu32) + 0.5) as u32).min(0xff_ffff)
}

/// The depth a 24-bit unsigned normalised value stands for: Mesa's
/// `z24_unorm_to_z32_float` (u_format_zs.c:91-96).
pub fn z32_of(z24: u32) -> f32 {
    ((z24 & 0xff_ffff) as f64 * (1.0 / f64::from(0xff_ffffu32))) as f32
}

/// Check a depth rectangle and return the level: as [`write_rect`] checks,
/// and the layout a depth one ([`depth_layout`]).
fn check_depth(layout: &Layout, storage_len: usize, level: u8, layer: u32, rect: (u32, u32, u32, u32)) -> Level {
    assert!(layout.is_super_tiled() && layout.bpp == 4, "not a D24S8 layout");
    *check(layout, storage_len, level, layer, rect)
}

/// The D24S8 word at byte `at` of `storage`, loaded with one 32-bit read:
/// the storage is GPU memory the CPU does not cache, where each load is a
/// bus read, and a word put together from the slice's bytes is four of them
/// on a strict-alignment target. Panics when the word is not inside
/// `storage` or not on 4 bytes (the storage and every level, layer and
/// texel offset in it are, [`depth_layout`]).
#[inline(always)]
fn load_word(storage: &[u8], at: usize) -> u32 {
    let word = storage[at..at + 4].as_ptr().cast::<u32>();
    assert!(word.is_aligned(), "a D24S8 word off a 4-byte boundary");
    // SAFETY: the 4 bytes are inside `storage` (the slice above), borrowed
    // for the read, and `word` is aligned for a `u32`.
    u32::from_le(unsafe { word.read() })
}

/// Store the D24S8 word `value` at byte `at` of `storage` with one 32-bit
/// write: on GPU memory the CPU does not cache, a word stored as the
/// slice's bytes is four bus writes on a strict-alignment target. Panics
/// when the word is not inside `storage` or not on 4 bytes, as
/// [`load_word`] does.
#[inline(always)]
fn store_word(storage: &mut [u8], at: usize, value: u32) {
    let word = storage[at..at + 4].as_mut_ptr().cast::<u32>();
    assert!(word.is_aligned(), "a D24S8 word off a 4-byte boundary");
    // SAFETY: the 4 bytes are inside `storage` (the slice above), borrowed
    // mutably for the write, and `word` is aligned for a `u32`.
    unsafe { word.write(value.to_le()) }
}

/// Write the rectangle (`x`, `y`, `w`, `h`) of layer `layer` of level
/// `level` of a depth texture ([`depth_layout`]) from `src`, row `r` at
/// `r * src_pitch`, `w` texels of [`depth_texel_bytes`]`(aspect)` bytes in
/// the GL core's form ([`TexelAspect`]). Each D24S8 word (Mesa's
/// `S8_UINT_Z24_UNORM`: stencil in bits 0-7, depth in 8-31) takes the
/// depth ([`z24_of`]) or the stencil the aspect names and keeps the other.
/// Panics as [`write_rect`] does.
#[allow(clippy::too_many_arguments)]
pub fn write_depth_rect(
    layout: &Layout,
    storage: &mut [u8],
    level: u8,
    layer: u32,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    aspect: TexelAspect,
    src: &[u8],
    src_pitch: usize,
) {
    let lv = check_depth(layout, storage.len(), level, layer, (x, y, w, h));
    let start = layout.layer_offset(level, layer);
    let tb = depth_texel_bytes(aspect) as usize;
    let dst = &mut storage[start..layout.bytes as usize];
    for_super_texels(layout, &lv, x, y, w, h, |at, i, j| {
        let from = j as usize * src_pitch + i as usize * tb;
        let t = &src[from..from + tb];
        let word = load_word(dst, at);
        let f = |b: &[u8]| f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        let word = match aspect {
            TexelAspect::Depth => z24_of(f(t)) << 8 | (word & 0xff),
            TexelAspect::Stencil => (word & !0xff) | u32::from(t[0]),
            TexelAspect::Both => z24_of(f(t)) << 8 | u32::from(t[4]),
        };
        store_word(dst, at, word);
    });
}

/// Read the rectangle (`x`, `y`, `w`, `h`) of layer `layer` of level
/// `level` of a depth texture ([`depth_layout`]) into `dst`, row `r` at
/// `r * dst_pitch`, in the GL core's form of `aspect` ([`TexelAspect`]:
/// the depth as [`z32_of`] gives it, the stencil byte, or both). Bytes of
/// `dst` outside the texels are left as they are. Panics as
/// [`read_rect`] does.
#[allow(clippy::too_many_arguments)]
pub fn read_depth_rect(
    layout: &Layout,
    storage: &[u8],
    level: u8,
    layer: u32,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    aspect: TexelAspect,
    dst: &mut [u8],
    dst_pitch: usize,
) {
    let lv = check_depth(layout, storage.len(), level, layer, (x, y, w, h));
    let start = layout.layer_offset(level, layer);
    let tb = depth_texel_bytes(aspect) as usize;
    let src = &storage[start..layout.bytes as usize];
    for_super_texels(layout, &lv, x, y, w, h, |at, i, j| {
        let to = j as usize * dst_pitch + i as usize * tb;
        let word = load_word(src, at);
        let t = &mut dst[to..to + tb];
        match aspect {
            TexelAspect::Depth => t.copy_from_slice(&z32_of(word >> 8).to_le_bytes()),
            TexelAspect::Stencil => t[0] = word as u8,
            TexelAspect::Both => {
                t[..4].copy_from_slice(&z32_of(word >> 8).to_le_bytes());
                t[4..].copy_from_slice(&(word & 0xff).to_le_bytes());
            }
        }
    });
}

/// The byte offset of texel (`x`, `y`) of a window's depth and stencil
/// from the start of its storage: row-linear at the pitch of the D24S8
/// level `layout` ([`depth_layout`] of the window's size).
///
/// The storage is sized and aligned as a depth renderbuffer's, but the
/// pixel engine does not lay it out super-tiled: it has one switch for the
/// colour and the depth surface (`PE_LOGIC_OP` SINGLE_BUFFER; Mesa's
/// etnaviv_state.c:531-539 says the same), and a window's colour is linear,
/// which is SINGLE_BUFFER(1). Under it the depth surface is row-linear
/// whether or not `PE_DEPTH_CONFIG` says SUPER_TILED. Measured on the
/// Armadillo-X2 (i.MX 8M Plus, GC7000UL): after a quad drawn with the depth
/// test at ALWAYS into a 128x128 viewport of a 256x256 window, the quad's
/// depth was in exactly the viewport's 16384 words of the storage read
/// row-linear, and in 7168 of them read super-tiled, the other 9216 outside.
pub fn window_depth_offset(layout: &Layout, x: u32, y: u32) -> usize {
    surf::depth_offset(surf::Layout::Linear, x, y, layout.bpp, layout.level[0].pitch)
}

/// The bytes of a window's depth storage that [`write_window_depth_rect`]
/// writes and [`read_window_depth_rect`] reads for the rectangle (`x`, `y`,
/// `w`, `h`), as (offset, length): from its first texel to its last. (0, 0)
/// for an empty rectangle.
pub fn window_depth_touched(layout: &Layout, x: u32, y: u32, w: u32, h: u32) -> (usize, usize) {
    if w == 0 || h == 0 {
        return (0, 0);
    }
    let first = window_depth_offset(layout, x, y);
    (first, window_depth_offset(layout, x + w - 1, y + h - 1) + layout.bpp as usize - first)
}

/// [`write_depth_rect`] for a window's depth and stencil: the words where
/// [`window_depth_offset`] puts them.
#[allow(clippy::too_many_arguments)]
pub fn write_window_depth_rect(
    layout: &Layout,
    storage: &mut [u8],
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    aspect: TexelAspect,
    src: &[u8],
    src_pitch: usize,
) {
    check_depth(layout, storage.len(), 0, 0, (x, y, w, h));
    let tb = depth_texel_bytes(aspect) as usize;
    for j in 0..h {
        for i in 0..w {
            let at = window_depth_offset(layout, x + i, y + j);
            let from = j as usize * src_pitch + i as usize * tb;
            let t = &src[from..from + tb];
            let word = load_word(storage, at);
            let f = |b: &[u8]| f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
            let word = match aspect {
                TexelAspect::Depth => z24_of(f(t)) << 8 | (word & 0xff),
                TexelAspect::Stencil => (word & !0xff) | u32::from(t[0]),
                TexelAspect::Both => z24_of(f(t)) << 8 | u32::from(t[4]),
            };
            store_word(storage, at, word);
        }
    }
}

/// [`read_depth_rect`] for a window's depth and stencil: the words from
/// where [`window_depth_offset`] puts them.
#[allow(clippy::too_many_arguments)]
pub fn read_window_depth_rect(
    layout: &Layout,
    storage: &[u8],
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    aspect: TexelAspect,
    dst: &mut [u8],
    dst_pitch: usize,
) {
    check_depth(layout, storage.len(), 0, 0, (x, y, w, h));
    let tb = depth_texel_bytes(aspect) as usize;
    for j in 0..h {
        for i in 0..w {
            let at = window_depth_offset(layout, x + i, y + j);
            let to = j as usize * dst_pitch + i as usize * tb;
            let word = load_word(storage, at);
            let t = &mut dst[to..to + tb];
            match aspect {
                TexelAspect::Depth => t.copy_from_slice(&z32_of(word >> 8).to_le_bytes()),
                TexelAspect::Stencil => t[0] = word as u8,
                TexelAspect::Both => {
                    t[..4].copy_from_slice(&z32_of(word >> 8).to_le_bytes());
                    t[4..].copy_from_slice(&(word & 0xff).to_le_bytes());
                }
            }
        }
    }
}
