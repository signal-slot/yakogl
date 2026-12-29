// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Texture descriptors and sampler state for a Vivante draw.
//!
//! On HALTI5 a texture is a 256-byte descriptor in memory (addresses, format,
//! size, mip chain) that NTE_DESCRIPTOR_ADDR points at, plus a handful of
//! per-slot sampler registers (wrap, filters, LOD range). The descriptor cache
//! has to be invalidated for a slot whose descriptor address changed.
//! Descriptors are built into the frame arena; one whose words equal the
//! ones its slot already has in the open stream keeps that copy and its
//! address ([`super::dedup::descriptor`]), so a draw that changes no texture
//! writes no texture state at all ([`emit_textures`]).
//!
//! The two stages share one 32-entry slot array on this part: the fragment
//! stage takes the low slots and VS_SAMPLER_BASE tells the vertex stage where
//! its own start.

use crate::backend::{
    gles_texfmt_bytes, swizzle_source, GlesTextureBind, GLES_TEXFMT_A8, GLES_TEXFMT_ETC2_RGB, GLES_TEXFMT_ETC2_RGBA,
    GLES_TEXFMT_ETC2_RGB_PT, GLES_TEXFMT_ETC2_SRGB_RGB, GLES_TEXFMT_ETC2_SRGB_RGBA, GLES_TEXFMT_L8, GLES_TEXFMT_LA8,
    GLES_TEXFMT_R11G11B10F, GLES_TEXFMT_R16F, GLES_TEXFMT_R16I, GLES_TEXFMT_R16UI, GLES_TEXFMT_R32F, GLES_TEXFMT_R32I,
    GLES_TEXFMT_R32UI, GLES_TEXFMT_R8, GLES_TEXFMT_R8I, GLES_TEXFMT_R8UI, GLES_TEXFMT_R8_SNORM, GLES_TEXFMT_RG16I,
    GLES_TEXFMT_RG16UI, GLES_TEXFMT_RG32I, GLES_TEXFMT_RG32UI, GLES_TEXFMT_RG8, GLES_TEXFMT_RG8I, GLES_TEXFMT_RG8UI,
    GLES_TEXFMT_RG8_SNORM, GLES_TEXFMT_RGB10A2, GLES_TEXFMT_RGB10A2UI, GLES_TEXFMT_RGB565, GLES_TEXFMT_RGB9E5,
    GLES_TEXFMT_RGBA16F, GLES_TEXFMT_RGBA16I, GLES_TEXFMT_RGBA16UI, GLES_TEXFMT_RGBA32F, GLES_TEXFMT_RGBA32I,
    GLES_TEXFMT_RGBA32UI, GLES_TEXFMT_RGBA8I, GLES_TEXFMT_RGBA8UI, GLES_TEXFMT_RGBA8_SNORM, GLES_TEXFMT_SRGB8_A8,
    GLES_TEXTYPE_2D_ARRAY, GLES_TEXTYPE_3D, GLES_TEXTYPE_CUBE, GLES_WRAP_CLAMP_TO_EDGE, GLES_WRAP_MIRRORED_REPEAT,
};
use crate::shaderc::{ShcShader, SHC_UNIFORM_NO_BLOCK};
use crate::util::{ENOMEM, ENOTSUP};

use super::cmd::GcCmd;
use super::regs::*;
use super::state::*;

/// log2 of a texture dimension in 8.8 fixed point, the form the descriptor's
/// LOG_SIZE_EXT (and VOLUME) field takes: `floor(log2(v) * 256)`, what Mesa
/// writes (`etna_log2_fixp88`, `(int32_t)(log2f(v) * 256)`). The target has no
/// libm, so the fraction is taken bit by bit: squaring m in [1, 2) doubles its
/// log2, so the square reaching 2 means the next fraction bit is 1.
pub(crate) fn log2_fixp88(v: u32) -> u32 {
    if v == 0 {
        return 0;
    }
    let whole = 31 - v.leading_zeros();
    /* v / 2^whole in [1, 2) as Q63 (u128 keeps the square exact enough: the
     * 8 squarings lose at most 2^-55, far below the gap to any boundary) */
    let mut x = (u128::from(v) << 63) >> whole;
    let mut frac = 0u32;
    for _ in 0..8 {
        x = (x * x) >> 63;
        frac <<= 1;
        if x >= 2 << 63 {
            x >>= 1;
            frac |= 1;
        }
    }
    (whole << 8) | frac
}

/// How the descriptor names one storage class: docs/es3/gc-formats.md
/// section 2 is this, row by row (tests/es3_formats_gc.rs compares them).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct GcTexfmt {
    /// TEXDESC_CONFIG0 format, 0 when the extended set is used.
    pub format: u32,
    /// TEXDESC_CONFIG1 format, 0 otherwise.
    pub format_ext: u32,
    /// Block format: the addressing mode stays tiled.
    pub compressed: bool,
    /// The format carries no alpha: the swizzle reads 1.
    pub no_alpha: bool,
    /// TEXDESC_CONFIG2's sign bit of a signed-integer class, 0 otherwise.
    pub config2: u32,
    /// SAMP_CTRL0 INT_FILTER is allowed (Mesa's texture_use_int_filter,
    /// etnaviv_format.c:296-338: unorm, not sRGB, not R10G10B10A2).
    pub int_filter: bool,
    /// The descriptor decodes the class at all. The 128-bit ones it does
    /// not: Mesa samples them as two G32R32 planes (gc-formats.md section 3).
    pub decoded: bool,
}

/// Bytes in one 4x4 block of a compressed format.
fn block_bytes(format: u8) -> u32 {
    if matches!(format, GLES_TEXFMT_ETC2_RGBA | GLES_TEXFMT_ETC2_SRGB_RGBA) {
        16
    } else {
        8
    }
}

/// Is `format` a block format (addressed TILED, sized in blocks)?
pub(super) fn is_block_format(format: u8) -> bool {
    gc_texfmt(format).compressed
}

/// The descriptor's names for the storage class `format` (`GLES_TEXFMT_*`),
/// Mesa 26.2.1 etnaviv's choice for the pipe format the class holds
/// (etnaviv_format.c's table, cited per row in docs/es3/gc-formats.md).
pub fn gc_texfmt(format: u8) -> GcTexfmt {
    let mut f = GcTexfmt {
        format: 0,
        format_ext: 0,
        compressed: false,
        no_alpha: false,
        config2: 0,
        int_filter: false,
        decoded: true,
    };

    match format {
        /* the ES 3.0 classes, none of them unorm but RGB10A2, which Mesa
         * keeps off INT_FILTER by name (etnaviv_format.c:330) */
        GLES_TEXFMT_R11G11B10F => f.format_ext = GC_TEX_FORMAT_EXT_B10G11R11F,
        GLES_TEXFMT_RGB9E5 => f.format = GC_TEX_FORMAT_E5B9G9R9,
        GLES_TEXFMT_RGB10A2 => f.format_ext = GC_TEX_FORMAT_EXT_A2B10G10R10,
        GLES_TEXFMT_RGB10A2UI => f.format_ext = GC_TEX_FORMAT_EXT_A2B10G10R10UI,
        GLES_TEXFMT_RGBA8_SNORM => f.format_ext = GC_TEX_FORMAT_EXT_A8B8G8R8_SNORM,
        /* one integer format for both signs; CONFIG2 sign-extends the
         * signed one (etnaviv_texture_desc.c:187-189) */
        GLES_TEXFMT_RGBA8UI => f.format_ext = GC_TEX_FORMAT_EXT_A8B8G8R8I,
        GLES_TEXFMT_RGBA8I => {
            f.format_ext = GC_TEX_FORMAT_EXT_A8B8G8R8I;
            f.config2 = GC_TEXDESC_CONFIG2_SIGNED_INT8;
        }
        GLES_TEXFMT_RGBA16UI => f.format_ext = GC_TEX_FORMAT_EXT_A16B16G16R16I,
        GLES_TEXFMT_RGBA16I => {
            f.format_ext = GC_TEX_FORMAT_EXT_A16B16G16R16I;
            f.config2 = GC_TEXDESC_CONFIG2_SIGNED_INT16;
        }
        /* the narrow and 32-bit classes, built but still outside
         * GC_SAMPLED_TEXFMTS: one integer word for both signs, CONFIG2
         * sign-extending the 8- and 16-bit signed ones
         * (etnaviv_texture_desc.c:187-189); HALTI5 replaces the 32-bit rows
         * by EXT_R32I / EXT_G32R32I (etnaviv_format.c:286-290); no INT_FILTER
         * as none is unorm (:296-338) */
        GLES_TEXFMT_R32UI | GLES_TEXFMT_R32I => f.format_ext = GC_TEX_FORMAT_EXT_R32I, /* F:136-137,286-290 */
        GLES_TEXFMT_RG32UI | GLES_TEXFMT_RG32I => f.format_ext = GC_TEX_FORMAT_EXT_G32R32I, /* F:209-210,286-290 */
        GLES_TEXFMT_R8_SNORM => f.format_ext = GC_TEX_FORMAT_EXT_R8_SNORM,             /* F:89 */
        GLES_TEXFMT_RG8_SNORM => f.format_ext = GC_TEX_FORMAT_EXT_G8R8_SNORM,          /* F:119 */
        GLES_TEXFMT_R8UI => f.format_ext = GC_TEX_FORMAT_EXT_R8I,                      /* F:90 */
        GLES_TEXFMT_R8I => {
            f.format_ext = GC_TEX_FORMAT_EXT_R8I; /* F:91 */
            f.config2 = GC_TEXDESC_CONFIG2_SIGNED_INT8;
        }
        GLES_TEXFMT_RG8UI => f.format_ext = GC_TEX_FORMAT_EXT_G8R8I, /* F:120 */
        GLES_TEXFMT_RG8I => {
            f.format_ext = GC_TEX_FORMAT_EXT_G8R8I; /* F:121 */
            f.config2 = GC_TEXDESC_CONFIG2_SIGNED_INT8;
        }
        GLES_TEXFMT_R16UI => f.format_ext = GC_TEX_FORMAT_EXT_R16I, /* F:102 */
        GLES_TEXFMT_R16I => {
            f.format_ext = GC_TEX_FORMAT_EXT_R16I; /* F:103 */
            f.config2 = GC_TEXDESC_CONFIG2_SIGNED_INT16;
        }
        GLES_TEXFMT_RG16UI => f.format_ext = GC_TEX_FORMAT_EXT_G16R16I, /* F:147 */
        GLES_TEXFMT_RG16I => {
            f.format_ext = GC_TEX_FORMAT_EXT_G16R16I; /* F:148 */
            f.config2 = GC_TEXDESC_CONFIG2_SIGNED_INT16;
        }
        /* no 128-bit TE format: Mesa's two G32R32 planes are not done here */
        GLES_TEXFMT_RGBA32UI | GLES_TEXFMT_RGBA32I | GLES_TEXFMT_RGBA32F => f.decoded = false,
        /* GL_R8 / GL_RG8 held narrow (issue #29198) are not built here: the
         * GL core keeps them in RGBA8 on the GC, whose 64-byte mip-level
         * alignment does not scale with the texel size. Mesa's rows would be
         * L8 with G and B swizzled to 0 (etnaviv_format.c:88) and EXT_G8R8
         * (:118). A stray binding samples the black texel, by name, rather
         * than its bytes read as A8B8G8R8. */
        GLES_TEXFMT_R8 | GLES_TEXFMT_RG8 => f.decoded = false,
        /* an owned depth texture's storage (GLES_TEXBIND_OWNED_DEPTH), never
         * a binding's `format`: the binding keeps the GL core's R32F, and
         * which descriptor samples the D24S8 words is the binding's `owned`
         * question, not this class's. Mesa's row for the storage would be
         * D24X8 with no INT_FILTER (etnaviv_format.c:180, :320); a stray
         * binding of the class samples the black texel, by name. */
        crate::backend::GLES_TEXFMT_D24S8 => f.decoded = false,
        /* the compressed sRGB blocks: the block row of the linear twin
         * (etnaviv looks a format up by its linear twin, etnaviv_format.c:278,
         * so SRGB8_ETC2 is EXT_NONE as ETC2_RGB8 is, :244, and
         * SRGB8_ALPHA8_ETC2_EAC is EXT_RGBA8_ETC2_EAC, :246), decoded from
         * the sRGB curve by SAMP_CTRL1's SRGB ([`samp_ctrl1`]) and, as every
         * sRGB format, off INT_FILTER (etnaviv_format.c:317-318). Both are
         * in GC_SAMPLED_TEXFMTS, so the GL core stores the blocks here. */
        GLES_TEXFMT_ETC2_SRGB_RGB => f = GcTexfmt { int_filter: false, ..unorm_format(GLES_TEXFMT_ETC2_RGB) },
        GLES_TEXFMT_ETC2_SRGB_RGBA => f = GcTexfmt { int_filter: false, ..unorm_format(GLES_TEXFMT_ETC2_RGBA) },
        /* the RGBA8 texel row, decoded by SAMP_CTRL1's SRGB ([`samp_ctrl1`]) */
        GLES_TEXFMT_SRGB8_A8 => f.format = GC_TEX_FORMAT_A8B8G8R8,
        GLES_TEXFMT_RGBA16F => f.format_ext = GC_TEX_FORMAT_EXT_A16B16G16R16F,
        GLES_TEXFMT_R16F => f.format_ext = GC_TEX_FORMAT_EXT_R16F,
        GLES_TEXFMT_R32F => f.format_ext = GC_TEX_FORMAT_EXT_R32F,
        /* a depth surface read in place (depth_sample.rs, test knob only): no
         * INT_FILTER for a Z/S format (etnaviv_format.c:320) */
        super::depth_sample::GC_TEXFMT_DEPTH_VIEW | super::depth_sample::GC_TEXFMT_DEPTH_COPY => {
            f.format = super::depth_sample::GC_TEX_FORMAT_D24X8;
            f.no_alpha = true;
        }
        _ => f = unorm_format(format),
    }
    f
}

