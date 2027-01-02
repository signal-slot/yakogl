// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Texture objects: 2D textures, cube maps and 2D texture arrays.
//!
//! Texels are stored GPU-resident as linear RGBA8888 (what the PowerVR TPU image
//! state the backend builds expects), or as linear float texels (RGBA16F /
//! R16F / R32F) for the ES 3.0 float formats. glTexImage2D converts the
//! incoming format/type on upload; glTexParameteri records filter/wrap that
//! the draw resolver maps onto `GlesTextureBind`. A cube map (6 faces) or a
//! 2D array (N layers) keeps its faces/layers stacked vertically in one
//! linear texture, which the shaders sample as a tall 2D texture
//! (the sampler emulation of `yakogl-tools glsl2usc`).
#![allow(non_snake_case)]

use core::ffi::c_void;

use super::consts::*;
use super::context::{
    self, gl_trace, heap_data, one_wide_level_pitch, pot_level_side, tex_pitch, GlAttachment, GlContext, GlTexture,
    CAP_COMBINED_TEXTURE_UNITS, CAP_MIP_LEVELS, MAX_SHARE_GROUPS, MAX_TEXTURES, RGBA8_BPP, TEXTURE_SLOTS,
};
use super::es3_formats;
use super::high_water::{self, Table};
use super::hooks::{self, OwnedLayout, TexelRect};
use super::names::{self, Kind};
use super::types::*;
use super::{draw, framebuffer};
use crate::backend::{
    self, gles_texfmt_bytes, GLES_SURF_RGB10_A2, GLES_SURF_RGB565, GLES_SURF_XRGB8888, GLES_TEXFMT_A8,
    GLES_TEXFMT_ETC2_RGB, GLES_TEXFMT_ETC2_RGBA, GLES_TEXFMT_ETC2_SRGB_RGB, GLES_TEXFMT_ETC2_SRGB_RGBA, GLES_TEXFMT_L8,
    GLES_TEXFMT_LA8, GLES_TEXFMT_R16F, GLES_TEXFMT_R32F, GLES_TEXFMT_R8, GLES_TEXFMT_RG8, GLES_TEXFMT_RGB10A2,
    GLES_TEXFMT_RGB565, GLES_TEXFMT_RGBA16F, GLES_TEXFMT_RGBA32F, GLES_TEXFMT_RGBA8, GLES_TEXFMT_SRGB8_A8,
    GLES_TEXFMT_Z24X8,
};
use crate::osal::{self, OsalGpuMem, OSAL_MEM_DATA};
use crate::util::{self, Global};
use yakogl_core::ds_retention;

/// The texture targets ES 3.0 adds to the two of ES 2.0: a `report-es2` build
/// refuses them with GL_INVALID_ENUM in every call that takes a texture target
/// (through [`binding_for`], and in glBindTexture).
///
/// ES 2.0.25 (read from the extracted build/es_full_spec_2.0.25.txt), 3.7.13:
///
/// ```text
/// A texture object is created by binding an unused name to TEXTURE_2D or
/// TEXTURE_CUBE_MAP.
/// ```
///
/// 3.7.4 and 3.7.11 say the same of TexParameter and GenerateMipmap ("target
/// is the target, which must be TEXTURE_2D or TEXTURE_CUBE_MAP"), 6.1.3 of
/// GetTexParameter; any other value is GL_INVALID_ENUM (2.5).
fn es3_only_texture_target(target: GLenum) -> bool {
    crate::REPORT_ES2 && matches!(target, GL_TEXTURE_3D | GL_TEXTURE_2D_ARRAY)
}

/// The binding slot of the active unit for a texture target (a cube map face
/// target names the cube map binding); None for a target this GL lacks.
fn binding_for(c: &mut GlContext, target: GLenum) -> Option<&mut GLuint> {
    if es3_only_texture_target(target) {
        return None;
    }
    let unit = c.active_texture as usize;
    if target == GL_TEXTURE_2D {
        return Some(&mut c.bound_texture_2d[unit]);
    }
    if target == GL_TEXTURE_CUBE_MAP || is_face_target(target) {
        return Some(&mut c.bound_texture_cube[unit]);
    }
    if target == GL_TEXTURE_2D_ARRAY {
        return Some(&mut c.bound_texture_2d_array[unit]);
    }
    if target == GL_TEXTURE_3D {
        return Some(&mut c.bound_texture_3d[unit]);
    }
    None
}

/// Table index of the texture bound to `target` of the active unit.
/// Slot of a target's default texture object in the tail of the texture
/// table (see [`context::DEFAULT_TEXTURES`]).
#[doc(hidden)]
pub fn default_slot(target: GLenum) -> Option<usize> {
    let i = match target {
        GL_TEXTURE_2D => 0,
        t if t == GL_TEXTURE_CUBE_MAP || is_face_target(t) => 1,
        GL_TEXTURE_2D_ARRAY => 2,
        GL_TEXTURE_3D => 3,
        _ => return None,
    };
    Some(MAX_TEXTURES + i)
}

fn active_texture(c: &mut GlContext, target: GLenum) -> Option<usize> {
    let bound = *binding_for(c, target)?;
    if bound == 0 {
        /* The default texture object of this target, created on demand with
         * GL's initial parameter values (ES 3.0 3.8). Without one, every
         * glTexParameteri against a fresh context answered
         * GL_INVALID_OPERATION -- which is what a conformance run does
         * between test cases to put the state back, so the run ended there. */
        let i = default_slot(target)?;
        let t = &mut c.objs().textures[i];

        if !t.used {
            /* a default object is no name: not a slot of the name table */
            init_texture(t);
            t.target = if is_face_target(target) { GL_TEXTURE_CUBE_MAP } else { target };
            t.layers = if t.target == GL_TEXTURE_CUBE_MAP { 6 } else { 1 };
        }
        return Some(i);
    }
    c.texture_ref(bound).map(|_| bound as usize)
}

/// Table index of the texture bound to TEXTURE_2D of the active unit.
fn active_2d_texture(c: &mut GlContext) -> Option<usize> {
    active_texture(c, GL_TEXTURE_2D)
}

fn is_face_target(target: GLenum) -> bool {
    (GL_TEXTURE_CUBE_MAP_POSITIVE_X..=GL_TEXTURE_CUBE_MAP_NEGATIVE_Z).contains(&target)
}

/// Cube map face index of a face target, else 0 (2D and array targets).
fn face_of(target: GLenum) -> u32 {
    if is_face_target(target) {
        target - GL_TEXTURE_CUBE_MAP_POSITIVE_X
    } else {
        0
    }
}

fn half_to_float(h: u16) -> f32 {
    let s = ((h & 0x8000) as u32) << 16;
    let e = ((h >> 10) & 0x1f) as u32;
    let m = (h & 0x3ff) as u32;

    let bits = if e == 0 {
        0 /* zero; a subnormal is treated as 0 too (far below 1/255) */
    } else if e == 31 {
        0x7f80_0000 | (m << 13)
    } else {
        ((e + 112) << 23) | (m << 13)
    };
    f32::from_bits(s | bits)
}

/// float -> IEEE half (round toward zero, overflow to infinity).
pub(crate) fn float_to_half(f: f32) -> u16 {
    let x = f.to_bits();
    let sign = (x >> 16) & 0x8000;
    let exp = (x >> 23) & 0xff;
    let mut mant = x & 0x7f_ffff;

    if exp == 0xff {
        return (sign | 0x7c00 | if mant != 0 { 0x200 } else { 0 }) as u16; /* inf / nan */
    }
    if exp > 142 {
        return (sign | 0x7c00) as u16; /* overflow -> inf */
    }
    if exp < 103 {
        return sign as u16; /* underflow -> 0 */
    }
    if exp < 113 {
        /* subnormal half */
        mant |= 0x80_0000;
        return (sign | (mant >> (126 - exp))) as u16;
    }
    (sign | ((exp - 112) << 10) | (mant >> 13)) as u16
}

/// Source texel (format, type) -> the float channels (r, g, b, a). `src`
/// holds the texel's `src_bpp(format, type)` bytes.
fn src_texel_float(src: &[u8], format: GLenum, type_: GLenum) -> [f32; 4] {
    if format == GL_DEPTH_COMPONENT || format == GL_DEPTH_STENCIL {
        return [depth_texel(src, type_), 0.0, 0.0, 1.0];
    }
    /* A mip level may have another format than the float storage of level 0
     * (the texture is then incomplete): the packed words and the integers are
     * not one value a component, as the loop below reads them. */
    if es3_formats::is_integer_format(format) || !(matches!(type_, GL_UNSIGNED_BYTE | GL_FLOAT) || is_half_float(type_))
    {
        return match es3_formats::decode(src, format, type_) {
            Some(es3_formats::Texel::F(v)) => v,
            Some(es3_formats::Texel::I(v)) => v.map(|i| i as f32),
            None => [0.0, 0.0, 0.0, 1.0],
        };
    }
    let comps = match format {
        GL_RGBA => 4,
        GL_RGB => 3,
        GL_RG | GL_LUMINANCE_ALPHA => 2,
        _ => 1,
    };
    let mut v = [0.0f32, 0.0, 0.0, 1.0];

    for (c, vc) in v.iter_mut().enumerate().take(comps) {
        *vc = if type_ == GL_FLOAT {
            f32::from_ne_bytes([src[c * 4], src[c * 4 + 1], src[c * 4 + 2], src[c * 4 + 3]])
        } else if is_half_float(type_) {
            half_to_float(u16::from_ne_bytes([src[c * 2], src[c * 2 + 1]]))
        } else {
            src[c] as f32 / 255.0
        };
    }
    if format == GL_LUMINANCE || format == GL_LUMINANCE_ALPHA {
        v[3] = if comps == 2 { v[1] } else { 1.0 };
        v[1] = v[0];
        v[2] = v[0];
    } else if format == GL_ALPHA {
        v[3] = v[0];
        v[0] = 0.0;
        v[1] = 0.0;
        v[2] = 0.0;
    }
    v
}

/// One depth texel's value in [0, 1] (ES 3.0.6 3.8.3, "For depth component
/// groups, the depth value is clamped to [0, 1]"; the types of table 3.2): an
/// unsigned integer divided by its type's maximum (the 24-bit depth of a
/// UNSIGNED_INT_24_8 texel is its top 24 bits), a float clamped to [0, 1]
/// (the 32F + 8 pair: its first word). The clamp is the upload's and holds
/// for the float depth formats too: that a shadow look-up does not clamp a
/// float depth's reference (3.8.15.1) is the compare's business, not the
/// stored texel's. The stencil byte is not kept: no sampler reads it here.
fn depth_texel(src: &[u8], type_: GLenum) -> f32 {
    let u32_at = |o: usize| u32::from_ne_bytes([src[o], src[o + 1], src[o + 2], src[o + 3]]);
    match type_ {
        GL_UNSIGNED_SHORT => u16::from_ne_bytes([src[0], src[1]]) as f32 / 65535.0,
        GL_UNSIGNED_INT => (u32_at(0) as f64 / u32::MAX as f64) as f32,
        GL_UNSIGNED_INT_24_8 => (u32_at(0) >> 8) as f32 / 16_777_215.0,
        GL_FLOAT | GL_FLOAT_32_UNSIGNED_INT_24_8_REV => f32::from_bits(u32_at(0)).clamp(0.0, 1.0),
        _ => 0.0,
    }
}

/// Expand one source row into a float texel format (RGBA16F / R16F / R32F)
/// or a fixed-point depth's words (Z24X8).
/// `src` holds `w` texels of `src_bpp(format, type)` bytes, `dst` room for
/// `w` texels of the texel format.
fn convert_row_float(dst: &mut [u8], src: &[u8], w: u32, format: GLenum, type_: GLenum, texfmt: u8) {
    let sbpp = src_bpp(format, type_) as usize;

    for x in 0..w as usize {
        let v = src_texel_float(&src[x * sbpp..(x + 1) * sbpp], format, type_);

        if texfmt == GLES_TEXFMT_RGBA16F {
            for (c, vc) in v.iter().enumerate() {
                dst[x * 8 + c * 2..x * 8 + c * 2 + 2].copy_from_slice(&float_to_half(*vc).to_ne_bytes());
            }
        } else if texfmt == GLES_TEXFMT_R16F {
            dst[x * 2..x * 2 + 2].copy_from_slice(&float_to_half(v[0]).to_ne_bytes());
        } else if texfmt == GLES_TEXFMT_Z24X8 {
            dst[x * 4..x * 4 + 4].copy_from_slice(&ds_retention::depth_unorm24(v[0]).to_ne_bytes());
        } else {
            dst[x * 4..x * 4 + 4].copy_from_slice(&v[0].to_ne_bytes());
        }
    }
}

fn unorm8(f: f32) -> u8 {
    /* also NaN */
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    if !(f > 0.0) {
        return 0;
    }
    if f >= 1.0 {
        return 255;
    }
    (f * 255.0 + 0.5) as u8
}

/// Components per texel a float upload of `format` carries.
fn float_comps(format: GLenum) -> usize {
    match format {
        GL_RGBA => 4,
        GL_RGB => 3,
        GL_RG | GL_LUMINANCE_ALPHA => 2,
        _ => 1,
    }
}

/// Source bytes [`convert_row`] reads for `w` texels of (format,type): the
/// length of the slice made of the application's pointer. Pairs it leaves
/// opaque black read nothing.
fn src_used_bytes(w: u32, format: GLenum, type_: GLenum) -> usize {
    let per_texel = match type_ {
        GL_UNSIGNED_BYTE => match format {
            GL_RGBA | GL_BGRA_EXT => 4,
            GL_RGB => 3,
            GL_LUMINANCE_ALPHA | GL_RG => 2,
            GL_LUMINANCE | GL_ALPHA | GL_RED => 1,
            _ => 0,
        },
        GL_FLOAT => float_comps(format) * 4,
        GL_HALF_FLOAT | GL_HALF_FLOAT_OES => float_comps(format) * 2,
        GL_UNSIGNED_SHORT_5_6_5 | GL_UNSIGNED_SHORT_4_4_4_4 | GL_UNSIGNED_SHORT_5_5_5_1 => 2,
        GL_UNSIGNED_INT_2_10_10_10_REV if !crate::REPORT_ES2 => 4,
        _ => 0,
    };
    w as usize * per_texel
}

/// Expand one source row of (format,type) into dst RGBA8888. Supports the common
/// GLES2 unsized formats with UNSIGNED_BYTE, plus the 16-bit packed RGB/RGBA
/// types. Unhandled combos fall back to opaque black (and the caller has already
/// flagged GL_INVALID_ENUM).
fn convert_row(dst: &mut [u8], src: &[u8], w: u32, format: GLenum, type_: GLenum) {
    let w = w as usize;

    if type_ == GL_UNSIGNED_BYTE {
        match format {
            GL_RGBA => {
                dst[..w * 4].copy_from_slice(&src[..w * 4]);
                return;
            }
            /* GL_EXT_texture_format_BGRA8888: the application's bytes are
             * B,G,R,A and the store is R,G,B,A, so red and blue swap. The
             * colour is then right for everything downstream -- sampling,
             * rendering into it, reading it back -- because only the upload
             * ever sees the external order. */
            GL_BGRA_EXT => {
                for x in 0..w {
                    dst[x * 4] = src[x * 4 + 2];
                    dst[x * 4 + 1] = src[x * 4 + 1];
                    dst[x * 4 + 2] = src[x * 4];
                    dst[x * 4 + 3] = src[x * 4 + 3];
                }
                return;
            }
            GL_RGB => {
                for x in 0..w {
                    dst[x * 4] = src[x * 3];
                    dst[x * 4 + 1] = src[x * 3 + 1];
                    dst[x * 4 + 2] = src[x * 3 + 2];
                    dst[x * 4 + 3] = 255;
                }
                return;
            }
            GL_LUMINANCE => {
                for x in 0..w {
                    let l = src[x];
                    dst[x * 4] = l;
                    dst[x * 4 + 1] = l;
                    dst[x * 4 + 2] = l;
                    dst[x * 4 + 3] = 255;
                }
                return;
            }
            GL_LUMINANCE_ALPHA => {
                for x in 0..w {
                    let (l, a) = (src[x * 2], src[x * 2 + 1]);
                    dst[x * 4] = l;
                    dst[x * 4 + 1] = l;
                    dst[x * 4 + 2] = l;
                    dst[x * 4 + 3] = a;
                }
                return;
            }
            GL_ALPHA => {
                for x in 0..w {
                    dst[x * 4] = 0;
                    dst[x * 4 + 1] = 0;
                    dst[x * 4 + 2] = 0;
                    dst[x * 4 + 3] = src[x];
                }
                return;
            }
            /* ES 3.0: a RED texture reads (r, 0, 0, 1) */
            GL_RED => {
                for x in 0..w {
                    dst[x * 4] = src[x];
                    dst[x * 4 + 1] = 0;
                    dst[x * 4 + 2] = 0;
                    dst[x * 4 + 3] = 255;
                }
                return;
            }
            GL_RG => {
                for x in 0..w {
                    dst[x * 4] = src[x * 2];
                    dst[x * 4 + 1] = src[x * 2 + 1];
                    dst[x * 4 + 2] = 0;
                    dst[x * 4 + 3] = 255;
                }
                return;
            }
            _ => {}
        }
    } else if type_ == GL_FLOAT || is_half_float(type_) {
        /* Float texels into the 8-bit store: clamped to [0, 1]. This is
         * what an ES 3.0 float texture gets until the float texel formats
         * (RGBA16F/R16F/R32F: HDR light probes, shadow maps) land. */
        let comps = float_comps(format);

        for x in 0..w {
            let mut v = [0.0f32, 0.0, 0.0, 1.0];

            for (k, vk) in v.iter_mut().enumerate().take(comps) {
                *vk = if type_ == GL_FLOAT {
                    let o = (x * comps + k) * 4;
                    f32::from_ne_bytes([src[o], src[o + 1], src[o + 2], src[o + 3]])
                } else {
                    let o = (x * comps + k) * 2;
                    half_to_float(u16::from_ne_bytes([src[o], src[o + 1]]))
                };
            }
            if format == GL_LUMINANCE || format == GL_LUMINANCE_ALPHA {
                v[3] = if comps == 2 { v[1] } else { 1.0 };
                v[1] = v[0];
                v[2] = v[0];
            } else if format == GL_ALPHA {
                v[3] = v[0];
                v[0] = 0.0;
                v[1] = 0.0;
                v[2] = 0.0;
            }
            for k in 0..4 {
                dst[x * 4 + k] = unorm8(v[k]);
            }
        }
        return;
    } else {
        let s16 = |x: usize| u16::from_ne_bytes([src[x * 2], src[x * 2 + 1]]);

        if type_ == GL_UNSIGNED_SHORT_5_6_5 {
            for x in 0..w {
                let p = s16(x);
                let r = ((p >> 11) & 0x1F) as u8;
                let g = ((p >> 5) & 0x3F) as u8;
                let b = (p & 0x1F) as u8;
                dst[x * 4] = (r << 3) | (r >> 2);
                dst[x * 4 + 1] = (g << 2) | (g >> 4);
                dst[x * 4 + 2] = (b << 3) | (b >> 2);
                dst[x * 4 + 3] = 255;
            }
            return;
        }
        if type_ == GL_UNSIGNED_SHORT_4_4_4_4 {
            for x in 0..w {
                let p = s16(x);
                let r = ((p >> 12) & 0xF) as u8;
                let g = ((p >> 8) & 0xF) as u8;
                let b = ((p >> 4) & 0xF) as u8;
                let a = (p & 0xF) as u8;
                dst[x * 4] = r * 17;
                dst[x * 4 + 1] = g * 17;
                dst[x * 4 + 2] = b * 17;
                dst[x * 4 + 3] = a * 17;
            }
            return;
        }
        if type_ == GL_UNSIGNED_SHORT_5_5_5_1 {
            for x in 0..w {
                let p = s16(x);
                let r = ((p >> 11) & 0x1F) as u8;
                let g = ((p >> 6) & 0x1F) as u8;
                let b = ((p >> 1) & 0x1F) as u8;
                let a = (p & 0x1) as u8;
                dst[x * 4] = (r << 3) | (r >> 2);
                dst[x * 4 + 1] = (g << 3) | (g >> 2);
                dst[x * 4 + 2] = (b << 3) | (b >> 2);
                dst[x * 4 + 3] = if a != 0 { 255 } else { 0 };
            }
            return;
        }
        /* ES 3.0 table 3.2: RGB5_A1 also unpacks the 10-bit word (the only
         * internal format of the original tables that takes it, RGB10_A2
         * being es3_formats'). Its alpha has one bit: 2 and 3 are set. */
        if type_ == GL_UNSIGNED_INT_2_10_10_10_REV && format == GL_RGBA {
            for x in 0..w {
                let p = u32::from_ne_bytes([src[x * 4], src[x * 4 + 1], src[x * 4 + 2], src[x * 4 + 3]]);
                dst[x * 4] = unorm8((p & 0x3ff) as f32 / 1023.0);
                dst[x * 4 + 1] = unorm8(((p >> 10) & 0x3ff) as f32 / 1023.0);
                dst[x * 4 + 2] = unorm8(((p >> 20) & 0x3ff) as f32 / 1023.0);
                dst[x * 4 + 3] = if p >> 30 >= 2 { 255 } else { 0 };
            }
            return;
        }
    }
    /* Unhandled: leave opaque black. */
    for x in 0..w {
        dst[x * 4] = 0;
        dst[x * 4 + 1] = 0;
        dst[x * 4 + 2] = 0;
        dst[x * 4 + 3] = 255;
    }
}

/// GL_MAX_TEXTURE_SIZE (glGetIntegerv reports it): larger 2D levels are
/// GL_INVALID_VALUE.
const MAX_TEXTURE_SIZE: GLsizei = 4096;

/// A pixel transfer type enum GL ES 3.0 knows (any combination): another
/// value is GL_INVALID_ENUM, a known one in a combination the call does not
/// take GL_INVALID_OPERATION.
pub(crate) fn is_pixel_type_enum(type_: GLenum) -> bool {
    const GL_HALF_FLOAT_OES: GLenum = 0x8D61;
    matches!(
        type_,
        GL_UNSIGNED_BYTE
            | GL_BYTE
            | GL_UNSIGNED_SHORT
            | GL_SHORT
            | GL_UNSIGNED_INT
            | GL_INT
            | GL_HALF_FLOAT
            | GL_HALF_FLOAT_OES
            | GL_FLOAT
            | GL_UNSIGNED_SHORT_5_6_5
            | GL_UNSIGNED_SHORT_4_4_4_4
            | GL_UNSIGNED_SHORT_5_5_5_1
            | GL_UNSIGNED_INT_2_10_10_10_REV
            | GL_UNSIGNED_INT_10F_11F_11F_REV
            | GL_UNSIGNED_INT_5_9_9_9_REV
            | GL_UNSIGNED_INT_24_8
            | GL_FLOAT_32_UNSIGNED_INT_24_8_REV
    )
}

/// A pixel type ES 3.0 knows that the ES 2.0 surface does not take: a
/// `report-es2` build refuses it with GL_INVALID_ENUM in every unpacking call
/// (`check_format_type`: glTexImage2D, glTexSubImage2D, glTexImage3D,
/// glTexSubImage3D).
///
/// ES 2.0.25 (read from the extracted build/es_full_spec_2.0.25.txt), 3.6.2
/// Table 3.2 "TexImage2D and ReadPixels type parameter values" lists
/// UNSIGNED_BYTE, UNSIGNED_SHORT_5_6_5, UNSIGNED_SHORT_4_4_4_4 and
/// UNSIGNED_SHORT_5_5_5_1; 3.7.1 takes `type` "as described in section 3.6.2"
/// for TexImage2D, and 3.7.2 for TexSubImage2D. 2.5:
///
/// ```text
/// If a command that requires an enumerated value is passed a symbolic con-
/// stant that is not one of those specified as allowable for that command, the er-
/// ror INVALID_ENUM error is generated.
/// ```
///
/// The extensions this surface claims add types: GL_OES_texture_half_float
/// HALF_FLOAT_OES (0x8D61, not ES 3.0's HALF_FLOAT 0x140B),
/// GL_OES_depth_texture UNSIGNED_SHORT and UNSIGNED_INT, and
/// GL_OES_packed_depth_stencil UNSIGNED_INT_24_8_OES. A type one of them adds
/// is allowable, so a format it does not pair with is GL_INVALID_OPERATION
/// (the pair check), not GL_INVALID_ENUM. GL_FLOAT is GL_OES_texture_float's,
/// which this surface does not claim (`state::ALL_EXTENSION_NAMES`).
fn es3_only_pixel_type(type_: GLenum) -> bool {
    const GL_HALF_FLOAT_OES: GLenum = 0x8D61;
    let es2 = matches!(
        type_,
        GL_UNSIGNED_BYTE | GL_UNSIGNED_SHORT_5_6_5 | GL_UNSIGNED_SHORT_4_4_4_4 | GL_UNSIGNED_SHORT_5_5_5_1
    );
    let extension = type_ == GL_HALF_FLOAT_OES
        || (super::state::DEPTH_TEXTURE_EXTENSIONS
            && matches!(type_, GL_UNSIGNED_SHORT | GL_UNSIGNED_INT | GL_UNSIGNED_INT_24_8));
    crate::REPORT_ES2 && is_pixel_type_enum(type_) && !es2 && !extension
}

/// A pixel transfer format enum GL ES 3.0 knows (see [`is_pixel_type_enum`]).
pub(crate) fn is_pixel_format_enum(format: GLenum) -> bool {
    is_texture_format(format)
        || matches!(
            format,
            GL_DEPTH_COMPONENT | GL_DEPTH_STENCIL | GL_RED_INTEGER | GL_RG_INTEGER | GL_RGB_INTEGER | GL_RGBA_INTEGER
        )
}

/// Source bytes per texel for the (format,type) pair (for advancing rows).
pub(crate) fn src_bpp(format: GLenum, type_: GLenum) -> u32 {
    if type_ == GL_UNSIGNED_SHORT_5_6_5 || type_ == GL_UNSIGNED_SHORT_4_4_4_4 || type_ == GL_UNSIGNED_SHORT_5_5_5_1 {
        return 2;
    }
    /* depth (and depth-stencil) texels: one component of the type's size;
     * the 32F + 8 pair is 8 bytes (ES 3.0 table 3.2) */
    if format == GL_DEPTH_COMPONENT || format == GL_DEPTH_STENCIL {
        return match type_ {
            GL_UNSIGNED_SHORT => 2,
            GL_FLOAT_32_UNSIGNED_INT_24_8_REV => 8,
            _ => 4,
        };
    }
    /* ES 3.0's integer, signed and packed 32-bit uploads (es3_formats) */
    if es3_formats::only_for_new_formats(format, type_) {
        return es3_formats::texel_bytes(format, type_) as u32;
    }
    let comps: u32 = match format {
        GL_RGBA => 4,
        GL_RGB => 3,
        GL_LUMINANCE_ALPHA | GL_RG => 2,
        GL_LUMINANCE | GL_ALPHA | GL_RED => 1,
        _ => 4,
    };
    comps
        * match type_ {
            GL_FLOAT => 4,
            GL_HALF_FLOAT | GL_HALF_FLOAT_OES => 2,
            _ => 1,
        }
}

/* --------------------------------------------------------------------------- */

/// Zero a table slot (`memset(t, 0, sizeof(*t))`).
fn zero_texture(t: &mut GlTexture) {
    // SAFETY: every field of GlTexture is valid when all-zero.
    unsafe { core::ptr::write_bytes(t as *mut GlTexture, 0, 1) };
}

/// GL_TEXTURE_SRGB_DECODE_EXT of a texture (EXT_texture_sRGB_decode): true
/// is SKIP_DECODE_EXT. Per share group and texture slot, as the texture is
/// (every context of the group reads what one of them set), with the
/// texture's `serial` it was set for: an entry of another serial (the slot
/// was freed and reused, or the group's slot was) reads as the default,
/// DECODE_EXT. A table here rather than a field of `GlTexture` keeps that
/// struct and its C view (`struct gl_texture`) as they are.
#[derive(Clone, Copy)]
struct SrgbSkip {
    serial: u32,
    skip: bool,
}
static SRGB_SKIP: Global<[[SrgbSkip; MAX_TEXTURES]; MAX_SHARE_GROUPS]> = Global::zeroed();

fn srgb_skip_row(group: u8) -> &'static mut [SrgbSkip; MAX_TEXTURES] {
    // SAFETY: single-threaded by contract; no other reference is live.
    let rows = unsafe { SRGB_SKIP.get() };
    &mut rows[group as usize % MAX_SHARE_GROUPS]
}

/// Test knob: expose GL_EXT_texture_sRGB_decode on a build whose extension
/// list does not name it (none does yet), so the state can be tested on the
/// host. Not part of any shipped build.
#[cfg(feature = "host-test")]
pub static SRGB_DECODE_FORCED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Is GL_EXT_texture_sRGB_decode exposed: named in this build's extension
/// list (the gate every extension-only parameter follows)?
pub(super) fn srgb_decode_exposed() -> bool {
    #[cfg(feature = "host-test")]
    if SRGB_DECODE_FORCED.load(core::sync::atomic::Ordering::Relaxed) {
        return true;
    }
    super::state::extension_listed("GL_EXT_texture_sRGB_decode")
}

/// GL_TEXTURE_SRGB_DECODE_EXT of texture slot `ti` of share group `group` as
/// the texture object holds it: GL_DECODE_EXT (the default) or
/// GL_SKIP_DECODE_EXT. A bound sampler object overrides it
/// ([`srgb_decode_for_unit`]).
pub(super) fn srgb_decode_of(group: u8, t: &GlTexture, ti: usize) -> GLenum {
    let skip = srgb_skip_row(group).get(ti).is_some_and(|e| e.serial == t.serial && e.skip);
    if skip {
        GL_SKIP_DECODE_EXT
    } else {
        GL_DECODE_EXT
    }
}

/// The srgb_decode a draw uses for texture `t` (slot `ti` of `c`'s share
/// group) on texture unit `unit` of context `c`: the bound sampler object's
/// when one is bound (EXT_texture_sRGB_decode: the sampler's value overrides
/// the texture's), else the texture's. The sampler's binding is the
/// context's, the sampler and the texture's value its share group's. GL_DECODE_EXT or
/// GL_SKIP_DECODE_EXT; GL_DECODE_EXT on a build that does not expose the
/// extension.
#[doc(hidden)]
pub fn srgb_decode_for_unit(c: &GlContext, unit: usize, t: &GlTexture, ti: usize) -> GLenum {
    if !srgb_decode_exposed() {
        return GL_DECODE_EXT;
    }
    super::es3::sampler_srgb_decode(c, unit).unwrap_or_else(|| srgb_decode_of(c.group, t, ti))
}

/// The srgb_decode a draw uses for the GL_TEXTURE_2D bound on texture unit
/// `unit` of the current context ([`srgb_decode_for_unit`]), for a back end's
/// bind and for the host test; GL_DECODE_EXT with no context, no such unit or
/// no texture bound.
pub fn srgb_decode_bound_2d(unit: usize) -> GLenum {
    let Some(c) = context::current() else { return GL_DECODE_EXT };
    let Some(&name) = c.bound_texture_2d.get(unit) else { return GL_DECODE_EXT };
    let ti = if name == 0 { default_slot(GL_TEXTURE_2D) } else { c.texture_ref(name).map(|_| name as usize) };
    let Some(ti) = ti else { return GL_DECODE_EXT };
    let t = &c.objs_ref().textures[ti];
    if !t.used {
        return GL_DECODE_EXT;
    }
    srgb_decode_for_unit(c, unit, t, ti)
}

/// Free slot `t` of share group `group`'s names becomes a fresh texture
/// object: the one place a texture name is taken ([`free_texture`] gives it
/// back).
fn init_named_texture(group: u8, t: &mut GlTexture) {
    init_texture(t);
    high_water::took(Table::Textures, group);
}

/// A fresh texture object with the GL defaults.
fn init_texture(t: &mut GlTexture) {
    zero_texture(t);
    t.used = true;
    t.serial = context::next_object_stamp();
    t.min_filter = GL_NEAREST_MIPMAP_LINEAR; /* GL defaults */
    t.mag_filter = GL_LINEAR;
    t.wrap_s = GL_REPEAT;
    t.wrap_t = GL_REPEAT;
    t.max_level = MAX_LEVEL_DEFAULT; /* GL's default is "no clamp" */
    /* ES 3.0 table 6.10's initial values */
    t.max_level_set = 1000;
    t.min_lod = -1000.0;
    t.max_lod = 1000.0;
    t.wrap_r = GL_REPEAT;
    t.compare_mode = GL_NONE;
    t.compare_func = GL_LEQUAL;
    t.swizzle = [GL_RED as u16, GL_GREEN as u16, GL_BLUE as u16, GL_ALPHA as u16];
}

/// `GL_TEXTURE_MAX_LEVEL`'s default: the sampler is not clamped (the chain
/// this implementation can hold is `CAP_MIP_LEVELS` levels).
const MAX_LEVEL_DEFAULT: u8 = (CAP_MIP_LEVELS - 1) as u8;

#[no_mangle]
pub unsafe extern "C" fn glGenTextures(n: GLsizei, textures: *mut GLuint) {
    gl_trace!(glGenTextures);
    if n < 0 {
        context::set_error_no_ctx(GL_INVALID_VALUE, "glGenTextures");
        return;
    }
    let Some(c) = context::current() else { return };
    if textures.is_null() {
        return;
    }
    let n = n as usize;
    let mut made = 0;
    for h in 1..MAX_TEXTURES {
        if made >= n {
            break;
        }
        if !c.objs().textures[h].used {
            init_named_texture(c.group, &mut c.objs().textures[h]);
            // SAFETY: the application passes room for n names (GL
            // contract); a GLuint array is not assumed aligned.
            textures.add(made).write_unaligned(h as GLuint);
            made += 1;
        }
    }
    if made < n {
        /* the fixed pool is full: the rest are 0, which a client would
         * otherwise take for a usable name (upstream 7219228) */
        c.set_error(GL_OUT_OF_MEMORY, "glGenTextures");
    }
    for i in made..n {
        // SAFETY: as above.
        textures.add(i).write_unaligned(0);
    }
}

/// Before texels of texture `ti` are written (or read) in place: let every
/// kick that samples or renders into them run first, so an earlier draw
/// sees the earlier texels and a CPU write never races the GPU. Storage an
/// EGLImage shares is always settled (a sibling in another table may be
/// the one in use). The glClear waiting to be merged into the next draw
/// goes first when the texture is its target. False when the backend
/// failed to run the kicks (the write must not happen).
/// The next texel write stamp: one counter for every texture of every
/// context, so a stamp is never reused for other texels at an address that
/// was freed and handed out again. Never 0 (0 is "no stamp").
fn next_content_gen() -> u32 {
    static NEXT: Global<u32> = Global::new(0);
    // SAFETY: single-threaded by contract; no other reference is live.
    let n = unsafe { NEXT.get() };
    *n = n.wrapping_add(1).max(1);
    *n
}

/// The texels of `t` are about to change on the CPU (or its storage was laid
/// out again): give them a new stamp (`GlesTextureBind::content_gen`), which
/// tells a backend that keeps a copy of them to make it again. Storage an
/// EGLImage shares gets 0 instead: a sibling can write it without passing
/// here, so no copy of it may be kept.
fn stamp_texels(t: &mut GlTexture) {
    t.content_gen = if t.external { 0 } else { next_content_gen() };
    t.cpu_wrote = true;
}

/// The last stamp [`settle_texture`] gave, and the one it replaced: (before,
/// after). One pair for every texture: a stamp is never given twice.
static SETTLED: Global<(u32, u32)> = Global::new((0, 0));

fn note_settled(before: u32, after: u32) {
    // SAFETY: single-threaded by contract; no other reference is live.
    unsafe { *SETTLED.get() = (before, after) };
}

/// The stamp the texels stamped `gen` had before the write in progress: a
/// backend copy of that stamp lacks this write alone. 0 when `gen` did not
/// come from settling the texture for this write (new storage, a layout made
/// again): no copy can be brought up to date then.
fn gen_before(gen: u32) -> u32 {
    // SAFETY: as in `note_settled`.
    match unsafe { *SETTLED.get() } {
        (before, after) if after == gen && gen != 0 => before,
        _ => 0,
    }
}

/// Bring the depth a kick rendered into depth texture `ti` into its texels.
///
/// A draw with a depth texture at its depth attachment writes depth into the
/// backend's own depth/stencil buffer, keyed by the texture (draw.rs
/// ds_identity), not into the texels: the PowerVR's ISP stores packed D24S8
/// row-linear in its ZLS layout, the GC7000's pixel engine D24S8 row-linear
/// at its surface stride (both measured, gl_test 169). The GC7000's is not
/// a format its texture unit is known to sample; the PowerVR's TPU reads
/// its buffer as X8U24 and the V3D's TMU its own as DEPTH24_X8, so a draw
/// on those samples the buffer itself ([`depth_for_draw`]). Otherwise the
/// depth is resolved here, into the R32F texels the texture unit does
/// sample, when it is next read: before a draw samples the texture
/// (draw.rs `resolve_sampled_depth`, unless the backend samples the buffer
/// itself), and before the CPU writes it ([`settle_texture`], so a
/// sub-image keeps the rendered rest).
/// The kick that rendered it is waited for (`backend::wait_kick`, or a
/// finish), then the backend writes the
/// level the draw rendered (`backend::depth_resolve`, which answers 1 when
/// it keeps nothing for the texture: the texels stay as they are). The
/// texels' stamp moves, so a backend copy of them is made again.
///
/// The other way round, depth the CPU writes into the texels
/// ([`note_depth_texels_written`]) goes into the backend's buffer with the
/// next draw that has the texture at its depth attachment ([`depth_seed`]).
///
/// The plane holds one image of a cube or array texture: the face or layer
/// [`DEPTH_LAYER`] recorded for the level drawn, and the resolve writes that
/// image's rows ([`image_off`]). A draw into another image resolves first
/// ([`depth_image_switch`]).
///
/// A depth texture whose layout the back end owns has no plane: the draw
/// tests and writes the attached image in place (`GlesDraw::depth_owned_gpu`),
/// so this only waits for the kick and moves the texels' stamp.
pub(crate) fn resolve_depth(c: &mut GlContext, ti: usize) {
    let kick = framebuffer::texture_target_use(c, ti);
    let target = framebuffer::depth_target(c, ti);
    if kick == 0 || kick == target.resolved {
        return;
    }
    let Some(t) = c.objs_ref().textures.get(ti) else { return };
    let level = target.level as usize;
    if !depth_texture_rendered(t) || level >= t.chain_levels as usize || level >= CAP_MIP_LEVELS {
        return;
    }
    let layer = depth_layer(c, ti);
    /* that kick alone where the backend can wait for one (the later kicks
     * keep running); a backend without that wait finishes */
    let wait =
        || backend::wait_kick(kick).unwrap_or_else(|| if backend::flush() != 0 { -1 } else { backend::finish() });
    if backend::kick_pending(kick) && wait() != 0 {
        glog!("texture {}: the kick rendering its depth did not complete; its texels keep what they held", ti);
        return;
    }
    let t = &mut c.objs().textures[ti];
    /* a deferred store is allocated by its first reader: this one */
    if !ensure_storage(t) {
        glog!("texture {}: no storage to resolve its depth into", ti);
        return;
    }
    let (w, h) = ((t.width >> level).max(1), (t.height >> level).max(1));
    /* an owned depth texture is the depth surface itself (draw.rs
     * `resolve_ds_storage`, `GlesDraw::depth_owned_gpu`): the kick waited
     * for above wrote its texels in place, and the back end keeps no plane
     * of it to resolve */
    if owned_layout_of(t).is_some() {
        stamp_texels(t);
        t.levels_written = t.levels_written.max(level as u8);
        framebuffer::set_depth_resolved(c, ti, kick);
        return;
    }
    let pitch = t.level_pitch_at(level as u32);
    let bytes = image_bytes(t, level as u32);
    let Some(off) = image_off(t, level as u32, layer) else { return };
    let dst = (t.mem.cpu as *mut u8).wrapping_add(off);
    let id = context::ds_object_id(t.serial, true);
    // SAFETY: `dst` is the image's storage, `h` rows of `pitch` texels
    // (`image_off` checked them against the allocation); the kicks using it
    // completed.
    let rc = unsafe {
        if t.texfmt == GLES_TEXFMT_Z24X8 {
            resolve_depth_words(id, dst as *mut u32, w, h, pitch)
        } else {
            backend::depth_resolve(id, dst as *mut f32, w, h, pitch)
        }
    };
    if rc == 0 {
        // SAFETY: the bytes just written, inside the allocation.
        unsafe { osal::cache_flush(dst as *mut c_void, bytes) };
        stamp_texels(t);
        t.levels_written = t.levels_written.max(level as u8);
    } else if rc < 0 {
        glog!("texture {}: the backend did not resolve its depth ({})", ti, rc);
    }
    framebuffer::set_depth_resolved(c, ti, kick);
}

/// `backend::depth_resolve` into a texture's Z24X8 words at `dst`: the
/// back end answers floats, which go through scratch memory of the words'
/// own depths (the texels it does not write keep theirs) and back, exactly
/// (`ds_retention::depth_unorm24`). The entry's return code, or -1 when
/// there is no scratch memory.
///
/// # Safety
/// `dst` holds `h` rows of `pitch` words, `w <= pitch`, that no kick uses.
unsafe fn resolve_depth_words(id: u32, dst: *mut u32, w: u32, h: u32, pitch: u32) -> i32 {
    let (cols, rows) = (w as usize, h as usize);
    let Some(mut m) = super::blit::scratch_zeroed(cols * rows * 4) else { return -1 };
    let floats = m.cpu as *mut f32;
    let each = |f: &dyn Fn(*mut u32, *mut f32)| {
        for y in 0..rows {
            for x in 0..cols {
                f(dst.wrapping_add(y * pitch as usize + x), floats.wrapping_add(y * cols + x));
            }
        }
    };
    // SAFETY: `each` hands over texels of the caller's rows and of the
    // scratch memory, `w` x `h` floats at a pitch of `w`.
    each(&|word, z| unsafe { z.write(ds_retention::unorm24_depth(word.read())) });
    // SAFETY: as above.
    let rc = unsafe { backend::depth_resolve(id, floats, w, h, w) };
    if rc == 0 {
        // SAFETY: as above.
        each(&|word, z| unsafe { word.write(ds_retention::depth_unorm24(z.read())) });
    }
    osal::gpu_free(&mut m);
    rc
}

/// Is `texfmt` a store of a depth texture's texels, one float or one 24-bit
/// word (`backend::fixed_depth_texfmt`), four bytes either way?
pub(crate) fn is_depth_store(texfmt: u8) -> bool {
    matches!(texfmt, GLES_TEXFMT_R32F | GLES_TEXFMT_Z24X8)
}

/// A live depth texture whose rendered depth lives in the backend's buffer
/// until it is resolved ([`resolve_depth`]): GL_DEPTH_COMPONENT or
/// GL_DEPTH_STENCIL kept as R32F texels or Z24X8 words
/// ([`is_depth_store`]) the CPU can reach, or will reach once its deferred
/// storage is allocated ([`ensure_storage`]).
fn depth_texture_rendered(t: &GlTexture) -> bool {
    t.used
        && matches!(t.format, GL_DEPTH_COMPONENT | GL_DEPTH_STENCIL)
        && is_depth_store(t.texfmt)
        && (!t.mem.cpu.is_null() || t.storage_deferred)
}

/// Does glTexImage2D / glTexStorage2D lay a `w` x `h` image of `format`
/// (held as `texfmt`) out without its storage (`GlTexture::storage_deferred`)?
/// A 2D depth texture of one level 0 given no pixels, on a backend that
/// samples rendered depth from its own buffer
/// (`backend::defers_depth_storage`, the V3D): glmark2's shadow map, whose
/// R32F texels nobody reads (docs/notes/v3d-depth-storage.md). Cube faces,
/// arrays, 3D, block formats, colour and any upload with data allocate at
/// once, as before.
fn defers_storage(target: GLenum, format: GLenum, texfmt: u8, w: u32, h: u32, pixels: *const c_void) -> bool {
    target == GL_TEXTURE_2D
        && matches!(format, GL_DEPTH_COMPONENT | GL_DEPTH_STENCIL)
        && is_depth_store(texfmt)
        && pixels.is_null()
        && w != 0
        && h != 0
        && backend::defers_depth_storage()
}

/// The bytes the deferred store of `t` takes: the layout
/// [`texture_alloc_storage_deferred`] recorded, made again (it depends on
/// the size and the backend's constants alone).
fn deferred_storage_bytes(t: &GlTexture) -> usize {
    let bpp = gles_texfmt_bytes(t.texfmt);
    let (pot_stack, lvl_align) = (!backend::native_layered_textures(), backend::mip_level_align());
    chain_layout_npot(t.width, t.height, 1, bpp, false, lvl_align, pot_stack, false).map_or(0, |l| l.2 as usize)
}

/// [`osal::gpu_alloc_aligned`] for an image's storage (`align` 0: the
/// OSAL's own), that waits for freed blocks before it reports a refusal. A
/// freed block is held until the kick that may use it completes, so the pool
/// may have room only after this frame is submitted and done: submit, wait
/// and ask once more. With no frame open and the last kick complete nothing
/// is held, and the refusal stands without a wait.
pub(super) fn alloc_image_storage(heap: u64, bytes: usize, align: u32, mem: &mut OsalGpuMem) -> i32 {
    let rc = osal::gpu_alloc_aligned(heap, bytes, align, OSAL_MEM_DATA, mem);
    if rc == 0 {
        return rc;
    }
    /* was a frame open? `kick_pending(kick_id())` does not say: the PowerVR,
     * the V3D and the Mali answer true for the next kick before anything is
     * recorded. A flush does: the id moves on only when it submitted one */
    let next = backend::kick_id();
    let submitted = backend::flush() != 0 || backend::kick_id() != next;
    if !submitted && !backend::kick_pending(next.wrapping_sub(1)) {
        return rc;
    }
    /* a failure of either is counted as lost work; the second answer stands */
    backend::finish();
    osal::gpu_alloc_aligned(heap, bytes, align, OSAL_MEM_DATA, mem)
}

/// Texture `t`'s texels are about to be read or written: a store left
/// unallocated (`GlTexture::storage_deferred`) is allocated now, cleared, as
/// [`texture_alloc_laid_out`] would have at the glTexImage2D -- the same
/// bytes, the same zero texels, one pass later. False when the platform has
/// no memory for it or the memory could not be cleared (the caller's
/// GL_OUT_OF_MEMORY or no-image branch); the texture stays deferred. Nothing
/// for any other texture.
pub(crate) fn ensure_storage(t: &mut GlTexture) -> bool {
    if !t.storage_deferred {
        return true;
    }
    let bytes = deferred_storage_bytes(t);
    if bytes == 0 || alloc_image_storage(heap_data(), bytes, 0, &mut t.mem) != 0 {
        glog!("texture {}x{} (depth, {} bytes): out of GPU memory for its deferred storage", t.width, t.height, bytes);
        t.mem = OsalGpuMem::default();
        return false;
    }
    /* not every caller writes every texel: what the pool held before must
     * not be what the others read */
    if !context::clear_storage(&mut t.mem) {
        glog!("texture {}x{} (depth): its deferred storage could not be cleared", t.width, t.height);
        osal::gpu_free(&mut t.mem);
        return false;
    }
    t.storage_deferred = false;
    t.cpu_wrote = false;
    /* new texels at a new address: a backend copy of them is made again */
    stamp_texels(t);
    true
}

/// [`ensure_storage`] of texture slot `ti`, for a reader that holds the
/// context; a failure is logged and the reader takes its no-image branch.
pub(crate) fn ensure_storage_at(c: &mut GlContext, ti: usize) -> bool {
    match c.objs().textures.get_mut(ti) {
        Some(t) => ensure_storage(t),
        None => true,
    }
}

/// A draw is about to sample 2D texture `ti`: the depth a kick rendered into
/// it, if any, reaches the draw one of two ways. The backend samples it
/// from its own depth buffer (`backend::samples_rendered_depth`): the
/// texels are left as they are, stale, and the draw's binding carries the
/// depth object's id (the answer, `GlesTextureBind::depth_id`); the next CPU
/// read or write of the texels resolves them then (every [`settle_texture`],
/// the copies and blits). Or the backend does not, and the depth is
/// resolved into the texels now ([`resolve_depth`], as before): 0.
///
/// The kick that rendered the depth is submitted before the question
/// (`backend::flush`, no wait): the backend's record of what that job
/// stored is then complete, and the answer is read from it. That submit is
/// the one the draw's target change would make a moment later (glmark2
/// binds the canvas back right after its depth pass), and it is what the
/// resolve did before reading the buffer, less the wait.
///
/// Only the whole texture is read from the buffer: its level 0 is the level
/// rendered and its only level, so the draw samples that level alone
/// whatever its filters (draw.rs `sampling_fields`: a one-level texture
/// never samples a chain). A level above 0 rendered, or a chain, resolves.
/// The V3D's buffer is D24S8, which its texture unit reads as a 24-bit
/// depth: the same bits the resolve converts (v3d/backend.rs
/// `v3d_depth_resolve`), so a draw reads the same depth either way, less
/// the CPU's detile of the buffer and the copy of the texels for the
/// texture unit (docs/notes/pi4-glmark2-cpu.md: all of glmark2 shadow's
/// frame, 39% of refract's).
pub(crate) fn depth_for_draw(c: &mut GlContext, ti: usize) -> u32 {
    let kick = framebuffer::texture_target_use(c, ti);
    let target = framebuffer::depth_target(c, ti);
    if kick == 0 || kick == target.resolved {
        /* the draw samples the texels: a deferred store that was never
         * rendered is allocated, cleared, as it would have been */
        ensure_storage_at(c, ti);
        return 0;
    }
    if let Some(t) = c.objs_ref().textures.get(ti) {
        /* an owned depth texture was drawn in place (draw.rs
         * `resolve_ds_storage`, `GlesDraw::depth_owned_gpu`): the draw
         * samples the very storage the kick writes, after it in the GPU's
         * order, so it needs no resolve and no wait. It is not marked
         * resolved: a CPU reader still waits for the kick ([`resolve_depth`]) */
        if depth_texture_rendered(t) && t.mem.gpu != 0 && owned_kind(t) == backend::GLES_TEXBIND_OWNED_DEPTH {
            return 0;
        }
        if depth_texture_rendered(t) && t.target == GL_TEXTURE_2D && target.level == 0 && t.levels <= 1 {
            let id = context::ds_object_id(t.serial, true);
            let (w, h) = (t.width, t.height);
            let submitted = !backend::kick_pending(kick) || backend::flush() == 0;
            if submitted && backend::samples_rendered_depth(id, w, h) {
                return id;
            }
        }
    }
    resolve_depth(c, ti);
    ensure_storage_at(c, ti);
    0
}

/// A glClear waiting to be merged into the next draw renders into texture
/// `ti` when it is one of the colour attachments (any of
/// COLOR_ATTACHMENT0..3, not only the first: a clear of draw buffer 3 is as
/// pending as one of draw buffer 0), the depth attachment or the stencil
/// attachment of the bound framebuffer, or of the framebuffer the pending
/// clear was recorded for (a clear of a framebuffer with texture
/// attachments is not parked, so it stays pending across a
/// glBindFramebuffer that leaves it): it goes out now, to its own
/// framebuffer, before a CPU access of the texels that comes after it in
/// GL's order (it then is one of the kicks waited for).
///
/// An EGLImage's storage (`external`) is reached under other names too: a
/// sibling texture, a renderbuffer made from the image. An attachment that
/// covers any byte of `ti`'s storage counts for such a texture
/// ([`attached_image_bytes`]). An ordinary texture is looked up by name
/// alone.
pub(crate) fn flush_clear_into(c: &mut GlContext, ti: usize) {
    let shared = c.objs_ref().textures.get(ti).filter(|t| t.external).map(|t| (t.mem.gpu, t.mem.size as u64));
    let has = |c: &GlContext, f: GLuint| {
        f != 0
            && c.framebuffer_ref(f).is_some_and(|fb| {
                core::iter::once(&fb.color).chain(fb.color_n.iter()).chain([&fb.depth, &fb.stencil]).any(|a| {
                    (a.type_ == GL_TEXTURE && a.name as usize == ti)
                        || shared.is_some_and(|(at, len)| {
                            attached_image_bytes(c, a).is_some_and(|(a_at, a_len)| a_at < at + len && at < a_at + a_len)
                        })
                })
            })
    };
    let pc = draw::pending_clear_of(c);
    let pending_fb = if pc.color || pc.depth || pc.stencil { pc.fb } else { 0 };
    if has(c, c.bound_framebuffer) || has(c, pending_fb) {
        /* a parked clear holds no texture; a pending clear of another
         * framebuffer goes out to that framebuffer (settle_pending_clear) */
        draw::flush_bound_clear(c);
    }
}

/// The GPU address and length of the bytes attachment `a` renders into, when
/// they are an EGLImage's storage (`external`): an image's renderbuffer or
/// sibling texture is its image's range; a face of a cube map that is an
/// image's source is that face's rows of the level, where the images of its
/// faces find them (egl.rs `image_of_texture`). A texture whose layout the
/// back end owns is one resource and counts as a whole. `None` for storage
/// no other name reaches.
fn attached_image_bytes(c: &GlContext, a: &GlAttachment) -> Option<(u64, u64)> {
    if a.type_ == GL_RENDERBUFFER {
        let rb = c.renderbuffer_ref(a.name).filter(|rb| rb.external)?;
        return Some((rb.mem.gpu, rb.mem.size as u64));
    }
    if a.type_ != GL_TEXTURE {
        return None;
    }
    let t = c.texture_ref(a.name).filter(|t| t.external)?;
    let level = a.level.max(0) as usize;
    if t.layers != 6 || level >= CAP_MIP_LEVELS || owned_layout_of(t).is_some() {
        return Some((t.mem.gpu, t.mem.size as u64));
    }
    let rows = u64::from((t.height >> level).max(1));
    let face = rows * u64::from(t.level_pitch_at(level as u32)) * gles_texfmt_bytes(t.texfmt) as u64;
    Some((t.mem.gpu + u64::from(t.level_off[level]) + a.layer.max(0) as u64 * face, face))
}

/// The CPU is about to read or write levels 1.. of texture `ti`, whose last
/// glGenerateMipmap the backend made in its own image
/// (`GlTexture::chain_in_backend`): the backend writes the chain back into
/// the storage first (`backend::return_mipmap_chain`), and the storage is
/// GL's chain again. Nothing for any other texture.
///
/// False when the GPU work that made the chain was lost: levels 1.. hold
/// what was there before or part of the chain, and a kick that only timed
/// out may still write them, so the caller must not read or write them on
/// the CPU. The chain then stays the backend's and the next call asks again.
/// The table's entry returns nothing; the loss is seen as
/// `backend::gpu_work_lost` moving over the call. Known limit: a loss first
/// seen by another wait (a glFinish, another texture's chain in the same
/// kick, a reset another context met) was counted there, and this call, whose
/// fence reads as complete by then, answers true.
///
/// The callers that ignore the answer: an attached level (framebuffer.rs) is
/// reached by the GPU, in kick order, and a glReadPixels of it withholds its
/// pixels after a counted loss; an EGLImage (egl.rs) is level 0 alone; a blit
/// (blit.rs) waited for every kick before it asked, and stopped there on a
/// loss; [`take_pe_order`] goes on as it does after a lost kick, since level
/// 0 must change its order for the render that follows (levels 1.. hold no
/// chain to spoil, and the loss is counted).
pub(super) fn chain_back(c: &mut GlContext, ti: usize) -> bool {
    let Some(t) = c.objs_ref().textures.get(ti) else { return true };
    if !t.used || !t.chain_in_backend {
        return true;
    }
    let lost = backend::gpu_work_lost();
    backend::return_mipmap_chain(&draw::texture_bind_2d(t), t.chain_levels as u32);
    if backend::gpu_work_lost() != lost {
        return false;
    }
    c.objs().textures[ti].chain_in_backend = false;
    true
}

/// The CPU is about to read or write the texels of texture `ti`: a backend
/// whose jobs stored level 0 of a render target into its own image alone
/// writes it into the storage first (`backend::storage_current`, the V3D's
/// lazy raster store, docs/notes/v3d-lazy-raster.md).
pub(crate) fn storage_back(c: &GlContext, ti: usize) {
    let Some(t) = c.objs_ref().textures.get(ti) else { return };
    if t.used && t.target == GL_TEXTURE_2D && !t.mem.impl_.is_null() {
        backend::storage_current(&draw::texture_bind_2d(t));
    }
}

/// Wait until every pending kick of `kicks` (kicks that read or write one
/// texture's storage; 0 is no kick) has completed, and for no other kick
/// the backend can leave running: 0, or non-zero when one of them did not
/// complete (the caller must not touch the storage then).
///
/// A kick that is the open frame (`backend::kick_id()`) is submitted first;
/// the open frame is submitted for nothing else. Each kick is then waited
/// for alone (`backend::wait_kick`), so a kick of another context that came
/// after it keeps running; the GPU runs the kicks in order, so the kicks
/// before it complete with it. A backend without `wait_kick` submits the
/// open frame and finishes, as before.
fn wait_kicks_using(kicks: &[u32]) -> i32 {
    for &k in kicks {
        if !backend::kick_pending(k) {
            continue;
        }
        if k == backend::kick_id() && backend::flush() != 0 {
            return -1;
        }
        match backend::wait_kick(k) {
            Some(0) => {}
            Some(rc) => return rc,
            None => return if backend::flush() != 0 { -1 } else { backend::finish() },
        }
    }
    0
}

/// Does a GPU reset leave its mark only in the back end's wait? The GC7000's
/// driver marks the fences it abandons as done, so `backend::kick_pending`
/// answers false for a kick that never drew, and `backend::wait_kick` of it
/// says so, once, without waiting. No other back end is asked about a
/// kick that is not pending.
const ABANDONED_READS_COMPLETE: bool = cfg!(feature = "gpu-vivante");

/// The CPU is about to read texels of texture `ti` that a kick may have drawn,
/// and has waited for the pending ones: was the render it relies on lost? Yes
/// when the last kick that rendered into it was abandoned by a reset (the
/// back end reports that once, and it is counted then), or when a loss was
/// counted since `before` (`backend::gpu_work_lost` as the caller's wait
/// began): a wait on the way met it, and it may be this render's. A kick that
/// only sampled the texture is not asked about: the texels do not depend on
/// it. Always false on a back end whose abandoned kicks stay pending.
///
/// Known limits: a loss that another wait met before `before` (a glFinish)
/// was reported there, and only the newest render into the texture is known.
pub(super) fn render_lost(c: &GlContext, ti: usize, before: u32) -> bool {
    if !ABANDONED_READS_COMPLETE {
        return false;
    }
    let kick = framebuffer::texture_target_use(c, ti);
    let abandoned = kick != 0 && !backend::kick_pending(kick) && backend::wait_kick(kick).is_some_and(|rc| rc != 0);
    abandoned || backend::gpu_work_lost() != before
}

/// The CPU is about to write texels of texture `ti`, and reads none of them:
/// see [`settle_texels`].
fn settle_texture(c: &mut GlContext, ti: usize) -> bool {
    settle_texels(c, ti, false)
}

/// [`settle_texture`] for a caller that copies or filters texels the texture
/// holds: false as well when the render they come from was lost
/// ([`render_lost`]).
fn settle_for_read(c: &mut GlContext, ti: usize) -> bool {
    settle_texels(c, ti, true)
}

/// Before the CPU writes texture `ti`'s texels: what the GPU still has to do
/// with them is done, and the texels take a new stamp. False, with the texels
/// not to be touched, when that work did not complete.
fn settle_texels(c: &mut GlContext, ti: usize, reads: bool) -> bool {
    let lost = backend::gpu_work_lost();
    flush_clear_into(c, ti);
    resolve_depth(c, ti);
    /* every CPU access of the texels finds storage (a deferred depth store) */
    if !ensure_storage(&mut c.objs().textures[ti]) {
        return false;
    }
    let t = &c.objs_ref().textures[ti];
    /* A pending kick that only SAMPLED the texture reads a copy on a backend
     * that samples texel copies (the V3D: tiled copies made when the draw
     * was recorded), so the write need not wait for it: under the async
     * swap that wait submitted the frame being drawn and waited out the
     * previous frame's render at every refill (DEMO14, uploads 21 ms). A
     * kick that renders into the texture (texture_target_use) and storage an
     * EGLImage shares still wait. */
    let sampled = if backend::samples_texel_copies() { 0 } else { t.last_use };
    let rendered = framebuffer::texture_target_use(c, ti);
    /* An EGLImage's storage has users this context does not know: every
     * kick is waited for. Otherwise the texture's own kicks alone: a kick
     * of another context that never touches it keeps running (issue
     * #32151: a UI window's small upload waited out another context's
     * long render). */
    let rc = if t.external {
        if backend::flush() != 0 {
            -1
        } else {
            backend::finish()
        }
    } else {
        wait_kicks_using(&[sampled, rendered])
    };
    if rc != 0 {
        glog!("texture {}: the kicks using it did not complete; the update is dropped", ti);
        return false;
    }
    /* a chain the backend made in its own image comes back into the
     * storage before the storage is written (the write may be into one of
     * its levels, or into level 0 under them) */
    if !chain_back(c, ti) {
        glog!("texture {}: the GPU work that made its mipmap chain was lost; the update is dropped", ti);
        return false;
    }
    if reads && render_lost(c, ti, lost) {
        glog!("texture {}: the render into it was lost; its texels are not read", ti);
        return false;
    }
    /* and level 0 a backend's jobs stored in its image alone */
    storage_back(c, ti);
    /* every CPU write of the texels comes through here first (a fresh
     * upload apart: `texture_write_rect` notes that one) */
    let t = &mut c.objs().textures[ti];
    let before = t.content_gen;
    stamp_texels(t);
    note_settled(before, t.content_gen);
    note_depth_texels_written(t);
    true
}

/// glBlitFramebuffer wrote texels of `level` of texture `ti` on the CPU,
/// with every kick already complete (`framebuffer::gpu_idle_for_cpu`): the
/// texels take a new stamp, so a backend copy of them is made again, and
/// the level counts as written. A depth texture's texels are newer than
/// the backend's plane now ([`note_depth_texels_written`]).
pub(crate) fn note_blit_written(c: &mut GlContext, ti: usize, level: GLint) {
    let t = &mut c.objs().textures[ti];
    stamp_texels(t);
    note_level_written(t, level);
    note_depth_texels_written(t);
}

/// The CPU wrote texels of `t` (an upload with data, a depth blit). For a
/// depth texture the depth plane a backend keeps for it is then older than
/// the texels: rendered depth reached them first ([`resolve_depth`], which
/// every such write calls before it writes), and a fresh storage gave the
/// object a new generation, whose plane holds nothing. The next draw with
/// the texture at its depth attachment hands the texels to the backend
/// ([`depth_seed`]), so it tests against them, and a later resolve does
/// not write the old plane over them.
fn note_depth_texels_written(t: &mut GlTexture) {
    if depth_texture_rendered(t) {
        t.depth_texels_newer = true;
    }
}

/// What a draw whose depth attachment is `a` hands its backend as
/// `GlesDraw::depth_texels` / `depth_texels_pitch` /
/// `depth_texels_unorm24`: the attached level's texels of a depth texture
/// the CPU wrote since the backend's plane matched them
/// ([`note_depth_texels_written`]), or (null, 0, false). The rows are those
/// of the attached face or layer of the level (`a.layer`, image 0 of a 2D
/// texture), `ds_w` x `ds_h` (draw.rs `ds_identity` sizes the draw by the
/// same level).
pub(crate) fn depth_seed(c: &GlContext, a: &GlAttachment) -> (*const f32, u32, bool) {
    const NONE: (*const f32, u32, bool) = (core::ptr::null(), 0, false);
    if a.type_ != GL_TEXTURE {
        return NONE;
    }
    let Some(t) = c.texture_ref(a.name).filter(|t| t.depth_texels_newer && depth_texture_rendered(t)) else {
        return NONE;
    };
    let level = a.level.max(0) as u32;
    if t.mem.cpu.is_null() || level >= u32::from(t.chain_levels) || level as usize >= CAP_MIP_LEVELS {
        return NONE;
    }
    /* an owned depth texture is its own depth surface: nothing to seed */
    if owned_layout_of(t).is_some() {
        return NONE;
    }
    let Some(off) = image_off(t, level, a.layer.max(0) as u32) else { return NONE };
    let pitch = t.level_pitch_at(level);
    if pitch < (t.width >> level).max(1) {
        return NONE;
    }
    ((t.mem.cpu as *const u8).wrapping_add(off) as *const f32, pitch, t.texfmt == GLES_TEXFMT_Z24X8)
}

/// The bytes one image (a face or layer, or the whole level of a 2D texture)
/// of level `level` of R32F texture `t` spans: `lh` rows of
/// `level_pitch_at(level)` texels, the last one only as wide as the level.
fn image_bytes(t: &GlTexture, level: u32) -> usize {
    let (w, h) = ((t.width >> level).max(1) as usize, (t.height >> level).max(1) as usize);
    (h - 1) * t.level_pitch_at(level) as usize * 4 + w * 4
}

/// The byte offset of image `layer` (cube face or array layer; 0 for a 2D
/// texture) of level `level` of R32F texture `t`: images are stacked inside
/// the level, image k starting `k * lh` rows below `level_off[level]` (the
/// layout of the colour path, framebuffer.rs `attachment_storage`, with
/// 4-byte texels). None when the level or layer is not the texture's, or the
/// image does not fit the allocation, and for a texture whose layout the
/// back end owns ([`owned_layout_of`]: its image is no rows of the
/// allocation, and is reached through the texel hooks alone).
pub(crate) fn image_off(t: &GlTexture, level: u32, layer: u32) -> Option<usize> {
    let l = level as usize;
    if l >= t.chain_levels as usize
        || l >= CAP_MIP_LEVELS
        || layer >= u32::from(t.layers.max(1))
        || owned_layout_of(t).is_some()
    {
        return None;
    }
    let lh = (t.height >> level).max(1) as usize;
    let off = t.level_off[l] as usize + layer as usize * lh * t.level_pitch_at(level) as usize * 4;
    (off.checked_add(image_bytes(t, level))? <= t.mem.size).then_some(off)
}

/// Per share group and texture name (as the `DepthTarget` it goes with),
/// for a depth texture a draw renders depth into: the face or layer of the
/// level [`framebuffer::depth_target`] records whose depth the backend's
/// plane holds (the backend keeps one plane per texture,
/// docs/notes/blit-depth-layers.md (b)), with the storage generation it was
/// recorded for. An entry of another generation (the storage was specified
/// again, or the group's slot was taken again) reads as 0, as does a freed
/// texture's ([`free_texture`]). A table here rather than a field of
/// `DepthTarget` keeps framebuffer.rs as it is.
#[derive(Clone, Copy)]
struct DepthLayer {
    layer: u16,
    gen: u32,
}
static DEPTH_LAYER: Global<[[DepthLayer; MAX_TEXTURES]; MAX_SHARE_GROUPS]> = Global::zeroed();

fn depth_layer_row(group: u8) -> &'static mut [DepthLayer; MAX_TEXTURES] {
    // SAFETY: single-threaded by contract; no other reference is live.
    let rows = unsafe { DEPTH_LAYER.get() };
    &mut rows[group as usize % MAX_SHARE_GROUPS]
}

/// A share group slot starts: no texture of it has a face or layer recorded
/// (as `framebuffer::reset_target_marks` for the `DepthTarget`s).
pub(super) fn reset_depth_layers(group: u8) {
    // SAFETY: single-threaded by contract; no other reference is live.
    let rows = unsafe { DEPTH_LAYER.get() };
    rows[group as usize % MAX_SHARE_GROUPS] = [DepthLayer { layer: 0, gen: 0 }; MAX_TEXTURES];
}

/// The face or layer the backend's plane of depth texture `ti` holds.
fn depth_layer(c: &GlContext, ti: usize) -> u32 {
    let gen = c.objs_ref().textures.get(ti).map_or(0, |t| t.storage_gen);
    depth_layer_row(c.group).get(ti).filter(|e| e.gen == gen).map_or(0, |e| u32::from(e.layer))
}

/// Forget the face or layer recorded for texture slot `ti` (freed).
fn forget_depth_layer(group: u8, ti: usize) {
    if let Some(e) = depth_layer_row(group).get_mut(ti) {
        *e = DepthLayer { layer: 0, gen: 0 };
    }
}

/// The orphan in texture slot `from` moved to slot `to` (glBindTexture of
/// its name): its recorded face or layer follows it, as its `DepthTarget`
/// does (framebuffer.rs `orphan_moved`), and so does its srgb_decode, which
/// the units that hold it sample with.
fn side_state_moved(c: &GlContext, from: usize, to: usize) {
    let row = depth_layer_row(c.group);
    if from < MAX_TEXTURES && to < MAX_TEXTURES {
        row[to] = row[from];
        row[from] = DepthLayer { layer: 0, gen: 0 };
        let skip = srgb_skip_row(c.group);
        skip[to] = skip[from];
        let formats = level_formats_row(c.group);
        formats[to] = formats[from];
    }
}

/// A draw is being recorded with `a`, a depth texture, at its depth
/// attachment: the backend's plane holds `a`'s face or layer from now on.
/// Called with `framebuffer::stamp_depth_target`, which records the level.
pub(crate) fn stamp_depth_layer(c: &GlContext, a: &GlAttachment) {
    let ti = a.name as usize;
    if a.type_ != GL_TEXTURE {
        return;
    }
    let gen = c.objs_ref().textures.get(ti).map_or(0, |t| t.storage_gen);
    if let Some(e) = depth_layer_row(c.group).get_mut(ti) {
        *e = DepthLayer { layer: a.layer.clamp(0, u16::MAX as GLint) as u16, gen };
    }
}

/// A draw is about to render into image `a` (level, face or layer) of a
/// depth texture, whose backend plane holds another image of it (the one
/// [`framebuffer::depth_target`] and [`DEPTH_LAYER`] record): the plane is
/// resolved into that image's rows first ([`resolve_depth`], which waits
/// for the kick that drew it, and does nothing when the texels already hold
/// it), then the texels count as newer than the plane, so the draw seeds the
/// plane from `a`'s rows ([`depth_seed`]). A draw that clears the whole plane
/// (`whole_clear`) needs no seed, and none is asked for. Nothing for the
/// image the plane holds (a 2D texture drawn at one level, as before), for a
/// texture no draw rendered into yet (its plane holds nothing), or for any
/// other attachment.
pub(crate) fn depth_image_switch(c: &mut GlContext, a: &GlAttachment, whole_clear: bool) {
    let ti = a.name as usize;
    if a.type_ != GL_TEXTURE || framebuffer::texture_target_use(c, ti) == 0 {
        return;
    }
    /* an owned depth texture has no plane: each image is drawn in place */
    if !c.objs_ref().textures.get(ti).is_some_and(|t| depth_texture_rendered(t) && owned_layout_of(t).is_none()) {
        return;
    }
    let held = (u32::from(framebuffer::depth_target(c, ti).level), depth_layer(c, ti));
    let want = (a.level.clamp(0, u8::MAX as GLint) as u32, a.layer.clamp(0, u16::MAX as GLint) as u32);
    if held == want {
        return;
    }
    resolve_depth(c, ti);
    if !whole_clear {
        note_depth_texels_written(&mut c.objs().textures[ti]);
    }
}

/// The backend recorded a draw that carried the texels of the bound draw
/// framebuffer's depth texture ([`depth_seed`]): its plane holds them, and
/// later draws carry nothing until the CPU writes the texels again.
pub(crate) fn depth_seeded(c: &mut GlContext) {
    let Some(a) = c.framebuffer_ref(c.bound_framebuffer).filter(|_| c.bound_framebuffer != 0).map(|fb| fb.depth) else {
        return;
    };
    if a.type_ == GL_TEXTURE {
        if let Some(t) = c.objs().textures.get_mut(a.name as usize) {
            t.depth_texels_newer = false;
        }
    }
}

/// A draw is about to render into texture `ti` (a colour attachment of the
/// bound framebuffer). On a backend whose RGBA8888 target is B,G,R,A the
/// pixel engine writes the pixels it covers in that order and leaves the
/// rest, so an RGBA8 texture uploaded by the CPU (R,G,B,A) would end up half
/// in each: the first time, every texel is converted to B,G,R,A here and the
/// texture says so (`pe_order`), which the binding's `bgra` carries to the
/// backend and every later upload follows. A kick still sampling the old
/// texels is waited for first; the texels' stamp moves, so a backend copy
/// of them is rebuilt. An XRGB8888 image (`bgra`) is already B,G,R,X.
///
/// The GC7000 backend used to guess this from a ring of the last 8
/// render-target addresses, which forgot a texture after 8 other targets,
/// kept a freed block's address as "rendered" for the CPU upload that
/// reused it, and left a sub-image upload into a rendered texture in the
/// other order (dEQP fbo.render on the i.MX8MP, order-dependent).
pub(crate) fn take_pe_order(c: &mut GlContext, ti: usize) {
    if !backend::rt_rgba8888_is_bgra() {
        return;
    }
    let t = &c.objs_ref().textures[ti];
    if t.pe_order
        || t.bgra
        /* RGBA8's bytes: RGBA8, and the sRGB class, whose surface the
         * pixel engine draws in the same order (docs/es3/srgb.md 6.1) */
        || !backend::gles_texfmt_is_rgba8_bytes(t.texfmt)
        || t.mem.impl_.is_null()
        || matches!(t.format, GL_DEPTH_COMPONENT | GL_DEPTH_STENCIL)
    {
        return;
    }
    /* Nothing the CPU wrote since the storage was cleared: the texels are
     * undefined (glTexImage2D with no data -- a render target, a layer, a
     * shadow map), and a pass over them would cost 10-100 ms for a 1080p
     * target for nothing. Only the flag changes. */
    if t.cpu_wrote {
        /* An EGLImage's storage is sampled under other names too, whose
         * kicks this texture's `last_use` does not hold: every kick is
         * waited for, as in `settle_texture`. */
        let rc = if !t.external {
            wait_kicks_using(&[t.last_use])
        } else if backend::flush() != 0 {
            -1
        } else {
            backend::finish()
        };
        if rc != 0 {
            glog!("texture {}: the kicks sampling it did not complete; its texels are not converted", ti);
        }
        /* a chain the backend is still making (its kick is in no stamp)
         * is written before the levels are converted */
        chain_back(c, ti);
        let t = &mut c.objs().textures[ti];
        if !t.mem.cpu.is_null() {
            // SAFETY: the texture's whole CPU mapping, RGBA8 texels (4 bytes
            // each, the padding included); no kick uses it any more.
            unsafe {
                osal::cache_invd(t.mem.cpu, t.mem.size);
                swap_red_blue(core::slice::from_raw_parts_mut(t.mem.cpu as *mut u8, t.mem.size & !3));
                osal::cache_flush(t.mem.cpu, t.mem.size);
            }
        } else if note_unconverted(ti) {
            /* no CPU view (gpu_write only): flagged without converting, so
             * texels the CPU wrote read with red and blue swapped */
            glog!("texture {}: no CPU view to convert its texels to the pixel engine's order", ti);
        }
    }
    let t = &mut c.objs().textures[ti];
    t.pe_order = true;
    stamp_texels(t);
    /* An EGLImage's storage is shared: every texture on it, in every share
     * group, and the image take the same order. The texels are converted
     * once: a render through a sibling finds its flag set. */
    if t.external {
        let gpu = t.mem.gpu;
        context::for_each_image_texture(gpu, |other| {
            if other.texfmt == GLES_TEXFMT_RGBA8 && !other.bgra {
                other.pe_order = true;
            }
        });
        super::egl::image_note_pe_order(gpu);
    }
}

/// True the first time for texture slot `ti` (a log line once per texture).
fn note_unconverted(ti: usize) -> bool {
    static SEEN: Global<[u64; TEXTURE_SLOTS.div_ceil(64)]> = Global::zeroed();
    // SAFETY: single-threaded by contract; no other reference is live.
    let seen = unsafe { SEEN.get() };
    let (w, bit) = (ti / 64, 1u64 << (ti % 64));
    if w >= seen.len() || seen[w] & bit != 0 {
        return false;
    }
    seen[w] |= bit;
    true
}

/// Is the texture's storage something the upload converters write (RGBA8,
/// the float texel formats or the narrow L8/A8/LA8/R8/RG8 ones; not
/// block-compressed, not an RGB565 image)?
fn texels_writable(t: &GlTexture) -> bool {
    t.has_image()
        && t.block_bytes == 0
        && (matches!(
            t.texfmt,
            GLES_TEXFMT_RGBA8
                | GLES_TEXFMT_SRGB8_A8
                | GLES_TEXFMT_RGBA16F
                | GLES_TEXFMT_R16F
                | GLES_TEXFMT_R32F
                | GLES_TEXFMT_Z24X8
        ) || is_narrow(t.texfmt)
            || es3_formats::by_index(t.es3_fmt).is_some())
}

#[no_mangle]
pub unsafe extern "C" fn glActiveTexture(texture: GLenum) {
    gl_trace!(glActiveTexture);
    let Some(c) = context::current() else { return };
    if texture < GL_TEXTURE0 || texture >= GL_TEXTURE0 + CAP_COMBINED_TEXTURE_UNITS as u32 {
        c.set_error(GL_INVALID_ENUM, "glActiveTexture");
        return;
    }
    c.active_texture = texture - GL_TEXTURE0;
}

#[no_mangle]
pub unsafe extern "C" fn glBindTexture(target: GLenum, texture: GLuint) {
    gl_trace!(glBindTexture);
    let Some(c) = context::current() else { return };
    if !matches!(target, GL_TEXTURE_2D | GL_TEXTURE_CUBE_MAP | GL_TEXTURE_2D_ARRAY | GL_TEXTURE_3D)
        || es3_only_texture_target(target)
    {
        c.set_error(GL_INVALID_ENUM, "glBindTexture");
        return;
    }
    /* the slot the name lives in; a name past the pool borrows one */
    let Some(texture) = names::bind_slot(c, Kind::Texture, texture, |s| !c.objs_ref().textures[s].used) else {
        c.set_error(GL_OUT_OF_MEMORY, "glBindTexture");
        return;
    };
    if texture != 0 {
        if c.objs().textures[texture as usize].orphan {
            /* the deleted name bound again: a new object under the name;
             * the orphan moves to a free slot and the framebuffers and
             * units that hold it follow (framebuffer.rs, the orphan rule) */
            let free = (1..MAX_TEXTURES).find(|&i| !c.objs().textures[i].used);
            if let Some(to) = free {
                let objs = c.objs();
                // SAFETY: GlTexture is valid all-zero (see zero_texture).
                let moved = core::mem::replace(&mut objs.textures[texture as usize], unsafe { core::mem::zeroed() });
                objs.textures[to] = moved;
                framebuffer::texture_orphan_moved(c, texture, to as GLuint);
                side_state_moved(c, texture as usize, to);
            } else {
                glog!("texture {}: no free slot for its orphan; the framebuffers follow the name", texture);
                free_texture(c, texture);
                /* a unit's target is fixed and the new object's may be
                 * another: the units hold nothing */
                unbind_texture(c, texture);
                for other in context::contexts_of(c.group, Some(c.index)) {
                    unbind_texture(other, texture);
                }
            }
        }
        let group = c.group;
        let t = &mut c.objs().textures[texture as usize];
        if !t.used {
            init_named_texture(group, t);
        }
        if t.target != 0 && t.target != target {
            c.set_error(GL_INVALID_OPERATION, "glBindTexture");
            return;
        }
        t.target = target;
        if t.layers == 0 {
            t.layers = if target == GL_TEXTURE_CUBE_MAP { 6 } else { 1 };
        }
    }
    if let Some(bind) = binding_for(c, target) {
        let old = core::mem::replace(bind, texture);
        if old != texture {
            framebuffer::texture_let_go(c, old); /* an orphan this unit alone still held */
        }
    }
}

fn is_pot(v: u32) -> bool {
    v != 0 && (v & (v - 1)) == 0
}

/// ES 2.0's rules for a non-power-of-two texture apply -- a level above 0
/// that is not a power of two is GL_INVALID_VALUE (3.7.1), such a texture is
/// complete only clamped to the edge and without a mipmap filter (3.7.10),
/// and glGenerateMipmap of one is GL_INVALID_OPERATION -- in a build that
/// reports ES 2.0 without claiming GL_OES_texture_npot. None does since
/// 2026-10-07 (`state::NPOT_EXTENSION`); the rules stay for a GPU that would
/// have to leave the extension out. ES 3.0 has no such rules.
pub(crate) const NPOT_RESTRICTED: bool = crate::REPORT_ES2 && !super::state::NPOT_EXTENSION;

/// Does the backend hold the mip chain of a non-power-of-two texture of
/// `layers` stacked faces? Where it places every level from the GL core's
/// own offsets: the GC7000 names each level's address in its descriptor
/// (vivante/texture.rs), the V3D tiles each level into a copy laid out by
/// Mesa's v3d_setup_slices rules, which cover NPOT chains
/// (driver/src/v3d/v3d_tex.c). Those are the two backends that walk a
/// layered texture themselves. The PowerVR's TPU is handed level 0 alone and
/// finds level i+1 by its own power-of-two arithmetic: a 2D NPOT chain is
/// laid out as the chain of its power-of-two extent, as Mesa's pvr driver
/// lays a multi-level image out ([`chain_layout_npot`]). Its six stacked
/// faces of a NPOT cube are not walked by that arithmetic: the emulated cube
/// samples level l as one tall image of (6h) >> l rows, which is not six
/// faces of h >> l rows once h is not a power of two. Such a cube holds its
/// chain packed for the native cube's copy instead ([`packed_npot_cube`]).
/// The Mali names every level's address too (each level in place on level
/// 0's pitch, its faces or layers stacked: [`chain_layout_npot`] with
/// `lvl_align` set, docs/notes/mali-npot-mip.md), so it holds the chain of a
/// NPOT cube map or 2D array as well: a report-es2 build keeps the one
/// level it had for them.
fn npot_mip_chains(layers: u32) -> bool {
    backend::native_layered_textures() || layers <= 1 || (backend::mip_level_align() != 0 && !crate::REPORT_ES2)
}

/// A non-power-of-two 2D array of `w x h` layers on a back end that does
/// not walk layers itself and packs its levels ([`npot_mip_chains`] false
/// for `layers` > 1: the PowerVR). Its chain is laid out packed, level i the
/// `layers` images of max(w >> i, 1) x max(h >> i, 1) stacked: the TPU never
/// walks this storage's chain itself. The array copy (`native_array::copy`)
/// re-lays every level from `level_off` into the layer-major twiddled chain
/// of the power-of-two extent the TPU walks (Mesa 26.2.1
/// pvr_image_plane_setup_mip_levels), and a stacked-array program samples
/// level 0 alone (`gl::draw`, [`packed_npot_array_of`]). Until this held
/// the chain of an uncompressed array (it held a decoded ETC2/EAC one's
/// only), such an array kept one level, its levels >= 1 recorded and
/// dropped, and every LOD read level 0 (dEQP-GLES3 texture.specification
/// *_2d_array 57x44x5 and 57x63x5, AM62P; tests/pvr_npot_array_chain.rs).
fn packed_npot_array(target: GLenum, w: u32, h: u32, layers: u32) -> bool {
    target == GL_TEXTURE_2D_ARRAY
        && layers > 1
        && !(is_pot(w) && is_pot(h))
        && (w > 1 || h > 1)
        && !backend::native_layered_textures()
        && backend::mip_level_align() == 0
}

/// [`packed_npot_array`] of texture `t`, uncompressed (a decoded ETC2/EAC
/// array included: its storage is the decoded texels). The name is the one
/// the decoded array had alone, kept so the callers read as before.
fn stacked_decoded_array(t: &GlTexture) -> bool {
    t.block_bytes == 0 && packed_npot_array(t.target, t.width, t.height, u32::from(t.layers))
}

/// [`stacked_decoded_array`] of texture `t` as it is laid out now (a chain
/// of more than one level): the draw keeps a stacked-array bind of it to
/// level 0.
pub(crate) fn packed_npot_array_of(t: &GlTexture) -> bool {
    t.chain_levels > 1 && stacked_decoded_array(t)
}

/// A non-power-of-two cube map of `w x h` faces on a back end that does not
/// walk layers itself and packs its levels ([`npot_mip_chains`] false for
/// its six stacked faces: the PowerVR). Its chain is laid out packed, level
/// i the six faces of max(w >> i, 1) x max(h >> i, 1) stacked, as for a
/// [`stacked_decoded_array`]: the TPU never walks this storage's chain
/// itself. The native cube's copy (`gl::native_cube::copy`) re-lays every
/// level from `level_off` into the face-major twiddled chain of the
/// power-of-two side the TPU's own cube walks (Mesa 26.2.1
/// pvr_image_plane_setup_mip_levels), and a stacked-cube program samples
/// level 0 alone (`gl::draw`, [`packed_npot_cube_of`]). Until this held the
/// chain, such a cube kept one level, its levels >= 1 recorded and dropped,
/// and every LOD read level 0 (dEQP-GLES3 texture.specification
/// *cube_57x57*, AM62P; tests/pvr_npot_cube.rs).
fn packed_npot_cube(target: GLenum, w: u32, h: u32, layers: u32) -> bool {
    target == GL_TEXTURE_CUBE_MAP
        && layers == 6
        && !(is_pot(w) && is_pot(h))
        && (w > 1 || h > 1)
        && !backend::native_layered_textures()
        && backend::mip_level_align() == 0
}

/// [`packed_npot_cube`] of texture `t`, uncompressed, as it is laid out now
/// (a chain of more than one level).
pub(crate) fn packed_npot_cube_of(t: &GlTexture) -> bool {
    t.block_bytes == 0 && t.chain_levels > 1 && packed_npot_cube(t.target, t.width, t.height, u32::from(t.layers))
}

/// A NPOT texture whose chain is laid out packed though its back end does
/// not walk layers: a [`stacked_decoded_array`] or a [`packed_npot_cube`].
fn packed_stack(t: &GlTexture) -> bool {
    stacked_decoded_array(t)
        || (t.block_bytes == 0 && packed_npot_cube(t.target, t.width, t.height, u32::from(t.layers)))
}

/// Whether a layout asks for the whole chain of a non-power-of-two size
/// (`chain`, [`chain_layout_npot`]), and whether it is a stacked decoded array
/// that gets it though its back end does not walk layers ([`stacked_decoded_array`]).
#[derive(Clone, Copy)]
struct NpotChain {
    chain: bool,
    stacked: bool,
}

impl NpotChain {
    fn from(chain: bool, stacked: bool) -> Self {
        Self { chain, stacked }
    }

    /// The whole chain of a `w x h` texture of `target`, packed where its back
    /// end needs that.
    fn whole(target: GLenum, w: u32, h: u32, layers: u32) -> Self {
        Self::from(true, packed_npot_cube(target, w, h, layers) || packed_npot_array(target, w, h, layers))
    }
}

/// Level-0 storage. A power-of-two texture gets room for its whole chain
/// (levels consecutive, each tightly packed at its own size), so later
/// glTexImage2D(level > 0) / glGenerateMipmap uploads need no reallocation.
/// A non-power-of-two one gets one level, until glGenerateMipmap or a level
/// above 0 asks for its chain ([`grow_npot_chain`]): a NPOT image nobody
/// mipmaps (a UI image, a glyph atlas) costs no more than its level.
fn texture_alloc_storage(t: &mut GlTexture, w: u32, h: u32, layers: u32, texfmt: u8) -> i32 {
    texture_alloc_storage_ex(t, w, h, layers, texfmt, false, false)
}

/// Lay a one-level non-power-of-two 2D texture or cube map out again with
/// room for its whole chain (GL_OES_texture_npot; ES 3.0), keeping level 0's
/// texels and record and the texture's state, where the backend holds such
/// a chain ([`npot_mip_chains`]). False when there is nothing to grow --
/// the texture already has its chain, is a power of two, is an image, a
/// block format, a 3D grid or has no CPU view, or the backend keeps one
/// level -- or the storage could not be had (`oom`). The caller has
/// settled the texture: no kick still writes the texels copied here.
/// `unwritten` as in [`relayout_keeping_levels`].
fn grow_npot_chain(t: &mut GlTexture, unwritten: bool, oom: &mut bool) -> bool {
    *oom = false;
    let (w, h) = (t.width, t.height);
    let stacked = packed_stack(t);
    if !(npot_mip_chains(t.layers as u32) || stacked)
        || !matches!(t.target, GL_TEXTURE_2D | GL_TEXTURE_CUBE_MAP | GL_TEXTURE_2D_ARRAY)
        || t.chain_levels != 1
        || (is_pot(w) && is_pot(h))
        || (w <= 1 && h <= 1)
        || t.mem.cpu.is_null()
        || t.block_bytes != 0
        || t.external
        || t.grid_cols != 0
    {
        return false;
    }
    let (faces_set, max_level, immutable, immutable_levels) =
        (t.faces_set, t.max_level, t.immutable, t.immutable_levels);
    if !relayout_keeping_levels(t, w, h, t.layers as u32, t.texfmt, NpotChain::from(true, stacked), unwritten) {
        *oom = true;
        return false;
    }
    (t.faces_set, t.max_level, t.immutable, t.immutable_levels) = (faces_set, max_level, immutable, immutable_levels);
    t.chain_levels > 1
}

/// Texture `ti` is about to be a colour render target (glFramebufferTexture2D,
/// glFramebufferTextureLayer, an EGLImage of it): it is marked
/// [`GlTexture::render_wide`], so a GL_R8 / GL_RG8 image specified from now
/// on is held in RGBA8, and storage held narrow ([`GLES_TEXFMT_R8`],
/// [`GLES_TEXFMT_RG8`]) moves to RGBA8 now, every texel as (r, 0, 0, 1) or
/// (r, g, 0, 1), in the same layout: [`narrow_rg_class`] stores the classes
/// only where the layout scales with the texel size, so level `l` moves from
/// `level_off[l]` to four (R8) or two (RG8) times it. Every colour path
/// (the attachment, the back end's target, read-back, copies, blits,
/// glGenerateMipmap's GPU chain) then sees the RGBA8 store it always had for
/// these formats. A texture that is only sampled never comes here and keeps
/// its quarter or half (issue #29198).
///
/// No wait: the narrow storage is freed as a re-specification frees storage
/// a pending kick still samples (the OSAL holds it until the kick is done).
/// False when the RGBA8 storage could not be had: the texture keeps its
/// narrow storage (no attachment while it stands) and the caller reports
/// GL_OUT_OF_MEMORY.
pub(crate) fn widen_for_render(c: &mut GlContext, ti: usize) -> bool {
    let Some(t) = c.objs().textures.get_mut(ti) else { return true };
    if !t.used {
        return true;
    }
    t.render_wide = true;
    if !matches!(t.texfmt, GLES_TEXFMT_R8 | GLES_TEXFMT_RG8) || t.mem.impl_.is_null() || t.external {
        return true;
    }
    if owned_layout_of(t).is_some() {
        return widen_owned(t);
    }
    let bpp = gles_texfmt_bytes(t.texfmt) as usize;
    let k = RGBA8_BPP as usize / bpp;
    let texels = t.mem.size / bpp;
    let Some(bytes) = texels.checked_mul(RGBA8_BPP as usize).filter(|&b| b <= u32::MAX as usize) else {
        return false;
    };
    let mut next = OsalGpuMem::ZERO;
    if !alloc_texels(t, t.width, t.height, t.layers as u32, GLES_TEXFMT_RGBA8, t.chain_levels, bytes, &mut next) {
        return false;
    }
    /* no clear: the loop below writes all `texels`, or `next` is freed */
    let ops = osal::ops();
    let (gpu_read, gpu_write) = (ops.and_then(|o| o.gpu_read), ops.and_then(|o| o.gpu_write));
    if !t.mem.cpu.is_null() {
        // SAFETY: the whole CPU mapping of the allocation.
        unsafe { osal::cache_invd(t.mem.cpu, t.mem.size) };
    }
    /* a chunk of texels at a time: read narrow, write four bytes each */
    const CHUNK: usize = 256;
    let mut narrow = [0u8; CHUNK * 2];
    let mut wide = [0u8; CHUNK * 4];
    let mut ok = true;
    let mut at = 0usize;
    while at < texels && ok {
        let n = (texels - at).min(CHUNK);
        let (src_off, len) = (at * bpp, n * bpp);
        if !t.mem.cpu.is_null() {
            // SAFETY: the n texels from `at` lie inside the old allocation.
            unsafe { core::ptr::copy_nonoverlapping((t.mem.cpu as *const u8).add(src_off), narrow.as_mut_ptr(), len) };
        } else if let Some(read) = gpu_read {
            // SAFETY: `narrow` holds `len` bytes; the OSAL bounds the read.
            ok = unsafe { read(&mut t.mem, src_off, narrow.as_mut_ptr() as *mut c_void, len) } == 0;
        } else {
            ok = false;
        }
        for (i, px) in wide[..n * 4].as_chunks_mut::<4>().0.iter_mut().enumerate() {
            *px = if bpp == 1 { [narrow[i], 0, 0, 0xff] } else { [narrow[i * 2], narrow[i * 2 + 1], 0, 0xff] };
        }
        let dst_off = at * RGBA8_BPP as usize;
        if !next.cpu.is_null() {
            // SAFETY: the n wide texels from `at` lie inside the new allocation.
            unsafe { core::ptr::copy_nonoverlapping(wide.as_ptr(), (next.cpu as *mut u8).add(dst_off), n * 4) };
        } else if let Some(write) = gpu_write {
            // SAFETY: `wide` holds n * 4 bytes; the OSAL bounds the write.
            ok &= unsafe { write(&mut next, dst_off, wide.as_ptr() as *const c_void, n * 4) } == 0;
        } else {
            ok = false;
        }
        at += n;
    }
    if !ok {
        /* the texels could not be moved: the narrow storage stays */
        osal::gpu_free(&mut next);
        return false;
    }
    if !next.cpu.is_null() {
        // SAFETY: the whole CPU mapping of the new allocation.
        unsafe { osal::cache_flush(next.cpu, next.size) };
    }
    context::release_storage(&mut t.mem, &mut t.external);
    t.last_use = 0; /* the CPU made the copy: no kick uses the new storage */
    t.mem = next;
    t.texfmt = GLES_TEXFMT_RGBA8;
    t.bpp = RGBA8_BPP as u8;
    for off in t.level_off.iter_mut() {
        *off *= k as u32;
    }
    t.cpu_wrote = true;
    stamp_texels(t);
    true
}

/// [`widen_for_render`] of a texture whose layout the back end owns
/// (docs/notes/gc-tiled-storage.md section 6 row 9): the bytes of an owned
/// level are tiles, not rows at `level_off`, so every defined level is read
/// out linear ([`owned_level_out`]), widened to (r, 0, 0, 1) / (r, g, 0, 1),
/// and written back through [`owned_level_in`] into storage laid out for
/// RGBA8 by the back end ([`texture_alloc_laid_out_ex`] sets the format
/// before the layout is asked). False, the texture untouched, when the
/// texels could not be had or the new storage could not be made.
fn widen_owned(t: &mut GlTexture) -> bool {
    let bpp = gles_texfmt_bytes(t.texfmt) as usize;
    let (w, h, layers) = (t.width, t.height, t.layers.max(1) as u32);
    let layers_at = |t: &GlTexture, l: u32| if t.target == GL_TEXTURE_3D { depth_at(t, l) } else { layers };
    if t.mem.cpu.is_null() {
        return false;
    }
    let mut kept = [(0u32, 0usize); CAP_MIP_LEVELS]; /* (level, rows) */
    let (mut n, mut total) = (0usize, 0usize);
    for l in 0..(t.chain_levels as u32).min(CAP_MIP_LEVELS as u32) {
        let bit = 1u16 << l;
        if t.level_defined & bit == 0 || t.level_bad & bit != 0 {
            continue;
        }
        let rows = level_size(t, l).1 as usize * layers_at(t, l) as usize;
        kept[n] = (l, rows);
        total += level_size(t, l).0 as usize * rows;
        n += 1;
    }
    /* the new layout and storage before the texture changes at all */
    /* the chain the texture has: a non-power-of-two one was grown to it */
    let stacked = packed_npot_cube(t.target, w, h, layers) || packed_npot_array(t.target, w, h, layers);
    let Some(layout) =
        storage_layout(t.target, t.format, w, h, layers, GLES_TEXFMT_RGBA8, false, NpotChain::from(true, stacked))
    else {
        return false;
    };
    if layout.1 != t.chain_levels.max(1) {
        return false;
    }
    let mut next = OsalGpuMem::ZERO;
    if !alloc_texels(t, w, h, layers, GLES_TEXFMT_RGBA8, layout.1, layout.2 as usize, &mut next) {
        return false;
    }
    // SAFETY: the host heap; freed below on every path.
    let narrow = if total > 0 { (unsafe { util::malloc(total * bpp) }) as *mut u8 } else { core::ptr::null_mut() };
    let wide = if total > 0 { (unsafe { util::malloc(total * 4) }) as *mut u8 } else { core::ptr::null_mut() };
    /* (storage without a CPU view would take none of the texels) */
    if total > 0 && (narrow.is_null() || wide.is_null() || next.cpu.is_null()) {
        // SAFETY: from util::malloc (or null).
        unsafe {
            util::free(narrow as *mut c_void);
            util::free(wide as *mut c_void);
        }
        osal::gpu_free(&mut next);
        return false;
    }
    let mut at = 0usize;
    for &(l, rows) in &kept[..n] {
        let row = level_size(t, l).0 as usize;
        // SAFETY: `narrow` holds `total * bpp` bytes, this level's rows from `at * bpp`.
        if !unsafe { owned_level_out(t, l, rows, row * bpp, narrow.add(at * bpp)) } {
            // SAFETY: from util::malloc.
            unsafe {
                util::free(narrow as *mut c_void);
                util::free(wide as *mut c_void);
            }
            osal::gpu_free(&mut next);
            return false;
        }
        for i in 0..rows * row {
            // SAFETY: texel `at + i` lies inside both buffers.
            unsafe {
                let src = narrow.add((at + i) * bpp);
                let px = [*src, if bpp == 2 { *src.add(1) } else { 0 }, 0, 0xff];
                core::ptr::copy_nonoverlapping(px.as_ptr(), wide.add((at + i) * 4), 4);
            }
        }
        at += rows * row;
    }
    let old_faces = t.level_faces;
    let (defined, levels, written) = (t.level_defined, t.levels, t.levels_written);
    /* the narrow storage goes as a re-specification frees it (a pending kick
     * keeps it until it is done); a failed clear of `next` leaves it and the
     * texture as they are, and after that only a level's write can fail,
     * which leaves the level undefined */
    let mut ok = texture_alloc_laid_out_ex(t, w, h, layers, GLES_TEXFMT_RGBA8, layout, NewStorage::Given(next)) == 0;
    if ok || t.mem.impl_.is_null() {
        t.level_defined = 0;
    }
    if ok {
        at = 0;
        let mut lost = 0u16;
        for &(l, rows) in &kept[..n] {
            let row = level_size(t, l).0 as usize;
            // SAFETY: `wide` holds this level's rows of `row` texels from `at`.
            if !unsafe { owned_level_in(t, l, rows, row * 4, wide.add(at * 4)) } {
                lost |= 1u16 << l;
            }
            at += rows * row;
            t.level_faces[l as usize] = old_faces[l as usize];
        }
        t.level_defined = defined & !lost;
        ok = lost == 0;
        t.levels = levels.max(1);
        t.levels_written = written;
        t.cpu_wrote = true;
        stamp_texels(t);
        if !t.mem.cpu.is_null() {
            // SAFETY: the whole allocation.
            unsafe { osal::cache_flush(t.mem.cpu, t.mem.size) };
        }
    }
    // SAFETY: from util::malloc (or null).
    unsafe {
        util::free(narrow as *mut c_void);
        util::free(wide as *mut c_void);
    }
    ok
}

/// Level `l` of owned texture `t` ([`owned_layout_of`]) untiled into `dst`:
/// its layers one after another, `rows` rows of `row` bytes in all (a
/// layer's rows, then the next layer's), through [`hooks::read_texels`].
/// False when a layer could not be read: `dst` does not hold the level.
///
/// # Safety
/// `dst` holds `rows * row` bytes; `row` is the level's width in texels of
/// `t`'s format and `rows` a whole number of its layers' rows.
#[must_use]
unsafe fn owned_level_out(t: &GlTexture, l: u32, rows: usize, row: usize, dst: *mut u8) -> bool {
    let b = owned_bind(t);
    let (lw, lh) = level_size(t, l);
    for k in 0..rows / lh.max(1) as usize {
        let r = TexelRect { level: l as u8, layer: k as u32, x: 0, y: 0, w: lw, h: lh, ..Default::default() };
        // SAFETY: the caller's contract: layer k's rows lie inside `dst`.
        if !unsafe { hooks::read_texels(&b, &r, dst.add(k * lh as usize * row), row as u32) } {
            return false;
        }
    }
    true
}

/// [`owned_level_out`]'s rows tiled back into level `l` of owned texture
/// `t`, through [`hooks::write_texels`]. False when a layer could not be
/// written.
///
/// # Safety
/// As [`owned_level_out`], with `src` for `dst`.
#[must_use]
unsafe fn owned_level_in(t: &GlTexture, l: u32, rows: usize, row: usize, src: *const u8) -> bool {
    let b = owned_bind(t);
    let (lw, lh) = level_size(t, l);
    for k in 0..rows / lh.max(1) as usize {
        let r = TexelRect { level: l as u8, layer: k as u32, x: 0, y: 0, w: lw, h: lh, ..Default::default() };
        // SAFETY: the caller's contract: layer k's rows lie inside `src`.
        if !unsafe { hooks::write_texels(&b, &r, src.add(k * lh as usize * row), row as u32) } {
            return false;
        }
    }
    true
}

/// [`storage_layout`]'s answer: level offsets, levels, bytes, chain pitch.
type Layout = ([u32; CAP_MIP_LEVELS], u8, u32, u32);

/// What [`relayout_keeping_levels`] does with these arguments: the new
/// layout, and the levels it keeps (bit `l` is level `l`). `None` when the
/// texture is too large. Nothing changes: a caller asks first, to wait for
/// the GPU before a relayout that reads levels on the CPU.
fn relayout_choice(
    t: &GlTexture,
    w: u32,
    h: u32,
    layers: u32,
    texfmt: u8,
    npot_chain: NpotChain,
) -> Option<(Layout, u16)> {
    let keep = !t.mem.cpu.is_null() && t.texfmt == texfmt && t.layers as u32 == layers && t.block_bytes == 0;
    /* a level the old chain holds at its size in the new chain: GL keeps it */
    let fits = |l: u32| {
        let bit = 1u16 << l;
        t.level_defined & bit != 0 && t.level_bad & bit == 0 && level_size(t, l) == ((w >> l).max(1), (h >> l).max(1))
    };
    /* A kept level above 0 under a non-power-of-two level 0, whose own
     * layout is one level until a level above it comes (grow_npot_chain):
     * the chain is laid out whole, so the level has its place. A cube with
     * a 2x2 level 1 (a 4x4 chain) and then a 5x5 level 0 kept level 1 in a
     * one-level layout: the linear chain wrote it at level_off[1] and told
     * the back end two levels, an owned layout had no level 1 to tile it
     * into, and the next level's grow dropped it on both (issue #24,
     * tests/gc_tiled_storage_relayout_outchain.rs). */
    let gl_levels = u32::from(context::gl_mip_levels(w, h)).min(t.chain_levels as u32).min(CAP_MIP_LEVELS as u32);
    let npot_chain =
        if keep && (1..gl_levels).any(fits) { NpotChain::whole(t.target, w, h, layers) } else { npot_chain };
    let layout = storage_layout(t.target, t.format, w, h, layers, texfmt, false, npot_chain)?;
    /* only the levels the new layout holds (a back end without
     * non-power-of-two chains lays one out): one past it has no place */
    let held = (t.chain_levels as u32).min(layout.1 as u32).min(CAP_MIP_LEVELS as u32);
    let keeps = (0..held).filter(|&l| keep && fits(l)).fold(0u16, |m, l| m | 1 << l);
    Some((layout, keeps))
}

/// Lay a chain out again for a level 0 of `w x h` while level 0 itself has
/// not been specified yet, keeping the levels already uploaded that have the
/// same size in the new chain (their texels copied across, their record
/// kept). A level uploaded before level 0 lays out the chain its size implies
/// (level 0 = it doubled `level` times), and a side of 1 there could be any
/// level-0 size: dEQP random_teximage2d.2d_5 uploads level 5 of 32x4 as 1x1
/// first (read as 32x32), then level 2 as 8x1, which shows the chain is
/// 32x4. Laying that out afresh lost level 5 (AM62P 2d_5 and 2d_7 until
/// 2026-09-25). Only for storage with a CPU view; without one the levels go.
///
/// The texels go from the old storage into the new one a few rows at a time
/// ([`move_levels`]), so the peak holds both storages and a small heap
/// buffer, never a level on the heap. `unwritten` ([`texels_unwritten`],
/// asked before the texture was settled): the kept levels hold the zeros new
/// storage holds, so only their record is kept and nothing is copied.
///
/// False when the new storage could not be had (too large, out of GPU
/// memory), the heap refused the small buffer, or a kept level could not be
/// moved: the texture is left as it was, its levels and their record with
/// it. The same when the new storage could not be cleared. `npot_chain` as
/// in [`texture_alloc_storage_ex`] ([`grow_npot_chain`] lays a level 0 that
/// is specified out again this way).
fn relayout_keeping_levels(
    t: &mut GlTexture,
    w: u32,
    h: u32,
    layers: u32,
    texfmt: u8,
    npot_chain: NpotChain,
    unwritten: bool,
) -> bool {
    /* the new storage before the texture changes at all: with the old one
     * released first, a refused glGenerateMipmap left the texture without
     * level 0 and every later frame reported
     * GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT (refract at a 64 MiB carve-out) */
    let Some((layout, keeps)) = relayout_choice(t, w, h, layers, texfmt, npot_chain) else {
        return false;
    };
    let old_faces = t.level_faces;
    if keeps != 0 && !unwritten {
        let new_storage =
            |t: &mut GlTexture| texture_alloc_laid_out_ex(t, w, h, layers, texfmt, layout, NewStorage::Alloc) == 0;
        if !move_levels(t, keeps, new_storage) {
            return false;
        }
    } else {
        let (_, levels, bytes, _) = layout;
        let mut storage = NewStorage::Alloc;
        if bytes > 0 && storage_made_anew(t, bytes as usize, texfmt) {
            let mut next = OsalGpuMem::ZERO;
            if !alloc_texels(t, w, h, layers, texfmt, levels, bytes as usize, &mut next) {
                return false;
            }
            storage = NewStorage::Given(next);
        }
        /* only the clear can fail here (the texture is left as it was), or
         * a heap that ignored the alignment (no storage, so no level) */
        if texture_alloc_laid_out_ex(t, w, h, layers, texfmt, layout, storage) != 0 {
            if t.mem.impl_.is_null() {
                t.level_defined = 0;
            }
            return false;
        }
    }
    t.level_defined = keeps;
    for l in (0..CAP_MIP_LEVELS).filter(|l| keeps >> l & 1 != 0) {
        t.level_faces[l] = old_faces[l];
        t.levels = t.levels.max(l as u8 + 1);
    }
    t.levels_written = t.levels;
    true
}

/// Rows [`move_levels`] moves at a time: one row of 4x4 tiles, the least an
/// owned layout is read by without reading a tile twice.
const BOUNCE_ROWS: u32 = 4;

/// Give `t` new storage and the layout that goes with it (`new_storage`,
/// false when it could not) and copy the texels of its levels `keeps` (bit
/// `l` is level `l`, the same size in both layouts) into it, through a heap
/// buffer of [`BOUNCE_ROWS`] rows of the widest. The texels' bytes stay as
/// they were, in the pixel engine's order if the texture was, but an XRGB8888
/// image's (`bgra`) become opaque R,G,B,A: the new storage is an ordinary
/// RGBA8 texture's, whose later uploads keep their alpha. The caller keeps
/// the levels' record. `t` holds no storage while `new_storage` runs, so
/// that always allocates and the old storage is there to copy from.
///
/// False when the buffer or the storage was refused or a level could not be
/// read or written: the new storage is released and `t` is as it was, all of it.
fn move_levels(t: &mut GlTexture, keeps: u16, new_storage: impl FnOnce(&mut GlTexture) -> bool) -> bool {
    let kept = || (0..CAP_MIP_LEVELS as u32).filter(|l| keeps >> l & 1 != 0);
    let bounce_bytes = |l: u32| {
        let (lw, lh) = level_size(t, l);
        lw as usize * lh.min(BOUNCE_ROWS) as usize * gles_texfmt_bytes(t.texfmt) as usize
    };
    let bytes = kept().map(bounce_bytes).max().unwrap_or(0);
    let mut buf = core::ptr::null_mut();
    if bytes > 0 {
        // SAFETY: the host heap; freed below.
        buf = unsafe { util::malloc(bytes) } as *mut u8;
        if buf.is_null() {
            return false; /* nothing has changed yet */
        }
    }
    // SAFETY: a GlTexture is plain data without a destructor. The storage has
    // one owner at any time: `old` from here, and `t` has none until
    // `new_storage` gives it its own or `old` is put back.
    let mut old = unsafe { core::ptr::read(t) };
    t.mem = OsalGpuMem::ZERO;
    t.external = false;
    /* linear storage is copied through the CPU view, which is stale where the
     * GPU rendered a level, waited for or not. Owned storage is read through
     * the back end's hook, which invalidates what it reads. */
    if keeps != 0 && !old.mem.cpu.is_null() && owned_layout_of(&old).is_none() {
        // SAFETY: the whole CPU mapping of the old allocation; the caller has
        // waited for the kicks that write it.
        unsafe { osal::cache_invd(old.mem.cpu, old.mem.size) };
    }
    let ok = new_storage(t)
        /* SAFETY: `buf` holds BOUNCE_ROWS rows of every kept level, which has
         * the same size in both textures. */
        && kept().all(|l| unsafe { move_level(&old, t, l, buf) });
    if !buf.is_null() {
        // SAFETY: from util::malloc above.
        unsafe { util::free(buf as *mut c_void) };
    }
    if !ok {
        context::release_storage(&mut t.mem, &mut t.external);
        *t = old;
        return false;
    }
    if keeps != 0 {
        t.pe_order = old.pe_order && !old.bgra;
        t.cpu_wrote = true;
        if old.bgra {
            // SAFETY: the whole CPU mapping of the new allocation, RGBA8
            // texels (4 bytes each, the padding included); no kick uses it yet.
            opaque_rgba(unsafe { core::slice::from_raw_parts_mut(t.mem.cpu as *mut u8, t.mem.size & !3) });
        }
        // SAFETY: the whole CPU mapping of the new allocation.
        unsafe { osal::cache_flush(t.mem.cpu, t.mem.size) };
    }
    context::release_storage(&mut old.mem, &mut old.external);
    true
}

/// Copy level `l` of `old` into level `l` of `new`, [`BOUNCE_ROWS`] rows at a
/// time through `buf`: an owned layout's texels through the back end's hooks
/// (docs/notes/gc-tiled-storage.md row 15), a linear one's row by row. False
/// when a side has no CPU view or the back end could not move its texels.
///
/// # Safety
/// The level has the same size, layers and format in both, each with live
/// storage of its layout that no kick uses; `buf` holds [`BOUNCE_ROWS`] of
/// the level's rows, or all of them when it has fewer.
unsafe fn move_level(old: &GlTexture, new: &GlTexture, l: u32, buf: *mut u8) -> bool {
    if old.mem.cpu.is_null() || new.mem.cpu.is_null() {
        return false;
    }
    let (w, h) = level_size(old, l);
    let layers = if old.target == GL_TEXTURE_3D { depth_at(old, l) } else { u32::from(old.layers.max(1)) };
    let row = w as usize * gles_texfmt_bytes(old.texfmt) as usize;
    let (from, to) = (owned_layout_of(old).map(|_| owned_bind(old)), owned_layout_of(new).map(|_| owned_bind(new)));
    for layer in 0..layers {
        for y in (0..h).step_by(BOUNCE_ROWS as usize) {
            let rows = (h - y).min(BOUNCE_ROWS);
            let r = TexelRect { level: l as u8, layer, x: 0, y, w, h: rows, ..Default::default() };
            if let Some(b) = &from {
                // SAFETY: `buf` holds the rectangle's rows.
                if !unsafe { hooks::read_texels(b, &r, buf, row as u32) } {
                    return false;
                }
            } else {
                for i in 0..rows {
                    // SAFETY: the row lies inside the old storage (its layout
                    // said so) and row `i` inside `buf`.
                    unsafe {
                        let src = (old.mem.cpu as *const u8).add(texel_offset_3d(old, l, 0, y + i, layer));
                        core::ptr::copy_nonoverlapping(src, buf.add(i as usize * row), row);
                    }
                }
            }
            if let Some(b) = &to {
                // SAFETY: `buf` holds the rectangle's rows, just read.
                if !unsafe { hooks::write_texels(b, &r, buf, row as u32) } {
                    return false;
                }
            } else {
                for i in 0..rows {
                    // SAFETY: as above, inside the new storage.
                    unsafe {
                        let dst = (new.mem.cpu as *mut u8).add(texel_offset_3d(new, l, 0, y + i, layer));
                        core::ptr::copy_nonoverlapping(buf.add(i as usize * row), dst, row);
                    }
                }
            }
        }
    }
    true
}

/// Cube map `ti`, whose storage an EGLImage of one of its faces shares, gets
/// storage of its own in the same layout, with every level's texels and
/// record: one of its faces is about to be specified again at the size and
/// format it has, which takes the cube off the image (EGL_KHR_image_base:
/// the siblings keep the old texels) and leaves the cube's other faces and
/// levels as they are. The old storage goes back to the image's count of
/// users. The caller has checked that the storage has a CPU view.
///
/// False when the GPU work on the storage was lost, or the new storage or
/// the copy buffer could not be had: the cube still shares the image's.
fn cube_leaves_image(c: &mut GlContext, ti: usize) -> bool {
    /* the siblings' renders too: it waits for every kick */
    if !settle_texture(c, ti) {
        return false;
    }
    let t = &mut c.objs().textures[ti];
    laid_out_now(t).is_some_and(|layout| leave_image(t, layout))
}

/// glGenerateMipmap is about to make levels of texture `ti`, whose storage is
/// an EGLImage's: the texture gets storage of its own with room for its whole
/// chain, every level's texels and record copied. GL_OES_EGL_image, issue 1:
/// the implementation should "allocate space for" the arrays the call
/// specifies and "copy the existing data". The image is one level, and its
/// siblings must not see the new ones.
///
/// From here on the texture no longer follows the image: a write to either
/// side is not seen on the other. The old storage goes back to the image's
/// count of users. The caller has checked that the storage has a CPU view and
/// a format the filter takes.
///
/// True with nothing changed where the back end holds no chain of such a
/// texture: there is no level to make. False as [`cube_leaves_image`], with
/// the texture still on the image.
fn chain_leaves_image(c: &mut GlContext, ti: usize) -> bool {
    let t = &c.objs_ref().textures[ti];
    let (w, h, layers) = (t.width, t.height, u32::from(t.layers));
    /* an image's source may have its chain laid out; a sibling has one level */
    let layout = if t.chain_levels > 1 {
        laid_out_now(t)
    } else {
        storage_layout(t.target, t.format, w, h, layers, t.texfmt, false, NpotChain::whole(t.target, w, h, layers))
    };
    let Some(layout) = layout else { return false };
    if layout.1 < 2 {
        return true;
    }
    /* a pending clear goes out first, and every kick is waited for */
    settle_for_read(c, ti) && leave_image(&mut c.objs().textures[ti], layout)
}

/// The layout texture `t`'s storage has; `None` for one past 4 GiB.
fn laid_out_now(t: &GlTexture) -> Option<Layout> {
    Some((t.level_off, t.chain_levels, u32::try_from(t.mem.size).ok()?, t.chain_pitch))
}

/// Move texture `t` from an EGLImage's storage into its own, laid out as
/// `layout` (its level 0 is the size it has), with every level's texels and
/// record. The caller has settled the texture. False, `t` as it was, when the
/// storage or the copy buffer could not be had.
fn leave_image(t: &mut GlTexture, layout: Layout) -> bool {
    let (w, h, layers, texfmt) = (t.width, t.height, u32::from(t.layers), t.texfmt);
    /* a level of another format (`level_bad`) has its texels in the chain
     * too; one past the chain has only its record */
    let held = u32::from(t.chain_levels.min(layout.1)).min(CAP_MIP_LEVELS as u32);
    let keeps = (0..held).filter(|&l| t.level_defined >> l & 1 != 0).fold(0u16, |m, l| m | 1 << l);
    let (faces_set, level_faces, max_level) = (t.faces_set, t.level_faces, t.max_level);
    let (defined, bad, levels, written) = (t.level_defined, t.level_bad, t.levels, t.levels_written);
    let immutable = t.immutable;
    let new_storage =
        |t: &mut GlTexture| texture_alloc_laid_out_ex(t, w, h, layers, texfmt, layout, NewStorage::Alloc) == 0;
    if !move_levels(t, keeps, new_storage) {
        return false;
    }
    (t.faces_set, t.level_faces, t.max_level) = (faces_set, level_faces, max_level);
    (t.level_defined, t.level_bad, t.levels, t.levels_written) = (defined, bad, levels, written);
    t.immutable = immutable;
    true
}

/// The grid a 3D texture's slices are tiled in (`GlTexture::grid_cols`).
fn grid_cols_for(depth: u32) -> u32 {
    let mut c = 1u32;

    while (c as u64) * (c as u64) < depth as u64 {
        c += 1;
    }
    c
}

/// The levels of a 3D texture's chain: log2 of its largest side, plus one
/// (ES 3.0 3.8.14, where the depth halves with the sides), at most
/// [`MAX_3D_LEVELS`].
pub(crate) fn chain_levels_3d(w: u32, h: u32, depth: u32) -> u32 {
    u32::from(context::gl_mip_levels(w.max(depth), h)).min(MAX_3D_LEVELS as u32)
}

/// The slices level `level` of 3D texture `t` has: its depth halved
/// `level` times, at least one.
pub(crate) fn depth_at(t: &GlTexture, level: u32) -> u32 {
    pot_level_side(u32::from(t.layers), level)
}

/// Storage of a 3D texture: w x h slices, `depth` of them, with room for
/// every level of its chain ([`chain_levels_3d`]), whether its sides are
/// powers of two or not -- tiled, or simply stacked on a backend whose
/// texture unit walks the stack itself.
///
/// Stacked: a 2D array's layout, `depth` slots of a level's size at every
/// level, level l's (depth >> l) slices in its first slots. That is the
/// layout the GC7000 walks (vivante/texture.rs places level l at the end of
/// level l-1's `layers` slices, all of one SLICE stride), and the one
/// gl/framebuffer.rs renders a layer of a level into. A chain whose depth
/// outlasts its sides (4x4x16) goes on past 1x1 with 1x1 levels of the same
/// rule. The V3D refuses to sample 3D textures (v3d/texture.rs `refusal`),
/// so it has no layout of its own yet.
///
/// The grid is the PowerVR's arrangement, where the shader addresses the
/// slices and the TPU caps a texture at 16384 texels in each direction. The
/// GC7000's texture unit is told one slice's size and the SLICE stride between
/// them instead, and it would look for slice k at k * SLICE -- which a grid is
/// not. Stacked is what a 2D array already does here, and its layer stride is
/// that same pitch * height, so the two agree by construction.
///
/// The grid is level 0 alone as far as the backend knows (`chain_levels`
/// and `levels` stay 1: the draw hands the TPU that one image, and a TPU
/// told of more levels would walk them by its own power-of-two arithmetic
/// over the grid, which is not where they are). A back end whose levels lie on
/// level 0's pitch (`mip_level_align`: the Mali) has a grid of one column,
/// a stack: its texture unit steps from one slice to the next by a stride,
/// and a slice it renders into has to start on that alignment, which a slice
/// part of the way into a row does not. Levels 1 and up are held
/// after it, each a grid of its own slices with the same column count, at
/// `level_off[l]` (non-zero: [`grid_level_held`]), rows at
/// [`level_row_pitch`] of the grid's width. The GL core keeps their texels
/// (uploads, copies, glGenerateMipmap); the PowerVR samples level 0 until
/// its shader back end learns 3D mip levels.
fn texture_alloc_storage_3d(t: &mut GlTexture, w: u32, h: u32, depth: u32, texfmt: u8) -> i32 {
    let bpp = gles_texfmt_bytes(texfmt);
    let lvl_align = backend::mip_level_align();
    /* an image with a zero side has no texels and no chain */
    let levels3 =
        if w == 0 || h == 0 || depth == 0 { 0 } else { chain_levels_3d(w, h, depth).clamp(1, CAP_MIP_LEVELS as u32) };
    let align =
        |b: u32| if lvl_align != 0 { b.checked_add(lvl_align - 1).map(|v| v & !(lvl_align - 1)) } else { Some(b) };

    if backend::native_layered_textures() {
        /* the whole 2D chain of `depth` slots a level, then 1x1 levels while
         * the depth still halves */
        let Some((mut off, mut levels, mut bytes, chain_pitch)) =
            chain_layout_npot(w, h, depth, bpp, false, lvl_align, false, true)
        else {
            return -1;
        };
        /* GlTexture::level_pitch of a 1-wide level of a chain */
        let pitch1 = if chain_pitch != 0 { chain_pitch } else { one_wide_level_pitch(w, 1, true) };
        while u32::from(levels) < levels3 {
            let Some(at) = align(bytes) else { return -1 };
            let Some(end) = pitch1.checked_mul(depth).and_then(|n| n.checked_mul(bpp)).and_then(|n| at.checked_add(n))
            else {
                return -1;
            };
            off[levels as usize] = at;
            bytes = end;
            levels += 1;
        }
        let Some(layout) = owned_or(t.target, t.format, w, h, depth, texfmt, (off, levels, bytes, chain_pitch)) else {
            return -1;
        };
        let r = texture_alloc_laid_out(t, w, h, depth, texfmt, layout);
        if r == 0 {
            t.grid_cols = 0;
        }
        return r;
    }
    if depth > 1024 {
        return -1; /* beyond the TPU's texture size */
    }
    let stacked = lvl_align != 0;
    let cols = if stacked { 1 } else { grid_cols_for(depth) };
    let rows = depth.div_ceil(cols);

    if !stacked && (w as u64 * cols as u64 > 16384 || h as u64 * rows as u64 > 16384) {
        return -1; /* beyond the TPU's texture size */
    }
    /* level 0: one level of cols*w x rows*h, a single "layer" the size of
     * the grid; then each further level's grid */
    let (gw, gh) = (w.wrapping_mul(cols), h.wrapping_mul(rows));
    let Some((mut off, levels, mut bytes, chain_pitch)) =
        chain_layout_npot(gw, gh, 1, bpp, true, lvl_align, true, false)
    else {
        return -1;
    };
    for l in 1..levels3 {
        let (lw, lh) = (pot_level_side(w, l), pot_level_side(h, l));
        let lrows = pot_level_side(depth, l).div_ceil(cols);
        /* level_row_pitch of a one-level texture: its own pair-padded width */
        let pitch = if chain_pitch != 0 { chain_pitch } else { tex_pitch(lw * cols) };
        let Some(at) = align(bytes) else { return -1 };
        let Some(end) = pitch.checked_mul(lh * lrows).and_then(|n| n.checked_mul(bpp)).and_then(|n| at.checked_add(n))
        else {
            return -1;
        };
        off[l as usize] = at;
        bytes = end;
    }
    if texture_alloc_laid_out(t, gw, gh, 1, texfmt, (off, levels, bytes, chain_pitch)) != 0 {
        return -1;
    }
    t.width = w;
    t.height = h;
    t.layers = depth as u16;
    t.grid_cols = cols as u8;
    0
}

/// The levels [`relayout_3d_keeping_levels`] keeps (bit `l` is level `l`):
/// those whose size is the same in the chain of a level 0 of `w x h x d`.
fn relayout_3d_keeps(t: &GlTexture, w: u32, h: u32, d: u32, texfmt: u8) -> u16 {
    if t.mem.cpu.is_null() || t.texfmt != texfmt || t.block_bytes != 0 || t.external {
        return 0;
    }
    let fits = |&l: &u32| {
        let bit = 1u16 << l;
        t.level_defined & bit != 0
            && t.level_bad & bit == 0
            && level_held(t, l)
            && level_size(t, l) == (pot_level_side(w, l), pot_level_side(h, l))
            && depth_at(t, l) == pot_level_side(d, l)
    };
    (0..chain_levels_3d(w, h, d).min(CAP_MIP_LEVELS as u32)).filter(fits).fold(0, |m, l| m | 1 << l)
}

/// [`relayout_keeping_levels`] for a 3D texture whose level 0 has not been
/// specified yet: lay its chain out again for a level 0 of `w x h x d`,
/// keeping the levels already uploaded that have the same size in the new
/// chain (their texels copied across, slice by slice, and their record).
/// A level uploaded before level 0 implies a chain whose 1-long sides could
/// be any size: the 1x1x1 level 3 of an 8x8x4 chain reads as 8x8x8 until
/// level 2 (2x2x1) says otherwise. `unwritten` as there. False when the new
/// storage or the small heap buffer could not be had: the texture is then
/// left as it was, whether or not a level was to be kept.
fn relayout_3d_keeping_levels(t: &mut GlTexture, w: u32, h: u32, d: u32, texfmt: u8, unwritten: bool) -> bool {
    /* an image with a zero side has no storage to keep a level in */
    let keeps = if w == 0 || h == 0 || d == 0 { 0 } else { relayout_3d_keeps(t, w, h, d, texfmt) };
    let moved = if unwritten { 0 } else { keeps };
    if !move_levels(t, moved, |t| texture_alloc_storage_3d(t, w, h, d, texfmt) == 0) {
        return false;
    }
    t.level_defined = keeps;
    if t.grid_cols == 0 {
        for l in (0..CAP_MIP_LEVELS).filter(|l| keeps >> l & 1 != 0) {
            t.levels = t.levels.max(l as u8 + 1);
            t.levels_written = t.levels_written.max(l as u8 + 1);
        }
    }
    true
}

/// Does the store hold the texels of level `level` of `t`: a level of its
/// chain, or of a 3D grid ([`texture_alloc_storage_3d`]), whose levels above
/// 0 the backend is not told of?
pub(crate) fn level_held(t: &GlTexture, level: u32) -> bool {
    if t.grid_cols != 0 {
        level == 0 || grid_level_held(t, level)
    } else {
        level < u32::from(t.chain_levels)
    }
}

/// A level above 0 of a 3D grid that has storage: its offset is past level
/// 0's grid, so never 0 ([`texture_alloc_storage_3d`]).
fn grid_level_held(t: &GlTexture, level: u32) -> bool {
    t.grid_cols != 0 && level >= 1 && (level as usize) < CAP_MIP_LEVELS && t.level_off[level as usize] != 0
}

/// Where slice `z` of level `level` of a 3D texture (or layer `z` of an
/// array) starts in that level's rows: (the width of the rows
/// [`texture_write_rect`] is told, column, row). A grid tiles the slices in
/// `grid_cols` columns; a stack puts them one under the other.
fn slice_origin(t: &GlTexture, level: u32, z: u32) -> (u32, u32, u32) {
    let (lw, lh) = level_size(t, level);
    if t.grid_cols != 0 {
        let cols = u32::from(t.grid_cols);
        (lw.wrapping_mul(cols), (z % cols).wrapping_mul(lw), (z / cols).wrapping_mul(lh))
    } else {
        (lw, 0, z.wrapping_mul(lh))
    }
}

/// Where slice `z` of level `level` of 3D texture `t` is a render target: its
/// byte offset in the storage and the row pitch in texels, the grid's (a slice
/// is a sub-rectangle of the grid, [`slice_origin`]). None when `t` is not
/// tiled in a grid, or has no such slice.
pub(super) fn grid_slice_target(t: &GlTexture, level: u32, z: u32) -> Option<(u32, u32)> {
    if t.grid_cols <= 1 || z >= depth_at(t, level) {
        return None;
    }
    let (rw, _, _) = slice_origin(t, level, z);
    let pitch = level_row_pitch(t, level, rw);
    let off = texel_offset_3d(t, level, 0, 0, z);
    u32::try_from(off).ok().map(|o| (o, pitch))
}

/// The row pitch, in texels, of a level of grid-tiled 3D texture `t` that is
/// `lw` wide: what [`grid_slice_target`] returns for it, whichever slice.
pub(super) fn grid_level_pitch(t: &GlTexture, lw: u32) -> u32 {
    let mut level = 0;
    while level + 1 < CAP_MIP_LEVELS as u32 && level_size(t, level).0 > lw {
        level += 1;
    }
    level_row_pitch(t, level, lw.wrapping_mul(u32::from(t.grid_cols)))
}

/// Byte offset of texel (x, y) of slice `z` of level `level` of an
/// uncompressed 3D texture `t` in its storage.
pub(crate) fn texel_offset_3d(t: &GlTexture, level: u32, x: u32, y: u32, z: u32) -> usize {
    let (rw, x0, y0) = slice_origin(t, level, z);
    let pitch = level_row_pitch(t, level, rw) as usize;
    t.level_off[level as usize] as usize + (((y0 + y) as usize) * pitch + (x0 + x) as usize) * t.bpp.max(1) as usize
}

/// [`chain_layout_npot`] without `npot_chain`: the layout a level-0 upload
/// gets, a non-power-of-two size one level (the tests' name for it).
#[cfg(any(test, feature = "testutil"))]
#[doc(hidden)]
pub fn chain_layout(
    w: u32,
    h: u32,
    layers: u32,
    bpp: u32,
    one_level: bool,
    lvl_align: u32,
    pot_stack: bool,
) -> Option<([u32; CAP_MIP_LEVELS], u8, u32, u32)> {
    chain_layout_npot(w, h, layers, bpp, one_level, lvl_align, pot_stack, false)
}

/// The byte layout of a w x (h * layers) chain: (level offsets, levels,
/// total bytes); None when it does not fit the u32 offsets (checked: the
/// shipped profile has no overflow checks). `pot_stack`: the backend walks a
/// stacked chain from level 0's address by the power-of-two-rounded height
/// (the PowerVR TPU, see below); false lays every level out packed.
///
/// A non-power-of-two size gets one level, unless `npot_chain` asks for its
/// whole chain ([`npot_mip_chains`]): level i is then max(w >> i, 1) x
/// max(h >> i, 1) (ES 2.0 3.7.7 with GL_OES_texture_npot, floor at every
/// step). A backend that is not `pot_stack`, or one that names every level's
/// address from one pitch (`lvl_align` != 0: the Mali), lays it out by the same rules as a power-of-two chain. The PowerVR
/// (`pot_stack`, `lvl_align` 0, one layer) lays it out as the chain of the
/// power-of-two extent, which is how Mesa 26.2.1's pvr driver lays out every
/// image with more than one level and what its TPU walks from level 0's
/// address ([`pot_chain_layout`]); the levels are GL's count, the bytes the
/// whole power-of-two chain's.
#[allow(clippy::too_many_arguments)]
#[doc(hidden)]
pub fn chain_layout_npot(
    w: u32,
    h: u32,
    layers: u32,
    bpp: u32,
    one_level: bool,
    lvl_align: u32,
    pot_stack: bool,
    npot_chain: bool,
) -> Option<([u32; CAP_MIP_LEVELS], u8, u32, u32)> {
    if npot_chain
        && pot_stack
        && lvl_align == 0
        && layers == 1
        && !one_level
        && !(is_pot(w) && is_pot(h))
        && (w > 1 || h > 1)
    {
        return pot_chain_layout(w, h, bpp);
    }
    /* The layout the backend reads a chain with: one row pitch for every
     * level, and every level starting on a boundary it can fetch from; a
     * backend that wants its linear rows on `linear_row_align` bytes gets
     * that pitch (`context::linear_pitch`) */
    let row_align = backend::linear_row_align();
    let chain_pitch =
        if lvl_align != 0 || row_align != 0 { context::row_aligned(tex_pitch(w), bpp, row_align) } else { 0 };
    let multi =
        !one_level && ((is_pot(w) && is_pot(h)) || (npot_chain && (!pot_stack || lvl_align != 0))) && (w > 1 || h > 1);
    /* GlTexture::level_pitch, which every reader and writer uses */
    let level_pitch = |lw: u32| if chain_pitch != 0 { chain_pitch } else { one_wide_level_pitch(w, lw, multi) };
    let mut off = [0u32; CAP_MIP_LEVELS];
    let mut bytes: u32 = 0;
    let mut levels: u8 = 0;

    if w != 0 && h != 0 && layers != 0 {
        /* The chain belongs to ONE face: level i is `layers` faces of
         * (w >> i) x (h >> i), which is the layout gl/framebuffer.rs renders
         * into and glsl2usc's pvr_cubeUV samples. Halving the stacked height
         * instead gave a 512x512 cube twelve levels rather than ten, and the
         * two tails (3 rows, then 1) cannot hold six faces at all: the
         * backend was told to sample levels that do not exist. */
        let (mut lw, mut lfh) = (w, h);
        /* The PowerVR TPU is handed level 0's address only and finds level
         * i+1 by its own arithmetic, which Mesa spells out in
         * pvr_image_plane_setup_mip_levels: a chain is laid out from the
         * level-0 extent rounded up to a power of two. The stacked height
         * h * layers is not one for a cube map (a 512 cube is 512 x 3072,
         * next_pot 4096), so the step to the next level is that rounded
         * height halved per level; the rows inside a level stay packed.
         * Packed steps put level 1 of a 512 RGBA16F cube at 512*3072*8 where
         * the TPU reads 512*4096*8, and Qt Quick 3D's prefiltered light
         * probe sampled black above its base level (the C-era fix, measured
         * on the AM62P 2026-09-22). The GC7000 names every level's address
         * and keeps its own layout (lvl_align != 0). A texture with one level
         * has no next level to find and is not rounded (neither is Mesa's).
         * A backend whose texture unit walks the layers itself
         * (native_layered_textures: the V3D) finds each level from its own
         * offset and is not rounded either (`pot_stack` false): the rounding
         * cost a 512 cube 11,184,800 bytes where 8,388,600 hold it. */
        let chain = multi;
        let mut prow = if lvl_align == 0 && pot_stack && chain { npot2_u32(h.checked_mul(layers)?) } else { 0 };

        loop {
            if lvl_align != 0 {
                bytes = bytes.checked_add(lvl_align - 1)? & !(lvl_align - 1);
            }
            off[levels as usize] = bytes;
            /* Never fewer rows than the level holds: an array wider than it
             * is tall keeps `layers` rows per level once its height is one,
             * where the rounded height has gone below that; the TPU cannot
             * address layers smaller than a row there anyway, and the
             * uploads must stay inside the storage. */
            let rows = lfh.checked_mul(layers)?.max(prow);
            let level = level_pitch(lw).checked_mul(rows)?.checked_mul(bpp)?;
            bytes = bytes.checked_add(level)?;
            levels += 1;
            if !chain || (lw == 1 && lfh == 1) || levels as usize == CAP_MIP_LEVELS {
                break;
            }
            lw = if lw > 1 { lw / 2 } else { 1 };
            lfh = if lfh > 1 { lfh / 2 } else { 1 };
            prow /= 2;
        }
    }
    Some((off, levels, bytes, chain_pitch))
}

/// The PowerVR's layout of the mip chain of a non-power-of-two `w x h` 2D
/// image (`GlTexture::pot_chain`), as [`chain_layout_npot`] returns it.
///
/// Mesa 26.2.1's pvr driver (src/imagination/vulkan/pvr_image.c; not
/// vendored here, its rules are recorded in
/// docs/notes/pvr-render-pool.md, "What the PowerVR's texture
/// unit needs"):
/// - `pvr_image_plane_init_physical_extent`: an image with more than one mip
///   level has the physical extent `util_next_power_of_two` of its extent on
///   each axis (a one-level linear image keeps its extent);
/// - `pvr_image_plane_setup_mip_levels`: level l has the pitch
///   `cpp * u_minify(physical_width, l)` and `u_minify(physical_height, l)`
///   rows, the levels follow each other from offset 0 (`offset =
///   layer_size; layer_size += size`), and the layer is sized as if the chain
///   went to 1x1 ("the hw calculates layer strides as if a full mip chain up
///   until 1x1x1 were present");
/// - the image view keeps the API extent (`pvr_arch_tex_state.c` packs
///   `width - 1`, `height - 1` into TEXSTATE_IMAGE_WORD0) and states the
///   stride `u_minify(physical_width, base_level)` (TEXSTATE_STRIDE_IMAGE_WORD1
///   `stride`, texstate.xml).
///
/// So an 800x600 chain is laid out as the 1024x1024 one, level l's GL image
/// (800x600, 400x300, ... 1x1, floor at every step) in the top-left of that
/// level: exactly the power-of-two chain this core already lays out for the
/// PowerVR (the layout measured on the AM62P, driver/docs/gpu-recipes/
/// mesa_texture_layout.md), of the rounded extent. The levels are GL's
/// count, which is never more than the rounded chain's.
fn pot_chain_layout(w: u32, h: u32, bpp: u32) -> Option<([u32; CAP_MIP_LEVELS], u8, u32, u32)> {
    let (pw, ph) = (npot2_u32(w), npot2_u32(h));
    let (off, levels, bytes, _) = chain_layout_npot(pw, ph, 1, bpp, false, 0, true, false)?;
    Some((off, levels.min(context::gl_mip_levels(w, h)), bytes, 0))
}

/// [`texture_alloc_storage`], or one level only (`one_level`). New storage
/// is cleared (see `context::clear_storage`); storage of the same texture
/// is reused when it fits and no kick uses it (`last_use`, which
/// `note_target_use` folds the render-target use into).
/// `npot_chain`: a non-power-of-two size gets its whole chain too, where the
/// backend holds one ([`chain_layout_npot`]).
fn texture_alloc_storage_ex(
    t: &mut GlTexture,
    w: u32,
    h: u32,
    layers: u32,
    texfmt: u8,
    one_level: bool,
    npot_chain: bool,
) -> i32 {
    /* glTexStorage2D of a NPOT cube, glTexStorage3D of a NPOT 2D array,
     * with levels: packed (packed_npot_cube, packed_npot_array) */
    let stacked = npot_chain && (packed_npot_cube(t.target, w, h, layers) || packed_npot_array(t.target, w, h, layers));
    let Some(layout) =
        storage_layout(t.target, t.format, w, h, layers, texfmt, one_level, NpotChain::from(npot_chain, stacked))
    else {
        return -1;
    };
    texture_alloc_laid_out(t, w, h, layers, texfmt, layout)
}

/// The layout [`texture_alloc_storage_ex`] allocates for a texture of GL
/// target `target` and GL format `format` (its `GlTexture::format`), or
/// `None` (logged) when the texture is too large: the GL core's linear
/// chain, or the back end's own ([`owned_or`]).
#[allow(clippy::too_many_arguments)]
fn storage_layout(
    target: GLenum,
    format: GLenum,
    w: u32,
    h: u32,
    layers: u32,
    texfmt: u8,
    one_level: bool,
    npot_chain: NpotChain,
) -> Option<([u32; CAP_MIP_LEVELS], u8, u32, u32)> {
    let bpp = gles_texfmt_bytes(texfmt);
    let lvl_align = backend::mip_level_align();
    /* a stacked decoded array is laid out packed: the stack's rounding
     * belongs to the TPU walk the array copy replaces */
    let pot_stack = !backend::native_layered_textures() && !npot_chain.stacked;
    let npot_chain = npot_chain.chain && (npot_mip_chains(layers) || npot_chain.stacked);
    let layout = chain_layout_npot(w, h, layers, bpp, one_level, lvl_align, pot_stack, npot_chain);
    if layout.is_none() {
        glog!("texture {}x{} x{} fmt {}: too large", w, h, layers, texfmt);
    }
    owned_or(target, format, w, h, layers, texfmt, layout?)
}

/// What the back end's [`hooks::owned_layout`] is asked as the type of a
/// texture of GL target `target`.
fn owned_tex_type(target: GLenum) -> backend::GlesTexType {
    match target {
        GL_TEXTURE_CUBE_MAP => backend::GLES_TEXTYPE_CUBE,
        GL_TEXTURE_2D_ARRAY => backend::GLES_TEXTYPE_2D_ARRAY,
        GL_TEXTURE_3D => backend::GLES_TEXTYPE_3D,
        _ => backend::GLES_TEXTYPE_2D,
    }
}

/// `layout`, the GL core's chain for a texture of `target`, `w x h`,
/// `layers` and `texfmt` (its levels: the chain's), or, when the back end
/// owns the layout of such a texture ([`hooks::owned_layout`],
/// docs/notes/gc-tiled-storage.md section 3), that layout in the same form:
/// the back end's level offsets and bytes, no chain pitch. `None` (logged)
/// when the back end's answer does not lay out the levels asked for. A back
/// end that owns no layout answers `None`, which returns `layout` as it was.
///
/// `format` is the texture's GL format (`GlTexture::format`, which every
/// glTexImage* / glTexStorage* that can make a depth texture sets before
/// it lays the storage out): a depth or depth-stencil texture is asked
/// about as `GLES_TEXFMT_D24S8` ([`owned_question`]), its `texfmt` the
/// GL core's R32F all the same.
fn owned_or(
    target: GLenum,
    format: GLenum,
    w: u32,
    h: u32,
    layers: u32,
    texfmt: u8,
    layout: ([u32; CAP_MIP_LEVELS], u8, u32, u32),
) -> Option<([u32; CAP_MIP_LEVELS], u8, u32, u32)> {
    let (_, levels, _, _) = layout;
    /* the levels GlTexture::chain_levels records, which owned_layout_of asks again */
    let asked = levels.max(1);
    let question = owned_question(format, texfmt);
    let Some(o) = hooks::owned_layout(owned_tex_type(target), question, w, h, layers, asked) else {
        return Some(layout);
    };
    if o.levels != asked || usize::from(o.levels) > CAP_MIP_LEVELS {
        glog!("texture {}x{} x{} fmt {}: back end laid out {} of {} levels", w, h, layers, texfmt, o.levels, asked);
        return None;
    }
    Some((core::array::from_fn(|l| o.level[l].off), levels, o.bytes, 0))
}

/// The layout the back end owns for texture `t` ([`hooks::owned_layout`],
/// asked again with what its allocation fixed: the answer is the same for
/// the storage's life), or `None` for the GL core's linear chain: every
/// texture of a back end that owns none, an imported (EGLImage) storage and
/// a 3D grid. A depth or depth-stencil texture is asked about as one
/// ([`owned_question`]). A texture with an owned layout has its texels
/// moved through [`hooks::write_texels`] and [`hooks::read_texels`] only.
/// An EGLImage's storage is linear unless it is an owned texture's
/// resource shared through the image (`GlTexture::external_tiled`): then
/// the source and its siblings have the same owned layout.
pub(crate) fn owned_layout_of(t: &GlTexture) -> Option<OwnedLayout> {
    if (t.external && !t.external_tiled)
        || t.grid_cols != 0
        || (t.target == GL_TEXTURE_3D && !backend::native_layered_textures())
    {
        return None;
    }
    let question = owned_question(t.format, t.texfmt);
    hooks::owned_layout(owned_tex_type(t.target), question, t.width, t.height, u32::from(t.layers), t.chain_levels)
}

/// Whether a texture of GL format `format` (`GlTexture::format`: the base
/// format glTexImage* records, or a sized one) holds depth or depth and
/// stencil. The hook's question names only the texel format, and a depth
/// texture's texels are the same `GLES_TEXFMT_R32F` as a GL_R32F colour
/// texture's, so the GL core, which alone knows which it is, keeps the two
/// apart here ([`owned_question`], issue #24,
/// docs/notes/gc-tiled-storage.md).
fn owned_depth(format: GLenum) -> bool {
    depth_base_of(format).is_some()
}

/// The texel format the back end's [`hooks::owned_layout`] is asked about
/// for a texture of GL format `format` held as `texfmt`: `texfmt`, or
/// `GLES_TEXFMT_D24S8` for a depth or depth-stencil texture
/// ([`owned_depth`]). A back end that owns that layout (the GC7000's
/// SUPER_TILED D24S8, `vivante::owned::depth_layout`; none for a 3D
/// texture) is handed the texels as R32F depth through the texel hooks
/// ([`owned_bind`]: `GLES_TEXBIND_OWNED_DEPTH`), and converts them.
fn owned_question(format: GLenum, texfmt: u8) -> u8 {
    if owned_depth(format) {
        backend::GLES_TEXFMT_D24S8
    } else {
        texfmt
    }
}

/// [`backend::GlesTextureBind::owned`] of texture `t`: `GLES_TEXBIND_LINEAR`
/// for the GL core's chain, `GLES_TEXBIND_OWNED` for a layout the back end
/// owns ([`owned_layout_of`]), `GLES_TEXBIND_OWNED_DEPTH` for one it owns
/// as a depth texture's ([`owned_question`]).
pub(crate) fn owned_kind(t: &GlTexture) -> u8 {
    match owned_layout_of(t) {
        None => backend::GLES_TEXBIND_LINEAR,
        Some(_) if owned_depth(t.format) => backend::GLES_TEXBIND_OWNED_DEPTH,
        Some(_) => backend::GLES_TEXBIND_OWNED,
    }
}

/// The binding [`hooks::write_texels`] and [`hooks::read_texels`] are told
/// owned texture `t` by: its storage, format, type, level-0 size, layers
/// and levels, B,G,R,A order and write stamp. A depth texture's is
/// `GLES_TEXBIND_OWNED_DEPTH` with `format` the GL core's R32F: its texels
/// move as [`hooks::TexelRect::aspect`] says, the default
/// [`hooks::TexelAspect::Depth`] being the GL core's R32F rows, so every
/// owned texel path below moves a depth texture's 4-byte texels unchanged.
pub(crate) fn owned_bind(t: &GlTexture) -> backend::GlesTextureBind {
    backend::GlesTextureBind {
        format: t.texfmt,
        type_: owned_tex_type(t.target),
        layers: t.layers.max(1),
        base_gpu: t.mem.gpu,
        cpu: t.mem.cpu as *const c_void,
        width: t.width,
        height: t.height,
        bytes: u32::try_from(t.mem.size).unwrap_or(u32::MAX),
        mip_levels: t.chain_levels,
        bgra: (t.bgra || t.pe_order) as u8,
        content_gen: t.content_gen,
        owned: if owned_depth(t.format) { backend::GLES_TEXBIND_OWNED_DEPTH } else { backend::GLES_TEXBIND_OWNED },
        ..backend::GlesTextureBind::ZERO
    }
}

/// Whether the storage of texture `t` starts where the layout the back end
/// owns for it wants ([`OwnedLayout::align`]); true for every texture with
/// the GL core's chain.
fn owned_base_ok(t: &GlTexture) -> bool {
    match owned_layout_of(t) {
        Some(o) if o.align > 1 && !t.mem.impl_.is_null() => t.mem.gpu & u64::from(o.align - 1) == 0,
        _ => true,
    }
}

/// [`texture_alloc_storage`] of a level 0 that [`defers_storage`]: the
/// layout is laid out and recorded, the storage is not allocated
/// (`GlTexture::storage_deferred`) until [`ensure_storage`].
fn texture_alloc_storage_deferred(t: &mut GlTexture, w: u32, h: u32, texfmt: u8) -> i32 {
    let bpp = gles_texfmt_bytes(texfmt);
    let (pot_stack, lvl_align) = (!backend::native_layered_textures(), backend::mip_level_align());
    let Some(layout) = chain_layout_npot(w, h, 1, bpp, false, lvl_align, pot_stack, false) else {
        glog!("texture {}x{} fmt {}: too large", w, h, texfmt);
        return -1;
    };
    let Some(layout) = owned_or(t.target, t.format, w, h, 1, texfmt, layout) else {
        return -1;
    };
    texture_alloc_laid_out_ex(t, w, h, 1, texfmt, layout, NewStorage::Deferred)
}

/// [`texture_alloc_storage_ex`] with the layout already made: (level
/// offsets, levels, total bytes, chain pitch) as [`chain_layout_npot`]
/// returns it, or a 3D texture's ([`texture_alloc_storage_3d`]).
fn texture_alloc_laid_out(
    t: &mut GlTexture,
    w: u32,
    h: u32,
    layers: u32,
    texfmt: u8,
    layout: ([u32; CAP_MIP_LEVELS], u8, u32, u32),
) -> i32 {
    texture_alloc_laid_out_ex(t, w, h, layers, texfmt, layout, NewStorage::Alloc)
}

/// What [`texture_alloc_laid_out_ex`] puts under the layout when the
/// texture's storage has to be made anew ([`storage_made_anew`]).
#[derive(Clone, Copy)]
enum NewStorage {
    /// The old storage is released, then the new one allocated: a refusal
    /// leaves the texture without storage.
    Alloc,
    /// Nothing is allocated (nor cleared) but left to [`ensure_storage`]
    /// ([`texture_alloc_storage_deferred`]).
    Deferred,
    /// Storage the caller allocated for the layout before it touched the
    /// texture ([`relayout_keeping_levels`]); it always replaces the old one.
    Given(OsalGpuMem),
}

/// Whether `t` needs new storage for `bytes` of `texfmt`: its own is too
/// small, missing, an image's, of another format or a block format, or a
/// pending kick still samples it (or renders into it: the caller folded
/// that into `last_use`).
fn storage_made_anew(t: &GlTexture, bytes: usize, texfmt: u8) -> bool {
    t.mem.size < bytes
        || t.mem.impl_.is_null()
        || t.external
        || t.texfmt != texfmt
        || t.block_bytes != 0
        || backend::kick_pending(t.last_use)
}

/// The base alignment that storage of `t`, about to be laid out at `w x h`,
/// `layers`, `levels` and `texfmt`, is allocated with: the owned layout's
/// ([`OwnedLayout::align`], the question [`owned_layout_of`] asks once `t`
/// describes the storage), or 0, the heap's own, for the GL core's chain.
fn storage_align(t: &GlTexture, w: u32, h: u32, layers: u32, texfmt: u8, levels: u8) -> u32 {
    if t.target == GL_TEXTURE_3D && !backend::native_layered_textures() {
        return 0;
    }
    let question = owned_question(t.format, texfmt);
    hooks::owned_layout(owned_tex_type(t.target), question, w, h, layers, levels.max(1)).map_or(0, |o| o.align)
}

/// Allocate `bytes` of storage for texture `t`, not yet described by it,
/// into `mem` on the layout's alignment ([`storage_align`]); false (logged)
/// when the heap refuses them.
#[allow(clippy::too_many_arguments)]
fn alloc_texels(
    t: &GlTexture,
    w: u32,
    h: u32,
    layers: u32,
    texfmt: u8,
    levels: u8,
    bytes: usize,
    mem: &mut OsalGpuMem,
) -> bool {
    let align = storage_align(t, w, h, layers, texfmt, levels);
    if alloc_image_storage(heap_data(), bytes, align, mem) == 0 {
        return true;
    }
    /* the C prints the byte count as unsigned (truncated) */
    glog!(
        "texture {}x{} x{} fmt {} ({} levels, {} bytes): out of GPU memory",
        w,
        h,
        layers,
        texfmt,
        levels,
        bytes as u32
    );
    false
}

/// [`texture_alloc_laid_out`]; `storage`: what storage that has to be made
/// anew becomes. Storage of the texture that is kept stays.
fn texture_alloc_laid_out_ex(
    t: &mut GlTexture,
    w: u32,
    h: u32,
    layers: u32,
    texfmt: u8,
    layout: ([u32; CAP_MIP_LEVELS], u8, u32, u32),
    storage: NewStorage,
) -> i32 {
    let bpp = gles_texfmt_bytes(texfmt);
    let pot_stack = !backend::native_layered_textures();
    let lvl_align = backend::mip_level_align();
    let (level_off, levels, bytes, chain_pitch) = layout;
    let bytes = bytes as usize;
    let mut fresh = false;
    /* The caller's storage is cleared before the texture changes at all, so
     * that a failed clear leaves it as the caller's failed allocation would.
     * Pool memory holds what its last user left: GL leaves new texels
     * undefined, but they must not be another object's. */
    if let NewStorage::Given(mut mem) = storage {
        if !context::clear_storage(&mut mem) {
            glog!("texture {}x{} x{} fmt {}: new storage could not be cleared", w, h, layers, texfmt);
            osal::gpu_free(&mut mem);
            return -1;
        }
    }
    t.level_off = level_off;
    t.chain_pitch = chain_pitch;
    /* the PowerVR's NPOT chain, laid out as its power-of-two extent's
     * (pot_chain_layout) */
    t.pot_chain = pot_stack && lvl_align == 0 && levels > 1 && layers == 1 && !(is_pot(w) && is_pot(h));
    if matches!(storage, NewStorage::Given(_)) || storage_made_anew(t, bytes, texfmt) {
        context::release_storage(&mut t.mem, &mut t.external); /* an image's texture gets its own storage again */
        t.last_use = 0; /* no kick uses what comes next */
        t.bgra = false;
        t.pe_order = false;
        t.chain_in_backend = false; /* the backend dropped its image with the storage */
        /* deferred: nothing allocated, nothing to clear; ensure_storage does
         * both when something first reads or writes the texels */
        t.storage_deferred = matches!(storage, NewStorage::Deferred) && bytes > 0;
        match storage {
            NewStorage::Given(mem) => t.mem = mem,
            NewStorage::Alloc if bytes > 0 => {
                let mut mem = OsalGpuMem::ZERO;
                if !alloc_texels(t, w, h, layers, texfmt, levels, bytes, &mut mem) {
                    return -1;
                }
                /* as for NewStorage::Given above; the whole chain is cleared,
                 * as no upload that follows writes all of it. A failure
                 * leaves what a refused allocation does: no storage */
                if !context::clear_storage(&mut mem) {
                    glog!("texture {}x{} x{} fmt {}: new storage could not be cleared", w, h, layers, texfmt);
                    osal::gpu_free(&mut mem);
                    return -1;
                }
                t.mem = mem;
            }
            NewStorage::Alloc | NewStorage::Deferred => {}
        }
        fresh = true;
    }
    t.storage_gen = context::respecified(t.serial, true);
    /* laid out again, and a fresh upload skips settle_texture */
    stamp_texels(t);
    /* nothing the CPU wrote is in new, cleared storage yet (the uploads that
     * follow set it again, `texture_write_rect`) */
    t.cpu_wrote = !fresh;
    t.width = w;
    t.height = h;
    t.layers = layers as u16;
    t.grid_cols = 0;
    t.texfmt = texfmt;
    t.bpp = bpp as u8;
    t.chain_levels = if levels != 0 { levels } else { 1 };
    t.levels = 1;
    /* the layout is level 0's image; one with a zero side has no texels to
     * sample and leaves the texture incomplete (ES 2.0 3.7.10) */
    t.level_defined = 1;
    t.level_bad = u16::from(w == 0 || h == 0);
    /* fresh storage: no cube face has been specified at this size yet */
    t.faces_set = 0;
    t.level_faces = [0; CAP_MIP_LEVELS];
    t.levels_written = 1;
    t.max_level = MAX_LEVEL_DEFAULT;
    t.immutable = false;
    if !owned_base_ok(t) {
        /* the heap gave the back end's layout a base it cannot address */
        glog!("texture {}x{} x{} fmt {}: storage off the owned layout's alignment", w, h, layers, texfmt);
        context::release_storage(&mut t.mem, &mut t.external);
        return -1;
    }
    0
}

/// Source row pitch of a (format,type) upload of w texels under the current
/// unpack state: GL_UNPACK_ROW_LENGTH texels when it is set (w otherwise),
/// rounded up to GL_UNPACK_ALIGNMENT.
fn src_row_bytes(c: &GlContext, mut w: u32, format: GLenum, type_: GLenum) -> usize {
    let a = c.unpack_alignment as usize;

    if c.unpack_row_length > 0 {
        w = c.unpack_row_length as u32;
    }
    (w as usize).wrapping_mul(src_bpp(format, type_) as usize).wrapping_add(a).wrapping_sub(1) & !a.wrapping_sub(1)
}

/// Source bytes from one slice of an upload to the next: GL_UNPACK_IMAGE_HEIGHT
/// rows when it is set, the upload's height otherwise.
fn src_slice_bytes(c: &GlContext, w: u32, h: u32, format: GLenum, type_: GLenum) -> usize {
    let rows = if c.unpack_image_height > 0 { c.unpack_image_height as usize } else { h as usize };
    src_row_bytes(c, w, format, type_).saturating_mul(rows)
}

/// Where the first texel an upload reads lies from `pixels`: the skipped
/// images, rows and pixels of the unpack state (ES 3.0 3.7.4).
fn unpack_skip_bytes(c: &GlContext, w: u32, h: u32, format: GLenum, type_: GLenum) -> usize {
    src_slice_bytes(c, w, h, format, type_)
        .saturating_mul(c.unpack_skip_images as usize)
        .saturating_add(src_row_bytes(c, w, format, type_).saturating_mul(c.unpack_skip_rows as usize))
        .saturating_add((src_bpp(format, type_) as usize).saturating_mul(c.unpack_skip_pixels as usize))
}

/// The bytes an upload of `w x h x d` (format, type) texels reads from its
/// source under the unpack state, from the first texel it reads: whole rows
/// and slices up to the last, and the last row's texels. 0 when any size is
/// 0 or negative.
fn unpack_bytes(c: &GlContext, w: GLsizei, h: GLsizei, d: GLsizei, format: GLenum, type_: GLenum) -> usize {
    if w <= 0 || h <= 0 || d <= 0 {
        return 0;
    }
    let row = src_row_bytes(c, w as u32, format, type_);
    let slice = src_slice_bytes(c, w as u32, h as u32, format, type_);
    slice
        .saturating_mul(d as usize - 1)
        .saturating_add(row.saturating_mul(h as usize - 1))
        .saturating_add((w as usize).saturating_mul(src_bpp(format, type_) as usize))
}

/// The bytes of one datum of `type_`: what a PIXEL_UNPACK_BUFFER offset
/// must be a multiple of (ES 3.0 3.7.1).
fn type_datum_bytes(type_: GLenum) -> usize {
    match type_ {
        GL_UNSIGNED_SHORT_5_6_5
        | GL_UNSIGNED_SHORT_4_4_4_4
        | GL_UNSIGNED_SHORT_5_5_5_1
        | GL_HALF_FLOAT
        | GL_HALF_FLOAT_OES
        | GL_SHORT
        | GL_UNSIGNED_SHORT => 2,
        GL_FLOAT
        | GL_INT
        | GL_UNSIGNED_INT
        | GL_UNSIGNED_INT_2_10_10_10_REV
        | GL_UNSIGNED_INT_10F_11F_11F_REV
        | GL_UNSIGNED_INT_5_9_9_9_REV
        | GL_UNSIGNED_INT_24_8 => 4,
        GL_FLOAT_32_UNSIGNED_INT_24_8_REV => 8,
        _ => 1,
    }
}

/// `pixels` of an uncompressed upload, resolved against PIXEL_UNPACK_BUFFER
/// (ES 3.0 3.7.1): GL_INVALID_OPERATION when the buffer is mapped, when the
/// offset is not a multiple of the type's datum, or when the texels would
/// be read past the buffer's end. The size was passed as 0 until
/// 2026-09-24, so no read was bounded: dEQP-GLES3
/// negative_api.texture.teximage3d_invalid_buffer_target unpacked 64 x 64 x
/// 64 texels from a 512-byte buffer and the process died.
#[allow(clippy::too_many_arguments)]
fn unpack_source(
    c: &mut GlContext,
    pixels: *const c_void,
    w: GLsizei,
    h: GLsizei,
    d: GLsizei,
    format: GLenum,
    type_: GLenum,
    whom: &str,
) -> Option<*const c_void> {
    if c.bound_pixel_unpack_buffer != 0 && !(pixels as usize).is_multiple_of(type_datum_bytes(type_)) {
        c.set_error(GL_INVALID_OPERATION, whom);
        return None;
    }
    /* the skips move the first texel read; the buffer must hold it all */
    let skip = if w > 0 && h > 0 { unpack_skip_bytes(c, w as u32, h as u32, format, type_) } else { 0 };
    let bytes = match unpack_bytes(c, w, h, d, format, type_) {
        0 => 0,
        n => n.saturating_add(skip),
    };
    let resolved = super::buffer::pixel_buffer_resolve(c, false, pixels, bytes, whom)?;
    Some(if resolved.is_null() || bytes == 0 {
        resolved
    } else {
        (resolved as *const u8).wrapping_add(skip) as *const c_void
    })
}

/// Fold "a kick renders into it" into the texture's `last_use`, so the
/// storage decisions that look at `last_use` see it too. Every call that
/// specifies an image comes here before it changes the texture, so the
/// target stamp moves here: one that keeps the storage can still change the
/// format an attachment of it is judged by (GL_RGBA16F to GL_RGBA32F, a
/// sized depth format to an unsized one).
///
/// `last_use` is the newest pending user. A draw recorded after the render
/// may have sampled the texture: its kick stays, and an upload into kept
/// storage waits for it ([`settle_texture`]), as does a parked frame's
/// ([`draw::stamp_over`]). The render kick is waited for either way: it is
/// read from `texture_target_use`.
fn note_target_use(c: &mut GlContext, ti: usize) {
    context::targets_changed();
    let tu = framebuffer::texture_target_use(c, ti);
    /* an abandoned kick is not pending, and the texels it was to draw are
     * still missing from storage that is kept ([`end_target_use`]) */
    if backend::kick_pending(tu) || (ABANDONED_READS_COMPLETE && tu != 0) {
        let t = &mut c.objs().textures[ti];
        if !(backend::kick_pending(t.last_use) && crate::kick_order::before(tu, t.last_use)) {
            t.last_use = draw::stamp_over(t.last_use, tu);
        }
    }
}

/// After an image of texture `ti` was specified ([`note_target_use`] came
/// first): when that gave the texture new storage, a pending render was into
/// the old one, and the texture's render-into mark goes with it. Storage that
/// was kept still has the use `note_target_use` folded in; new storage has
/// none (`last_use` 0, [`texture_alloc_laid_out_ex`]). Where an abandoned kick
/// reads as complete the mark goes whether or not the kick is pending:
/// [`render_lost`] must not blame the new texels for the old ones' render.
fn end_target_use(c: &mut GlContext, ti: usize) {
    let replaced = c.objs_ref().textures[ti].last_use == 0;
    if replaced && (ABANDONED_READS_COMPLETE || backend::kick_pending(framebuffer::texture_target_use(c, ti))) {
        framebuffer::clear_target_mark(c, ti);
    }
}

/// Tell the backend that glTexImage2D / glTexSubImage2D just wrote a box of
/// a 2D texture's level (`backend::texture_uploaded`), and hand it the
/// caller's rows when those ARE the stored texels: GL_RGBA /
/// GL_UNSIGNED_BYTE into storage with no red/blue swap (an XRGB8888 image
/// stores B,G,R,X). A backend that keeps a copy of the texels can then build
/// it from the caller's (cacheable) memory instead of reading the storage
/// back: the V3D tiles 6.2 times faster from a cacheable source
/// (docs/online-shaderc/v3d-backend.md, the second tiling bench, caa6e91a).
/// For any other format the rows are null: the box's texels are in the
/// storage, converted. The stamp before the write ([`gen_before`])
/// tells a copy that lacks this box alone from an older one.
/// A 2D texture only (the binding is the one a sampler2D draw gives it);
/// every other write reaches the backend only through `content_gen`. Called
/// after the write succeeded and the level's stamp was taken.
///
/// # Safety
/// `pixels` holds the h rows the write just read, at the current unpack pitch.
#[allow(clippy::too_many_arguments)]
unsafe fn note_uploaded(
    c: &mut GlContext,
    ti: usize,
    level: u32,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    pixels: *const c_void,
    format: GLenum,
    type_: GLenum,
) {
    let stride = src_row_bytes(c, w, format, type_) as u32;
    let t = &c.objs_ref().textures[ti];
    if t.target != GL_TEXTURE_2D || t.pe_order {
        return;
    }
    let (rows, stride) = if format == GL_RGBA && type_ == GL_UNSIGNED_BYTE && !t.bgra {
        (pixels, stride)
    } else if t.content_gen != 0 {
        (core::ptr::null(), 0)
    } else {
        return; /* no copy of an EGLImage's texels is kept */
    };
    let b = super::draw::texture_bind_2d(t);
    // SAFETY: `rows` is null or holds the h rows of `stride` bytes the write just read.
    unsafe { backend::texture_uploaded(&b, level, x, y, w, h, rows, stride, gen_before(t.content_gen)) };
}

/// The row pitch, in texels, of `level`, whose rows are `lw` texels wide (a
/// 3D texture's grid of slices is wider than its level): the level's own,
/// or the power-of-two chain's of a PowerVR NPOT chain
/// ([`GlTexture::level_pitch_at`]).
fn level_row_pitch(t: &GlTexture, level: u32, lw: u32) -> u32 {
    if t.pot_chain {
        t.level_pitch_at(level)
    } else {
        t.level_pitch(lw)
    }
}

/// Write a w x h block of texels at (x, y) of a level (converted to
/// RGBA8888 by convert_row). lw is the level's width; `ti` the texture's
/// table index. False when the platform failed a write (the texels are
/// then partly stale).
///
/// # Safety
/// `pixels` must hold h rows of w (format,type) texels at the current unpack
/// row pitch, (x, y, w, h) must lie inside the level's storage, and the
/// storage must be [`texels_writable`].
unsafe fn texture_write_rect(
    c: &mut GlContext,
    ti: usize,
    level: u32,
    lw: u32,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    pixels: *const c_void,
    format: GLenum,
    type_: GLenum,
) -> bool {
    /* every caller settled the texture; a deferred store is allocated here
     * all the same rather than written through a null mapping */
    if !ensure_storage(&mut c.objs().textures[ti]) {
        return false;
    }
    if owned_layout_of(&c.objs_ref().textures[ti]).is_some() {
        return texture_write_rect_owned(c, ti, level, x, y, w, h, pixels, format, type_);
    }
    let pitch = level_row_pitch(&c.objs().textures[ti], level, lw) as usize; /* rows are pair-padded */
    let mut ok = true;
    let sbpp = src_bpp(format, type_) as usize;
    let srow = src_row_bytes(c, w, format, type_);
    let t = &mut c.objs().textures[ti];
    t.cpu_wrote = true; /* a fresh upload does not pass settle_texture */
    note_depth_texels_written(t);
    let bpp = if t.bpp != 0 { t.bpp as usize } else { RGBA8_BPP as usize };
    let off = t.level_off[level as usize] as usize;
    let src = pixels as *const u8;
    let (x, y) = (x as usize, y as usize);

    if let Some(e) = es3_formats::by_index(t.es3_fmt).filter(|_| t.block_bytes == 0) {
        /* an ES 3.0 sized format of es3_formats: the application's texels
         * decoded and encoded into the storage class chosen at specification,
         * a chunk of a row at a time. A pair the format does not take was
         * refused by the entry point; one that slips through leaves the
         * texels as they were. */
        const EROW_MAX: u32 = 64;
        let mut row = [0u8; EROW_MAX as usize * 16];
        let gpu_write = osal::ops().and_then(|o| o.gpu_write);
        let texfmt = t.texfmt;

        for j in 0..h as usize {
            let mut x0 = 0u32;
            while x0 < w {
                let n = (w - x0).min(EROW_MAX);
                let doff = off + ((y + j) * pitch + x + x0 as usize) * bpp;
                // SAFETY: n texels of the application's row j from texel x0.
                let s = core::slice::from_raw_parts(src.add(j * srow + x0 as usize * sbpp), n as usize * sbpp);
                if es3_formats::convert_row(e, texfmt, s, format, type_, n as usize, &mut row) {
                    if !t.mem.cpu.is_null() {
                        // SAFETY: row y + j of the level holds w texels from x
                        // (caller's contract); `row` holds the n converted ones.
                        core::ptr::copy_nonoverlapping(
                            row.as_ptr(),
                            (t.mem.cpu as *mut u8).add(doff),
                            n as usize * bpp,
                        );
                    } else if let Some(gpu_write) = gpu_write {
                        // SAFETY: `row` holds n converted texels; the OSAL bounds the write.
                        ok &= gpu_write(&mut t.mem, doff, row.as_ptr() as *const c_void, n as usize * bpp) == 0;
                    } else {
                        ok = false;
                    }
                }
                x0 += EROW_MAX;
            }
        }
        if !t.mem.cpu.is_null() {
            // SAFETY: the flushed range is the rows just written.
            osal::cache_flush(
                (t.mem.cpu as *mut u8).add(off + (y * pitch + x) * bpp) as *mut c_void,
                ((h as usize).wrapping_sub(1) * pitch + w as usize) * bpp,
            );
        }
        return ok;
    }
    if matches!(t.texfmt, GLES_TEXFMT_RGBA16F | GLES_TEXFMT_R16F | GLES_TEXFMT_R32F | GLES_TEXFMT_Z24X8) {
        /* float texels: converted a row at a time through the CPU view (or
         * a stack row when there is none) */
        const FROW_MAX: u32 = 64;
        let mut row = [0u8; FROW_MAX as usize * 8];
        let gpu_write = osal::ops().and_then(|o| o.gpu_write);

        for j in 0..h as usize {
            let mut x0 = 0u32;
            while x0 < w {
                let n = (w - x0).min(FROW_MAX);
                let doff = off + ((y + j) * pitch + x + x0 as usize) * bpp;
                // SAFETY: n texels of the application's row j from texel x0.
                let s = core::slice::from_raw_parts(src.add(j * srow + x0 as usize * sbpp), n as usize * sbpp);
                convert_row_float(&mut row, s, n, format, type_, t.texfmt);
                if !t.mem.cpu.is_null() {
                    // SAFETY: row y + j of the level holds w texels from x
                    // (caller's contract); `row` holds the n converted ones.
                    core::ptr::copy_nonoverlapping(row.as_ptr(), (t.mem.cpu as *mut u8).add(doff), n as usize * bpp);
                } else if let Some(gpu_write) = gpu_write {
                    // SAFETY: `row` holds n converted texels; the OSAL bounds the write.
                    ok &= gpu_write(&mut t.mem, doff, row.as_ptr() as *const c_void, n as usize * bpp) == 0;
                } else {
                    ok = false;
                }
                x0 += FROW_MAX;
            }
        }
        if !t.mem.cpu.is_null() {
            // SAFETY: the flushed range is the rows just written.
            osal::cache_flush(
                (t.mem.cpu as *mut u8).add(off + (y * pitch + x) * bpp) as *mut c_void,
                ((h as usize).wrapping_sub(1) * pitch + w as usize) * bpp,
            );
        }
        return ok;
    }
    if is_narrow(t.texfmt) {
        /* L8/A8/LA8/R8/RG8: each chunk converted to RGBA8 on the stack, then
         * packed to its 1 or 2 bytes a texel */
        const NROW_MAX: u32 = 64;
        let mut rgba = [0u8; NROW_MAX as usize * 4];
        let mut row = [0u8; NROW_MAX as usize * 2];
        let gpu_write = osal::ops().and_then(|o| o.gpu_write);
        let texfmt = t.texfmt;

        for j in 0..h as usize {
            let mut x0 = 0u32;
            while x0 < w {
                let n = (w - x0).min(NROW_MAX);
                let doff = off + ((y + j) * pitch + x + x0 as usize) * bpp;
                // SAFETY: n texels of the application's row j from texel x0.
                let s = core::slice::from_raw_parts(
                    src.add(j * srow + x0 as usize * sbpp),
                    src_used_bytes(n, format, type_),
                );
                convert_row(&mut rgba, s, n, format, type_);
                pack_narrow(&mut row, &rgba, n as usize, texfmt);
                if !t.mem.cpu.is_null() {
                    // SAFETY: row y + j of the level holds w texels from x
                    // (caller's contract); `row` holds the n packed ones.
                    core::ptr::copy_nonoverlapping(row.as_ptr(), (t.mem.cpu as *mut u8).add(doff), n as usize * bpp);
                } else if let Some(gpu_write) = gpu_write {
                    // SAFETY: `row` holds n packed texels; the OSAL bounds the write.
                    ok &= gpu_write(&mut t.mem, doff, row.as_ptr() as *const c_void, n as usize * bpp) == 0;
                } else {
                    ok = false;
                }
                x0 += NROW_MAX;
            }
        }
        if !t.mem.cpu.is_null() {
            // SAFETY: the flushed range is the rows just written.
            osal::cache_flush(
                (t.mem.cpu as *mut u8).add(off + (y * pitch + x) * bpp) as *mut c_void,
                ((h as usize).wrapping_sub(1) * pitch + w as usize) * bpp,
            );
        }
        return ok;
    }
    /* an XRGB8888 image stores B,G,R,X, and a texture the pixel engine
     * rendered into B,G,R,A (`pe_order`) */
    let bgra = t.bgra || t.pe_order;
    if !t.mem.cpu.is_null() {
        // SAFETY: the level lies inside the texture's CPU mapping.
        let base = (t.mem.cpu as *mut u8).add(off);
        let used = src_used_bytes(w, format, type_);

        for j in 0..h as usize {
            // SAFETY: row y + j of the level holds w texels from x (caller's
            // contract); the application's row j holds the bytes convert_row reads.
            let d = core::slice::from_raw_parts_mut(base.add(((y + j) * pitch + x) * 4), w as usize * 4);
            let s = core::slice::from_raw_parts(src.add(j * srow), used);
            convert_row(d, s, w, format, type_);
            if bgra {
                swap_red_blue(d);
            }
        }
        // SAFETY: the flushed range is the rows just written.
        osal::cache_flush(
            base.add((y * pitch + x) * 4) as *mut c_void,
            ((h as usize).wrapping_sub(1) * pitch + w as usize) * 4,
        );
    } else if let Some(gpu_write) = osal::ops().and_then(|o| o.gpu_write) {
        /* No CPU mapping: convert through a small stack buffer, a chunk of
         * a row at a time. Keep it small: this runs on kernel/RTOS thread
         * stacks (a 4096-texel buffer overflowed the 16 KiB arm64 kernel
         * stack in the pvrlab harness and rebooted the board). */
        const ROW_MAX: u32 = 64;
        let mut row = [0u8; ROW_MAX as usize * 4];
        let chunk = w.min(ROW_MAX);

        for j in 0..h as usize {
            let mut x0 = 0u32;
            while x0 < w {
                let n = (w - x0).min(chunk);
                // SAFETY: n texels of the application's row j from texel x0.
                let s = core::slice::from_raw_parts(
                    src.add(j * srow + x0 as usize * sbpp),
                    src_used_bytes(n, format, type_),
                );
                convert_row(&mut row, s, n, format, type_);
                if bgra {
                    swap_red_blue(&mut row[..n as usize * 4]);
                }
                // SAFETY: `row` holds n converted texels; the OSAL bounds the write.
                ok &= gpu_write(
                    &mut t.mem,
                    off + ((y + j) * pitch + x + x0 as usize) * 4,
                    row.as_ptr() as *const c_void,
                    n as usize * 4,
                ) == 0;
                x0 += chunk;
            }
        }
    } else {
        ok = false; /* no way to reach the storage */
    }
    ok
}

/// Are (`format`, `type_`) texels byte for byte what the storage of `t`
/// holds, so that an upload copies them as they are? The conversions this
/// leaves out are the ones [`convert_owned_row`] would make without changing
/// a byte; of a float's, only a NaN's payload differs (kept here). Not so: a
/// depth (clamped to [0, 1]), GL_BYTE's signed normalised texels (-128 is
/// stored as -127), R11F_G11F_B10F and RGB9_E5 (an infinity is clamped, an
/// exponent normalised).
fn stored_as_given(t: &GlTexture, format: GLenum, type_: GLenum) -> bool {
    if let Some(e) = es3_formats::by_index(t.es3_fmt).filter(|_| t.block_bytes == 0) {
        return e.accepts(format, type_)
            && match t.texfmt {
                backend::GLES_TEXFMT_RGBA32F => format == GL_RGBA,
                backend::GLES_TEXFMT_RGB10A2 => true,
                /* an integer format in its own class, not in a wider one */
                f => e.is_integer() && es3_formats::texel_bytes(format, type_) == es3_formats::storage_bytes(f),
            };
    }
    match t.texfmt {
        GLES_TEXFMT_RGBA16F => format == GL_RGBA && is_half_float(type_),
        GLES_TEXFMT_R16F => format == GL_RED && is_half_float(type_),
        GLES_TEXFMT_R32F => format == GL_RED && type_ == GL_FLOAT,
        _ if type_ != GL_UNSIGNED_BYTE => false,
        GLES_TEXFMT_L8 => format == GL_LUMINANCE,
        GLES_TEXFMT_A8 => format == GL_ALPHA,
        GLES_TEXFMT_LA8 => format == GL_LUMINANCE_ALPHA,
        GLES_TEXFMT_R8 => format == GL_RED,
        GLES_TEXFMT_RG8 => format == GL_RG,
        f if backend::gles_texfmt_is_rgba8_bytes(f) => {
            format == if t.bgra || t.pe_order { GL_BGRA_EXT } else { GL_RGBA }
        }
        _ => false,
    }
}

/// Texels of one row [`convert_owned_row`] takes at most.
const OWNED_ROW_MAX: u32 = 64;

/// Convert `n` (at most [`OWNED_ROW_MAX`]) texels of (format, type) at `src`
/// into `dst` as the storage of `t` holds them, as the linear arms of
/// [`texture_write_rect`] do. False for a pair the format does not take.
///
/// # Safety
/// `src` holds the `n` texels.
unsafe fn convert_owned_row(
    t: &GlTexture,
    dst: &mut [u8],
    src: *const u8,
    n: u32,
    format: GLenum,
    type_: GLenum,
) -> bool {
    let es3 = es3_formats::by_index(t.es3_fmt).filter(|_| t.block_bytes == 0);
    let float = matches!(t.texfmt, GLES_TEXFMT_RGBA16F | GLES_TEXFMT_R16F | GLES_TEXFMT_R32F | GLES_TEXFMT_Z24X8);
    let bytes = if es3.is_some() || float {
        n as usize * src_bpp(format, type_) as usize
    } else {
        src_used_bytes(n, format, type_)
    };
    // SAFETY: no more than the n texels (caller's contract).
    let s = core::slice::from_raw_parts(src, bytes);
    if let Some(e) = es3 {
        return es3_formats::convert_row(e, t.texfmt, s, format, type_, n as usize, dst);
    }
    if float {
        convert_row_float(dst, s, n, format, type_, t.texfmt);
    } else if is_narrow(t.texfmt) {
        let mut rgba = [0u8; OWNED_ROW_MAX as usize * 4];
        convert_row(&mut rgba, s, n, format, type_);
        pack_narrow(dst, &rgba, n as usize, t.texfmt);
    } else {
        convert_row(dst, s, n, format, type_);
        if t.bgra || t.pe_order {
            swap_red_blue(&mut dst[..n as usize * 4]);
        }
    }
    true
}

/// [`texture_write_rect`] of a texture whose layout the back end owns
/// ([`owned_layout_of`]), through [`hooks::write_texels`] at its level, layer
/// and place. Texels the storage holds as they are given
/// ([`stored_as_given`]) go there in one call, from the application's rows at
/// their stride. Others are converted on the stack a block at a time: one row
/// of the layout's 4x4 tiles high, so that no tile is written by two calls
/// (but at the edges of the rectangle), and as many columns as the buffer
/// holds. `y` counts rows of the stack of layers, as every caller gives it on
/// a back end with [`backend::native_layered_textures`] (layer `k` starts at
/// row `k * lh`). False when the back end could not write a block; the ones
/// after it are not tried.
///
/// # Safety
/// As [`texture_write_rect`]; (x, y, w, h) lie inside one layer of the level.
#[allow(clippy::too_many_arguments)]
unsafe fn texture_write_rect_owned(
    c: &mut GlContext,
    ti: usize,
    level: u32,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    pixels: *const c_void,
    format: GLenum,
    type_: GLenum,
) -> bool {
    const TILE: u32 = 4;
    let sbpp = src_bpp(format, type_) as usize;
    let srow = src_row_bytes(c, w, format, type_);
    let t = &mut c.objs().textures[ti];
    t.cpu_wrote = true; /* a fresh upload does not pass settle_texture */
    note_depth_texels_written(t);
    let t = &c.objs_ref().textures[ti];
    let bpp = if t.bpp != 0 { u32::from(t.bpp) } else { RGBA8_BPP };
    let lh = level_size(t, level).1.max(1);
    let (layer, y) = (y / lh, y % lh);
    let b = owned_bind(t);
    let src = pixels as *const u8;
    let whole = TexelRect { level: level as u8, layer, x, y, w, h, ..Default::default() };
    if let (true, Ok(pitch)) = (stored_as_given(t, format, type_), u32::try_from(srow)) {
        // SAFETY: `src` holds h rows of w texels `srow` bytes apart (caller's
        // contract), and a texel given is one of the storage's.
        return hooks::write_texels(&b, &whole, src, pitch);
    }
    /* small: this runs on RTOS and kernel thread stacks */
    let mut block = [0u8; OWNED_ROW_MAX as usize * 16];
    /* columns of a block: whole tiles of as many rows as it can have */
    let cols = (block.len() as u32 / (h.clamp(1, TILE) * bpp)).min(OWNED_ROW_MAX) & !(TILE - 1);
    let mut j = 0u32;
    while j < h {
        let rows = (h - j).min(TILE - (y + j) % TILE);
        let mut i = 0u32;
        while i < w {
            let n = (w - i).min(cols - (x + i) % TILE);
            let pitch = n * bpp;
            let mut converted = true;
            for k in 0..rows {
                let at = src.add((j + k) as usize * srow + i as usize * sbpp);
                // SAFETY: n texels of the application's row j + k from texel i.
                converted &= convert_owned_row(t, &mut block[(k * pitch) as usize..], at, n, format, type_);
            }
            if converted {
                let r = TexelRect { x: x + i, y: y + j, w: n, h: rows, ..whole };
                // SAFETY: `block` holds the n converted texels of each row of `r`.
                if !hooks::write_texels(&b, &r, block.as_ptr(), pitch) {
                    return false;
                }
            }
            i += n;
        }
        j += rows;
    }
    true
}

fn swap_red_blue(texels: &mut [u8]) {
    for px in texels.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
}

/// B,G,R,X texels (an XRGB8888 image's) made R,G,B,A with alpha 1.
fn opaque_rgba(texels: &mut [u8]) {
    for px in texels.as_chunks_mut::<4>().0 {
        *px = [px[2], px[1], px[0], 0xff];
    }
}

/// Width/height of a level of t.
pub(crate) fn level_size(t: &GlTexture, level: u32) -> (u32, u32) {
    ((t.width >> level).max(1), (t.height >> level).max(1))
}

/// A level GL has (glTexStorage*, or a glTexImage* that fit its chain) but
/// the backend is not told of: a chain the backend cannot hold (storage that
/// could not grow), whose sub-images are checked and then dropped, as its
/// images are; or a level above 0 of a 3D grid,
/// which the store does hold ([`grid_level_held`]).
fn recorded_unheld(t: &GlTexture, level: GLint) -> bool {
    level as u32 >= t.levels as u32
        && level < 16
        && t.level_defined & (1u16 << level) != 0
        && t.level_bad & (1u16 << level) == 0
}

fn is_texture_format(f: GLenum) -> bool {
    matches!(f, GL_RGBA | GL_RGB | GL_LUMINANCE | GL_ALPHA | GL_LUMINANCE_ALPHA | GL_RED | GL_RG | GL_BGRA_EXT)
}

/// GL_MAX_3D_TEXTURE_SIZE, and the levels a 3D image may have (log2 + 1).
const MAX_3D_SIDE: GLsizei = 256;
const MAX_3D_LEVELS: GLint = 9;

/// The shape rules every glTex*Image2D-family call shares: a level in range,
/// a border of 0, a size in range, and square faces for a cube map. Returns
/// the GL error, or GL_NO_ERROR.
///
/// These come before the texture is looked up and before anything is
/// allocated, so a malformed call is reported as GL says whether or not the
/// rest of the call is something this core implements.
fn image_shape_error(target: GLenum, level: GLint, border: GLint, width: GLsizei, height: GLsizei) -> GLenum {
    if level < 0 || level >= CAP_MIP_LEVELS as GLint || border != 0 {
        return GL_INVALID_VALUE;
    }
    /* GL_MAX_TEXTURE_SIZE, and GL_MAX_CUBE_MAP_TEXTURE_SIZE for a face:
     * state.rs reports MAX_TEXTURE_SIZE for both. */
    if !(0..=MAX_TEXTURE_SIZE).contains(&width) || !(0..=MAX_TEXTURE_SIZE).contains(&height) {
        return GL_INVALID_VALUE;
    }
    if is_face_target(target) && width != height {
        return GL_INVALID_VALUE; /* a cube map face is square */
    }
    GL_NO_ERROR
}

/// GL_OES_texture_half_float's type and ES 3.0's are the same texels under two
/// names (0x8D61 and 0x140B). Everything that unpacks a half takes both: the
/// extension is advertised, and while only the ES 3.0 name was recognised a
/// GL_HALF_FLOAT_OES upload was accepted and then read as unsigned bytes --
/// a luminance-alpha pair of 1.0 and 0.5 landed as (0, 0, 0, 255).
fn is_half_float(type_: GLenum) -> bool {
    type_ == GL_HALF_FLOAT || type_ == GL_HALF_FLOAT_OES
}

/// The (format, type) pairs glTexImage2D/glTexSubImage2D can unpack (GL ES
/// 2.0 table 3.4 plus the ES 3.0 RED/RG and float uploads this core takes).
fn valid_format_type(format: GLenum, type_: GLenum) -> bool {
    /* ES 3.0 table 3.2's pairs of the integer, signed and packed formats
     * (never, under report-es2) */
    if es3_formats::transfer_pair_valid(format, type_) {
        return true;
    }
    match type_ {
        GL_UNSIGNED_BYTE => is_texture_format(format),
        GL_UNSIGNED_SHORT_5_6_5 => format == GL_RGB,
        GL_UNSIGNED_SHORT_4_4_4_4 | GL_UNSIGNED_SHORT_5_5_5_1 => format == GL_RGBA,
        /* GL_EXT_texture_format_BGRA8888 defines BGRA with UNSIGNED_BYTE and
         * nothing else: there is no half or float BGRA in it. */
        GL_HALF_FLOAT | GL_HALF_FLOAT_OES | GL_FLOAT => is_texture_format(format) && format != GL_BGRA_EXT,
        _ => false,
    }
}

/// Copy a w x h block of the bound framebuffer (window x, y; bottom-up) into
/// the level's (dx, dy), through glReadPixels one 64-texel chunk at a time.
/// `format` (the texture's) drops channels the framebuffer has and the
/// texture does not, as GL specifies for glCopyTex*Image2D. Pixels outside
/// the framebuffer come out as zero. An integer framebuffer is read as the
/// four 32-bit values glReadPixels gives (ES 3.0 table 3.15) and written as
/// an upload of them, so every value survives. False when a write failed, or a
/// read: the chunk that could not be read and those after it are not stored.
///
/// # Safety
/// (dx, dy, w, h) must lie inside the level's storage, which must be
/// [`texels_writable`].
unsafe fn texture_copy_from_fb(
    c: &mut GlContext,
    ti: usize,
    level: u32,
    lw: u32,
    dx: u32,
    dy: u32,
    x: GLint,
    y: GLint,
    w: u32,
    h: u32,
    format: GLenum,
) -> bool {
    /* One chunk at a time, but the GPU is made idle -- and the target brought
     * back into the CPU's view -- ONCE for the whole copy. Through
     * glReadPixels every chunk would submit the frame, wait for the fence and
     * walk the whole surface again: a screen-sized copy (Quick 3D's
     * SCREEN_TEXTURE, which custommaterial samples every frame) is hundreds
     * of rows, and that cost turned one frame into seconds. */
    const CHUNK: u32 = 1024;
    let mut px = [0u8; CHUNK as usize * 4];
    let mut ok = true;
    /* A 10/10/10/2 surface into a texture of the RGB10A2 class is copied as
     * the packed word, unchanged: through RGBA8 it would lose the low bits
     * (ES 3.0 4.3.2 reads it as UNSIGNED_INT_2_10_10_10_REV, table 3.2).
     * Into an RGBA8 texture the decode to bytes stays. */
    let exact = framebuffer::fb_target_format(c) == GLES_SURF_RGB10_A2
        && c.objs_ref().textures[ti].texfmt == GLES_TEXFMT_RGB10A2;
    /* An integer image (`es3_copy_compatible` paired it with an integer buffer of
     * its signedness); the upload drops the channels it lacks. */
    let ints = backend::gles_surf_int_layout(framebuffer::fb_target_format(c));
    let (read_format, type_) = match ints {
        Some(l) => (GL_RGBA_INTEGER, if l.signed { GL_INT } else { GL_UNSIGNED_INT }),
        None if exact => (GL_RGBA, GL_UNSIGNED_INT_2_10_10_10_REV),
        None => (GL_RGBA, GL_UNSIGNED_BYTE),
    };
    /* bytes a pixel of `px`, and the pixels it holds */
    let (pbytes, chunk) = if ints.is_some() { (16, CHUNK / 4) } else { (4, CHUNK) };
    /* (the classes are four-channel: nothing to drop here) */
    let format = if exact || ints.is_some() { GL_RGBA } else { format };

    /* Lost GPU work leaves the texture as it was, with no GL error: none in
     * ES 2.0/3.0 says it, and GL_OUT_OF_MEMORY (what `false` raises) would
     * be a false one. The backend counted it. */
    if !framebuffer::read_pixels_sync(c) {
        return true;
    }
    for j in 0..h {
        let mut x0 = 0u32;
        while x0 < w {
            let n = (w - x0).min(chunk);

            px[..n as usize * pbytes].fill(0);
            gl_trace!(glReadPixels); /* the C calls the entry point */
            // SAFETY: px holds chunk >= n pixels of pbytes and one row is read.
            let read = unsafe {
                framebuffer::read_pixels(
                    c,
                    x.wrapping_add(x0 as GLint),
                    y.wrapping_add(j as GLint),
                    n as GLsizei,
                    1,
                    read_format,
                    type_,
                    px.as_mut_ptr() as *mut c_void,
                    false, /* synced once for the whole copy */
                    1,     /* a GL-to-GL copy never sees the pack state */
                    0,
                )
            };
            if !read {
                return false;
            }
            for p in px[..n as usize * 4].as_chunks_mut::<4>().0 {
                match format {
                    GL_RGB => p[3] = 0xff,
                    GL_LUMINANCE => {
                        p[1] = p[0];
                        p[2] = p[0];
                        p[3] = 0xff;
                    }
                    GL_LUMINANCE_ALPHA => {
                        p[1] = p[0];
                        p[2] = p[0];
                    }
                    GL_ALPHA => {
                        p[0] = 0;
                        p[1] = 0;
                        p[2] = 0;
                    }
                    /* the channels an R or RG image lacks read 0, 0, 1
                     * (ES 3.0 table 3.11), whatever the read buffer had
                     * there: the RGBA8 store keeps them as such */
                    GL_RED | GL_R8 => {
                        p[1] = 0;
                        p[2] = 0;
                        p[3] = 0xff;
                    }
                    GL_RG | GL_RG8 => {
                        p[2] = 0;
                        p[3] = 0xff;
                    }
                    _ => {}
                }
            }
            ok &= texture_write_rect(
                c,
                ti,
                level,
                lw,
                dx + x0,
                dy + j,
                n,
                1,
                px.as_ptr() as *const c_void,
                read_format,
                type_,
            );
            x0 += chunk;
        }
    }
    ok
}

/// An ES 3.0 *_INTEGER format under ES 2.0 reporting: no such enum there,
/// so GL_INVALID_ENUM as before 2026-09-24 (ES 3.0 makes it a known enum).
fn es2_integer_format(format: GLenum) -> bool {
    crate::REPORT_ES2 && matches!(format, GL_RED_INTEGER | GL_RG_INTEGER | GL_RGB_INTEGER | GL_RGBA_INTEGER)
}

/// The format/type check of the unpacking calls: unknown enums are
/// GL_INVALID_ENUM, known ones in a combination the core does not unpack
/// GL_INVALID_OPERATION (ES 3.0 3.7.1 / table 3.2). Depth uploads: the
/// ES 3.0 pairs (the texels are not modelled: they read as black).
fn check_format_type(c: &mut GlContext, format: GLenum, type_: GLenum, func: &str) -> bool {
    if !is_pixel_format_enum(format) || !is_pixel_type_enum(type_) || es3_only_pixel_type(type_) {
        c.set_error(GL_INVALID_ENUM, func);
        return false;
    }
    let ok = match format {
        GL_DEPTH_COMPONENT => matches!(type_, GL_UNSIGNED_SHORT | GL_UNSIGNED_INT | GL_FLOAT),
        GL_DEPTH_STENCIL => matches!(type_, GL_UNSIGNED_INT_24_8 | GL_FLOAT_32_UNSIGNED_INT_24_8_REV),
        _ => valid_format_type(format, type_),
    };
    if !ok {
        c.set_error(GL_INVALID_OPERATION, func);
    }
    ok
}

/// The depth base format (GL_DEPTH_COMPONENT or GL_DEPTH_STENCIL) of a
/// glTexImage internal format, or None for a colour one.
fn depth_base_of(internalformat: GLenum) -> Option<GLenum> {
    match internalformat {
        GL_DEPTH_COMPONENT | GL_DEPTH_COMPONENT16 | GL_DEPTH_COMPONENT24 | GL_DEPTH_COMPONENT32F => {
            Some(GL_DEPTH_COMPONENT)
        }
        GL_DEPTH_STENCIL | GL_DEPTH24_STENCIL8 | GL_DEPTH32F_STENCIL8 => Some(GL_DEPTH_STENCIL),
        _ => None,
    }
}

/// Does the ES 2.0 surface take GL_DEPTH_COMPONENT24 as a glTexImage2D
/// internal format? Exactly while GL_EXTENSIONS names GL_OES_depth24,
/// GL_OES_depth_texture and GL_OES_required_internalformat: the last one's
/// table 3.4 lists DEPTH_COMPONENT24_OES for (DEPTH_COMPONENT, UNSIGNED_INT)
/// and for no other pair, its references kept while OES_depth24 is supported
/// and its depth rows while OES_depth_texture is, and dEQP-GLES2 reads the
/// three together the same way
/// (glsFboCompletenessTests.cpp s_oesDepth24SizedFormats, TEXTURE_VALID):
/// refusing it failed fbo.completeness.renderable.texture.{color0,depth,
/// stencil}.depth_component24 with GL_INVALID_VALUE on the Armadillo-X2
/// (tools/cts/log/2026-12-09-x2-gles2-6b7e19ee/). The texture is the
/// unsized GL_DEPTH_COMPONENT / GL_UNSIGNED_INT one: `sized_format` gives
/// both the same R32F texels, so every back end stores, attaches and
/// samples it as that one.
fn es2_depth24_texture_listed() -> bool {
    let listed = crate::gl::state::extension_listed;
    listed("GL_OES_depth24") && listed("GL_OES_depth_texture") && listed("GL_OES_required_internalformat")
}

/// The ES 2.0 surface's error of a glTexImage2D whose internal format or
/// `format` is a depth one (GL_NO_ERROR when it is fine), after
/// `check_format_type`. The ES 3.0 surface's rule is the pair check
/// ([`es3_image_check`]).
///
/// The internal format's base must be `format` (OES_packed_depth_stencil:
/// "INVALID_OPERATION is generated if the base internal format is
/// DEPTH_COMPONENT or DEPTH_STENCIL_OES and <format> is not"), and the two
/// extensions have rules of their own
/// (GL_OES_depth_texture, GL_OES_packed_depth_stencil): only GL_TEXTURE_2D
/// ("INVALID_OPERATION is generated if <target> is not TEXTURE_2D"), a
/// GL_DEPTH_COMPONENT image of GL_UNSIGNED_SHORT or GL_UNSIGNED_INT ("...
/// and <type> is not UNSIGNED_SHORT, or UNSIGNED_INT"), a GL_DEPTH_STENCIL one
/// of GL_UNSIGNED_INT_24_8, and of the sized names only those
/// GL_OES_required_internalformat gives these bases (GL_DEPTH_COMPONENT16,
/// GL_DEPTH24_STENCIL8, and GL_DEPTH_COMPONENT24 while the list names
/// GL_OES_depth24 too: [`es2_depth24_texture_listed`]). The float ones are
/// ES 3.0's, GL_INVALID_VALUE as the other ES 3.0-only sized names are.
fn depth_image_error(target: GLenum, internalformat: GLenum, format: GLenum, type_: GLenum) -> GLenum {
    let depth_format = matches!(format, GL_DEPTH_COMPONENT | GL_DEPTH_STENCIL);
    let base = depth_base_of(internalformat);
    if !crate::REPORT_ES2 || (!depth_format && base.is_none()) {
        return GL_NO_ERROR;
    }
    if matches!(internalformat, GL_DEPTH_COMPONENT32F | GL_DEPTH32F_STENCIL8)
        || (internalformat == GL_DEPTH_COMPONENT24 && !es2_depth24_texture_listed())
    {
        return GL_INVALID_VALUE;
    }
    if base != Some(format) {
        return GL_INVALID_OPERATION;
    }
    let type_ok = match format {
        /* OES_required_internalformat's table pairs DEPTH_COMPONENT24
         * with UNSIGNED_INT only */
        GL_DEPTH_COMPONENT if internalformat == GL_DEPTH_COMPONENT24 => type_ == GL_UNSIGNED_INT,
        GL_DEPTH_COMPONENT => matches!(type_, GL_UNSIGNED_SHORT | GL_UNSIGNED_INT),
        _ => type_ == GL_UNSIGNED_INT_24_8,
    };
    if !type_ok || target != GL_TEXTURE_2D {
        return GL_INVALID_OPERATION;
    }
    GL_NO_ERROR
}

/// glTexImage2D on the already fetched context (glCopyTexImage2D defines its
/// level through it; the callers trace glTexImage2D). False when the call
/// raised an error (whatever error was pending before).
///
/// # Safety
/// `pixels` is null or holds the image, as for glTexImage2D.
#[allow(clippy::too_many_arguments)]
unsafe fn tex_image_2d(
    c: &mut GlContext,
    target: GLenum,
    level: GLint,
    internalformat: GLint,
    width: GLsizei,
    height: GLsizei,
    border: GLint,
    format: GLenum,
    type_: GLenum,
    pixels: *const c_void,
) -> bool {
    const FUNC: &str = "glTexImage2D";

    if target != GL_TEXTURE_2D && !is_face_target(target) {
        c.set_error(GL_INVALID_ENUM, FUNC);
        return false;
    }
    /* the *_INTEGER formats are known enums; their pairing is checked below */
    if !is_pixel_format_enum(format) || es2_integer_format(format) {
        c.set_error(GL_INVALID_ENUM, FUNC);
        return false;
    }
    if !check_format_type(c, format, type_, FUNC) {
        return false;
    }
    let depth_err = depth_image_error(target, internalformat as GLenum, format, type_);
    if depth_err != GL_NO_ERROR {
        c.set_error(depth_err, FUNC);
        return false;
    }
    /* GL ES 2.0 3.7.1 tells three errors apart that are easy to confuse: an
     * internal format this GL does not name is GL_INVALID_VALUE, while an
     * unsized one that names a different base format than `format` is
     * GL_INVALID_OPERATION. (The ES 3.0 sized formats carry their own
     * pairing, which sized_format() resolved.) */
    let depth_fmt = format == GL_DEPTH_COMPONENT || format == GL_DEPTH_STENCIL;
    if !es3_image_check(c, internalformat as GLenum, format, type_, FUNC) {
        return false;
    }
    if !depth_fmt {
        /* An ES 2.0 surface names only the sized formats its extensions
         * legitimise: GL_OES_required_internalformat's RGBA8, RGB8, RGBA4,
         * RGB5_A1 and RGB565, and GL_EXT_texture_rg's R8 and RG8. The sRGB
         * and float names are ES 3.0's, and this GL claims neither
         * GL_EXT_sRGB (the sRGB class is ES 3.0's) nor GL_OES_texture_float
         * (GL_RGBA32F is stored as halves), so glTexImage2D does not take
         * them -- dEQP's fbo.completeness read a complete framebuffer built
         * on one as a texture format this GL does not have.
         *
         * Only here, in glTexImage2D's own argument check. `sized_format`
         * is shared with glTexStorage2D, an ES 3.0 entry point for which
         * these names are correct, and refusing them there breaks it. */
        if crate::REPORT_ES2
            && matches!(
                internalformat as GLenum,
                GL_SRGB8 | GL_SRGB8_ALPHA8 | GL_RGBA16F | GL_RGBA32F | GL_R16F | GL_R32F | GL_RG16F | GL_RG32F
            )
        {
            c.set_error(GL_INVALID_VALUE, FUNC);
            return false;
        }
        if sized_format(internalformat as GLenum).is_none() {
            c.set_error(GL_INVALID_VALUE, FUNC);
            return false;
        }
        if is_texture_format(internalformat as GLenum) && internalformat as GLenum != format {
            c.set_error(GL_INVALID_OPERATION, FUNC);
            return false;
        }
    }
    let shape_err = image_shape_error(target, level, border, width, height);
    if shape_err != GL_NO_ERROR {
        c.set_error(shape_err, FUNC);
        return false;
    }
    let Some(ti) = active_texture(c, target) else {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return false;
    };
    if c.objs().textures[ti].immutable {
        c.set_error(GL_INVALID_OPERATION, FUNC); /* ES 3.0 3.8.4 */
        return false;
    }
    /* a pending clear is of the storage as it is now: drawn after this call
     * gave the texture new storage, it would clear the upload */
    flush_clear_into(c, ti);
    note_target_use(c, ti);
    /* level 0 is there and of this internal format, before this call */
    let as_level_0 =
        c.objs_ref().textures[ti].level_defined & 1 != 0 && same_format_as_level_0(c, ti, internalformat as GLenum);
    note_level_format(c, ti, level as u32, internalformat as GLenum);
    let t = &mut c.objs().textures[ti];
    let layers: u32 = if is_face_target(target) { 6 } else { 1 };
    let face = face_of(target);
    let mut fresh = false;
    let es3_idx = if depth_fmt { 0 } else { es3_index(internalformat as GLenum) };

    if level == 0 {
        /* A cube map's six faces are specified one call each: the first
         * lays out the whole (stacked) storage, the others find it. */
        let texfmt = texfmt_of(internalformat, t.render_wide);
        let mut differs = t.layers as u32 != layers
            || t.width != width as u32
            || t.height != height as u32
            || !t.has_image()
            || t.block_bytes != 0
            || t.texfmt != texfmt
            || t.es3_fmt != es3_idx
            || t.format != format
            /* a cube map's faces have one sized format (ES 3.0 3.8.13) */
            || (layers == 6 && t.level_defined & 1 != 0 && !as_level_0);
        /* an EGLImage's storage is left to its siblings: a cube map takes
         * its other faces and levels along */
        if t.external && !differs && is_face_target(target) && !t.mem.cpu.is_null() {
            if !cube_leaves_image(c, ti) {
                c.set_error(GL_OUT_OF_MEMORY, FUNC);
                return false;
            }
            fresh = true;
        } else if t.external {
            differs = true;
        }
        let t = &mut c.objs().textures[ti];
        /* Level 0 of the same size and format keeps the layout and the
         * levels above it, a 2D texture's as a cube face's. Laying it out
         * again dropped them: dEQP (glu::TextureCube) uploads each face's
         * whole chain before the next, so +X's level 0 came after -X's
         * levels 1.. (AM62P texture.filtering.cube.*_mipmap_*, 36, fixed in
         * 652000b4), and texture.specification.random_teximage2d uploads 2D
         * levels in random order (AM62P 11 on Linux; fixed 2026-09-24).
         * A 2D level 0 still gets fresh storage while a kick samples the old
         * texels, rather than waiting for it, when no level above 0 is
         * defined. With one, the storage is kept and the upload settles it
         * as a cube face's does (settle_texture): each level is its own
         * image (ES 3.0 3.8.14), and what a busy texture keeps must not
         * depend on GPU timing. */
        if differs || (!is_face_target(target) && t.level_defined & !1 == 0 && backend::kick_pending(t.last_use)) {
            /* levels uploaded before any level 0 survive a level 0 that
             * shows the chain is another shape (relayout_keeping_levels), but
             * not one of another ES 3.0 format with the same texels
             * (GL_RGB10_A2 held as RGBA8 before GL_RGBA8): it would read complete */
            let relayout =
                t.level_defined & 1 == 0 && !t.mem.impl_.is_null() && t.format == format && t.es3_fmt == es3_idx;
            let (rw, rh, chain) = (width as u32, height as u32, NpotChain::from(false, false));
            /* the kept levels are read on the CPU: after the renders into them */
            let mut unwritten = false;
            if relayout && relayout_choice(t, rw, rh, layers, texfmt, chain).is_some_and(|(_, keeps)| keeps != 0) {
                unwritten = texels_unwritten(c, ti);
                if !settle_for_read(c, ti) {
                    c.set_error(GL_OUT_OF_MEMORY, FUNC);
                    return false;
                }
            }
            let t = &mut c.objs().textures[ti];
            let before = t.mem;
            /* When the storage survives a re-layout, so do the OTHER faces'
             * texels, and their record must survive with them: an
             * application refreshing one face of a dynamic environment map
             * every frame would otherwise make its own cube map incomplete.
             * Storage that was laid out again is cleared, so there the
             * record goes too. So does a face
             * of another size or format, whether or not the storage was
             * reused: the faces specified before it no longer match, and the
             * cube map is incomplete until they are specified again (dEQP
             * texture.completeness.cube.npot_size_level_0_pos_x and
             * format_mismatch_rgba_rgb_level_0_neg_z read a complete cube
             * when a reused allocation kept the record, and an RGB face over
             * RGBA storage was no difference at all). */
            let had_faces = t.faces_set;
            let ok = if relayout {
                relayout_keeping_levels(t, rw, rh, layers, texfmt, chain, unwritten)
            } else if defers_storage(target, format, texfmt, width as u32, height as u32, pixels) {
                /* a shadow map: laid out, its storage left to ensure_storage */
                t.format = format; /* the layout asks whether it is depth (owned_or) */
                texture_alloc_storage_deferred(t, width as u32, height as u32, texfmt) == 0
            } else {
                t.format = format; /* the layout asks whether it is depth (owned_or) */
                texture_alloc_storage(t, width as u32, height as u32, layers, texfmt) == 0
            };
            if !ok {
                c.set_error(GL_OUT_OF_MEMORY, FUNC);
                return false;
            }
            fresh = t.mem.gpu != before.gpu || t.mem.impl_ != before.impl_;
            t.faces_set = if fresh || differs { 0 } else { had_faces };
        }
        let t = &mut c.objs().textures[ti];
        t.format = format;
        t.type_ = type_;
        t.decoded_from = 0;
        t.es3_fmt = es3_idx;
        t.rgba32f = is_rgba32f(internalformat as GLenum);
        t.unsized_depth = is_unsized_depth(internalformat as GLenum);
        t.depth_bits = sized_depth_bits(internalformat as GLenum);
        /* kept storage: level 0 is (again) specified and fits */
        t.level_defined |= 1;
        t.level_bad &= !u16::from(width != 0 && height != 0);
        if is_face_target(target) {
            t.faces_set |= 1u8 << face;
        }
        if !as_level_0 {
            judge_levels_by_level_0(c, ti);
        }
    } else {
        /* A mip level. ES 2.0 3.7.1 has ONE error for it: without
         * GL_OES_texture_npot, a level above 0 that is not a power of two
         * (NPOT_RESTRICTED, which no build is any more: dEQP
         * texture.completeness.2d.npot_size expects GL_NO_ERROR when the
         * extension is listed). A level that
         * does not fit the chain the base level laid out is no error in
         * either version: it is recorded, gets no storage, and leaves the
         * texture incomplete while it stands (3.7.10 / ES 3.0 3.8.13). Until
         * 2026-09-24 it was GL_INVALID_VALUE, which failed dEQP's
         * not_positive_level_0 (levels after a 0x0 level 0) and extra_level
         * (a 1x1 past the chain's last, which 3.7.10 ignores) on the error
         * alone. */
        if NPOT_RESTRICTED && (!is_pot(width as u32) || !is_pot(height as u32)) {
            c.set_error(GL_INVALID_VALUE, FUNC);
            return false;
        }
        let bit = 1u16 << (level as u32).min(15);
        /* A 2D level before any level 0: the chain it belongs to is the one
         * whose level 0 is this image doubled `level` times, so that is laid
         * out now and level 0 stays unspecified (the texture incomplete)
         * until it comes. Held nowhere until 2026-09-24, so a level uploaded
         * before level 0 was lost (dEQP texture.specification.
         * random_teximage2d uploads levels in random order). A 1-texel side
         * could be any level-0 size; the later level 0 lays the chain out
         * again if it disagrees. So could an odd one (13 is level 1 of 26 and
         * of 27): a non-power-of-two chain is laid out whole here, as the
         * level has its place in no other, and the texels wait in it. One
         * level was laid out until 2027-01-02, and such a level was dropped
         * and marked bad (issue #24, tests/gc_npot_level_first.rs). */
        let (w0, h0) = ((width as u32) << level, (height as u32) << level);
        /* a cube face the same: dEQP's random_teximage2d.cube_* start with a
         * level above 0 of some face (AM62P cube_1/2/8 at 33a24bd7) */
        if (target == GL_TEXTURE_2D || is_face_target(target))
            && !t.has_image()
            && t.level_defined & 1 == 0
            && width > 0
            && height > 0
            && w0 <= MAX_TEXTURE_SIZE as u32
            && h0 <= MAX_TEXTURE_SIZE as u32
        {
            t.format = format; /* the layout asks whether it is depth (owned_or) */
            let texfmt = texfmt_of(internalformat, t.render_wide);
            if texture_alloc_storage_ex(t, w0, h0, layers, texfmt, false, true) != 0 {
                c.set_error(GL_OUT_OF_MEMORY, FUNC);
                return false;
            }
            fresh = true;
            t.level_defined = 0;
            t.format = format;
            t.type_ = type_;
            t.decoded_from = 0;
            t.es3_fmt = es3_idx;
            t.rgba32f = is_rgba32f(internalformat as GLenum);
            t.unsized_depth = is_unsized_depth(internalformat as GLenum);
            t.depth_bits = sized_depth_bits(internalformat as GLenum);
        }
        /* a later level before level 0 that does not fit the chain the first
         * one implied: the chain is the one THIS level implies, and the
         * levels that fit it too are kept (relayout_keeping_levels) */
        let (lw, lh) = level_size(t, level as u32);
        if (target == GL_TEXTURE_2D || is_face_target(target))
            && !t.mem.impl_.is_null()
            && t.level_defined & 1 == 0
            && t.block_bytes == 0
            && t.format == format
            && (level as u32 >= t.chain_levels as u32 || (width as u32, height as u32) != (lw, lh))
            && width > 0
            && height > 0
            && w0 <= MAX_TEXTURE_SIZE as u32
            && h0 <= MAX_TEXTURE_SIZE as u32
        {
            let texfmt = texfmt_of(internalformat, t.render_wide);
            let chain = NpotChain::whole(t.target, w0, h0, layers);
            let mut unwritten = false;
            if relayout_choice(t, w0, h0, layers, texfmt, chain).is_some_and(|(_, keeps)| keeps != 0) {
                unwritten = texels_unwritten(c, ti);
                if !settle_for_read(c, ti) {
                    c.set_error(GL_OUT_OF_MEMORY, FUNC);
                    return false;
                }
            }
            let t = &mut c.objs().textures[ti];
            if !relayout_keeping_levels(t, w0, h0, layers, texfmt, chain, unwritten) {
                c.set_error(GL_OUT_OF_MEMORY, FUNC);
                return false;
            }
            fresh = true;
        }
        let t = &mut c.objs().textures[ti];
        /* Every level of a complete texture has level 0's internal format (ES
         * 3.0 3.8.13), by its name: GL_RGBA4 beside GL_RGBA8 is the same
         * storage and another format. An EGLImage names none, and a level 0
         * still to come is compared when it does (judge_levels_by_level_0). */
        let same_format =
            format == t.format && es3_idx == t.es3_fmt && (as_level_0 || t.external || t.level_defined & 1 == 0);
        /* A level of a non-power-of-two image's chain, at that level's size
         * (GL_OES_texture_npot; ES 3.0): the store has one level of such an
         * image and lays the chain out now where the backend holds one
         * (grow_npot_chain), after the kicks using the texture. One of
         * another format is an image too and has its place there; over
         * texels decoded from blocks it is held nowhere. */
        let npot_level = t.level_defined & 1 != 0
            && t.level_bad & 1 == 0
            && t.chain_levels == 1
            && !(is_pot(t.width) && is_pot(t.height))
            && (level as u32) < u32::from(context::gl_mip_levels(t.width, t.height))
            && (width as u32, height as u32) == level_size(t, level as u32)
            && (same_format || t.decoded_from == 0);
        if npot_level && (npot_mip_chains(t.layers as u32) || packed_stack(t)) {
            let unwritten = texels_unwritten(c, ti);
            if !settle_for_read(c, ti) {
                c.set_error(GL_OUT_OF_MEMORY, FUNC);
                return false;
            }
            let mut oom = false;
            fresh = grow_npot_chain(&mut c.objs().textures[ti], unwritten, &mut oom);
            if oom {
                c.set_error(GL_OUT_OF_MEMORY, FUNC);
                return false;
            }
        }
        let t = &mut c.objs().textures[ti];
        let (lw, lh) = level_size(t, level as u32);
        /* GL's level, which a backend that keeps one level of a NPOT image
         * (a compressed or external one, or storage that could not grow) cannot hold: recorded as there, its
         * texels dropped, so the chain is complete and samples its base, as
         * after glGenerateMipmap. */
        if npot_level && t.chain_levels == 1 {
            record_image_level(t, level as u32, face, same_format);
            return true;
        }
        /* a level of another format over a compressed chain: held nowhere */
        if t.block_bytes != 0 {
            t.level_defined |= bit;
            t.level_bad |= bit;
            return true;
        }
        if level as u32 >= t.chain_levels as u32 || width as u32 != lw || height as u32 != lh {
            /* past a chain that ran down to 1x1: 3.7.10 ignores such a level;
             * NOT past a one-level NPOT chain, whose levels are real: one of
             * another size or format than GL's chain is recorded, so the
             * texture reads incomplete (the right one was taken above) */
            let past_the_chain =
                level as u32 >= t.chain_levels as u32 && (lw, lh) == (1, 1) && (width, height) == (1, 1);
            if !past_the_chain {
                t.level_defined |= bit;
                t.level_bad |= bit;
                if let Some(f) = t.level_faces.get_mut(level as usize) {
                    *f &= !(1u8 << face);
                }
            }
            return true;
        }
        record_image_level(t, level as u32, face, same_format);
        if level as u32 + 1 > t.levels as u32 {
            t.levels = (level + 1) as u8;
        }
        if (t.levels_written as u32) < level as u32 + 1 {
            t.levels_written = (level + 1) as u8;
        }
    }

    end_target_use(c, ti);
    let t = &c.objs_ref().textures[ti]; /* the level's branch may have laid it out again */
    if pixels.is_null() || width == 0 || height == 0 || !t.has_image() {
        return true; /* storage allocated, cleared, kept or deferred */
    }
    if !texels_writable(t) {
        c.set_error(GL_INVALID_OPERATION, FUNC); /* a level of an RGB565 image */
        return false;
    }
    /* texels written in place: storage kept from before may still be in use
     * (settle_texture also allocates a deferred store; so does
     * ensure_storage for one laid out fresh) */
    if (!fresh && !settle_texture(c, ti)) || !ensure_storage(&mut c.objs().textures[ti]) {
        c.set_error(GL_OUT_OF_MEMORY, FUNC);
        return false;
    }
    let t = &c.objs_ref().textures[ti];
    let y = if face != 0 { face * ((t.height >> level).max(1)) } else { 0 };
    if !texture_write_rect(c, ti, level as u32, width as u32, 0, y, width as u32, height as u32, pixels, format, type_)
    {
        c.set_error(GL_OUT_OF_MEMORY, FUNC); /* the platform failed the upload */
        return false;
    }
    note_uploaded(c, ti, level as u32, 0, y, width as u32, height as u32, pixels, format, type_);
    true
}

#[no_mangle]
pub unsafe extern "C" fn glTexImage2D(
    target: GLenum,
    level: GLint,
    internalformat: GLint,
    width: GLsizei,
    height: GLsizei,
    border: GLint,
    format: GLenum,
    type_: GLenum,
    pixels: *const c_void,
) {
    gl_trace!(glTexImage2D);
    let Some(c) = context::current() else { return };
    /* With PIXEL_UNPACK_BUFFER bound, `pixels` is an offset into that buffer
     * rather than a client address (ES 3.0 3.7.1). */
    let Some(pixels) = unpack_source(c, pixels, width, height, 1, format, type_, "glTexImage2D") else {
        return;
    };
    tex_image_2d(c, target, level, internalformat, width, height, border, format, type_, pixels);
}

#[no_mangle]
pub unsafe extern "C" fn glTexSubImage2D(
    target: GLenum,
    level: GLint,
    xoffset: GLint,
    yoffset: GLint,
    width: GLsizei,
    height: GLsizei,
    format: GLenum,
    type_: GLenum,
    pixels: *const c_void,
) {
    const FUNC: &str = "glTexSubImage2D";
    gl_trace!(glTexSubImage2D);
    let Some(c) = context::current() else { return };
    /* With PIXEL_UNPACK_BUFFER bound, `pixels` is an offset into that buffer
     * rather than a client address (ES 3.0 3.7.1). */
    let Some(pixels) = unpack_source(c, pixels, width, height, 1, format, type_, "glTexSubImage2D") else {
        return;
    };

    if target != GL_TEXTURE_2D && !is_face_target(target) {
        c.set_error(GL_INVALID_ENUM, FUNC);
        return;
    }
    /* an ES 3.0 *_INTEGER format is a known enum: the pairing it is in
     * is GL_INVALID_OPERATION (check_format_type), not GL_INVALID_ENUM
     * (dEQP-GLES3 negative_api.texture.texsubimage2d/3d) */
    /* A depth image is ES 3.0's (table 3.2), and on the ES 2.0 surface
     * GL_OES_depth_texture's and GL_OES_packed_depth_stencil's: where those
     * are not claimed (state::DEPTH_TEXTURE_EXTENSIONS) it is not a format
     * this call takes. On the ES 3.0 surface it was refused too until
     * 2026-09-26, and dEQP-GLES3 texture.specification texsubimage2d_depth /
     * texstorage2d (depth) failed on it. */
    let depth_format = matches!(format, GL_DEPTH_COMPONENT | GL_DEPTH_STENCIL);
    if !is_pixel_format_enum(format)
        || (crate::REPORT_ES2 && !super::state::DEPTH_TEXTURE_EXTENSIONS && depth_format)
        || es2_integer_format(format)
    {
        c.set_error(GL_INVALID_ENUM, FUNC);
        return;
    }
    if !check_format_type(c, format, type_, FUNC) {
        return;
    }
    /* the extensions' types on the ES 2.0 surface (depth_image_error) */
    if crate::REPORT_ES2
        && depth_format
        && !matches!(
            (format, type_),
            (GL_DEPTH_COMPONENT, GL_UNSIGNED_SHORT | GL_UNSIGNED_INT) | (GL_DEPTH_STENCIL, GL_UNSIGNED_INT_24_8)
        )
    {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    if level < 0 || level >= CAP_MIP_LEVELS as GLint || width < 0 || height < 0 || xoffset < 0 || yoffset < 0 {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    let ti = active_texture(c, target).filter(|&ti| {
        let t = &c.objs_ref().textures[ti];
        texels_writable(t)
            && t.decoded_from == 0 /* a compressed image: only its own sub-image call */
            && ((level as u32) < t.levels as u32 || recorded_unheld(t, level))
    });
    let Some(ti) = ti else {
        /* no storage at that level, or storage the converters cannot write
         * (compressed, an RGB565 image) */
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    };
    if !es3_sub_image_check(c, ti, level as u32, format, type_, FUNC) {
        return;
    }
    /* A depth image goes into a texture of that depth format, and nothing
     * else does (ES 3.0.6 3.8.5: the format must match the texture's base
     * format; OES_packed_depth_stencil the same): written as the other kind,
     * the texels became floats in an RGBA8 store or bytes in an R32F one. */
    let tex_format = c.objs_ref().textures[ti].format;
    /* (on the ES 3.0 surface es3_sub_image_check has said so, by the level's
     * own format, which may not be the texture's) */
    if crate::REPORT_ES2
        && (depth_format || matches!(tex_format, GL_DEPTH_COMPONENT | GL_DEPTH_STENCIL))
        && format != tex_format
    {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    let (lw, lh) = level_size(&c.objs_ref().textures[ti], level as u32);
    if xoffset as u32 + width as u32 > lw || yoffset as u32 + height as u32 > lh {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    if pixels.is_null() || width == 0 || height == 0 || recorded_unheld(&c.objs_ref().textures[ti], level) {
        return;
    }
    if !settle_texture(c, ti) {
        c.set_error(GL_OUT_OF_MEMORY, FUNC);
        return;
    }
    let ok = texture_write_rect(
        c,
        ti,
        level as u32,
        lw,
        xoffset as u32,
        (yoffset as u32).wrapping_add(face_of(target).wrapping_mul(lh)),
        width as u32,
        height as u32,
        pixels,
        format,
        type_,
    );
    if !ok {
        c.set_error(GL_OUT_OF_MEMORY, FUNC); /* the platform failed the upload */
        return;
    }
    note_level_written(&mut c.objs().textures[ti], level);
    note_uploaded(
        c,
        ti,
        level as u32,
        xoffset as u32,
        yoffset as u32,
        width as u32,
        height as u32,
        pixels,
        format,
        type_,
    );
}

/// A level the application just put texels in may be sampled (see
/// `GlTexture::levels_written`).
///
/// Upstream marks this in glTexImage2D/3D, glGenerateMipmap and the FBO
/// attachment only, which loses every level of an immutable (glTexStorage*)
/// texture but the base: its levels can only be filled by glTexSubImage*.
fn note_level_written(t: &mut GlTexture, level: GLint) {
    if level >= 0 && (t.levels_written as GLint) < level + 1 {
        t.levels_written = (level + 1) as u8;
    }
}

#[no_mangle]
pub unsafe extern "C" fn glCopyTexImage2D(
    target: GLenum,
    level: GLint,
    internalformat: GLenum,
    x: GLint,
    y: GLint,
    width: GLsizei,
    height: GLsizei,
    border: GLint,
) {
    const FUNC: &str = "glCopyTexImage2D";
    /* the READ framebuffer when it is not the draw one (ES 3.0 4.4.1) */
    if let Some(c) = context::current() {
        if super::framebuffer::as_read(c, || unsafe {
            glCopyTexImage2D(target, level, internalformat, x, y, width, height, border)
        })
        .is_some()
        {
            return;
        }
    }
    /* the read framebuffer's glReadBuffer attachment */
    if let Some(c) = context::current() {
        if super::framebuffer::as_read_attachment(c, || unsafe {
            glCopyTexImage2D(target, level, internalformat, x, y, width, height, border)
        })
        .is_some()
        {
            return;
        }
    }
    gl_trace!(glCopyTexImage2D);
    let Some(c) = context::current() else { return };
    /* ES 3.0 3.8.5: a read framebuffer with a sample buffer */
    if read_has_samples(c) {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }

    if target != GL_TEXTURE_2D && !is_face_target(target) {
        c.set_error(GL_INVALID_ENUM, FUNC);
        return;
    }
    /* ES 3.0 3.8.5 takes the sized names too (GL_RGBA8; dEQP
     * negative_api.texture.copyteximage2d_incomplete_framebuffer), and a
     * depth or stencil one is GL_INVALID_OPERATION there (no colour to
     * copy); ES 2.0 3.7.2 has no such name at all, GL_INVALID_ENUM. */
    if matches!(
        internalformat,
        GL_DEPTH_COMPONENT
            | GL_DEPTH_STENCIL
            | GL_DEPTH_COMPONENT16
            | GL_DEPTH_COMPONENT24
            | GL_DEPTH_COMPONENT32F
            | GL_DEPTH24_STENCIL8
            | GL_DEPTH32F_STENCIL8
            | GL_STENCIL_INDEX8
    ) {
        c.set_error(if crate::REPORT_ES2 { GL_INVALID_ENUM } else { GL_INVALID_OPERATION }, FUNC);
        return;
    }
    if let Some((_, e)) = es3_formats::find(internalformat) {
        if es3_storage_or_refuse(c, e, FUNC).is_none() {
            return;
        }
    }
    let Some((copy_format, copy_type, _)) = sized_format(internalformat) else {
        c.set_error(GL_INVALID_ENUM, FUNC);
        return;
    };
    let shape_err = image_shape_error(target, level, border, width, height);
    if shape_err != GL_NO_ERROR {
        c.set_error(shape_err, FUNC);
        return;
    }
    if !framebuffer::fb_target_ok(c) {
        c.set_error(GL_INVALID_FRAMEBUFFER_OPERATION, FUNC);
        return;
    }
    /* before the level is defined: a refused copy changes nothing (ES 3.0 2.5) */
    if !es3_copy_compatible(c, internalformat) {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    /* define the level as glTexImage2D(level, w, h, NULL) would ... */
    gl_trace!(glTexImage2D);
    let defined = tex_image_2d(
        c,
        target,
        level,
        internalformat as GLint,
        width,
        height,
        0,
        copy_format,
        copy_type,
        core::ptr::null(),
    );
    /* (an error an earlier call left pending does not stop the copy) */
    if !defined {
        return;
    }
    let Some(ti) = active_texture(c, target) else { return };
    if c.objs().textures[ti].mem.impl_.is_null() || width == 0 || height == 0 {
        return;
    }
    /* the level tex_image_2d just defined is writable (it checked); a kick
     * may still be reading the storage it kept */
    if !settle_texture(c, ti) {
        c.set_error(GL_OUT_OF_MEMORY, FUNC);
        return;
    }
    /* ... then fill it from the framebuffer. A cube map keeps its six faces
     * stacked, so the face's rows start at face * the level's height. */
    let (lw, lh) = level_size(&c.objs_ref().textures[ti], level as u32);
    let dy = face_of(target) * lh;
    if !texture_copy_from_fb(c, ti, level as u32, lw, 0, dy, x, y, width as u32, height as u32, internalformat) {
        c.set_error(GL_OUT_OF_MEMORY, FUNC);
    }
}

#[no_mangle]
pub unsafe extern "C" fn glCopyTexSubImage2D(
    target: GLenum,
    level: GLint,
    xoffset: GLint,
    yoffset: GLint,
    x: GLint,
    y: GLint,
    width: GLsizei,
    height: GLsizei,
) {
    const FUNC: &str = "glCopyTexSubImage2D";
    /* the READ framebuffer when it is not the draw one (ES 3.0 4.4.1) */
    if let Some(c) = context::current() {
        if super::framebuffer::as_read(c, || unsafe {
            glCopyTexSubImage2D(target, level, xoffset, yoffset, x, y, width, height)
        })
        .is_some()
        {
            return;
        }
    }
    /* the read framebuffer's glReadBuffer attachment */
    if let Some(c) = context::current() {
        if super::framebuffer::as_read_attachment(c, || unsafe {
            glCopyTexSubImage2D(target, level, xoffset, yoffset, x, y, width, height)
        })
        .is_some()
        {
            return;
        }
    }
    gl_trace!(glCopyTexSubImage2D);
    let Some(c) = context::current() else { return };
    /* ES 3.0 3.8.5: a read framebuffer with a sample buffer */
    if read_has_samples(c) {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }

    if target != GL_TEXTURE_2D && !is_face_target(target) {
        c.set_error(GL_INVALID_ENUM, FUNC);
        return;
    }
    if level < 0 || level >= CAP_MIP_LEVELS as GLint || width < 0 || height < 0 || xoffset < 0 || yoffset < 0 {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    /* Reading from an incomplete framebuffer is checked before the texture:
     * GL_INVALID_FRAMEBUFFER_OPERATION outranks whatever is bound (ES 2.0
     * 4.4.5), and dEQP asks for it with no texture at all. */
    if !framebuffer::fb_target_ok(c) {
        c.set_error(GL_INVALID_FRAMEBUFFER_OPERATION, FUNC);
        return;
    }
    let ti = active_texture(c, target).filter(|&ti| {
        let t = &c.objs_ref().textures[ti];
        texels_writable(t) && t.decoded_from == 0 && (level as u32) < t.levels as u32
    });
    let Some(ti) = ti else {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    };
    if !es3_copy_compatible(c, level_internalformat(c, ti, level as u32)) {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    let (lw, lh) = level_size(&c.objs_ref().textures[ti], level as u32);
    if xoffset as u32 + width as u32 > lw || yoffset as u32 + height as u32 > lh {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    if width == 0 || height == 0 {
        return;
    }
    if !settle_texture(c, ti) {
        c.set_error(GL_OUT_OF_MEMORY, FUNC);
        return;
    }
    let format = match c.objs().textures[ti].format {
        0 => GL_RGBA,
        f => f,
    };
    /* the face's rows start at face * the level's height (stacked faces) */
    let ok = texture_copy_from_fb(
        c,
        ti,
        level as u32,
        lw,
        xoffset as u32,
        yoffset as u32 + face_of(target) * lh,
        x,
        y,
        width as u32,
        height as u32,
        format,
    );
    if !ok {
        c.set_error(GL_OUT_OF_MEMORY, FUNC);
        return;
    }
    note_level_written(&mut c.objs().textures[ti], level);
}

/* ---- compressed textures: ETC1 / ETC2, decoded by the GPU ------------------
 * There are two block layouts, and the backend says which one it reads
 * (`YakoglBackend::compressed_blocks_in_rows`).
 *
 * The PowerVR TPU wants the twiddled 2D layout: the 4x4 blocks of a
 * power-of-two block grid in Morton order with the y bit in the lower
 * position and the longer dimension's spare bits above (its "TwiddleUV"
 * order). The Vivante GC7000 wants plain raster rows of blocks -- ceil(w/4)
 * of them per row, no padding -- with the row pitch in its descriptor.
 *
 * The storage holds GL's whole chain, level-major: level l starts at
 * `level_off[l]` (on the backend's `mip_level_align` boundary) and holds
 * `layers` faces back to back, each its own block grid of (w >> l) x
 * (h >> l) texels -- the layout the GC7000's descriptor walks
 * (vivante/texture.rs build_descriptor). `block_w`/`block_h` are level 0's
 * grid of one face. The PowerVR backend samples level 0 only. */

/// True when the blocks lie in raster rows rather than the twiddled grid.
fn blocks_in_rows() -> bool {
    backend::compressed_blocks_in_rows()
}

/// (GLES_TEXFMT_*, bytes per block) of a compressed internal format the
/// storage has a class for, whether or not this build stores it
/// ([`stored_compressed_format`] says that).
fn compressed_format_info(internalformat: GLenum) -> Option<(u8, u8)> {
    match internalformat {
        /* ETC1 blocks are ETC2 blocks */
        GL_ETC1_RGB8_OES | GL_COMPRESSED_RGB8_ETC2 => Some((GLES_TEXFMT_ETC2_RGB, 8)),
        GL_COMPRESSED_RGBA8_ETC2_EAC => Some((GLES_TEXFMT_ETC2_RGBA, 16)),
        /* the same blocks, sampled through the sRGB decode */
        GL_COMPRESSED_SRGB8_ETC2 => Some((GLES_TEXFMT_ETC2_SRGB_RGB, 8)),
        GL_COMPRESSED_SRGB8_ALPHA8_ETC2_EAC => Some((GLES_TEXFMT_ETC2_SRGB_RGBA, 16)),
        _ => None,
    }
}

/// Every compressed internal format [`compressed_format_info`] or
/// [`decoded_format`] has a class for, in the order GL_COMPRESSED_TEXTURE_FORMATS lists the stored ones.
pub(crate) const COMPRESSED_FORMATS: [GLenum; 11] = [
    GL_ETC1_RGB8_OES,
    GL_COMPRESSED_RGB8_ETC2,
    GL_COMPRESSED_RGBA8_ETC2_EAC,
    GL_COMPRESSED_SRGB8_ETC2,
    GL_COMPRESSED_SRGB8_ALPHA8_ETC2_EAC,
    /* the six the GL core decodes at upload (`decoded_format`) */
    GL_COMPRESSED_R11_EAC,
    GL_COMPRESSED_SIGNED_R11_EAC,
    GL_COMPRESSED_RG11_EAC,
    GL_COMPRESSED_SIGNED_RG11_EAC,
    GL_COMPRESSED_RGB8_PUNCHTHROUGH_ALPHA1_ETC2,
    GL_COMPRESSED_SRGB8_PUNCHTHROUGH_ALPHA1_ETC2,
];

/// [`compressed_format_info`] of a format this build stores, None for one
/// it does not. The linear ETC2 classes are stored everywhere. The sRGB
/// ones only in an ES 3.0 report (ES 2.0 has no sRGB format) and where the
/// back end samples them ([`backend::sampled_texfmts`]: the PowerVR, whose
/// TPU decodes the ETC2 blocks with its gamma bit, docs/es3/srgb.md 4.3, and
/// the GC7000UL, the ETC2 block format with SAMP_CTRL1's SRGB,
/// docs/es3/gc-formats.md).
/// glCompressedTex*Image and GL_COMPRESSED_TEXTURE_FORMATS both ask here, so
/// the list names exactly the formats an upload accepts.
pub(crate) fn stored_compressed_format(internalformat: GLenum) -> Option<(u8, u8)> {
    let (fmt, bb) = compressed_format_info(internalformat)?;
    let srgb = matches!(fmt, GLES_TEXFMT_ETC2_SRGB_RGB | GLES_TEXFMT_ETC2_SRGB_RGBA);
    if srgb && (crate::REPORT_ES2 || backend::sampled_texfmts() & backend::gles_texfmt_bit(fmt) == 0) {
        return None;
    }
    Some((fmt, bb))
}

/// The compressed internal formats this build stores
/// (GL_COMPRESSED_TEXTURE_FORMATS), written into `out`; returns how many.
pub(crate) fn stored_compressed_formats(out: &mut [GLint]) -> usize {
    let mut n = 0;
    for f in COMPRESSED_FORMATS
        .iter()
        .copied()
        .filter(|&f| stored_compressed_format(f).is_some() || stored_decoded_format(f).is_some())
    {
        if let Some(slot) = out.get_mut(n) {
            *slot = f as GLint;
        }
        n += 1;
    }
    n
}

fn npot2_u32(v: u32) -> u32 {
    let mut p: u32 = 1;

    while p < v {
        p <<= 1;
    }
    p
}

/// The block grid one face of a w x h level is held in: the one place a
/// level's pitch (grid width x block bytes) and size are decided, for the
/// layout and for the writes. The twiddled order interleaves the two block
/// coordinates' bits, so its grid has to be a power of two in each; raster
/// rows do not. The GC7000 addresses a block format TILED and derives each
/// level's pitch itself (Mesa's etnaviv lays the levels out at their own
/// pitch and programs level 0's only), so each level gets its own rows;
/// unmeasured on silicon for levels above 0. A row of raster blocks (`bb`
/// bytes each) is as wide as the backend's linear row pitch wants it
/// (`YakoglBackend::linear_row_align`: the Mali's 64 bytes, Mesa's raster
/// rows of a block format, pan_mod.c:741-746).
fn block_grid(w: u32, h: u32, bb: u32) -> (u32, u32) {
    let (bw, bh) = (w.div_ceil(4), h.div_ceil(4));
    if blocks_in_rows() {
        (context::row_aligned(bw, bb, backend::linear_row_align()), bh)
    } else {
        (npot2_u32(bw), npot2_u32(bh))
    }
}

/// Level `level`'s block grid of a compressed image whose level 0 is
/// w0 x h0. Raster rows: the level's own size's rows ([`block_grid`]).
/// Twiddled (the PowerVR): level 0's power-of-two grid halved per level,
/// at least one block -- the TPU's walk, which minifies the power-of-two
/// extent in BLOCKS (Mesa pvr_image_plane_setup_mip_levels over the
/// physical extent: max(1, (POT(W)/4) >> l)). The level's own size rounded
/// up is the same for power-of-two images and smaller for some NPOT ones
/// (w0 = 17: level 1 is 8 texels, 2 blocks, where the TPU steps 4), which
/// put every later level at an offset the TPU does not read.
fn level_block_grid(w0: u32, h0: u32, level: u32, bb: u32) -> (u32, u32) {
    if w0 == 0 || h0 == 0 {
        return block_grid(w0, h0, bb);
    }
    if blocks_in_rows() {
        return block_grid((w0 >> level).max(1), (h0 >> level).max(1), bb);
    }
    let (gw, gh) = block_grid(w0, h0, bb);
    ((gw >> level).max(1), (gh >> level).max(1))
}

/// The byte layout of a compressed chain of a w x h image with `layers`
/// faces: (level offsets, levels, total bytes); None when it does not fit
/// the u32 offsets. Every level of GL's chain, power of two or not: each is
/// its own block grid, so a NPOT level needs nothing the layout lacks.
fn compressed_chain_layout(w: u32, h: u32, layers: u32, bb: u32) -> Option<([u32; CAP_MIP_LEVELS], u8, u32)> {
    let align = backend::mip_level_align();
    let levels = if w == 0 || h == 0 { 1 } else { context::gl_mip_levels(w, h).min(CAP_MIP_LEVELS as u8) };
    let mut off = [0u32; CAP_MIP_LEVELS];
    let mut bytes: u32 = 0;

    for l in 0..levels as u32 {
        if align != 0 {
            bytes = bytes.checked_add(align - 1)? & !(align - 1);
        }
        off[l as usize] = bytes;
        /* a 0x0 level 0 has no blocks (raster rows) or one (the grid rounds up) */
        let (gw, gh) = level_block_grid(w, h, l, bb);
        bytes = bytes.checked_add(gw.checked_mul(gh)?.checked_mul(bb)?.checked_mul(layers)?)?;
    }
    Some((off, levels, bytes))
}

/// Byte offset of face `face` of level `level` of a compressed texture, and
/// that level's block grid.
pub(crate) fn compressed_face_base(t: &GlTexture, level: u32, face: u32) -> (usize, u32, u32) {
    let (gw, gh) = level_block_grid(t.width, t.height, level, t.block_bytes as u32);
    let face_bytes = gw as usize * gh as usize * t.block_bytes as usize;
    (t.level_off[level as usize] as usize + face as usize * face_bytes, gw, gh)
}

/// Block (bx, by) of a bw x bh block grid -> block index in twiddled order.
pub fn twiddle_index(bx: u32, by: u32, bw: u32, bh: u32) -> u32 {
    let min_dim = bw.min(bh);
    let (mut src, mut dst, mut shift, mut out) = (1u32, 1u32, 0u32, 0u32);

    while src < min_dim {
        if by & src != 0 {
            out |= dst;
        }
        if bx & src != 0 {
            out |= dst << 1;
        }
        src <<= 1;
        dst <<= 2;
        shift += 1;
    }
    /* the larger dimension's remaining bits, linear, above the interleave */
    let max_val = (if bw > bh { bx } else { by }) >> shift;
    out | (max_val << (2 * shift))
}

/// Copy a w x h texel rectangle of blocks (data: rows of ceil(w/4) blocks) to
/// blocks (x0/4, y0/4)... of face `face` of level `level`. False when the
/// platform failed a write.
///
/// # Safety
/// The rectangle must lie inside the level; `data` is trusted as the
/// application's imageSize-checked pointer.
#[allow(clippy::too_many_arguments)]
unsafe fn texture_write_blocks(
    t: &mut GlTexture,
    level: u32,
    face: u32,
    x0: u32,
    y0: u32,
    w: u32,
    h: u32,
    data: *const u8,
) -> bool {
    t.cpu_wrote = true;
    let (bw, bh, bb) = (w.div_ceil(4), h.div_ceil(4), t.block_bytes as usize);
    let (gx0, gy0) = (x0 / 4, y0 / 4);
    let (base, gw, gh) = compressed_face_base(t, level, face);
    // SAFETY: data holds bw * bh blocks (the callers checked imageSize against it).
    let blocks = core::slice::from_raw_parts(data, bw as usize * bh as usize * bb);
    let gpu_write = osal::ops().and_then(|o| o.gpu_write);
    let mut ok = true;

    for by in 0..bh {
        for bx in 0..bw {
            let idx =
                if blocks_in_rows() { (gy0 + by) * gw + (gx0 + bx) } else { twiddle_index(gx0 + bx, gy0 + by, gw, gh) };
            let dst = base + idx as usize * bb;
            let src = &blocks[(by as usize * bw as usize + bx as usize) * bb..][..bb];

            if !t.mem.cpu.is_null() {
                // SAFETY: the block index is inside the level's grid, which the storage holds.
                core::slice::from_raw_parts_mut((t.mem.cpu as *mut u8).add(dst), bb).copy_from_slice(src);
            } else if let Some(gpu_write) = gpu_write {
                // SAFETY: `src` holds one block; the OSAL bounds the write.
                ok &= gpu_write(&mut t.mem, dst, src.as_ptr() as *const c_void, bb) == 0;
            } else {
                ok = false;
            }
        }
    }
    if !t.mem.cpu.is_null() {
        // SAFETY: the face's grid lies inside the allocation.
        osal::cache_flush((t.mem.cpu as *mut u8).add(base) as *mut c_void, gw as usize * gh as usize * bb);
    }
    ok
}

/// The six ES 3.0 compressed formats the GL core decodes at upload
/// (docs/notes/etc2-eac.md): the texture holds an ordinary image of the
/// class the decode lands in, and `GlTexture::decoded_from` the name.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Decode {
    R11,
    R11Signed,
    Rg11,
    Rg11Signed,
    PunchRgb,
    PunchSrgb,
}

/// Where a [`Decode`] format lands.
#[derive(Clone, Copy)]
struct DecodeClass {
    kind: Decode,
    /// The sized format and the (format, type) pair glTexImage lays it out with.
    internal: GLenum,
    format: GLenum,
    type_: GLenum,
    /// Its `GLES_TEXFMT_*`: the back end must sample it.
    texfmt: u8,
    /// Bytes per compressed block, and per decoded texel.
    block: u8,
    bpp: u8,
}

/// The decode class of one of the six formats, whether or not this build
/// stores it ([`stored_decoded_format`] says that).
fn decoded_format(internalformat: GLenum) -> Option<DecodeClass> {
    let (kind, internal, format, type_, texfmt, block, bpp) = match internalformat {
        GL_COMPRESSED_R11_EAC => (Decode::R11, GL_R16F, GL_RED, GL_HALF_FLOAT, GLES_TEXFMT_R16F, 8, 2),
        GL_COMPRESSED_SIGNED_R11_EAC => (Decode::R11Signed, GL_R16F, GL_RED, GL_HALF_FLOAT, GLES_TEXFMT_R16F, 8, 2),
        GL_COMPRESSED_RG11_EAC => (Decode::Rg11, GL_RGBA16F, GL_RGBA, GL_HALF_FLOAT, GLES_TEXFMT_RGBA16F, 16, 8),
        GL_COMPRESSED_SIGNED_RG11_EAC => {
            (Decode::Rg11Signed, GL_RGBA16F, GL_RGBA, GL_HALF_FLOAT, GLES_TEXFMT_RGBA16F, 16, 8)
        }
        GL_COMPRESSED_RGB8_PUNCHTHROUGH_ALPHA1_ETC2 => {
            (Decode::PunchRgb, GL_RGBA8, GL_RGBA, GL_UNSIGNED_BYTE, GLES_TEXFMT_RGBA8, 8, 4)
        }
        GL_COMPRESSED_SRGB8_PUNCHTHROUGH_ALPHA1_ETC2 => {
            (Decode::PunchSrgb, GL_SRGB8_ALPHA8, GL_RGBA, GL_UNSIGNED_BYTE, GLES_TEXFMT_SRGB8_A8, 8, 4)
        }
        _ => return None,
    };
    Some(DecodeClass { kind, internal, format, type_, texfmt, block, bpp })
}

/// [`decoded_format`] of a format this build stores: an ES 3.0 report, on a
/// back end that samples the class the decode lands in.
fn stored_decoded_format(internalformat: GLenum) -> Option<DecodeClass> {
    let d = decoded_format(internalformat)?;
    if crate::REPORT_ES2 || backend::sampled_texfmts() & backend::gles_texfmt_bit(d.texfmt) == 0 {
        return None;
    }
    Some(d)
}

/// One block of `d` decoded into the texel bytes of its class: 16 texels,
/// row-major, `d.bpp` bytes each (halves little-endian).
fn decode_block_texels(d: &DecodeClass, block: &[u8]) -> [u8; 128] {
    use super::etc2;
    let half = |v: f32| es3_formats::f32_to_half(v).to_le_bytes();
    let unorm = |v: u16| half(f32::from(v) / 65535.0);
    let snorm = |v: i16| half((f32::from(v) / 32767.0).max(-1.0));
    let one = half(1.0);
    let b8 = |o: usize| -> [u8; etc2::BLOCK_BYTES] { block[o..o + etc2::BLOCK_BYTES].try_into().unwrap() };
    let mut out = [0u8; 128];

    match d.kind {
        Decode::R11 => {
            for (i, v) in etc2::decode_eac11_unsigned_block(&b8(0)).into_iter().enumerate() {
                out[i * 2..i * 2 + 2].copy_from_slice(&unorm(v));
            }
        }
        Decode::R11Signed => {
            for (i, v) in etc2::decode_eac11_signed_block(&b8(0)).into_iter().enumerate() {
                out[i * 2..i * 2 + 2].copy_from_slice(&snorm(v));
            }
        }
        Decode::Rg11 => {
            let (r, g) = (etc2::decode_eac11_unsigned_block(&b8(0)), etc2::decode_eac11_unsigned_block(&b8(8)));
            for i in 0..16 {
                out[i * 8..i * 8 + 2].copy_from_slice(&unorm(r[i]));
                out[i * 8 + 2..i * 8 + 4].copy_from_slice(&unorm(g[i]));
                out[i * 8 + 6..i * 8 + 8].copy_from_slice(&one);
            }
        }
        Decode::Rg11Signed => {
            let (r, g) = (etc2::decode_eac11_signed_block(&b8(0)), etc2::decode_eac11_signed_block(&b8(8)));
            for i in 0..16 {
                out[i * 8..i * 8 + 2].copy_from_slice(&snorm(r[i]));
                out[i * 8 + 2..i * 8 + 4].copy_from_slice(&snorm(g[i]));
                out[i * 8 + 6..i * 8 + 8].copy_from_slice(&one);
            }
        }
        Decode::PunchRgb | Decode::PunchSrgb => {
            /* the sRGB twin has the same bytes; the class's sampling gives
             * them their meaning */
            for (i, px) in etc2::decode_rgb_block(&b8(0), true).into_iter().enumerate() {
                out[i * 4..i * 4 + 4].copy_from_slice(&px);
            }
        }
    }
    out
}

/// Decode the w x h image `data` (rows of ceil(w/4) blocks of `d`) into the
/// texels at (x, y) of a level of `t` whose rows are `rw` texels wide
/// ([`slice_origin`] for a layer). A texture whose layout the back end owns
/// ([`owned_layout_of`]) has no such rows: each block is handed to
/// [`hooks::write_texels`] ([`texture_write_decoded_owned`]). False when the
/// platform failed a write.
///
/// # Safety
/// `data` holds the image's blocks; the level holds the rectangle, inside one
/// layer of it, in a texture of the class `d` names ([`texels_writable`]).
unsafe fn texture_write_decoded(
    t: &mut GlTexture,
    level: u32,
    rw: u32,
    (x, y): (u32, u32),
    (w, h): (u32, u32),
    d: &DecodeClass,
    data: *const u8,
) -> bool {
    t.cpu_wrote = true;
    let bpp = d.bpp as usize;
    let bb = d.block as usize;
    let (bw, bh) = (w.div_ceil(4), h.div_ceil(4));
    // SAFETY: data holds bw * bh blocks (the caller checked imageSize against it).
    let blocks = core::slice::from_raw_parts(data, bw as usize * bh as usize * bb);
    if owned_layout_of(t).is_some() {
        return texture_write_decoded_owned(t, level, (x, y), (w, h), d, blocks);
    }
    let pitch = level_row_pitch(t, level, rw) as usize; /* texels */
    let off = t.level_off[level as usize] as usize;
    let gpu_write = osal::ops().and_then(|o| o.gpu_write);
    let mut ok = true;

    for by in 0..bh {
        for bx in 0..bw {
            let i = (by * bw + bx) as usize * bb;
            let texels = decode_block_texels(d, &blocks[i..i + bb]);
            /* a block past the image's right or bottom edge is cut there */
            let n = (w - bx * 4).min(4) as usize;
            for r in 0..(h - by * 4).min(4) {
                let dst = off + ((y + by * 4 + r) as usize * pitch + (x + bx * 4) as usize) * bpp;
                let row = &texels[r as usize * 4 * bpp..r as usize * 4 * bpp + n * bpp];
                if !t.mem.cpu.is_null() {
                    // SAFETY: the row lies inside the level (caller's contract).
                    core::ptr::copy_nonoverlapping(row.as_ptr(), (t.mem.cpu as *mut u8).add(dst), n * bpp);
                } else if let Some(gpu_write) = gpu_write {
                    // SAFETY: `row` holds n texels; the OSAL bounds the write.
                    ok &= gpu_write(&mut t.mem, dst, row.as_ptr() as *const c_void, n * bpp) == 0;
                } else {
                    ok = false;
                }
            }
        }
    }
    if !t.mem.cpu.is_null() && h != 0 {
        // SAFETY: the flushed range is the rows just written.
        osal::cache_flush(
            (t.mem.cpu as *mut u8).add(off + y as usize * pitch * bpp) as *mut c_void,
            ((h as usize - 1) * pitch + x as usize + w as usize) * bpp,
        );
    }
    ok
}

/// [`texture_write_decoded`] of a texture whose layout the back end owns:
/// each decoded block, cut at the image's edge, handed to
/// [`hooks::write_texels`] at its level, layer and place, in the storage's
/// B,G,R,A order as [`texture_write_rect_owned`] converts an upload. `y`
/// counts rows of the stack of layers, as there. The hook does the cache
/// maintenance.
///
/// A texture whose storage is not the class the decode lands in is left as
/// it is: the hook sizes its read by the storage's format, so a wider one
/// would read past the decoded block. A level above 0 can name such a
/// storage (level 0 of another format, or none yet). That is no failure;
/// false when the back end could not write a block.
///
/// # Safety
/// As [`texture_write_decoded`]; `blocks` holds the image's blocks.
unsafe fn texture_write_decoded_owned(
    t: &GlTexture,
    level: u32,
    (x, y): (u32, u32),
    (w, h): (u32, u32),
    d: &DecodeClass,
    blocks: &[u8],
) -> bool {
    if t.texfmt != d.texfmt {
        return true;
    }
    let bpp = u32::from(d.bpp);
    let lh = level_size(t, level).1.max(1);
    let (layer, y) = (y / lh, y % lh);
    let b = owned_bind(t);
    let bw = w.div_ceil(4);
    for (i, block) in blocks.chunks_exact(d.block as usize).enumerate() {
        let (bx, by) = (i as u32 % bw, i as u32 / bw);
        let mut texels = decode_block_texels(d, block);
        if backend::gles_texfmt_is_rgba8_bytes(d.texfmt) && (t.bgra || t.pe_order) {
            swap_red_blue(&mut texels[..16 * 4]);
        }
        let r = TexelRect {
            level: level as u8,
            layer,
            x: x + bx * 4,
            y: y + by * 4,
            w: (w - bx * 4).min(4),
            h: (h - by * 4).min(4),
            ..Default::default()
        };
        // SAFETY: `texels` holds the block's 4 rows of 4 texels, `r` at most those.
        if !hooks::write_texels(&b, &r, texels.as_ptr(), 4 * bpp) {
            return false;
        }
    }
    true
}

/// glCompressedTexImage2D of one of the six decoded formats: the level is
/// laid out as glTexImage2D lays out the class (with its errors: a level
/// that does not fit the chain, an immutable texture), the texture records
/// the name, and the blocks are decoded into it. The caller checked the
/// target, the shape and imageSize.
///
/// # Safety
/// `data` is null or holds the image's blocks.
#[allow(clippy::too_many_arguments)]
unsafe fn decoded_image_2d(
    c: &mut GlContext,
    target: GLenum,
    level: GLint,
    internalformat: GLenum,
    d: &DecodeClass,
    width: GLsizei,
    height: GLsizei,
    data: *const c_void,
) {
    const FUNC: &str = "glCompressedTexImage2D";

    if !tex_image_2d(c, target, level, d.internal as GLint, width, height, 0, d.format, d.type_, core::ptr::null()) {
        return; /* its error is set */
    }
    let Some(ti) = active_texture(c, target) else { return };
    let t = &mut c.objs().textures[ti];
    if level == 0 || t.level_defined & 1 == 0 {
        t.decoded_from = internalformat as u16;
    }
    if data.is_null() || width == 0 || height == 0 || t.mem.impl_.is_null() {
        return;
    }
    /* storage kept from before may still be in use; this also stamps it */
    if !settle_texture(c, ti) {
        c.set_error(GL_OUT_OF_MEMORY, FUNC);
        return;
    }
    let t = &mut c.objs().textures[ti];
    let (lw, lh) = level_size(t, level as u32);
    /* only where glTexImage2D writes texels: a level that does not fit the
     * chain is recorded (the texture reads incomplete) and holds none */
    if level as u32 >= t.chain_levels as u32 || (width as u32, height as u32) != (lw, lh) || !texels_writable(t) {
        return;
    }
    let y0 = face_of(target) * lh; /* a cube map's faces are stacked in each level */
    if !texture_write_decoded(t, level as u32, lw, (0, y0), (width as u32, height as u32), d, data as *const u8) {
        c.set_error(GL_OUT_OF_MEMORY, FUNC); /* the platform failed the upload */
        return;
    }
    note_level_written(t, level);
}

/// glCompressedTexImage3D of a 2D array in one of the six decoded formats,
/// as [`decoded_image_2d`] for `depth` layers.
///
/// # Safety
/// `data` is null or holds `depth` images of the blocks.
unsafe fn decoded_image_array(
    c: &mut GlContext,
    level: GLint,
    internalformat: GLenum,
    d: &DecodeClass,
    (width, height, depth): (GLsizei, GLsizei, GLsizei),
    data: *const c_void,
) {
    const FUNC: &str = "glCompressedTexImage3D";

    if !tex_image_3d(
        c,
        GL_TEXTURE_2D_ARRAY,
        level,
        d.internal as GLint,
        width,
        height,
        depth,
        0,
        d.format,
        d.type_,
        core::ptr::null(),
    ) {
        return;
    }
    let Some(ti) = active_texture(c, GL_TEXTURE_2D_ARRAY) else { return };
    let t = &mut c.objs().textures[ti];
    if level == 0 || t.level_defined & 1 == 0 {
        t.decoded_from = internalformat as u16;
    }
    if data.is_null() || width == 0 || height == 0 || depth == 0 || t.mem.impl_.is_null() {
        return;
    }
    if !settle_texture(c, ti) {
        c.set_error(GL_OUT_OF_MEMORY, FUNC);
        return;
    }
    let t = &mut c.objs().textures[ti];
    let (lw, lh) = level_size(t, level as u32);
    let bit = 1u16 << (level as u32).min(15);
    if level as u32 >= t.levels as u32
        || t.level_bad & bit != 0
        || (width as u32, height as u32, depth as u32) != (lw, lh, u32::from(t.layers))
        || !texels_writable(t)
    {
        return;
    }
    let image = compressed_image_bytes(width, height, 1, d.block).unwrap_or(0);
    for z in 0..depth as u32 {
        let (rw, x0, y0) = slice_origin(t, level as u32, z);
        let src = (data as *const u8).add(z as usize * image);
        if !texture_write_decoded(t, level as u32, rw, (x0, y0), (width as u32, height as u32), d, src) {
            c.set_error(GL_OUT_OF_MEMORY, FUNC);
            return;
        }
    }
    note_level_written(t, level);
}

/// Bytes per 4x4 block of every ES 3.0 compressed format (ES 3.0 table
/// 3.19), stored or not: the imageSize rule holds for all of them
/// (dEQP-GLES3 negative_api.texture.compressedteximage2d_invalid_size gives
/// GL_COMPRESSED_SIGNED_R11_EAC a wrong size and expects GL_INVALID_VALUE).
fn compressed_block_bytes(internalformat: GLenum) -> Option<u8> {
    match internalformat {
        GL_ETC1_RGB8_OES
        | GL_COMPRESSED_R11_EAC
        | GL_COMPRESSED_SIGNED_R11_EAC
        | GL_COMPRESSED_RGB8_ETC2
        | GL_COMPRESSED_SRGB8_ETC2
        | GL_COMPRESSED_RGB8_PUNCHTHROUGH_ALPHA1_ETC2
        | GL_COMPRESSED_SRGB8_PUNCHTHROUGH_ALPHA1_ETC2 => Some(8),
        GL_COMPRESSED_RG11_EAC
        | GL_COMPRESSED_SIGNED_RG11_EAC
        | GL_COMPRESSED_RGBA8_ETC2_EAC
        | GL_COMPRESSED_SRGB8_ALPHA8_ETC2_EAC => Some(16),
        _ => None,
    }
}

/// The bytes of a w x h x d compressed image of `bb`-byte blocks; None
/// when a size is negative or the product overflows.
fn compressed_image_bytes(w: GLsizei, h: GLsizei, d: GLsizei, bb: u8) -> Option<usize> {
    if w < 0 || h < 0 || d < 0 {
        return None;
    }
    (w as usize).div_ceil(4).checked_mul((h as usize).div_ceil(4))?.checked_mul(d as usize)?.checked_mul(bb as usize)
}

/// Which images of a compressed texture a glCompressedTex*Image call names:
/// `layers` in the storage (1 for a 2D texture, 6 for a cube map, the depth
/// of a 2D array), and the `count` of them from `first` it writes (a cube
/// face, or a run of array layers).
#[derive(Clone, Copy)]
struct CompressedDest {
    layers: u32,
    first: u32,
    count: u32,
    /// A cube map face: its level record is per face (`faces_set`,
    /// `level_faces`).
    face: bool,
}

/// glCompressedTexImage2D / glCompressedTexImage3D once the arguments are
/// checked: lay the storage out (level 0) or record the level, then write the
/// blocks. `data` holds `dst.count` images of w x h, one after the other.
/// False when it set an error.
///
/// # Safety
/// `data` is null or holds the imageSize the caller checked.
#[allow(clippy::too_many_arguments)]
unsafe fn compressed_tex_image(
    c: &mut GlContext,
    ti: usize,
    dst: CompressedDest,
    level: GLint,
    internalformat: GLenum,
    width: GLsizei,
    height: GLsizei,
    data: *const c_void,
    func: &str,
) -> bool {
    let Some((fmt, bb)) = stored_compressed_format(internalformat) else {
        /* a format the storage does not hold (the EAC and punch-through
         * ones, and the sRGB ones where the back end does not sample them):
         * its arguments were right, so this is all that is left to say */
        c.set_error(GL_INVALID_ENUM, func);
        return false;
    };
    flush_clear_into(c, ti); /* as glTexImage2D: before the storage changes */
    note_target_use(c, ti);
    let mut t = &mut c.objs().textures[ti];
    let layers = dst.layers;
    let face = dst.first;
    let mut fresh = false;

    if level == 0 {
        /* As glTexImage2D: a cube map's six faces are one call each; the
         * first (and a face of another size or format) lays the storage
         * out, the others find it. A 2D texture or an array is one call. */
        let differs = t.layers as u32 != layers
            || t.width != width as u32
            || t.height != height as u32
            || t.mem.impl_.is_null()
            || t.block_bytes != bb
            || t.format != internalformat
            || t.external;
        /* a cube face of the same size and format keeps the layout and the
         * other faces' chains (as glTexImage2D) */
        if differs || !dst.face {
            let Some((level_off, chain_levels, bytes)) =
                compressed_chain_layout(width as u32, height as u32, layers, bb as u32)
            else {
                c.set_error(GL_OUT_OF_MEMORY, func);
                return false;
            };
            let bytes = bytes as usize;
            let mut replaced =
                t.mem.size < bytes || t.mem.impl_.is_null() || t.external || backend::kick_pending(t.last_use);
            if !replaced && t.chain_in_backend {
                /* the storage stays and is laid out again: a chain the
                 * backend still holds comes back first, under the layout it
                 * was made for (a chain left pending would else be written
                 * over the new image later; new storage needs none of this,
                 * the release drops the chain). A chain that was lost may
                 * still be written by its kick: the image gets new storage */
                replaced = !chain_back(c, ti);
                t = &mut c.objs().textures[ti];
            }
            let had_faces = t.faces_set;
            let before = t.mem;
            if replaced {
                context::release_storage(&mut t.mem, &mut t.external);
                t.last_use = 0; /* no kick uses what comes next */
                t.storage_deferred = false;
                /* `bytes > 0` for the same reason texture_alloc_storage_ex
                 * has it: a 0x0 level is legal and has no texels, and the
                 * OSAL rejects a zero-byte allocation (EINVAL). */
                if bytes > 0 && alloc_image_storage(heap_data(), bytes, 0, &mut t.mem) != 0 {
                    c.set_error(GL_OUT_OF_MEMORY, func);
                    return false;
                }
                /* see texture_alloc_laid_out_ex: no earlier user's bytes. The
                 * data writes level 0 at most, so the chain is not written
                 * whole; a failure leaves what a refused allocation does */
                if !context::clear_storage(&mut t.mem) {
                    context::release_storage(&mut t.mem, &mut t.external);
                    c.set_error(GL_OUT_OF_MEMORY, func);
                    return false;
                }
            }
            fresh = t.mem.gpu != before.gpu || t.mem.impl_ != before.impl_;
            let (bw, bh) = block_grid(width as u32, height as u32, u32::from(bb));
            t.width = width as u32;
            t.height = height as u32;
            t.layers = layers as u16;
            t.grid_cols = 0;
            t.texfmt = fmt;
            t.decoded_from = 0;
            t.es3_fmt = 0;
            t.rgba32f = false;
            t.unsized_depth = false;
            t.depth_bits = 0;
            t.bpp = 0;
            t.block_bytes = bb;
            t.block_w = bw;
            t.block_h = bh;
            t.level_off = level_off;
            t.storage_gen = context::respecified(t.serial, true);
            t.chain_pitch = 0; /* every level its own block rows */
            t.pot_chain = false;
            t.chain_in_backend = false;
            t.chain_levels = chain_levels;
            t.levels = 1;
            t.levels_written = 1;
            t.level_defined = 1;
            t.level_bad = u16::from(width == 0 || height == 0);
            t.max_level = MAX_LEVEL_DEFAULT;
            /* storage that survived keeps the other faces' blocks, and their
             * record, unless this face is of another size or format (as
             * glTexImage2D) */
            t.faces_set = if fresh || differs { 0 } else { had_faces };
            t.level_faces = [0; CAP_MIP_LEVELS];
        }
        /* laid out again, and a fresh upload skips settle_texture */
        stamp_texels(t);
        t.format = internalformat;
        t.type_ = 0;
        t.bgra = false;
        t.pe_order = false;
        if dst.face {
            t.faces_set |= 1u8 << face;
        }
    } else {
        /* A mip level, recorded as glTexImage2D records one: a level that
         * does not fit the chain level 0 laid out -- another size, another
         * format, no compressed level 0 at all -- is no error, gets no
         * storage, and leaves the texture incomplete while it stands
         * (ES 2.0 3.7.10). Until 2026-09-24 every level above 0 and every
         * cube face was GL_INVALID_OPERATION: dEQP-GLES2's etc1 filtering,
         * format and cube cases could not upload their chains. */
        let bit = 1u16 << (level as u32).min(15);
        let (lw, lh) = level_size(t, level as u32);
        if t.block_bytes == 0
            || t.mem.impl_.is_null()
            || level as u32 >= t.chain_levels as u32
            || width as u32 != lw
            || height as u32 != lh
            || t.format != internalformat
            || t.layers as u32 != layers
        {
            /* a 1x1 past a chain that ran down to 1x1 is ignored (3.7.10) */
            let past_the_chain = t.block_bytes != 0
                && level as u32 >= t.chain_levels as u32
                && (lw, lh) == (1, 1)
                && (width, height) == (1, 1);
            if !past_the_chain {
                t.level_defined |= bit;
                t.level_bad |= bit;
                if let Some(f) = t.level_faces.get_mut(level as usize) {
                    *f &= !(1u8 << face);
                }
            }
            return true;
        }
        t.level_defined |= bit;
        t.level_bad &= !bit;
        if dst.face {
            t.level_faces[level as usize] |= 1u8 << face;
        }
        if level as u32 + 1 > t.levels as u32 {
            t.levels = (level + 1) as u8;
        }
        note_level_written(t, level);
    }

    end_target_use(c, ti);
    if data.is_null() || width == 0 || height == 0 || c.objs_ref().textures[ti].mem.impl_.is_null() {
        return true;
    }
    /* blocks written in place: storage kept from before may still be in use */
    if !fresh && !settle_texture(c, ti) {
        c.set_error(GL_OUT_OF_MEMORY, func);
        return false;
    }
    let t = &mut c.objs().textures[ti];
    let image = compressed_image_bytes(width, height, 1, bb).unwrap_or(0);
    for i in 0..dst.count {
        let src = (data as *const u8).add(i as usize * image);
        if !texture_write_blocks(t, level as u32, face + i, 0, 0, width as u32, height as u32, src) {
            c.set_error(GL_OUT_OF_MEMORY, func);
            return false;
        }
    }
    true
}

/// glTexStorage2D / glTexStorage3D of a format stored as its blocks, once the
/// arguments are checked: the storage glCompressedTexImage* lays out for its
/// level 0 (the whole chain), every one of the `levels` and of the `layers`
/// (a cube map's faces) defined and the texture immutable (ES 3.0 3.8.4).
/// glCompressedTexSubImage* fills it.
///
/// # Safety
/// `ti` is the texture bound in `c`.
#[allow(clippy::too_many_arguments)]
unsafe fn compressed_tex_storage(
    c: &mut GlContext,
    ti: usize,
    layers: u32,
    levels: GLsizei,
    internalformat: GLenum,
    width: GLsizei,
    height: GLsizei,
    func: &str,
) {
    let dst = CompressedDest { layers, first: 0, count: layers, face: false };
    if !compressed_tex_image(c, ti, dst, 0, internalformat, width, height, core::ptr::null(), func) {
        return; /* its error is set */
    }
    let t = &mut c.objs().textures[ti];
    t.immutable = true;
    t.immutable_levels = levels as u8;
    t.levels = levels.min(t.chain_levels as GLsizei) as u8;
    t.level_defined = ((1u32 << (levels as u32).min(15)) - 1) as u16;
    t.level_bad = 0;
    t.faces_set = if t.target == GL_TEXTURE_CUBE_MAP { 0x3f } else { 0 };
    t.level_faces = [0x3f; CAP_MIP_LEVELS];
}

/// glCompressedTexImage2D of a GL_ETC1_RGB8_OES image on a backend that
/// decodes ETC1 at upload: the level is laid out as glTexImage2D(GL_RGB,
/// GL_UNSIGNED_BYTE) lays it out, with its errors (a level that does not fit
/// the chain, an immutable texture), and the blocks are decoded into it.
/// The caller checked the target, the shape and imageSize.
///
/// # Safety
/// `data` is null or holds the image's ceil(w/4) x ceil(h/4) blocks.
unsafe fn etc1_image_decoded(
    c: &mut GlContext,
    target: GLenum,
    level: GLint,
    width: GLsizei,
    height: GLsizei,
    data: *const c_void,
) {
    const FUNC: &str = "glCompressedTexImage2D";

    if !tex_image_2d(c, target, level, GL_RGB as GLint, width, height, 0, GL_RGB, GL_UNSIGNED_BYTE, core::ptr::null()) {
        return; /* its error is set */
    }
    if data.is_null() || width == 0 || height == 0 {
        return;
    }
    let Some(ti) = active_texture(c, target) else { return };
    if c.objs_ref().textures[ti].mem.impl_.is_null() {
        return;
    }
    /* storage kept from before may still be in use; this also stamps it */
    if !settle_texture(c, ti) {
        c.set_error(GL_OUT_OF_MEMORY, FUNC);
        return;
    }
    let t = &mut c.objs().textures[ti];
    let (lw, lh) = level_size(t, level as u32);
    /* only where glTexImage2D writes texels: a level that does not fit the
     * chain is recorded (the texture reads incomplete) and holds none */
    if level as u32 >= t.chain_levels as u32 || (width as u32, height as u32) != (lw, lh) || !texels_writable(t) {
        return;
    }
    let y0 = face_of(target) * lh; /* a cube map's faces are stacked in each level */
    if !texture_write_etc1(t, level as u32, lw, y0, width as u32, height as u32, data as *const u8) {
        c.set_error(GL_OUT_OF_MEMORY, FUNC); /* the platform failed the upload */
        return;
    }
    note_level_written(t, level);
}

/// Decode the w x h ETC1 image `data` (rows of ceil(w/4) blocks) into rows
/// y0.. of an RGBA8 level `lw` texels wide. False when the platform failed a
/// write.
///
/// # Safety
/// `data` holds the image's blocks; the level holds rows y0..y0 + h of at
/// least w texels.
unsafe fn texture_write_etc1(t: &mut GlTexture, level: u32, lw: u32, y0: u32, w: u32, h: u32, data: *const u8) -> bool {
    t.cpu_wrote = true;
    let pitch = level_row_pitch(t, level, lw) as usize; /* texels */
    let off = t.level_off[level as usize] as usize;
    let (bw, bh) = (w.div_ceil(4), h.div_ceil(4));
    // SAFETY: data holds bw * bh blocks (the caller checked imageSize against it).
    let blocks = core::slice::from_raw_parts(data, bw as usize * bh as usize * super::etc1::BLOCK_BYTES);
    let gpu_write = osal::ops().and_then(|o| o.gpu_write);
    let mut ok = true;

    for by in 0..bh {
        for bx in 0..bw {
            let i = (by * bw + bx) as usize * super::etc1::BLOCK_BYTES;
            let mut block = [0u8; super::etc1::BLOCK_BYTES];
            block.copy_from_slice(&blocks[i..i + super::etc1::BLOCK_BYTES]);
            let texels = super::etc1::decode_block(&block);
            /* a block past the image's right or bottom edge is cut there */
            let n = (w - bx * 4).min(4) as usize;
            for r in 0..(h - by * 4).min(4) {
                let mut row = [0u8; 16];
                for x in 0..n {
                    row[x * 4..x * 4 + 4].copy_from_slice(&texels[(r * 4) as usize + x]);
                }
                let dst = off + ((y0 + by * 4 + r) as usize * pitch + bx as usize * 4) * RGBA8_BPP as usize;
                if !t.mem.cpu.is_null() {
                    // SAFETY: the row lies inside the level (caller's contract).
                    core::ptr::copy_nonoverlapping(row.as_ptr(), (t.mem.cpu as *mut u8).add(dst), n * 4);
                } else if let Some(gpu_write) = gpu_write {
                    // SAFETY: `row` holds n texels; the OSAL bounds the write.
                    ok &= gpu_write(&mut t.mem, dst, row.as_ptr() as *const c_void, n * 4) == 0;
                } else {
                    ok = false;
                }
            }
        }
    }
    if !t.mem.cpu.is_null() && h != 0 {
        // SAFETY: the flushed range is the rows just written.
        osal::cache_flush(
            (t.mem.cpu as *mut u8).add(off + y0 as usize * pitch * RGBA8_BPP as usize) as *mut c_void,
            ((h as usize - 1) * pitch + w as usize) * RGBA8_BPP as usize,
        );
    }
    ok
}

#[no_mangle]
pub unsafe extern "C" fn glCompressedTexImage2D(
    target: GLenum,
    level: GLint,
    internalformat: GLenum,
    width: GLsizei,
    height: GLsizei,
    border: GLint,
    imageSize: GLsizei,
    data: *const c_void,
) {
    const FUNC: &str = "glCompressedTexImage2D";
    gl_trace!(glCompressedTexImage2D);
    let Some(c) = context::current() else { return };
    /* With PIXEL_UNPACK_BUFFER bound, `data` is an offset into that buffer
     * rather than a client address (ES 3.0 3.7.1). */
    let Some(data) =
        super::buffer::pixel_buffer_resolve(c, false, data, imageSize.max(0) as usize, "glCompressedTexImage2D")
    else {
        return;
    };

    if target != GL_TEXTURE_2D && !is_face_target(target) {
        c.set_error(GL_INVALID_ENUM, FUNC);
        return;
    }
    let Some(bb) = compressed_block_bytes(internalformat) else {
        c.set_error(GL_INVALID_ENUM, FUNC);
        return;
    };
    let shape_err = image_shape_error(target, level, border, width, height);
    if shape_err != GL_NO_ERROR {
        c.set_error(shape_err, FUNC);
        return;
    }
    if imageSize < 0 || compressed_image_bytes(width, height, 1, bb) != Some(imageSize as usize) {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    /* A backend whose texture unit has no ETC1 gets the image decoded here,
     * into an RGB level like glTexImage2D's; mip levels and cube faces are
     * then the uncompressed path's (YakoglBackend::etc1_decoded_at_upload). */
    if internalformat == GL_ETC1_RGB8_OES && backend::etc1_decoded_at_upload() {
        etc1_image_decoded(c, target, level, width, height, data);
        return;
    }
    if let Some(d) = stored_decoded_format(internalformat) {
        decoded_image_2d(c, target, level, internalformat, &d, width, height, data);
        return;
    }
    let Some(ti) = active_texture(c, target) else {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    };
    if c.objs().textures[ti].immutable {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    let face = is_face_target(target);
    let dst = CompressedDest { layers: if face { 6 } else { 1 }, first: face_of(target), count: 1, face };
    compressed_tex_image(c, ti, dst, level, internalformat, width, height, data, FUNC);
}

/// glCompressedTexSubImage2D / 3D once the target and format are known: the
/// level must hold a compressed image of this format, the box must lie
/// inside it and be whole blocks (or reach the level's edge), and imageSize
/// must be the box's; then `layers` images of the box from `first`.
///
/// # Safety
/// `data` is null or holds the imageSize the caller passed.
#[allow(clippy::too_many_arguments)]
unsafe fn compressed_tex_sub_image(
    c: &mut GlContext,
    target: GLenum,
    level: GLint,
    (xoffset, yoffset, zoffset): (GLint, GLint, GLint),
    (width, height, depth): (GLsizei, GLsizei, GLsizei),
    format: GLenum,
    imageSize: GLsizei,
    data: *const c_void,
    func: &str,
) {
    let fmt_bb = compressed_format_info(format);
    let decoded = decoded_format(format);
    /* the level must hold a compressed image of this format; a face target
     * reaches only a cube map, and level 0 only a face that was specified */
    let face = face_of(target);
    let ti = active_texture(c, target).filter(|&ti| {
        let t = &c.objs_ref().textures[ti];
        let bit = 1u16 << level as u32;
        if decoded.is_some() {
            /* a texture the GL core decoded this format into: an image of
             * the class, whose levels it holds as any uncompressed one */
            return t.decoded_from == format as u16
                && texels_writable(t)
                && ((level as u32) < t.levels as u32 || recorded_unheld(t, level))
                && t.level_defined & bit != 0
                && t.level_bad & bit == 0
                && (level != 0 || !is_face_target(target) || t.faces_set & (1u8 << face) != 0);
        }
        fmt_bb.is_some_and(|(fmt, _)| t.texfmt == fmt && t.format == format)
            && !t.mem.impl_.is_null()
            && t.block_bytes != 0
            && (level as u32) < t.chain_levels as u32
            && t.level_defined & bit != 0
            && t.level_bad & bit == 0
            && (level != 0 || !is_face_target(target) || t.faces_set & (1u8 << face) != 0)
    });
    let bb = decoded.map(|d| d.block).or(fmt_bb.map(|(_, bb)| bb));
    let (Some(ti), Some(bb)) = (ti, bb) else {
        c.set_error(GL_INVALID_OPERATION, func);
        return;
    };
    let t = &c.objs().textures[ti];
    let (tw, th) = level_size(t, level as u32);
    let td = if target == GL_TEXTURE_2D_ARRAY { t.layers as u32 } else { 1 };
    /* inside the level (GL_INVALID_VALUE), then whole blocks only or up to
     * the level's edge (GL_INVALID_OPERATION, ES 3.0 3.8.6 for ETC2/EAC;
     * dEQP-GLES3 negative_api.texture.compressedtexsubimage2d, which was
     * answered GL_INVALID_VALUE until 2026-09-24) */
    let (xend, yend, zend) =
        (xoffset.wrapping_add(width) as u32, yoffset.wrapping_add(height) as u32, zoffset.wrapping_add(depth) as u32);
    if xoffset < 0
        || yoffset < 0
        || zoffset < 0
        || width < 0
        || height < 0
        || depth < 0
        || xend > tw
        || yend > th
        || zend > td
    {
        c.set_error(GL_INVALID_VALUE, func);
        return;
    }
    if (xoffset & 3) != 0 || (yoffset & 3) != 0 || ((width & 3) != 0 && xend != tw) || ((height & 3) != 0 && yend != th)
    {
        c.set_error(GL_INVALID_OPERATION, func);
        return;
    }
    if imageSize < 0 || compressed_image_bytes(width, height, depth, bb) != Some(imageSize as usize) {
        c.set_error(GL_INVALID_VALUE, func);
        return;
    }
    if data.is_null() || width == 0 || height == 0 || depth == 0 {
        return;
    }
    if !settle_texture(c, ti) {
        c.set_error(GL_OUT_OF_MEMORY, func);
        return;
    }
    let t = &mut c.objs().textures[ti];
    let image = compressed_image_bytes(width, height, 1, bb).unwrap_or(0);
    if let Some(d) = decoded {
        /* a level the store keeps no texels for (see tex_sub_image_3d) */
        if recorded_unheld(t, level) && !grid_level_held(t, level as u32) {
            return;
        }
        for i in 0..depth as u32 {
            let src = (data as *const u8).add(i as usize * image);
            let (rw, x0, y0) = slice_origin(t, level as u32, face + zoffset as u32 + i);
            if !texture_write_decoded(
                t,
                level as u32,
                rw,
                (x0 + xoffset as u32, y0 + yoffset as u32),
                (width as u32, height as u32),
                &d,
                src,
            ) {
                c.set_error(GL_OUT_OF_MEMORY, func);
                return;
            }
        }
        note_level_written(t, level);
        return;
    }
    for i in 0..depth as u32 {
        let src = (data as *const u8).add(i as usize * image);
        let layer = face + zoffset as u32 + i;
        if !texture_write_blocks(
            t,
            level as u32,
            layer,
            xoffset as u32,
            yoffset as u32,
            width as u32,
            height as u32,
            src,
        ) {
            c.set_error(GL_OUT_OF_MEMORY, func);
            return;
        }
    }
    note_level_written(t, level); /* immutable storage has no other upload */
}

#[no_mangle]
pub unsafe extern "C" fn glCompressedTexSubImage2D(
    target: GLenum,
    level: GLint,
    xoffset: GLint,
    yoffset: GLint,
    width: GLsizei,
    height: GLsizei,
    format: GLenum,
    imageSize: GLsizei,
    data: *const c_void,
) {
    const FUNC: &str = "glCompressedTexSubImage2D";
    gl_trace!(glCompressedTexSubImage2D);
    let Some(c) = context::current() else { return };
    /* With PIXEL_UNPACK_BUFFER bound, `data` is an offset into that buffer
     * rather than a client address (ES 3.0 3.7.1). */
    let Some(data) =
        super::buffer::pixel_buffer_resolve(c, false, data, imageSize.max(0) as usize, "glCompressedTexSubImage2D")
    else {
        return;
    };

    if target != GL_TEXTURE_2D && !is_face_target(target) {
        c.set_error(GL_INVALID_ENUM, FUNC);
        return;
    }
    if compressed_block_bytes(format).is_none() {
        c.set_error(GL_INVALID_ENUM, FUNC);
        return;
    }
    /* a level past the chain any texture may have is GL_INVALID_VALUE
     * before the storage is asked (dEQP compressedtexsubimage2d_max_level,
     * _neg_level, on a cube face too) */
    if level < 0 || level >= CAP_MIP_LEVELS as GLint {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    compressed_tex_sub_image(
        c,
        target,
        level,
        (xoffset, yoffset, 0),
        (width, height, 1),
        format,
        imageSize,
        data,
        FUNC,
    );
}

/// One level of an RGBA8 chain from the level above as the PowerVR's mipmap
/// quad makes it (src/pvr/backend.rs `record_mip_level`, mipgen.frag): one
/// bilinear CLAMP_TO_EDGE sample at the centre of each destination texel,
/// so destination texel x of `dw` reads the source at
/// sx = (x + 0.5) * w / dw - 0.5 -- the mean of floor(sx) and the texel
/// after it, weighted by the fraction -- and rows the same way, rounded to
/// nearest. Where the level is half the one above that is the 2x2 box the
/// CPU filter makes, byte for byte; on a NPOT chain's odd steps (75 -> 37)
/// it is the GPU's sample, not a truncating box. The positions are exact
/// (integer numerators over 2 * dw), the weights f32. `src` and `dst` are
/// (byte offset, pitch in texels, width, height) of the two levels.
fn mip_step_gpu_sample(
    texels: &mut [u8],
    (src, sp, w, h): (usize, usize, usize, usize),
    (dst, dp, dw, dh): (usize, usize, usize, usize),
) {
    /* the two source texels and the second one's weight along one axis */
    let tap = |x: usize, n: usize, dn: usize| -> (usize, usize, f32) {
        let num = (2 * x + 1) * n - dn; /* (sx) * 2dn, never negative: n >= dn */
        let i0 = (num / (2 * dn)).min(n - 1);
        let f = (num % (2 * dn)) as f32 / (2 * dn) as f32;
        (i0, (i0 + 1).min(n - 1), f)
    };
    /* a run of MIP_CHUNK - 2 destination texels taps at most
     * 2 * MIP_CHUNK source texels of a level halved from `w` */
    let mut rows = [0u8; MIP_SCRATCH];
    let (above, below) = rows.split_at_mut(MIP_SCRATCH / 2);
    let mut out = [0u8; MIP_OUT];
    for y in 0..dh {
        let (y0, y1, fy) = tap(y, h, dh);
        let mut p0 = 0;
        while p0 < dw {
            let n = (MIP_CHUNK - 2).min(dw - p0);
            let (first, last) = (tap(p0, w, dw).0, tap(p0 + n - 1, w, dw).1);
            let nb = (last + 1 - first) * 4;
            above[..nb].copy_from_slice(&texels[src + (y0 * sp + first) * 4..][..nb]);
            below[..nb].copy_from_slice(&texels[src + (y1 * sp + first) * 4..][..nb]);
            for x in p0..p0 + n {
                let (x0, x1, fx) = tap(x, w, dw);
                let (x0, x1) = (x0 - first, x1 - first);
                for ch in 0..4 {
                    let at = |row: &[u8], xx: usize| f32::from(row[xx * 4 + ch]);
                    let top = at(above, x0) * (1.0 - fx) + at(above, x1) * fx;
                    let bottom = at(below, x0) * (1.0 - fx) + at(below, x1) * fx;
                    let v = top * (1.0 - fy) + bottom * fy;
                    out[(x - p0) * 4 + ch] = (v + 0.5).min(255.0) as u8;
                }
            }
            texels[dst + (y * dp + p0) * 4..][..n * 4].copy_from_slice(&out[..n * 4]);
            p0 += n;
        }
    }
}

/// The CPU mipmap filter's totals since init: (ns of the OSAL's clock spent
/// in the level loop of glGenerateMipmap, source bytes the filter read,
/// calls that ran the loop). The time is short by the calls the clock could
/// not read (the OSAL has no OSAL_QUERY_CLOCK_NS). Counters since init; read
/// differences.
static MIP_CPU: Global<[u64; 3]> = Global::zeroed();

/// See [`MIP_CPU`]: `(ns, source bytes, calls)`.
pub fn gl_mip_cpu_counters() -> (u64, u64, u64) {
    // SAFETY: single-threaded by the Global contract; a copy is taken.
    let m = unsafe { *MIP_CPU.get() };
    (m[0], m[1], m[2])
}

/// The box filters and [`mip_step_gpu_sample`] do not filter out of the
/// texture: they copy the source rows, a chunk at a time, into a stack
/// scratch with `copy_from_slice` and filter from that. The texture memory is
/// Normal non-cacheable on the boards, where every load costs DRAM latency,
/// and a row copy is a call of the image's `memcpy`
/// (docs/notes/zephyr-memory-access.md), where indexed reads stay byte loads.
/// A chunk's output is built on the stack too and stored by one copy: a
/// store to that memory costs a bus write of its own.
/// `MIP_CHUNK` is the output texels of one chunk of the 8-bit filter at 4
/// bytes a texel.
const MIP_CHUNK: usize = 128;

/// The scratch's bytes: the source rows of one chunk, up to four of them.
const MIP_SCRATCH: usize = 2 * (2 * MIP_CHUNK * 4);

/// The bytes of one chunk's output on the stack.
const MIP_OUT: usize = MIP_CHUNK * 4;

/// One destination row of the 8-bit box filter for a source level that is
/// halved across (`sx` 2): `dw` texels of `bpp` bytes (at `dst`, from the
/// source row at `r0` and, when `two_rows`, the row below at `r1`). Each
/// source row is copied once into a scratch and each output byte stored
/// once; the sum and rounding are those of the per-byte filter,
/// (sum + n / 2) / n. RGBA8 goes to [`mip_box_row_rgba8`].
fn mip_box_row_u8(texels: &mut [u8], (r0, r1): (usize, usize), two_rows: bool, dst: usize, dw: usize, bpp: usize) {
    if bpp == 4 {
        mip_box_row_rgba8(texels, (r0, r1), two_rows, dst, dw);
        return;
    }
    let mut a = [0u8; MIP_CHUNK * 2 * 4];
    let mut b = [0u8; MIP_CHUNK * 2 * 4];
    let mut out = [0u8; MIP_OUT];
    let mut p0 = 0;
    while p0 < dw {
        let n = MIP_CHUNK.min(dw - p0);
        let nb = 2 * n * bpp;
        a[..nb].copy_from_slice(&texels[r0 + 2 * p0 * bpp..][..nb]);
        if two_rows {
            b[..nb].copy_from_slice(&texels[r1 + 2 * p0 * bpp..][..nb]);
        }
        for p in 0..n {
            for ch in 0..bpp {
                let i = 2 * p * bpp + ch;
                let mut sum = a[i] as u32 + a[i + bpp] as u32;
                if two_rows {
                    sum += b[i] as u32 + b[i + bpp] as u32;
                    out[p * bpp + ch] = ((sum + 2) / 4) as u8;
                } else {
                    out[p * bpp + ch] = sum.div_ceil(2) as u8;
                }
            }
        }
        texels[dst + p0 * bpp..][..n * bpp].copy_from_slice(&out[..n * bpp]);
        p0 += n;
    }
}

/// The bytes of `words`, in memory order.
fn word_bytes(words: &mut [u32]) -> &mut [u8] {
    // SAFETY: every bit pattern is a u8 and a u32, and a u8 has no
    // alignment to miss: the middle part is all of `words`.
    unsafe { words.align_to_mut::<u8>().1 }
}

/// [`mip_box_row_u8`] for 4 bytes a texel, a texel a word: the four words of
/// a 2x2 box are summed two channels at a time, each in 16 bits of a u32
/// (at most 4 * 255 + 2). A source row alone is taken twice, which is the
/// two texels' mean rounded up: (2a + 2b + 2) / 4 = (a + b + 1) / 2. The
/// channels do not mix, so the byte order of the words does not matter.
fn mip_box_row_rgba8(texels: &mut [u8], (r0, r1): (usize, usize), two_rows: bool, dst: usize, dw: usize) {
    const LANES: u32 = 0x00ff_00ff;
    let mut a = [0u32; MIP_CHUNK * 2];
    let mut b = [0u32; MIP_CHUNK * 2];
    let mut out = [0u32; MIP_CHUNK];
    let mut p0 = 0;
    while p0 < dw {
        let n = MIP_CHUNK.min(dw - p0);
        word_bytes(&mut a[..2 * n]).copy_from_slice(&texels[r0 + 8 * p0..][..8 * n]);
        if two_rows {
            word_bytes(&mut b[..2 * n]).copy_from_slice(&texels[r1 + 8 * p0..][..8 * n]);
        }
        let below = if two_rows { &b } else { &a };
        for ((o, t), u) in out[..n].iter_mut().zip(a.as_chunks::<2>().0).zip(below.as_chunks::<2>().0) {
            let box4 = [t[0], t[1], u[0], u[1]];
            let (mut even, mut odd) = (0x0002_0002u32, 0x0002_0002u32);
            for w in box4 {
                even += w & LANES;
                odd += (w >> 8) & LANES;
            }
            *o = ((even >> 2) & LANES) | (((odd >> 2) & LANES) << 8);
        }
        texels[dst + 4 * p0..][..4 * n].copy_from_slice(word_bytes(&mut out[..n]));
        p0 += n;
    }
}

/// How [`mip_box_row`] averages the texels of a format.
#[derive(Clone, Copy)]
struct MipTexel {
    /// bytes a texel
    bpp: usize,
    /// channels a texel, `bpp / comps` bytes each: 1 (u8), 2 (half), 4
    /// (float). The 10/10/10/2 word is one channel of 4.
    comps: usize,
    /// sRGB: red, green and blue average in linear space
    srgb: bool,
    /// the 10/10/10/2 word, averaged field by field
    rgb10a2: bool,
}

impl MipTexel {
    /// The averaging of `texfmt`, one of the formats [`box_filtered`] takes.
    fn of(texfmt: u8) -> MipTexel {
        let bpp = gles_texfmt_bytes(texfmt) as usize;
        let comps = if matches!(texfmt, GLES_TEXFMT_RGBA8 | GLES_TEXFMT_SRGB8_A8 | GLES_TEXFMT_RGBA16F) {
            4
        } else if is_narrow(texfmt) {
            bpp
        } else {
            1
        };
        MipTexel { bpp, comps, srgb: texfmt == GLES_TEXFMT_SRGB8_A8, rgb10a2: texfmt == GLES_TEXFMT_RGB10A2 }
    }
}

/// One destination row of the box filter for the formats and shapes
/// [`mip_box_row_u8`] does not take: `dw` texels at `dst`, each the mean of
/// the `bx` texels across (1 or 2) of each source row starting at `rows`
/// (byte offsets into `texels`; 1, 2 or 4 rows).
fn mip_box_row(texels: &mut [u8], rows: &[usize], bx: usize, dst: usize, dw: usize, f: MipTexel) {
    let MipTexel { bpp, comps, srgb, rgb10a2 } = f;
    let csize = bpp / comps;
    let mut scratch = [0u8; MIP_SCRATCH];
    let mut out = [0u8; MIP_OUT];
    /* each source row's part of the scratch, and the output texels a chunk
     * of it and of `out` holds */
    let stride = MIP_SCRATCH / rows.len();
    let chunk = (stride / (bx * bpp)).min(MIP_OUT / bpp);
    let mut p0 = 0;
    while p0 < dw {
        let n = chunk.min(dw - p0);
        let nb = n * bx * bpp;
        for (j, &r) in rows.iter().enumerate() {
            scratch[j * stride..][..nb].copy_from_slice(&texels[r + p0 * bx * bpp..][..nb]);
        }
        for p in 0..n {
            let mut srcs = [0usize; 8];
            let mut k = 0;
            for j in 0..rows.len() {
                for i in 0..bx {
                    srcs[k] = j * stride + (p * bx + i) * bpp;
                    k += 1;
                }
            }
            let d = p * bpp;
            if rgb10a2 {
                out[d..d + 4].copy_from_slice(&box_average_rgb10a2(&scratch, &srcs[..k]));
                continue;
            }
            for ch in 0..comps {
                let channel = &mut out[d + ch * csize..][..csize];
                box_average(&scratch, channel, &srcs[..k], ch * csize, srgb && ch < 3);
            }
        }
        texels[dst + p0 * bpp..][..n * bpp].copy_from_slice(&out[..n * bpp]);
        p0 += n;
    }
}

/// The texel formats glGenerateMipmap's CPU box filters average: the linear
/// chain's, an owned texture's ([`owned_generate_mipmap`]) and a 3D
/// texture's ([`generate_mipmap_3d`]) all take each of them.
fn box_filtered(texfmt: u8) -> bool {
    matches!(
        texfmt,
        GLES_TEXFMT_RGBA8
            | GLES_TEXFMT_SRGB8_A8
            | GLES_TEXFMT_RGBA16F
            | GLES_TEXFMT_R16F
            | GLES_TEXFMT_R32F
            | GLES_TEXFMT_RGB10A2
    ) || is_narrow(texfmt)
}

/// glGenerateMipmap of a cube, a 2D array or a 2D texture (one whose chain
/// the back end did not make: any format but RGBA8, or a refused chain) whose
/// storage the back end owns: filtered and tiled back by
/// [`owned_filter_levels`]. 1 when it is no such texture (the caller's linear
/// filter runs), 0 when the chain is made, -1 when the filter's buffer could
/// not be had or a level could not be read or written. The caller checked the
/// format ([`box_filtered`]): the filter here takes every one the linear
/// filter does, which must never run over an owned texture's tiles. `range`:
/// the levels it makes and the one it makes them from.
fn owned_generate_mipmap(c: &mut GlContext, ti: usize, range: MipRange) -> i32 {
    let t = &c.objs_ref().textures[ti];
    if t.target == GL_TEXTURE_3D || owned_layout_of(t).is_none() || t.mem.cpu.is_null() {
        return 1;
    }
    if !settle_for_read(c, ti) {
        return -1;
    }
    let t = &c.objs_ref().textures[ti];
    if !owned_filter_levels(t, range.base, range.end(u32::from(t.chain_levels))) {
        return -1;
    }
    let t = &mut c.objs().textures[ti];
    // SAFETY: the whole CPU mapping of the allocation.
    unsafe { osal::cache_flush(t.mem.cpu, t.mem.size) };
    stamp_texels(t);
    chain_generated(t, range);
    0
}

/// Rows of a level [`owned_filter_levels`] makes at a time: one row of 4x4
/// tiles, so that no tile of an owned layout is read or written twice.
const MIP_BAND_ROWS: u32 = 4;

/// Make levels `base + 1` to `end - 1` of texture `t`, whose storage the back
/// end owns, each box-filtered from the level before it ([`mip_box_row`]):
/// 2x2 a layer, 2x2x2 for a 3D texture, and one texel along a side already 1
/// long (docs/notes/gc-tiled-storage.md row 8). [`MIP_BAND_ROWS`] rows at a
/// time: the source rows they need are untiled (`read_texels`) into one heap
/// buffer, filtered there and tiled back (`write_texels`). The buffer holds
/// at most 18 rows of level `base`, whatever the level's height.
///
/// False when the buffer was refused (no level has changed) or the back end
/// could not read or write a band. No kick may use the texture any more.
fn owned_filter_levels(t: &GlTexture, base: u32, end: u32) -> bool {
    if end <= base + 1 {
        return true;
    }
    let three_d = t.target == GL_TEXTURE_3D;
    let slices = |l: u32| if three_d { depth_at(t, l) } else { u32::from(t.layers.max(1)) };
    /* the box of a texel of level `l`: 2 along each axis that halves */
    let box_of = |l: u32| {
        let (w, h) = level_size(t, l - 1);
        (1 + u32::from(w > 1), 1 + u32::from(h > 1), 1 + u32::from(three_d && slices(l - 1) > 1))
    };
    let texel = MipTexel::of(t.texfmt);
    let row_bytes = |l: u32| level_size(t, l).0 as usize * texel.bpp;
    /* the bytes of a band of level `l`: its source rows, its own rows */
    let band_bytes = |l: u32| {
        let (_, by, bz) = box_of(l);
        let rows = level_size(t, l).1.min(MIP_BAND_ROWS);
        ((rows * by * bz) as usize * row_bytes(l - 1), rows as usize * row_bytes(l))
    };
    /* the first level's band is the largest */
    let (src_bytes, dst_bytes) = band_bytes(base + 1);
    // SAFETY: the host heap; freed below.
    let buf = unsafe { util::malloc(src_bytes + dst_bytes) } as *mut u8;
    if buf.is_null() {
        return false;
    }
    // SAFETY: the allocation above, ours alone until it is freed. Written
    // whole first: the heap's bytes are not initialised.
    let band = unsafe {
        core::ptr::write_bytes(buf, 0, src_bytes + dst_bytes);
        core::slice::from_raw_parts_mut(buf, src_bytes + dst_bytes)
    };
    let b = owned_bind(t);
    let mut make = |l: u32| -> bool {
        let (bx, by, bz) = box_of(l);
        let ((sw, _), (dw, dh)) = (level_size(t, l - 1), level_size(t, l));
        let (src_row, dst_row) = (row_bytes(l - 1), row_bytes(l));
        for z in 0..slices(l) {
            for y in (0..dh).step_by(MIP_BAND_ROWS as usize) {
                let rows = (dh - y).min(MIP_BAND_ROWS);
                let slab = (rows * by) as usize * src_row;
                for (kz, to) in (0..bz).zip(band.chunks_exact_mut(slab)) {
                    let (level, layer) = (l as u8 - 1, z * bz + kz);
                    let r = TexelRect { level, layer, x: 0, y: y * by, w: sw, h: rows * by, ..Default::default() };
                    // SAFETY: `to` holds the rectangle's rows.
                    if !unsafe { hooks::read_texels(&b, &r, to.as_mut_ptr(), src_row as u32) } {
                        return false;
                    }
                }
                for i in 0..rows as usize {
                    let mut from = [0usize; 4];
                    let n = (by * bz) as usize;
                    for (k, at) in from[..n].iter_mut().enumerate() {
                        let (ky, kz) = (k % by as usize, k / by as usize);
                        *at = kz * slab + (i * by as usize + ky) * src_row;
                    }
                    mip_box_row(band, &from[..n], bx as usize, src_bytes + i * dst_row, dw as usize, texel);
                }
                let r = TexelRect { level: l as u8, layer: z, x: 0, y, w: dw, h: rows, ..Default::default() };
                // SAFETY: the band's own rows lie behind its source rows.
                if !unsafe { hooks::write_texels(&b, &r, band[src_bytes..].as_ptr(), dst_row as u32) } {
                    return false;
                }
            }
        }
        true
    };
    let made = (base + 1..end).all(&mut make);
    // SAFETY: from util::malloc above; `band` is not used again.
    unsafe { util::free(buf as *mut c_void) };
    made
}

/// The levels one glGenerateMipmap reads and makes ([`mip_range`]).
#[derive(Clone, Copy)]
struct MipRange {
    /// the level the others derive from, left as it is
    base: u32,
    /// the last level made; none is when it is not above `base`
    last: u32,
}

impl MipRange {
    /// One past the last level made in a store that holds `held` levels.
    fn end(self, held: u32) -> u32 {
        (self.last + 1).min(held).min(CAP_MIP_LEVELS as u32)
    }

    /// The bits (one a level) of the levels made.
    fn bits(self) -> u16 {
        let below = |l: u32| (1u32 << l.min(16)) - 1;
        (below(self.last + 1) & !below(self.base + 1)) as u16
    }
}

/// The levels glGenerateMipmap makes of texture `t`, `None` when its base
/// level has no image. ES 3.0.6 3.8.10.5: levels level_base + 1 through q
/// are replaced by arrays derived from the level_base array, "All other
/// mipmap arrays, including the level_base array, are left unchanged";
/// q = min(p, level_max), p the chain's last level (3.8.10.4). An immutable
/// texture clamps level_base to its levels, level_max to
/// [level_base, levels - 1], and has p = levels - 1 (3.8.10, 3.8.10.4). A
/// base array nobody specified was not specified with a format the command
/// takes: GL_INVALID_OPERATION (3.8.10.5).
///
/// ES 2.0 has neither parameter (3.7.11): level 0 and the whole chain.
fn mip_range(t: &GlTexture) -> Option<MipRange> {
    let levels = if t.target == GL_TEXTURE_3D {
        chain_levels_3d(t.width, t.height, u32::from(t.layers))
    } else {
        u32::from(context::gl_mip_levels(t.width, t.height))
    };
    let p = levels.clamp(1, 15) - 1;
    if crate::REPORT_ES2 {
        return Some(MipRange { base: 0, last: p });
    }
    let base = u32::try_from(t.base_level).unwrap_or(0);
    let max = u32::try_from(t.max_level_set).unwrap_or(0);
    if t.immutable && t.immutable_levels > 0 {
        let last = u32::from(t.immutable_levels) - 1;
        let base = base.min(last);
        return Some(MipRange { base, last: max.clamp(base, last).min(p) });
    }
    if base >= 16 || (t.level_defined >> base) & 1 == 0 {
        return None;
    }
    Some(MipRange { base, last: max.min(p) })
}

/// glGenerateMipmap made the levels of `range`: they exist as far as
/// completeness goes, whether the store holds them or not (a chain it cannot
/// hold is sampled from its base), and the back end is told of those it
/// holds. The other levels' record stays as it was.
fn chain_generated(t: &mut GlTexture, range: MipRange) {
    let end = range.end(u32::from(t.chain_levels)) as u8;
    t.levels = t.levels.max(end);
    t.levels_written = t.levels_written.max(end);
    if crate::REPORT_ES2 {
        /* level 0 included, as it always was there */
        t.level_defined = range.bits() | 1;
        t.level_bad = 0;
    } else {
        t.level_defined |= range.bits();
        t.level_bad &= !range.bits();
    }
    for f in t.level_faces.iter_mut().take(range.last as usize + 1).skip(range.base as usize + 1) {
        *f = 0x3f;
    }
}

/// Are the texels of texture `ti` still the cleared zeros of its allocation:
/// nothing written by the CPU (`GlTexture::cpu_wrote`), nothing rendered by
/// a job (`pe_order`, [`framebuffer::texture_target_use`]) and no sibling of
/// an EGLImage that could write them? A glClear waiting to be merged into the
/// next draw goes out first, so that one into the texture counts.
///
/// Asked only where [`take_pe_order`] reads the flag, RGBA8 bytes on a
/// backend with B,G,R,A targets; false everywhere else, where `cpu_wrote`
/// stays false in a render target and says nothing about the texels.
fn texels_unwritten(c: &mut GlContext, ti: usize) -> bool {
    let t = &c.objs_ref().textures[ti];
    if !backend::rt_rgba8888_is_bgra()
        || !backend::gles_texfmt_is_rgba8_bytes(t.texfmt)
        || t.cpu_wrote
        || t.pe_order
        || t.external
    {
        return false;
    }
    flush_clear_into(c, ti);
    framebuffer::texture_target_use(c, ti) == 0
}

/// Make the levels after the base level from it ([`mip_range`]): the back
/// end's chain, or a box filter (CPU; the chain is CPU-visible).
#[no_mangle]
pub unsafe extern "C" fn glGenerateMipmap(target: GLenum) {
    const FUNC: &str = "glGenerateMipmap";
    gl_trace!(glGenerateMipmap);
    let Some(c) = context::current() else { return };

    if binding_for(c, target).is_none() {
        c.set_error(GL_INVALID_ENUM, FUNC);
        return;
    }
    let ti = active_texture(c, target).filter(|&ti| {
        let t = &c.objs().textures[ti];
        /* a decoded compressed texture has no mip chain to make (ES 3.0 3.8.14) */
        !t.mem.impl_.is_null() && t.block_bytes == 0 && t.decoded_from == 0
    });
    let Some(ti) = ti else {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    };
    /* A cube map must have all six faces specified at one size, in both
     * versions (ES 2.0 3.7.10): a face given a different size laid the
     * storage out again and cleared the record. */
    let t = &c.objs_ref().textures[ti];
    let Some(range) = mip_range(t) else {
        c.set_error(GL_INVALID_OPERATION, FUNC); /* the base level has no image */
        return;
    };
    /* ES 3.0.6 3.8.13 asks it of the base level's faces: `faces_set` is
     * level 0's record, `level_faces` the other levels' */
    let faces = match range.base {
        0 => t.faces_set,
        l => t.level_faces.get(l as usize).copied().unwrap_or(0),
    };
    if t.target == GL_TEXTURE_CUBE_MAP && faces != 0x3f {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    /* ES 2.0 without GL_OES_texture_npot: a level-0 image that is not a power
     * of two has no mip chain, so asking for one is an error rather than the
     * no-op below (NPOT_RESTRICTED). With the extension, as in ES 3.0, it has
     * one: glmark2's terrain asks for the chain of an 800x600 texture. */
    let npot = !is_pot(t.width) || !is_pot(t.height);
    if NPOT_RESTRICTED && npot {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    /* A depth texture has no generated chain: GL_OES_depth_texture
     * ("GenerateMipmap will generate INVALID_OPERATION error for a depth
     * texture"), and ES 3.0.6 3.8.9 (the base level must be colour-renderable
     * and filterable). It was a silent no-op. */
    if matches!(t.format, GL_DEPTH_COMPONENT | GL_DEPTH_STENCIL) {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    /* ES 3.0.6 3.8.10.5: the base level has an unsized format, or a sized
     * one that is both colour-renderable and texture-filterable. Of the
     * original tables' formats SRGB8 is not renderable (table 3.13; its
     * class is SRGB8_ALPHA8's, told apart by the base format), and R32F and
     * RGBA32F are not filterable (RGBA32F held as halves shows only in
     * `rgba32f`). Of es3_formats' the rule takes RGB10_A2, in its own
     * class (the 10/10/10/2 word, which the box filter below averages field
     * by field, `box_average_rgb10a2`) or stored as RGBA8 (the fallback),
     * and RGB16F where GL_EXT_color_buffer_half_float makes it renderable.
     * The ES 2.0 report has no such formats by name and keeps its answers. */
    if !crate::REPORT_ES2
        && ((t.texfmt == GLES_TEXFMT_SRGB8_A8 && t.format == GL_RGB) || t.texfmt == GLES_TEXFMT_R32F || t.rgba32f)
    {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    if let Some(e) = es3_formats::by_index(t.es3_fmt) {
        let allowed = match e.internalformat {
            GL_RGB10_A2 => matches!(t.texfmt, GLES_TEXFMT_RGBA8 | GLES_TEXFMT_RGB10A2),
            GL_RGB16F => crate::gl::state::extension_listed("GL_EXT_color_buffer_half_float"),
            _ => false,
        };
        if !allowed {
            c.set_error(GL_INVALID_OPERATION, FUNC);
            return;
        }
    }
    if !crate::REPORT_ES2 && (range.last <= range.base || (t.level_bad >> range.base) & 1 != 0) {
        /* no level after the base level up to GL_TEXTURE_MAX_LEVEL; or a
         * base level that does not fit the store's chain, whose texels are
         * held nowhere: the texture stays incomplete, as it is */
        return;
    }
    /* an EGLImage's storage has no place for the levels: the texture leaves
     * it, or stays as it is when there is no memory */
    if t.external && !t.mem.cpu.is_null() && box_filtered(t.texfmt) && !chain_leaves_image(c, ti) {
        c.set_error(GL_OUT_OF_MEMORY, FUNC);
        return;
    }
    let t = &c.objs_ref().textures[ti];
    /* the levels made here have the base level's format (ES 3.0.6 3.8.9) */
    generated_level_formats(c.group, ti, t.serial, range.base as usize, range.last as usize);
    let filtered = !t.mem.cpu.is_null() && box_filtered(t.texfmt) && !t.external;
    let is_3d = t.target == GL_TEXTURE_3D;
    /* glmark2's terrain asks for the chain of two targets it has not drawn
     * yet: their levels are zeros whoever makes them, and the flag must stay
     * false, or their first render converts every texel (take_pe_order) */
    let unwritten = texels_unwritten(c, ti);
    if is_3d {
        generate_mipmap_3d(c, ti, range, filtered, unwritten);
        return;
    }
    let t = &c.objs_ref().textures[ti];
    /* A NPOT image has one level until its chain is asked for: laid out now
     * where the backend holds one (grow_npot_chain), after the kicks using
     * the texture, whose texels are copied across. Elsewhere nothing is
     * waited for: glmark2's terrain asks again every frame for a texture it
     * has just rendered into. */
    if npot && filtered && t.chain_levels < 2 && (npot_mip_chains(t.layers as u32) || packed_stack(t)) {
        if !settle_for_read(c, ti) {
            c.set_error(GL_OUT_OF_MEMORY, FUNC);
            return;
        }
        let mut oom = false;
        grow_npot_chain(&mut c.objs().textures[ti], unwritten, &mut oom);
        if oom {
            /* a failed clear of the new chain leaves the flag true */
            c.set_error(GL_OUT_OF_MEMORY, FUNC);
            return;
        }
        if unwritten {
            /* settled and laid out again, both of which mark the texels
             * written: the new storage is cleared and nothing wrote it */
            c.objs().textures[ti].cpu_wrote = false;
        }
    }
    let t = &mut c.objs().textures[ti];
    if t.chain_levels < 2 {
        /* No chain in the store: a NPOT image where the backend keeps one
         * level (a PowerVR NPOT array, npot_mip_chains), or a 1x1. GL's chain exists
         * all the same (ES 2.0 3.7.11), so the texture is complete under a
         * mipmap filter and samples its base level. It was left incomplete,
         * and an ES 3.0 build sampled such a texture black. */
        chain_generated(t, range);
        return;
    }
    if !filtered {
        /* no CPU view of the texels, a packed format, or an image (one
         * level): the texture keeps its base level and samples without
         * mipmaps */
        return;
    }
    /* A backend that keeps level 0 of a render target as its jobs rendered
     * it (the V3D's render image), or that draws the levels into this
     * storage itself (the PowerVR's per-level quad, src/pvr/backend.rs
     * pvr_generate_mipmap), may make the chain on the GPU
     * (backend::generate_mipmap): nothing is filtered or stamped here, the
     * storage's levels 1.. stay as they are until the backend hands the
     * chain back (chain_back, before any CPU read or write of them), and the
     * record says the chain exists, as below. A PowerVR NPOT chain laid out
     * as its power-of-two extent (pot_chain: glmark2's 800x600 terrain) is
     * offered too; the backend knows that layout, it is the one its TPU
     * walks. So is the GC7000's (src/vivante/mipmap.rs gc_generate_mipmap):
     * every level at level 0's pitch (chain_pitch, mip_level_align), and a
     * texture a draw rendered into holds the pixel engine's B,G,R,A
     * (pe_order) -- glmark2's terrain and refract targets, rendered into
     * every frame -- which the bind carries as stride_texels and bgra; the
     * PowerVR and the V3D have neither (no mip_level_align, an RGBA8888
     * target in R,G,B,A order). A level above 0 attached to a
     * framebuffer is read and written by the GPU through the storage, so
     * such a texture keeps the CPU's chain. The clear waiting to be merged
     * into the next draw renders into the texture before this call in GL's
     * order, so it goes out first, as settle_texture sends it. A backend may
     * also draw only the large levels (MipChain::Prefix: the PowerVR, one
     * kick a level, src/pvr/backend.rs MIP_CPU_TAIL_TEXELS) and wait for
     * them; the levels after are filtered below from the last one it drew,
     * with its filter (mip_step_gpu_sample), so the chain is the one the GPU
     * would have made. Every backend makes the whole chain from level 0:
     * one whose base level is above 0, or that holds an image after the
     * last level to make (GL_TEXTURE_MAX_LEVEL), which must stay, is
     * filtered below. */
    let mut first = range.base as usize + 1;
    let mut gpu_sample = false;
    let t = &c.objs_ref().textures[ti];
    /* The V3D 7.1 table also makes a cube map's chain, one TFU job a face
     * (src/v3d/table71tex.rs `try_generate`); its bind says cube. Every
     * other build offers 2D textures alone, as before. */
    let cube = cfg!(feature = "gpu-v3d71") && t.target == GL_TEXTURE_CUBE_MAP && t.layers == 6;
    if ((t.target == GL_TEXTURE_2D && t.layers <= 1) || cube)
        && t.texfmt == GLES_TEXFMT_RGBA8
        && t.es3_fmt == 0
        && t.chain_levels >= 2
        && range.base == 0
        && (crate::REPORT_ES2 || (t.level_defined & !t.level_bad) >> (range.last + 1) == 0)
        && !t.bgra
        && !framebuffer::level_above_zero_attached(c, ti)
    {
        flush_clear_into(c, ti);
        /* the stamp the next draw's binding will carry: a backend that
         * keys its copy of level 0 on it (the V3D 7.1's) finds the one the
         * chain was made in. Read after the clear above, which renders. */
        let rendered = framebuffer::texture_target_use(c, ti);
        let t = &c.objs_ref().textures[ti];
        let mut bind = draw::texture_bind_2d(t);
        bind.target_kick = rendered;
        if cube {
            bind.type_ = backend::GLES_TEXTYPE_CUBE;
            bind.layers = 6;
        }
        let lost = backend::gpu_work_lost();
        match backend::generate_mipmap(&bind, t.chain_levels as u32) {
            backend::MipChain::Whole => {
                let t = &mut c.objs().textures[ti];
                t.chain_in_backend = true;
                chain_generated(t, range);
                return;
            }
            /* nothing of the chain is the backend's any more: no
             * chain_in_backend, and the CPU path below finds no kick */
            backend::MipChain::Prefix(n) => (first, gpu_sample) = (n as usize + 1, true),
            /* the backend lost GPU work on the way, level 0's render perhaps.
             * It has counted that, and no later wait need fail for it: the
             * CPU must not filter a level 0 that was never drawn */
            backend::MipChain::None if backend::gpu_work_lost() != lost => {
                c.set_error(GL_OUT_OF_MEMORY, FUNC);
                return;
            }
            backend::MipChain::None => {}
        }
    }
    if unwritten {
        /* the CPU's filter would average zeros into the zeros the levels
         * hold since their allocation: record the chain and write nothing.
         * The stamp makes a backend copy of level 0 alone again. */
        let t = &mut c.objs().textures[ti];
        stamp_texels(t);
        t.cpu_wrote = false;
        chain_generated(t, range);
        return;
    }
    match owned_generate_mipmap(c, ti, range) {
        0 => return,
        1 => {}
        _ => {
            c.set_error(GL_OUT_OF_MEMORY, FUNC);
            return;
        }
    }
    /* the chain is rewritten in place: no kick may still read or write it */
    if !settle_for_read(c, ti) {
        c.set_error(GL_OUT_OF_MEMORY, FUNC);
        return;
    }
    let t = &mut c.objs().textures[ti];
    // SAFETY: the texture owns its live allocation and no kick uses it any
    // more (settled above); nothing else refers to the bytes while the
    // slice lives.
    let Some(texels) = t.mem.bytes_mut() else {
        return;
    };

    /* Each face/layer filters on its own: the destination row y belongs to
     * face y / dfh, and its source rows start at that face's base. Walking
     * the stacked image as one tall texture blends two faces together once
     * the face height reaches one row. Rows sit at the pair-padded pitch,
     * which matters for the 1-texel-wide tail levels. Float texels (Quick
     * 3D's HDR environment maps) average as floats (upstream 2c48538). */
    let bpp = gles_texfmt_bytes(t.texfmt) as usize;
    /* sRGB texels average in linear space: red, green and blue decoded,
     * averaged and encoded again (ES 3.0.6 3.8.9 leaves the filter to the
     * implementation, which samples in linear space, 3.8.16); alpha is
     * linear already */
    let srgb = t.texfmt == GLES_TEXFMT_SRGB8_A8;
    /* the 10/10/10/2 word: one "channel" of 4 bytes below, averaged field
     * by field rather than as a float (`box_average_rgb10a2`) */
    let rgb10a2 = t.texfmt == GLES_TEXFMT_RGB10A2;
    let comps = if matches!(t.texfmt, GLES_TEXFMT_RGBA8 | GLES_TEXFMT_SRGB8_A8 | GLES_TEXFMT_RGBA16F) {
        4usize
    } else if is_narrow(t.texfmt) {
        bpp /* one byte a channel: L, A, R, L and A, or R and G */
    } else {
        1
    };
    let csize = bpp / comps; /* 1 (u8), 2 (half), 4 (float or the packed word) */
    let layers = t.layers.max(1) as usize;
    let (mut w, mut fh) = (t.width as usize, t.height as usize);
    /* start from the base level, or from the last level of a prefix the
     * backend drew (RGBA8, one layer, as the offer above asks) */
    for _ in 1..first {
        (w, fh) = ((w / 2).max(1), (fh / 2).max(1));
    }

    // SAFETY: the whole CPU mapping of the allocation.
    osal::cache_invd(t.mem.cpu, t.mem.size);
    let t0 = osal::clock_ns();
    let mut read_bytes = 0u64;
    let wide_u8 = csize == 1 && !srgb && !rgb10a2 && bpp <= 4;
    /* A NPOT chain's odd step (75 -> 37, 3 -> 1) is the GPU's bilinear sample
     * of the level above, not a 2x2 box that drops the last texel (gl_test
     * 250 miplevels, 800x600 levels 4..7 and 9): single-layer plain RGBA8
     * only; sRGB, float, narrow and layered chains keep the box. */
    let odd_step_gpu = t.texfmt == GLES_TEXFMT_RGBA8 && t.es3_fmt == 0 && layers == 1;
    for l in first..range.end(u32::from(t.chain_levels)) as usize {
        let src = t.level_off[l - 1] as usize;
        let dst = t.level_off[l] as usize;
        let (dw, dfh) = (if w > 1 { w / 2 } else { 1 }, if fh > 1 { fh / 2 } else { 1 });
        let (sx, sy) = (if w > 1 { 2usize } else { 1 }, if fh > 1 { 2usize } else { 1 });
        let (sp, dp) = (t.level_pitch_at(l as u32 - 1) as usize, t.level_pitch_at(l as u32) as usize);

        read_bytes += (sx * sy * dw * dfh * layers * bpp) as u64;
        if gpu_sample || (odd_step_gpu && ((w > 1 && w % 2 == 1) || (fh > 1 && fh % 2 == 1))) {
            mip_step_gpu_sample(texels, (src, sp, w, fh), (dst, dp, dw, dfh));
            w = dw;
            fh = dfh;
            continue;
        }

        for y in 0..dfh * layers {
            /* the face this destination row belongs to, and the source row
             * its 2x2 box starts at inside that face */
            let sy0 = (y / dfh) * fh + (y % dfh) * sy;

            if wide_u8 && sx == 2 {
                let r0 = src + sy0 * sp * bpp;
                mip_box_row_u8(texels, (r0, r0 + sp * bpp), sy == 2, dst + y * dp * bpp, dw, bpp);
                continue;
            }
            let r0 = src + sy0 * sp * bpp;
            let rows = [r0, r0 + sp * bpp];
            let texel = MipTexel { bpp, comps, srgb, rgb10a2 };
            mip_box_row(texels, &rows[..sy], sx, dst + y * dp * bpp, dw, texel);
        }
        w = dw;
        fh = dfh;
    }
    {
        // SAFETY: single-threaded by the Global contract.
        let m = unsafe { MIP_CPU.get() };
        if let (Some(a), Some(b)) = (t0, osal::clock_ns()) {
            m[0] += b.saturating_sub(a);
        }
        m[1] += read_bytes;
        m[2] += 1;
    }
    // SAFETY: as above.
    osal::cache_flush(t.mem.cpu, t.mem.size);
    chain_generated(t, range);
}

/// glGenerateMipmap of a 3D texture (the caller checked the format): each
/// level a 2x2x2 box over the one before it -- a side already 1 long is not
/// halved and its box is one texel along it -- into every level the store
/// holds: the stacked chain, or a grid's levels after level 0
/// (`texture_alloc_storage_3d`). The slices filter into each other, which
/// the per-layer 2D filter of `glGenerateMipmap` must not do for an array.
/// Without a CPU view or a format the box reads (`filtered` false) the chain
/// is recorded as there and keeps what it held, as a 2D one does. `unwritten`
/// ([`texels_unwritten`]): the levels hold the zeros the filter would make.
/// `range`: the levels to make and the one to make them from.
fn generate_mipmap_3d(c: &mut GlContext, ti: usize, range: MipRange, filtered: bool, unwritten: bool) {
    const FUNC: &str = "glGenerateMipmap";
    let t = &c.objs_ref().textures[ti];
    let n = chain_levels_3d(t.width, t.height, u32::from(t.layers)).min(CAP_MIP_LEVELS as u32);
    let held = 1 + (1..n).take_while(|&l| level_held(t, l)).count() as u32;
    let (base, end) = (range.base, range.end(held));
    if filtered && end > base + 1 && unwritten {
        /* a backend copy of level 0 alone is made again */
        let t = &mut c.objs().textures[ti];
        stamp_texels(t);
        t.cpu_wrote = false;
    } else if filtered && end > base + 1 {
        /* the chain is rewritten in place: no kick may still read or write it */
        if !settle_for_read(c, ti) {
            c.set_error(GL_OUT_OF_MEMORY, FUNC);
            return;
        }
        let t = &c.objs_ref().textures[ti];
        // SAFETY: the whole CPU mapping of the allocation.
        unsafe { osal::cache_invd(t.mem.cpu, t.mem.size) };
        /* an owned texture's levels are tiled: they are filtered through the
         * hooks, and the loop below has none to make */
        let owned = owned_layout_of(t).is_some();
        if owned && !owned_filter_levels(t, base, end) {
            c.set_error(GL_OUT_OF_MEMORY, FUNC);
            return;
        }
        // SAFETY: the texture owns its live allocation and no kick uses it any
        // more (settled above); nothing else refers to the bytes while the
        // slice lives (`t` is read for the layout only).
        let Some(texels) = (unsafe { t.mem.bytes_mut() }) else {
            return;
        };
        let texel = MipTexel::of(t.texfmt);
        let first = if owned { end } else { base + 1 };
        for l in first..end {
            let (sw, sh, sd) = (pot_level_side(t.width, l - 1), pot_level_side(t.height, l - 1), depth_at(t, l - 1));
            let (dw, dh, dd) = (pot_level_side(t.width, l), pot_level_side(t.height, l), depth_at(t, l));
            /* the box's extent along each axis: 2 where the side halved */
            let (bx, by, bz) = (1 + usize::from(sw > 1), 1 + usize::from(sh > 1), 1 + usize::from(sd > 1));
            for z in 0..dd {
                for y in 0..dh {
                    let mut rows = [0usize; 4];
                    let mut k = 0;
                    for kz in 0..bz as u32 {
                        for ky in 0..by as u32 {
                            rows[k] = texel_offset_3d(t, l - 1, 0, y * by as u32 + ky, z * bz as u32 + kz);
                            k += 1;
                        }
                    }
                    mip_box_row(texels, &rows[..k], bx, texel_offset_3d(t, l, 0, y, z), dw as usize, texel);
                }
            }
        }
        // SAFETY: as above.
        unsafe { osal::cache_flush(t.mem.cpu, t.mem.size) };
    }
    let t = &mut c.objs().textures[ti];
    /* a grid's levels above 0 are not the backend's (`levels` stays 1) */
    if filtered && end > base + 1 && t.grid_cols == 0 {
        t.levels = t.levels.max(end as u8);
        t.levels_written = t.levels_written.max(end as u8);
    }
    /* the levels exist as far as completeness goes, held or not */
    t.level_defined |= range.bits();
    t.level_bad &= !range.bits();
}

/// The box filter of one texel of the RGB10A2 class (`GLES_TEXFMT_RGB10A2`:
/// one little-endian word, red in the low 10 bits, alpha in the top 2,
/// unsigned normalised): each of the four fields is the mean of that field
/// over the texels of `texels` at `srcs`, rounded half up as a byte channel
/// is (`box_average`), and the word is packed again, returned as its bytes.
/// Averaging the word byte by byte would mix alpha's two bits with blue's,
/// and as a float would be nonsense (docs/notes/v3d-rgb10a2.md (d)).
fn box_average_rgb10a2(texels: &[u8], srcs: &[usize]) -> [u8; 4] {
    let n = srcs.len() as u32;
    let mut sums = [0u32; 4];
    for &s in srcs {
        let w = u32::from_le_bytes([texels[s], texels[s + 1], texels[s + 2], texels[s + 3]]);
        sums[0] += w & 0x3ff;
        sums[1] += (w >> 10) & 0x3ff;
        sums[2] += (w >> 20) & 0x3ff;
        sums[3] += w >> 30;
    }
    let mean = |sum: u32| (sum + n / 2) / n;
    let w = mean(sums[0]) | (mean(sums[1]) << 10) | (mean(sums[2]) << 20) | (mean(sums[3]) << 30);
    w.to_le_bytes()
}

/// One channel of the box filter: the mean of the channel of `out.len()`
/// bytes at `ch` of the texels of `texels` at `srcs`, written into `out` --
/// rounded to nearest for a byte, as a half or a float otherwise. An `srgb`
/// byte channel is decoded, averaged in linear space and encoded again.
fn box_average(texels: &[u8], out: &mut [u8], srcs: &[usize], ch: usize, srgb: bool) {
    let csize = out.len();
    if srgb {
        let sum: f32 = srcs.iter().map(|&s| super::srgb::decode(texels[s + ch])).sum();
        out[0] = super::srgb::encode(sum / srcs.len() as f32);
        return;
    }
    if csize == 1 {
        let sum: u32 = srcs.iter().map(|&s| u32::from(texels[s + ch])).sum();
        let n = srcs.len() as u32;
        out[0] = ((sum + n / 2) / n) as u8;
        return;
    }
    let mut sum = 0.0f32;
    for &s in srcs {
        let p = s + ch;
        sum += if csize == 2 {
            draw::half_to_float(u16::from_le_bytes([texels[p], texels[p + 1]]))
        } else {
            f32::from_le_bytes([texels[p], texels[p + 1], texels[p + 2], texels[p + 3]])
        };
    }
    sum /= srcs.len() as f32;
    if csize == 2 {
        out.copy_from_slice(&float_to_half(sum).to_le_bytes());
    } else {
        out.copy_from_slice(&sum.to_le_bytes());
    }
}

/// Is `param` a value GL ES 3.0 accepts for `pname` (the modelled ones)?
pub(super) fn valid_tex_param(pname: GLenum, param: GLint) -> bool {
    let p = param as GLenum;
    match pname {
        GL_TEXTURE_WRAP_R => matches!(p, GL_REPEAT | GL_CLAMP_TO_EDGE | GL_MIRRORED_REPEAT),
        GL_TEXTURE_COMPARE_MODE => matches!(p, GL_NONE | GL_COMPARE_REF_TO_TEXTURE),
        GL_TEXTURE_COMPARE_FUNC => (GL_NEVER..=GL_ALWAYS).contains(&p),
        GL_TEXTURE_MIN_FILTER => matches!(
            p,
            GL_NEAREST
                | GL_LINEAR
                | GL_NEAREST_MIPMAP_NEAREST
                | GL_LINEAR_MIPMAP_NEAREST
                | GL_NEAREST_MIPMAP_LINEAR
                | GL_LINEAR_MIPMAP_LINEAR
        ),
        GL_TEXTURE_MAG_FILTER => matches!(p, GL_NEAREST | GL_LINEAR),
        GL_TEXTURE_SRGB_DECODE_EXT => matches!(p, GL_DECODE_EXT | GL_SKIP_DECODE_EXT),
        GL_TEXTURE_WRAP_S | GL_TEXTURE_WRAP_T => matches!(p, GL_REPEAT | GL_CLAMP_TO_EDGE | GL_MIRRORED_REPEAT),
        GL_TEXTURE_SWIZZLE_R | GL_TEXTURE_SWIZZLE_G | GL_TEXTURE_SWIZZLE_B | GL_TEXTURE_SWIZZLE_A => {
            matches!(p, GL_RED | GL_GREEN | GL_BLUE | GL_ALPHA | GL_ZERO | GL_ONE)
        }
        _ => true,
    }
}

/// The texture parameter names ES 3.0 adds to the four of ES 2.0: a
/// `report-es2` build refuses them with GL_INVALID_ENUM in glTexParameter*
/// and glGetTexParameter* alike (the immutable-state names included: they
/// are not in the table either).
///
/// ES 2.0.25 (read from the extracted build/es_full_spec_2.0.25.txt), 3.7.4:
///
/// ```text
/// pname is a symbolic constant indicating the parameter to be set; the
/// possible constants and corresponding parameters are summarized in table 3.10.
/// ```
///
/// Table 3.10 lists TEXTURE_WRAP_S, TEXTURE_WRAP_T, TEXTURE_MIN_FILTER and
/// TEXTURE_MAG_FILTER. 6.1.3, GetTexParameter: "value must be one of the
/// symbolic values in table 3.10."
fn es3_only_tex_param(pname: GLenum) -> bool {
    /* an extension's parameter follows the extension, not the version */
    if pname == GL_TEXTURE_SRGB_DECODE_EXT {
        return !srgb_decode_exposed();
    }
    crate::REPORT_ES2
        && !matches!(pname, GL_TEXTURE_WRAP_S | GL_TEXTURE_WRAP_T | GL_TEXTURE_MIN_FILTER | GL_TEXTURE_MAG_FILTER)
}

/// glTexParameteri on the fetched context (the callers trace glTexParameteri).
fn tex_parameter_i(c: &mut GlContext, target: GLenum, pname: GLenum, param: GLint) {
    tex_parameter(c, target, pname, param, param as GLfloat);
}

/// glTexParameter{i,f}: `iv` the value as an integer, `fv` as a float (the
/// LOD parameters keep the fraction, ES 3.0 3.8.7).
fn tex_parameter(c: &mut GlContext, target: GLenum, pname: GLenum, param: GLint, fv: GLfloat) {
    const FUNC: &str = "glTexParameteri";

    if binding_for(c, target).is_none() || es3_only_tex_param(pname) {
        c.set_error(GL_INVALID_ENUM, FUNC);
        return;
    }
    let Some(ti) = active_texture(c, target) else {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    };
    if !valid_tex_param(pname, param) {
        c.set_error(GL_INVALID_ENUM, FUNC); /* the value is not one the parameter takes */
        return;
    }
    /* ES 3.0 3.8.7: a negative base or max level is a value error */
    if matches!(pname, GL_TEXTURE_BASE_LEVEL | GL_TEXTURE_MAX_LEVEL) && param < 0 {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    let t = &mut c.objs().textures[ti];

    match pname {
        GL_TEXTURE_MIN_FILTER => t.min_filter = param as GLenum,
        GL_TEXTURE_MAG_FILTER => t.mag_filter = param as GLenum,
        GL_TEXTURE_WRAP_S => t.wrap_s = param as GLenum,
        GL_TEXTURE_WRAP_T => t.wrap_t = param as GLenum,
        /* The application knows how much of the chain it filled: Qt
         * prefilters a 512 light probe down to 16x16 and caps the sampler
         * here, and sampling past the cap reads memory nobody wrote. */
        GL_TEXTURE_MAX_LEVEL => {
            t.max_level = param.min(MAX_LEVEL_DEFAULT as GLint) as u8;
            t.max_level_set = param;
        }
        /* ES 3.0 parameters: stored and read back, not applied (the sampler
         * state the backends build has no LOD clamps, base level, swizzles
         * or depth compare yet). They were accepted and dropped until
         * 2026-09-24, and 80 dEQP-GLES3 state_query.texture cases read back
         * an error. */
        GL_TEXTURE_WRAP_R => t.wrap_r = param as GLenum,
        GL_TEXTURE_MIN_LOD => t.min_lod = fv,
        GL_TEXTURE_MAX_LOD => t.max_lod = fv,
        GL_TEXTURE_BASE_LEVEL => t.base_level = param,
        GL_TEXTURE_COMPARE_MODE => t.compare_mode = param as GLenum,
        GL_TEXTURE_COMPARE_FUNC => t.compare_func = param as GLenum,
        GL_TEXTURE_SRGB_DECODE_EXT => {
            let serial = t.serial;
            if let Some(e) = srgb_skip_row(c.group).get_mut(ti) {
                *e = SrgbSkip { serial, skip: param as GLenum == GL_SKIP_DECODE_EXT };
            }
        }
        GL_TEXTURE_SWIZZLE_R => t.swizzle[0] = param as u16,
        GL_TEXTURE_SWIZZLE_G => t.swizzle[1] = param as u16,
        GL_TEXTURE_SWIZZLE_B => t.swizzle[2] = param as u16,
        GL_TEXTURE_SWIZZLE_A => t.swizzle[3] = param as u16,
        _ => c.set_error(GL_INVALID_ENUM, FUNC),
    }
}

#[no_mangle]
pub unsafe extern "C" fn glTexParameteri(target: GLenum, pname: GLenum, param: GLint) {
    gl_trace!(glTexParameteri);
    let Some(c) = context::current() else { return };
    tex_parameter_i(c, target, pname, param);
}

#[no_mangle]
pub unsafe extern "C" fn glTexParameterf(target: GLenum, pname: GLenum, param: GLfloat) {
    gl_trace!(glTexParameterf);
    gl_trace!(glTexParameteri);
    let Some(c) = context::current() else { return };
    tex_parameter(c, target, pname, float_param_as_int(param), param);
}

#[no_mangle]
pub unsafe extern "C" fn glTexParameteriv(target: GLenum, pname: GLenum, params: *const GLint) {
    gl_trace!(glTexParameteriv);
    if params.is_null() {
        return;
    }
    gl_trace!(glTexParameteri);
    let Some(c) = context::current() else { return };
    // SAFETY: non-null; the application passes at least one value (not
    // necessarily aligned).
    tex_parameter_i(c, target, pname, params.read_unaligned());
}

#[no_mangle]
pub unsafe extern "C" fn glTexParameterfv(target: GLenum, pname: GLenum, params: *const GLfloat) {
    gl_trace!(glTexParameterfv);
    if params.is_null() {
        return;
    }
    gl_trace!(glTexParameteri);
    let Some(c) = context::current() else { return };
    // SAFETY: non-null; the application passes at least one value (not
    // necessarily aligned).
    let v = params.read_unaligned();
    tex_parameter(c, target, pname, float_param_as_int(v), v);
}

/// A float given to an integer parameter: rounded to the nearest (ES 3.0
/// 2.3.1), and a float that names an enum is that enum exactly.
fn float_param_as_int(v: GLfloat) -> GLint {
    round_to_int(v)
}

/// The nearest integer, halves away from zero, saturating (no libm here:
/// the crate builds for targets with no operating system).
fn round_to_int(v: GLfloat) -> GLint {
    (if v >= 0.0 { v + 0.5 } else { v - 0.5 }) as GLint
}

/// glGetTexParameteriv's value, or `None` after raising the error.
fn get_tex_parameter_i(c: &mut GlContext, target: GLenum, pname: GLenum) -> Option<GLint> {
    /* the LODs are floats, returned rounded to the nearest integer (ES 3.0 6.1.2) */
    get_tex_parameter(c, target, pname).map(|v| match v {
        TexParam::I(i) => i,
        TexParam::F(f) => round_to_int(f),
    })
}

/// A texture parameter's value in the type it is kept in.
enum TexParam {
    I(GLint),
    F(GLfloat),
}

/// glGetTexParameter{i,f}v's value, or `None` after raising the error.
fn get_tex_parameter(c: &mut GlContext, target: GLenum, pname: GLenum) -> Option<TexParam> {
    const FUNC: &str = "glGetTexParameteriv";

    if binding_for(c, target).is_none() || es3_only_tex_param(pname) {
        c.set_error(GL_INVALID_ENUM, FUNC);
        return None;
    }
    let Some(ti) = active_texture(c, target) else {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return None;
    };
    let t = &c.objs_ref().textures[ti];

    let v = match pname {
        GL_TEXTURE_MIN_FILTER => t.min_filter as GLint,
        GL_TEXTURE_MAG_FILTER => t.mag_filter as GLint,
        GL_TEXTURE_WRAP_S => t.wrap_s as GLint,
        GL_TEXTURE_WRAP_T => t.wrap_t as GLint,
        GL_TEXTURE_IMMUTABLE_FORMAT => t.immutable as GLint,
        /* ES 3.0 6.1.3: the levels glTexStorage* was given; chain_levels is
         * what the store could hold, levels what it has filled */
        GL_TEXTURE_IMMUTABLE_LEVELS => {
            if t.immutable {
                t.immutable_levels as GLint
            } else {
                0
            }
        }
        GL_TEXTURE_WRAP_R => t.wrap_r as GLint,
        GL_TEXTURE_BASE_LEVEL => t.base_level,
        GL_TEXTURE_MAX_LEVEL => t.max_level_set,
        GL_TEXTURE_COMPARE_MODE => t.compare_mode as GLint,
        GL_TEXTURE_COMPARE_FUNC => t.compare_func as GLint,
        GL_TEXTURE_SRGB_DECODE_EXT => srgb_decode_of(c.group, t, ti) as GLint,
        GL_TEXTURE_SWIZZLE_R => t.swizzle[0] as GLint,
        GL_TEXTURE_SWIZZLE_G => t.swizzle[1] as GLint,
        GL_TEXTURE_SWIZZLE_B => t.swizzle[2] as GLint,
        GL_TEXTURE_SWIZZLE_A => t.swizzle[3] as GLint,
        GL_TEXTURE_MIN_LOD => return Some(TexParam::F(t.min_lod)),
        GL_TEXTURE_MAX_LOD => return Some(TexParam::F(t.max_lod)),
        _ => {
            c.set_error(GL_INVALID_ENUM, FUNC);
            return None;
        }
    };
    Some(TexParam::I(v))
}

#[no_mangle]
pub unsafe extern "C" fn glGetTexParameteriv(target: GLenum, pname: GLenum, params: *mut GLint) {
    gl_trace!(glGetTexParameteriv);
    let Some(c) = context::current() else { return };
    if params.is_null() {
        return;
    }
    if let Some(v) = get_tex_parameter_i(c, target, pname) {
        // SAFETY: non-null; the application passes room for one value (not
        // necessarily aligned).
        params.write_unaligned(v);
    }
}

#[no_mangle]
pub unsafe extern "C" fn glGetTexParameterfv(target: GLenum, pname: GLenum, params: *mut GLfloat) {
    gl_trace!(glGetTexParameterfv);
    if params.is_null() {
        return;
    }
    gl_trace!(glGetTexParameteriv);
    /* on an error (or without a context) nothing is written: "If the
     * generating command modifies values through a pointer argument, no
     * change is made to these values" (ES 2.0.25 2.5) */
    let v = match context::current().and_then(|c| get_tex_parameter(c, target, pname)) {
        Some(TexParam::I(i)) => i as GLfloat,
        Some(TexParam::F(f)) => f,
        None => return,
    };
    // SAFETY: non-null; the application passes room for one value (not
    // necessarily aligned).
    params.write_unaligned(v);
}

/// EGLImage target: the bound TEXTURE_2D takes `mem` (w x h, rows at the
/// pair-padded pitch, `surf_format` = GLES_SURF_*) as its storage without
/// owning it. -1 (texture unchanged) when there is no such texture, it is
/// immutable, or `mem` is smaller than those rows: the draws, uploads and
/// read-backs of the texture all walk that pitch, so a buffer with packed
/// odd-width rows would be sampled skewed and written past its end.
pub fn texture_attach_external(c: &mut GlContext, mem: &OsalGpuMem, w: u32, h: u32, surf_format: u8) -> i32 {
    texture_attach_external_pitched(c, mem, w, h, surf_format, 0)
}

/// [`texture_attach_external`] of storage laid out `pitch` pixels a row (0:
/// the pair-padded pitch), as an EGLImage's source left it: the texture
/// reads it at that pitch (`GlTexture::chain_pitch`).
pub fn texture_attach_external_pitched(
    c: &mut GlContext,
    mem: &OsalGpuMem,
    w: u32,
    h: u32,
    surf_format: u8,
    pitch: u32,
) -> i32 {
    texture_attach_external_laid_out(c, mem, w, h, surf_format, pitch, false)
}

/// [`texture_attach_external_pitched`], or with `tiled` the storage of an
/// EGLImage made from a texture whose layout the back end owns
/// ([`owned_layout_of`]): the texture takes the same owned layout for its
/// one level (`GlTexture::external_tiled`), so it samples and renders the
/// source's TILED resource in place. -1 (texture unchanged) when the back
/// end owns no layout for a 2D texture of that size and format now, the
/// layout's row is not `pitch` pixels (the image's record of it), or `mem`
/// is smaller than the layout.
pub(crate) fn texture_attach_external_laid_out(
    c: &mut GlContext,
    mem: &OsalGpuMem,
    w: u32,
    h: u32,
    surf_format: u8,
    pitch: u32,
    tiled: bool,
) -> i32 {
    let Some(ti) = active_2d_texture(c) else { return -1 };
    let bpp = if surf_format == GLES_SURF_RGB565 { 2 } else { 4 };
    let rows = if pitch == 0 { tex_pitch(w) } else { pitch };
    if w == 0
        || h == 0
        || w > context::MAX_SURFACE_SIDE
        || h > context::MAX_SURFACE_SIDE
        || mem.impl_.is_null()
        || (!tiled && (rows < tex_pitch(w) || (mem.size as u64) < rows as u64 * h as u64 * bpp))
        || c.objs().textures[ti].immutable
    {
        return -1;
    }
    let texfmt = if surf_format == GLES_SURF_RGB565 { GLES_TEXFMT_RGB565 } else { GLES_TEXFMT_RGBA8 };
    /* the owned layout of a one-level 2D texture of the image's size and
     * format: what owned_layout_of asks again for the texture below */
    let level0_off = if tiled {
        let Some(o) = hooks::owned_layout(backend::GLES_TEXTYPE_2D, texfmt, w, h, 1, 1) else {
            return -1;
        };
        let l0 = o.level[0];
        if o.levels != 1 || l0.pitch as u64 != u64::from(pitch) * bpp || (mem.size as u64) < u64::from(o.bytes) {
            return -1;
        }
        l0.off
    } else {
        0
    };
    /* a pending clear is of the storage the texture leaves, not the image's
     * (the same storage again: it stays pending) */
    if c.objs_ref().textures[ti].mem.gpu != mem.gpu {
        flush_clear_into(c, ti);
    }
    let t = &mut c.objs().textures[ti];

    context::release_storage(&mut t.mem, &mut t.external);
    t.mem = *mem;
    t.external = true;
    t.external_tiled = tiled;
    t.storage_deferred = false;
    stamp_texels(t); /* 0: an EGLImage's storage is never cached */
    t.storage_gen = context::respecified(t.serial, true);
    t.chain_in_backend = false;
    t.bgra = surf_format == GLES_SURF_XRGB8888;
    /* the image's own order says whether a render wrote it (the caller sets
     * it from the image, egl.rs); a native buffer's is the CPU's */
    t.pe_order = false;
    t.texfmt = texfmt;
    t.decoded_from = 0;
    t.es3_fmt = 0;
    t.rgba32f = false;
    t.unsized_depth = false;
    t.depth_bits = 0;
    t.block_w = 0;
    t.block_h = 0;
    t.block_bytes = 0;
    t.width = w;
    t.height = h;
    t.format = if surf_format == GLES_SURF_RGB565 { GL_RGB } else { GL_RGBA };
    t.type_ = if surf_format == GLES_SURF_RGB565 { GL_UNSIGNED_SHORT_5_6_5 } else { GL_UNSIGNED_BYTE };
    t.level_off[0] = level0_off;
    /* one level, at the pitch its source laid it out (0: the pair-padded
     * one; an owned layout's pitch is its own, no chain pitch) */
    t.chain_pitch = if tiled || rows == tex_pitch(w) { 0 } else { rows };
    t.pot_chain = false;
    t.layers = 1;
    t.bpp = gles_texfmt_bytes(t.texfmt) as u8;
    t.chain_levels = 1; /* one level: the image is a single 2D buffer */
    t.levels = 1;
    t.levels_written = 1;
    t.level_defined = 1;
    t.level_bad = 0;
    t.max_level = MAX_LEVEL_DEFAULT;
    /* an image names no internal format: it takes the unsized GL_RGBA's pairs */
    note_every_level_format(c, ti, GL_RGBA);
    0
}

/// The texture [`texture_attach_external`] just gave an image's storage
/// holds that image's channel order (`EglImage::pe_order`, egl.rs).
pub(crate) fn set_bound_2d_pe_order(c: &mut GlContext, pe_order: bool) {
    if let Some(ti) = active_2d_texture(c) {
        c.objs().textures[ti].pe_order = pe_order;
    }
}

/// The C name of [`texture_attach_external`], on the current context.
///
/// `_owner` is the EGLImage, for source compatibility with the C library's
/// signature; this port finds the storage record from `mem` (see
/// `gl_internal.h`), so the argument is not used.
///
/// # Safety
/// `mem` is null or a valid descriptor; `_owner` is not dereferenced.
#[no_mangle]
pub unsafe extern "C" fn gl_texture_attach_external(
    mem: *const OsalGpuMem,
    w: u32,
    h: u32,
    surf_format: u8,
    _owner: *mut c_void,
) -> i32 {
    // SAFETY: null or a valid descriptor (the caller's contract).
    let (Some(c), Some(mem)) = (context::current(), mem.as_ref()) else {
        return -1;
    };
    texture_attach_external(c, mem, w, h, surf_format)
}

#[no_mangle]
pub unsafe extern "C" fn glIsTexture(texture: GLuint) -> GLboolean {
    gl_trace!(glIsTexture);
    /* a generated name is a texture only once bound (it then has a target) */
    match context::current().and_then(|c| names::slot_of(c, Kind::Texture, texture).and_then(|s| c.texture_object(s))) {
        Some(_) => GL_TRUE_B,
        None => GL_FALSE_B,
    }
}

#[no_mangle]
pub unsafe extern "C" fn glDeleteTextures(n: GLsizei, textures: *const GLuint) {
    gl_trace!(glDeleteTextures);
    if n < 0 {
        context::set_error_no_ctx(GL_INVALID_VALUE, "glDeleteTextures");
        return;
    }
    let Some(c) = context::current() else { return };
    if textures.is_null() {
        return;
    }
    for i in 0..n as usize {
        // SAFETY: the application passes n names (GL contract), n >= 0; a
        // GLuint array is not assumed aligned.
        let Some(h) = names::slot_of(c, Kind::Texture, textures.add(i).read_unaligned()) else {
            continue;
        };
        if !c.objs().textures[h as usize].used {
            continue;
        }
        names::forget(c, Kind::Texture, h);
        /* an orphan has no name to unbind it by: a unit of this context
         * that holds one keeps it */
        if !c.objs().textures[h as usize].orphan {
            unbind_texture(c, h);
        }
        if framebuffer::texture_deleted(c, h) {
            /* still held by a framebuffer that is not bound or by another
             * context: the object stays, the name goes (framebuffer.rs, the
             * orphan rule) */
            c.objs().textures[h as usize].orphan = true;
        } else {
            free_texture(c, h);
        }
    }
}

/// What the units of `c` have bound, by target.
fn units(c: &mut GlContext) -> impl Iterator<Item = &mut GLuint> {
    (c.bound_texture_2d.iter_mut())
        .chain(c.bound_texture_cube.iter_mut())
        .chain(c.bound_texture_2d_array.iter_mut())
        .chain(c.bound_texture_3d.iter_mut())
}

/// A unit of `c` has texture slot `h` bound.
pub(super) fn units_hold(c: &GlContext, h: GLuint) -> bool {
    [&c.bound_texture_2d, &c.bound_texture_cube, &c.bound_texture_2d_array, &c.bound_texture_3d]
        .iter()
        .any(|units| units.contains(&h))
}

/// Every unit of `c` that has texture slot `from` bound has `to` instead: the
/// orphan in `from` moved there (`framebuffer::texture_orphan_moved`).
pub(super) fn units_follow(c: &mut GlContext, from: GLuint, to: GLuint) {
    for u in units(c).filter(|u| **u == from) {
        *u = to;
    }
}

/// Take `h` off every unit it is bound to.
fn unbind_texture(c: &mut GlContext, h: GLuint) {
    units_follow(c, h, 0);
}

/// Free a texture's slot: its storage and its name (the units it was on
/// were cleared by the delete).
pub(super) fn free_texture(c: &mut GlContext, h: GLuint) {
    free_texture_in(c.group, h, &mut |m| super::egl::image_storage_release(m));
}

/// The deleted textures of share group `group` that no live context holds any
/// more are freed: a context of the group went, with its units and its
/// framebuffers. `release_external` as for `context::destroy_with`.
pub(super) fn free_unheld_orphans(group: u8, release_external: &mut dyn FnMut(&OsalGpuMem)) {
    for h in 1..MAX_TEXTURES {
        let t = &context::objects(group).textures[h];
        if t.used && t.orphan && !context::contexts_of(group, None).any(|c| framebuffer::holds_texture(c, h as GLuint))
        {
            framebuffer::clear_target_mark_in(group, h);
            free_texture_in(group, h as GLuint, release_external);
        }
    }
}

/// [`free_texture`] of share group `group`, with the caller's own release of
/// EGLImage storage.
fn free_texture_in(group: u8, h: GLuint, release_external: &mut dyn FnMut(&OsalGpuMem)) {
    let t = &mut context::objects(group).textures[h as usize];
    if !t.used {
        return;
    }
    crate::backend::attachment_gone(context::ds_object_id(t.serial, true));
    /* the OSAL defers the free past the kicks that still sample it */
    context::release_storage_with(&mut t.mem, &mut t.external, release_external);
    zero_texture(t);
    t.max_level = MAX_LEVEL_DEFAULT; /* GL's default is "no clamp" */
    high_water::gave(Table::Textures, group);
    forget_depth_layer(group, h as usize);
}

/// glTexImage3D's record of level `level` of a 3D texture, and its storage:
/// level 0 lays the chain out ([`texture_alloc_storage_3d`]); a level above
/// it of the chain's size and level 0's format is recorded as defined, and
/// the caller writes its texels. A level of another size or format is
/// recorded as there and wrong (`level_bad`: the texture is incomplete under
/// a mipmap filter while it stands), its texels held nowhere; a 1x1x1 level
/// past a chain that already ran down to 1x1x1 is ignored, as for 2D.
///
/// A level before any level 0 lays out the chain whose level 0 is it doubled
/// `level` times, as glTexImage2D does (dEQP random_teximage2d uploads levels
/// in random order), and a later level 0 of that chain keeps the levels
/// already there. False when the storage could not be had.
fn tex_image_3d_level(
    c: &mut GlContext,
    ti: usize,
    level: u32,
    internalformat: GLint,
    (w, h, d): (u32, u32, u32),
    format: GLenum,
    type_: GLenum,
) -> bool {
    let t = &mut c.objs().textures[ti];
    let texfmt = texfmt_of(internalformat, t.render_wide);
    let es3 = es3_index(internalformat as GLenum);
    let bit = 1u16 << level.min(15);
    let same_format = |t: &GlTexture| t.format == format && t.es3_fmt == es3 && t.texfmt == texfmt;

    if level == 0 {
        let laid_out_for_it = !t.mem.impl_.is_null()
            && t.level_defined & 1 == 0
            && !t.immutable
            && !t.external
            && t.block_bytes == 0
            && (w, h, d) == (t.width, t.height, u32::from(t.layers))
            && w > 0
            && h > 0
            && d > 0
            && same_format(t);
        /* levels before it that laid out another chain: the ones that fit
         * this level 0's chain stay */
        let before_it = !t.mem.impl_.is_null()
            && t.level_defined & 1 == 0
            && t.level_defined != 0
            && !t.immutable
            && same_format(t);
        /* the kept levels are read on the CPU: after the renders into them */
        let mut unwritten = false;
        if !laid_out_for_it && before_it && relayout_3d_keeps(t, w, h, d, texfmt) != 0 {
            unwritten = texels_unwritten(c, ti);
            if !settle_for_read(c, ti) {
                return false;
            }
        }
        let t = &mut c.objs().textures[ti];
        if !laid_out_for_it {
            let ok = if before_it {
                relayout_3d_keeping_levels(t, w, h, d, texfmt, unwritten)
            } else {
                texture_alloc_storage_3d(t, w, h, d, texfmt) == 0
            };
            if !ok {
                return false;
            }
            t.format = format;
            t.decoded_from = 0;
            t.es3_fmt = es3;
            t.rgba32f = is_rgba32f(internalformat as GLenum);
            t.unsized_depth = is_unsized_depth(internalformat as GLenum);
        }
        t.level_defined |= 1;
        t.level_bad = (t.level_bad & !1) | u16::from(w == 0 || h == 0 || d == 0);
        t.type_ = type_;
        /* D16 and D24 are laid out alike (`same_format`): kept storage too */
        t.depth_bits = sized_depth_bits(internalformat as GLenum);
        return true;
    }
    let (w0, h0, d0) = (w << level, h << level, d << level);
    let side = MAX_3D_SIDE as u32;
    let implied = w > 0 && h > 0 && d > 0 && w0 <= side && h0 <= side && d0 <= side;
    if implied && t.mem.impl_.is_null() && t.level_defined & 1 == 0 {
        if texture_alloc_storage_3d(t, w0, h0, d0, texfmt) != 0 {
            return false;
        }
        t.level_defined = 0;
        t.format = format;
        t.type_ = type_;
        t.decoded_from = 0;
        t.es3_fmt = es3;
        t.rgba32f = is_rgba32f(internalformat as GLenum);
        t.unsized_depth = is_unsized_depth(internalformat as GLenum);
        t.depth_bits = sized_depth_bits(internalformat as GLenum);
    } else if implied
        && !t.mem.impl_.is_null()
        && t.level_defined & 1 == 0
        && !t.immutable
        && same_format(t)
        && (!level_held(t, level) || (w, h, d) != (level_size(t, level).0, level_size(t, level).1, depth_at(t, level)))
    {
        /* a later level before level 0 that does not fit the chain the first
         * one implied: the chain is the one THIS level implies, keeping the
         * levels that fit it too */
        let mut unwritten = false;
        if relayout_3d_keeps(t, w0, h0, d0, texfmt) != 0 {
            unwritten = texels_unwritten(c, ti);
            if !settle_for_read(c, ti) {
                return false;
            }
        }
        if !relayout_3d_keeping_levels(&mut c.objs().textures[ti], w0, h0, d0, texfmt, unwritten) {
            return false;
        }
    }
    let t = &mut c.objs().textures[ti];
    let (lw, lh) = level_size(t, level);
    let ld = depth_at(t, level);
    if !t.mem.impl_.is_null()
        && t.block_bytes == 0
        && level_held(t, level)
        && (w, h, d) == (lw, lh, ld)
        && same_format(t)
    {
        t.level_defined |= bit;
        t.level_bad &= !bit;
        /* a grid's levels above 0 are not the backend's (`levels` stays 1) */
        if t.grid_cols == 0 {
            if level + 1 > u32::from(t.levels) {
                t.levels = (level + 1) as u8;
            }
            if u32::from(t.levels_written) < level + 1 {
                t.levels_written = (level + 1) as u8;
            }
        }
        return true;
    }
    let past_the_chain = level >= chain_levels_3d(t.width, t.height, u32::from(t.layers))
        && (lw, lh, ld) == (1, 1, 1)
        && (w, h, d) == (1, 1, 1);
    if !past_the_chain {
        t.level_defined |= bit;
        t.level_bad |= bit;
    }
    true
}

/// Level `level` of 2D array `t` was specified at its size in the chain;
/// `same_format`: in level 0's internal format, without which the array is
/// incomplete under a mipmap filter.
fn record_array_level(t: &mut GlTexture, level: u32, same_format: bool) {
    let bit = 1u16 << level.min(15);
    t.level_defined |= bit;
    if same_format {
        t.level_bad &= !bit;
    } else {
        t.level_bad |= bit;
    }
}

/// [`record_array_level`] for glTexImage2D: level `level`, face `face` (0 in
/// a 2D texture). `GlTexture::level_faces` has a cube map's faces of the right
/// size and format; completeness does not read a 2D texture's, whose bit says
/// that the size is right ([`judge_levels_by_level_0`]).
fn record_image_level(t: &mut GlTexture, level: u32, face: u32, same_format: bool) {
    record_array_level(t, level, same_format);
    let cube = t.target == GL_TEXTURE_CUBE_MAP;
    if let Some(f) = t.level_faces.get_mut(level as usize) {
        if same_format || !cube {
            *f |= 1u8 << face;
        } else {
            *f &= !(1u8 << face);
        }
    }
}

/// Lay 2D array `ti`, whose level 0 is not specified, out for a level 0 of
/// `w x h` by `layers` in `internalformat`, and record that format as the
/// chain's. The levels uploaded before stay when they fit the chain
/// ([`relayout_keeping_levels`]) and share the texture's storage format;
/// storage that is laid out so already stays as it is. `chain`: the whole
/// chain of a non-power-of-two size, for a level above 0. Level 0 is
/// undefined after it. False when the storage could not be had.
fn lay_out_array_before_level_0(
    c: &mut GlContext,
    ti: usize,
    internalformat: GLenum,
    (w, h, layers): (u32, u32, u32),
    format: GLenum,
    type_: GLenum,
    chain: bool,
) -> bool {
    flush_clear_into(c, ti); /* as glTexImage2D: before the storage changes */
    let t = &mut c.objs().textures[ti];
    let (texfmt, es3) = (texfmt_of(internalformat as GLint, t.render_wide), es3_index(internalformat));
    if t.mem.impl_.is_null() || t.block_bytes != 0 || (t.format, t.es3_fmt, t.texfmt) != (format, es3, texfmt) {
        t.level_defined = 0;
        t.format = format; /* the layout asks whether it is depth (owned_or) */
        if texture_alloc_storage_ex(t, w, h, layers, texfmt, false, chain) != 0 {
            return false;
        }
        t.level_defined = 0;
    } else if (t.width, t.height, u32::from(t.layers)) != (w, h, layers) {
        let npot = if chain { NpotChain::whole(t.target, w, h, layers) } else { NpotChain::from(false, false) };
        /* the kept levels are read on the CPU: after the renders into them */
        let mut unwritten = false;
        if relayout_choice(t, w, h, layers, texfmt, npot).is_some_and(|(_, keeps)| keeps != 0) {
            unwritten = texels_unwritten(c, ti);
            if !settle_texture(c, ti) {
                return false;
            }
        }
        if !relayout_keeping_levels(&mut c.objs().textures[ti], w, h, layers, texfmt, npot, unwritten) {
            return false;
        }
    }
    let t = &mut c.objs().textures[ti];
    t.format = format;
    t.type_ = type_;
    t.decoded_from = 0;
    t.es3_fmt = es3;
    t.rgba32f = is_rgba32f(internalformat);
    t.unsized_depth = is_unsized_depth(internalformat);
    t.depth_bits = sized_depth_bits(internalformat);
    true
}

/// glTexImage3D of level `level` (above 0) of a 2D array before its level 0
/// (ES 3.0 3.8.3: the levels come in any order). As in glTexImage2D, the
/// array is laid out for the level 0 that is this image doubled `level`
/// times, and the level waits there for it. One that implies no level 0 this
/// GL has is recorded as wrong. False when the storage could not be had.
fn array_level_before_level_0(
    c: &mut GlContext,
    ti: usize,
    level: u32,
    internalformat: GLenum,
    (w, h, d): (u32, u32, u32),
    format: GLenum,
    type_: GLenum,
) -> bool {
    let fits = |t: &GlTexture| {
        !t.mem.impl_.is_null()
            && level < u32::from(t.chain_levels)
            && (w, h) == level_size(t, level)
            && d == u32::from(t.layers)
    };
    let (w0, h0) = (w << level, h << level);
    let implied = w > 0 && h > 0 && d > 0 && w0 <= MAX_TEXTURE_SIZE as u32 && h0 <= MAX_TEXTURE_SIZE as u32;
    if implied {
        /* a chain that holds the level stays: an odd side (13 of 26 or 27)
         * does not say which one it is */
        let t = &c.objs_ref().textures[ti];
        let size = if fits(t) { (t.width, t.height, d) } else { (w0, h0, d) };
        if !lay_out_array_before_level_0(c, ti, internalformat, size, format, type_, true) {
            return false;
        }
    }
    let t = &mut c.objs().textures[ti];
    let held = implied && fits(t);
    record_array_level(t, level, held);
    if held {
        t.levels = t.levels.max(level as u8 + 1);
        t.levels_written = t.levels_written.max(level as u8 + 1);
    }
    true
}

/// 2D texture arrays: `depth` layers stacked in one linear texture; 3D
/// textures: `depth` slices tiled in a grid, or stacked where the backend
/// walks the stack, with every level of the chain
/// ([`texture_alloc_storage_3d`]; `GlTexture::layers` / `grid_cols`).
#[no_mangle]
pub unsafe extern "C" fn glTexImage3D(
    target: GLenum,
    level: GLint,
    internalformat: GLint,
    width: GLsizei,
    height: GLsizei,
    depth: GLsizei,
    border: GLint,
    format: GLenum,
    type_: GLenum,
    pixels: *const c_void,
) {
    gl_trace!(glTexImage3D);
    let Some(c) = context::current() else { return };
    /* With PIXEL_UNPACK_BUFFER bound, `pixels` is an offset into that buffer
     * rather than a client address (ES 3.0 3.7.1). */
    let Some(pixels) = unpack_source(c, pixels, width, height, depth, format, type_, "glTexImage3D") else {
        return;
    };
    tex_image_3d(c, target, level, internalformat, width, height, depth, border, format, type_, pixels);
}

/// glTexImage3D once `pixels` is resolved (glCompressedTexImage3D of a decoded
/// ETC2/EAC format lays its texture out through it with no pixels). False
/// when the call raised an error.
///
/// # Safety
/// `pixels` is null or holds the image, as for glTexImage3D.
#[allow(clippy::too_many_arguments)]
unsafe fn tex_image_3d(
    c: &mut GlContext,
    target: GLenum,
    level: GLint,
    internalformat: GLint,
    width: GLsizei,
    height: GLsizei,
    depth: GLsizei,
    border: GLint,
    format: GLenum,
    type_: GLenum,
    pixels: *const c_void,
) -> bool {
    const FUNC: &str = "glTexImage3D";
    if target != GL_TEXTURE_2D_ARRAY && target != GL_TEXTURE_3D {
        c.set_error(GL_INVALID_ENUM, FUNC);
        return false;
    }
    /* ES 3.0 3.8.3: a level up to log2 of the target's largest size, sides
     * up to that size, and up to MAX_ARRAY_TEXTURE_LAYERS layers (dEQP
     * negative_api.texture.teximage3d_max_level, _max_width_height_depth) */
    let (max_side, max_level) =
        if target == GL_TEXTURE_3D { (MAX_3D_SIDE, MAX_3D_LEVELS) } else { (4096, CAP_MIP_LEVELS as GLint) };
    if level < 0
        || level >= max_level
        || width < 0
        || height < 0
        || width > max_side
        || height > max_side
        || !(0..=MAX_3D_SIDE).contains(&depth)
        || border != 0
    {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return false;
    }
    if !check_format_type(c, format, type_, FUNC) {
        return true;
    }
    /* the internal format's rules, as glTexImage2D applies them: a name this
     * GL does not have is GL_INVALID_VALUE, an unsized one naming another
     * base format than `format` is GL_INVALID_OPERATION, and a depth format
     * has no 3D image at all (3.8.3; dEQP negative_api.texture.teximage3d) */
    if !es3_image_check(c, internalformat as GLenum, format, type_, FUNC) {
        return false;
    }
    if format == GL_DEPTH_COMPONENT || format == GL_DEPTH_STENCIL {
        if target == GL_TEXTURE_3D {
            c.set_error(GL_INVALID_OPERATION, FUNC);
            return false;
        }
    } else {
        if sized_format(internalformat as GLenum).is_none() {
            c.set_error(GL_INVALID_VALUE, FUNC);
            return false;
        }
        if is_texture_format(internalformat as GLenum) && internalformat as GLenum != format {
            c.set_error(GL_INVALID_OPERATION, FUNC);
            return false;
        }
    }
    let Some(ti) = active_texture(c, target) else {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return false;
    };
    if c.objs().textures[ti].immutable {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return false;
    }
    note_target_use(c, ti);
    let t = &mut c.objs().textures[ti];
    if target == GL_TEXTURE_3D {
        if !tex_image_3d_level(
            c,
            ti,
            level as u32,
            internalformat,
            (width as u32, height as u32, depth as u32),
            format,
            type_,
        ) {
            c.set_error(GL_OUT_OF_MEMORY, FUNC);
            return false;
        }
        note_level_format(c, ti, level as u32, internalformat as GLenum);
        if !level_held(&c.objs_ref().textures[ti], level as u32)
            || c.objs_ref().textures[ti].level_bad & (1u16 << level) != 0
        {
            return true; /* recorded, of no size or format the chain has */
        }
    } else if level == 0 && t.level_defined & 1 == 0 && t.level_defined & !t.level_bad != 0 {
        /* levels uploaded before it: the ones that fit its chain stay */
        let size = (width as u32, height as u32, depth as u32);
        if !lay_out_array_before_level_0(c, ti, internalformat as GLenum, size, format, type_, false) {
            c.set_error(GL_OUT_OF_MEMORY, FUNC);
            return false;
        }
        note_level_format(c, ti, 0, internalformat as GLenum);
        let group = c.group;
        let t = &mut c.objs().textures[ti];
        t.level_defined |= 1;
        t.level_bad = (t.level_bad & !1) | u16::from(width == 0 || height == 0);
        /* one of another internal format with the same texels (GL_RGBA4
         * before GL_RGBA8) is wrong beside this level 0 (3.8.13) */
        let codes = level_formats(group, ti, t.serial).code;
        for l in (1..CAP_MIP_LEVELS).filter(|&l| codes[l] != codes[0]) {
            t.level_bad |= t.level_defined & (1u16 << l);
        }
    } else if level == 0 {
        t.format = format; /* the layout asks whether it is depth (owned_or) */
        if texture_alloc_storage(t, width as u32, height as u32, depth as u32, texfmt_of(internalformat, t.render_wide))
            != 0
        {
            c.set_error(GL_OUT_OF_MEMORY, FUNC);
            return false;
        }
        t.format = format;
        t.type_ = type_;
        t.decoded_from = 0;
        t.es3_fmt = es3_index(internalformat as GLenum);
        t.rgba32f = is_rgba32f(internalformat as GLenum);
        t.unsized_depth = is_unsized_depth(internalformat as GLenum);
        t.depth_bits = sized_depth_bits(internalformat as GLenum);
        note_level_format(c, ti, 0, internalformat as GLenum);
    } else if t.level_defined & 1 == 0 {
        let size = (width as u32, height as u32, depth as u32);
        if !array_level_before_level_0(c, ti, level as u32, internalformat as GLenum, size, format, type_) {
            c.set_error(GL_OUT_OF_MEMORY, FUNC);
            return false;
        }
        note_level_format(c, ti, level as u32, internalformat as GLenum);
        if c.objs_ref().textures[ti].level_bad & (1u16 << level) != 0 {
            return true; /* recorded, its texels held nowhere */
        }
    } else {
        let (lw, lh) = level_size(t, level as u32);
        /* A level of another internal format than level 0's is no error (ES
         * 3.0 3.8.3): it is recorded as wrong, and the array is incomplete
         * under a mipmap filter while it stands (3.8.13). */
        let same_format = same_format_as_level_0(c, ti, internalformat as GLenum);
        let t = &mut c.objs().textures[ti];

        /* A level of a non-power-of-two array's chain (ES 3.0 3.8.14: floor
         * sizes down to 1x1, the layer count the same at every level). The
         * store has one level of such an array until a backend that holds
         * the chain is asked for it (grow_npot_chain; the PowerVR's stacked
         * NPOT layers packed, packed_npot_array). Storage that cannot grow
         * records the level as GL has it and keeps no texels. */
        let npot_level = t.level_defined & 1 != 0
            && t.level_bad & 1 == 0
            && t.chain_levels == 1
            && t.grid_cols == 0
            && !(is_pot(t.width) && is_pot(t.height))
            && (level as u32) < u32::from(context::gl_mip_levels(t.width, t.height))
            && (width as u32, height as u32, depth as u32) == (lw, lh, t.layers as u32);
        if npot_level && (npot_mip_chains(t.layers as u32) || stacked_decoded_array(t)) {
            let unwritten = texels_unwritten(c, ti);
            if !settle_for_read(c, ti) {
                c.set_error(GL_OUT_OF_MEMORY, FUNC);
                return false;
            }
            let mut oom = false;
            grow_npot_chain(&mut c.objs().textures[ti], unwritten, &mut oom);
            if oom {
                c.set_error(GL_OUT_OF_MEMORY, FUNC);
                return false;
            }
        }
        let t = &mut c.objs().textures[ti];
        /* Storage that could not grow above (no CPU view, an external
         * image): the level is recorded and its texels dropped, and draws
         * sample level 0. Every other array keeps the texels of each level
         * (grown above, packed on the PowerVR (packed_npot_array), or a
         * power-of-two chain). */
        if npot_level && t.chain_levels == 1 {
            record_array_level(t, level as u32, same_format);
            note_level_format(c, ti, level as u32, internalformat as GLenum);
            return true;
        }
        if level as u32 >= t.chain_levels as u32
            || width as u32 != lw
            || height as u32 != lh
            || depth as u32 != t.layers as u32
        {
            c.set_error(GL_INVALID_VALUE, FUNC);
            return false;
        }
        record_array_level(t, level as u32, same_format);
        /* over a chain of blocks, or of texels decoded from them: held
         * nowhere, as glTexImage2D has it */
        if !same_format && (t.block_bytes != 0 || t.decoded_from != 0) {
            note_level_format(c, ti, level as u32, internalformat as GLenum);
            return true;
        }
        if level as u32 + 1 > t.levels as u32 {
            t.levels = (level + 1) as u8;
        }
        if (t.levels_written as u32) < level as u32 + 1 {
            t.levels_written = (level + 1) as u8;
        }
        note_level_format(c, ti, level as u32, internalformat as GLenum);
    }
    end_target_use(c, ti);
    if pixels.is_null() || width == 0 || height == 0 || depth == 0 || c.objs_ref().textures[ti].mem.impl_.is_null() {
        return true;
    }
    gl_trace!(glTexSubImage3D); /* the C uploads through the entry point */
    tex_sub_image_3d(c, target, level, 0, 0, 0, width, height, depth, format, type_, pixels);
    true
}

/// glTexSubImage3D on the fetched context (the callers trace it).
///
/// # Safety
/// `pixels` is null or holds `depth` slices of `height` rows, as for
/// glTexSubImage3D.
#[allow(clippy::too_many_arguments)]
unsafe fn tex_sub_image_3d(
    c: &mut GlContext,
    target: GLenum,
    level: GLint,
    xoffset: GLint,
    yoffset: GLint,
    zoffset: GLint,
    width: GLsizei,
    height: GLsizei,
    depth: GLsizei,
    format: GLenum,
    type_: GLenum,
    pixels: *const c_void,
) {
    const FUNC: &str = "glTexSubImage3D";
    if target != GL_TEXTURE_2D_ARRAY && target != GL_TEXTURE_3D {
        c.set_error(GL_INVALID_ENUM, FUNC);
        return;
    }
    /* an ES 3.0 *_INTEGER format is a known enum: the pairing it is in
     * is GL_INVALID_OPERATION (check_format_type), not GL_INVALID_ENUM
     * (dEQP-GLES3 negative_api.texture.texsubimage2d/3d) */
    if !is_pixel_format_enum(format) {
        c.set_error(GL_INVALID_ENUM, FUNC);
        return;
    }
    /* ES 3.0.6 3.8.3: "Textures with a base internal format of
     * DEPTH_COMPONENT or DEPTH_STENCIL are supported by texture image
     * specification commands only if target is TEXTURE_2D,
     * TEXTURE_2D_ARRAY, or TEXTURE_CUBE_MAP. Using these formats in
     * conjunction with any other target will result in an
     * INVALID_OPERATION error." This refused every depth format with
     * GL_INVALID_ENUM until 2026-09-26, and dEQP's 2D array shadow
     * textures are uploaded here: 144 of the AM62P's texture.shadow cases
     * (RESULTS 1r). */
    if matches!(format, GL_DEPTH_COMPONENT | GL_DEPTH_STENCIL) && target == GL_TEXTURE_3D {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    if !check_format_type(c, format, type_, FUNC) {
        return;
    }
    /* a 3D texture's chain ends at log2(GL_MAX_3D_TEXTURE_SIZE): a level
     * past it is GL_INVALID_VALUE before the storage is asked (dEQP-GLES3
     * negative_api.texture.texsubimage3d_max_level, level 9 on an unbound
     * 3D target, was GL_INVALID_OPERATION) */
    if level < 0
        || level >= CAP_MIP_LEVELS as GLint
        || (target == GL_TEXTURE_3D && level >= MAX_3D_LEVELS)
        || width < 0
        || height < 0
        || depth < 0
        || xoffset < 0
        || yoffset < 0
        || zoffset < 0
    {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    let ti = active_texture(c, target).filter(|&ti| {
        let t = &c.objs_ref().textures[ti];
        texels_writable(t)
            && t.decoded_from == 0 /* a compressed image: only its own sub-image call */
            && ((level as u32) < t.levels as u32 || recorded_unheld(t, level))
    });
    let Some(ti) = ti else {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    };
    if !es3_sub_image_check(c, ti, level as u32, format, type_, FUNC) {
        return;
    }
    let t = &c.objs_ref().textures[ti];
    let grid_cols = t.grid_cols as u32;
    /* a level the store keeps no texels for (storage that could not grow,
     * see glTexImage3D); a 3D grid's levels above 0 are held after level
     * 0's grid though the backend is told of level 0 alone */
    let unheld = recorded_unheld(t, level) && !grid_level_held(t, level as u32);
    let (lw, lh) = level_size(t, level as u32);
    /* a 3D texture's depth halves with its sides, an array's layers do not */
    let layers = if target == GL_TEXTURE_3D { depth_at(t, level as u32) } else { u32::from(t.layers) };
    /* u32 sums that wrap like the C */
    if (xoffset as u32).wrapping_add(width as u32) > lw
        || (yoffset as u32).wrapping_add(height as u32) > lh
        || (zoffset as u32).wrapping_add(depth as u32) > layers
    {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    if pixels.is_null() || width == 0 || height == 0 || depth == 0 || unheld {
        return;
    }
    if !settle_texture(c, ti) {
        c.set_error(GL_OUT_OF_MEMORY, FUNC);
        return;
    }
    /* the slices follow each other in the source (GL_UNPACK_IMAGE_HEIGHT 0) */
    let slice = src_slice_bytes(c, width as u32, height as u32, format, type_);
    let mut ok = true;

    /* each slice into its place in the level: under the previous one, or in
     * the level's grid (slice_origin) */
    for z in 0..depth as u32 {
        let (rw, x0, y0) = slice_origin(&c.objs_ref().textures[ti], level as u32, (zoffset as u32).wrapping_add(z));
        ok &= texture_write_rect(
            c,
            ti,
            level as u32,
            rw,
            (xoffset as u32).wrapping_add(x0),
            (yoffset as u32).wrapping_add(y0),
            width as u32,
            height as u32,
            (pixels as *const u8).wrapping_add((z as usize).wrapping_mul(slice)) as *const c_void,
            format,
            type_,
        );
    }
    if !ok {
        c.set_error(GL_OUT_OF_MEMORY, FUNC);
        return;
    }
    /* a grid's levels above 0 are not the backend's (`levels_written` is
     * the backend's sampling bound) */
    if grid_cols != 0 {
        return;
    }
    note_level_written(&mut c.objs().textures[ti], level);
}

#[no_mangle]
pub unsafe extern "C" fn glTexSubImage3D(
    target: GLenum,
    level: GLint,
    xoffset: GLint,
    yoffset: GLint,
    zoffset: GLint,
    width: GLsizei,
    height: GLsizei,
    depth: GLsizei,
    format: GLenum,
    type_: GLenum,
    pixels: *const c_void,
) {
    gl_trace!(glTexSubImage3D);
    let Some(c) = context::current() else { return };
    /* With PIXEL_UNPACK_BUFFER bound, `pixels` is an offset into that buffer
     * rather than a client address (ES 3.0 3.7.1). */
    let Some(pixels) = unpack_source(c, pixels, width, height, depth, format, type_, "glTexSubImage3D") else {
        return;
    };
    tex_sub_image_3d(c, target, level, xoffset, yoffset, zoffset, width, height, depth, format, type_, pixels);
}

#[no_mangle]
pub unsafe extern "C" fn glCompressedTexImage3D(
    target: GLenum,
    level: GLint,
    internalformat: GLenum,
    width: GLsizei,
    height: GLsizei,
    depth: GLsizei,
    border: GLint,
    imageSize: GLsizei,
    data: *const c_void,
) {
    gl_trace!(glCompressedTexImage3D);
    const FUNC: &str = "glCompressedTexImage3D";
    let Some(c) = context::current() else { return };
    /* ES 3.0 3.8.6's argument errors come before the storage question
     * (dEQP negative_api.texture.compressedteximage3d*) */
    if target != GL_TEXTURE_2D_ARRAY && target != GL_TEXTURE_3D {
        c.set_error(GL_INVALID_ENUM, FUNC);
        return;
    }
    let Some(bb) = compressed_block_bytes(internalformat) else {
        c.set_error(GL_INVALID_ENUM, FUNC);
        return;
    };
    let max_level = if target == GL_TEXTURE_3D { MAX_3D_LEVELS } else { CAP_MIP_LEVELS as GLint };
    if level < 0
        || level >= max_level
        || width < 0
        || height < 0
        || depth < 0
        || border != 0
        || imageSize < 0
        || width > 4096
        || height > 4096
        || depth > MAX_3D_SIDE
    {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    if compressed_image_bytes(width, height, depth, bb) != Some(imageSize as usize) {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    /* the ETC2/EAC formats have no 3D form (ES 3.0 3.8.6) */
    if target == GL_TEXTURE_3D {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    let Some(data) = super::buffer::pixel_buffer_resolve(c, false, data, imageSize as usize, FUNC) else {
        return;
    };
    let Some(ti) = active_texture(c, target) else {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    };
    if c.objs().textures[ti].immutable {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    if let Some(d) = stored_decoded_format(internalformat).filter(|_| target == GL_TEXTURE_2D_ARRAY) {
        decoded_image_array(c, level, internalformat, &d, (width, height, depth), data);
        return;
    }
    /* A 2D array: its layers are laid out as a cube map's faces are, one
     * after the other within each level (compressed_chain_layout). Until
     * 2026-09-24 there was no compressed array storage and every call ended
     * in GL_INVALID_OPERATION; ten dEQP-GLES3 negative_api cases could not
     * set up their texture. */
    let dst = CompressedDest { layers: depth as u32, first: 0, count: depth as u32, face: false };
    compressed_tex_image(c, ti, dst, level, internalformat, width, height, data, FUNC);
}

#[no_mangle]
pub unsafe extern "C" fn glCompressedTexSubImage3D(
    target: GLenum,
    level: GLint,
    xoffset: GLint,
    yoffset: GLint,
    zoffset: GLint,
    width: GLsizei,
    height: GLsizei,
    depth: GLsizei,
    format: GLenum,
    imageSize: GLsizei,
    data: *const c_void,
) {
    gl_trace!(glCompressedTexSubImage3D);
    const FUNC: &str = "glCompressedTexSubImage3D";
    let Some(c) = context::current() else { return };
    /* the argument rules first, as for glCompressedTexImage3D */
    if target != GL_TEXTURE_2D_ARRAY && target != GL_TEXTURE_3D {
        c.set_error(GL_INVALID_ENUM, FUNC);
        return;
    }
    if compressed_block_bytes(format).is_none() {
        c.set_error(GL_INVALID_ENUM, FUNC);
        return;
    }
    let max_level = if target == GL_TEXTURE_3D { MAX_3D_LEVELS } else { CAP_MIP_LEVELS as GLint };
    if level < 0
        || level >= max_level
        || width < 0
        || height < 0
        || depth < 0
        || xoffset < 0
        || yoffset < 0
        || zoffset < 0
        || imageSize < 0
    {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    /* no ETC2/EAC 3D texture exists to write into */
    if target == GL_TEXTURE_3D {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    let Some(data) = super::buffer::pixel_buffer_resolve(c, false, data, imageSize as usize, FUNC) else {
        return;
    };
    compressed_tex_sub_image(
        c,
        target,
        level,
        (xoffset, yoffset, zoffset),
        (width, height, depth),
        format,
        imageSize,
        data,
        FUNC,
    );
}

/// One slice of an array or 3D texture from the read framebuffer. The slices
/// are stacked, so the destination is the 2D copy's with the slice's rows
/// added to yoffset -- the same arithmetic gl/framebuffer.rs uses to render
/// into one.
#[no_mangle]
pub unsafe extern "C" fn glCopyTexSubImage3D(
    target: GLenum,
    level: GLint,
    xoffset: GLint,
    yoffset: GLint,
    zoffset: GLint,
    x: GLint,
    y: GLint,
    width: GLsizei,
    height: GLsizei,
) {
    const FUNC: &str = "glCopyTexSubImage3D";
    /* the READ framebuffer when it is not the draw one (ES 3.0 4.4.1) */
    if let Some(c) = context::current() {
        if super::framebuffer::as_read(c, || unsafe {
            glCopyTexSubImage3D(target, level, xoffset, yoffset, zoffset, x, y, width, height)
        })
        .is_some()
        {
            return;
        }
    }
    /* the read framebuffer's glReadBuffer attachment */
    if let Some(c) = context::current() {
        if super::framebuffer::as_read_attachment(c, || unsafe {
            glCopyTexSubImage3D(target, level, xoffset, yoffset, zoffset, x, y, width, height)
        })
        .is_some()
        {
            return;
        }
    }
    gl_trace!(glCopyTexSubImage3D);
    let Some(c) = context::current() else { return };
    /* ES 3.0 3.8.5: a read framebuffer with a sample buffer */
    if read_has_samples(c) {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }

    if target != GL_TEXTURE_3D && target != GL_TEXTURE_2D_ARRAY {
        c.set_error(GL_INVALID_ENUM, FUNC);
        return;
    }
    /* a 3D image has log2(GL_MAX_3D_TEXTURE_SIZE) + 1 levels (dEQP
     * negative_api.texture.*3d_max_level) */
    if target == GL_TEXTURE_3D && level >= MAX_3D_LEVELS {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    /* a 3D image has log2(GL_MAX_3D_TEXTURE_SIZE) + 1 levels (dEQP
     * negative_api.texture.*3d_max_level) */
    if target == GL_TEXTURE_3D && level >= MAX_3D_LEVELS {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    if level < 0
        || level >= CAP_MIP_LEVELS as GLint
        || width < 0
        || height < 0
        || xoffset < 0
        || yoffset < 0
        || zoffset < 0
    {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    let ti = active_texture(c, target).filter(|&ti| {
        let t = &c.objs_ref().textures[ti];
        /* a level the backend samples, or a 3D grid's level above 0, which
         * the store holds (texture_alloc_storage_3d) */
        texels_writable(t)
            && t.decoded_from == 0
            && t.block_bytes == 0
            && ((level as u32) < t.levels as u32
                || (grid_level_held(t, level as u32) && t.level_defined & (1u16 << level) != 0))
    });
    let Some(ti) = ti else {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    };
    if !es3_copy_compatible(c, level_internalformat(c, ti, level as u32)) {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    let (lw, lh) = level_size(&c.objs_ref().textures[ti], level as u32);
    /* a 3D level's depth halves with its sides, an array's layers do not */
    let layers = if target == GL_TEXTURE_3D {
        depth_at(&c.objs_ref().textures[ti], level as u32)
    } else {
        c.objs().textures[ti].layers.max(1) as u32
    };
    if xoffset as u32 + width as u32 > lw || yoffset as u32 + height as u32 > lh || zoffset as u32 >= layers {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    if !framebuffer::fb_target_ok(c) {
        c.set_error(GL_INVALID_FRAMEBUFFER_OPERATION, FUNC);
        return;
    }
    if width == 0 || height == 0 {
        return;
    }
    if !settle_texture(c, ti) {
        c.set_error(GL_OUT_OF_MEMORY, FUNC);
        return;
    }
    let format = match c.objs().textures[ti].format {
        0 => GL_RGBA,
        f => f,
    };
    /* the slice's place in the level: under the previous one, or in the
     * level's grid */
    let (rw, x0, y0) = slice_origin(&c.objs_ref().textures[ti], level as u32, zoffset as u32);
    // SAFETY: the destination lies inside the level's storage (checked
    // above), which is writable (`texels_writable`).
    let ok = unsafe {
        texture_copy_from_fb(
            c,
            ti,
            level as u32,
            rw,
            x0 + xoffset as u32,
            y0 + yoffset as u32,
            x,
            y,
            width as u32,
            height as u32,
            format,
        )
    };
    if !ok {
        c.set_error(GL_OUT_OF_MEMORY, FUNC);
    }
}

/// What glTexStorage* lays out for `internalformat`: the sized format, the
/// `GlTexture::decoded_from` to record, and whether the storage is blocks
/// ([`compressed_tex_storage`]). An ETC2 or EAC format (ES 3.0 table 3.19)
/// gets the storage glCompressedTexImage* gives it here: its blocks, or the
/// class it is decoded into at upload. Any other name is its own sized format:
/// ETC1 (not an ES 3.0 format), and a compressed format this build does not
/// store, which [`sized_format`] then does not know.
fn immutable_format(internalformat: GLenum) -> (GLenum, u16, bool) {
    if crate::REPORT_ES2 || internalformat == GL_ETC1_RGB8_OES {
        return (internalformat, 0, false);
    }
    match stored_decoded_format(internalformat) {
        Some(d) => (d.internal, internalformat as u16, false),
        None => (internalformat, 0, stored_compressed_format(internalformat).is_some()),
    }
}

/// The (format, type) an ES 3.0 sized internal format unpacks from, and the
/// texel format it is stored in (RGBA8 for everything but the float and sRGB
/// ones).
fn sized_format(internalformat: GLenum) -> Option<(GLenum, GLenum, u8)> {
    let (u8_, rgba8) = (GL_UNSIGNED_BYTE, GLES_TEXFMT_RGBA8);
    /* ES 3.0's sRGB pair: the RGBA8 bytes, sampled decoded (SRGB8 widened
     * with alpha 255, as RGB8 is). Every back end samples the class
     * (`backend::sampled_texfmts`). The ES 2.0 report has no sRGB format
     * (glTexImage2D refuses the names) and glTexStorage2D's keep RGBA8 there,
     * as they always did. */
    let srgb = if crate::REPORT_ES2 { rgba8 } else { GLES_TEXFMT_SRGB8_A8 };
    Some(match internalformat {
        GL_SRGB8_ALPHA8 => (GL_RGBA, u8_, srgb),
        GL_SRGB8 => (GL_RGB, u8_, srgb),
        GL_RGBA8 | GL_RGBA4 | GL_RGB5_A1 | GL_RGBA => (GL_RGBA, u8_, rgba8),
        GL_RGB8 | GL_RGB565 | GL_RGB => (GL_RGB, u8_, rgba8),
        GL_R8 => (GL_RED, u8_, rgba8),
        GL_RG8 => (GL_RG, u8_, rgba8),
        GL_RGBA16F => (GL_RGBA, GL_HALF_FLOAT, GLES_TEXFMT_RGBA16F),
        /* stored as halves, but in its own class where the back end opts
         * in (`rgba32f_own_class`) */
        GL_RGBA32F if rgba32f_own_class() => (GL_RGBA, GL_FLOAT, GLES_TEXFMT_RGBA32F),
        GL_RGBA32F => (GL_RGBA, GL_FLOAT, GLES_TEXFMT_RGBA16F),
        GL_R16F => (GL_RED, GL_HALF_FLOAT, GLES_TEXFMT_R16F),
        GL_R32F => (GL_RED, GL_FLOAT, GLES_TEXFMT_R32F),
        GL_RG16F => (GL_RG, GL_HALF_FLOAT, GLES_TEXFMT_RGBA16F),
        /* GL_EXT_texture_rg's unsized pair, alongside ES 2.0's own unsized
         * names. The texels go into the RGBA8 store as (r, 0, 0, 1) and
         * (r, g, 0, 1), which is what the extension says they sample as
         * (convert_row already did it for the upload); a half-float upload
         * into one is clamped into those bytes, as an unsized GL_RGBA
         * half-float upload is. Without these `sized_format` returned None
         * and glTexImage2D answered GL_INVALID_VALUE to a format the
         * advertised extension requires it to take -- twelve
         * fbo.completeness.renderable cases. */
        GL_ALPHA | GL_LUMINANCE | GL_LUMINANCE_ALPHA | GL_RED | GL_RG => (internalformat, u8_, rgba8),
        /* GL_EXT_texture_format_BGRA8888: an unsized internal format of its
         * own, so glTexImage2D's "internalformat must equal format" rule
         * takes it as it takes GL_RGBA. The texels are stored R,G,B,A like
         * every other colour texture -- convert_row does the swap -- so
         * nothing downstream of the upload knows about it. */
        /* GL_BGRA8_EXT is the same thing sized. dEQP's FBO completeness
         * requires both names from an implementation that advertises the
         * extension, and we advertise it: rejecting the sized one gave
         * GL_INVALID_VALUE where a complete framebuffer was required. */
        GL_BGRA_EXT | GL_BGRA8_EXT => (GL_BGRA_EXT, u8_, rgba8),
        /* Depth textures: one float per texel, the depth in [0, 1] (R32F
         * storage), or a fixed-point depth's 24-bit word where the back end
         * samples that (`backend::fixed_depth_texfmt`). Every backend
         * samples either as (d, 0, 0, 1): "Depth
         * textures ... can be treated as RED textures during texture
         * filtering and application", ES 3.0.6 3.8.8), so a shadow look-up compares
         * the value that was uploaded. The type is the format's own transfer
         * type (ES 3.0 table 3.2), which also tells a fixed-point depth
         * (whose compare reference is clamped) from a float one. What makes
         * one a depth attachment is the format recorded here (a render writes
         * depth through the ISP's own buffer, keyed by the texture). Until
         * 2026-09-26 the texels were not stored at all and read as 0. */
        GL_DEPTH_COMPONENT16 => (GL_DEPTH_COMPONENT, GL_UNSIGNED_SHORT, backend::fixed_depth_texfmt()),
        GL_DEPTH_COMPONENT24 | GL_DEPTH_COMPONENT => {
            (GL_DEPTH_COMPONENT, GL_UNSIGNED_INT, backend::fixed_depth_texfmt())
        }
        GL_DEPTH_COMPONENT32F => (GL_DEPTH_COMPONENT, GL_FLOAT, GLES_TEXFMT_R32F),
        GL_DEPTH24_STENCIL8 | GL_DEPTH_STENCIL => {
            (GL_DEPTH_STENCIL, GL_UNSIGNED_INT_24_8, backend::fixed_depth_texfmt())
        }
        GL_DEPTH32F_STENCIL8 => (GL_DEPTH_STENCIL, GL_FLOAT_32_UNSIGNED_INT_24_8_REV, GLES_TEXFMT_R32F),
        /* the ES 3.0 formats of es3_formats: None here also when the back
         * end samples none of the format's storage classes
         * (`es3_storage_or_refuse` says so by name at the entry points) */
        _ => {
            let (_, e) = es3_formats::find(internalformat)?;
            (e.base, e.types[0], e.storage_here()?)
        }
    })
}

/// An internal format of ES 3.0.6 tables 3.2 and 3.3, or of an advertised
/// extension, with the one `format` and the `type`s the tables pair with it.
struct TexelPairs {
    internalformat: GLenum,
    format: GLenum,
    types: &'static [GLenum],
}

const fn pairs(internalformat: GLenum, format: GLenum, types: &'static [GLenum]) -> TexelPairs {
    TexelPairs { internalformat, format, types }
}

/// The internal formats es3_formats does not hold (its rows carry their own
/// pairs: [`es3_formats::Es3Format::accepts`]).
///
/// GL_HALF_FLOAT_OES belongs to the unsized names alone
/// (GL_OES_texture_half_float, and GL_EXT_texture_rg for RED and RG); ES 3.0's
/// GL_HALF_FLOAT to the sized float ones. No unsized colour name takes
/// GL_FLOAT: GL_OES_texture_float is not claimed. The two unsized depth names
/// are in neither table; this core takes them on purpose ([`is_unsized_depth`]),
/// with every type of their base format.
static TEXEL_PAIRS: [TexelPairs; 30] = [
    /* unsized: table 3.3 and the extensions */
    pairs(
        GL_RGBA,
        GL_RGBA,
        &[GL_UNSIGNED_BYTE, GL_UNSIGNED_SHORT_4_4_4_4, GL_UNSIGNED_SHORT_5_5_5_1, GL_HALF_FLOAT_OES],
    ),
    pairs(GL_RGB, GL_RGB, &[GL_UNSIGNED_BYTE, GL_UNSIGNED_SHORT_5_6_5, GL_HALF_FLOAT_OES]),
    pairs(GL_LUMINANCE_ALPHA, GL_LUMINANCE_ALPHA, &[GL_UNSIGNED_BYTE, GL_HALF_FLOAT_OES]),
    pairs(GL_LUMINANCE, GL_LUMINANCE, &[GL_UNSIGNED_BYTE, GL_HALF_FLOAT_OES]),
    pairs(GL_ALPHA, GL_ALPHA, &[GL_UNSIGNED_BYTE, GL_HALF_FLOAT_OES]),
    pairs(GL_RED, GL_RED, &[GL_UNSIGNED_BYTE, GL_HALF_FLOAT_OES]),
    pairs(GL_RG, GL_RG, &[GL_UNSIGNED_BYTE, GL_HALF_FLOAT_OES]),
    pairs(GL_BGRA_EXT, GL_BGRA_EXT, &[GL_UNSIGNED_BYTE]),
    pairs(GL_BGRA8_EXT, GL_BGRA_EXT, &[GL_UNSIGNED_BYTE]),
    /* sized colour: table 3.2 */
    pairs(GL_RGBA8, GL_RGBA, &[GL_UNSIGNED_BYTE]),
    pairs(GL_RGB5_A1, GL_RGBA, &[GL_UNSIGNED_BYTE, GL_UNSIGNED_SHORT_5_5_5_1, GL_UNSIGNED_INT_2_10_10_10_REV]),
    pairs(GL_RGBA4, GL_RGBA, &[GL_UNSIGNED_BYTE, GL_UNSIGNED_SHORT_4_4_4_4]),
    pairs(GL_SRGB8_ALPHA8, GL_RGBA, &[GL_UNSIGNED_BYTE]),
    pairs(GL_RGBA16F, GL_RGBA, &[GL_HALF_FLOAT, GL_FLOAT]),
    pairs(GL_RGBA32F, GL_RGBA, &[GL_FLOAT]),
    pairs(GL_RGB8, GL_RGB, &[GL_UNSIGNED_BYTE]),
    pairs(GL_RGB565, GL_RGB, &[GL_UNSIGNED_BYTE, GL_UNSIGNED_SHORT_5_6_5]),
    pairs(GL_SRGB8, GL_RGB, &[GL_UNSIGNED_BYTE]),
    pairs(GL_RG8, GL_RG, &[GL_UNSIGNED_BYTE]),
    pairs(GL_RG16F, GL_RG, &[GL_HALF_FLOAT, GL_FLOAT]),
    pairs(GL_R8, GL_RED, &[GL_UNSIGNED_BYTE]),
    pairs(GL_R16F, GL_RED, &[GL_HALF_FLOAT, GL_FLOAT]),
    pairs(GL_R32F, GL_RED, &[GL_FLOAT]),
    /* depth and stencil: table 3.2, then the unsized names */
    pairs(GL_DEPTH_COMPONENT16, GL_DEPTH_COMPONENT, &[GL_UNSIGNED_SHORT, GL_UNSIGNED_INT]),
    pairs(GL_DEPTH_COMPONENT24, GL_DEPTH_COMPONENT, &[GL_UNSIGNED_INT]),
    pairs(GL_DEPTH_COMPONENT32F, GL_DEPTH_COMPONENT, &[GL_FLOAT]),
    pairs(GL_DEPTH24_STENCIL8, GL_DEPTH_STENCIL, &[GL_UNSIGNED_INT_24_8]),
    pairs(GL_DEPTH32F_STENCIL8, GL_DEPTH_STENCIL, &[GL_FLOAT_32_UNSIGNED_INT_24_8_REV]),
    pairs(GL_DEPTH_COMPONENT, GL_DEPTH_COMPONENT, &[GL_UNSIGNED_SHORT, GL_UNSIGNED_INT, GL_FLOAT]),
    pairs(GL_DEPTH_STENCIL, GL_DEPTH_STENCIL, &[GL_UNSIGNED_INT_24_8, GL_FLOAT_32_UNSIGNED_INT_24_8_REV]),
];

/// The bit of a format code that says es3_formats holds the row.
const ES3_ROW: u8 = 0x80;

/// The byte an internal format is recorded as ([`LevelFormats`]): its row of
/// [`TEXEL_PAIRS`] + 1, or [`ES3_ROW`] and its es3_formats index. None for a
/// name this GL does not have.
fn format_code(internalformat: GLenum) -> Option<u8> {
    if let Some((i, _)) = es3_formats::find(internalformat) {
        return Some(ES3_ROW | i);
    }
    TEXEL_PAIRS.iter().position(|p| p.internalformat == internalformat).map(|i| i as u8 + 1)
}

/// The pair check of glTexImage2D/3D and glTexSubImage2D/3D: does a table pair
/// (format, type) with the internal format of `code` ([`format_code`])? False
/// for the code 0, no format.
fn pair_listed(code: u8, format: GLenum, type_: GLenum) -> bool {
    if code & ES3_ROW != 0 {
        return es3_formats::by_index(code & !ES3_ROW).is_some_and(|e| e.accepts(format, type_));
    }
    let row = (code as usize).checked_sub(1).and_then(|i| TEXEL_PAIRS.get(i));
    row.is_some_and(|p| p.format == format && p.types.contains(&type_))
}

/// The internal format of each level of a texture, as [`format_code`] gives
/// it (0: none specified). A texture's storage does not tell it: GL_RGBA8 and
/// GL_RGBA4 are the same texels and take different sub-images. Per share
/// group and slot with the texture's `serial`, as [`SrgbSkip`] is and for its
/// reason. The six faces of a cube map share a level's record: the face
/// specified last has set it.
#[derive(Clone, Copy)]
struct LevelFormats {
    serial: u32,
    code: [u8; CAP_MIP_LEVELS],
}
static LEVEL_FORMATS: Global<[[LevelFormats; TEXTURE_SLOTS]; MAX_SHARE_GROUPS]> = Global::zeroed();

fn level_formats_row(group: u8) -> &'static mut [LevelFormats; TEXTURE_SLOTS] {
    // SAFETY: single-threaded by contract; no other reference is live.
    let rows = unsafe { LEVEL_FORMATS.get() };
    &mut rows[group as usize % MAX_SHARE_GROUPS]
}

/// Texture slot `ti`'s record, emptied when it is an earlier texture's.
fn level_formats(group: u8, ti: usize, serial: u32) -> &'static mut LevelFormats {
    let f = &mut level_formats_row(group)[ti];
    if f.serial != serial {
        *f = LevelFormats { serial, code: [0; CAP_MIP_LEVELS] };
    }
    f
}

/// `level` of texture `ti` was specified with `internalformat`.
fn note_level_format(c: &GlContext, ti: usize, level: u32, internalformat: GLenum) {
    let serial = c.objs_ref().textures[ti].serial;
    if let Some(code) = level_formats(c.group, ti, serial).code.get_mut(level as usize) {
        *code = format_code(internalformat).unwrap_or(0);
    }
}

/// Was level 0 of texture `ti` specified with `internalformat`? By the
/// levels' record: the storage is the same for GL_RGBA8 and GL_RGBA4. Never
/// for a level 0 held in blocks, which is of a compressed format.
fn same_format_as_level_0(c: &GlContext, ti: usize, internalformat: GLenum) -> bool {
    let t = &c.objs_ref().textures[ti];
    t.block_bytes == 0 && level_formats(c.group, ti, t.serial).code[0] == format_code(internalformat).unwrap_or(0)
}

/// Level 0 of 2D texture or cube map `ti` was just specified, in another
/// internal format than before or for the first time, and the levels above it
/// stayed: each is wrong beside it if it is of another format (ES 3.0
/// 3.8.13), and a 2D one that was wrong for its format alone is right now.
fn judge_levels_by_level_0(c: &mut GlContext, ti: usize) {
    let group = c.group;
    let t = &mut c.objs().textures[ti];
    let codes = level_formats(group, ti, t.serial).code;
    let cube = t.target == GL_TEXTURE_CUBE_MAP;
    for l in (1..CAP_MIP_LEVELS).filter(|&l| t.level_defined >> l & 1 != 0) {
        if codes[l] != codes[0] {
            t.level_bad |= 1 << l;
            if cube {
                t.level_faces[l] = 0;
            }
        } else if !cube && t.level_faces[l] != 0 {
            t.level_bad &= !(1 << l);
        }
    }
}

/// Every level of texture `ti` is of `internalformat` (glTexStorage*, an
/// EGLImage).
fn note_every_level_format(c: &GlContext, ti: usize, internalformat: GLenum) {
    let serial = c.objs_ref().textures[ti].serial;
    level_formats(c.group, ti, serial).code = [format_code(internalformat).unwrap_or(0); CAP_MIP_LEVELS];
}

/// glGenerateMipmap made the levels after `base` up to `last`.
fn generated_level_formats(group: u8, ti: usize, serial: u32, base: usize, last: usize) {
    let f = level_formats(group, ti, serial);
    let code = f.code.get(base).copied().unwrap_or(0);
    f.code.iter_mut().take(last + 1).skip(base + 1).for_each(|l| *l = code);
}

/// The format rules of an image specification call (glTexImage2D/3D) on the
/// ES 3.0 surface (ES 3.0.6 3.8.3): an internal format this GL does not have
/// is GL_INVALID_VALUE, a (format, type) no table pairs with it
/// GL_INVALID_OPERATION ([`pair_listed`]), and a back end that samples none
/// of an es3_formats format's storage classes refuses it by name. False when
/// the call failed. The ES 2.0 surface has its own rules, in the callers.
fn es3_image_check(c: &mut GlContext, internalformat: GLenum, format: GLenum, type_: GLenum, func: &str) -> bool {
    if crate::REPORT_ES2 {
        return true;
    }
    let Some(code) = format_code(internalformat) else {
        c.set_error(GL_INVALID_VALUE, func);
        return false;
    };
    if !pair_listed(code, format, type_) {
        c.set_error(GL_INVALID_OPERATION, func);
        return false;
    }
    es3_formats::find(internalformat).is_none_or(|(_, e)| es3_storage_or_refuse(c, e, func).is_some())
}

/// Does the READ framebuffer have a sample buffer (GL_SAMPLE_BUFFERS 1)? The
/// copy entry points call this after `as_read` has made the read framebuffer
/// the current binding, so `bound_framebuffer` is the read one here: a 4x
/// framebuffer object, or the window when it is multisampled.
fn read_has_samples(c: &GlContext) -> bool {
    if c.bound_framebuffer == 0 {
        c.default_samples > 1
    } else {
        framebuffer::framebuffer_samples(c) > 0
    }
}

/// The internal format `level` of texture `ti` was specified with
/// ([`LevelFormats`]); for a level without a record, the texture's own.
fn level_internalformat(c: &GlContext, ti: usize, level: u32) -> GLenum {
    let t = &c.objs_ref().textures[ti];
    let code = level_formats(c.group, ti, t.serial).code.get(level as usize).copied().unwrap_or(0);
    let row = |i| es3_formats::by_index(i).map(|e| e.internalformat);
    let noted = if code & ES3_ROW != 0 {
        row(code & !ES3_ROW)
    } else {
        (code as usize).checked_sub(1).and_then(|i| TEXEL_PAIRS.get(i)).map(|p| p.internalformat)
    };
    match noted.or_else(|| row(t.es3_fmt)).unwrap_or(t.format) {
        /* an EGLImage is recorded as GL_RGBA, an RGB565 one too */
        GL_RGBA if t.external && t.format == GL_RGB => GL_RGB,
        f => f,
    }
}

/// What glCopyTex* judges a colour format by: its name, whatever the back
/// end stores it as.
#[derive(Clone, Copy)]
struct CopyFormat {
    /// Bits of red, green, blue, alpha; 0 for a channel it has not.
    bits: [u8; 4],
    class: es3_formats::Class,
    srgb: bool,
}

/// The [`CopyFormat`] of an internal format. An unsized one has eight bits a
/// channel, and luminance counts as red (ES 3.0.6 3.8.5). None for a format
/// no copy reads or writes: depth, RGB9_E5.
fn copy_format(internalformat: GLenum) -> Option<CopyFormat> {
    use es3_formats::Class::{Float, Unorm};
    if let Some((_, e)) = es3_formats::find(internalformat) {
        let wide = match e.types[0] {
            GL_UNSIGNED_INT_5_9_9_9_REV => return None,
            GL_UNSIGNED_INT_2_10_10_10_REV => [10, 10, 10, 2],
            GL_UNSIGNED_INT_10F_11F_11F_REV => [11, 11, 10, 0],
            GL_UNSIGNED_BYTE | GL_BYTE => [8; 4],
            GL_UNSIGNED_SHORT | GL_SHORT | GL_HALF_FLOAT => [16; 4],
            _ => [32; 4],
        };
        let bits = core::array::from_fn(|k| if k < e.comps as usize { wide[k] } else { 0 });
        return Some(CopyFormat { bits, class: e.class, srgb: false });
    }
    let (bits, class) = match internalformat {
        GL_RGBA | GL_BGRA_EXT | GL_RGBA8 | GL_BGRA8_EXT | GL_SRGB8_ALPHA8 => ([8; 4], Unorm),
        GL_RGB | GL_RGB8 | GL_SRGB8 => ([8, 8, 8, 0], Unorm),
        GL_RG | GL_RG8 => ([8, 8, 0, 0], Unorm),
        GL_RED | GL_R8 | GL_LUMINANCE => ([8, 0, 0, 0], Unorm),
        GL_LUMINANCE_ALPHA => ([8, 0, 0, 8], Unorm),
        GL_ALPHA => ([0, 0, 0, 8], Unorm),
        GL_RGBA4 => ([4; 4], Unorm),
        GL_RGB5_A1 => ([5, 5, 5, 1], Unorm),
        GL_RGB565 => ([5, 6, 5, 0], Unorm),
        GL_RGBA16F => ([16; 4], Float),
        GL_RG16F => ([16, 16, 0, 0], Float),
        GL_R16F => ([16, 0, 0, 0], Float),
        GL_RGBA32F => ([32; 4], Float),
        GL_R32F => ([32, 0, 0, 0], Float),
        _ => return None,
    };
    Some(CopyFormat { bits, class, srgb: matches!(internalformat, GL_SRGB8 | GL_SRGB8_ALPHA8) })
}

/// The [`CopyFormat`] of the source buffer's effective internal format (ES
/// 3.0.6 3.8.5): the sized format the bound framebuffer's colour image was
/// made with; for an unsized texture the one table 3.12 derives from its
/// type; for the window the channel sizes this GL reports. An XRGB8888
/// window has the config of an RGBA8888 one, EGL_ALPHA_SIZE and
/// GL_ALPHA_BITS 8, and copies as that. None without a colour image.
fn copy_source_format(c: &GlContext) -> Option<CopyFormat> {
    if c.bound_framebuffer == 0 {
        return copy_format(match c.default_format {
            GLES_SURF_RGB565 => GL_RGB565,
            GLES_SURF_RGB10_A2 => GL_RGB10_A2,
            backend::GLES_SURF_SRGB8_A8 => GL_SRGB8_ALPHA8,
            backend::GLES_SURF_RGBA16F => GL_RGBA16F,
            _ => GL_RGBA8,
        });
    }
    let a = &c.framebuffer_ref(c.bound_framebuffer)?.color;
    match a.type_ {
        GL_TEXTURE => {
            let type_ = c.texture_ref(a.name)?.type_;
            copy_format(match (level_internalformat(c, a.name as usize, a.level.max(0) as u32), type_) {
                (GL_RGBA, GL_UNSIGNED_SHORT_4_4_4_4) => GL_RGBA4,
                (GL_RGBA, GL_UNSIGNED_SHORT_5_5_5_1) => GL_RGB5_A1,
                (GL_RGB, GL_UNSIGNED_SHORT_5_6_5) => GL_RGB565,
                (f, _) => f,
            })
        }
        GL_RENDERBUFFER => copy_format(c.renderbuffer_ref(a.name)?.internalformat),
        _ => None,
    }
}

/// May the read framebuffer's colour buffer be copied into an image of
/// `internalformat`? ES 3.0.6 3.8.5, for glCopyTexImage2D and, by the format
/// of the image they write, the sub-image commands. Always under
/// `report-es2`, whose rules are the callers'; and for an incomplete
/// framebuffer, whose own error comes later.
///
/// - Table 3.16: channels are dropped, never added. RGB9_E5, a signed
///   normalised and a depth image are never a destination.
/// - Both are sRGB encoded, or neither is.
/// - The component types agree. Fixed point and half float also convert into
///   each other (GL_EXT_color_buffer_half_float, issue 9: "subject to the
///   existing constraints on adding components", so their sizes may differ);
///   but half float into RGB10_A2 is refused, by the sizes.
/// - A sized image has exactly the buffer's component sizes. An unsized one
///   takes a format no larger or no smaller than the buffer's in every
///   channel, so RGB10_A2 has none with both colour and alpha.
fn es3_copy_compatible(c: &GlContext, internalformat: GLenum) -> bool {
    use es3_formats::Class::{Float, Snorm, Unorm};
    if crate::REPORT_ES2 || !framebuffer::fb_target_ok(c) {
        return true;
    }
    let (Some(src), Some(dst)) = (copy_source_format(c), copy_format(internalformat)) else { return false };
    /* the (source, image) sizes of the channels the image has */
    let sizes = || src.bits.into_iter().zip(dst.bits).filter(|&(_, d)| d != 0);
    if dst.class == Snorm || src.srgb != dst.srgb || sizes().any(|(s, _)| s == 0) {
        return false;
    }
    match (src.class, dst.class) {
        (Unorm, Float) if dst.bits[0] == 16 => return true,
        (Float, Unorm) if src.bits[0] == 16 && dst.bits[0] != 10 => return true,
        /* GL_EXT_color_buffer_float: the types alone are no error */
        (Unorm, Float) | (Float, Unorm) => {}
        (s, d) if s != d => return false,
        _ => {}
    }
    if matches!(
        internalformat,
        GL_RGBA | GL_BGRA_EXT | GL_RGB | GL_RG | GL_RED | GL_LUMINANCE | GL_LUMINANCE_ALPHA | GL_ALPHA
    ) {
        !(sizes().any(|(s, d)| s > d) && sizes().any(|(s, d)| s < d))
    } else {
        sizes().all(|(s, d)| s == d)
    }
}

/// The storage class of an ES 3.0 format on this back end, or the refusal
/// by name: a log line and GL_INVALID_OPERATION.
fn es3_storage_or_refuse(c: &mut GlContext, e: &es3_formats::Es3Format, func: &str) -> Option<u8> {
    let st = e.storage_here();
    if st.is_none() {
        glog!("{}: {} is not supported: this back end samples none of its storage classes", func, e.name);
        c.set_error(GL_INVALID_OPERATION, func);
    }
    st
}

/// Is `internalformat` GL_RGBA32F, the one sized name the original tables
/// store as another (`sized_format`: GL_RGBA32F is held as halves)? A
/// texture records it (`GlTexture::rgba32f`) so a framebuffer attachment can
/// report the sized format it was made with, which is what ES 3.0 4.4.4.1
/// judges. Never under `report-es2`, which keeps its answers.
fn is_rgba32f(internalformat: GLenum) -> bool {
    !crate::REPORT_ES2 && internalformat == GL_RGBA32F
}

/// Is `internalformat` an unsized depth format, GL_DEPTH_COMPONENT or
/// GL_DEPTH_STENCIL? ES 3.0 has them only through GL_OES_depth_texture and
/// GL_OES_packed_depth_stencil, which this build claims on the ES 2.0
/// surface alone; ES 3.0 4.4.4.2 makes only a sized depth format
/// depth-renderable. A texture records it (`GlTexture::unsized_depth`) so a
/// framebuffer attachment of it is incomplete (dEQP-GLES3
/// fbo.completeness.renderable.texture.depth.depth_component_unsigned_short
/// and three more). It still samples, as ES 3.0 core's GL_DEPTH_COMPONENT
/// does. Never under `report-es2`, which keeps its answers.
fn is_unsized_depth(internalformat: GLenum) -> bool {
    !crate::REPORT_ES2 && matches!(internalformat, GL_DEPTH_COMPONENT | GL_DEPTH_STENCIL)
}

/// `GlTexture::depth_bits` of an internal format: the depth bits of a sized
/// depth format, 0 for any other.
fn sized_depth_bits(internalformat: GLenum) -> u8 {
    match internalformat {
        GL_DEPTH_COMPONENT16 => 16,
        GL_DEPTH_COMPONENT24 | GL_DEPTH24_STENCIL8 => 24,
        GL_DEPTH_COMPONENT32F | GL_DEPTH32F_STENCIL8 => 32,
        _ => 0,
    }
}

/// `GlTexture::es3_fmt` of an internal format: its es3_formats index + 1
/// (`es3_formats::RGBA32F_OWN_INDEX` for GL_RGBA32F in its own class), 0 for
/// any other.
fn es3_index(internalformat: GLenum) -> u8 {
    if internalformat == GL_RGBA32F && rgba32f_own_class() {
        return es3_formats::RGBA32F_OWN_INDEX;
    }
    es3_formats::find(internalformat).map_or(0, |(i, _)| i)
}

/// Test hook: the GL core stores GL_RGBA32F in its own class wherever the
/// sampled mask holds it, as the GC does, whatever this build's back end.
#[cfg(test)]
static TEST_RGBA32F_OWN_CLASS: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Is GL_RGBA32F stored in GLES_TEXFMT_RGBA32F (16 bytes a texel, the floats
/// as given) rather than as halves? On the GC7000UL, whose sampled mask
/// holds the class (`backend::GC_SAMPLED_TEXFMTS`, `8f019dae`): it
/// samples the class as two G32R32 planes (docs/notes/gc-128bit-swizzle.md),
/// and RG32F / RGB32F take the class there too (es3_formats `F32_ST`). The
/// PowerVR opts in as well (its TPU samples the class as R32G32B32A32_FLOAT;
/// dEQP fills float textures with values beyond the half maximum 65504, as
/// the V3D's cdb74fd2 did for it). So does the V3D (its TMU samples the
/// class as RGBA32F at the 32-bit output, as it does RG32F and RGB32F): held
/// as halves, the 25 Pi 4 GL_RGBA32F rows of dEQP-GLES3 texture.format.sized
/// and texture.specification stored infinities (plan #428, fix-tex-spec,
/// tests/es3_tex_spec_pi4_v3d.rs). Elsewhere GL_EXT_color_buffer_float
/// making GL_RGBA32F colour-renderable (`framebuffer::ext_float_color_renderable`)
/// opts in too: a render target of the name holds 32-bit floats, so the
/// texture is stored as the RGBA32F surface it is drawn as. The Mali samples
/// the class on arch 7 (`gpu::mali::SAMPLED_TEXFMTS_JM`), which dEQP-GLES3
/// texture.format.sized and texture.specification need as the V3D's do; arch
/// 10's mask does not hold it. Never under `report-es2`, which keeps its
/// answers.
fn rgba32f_own_class() -> bool {
    let renderable = framebuffer::ext_float_color_renderable(GL_RGBA32F);
    #[cfg(not(test))]
    let opted_in =
        cfg!(any(feature = "gpu-vivante", feature = "gpu-powervr", feature = "gpu-v3d", feature = "gpu-mali"))
            || renderable;
    #[cfg(test)]
    let opted_in =
        cfg!(any(feature = "gpu-vivante", feature = "gpu-powervr", feature = "gpu-v3d", feature = "gpu-mali"))
            || renderable
            || TEST_RGBA32F_OWN_CLASS.load(core::sync::atomic::Ordering::Relaxed);
    !crate::REPORT_ES2 && opted_in && backend::sampled_texfmts() & backend::gles_texfmt_bit(GLES_TEXFMT_RGBA32F) != 0
}

/// A sub-image (format, type) against the level that takes it (ES 3.0.6
/// 3.8.5): the pairs glTexImage takes for the level's internal format
/// ([`pair_listed`]). A level below the highest one specified that has no
/// image itself is judged by level 0's. False (GL_INVALID_OPERATION set) when
/// no table lists the pair. Never under `report-es2`, which keeps its answers.
fn es3_sub_image_check(c: &mut GlContext, ti: usize, level: u32, format: GLenum, type_: GLenum, func: &str) -> bool {
    if crate::REPORT_ES2 {
        return true;
    }
    let f = level_formats(c.group, ti, c.objs_ref().textures[ti].serial);
    let code = f.code.get(level as usize).copied().filter(|&l| l != 0).unwrap_or(f.code[0]);
    let ok = pair_listed(code, format, type_);
    if !ok {
        c.set_error(GL_INVALID_OPERATION, func);
    }
    ok
}

/// The texel format a glTexImage2D/3D internal format is stored in, in a
/// texture whose [`GlTexture::render_wide`] is `render_wide`.
fn texfmt_of(internalformat: GLint, render_wide: bool) -> u8 {
    let tf = sized_format(internalformat as GLenum).map_or(GLES_TEXFMT_RGBA8, |(_, _, tf)| tf);
    /* ES 2.0's luminance/alpha formats go narrow where the backend samples
     * them so: a quarter (L8, A8) or half (LA8) of the RGBA8 store */
    if tf == GLES_TEXFMT_RGBA8 && backend::narrow_la_texels() {
        match internalformat as GLenum {
            GL_LUMINANCE => return GLES_TEXFMT_L8,
            GL_ALPHA => return GLES_TEXFMT_A8,
            GL_LUMINANCE_ALPHA => return GLES_TEXFMT_LA8,
            _ => {}
        }
    }
    narrow_rg_class(internalformat as GLenum, tf, render_wide)
}

/// The class GL_R8, GL_RG8 and the unsized GL_RED / GL_RG are stored in:
/// [`GLES_TEXFMT_R8`] / [`GLES_TEXFMT_RG8`], one and two bytes a texel,
/// where the back end samples the class ([`backend::sampled_texfmts`]) and
/// the texture has never been a render target (`render_wide`); `tf` (what
/// [`sized_format`] answers, RGBA8 for these names) otherwise. Issue #29198:
/// in RGBA8 the seven R8 glyph atlases of a CJK map style (up to 909x894)
/// took four times their size and ran the AM62P's 64 MiB pool out.
///
/// The formats are colour-renderable (ES 3.0 table 3.13; GL_EXT_texture_rg
/// for the unsized pair), and every colour path (attachment, PBE or TLB
/// target, read-back, copy, blit) works on the RGBA8 store, so a texture that
/// becomes a render target is widened into it ([`widen_for_render`]). That
/// widening is a copy of every texel into the same layout at four bytes a
/// texel, which holds only where the layout does not depend on the texel
/// size: no level alignment (`mip_level_align`) and no row alignment
/// (`linear_row_align`) in bytes. The PowerVR and the V3D have neither; a
/// back end with either keeps these formats in RGBA8.
fn narrow_rg_class(internalformat: GLenum, tf: u8, render_wide: bool) -> u8 {
    if tf != GLES_TEXFMT_RGBA8 || render_wide || !narrow_rg_scales() {
        return tf;
    }
    let narrow = match internalformat {
        GL_R8 | GL_RED => GLES_TEXFMT_R8,
        GL_RG8 | GL_RG => GLES_TEXFMT_RG8,
        _ => return tf,
    };
    if backend::sampled_texfmts() & backend::gles_texfmt_bit(narrow) != 0 {
        narrow
    } else {
        tf
    }
}

/// Is a narrow layout the RGBA8 one at a quarter or half the bytes, every
/// offset scaled by the texel size ([`narrow_rg_class`])?
fn narrow_rg_scales() -> bool {
    backend::mip_level_align() == 0 && backend::linear_row_align() == 0
}

/// Is `f` one of the narrow texel formats the GL core converts uploads into
/// from RGBA8 ([`pack_narrow`]): L8, A8, LA8, R8 or RG8?
fn is_narrow(f: u8) -> bool {
    matches!(f, GLES_TEXFMT_L8 | GLES_TEXFMT_A8 | GLES_TEXFMT_LA8 | GLES_TEXFMT_R8 | GLES_TEXFMT_RG8)
}

/// Pack `n` RGBA8 texels (what `convert_row` makes) into `dst` as the
/// narrow format `f` stores them: L = R, A = A (GL's luminance is the red
/// channel of an RGBA source, ES 2.0 3.7.2 and the copy rules of 3.7.2's
/// table 3.9); R8 keeps R and RG8 R and G (the channels the format has,
/// ES 3.0 table 3.11).
fn pack_narrow(dst: &mut [u8], rgba: &[u8], n: usize, f: u8) {
    for i in 0..n {
        let px = &rgba[i * 4..i * 4 + 4];
        match f {
            GLES_TEXFMT_L8 | GLES_TEXFMT_R8 => dst[i] = px[0],
            GLES_TEXFMT_A8 => dst[i] = px[3],
            GLES_TEXFMT_RG8 => {
                dst[i * 2] = px[0];
                dst[i * 2 + 1] = px[1];
            }
            _ => {
                dst[i * 2] = px[0];
                dst[i * 2 + 1] = px[3];
            }
        }
    }
}

/// Immutable storage: the whole chain at once. The store is RGBA8 for every
/// sized format but the float ones (see convert_row); the format/type pair
/// recorded is what the sized format unpacks from, so later glTexSubImage2D
/// calls convert. An ETC2 or EAC format gets the storage
/// glCompressedTexImage* makes for it ([`immutable_format`]).
#[no_mangle]
pub unsafe extern "C" fn glTexStorage2D(
    target: GLenum,
    levels: GLsizei,
    internalformat: GLenum,
    width: GLsizei,
    height: GLsizei,
) {
    const FUNC: &str = "glTexStorage2D";
    gl_trace!(glTexStorage2D);
    let Some(c) = context::current() else { return };

    if target != GL_TEXTURE_2D && target != GL_TEXTURE_CUBE_MAP {
        c.set_error(GL_INVALID_ENUM, FUNC);
        return;
    }
    if levels < 1 || width < 1 || height < 1 || width > MAX_TEXTURE_SIZE || height > MAX_TEXTURE_SIZE {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    if target == GL_TEXTURE_CUBE_MAP && width != height {
        c.set_error(GL_INVALID_VALUE, FUNC); /* a cube map face is square */
        return;
    }
    if let Some((_, e)) = es3_formats::find(internalformat) {
        if es3_storage_or_refuse(c, e, FUNC).is_none() {
            return;
        }
    }
    let (internalformat, decoded_from, blocks) = immutable_format(internalformat);
    let sized = if blocks { Some((internalformat, 0, 0)) } else { sized_format(internalformat) };
    let Some((format, type_, texfmt)) = sized else {
        c.set_error(GL_INVALID_ENUM, FUNC);
        return;
    };
    /* ES 3.0 3.8.4: GL_INVALID_OPERATION when the default texture object
     * (name 0) is bound. It was made immutable instead until 2026-09-24,
     * and dEQP-GLES3's state reset after
     * negative_api.texture.texstorage2d_invalid_binding then failed on it
     * and ended the run. */
    if binding_for(c, target).is_some_and(|b| *b == 0) {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    /* ES 3.0 3.8.4: more levels than the chain has (dEQP-GLES3
     * negative_api.texture.texstorage2d_invalid_levels) */
    if levels > i32::from(context::gl_mip_levels(width as u32, height as u32)) {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    let Some(ti) = active_texture(c, target) else {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    };
    if c.objs().textures[ti].immutable {
        c.set_error(GL_INVALID_OPERATION, FUNC); /* ES 3.0 3.8.4 */
        return;
    }
    if blocks {
        let layers = if target == GL_TEXTURE_CUBE_MAP { 6 } else { 1 };
        compressed_tex_storage(c, ti, layers, levels, internalformat, width, height, FUNC);
        return;
    }
    note_target_use(c, ti);
    let t = &mut c.objs().textures[ti];
    /* GL_R8 / GL_RG8 narrow where it may be (`narrow_rg_class`) */
    let texfmt = narrow_rg_class(internalformat, texfmt, t.render_wide);
    let layers = if target == GL_TEXTURE_CUBE_MAP { 6 } else { 1 };
    t.format = format; /* the layout asks whether it is depth (owned_or) */
    /* a one-level depth texture's storage waits for a reader (defers_storage);
     * a NPOT texture gets its whole chain where the backend holds one */
    let rc = if levels == 1 && defers_storage(target, format, texfmt, width as u32, height as u32, core::ptr::null()) {
        texture_alloc_storage_deferred(t, width as u32, height as u32, texfmt)
    } else {
        texture_alloc_storage_ex(t, width as u32, height as u32, layers, texfmt, false, levels > 1)
    };
    if rc != 0 {
        c.set_error(GL_OUT_OF_MEMORY, FUNC);
        return;
    }
    t.format = format;
    t.type_ = type_;
    t.decoded_from = decoded_from;
    t.es3_fmt = es3_index(internalformat);
    t.rgba32f = is_rgba32f(internalformat);
    t.unsized_depth = is_unsized_depth(internalformat);
    t.depth_bits = sized_depth_bits(internalformat);
    t.immutable = true;
    t.immutable_levels = levels as u8;
    /* Immutable storage defines every face at once, so a cube map laid out
     * this way is complete before a single texel is uploaded (ES 3.0 3.8.4).
     * That is the difference from glTexImage2D, which specifies one face per
     * call and may leave the set incomplete. */
    if target == GL_TEXTURE_CUBE_MAP {
        t.faces_set = 0x3f;
    }
    /* every level exists (undefined texels); a chain the store cannot hold
     * (NPOT) keeps the base level only */
    t.levels = levels.min(t.chain_levels as GLsizei) as u8;
    /* every level the application asked for exists (the store keeps what
     * it can; a NPOT chain samples from its base) */
    t.level_defined = ((1u32 << (levels as u32).min(15)) - 1) as u16;
    t.level_bad = 0;
    t.level_faces = [0x3f; CAP_MIP_LEVELS];
    note_every_level_format(c, ti, internalformat);
    end_target_use(c, ti);
}

#[no_mangle]
pub unsafe extern "C" fn glTexStorage3D(
    target: GLenum,
    levels: GLsizei,
    internalformat: GLenum,
    width: GLsizei,
    height: GLsizei,
    depth: GLsizei,
) {
    const FUNC: &str = "glTexStorage3D";
    gl_trace!(glTexStorage3D);
    let Some(c) = context::current() else { return };

    if target != GL_TEXTURE_2D_ARRAY && target != GL_TEXTURE_3D {
        c.set_error(GL_INVALID_ENUM, FUNC);
        return;
    }
    /* the limits glTexImage3D applies: MAX_3D_SIDE is also
     * GL_MAX_ARRAY_TEXTURE_LAYERS */
    let max_side = if target == GL_TEXTURE_3D { MAX_3D_SIDE } else { MAX_TEXTURE_SIZE };
    if levels < 1
        || !(1..=max_side).contains(&width)
        || !(1..=max_side).contains(&height)
        || !(1..=MAX_3D_SIDE).contains(&depth)
    {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    if let Some((_, e)) = es3_formats::find(internalformat) {
        if es3_storage_or_refuse(c, e, FUNC).is_none() {
            return;
        }
    }
    let (internalformat, decoded_from, blocks) = immutable_format(internalformat);
    let sized = if blocks { Some((internalformat, 0, 0)) } else { sized_format(internalformat) };
    let Some((format, type_, texfmt)) = sized else {
        c.set_error(GL_INVALID_ENUM, FUNC);
        return;
    };
    /* ES 3.0 3.8.4, as in glTexStorage2D; a 3D chain halves the depth
     * too, an array's does not */
    if binding_for(c, target).is_some_and(|b| *b == 0) {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    let deepest = if target == GL_TEXTURE_3D { width.max(depth) } else { width };
    if levels > i32::from(context::gl_mip_levels(deepest as u32, height as u32)) {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    /* depth and depth-stencil formats have no 3D target (ES 3.0.6 3.8.3) */
    if target == GL_TEXTURE_3D && depth_base_of(internalformat).is_some() {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    /* nor have the ETC2 and EAC formats: no glCompressedTexImage3D of one is
     * valid there (ES 3.0.6 3.8.4 and 3.8.6) */
    if target == GL_TEXTURE_3D && (blocks || decoded_from != 0) {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    let Some(ti) = active_texture(c, target) else {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    };
    if c.objs().textures[ti].immutable {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    if blocks {
        compressed_tex_storage(c, ti, depth as u32, levels, internalformat, width, height, FUNC);
        return;
    }
    note_target_use(c, ti);
    let t = &mut c.objs().textures[ti];
    let texfmt = narrow_rg_class(internalformat, texfmt, t.render_wide);
    if target == GL_TEXTURE_3D {
        if texture_alloc_storage_3d(t, width as u32, height as u32, depth as u32, texfmt) != 0 {
            c.set_error(GL_OUT_OF_MEMORY, FUNC);
            return;
        }
        t.format = format;
        t.type_ = type_;
        t.decoded_from = 0;
        t.es3_fmt = es3_index(internalformat);
        t.rgba32f = is_rgba32f(internalformat);
        t.unsized_depth = is_unsized_depth(internalformat);
        t.depth_bits = sized_depth_bits(internalformat);
        /* every level exists (3.8.4) and the store holds each one's texels;
         * a grid's levels above 0 are not the backend's (`levels` 1, see
         * texture_alloc_storage_3d) */
        t.levels = if t.grid_cols != 0 { 1 } else { levels.min(t.chain_levels as GLsizei) as u8 };
        t.immutable = true;
        t.immutable_levels = levels as u8;
        t.level_defined = ((1u32 << (levels as u32).min(15)) - 1) as u16;
        t.level_bad = 0;
        note_every_level_format(c, ti, internalformat);
        end_target_use(c, ti);
        return;
    }
    t.format = format; /* the layout asks whether it is depth (owned_or) */
    if texture_alloc_storage_ex(t, width as u32, height as u32, depth as u32, texfmt, false, levels > 1) != 0 {
        c.set_error(GL_OUT_OF_MEMORY, FUNC);
        return;
    }
    t.format = format;
    t.type_ = type_;
    t.decoded_from = decoded_from;
    t.es3_fmt = es3_index(internalformat);
    t.rgba32f = is_rgba32f(internalformat);
    t.unsized_depth = is_unsized_depth(internalformat);
    t.depth_bits = sized_depth_bits(internalformat);
    t.immutable = true;
    t.immutable_levels = levels as u8;
    t.levels = levels.min(t.chain_levels as GLsizei) as u8;
    /* every level the application asked for exists (the store keeps what
     * it can; a NPOT chain samples from its base) */
    t.level_defined = ((1u32 << (levels as u32).min(15)) - 1) as u16;
    t.level_bad = 0;
    t.level_faces = [0x3f; CAP_MIP_LEVELS];
    note_every_level_format(c, ti, internalformat);
    end_target_use(c, ti);
}

/// Unit tests: forget the faces and layers [`DEPTH_LAYER`] recorded, as
/// framebuffer.rs forgets its `DepthTarget`s (testutil::TestGl calls this
/// when it is created and dropped).
#[cfg(any(test, feature = "testutil"))]
pub(crate) fn reset_for_tests() {
    // SAFETY: tests holding a TestGl are serialised.
    unsafe { *DEPTH_LAYER.get() = [[DepthLayer { layer: 0, gen: 0 }; MAX_TEXTURES]; MAX_SHARE_GROUPS] };
}

#[cfg(test)]
mod tests;
