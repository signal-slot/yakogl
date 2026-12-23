// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The shader ABI (`include/gles_shaderc.h`): the compiled shader record
//! ([`ShcShader`]) with its per-GPU halves, the back end's table of entry
//! points ([`ShcBackend`]), and the blend and render-target keys a variant is
//! asked by. The structs are `#[repr(C)]`: they are shared with C consumers
//! and the generated tables. The library's `shaderc` module re-exports every
//! item here beside the back ends themselves (`yakogl::shaderc::ShcShader`);
//! use those paths.

use core::ffi::{c_char, c_void};

/* enum shc_stage */
pub const SHC_STAGE_VERTEX: u32 = 0;
pub const SHC_STAGE_FRAGMENT: u32 = 1;

/* enum shc_blend_factor: Mesa's pipe_blendfactor codes, so the generator and
 * the runtime agree. */
pub const SHC_BF_ONE: u32 = 1;
pub const SHC_BF_SRC_COLOR: u32 = 2;
pub const SHC_BF_SRC_ALPHA: u32 = 3;
pub const SHC_BF_DST_ALPHA: u32 = 4;
pub const SHC_BF_DST_COLOR: u32 = 5;
pub const SHC_BF_SRC_ALPHA_SATURATE: u32 = 6;
pub const SHC_BF_CONST_COLOR: u32 = 7;
pub const SHC_BF_CONST_ALPHA: u32 = 8;
pub const SHC_BF_INVERT: u32 = 0x10;
pub const SHC_BF_ZERO: u32 = SHC_BF_INVERT | SHC_BF_ONE;
pub const SHC_BF_INV_SRC_COLOR: u32 = SHC_BF_INVERT | SHC_BF_SRC_COLOR;
pub const SHC_BF_INV_SRC_ALPHA: u32 = SHC_BF_INVERT | SHC_BF_SRC_ALPHA;
pub const SHC_BF_INV_DST_ALPHA: u32 = SHC_BF_INVERT | SHC_BF_DST_ALPHA;
pub const SHC_BF_INV_DST_COLOR: u32 = SHC_BF_INVERT | SHC_BF_DST_COLOR;
pub const SHC_BF_INV_CONST_COLOR: u32 = SHC_BF_INVERT | SHC_BF_CONST_COLOR;
pub const SHC_BF_INV_CONST_ALPHA: u32 = SHC_BF_INVERT | SHC_BF_CONST_ALPHA;

/* enum shc_blend_func */
pub const SHC_BLEND_ADD: u32 = 0;
pub const SHC_BLEND_SUBTRACT: u32 = 1;
pub const SHC_BLEND_REVERSE_SUBTRACT: u32 = 2;
pub const SHC_BLEND_MIN: u32 = 3;
pub const SHC_BLEND_MAX: u32 = 4;

/// Blend-variant key: [0:4] src_rgb, [5:9] dst_rgb, [10:14] src_a, [15:19]
/// dst_a, [20:22] eq_rgb, [23:25] eq_a, [26:29] disabled colour channels.
pub const fn shc_blend_key(src_rgb: u32, dst_rgb: u32, src_a: u32, dst_a: u32, eq_rgb: u32, eq_a: u32) -> u32 {
    src_rgb | (dst_rgb << 5) | (src_a << 10) | (dst_a << 15) | (eq_rgb << 20) | (eq_a << 23)
}

/// GC7000 only. Blending and colour masks are pixel-engine state on that part,
/// so the blend key is always 0 there and the whole space is free; this
/// borrows the value 1 to mean "the same fragment shader, compiled for the
/// opposite front-face winding". See [`ShcShader::reads_front_facing`].
pub const SHC_VIV_KEY_FRONT_FLIPPED: u32 = 1;

/// The glColorMask part of the key (bit 0 = R ... bit 3 = A, set = disabled).
pub const fn shc_blend_key_mask_off(disabled_rgba: u32) -> u32 {
    (disabled_rgba & 0xf) << 26
}

/// Bits 30..31: the render target class the colour output is packed for
/// (glsl2usc '@rt' variants, pco_shc PCO_SHC_OUT): 0 RGBA8 unorm (the base
/// shader), 1 RGBA16F (four halves in two dwords), 2 R16F, 3 R32F.
pub const SHC_BLEND_KEY_RT_SHIFT: u32 = 30;
pub const fn shc_blend_key_rt(cls: u32) -> u32 {
    (cls & 3) << SHC_BLEND_KEY_RT_SHIFT
}
pub const SHC_RT_RGBA8: u32 = 0;
pub const SHC_RT_F16X4: u32 = 1;
pub const SHC_RT_F16: u32 = 2;
pub const SHC_RT_F32: u32 = 3;
/// An sRGB target (`GLES_SURF_SRGB8_A8`, docs/es3/srgb.md): the colour is
/// written as four linear halves in two dwords, as for [`SHC_RT_F16X4`], but
/// saturated -- the target is unsigned normalised, so the blend's source is
/// clamped as for RGBA8 and so is what is written, which keeps the F16
/// accumulation the next blend reads inside [0, 1] -- and the PowerVR's PBE
/// encodes it on store (pco: `to_pbe_format`, pco_nir_pvfio.c:97-101, the
/// `nir_fsat` before an F16 pack). Not a value of the 2-bit class field:
/// [`shc_blend_key_target`] says how the key carries it.
pub const SHC_RT_SRGB: u32 = 4;

/// The tag of an sRGB key: the alpha mask bit [29] together with a
/// one-channel class (F16 or F32) in [30:31], a combination no other key
/// has, because a one-channel target has no alpha and its key never carries
/// that bit ([`shc_blend_key_target`]).
const SHC_BLEND_KEY_SRGB_TAG: u32 = 1 << 29;

/// The render-target part of a blend key: the channels `glColorMask`
/// disables (`disabled_rgba`, bit 0 R .. bit 3 A) and the target class.
///
/// * RGBA8, F16X4: [26:29] the four mask bits, [30:31] the class.
/// * F16, F32 (one channel): [26] red's mask bit only -- green, blue and
///   alpha do not exist, so their bits are dropped and every such key has
///   [27:29] clear -- and [30:31] the class.
/// * sRGB ([`SHC_RT_SRGB`], which the 2-bit field cannot hold): [26:28] the
///   red, green and blue mask bits, [29] set (the tag), [30:31] F16 plus
///   alpha's mask bit (2: alpha written, 3: alpha masked).
///
/// Every key made before the sRGB class keeps its value, except a
/// one-channel target's under a mask of green, blue or alpha, which changes
/// nothing that is drawn. [`shc_blend_key_class`] and
/// [`shc_blend_key_masked`] read the two back.
pub const fn shc_blend_key_target(cls: u32, disabled_rgba: u32) -> u32 {
    let off = disabled_rgba & 0xf;
    match cls {
        SHC_RT_SRGB => {
            ((off & 7) << 26) | SHC_BLEND_KEY_SRGB_TAG | ((SHC_RT_F16 | (off >> 3)) << SHC_BLEND_KEY_RT_SHIFT)
        }
        SHC_RT_F16 | SHC_RT_F32 => ((off & 1) << 26) | (cls << SHC_BLEND_KEY_RT_SHIFT),
        _ => (off << 26) | ((cls & 3) << SHC_BLEND_KEY_RT_SHIFT),
    }
}

/// Several sRGB attachments in one draw (the PowerVR, docs/es3/srgb.md 4.4):
/// the fragment shader encodes each output's red, green and blue to the
/// sRGB curve itself (alpha is linear) and writes the output as RGBA8
/// bytes, one pixel output register each, which the PBE stores as an
/// RGBA8 attachment. The halves an sRGB target takes alone (two registers,
/// [`SHC_RT_SRGB`]) would put three attachments past the pixel's four
/// output registers. The key is the sRGB class's target bits with every
/// blend field [0:25] zero: src_rgb 0 is no blend factor, so no blend key
/// has it, and an integer target's key has [30:31] clear. There is no
/// blend and no colour mask: a blend in linear space reads the pixel
/// decoded, which the bytes do not give.
pub const SHC_BLEND_KEY_SRGB_ENCODED: u32 = shc_blend_key_target(SHC_RT_SRGB, 0);

/// The render-target class a key is for ([`shc_blend_key_target`]).
pub const fn shc_blend_key_class(key: u32) -> u32 {
    let rt = key >> SHC_BLEND_KEY_RT_SHIFT;
    if rt >= SHC_RT_F16 && key & SHC_BLEND_KEY_SRGB_TAG != 0 {
        SHC_RT_SRGB
    } else {
        rt
    }
}