pub use yakogl_core::gpu::vivante::is_wide128;

/// The format both G32R32 planes of a 128-bit class take: EXT_G32R32F for
/// RGBA32F and EXT_G32R32I for the two integer ones (etnaviv_format.c:
/// 229-233). No sign bit (CONFIG2 sign-extends 8- and 16-bit channels
/// only, etnaviv_texture_desc.c:187-189) and no INT_FILTER (not unorm).
/// `None` for any other class.
pub fn wide128_plane_format(format: u8) -> Option<GcTexfmt> {
    let ext = match format {
        GLES_TEXFMT_RGBA32F => GC_TEX_FORMAT_EXT_G32R32F,
        GLES_TEXFMT_RGBA32UI | GLES_TEXFMT_RGBA32I => GC_TEX_FORMAT_EXT_G32R32I,
        _ => return None,
    };
    Some(GcTexfmt {
        format: 0,
        format_ext: ext,
        compressed: false,
        no_alpha: false,
        config2: 0,
        int_filter: false,
        decoded: true,
    })
}

pub use yakogl_core::gpu::vivante::wide128_sampled;

pub use yakogl_core::gpu::vivante::float_depth_compare;

pub use yakogl_core::gpu::vivante::GC_HW_SAMPLER_SLOTS;

pub use yakogl_core::gpu::vivante::companion_slot;

/// Do a draw's own sampler slots fit the 32-entry array? The fragment stage
/// owns slots `0..fs_count`, its `fs_wide` companions follow, and the vertex
/// stage owns `vs_base..vs_base + vs_count` with `vs_base = fs_count +
/// fs_wide` (`VS_SAMPLER_BASE`). `Err(slot)` is the highest slot a stage
/// needs when it is past slot 31: the draw cannot be recorded, because a
/// descriptor written there lands off the array. (The companions are refused
/// one by one by `companion_slot`; they stay on the black texel.)
pub fn stage_slots_fit(fs_count: u32, fs_wide: u32, vs_count: u32) -> Result<(), u32> {
    let fs_last = fs_count.saturating_sub(1);
    let last = if vs_count > 0 { (fs_count + fs_wide + vs_count - 1).max(fs_last) } else { fs_last };
    if last < GC_HW_SAMPLER_SLOTS {
        Ok(())
    } else {
        Err(last)
    }
}

/// The unorm classes, the ones INT_FILTER may take.
fn unorm_format(format: u8) -> GcTexfmt {
    let mut f = GcTexfmt {
        format: 0,
        format_ext: 0,
        compressed: false,
        no_alpha: false,
        config2: 0,
        int_filter: true,
        decoded: true,
    };

    match format {
        GLES_TEXFMT_RGB565 => f.format = GC_TEX_FORMAT_R5G6B5,
        /* the GL core's narrow store of L8 / A8 / LA8 */
        GLES_TEXFMT_L8 => f.format = GC_TEX_FORMAT_L8,
        GLES_TEXFMT_A8 => f.format = GC_TEX_FORMAT_A8,
        GLES_TEXFMT_LA8 => f.format = GC_TEX_FORMAT_A8L8,
        GLES_TEXFMT_ETC2_RGB => {
            /* Mesa's EXT_NONE (F:244): the extended format 0 decodes ETC1 and
             * ETC2's T, H and planar modes; plain ETC1 decodes only ETC1 */
            f.format = 0;
            f.format_ext = GC_TEX_FORMAT_EXT_NONE;
            f.compressed = true;
            f.no_alpha = true;
        }
        GLES_TEXFMT_ETC2_RGBA => {
            f.format_ext = GC_TEX_FORMAT_EXT_RGBA8_ETC2_EAC;
            f.compressed = true;
        }
        GLES_TEXFMT_ETC2_RGB_PT => {
            f.format_ext = GC_TEX_FORMAT_EXT_RGB8_PUNCHTHROUGH_ALPHA1_ETC2;
            f.compressed = true;
        }
        /* RGBA8: R,G,B,A in memory as the GL core wrote it, unless the pixel
         * engine produced it */
        _ => f.format = GC_TEX_FORMAT_A8B8G8R8,
    }
    f
}

/// The four swizzle fields of CONFIG1: the format's own channels (`base`: the
/// depth-luminance (d, d, d, 1) and the no-alpha ONE) with the binding's
/// GL_TEXTURE_SWIZZLE_* composed on top. A component reads the channel
/// [`swizzle_source`] names, taken as the format supplies it; ZERO and ONE go
/// in as the constants. Mesa takes the view's swizzle the same way
/// (etnaviv_format.c:346-384, etnaviv_texture_desc.c:150-152). The identity
/// swizzle gives the format's own.
///
/// A 128-bit class keeps the identity: the descriptor is copied whole into
/// both planes (etnaviv_texture_desc.c:404-415), so a swizzle could only
/// permute inside each plane's (r, g) pair, and one reading the other
/// plane's channels cannot be done. The swizzle is ignored there until the
/// plane join learns it (docs/notes/gc-texture-swizzle-wrap.md section 4).
pub fn descriptor_swizzle(fmt: &GcTexfmt, t: &GlesTextureBind) -> [u32; 4] {
    const _: () = assert!(GC_SWIZZLE_0 == 4 && GC_SWIZZLE_1 == 5);
    let lum = t.depth_luminance != 0;
    /* D24X8 has one channel, the depth: GL's (d, 0, 0, 1) reads 0 in G and B
     * (Mesa's state tracker hands etnaviv the view swizzle (X, 0, 0, 1) for
     * a depth texture); the luminance one (d, d, d, 1) reads R there */
    let depth = fmt.format == super::depth_sample::GC_TEX_FORMAT_D24X8 && fmt.format_ext == 0;
    let gb = |c| {
        if lum {
            GC_SWIZZLE_R
        } else if depth {
            GC_SWIZZLE_0
        } else {
            c
        }
    };
    let base = [
        GC_SWIZZLE_R,
        gb(GC_SWIZZLE_G),
        gb(GC_SWIZZLE_B),
        if fmt.no_alpha || t.no_alpha != 0 { GC_SWIZZLE_1 } else { GC_SWIZZLE_A },
    ];
    if is_wide128(t.format) {
        return base;
    }
    core::array::from_fn(|k| match swizzle_source(k, t.swizzle[k]) {
        c @ 0..=3 => base[c],
        c => c as u32,
    })
}

/// Seamless cube-map filtering in this build's context: CONFIG1's
/// SEAMLESS_CUBE_MAP goes on a cube map's descriptor in an ES 3.0 build only.
/// ES 3.0 3.8.11 filters across face edges; ES 2.0 3.7.5 selects one face and
/// filters within it, with the face's wrap modes. Mesa turns it on in a GLES 3
/// context only (main/version.c, `CubeMapSeamless = _mesa_is_gles3(ctx)`), and
/// dEQP-GLES2's references filter seamlessly only for an ES 3.0-capable
/// context (es2fVertexTextureTests.cpp, `seamlessCubeMap = m_isES3Capable`).
/// An ES 2.0 build (`report-es2`) is not one: with the bit set the GC7000UL
/// failed 17 linear-filtered cube cases of the dEQP-GLES2 tree at b8b50d7f
/// (measured on the Armadillo-X2). The Mali's `frame::SEAMLESS_CUBE_MAP` is
/// the same rule.
pub const SEAMLESS_CUBE_MAP: bool = !crate::REPORT_ES2;

/// TEXDESC_CONFIG0, CONFIG1 and CONFIG2 of a binding: type, format,
/// addressing, swizzle, array bit and the integer sign. `tiled` is the
/// addressing of what is sampled (a block format, or the tiled copy).
/// A 128-bit class takes its G32R32 plane's words, the same for both
/// planes ([`wide128_plane_format`]; Mesa copies the descriptor whole,
/// etnaviv_texture_desc.c:404-410).
pub fn format_words(t: &GlesTextureBind, tiled: bool) -> [u32; 3] {
    format_words_as(t, tiled, false)
}

/// [`format_words`], with `depth24` naming `TEXTURE_FORMAT_D24X8` in place
/// of `t`'s class: an owned depth texture's D24S8 storage
/// (`GLES_TEXBIND_OWNED_DEPTH`, owned_desc.rs), or a linear depth texture
/// sampled with a compare from its D24X8 copy (tiled_copy.rs
/// [`super::tiled_copy::depth24`]).
pub(super) fn format_words_as(t: &GlesTextureBind, tiled: bool, depth24: bool) -> [u32; 3] {
    let mut fmt = if depth24 {
        gc_texfmt(super::depth_sample::GC_TEXFMT_DEPTH_VIEW)
    } else {
        wide128_plane_format(t.format).unwrap_or_else(|| gc_texfmt(t.format))
    };
    /* the channel order is the storage's, even when a tiled copy is sampled */
    /* B,G,R,A texels (an XRGB8888 image, or a texture a draw rendered into:
     * the GL core converted it then and says so in `bgra`) take the format
     * that puts them back in R,G,B,A for the shader */
    if fmt.format == GC_TEX_FORMAT_A8B8G8R8 && t.bgra != 0 {
        fmt.format = GC_TEX_FORMAT_A8R8G8B8;
    }
    /* A cube map, a 2D array and a 3D texture are one stack of layers here;
     * a 2D array is a volume to this part -- Mesa's translate_texture_target
     * returns TEXTURE_TYPE_3D for both -- and CONFIG1's TEXTURE_ARRAY bit is
     * what tells the two apart (see `build_descriptor`). */
    let hw_type = if t.type_ == GLES_TEXTYPE_CUBE {
        GC_TEX_TYPE_CUBE_MAP
    } else if t.type_ == GLES_TEXTYPE_3D || t.type_ == GLES_TEXTYPE_2D_ARRAY {
        GC_TEX_TYPE_3D
    } else {
        GC_TEX_TYPE_2D
    };
    let config0 = texdesc_type(hw_type)
        | texdesc_format(fmt.format)
        | texdesc_addressing_mode(if tiled { GC_TEX_ADDRESSING_TILED } else { GC_TEX_ADDRESSING_LINEAR });
    /* An RGB format has no alpha to read, and GL says such a texture samples
     * alpha as 1, so the descriptor's own swizzle says so -- Mesa writes
     * SWIZZLE_A = ONE for the same ETC1 texture (CONFIG1 0x00521000 against
     * 0x00321000 before this). Without it an ETC1 block comes back
     * transparent, whatever its colour. The same for every texture whose GL
     * base format has no alpha (`GlesTextureBind::no_alpha`: GL_RGB,
     * GL_LUMINANCE, RGB565, ...): its storage is RGBA8 or 565, and the alpha
     * byte of an RGBA8 one nobody wrote -- a texture rendered into but never
     * cleared -- is not 1. Mesa's descriptor for dEQP texture.vertex.2d's
     * GL_RGB texture reads SWIZZLE_A = ONE too (golden mode 26: CONFIG1
     * 0x08521000). An integer class takes the same ONE: Mesa's view of an
     * RGB integer texture held as RGBA does (get_texture_swiz,
     * etnaviv_format.c:346-384, takes the view's swizzle as it is). */
    /* A depth texture under GL_OES_depth_texture samples as luminance,
     * (d, d, d, 1) (`GlesTextureBind::depth_luminance`): green and blue read
     * the red channel of its R32F texels (alpha is already 1: `no_alpha`, or
     * the one-channel format's own). */
    let sw = descriptor_swizzle(&fmt, t);
    let config1 = texdesc_format_ext(fmt.format_ext)
        | texdesc_swizzle_r(sw[0])
        | texdesc_swizzle_g(sw[1])
        | texdesc_swizzle_b(sw[2])
        | texdesc_swizzle_a(sw[3])
        | if t.type_ == GLES_TEXTYPE_2D_ARRAY { GC_TEXDESC_TEXTURE_ARRAY } else { 0 }
        /* ES 3.0 3.8.11 (Texture Cube Maps): a cube map's edge texels are
         * shared with the adjacent face, so filtering that reaches past an
         * edge samples the neighbouring face, not the edge texel again.
         * The GC7000UL does this when CONFIG1's SEAMLESS_CUBE_MAP bit is
         * set; without it a cube filtered near an edge comes back wrong.
         * An ES 2.0 build filters within the one face ([`SEAMLESS_CUBE_MAP`]). */
        | if t.type_ == GLES_TEXTYPE_CUBE && SEAMLESS_CUBE_MAP { GC_TEXDESC_SEAMLESS_CUBE_MAP } else { 0 }
        | texdesc_halign(0);
    [config0, config1, GC_TEXDESC_CONFIG2_BASE | fmt.config2]
}

