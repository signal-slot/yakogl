// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The arch-7 texture and sampler descriptors of a stage's sampled
//! textures (draw.rs [`SampledTexture`]): Mesa 26.2.1's
//! `panfrost_create_sampler_state` (src/gallium/drivers/panfrost/
//! pan_cmdstream.c:195-260, the `PAN_ARCH >= 6` arms),
//! `panfrost_emit_texture_descriptors` and
//! `panfrost_emit_sampler_descriptors` (:1934-2043), and
//! `GENX(pan_sampled_texture_emit)` with its payload
//! (src/panfrost/lib/pan_texture.c:1064-1127, 1272-1325) for linear 2D
//! images and cube maps.
//!
//! The texture descriptor's format word and swizzle are the caller's
//! (`SampledTexture::format`, `swizzle`): the arch-10 back end's words
//! (src/mali/backend.rs `texel_format`), which are v7's own for every
//! format it lists but the block formats. Mesa 26.2.1 packs a v7 format as
//! v9+ does, the component order in bits 0-11 (`MALI_PACK_FMT`,
//! src/panfrost/lib/pan_format.h:304-316: R001 and RG01 are RGB1 there,
//! only arch 6 packs a swizzle), from the same `MALI_*` format numbers
//! (src/mali/genxml/v7.rs and v10.rs agree on each one the table uses,
//! [`tests`]): RGBA8_UNORM RGBA (pan_format.c:508), its sRGB form (:528),
//! R32F R001 (:451), R16F R001 (:538), RGBA16F RGBA (:548), RGBA32I and
//! RGBA32UI RGBA (:547, :443). A block format's v7 word is the compressed
//! format itself (`FMTC`'s pre-v9 column, pan_format.c:231-241, e.g.
//! ETC2_RGB8 RGB1) where v10's is RGBA8_UNORM with the block layout
//! beside it: those are refused here ([`NOT_BUILT_TEXTURE_KIND`]).

use super::super::arena::{Arena, Block};
use super::super::draw::{flip_compare, SampledTexture, TexelLayout, SEAMLESS_CUBE_MAP};
use super::super::frame::FrameError;
use super::super::genxml::shared::{Func, WrapMode};
use super::super::genxml::v7::{Sampler, SurfaceWithStride, Texture, TextureDimension, TextureLayout};

/// A texture the builder does not build yet: block formats (ETC), whose
/// v7 words differ from the v10 ones `SampledTexture` carries, 2D arrays
/// and 3D textures (ES 3.0).
pub const NOT_BUILT_TEXTURE_KIND: &str =
    "mali jm texture: block-compressed, 2D array and 3D textures are not built yet";

/// GL's default GL_TEXTURE_MAX_LOD, 1000, as the sampler's 5.8 field holds
/// it: Mesa clamps it there (`util_bitpack_ufixed_clamp`, the `ulod` type,
/// src/panfrost/genxml/gen_pack.py:354-357; the trace reads 31.996094).
const SAMPLER_MAX_LOD: f32 = 8191.0 / 256.0;

/// The sampler (`panfrost_create_sampler_state`, :195-260, from st/mesa's
/// state for a GLES texture: LOD bias 0, minimum LOD 0, GL's maximum LOD
/// clamped, a zero border, `Seamless Cube Map` as the context's,
/// [`SEAMLESS_CUBE_MAP`]; the compare function NEVER under GL_NONE, else
/// GL's flipped; nearest minification and magnification clear
/// round-to-nearest-even, :243-245). A seamless cube map's three wrap modes
/// are clamp-to-edge whatever GL's are (st_atom_sampler.c:84-94); a texture
/// that is not a cube map keeps the bit set, as Mesa's ES 3 context does.
/// The same rules as the arch-10 sampler (src/mali/frame.rs
/// `SampledTexture::sampler_with`), in v7's descriptor.
pub fn sampler(t: &SampledTexture) -> Sampler {
    let seamless = SEAMLESS_CUBE_MAP || !t.is_cube();
    let cube = t.is_cube() && seamless;
    let wrap = |w: WrapMode| if cube { WrapMode::CLAMP_TO_EDGE } else { w };
    Sampler {
        magnify_nearest: t.mag_nearest,
        minify_nearest: t.min_nearest,
        normalized_coordinates: true,
        lod_bias: 0.0,
        minimum_lod: 0.0,
        maximum_lod: SAMPLER_MAX_LOD,
        wrap_mode_s: wrap(t.wrap_s),
        wrap_mode_t: wrap(t.wrap_t),
        wrap_mode_r: wrap(t.wrap_r),
        mipmap_mode: t.mipmap,
        compare_function: t.compare.map_or(Func::NEVER, flip_compare),
        seamless_cube_map: seamless,
        round_to_nearest_even: !(t.mag_nearest && t.min_nearest),
        ..Sampler::default()
    }
}