/// The channels a key's colour mask disables, bit 0 R .. bit 3 A
/// ([`shc_blend_key_target`]).
pub const fn shc_blend_key_masked(key: u32) -> u32 {
    if shc_blend_key_class(key) == SHC_RT_SRGB {
        ((key >> 26) & 7) | (((key >> SHC_BLEND_KEY_RT_SHIFT) & 1) << 3)
    } else {
        (key >> 26) & 0xf
    }
}

/// The colour output of an integer render target (ES 3.0 table 3.13's
/// integer rows), as a blend-variant key: the src_rgb field [0:4] is 0,
/// which no blend key has (every `shc_blend_factor` is 1 or more), and the
/// fields a blend would use carry the target's layout instead -- [5:6] the
/// channel count (1: one, 2: two, 3: four; never 0, so no such key is 0),
/// [7:8] the channel width (0: 8
/// bits, 1: 16, 2: 32, 3: RGB10_A2UI's 10/10/10/2), [9] signed. No blend
/// applies to such a target (ES 3.0 4.1.7) and [30:31] stay 0; the colour
/// mask keeps its bits [26:29]. The program writes the output as the
/// target's packed dwords, bit-inserted with no conversion, the way Mesa's
/// pco packs a pure integer format (`ShcIntRt`; pco_nir_pvfio.c
/// pack_to_format).
pub const fn shc_blend_key_int_rt(rt: ShcIntRt) -> u32 {
    let ch = match rt.channels {
        1 => 1,
        2 => 2,
        _ => 3,
    };
    let w = match rt.bits {
        8 => 0,
        16 => 1,
        32 => 2,
        _ => 3,
    };
    (ch << 5) | (w << 7) | ((rt.signed as u32) << 9)
}

/// An integer render target's layout, as [`shc_blend_key_int_rt`] keys it:
/// what the fragment shader packs its integer output into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShcIntRt {
    /// 1, 2 or 4 channels.
    pub channels: u8,
    /// 8, 16 or 32 bits a channel; 10 for RGB10_A2UI (alpha 2).
    pub bits: u8,
    /// Signed (an `ivec4` output); else unsigned.
    pub signed: bool,
}

impl ShcIntRt {
    /// The integer target a key is for; `None` for any other key (0, or a
    /// blend's, whose src_rgb field is never 0).
    pub const fn of_key(key: u32) -> Option<ShcIntRt> {
        if key == 0 || key & 0x1f != 0 || key >> SHC_BLEND_KEY_RT_SHIFT != 0 {
            return None;
        }
        let channels = match (key >> 5) & 3 {
            1 => 1,
            2 => 2,
            3 => 4,
            _ => return None,
        };
        let bits = match (key >> 7) & 3 {
            0 => 8,
            1 => 16,
            2 => 32,
            _ => 10,
        };
        if bits == 10 && channels != 4 {
            return None;
        }
        Some(ShcIntRt { channels, bits, signed: (key >> 9) & 1 != 0 })
    }

    /// The 32-bit pixel output dwords the packed value takes:
    /// `DIV_ROUND_UP(channels * bits, 32)`, as pco counts them
    /// (pco_nir_pvfio.c:177).
    pub const fn dwords(&self) -> u32 {
        let bits = if self.bits == 10 { 32 } else { self.channels as u32 * self.bits as u32 };
        bits.div_ceil(32)
    }
}

/// ONE/ZERO ADD on both channels with every channel written: no variant.
pub const SHC_BLEND_KEY_REPLACE: u32 =
    shc_blend_key(SHC_BF_ONE, SHC_BF_ZERO, SHC_BF_ONE, SHC_BF_ZERO, SHC_BLEND_ADD, SHC_BLEND_ADD);

/// ZERO/ONE ADD on both channels: the pixel written back as it was. The GL
/// core runs it for a draw that only updates the stencil through `discard`
/// (`gl::draw`, stencil_only_discard), in the target's class.
pub const SHC_BLEND_KEY_KEEP: u32 =
    shc_blend_key(SHC_BF_ZERO, SHC_BF_ONE, SHC_BF_ZERO, SHC_BF_ONE, SHC_BLEND_ADD, SHC_BLEND_ADD);

pub const SHC_NO_PSIZE: u8 = 0xff;
pub const SHC_NO_BLEND_CONSTS: u8 = 0xff;
/// The glBlendColor rgba dwords glsl2usc appends to a CONSTANT_\* variant's
/// uniform block (the program keeps room for them past the block the
/// application writes; see [`crate::gl_limits::BLEND_CONSTS_DWORDS`]).
pub const SHC_BLEND_CONSTS_DWORDS: usize = 4;
pub const SHC_UNIFORM_NAME_MAX: usize = 64;
pub const SHC_UNIFORM_NO_BLOCK: u16 = 0xffff;
pub const SHC_NO_META: u16 = 0xffff;
/// The full-mode (discard) FS meta word: colour writes on all 8 RTs, every
/// sample-mask bit, no alpha-to-coverage / alpha-to-one.
pub const SHC_FS_META_DEFAULT: u32 = 0x01ff_fffe;

/// `struct shc_varying`: one interpolated fragment input / vertex output.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ShcVarying {
    pub location: u8,
    pub components: u8,
    /// 0 smooth (perspective), 1 noperspective, 2 flat.
    pub interp: u8,
    pub vtxout_off: u8,
    pub name: [c_char; 32],
}

impl ShcVarying {
    pub const ZERO: ShcVarying = ShcVarying { location: 0, components: 0, interp: 0, vtxout_off: 0, name: [0; 32] };
}

/// `struct shc_attrib`: one vertex attribute.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ShcAttrib {
    pub location: u8,
    pub components: u8,
    pub vi_reg: u8,
    pub format: u8,
    pub name: [c_char; 32],
    pub gl_type: u16,
}

impl ShcAttrib {
    pub const ZERO: ShcAttrib =
        ShcAttrib { location: 0, components: 0, vi_reg: 0, format: 0, name: [0; 32], gl_type: 0 };
}

/// Vertex attributes a shader may declare for the link-time layout
/// ([`ShcAttribMap`]): more than the 16 locations, since aliasing lets a
/// shader declare more attributes than there are locations.
pub const SHC_MAX_DECLARED_ATTRIBS: usize = 32;

/// `struct shc_attrib_binding`: one declared vertex attribute and the GL
/// location the link decided for it (src/shaderc/SHADERC_NOTES.md,
/// "Attribute registers decided at link").
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ShcAttribBinding {
    /// The attribute's name, as in the source (the same field as
    /// [`ShcAttrib::name`]): the C view, cut to 31 bytes. A back end finds
    /// the attribute by [`Self::decl`] when it is set, and by this field
    /// only when the name fits it ([`ShcNames`]).
    pub name: [c_char; 32],
    /// The generic attribute index of its first column: glBindAttribLocation's
    /// index when bound, else the lowest free run the link found.
    /// [`SHC_ATTRIB_NO_LOCATION`] in a compile's `declared` list (not decided yet).
    pub location: u8,
    /// Locations it takes: 1, or 2/3/4 for a matN (one per column).
    pub columns: u8,
    /// The GL type as declared (`GL_FLOAT_VEC4`, `GL_FLOAT_MAT3`, ...): what
    /// glGetActiveAttrib reports for it, also when it shares its location
    /// with another name and the record's row carries the other one.
    pub gl_type: u16,
    /// 1: the shader statically reads it, so it is an active attribute
    /// (ES 2.0 2.10.4); 0: declared only. The compile that sets
    /// `layout_at_link` fills it; a relink does not change it.
    pub active: u8,
    /// The attribute's index in the source's declarations (the front end's
    /// reflection order), [`SHC_ATTRIB_NO_DECL`] when the map's maker did
    /// not know it. A back end that compiles the source again with the map
    /// finds the attribute by it, so a name longer than [`Self::name`]
    /// holds is never matched on the cut bytes. The byte was the struct's
    /// padding: the layout is unchanged.
    pub decl: u8,
}

/// `ShcAttribBinding::location` of an attribute no location was decided for.
pub const SHC_ATTRIB_NO_LOCATION: u8 = 0xff;

/// `ShcAttribBinding::decl` of an entry whose declaration index is not
/// known: its name fits the field, which then names it whole.
pub const SHC_ATTRIB_NO_DECL: u8 = 0xff;

impl ShcAttribBinding {
    pub const ZERO: ShcAttribBinding =
        ShcAttribBinding { name: [0; 32], location: 0, columns: 0, gl_type: 0, active: 0, decl: SHC_ATTRIB_NO_DECL };
}