/// BASELOD's two fields of a binding ([`base_lod`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BaseLod {
    /// The level the sampler starts at: GL_TEXTURE_BASE_LEVEL as the GL
    /// core binds it (`GlesTextureBind::base_level`, `bind_base_level`).
    base: u32,
    /// The last level it may reach: the chain the binding hands over
    /// (`mip_levels`, already cut at GL_TEXTURE_MAX_LEVEL), never below
    /// `base`.
    max: u32,
}

/// BASELOD of `t` whose descriptor names `levels` levels from level 0, as
/// Mesa's BASELOD(first_level) | MAXLOD(min(last_level, res last_level))
/// (etnaviv_texture_desc.c:198-199). A base level past those levels is
/// GL_TEXTURE_MAX_LEVEL below the base level, which only a filter without
/// mipmaps reaches (a mipmap filter makes the texture incomplete, ES 3.0.6
/// 3.8.14): that filter reads the base level alone, so the range is that
/// one level. Both fields are four bits; the GL core keeps 16 levels.
fn base_lod(t: &GlesTextureBind, levels: u32) -> BaseLod {
    let base = u32::from(t.base_level).min(15);
    BaseLod { base, max: levels.saturating_sub(1).clamp(base, 15) }
}

/// The words of one texture descriptor.
type DescWords = [u32; GC_TEXDESC_BYTES / 4];

/// Build the descriptor hardware slot `slot` reads, and place it: the frame
/// arena's copy the open stream already gave the slot when the words are the
/// same ([`super::dedup::descriptor`]), else a new one. Returns its GPU
/// address, or 0 when the arena has no room. `plane` 1 is the companion of a
/// 128-bit binding: the same words, its level addresses each the level's
/// second plane (Mesa's companion, etnaviv_texture_desc.c:404-415); 0 is
/// every other descriptor.
fn build_descriptor(f: &mut GcFrame, slot: u32, t: &GlesTextureBind, plane: u32) -> u64 {
    let mut desc: DescWords = [0; GC_TEXDESC_BYTES / 4];
    fill_descriptor(&mut desc, t, plane);
    super::dedup::descriptor(slot, &desc, || {
        /* 64, not the descriptor's own 256 -- and the reason is "no measured
         * reason to change it", which is weaker than what this comment used to
         * claim. The claim it used to make was wrong, so it is written out here
         * rather than quietly deleted.
         *
         * It said that aligning to 256 costs twenty gl_test cases (32 of 38 at 64,
         * 12 of 38 at 256) by exhausting the frame arena. Both halves are false:
         *
         *   - The mechanism cannot happen. The allocation is GC_TEXDESC_BYTES
         *     either way; only the padding before it changes, by at most 192
         *     bytes. Exhausting the 1 MiB arena that way needs some 2,000 texture
         *     descriptors in a single frame, and gl_test records tens. The
         *     arithmetic was never done -- the explanation just sounded right.
         *   - The measurement does not reproduce. 20 runs of each build,
         *     alternating, offline shader table, nothing else holding the device:
         *     align 64 gave 30 of 38 in 20 runs out of 20, align 256 gave 30 in 16
         *     and 31 in 4, and the arena-full path below did not fire once in
         *     either column. The original 12 of 38 was almost certainly a second
         *     client running against a pool the previous one had left dirty (the
         *     collapse fixed in be1bd17), which put every reading taken that
         *     afternoon into the same trap -- a confound, not noise.
         *
         * So 64 stays because nothing measured asks for 256, not because 256 is
         * dangerous. Raising it is a hardware-documentation question (etnaviv is
         * said to align HALTI5 descriptors to their own size; unverified here),
         * and the regression set says it would cost nothing. */
        let (cpu, gpu) = f.arena_alloc(GC_TEXDESC_BYTES, 64)?;
        // SAFETY: the arena handed out GC_TEXDESC_BYTES at `cpu`, 64-byte
        // aligned, and nothing else refers to them.
        unsafe { core::ptr::copy_nonoverlapping(desc.as_ptr(), cpu as *mut u32, desc.len()) };
        Some(gpu)
    })
    .unwrap_or(0)
}

