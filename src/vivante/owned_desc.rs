// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2012-2015 Etnaviv Project
// The MIT part is derived from Mesa 26.2.1: the words are etna_texture_desc_fill and the
// companion of a 128-bit view etna_update_sampler_source's descriptor copy, both in
// src/gallium/drivers/etnaviv/etnaviv_texture_desc.c (Copyright (c) 2012-2015 Etnaviv
// Project). The upstream part stays under its licence (LICENSES/MIT.txt); our changes are
// Apache-2.0.
//! The texture descriptor words of a binding whose storage this back end
//! owns as one TILED resource ([`super::owned`], issue #24,
//! docs/notes/gc-tiled-storage.md section 2 row 19).
//!
//! [`owned_descriptor`] is Mesa's `etna_texture_desc_fill`
//! (etnaviv_texture_desc.c:139-215) for a resource laid out by
//! [`super::owned::owned_layout`]:
//!
//! - CONFIG0, CONFIG1 and CONFIG2 are [`super::texture::format_words`] with
//!   TILED addressing (type, format, swizzle, TEXTURE_ARRAY, seamless cube,
//!   the integer sign: the same words a linear binding of the texture takes,
//!   but its addressing), and CONFIG1's HALIGN is SIXTEEN for a layout padded
//!   to 16 texels (Mesa's `rs_align` TILED resource, etnaviv_resource.c:382)
//!   and FOUR for one padded to 4.
//! - LINEAR_STRIDE is level 0's padded row (`levels[0].stride`) and SLICE
//!   level 0's layer stride (`levels[0].layer_stride`); for a 128-bit
//!   texture both are its 8-byte plane's, as Mesa's G32R32 twin's.
//! - SIZE, LOG_SIZE_EXT, VOLUME and 3D_CONFIG are the base level's
//!   (GL_TEXTURE_BASE_LEVEL, Mesa's `first_level`): its width and height, and
//!   its depth for a 3D texture (`max(depth >> base, 1)`), the layer count
//!   for a 2D array, 1 for a cube or a 2D texture. With base level 0 they are
//!   level 0's.
//! - BASELOD is BASELOD(base) | MAXLOD(min(last level the binding hands
//!   over, last level of the layout)).
//! - LOD_ADDR(l) is `base_gpu + level[l].off` for every level of the layout.
//!
//! An owned depth texture (`GLES_TEXBIND_OWNED_DEPTH`, the SUPER_TILED
//! D24S8 [`super::owned::depth_layout`]) is sampled as Mesa samples a depth
//! resource: CONFIG0's format TEXTURE_FORMAT_D24X8 in place of the
//! binding's R32F, swizzle (d, 0, 0, 1) or the luminance (d, d, d, 1), and
//! HALIGN SUPER_TILED; the levels are the storage's own (no compare copy).
//!
//! A 128-bit texture is sampled as two G32R32 planes: [`OwnedDesc::companion`]
//! is the same words with every level address moved by that level's
//! [`super::owned::Layout::second_plane_offset`] (etnaviv_texture_desc.c:
//! 404-415).
//!
//! ASTC0, which Mesa writes as 0x0c0c0c00 for every texture, stays 0 as in
//! [`super::texture`]'s own descriptors; the words are otherwise Mesa's.
//!
//! Pure: no state, no allocation. `texture.rs` `fill_descriptor` takes the
//! words for a binding the GL core marks owned (`GlesTextureBind::owned`).

use crate::backend::{
    gles_texfmt_bytes, GlesTextureBind, GLES_TEXBIND_OWNED_DEPTH, GLES_TEXTYPE_2D, GLES_TEXTYPE_2D_ARRAY,
    GLES_TEXTYPE_3D, GLES_TEXTYPE_CUBE,
};

use super::owned::{Kind, Layout, SUPER_PAD};
use super::regs::*;
use super::texture::{format_words_as, gc_texfmt, log2_fixp88};

/// The words of one texture descriptor, `GC_TEXDESC_BYTES` long.
pub type DescWords = [u32; GC_TEXDESC_BYTES / 4];

/// The descriptor of an owned binding, and the companion of a 128-bit one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OwnedDesc {
    /// The descriptor the binding's slot reads (plane 0 of a 128-bit one).
    pub words: DescWords,
    /// A 128-bit texture's second (B,A) plane: `words` with each level's
    /// address that level's second plane. `None` for every other texture.
    pub companion: Option<DescWords>,
}

/// The [`Kind`] of a GL texture type, or `None` for a type no owned layout
/// describes.
pub const fn kind_of(type_: u8) -> Option<Kind> {
    match type_ {
        GLES_TEXTYPE_2D => Some(Kind::Tex2D),
        GLES_TEXTYPE_CUBE => Some(Kind::Cube),
        GLES_TEXTYPE_2D_ARRAY => Some(Kind::Array2D),
        GLES_TEXTYPE_3D => Some(Kind::Tex3D),
        _ => None,
    }
}