/// `struct shc_attrib_map`: every declared vertex attribute of a program's
/// vertex shader with the location the link decided -- the input layout a
/// back end compiles the vertex shader with at link (`compile_vs_linked`).
/// Two entries whose location ranges overlap alias. No register numbers:
/// each back end places the attributes it reads itself.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ShcAttribMap {
    pub count: u8,
    pub b: [ShcAttribBinding; SHC_MAX_DECLARED_ATTRIBS],
}

impl ShcAttribMap {
    pub const ZERO: ShcAttribMap = ShcAttribMap { count: 0, b: [ShcAttribBinding::ZERO; SHC_MAX_DECLARED_ATTRIBS] };
}

/// Section 7.5's built-in uniform `gl_DepthRange` as the rows a compiled
/// shader that reads it carries (the online compiler's reflection puts them
/// after the application's uniforms), in the order the section declares the
/// members. The GL core fills them from glDepthRangef at draw time.
pub const SHC_DEPTH_RANGE_ROWS: [&str; 3] = ["gl_DepthRange.near", "gl_DepthRange.far", "gl_DepthRange.diff"];

/// One active uniform block of a compiled shader (ES 3.00 section 4.3.7):
/// its GL name (`Block`, or `Block[k]` for an element of an array of
/// blocks), its std140 size in bytes, and its members, a run of
/// [`ShcBlocks::members`].
///
/// Rust-only, deliberately: only the online compiler produces blocks (the
/// offline tables never do), so the table lives in the
/// online back end's own record behind `priv_` and the GL core reads it
/// through [`uniform_blocks`]. `struct shc_shader`, its C header and the
/// generated tables are unchanged (team-lead, 2026-09-24).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShcBlock {
    pub name: &'static str,
    pub data_size: u32,
    pub first_member: u16,
    pub num_members: u16,
}

/// One member of a uniform block as GL names it, where it lives in the
/// bound buffer (std140, bytes), and the row of
/// [`ShcShader::uniform_table`] it fills ([`SHC_BLOCK_NO_ROW`] when the
/// shader's table has none).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShcBlockMember {
    pub name: &'static str,
    pub row: u16,
    pub offset: u32,
    pub array_stride: u32,
    pub matrix_stride: u32,
    pub row_major: bool,
    pub gl_type: u16,
    pub array_size: u16,
}

pub const SHC_BLOCK_NO_ROW: u16 = u16::MAX;

/// `(columns, rows)` of a GL uniform type: a scalar is (1, 1), a vecN
/// (1, N), a matCxR (C, R).
pub fn gl_type_shape(t: u16) -> (usize, usize) {
    use crate::gl_consts::*;
    match u32::from(t) {
        GL_FLOAT_VEC2 | GL_INT_VEC2 | GL_UNSIGNED_INT_VEC2 | GL_BOOL_VEC2 => (1, 2),
        GL_FLOAT_VEC3 | GL_INT_VEC3 | GL_UNSIGNED_INT_VEC3 | GL_BOOL_VEC3 => (1, 3),
        GL_FLOAT_VEC4 | GL_INT_VEC4 | GL_UNSIGNED_INT_VEC4 | GL_BOOL_VEC4 => (1, 4),
        GL_FLOAT_MAT2 => (2, 2),
        GL_FLOAT_MAT3 => (3, 3),
        GL_FLOAT_MAT4 => (4, 4),
        GL_FLOAT_MAT2x3 => (2, 3),
        GL_FLOAT_MAT2x4 => (2, 4),
        GL_FLOAT_MAT3x2 => (3, 2),
        GL_FLOAT_MAT3x4 => (3, 4),
        GL_FLOAT_MAT4x2 => (4, 2),
        GL_FLOAT_MAT4x3 => (4, 3),
        _ => (1, 1),
    }
}

impl ShcBlockMember {
    /// Where dword `rel` of the member's row in the stage's flat uniform
    /// array (`row_dwords` long) lies in the bound buffer: its byte offset
    /// from the start of the bound range, by the std140 layout the member
    /// records. `None` for a dword of the row that holds no value (the
    /// padding of a vec3 element or of a 3-row column) or one past the row.
    ///
    /// The row is the reflection's packing, as `glUniform*` writes it: the
    /// elements one after another, `row_dwords / array_size` dwords each; a
    /// matrix element as its columns, each strided to 2 dwords for 2 rows
    /// and to 4 otherwise, a column's rows one dword apart. The buffer is
    /// std140: element `e` at `offset + e * array_stride`; in it, column `c`
    /// row `r` of a matrix at `c * matrix_stride + 4 * r`, or at
    /// `r * matrix_stride + 4 * c` for a row_major one; a vector's
    /// component `r` at `4 * r`.
    ///
    /// The GL core copies a block into the row through this
    /// (`program::copy_block_member`), and the PowerVR's and the GC7000's
    /// code reads a member in place through it
    /// (docs/notes/pvr-ubo-memory-load.md §9,
    /// docs/notes/gc-ubo-const-limit.md §9), so they agree by construction.
    pub fn byte_of(&self, row_dwords: u16, rel: u32) -> Option<u32> {
        let (cols, rows) = gl_type_shape(self.gl_type);
        let (cols, rows) = (cols as u32, rows as u32);
        let n = u32::from(self.array_size.max(1));
        let el_dw = u32::from(row_dwords) / n;
        if el_dw == 0 || rel >= el_dw * n {
            return None;
        }
        let (e, w) = (rel / el_dw, rel % el_dw);
        let within = if cols > 1 {
            let col_dw = if rows == 2 { 2 } else { 4 };
            let (c, r) = (w / col_dw, w % col_dw);
            if c >= cols || r >= rows {
                return None;
            }
            if self.row_major {
                r * self.matrix_stride + 4 * c
            } else {
                c * self.matrix_stride + 4 * r
            }
        } else {
            if w >= rows {
                return None;
            }
            4 * w
        };
        self.offset.checked_add(e.checked_mul(self.array_stride)?)?.checked_add(within)
    }
}

/// One ES 3.00 fragment output variable as the source declares it
/// (`layout(location = 1) out vec4 o[2];`): the name, the location the
/// front end resolved for it (its first element's, for an array), and the
/// elements of an array, each at the next location. glGetFragDataLocation
/// answers from these (ES 3.0 3.9.2). A GLSL ES 1.00 shader declares none:
/// `gl_FragColor` and `gl_FragData` are built-ins, not outputs a name finds.
///
/// Rust-only, as [`ShcBlock`] is: the reflection of a shader our compiler
/// made (a record or a precompiled row) carries it in [`ShcBlocks`], and
/// `struct shc_shader` is unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShcFragOutput {
    pub name: &'static str,
    pub location: u8,
    /// Elements of an array output; 0 for an output that is not an array
    /// (`o[0]` names no element of it).
    pub array_size: u8,
}

impl ShcFragOutput {
    /// The location `name` (a NUL-free GL name) has in this output: its
    /// location for the output's own name (an array's first element), and
    /// location + k for `name[k]` with k an element of an array output.
    /// `None` for every other name, an element past the array included.
    pub fn location_of(&self, name: &[u8]) -> Option<u8> {
        let rest = name.strip_prefix(self.name.as_bytes())?;
        if rest.is_empty() {
            return Some(self.location);
        }
        /* `[k]`: decimal digits only, as glGetUniformLocation reads them */
        let digits = rest.strip_prefix(b"[")?.strip_suffix(b"]")?;
        if self.array_size == 0 || digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
            return None;
        }
        /* an index past a u8 is past every array (array_size is a u8) */
        let k = core::str::from_utf8(digits).ok()?.parse::<u8>().ok()?;
        if k >= self.array_size {
            return None;
        }
        self.location.checked_add(k)
    }
}

/// One row of a compiled shader whose fixed name field cannot hold its name
/// ([`ShcNames`]): the row's index in its table and the whole name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShcLongName {
    /// The row: an index into `varyings`, `attribs`, `declared`, the
    /// uniform table, `viv.in_` or `viv.out`, by the list it is in.
    pub row: u16,
    /// For an attribute row (`ShcNames::attribs`), the attribute's index in
    /// the source's declarations ([`ShcAttribBinding::decl`]); for a
    /// `declared` row it is the row itself. [`SHC_ATTRIB_NO_DECL`] in the
    /// other lists.
    pub decl: u8,
    pub name: &'static str,
}

