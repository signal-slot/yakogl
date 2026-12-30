// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Pure geometry of a GC7000 texture's 4x4-tiled layout: the layers a level
//! holds and the second plane of a 128-bit texture, and the level offsets
//! re-exported from [`super::tiled_texels`]. No device, no memory.

use super::tiled_texels::{align4, level_dims};
pub use super::tiled_texels::{tiled_layout, volume_tiled_layout};
use crate::backend::{GlesTextureBind, GLES_TEXTYPE_3D};

/// Bytes a texel of one G32R32 plane takes.
pub(super) const PLANE_BPP: u32 = 8;

/// Where level `level`'s second (B,A) plane starts, from the level's start:
/// after the first plane's layers, `align4(w) * align4(h) * 8` bytes each --
/// half the level, Mesa's `etna_resource_level_second_plane_offset`
/// (etnaviv_resource.h:91-94, `size * depth / 2` of a level sized twice,
/// etnaviv_resource.c:334-335). The layers are the level's own
/// ([`level_layers`]): a cube's six faces and a 2D array's layers at every
/// level, a volume's `max(depth >> level, 1)` slices -- Mesa's `lvl->depth`,
/// which is `array_size` 1 times the minified depth for a 3D resource.
pub fn second_plane_offset(t: &GlesTextureBind, level: u32) -> usize {
    let (lw, lh) = level_dims(t.width, t.height, level);
    (align4(lw) * align4(lh) * PLANE_BPP) as usize * level_layers(t, level) as usize
}

/// Does `t` halve its layers per level? A 3D texture's slices are a depth,
/// and Mesa's setup_miptree (etnaviv_resource.c:311-346) gives level `l`
/// `u_minify(depth0, l)` of them; a cube's faces and a 2D array's layers are
/// `array_size`, the same at every level. A 128-bit volume too: Mesa sizes
/// its level as `2 * layer_stride` a slice (the G32R32 twin's,
/// etnaviv_resource.c:331-335), `depth_l` of them, so each plane holds
/// `depth_l` slices and the second starts `layer_stride * depth_l` into the
/// level ([`second_plane_offset`]); tests/es3_tex3d_wide128_gc.rs.
fn halves_depth(t: &GlesTextureBind) -> bool {
    t.type_ == GLES_TEXTYPE_3D
}

/// Layers level `l` of `t` holds ([`halves_depth`]).
fn level_layers(t: &GlesTextureBind, l: u32) -> u32 {
    let layers = t.layers.max(1) as u32;
    if halves_depth(t) {
        (layers >> l).max(1)
    } else {
        layers
    }
}