/// The words of `t`'s descriptor into `desc` (all zero on entry).
fn fill_descriptor(desc: &mut DescWords, t: &GlesTextureBind, plane: u32) {
    /* a binding whose storage this back end owns (owned.rs) is that one
     * TILED resource: Mesa's words for it (owned_desc.rs), plane 1 the
     * companion's. The levels are the ones the binding hands over, through
     * BASELOD's base level; each is where the storage's layout has it. */
    if t.owned != 0 {
        let levels = t.mip_levels.max(t.base_level.saturating_add(1)).clamp(1, super::owned::MAX_LEVELS as u8);
        let words = super::owned::bind_layout(t, levels)
            .and_then(|l| super::owned_desc::owned_descriptor(&l, t, t.base_gpu))
            .and_then(|d| if plane == 1 { d.companion } else { Some(d.words) });
        if let Some(w) = words {
            *desc = w;
            return;
        }
        /* never for a binding the GL core marked: its layout is this
         * module's own answer */
        crate::glog_once!("vivante: an owned binding has no owned descriptor (format {})", t.format);
    }
    let fmt = wide128_plane_format(t.format).unwrap_or_else(|| gc_texfmt(t.format));
    /* a mipmapped layered texture, and one with 64-bit texels, is sampled
     * from its tiled copy (tiled_copy.rs) */
    let copy = super::tiled_copy::lookup(t, super::backend::gc_kick_id());
    let levels = t.mip_levels.max(1) as usize;
    /* A cube map, a 2D array and a 3D texture are one stack of layers here and
     * the texture unit walks it: the type says which, SLICE is the step from
     * one layer to the next, and 3D_CONFIG's depth is how many a volume has.
     * Mesa's descriptor for a 6 x 8x8 cube reads TYPE 5, SIZE 8x8 and
     * SLICE = stride * height, which is this.
     *
     * SLICE is one value, level 0's, while a level's layer step halves with
     * it; the levels themselves are placed below, all layers each. Where the
     * hardware takes a level's layer step from is not measured: with one
     * LINEAR_STRIDE for the chain, stride * its own height is what the GL
     * core stores (dEQP texturecube on the board is the check). */
    let volume = t.type_ == GLES_TEXTYPE_3D || t.type_ == GLES_TEXTYPE_2D_ARRAY;
    /* A 2D array is a volume to this part (`format_words`'s type) and
     * CONFIG1's TEXTURE_ARRAY bit is what tells the two apart (an array's
     * layers do not filter into each other). A cube's six faces are not a
     * depth: 3D_CONFIG stays 1. */
    let depth = if volume { t.layers.max(1) as u32 } else { 1 };
    /* GL_TEXTURE_BASE_LEVEL and the last level sampled
     * (docs/notes/gc-texture-lod.md): BASELOD's two fields, and the extent
     * the descriptor gives is the base level's, as Mesa's
     * (etnaviv_texture_desc.c:155-158, 198-199); the level addresses below
     * stay level 0's chain, all of it. */
    let range = base_lod(t, levels as u32);
    let (base_w, base_h) = ((t.width >> range.base).max(1), (t.height >> range.base).max(1));
    let base_depth = if t.type_ == GLES_TEXTYPE_3D { (depth >> range.base).max(1) } else { depth };

    /* W11 (`gc_tiled_chain`): a texture whose mip chain is held tiled, or a
     * level of such a chain a level draw samples, is read from the chain with
     * `tex_layout::tiled_chain`'s words (TILED, HALIGN SIXTEEN, each level's
     * own address). None (always with the knob off): the words below. */
    if let Some(c) = super::mipmap::tiled_sample(t) {
        let [config0, config1, config2] = format_words(t, true);
        desc[GC_TEXDESC_CONFIG0 as usize / 4] = config0;
        desc[GC_TEXDESC_CONFIG1 as usize / 4] = config1 | c.config1_halign;
        desc[GC_TEXDESC_CONFIG2 as usize / 4] = config2;
        desc[GC_TEXDESC_LINEAR_STRIDE as usize / 4] = c.linear_stride;
        desc[GC_TEXDESC_SIZE as usize / 4] = texdesc_size_width(t.width) | texdesc_size_height(t.height);
        desc[GC_TEXDESC_LOG_SIZE_EXT as usize / 4] =
            texdesc_log_width(log2_fixp88(t.width)) | texdesc_log_height(log2_fixp88(t.height));
        desc[GC_TEXDESC_BASELOD as usize / 4] = texdesc_baselod_base(0) | texdesc_baselod_max(c.levels - 1);
        desc[GC_TEXDESC_VOLUME as usize / 4] = log2_fixp88(1);
        desc[GC_TEXDESC_SLICE as usize / 4] = c.slice;
        desc[GC_TEXDESC_3D_CONFIG as usize / 4] = texdesc_3d_depth(1);
        for (lod, a) in c.lod.iter().enumerate().take(c.levels as usize) {
            desc[texdesc_lod_addr(lod as u32) as usize / 4] = *a as u32;
        }
        return;
    }

    /* W10 (`gc_tiled_sample`): a single-level RGBA8 texture whose storage
     * has a TILED shadow in the open stream is sampled from the shadow, with
     * `tiled_rt::sampler_words_of`'s words (TILED, HALIGN SIXTEEN, level 0
     * the shadow; TX_CTRL stays 0, no tile status). None: today's words. */
    if let Some(sw) = super::backend::tiled_rt_sample(t) {
        let [_, _, config2] = format_words(t, true);
        desc[GC_TEXDESC_CONFIG0 as usize / 4] = sw.config0;
        desc[GC_TEXDESC_CONFIG1 as usize / 4] = sw.config1;
        desc[GC_TEXDESC_CONFIG2 as usize / 4] = config2;
        desc[GC_TEXDESC_LINEAR_STRIDE as usize / 4] = sw.linear_stride;
        desc[GC_TEXDESC_SIZE as usize / 4] = texdesc_size_width(t.width) | texdesc_size_height(t.height);
        desc[GC_TEXDESC_LOG_SIZE_EXT as usize / 4] =
            texdesc_log_width(log2_fixp88(t.width)) | texdesc_log_height(log2_fixp88(t.height));
        desc[GC_TEXDESC_BASELOD as usize / 4] = texdesc_baselod_base(0) | texdesc_baselod_max(0);
        desc[GC_TEXDESC_VOLUME as usize / 4] = log2_fixp88(1);
        desc[GC_TEXDESC_SLICE as usize / 4] = sw.slice;
        desc[GC_TEXDESC_3D_CONFIG as usize / 4] = texdesc_3d_depth(1);
        desc[texdesc_lod_addr(0) as usize / 4] = sw.lod0 as u32;
        return;
    }

    /* a SUPER_TILED depth surface sampled in place (depth_sample.rs
     * `tiled_view_binding`): TILED addressing with HALIGN SUPER_TILED, the
     * words of `depth_sample::copy_sampler_words` */
    let super_tiled_depth = t.format == super::depth_sample::GC_TEXFMT_DEPTH_COPY;
    let tiled = fmt.compressed || copy.is_some() || super_tiled_depth;
    /* a depth texture under a compare is sampled from its D24X8 copy, the
     * only depth format the texture engine compares (tiled_copy.rs
     * `depth24`, docs/notes/gc-shadow-compare.md section 9); a lookup with
     * no copy (no CPU view) keeps the R32F words */
    let depth24 = copy.is_some() && super::tiled_copy::depth24(t);
    let [config0, config1, config2] = format_words_as(t, tiled, depth24);
    desc[GC_TEXDESC_CONFIG0 as usize / 4] = config0;
    /* a copy the resolve engine made is padded to 16x4 (tiled_copy.rs
     * `rs_fits`), Mesa's TILED layout when the RS may touch it
     * (etnaviv_resource.c:382) */
    let halign = copy.map_or(if super_tiled_depth { GC_TEXTURE_HALIGN_SUPER_TILED } else { 0 }, |(_, _, _, h)| h);
    desc[GC_TEXDESC_CONFIG1 as usize / 4] = config1 | texdesc_halign(halign);
    desc[GC_TEXDESC_CONFIG2 as usize / 4] = config2;
    /* A block format's rows are rows of blocks, not of texels: the GL core
     * lays ceil(w/4) of them side by side
     * (`YakoglBackend::compressed_blocks_in_rows`), so the pitch is that many
     * block bytes. Taking it from stride_texels instead made it twice too
     * wide, and the sampler read the next row of blocks halfway through this
     * one. */
    desc[GC_TEXDESC_LINEAR_STRIDE as usize / 4] = if fmt.compressed {
        t.width.div_ceil(4) * block_bytes(t.format)
    } else if copy.is_some() {
        /* the tiled copy's level-0 row of texels, 4-aligned (Mesa's
         * levels[0].stride for a tiled layout; a plane's 8-byte texels for a
         * 128-bit class, etnaviv_resource.c:315-329) */
        t.width.next_multiple_of(4) * super::tiled_copy::copy_bpp(t)
    } else {
        t.stride_texels * gles_texfmt_bytes(t.format)
    };
    desc[GC_TEXDESC_SIZE as usize / 4] = texdesc_size_width(base_w) | texdesc_size_height(base_h);
    desc[GC_TEXDESC_LOG_SIZE_EXT as usize / 4] =
        texdesc_log_width(log2_fixp88(base_w)) | texdesc_log_height(log2_fixp88(base_h));
    desc[GC_TEXDESC_BASELOD as usize / 4] = texdesc_baselod_base(range.base) | texdesc_baselod_max(range.max);
    desc[GC_TEXDESC_VOLUME as usize / 4] = log2_fixp88(base_depth);
    /* The step from one layer to the next is the whole image, and a block
     * format's rows are block rows: a 16x8 ETC1 texture is four blocks by two,
     * not by eight. Mesa writes SLICE 0x40 for that texture where height gave
     * 0x100, four times too far. */
    desc[GC_TEXDESC_SLICE as usize / 4] = match copy {
        /* the copy's level-0 layer, tile-padded */
        Some((_, _, slice, _)) => slice,
        /* a 64x64-padded level's layer (etnaviv_resource.c:331) */
        None if super_tiled_depth => {
            desc[GC_TEXDESC_LINEAR_STRIDE as usize / 4] * super::layout::align_up(t.height, super::layout::SUPER_TILE)
        }
        None => {
            desc[GC_TEXDESC_LINEAR_STRIDE as usize / 4] * if fmt.compressed { t.height.div_ceil(4) } else { t.height }
        }
    };
    desc[GC_TEXDESC_3D_CONFIG as usize / 4] = texdesc_3d_depth(base_depth);

    /* The mip chain, level 0 first.
     *
     * Two things about the layout, both of which the GL core keeps for this
     * backend (`YakoglBackend::mip_level_align`). There is one LINEAR_STRIDE
     * for all sixteen levels, so every level's rows are that far apart and a
     * level is stride * its own height -- working the size out from the
     * level's own width instead put level 1 a row short and sent the sampler
     * into level 2. And a level is fetched from a 64-byte boundary, so each
     * one starts on a multiple of that; at +0x60, level 2 of a 4x4 chain was
     * read as the level 1 that sits at +0x40.
     *
     * And a level holds every layer: a cube's level i is its six faces at
     * (w >> i) x (h >> i), then level i + 1 (gl/texture.rs chain_layout;
     * Mesa's setup_miptree, etnaviv_resource.c, sizes a level as
     * array_size * layer_stride the same way). Stepping one face per level
     * put a mipmapped cube's level 1 inside level 0's second face: dEQP's
     * fragment texturecube (nine levels) failed on the i.MX8MP while the
     * vertex one (one level) passed (2026-09-24).
     */
    if let Some((copy_gpu, off, _, _)) = copy {
        for (lod, o) in off.iter().enumerate().take(levels.min(16)) {
            let half = if plane == 1 { super::tiled_copy::second_plane_offset(t, lod as u32) } else { 0 };
            desc[texdesc_lod_addr(lod as u32) as usize / 4] = (copy_gpu + (*o + half) as u64) as u32;
        }
        return;
    }
    let layers = t.layers.max(1) as u32;
    let (mut level_w, mut level_h) = (t.width, t.height);
    let mut level_gpu = t.base_gpu;
    /* through BASELOD's base level too where GL_TEXTURE_MAX_LEVEL cut the
     * chain below it (`base_lod`): that level's address, placed as every
     * other level is */
    for lod in 0..(range.max as usize + 1).max(levels).min(16) {
        level_gpu = (level_gpu + GC_TEXDESC_LOD_ALIGN as u64 - 1) & !(GC_TEXDESC_LOD_ALIGN as u64 - 1);
        desc[texdesc_lod_addr(lod as u32) as usize / 4] = level_gpu as u32;
        let bytes = if fmt.compressed {
            if lod == 0 {
                t.bytes
            } else {
                level_w.div_ceil(4) * level_h.div_ceil(4) * block_bytes(t.format) * layers
            }
        } else {
            t.stride_texels * level_h * gles_texfmt_bytes(t.format) * layers
        };
        level_gpu += bytes as u64;
        level_w = if level_w > 1 { level_w / 2 } else { 1 };
        level_h = if level_h > 1 { level_h / 2 } else { 1 };
    }
}

/// Sampler state and the descriptor address for one hardware slot. Takes the
/// whole frame rather than its command writer: the descriptor is built in the
/// frame's arena first, and the two borrows are one after the other.
/// Does `t`'s sampler take SAMP_CTRL0's INT_FILTER? Mesa's rule
/// (etnaviv_format.c texture_use_int_filter, reached from
/// etnaviv_texture_desc.c; tools/vivante golden mode 26 carries the bit): a
/// UNORM, non-sRGB format that is not ASTC, R10G10B10A2 or ETC2 R11/RG11,
/// on anything but a 3D texture, with no anisotropy. Of ours that is every
/// 8-bit and 5/6-bit format and the linear ETC ones ([`GcTexfmt::int_filter`]);
/// the float, snorm, integer, sRGB (texel or block) and 10-bit ones are not.
/// In both stages. The
/// GL core stores a depth texture in RGBA8 and the binding does not say so,
/// so a depth texture takes the bit where Mesa leaves it off.
fn int_filter_wanted(t: &GlesTextureBind) -> bool {
    t.type_ != GLES_TEXTYPE_3D && gc_texfmt(t.format).int_filter
}

/// SAMP_CTRL1 of a binding: Mesa's constant UNK1 (etnaviv_texture_desc.c:
/// 116), with SRGB for every sRGB class (:246-247, `util_format_is_srgb`):
/// the texel one, whose texels are the A8B8G8R8 row's, and the two
/// compressed ones, whose blocks are their linear twins' (etnaviv translates
/// an sRGB format through its linear twin, etnaviv_format.c:278).
fn samp_ctrl1(t: &GlesTextureBind) -> u32 {
    let srgb = matches!(t.format, GLES_TEXFMT_SRGB8_A8 | GLES_TEXFMT_ETC2_SRGB_RGB | GLES_TEXFMT_ETC2_SRGB_RGBA);
    GC_SAMP_CTRL1_UNK1 | if srgb { GC_SAMP_CTRL1_SRGB } else { 0 }
}

/// One hardware slot's sampler words and descriptor address, as
/// [`emit_slot`] chose them; [`write_slots`] writes them into the stream.
#[derive(Clone, Copy)]
struct SlotWords {
    slot: u32,
    samp_ctrl0: u32,
    samp_ctrl1: u32,
    lod_minmax: u32,
    desc_gpu: u32,
}

/// Every slot one draw programs, in the order they are written: each
/// binding's slot then its companion's, the fragment stage's first, then
/// the declared samplers with nothing bound. Each slot is programmed once
/// and `stage_slots_fit` keeps them below GC_HW_SAMPLER_SLOTS.
struct DrawSlots {
    n: usize,
    at: [SlotWords; GC_HW_SAMPLER_SLOTS as usize],
}

impl DrawSlots {
    const fn new() -> Self {
        DrawSlots {
            n: 0,
            at: [SlotWords { slot: 0, samp_ctrl0: 0, samp_ctrl1: 0, lod_minmax: 0, desc_gpu: 0 };
                GC_HW_SAMPLER_SLOTS as usize],
        }
    }

    /// False when the list is full, which `stage_slots_fit` rules out.
    fn push(&mut self, w: SlotWords) -> bool {
        let Some(at) = self.at.get_mut(self.n) else { return false };
        *at = w;
        self.n += 1;
        true
    }

    fn as_slice(&self) -> &[SlotWords] {
        &self.at[..self.n]
    }
}