/// The whole names of the rows of a compiled shader whose fixed C name
/// field (`[c_char; 32]`, or [`SHC_UNIFORM_NAME_MAX`] for a uniform) cannot
/// hold them: every name of 31 (63) characters or more. A field holds at
/// most that many bytes and a NUL (`util::set_name`), so a name that fills
/// it may have been cut, and two names that share the first bytes read
/// back alike. GLSL ES 1.00 sets no limit on a name, 3.00 one of 1,024
/// characters (section 3.8).
///
/// Rust-only, as [`ShcBlock`] is: the record of a shader our compiler made
/// (a keep record or a precompiled row) carries it in [`ShcBlocks`], and
/// `struct shc_shader` and its fields are unchanged. Every list is empty
/// for a shader whose names all fit, so such a shader costs nothing; a row
/// not listed has its whole name in its field. The GL core and the link
/// read every name through `shaderc::{varying,attrib,declared,uniform_row,
/// viv_in,viv_out}_name`, which take the whole name from here and the field
/// only where the field holds it whole -- nothing pairs, matches or reports
/// on a cut field (issue #29187).
#[derive(Clone, Copy, Debug)]
pub struct ShcNames {
    /// `ShcShader::varyings` rows.
    pub varyings: &'static [ShcLongName],
    /// `ShcShader::attribs` rows.
    pub attribs: &'static [ShcLongName],
    /// `ShcShader::declared` rows (a vertex shader whose layout waits for
    /// the link).
    pub declared: &'static [ShcLongName],
    /// Uniform table rows (`ShcShader::uniform_table`).
    pub uniforms: &'static [ShcLongName],
    /// GC7000: `ShcViv::in_` rows.
    pub viv_in: &'static [ShcLongName],
    /// GC7000: `ShcViv::out` rows.
    pub viv_out: &'static [ShcLongName],
}

impl ShcNames {
    pub const EMPTY: ShcNames =
        ShcNames { varyings: &[], attribs: &[], declared: &[], uniforms: &[], viv_in: &[], viv_out: &[] };

    /// Row `row` of `list`, when it is there.
    pub fn find(list: &'static [ShcLongName], row: usize) -> Option<&'static ShcLongName> {
        list.iter().find(|n| usize::from(n.row) == row)
    }
}

/// A shader's reflection that `struct shc_shader` does not carry: its
/// uniform blocks, which uniform rows are arrays and which are unused, its
/// fragment outputs and the names its fixed fields cannot hold. Empty for
/// every shader but one our compiler made that has some.
#[derive(Clone, Copy, Debug)]
pub struct ShcBlocks {
    pub blocks: &'static [ShcBlock],
    pub members: &'static [ShcBlockMember],
    /// The uniform table rows (`ShcShader::uniform_table` indices) whose
    /// declaration is an array, whatever its length: `float f[1]` is an
    /// array that `array_len` (1) cannot tell from `float f`. Known only for
    /// an online-compiled shader; empty for a table shader, where
    /// the GL core falls back to `array_len > 1`.
    pub arrays: &'static [u16],
    /// The uniform table rows the stage declares but never uses: no
    /// expression names their variable after preprocessing (a use inside an
    /// `#if` that is not taken is none). ES 3.0 2.12.6 lets such a uniform
    /// be inactive, and the GL core leaves it out of the active uniforms
    /// when no stage of the program uses it. The rows themselves stay in
    /// the table, with their offsets. Known only for a shader our compiler
    /// made (a record or a precompiled row); empty for an offline table
    /// shader, whose every row is then active.
    pub unused: &'static [u16],
    /// A fragment shader's ES 3.00 outputs ([`ShcFragOutput`]), in
    /// declaration order. Empty for a vertex shader, for an ES 1.00 one and
    /// for an offline table shader, whose outputs are not known.
    pub outputs: &'static [ShcFragOutput],
    /// The rows whose names the fixed fields cannot hold ([`ShcNames`]).
    pub names: ShcNames,
}

impl ShcBlocks {
    pub const EMPTY: ShcBlocks =
        ShcBlocks { blocks: &[], members: &[], arrays: &[], unused: &[], outputs: &[], names: ShcNames::EMPTY };

    /// Row `k` of the uniform table is declared as an array.
    pub fn is_array_row(&self, k: usize) -> bool {
        self.arrays.iter().any(|&r| usize::from(r) == k)
    }

    /// Row `k` of the uniform table is declared and never used
    /// ([`Self::unused`]).
    pub fn is_unused_row(&self, k: usize) -> bool {
        self.unused.iter().any(|&r| usize::from(r) == k)
    }

    /// The members of block `b`.
    pub fn members_of(&self, b: &ShcBlock) -> &'static [ShcBlockMember] {
        let (s, n) = (usize::from(b.first_member), usize::from(b.num_members));
        self.members.get(s..s + n).unwrap_or(&[])
    }
}

/// `struct shc_uniform`: one uniform addressable by name.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ShcUniform {
    pub name: [c_char; SHC_UNIFORM_NAME_MAX],
    /// Offset in the stage's uniform block, or `SHC_UNIFORM_NO_BLOCK`.
    pub dword_off: u16,
    pub dwords: u16,
    pub gl_type: u16,
    /// The elements of an array, 1 for anything else. An element is a dword
    /// at least, so `dwords` bounds it.
    pub array_len: u16,
    /// Samplers: descriptor binding (texture unit).
    pub binding: u8,
    /// Elements per outer index of a flattened array-of-structs member (0 = 1).
    pub inner: u8,
}

impl ShcUniform {
    pub const ZERO: ShcUniform = ShcUniform {
        name: [0; SHC_UNIFORM_NAME_MAX],
        dword_off: 0,
        dwords: 0,
        gl_type: 0,
        array_len: 0,
        binding: 0,
        inner: 0,
    };
}

/* ---- the Vivante GC7000 (i.MX8MP) shader ABI -------------------------------
 *
 * On a `gpu-vivante` build the same [`ShcShader`] carries the reflection
 * (attributes, varyings, uniforms), `usc`/`usc_dw` carry the GC7000
 * instruction words instead of PowerVR USC (the GL core uploads the binary
 * the same way for both GPUs, so the field keeps its name; the backend calls
 * it the shader code), and `viv` carries everything else the backend has to
 * program: the register numbers the shader reads and writes, and the constant
 * register file. src/vivante/VIVANTE_NOTES.md documents it in full.
 */

/* enum shc_viv_const: where one dword of the constant register file comes
 * from. The codes are Mesa's enum etna_uniform_contents, which the offline
 * tool reports. */
pub type ShcVivConst = u8;
pub const SHC_VIV_CONST_UNUSED: ShcVivConst = 0;
/// `data` is the value itself.
pub const SHC_VIV_CONST_LITERAL: ShcVivConst = 1;
/// `data` is a dword index into the uniform block.
pub const SHC_VIV_CONST_UNIFORM: ShcVivConst = 2;
/// `data` is a sampler binding: 1.0 / width.
pub const SHC_VIV_CONST_TEXRECT_SCALE_X: ShcVivConst = 3;
/// `data` is a sampler binding: 1.0 / height.
pub const SHC_VIV_CONST_TEXRECT_SCALE_Y: ShcVivConst = 4;
/// `data` is a sampler binding (textureSize).
pub const SHC_VIV_CONST_TEXTURE_WIDTH: ShcVivConst = 5;
pub const SHC_VIV_CONST_TEXTURE_HEIGHT: ShcVivConst = 6;
pub const SHC_VIV_CONST_TEXTURE_DEPTH: ShcVivConst = 7;
/// `data` is a sampler binding.
pub const SHC_VIV_CONST_SAMPLER_LOD_MIN: ShcVivConst = 8;
pub const SHC_VIV_CONST_SAMPLER_LOD_MAX: ShcVivConst = 9;
pub const SHC_VIV_CONST_SAMPLER_LOD_BIAS: ShcVivConst = 10;
/// Uniform blocks: not produced by this path.
pub const SHC_VIV_CONST_UBO_ADDR: ShcVivConst = 11;
/// Not Mesa's (which lowers it with a state variable): `gl_FragCoord.y`'s
/// scale, -1 on a target the backend draws mirrored (`flip_y`) and 1
/// otherwise; `data` unused. The program computes y' = y * scale + offset.
pub const SHC_VIV_CONST_FRAGCOORD_Y_SCALE: ShcVivConst = 12;
/// ... and the offset: the target's height when mirrored, 0 otherwise.
pub const SHC_VIV_CONST_FRAGCOORD_Y_OFFSET: ShcVivConst = 13;
/// Ours: `gl_PointCoord.t`'s scale, 1 on a target the backend draws mirrored
/// and -1 otherwise. The point sprite's t runs from the top of the target as
/// the rasteriser sees it, which is GL's top only when the target is
/// mirrored. The program computes t' = t * scale + offset.
pub const SHC_VIV_CONST_PNTC_Y_SCALE: ShcVivConst = 14;
/// ... and the offset: 0 when mirrored, 1 otherwise.
pub const SHC_VIV_CONST_PNTC_Y_OFFSET: ShcVivConst = 15;

