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
//! images, 2D arrays, cube maps and 3D images.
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
//! beside it ([`format_word`]).

use super::super::arena::{Arena, Block};
use super::super::draw::{flip_compare, SampledTexture, TexelLayout, SEAMLESS_CUBE_MAP};
use super::super::frame::FrameError;
use super::super::genxml::shared::{Func, WrapMode};
use super::super::genxml::v7::{Format, Sampler, SurfaceWithStride, Texture, TextureDimension, TextureLayout};
use super::packed::Packed;

/// A texture of no level, or of several faces that are neither a cube
/// map's six, a 2D array's layers nor a 3D texture's slices, which the
/// stager never makes.
pub const INVALID_TEXTURE_KIND: &str = "mali jm texture: a texture of no GL kind";

/// A texture whose storage layout and block size disagree, which the
/// stager never makes.
pub const INVALID_TEXTURE_BLOCKS: &str = "mali jm texture: a block format's layout and block size disagree";

/// The v7 format word of a texture: `t.format` as the stager built it
/// (the arch-10 back end's word, `MALI_PACK_FMT`: format number at bit 12,
/// the RGB component order in bits 0-11, sRGB at bit 20) for a texel
/// format, and for a block format ETC2 RGB8, RGBA8 or RGB8A1 in place of
/// v10's RGBA8_UNORM, with the order and sRGB bit of the arch-10 word
/// (Mesa's `FMTC`, pan_format.c:231-241, :244).
pub fn format_word(t: &SampledTexture) -> u32 {
    let format = match t.layout {
        TexelLayout::Etc2Rgb8 => Format::ETC2_RGB8,
        TexelLayout::Etc2Rgba8 => Format::ETC2_RGBA8,
        TexelLayout::Etc2Rgb8A1 => Format::ETC2_RGB8A1,
        _ => return t.format,
    };
    (t.format & !(0xff << 12)) | format.0 << 12
}

/// Whether `t`'s block size is its block layout's: 8 bytes a 4x4 block for
/// ETC2 RGB8 and RGB8A1, 16 for RGBA8, none for texels.
fn blocks_agree(t: &SampledTexture) -> bool {
    match t.layout {
        TexelLayout::Etc2Rgb8 | TexelLayout::Etc2Rgb8A1 => t.block_bytes == 8,
        TexelLayout::Etc2Rgba8 => t.block_bytes == 16,
        _ => t.block_bytes == 0,
    }
}