/// The texture descriptor (`GENX(pan_sampled_texture_emit)`,
/// pan_texture.c:1272-1325, the `PAN_ARCH < 9` arms): 2D, or a cube
/// (`Dimension = Cube`, one face's extent, `Array size` the faces over 6,
/// `pan_texture_get_array_size`, :1198-1217), linear texel ordering
/// (`pan_modifier_to_layout`, :1132-1144), the levels from 0, LOD 0 to the
/// last level, the surfaces at `surfaces`.
pub fn texture(t: &SampledTexture, surfaces: u64) -> Texture {
    Texture {
        dimension: if t.is_cube() { TextureDimension::CUBE } else { TextureDimension::_2D },
        format: t.format,
        width: t.width,
        height: t.height,
        sample_count: 1,
        swizzle: t.swizzle,
        texel_ordering: TextureLayout::LINEAR,
        levels: t.levels,
        array_size: 1,
        depth: 1,
        surfaces,
        minimum_lod: 0.0,
        maximum_lod: (t.levels - 1) as f32,
        ..Texture::default()
    }
}

/// Face `face`, level `l`'s surface (`emit_linear_or_u_tiled_surface`,
/// pan_texture.c:887-905): its address, row stride and the level's bytes
/// of one face as the surface stride.
pub fn surface(t: &SampledTexture, face: u32, l: u32) -> SurfaceWithStride {
    let stride = t.level[l as usize].row_stride;
    SurfaceWithStride {
        pointer: t.face_gpu(face, l),
        row_stride: stride as i32,
        surface_stride: (stride * t.rows(l)) as i32,
    }
}

/// One stage's texture and sampler tables: the texture descriptors, texture
/// i at index i, with every texture's surfaces (face-major, level-minor:
/// "V7 and later treats faces as extra layers", pan_texture.c:1083-1095),
/// and the samplers, sampler i of texture i; with no texture, no texture
/// table and Mesa's one workaround sampler at its defaults
/// (`panfrost_upload_wa_sampler`, pan_cmdstream.c:2013-2020).
pub fn stage_tables(desc: &mut Arena, textures: &[SampledTexture]) -> Result<(Option<Block>, Block), FrameError> {
    if textures.is_empty() {
        return Ok((None, desc.upload(&Sampler::default().pack()?, Sampler::ALIGN as u64)?));
    }
    for t in textures {
        let texels = matches!(
            t.layout,
            TexelLayout::Texel16 | TexelLayout::Texel32 | TexelLayout::Texel64 | TexelLayout::Texel128
        );
        if !texels || t.block_bytes != 0 || t.array || t.volume || !(t.faces == 1 || t.is_cube()) || t.levels == 0 {
            return Err(FrameError::NotBuilt(NOT_BUILT_TEXTURE_KIND));
        }
    }
    let table = desc.alloc(Texture::LENGTH * textures.len(), Texture::ALIGN as u64)?;
    for (i, t) in textures.iter().enumerate() {
        let surfaces =
            desc.alloc(SurfaceWithStride::LENGTH * t.plane_count() as usize, SurfaceWithStride::ALIGN as u64)?;
        for f in 0..t.faces {
            for l in 0..t.levels {
                let k = (f * t.levels + l) as usize;
                desc.write(surfaces, k * SurfaceWithStride::LENGTH, &surface(t, f, l).pack()?)?;
            }
        }
        desc.write(table, i * Texture::LENGTH, &texture(t, surfaces.gpu).pack()?)?;
    }
    let samplers = desc.alloc(Sampler::LENGTH * textures.len(), Sampler::ALIGN as u64)?;
    for (i, t) in textures.iter().enumerate() {
        desc.write(samplers, i * Sampler::LENGTH, &sampler(t).pack()?)?;
    }
    Ok((Some(table), samplers))
}

#[cfg(test)]
mod tests {
    use crate::mali::genxml::{v10, v7};

    /// The `MALI_*` format numbers of the formats `texel_format` lists are
    /// the same on v7 and v10, so its words are v7's (the module's doc).
    #[test]
    fn v7_format_numbers_are_v10_s() {
        let pairs = [
            (v7::Format::RGBA8_UNORM.0, v10::Format::RGBA8_UNORM.0),
            (v7::Format::R32F.0, v10::Format::R32F.0),
            (v7::Format::R16F.0, v10::Format::R16F.0),
            (v7::Format::RGBA16F.0, v10::Format::RGBA16F.0),
            (v7::Format::RGBA32I.0, v10::Format::RGBA32I.0),
            (v7::Format::RGBA32UI.0, v10::Format::RGBA32UI.0),
        ];
        for (k, (a, b)) in pairs.iter().enumerate() {
            assert_eq!(a, b, "format {k}");
        }
    }
}