/// An `int8_t` -1 from the compiler, as a register.
pub const SHC_VIV_NO_REG: u8 = 0xff;
/// The name of the GC7000 fragment input row `gl_PointCoord` arrives in:
/// the rasteriser makes it, so no vertex output pairs with it (`link.rs`
/// leaves it unpaired, the driver programs its two components as the point
/// coordinate). A `gl_` name is never a user varying.
pub const SHC_VIV_POINT_COORD: &str = "gl_PointCoord";
pub const SHC_VIV_MAX_IO: usize = 16;

/// `ShcVivIo::slot` of a padding entry in a fragment shader's input list:
/// lanes of a packed varying row that the fragment shader does not read
/// (docs/notes/gc-varying-packing.md). Its name is empty and no vertex
/// output pairs with it; it only moves the lanes of the entries after it in
/// the same row. Never a varying slot (those count from 32).
pub const SHC_VIV_PAD_SLOT: u8 = 0xfe;

/// One varying row of a GC7000 io list (docs/notes/gc-varying-packing.md):
/// the entries `first..end` share register `reg`, and each takes the lanes
/// after the entries before it in the row, from lane 0. A row of one entry
/// is the layout every varying had before rows were packed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ShcVivRow {
    pub first: usize,
    pub end: usize,
    pub reg: u8,
    /// The lanes the row's entries take, 1..4.
    pub components: u8,
}

/// The rows of an io list: the runs of entries with one register
/// ([`ShcVivRow`]).
pub fn viv_rows(list: &[ShcVivIo]) -> impl Iterator<Item = ShcVivRow> + '_ {
    let mut i = 0;
    core::iter::from_fn(move || {
        let first = i;
        let reg = list.get(first)?.reg;
        let mut components = 0u8;
        while i < list.len() && list[i].reg == reg {
            components = components.saturating_add(list[i].components);
            i += 1;
        }
        Some(ShcVivRow { first, end: i, reg, components })
    })
}

/// The first lane of entry `i` of an io list in its row ([`ShcVivRow`]).
pub fn viv_lane(list: &[ShcVivIo], i: usize) -> u8 {
    let reg = list[i].reg;
    list[..i].iter().rev().take_while(|e| e.reg == reg).map(|e| e.components).sum()
}

/// The GC7000's vertex attribute locations: its front end's vertex elements
/// (`vivante::state::GC_MAX_VERTEX_ELEMENTS`), each writing one whole vec4
/// input register; a matrix takes one a column. A vertex shader declaring
/// more waits for the link's layout (`layout_at_link`).
pub const SHC_VIV_MAX_ATTRIB_LOCATIONS: u32 = 16;

/// One shader input or output register (`struct shc_viv_io`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ShcVivIo {
    /// GC7000 register number.
    pub reg: u8,
    /// The compiler's `gl_varying_slot` / `gl_vert_attrib`.
    pub slot: u8,
    /// 1..4.
    pub components: u8,
    /// Fragment inputs: 0 smooth, 1 noperspective, 2 flat.
    pub interp: u8,
    /// GLSL name: how `link()` pairs VS outputs with FS inputs.
    pub name: [c_char; 32],
}

impl ShcVivIo {
    pub const ZERO: ShcVivIo = ShcVivIo { reg: 0, slot: 0, components: 0, interp: 0, name: [0; 32] };

    /// A padding entry of a packed fragment input row ([`SHC_VIV_PAD_SLOT`]).
    pub fn is_pad(&self) -> bool {
        self.slot == SHC_VIV_PAD_SLOT && self.name[0] == 0
    }

    /// The register's GLSL name, up to its NUL.
    pub fn name(&self) -> &[c_char] {
        match self.name.iter().position(|&b| b == 0) {
            Some(n) => &self.name[..n],
            None => &self.name,
        }
    }
}

/// The GC7000-specific half of a compiled shader (`struct shc_viv`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ShcViv {
    /// Inputs: VS attributes, FS varyings (the compiler places FS varyings in
    /// registers 1..N, so N is also the varying count).
    pub in_: [ShcVivIo; SHC_VIV_MAX_IO],
    pub num_in: u8,
    /// Outputs: VS varyings and position, FS colour.
    pub out: [ShcVivIo; SHC_VIV_MAX_IO],
    pub num_out: u8,
    /// Fragment, filled by `link()`: the VS output register that feeds
    /// `in_[i]`, or [`SHC_VIV_NO_REG`] when the vertex shader writes no such
    /// output.
    pub vs_reg_of_in: [u8; SHC_VIV_MAX_IO],

    /* special registers ([`SHC_VIV_NO_REG`] when the shader has none) */
    pub vs_pos_out_reg: u8,
    pub vs_pointsize_out_reg: u8,
    pub vs_id_in_reg: u8,
    pub ps_color_out_reg: u8,
    pub ps_depth_out_reg: u8,

    /// The VS_LOAD_BALANCING word the compiler chose.
    pub vs_load_balancing: u32,
    /// The `{VS,PS}_INPUT_COUNT` field UNK8.
    pub input_count_unk8: u16,

    /* the constant register file: one entry per dword, in register order */
    /// [`ShcVivConst`] per dword.
    pub const_contents: *const u8,
    pub const_data: *const u32,
    pub const_count: u16,
}

impl ShcViv {
    pub const ZERO: ShcViv = ShcViv {
        in_: [ShcVivIo::ZERO; SHC_VIV_MAX_IO],
        num_in: 0,
        out: [ShcVivIo::ZERO; SHC_VIV_MAX_IO],
        num_out: 0,
        vs_reg_of_in: [SHC_VIV_NO_REG; SHC_VIV_MAX_IO],
        vs_pos_out_reg: SHC_VIV_NO_REG,
        vs_pointsize_out_reg: SHC_VIV_NO_REG,
        vs_id_in_reg: SHC_VIV_NO_REG,
        ps_color_out_reg: SHC_VIV_NO_REG,
        ps_depth_out_reg: SHC_VIV_NO_REG,
        vs_load_balancing: 0,
        input_count_unk8: 0,
        const_contents: core::ptr::null(),
        const_data: core::ptr::null(),
        const_count: 0,
    };

    /// The input list's entries (`in_[..num_in]`).
    pub fn inputs(&self) -> &[ShcVivIo] {
        &self.in_[..usize::from(self.num_in).min(SHC_VIV_MAX_IO)]
    }

    /// The output list's entries (`out[..num_out]`).
    pub fn outputs(&self) -> &[ShcVivIo] {
        &self.out[..usize::from(self.num_out).min(SHC_VIV_MAX_IO)]
    }

    /// Where each dword of the constant register file comes from.
    pub fn const_contents(&self) -> &[ShcVivConst] {
        if self.const_contents.is_null() {
            return &[];
        }
        // SAFETY: the table's arrays hold `const_count` entries each.
        unsafe { core::slice::from_raw_parts(self.const_contents, self.const_count as usize) }
    }

    /// The datum of each dword of the constant register file (a literal, a
    /// uniform index or a sampler binding, per `const_contents`).
    pub fn const_data(&self) -> &[u32] {
        if self.const_data.is_null() {
            return &[];
        }
        // SAFETY: as above.
        unsafe { core::slice::from_raw_parts(self.const_data, self.const_count as usize) }
    }
}

/* ---- the Broadcom V3D 4.2 (Raspberry Pi 4) shader ABI --------------------
 *
 * The V3D compiles a PROGRAM, not a stage: the vertex shader writes its
 * varyings in the order the fragment shader reads them, and the binner runs a
 * third program, the coordinate shader. So on a `gpu-v3d` build a compiled
 * stage carries only its reflection (attributes, varyings, uniforms) and no
 * code, and `link()` replaces the program's fragment shader with the linked
 * program: `usc`/`usc_dw` then hold the three QPU programs back to back (the
 * GL core uploads them as it uploads any fragment shader) and `v3d` says where
 * each one starts and what the driver's shader state record needs for it.
 * docs/online-shaderc/v3d-backend.md, "M6", is the design.
 */

/// An attribute location the linked program does not read.
pub const SHC_V3D_NO_RECORD: u8 = 0xff;