/// Program `slot` for `t`, and, for a 128-bit binding sampled as two planes,
/// `companion` for its second plane ([`companion_slot`]): their sampler
/// words and descriptors chosen, the descriptors placed in the frame arena,
/// and both listed in `out` for [`write_slots`]. 0, or -ENOMEM / -ENOTSUP: the draw is
/// refused.
fn emit_slot(f: &mut GcFrame, out: &mut DrawSlots, slot: u32, t: &GlesTextureBind, companion: Option<u32>) -> i32 {
    /* GL ES 2.0 section 3.7.10: a texture that is not complete samples
     * (0,0,0,1) everywhere, whatever its texels hold. The GL core decides
     * which those are; here the binding becomes the backend's own 1x1 opaque
     * black texel instead. */
    /* A class the descriptor has no format for is never in
     * GC_SAMPLED_TEXFMTS, so the GL core does not store one; should a binding
     * of one arrive anyway it samples the black texel, said by name, rather
     * than texels read as another format. A 128-bit class (docs/es3/
     * gc-formats.md section 3; in the mask, [`wide128_sampled`]) is sampled
     * as Mesa samples it: two G32R32 planes of the tiled copy, the second at
     * its companion slot -- or, with no companion slot or no copy, the black
     * texel in both, by name. */
    let wide = wide128_sampled(t);
    /* the planes are the tiled copy's, or the storage's own when the back
     * end owns its layout (owned.rs) */
    let planes = wide
        && companion.is_some()
        && (t.owned != 0 || super::tiled_copy::lookup(t, super::backend::gc_kick_id()).is_some());
    let undecoded = t.incomplete == 0 && !gc_texfmt(t.format).decoded && !planes;
    if undecoded && wide {
        crate::glog_once!(
            "vivante: 128-bit texel format {} has {}; sampled as black",
            t.format,
            if companion.is_none() { "no companion sampler slot" } else { "no tiled plane copy" }
        );
    } else if undecoded {
        crate::glog_once!("vivante: texel format {} has no texture descriptor format; sampled as black", t.format);
    }
    let black;
    let t = if t.incomplete != 0 || undecoded {
        black = GlesTextureBind {
            unit: t.unit,
            format: crate::backend::GLES_TEXFMT_RGBA8,
            base_gpu: super::backend::black_texel_gpu(),
            width: 1,
            height: 1,
            stride_texels: 1,
            bytes: 4,
            mip_levels: 1,
            wrap_s: GLES_WRAP_CLAMP_TO_EDGE,
            wrap_t: GLES_WRAP_CLAMP_TO_EDGE,
            /* no compare: ZERO's 0 would be GL_NEVER under
             * COMPARE_REF_TO_TEXTURE, and the stand-in reads (0,0,0,1) */
            compare_op: 16,
            ..GlesTextureBind::ZERO
        };
        &black
    } else {
        t
    };
    /* the depth-sampling experiment's surface instead of the stale texels
     * (depth_sample.rs; a binding carries a depth id only after its answer) */
    let view;
    let t = if t.depth_id != 0 && t.incomplete == 0 {
        match super::depth_sample::binding(t, super::backend::gc_kick_id()) {
            Ok(mut v) => {
                /* a view of another surface (the PE's, or its RS copy) is
                 * not the texture's owned storage the binding's `owned`
                 * names (an owned depth texture, GLES_TEXBIND_OWNED_DEPTH) */
                if v.base_gpu != t.base_gpu {
                    v.owned = crate::backend::GLES_TEXBIND_LINEAR;
                }
                view = v;
                &view
            }
            Err(e) => return e,
        }
    } else {
        t
    };
    let desc_gpu = build_descriptor(f, slot, t, 0);
    /* The companion: plane 1's descriptor where there are planes; the black
     * texel's where a reserved companion has none, so the slot never keeps
     * the previous draw's descriptor. Built straight after plane 0's, as
     * Mesa allocates the two together (etnaviv_texture_desc.c:378-379). */
    let companion_gpu = match companion {
        Some(y) if planes => build_descriptor(f, y, t, 1),
        Some(_) => desc_gpu,
        None => 1, /* nothing to build: never 0 */
    };
    /* S and T wrap independently in GL, and this used to send the S mode on
     * both axes: a texture with S clamped and T repeating, which is how
     * gl_test's conic gradient and FemtoVG's stroke dash sample their ramps,
     * came out clamped in T as well.
     *
     * A dimension one texel wide has one texel, so every wrap mode maps every
     * coordinate on that axis to it and clamp is exactly equivalent. That is
     * true of any hardware, but it is not idle here: gl_test case 24 samples
     * a 1x1 texture and never sets a wrap mode, so it takes GL's default of
     * repeat, and it is the one textured case on this part that came back
     * black while every passing one asked for clamp. */
    /* GL's three wrap modes; the GC7000's TEX_WRAP happens to number them the
     * same way. A one-texel axis always clamps: repeating or mirroring it
     * would sample outside the image. */
    let gc_wrap = |w: u8, one_texel: bool| -> u32 {
        if one_texel {
            return GC_TEX_WRAP_CLAMP_TO_EDGE;
        }
        match w {
            GLES_WRAP_CLAMP_TO_EDGE => GC_TEX_WRAP_CLAMP_TO_EDGE,
            GLES_WRAP_MIRRORED_REPEAT => GC_TEX_WRAP_MIRROR_REPEAT,
            _ => GC_TEX_WRAP_REPEAT,
        }
    };
    let uwrap = gc_wrap(t.wrap_s, t.width <= 1);
    let vwrap = gc_wrap(t.wrap_t, t.height <= 1);
    /* W is the third axis of a 3D texture. A 2D, cube or array lookup has no
     * third coordinate and keeps S there (tests/gc_npot_repeat.rs pins it);
     * a 2D array's layer is selected, not wrapped. */
    let wwrap = if t.type_ == GLES_TEXTYPE_3D { gc_wrap(t.wrap_r, t.layers <= 1) } else { uwrap };

    if desc_gpu == 0 || companion_gpu == 0 {
        /* The arena is full: `build_descriptor` allocates there and returns 0
         * for nothing else. Emitting the draw with the slot unprogrammed is
         * what this did, and it renders black with no GL error. No run has
         * ever been seen to reach this path -- it is here so that if one ever
         * does, it says so instead of quietly drawing the wrong picture. */
        crate::glog_once!(
            "vivante: no room in the frame arena for unit {slot}'s {GC_TEXDESC_BYTES}-byte texture descriptor"
        );
        return -ENOMEM;
    }
    let samp_ctrl0 = samp_ctrl0_word(t, uwrap, vwrap, wwrap);
    let lod_minmax = samp_lod_minmax_word(t);
    let words = SlotWords { slot, samp_ctrl0, samp_ctrl1: samp_ctrl1(t), lod_minmax, desc_gpu: desc_gpu as u32 };
    /* the companion takes the same sampler state, written right after its
     * binding's, as Mesa writes it (etnaviv_texture_desc.c:499-513) */
    let companion = companion.map(|y| SlotWords { slot: y, desc_gpu: companion_gpu as u32, ..words });
    if !out.push(words) || companion.is_some_and(|w| !out.push(w)) {
        crate::glog_once!("yakogl/vivante: a draw programs more sampler slots than the hardware has: draw refused");
        return -ENOTSUP;
    }
    0
}

/// SAMP_CTRL0 for `t` with its wraps already chosen: the wraps, the MIN, MIP
/// and MAG filters, UNK21, INT_FILTER and the depth compare.
///
/// The compare (docs/notes/gc-shadow-compare.md 4.1, Mesa's texture-engine
/// route for a HALTI2+ core): under GL_COMPARE_REF_TO_TEXTURE
/// (`compare_op & 16 == 0`) COMPARE_ENABLE and the function by name
/// ([`GC_COMPARE_FUNC`]; etnaviv_texture_desc.c:112-113), and a LINEAR mip
/// filter becomes NEAREST, as Mesa does for a depth view
/// (etnaviv_texture_desc.c:324-328; only a depth texture has a compare mode
/// in GL). MIN and MAG stay: the texture engine filters the compare results
/// (PCF). `compare_op & 8` (fixed-point depth) does not reach the word. A
/// float depth binding the shader compares (`float_depth_compare`, the
/// note's section 10) keeps the same word on its `EXT_R32F` texels, as
/// Mesa's sampler state keeps the compare for its emulated `Z32_FLOAT`
/// (etnaviv_texture_desc.c:112-113 reads the gallium state, not the
/// format): the engine does not compare on that format (x2-gles3-rerun4),
/// and the plain look-up the shader makes hands it no reference. Under
/// GL_NONE (bit 4) the word is what it was before compares.
///
/// Only a depth binding compares ([`compares_depth`]): ES 3.0.6 3.8.15 applies
/// the compare mode to a DEPTH_COMPONENT or DEPTH_STENCIL texture alone, and
/// the back end's own draws (mipmap.rs's generator, backend.rs's MSAA
/// reload) build their RGBA8 / RGB565 binds from `GlesTextureBind::ZERO`,
/// whose `compare_op` 0 would otherwise read as GL_NEVER under
/// COMPARE_REF_TO_TEXTURE.
fn samp_ctrl0_word(t: &GlesTextureBind, uwrap: u32, vwrap: u32, wwrap: u32) -> u32 {
    let compare = compares_depth(t);
    /* an owned depth texture is sampled as D24X8 (owned_desc.rs), a format
     * the engine compares on: where the shader compares a float depth
     * (`float_depth_compare`, keyed per draw by the GL core) the engine must
     * not compare first, or the shader would compare the engine's 0/1 */
    let engine_compare = compare && !shader_compares_owned_depth(t);
    let mip = match t.mip_filter {
        2 if compare => GC_TEX_FILTER_NEAREST,
        2 => GC_TEX_FILTER_LINEAR,
        1 => GC_TEX_FILTER_NEAREST,
        _ => GC_TEX_FILTER_NONE,
    };
    samp_uwrap(uwrap)
        | samp_vwrap(vwrap)
        | samp_wwrap(wwrap)
        | samp_min(if t.min_linear != 0 { GC_TEX_FILTER_LINEAR } else { GC_TEX_FILTER_NEAREST })
        | samp_mip(mip)
        | samp_mag(if t.linear_filter != 0 { GC_TEX_FILTER_LINEAR } else { GC_TEX_FILTER_NEAREST })
        | GC_SAMP_CTRL0_UNK21
        | if int_filter_wanted(t) { GC_SAMP_INT_FILTER } else { 0 }
        | if engine_compare {
            GC_SAMP_COMPARE_ENABLE | samp_compare_func(GC_COMPARE_FUNC[(t.compare_op & 7) as usize])
        } else {
            0
        }
}

/// Does the texture engine compare for `t`: GL_COMPARE_REF_TO_TEXTURE
/// (`compare_op` bit 4 clear) on a depth binding? A depth texture is the R32F
/// class here (src/gl/texture.rs stores every DEPTH_COMPONENT* and
/// DEPTH*_STENCIL8 texture as `GLES_TEXFMT_R32F`), sampled from its owned
/// D24S8 storage as D24X8 (owned_desc.rs, `GLES_TEXBIND_OWNED_DEPTH`), or,
/// not owned, under a compare from its D24X8 tiled copy (tiled_copy.rs
/// `depth24`), or depth_sample.rs's D24X8 view or copy of the depth surface.
fn compares_depth(t: &GlesTextureBind) -> bool {
    t.compare_op & 16 == 0
        && matches!(
            t.format,
            GLES_TEXFMT_R32F | super::depth_sample::GC_TEXFMT_DEPTH_VIEW | super::depth_sample::GC_TEXFMT_DEPTH_COPY
        )
}

/// Does the shader, not the texture engine, compare the shadow look-ups of
/// an owned depth texture (`GLES_TEXBIND_OWNED_DEPTH`)? A float depth under
/// a compare ([`float_depth_compare`]) in a build with the in-process
/// compiler, which alone keys the shader compare (gl/draw.rs
/// `shadow_compares`). Its plain D24X8 look-up hands the shader the depth;
/// the reference stays unclamped (ES 3.0.6 3.8.15.1).
fn shader_compares_owned_depth(t: &GlesTextureBind) -> bool {
    t.owned == crate::backend::GLES_TEXBIND_OWNED_DEPTH && cfg!(feature = "shaderc-online") && float_depth_compare(t)
}

/// SAMP_LOD_MINMAX for `t`: GL_TEXTURE_MIN_LOD and GL_TEXTURE_MAX_LOD
/// (`GlesTextureBind::lod_range`, the sampler object's when one is bound,
/// else the texture's) in the register's 5.8 fixed point, as Mesa's
/// etnaviv builds it (etnaviv_texture_desc.c:86-123, Mesa 26.2.1):
///
/// - each value clamped to [-16, 15 + 255/256] and scaled by 256
///   (`etna_lod_to_fixp58`), its low 16 bits in the field: 0xfff is the
///   largest, which GL's default 1000 saturates to;
/// - the minimum never below 0: Mesa's GL core stores
///   `MAX2(param, 0.0f)` for MIN_LOD (main/samplerobj.c:702, texobj.c:385;
///   "Gallium doesn't allow negative numbers"), so GL's default -1000 and
///   every negative MIN_LOD are 0, which is what this register always held;
/// - the maximum at least 4 (1/64 of a level) when the minifying and
///   magnifying filters differ, compared as Mesa's unsigned `MAX2` does (a
///   negative maximum, two's complement in 32 bits, stays what it is).
///
/// The range is relative to the base level, as GL's lambda is (ES 3.0.6
/// 3.8.10.1): Mesa writes it unchanged beside the descriptor's
/// BASELOD(first_level), and so does this ([`base_lod`]).
///
/// The bind already holds the values in 1/256 of a level
/// (`GlesTextureBind::LOD_ONE`), rounded down, which is the field's own unit;
/// Mesa truncates toward zero, which differs only for a negative maximum's
/// last 1/256. A bind without `lod_set` (every ES 2.0 draw, and the back
/// end's own draws from `GlesTextureBind::ZERO`) is GL's defaults: min 0,
/// max 0xfff, the word this register held before it carried the range.
fn samp_lod_minmax_word(t: &GlesTextureBind) -> u32 {
    const FP58_MIN: i32 = -16 * 256;
    let (min, max) = if t.lod_set == 0 {
        (0, GC_SAMP_LOD_FP58_MAX)
    } else {
        let fp58 = |v: i16| i32::from(v).clamp(FP58_MIN, GC_SAMP_LOD_FP58_MAX as i32) as u32;
        (fp58(t.min_lod.max(0)), fp58(t.max_lod))
    };
    let max_floor = if t.min_linear != t.linear_filter { 4 } else { 0 };
    samp_lod_max(max.max(max_floor)) | samp_lod_min(min)
}