/// The sampler (`panfrost_create_sampler_state`, :195-260, from st/mesa's
/// state for a GLES texture: LOD bias 0, GL's LOD range
/// ([`SampledTexture::sampler_lods`]), a zero border, `Seamless Cube Map` as the context's,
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
    let (minimum_lod, maximum_lod) = t.sampler_lods();
    let wrap = |w: WrapMode| if cube { WrapMode::CLAMP_TO_EDGE } else { w };
    Sampler {
        magnify_nearest: t.mag_nearest,
        minify_nearest: t.min_nearest,
        normalized_coordinates: true,
        lod_bias: 0.0,
        minimum_lod,
        maximum_lod,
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
/// pan_texture.c:1272-1325, the `PAN_ARCH < 9` arms): 2D, with a 2D
/// array's layers the `Array size`; a cube (`Dimension = Cube`, one face's
/// extent, `Array size` the faces over 6, `pan_texture_get_array_size`,
/// :1198-1217); or 3D, whose `Depth` is level 0's and whose sample count
/// is not set (:1306-1309); linear texel ordering
/// (`pan_modifier_to_layout`, :1132-1144), the levels from 0, LOD 0 to the
/// last level, the surfaces at `surfaces`.
pub fn texture(t: &SampledTexture, surfaces: u64) -> Texture {
    Texture {
        dimension: match (t.volume, t.is_cube()) {
            (true, _) => TextureDimension::_3D,
            (_, true) => TextureDimension::CUBE,
            _ => TextureDimension::_2D,
        },
        format: format_word(t),
        width: t.width,
        height: t.height,
        sample_count: if t.volume { Texture::default().sample_count } else { 1 },
        swizzle: t.swizzle,
        texel_ordering: TextureLayout::LINEAR,
        levels: t.levels,
        array_size: if t.array { t.faces } else { 1 },
        depth: if t.volume { t.faces } else { 1 },
        surfaces,
        minimum_lod: 0.0,
        maximum_lod: (t.levels - 1) as f32,
        ..Texture::default()
    }
}

/// Face (or layer) `face`, level `l`'s surface, a 3D texture's level its
/// one surface at slice 0 (`emit_linear_or_u_tiled_surface`,
/// pan_texture.c:887-905): its address, row stride and the level's bytes
/// of one face, layer or slice as the surface stride.
pub fn surface(t: &SampledTexture, face: u32, l: u32) -> SurfaceWithStride {
    let stride = t.level[l as usize].row_stride;
    SurfaceWithStride {
        pointer: t.face_gpu(face, l),
        row_stride: stride as i32,
        surface_stride: (stride * t.rows(l)) as i32,
    }
}

/// One stage's texture and sampler tables: the texture descriptors, texture
/// i at index i, with every texture's surfaces (face- or layer-major,
/// level-minor: "V7 and later treats faces as extra layers",
/// pan_texture.c:1083-1095; a 3D texture's one a level: "A 3D view emits a
/// single surface entry at its first Z slice", :1074-1079),
/// and the samplers, sampler i of texture i; with no texture, no texture
/// table and Mesa's one workaround sampler at its defaults
/// (`panfrost_upload_wa_sampler`, pan_cmdstream.c:2013-2020).
pub fn stage_tables(
    desc: &mut Arena,
    packed: &mut Packed,
    textures: &[SampledTexture],
) -> Result<(Option<Block>, Block), FrameError> {
    if textures.is_empty() {
        let none = packed.sampler.get(&Sampler::default(), Sampler::pack)?;
        return Ok((None, desc.upload(&none, Sampler::ALIGN as u64)?));
    }
    for t in textures {
        if !blocks_agree(t) {
            return Err(FrameError::Invalid(INVALID_TEXTURE_BLOCKS));
        }
        if t.levels == 0 || t.faces == 0 || t.faces != 1 && !(t.is_cube() || t.array != t.volume) {
            return Err(FrameError::Invalid(INVALID_TEXTURE_KIND));
        }
    }
    let table = desc.alloc(Texture::LENGTH * textures.len(), Texture::ALIGN as u64)?;
    for (i, t) in textures.iter().enumerate() {
        let surfaces =
            desc.alloc(SurfaceWithStride::LENGTH * t.plane_count() as usize, SurfaceWithStride::ALIGN as u64)?;
        for f in 0..if t.volume { 1 } else { t.faces } {
            for l in 0..t.levels {
                let k = (f * t.levels + l) as usize;
                desc.write(surfaces, k * SurfaceWithStride::LENGTH, &surface(t, f, l).pack()?)?;
            }
        }
        desc.write(table, i * Texture::LENGTH, &texture(t, surfaces.gpu).pack()?)?;
    }
    let samplers = desc.alloc(Sampler::LENGTH * textures.len(), Sampler::ALIGN as u64)?;
    for (i, t) in textures.iter().enumerate() {
        desc.write(samplers, i * Sampler::LENGTH, &packed.sampler.get(&sampler(t), Sampler::pack)?)?;
    }
    Ok((Some(table), samplers))
}

#[cfg(test)]
mod tests {
    use super::super::super::draw::{
        SampledTexture, TexelLayout, TextureLevel, DEFAULT_LOD_RANGE, MAX_TEXTURE_LEVELS, SWIZZLE_RGB1, SWIZZLE_RGBA,
    };
    use super::super::super::frame::FrameError;
    use super::super::super::genxml::shared::{MipmapMode, WrapMode};
    use super::super::packed::Packed;
    use super::{format_word, stage_tables, INVALID_TEXTURE_BLOCKS, INVALID_TEXTURE_KIND};
    use crate::mali::arena::Arena;
    use crate::mali::genxml::{v10, v7};

    /// ETC1 as the stager hands it (src/mali/backend.rs `texel_format`):
    /// the arch-10 word, RGBA8_UNORM in the RGB1 order, 8-byte blocks in
    /// raster rows on 64 bytes, 5 levels of a 16x8 image, `faces` faces.
    fn etc1(faces: u32) -> SampledTexture {
        let mut level = [TextureLevel::default(); MAX_TEXTURE_LEVELS];
        let mut at = 0x4000_0000u64;
        for (l, lv) in level.iter_mut().enumerate().take(5) {
            let (w, h) = ((16u32 >> l).max(1), (8u32 >> l).max(1));
            *lv = TextureLevel { gpu: at, row_stride: (8 * w.div_ceil(4)).next_multiple_of(64) };
            at += u64::from(lv.row_stride * h.div_ceil(4) * faces).next_multiple_of(64);
        }
        SampledTexture {
            width: 16,
            height: 8,
            level,
            levels: 5,
            faces,
            array: false,
            volume: false,
            format: v7::Format::RGBA8_UNORM.0 << 12 | v7::RgbComponentOrder::RGB1.0,
            layout: TexelLayout::Etc2Rgb8,
            block_bytes: 8,
            swizzle: SWIZZLE_RGB1,
            min_nearest: false,
            mag_nearest: false,
            mipmap: MipmapMode::TRILINEAR,
            wrap_s: WrapMode::REPEAT,
            wrap_t: WrapMode::REPEAT,
            wrap_r: WrapMode::REPEAT,
            lod_range: DEFAULT_LOD_RANGE,
            compare: None,
        }
    }

    /// The block formats' v7 words: the compressed format itself with the
    /// order of the arch-10 word (Mesa's `FMTC`, pan_format.c:231-241,
    /// :244), the texel formats' unchanged.
    #[test]
    fn a_block_format_is_its_own_v7_format() {
        let rgb1 = v7::RgbComponentOrder::RGB1.0;
        let rgba = v7::RgbComponentOrder::RGBA.0;
        let t = etc1(1);
        assert_eq!(format_word(&t), v7::Format::ETC2_RGB8.0 << 12 | rgb1);
        let t = SampledTexture {
            layout: TexelLayout::Etc2Rgba8,
            block_bytes: 16,
            format: v7::Format::RGBA8_UNORM.0 << 12 | rgba,
            swizzle: SWIZZLE_RGBA,
            ..t
        };
        assert_eq!(format_word(&t), v7::Format::ETC2_RGBA8.0 << 12 | rgba);
        let t = SampledTexture { layout: TexelLayout::Etc2Rgb8A1, block_bytes: 8, ..t };
        assert_eq!(format_word(&t), v7::Format::ETC2_RGB8A1.0 << 12 | rgba);
        let t = SampledTexture { layout: TexelLayout::Texel32, block_bytes: 0, ..t };
        assert_eq!(format_word(&t), t.format);
    }

    /// An ETC1 cube's tables: the descriptor (ETC2_RGB8 RGB1, linear, the
    /// extent of one face, its five levels) and a surface a face and
    /// level, face-major: the row stride a row of blocks, the surface
    /// stride a face's block rows.
    #[test]
    fn an_etc1_cube_has_a_plane_a_face_and_level() {
        let mut mem = vec![0u8; 1 << 14];
        let mut desc = Arena::new("desc", 0x1000_0000, &mut mem).unwrap();
        let t = SampledTexture { width: 16, height: 16, ..etc1(6) };
        let (table, _) = stage_tables(&mut desc, &mut Packed::default(), &[t]).unwrap();
        let table = table.expect("a texture table");
        let tex = v7::Texture::unpack(desc.bytes(table).unwrap()[..v7::Texture::LENGTH].try_into().unwrap()).unwrap();
        assert_eq!(tex.dimension, v7::TextureDimension::CUBE);
        assert_eq!(tex.format, v7::Format::ETC2_RGB8.0 << 12 | v7::RgbComponentOrder::RGB1.0);
        assert_eq!((tex.texel_ordering, tex.levels, tex.width, tex.height), (v7::TextureLayout::LINEAR, 5, 16, 16));
        assert_eq!(tex.swizzle, SWIZZLE_RGB1);
        let surfaces = (tex.surfaces - 0x1000_0000) as usize;
        let s = |k: usize| {
            let o = surfaces + k * v7::SurfaceWithStride::LENGTH;
            v7::SurfaceWithStride::unpack(mem[o..o + v7::SurfaceWithStride::LENGTH].try_into().unwrap()).unwrap()
        };
        /* face 0, level 0: 4 blocks of 8 bytes a row on 64, 4 block rows a face */
        assert_eq!((s(0).row_stride, s(0).surface_stride), (64, 64 * 4));
        /* level 3 of the 16x16 cube, 2x2 texels: one block, one block row */
        assert_eq!((s(3).row_stride, s(3).surface_stride), (64, 64));
        /* face 1's level 0 follows face 0's last level */
        assert_eq!(s(5).pointer, super::surface(&t, 1, 0).pointer);
    }

    /// A 2D array and a 3D texture of three images: the array has a
    /// surface a layer and level, layer-major, and its layers in the
    /// descriptor; the 3D texture one surface a level and its depth.
    #[test]
    fn an_array_and_a_volume_have_their_own_surfaces() {
        let mut mem = vec![0u8; 1 << 14];
        let mut desc = Arena::new("desc", 0x1000_0000, &mut mem).unwrap();
        let array = SampledTexture { array: true, ..etc1(3) };
        let volume = SampledTexture { volume: true, layout: TexelLayout::Texel32, block_bytes: 0, ..etc1(3) };
        let (table, _) = stage_tables(&mut desc, &mut Packed::default(), &[array, volume]).unwrap();
        let table = table.expect("a texture table");
        let at = |i: usize| {
            let b = &desc.bytes(table).unwrap()[i * v7::Texture::LENGTH..][..v7::Texture::LENGTH];
            v7::Texture::unpack(b.try_into().unwrap()).unwrap()
        };
        let (a, v) = (at(0), at(1));
        assert_eq!((a.dimension, a.array_size, a.levels), (v7::TextureDimension::_2D, 3, 5));
        assert_eq!((v.dimension, v.array_size, v.depth, v.levels), (v7::TextureDimension::_3D, 1, 3, 5));
        /* the array's 15 surfaces, then the volume's 5 */
        let s = |o: u64, k: usize| {
            let o = (o - 0x1000_0000) as usize + k * v7::SurfaceWithStride::LENGTH;
            v7::SurfaceWithStride::unpack(mem[o..o + v7::SurfaceWithStride::LENGTH].try_into().unwrap()).unwrap()
        };
        assert_eq!(s(a.surfaces, 11).pointer, array.face_gpu(2, 1));
        assert_eq!((s(v.surfaces, 1).pointer, s(v.surfaces, 1).surface_stride), (volume.face_gpu(0, 1), 64 * 4));
    }

    /// The Orange Pi Zero 2W's G31 reports the three ETC2 formats the
    /// stager samples: `TEXTURE_FEATURES0` read on the board
    /// (docs/notes/pre-study-orange-pi-zero-2w.md) has the bit of each
    /// format's number set, the bit Mesa tests for a compressed format
    /// (`texfeat_bit = MALI_<format>`, pan_format.c:160-178).
    #[test]
    fn the_g31_reports_the_etc2_formats() {
        const TEXTURE_FEATURES0: u32 = 0xf7ff_fffe;
        for f in [v7::Format::ETC2_RGB8, v7::Format::ETC2_RGBA8, v7::Format::ETC2_RGB8A1] {
            assert!(TEXTURE_FEATURES0 >> f.0 & 1 == 1, "format {}", f.0);
        }
    }

    /// A block format whose size is not its layout's is the caller's
    /// error, and so is a texture of no GL kind.
    #[test]
    fn what_is_refused_is_named() {
        let mut mem = vec![0u8; 1 << 14];
        let mut desc = Arena::new("desc", 0x1000_0000, &mut mem).unwrap();
        let bad = SampledTexture { block_bytes: 16, ..etc1(1) };
        assert!(matches!(
            stage_tables(&mut desc, &mut Packed::default(), &[bad]),
            Err(FrameError::Invalid(INVALID_TEXTURE_BLOCKS))
        ));
        let texels_with_bytes = SampledTexture { layout: TexelLayout::Texel32, ..etc1(1) };
        assert!(matches!(
            stage_tables(&mut desc, &mut Packed::default(), &[texels_with_bytes]),
            Err(FrameError::Invalid(_))
        ));
        let both = SampledTexture { array: true, volume: true, ..etc1(3) };
        for t in [etc1(3), both, SampledTexture { levels: 0, ..etc1(1) }] {
            assert!(matches!(
                stage_tables(&mut desc, &mut Packed::default(), &[t]),
                Err(FrameError::Invalid(INVALID_TEXTURE_KIND))
            ));
        }
    }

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
