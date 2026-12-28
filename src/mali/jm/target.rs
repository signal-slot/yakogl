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
//! `panfrost_emit_blend`, src/gallium/drivers/panfrost/pan_cmdstream.c:330).

use super::super::draw::TargetFormat;
use super::super::genxml::shared::RgbComponentOrder;
use super::super::genxml::v7::{ColorBufferInternalFormat as Internal, ColorFormat, Format};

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
        TargetFormat::Rgba16f | TargetFormat::Rgba32i | TargetFormat::Rgba32ui => return None,
    })
}
