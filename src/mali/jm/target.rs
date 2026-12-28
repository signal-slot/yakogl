// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A colour target's layout ([`TargetFormat`]) in the words of the arch-7
//! descriptors: what the render target, the blend descriptors and the
//! colour preload's texture say of it, one row a layout ([`tile_format`]).
//! The frame builder refuses a layout without a row
//! ([`super::frame::NOT_BUILT_TARGET`]).
//!
//! Mesa 26.2.1 (MIT), `L/` is src/panfrost/lib/: a layout of
//! `pan_blendable_formats` (L/pan_format.c:76-122) is held in the tile
//! buffer in its own UNORM format, 32 bits a pixel, written back in its
//! memory format through the inverse of the format's swizzle
//! (`get_rt_formats`, L/pan_desc.c:678-713), and blended by the
//! fixed-function unit in the `bifrost` words of the same row; an sRGB one
//! is its UNORM one with the conversion's sRGB bit (`BFMT_SRGB`, :65-67)
//! and the `sRGB` bits of the render target and the blend descriptor
//! (`GENX(pan_emit_linear_color_attachment)`, L/pan_desc.c:821-843;
//! `panfrost_emit_blend`, src/gallium/drivers/panfrost/pan_cmdstream.c:330). A half float or
//! integer layout is not in that table below arch 9: it is held raw in its
//! own bytes and converted by its own format word (:691-709), and every
//! blend and colour mask of it is a blend shader's ([`blend_target`]).

use super::super::draw::{RawFormat, RawType, TargetFormat};
use super::super::genxml::shared::RgbComponentOrder;
use super::super::genxml::v7::{ColorBufferInternalFormat as Internal, ColorFormat, Format, RegisterFileFormat};
use crate::shaderc::online::mali::blend as sb;

/// One layout's words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TileFormat {
    /// The tile buffer's format.
    pub internal: Internal,
    /// The memory format the tiles are written back in.
    pub writeback: ColorFormat,
    /// The writeback swizzle, three bits a channel (4: the constant 0).
    pub swizzle: u32,
    /// The conversion's memory format of a blend descriptor
    /// (`GENX(pan_dithered_format_from_pipe_format)`, L/pan_format.h:
    /// 355-363): undithered (the preload's, a blend shader's), dithered (a
    /// draw's).
    pub blend: [u32; 2],
    /// The `sRGB` bit of the render target and the blend descriptors.
    pub srgb: bool,
    /// The format word and swizzle the target is read back with by the
    /// colour preload (`GENX(pan_format_from_pipe_format)`, with v7's
    /// reswizzle of a format AFBC can hold, `GENX(pan_texture_afbc_reswizzle)`,
    /// src/gallium/drivers/panfrost/pan_fb_preload.c:900-913).
    pub texture: (u32, u32),
}

/// Bit 20 of a format word: sRGB (`MALI_PACK_FMT`, L/pan_format.h:304-316).
const SRGB: u32 = 1 << 20;

/// The words of layout `f`; None for one this builder does not draw into.
pub fn tile_format(f: TargetFormat) -> Option<TileFormat> {
    const RGBA: u32 = RgbComponentOrder::RGBA.0;
    const RGB1: u32 = RgbComponentOrder::RGB1.0;
    let s = |x: u32, y: u32, z: u32, w: u32| x | y << 3 | z << 6 | w << 9;
    let rgba8 = TileFormat {
        internal: Internal::R8G8B8A8,
        writeback: ColorFormat::R8G8B8A8,
        swizzle: s(0, 1, 2, 3),
        blend: [Format::RGBA8_TB.0 << 12 | RGBA; 2],
        srgb: false,
        texture: (Format::RGBA8_UNORM.0 << 12 | RGBA, s(0, 1, 2, 3)),
    };
    Some(match f {
        TargetFormat::Rgba8888 => rgba8,
        /* B, G, R, X: the swizzle stores B, G, R and a constant 0; read back
         * as RGB1 RGBA8, its channels swizzled back */
        TargetFormat::Xrgb8888 => {
            TileFormat { swizzle: s(2, 1, 0, 4), texture: (Format::RGBA8_UNORM.0 << 12 | RGB1, s(2, 1, 0, 3)), ..rgba8 }
        }
        TargetFormat::Rgb565 => TileFormat {
            internal: Internal::R5G6B5A0,
            writeback: ColorFormat::R5G6B5,
            swizzle: s(2, 1, 0, 4),
            blend: [Format::R5G6B5_PU.0 << 12 | RGB1, Format::R5G6B5_AU.0 << 12 | RGB1],
            srgb: false,
            texture: (Format::RGB565.0 << 12 | RGB1, s(2, 1, 0, 3)),
        },
        TargetFormat::Srgb8A8 => TileFormat {
            blend: rgba8.blend.map(|w| w | SRGB),
            srgb: true,
            texture: (rgba8.texture.0 | SRGB, rgba8.texture.1),
            ..rgba8
        },
        TargetFormat::Rgb10A2 => TileFormat {
            internal: Internal::R10G10B10A2,
            writeback: ColorFormat::R10G10B10A2,
            blend: [Format::RGB10_A2_TB.0 << 12 | RGBA; 2],
            texture: (Format::RGB10_A2_UNORM.0 << 12 | RGBA, s(0, 1, 2, 3)),
            ..rgba8
        },
        TargetFormat::Rgba16f | TargetFormat::Rgba32i | TargetFormat::Rgba32ui | TargetFormat::Raw(_) => {
            let r = f.raw()?;
            let word = raw_word(r)?;
            let (internal, writeback) = match r.bytes() {
                1 => (Internal::RAW8, ColorFormat::RAW8),
                2 => (Internal::RAW16, ColorFormat::RAW16),
                4 => (Internal::RAW32, ColorFormat::RAW32),
                8 => (Internal::RAW64, ColorFormat::RAW64),
                16 => (Internal::RAW128, ColorFormat::RAW128),
                _ => return None,
            };
            TileFormat {
                internal,
                writeback,
                swizzle: s(0, 1, 2, 3),
                blend: [word; 2],
                srgb: false,
                texture: (word, s(0, 1, 2, 3)),
            }
        }
    })
}