/// One slot's sampler registers and its descriptor address.
fn write_sampler(c: &mut GcCmd, w: &SlotWords, inval: &mut u32) {
    let slot = w.slot;
    c.state(nte_descriptor_tx_ctrl(slot), 0); /* no tile status */
    c.state(nte_descriptor_samp_ctrl0(slot), w.samp_ctrl0);
    c.state(nte_descriptor_samp_ctrl1(slot), w.samp_ctrl1);
    /*
     * The sampler's own LOD range, GL_TEXTURE_MIN_LOD and GL_TEXTURE_MAX_LOD
     * ([`samp_lod_minmax_word`]); ES 2.0 has no way to set either, so there
     * it is always 0 and the 1000 GL starts at, saturated to the field's
     * 0xfff.
     *
     * This once held the chain length instead, (levels - 1) << 8, on the
     * reasoning that the LOD should not run past the last level. The last
     * level is already named by the descriptor's BASELOD, so that was a
     * second clamp on the same thing -- and it sat exactly on the LOD a
     * minified draw of the last level asks for, which is why level 1 could be
     * fetched and level 2 could not. Mesa writes the sampler's range here and
     * nothing else.
     */
    c.state(nte_descriptor_samp_lod_minmax(slot), w.lod_minmax);
    c.state(nte_descriptor_samp_lod_bias(slot), 0);
    c.state(nte_descriptor_samp_anisotropy(slot), 0);
    write_desc_addr(c, slot, w.desc_gpu, inval);
}

/// Point `slot` at the descriptor at `addr`, and mark the slot's cached copy
/// for invalidation once every address of the draw is written, as Mesa does
/// (etnaviv_texture_desc.c 605-610, Mesa main c8ce6c8bdfbb): all addresses
/// first, then all invalidates. On the i.MX8MP (GC7000UL) a slot whose
/// INVALIDATE followed its own ADDR write, interleaved with the next slot's,
/// was sometimes read with the previous draw's descriptor: the vertex sampler
/// sampled a stale texture and dEQP uniform_api's two
/// sampler2D_samplerCube_both render cases hung the GPU. In Mesa's order the
/// board (gclab sampler_split) drew F3V1 240/240 and F4V1 150/150 right with
/// 0 GPU recoveries, where the old order drew vec4w 0/5 right with 5
/// recoveries, and uniform_api went from 1250 pass / 2 fail to 1252 / 0
/// (records/imx8mp/sampler-desc-seq/). A slot past the 32-bit mask (none
/// exists: GC_MAX_SAMPLERS slots a stage) is invalidated at once.
fn write_desc_addr(c: &mut GcCmd, slot: u32, addr: u32, inval: &mut u32) {
    c.state(nte_descriptor_addr(slot), addr);
    let bit = 1u32.checked_shl(slot).unwrap_or(0);
    if bit != 0 {
        *inval |= bit;
    } else {
        c.state(GC_NTE_DESCRIPTOR_INVALIDATE, GC_NTE_INVALIDATE_UNK29 | nte_invalidate_idx(slot));
    }
}

/// The end of a draw's descriptor writes: the deferred INVALIDATEs of the
/// slots in `pending`, in slot order. Nothing when the draw wrote no
/// descriptor.
fn emit_invalidates(c: &mut GcCmd, pending: u32) {
    for slot in 0..u32::BITS {
        if pending & (1 << slot) != 0 {
            c.state(GC_NTE_DESCRIPTOR_INVALIDATE, GC_NTE_INVALIDATE_UNK29 | nte_invalidate_idx(slot));
        }
    }
}

/// The draw's texture state: VS_SAMPLER_BASE, each slot's sampler words and
/// descriptor address, and the slots' INVALIDATEs. It is one state group
/// ([`super::dedup::Group::Textures`]): a draw whose textures, sampler
/// state and descriptors are the ones the stream's last draw wrote writes
/// none of it (Mesa's etnaviv writes them only under ETNA_DIRTY_SAMPLERS and
/// ETNA_DIRTY_SAMPLER_VIEWS). That holds because an unchanged descriptor
/// keeps its place in the arena ([`super::dedup::descriptor`]), so its
/// address, and the words the descriptor cache holds for the slot, are the
/// same. A texture whose texels changed keeps its descriptor: the texture
/// cache is flushed before every draw (`backend.rs` `emit_flushes`), which
/// is what makes the new texels visible.
///
/// `-ENOMEM` when a descriptor did not fit; the draw is then refused rather
/// than emitted without its texture, and nothing was written.
pub fn emit_textures(f: &mut GcFrame, d: &GcDraw) -> i32 {
    let mut slots = DrawSlots::new();
    let vs_base = match choose_slots(f, d, &mut slots) {
        Ok(v) => v,
        Err(rc) => return rc,
    };
    super::dedup::group(&mut f.w, super::dedup::Group::Textures, |c| write_slots(c, vs_base, slots.as_slice()));
    0
}

/// [`emit_textures`]'s words: VS_SAMPLER_BASE, each slot in `slots` in order,
/// then the INVALIDATEs.
fn write_slots(c: &mut GcCmd, vs_base: u32, slots: &[SlotWords]) {
    c.state(GC_VS_SAMPLER_BASE, vs_base);
    let mut inval = 0u32;
    for w in slots {
        write_sampler(c, w, &mut inval);
    }
    emit_invalidates(c, inval);
}

/// Every slot draw `d` programs, into `slots`, with their descriptors built;
/// Ok: the vertex stage's first slot (VS_SAMPLER_BASE).
fn choose_slots(f: &mut GcFrame, d: &GcDraw, slots: &mut DrawSlots) -> Result<u32, i32> {
    /* The vertex stage's slots start after every fragment slot: the ones the
     * draw binds and the ones the shader declares with nothing bound, which
     * get the black texel below -- counting only the bound ones put vertex
     * sampler 0 in the slot a declared-but-unbound fragment sampler takes. */
    let stage_count = |bound: &[GlesTextureBind], sh: &ShcShader| {
        bound
            .iter()
            .map(|t| t.unit as u32 + 1)
            .chain(declared_samplers(sh).map(|b| b as u32 + 1))
            .max()
            .unwrap_or(0)
            .max(bound.len() as u32)
    };
    let fs_count = stage_count(d.textures, d.fs);
    /* A 128-bit binding sampled as two planes takes a companion slot after
     * its stage's own, and the vertex stage starts after the fragment
     * stage's companions too (Mesa's unified packing, etnaviv_texture.c:
     * 301-322 and 434-438; docs/notes/gc-128bit-texture-sampling.md). With
     * no such binding this is the layout it always was. */
    let fs_wide = d.textures.iter().take(GC_MAX_SAMPLERS).filter(|t| wide128_sampled(t)).count() as u32;
    let vs_base = fs_count + fs_wide;
    let vs_count = stage_count(d.vs_textures, d.vs);
    if let Err(slot) = stage_slots_fit(fs_count, fs_wide, vs_count) {
        crate::glog_once!(
            "yakogl/vivante: a draw needs sampler slot {} but the hardware has {}: draw refused",
            slot,
            GC_HW_SAMPLER_SLOTS
        );
        return Err(-ENOTSUP);
    }

    /* the fragment stage owns slots 0.., the vertex stage the ones after */
    for (bound, base, count) in [(d.textures, 0u32, fs_count), (d.vs_textures, vs_base, vs_count)] {
        let bound = &bound[..bound.len().min(GC_MAX_SAMPLERS)];
        for t in bound {
            /* ranked in unit order, as Mesa walks its views */
            let companion = if wide128_sampled(t) {
                let rank = bound.iter().filter(|o| wide128_sampled(o) && o.unit < t.unit).count() as u32;
                companion_slot(base, count, rank)
            } else {
                None
            };
            /* -ENOMEM, or the depth experiment's -ENOTSUP (depth_sample.rs) */
            let rc = emit_slot(f, slots, base + t.unit as u32, t, companion);
            if rc != 0 {
                return Err(rc);
            }
        }
    }
    /* A sampler the shader declares with nothing usable bound gets no binding
     * from the GL core, which leaves it to the backend
     * (`sampler_without_a_usable_texture_is_left_to_the_backend`): GL ES 2.0
     * 3.7.10 has it sample (0,0,0,1), the PowerVR's descriptor block does
     * that for every declared sampler, and here the slot gets the black
     * texel. Before, nothing was written and the slot kept the previous
     * draw's descriptor: gl_test 61's "nothing bound" sampled the texture
     * bound before it (0xff0000ff where black was wanted, i.MX8MP). */
    let black = GlesTextureBind { incomplete: 1, compare_op: 16, ..GlesTextureBind::ZERO };
    for (sh, bound, base) in [(d.fs, d.textures, 0u32), (d.vs, d.vs_textures, vs_base)] {
        for binding in declared_samplers(sh) {
            if bound.iter().any(|t| t.unit == binding) || binding as usize >= GC_MAX_SAMPLERS {
                continue;
            }
            let rc = emit_slot(f, slots, base + binding as u32, &GlesTextureBind { unit: binding, ..black }, None);
            if rc != 0 {
                return Err(rc);
            }
        }
    }
    Ok(vs_base)
}