/// The V3D's vertex attribute locations: one attribute record each
/// (`ShcV3d::record_of_location`); a matrix takes one a column. A vertex
/// shader declaring more waits for the link's layout (`layout_at_link`).
pub const SHC_V3D_MAX_ATTRIB_LOCATIONS: u32 = 16;
const _: () = assert!(SHC_V3D_MAX_ATTRIB_LOCATIONS as usize == ShcV3d::ZERO.record_of_location.len());

/// One word of a QPU program's uniform stream (`struct shc_v3d_uniform`):
/// Mesa's `enum quniform_contents` and its datum. For
/// `QUNIFORM_UNIFORM` (1) the datum is a dword index into the stage's GL
/// uniform block.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ShcV3dUniform {
    pub contents: u32,
    pub data: u32,
}

/// The fragment shader of a linked program (`struct shc_v3d_fs`): the
/// fields of the driver's `struct v3d_fs_prog` that are not addresses.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ShcV3dFs {
    /// Byte offset of the program in `usc`, a multiple of 8.
    pub code_off: u32,
    pub code_bytes: u32,
    pub uniforms: *const ShcV3dUniform,
    pub num_uniforms: u32,
    pub num_inputs: u32,
    pub flat_shade_flags: u32,
    pub noperspective_flags: u32,
    pub centroid_flags: u32,
    /// Bit i: input 32 + i (an FS has up to 64 inputs, V3D_MAX_FS_INPUTS).
    pub flat_shade_flags_hi: u32,
    pub noperspective_flags_hi: u32,
    pub centroid_flags_hi: u32,
    pub threads: u8,
    pub single_seg: u8,
    pub writes_z: u8,
    pub disable_ez: u8,
    pub uses_center_w: u8,
    pub lock_scoreboard_on_first_thrsw: u8,
    pub uses_implicit_point_line_varyings: u8,
    pub uses_pid: u8,
    /// Bit n: the program writes colour to render target n (0..3); 0 for
    /// a program that writes no colour (a depth pre-pass).
    pub rt_mask: u8,
}

/// The vertex or coordinate shader of a linked program
/// (`struct shc_v3d_vs`): the fields of the driver's `struct v3d_vs_prog`
/// that are not addresses.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ShcV3dVs {
    pub code_off: u32,
    pub code_bytes: u32,
    pub uniforms: *const ShcV3dUniform,
    pub num_uniforms: u32,
    pub vpm_input_size: u32,
    pub vpm_output_size: u32,
    pub vcm_cache_size: u32,
    pub threads: u8,
    pub single_seg: u8,
    pub separate_segments: u8,
    pub uses_vid: u8,
    pub uses_iid: u8,
    pub uses_biid: u8,
    pub writes_psiz: u8,
    /// Per attribute record: the components this program reads.
    pub vattr_sizes: [u8; 16],
}

/// The V3D half of a compiled shader (`struct shc_v3d`). All zero on a
/// compiled stage; filled on the fragment shader a link produced.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ShcV3d {
    /// 1 on a linked program, 0 on a compiled stage.
    pub linked: u8,
    /// The primitive class the program was compiled for (`SHC_V3D_PRIM_*`).
    pub prim: u8,
    /// Attribute records the program fetches (0..16).
    pub num_records: u8,
    /// Per GL attribute location: the attribute record it is fetched
    /// through, or [`SHC_V3D_NO_RECORD`].
    pub record_of_location: [u8; 16],
    pub fs: ShcV3dFs,
    pub vs: ShcV3dVs,
    pub cs: ShcV3dVs,
}

/// `ShcV3d::prim`: triangles (the program links for these; lines use it too).
pub const SHC_V3D_PRIM_TRIANGLES: u8 = 0;

impl ShcV3dFs {
    pub const ZERO: ShcV3dFs = ShcV3dFs {
        code_off: 0,
        code_bytes: 0,
        uniforms: core::ptr::null(),
        num_uniforms: 0,
        num_inputs: 0,
        flat_shade_flags: 0,
        noperspective_flags: 0,
        centroid_flags: 0,
        flat_shade_flags_hi: 0,
        noperspective_flags_hi: 0,
        centroid_flags_hi: 0,
        threads: 0,
        single_seg: 0,
        writes_z: 0,
        disable_ez: 0,
        uses_center_w: 0,
        lock_scoreboard_on_first_thrsw: 0,
        uses_implicit_point_line_varyings: 0,
        uses_pid: 0,
        rt_mask: 0,
    };

    /// The uniform stream.
    pub fn uniform_stream(&self) -> &[ShcV3dUniform] {
        if self.uniforms.is_null() {
            return &[];
        }
        // SAFETY: the linked program's arrays hold `num_uniforms` entries.
        unsafe { core::slice::from_raw_parts(self.uniforms, self.num_uniforms as usize) }
    }
}

impl ShcV3dVs {
    pub const ZERO: ShcV3dVs = ShcV3dVs {
        code_off: 0,
        code_bytes: 0,
        uniforms: core::ptr::null(),
        num_uniforms: 0,
        vpm_input_size: 0,
        vpm_output_size: 0,
        vcm_cache_size: 0,
        threads: 0,
        single_seg: 0,
        separate_segments: 0,
        uses_vid: 0,
        uses_iid: 0,
        uses_biid: 0,
        writes_psiz: 0,
        vattr_sizes: [0; 16],
    };

    /// The uniform stream.
    pub fn uniform_stream(&self) -> &[ShcV3dUniform] {
        if self.uniforms.is_null() {
            return &[];
        }
        // SAFETY: as for ShcV3dFs::uniform_stream.
        unsafe { core::slice::from_raw_parts(self.uniforms, self.num_uniforms as usize) }
    }
}

impl ShcV3d {
    pub const ZERO: ShcV3d = ShcV3d {
        linked: 0,
        prim: SHC_V3D_PRIM_TRIANGLES,
        num_records: 0,
        record_of_location: [SHC_V3D_NO_RECORD; 16],
        fs: ShcV3dFs::ZERO,
        vs: ShcV3dVs::ZERO,
        cs: ShcV3dVs::ZERO,
    };
}