/// The format's own word (`GENX(pan_pipe_format)`, L/pan_format.c): the
/// missing channels in RGB1 order below four (R001 and RG01 on v7).
fn raw_word(r: RawFormat) -> Option<u32> {
    use RawType::{Float, Int, Uint};
    let format = match (r.ty, r.channels, r.bits) {
        (Float, 1, 16) => Format::R16F,
        (Float, 2, 16) => Format::RG16F,
        (Float, 4, 16) => Format::RGBA16F,
        (Int, 1, 8) => Format::R8I,
        (Int, 1, 16) => Format::R16I,
        (Int, 1, 32) => Format::R32I,
        (Int, 2, 8) => Format::RG8I,
        (Int, 2, 16) => Format::RG16I,
        (Int, 2, 32) => Format::RG32I,
        (Int, 4, 8) => Format::RGBA8I,
        (Int, 4, 16) => Format::RGBA16I,
        (Int, 4, 32) => Format::RGBA32I,
        (Uint, 1, 8) => Format::R8UI,
        (Uint, 1, 16) => Format::R16UI,
        (Uint, 1, 32) => Format::R32UI,
        (Uint, 2, 8) => Format::RG8UI,
        (Uint, 2, 16) => Format::RG16UI,
        (Uint, 2, 32) => Format::RG32UI,
        (Uint, 4, 8) => Format::RGBA8UI,
        (Uint, 4, 16) => Format::RGBA16UI,
        (Uint, 4, 32) => Format::RGBA32UI,
        (Uint, 4, 10) => Format::RGB10_A2UI,
        _ => return None,
    };
    let order = if r.channels == 4 { RgbComponentOrder::RGBA } else { RgbComponentOrder::RGB1 };
    Some(format.0 << 12 | order.0)
}

/// The target of a blend shader (Mesa's `rt_state->format`) for layout `f`;
/// None for one the frame does not draw into.
pub fn blend_target(f: TargetFormat) -> Option<sb::Target> {
    Some(match f {
        TargetFormat::Rgba8888 => sb::Target::Rgba8,
        TargetFormat::Xrgb8888 => sb::Target::Xrgb8888,
        TargetFormat::Rgb565 => sb::Target::Rgb565,
        TargetFormat::Srgb8A8 => sb::Target::Srgb8A8,
        TargetFormat::Rgb10A2 => sb::Target::Rgb10A2,
        _ => {
            let r = f.raw()?;
            let ty = match (r.ty, r.bits) {
                (RawType::Float, _) => sb::RawType::Float16,
                (RawType::Int, 32) => sb::RawType::Int32,
                (RawType::Int, _) => sb::RawType::Int16,
                (RawType::Uint, 32) => sb::RawType::Uint32,
                (RawType::Uint, _) => sb::RawType::Uint16,
            };
            sb::Target::Raw(sb::RawTarget { channels: r.channels, ty, memory_format: raw_word(r)? })
        }
    })
}

/// The register format of an untyped colour the fragment program writes as
/// `r` into layout `f` (`GENX(pan_fixup_blend_type)`,
/// `ProgramInfo::untyped_colour_outputs`): an integer layout stores the
/// words as its own base type, the bits as they are.
pub fn register_format(r: RegisterFileFormat, f: TargetFormat) -> RegisterFileFormat {
    use RegisterFileFormat as R;
    match (f.raw().map(|f| f.ty), r) {
        (Some(RawType::Int), R::F16) => R::I16,
        (Some(RawType::Int), R::F32) => R::I32,
        (Some(RawType::Uint), R::F16) => R::U16,
        (Some(RawType::Uint), R::F32) => R::U32,
        _ => r,
    }
}