/// The sampler bindings a shader declares: one per sampler uniform, and one
/// per element of an array of samplers (element k reads binding `binding + k`,
/// as the GL core binds them).
fn declared_samplers(sh: &ShcShader) -> impl Iterator<Item = u8> + '_ {
    sh.uniform_table()
        .iter()
        .filter(|u| u.dword_off == SHC_UNIFORM_NO_BLOCK)
        /* a binding is a byte, so an element past it saturates as the sum does */
        .flat_map(|u| {
            (0..u.array_len.max(1)).map(move |k| u.binding.saturating_add(u8::try_from(k).unwrap_or(u8::MAX)))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stage_slots_fit_refuses_past_slot_31() {
        assert_eq!(stage_slots_fit(0, 0, 0), Ok(()));
        assert_eq!(stage_slots_fit(16, 0, 16), Ok(()));
        assert_eq!(stage_slots_fit(16, 1, 15), Ok(()), "last slot 31");
        assert_eq!(stage_slots_fit(16, 1, 16), Err(32));
        assert_eq!(stage_slots_fit(32, 0, 0), Ok(()));
        assert_eq!(stage_slots_fit(33, 0, 0), Err(32));
        assert_eq!(stage_slots_fit(0, 0, 33), Err(32));
    }

    #[test]
    fn log2_fixp88_is_mesas_truncated_log2() {
        for v in 1..=16384u32 {
            let mesa = ((v as f32).log2() * 256.0) as u32;
            assert_eq!(log2_fixp88(v), mesa, "{v}");
        }
        assert_eq!(log2_fixp88(90), 0x67d);
        assert_eq!(log2_fixp88(256), 0x800);
    }

    /// The 14 narrow and 32-bit integer classes (26-39) are Mesa's EXT_*
    /// words (etnaviv_format.c:89-91,102-103,119-121,136-137,147-148,
    /// 209-210, HALTI5 override :286-290; sign bits
    /// etnaviv_texture_desc.c:187-189), identity swizzle, no INT_FILTER.
    #[test]
    fn the_narrow_and_32bit_classes_have_mesas_words() {
        use crate::backend::*;
        let rows = [
            (GLES_TEXFMT_R32UI, GC_TEX_FORMAT_EXT_R32I, 0),
            (GLES_TEXFMT_R32I, GC_TEX_FORMAT_EXT_R32I, 0),
            (GLES_TEXFMT_RG32UI, GC_TEX_FORMAT_EXT_G32R32I, 0),
            (GLES_TEXFMT_RG32I, GC_TEX_FORMAT_EXT_G32R32I, 0),
            (GLES_TEXFMT_R8_SNORM, GC_TEX_FORMAT_EXT_R8_SNORM, 0),
            (GLES_TEXFMT_RG8_SNORM, GC_TEX_FORMAT_EXT_G8R8_SNORM, 0),
            (GLES_TEXFMT_R8UI, GC_TEX_FORMAT_EXT_R8I, 0),
            (GLES_TEXFMT_R8I, GC_TEX_FORMAT_EXT_R8I, GC_TEXDESC_CONFIG2_SIGNED_INT8),
            (GLES_TEXFMT_RG8UI, GC_TEX_FORMAT_EXT_G8R8I, 0),
            (GLES_TEXFMT_RG8I, GC_TEX_FORMAT_EXT_G8R8I, GC_TEXDESC_CONFIG2_SIGNED_INT8),
            (GLES_TEXFMT_R16UI, GC_TEX_FORMAT_EXT_R16I, 0),
            (GLES_TEXFMT_R16I, GC_TEX_FORMAT_EXT_R16I, GC_TEXDESC_CONFIG2_SIGNED_INT16),
            (GLES_TEXFMT_RG16UI, GC_TEX_FORMAT_EXT_G16R16I, 0),
            (GLES_TEXFMT_RG16I, GC_TEX_FORMAT_EXT_G16R16I, GC_TEXDESC_CONFIG2_SIGNED_INT16),
        ];
        for (class, ext, config2) in rows {
            let f = gc_texfmt(class);
            assert_eq!((f.format, f.format_ext, f.config2), (0, ext, config2), "class {class}");
            assert!(f.decoded && !f.compressed && !f.no_alpha && !f.int_filter, "class {class}");
            assert!(!is_wide128(class), "class {class}");
        }
    }

    /// The sRGB class's texels are the RGBA8 row's (A8B8G8R8): etnaviv
    /// translates an sRGB format through its linear twin
    /// (etnaviv_format.c:278) and decodes with SAMP_CTRL1's SRGB bit
    /// ([`samp_ctrl1`]), which no linear class gets.
    #[test]
    fn the_srgb_class_is_the_rgba8_texel_row_with_the_decode_bit() {
        let (s, r) = (gc_texfmt(GLES_TEXFMT_SRGB8_A8), gc_texfmt(crate::backend::GLES_TEXFMT_RGBA8));
        assert_eq!(
            (s.format, s.format_ext, s.compressed, s.no_alpha),
            (r.format, r.format_ext, r.compressed, r.no_alpha)
        );
        assert!(r.int_filter && !s.int_filter, "no INT_FILTER for sRGB (etnaviv_format.c:317-318)");
        assert_eq!(s.format, GC_TEX_FORMAT_A8B8G8R8);
        let t = GlesTextureBind { format: GLES_TEXFMT_SRGB8_A8, ..GlesTextureBind::ZERO };
        assert_eq!(samp_ctrl1(&t), GC_SAMP_CTRL1_UNK1 | GC_SAMP_CTRL1_SRGB);
        for format in [crate::backend::GLES_TEXFMT_RGBA8, GLES_TEXFMT_RGBA16F, GLES_TEXFMT_L8, GLES_TEXFMT_ETC2_RGB] {
            assert_eq!(samp_ctrl1(&GlesTextureBind { format, ..t }), GC_SAMP_CTRL1_UNK1, "format {format}");
        }
    }

    /// A compressed sRGB class is its linear twin's block row: etnaviv looks
    /// a format up by its linear twin (etnaviv_format.c:278), so SRGB8_ETC2
    /// is EXT_NONE as ETC2_RGB8 is (:244) and SRGB8_ALPHA8_ETC2_EAC is
    /// EXT_RGBA8_ETC2_EAC (:246), the same block size, swizzle and CONFIG2;
    /// the descriptor decodes it, through SAMP_CTRL1's SRGB bit
    /// (etnaviv_texture_desc.c:246-247), with INT_FILTER off as for every
    /// sRGB format (etnaviv_format.c:317-318).
    #[test]
    fn a_compressed_srgb_class_is_its_linear_twins_block_row_with_the_decode_bit() {
        for (srgb, linear, ext, bytes) in [
            (GLES_TEXFMT_ETC2_SRGB_RGB, GLES_TEXFMT_ETC2_RGB, GC_TEX_FORMAT_EXT_NONE, 8),
            (GLES_TEXFMT_ETC2_SRGB_RGBA, GLES_TEXFMT_ETC2_RGBA, GC_TEX_FORMAT_EXT_RGBA8_ETC2_EAC, 16),
        ] {
            let (s, l) = (gc_texfmt(srgb), gc_texfmt(linear));
            assert!(s.decoded && l.decoded, "class {srgb}: decoded, as its twin {linear}");
            assert_eq!(
                (s.format, s.format_ext, s.compressed, s.no_alpha, s.config2),
                (l.format, l.format_ext, l.compressed, l.no_alpha, l.config2),
                "class {srgb}: the words of {linear}"
            );
            assert_eq!((s.format, s.format_ext, s.compressed), (0, ext, true), "class {srgb}");
            assert!(l.int_filter && !s.int_filter, "class {srgb}: no INT_FILTER for sRGB (etnaviv_format.c:317-318)");
            assert!(is_block_format(srgb), "class {srgb}: a block format, sized in blocks");
            assert_eq!((block_bytes(srgb), block_bytes(linear)), (bytes, bytes), "class {srgb}: one block's bytes");

            let bind = |format| GlesTextureBind {
                format,
                width: 8,
                height: 8,
                stride_texels: 8,
                mip_levels: 1,
                layers: 1,
                ..GlesTextureBind::ZERO
            };
            assert_eq!(format_words(&bind(srgb), true), format_words(&bind(linear), true), "class {srgb}: CONFIG0-2");
            assert_eq!(samp_ctrl1(&bind(srgb)), GC_SAMP_CTRL1_UNK1 | GC_SAMP_CTRL1_SRGB, "class {srgb}: SRGB");
            assert_eq!(samp_ctrl1(&bind(linear)), GC_SAMP_CTRL1_UNK1, "class {linear}: no SRGB");
        }
    }

    fn swz_bind(format: u8, swizzle: [u8; 4]) -> GlesTextureBind {
        GlesTextureBind { format, swizzle, ..GlesTextureBind::ZERO }
    }
    fn swz(t: &GlesTextureBind) -> [u32; 4] {
        descriptor_swizzle(&gc_texfmt(t.format), t)
    }
    const IDENT: [u32; 4] = [GC_SWIZZLE_R, GC_SWIZZLE_G, GC_SWIZZLE_B, GC_SWIZZLE_A];

    #[test]
    fn the_identity_swizzle_is_the_formats_own() {
        assert_eq!(swz(&swz_bind(crate::backend::GLES_TEXFMT_RGBA8, [0; 4])), IDENT);
    }

    #[test]
    fn zero_and_one_are_constants_and_a_permutation_reads_channels() {
        use crate::backend::*;
        let f = |sw| swz(&swz_bind(GLES_TEXFMT_RGBA8, sw));
        let (r, g, b, a) = (GLES_SWIZZLE_RED, GLES_SWIZZLE_GREEN, GLES_SWIZZLE_BLUE, GLES_SWIZZLE_ALPHA);
        let (zero, one) = (GLES_SWIZZLE_ZERO, GLES_SWIZZLE_ONE);
        assert_eq!(f([zero, one, 0, 0]), [GC_SWIZZLE_0, GC_SWIZZLE_1, GC_SWIZZLE_B, GC_SWIZZLE_A]);
        assert_eq!(f([b, g, r, a]), [GC_SWIZZLE_B, GC_SWIZZLE_G, GC_SWIZZLE_R, GC_SWIZZLE_A]);
        assert_eq!(f([a, b, g, r]), [GC_SWIZZLE_A, GC_SWIZZLE_B, GC_SWIZZLE_G, GC_SWIZZLE_R]);
        assert_eq!(f([one, one, r, g]), [GC_SWIZZLE_1, GC_SWIZZLE_1, GC_SWIZZLE_R, GC_SWIZZLE_G]);
        assert_eq!(f([r, g, b, a]), IDENT, "an explicit own channel is the identity");
    }

    #[test]
    fn depth_luminance_composes_under_the_swizzle() {
        use crate::backend::*;
        let mut t = swz_bind(GLES_TEXFMT_R32F, [0; 4]);
        t.depth_luminance = 1;
        t.no_alpha = 1;
        assert_eq!(swz(&t), [GC_SWIZZLE_R, GC_SWIZZLE_R, GC_SWIZZLE_R, GC_SWIZZLE_1]);
        t.swizzle = [GLES_SWIZZLE_ALPHA, GLES_SWIZZLE_BLUE, GLES_SWIZZLE_GREEN, 0];
        assert_eq!(swz(&t), [GC_SWIZZLE_1, GC_SWIZZLE_R, GC_SWIZZLE_R, GC_SWIZZLE_1]);
    }

    #[test]
    fn no_alpha_is_the_base_alpha_a_swizzle_reads() {
        use crate::backend::*;
        let (r, a) = (GLES_SWIZZLE_RED, GLES_SWIZZLE_ALPHA);
        let mut t = swz_bind(GLES_TEXFMT_RGBA8, [0; 4]);
        t.no_alpha = 1;
        assert_eq!(swz(&t)[3], GC_SWIZZLE_1);
        t.swizzle = [a, 0, 0, r];
        assert_eq!(swz(&t), [GC_SWIZZLE_1, GC_SWIZZLE_G, GC_SWIZZLE_B, GC_SWIZZLE_R]);
        t.swizzle = [0, 0, 0, GLES_SWIZZLE_ZERO];
        assert_eq!(swz(&t)[3], GC_SWIZZLE_0);
        /* a format that carries no alpha itself (ETC2 RGB) */
        assert_eq!(
            swz(&swz_bind(GLES_TEXFMT_ETC2_RGB, [a, 0, 0, a])),
            [GC_SWIZZLE_1, GC_SWIZZLE_G, GC_SWIZZLE_B, GC_SWIZZLE_1]
        );
    }

    #[test]
    fn a_128_bit_class_ignores_the_swizzle() {
        let t = swz_bind(GLES_TEXFMT_RGBA32F, [4, 3, 2, 1]);
        assert_eq!(swz(&t), IDENT);
        assert_eq!(format_words(&t, false), format_words(&swz_bind(GLES_TEXFMT_RGBA32F, [0; 4]), false));
    }
}

/* ---- the depth compare in SAMP_CTRL0 (docs/notes/gc-shadow-compare.md 4.1, 5) ---- */

#[cfg(test)]
mod shadow_compare_tests {
    use super::*;
    use crate::backend::{GLES_TEXFMT_RGBA8, GLES_TEXTYPE_2D, GLES_WRAP_REPEAT};
    use crate::vivante::depth_sample::{self, DepthView, GC_TEXFMT_DEPTH_COPY, GC_TEXFMT_DEPTH_VIEW};

    const COMMON_3D: &str = include_str!("../../driver/src/vivante/hw/common_3d.xml.h");
    const STATE_3D: &str = include_str!("../../driver/src/vivante/hw/state_3d.xml.h");

    /// A `#define NAME value` of an rnndb header.
    fn rnndb(header: &str, name: &str) -> u32 {
        let line = header
            .lines()
            .find(|l| l.split_whitespace().take(2).eq(["#define", name]))
            .unwrap_or_else(|| panic!("{name} is not defined"));
        let v = line.split_whitespace().nth(2).unwrap();
        u32::from_str_radix(v.trim_start_matches("0x"), if v.starts_with("0x") { 16 } else { 10 }).unwrap()
    }

    /// GL's functions in `compare_op` order (GL_NEVER + op).
    const GL_NAMES: [&str; 8] = ["NEVER", "LESS", "EQUAL", "LEQUAL", "GREATER", "NOTEQUAL", "GEQUAL", "ALWAYS"];

    /// The compare bits of SAMP_CTRL0: COMPARE_ENABLE and COMPARE_FUNC.
    const COMPARE_BITS: u32 = GC_SAMP_COMPARE_ENABLE | 0x7 << 18;
    /// SAMP_CTRL0's MIP field (bits 11-12).
    const MIP_BITS: u32 = 0x3 << 11;

    /// A depth binding of `type_` (the R32F class every depth texture is),
    /// with all filters LINEAR, the mip one `mip_filter`.
    fn depth(type_: u8, compare_op: u8, mip_filter: u8) -> GlesTextureBind {
        GlesTextureBind {
            format: GLES_TEXFMT_R32F,
            type_,
            layers: if type_ == GLES_TEXTYPE_CUBE { 6 } else { 4 },
            width: 16,
            height: 16,
            stride_texels: 16,
            mip_levels: 5,
            mip_filter,
            linear_filter: 1,
            min_linear: 1,
            wrap_s: GLES_WRAP_REPEAT,
            wrap_t: GLES_WRAP_CLAMP_TO_EDGE,
            wrap_r: GLES_WRAP_MIRRORED_REPEAT,
            compare_op,
            ..GlesTextureBind::ZERO
        }
    }

    fn word(t: &GlesTextureBind) -> u32 {
        samp_ctrl0_word(t, GC_TEX_WRAP_REPEAT, GC_TEX_WRAP_CLAMP_TO_EDGE, GC_TEX_WRAP_MIRROR_REPEAT)
    }

    /// The word as it was before the compare existed (the expression
    /// `emit_slot` had), for the compare-off cases to equal bit for bit.
    fn word_before(t: &GlesTextureBind) -> u32 {
        let mip = match t.mip_filter {
            2 => GC_TEX_FILTER_LINEAR,
            1 => GC_TEX_FILTER_NEAREST,
            _ => GC_TEX_FILTER_NONE,
        };
        samp_uwrap(GC_TEX_WRAP_REPEAT)
            | samp_vwrap(GC_TEX_WRAP_CLAMP_TO_EDGE)
            | samp_wwrap(GC_TEX_WRAP_MIRROR_REPEAT)
            | samp_min(if t.min_linear != 0 { GC_TEX_FILTER_LINEAR } else { GC_TEX_FILTER_NEAREST })
            | samp_mip(mip)
            | samp_mag(if t.linear_filter != 0 { GC_TEX_FILTER_LINEAR } else { GC_TEX_FILTER_NEAREST })
            | GC_SAMP_CTRL0_UNK21
            | if int_filter_wanted(t) { GC_SAMP_INT_FILTER } else { 0 }
    }

    /// GL's `ref FUNC texel` for compare_op `op` (ES 3.0.6 table 3.20).
    fn gl_compare(op: u32, r: f32, d: f32) -> bool {
        match op {
            0 => false,
            1 => r < d,
            2 => r == d,
            3 => r <= d,
            4 => r > d,
            5 => r != d,
            6 => r >= d,
            _ => true,
        }
    }

    /// The hardware's TEXTURE_COMPARE_FUNC_* value `hw` applied to
    /// `(ref, texel)`, by its name in common_3d.xml.h, as Mesa reads it
    /// (`translate_texture_compare` keeps gallium's `ref FUNC texel` order).
    fn hw_compare(hw: u32, r: f32, d: f32) -> bool {
        let name = ["LEQUAL", "GEQUAL", "LESS", "GREATER", "EQUAL", "NOTEQUAL", "ALWAYS", "NEVER"]
            .into_iter()
            .find(|n| rnndb(COMMON_3D, &format!("TEXTURE_COMPARE_FUNC_{n}")) == hw)
            .expect("a named value");
        match name {
            "LEQUAL" => r <= d,
            "GEQUAL" => r >= d,
            "LESS" => r < d,
            "GREATER" => r > d,
            "EQUAL" => r == d,
            "NOTEQUAL" => r != d,
            "ALWAYS" => true,
            _ => false,
        }
    }

    /// Case 1: the register bits by name in state_3d.xml.h, the table by name
    /// in common_3d.xml.h, and by GL's meaning over a few (ref, depth) pairs;
    /// every compare-on op (with and without bit 3) sets the enable bit and
    /// the table's value.
    #[test]
    fn shadow_compare_table_is_mesas_by_name_and_gls_by_meaning() {
        assert_eq!(GC_SAMP_COMPARE_ENABLE, rnndb(STATE_3D, "VIVS_NTE_DESCRIPTOR_SAMP_CTRL0_COMPARE_ENABLE"));
        assert_eq!(samp_compare_func(7), rnndb(STATE_3D, "VIVS_NTE_DESCRIPTOR_SAMP_CTRL0_COMPARE_FUNC__MASK"));
        assert_eq!(18, rnndb(STATE_3D, "VIVS_NTE_DESCRIPTOR_SAMP_CTRL0_COMPARE_FUNC__SHIFT"));
        for (op, gl) in GL_NAMES.iter().enumerate() {
            assert_eq!(GC_COMPARE_FUNC[op], rnndb(COMMON_3D, &format!("TEXTURE_COMPARE_FUNC_{gl}")), "GL_{gl}");
        }
        let pairs = [(0.25, 0.5), (0.5, 0.5), (0.75, 0.5), (0.0, 1.0), (1.0, 0.0), (1.0, 1.0)];
        for op in 0..8u32 {
            for (r, d) in pairs {
                assert_eq!(hw_compare(GC_COMPARE_FUNC[op as usize], r, d), gl_compare(op, r, d), "op {op}, ({r}, {d})");
            }
            for fixed in [0, 8] {
                let w = word(&depth(GLES_TEXTYPE_2D, op as u8 | fixed, 1));
                assert_eq!(
                    w & COMPARE_BITS,
                    GC_SAMP_COMPARE_ENABLE | GC_COMPARE_FUNC[op as usize] << 18,
                    "op {op}|{fixed}"
                );
            }
        }
    }

    /// Case 2: compare off (bit 4, with or without bit 3) leaves the word bit
    /// for bit what it was, for 2D, cube, 3D and 2D array depth binds and for
    /// RGBA8; an RGBA8 bind built from `ZERO` (compare_op 0, as the back
    /// end's mipmap and MSAA reload draws build theirs) does not compare
    /// either.
    #[test]
    fn shadow_compare_off_leaves_the_word_unchanged() {
        for type_ in [GLES_TEXTYPE_2D, GLES_TEXTYPE_CUBE, GLES_TEXTYPE_3D, GLES_TEXTYPE_2D_ARRAY] {
            for op in [16, 16 | 8] {
                for mip in 0..=2 {
                    let t = depth(type_, op, mip);
                    assert_eq!(word(&t), word_before(&t), "type {type_}, op {op}, mip {mip}");
                    let rgba = GlesTextureBind { format: GLES_TEXFMT_RGBA8, ..t };
                    assert_eq!(word(&rgba), word_before(&rgba), "RGBA8 type {type_}, op {op}, mip {mip}");
                    let int_filter = word(&rgba) & GC_SAMP_INT_FILTER != 0;
                    assert_eq!(int_filter, type_ != GLES_TEXTYPE_3D, "RGBA8 INT_FILTER, not on 3D");
                }
            }
            for op in 0..8 {
                let rgba = GlesTextureBind { format: GLES_TEXFMT_RGBA8, ..depth(type_, op, 2) };
                assert_eq!(word(&rgba), word_before(&rgba), "RGBA8 is no depth texture: op {op}");
            }
        }
    }

    /// Case 3: with the compare on, the wraps, MIN, MAG, UNK21 and
    /// INT_FILTER are the compare-off word's; MIP LINEAR becomes NEAREST
    /// (etnaviv_texture_desc.c:324-328), NEAREST and NONE stay. The D24X8
    /// view and copy classes compare as R32F does.
    #[test]
    fn shadow_compare_on_touches_only_compare_and_a_linear_mip() {
        for format in [GLES_TEXFMT_R32F, GC_TEXFMT_DEPTH_VIEW, GC_TEXFMT_DEPTH_COPY] {
            for type_ in [GLES_TEXTYPE_2D, GLES_TEXTYPE_CUBE, GLES_TEXTYPE_2D_ARRAY] {
                for op in 0..8u8 {
                    for (mip, want) in [(0, GC_TEX_FILTER_NONE), (1, GC_TEX_FILTER_NEAREST), (2, GC_TEX_FILTER_NEAREST)]
                    {
                        let on = GlesTextureBind { format, ..depth(type_, op | 8, mip) };
                        let off = GlesTextureBind { compare_op: 16 | 8, ..on };
                        let (w, w0) = (word(&on), word(&off));
                        let at = format!("format {format}, type {type_}, op {op}, mip {mip}");
                        assert_eq!(w & !(COMPARE_BITS | MIP_BITS), w0 & !MIP_BITS, "{at}: the other fields");
                        assert_eq!(w & MIP_BITS, samp_mip(want), "{at}: MIP");
                        assert_eq!(w0 & MIP_BITS, samp_mip(if mip == 2 { GC_TEX_FILTER_LINEAR } else { want }));
                        assert_eq!(
                            w & COMPARE_BITS,
                            GC_SAMP_COMPARE_ENABLE | samp_compare_func(GC_COMPARE_FUNC[op as usize])
                        );
                        let lin = GC_TEX_FILTER_LINEAR;
                        assert_eq!(
                            w & (samp_min(3) | samp_mag(3)),
                            samp_min(lin) | samp_mag(lin),
                            "{at}: PCF keeps LINEAR"
                        );
                    }
                }
            }
        }
    }

    /// Case 4: bit 3 (fixed-point depth, reference clamped) does not change
    /// the word in the texture-engine route: fixed and float depth alike.
    #[test]
    fn shadow_compare_fixed_bit_does_not_move_the_word() {
        for type_ in [GLES_TEXTYPE_2D, GLES_TEXTYPE_CUBE, GLES_TEXTYPE_2D_ARRAY] {
            for op in (0..8).chain([16]) {
                for mip in 0..=2 {
                    assert_eq!(word(&depth(type_, op, mip)), word(&depth(type_, op | 8, mip)), "op {op}, mip {mip}");
                }
            }
        }
    }

    /// The reconciliation with depth_sample.rs (7c35f9fb0): through the
    /// D24X8 view a compare that reads the depth (LESS .. NOTEQUAL) is still
    /// refused (the view may hold 16 of 24 bits, exact_depth_reader); NEVER
    /// and ALWAYS take the view and keep their compare in the view's word,
    /// and no compare takes it with no compare bits.
    #[test]
    fn shadow_compare_through_the_depth_view() {
        let surface = DepthView { gpu: 0x0010_0000, stride: 64 * 4, rows: 64 };
        let tex = |op| GlesTextureBind {
            width: 64,
            height: 64,
            mip_levels: 1,
            depth_id: (1 << 30) | 1,
            ..depth(GLES_TEXTYPE_2D, op, 0)
        };
        for mode in [depth_sample::DEPTH_TPU_D24X8, depth_sample::DEPTH_TPU_D24X8_FLUSH] {
            for op in 1..=6u8 {
                assert!(depth_sample::view_binding(&tex(op | 8), mode, Some(surface)).is_err(), "mode {mode}, op {op}");
            }
            for op in [0u8, 7] {
                let v = depth_sample::view_binding(&tex(op | 8), mode, Some(surface)).expect("a constant compare");
                assert_eq!(v.format, GC_TEXFMT_DEPTH_VIEW);
                assert_eq!(
                    word(&v) & COMPARE_BITS,
                    GC_SAMP_COMPARE_ENABLE | samp_compare_func(GC_COMPARE_FUNC[op as usize])
                );
            }
            let v = depth_sample::view_binding(&tex(16 | 8), mode, Some(surface)).expect("no compare");
            assert_eq!(word(&v) & COMPARE_BITS, 0, "mode {mode}: glmark2's binding has no compare bits");
        }
    }
}