/// `struct shc_shader`: the compiled-shader ABI the backend wires up.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ShcShader {
    pub usc: *const u32,
    pub usc_dw: u32,
    pub temps: u16,
    /// Fragment: the inputs; vertex: the outputs (name -> vtxout_off).
    pub varyings: [ShcVarying; 16],
    pub num_varyings: u8,
    pub uses_w: u8,
    pub uses_discard: u8,
    /// Fragment, GC7000 only: the shader reads `gl_FrontFacing`, whose value
    /// the hardware hands over as a raw 0.0/1.0 with no sense of its own.
    /// There the sense is compiled in, so such a shader has a second binary
    /// under the same sha256 with blend key [`SHC_VIV_KEY_FRONT_FLIPPED`], and
    /// the GL core asks for it when the effective winding is reversed. The
    /// PowerVR needs none of this: `fs_front_face_off1` below names a shared
    /// register the driver writes the sense into at draw time.
    pub reads_front_facing: u8,
    pub meta_off: u16,
    /// `gl_FrontFacing`: the shared register the driver writes the front-face
    /// op into (0 keep the ISP's facing, 1 swap it, 2 always front), plus one
    /// (0 = the shader does not read `gl_FrontFacing`).
    pub fs_front_face_off1: u16,
    pub num_outputs: u8,
    /// Fragment: the outputs that did not fit the pixel's four output
    /// registers (three RGBA16F attachments want six) are stored to tile
    /// buffers instead, in output order after the ones that fit. The driver
    /// writes each buffer's address into two shared registers starting at
    /// `tile_buffer_sh`, and the end-of-tile program loads the data back
    /// before emitting that attachment. 0 = every output is a register.
    pub num_tile_buffers: u8,
    pub tile_buffer_sh: u16,
    pub attribs: [ShcAttrib; 16],
    pub num_attribs: u8,
    pub vs_output_size: u8,
    pub vs_psize_off: u8,
    /// OpenGL ES 3.0 gl_VertexID / gl_InstanceID: the vtxin register the
    /// compiler reads them from, plus one (0 = the shader reads none).
    pub vs_vertex_id_reg1: u8,
    pub vs_instance_id_reg1: u8,
    pub uniform_dwords: u16,
    /// The prefix of that block the compiled shader actually reads (a
    /// contiguous `[0, N)` DMA). The application writes the whole block, but
    /// only this much has to reach the shared registers. 0 = the whole block.
    ///
    /// GC7000, a shader that declares a uniform block: the dwords from 0 of
    /// the block its code reads, every default uniform; its block members
    /// are read from the bound ranges (`shaderc::block_reads_in_place`), and
    /// 0 means none.
    pub uniform_sh_dwords: u16,
    pub uniforms: *const ShcUniform,
    /// Rows in `uniforms`. Sixteen bits: GL ES limits uniforms by storage,
    /// not by name, and an array of structs is one active uniform per
    /// element member (Qt Quick 3D's PrincipledMaterial: 453, #7106).
    pub num_uniforms: u16,
    pub blend_key: u32,
    pub uses_fbfetch: u8,
    pub blend_consts_off: u8,
    /// Fragment, PowerVR: the shader reads `gl_PointCoord`, which pco
    /// iterates in the eight coefficients after W's four (from 0 without W),
    /// before every varying; the driver feeds them with a point-sprite
    /// iterator. See `include/gles_shaderc.h`.
    pub uses_pntc: u8,
    /// 1: the fragment shader reads `gl_FragCoord.z`, iterated from a Z
    /// coefficient set at cf0..3 before W and every other input, which the
    /// driver's coefficient program must set up first. See
    /// `include/gles_shaderc.h`.
    pub uses_z: u8,
    /// Fragment, PowerVR, online compiler: one-based shared register of the
    /// (scale, offset) pair the program applies to `gl_FragCoord.y`, which
    /// the driver writes per draw from `GlesDraw::flip_y`; 0 = none. See
    /// `include/gles_shaderc.h`.
    pub fragcoord_ytf_off1: u16,
    /// PowerVR, online compiler: bit 0, the program samples a samplerCube
    /// as the TPU's own cube, so the draw binds the twiddled copy
    /// (`gl::native_cube`); bit 1, it samples a sampler2DArray by layer
    /// address, so the draw binds the twiddled layer-major copy
    /// (`gl::native_array`); bit 2, it samples a sampler3D as the TPU's own
    /// 3D texture, so the draw binds the twiddled copy of `gl::native_vol`.
    /// See `include/gles_shaderc.h`.
    pub native_cube: u8,
    /// Vertex: the back end could not lay the inputs out without the
    /// program's bindings (more attributes, or more input registers, than
    /// it can place unaided) and compiled the shader for its reflection
    /// only. The shader reports COMPILE_STATUS true; glLinkProgram compiles
    /// it again with the layout (`ShcBackend::compile_vs_linked`), and a
    /// failure there is a link error.
    ///
    /// Fragment, PowerVR, online compiler: the shader reads more varying
    /// vectors than the PowerVR iterates (16) and compiled to a record with
    /// no code and no rows. The shader reports COMPILE_STATUS true; the
    /// back end's `link` refuses every program that holds it, the link
    /// error past the varying limit (GL_MAX_VARYING_VECTORS).
    pub layout_at_link: u8,
    /// With `layout_at_link`: every attribute the source declares (location
    /// [`SHC_ATTRIB_NO_LOCATION`]); `attribs` holds at most 16. Null
    /// otherwise.
    pub declared: *const ShcAttribBinding,
    pub num_declared: u8,
    /// Fragment, PowerVR, online compiler: 1 when the program writes
    /// `gl_FragDepth` and ends with the depth-feedback write `depthf` of that
    /// value clamped to [0, 1] (ES 3.00 7.2), so the draw runs the
    /// DEPTH_FEEDBACK pass and the ISP takes the pixel's depth from the
    /// program (`src/pvr/backend.rs`). 0 for every other program (the
    /// tables' included). See `include/gles_shaderc.h`.
    pub writes_depth: u8,
    /// The GC7000 register wiring and constant file ([`ShcViv`]);
    /// `varyings`/`vs_output_size` and the blend fields stay unused there.
    #[cfg(feature = "gpu-vivante")]
    pub viv: ShcViv,
    /// The V3D program a link produced ([`ShcV3d`]).
    #[cfg(feature = "gpu-v3d")]
    pub v3d: ShcV3d,
    pub priv_: *const c_void,
}

impl ShcShader {
    pub const ZERO: ShcShader = ShcShader {
        usc: core::ptr::null(),
        usc_dw: 0,
        temps: 0,
        varyings: [ShcVarying::ZERO; 16],
        num_varyings: 0,
        uses_w: 0,
        uses_discard: 0,
        reads_front_facing: 0,
        meta_off: 0,
        fs_front_face_off1: 0,
        num_outputs: 0,
        num_tile_buffers: 0,
        tile_buffer_sh: 0,
        attribs: [ShcAttrib::ZERO; 16],
        num_attribs: 0,
        vs_output_size: 0,
        vs_psize_off: 0,
        vs_vertex_id_reg1: 0,
        vs_instance_id_reg1: 0,
        uniform_dwords: 0,
        uniform_sh_dwords: 0,
        uniforms: core::ptr::null(),
        num_uniforms: 0,
        blend_key: 0,
        uses_fbfetch: 0,
        blend_consts_off: 0,
        uses_pntc: 0,
        uses_z: 0,
        fragcoord_ytf_off1: 0,
        native_cube: 0,
        layout_at_link: 0,
        declared: core::ptr::null(),
        num_declared: 0,
        writes_depth: 0,
        #[cfg(feature = "gpu-vivante")]
        viv: ShcViv::ZERO,
        #[cfg(feature = "gpu-v3d")]
        v3d: ShcV3d::ZERO,
        priv_: core::ptr::null(),
    };

    /// The USC instruction dwords.
    pub fn usc_words(&self) -> &[u32] {
        if self.usc.is_null() {
            &[]
        } else {
            // SAFETY: usc/usc_dw describe a static table (or backend blob).
            unsafe { core::slice::from_raw_parts(self.usc, self.usc_dw as usize) }
        }
    }

    /// The name-reflection table (block members + samplers).
    pub fn uniform_table(&self) -> &[ShcUniform] {
        if self.uniforms.is_null() {
            &[]
        } else {
            // SAFETY: uniforms/num_uniforms describe a static table.
            unsafe { core::slice::from_raw_parts(self.uniforms, self.num_uniforms as usize) }
        }
    }

    /// The texture bindings the stage samples, each with its sampler's GLSL
    /// type: one per sampler and one per ELEMENT of an array of samplers
    /// (element k of a row reads binding `binding + k`, the online compiler's
    /// `reflect::sampler_row`). The rows are the active samplers: the online
    /// compiler keeps only the statically used ones (`reflect::uniform_rows`).
    /// The draw wires one descriptor per item and the link counts them against
    /// the GL limits, so the two agree by construction.
    pub fn sampler_bindings(&self) -> impl Iterator<Item = (u8, u16)> + '_ {
        self.uniform_table()
            .iter()
            .filter(|su| su.dword_off == SHC_UNIFORM_NO_BLOCK)
            /* a binding is a byte, so an element past it saturates as the sum does */
            .flat_map(|su| {
                (0..su.array_len.max(1))
                    .map(move |k| (su.binding.saturating_add(u8::try_from(k).unwrap_or(u8::MAX)), su.gl_type))
            })
    }
}