/// The descriptor words of `t`, whose storage is `layout` at `base_gpu`.
///
/// `t` gives the format, the type, the swizzle and colour flags
/// (`format_words`), GL_TEXTURE_BASE_LEVEL (`base_level`) and the levels the
/// binding hands over (`mip_levels`); its `base_gpu`, `width`, `height`,
/// `layers`, `stride_texels` and `bytes` are not read: the layout and
/// `base_gpu` say where everything is.
///
/// `None` when the two do not describe one texture or the words cannot say
/// it: `t`'s type is not `layout.kind`, its format is a block format or
/// does not take `layout.bpp` bytes a texel, `base_gpu` is not on
/// `layout.align`, the storage does not end below 4 GiB (a level address is
/// 32 bits), or the base level is not one of the layout's.
pub fn owned_descriptor(layout: &Layout, t: &GlesTextureBind, base_gpu: u64) -> Option<OwnedDesc> {
    if kind_of(t.type_) != Some(layout.kind)
        || gc_texfmt(t.format).compressed
        || gles_texfmt_bytes(t.format) != layout.bpp
        || layout.align == 0
        || !base_gpu.is_multiple_of(u64::from(layout.align))
        || base_gpu + u64::from(layout.bytes) > 1 << 32
    {
        return None;
    }
    let levels = u32::from(layout.levels);
    let base = u32::from(t.base_level);
    if base >= levels {
        return None;
    }
    /* Mesa's MAXLOD(MIN2(last_level, res->base.last_level)), never below the
     * base level; both fields are four bits */
    let max = (u32::from(t.mip_levels.max(1)).min(levels) - 1).clamp(base, 15);
    let l0 = &layout.level[0];
    let lb = &layout.level[base as usize];
    let base_depth = match layout.kind {
        Kind::Tex3D => lb.layers,
        Kind::Array2D => l0.layers,
        Kind::Tex2D | Kind::Cube => 1,
    };
    /* Mesa's res->halign: SIXTEEN for a 16x4-padded TILED resource, SUPER_TILED
     * for a 64x64-padded SUPER_TILED one (an owned depth texture,
     * `owned::depth_layout`; etnaviv_texture_desc.c:186, the golden
     * tests/gc_tiled_storage_depth_sample.rs reads), FOUR otherwise */
    let halign = match layout.pad_x {
        16 => GC_TEXTURE_HALIGN_SIXTEEN,
        SUPER_PAD => GC_TEXTURE_HALIGN_SUPER_TILED,
        _ => GC_TEXTURE_HALIGN_FOUR,
    };

    let mut d: DescWords = [0; GC_TEXDESC_BYTES / 4];
    /* an owned depth texture (GLES_TEXBIND_OWNED_DEPTH) holds D24S8 words
     * under the GL core's R32F binding: Mesa samples X8Z24 / S8Z24 as
     * TEXTURE_FORMAT_D24X8 (etnaviv_format.c:179-180), with and without a
     * compare */
    let [config0, config1, config2] = format_words_as(t, true, t.owned == GLES_TEXBIND_OWNED_DEPTH);
    d[GC_TEXDESC_CONFIG0 as usize / 4] = config0;
    /* format_words leaves HALIGN FOUR (0) */
    d[GC_TEXDESC_CONFIG1 as usize / 4] = config1 | texdesc_halign(halign);
    d[GC_TEXDESC_CONFIG2 as usize / 4] = config2;
    d[GC_TEXDESC_LINEAR_STRIDE as usize / 4] = l0.pitch;
    d[GC_TEXDESC_VOLUME as usize / 4] = log2_fixp88(base_depth);
    d[GC_TEXDESC_SLICE as usize / 4] = l0.layer_stride;
    d[GC_TEXDESC_3D_CONFIG as usize / 4] = texdesc_3d_depth(base_depth);
    d[GC_TEXDESC_BASELOD as usize / 4] = texdesc_baselod_base(base) | texdesc_baselod_max(max);
    d[GC_TEXDESC_LOG_SIZE_EXT as usize / 4] =
        texdesc_log_width(log2_fixp88(lb.width)) | texdesc_log_height(log2_fixp88(lb.height));
    d[GC_TEXDESC_SIZE as usize / 4] = texdesc_size_width(lb.width) | texdesc_size_height(lb.height);
    for (l, lv) in layout.level.iter().enumerate().take(layout.levels as usize) {
        d[texdesc_lod_addr(l as u32) as usize / 4] = (base_gpu + u64::from(lv.off)) as u32;
    }

    let companion = layout.second_plane_offset(0).map(|_| {
        let mut c = d;
        for l in 0..layout.levels {
            let p1 = layout.second_plane_offset(l).unwrap_or(0);
            let at = texdesc_lod_addr(u32::from(l)) as usize / 4;
            /* within the storage, so below 4 GiB (checked above) */
            c[at] += p1;
        }
        c
    });
    Some(OwnedDesc { words: d, companion })
}