/// `struct shc_backend`.
///
/// A failure of `compile`, `link` or `compile_vs_linked` is < 0 with a log,
/// and the errno says whose it is: `-EINVAL` the input is wrong (a GL compile
/// or link error), any other errno the input is valid and this back end
/// cannot build it (a refusal: `-ENOTSUP`, `-ENOMEM`, `-ENOSPC`, `-ENOENT`).
/// The GL front end prints a refusal in its one console form
/// (src/gl/refusal.rs).
#[repr(C)]
pub struct ShcBackend {
    /// Compile one stage; 0 and `*out` filled, or < 0 and a log.
    pub compile: Option<
        unsafe extern "C" fn(
            stage: u32,
            glsl: *const c_char,
            out: *mut ShcShader,
            log: *mut c_char,
            log_sz: usize,
        ) -> i32,
    >,
    /// Match the FS inputs to the VS outputs; patches the FS copy's vtxout_off.
    pub link:
        Option<unsafe extern "C" fn(vs: *const ShcShader, fs: *mut ShcShader, log: *mut c_char, log_sz: usize) -> i32>,
    /// The variant of a compiled FS for one blend key; 0 and `*out` filled,
    /// [`VARIANT_NO_ROOM`] when the compiler had no room for it now (it may
    /// succeed once something is freed), any other value < 0 when the
    /// variant cannot be had (-ENOENT: the offline table has none). On
    /// failure the log, if not null, says why.
    pub blend_variant: Option<
        unsafe extern "C" fn(
            fs: *const ShcShader,
            blend_key: u32,
            out: *mut ShcShader,
            log: *mut c_char,
            log_sz: usize,
        ) -> i32,
    >,
    /// Compile a vertex shader again for the program glLinkProgram links,
    /// from the program's facts: with a `map`, its attribute layout
    /// ([`ShcAttribMap`]; called when the compile set `layout_at_link` or
    /// the bindings alias; `fs` is not read then), 0 and `*out` filled (its
    /// `attribs` rows at the map's locations); with no map, for the
    /// program's fragment shader `fs` (called on every link), 0 and `*out`
    /// filled when the back end builds the vertex shader for it (the Mali's
    /// varying compaction: the components the fragment shader reads), or 1
    /// and `*out` untouched when the shader's own vertex code is the
    /// program's. < 0 and a log on failure. `None`: the back end has no such
    /// path (the offline table cannot recompile), and such a program links
    /// as before or, with `layout_at_link`, fails to link.
    pub compile_vs_linked: Option<
        unsafe extern "C" fn(
            glsl: *const c_char,
            map: *const ShcAttribMap,
            fs: *const ShcShader,
            out: *mut ShcShader,
            log: *mut c_char,
            log_sz: usize,
        ) -> i32,
    >,
    /// Which texture bindings' filter state the shader's code depends on, as
    /// a [`LodKey`] (`uint64_t`, [`LodKey::bits`]); 0 for a shader that
    /// depends on none or is not this back end's. Asked once per program,
    /// the first time it is drawn after its link. `None`: no variants (the
    /// offline table).
    pub lod_sensitivity: Option<unsafe extern "C" fn(sh: *const ShcShader) -> u64>,
    /// The shader compiled again for a [`LodKey`] within its sensitivity,
    /// in two words: `key` ([`LodKey::bits`]) and `compare_func`
    /// ([`LodKey::compare_func`], four bits a binding, which the first word
    /// has no room for), everything else as the input was compiled (the
    /// attribute map, the constant W); 0 and `*out` filled, which the caller
    /// releases like a blend variant, or < 0. A fragment result is linked by
    /// the caller (`link`) as a blend variant is; its blend variants inherit
    /// the key. Both words 0 copies the input. Failures as for
    /// `blend_variant`.
    pub sampler_variant: Option<
        unsafe extern "C" fn(
            sh: *const ShcShader,
            key: u64,
            compare_func: u64,
            out: *mut ShcShader,
            log: *mut c_char,
            log_sz: usize,
        ) -> i32,
    >,
    /// The vertex shader compiled again for a vertex-input key, in two
    /// words (`vtx_lo`, `vtx_hi`: `shaderc::VtxKey::words`, one byte a
    /// location 0..15), with its stage's sampler-state key (`key`,
    /// `compare_func`, as `sampler_variant` takes them): each keyed
    /// location reads the raw words of its array's source format, as the
    /// vertex fetch moved them, and decodes them (issue #29188). 0 and
    /// `*out` filled, which the caller releases like a blend variant, or
    /// < 0 with the meaning `blend_variant` gives it. A key of no location
    /// is `sampler_variant`. `None`: no such variants (the offline and the
    /// precompiled tables), and the GL core converts such arrays itself.
    pub vertex_variant: Option<
        unsafe extern "C" fn(
            sh: *const ShcShader,
            key: u64,
            compare_func: u64,
            vtx_lo: u64,
            vtx_hi: u64,
            out: *mut ShcShader,
            log: *mut c_char,
            log_sz: usize,
        ) -> i32,
    >,
}

/// What `blend_variant` and `sampler_variant` return when the compiler had no
/// room for the variant now: the caller may ask again once something has been
/// freed. Every other failure is final for that key.
pub const VARIANT_NO_ROOM: i32 = -crate::util::ENOMEM;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gl_consts::*;

    /// A member at byte `offset` of its block, of `n` elements (0: not an
    /// array), with std140's strides: 16 bytes per matrix column (or row),
    /// `array_stride` per element.
    fn m(gl_type: u32, offset: u32, n: u16, array_stride: u32, row_major: bool) -> ShcBlockMember {
        ShcBlockMember {
            name: "",
            row: 0,
            offset,
            array_stride,
            matrix_stride: 16,
            row_major,
            gl_type: gl_type as u16,
            array_size: n,
        }
    }

    /// Every flat dword of a member's row: its byte, or None for padding.
    fn bytes(m: &ShcBlockMember, row_dwords: u16) -> Vec<Option<u32>> {
        (0..u32::from(row_dwords)).map(|rel| m.byte_of(row_dwords, rel)).collect()
    }

    #[test]
    fn vectors_and_scalar_arrays() {
        /* vec4 v[3] at 32: 4 dwords an element, 16 bytes apart */
        let v = m(GL_FLOAT_VEC4, 32, 3, 16, false);
        assert_eq!(v.byte_of(12, 0), Some(32));
        assert_eq!(v.byte_of(12, 7), Some(32 + 16 + 12));
        assert_eq!(v.byte_of(12, 11), Some(32 + 32 + 12));
        assert_eq!(v.byte_of(12, 12), None, "past the row");
        /* a vec3: 3 of its 4 dwords */
        let v3 = m(GL_FLOAT_VEC3, 4 * 4, 0, 0, false);
        assert_eq!(bytes(&v3, 4), [Some(16), Some(20), Some(24), None]);
        /* float f[3]: one dword an element in the row, 16 bytes apart */
        let f = m(GL_FLOAT, 16, 3, 16, false);
        assert_eq!(bytes(&f, 3), [Some(16), Some(32), Some(48)]);
    }

    #[test]
    fn square_matrices_of_both_majors() {
        /* mat4 at 64: column c row r is flat dword 4c + r */
        let cm = m(GL_FLOAT_MAT4, 64, 0, 0, false);
        let rm = m(GL_FLOAT_MAT4, 64, 0, 0, true);
        for c in 0..4u32 {
            for r in 0..4u32 {
                assert_eq!(cm.byte_of(16, 4 * c + r), Some(64 + 16 * c + 4 * r), "column_major [{c}][{r}]");
                assert_eq!(rm.byte_of(16, 4 * c + r), Some(64 + 16 * r + 4 * c), "row_major [{c}][{r}]");
            }
        }
        /* mat2: a column is 2 flat dwords */
        let m2 = m(GL_FLOAT_MAT2, 0, 0, 0, false);
        assert_eq!(bytes(&m2, 4), [Some(0), Some(4), Some(16), Some(20)]);
        let m2r = m(GL_FLOAT_MAT2, 0, 0, 0, true);
        assert_eq!(bytes(&m2r, 4), [Some(0), Some(16), Some(4), Some(20)]);
    }

    #[test]
    fn non_square_matrices_of_both_majors() {
        /* mat2x3 (2 columns of 3 rows): a column is 4 flat dwords, the 4th padding */
        let a = m(GL_FLOAT_MAT2x3, 0, 0, 0, false);
        assert_eq!(bytes(&a, 8), [Some(0), Some(4), Some(8), None, Some(16), Some(20), Some(24), None]);
        let ar = m(GL_FLOAT_MAT2x3, 0, 0, 0, true);
        assert_eq!(bytes(&ar, 8), [Some(0), Some(16), Some(32), None, Some(4), Some(20), Some(36), None]);
        /* mat3x2 (3 columns of 2 rows): a column is 2 flat dwords */
        let b = m(GL_FLOAT_MAT3x2, 0, 0, 0, false);
        assert_eq!(bytes(&b, 6), [Some(0), Some(4), Some(16), Some(20), Some(32), Some(36)]);
        let br = m(GL_FLOAT_MAT3x2, 0, 0, 0, true);
        assert_eq!(bytes(&br, 6), [Some(0), Some(16), Some(4), Some(20), Some(8), Some(24)]);
    }

    #[test]
    fn an_array_of_matrices() {
        /* mat3 ms[2] at 16: an element is 12 flat dwords and 48 bytes */
        let cm = m(GL_FLOAT_MAT3, 16, 2, 48, false);
        let rm = m(GL_FLOAT_MAT3, 16, 2, 48, true);
        /* element 1, column 2, row 1: flat dword 12 + 4 * 2 + 1 */
        assert_eq!(cm.byte_of(24, 21), Some(16 + 48 + 32 + 4));
        assert_eq!(rm.byte_of(24, 21), Some(16 + 48 + 16 + 8));
        assert_eq!(cm.byte_of(24, 15), None, "a column's 4th dword is padding");
        assert_eq!(cm.byte_of(24, 24), None, "past the row");
    }

    #[test]
    fn a_byte_past_u32_is_none() {
        let v = m(GL_FLOAT_VEC4, u32::MAX - 4, 2, 16, false);
        assert_eq!(v.byte_of(8, 0), Some(u32::MAX - 4));
        assert_eq!(v.byte_of(8, 4), None);
    }
}
