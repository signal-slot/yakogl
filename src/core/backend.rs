// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The boundary between the GL core and a GPU command backend (`backend.h`).
//!
//! `gl::draw` resolves the current GL context into one [`GlesDraw`] (the
//! whole state a draw needs: target, clears, depth/stencil, blend, textures,
//! vertex streams, shaders) and hands it to the backend; the backend records
//! draws into the current frame and submits the frame when the target
//! changes, on glFlush/glFinish or when its own limits are hit. The backend
//! owns the GPU memory layout (heaps) and the command encoding; the GL core
//! never sees a register. Everything here is GPU-agnostic; `pvr` implements
//! it for the PowerVR BXS. One backend is linked per build (`g_backend`).
//!
//! The types are `#[repr(C)]` and the table is a C ABI (the on-silicon test
//! suite drives the backend directly); C enums are `u32` aliases so that any
//! value a C caller passes is representable.

use crate::shaderc::ShcShader;
use core::ffi::{c_char, c_void};

/* enum gles_prim */
pub type GlesPrim = u32;
pub const GLES_PRIM_TRIANGLES: GlesPrim = 0;
pub const GLES_PRIM_TRI_STRIP: GlesPrim = 1;
pub const GLES_PRIM_TRI_FAN: GlesPrim = 2;
pub const GLES_PRIM_LINES: GlesPrim = 3;
pub const GLES_PRIM_LINE_STRIP: GlesPrim = 4;
pub const GLES_PRIM_LINE_LOOP: GlesPrim = 5;
pub const GLES_PRIM_POINTS: GlesPrim = 6;

/* enum gles_cmp (TA_CMPMODE order) */
pub type GlesCmp = u32;
pub const GLES_CMP_NEVER: GlesCmp = 0;
pub const GLES_CMP_LESS: GlesCmp = 1;
pub const GLES_CMP_EQUAL: GlesCmp = 2;
pub const GLES_CMP_LEQUAL: GlesCmp = 3;
pub const GLES_CMP_GREATER: GlesCmp = 4;
pub const GLES_CMP_NOTEQUAL: GlesCmp = 5;
pub const GLES_CMP_GEQUAL: GlesCmp = 6;
pub const GLES_CMP_ALWAYS: GlesCmp = 7;

/* enum gles_cull */
pub type GlesCull = u32;
pub const GLES_CULL_NONE: GlesCull = 0;
pub const GLES_CULL_CW: GlesCull = 1;
pub const GLES_CULL_CCW: GlesCull = 2;

/* enum gles_attrib_format: source formats of a vertex attribute array
 * (glVertexAttribPointer type). A backend advertises the ones its vertex
 * fetch reads natively in `YakoglBackend::native_attrib_formats`; the GL core
 * converts every other array to float32 into a staging buffer at draw time. */
pub type GlesAttribFormat = u8;
pub const GLES_ATTRIBF_FLOAT32: GlesAttribFormat = 0;
pub const GLES_ATTRIBF_BYTE: GlesAttribFormat = 1;
pub const GLES_ATTRIBF_UBYTE: GlesAttribFormat = 2;
pub const GLES_ATTRIBF_SHORT: GlesAttribFormat = 3;
pub const GLES_ATTRIBF_USHORT: GlesAttribFormat = 4;
pub const GLES_ATTRIBF_FIXED: GlesAttribFormat = 5;
/* glVertexAttribIPointer arrays of 8/16-bit integers (ES 3.0 2.9): the
 * shader input is an int/uint and reads the value, never a float. A backend
 * claims these only if its fetch widens them to 32-bit integers; otherwise
 * the GL core does (`convert_attrib`). 32-bit integer arrays stay
 * GLES_ATTRIBF_FLOAT32: their dwords are moved as they lie. */
pub const GLES_ATTRIBF_IBYTE: GlesAttribFormat = 6;
pub const GLES_ATTRIBF_IUBYTE: GlesAttribFormat = 7;
pub const GLES_ATTRIBF_ISHORT: GlesAttribFormat = 8;
pub const GLES_ATTRIBF_IUSHORT: GlesAttribFormat = 9;
/* 16-bit floats (GL_HALF_FLOAT, ES 3.0; GL_HALF_FLOAT_OES) */
pub const GLES_ATTRIBF_HALF: GlesAttribFormat = 10;
pub const GLES_ATTRIBF_COUNT: usize = 11;
/* Not a source format: the array's elements as raw words. The fetch moves
 * `GlesAttrib::components` dwords of each element as they lie, from the
 * buffer object in place, and the vertex shader decodes the source format
 * itself: the draw's vertex shader is the program's compiled for the
 * vertex-input key (`ShcBackend::vertex_variant`, `shaderc::VtxKey`; issue
 * #29188). A backend sets this bit in `native_attrib_formats` when its
 * fetch is a plain dword copy and its shader compiler decodes the key (the
 * PowerVR, as Mesa's pvr driver does); the GL core then hands it every
 * buffer array it would otherwise convert, when the program's variant can
 * be had. Outside the source formats' bits (`GLES_ATTRIBF_COUNT`). */
pub const GLES_ATTRIBF_RAW: GlesAttribFormat = 16;
/* Not a source format either: the fetch fills the components a
 * glVertexAttribPointer array lacks with GL's (0, 0, 0, 1) (ES 2.0.25 2.7,
 * ES 3.0 2.8) when the element names fewer than its shader input reads. A
 * backend sets this bit in `native_attrib_formats` when its vertex element
 * takes the array's own component count and the fetch supplies the rest:
 * the GL core then hands it an array of a native format narrower than its
 * input in place, with the array's components, instead of widening the
 * vertex range on the CPU. Never for a glVertexAttribIPointer array: the
 * `w` of an integer input is the integer 1, which no backend claims to
 * fill (the GL core converts those, docs/notes/es3-draw-random.md class B).
 * The GC7000 sets it, as Mesa programs the element's NUM from the source
 * format and nothing else (etnaviv_state.c, the vertex elements), and the
 * Mali, whose attribute record's component order (RGB1) has the fill. */
pub const GLES_ATTRIBF_NARROW: GlesAttribFormat = 17;
/* Not a source format either: the back end takes what the GL core stages for
 * a draw (converted and client arrays, constants, staged indices) from its
 * CPU view alone (`GlesAttrib::cpu`, `GlesDraw::index_cpu`), copying it
 * before `draw` returns, and its GPU never reads the staging block. The GL
 * core then stages in ordinary cached heap memory, and the draw's
 * `buffer_gpu` / `index_buf_gpu` of staged data are 0. GPU memory is mapped
 * uncached on the boards, so staging there made the back end's copy an
 * uncached read of every byte (glmark2 build:use-vbo=false, issue #35149).
 * A back end without the bit gets GPU memory with a device address. */
pub const GLES_ATTRIBF_STAGED_ON_HEAP: GlesAttribFormat = 18;
/* Not a source format either: the fetch reads an array only where every
 * component lies at a multiple of its own size, so the GL core converts an
 * array whose offset or stride is not one. The Mali sets it, as Mesa's
 * driver does (`PIPE_VERTEX_INPUT_ALIGNMENT_ELEMENT`, Mesa 26.2.1
 * pan_screen.c:791-802: "The hardware requires element alignment for data
 * conversion to work as expected"), whose u_vbuf then converts it. */
pub const GLES_ATTRIBF_ALIGNED: GlesAttribFormat = 19;

/// `GLES_ATTRIBF_BIT(f)`: the bit of one format in `native_attrib_formats`.
pub const fn gles_attribf_bit(f: GlesAttribFormat) -> u32 {
    1u32 << f
}

/* enum gles_stencil_op (ISPB encoding order = Vulkan's) */
pub type GlesStencilOp = u32;
pub const GLES_SOP_KEEP: GlesStencilOp = 0;
pub const GLES_SOP_ZERO: GlesStencilOp = 1;
pub const GLES_SOP_REPLACE: GlesStencilOp = 2;
pub const GLES_SOP_INCR_SAT: GlesStencilOp = 3;
pub const GLES_SOP_DECR_SAT: GlesStencilOp = 4;
pub const GLES_SOP_INVERT: GlesStencilOp = 5;
pub const GLES_SOP_INCR_WRAP: GlesStencilOp = 6;
pub const GLES_SOP_DECR_WRAP: GlesStencilOp = 7;

/* enum gles_heap: device-VA heaps the GL core allocates in */
pub type GlesHeap = u32;
pub const GLES_HEAP_DATA: GlesHeap = 0;
pub const GLES_HEAP_SHADER: GlesHeap = 1;
pub const GLES_HEAP_PROGRAM: GlesHeap = 2;

/* enum gles_texfmt: texel formats the TPU decodes */
pub const GLES_TEXFMT_RGBA8: u8 = 0;
pub const GLES_TEXFMT_ETC2_RGB: u8 = 1;
pub const GLES_TEXFMT_ETC2_RGBA: u8 = 2;
pub const GLES_TEXFMT_ETC2_RGB_PT: u8 = 3;
/// Linear 16-bit R5G6B5 (a native buffer or surface).
pub const GLES_TEXFMT_RGB565: u8 = 4;
/* OpenGL ES 3.0 float texels, linear rows like RGBA8: 8 bytes (four halves),
 * 2 bytes (one half, reads (r,0,0,1)), 4 bytes (one float). HDR light probes
 * and Qt Quick 3D's shadow maps. */
pub const GLES_TEXFMT_RGBA16F: u8 = 5;
pub const GLES_TEXFMT_R16F: u8 = 6;
pub const GLES_TEXFMT_R32F: u8 = 7;
/* ES 2.0's unsized luminance/alpha texels stored narrow (1, 1 and 2 bytes)
 * where the backend samples them (`narrow_la_texels` of the library); elsewhere they are
 * expanded into RGBA8 as (L,L,L,1), (0,0,0,A) and (L,L,L,A). */
pub const GLES_TEXFMT_L8: u8 = 8;
pub const GLES_TEXFMT_A8: u8 = 9;
pub const GLES_TEXFMT_LA8: u8 = 10;
/* OpenGL ES 3.0 sized formats the GL core stores natively when the backend
 * says it samples them (`sampled_texfmts`), converted on the CPU at upload
 * (src/gl/es3_formats.rs). Linear rows like RGBA8. Every one is four
 * components wide, the missing ones stored as (0, 0, 0, 1): R8UI is
 * RGBA8UI with zeros, which keeps the number of classes a backend must
 * decode small.
 *   R11G11B10F  one 32-bit word, r in the low 11 bits (UNSIGNED_INT_10F_11F_11F_REV)
 *   RGB9E5      one 32-bit word, shared exponent in the top 5 bits
 *   RGB10A2     one 32-bit word, unsigned normalised, r in the low 10 bits
 *   RGB10A2UI   the same word, read as unsigned integers
 *   RGBA8_SNORM four signed normalised bytes
 *   RGBA8UI/I, RGBA16UI/I, RGBA32UI/I  four integers of that width and sign
 *   RGBA32F     four floats (RGBA16F is the half-float class above) */
pub const GLES_TEXFMT_R11G11B10F: u8 = 11;
pub const GLES_TEXFMT_RGB9E5: u8 = 12;
pub const GLES_TEXFMT_RGB10A2: u8 = 13;
pub const GLES_TEXFMT_RGB10A2UI: u8 = 14;
pub const GLES_TEXFMT_RGBA8_SNORM: u8 = 15;
pub const GLES_TEXFMT_RGBA8UI: u8 = 16;
pub const GLES_TEXFMT_RGBA8I: u8 = 17;
pub const GLES_TEXFMT_RGBA16UI: u8 = 18;
pub const GLES_TEXFMT_RGBA16I: u8 = 19;
pub const GLES_TEXFMT_RGBA32UI: u8 = 20;
pub const GLES_TEXFMT_RGBA32I: u8 = 21;
pub const GLES_TEXFMT_RGBA32F: u8 = 22;
/// ES 3.0's sRGB texels (GL_SRGB8_ALPHA8, and GL_SRGB8 widened with alpha
/// 255): the bytes of [`GLES_TEXFMT_RGBA8`], sampled with their red, green
/// and blue decoded from the sRGB curve to linear before filtering (ES
/// 3.0.6 3.8.16, eq. 3.24); alpha is linear. Every CPU path that moves
/// RGBA8 bytes moves these ([`gles_texfmt_is_rgba8_bytes`]); what differs is
/// the sampler's decode and the CPU's mip filter (`gl::srgb`).
pub const GLES_TEXFMT_SRGB8_A8: u8 = 23;
/// ES 3.0's compressed sRGB ETC2 blocks (GL_COMPRESSED_SRGB8_ETC2 and
/// GL_COMPRESSED_SRGB8_ALPHA8_ETC2_EAC): the blocks of [`GLES_TEXFMT_ETC2_RGB`]
/// and [`GLES_TEXFMT_ETC2_RGBA`], with red, green and blue decoded from the
/// sRGB curve to linear by the sampler (alpha is linear). The GL core
/// stores them only where the back end lists them in its sampled set
/// ([`sampled_texfmts`]); elsewhere the names stay GL_INVALID_ENUM.
pub const GLES_TEXFMT_ETC2_SRGB_RGB: u8 = 24;
pub const GLES_TEXFMT_ETC2_SRGB_RGBA: u8 = 25;
/// ES 3.0's one- and two-component 32-bit integer texels (GL_R32UI, GL_R32I,
/// GL_RG32UI, GL_RG32I), stored packed: 4 and 8 bytes a texel. A back end
/// whose sampled set ([`sampled_texfmts`]) lacks one stores the format in
/// [`GLES_TEXFMT_RGBA32UI`] / [`GLES_TEXFMT_RGBA32I`] instead
/// (docs/notes/gl-texture-classes-es3.md section 2).
pub const GLES_TEXFMT_R32UI: u8 = 26;
pub const GLES_TEXFMT_R32I: u8 = 27;
pub const GLES_TEXFMT_RG32UI: u8 = 28;
pub const GLES_TEXFMT_RG32I: u8 = 29;
/// ES 3.0's narrow one- and two-component snorm and integer texels, stored
/// packed (1, 2 or 4 bytes a texel). A back end whose sampled set lacks one
/// stores the format in the matching RGBA class instead
/// (docs/notes/gl-texture-classes-es3.md section 2.7). No back end offers
/// them (the GC7000UL does, `GC_SAMPLED_TEXFMTS`).
pub const GLES_TEXFMT_R8_SNORM: u8 = 30;
pub const GLES_TEXFMT_RG8_SNORM: u8 = 31;
pub const GLES_TEXFMT_R8UI: u8 = 32;
pub const GLES_TEXFMT_R8I: u8 = 33;
pub const GLES_TEXFMT_RG8UI: u8 = 34;
pub const GLES_TEXFMT_RG8I: u8 = 35;
pub const GLES_TEXFMT_R16UI: u8 = 36;
pub const GLES_TEXFMT_R16I: u8 = 37;
pub const GLES_TEXFMT_RG16UI: u8 = 38;
pub const GLES_TEXFMT_RG16I: u8 = 39;
/// GL_R8 and GL_RG8 (and GL_EXT_texture_rg's unsized GL_RED and GL_RG of
/// unsigned bytes), stored packed: 1 and 2 bytes a texel, sampled as
/// (r, 0, 0, 1) and (r, g, 0, 1). The GL core stores them so only where the
/// back end's sampled set ([`sampled_texfmts`]) has the class, and only while
/// the texture is no render target: glFramebufferTexture* and an EGLImage
/// move the texture to [`GLES_TEXFMT_RGBA8`] for good (`gl::texture`
/// `widen_for_render`), the store every colour path reads and writes.
/// Elsewhere the formats are held as RGBA8, as they always were. A glyph
/// atlas (one byte of coverage a texel) takes a quarter of the memory.
pub const GLES_TEXFMT_R8: u8 = 40;
pub const GLES_TEXFMT_RG8: u8 = 41;
const _: () = assert!(GLES_TEXFMT_RG8 < 64, "the class masks are u64");
/// A depth texture's storage as the GC7000 lays it out: 24-bit unsigned
/// normalised depth over an 8-bit stencil in one 32-bit word (Mesa's
/// `S8_UINT_Z24_UNORM`, etnaviv's D24X8 sampler and D24S8 PE format),
/// SUPER_TILED. Never a binding's `format` and in no sampled set: only the
/// question a back end's `owned_layout` hook is asked for an owned depth
/// texture's layout (`GlesTextureBind::owned` ==
/// [`GLES_TEXBIND_OWNED_DEPTH`]); the GL core's texels stay R32F
/// (`gl::hooks::TexelAspect`).
pub const GLES_TEXFMT_D24S8: u8 = 42;
const _: () = assert!(GLES_TEXFMT_D24S8 < 64, "the class masks are u64");
/// A fixed-point depth texture's texel as a 32-bit word: 24-bit unsigned
/// normalised depth in the low bits, the high byte 0 and never read (Mesa's
/// `Z24X8_UNORM`), sampled as (d, 0, 0, 1). The GL core stores
/// DEPTH_COMPONENT16 / 24 and DEPTH24_STENCIL8 textures so where the back
/// end's sampled set has the class ([`fixed_depth_texfmt`]): a compare of
/// a UNORM format clamps its reference to [0, 1], as ES 3.0.6 3.8.15.1 has
/// it for a fixed-point depth, where one of a float format does not.
/// Elsewhere, and for a float depth, the texels are [`GLES_TEXFMT_R32F`].
pub const GLES_TEXFMT_Z24X8: u8 = 43;
const _: () = assert!(GLES_TEXFMT_Z24X8 < 64, "the class masks are u64");

/// `GlesTextureBind::owned`: the GL core's linear chain.
pub const GLES_TEXBIND_LINEAR: u8 = 0;
/// `GlesTextureBind::owned`: the back end owns the colour storage's layout.
pub const GLES_TEXBIND_OWNED: u8 = 1;
/// `GlesTextureBind::owned`: the back end owns the storage of a depth
/// texture, laid out as [`GLES_TEXFMT_D24S8`]; its texels move as
/// `gl::hooks::TexelAspect` says.
pub const GLES_TEXBIND_OWNED_DEPTH: u8 = 2;
/// `GlesTextureBind::owned`: the depth and stencil of a single-sampled
/// default framebuffer in the storage its surface holds, sized as
/// [`GLES_TEXFMT_D24S8`] and moved as [`GLES_TEXBIND_OWNED_DEPTH`]'s texels
/// are. The back end is told that it is the window's because it may keep
/// the words elsewhere in that storage than a texture's or a
/// renderbuffer's: the GC7000's pixel engine lays a depth surface out as it
/// does the colour beside it, and a window's colour is row-linear.
pub const GLES_TEXBIND_OWNED_WINDOW_DEPTH: u8 = 3;
/// `GlesTextureBind::owned`: a 4x colour image whose storage holds its
/// samples, laid out as the back end answers for [`GLES_TEXTYPE_2D_MS`].
/// `width` and `height` are the image's pixels, and so is a texel rectangle
/// of it: a read gives each pixel's averaged colour, and no texel is ever
/// written. `cpu` may be null: the CPU reads no sample.
pub const GLES_TEXBIND_OWNED_MS: u8 = 4;

/// Is the texel format stored as four bytes R,G,B,A (RGBA8, or the sRGB
/// class whose bytes are the same and only sample differently)?
pub const fn gles_texfmt_is_rgba8_bytes(f: u8) -> bool {
    f == GLES_TEXFMT_RGBA8 || f == GLES_TEXFMT_SRGB8_A8
}

/// The bit of one texel format in a mask such as [`sampled_texfmts`].
pub const fn gles_texfmt_bit(f: u8) -> u64 {
    1u64 << f
}

const fn texfmts(list: &[u8]) -> u64 {
    let mut m = 0;
    let mut i = 0;
    while i < list.len() {
        m |= gles_texfmt_bit(list[i]);
        i += 1;
    }
    m
}

/// The texel formats the original tables hold and every sampler but the
/// V3D's reads: RGBA8, RGB565, the float trio and the narrow L8/A8/LA8.
const BASE_SAMPLED_TEXFMTS: u64 = texfmts(&[
    GLES_TEXFMT_RGBA8,
    GLES_TEXFMT_RGB565,
    GLES_TEXFMT_RGBA16F,
    GLES_TEXFMT_R16F,
    GLES_TEXFMT_R32F,
    GLES_TEXFMT_L8,
    GLES_TEXFMT_A8,
    GLES_TEXFMT_LA8,
]);
/// The texel formats the PowerVR TPU descriptor sampler reads
/// (`pvr/backend.rs`, the texture state, `es3_tex_format`): the base set
/// and the ES 3.0 classes, each in the TPU format Mesa's pvr_format_table
/// gives its pipe format (docs/es3/pvr-formats.md section 2); the sRGB class
/// is U8U8U8U8 with TEXSTATE_IMAGE_WORD0 `gamma` on, and the compressed sRGB
/// classes the ETC2 formats with the same bit (docs/es3/srgb.md 4.3). The integer
/// classes are read by an `isampler2D` / `usampler2D` (the online compiler's
/// `smp` without `fcnorm`); the other integer sampler dimensions are refused
/// by name at compile time.
///
/// `GLES_TEXFMT_RGB10A2` is the descriptor's A2R10B10G10 UNORM (Mesa's
/// `FORMAT(R10G10B10A2_UNORM, A2R10B10G10, F16)`, pvr_arch_formats.c:223),
/// and its bit makes [`rt_format_drawable`] hand `GLES_SURF_RGB10_A2` over:
/// the PowerVR renders it through the PBE's A2R10B10G10 pack over F16
/// halves (`pvr::backend::rt_class`, docs/es3/pvr-formats.md 10.1), and the
/// GL core's box filter makes its glGenerateMipmap levels field by field.
///
/// `GLES_TEXFMT_R8` and `GLES_TEXFMT_RG8` are the TPU's U8 and U8U8 with
/// the swizzles (X, 0, 0, 1) and (X, Y, 0, 1), Mesa's R8_UNORM and
/// R8G8_UNORM rows (docs/es3/pvr-formats.md section 2, the R8 and RG8 rows).
pub const PVR_SAMPLED_TEXFMTS: u64 = BASE_SAMPLED_TEXFMTS
    | texfmts(&[
        GLES_TEXFMT_R8,
        GLES_TEXFMT_RG8,
        GLES_TEXFMT_SRGB8_A8,
        GLES_TEXFMT_ETC2_SRGB_RGB,
        GLES_TEXFMT_ETC2_SRGB_RGBA,
        GLES_TEXFMT_R11G11B10F,
        GLES_TEXFMT_RGB9E5,
        GLES_TEXFMT_RGB10A2,
        GLES_TEXFMT_RGB10A2UI,
        GLES_TEXFMT_RGBA8_SNORM,
        GLES_TEXFMT_RGBA8UI,
        GLES_TEXFMT_RGBA8I,
        GLES_TEXFMT_RGBA16UI,
        GLES_TEXFMT_RGBA16I,
        GLES_TEXFMT_RGBA32UI,
        GLES_TEXFMT_RGBA32I,
        GLES_TEXFMT_RGBA32F,
    ]);
/// The GC7000 texture descriptor's (`vivante/texture.rs`), the sRGB class
/// (A8B8G8R8 with SAMP_CTRL1's SRGB decode), the compressed sRGB classes
/// (the linear twin's ETC2 block format with the same bit,
/// etnaviv_format.c:244, 246, 278) and the eight ES 3.0 classes the
/// descriptor decodes (packed float, snorm, RGB10A2UI, 8/16-bit integer) and
/// the four 32-bit integer classes of one or two channels (R32UI, R32I as
/// EXT_R32I, RG32UI, RG32I as EXT_G32R32I; `gc-r32-flip`), and the three
/// 128-bit classes (RGBA32F, RGBA32UI, RGBA32I), sampled as two G32R32
/// planes the program joins (docs/es3/gc-formats.md section 3,
/// `gc-wide128-flip`), and the ten narrow classes (R8/RG8 snorm, R8/RG8 and
/// R16/RG16 integer, classes 30-39: EXT_R8_SNORM, EXT_G8R8_SNORM, EXT_R8I,
/// EXT_G8R8I, EXT_R16I, EXT_G16R16I, etnaviv_format.c:89-91, 102-103,
/// 119-121, 147-148; `gc-narrow-flip`).
///
/// `GLES_TEXFMT_RGB10A2` is the descriptor's EXT_A2B10G10R10 (Mesa's
/// `VT(R10G10B10A2_UNORM, ..., EXT_A2B10G10R10 | EXT_FORMAT, A2B10G10R10)`,
/// etnaviv_format.c:167; HALTI0, etnaviv_screen.c:409-410 and :510-512), and
/// its bit makes [`rt_format_drawable`] hand `GLES_SURF_RGB10_A2` over: the
/// PE renders the same word in `PE_FORMAT_A2B10G10R10`
/// (`vivante::backend::pe_color_format`), the descriptor samples it without
/// INT_FILTER (etnaviv_format.c:330), and the GL core's box filter makes its
/// glGenerateMipmap levels, as on the PowerVR (`gc-rgb10a2-held-rgba8`).
pub const GC_SAMPLED_TEXFMTS: u64 = BASE_SAMPLED_TEXFMTS
    | texfmts(&[
        GLES_TEXFMT_SRGB8_A8,
        GLES_TEXFMT_ETC2_SRGB_RGB,
        GLES_TEXFMT_ETC2_SRGB_RGBA,
        GLES_TEXFMT_R11G11B10F,
        GLES_TEXFMT_RGB9E5,
        GLES_TEXFMT_RGB10A2,
        GLES_TEXFMT_RGB10A2UI,
        GLES_TEXFMT_RGBA8_SNORM,
        GLES_TEXFMT_RGBA8UI,
        GLES_TEXFMT_RGBA8I,
        GLES_TEXFMT_RGBA16UI,
        GLES_TEXFMT_RGBA16I,
        GLES_TEXFMT_R32UI,
        GLES_TEXFMT_R32I,
        GLES_TEXFMT_RG32UI,
        GLES_TEXFMT_RG32I,
        GLES_TEXFMT_RGBA32F,
        GLES_TEXFMT_RGBA32UI,
        GLES_TEXFMT_RGBA32I,
        GLES_TEXFMT_R8_SNORM,
        GLES_TEXFMT_RG8_SNORM,
        GLES_TEXFMT_R8UI,
        GLES_TEXFMT_R8I,
        GLES_TEXFMT_RG8UI,
        GLES_TEXFMT_RG8I,
        GLES_TEXFMT_R16UI,
        GLES_TEXFMT_R16I,
        GLES_TEXFMT_RG16UI,
        GLES_TEXFMT_RG16I,
    ]);
/// The V3D TMU binding's (`v3d/texture.rs` `tmu_format`, each class Mesa's
/// V3D 4.2 row of the same memory layout, v3dx_format_table.c): the base set,
/// the sRGB class (RGBA8 with TEXTURE_SHADER_STATE's sRGB decode) and every
/// ES 3.0 class. The integer classes are read raw by an `isampler2D` /
/// `usampler2D` / `isamplerCube` / `usamplerCube`; the classes of 32-bit
/// channels (R32F, RGBA32F, RGBA32UI, RGBA32I) at the TMU's 32-bit output,
/// which the program is keyed for (`shaderc::LodKey::ret32`, set by the GL
/// core from [`gles_texfmt_return_32`]). The four ETC2 classes the GL core
/// stores as blocks (RGB8_ETC2 and RGBA8_ETC2_EAC, linear and sRGB; the TMU
/// rows of `v3d/texture.rs` `etc2_row`) are in it, so the GL core also takes
/// the six formats it decodes at upload (docs/notes/etc2-eac.md). Not
/// `GLES_TEXFMT_ETC2_RGB_PT`, which no GL name uses, and not
/// `GLES_TEXFMT_RGB10A2`, which the TMU decodes too (`tmu_format`'s row) but
/// which stays in RGBA8 for the reason the PowerVR's does (above).
/// `GLES_TEXFMT_R8` and `GLES_TEXFMT_RG8` are the TMU's R8 and RG8 with the
/// swizzles X001 and XY01 (v3dx_format_table.c:83, :85), the rows L8 and
/// LA8 already read with other swizzles.
pub const V3D_SAMPLED_TEXFMTS: u64 = BASE_SAMPLED_TEXFMTS
    | texfmts(&[
        GLES_TEXFMT_R8,
        GLES_TEXFMT_RG8,
        GLES_TEXFMT_SRGB8_A8,
        GLES_TEXFMT_ETC2_RGB,
        GLES_TEXFMT_ETC2_RGBA,
        GLES_TEXFMT_ETC2_SRGB_RGB,
        GLES_TEXFMT_ETC2_SRGB_RGBA,
        GLES_TEXFMT_R11G11B10F,
        GLES_TEXFMT_RGB9E5,
        GLES_TEXFMT_RGB10A2,
        GLES_TEXFMT_RGB10A2UI,
        GLES_TEXFMT_RGBA8_SNORM,
        GLES_TEXFMT_RGBA8UI,
        GLES_TEXFMT_RGBA8I,
        GLES_TEXFMT_RGBA16UI,
        GLES_TEXFMT_RGBA16I,
        GLES_TEXFMT_RGBA32UI,
        GLES_TEXFMT_RGBA32I,
        GLES_TEXFMT_RGBA32F,
    ]);

/// Is the texel format one of 32-bit channels (R32F, RGBA32F, RGBA32UI,
/// RGBA32I)? The V3D's TMU returns those at 32 bits a channel (Mesa's
/// return size 32, v3dx_format_table.c:91, 101, 136-137), and a program
/// that reads one is compiled for it (`shaderc::LodKey::ret32`).
pub const fn gles_texfmt_return_32(f: u8) -> bool {
    f == GLES_TEXFMT_R32F || f == GLES_TEXFMT_RGBA32F || f == GLES_TEXFMT_RGBA32UI || f == GLES_TEXFMT_RGBA32I
}

/// Test hook: texel formats a host test adds to the mask, to exercise the
/// native storage classes before any backend samples them.
#[cfg(any(test, feature = "host-test"))]
pub static TEST_EXTRA_SAMPLED: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// Test hook: texel formats a host test takes out of the mask, to stand in
/// for a back end that samples fewer classes than this build's.
#[cfg(any(test, feature = "host-test"))]
pub static TEST_HIDDEN_SAMPLED: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// The texel formats (a mask of [`gles_texfmt_bit`]) this build's backend
/// samples. The GL core stores an ES 3.0 sized texture (src/gl/es3_formats.rs)
/// in the first of its storage classes in this mask, and refuses the format
/// by name when it has none. The classes the original tables hold (RGBA8, the
/// float trio, L8/A8/LA8, RGB565) are listed as sampled where the sampler
/// reads them, which only matters to the formats that fall back to them.
pub fn sampled_texfmts() -> u64 {
    #[cfg(feature = "gpu-powervr")]
    let m = PVR_SAMPLED_TEXFMTS;
    #[cfg(feature = "gpu-vivante")]
    let m = GC_SAMPLED_TEXFMTS;
    #[cfg(feature = "gpu-v3d")]
    let m = V3D_SAMPLED_TEXFMTS;
    #[cfg(feature = "gpu-mali")]
    let m = crate::gpu::mali::sampled_texfmts();
    #[cfg(any(test, feature = "host-test"))]
    let m = (m & !TEST_HIDDEN_SAMPLED.load(core::sync::atomic::Ordering::Relaxed))
        | TEST_EXTRA_SAMPLED.load(core::sync::atomic::Ordering::Relaxed);
    m
}

/// The texel format the GL core stores a fixed-point depth texture in:
/// [`GLES_TEXFMT_Z24X8`] where the back end samples the class, else
/// [`GLES_TEXFMT_R32F`], as a float depth always is.
pub fn fixed_depth_texfmt() -> u8 {
    if sampled_texfmts() & gles_texfmt_bit(GLES_TEXFMT_Z24X8) != 0 {
        GLES_TEXFMT_Z24X8
    } else {
        GLES_TEXFMT_R32F
    }
}

/// Bytes per texel of a linear (non-block) texel format.
pub const fn gles_texfmt_bytes(f: u8) -> u32 {
    if f == GLES_TEXFMT_RGBA32F || f == GLES_TEXFMT_RGBA32UI || f == GLES_TEXFMT_RGBA32I {
        16
    } else if f == GLES_TEXFMT_RGBA16F
        || f == GLES_TEXFMT_RGBA16UI
        || f == GLES_TEXFMT_RGBA16I
        || f == GLES_TEXFMT_RG32UI
        || f == GLES_TEXFMT_RG32I
    {
        8
    } else if f == GLES_TEXFMT_R16F
        || f == GLES_TEXFMT_RGB565
        || f == GLES_TEXFMT_LA8
        || f == GLES_TEXFMT_R16UI
        || f == GLES_TEXFMT_R16I
        || f == GLES_TEXFMT_RG8UI
        || f == GLES_TEXFMT_RG8I
        || f == GLES_TEXFMT_RG8_SNORM
        || f == GLES_TEXFMT_RG8
    {
        2
    } else if f == GLES_TEXFMT_L8
        || f == GLES_TEXFMT_A8
        || f == GLES_TEXFMT_R8
        || f == GLES_TEXFMT_R8UI
        || f == GLES_TEXFMT_R8I
        || f == GLES_TEXFMT_R8_SNORM
    {
        1
    } else {
        4
    }
}

/* enum gles_surf_format: memory formats of a colour surface (window/pbuffer/
 * FBO target). The float ones are FBO textures (RGBA16F probes, R16F/R32F
 * shadow maps): the PBE packs them from a fragment shader variant compiled
 * for that class. */
pub const GLES_SURF_RGBA8888: u8 = 0;
pub const GLES_SURF_XRGB8888: u8 = 1;
pub const GLES_SURF_RGB565: u8 = 2;
pub const GLES_SURF_RGBA16F: u8 = 3;
pub const GLES_SURF_R16F: u8 = 4;
pub const GLES_SURF_R32F: u8 = 5;

/* The ES 3.0 integer colour formats (table 3.13's colour-renderable integer
 * rows), one surface each. They are stored packed, channels x bits a pixel
 * (R8I is one byte, RGBA32UI sixteen; RGB10_A2UI is the 10/10/10/2 word), in
 * the order below, which [`GLES_SURF_INT_FIRST`] and [`GLES_SURF_INT_LAST`]
 * bracket. A fragment output of such a target is a signed or unsigned
 * integer (`ivec4`/`uvec4`), never converted, never blended and never
 * dithered; a clear carries its four raw 32-bit values in the bit patterns of
 * `GlesDraw::clear_rgba` (see there). [`gles_surf_int_layout`] describes one
 * for a back end to map to its hardware render-target format, and a back end
 * says which of them it can write in [`INTEGER_RT_FORMATS`]: a draw or clear
 * into another is refused by name before it reaches the back end
 * (`gl::draw`, [`rt_format_drawable`]). */
pub const GLES_SURF_R8I: u8 = 6;
pub const GLES_SURF_R8UI: u8 = 7;
pub const GLES_SURF_R16I: u8 = 8;
pub const GLES_SURF_R16UI: u8 = 9;
pub const GLES_SURF_R32I: u8 = 10;
pub const GLES_SURF_R32UI: u8 = 11;
pub const GLES_SURF_RG8I: u8 = 12;
pub const GLES_SURF_RG8UI: u8 = 13;
pub const GLES_SURF_RG16I: u8 = 14;
pub const GLES_SURF_RG16UI: u8 = 15;
pub const GLES_SURF_RG32I: u8 = 16;
pub const GLES_SURF_RG32UI: u8 = 17;
pub const GLES_SURF_RGBA8I: u8 = 18;
pub const GLES_SURF_RGBA8UI: u8 = 19;
pub const GLES_SURF_RGBA16I: u8 = 20;
pub const GLES_SURF_RGBA16UI: u8 = 21;
pub const GLES_SURF_RGBA32I: u8 = 22;
pub const GLES_SURF_RGBA32UI: u8 = 23;
pub const GLES_SURF_RGB10_A2UI: u8 = 24;
pub const GLES_SURF_INT_FIRST: u8 = GLES_SURF_R8I;
pub const GLES_SURF_INT_LAST: u8 = GLES_SURF_RGB10_A2UI;

/* ES 3.0's sRGB colour buffer (GL_SRGB8_ALPHA8, a renderbuffer or a texture
 * level; GL_FRAMEBUFFER_ATTACHMENT_COLOR_ENCODING = GL_SRGB). Stored as the
 * bytes of RGBA8888, the red, green and blue sRGB-encoded (ES 3.0.6 4.1.8,
 * eq. 4.1-4.2) and alpha linear. Fragment colours, the blend's constant,
 * source and result and the clear colour are linear: a back end that renders
 * the class decodes the destination before blending and encodes what it
 * writes (on the PowerVR the PBE's gamma on store over an F16 accumulation,
 * docs/es3/srgb.md). glReadPixels returns the stored (encoded) bytes. A back
 * end says whether it can in [`SRGB_RT`]; a draw or clear into one it cannot
 * is refused by name ([`rt_format_drawable`]). */
pub const GLES_SURF_SRGB8_A8: u8 = 25;

/* ES 3.0's GL_RGB10_A2 colour buffer (a renderbuffer or a texture level of
 * the class [`GLES_TEXFMT_RGB10A2`]): one 32-bit word a pixel, unsigned
 * normalised, red in the low 10 bits and alpha in the top 2, the texel
 * layout of the class. Fragment colours, the blend and the clear colour are
 * floats clamped to [0, 1], quantised to 10/10/10/2 at the store. A back
 * end renders the surface exactly where it samples the class
 * ([`rt_format_drawable`]: the one bit in its sampled set), since ES 3.0
 * makes the format both colour-renderable and filterable; elsewhere the GL
 * core holds GL_RGB10_A2 as RGBA8 and this value is never produced
 * (docs/notes/v3d-rgb10a2.md). Outside the integer range, so
 * [`gles_surf_is_integer`] is false for it, as for the sRGB surface. */
pub const GLES_SURF_RGB10_A2: u8 = 26;

/* The ES 3.0 colour surfaces GL_EXT_color_buffer_float adds beyond R16F,
 * RGBA16F and R32F: RG32F (8 bytes a pixel), RGBA32F (16) and the packed
 * R11F_G11F_B10F word (4). A back end that can draw and read them back sets
 * the bit `format - GLES_SURF_FLOAT_FIRST` in [`FLOAT_RT_FORMATS`]: the V3D
 * does under the `color-buffer-float` feature; elsewhere [`rt_format_drawable`] is false for all three and the
 * GL core does not produce them (plan #360). */
pub const GLES_SURF_RG32F: u8 = 27;
pub const GLES_SURF_RGBA32F: u8 = 28;
pub const GLES_SURF_R11F_G11F_B10F: u8 = 29;
pub const GLES_SURF_FLOAT_FIRST: u8 = GLES_SURF_RG32F;
pub const GLES_SURF_FLOAT_LAST: u8 = GLES_SURF_R11F_G11F_B10F;

/// Is this one of the three extension float surfaces above?
pub const fn gles_surf_is_ext_float(format: u8) -> bool {
    format >= GLES_SURF_FLOAT_FIRST && format <= GLES_SURF_FLOAT_LAST
}

/// Is this the sRGB colour surface?
pub const fn gles_surf_is_srgb(format: u8) -> bool {
    format == GLES_SURF_SRGB8_A8
}

/// Is this one of the integer colour surfaces above?
pub const fn gles_surf_is_integer(format: u8) -> bool {
    format >= GLES_SURF_INT_FIRST && format <= GLES_SURF_INT_LAST
}

/// What an integer colour surface is made of, for a back end choosing its
/// hardware render-target format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GlesIntLayout {
    /// Channels the format has: 1 (R), 2 (RG) or 4 (RGBA). The others of
    /// R,G,B,A read 0,0,0,1 (ES 3.0 4.3.2).
    pub channels: u8,
    /// Bits a colour channel (8, 16 or 32); 10 for RGB10_A2UI, whose alpha
    /// has 2.
    pub bits: u8,
    /// Signed (`GL_INT` reads, `ivec4` outputs); else unsigned.
    pub signed: bool,
}

/// The layout of an integer colour surface; `None` for every other format.
pub const fn gles_surf_int_layout(format: u8) -> Option<GlesIntLayout> {
    let (channels, bits, signed) = match format {
        GLES_SURF_R8I => (1, 8, true),
        GLES_SURF_R8UI => (1, 8, false),
        GLES_SURF_R16I => (1, 16, true),
        GLES_SURF_R16UI => (1, 16, false),
        GLES_SURF_R32I => (1, 32, true),
        GLES_SURF_R32UI => (1, 32, false),
        GLES_SURF_RG8I => (2, 8, true),
        GLES_SURF_RG8UI => (2, 8, false),
        GLES_SURF_RG16I => (2, 16, true),
        GLES_SURF_RG16UI => (2, 16, false),
        GLES_SURF_RG32I => (2, 32, true),
        GLES_SURF_RG32UI => (2, 32, false),
        GLES_SURF_RGBA8I => (4, 8, true),
        GLES_SURF_RGBA8UI => (4, 8, false),
        GLES_SURF_RGBA16I => (4, 16, true),
        GLES_SURF_RGBA16UI => (4, 16, false),
        GLES_SURF_RGBA32I => (4, 32, true),
        GLES_SURF_RGBA32UI => (4, 32, false),
        GLES_SURF_RGB10_A2UI => (4, 10, false),
        _ => return None,
    };
    Some(GlesIntLayout { channels, bits, signed })
}

/// The GL name of a surface, for the log line that refuses a draw into it.
pub const fn gles_surf_name(format: u8) -> &'static str {
    match format {
        GLES_SURF_RGBA8888 => "RGBA8888",
        GLES_SURF_XRGB8888 => "XRGB8888",
        GLES_SURF_RGB565 => "RGB565",
        GLES_SURF_RGBA16F => "RGBA16F",
        GLES_SURF_R16F => "R16F",
        GLES_SURF_R32F => "R32F",
        GLES_SURF_R8I => "R8I",
        GLES_SURF_R8UI => "R8UI",
        GLES_SURF_R16I => "R16I",
        GLES_SURF_R16UI => "R16UI",
        GLES_SURF_R32I => "R32I",
        GLES_SURF_R32UI => "R32UI",
        GLES_SURF_RG8I => "RG8I",
        GLES_SURF_RG8UI => "RG8UI",
        GLES_SURF_RG16I => "RG16I",
        GLES_SURF_RG16UI => "RG16UI",
        GLES_SURF_RG32I => "RG32I",
        GLES_SURF_RG32UI => "RG32UI",
        GLES_SURF_RGBA8I => "RGBA8I",
        GLES_SURF_RGBA8UI => "RGBA8UI",
        GLES_SURF_RGBA16I => "RGBA16I",
        GLES_SURF_RGBA16UI => "RGBA16UI",
        GLES_SURF_RGBA32I => "RGBA32I",
        GLES_SURF_RGBA32UI => "RGBA32UI",
        GLES_SURF_RGB10_A2UI => "RGB10_A2UI",
        GLES_SURF_SRGB8_A8 => "SRGB8_ALPHA8",
        GLES_SURF_RGB10_A2 => "RGB10_A2",
        GLES_SURF_RG32F => "RG32F",
        GLES_SURF_RGBA32F => "RGBA32F",
        GLES_SURF_R11F_G11F_B10F => "R11F_G11F_B10F",
        _ => "unknown",
    }
}

/// The integer colour surfaces this build's back end can render into: bit
/// `format - GLES_SURF_INT_FIRST`. A back end that learns one sets its bits
/// here (int-rt: #1229, #1230, #20) and it stops being refused at
/// the draw; until then the GL core accepts the renderbuffer (ES 3.0
/// requires the formats) and refuses to draw into it, by name, rather than
/// render garbage. The PowerVR renders all nineteen (src/pvr/backend.rs
/// `pbe_int_packmode`, the online compiler's packed integer output) as the
/// one colour attachment of a draw; so does the V3D (src/v3d/state.rs
/// `rt_format`: the TLB's typed render targets, the compiler's 32-bit TLB
/// writes), among any attachments; so does the GC7000UL (src/core/gpu/vivante.rs
/// `GC_INTEGER_RT_FORMATS`), RGBA32I/UI as two 64-bit planes. Its back end
/// (`draw_one`) still refuses an RGBA32I/UI target, or a 64-bit one beside
/// other draw buffers, when it cannot render the draw tiled.
pub const INTEGER_RT_FORMATS: u32 = {
    #[cfg(feature = "gpu-vivante")]
    {
        crate::gpu::vivante::GC_INTEGER_RT_FORMATS
    }
    #[cfg(feature = "gpu-v3d")]
    {
        (1 << (GLES_SURF_INT_LAST - GLES_SURF_INT_FIRST + 1)) - 1
    }
    #[cfg(feature = "gpu-powervr")]
    {
        (1 << (GLES_SURF_INT_LAST - GLES_SURF_INT_FIRST + 1)) - 1
    }
    #[cfg(feature = "gpu-mali")]
    {
        crate::gpu::mali::INTEGER_RT_FORMATS
    }
};

/// Host tests only: integer surfaces a test back end claims to render, ORed
/// into [`INTEGER_RT_FORMATS`] (the host back ends draw nothing, so the test
/// stands in for a back end that can).
#[cfg(feature = "host-test")]
pub static HOST_INTEGER_RT_FORMATS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// The extension float surfaces ([`GLES_SURF_RG32F`], [`GLES_SURF_RGBA32F`],
/// [`GLES_SURF_R11F_G11F_B10F`]) this build's back end can render into and
/// read back: bit `format - GLES_SURF_FLOAT_FIRST`. The V3D draws all three
/// (src/v3d/state.rs `rt_format`: the 32F tile buffer at 64 and 128 bpp,
/// the 16F one packed to 11/11/10 at the store; a float output to a 32F
/// target is a 32-bit TLB write, src/v3d/backend.rs `f32_rt_program`) in a
/// build with the `color-buffer-float` feature, the one that can claim
/// GL_EXT_color_buffer_float; without the feature the bits stay 0 and the GL
/// core produces none of the three, as before. Zero for every other GPU.
pub const FLOAT_RT_FORMATS: u32 = {
    #[cfg(all(feature = "gpu-v3d", feature = "color-buffer-float"))]
    {
        (1 << (GLES_SURF_FLOAT_LAST - GLES_SURF_FLOAT_FIRST + 1)) - 1
    }
    #[cfg(not(all(feature = "gpu-v3d", feature = "color-buffer-float")))]
    {
        0
    }
};

/// Can this build's back end draw into and read back every colour surface
/// `GL_EXT_color_buffer_float` makes renderable: R16F, RGBA16F (RG16F has no
/// surface of its own), R32F and the three [`FLOAT_RT_FORMATS`] surfaces?
/// True on the V3D with the `color-buffer-float` feature alone; the GL core lists the extension only where this
/// is true (`COLOR_BUFFER_FLOAT_EXTENSION` in `core/gl_extensions.rs`, under the `color-buffer-float` feature).
pub const fn color_buffer_float_capable() -> bool {
    const ALL: u32 = (1 << (GLES_SURF_FLOAT_LAST - GLES_SURF_FLOAT_FIRST + 1)) - 1;
    FLOAT_RT_FORMATS & ALL == ALL
}

/// Host tests only: extension float surfaces a test back end claims to
/// render, ORed into [`FLOAT_RT_FORMATS`] (the host back ends draw nothing).
#[cfg(feature = "host-test")]
pub static HOST_FLOAT_RT_FORMATS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// Can this build's back end render into [`GLES_SURF_SRGB8_A8`], encoding
/// what it writes and blending in linear space? The PowerVR does (the PBE's
/// gamma over the F16 accumulation, the fragment shader's sRGB class), the
/// GC7000 (the PE's sRGB bit) and the V3D (the TLB's SRGB8_ALPHA8 output
/// format over a 16F tile buffer) do (docs/es3/srgb.md), and of the Malis the
/// job manager's (`gpu::mali::renders_srgb`, asked by
/// [`rt_format_drawable`]). A back end that cannot (arch 10's Mali) has the
/// GL core accept the renderbuffer or texture level (ES 3.0 requires the
/// format) and refuse a draw or clear into it by name rather than storing
/// linear values as if they were encoded.
pub const SRGB_RT: bool = cfg!(any(feature = "gpu-powervr", feature = "gpu-vivante", feature = "gpu-v3d"));

/// Host tests only: a test back end that claims to render the sRGB surface,
/// ORed into [`SRGB_RT`] (the host back ends draw nothing).
#[cfg(feature = "host-test")]
pub static HOST_SRGB_RT: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Does the GPU at hand take a colour mask and a blend enable per render
/// target, and are its R, RG and other partial formats narrowed by them
/// (`gl::draw`, `gl::framebuffer`)? A job manager's Mali answers here
/// (`gpu::mali::state_per_target`); the V3D's is a constant of the GL core.
pub fn state_per_target() -> bool {
    #[cfg(feature = "gpu-mali")]
    return crate::gpu::mali::state_per_target();
    #[cfg(not(feature = "gpu-mali"))]
    false
}

/// Can this build's back end render into the surface? Everything but the
/// integer, sRGB and RGB10_A2 surfaces is a yes (those were always in); an
/// integer one needs its bit in [`INTEGER_RT_FORMATS`], the sRGB one
/// [`SRGB_RT`], and [`GLES_SURF_RGB10_A2`] the class's bit in the sampled
/// set ([`sampled_texfmts`]): a back end that samples the class renders it,
/// and one that cannot render it keeps the class out of its set. On a Mali
/// the GPU at hand answers for each of the three (`gpu::mali`).
pub fn rt_format_drawable(format: u8) -> bool {
    if gles_surf_is_srgb(format) {
        #[cfg(feature = "host-test")]
        if HOST_SRGB_RT.load(core::sync::atomic::Ordering::Relaxed) {
            return true;
        }
        #[cfg(feature = "gpu-mali")]
        if crate::gpu::mali::renders_srgb() {
            return true;
        }
        return SRGB_RT;
    }
    if format == GLES_SURF_RGB10_A2 {
        return sampled_texfmts() & gles_texfmt_bit(GLES_TEXFMT_RGB10A2) != 0;
    }
    if gles_surf_is_ext_float(format) {
        #[allow(unused_mut)]
        let mut mask = FLOAT_RT_FORMATS;
        #[cfg(feature = "host-test")]
        {
            mask |= HOST_FLOAT_RT_FORMATS.load(core::sync::atomic::Ordering::Relaxed);
        }
        return (mask >> (format - GLES_SURF_FLOAT_FIRST)) & 1 != 0;
    }
    if !gles_surf_is_integer(format) {
        return true;
    }
    #[cfg(not(feature = "gpu-mali"))]
    #[allow(unused_mut)]
    let mut mask = INTEGER_RT_FORMATS;
    #[cfg(feature = "gpu-mali")]
    #[allow(unused_mut)]
    let mut mask = crate::gpu::mali::integer_rt_formats();
    #[cfg(feature = "host-test")]
    {
        mask |= HOST_INTEGER_RT_FORMATS.load(core::sync::atomic::Ordering::Relaxed);
    }
    (mask >> (format - GLES_SURF_INT_FIRST)) & 1 != 0
}

pub const fn gles_surf_bytes_per_pixel(format: u8) -> u32 {
    if format == GLES_SURF_RGBA32F {
        return 16;
    }
    if format == GLES_SURF_RG32F {
        return 8;
    }
    if let Some(l) = gles_surf_int_layout(format) {
        return if l.bits == 10 { 4 } else { l.channels as u32 * (l.bits as u32 / 8) };
    }
    if format == GLES_SURF_RGB565 || format == GLES_SURF_R16F {
        2
    } else if format == GLES_SURF_RGBA16F {
        8
    } else {
        /* RGBA8888, XRGB8888, R32F, the sRGB bytes and the 10/10/10/2 word
         * of GLES_SURF_RGB10_A2 */
        4
    }
}

/// The render target class (`SHC_RT_*`) a fragment shader must be compiled for.
pub const fn gles_surf_rt_class(format: u8) -> u32 {
    match format {
        GLES_SURF_RGBA16F => crate::shaderc::SHC_RT_F16X4,
        GLES_SURF_R16F => crate::shaderc::SHC_RT_F16,
        GLES_SURF_R32F => crate::shaderc::SHC_RT_F32,
        GLES_SURF_SRGB8_A8 => crate::shaderc::SHC_RT_SRGB,
        _ => crate::shaderc::SHC_RT_RGBA8,
    }
}

/// Is the surface one of the float render targets (RGBA16F, R16F, R32F),
/// whose pixels are halves or floats, not normalised bytes?
pub const fn gles_surf_is_float(format: u8) -> bool {
    matches!(format, GLES_SURF_RGBA16F | GLES_SURF_R16F | GLES_SURF_R32F)
}

/// The texel format the surface is sampled as (fbload).
pub const fn gles_surf_texfmt(format: u8) -> u8 {
    match format {
        GLES_SURF_RGB565 => GLES_TEXFMT_RGB565,
        GLES_SURF_RGBA16F => GLES_TEXFMT_RGBA16F,
        GLES_SURF_R16F => GLES_TEXFMT_R16F,
        GLES_SURF_R32F => GLES_TEXFMT_R32F,
        /* decoded by the sampler: the frame load puts linear colour back in
         * the accumulation the PBE encodes again on store */
        GLES_SURF_SRGB8_A8 => GLES_TEXFMT_SRGB8_A8,
        GLES_SURF_RGB10_A2 => GLES_TEXFMT_RGB10A2,
        GLES_SURF_RGBA32F => GLES_TEXFMT_RGBA32F,
        GLES_SURF_R11F_G11F_B10F => GLES_TEXFMT_R11G11B10F,
        _ => GLES_TEXFMT_RGBA8,
    }
}

/// `struct gles_attrib`: a vertex attribute as the VS expects it.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct GlesAttrib {
    pub vi_reg: u8,
    pub components: u8,
    /// [`GlesAttribFormat`].
    pub format: u8,
    /// Integer formats: scale to [0,1] / [-1,1].
    pub normalized: u8,
    pub stride: u32,
    pub offset: u32,
    pub buffer_gpu: u64,
    /// Draw-time data (a converted array, or the constant of a disabled
    /// array): the core's staging is reused by the next draw, so the backend
    /// copies these bytes into its per-frame arena (buffer_gpu/offset unused).
    pub cpu: *const c_void,
    pub cpu_bytes: u32,
    /// ES 3.0 instancing: one element per instance (divisor 1), fetched by
    /// the instance number instead of the vertex index.
    pub per_instance: u8,
    /// With `per_instance`: the array's divisor (one element per `divisor`
    /// instances), at most the backend's `max_instance_divisor`; 0 means 1.
    pub divisor: u16,
    /// A buffer object fetched in place (`buffer_gpu` its storage, `cpu`
    /// null): the bytes of its data store (glBufferData's size), the bound
    /// a backend's fetch descriptor may need (the Mali's Buffer descriptor,
    /// Mesa's `width0 - buffer_offset`). 0 for staged data (`cpu` set). The
    /// GL core checked that the draw's vertices lie inside it.
    pub buffer_bytes: u64,
}

impl GlesAttrib {
    pub const ZERO: GlesAttrib = GlesAttrib {
        vi_reg: 0,
        components: 0,
        format: 0,
        normalized: 0,
        stride: 0,
        offset: 0,
        buffer_gpu: 0,
        cpu: core::ptr::null(),
        cpu_bytes: 0,
        per_instance: 0,
        divisor: 0,
        buffer_bytes: 0,
    };
}

/// Sampler bindings one draw can carry per stage. Qt Quick 3D's material
/// shaders declare a dozen and more, and the descriptor block must hold one
/// slot per sampler the shader declares: the compiler places the shader's
/// uniform block after the descriptors, so a short block would have the shader
/// read image state out of its own uniforms.
pub const GLES_MAX_TEX_BINDS: usize = 16;
/// The same, for the vertex stage: the array's capacity, one layout on
/// every GPU. What a GPU takes is [`GLES_VS_TEX_UNITS`].
pub const GLES_MAX_VS_TEX_BINDS: usize = 16;
/// Texture units the vertex stage samples (GL_MAX_VERTEX_TEXTURE_IMAGE_UNITS,
/// the shader's gl_MaxVertexTextureImageUnits), per GPU. The query, the
/// shader's constant, the link's sampler-count rule and the draw's vertex
/// bindings all read this one constant, so they cannot disagree.
///
/// V3D: 16. Mesa's v3d gives every stage V3D_MAX_TEXTURE_SAMPLERS
/// (src/broadcom/common/v3d_limits.h:39, 24; v3d_screen.c:169-170
/// max_texture_samplers for each stage, the vertex stage included), and
/// the V3D backend has 16 TMU records a stage (src/v3d/backend.rs
/// MAX_UNITS), so 16. It was 8 for
/// every GPU, and dEQP-GLES2 uniform_api reported 15 cases "N vertex
/// texture units required, 8 supported" (N 9..14) on the Pi 4
/// (records/pi4/record_SW28_U1_2c87c2e4.txt).
#[cfg(feature = "gpu-v3d")]
pub const GLES_VS_TEX_UNITS: usize = 16;
/// PowerVR: 16. Mesa's pvr gives every stage 16 samplers
/// (src/imagination/vulkan/pvr_physical_device.c:634,
/// maxPerStageDescriptorSamplers), and the vertex stage's descriptor block
/// takes one slot per sampler the shader declares (`build_desc_block`).
/// Sixteen vertex samplers put descriptors and uniforms past sh255; a direct
/// read of sh256+k returned sh<k> on the AM62P (gl_test 150,
/// records/am62p/shared-size), so the online compiler reads those through
/// idx0 as pco does (`prepare::index_high_shared`). gl_test 149 vsunits
/// checks it on the board (V samplers, one colour each).
#[cfg(feature = "gpu-powervr")]
pub const GLES_VS_TEX_UNITS: usize = 16;
/// GC7000: 16, what the hardware has, from Mesa (not measured here): etnaviv
/// gives the vertex stage 16 samplers on every HALTI >= 1 core
/// (etnaviv_screen.c:821-828 `etna_determine_sampler_limits`), and the
/// i.MX8MP's GC7000UL r6204 (hwdb nxp/gc_feature_database.h, the two
/// gc7000ULN_v123 entries at :18841 and :19735) has REG_Halti5 and
/// REG_UnifiedSamplers. On such a core the two stages share one array of
/// descriptor slots, the vertex shader's samplers are 0-based and
/// VS_SAMPLER_BASE says where they start (etnaviv_texture.c:429-439
/// `etna_vs_sampler_base`: after the fragment views;
/// etnaviv_compiler_nir_emit.c:210-214). The backend does the same
/// (vivante/texture.rs `emit_textures_inner`): the vertex slots start after
/// every fragment slot, at most 16, so sixteen vertex samplers end at slot
/// 31, inside the 32-slot INVALIDATE mask and NTE_DESCRIPTOR's array.
/// Measured on the i.MX8MP: gl_test 149 with 9..16 vertex samplers beside 0
/// and 16 fragment ones, and dEQP-GLES2 uniform_api 1,267 / 1,267 on Zephyr
/// and on the Linux harness (RESULTS). It was 8 until 2026-10-01, and a
/// switch (gc_debug_vs_units16) selected 8 again until the clean-up removed
/// it.
#[cfg(feature = "gpu-vivante")]
pub const GLES_VS_TEX_UNITS: usize = 16;
/// Mali-G610: `mali::backend::VS_TEX_UNITS` (Mesa's limit, capped at the
/// GL core's 16; nothing is sampled yet).
#[cfg(feature = "gpu-mali")]
pub const GLES_VS_TEX_UNITS: usize = crate::gpu::mali::VS_TEX_UNITS;
const _: () = assert!(GLES_VS_TEX_UNITS <= GLES_MAX_VS_TEX_BINDS);

/// Whether this build's backend draws into a framebuffer with no colour
/// attachment, one whose only attachments are depth and/or stencil
/// (glmark2's shadow pass, any shadow map). Each backend declares it
/// (`DRAWS_WITHOUT_COLOUR` in its own module); the GL core only asks. Where
/// true, such a framebuffer is complete and a draw into it reaches the
/// backend with `target_gpu` 0 at the depth/stencil size and colour writes
/// off; where false, it is GL_FRAMEBUFFER_UNSUPPORTED (ES 2.0 4.4.5).
pub const DEPTH_ONLY_TARGETS: bool = {
    #[cfg(feature = "gpu-vivante")]
    {
        crate::gpu::vivante::DRAWS_WITHOUT_COLOUR
    }
    #[cfg(feature = "gpu-v3d")]
    {
        crate::gpu::v3d::DRAWS_WITHOUT_COLOUR
    }
    #[cfg(feature = "gpu-powervr")]
    {
        crate::gpu::pvr::DRAWS_WITHOUT_COLOUR
    }
    #[cfg(feature = "gpu-mali")]
    {
        crate::gpu::mali::DRAWS_WITHOUT_COLOUR
    }
};

/// Whether this build's GPU renders a framebuffer whose depth and stencil
/// attachments are different images. Each GPU declares it
/// (`SEPARATE_DEPTH_STENCIL` in its own module); where false, such a
/// framebuffer is GL_FRAMEBUFFER_UNSUPPORTED in ES 2.0 as well (ES 3.0 always
/// answers so, src/gl/framebuffer.rs `check_status`).
pub const SEPARATE_DEPTH_STENCIL: bool = {
    #[cfg(feature = "gpu-vivante")]
    {
        crate::gpu::vivante::SEPARATE_DEPTH_STENCIL
    }
    #[cfg(feature = "gpu-v3d")]
    {
        crate::gpu::v3d::SEPARATE_DEPTH_STENCIL
    }
    #[cfg(feature = "gpu-powervr")]
    {
        crate::gpu::pvr::SEPARATE_DEPTH_STENCIL
    }
    #[cfg(feature = "gpu-mali")]
    {
        crate::gpu::mali::SEPARATE_DEPTH_STENCIL
    }
};

/// Whether the fragment stage has highp floats (GLSL ES 1.00 section 4.5.4).
/// Every GPU here computes every float as IEEE binary32 in every stage, which
/// is what glGetShaderPrecisionFormat reports for GL_HIGH_FLOAT
/// (src/gl/shader.rs). The query and the online preprocessor's predefined
/// GL_FRAGMENT_PRECISION_HIGH both read this one fact, so they cannot
/// disagree; a GPU without fragment highp sets it false and gets neither.
pub const FRAGMENT_HIGHP: bool = true;

/// Colour attachments one draw may write.
pub const GLES_MAX_TARGETS: usize = 4;

/// The colour targets one draw of this build's back end writes, in
/// [`GlesDraw::targets`]: what the GL core reports as GL_MAX_DRAW_BUFFERS
/// and GL_MAX_COLOR_ATTACHMENTS, and the shader's `gl_MaxDrawBuffers`
/// ([`draw_targets`]). The GL core's arrays hold [`GLES_MAX_TARGETS`]; a
/// back end that writes fewer keeps the points past its count unnamed, so
/// nothing is advertised that it cannot draw. ES 3.0 asks for 4 (Table
/// 6.34):
///
/// - PowerVR: four in the ES 3.0 report: four end-of-tile pairs and four
///   PBE states (`PVR_RENDER_MAX_RT`, driver/src/pvr_render.h;
///   `pvr::backend::eot_four_rt`), the pixel's four output registers shared
///   by the targets (`pvr::mrt_layout`; a list past them is refused by
///   name, docs/notes/pvr-mrt4-budget.md). Three in the ES 2.0 report
///   (`report-es2`): GL_MAX_COLOR_ATTACHMENTS_NV and the three end-of-tile
///   pairs of every dEQP-GLES2 run stay as they were.
/// - GC7000: four in the ES 3.0 report: the PE has four render targets
///   (etnaviv `num_rts`) and `vivante::backend::mrt_targets` takes four,
///   drawn on the Armadillo-X2 in the i.MX8MP's place
///   (docs/notes/gc-mrt4-board-check.md; the -mrt4knob slices under
///   tools/cts/log/). Three in the ES 2.0 report (`report-es2`), as on the
///   PowerVR.
/// - V3D: four in the ES 3.0 report: the TLB takes targets 0-3 and the
///   compiler writes four (`MAX_RTS`), drawn on the reTerminal (CM4,
///   BCM2711 / V3D 4.2; docs/notes/mrt4-v3d-pvr.md section 6.2, the
///   -mrt4knob slices under tools/cts/log/). Three in the ES 2.0 report
///   (`report-es2`), as on the PowerVR.
/// - Mali-G610: four (`gpu::mali::DRAW_TARGETS`); one on an arch-7 GPU,
///   which only the bring-up knows ([`draw_targets`]).
pub const DRAW_TARGETS: usize = {
    #[cfg(feature = "gpu-vivante")]
    {
        if cfg!(feature = "report-es2") {
            3
        } else {
            4
        }
    }
    #[cfg(feature = "gpu-v3d")]
    {
        if cfg!(feature = "report-es2") {
            3
        } else {
            4
        }
    }
    #[cfg(feature = "gpu-powervr")]
    {
        if cfg!(feature = "report-es2") {
            3
        } else {
            4
        }
    }
    #[cfg(feature = "gpu-mali")]
    {
        crate::gpu::mali::DRAW_TARGETS
    }
};
const _: () = assert!(DRAW_TARGETS >= 1 && DRAW_TARGETS <= GLES_MAX_TARGETS);

/// Host tests only: a test back end that writes this many colour targets in
/// one draw stands in for [`DRAW_TARGETS`] (0: not set; at most
/// [`GLES_MAX_TARGETS`]). The host back ends draw nothing, so the test says
/// what a back end that can would.
#[cfg(feature = "host-test")]
pub static HOST_DRAW_TARGETS: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

/// A `test-knobs` build's runtime override of [`DRAW_TARGETS`] (0: not set;
/// at most [`GLES_MAX_TARGETS`]), set by a GPU's `*_debug_set_draw_targets`
/// (PowerVR: `pvr_debug_set_draw_targets`, docs/notes/mrt4-deqp-cases.md).
#[cfg(feature = "test-knobs")]
pub static KNOB_DRAW_TARGETS: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

/// The colour targets one draw of this build's back end writes:
/// [`DRAW_TARGETS`], a host test's [`HOST_DRAW_TARGETS`], or a
/// `test-knobs` build's [`KNOB_DRAW_TARGETS`] (the host stand-in wins).
pub fn draw_targets() -> usize {
    #[cfg(feature = "host-test")]
    {
        let n = HOST_DRAW_TARGETS.load(core::sync::atomic::Ordering::Relaxed) as usize;
        if n != 0 {
            return n.min(GLES_MAX_TARGETS);
        }
    }
    #[cfg(feature = "test-knobs")]
    {
        let n = KNOB_DRAW_TARGETS.load(core::sync::atomic::Ordering::Relaxed) as usize;
        if n != 0 {
            return n.min(GLES_MAX_TARGETS);
        }
    }
    DRAW_TARGETS
}

/// Occlusion query handles are 1 .. this ([`GlesDraw::occlusion_query`],
/// [`YakoglBackend::query_begin`]); a backend sizes its counter storage for
/// all of them. The GL core gives each (context, query name) its own handle.
pub const GLES_QUERY_HANDLES: u32 = 64;

/// `struct gles_draw_target`: one colour attachment of a draw.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GlesDrawTarget {
    pub gpu: u64,
    pub w: u32,
    pub h: u32,
    /// `GLES_SURF_*`.
    pub format: u8,
    /// Only `targets[0]` carries it: how many leading draw buffers the list
    /// dropped (glDrawBuffers({GL_NONE, ATT1}) is one). Target `k` takes
    /// fragment output `k + targets[0].out_shift`, and the frame's own
    /// target (`target_*`) is the first one written. 0: output `k` to
    /// target `k`, as ever.
    pub out_shift: u8,
}

impl GlesDrawTarget {
    pub const ZERO: GlesDrawTarget = GlesDrawTarget { gpu: 0, w: 0, h: 0, format: 0, out_shift: 0 };
}

/* enum gles_textype: what the shader samples the binding as. A cube map, a 2D
 * array and a 3D texture are one stack of `layers` images of width x height;
 * which of the two ways that stack is read is the backend's business:
 *
 *  - the PowerVR's shader does it. glsl2usc rewrites a samplerCube into 2D
 *    sampling of the six stacked faces and a sampler3D into a grid of slices,
 *    so the image the backend binds is simply the whole stack as one 2D
 *    texture and `type_` never comes up.
 *  - the GC7000's texture unit does it, from a descriptor that names the type,
 *    one layer's size and the stride from one layer to the next
 *    (`YakoglBackend::native_layered_textures`).
 */
pub type GlesTexType = u8;
pub const GLES_TEXTYPE_2D: GlesTexType = 0;
pub const GLES_TEXTYPE_CUBE: GlesTexType = 1;
pub const GLES_TEXTYPE_2D_ARRAY: GlesTexType = 2;
pub const GLES_TEXTYPE_3D: GlesTexType = 3;
/// The PowerVR's native cube (`gl::native_cube`, `pvr_native_cube`, default
/// off): a cube map as a Mesa-layout twiddled copy at `base_gpu`, `width` x
/// `height` a face, `bytes` six 4 KiB-aligned faces, to be described as the
/// TPU's own TEXTYPE_CUBE. The name keeps the probe's it grew from.
pub const GLES_TEXTYPE_CUBE_TWIDDLED_PROBE: GlesTexType = 4;
/// The PowerVR's native 2D array (`gl::native_array`, `pvr_native_array`,
/// default off): a 2D array as a Mesa-layout twiddled layer-major copy at
/// `base_gpu`, `width` x `height` a layer, `layers` layers of `bytes /
/// layers` each (4 KiB aligned, a full chain each), to be described as a
/// TEXTYPE_2D whose image word carries the layer count and whose image meta
/// carries the layer size and the base address (docs/es3/pvr-2darray.md).
pub const GLES_TEXTYPE_2D_ARRAY_TWIDDLED: GlesTexType = 5;
/// The PowerVR's native 3D texture (`gl::native_vol`, `pvr_native_3d`,
/// default off): a 3D texture as a Mesa-layout twiddled copy at `base_gpu`
/// (`bytes` long, `mip_levels` levels), `width` x `height` x `layers` its
/// level 0, to be described as the TPU's TEXTYPE_3D, whose image word carries
/// the depth (docs/notes/pvr-3d-native.md).
pub const GLES_TEXTYPE_3D_TWIDDLED: GlesTexType = 6;
/// A 4x colour image that keeps its samples in its own storage. Never a
/// sampled binding's type: only the question a back end's `owned_layout`
/// hook is asked for such an image's layout, its size in pixels, one layer
/// and one level (`GlesTextureBind::owned` == [`GLES_TEXBIND_OWNED_MS`]).
pub const GLES_TEXTYPE_2D_MS: GlesTexType = 7;

/// `struct gles_texture_bind`: one texture bound to a sampler binding.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq)]
pub struct GlesTextureBind {
    pub unit: u8,
    /// `GLES_TEXFMT_*`.
    pub format: u8,
    /// [`GlesTexType`].
    pub type_: u8,
    /// GL_TEXTURE_BASE_LEVEL (offset 3, what was padding).
    pub base_level: u8,
    /// Images in the stack: 6 for a cube, 1 for plain 2D.
    pub layers: u16,
    /// 1: [`min_lod`](Self::min_lod) and [`max_lod`](Self::max_lod) hold
    /// GL_TEXTURE_MIN_LOD and GL_TEXTURE_MAX_LOD; 0: GL's defaults (-1000,
    /// 1000), which a zeroed bind keeps. Offset 6, what was padding; read
    /// and written through [`lod_range`](Self::lod_range) and
    /// [`set_lod_range`](Self::set_lod_range).
    pub lod_set: u8,
    /// 1: the back end owns the storage's layout
    /// (`gl::hooks::owned_layout` answered for the texture): `base_gpu` is
    /// the start of that layout, the texels are where the back end's
    /// layout puts them, and `stride_texels` says nothing about them. 0:
    /// the GL core's linear chain, as every texture of a back end that owns
    /// none. Offset 7, what was padding. [`GLES_TEXBIND_OWNED`] (1) for an
    /// owned colour texture, [`GLES_TEXBIND_OWNED_DEPTH`] (2) for an owned
    /// depth texture, whose storage is laid out as [`GLES_TEXFMT_D24S8`]
    /// while `format` keeps the GL core's depth class (R32F).
    /// [`GLES_TEXBIND_OWNED_WINDOW_DEPTH`] (3) for the default
    /// framebuffer's depth and stencil. [`GLES_TEXBIND_OWNED_MS`] (4) for a
    /// 4x colour image that holds its samples.
    pub owned: u8,
    pub base_gpu: u64,
    pub width: u32,
    pub height: u32,
    pub stride_texels: u32,
    pub bytes: u32,
    pub linear_filter: u8,
    pub min_linear: u8,
    /// 0 no mipmaps, 1 nearest level, 2 linear between levels.
    pub mip_filter: u8,
    pub mip_levels: u8,
    /// Wrap S ([`GlesWrap`]).
    pub wrap_s: u8,
    /// Wrap T, which GL sets independently of S.
    pub wrap_t: u8,
    pub bgra: u8,
    /// GL's incomplete texture: every sample of it reads (0,0,0,1), whatever
    /// the texels hold. The backend binds its own 1x1 opaque black instead of
    /// this texture (GL ES 2.0 3.7.10; the GL core decides what is complete).
    pub incomplete: u8,
    /// 1: the GL base format has no alpha (GL_RGB, GL_LUMINANCE, GL_RED,
    /// GL_RG, the ETC RGB formats, an XRGB8888 image), so sampling must read
    /// alpha 1; the storage is RGBA8 (or BGRX), and an alpha byte nobody
    /// wrote -- a texture rendered into but never cleared -- is not 1.
    pub no_alpha: u8,
    /// The depth compare of a shadow look-up: GL_TEXTURE_COMPARE_FUNC less
    /// GL_NEVER (bit 0 less, bit 1 equal, bit 2 greater: 0 NEVER .. 7
    /// ALWAYS) under GL_COMPARE_REF_TO_TEXTURE; 16 (bit 4: no compare, the
    /// depth itself, ES 3.0.6 3.8.15.1) under GL_NONE; bit 3 set for a
    /// fixed-point depth, whose reference is clamped to [0, 1]. The sampler
    /// object's when one is bound to the unit, else the texture's. A backend
    /// whose shader reads it at run time puts it where the shader looks (the
    /// PowerVR: sampler meta word 0, descriptor dword 12).
    pub compare_op: u8,
    /// 1: a depth texture sampled as GL_OES_depth_texture says, luminance
    /// (d, d, d, 1), on the ES 2.0 surface; its R32F storage alone reads
    /// (d, 0, 0, 1), which is ES 3.0's answer ("treated as RED", ES 3.0.6
    /// 3.8.8) and is what 0 keeps. A backend repeats the red channel into
    /// green and blue.
    pub depth_luminance: u8,
    /// Wrap R ([`GlesWrap`]), the third axis of a 3D texture
    /// (GL_TEXTURE_WRAP_R, ES 3.0.6 3.8.10; the sampler object's when one
    /// is bound to the unit, else the texture's). A 2D, cube or array
    /// binding carries it too, with nothing to apply it to. It sits in what
    /// was padding, and the GL default (REPEAT) is 0.
    pub wrap_r: u8,
    /// The texels' write stamp (`src/backend.h`): new at every CPU write the
    /// GL core makes, never 0 for such a texture; 0 is "no stamp" (an
    /// EGLImage-backed texture) and is never cached by a backend.
    pub content_gen: u32,
    /// The kick that last rendered into this texture (0: never), the GL
    /// core's render-into stamp (`framebuffer::texture_target_use`, by name).
    /// A backend's derived copy of the texels compares (content_gen,
    /// target_kick) with its own: a render does not move content_gen.
    pub target_kick: u32,
    /// Non-zero for a depth texture whose rendered depth the backend samples
    /// from its own depth buffer instead of the texels: the GL object id of
    /// that depth (the [`GlesDraw::depth_id`] form, the texture's serial
    /// with bit 30). The GL core sets it only after
    /// `samples_rendered_depth` of the library answered true for this id, and then leaves
    /// the texels as they are (they are stale until a CPU read resolves
    /// them, `texture::resolve_depth`). 0: the texels are the texture
    /// (every other binding, and every backend without the answer).
    pub depth_id: u32,
    /// The storage's CPU view (null without one), for a backend that derives
    /// a copy of the texels at draw time.
    pub cpu: *const core::ffi::c_void,
    /// The texture swizzle, GL_TEXTURE_SWIZZLE_R, _G, _B, _A in that order
    /// ([`GlesSwizzle`]; ES 3.0.6 3.8.14.2): what each component of the
    /// look-up's result reads, in the texture's own base-format terms
    /// (R, G, B, A are the components the base format rule gives before any
    /// swizzle, so a GL_LUMINANCE texture's G is L and a GL_RGB texture's A
    /// is 1, whatever the storage holds). Texture state, never a sampler
    /// object's. A backend composes it with its format's own channel mapping
    /// (`no_alpha`, `depth_luminance`, an L8/A8/LA8/R8 storage read through
    /// a swizzle), as Mesa composes a view's swizzle with the format's
    /// (`util_format_compose_swizzles`). All zero is the identity.
    pub swizzle: [u8; 4],
    /// GL_TEXTURE_MIN_LOD under [`lod_set`](Self::lod_set): the sampler
    /// object's when one is bound to the unit, else the texture's (ES 3.0.6
    /// 3.8.2), in 1/[`LOD_ONE`](Self::LOD_ONE) of a level, rounded down and
    /// saturated to +-127 levels (offset 68, what was padding). A level
    /// past the 15th or a LOD below 0 clamps the same as GL's value; the
    /// PowerVR's u4.6 clamp reads the same 1/64 steps.
    pub min_lod: i16,
    /// GL_TEXTURE_MAX_LOD, as [`min_lod`](Self::min_lod) (offset 70).
    ///
    /// GL_TEXTURE_MAX_LEVEL has no field: [`mip_levels`](Self::mip_levels)
    /// counts the levels from level 0 up to it already
    /// (`gl::draw::sampling_fields`), and [`base_level`](Self::base_level)
    /// is the effective GL_TEXTURE_BASE_LEVEL. A backend that applies none
    /// of them samples from level 0 as before.
    pub max_lod: i16,
}

/// GL's texture wrap modes, one per axis. The values are GL's three modes,
/// not any hardware's; each backend maps them (the PowerVR TPU's ADDRMODE and
/// the GC7000's TEX_WRAP happen to use the same three numbers).
pub type GlesWrap = u8;
pub const GLES_WRAP_REPEAT: GlesWrap = 0;
pub const GLES_WRAP_MIRRORED_REPEAT: GlesWrap = 1;
pub const GLES_WRAP_CLAMP_TO_EDGE: GlesWrap = 2;

/// One component of [`GlesTextureBind::swizzle`]: what the component reads.
/// 0 is "itself" (the component's own channel: the identity, and what a
/// zeroed bind carries), so that a backend applies each component on its
/// own; the rest name a channel or a constant, GL_RED, GL_GREEN, GL_BLUE,
/// GL_ALPHA, GL_ZERO, GL_ONE in that order.
pub type GlesSwizzle = u8;
pub const GLES_SWIZZLE_SAME: GlesSwizzle = 0;
pub const GLES_SWIZZLE_RED: GlesSwizzle = 1;
pub const GLES_SWIZZLE_GREEN: GlesSwizzle = 2;
pub const GLES_SWIZZLE_BLUE: GlesSwizzle = 3;
pub const GLES_SWIZZLE_ALPHA: GlesSwizzle = 4;
pub const GLES_SWIZZLE_ZERO: GlesSwizzle = 5;
pub const GLES_SWIZZLE_ONE: GlesSwizzle = 6;

/// The channel (0 red .. 3 blue, 4 the constant zero, 5 the constant one)
/// component `k` (0 .. 3) of a look-up reads under swizzle `s`: the
/// identity for [`GLES_SWIZZLE_SAME`]. One function for every backend's
/// descriptor builder, so each composes the same table.
pub const fn swizzle_source(k: usize, s: GlesSwizzle) -> usize {
    match s {
        GLES_SWIZZLE_SAME => k & 3,
        GLES_SWIZZLE_RED..=GLES_SWIZZLE_ONE => (s - 1) as usize,
        _ => k & 3,
    }
}

/// The source of each lane of a two-plane RGBA32 binding's look-up under the
/// GL texture swizzle `swizzle`: a lane of the joined (R, G, B, A) value
/// 0 ..= 3, 4 the constant zero, 5 the constant one. `no_alpha` is a texture
/// with no alpha channel (GL_RGB32F/I/UI): its alpha lane reads one.
/// docs/notes/gc-128bit-swizzle.md section 4.
pub const fn wide128_lane_sources(swizzle: [GlesSwizzle; 4], no_alpha: bool) -> [u8; 4] {
    let base: [u8; 4] = [0, 1, 2, if no_alpha { 5 } else { 3 }];
    let mut out = [0u8; 4];
    let mut k = 0;
    while k < 4 {
        out[k] = match swizzle_source(k, swizzle[k]) {
            c @ 0..=3 => base[c],
            c => c as u8,
        };
        k += 1;
    }
    out
}

impl GlesTextureBind {
    pub const ZERO: GlesTextureBind = GlesTextureBind {
        unit: 0,
        format: 0,
        type_: GLES_TEXTYPE_2D,
        base_level: 0,
        layers: 0,
        base_gpu: 0,
        width: 0,
        height: 0,
        stride_texels: 0,
        bytes: 0,
        linear_filter: 0,
        min_linear: 0,
        mip_filter: 0,
        mip_levels: 0,
        wrap_s: GLES_WRAP_REPEAT,
        wrap_t: GLES_WRAP_REPEAT,
        bgra: 0,
        incomplete: 0,
        no_alpha: 0,
        compare_op: 0,
        depth_luminance: 0,
        wrap_r: GLES_WRAP_REPEAT,
        content_gen: 0,
        target_kick: 0,
        depth_id: 0,
        cpu: core::ptr::null(),
        swizzle: [GLES_SWIZZLE_SAME; 4],
        lod_set: 0,
        owned: 0,
        min_lod: 0,
        max_lod: 0,
    };

    /// One level in [`min_lod`](Self::min_lod) and
    /// [`max_lod`](Self::max_lod).
    pub const LOD_ONE: f32 = 256.0;

    /// GL_TEXTURE_MIN_LOD and GL_TEXTURE_MAX_LOD of this bind: GL's defaults
    /// (-1000, 1000) unless [`lod_set`](Self::lod_set).
    pub fn lod_range(&self) -> (f32, f32) {
        if self.lod_set == 0 {
            return (-1000.0, 1000.0);
        }
        (f32::from(self.min_lod) / Self::LOD_ONE, f32::from(self.max_lod) / Self::LOD_ONE)
    }

    /// Store GL_TEXTURE_MIN_LOD and GL_TEXTURE_MAX_LOD (any floats GL
    /// accepted): in 1/[`LOD_ONE`](Self::LOD_ONE) of a level, rounded down,
    /// saturated to +-127 levels, a NaN 0.
    pub fn set_lod_range(&mut self, min: f32, max: f32) {
        fn fixed(v: f32) -> i16 {
            if v.is_nan() {
                return 0;
            }
            /* rounded down without f32::floor, which core lacks (the
             * library is no_std): `as` truncates toward zero, so a
             * negative value with a fraction steps one further down.
             * +-127 levels is +-32512, inside i16. */
            let x = v.clamp(-127.0, 127.0) * GlesTextureBind::LOD_ONE;
            let t = x as i16;
            if f32::from(t) > x {
                t - 1
            } else {
                t
            }
        }
        (self.lod_set, self.min_lod, self.max_lod) = (1, fixed(min), fixed(max));
    }
}

/// The uniform blocks one stage of a draw can read in place
/// ([`GlesDraw::vs_ubos`]): ES 3.0's `MAX_VERTEX_UNIFORM_BLOCKS` and
/// `MAX_FRAGMENT_UNIFORM_BLOCKS`, twelve, which the GL core reports. A
/// compile whose stage declares more blocks than this is refused.
pub const GLES_MAX_STAGE_UBOS: usize = 12;

/// `struct gles_ubo`: the range bound to one uniform block of a stage whose
/// code reads the block in place from memory
/// (docs/notes/pvr-ubo-memory-load.md §9). All zero for a block with no
/// buffer bound.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GlesUbo {
    /// Device address of the bound range's first byte (the buffer's
    /// storage plus the binding's offset); 0 when the storage has none.
    pub gpu: u64,
    /// The same bytes for the CPU; null when the storage has no CPU view.
    pub cpu: *const c_void,
    /// Bytes of the bound range: the binding's size, or the buffer's from
    /// the offset for glBindBufferBase, cut at the buffer's end.
    pub bytes: u32,
    /// The block's std140 size (`ShcBlock::data_size`): every byte the code
    /// may read lies below it. A range shorter than this, or one with no
    /// device address, is read from a copy the back end makes, zero past
    /// the range.
    pub size: u32,
}

impl GlesUbo {
    pub const ZERO: GlesUbo = GlesUbo { gpu: 0, cpu: core::ptr::null(), bytes: 0, size: 0 };
}

/// `struct gles_draw`: the fully resolved draw the backend renders. Field
/// documentation lives in `src/backend.h`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct GlesDraw {
    pub target_gpu: u64,
    pub target_w: u32,
    pub target_h: u32,
    pub target_format: u8,
    pub samples: u8,
    pub do_clear: bool,
    /// How many alpha bits the colour target's GL format really has: 8 for
    /// RGBA8 and for the default surface, 4 for RGBA4, 1 for RGB5_A1 and 0
    /// for a format with no alpha at all (GL_RGB, GL_RGB565).
    ///
    /// The storage is RGBA8 whatever the format asked for, so the alpha
    /// channel is there in memory even when the format has none; GL says such
    /// a buffer reads 1 (ES 2.0 4.3.1). 0 therefore means "write 1 into the
    /// alpha channel, do not write the fragment's alpha": the PowerVR back end
    /// does it with the PBE's own swizzle (SWIZ.ONE in the alpha lane), which
    /// costs nothing and covers the clear and the draw alike.
    ///
    /// Attachment 0 only. The other attachments (`targets`) keep 8 bits;
    /// ES 2.0 has no MRT, so nothing in the suite renders an RGB format there.
    pub target_alpha_bits: u8,
    /// The colour the clear writes. When the cleared target is an integer
    /// surface ([`gles_surf_is_integer`]) the four words are NOT floats but
    /// the raw 32-bit integers glClearBuffer{i,ui}v gave, as bit patterns
    /// (`f32::from_bits`; the signed ones in two's complement); the back end
    /// narrows them to the surface (ES 3.0 4.2.3).
    pub clear_rgba: [f32; 4],
    /// The clear is an internal full-screen quad rather than the frame's
    /// background object. The background object covers the whole target and
    /// has no scissor and no write masks, so a clear that is scissored, or
    /// that must leave some stencil bits alone, cannot be one. With this set
    /// the backend draws a quad of its own -- its own geometry, vertex and
    /// fragment shader -- writing `clear_rgba` / `clear_depth` /
    /// `clear_stencil` into the pixels this draw's `scissor`, `color_write`,
    /// `depth_write` and `stencil_write_mask` allow; the `do_clear*` bits say
    /// which buffers. `index_count` is 0 and no application shader is
    /// attached, and the frame's own clear state is left alone.
    ///
    /// Not covered: a per-channel colour mask. glColorMask is lowered into
    /// the fragment shader on the PowerVR (docs/gpu-recipes/blending_recipe.md)
    /// and the backend's clear shader has no masked variant, so the quad
    /// writes every channel; the GL core keeps such a clear whole and says so
    /// once.
    pub clear_quad: bool,
    pub do_clear_depth: bool,
    pub do_clear_stencil: bool,
    pub clear_depth: f32,
    pub ds_persist: bool,
    pub ds_id: u32,
    /// Which depth buffer the draw tests and writes, for a backend that
    /// keeps depth and stencil storage per object (the GC7000's D24S8 per
    /// target, the PowerVR's split depth/stencil). 0: none (the depth test
    /// passes, ES 2.0 4.1.6). `0x8000_0000 | page` for the default
    /// framebuffer's (one per window surface, as `ds_id`). Otherwise the
    /// attached object's serial (`GlRenderbuffer::serial` /
    /// `GlTexture::serial`, below 2^30), with bit 30 set for a texture: it
    /// survives the orphan rule moving the object to another slot.
    pub depth_id: u32,
    /// Changes whenever the depth object's storage is specified again
    /// (`storage_gen`): the old contents are gone. Meaningless with id 0.
    pub depth_gen: u32,
    /// As `depth_id` for the stencil attachment; EQUAL to `depth_id` when
    /// one object provides both (a D24S8 on both points).
    pub stencil_id: u32,
    pub stencil_gen: u32,
    /// The depth/stencil storage's size (depth's, else stencil's). ES 3.0
    /// lets it differ from the colour size; the render area is the
    /// intersection.
    pub ds_w: u32,
    pub ds_h: u32,
    /// glClearBuffer(GL_COLOR, n): bit n = `targets[n]` takes the colour
    /// clear. 0: every target, as glClear.
    pub clear_target_mask: u8,

    pub prim: GlesPrim,
    pub line_width: f32,
    pub index_count: u32,
    /// The index buffer; 0 means a non-indexed sequential draw.
    pub index_buf_gpu: u64,
    /// Bytes per index (1, 2 or 4). The GL core hands over 2, or 4 for
    /// GL_UNSIGNED_INT indices on a backend that takes them
    /// (`YakoglBackend::max_index_size`); u8 indices are widened to u16. A
    /// backend reads it rather than assuming.
    pub index_size: u8,
    pub index_cpu: *const c_void,
    pub index_bytes: u32,
    pub index_count2: u32,
    pub index_buf2_gpu: u64,

    pub vs: *const ShcShader,
    pub fs: *const ShcShader,
    pub vs_usc_gpu: u64,
    pub fs_usc_gpu: u64,

    pub attribs: [GlesAttrib; 16],
    pub num_attribs: u8,
    /// ES 3.0 instanced draw: instances (0 or 1: one).
    pub instance_count: u32,
    pub vs_output_size_dwords: u32,

    pub vs_uniform_gpu: u64,
    pub vs_uniform_dwords: u16,
    pub vs_uniform_cpu: *const c_void,
    pub fs_uniform_gpu: u64,
    pub fs_uniform_dwords: u16,
    pub fs_uniform_cpu: *const c_void,

    /// Colour attachments beyond the first: a G-buffer pass writes three, and
    /// the fragment shader's outputs po0..poN go to them in order. `[0]`
    /// mirrors `target_*`; `num_targets` 0 means one.
    pub targets: [GlesDrawTarget; GLES_MAX_TARGETS],
    pub num_targets: u8,
    /// Per-target colour write masks (bit 0 R .. bit 3 A) for a backend
    /// with a write mask per render target (the V3D's COLOR_WRITE_MASKS):
    /// with `per_target_mask`, `targets[k]` writes `target_color_mask[k]`
    /// (0 for a slot that writes nothing); `[0]` is `color_mask`. Set only
    /// where the targets' masks differ (an R or RG integer texture drawn as
    /// its four-channel store writes only its format's channels); otherwise
    /// every target takes `color_mask`.
    pub per_target_mask: bool,
    pub target_color_mask: [u8; GLES_MAX_TARGETS],

    pub textures: [GlesTextureBind; GLES_MAX_TEX_BINDS],
    pub num_textures: u8,
    /// The vertex stage's own texture descriptors (Qt Quick 3D reads bone and
    /// morph-target matrices from a texture in the vertex shader).
    pub vs_textures: [GlesTextureBind; GLES_MAX_VS_TEX_BINDS],
    pub num_vs_textures: u8,

    pub viewport: [i32; 4],
    pub depth_range: [f32; 2],
    pub flip_y: bool,
    pub depth_test: bool,
    pub depth_func: GlesCmp,
    pub depth_write: bool,
    pub polygon_offset: bool,
    pub polygon_offset_factor: f32,
    pub polygon_offset_units: f32,
    /// Blending is in the FS on the PowerVR (`fs` is the variant compiled for
    /// the blend state, `fs.uses_fbfetch`) and the flag only documents it;
    /// every object is already submitted TRANSLUCENT (in order, background
    /// readable). A backend with fixed-function blending (the Vivante PE)
    /// programs the state below instead. Factors and equations are
    /// `shc_blend_factor` / `shc_blend_func`, the codes the shader variant
    /// key uses.
    pub blend: bool,
    pub blend_src_rgb: u8,
    pub blend_dst_rgb: u8,
    pub blend_src_alpha: u8,
    pub blend_dst_alpha: u8,
    pub blend_eq_rgb: u8,
    pub blend_eq_alpha: u8,
    /// glBlendColor (the CONSTANT_* factors).
    pub blend_color: [f32; 4],
    /// glColorMask: bit 0 R, 1 G, 2 B, 3 A.
    pub color_mask: u8,
    pub cull: GlesCull,
    pub scissor: bool,
    pub scissor_rect: [i32; 4],
    pub stencil: bool,
    pub front_cw: bool,
    pub stencil_func: GlesCmp,
    pub stencil_ref: u8,
    pub stencil_cmp_mask: u8,
    pub stencil_write_mask: u8,
    pub stencil_sfail: GlesStencilOp,
    pub stencil_dpfail: GlesStencilOp,
    pub stencil_dppass: GlesStencilOp,
    pub stencil_back_func: GlesCmp,
    pub stencil_back_ref: u8,
    pub stencil_back_cmp_mask: u8,
    pub stencil_back_write_mask: u8,
    pub stencil_back_sfail: GlesStencilOp,
    pub stencil_back_dpfail: GlesStencilOp,
    pub stencil_back_dppass: GlesStencilOp,
    pub clear_stencil: u8,
    pub color_write: bool,
    /// The colour channels the pending colour clear may write (glColorMask
    /// at the glClear, bit 0 R .. 3 A), meaningful when `do_clear`. Its own
    /// field because a clear fused into a draw carries its glClear's mask,
    /// not the draw's `color_mask`. 0 is "not given" and means every
    /// channel; the GL core never sends `do_clear` with an empty mask.
    pub clear_color_mask: u8,
    /// The stencil bits the pending stencil clear may change (glStencilMask
    /// at the glClear), meaningful when `do_clear_stencil`. Its own field
    /// for `clear_color_mask`'s reason: fused into a draw, the draw's
    /// `stencil_write_mask` is the draw's, not the clear's. 0 is "not given"
    /// and means `stencil_write_mask`; the GL core never sends a stencil
    /// clear with an empty mask.
    pub clear_stencil_write_mask: u8,
    /// The instance this draw is when the GL core draws an instanced draw
    /// instance by instance (a divisor past the backend's
    /// `max_instance_divisor`): gl_InstanceID's value; 0 for every other
    /// draw. A backend that cannot give it refuses such a draw by name.
    pub instance_id: u32,
    /// The samples a multisampled draw writes (bit n: sample n): the mask
    /// Mesa's state tracker makes of glSampleCoverage (st_atom_msaa.c
    /// st_update_sample_state): the first floor(value x samples) samples,
    /// inverted with GL_SAMPLE_COVERAGE_INVERT, only when GL_SAMPLE_COVERAGE
    /// is on and the target has more than one sample; 0xf otherwise. 0 is
    /// a real value (coverage 0.0: no sample written).
    pub sample_mask: u8,
    /// GL_SAMPLE_ALPHA_TO_COVERAGE is on, the target has more than one
    /// sample and draw buffer 0 is not of an integer format.
    pub alpha_to_coverage: bool,
    /// [`GlesDraw::depth_texels`] points at [`GLES_TEXFMT_Z24X8`] words
    /// instead of floats, one a texel on the same pitch. In what was
    /// padding.
    pub depth_texels_unorm24: bool,
    /// Attachment 0's row pitch in pixels when it is not
    /// `tex_pitch(target_w)`: the default surface of a window that is a view
    /// into a wider scan-out buffer (`GlContext::default_pitch`). 0: the
    /// packed pitch, every FBO and pbuffer. Read through [`draw_pitch`].
    /// Sits in what was tail padding.
    pub target_pitch: u32,
    /// The ES 3.0 occlusion query (GL_ANY_SAMPLES_PASSED[_CONSERVATIVE])
    /// that counts this draw's samples: a backend query handle
    /// (1 ..[`GLES_QUERY_HANDLES`], the one [`YakoglBackend::query_begin`]
    /// started), 0 for none. The GL core sends 0 for every clear-only draw;
    /// a clear fused into a counted draw (`do_clear`, `clear_quad`) is never
    /// counted (ES 3.0 4.2.3: a clear is not a draw), whatever path the
    /// backend clears with. Sits in what was tail padding.
    pub occlusion_query: u32,
    /// The CPU view of [`GlesDraw::target_gpu`] (the attached level, face or
    /// layer of an FBO's colour buffer, or the default surface), null when
    /// the storage has none or there is no colour target: for a backend
    /// that renders into a copy of its own and writes it back on the CPU
    /// (the GC7000's padded 4x resolve, `vivante/backend.rs` `MsSurface`).
    pub target_cpu: *mut c_void,
    /// Depth the depth plane of `depth_id` takes before this draw, or null.
    /// The CPU wrote the R32F texels of the depth texture at the depth
    /// attachment (glTexImage2D / glTexSubImage2D with data, a depth
    /// glBlitFramebuffer) since the backend's plane last matched them, so
    /// the plane is stale: a draw that tested it would see the old depth,
    /// and the next `depth_resolve` would write the old depth over the new
    /// texels. The backend writes these texels into the plane it keeps for
    /// `depth_id` (in its own layout, the reverse of its `depth_resolve`)
    /// before this draw, its clear included, reads or writes it, and keeps
    /// the plane as contents GL keeps. `ds_h` rows of
    /// [`GlesDraw::depth_texels_pitch`] floats, `ds_w` of them read, depth
    /// in [0, 1], row 0 at GL's y 0; valid for the call only. Every kick
    /// that used the plane has completed (the CPU write waited for them).
    /// The GL core sends it with each draw at that attachment until the
    /// backend records one (a refused draw sends it again with the next),
    /// then not until the CPU writes the texels again; a draw that clears
    /// the whole depth plane carries none. The texels are 24-bit words, not
    /// floats, with [`GlesDraw::depth_texels_unorm24`]. Sits after the old
    /// tail.
    pub depth_texels: *const f32,
    /// Floats a row of [`GlesDraw::depth_texels`] (at least `ds_w`).
    pub depth_texels_pitch: u32,
    /// The GL object of the frame's own colour target (`targets[0]`, the
    /// `target_*` image): `ds_object_id(rb.serial, false)` for a
    /// renderbuffer attachment, the [`GlesDraw::depth_id`] form. 0 for the
    /// window, a texture, an EGLImage renderbuffer and no colour target: the
    /// back end's own surface rule applies (docs/notes/es3-msaa-renderbuffers.md
    /// (b)5); one that keeps a surface's samples by id uses the
    /// `0x8000_0000 | page` of `target_gpu` that eglDestroySurface passes to
    /// [`attachment_gone`]. A back end keys what it keeps for the attachment,
    /// the samples of a 4x renderbuffer above all, by `(target_id,
    /// target_gen)`, never by the address: a freed `rb.mem` can come back at
    /// the same address and size. [`attachment_gone`] names the same id when
    /// the contents go.
    /// Sits in what was tail padding.
    pub target_id: u32,
    /// The storage generation of `target_id` (`GlRenderbuffer::storage_gen`,
    /// moved by every glRenderbufferStorage*): another generation is new
    /// storage whose old samples must not be loaded. 0 with `target_id` 0.
    pub target_gen: u32,
    /// `target_id` / `target_gen` of each `targets[k]` (`[0]` is
    /// `target_id`/`target_gen`; 0 for a slot with no renderbuffer, a
    /// GL_NONE draw buffer and past `num_targets`): for a back end that keeps
    /// the samples of several 4x colour attachments of one draw (the V3D).
    pub target_ids: [u32; GLES_MAX_TARGETS],
    pub target_gens: [u32; GLES_MAX_TARGETS],
    /// The ranges bound to each uniform block of the vertex and fragment
    /// stage, when that stage's code reads its blocks in place
    /// (`shaderc::block_reads_in_place`): entry `k` is block `k` of the
    /// stage's block table (`shaderc::uniform_blocks`), `num_*_ubos` of
    /// them, the table's length. 0 entries for a stage whose code reads
    /// block members from its uniform array, as every GPU but the
    /// PowerVR's and the GC7000's does; the GL core then copied the members
    /// there. A buffer
    /// whose range is here is stamped with the draw's kick
    /// (`GlBuffer::last_use`), so a write to it before the kick completes
    /// goes to fresh storage and the draw reads the bytes it was drawn
    /// with.
    pub vs_ubos: [GlesUbo; GLES_MAX_STAGE_UBOS],
    pub fs_ubos: [GlesUbo; GLES_MAX_STAGE_UBOS],
    pub num_vs_ubos: u8,
    pub num_fs_ubos: u8,
    /// [`GlesDraw::target_alpha_bits`] for each `targets[k]`: the alpha bits
    /// of the GL format attached to that draw buffer (8 for RGBA8, 4 for
    /// RGBA4, 1 for RGB5_A1, 0 for GL_RGB8 / GL_RGB565 and any other format
    /// without alpha). `[0]` is `target_alpha_bits`. 8 for
    /// a slot with nothing attached and past `num_targets`, so a back end
    /// that reads only `target_alpha_bits` sees no change. For a back end
    /// that keeps every target as four channels and must make an alpha-less
    /// target 1..3 read 1 (the V3D with four draw targets). In what was tail
    /// padding.
    pub target_alpha_bits_rt: [u8; GLES_MAX_TARGETS],
    /// Bit `k`: `targets[k]` (bit 0 the frame's own target, `target_*`) is a
    /// level, face, layer or slice of a texture whose storage layout the
    /// back end owns (`gl::hooks::owned_layout`): `gpu` is that layer's
    /// place in the owned layout, its row pitch the layout's (`target_pitch`
    /// / `target_pitches`, in pixels), and the back end renders it in its
    /// own (tiled) layout, never as linear rows; its CPU view is null. 0
    /// for every target of a back end that owns no layout. In what was tail
    /// padding.
    pub target_tiled: u8,
    /// [`GlesDraw::index_min`] and [`GlesDraw::index_max`] hold the
    /// smallest and the largest index of this indexed draw, whose indices
    /// the back end reads in place at `index_buf_gpu` (`index_cpu` null):
    /// set for a back end that asks (`gl::hooks::index_bounds`, the Mali's
    /// arch-7 path), from the GL core's per-buffer cache of them
    /// (`gl::index_bounds`, Mesa's `pan_minmax_cache`). False for every
    /// other draw: a staged one carries its indices in `index_cpu`, and a
    /// back end that does not ask is never given them. In what was padding.
    pub index_bounds_valid: bool,
    /// The CPU view of each `targets[k]`'s storage (the attached level,
    /// face or layer, as [`GlesDraw::target_cpu`] is for the frame's own
    /// target; `[0]` is `target_cpu`), null for a slot with no memory or no
    /// CPU view and past `num_targets`: for a back end that renders several
    /// targets into copies of its own and writes them back on the CPU (no
    /// back end does since the GC7000's colour targets are owned levels,
    /// issue #24). Sits after the old tail.
    pub target_cpus: [*mut c_void; GLES_MAX_TARGETS],
    /// The row pitch in pixels of each `targets[k]`'s storage where it is
    /// not the pair-padded `tex_pitch(targets[k].w)`, as
    /// [`GlesDraw::target_pitch`] is for the frame's own target (`[0]` is
    /// `target_pitch`); 0: the packed pitch, which every attachment the
    /// linear 8-RT bank draws has. The Mali back end writes each target at
    /// it. After `target_cpus`.
    pub target_pitches: [u32; GLES_MAX_TARGETS],
    /// For each `targets[k]` that [`GlesDraw::target_tiled`] names: the
    /// layers of the attached level of its texture (1 for a 2D texture, 6
    /// for a cube, the array's layers, a 3D level's slices), so the back end
    /// can find the rest of the level from `gpu` (the GC7000's second plane
    /// of a 128-bit level follows the level's layers of the first,
    /// `vivante::owned::Layout::second_plane_offset`). 0 for every other
    /// slot. After `target_pitches`.
    pub target_layers: [u32; GLES_MAX_TARGETS],
    /// The depth attachment (the stencil attachment, with no depth attached:
    /// `depth_id` 0) is a level, face or layer of a depth texture, or a
    /// renderbuffer, whose storage layout the back end owns
    /// (`gl::hooks::owned_layout`, asked as `GLES_TEXFMT_D24S8`): the GPU
    /// address of that image in the
    /// layout, which IS the depth/stencil surface the draw tests and writes,
    /// in the back end's own (D24S8, tiled) layout, at
    /// [`GlesDraw::depth_owned_pitch`]. The back end keeps no plane of its
    /// own for that object then: the GL core sends no `depth_texels` and asks
    /// no `depth_resolve` for it (the texels are the surface), and a back end
    /// that cannot draw such a surface in place refuses the draw. 0 for
    /// every other depth attachment, and on a back end that owns no layout.
    /// After `target_layers`.
    pub depth_owned_gpu: u64,
    /// The row pitch in bytes of [`GlesDraw::depth_owned_gpu`]'s image (the
    /// owned layout's for that level); 0 with it.
    pub depth_owned_pitch: u32,
    /// The smallest index of an in-place indexed draw, with
    /// [`GlesDraw::index_bounds_valid`]. After `depth_owned_pitch`.
    pub index_min: u32,
    /// The largest index of an in-place indexed draw, with
    /// [`GlesDraw::index_bounds_valid`].
    pub index_max: u32,
    /// The row pitch in pixels of [`GlesDraw::target_resolve_gpu`]'s rows;
    /// 0 with it. In what was tail padding.
    pub target_resolve_pitch: u32,
    /// The frame's own colour target is an image in linear rows that the
    /// back end cannot draw as rows beside this draw's depth or stencil
    /// image (the GC7000's pixel engine has one layout switch for colour and
    /// depth, and the owned depth image is super-tiled): `target_gpu` is
    /// then a render resource of the same size and format in the back end's
    /// own layout ([`GlesDraw::target_tiled`] bit 0, `target_pitch` its
    /// row), held by the image's owner (an EGLImage), and this is the
    /// address of the image's own rows, `target_h` rows of
    /// `target_resolve_pitch` pixels. The back end copies those rows into
    /// the resource before the first draw that does not clear it whole, and
    /// copies the resource back to them wherever it stops drawing into it
    /// (another target, the end of the kick), so the rows are current
    /// whenever the kick has completed (Mesa etnaviv's render-compatible
    /// resource, `etna_resource_get_render_compatible`). 0 for every other
    /// target, and always on a back end that owns no layout. After
    /// `target_resolve_pitch`.
    ///
    /// With [`GlesDraw::samples`] above 1 the two addresses are a 4x
    /// surface that owns its samples (issue #24; no GL path sets it yet):
    /// `target_gpu` is the image of the samples in the back end's own
    /// layout, this is the address of the rows the surface shows, reads and
    /// swaps, and `target_cpu` is the CPU view of those rows. The back end
    /// draws the samples in place, top-down (`flip_y`) or not, and averages
    /// them into the rows wherever it stops drawing into the surface
    /// (another target, the end of the kick); nothing is copied in.
    pub target_resolve_gpu: u64,
}

/// Attachment 0's row pitch in pixels: [`GlesDraw::target_pitch`], else the
/// pair-padded `tex_pitch(target_w)` every GL-core surface is stored at.
pub fn draw_pitch(d: &GlesDraw) -> u32 {
    if d.target_pitch != 0 {
        d.target_pitch
    } else {
        d.target_w.wrapping_add(1) & !1
    }
}

impl GlesDraw {
    pub const ZERO: GlesDraw = GlesDraw {
        target_gpu: 0,
        target_w: 0,
        target_h: 0,
        target_format: 0,
        target_alpha_bits: 8,
        samples: 0,
        do_clear: false,
        clear_rgba: [0.0; 4],
        clear_quad: false,
        do_clear_depth: false,
        do_clear_stencil: false,
        clear_depth: 0.0,
        ds_persist: false,
        ds_id: 0,
        depth_id: 0,
        depth_gen: 0,
        stencil_id: 0,
        stencil_gen: 0,
        ds_w: 0,
        ds_h: 0,
        clear_target_mask: 0,
        prim: 0,
        line_width: 0.0,
        index_count: 0,
        index_buf_gpu: 0,
        index_size: 0,
        index_cpu: core::ptr::null(),
        index_bytes: 0,
        index_count2: 0,
        index_buf2_gpu: 0,
        vs: core::ptr::null(),
        fs: core::ptr::null(),
        vs_usc_gpu: 0,
        fs_usc_gpu: 0,
        attribs: [GlesAttrib::ZERO; 16],
        num_attribs: 0,
        instance_count: 0,
        vs_output_size_dwords: 0,
        vs_uniform_gpu: 0,
        vs_uniform_dwords: 0,
        vs_uniform_cpu: core::ptr::null(),
        fs_uniform_gpu: 0,
        fs_uniform_dwords: 0,
        fs_uniform_cpu: core::ptr::null(),
        targets: [GlesDrawTarget::ZERO; GLES_MAX_TARGETS],
        num_targets: 0,
        per_target_mask: false,
        target_color_mask: [0; GLES_MAX_TARGETS],
        textures: [GlesTextureBind::ZERO; GLES_MAX_TEX_BINDS],
        num_textures: 0,
        vs_textures: [GlesTextureBind::ZERO; GLES_MAX_VS_TEX_BINDS],
        num_vs_textures: 0,
        viewport: [0; 4],
        depth_range: [0.0; 2],
        flip_y: false,
        depth_test: false,
        depth_func: 0,
        depth_write: false,
        polygon_offset: false,
        polygon_offset_factor: 0.0,
        polygon_offset_units: 0.0,
        blend: false,
        blend_src_rgb: 0,
        blend_dst_rgb: 0,
        blend_src_alpha: 0,
        blend_dst_alpha: 0,
        blend_eq_rgb: 0,
        blend_eq_alpha: 0,
        blend_color: [0.0; 4],
        color_mask: 0,
        cull: 0,
        scissor: false,
        scissor_rect: [0; 4],
        stencil: false,
        front_cw: false,
        stencil_func: 0,
        stencil_ref: 0,
        stencil_cmp_mask: 0,
        stencil_write_mask: 0,
        stencil_sfail: 0,
        stencil_dpfail: 0,
        stencil_dppass: 0,
        stencil_back_func: 0,
        stencil_back_ref: 0,
        stencil_back_cmp_mask: 0,
        stencil_back_write_mask: 0,
        stencil_back_sfail: 0,
        stencil_back_dpfail: 0,
        stencil_back_dppass: 0,
        clear_stencil: 0,
        color_write: false,
        clear_color_mask: 0,
        clear_stencil_write_mask: 0,
        instance_id: 0,
        sample_mask: 0xf,
        alpha_to_coverage: false,
        depth_texels_unorm24: false,
        target_pitch: 0,
        occlusion_query: 0,
        target_cpu: core::ptr::null_mut(),
        depth_texels: core::ptr::null(),
        depth_texels_pitch: 0,
        target_id: 0,
        target_gen: 0,
        target_ids: [0; GLES_MAX_TARGETS],
        target_gens: [0; GLES_MAX_TARGETS],
        vs_ubos: [GlesUbo::ZERO; GLES_MAX_STAGE_UBOS],
        fs_ubos: [GlesUbo::ZERO; GLES_MAX_STAGE_UBOS],
        num_vs_ubos: 0,
        num_fs_ubos: 0,
        target_alpha_bits_rt: [8; GLES_MAX_TARGETS],
        target_cpus: [core::ptr::null_mut(); GLES_MAX_TARGETS],
        target_pitches: [0; GLES_MAX_TARGETS],
        target_tiled: 0,
        target_layers: [0; GLES_MAX_TARGETS],
        depth_owned_gpu: 0,
        depth_owned_pitch: 0,
        index_bounds_valid: false,
        index_min: 0,
        index_max: 0,
        target_resolve_pitch: 0,
        target_resolve_gpu: 0,
    };

    /// [`GlesDraw::ZERO`] but for the texture bindings, which are most of the
    /// record's 8 KiB: a quarter of a small core's data cache, copied from
    /// as much again, at every draw. A binding at or past `num_textures`
    /// (`num_vs_textures`) means nothing, and [`GlesDraw::bind_texture`]
    /// gives one that starts from [`GlesTextureBind::ZERO`].
    pub fn reset(&mut self) {
        use core::mem::{offset_of, size_of};
        const FROM: usize = offset_of!(GlesDraw, textures);
        const TO: usize = offset_of!(GlesDraw, vs_textures) + size_of::<[GlesTextureBind; GLES_MAX_VS_TEX_BINDS]>();
        const END: usize = size_of::<GlesDraw>();
        const _: () = assert!(FROM < TO && TO <= END);
        static ZERO: GlesDrawRef = GlesDrawRef(GlesDraw::ZERO);
        let (from, to) = ((&ZERO.0 as *const GlesDraw).cast::<u8>(), (self as *mut GlesDraw).cast::<u8>());
        // SAFETY: both ranges lie in the two records, which are different
        // ones, and hold whole fields (`repr(C)`: the bindings and the count
        // between them are what is left out).
        unsafe {
            core::ptr::copy_nonoverlapping(from, to, FROM);
            core::ptr::copy_nonoverlapping(from.add(TO), to.add(TO), END - TO);
        }
        self.num_textures = 0;
    }

    /// The next binding of the vertex or the fragment stage, not filled yet;
    /// None when the stage's are taken.
    pub fn bind_texture(&mut self, vertex: bool) -> Option<&mut GlesTextureBind> {
        let (binds, n) = if vertex {
            (&mut self.vs_textures[..], &mut self.num_vs_textures)
        } else {
            (&mut self.textures[..], &mut self.num_textures)
        };
        let t = binds.get_mut(usize::from(*n))?;
        *n += 1;
        *t = GlesTextureBind::ZERO;
        Some(t)
    }
}

/// A constant draw, whose pointers are null.
struct GlesDrawRef(GlesDraw);
// SAFETY: never written, and its pointers point at nothing.
unsafe impl Sync for GlesDrawRef {}

/// `struct yakogl_backend`: the backend's entry points, one table per GPU.
#[repr(C)]
pub struct YakoglBackend {
    pub name: *const c_char,
    /// Vertex attribute source formats the backend fetches without help (a
    /// mask of [`gles_attribf_bit`]); float32 is always included.
    pub native_attrib_formats: u32,
    /// True when this GPU stores an RGBA8888 colour target as B,G,R,A.
    ///
    /// Some pixel engines have no RGBA8888 render format at all -- the
    /// GC7000's 32-bit formats are A8R8G8B8 and X8R8G8B8 -- so what they
    /// write is byte-swapped against what GL calls RGBA8888. Sampling such a
    /// target as a texture is corrected by the descriptor's own format, so
    /// the only path that sees the raw order is the one that hands the bytes
    /// to the application: glReadPixels and what is built on it.
    pub rt_rgba8888_is_bgra: bool,
    /// Non-zero when this GPU reads a mip chain laid out its own way, and the
    /// byte alignment it wants each level's base at. Zero (the default) keeps
    /// the packed layout: every level as wide as it is, one level straight
    /// after the last.
    ///
    /// A GPU that walks the chain itself needs one base address and one
    /// stride and derives the rest -- that is the PowerVR's texture image
    /// word, and the packed layout is exactly what it wants. The GC7000
    /// instead names all sixteen level addresses in its descriptor, but still
    /// carries a single LINEAR_STRIDE for the whole chain, and it fetches a
    /// level from a 64-byte boundary. So a level of its chain has to be
    /// padded to level 0's row pitch *and* start on a multiple of this, or
    /// the hardware reads one level where another was meant.
    ///
    /// Mesa does both for the same part: it pads every level of a mipmapped
    /// texture to one super-tile width, and `etnaviv_resource.c` aligns each
    /// level to ETNA_PE_ALIGNMENT with the comment "align levels to 64 bytes
    /// to be able to render to them".
    ///
    /// It costs some memory in the tail levels, which is the whole price.
    pub mip_level_align: u32,
    /// True when this GPU reads a block-compressed texture as plain raster
    /// rows of 4x4 blocks: ceil(w/4) blocks in a row, one row after the next,
    /// with the row pitch given to the hardware. False (the default) is what
    /// the PowerVR TPU walks instead -- the blocks of a power-of-two block
    /// grid in twiddled order, which needs no pitch.
    ///
    /// Mesa's etnaviv gives a compressed resource ETNA_LAYOUT_LINEAR with both
    /// paddings at 1 ("compressed textures don't use tiling, they have their
    /// own tiles"), so the GC7000 wants the raster rows and no padding at all.
    pub compressed_blocks_in_rows: bool,
    /// True when this GPU's texture unit samples a cube map, a 2D array and a
    /// 3D texture itself, given the type, one layer's size and the stride
    /// between layers. The GL core then stacks the layers plainly -- no grid
    /// of 3D slices -- and fills in `GlesTextureBind::type_`/`layers`.
    ///
    /// False (the default) is the PowerVR's arrangement, where the shader does
    /// the work and the backend only ever sees a 2D image.
    pub native_layered_textures: bool,
    /// True when this GPU's `gl_FrontFacing` has no sense of its own -- the
    /// fragment reads a raw 0.0/1.0 and the comparison against it is compiled
    /// in, so the winding is a shader variant rather than a piece of draw
    /// state. The GL core then asks the shader backend for the
    /// [`SHC_VIV_KEY_FRONT_FLIPPED`](crate::shaderc::SHC_VIV_KEY_FRONT_FLIPPED)
    /// binary whenever the effective winding is reversed, and only for shaders
    /// that read `gl_FrontFacing` at all.
    ///
    /// False (the default) is the PowerVR, where the driver writes the
    /// front-face op into a shared register at draw time
    /// (`ShcShader::fs_front_face_off1`) and one binary serves both.
    pub front_facing_shader_variant: bool,
    /// True when this GPU does not sample ETC1 itself, and the GL core
    /// decodes a `GL_ETC1_RGB8_OES` image to RGBA8 at
    /// `glCompressedTexImage2D`, as Mesa's state tracker does for a driver
    /// with no ETC1 format (`st_format.c`, `st->has_etc1`). The texture is
    /// then an RGB texture like any other, with mip levels and cube faces.
    ///
    /// False (the default) is the PowerVR and the GC7000, whose texture
    /// units read ETC1 blocks.
    pub etc1_decoded_at_upload: bool,
    pub init: Option<unsafe extern "C" fn() -> i32>,
    pub shutdown: Option<unsafe extern "C" fn()>,
    /// Record one draw into the current frame (submits a frame if it must).
    /// Returns 0 or a negative errno; see [`draw`] for the contract.
    pub draw: Option<unsafe extern "C" fn(draw: *const GlesDraw) -> i32>,
    /// Submit the current frame; does not wait for it.
    pub flush: Option<unsafe extern "C" fn() -> i32>,
    /// Wait for every submitted frame.
    pub finish: Option<unsafe extern "C" fn() -> i32>,
    /// Wait for the frame before the last submitted one, as the backend
    /// counts frames (every kick but the last; the GC7000: the kicks before
    /// its previous call). The swap's wait where the GL core has no kick of
    /// the window's previous frame for `wait_kick`: the first swap, a
    /// pbuffer, a backend without `wait_kick`.
    pub finish_previous: Option<unsafe extern "C" fn() -> i32>,
    /// The kick being recorded: the id the frame open now has, or the one
    /// the next frame will have. After a `draw` that returned 0 it names the
    /// kick holding that draw (its last part, when the backend split it): a
    /// draw that ended the open frame is in the next kick, and the GL core
    /// moves the draw's stamps there (`gl::draw::restamp_draw`).
    /// The ids wrap; their order, and the ids no kick has, are
    /// [`crate::kick_order`]'s.
    pub kick_id: Option<unsafe extern "C" fn() -> u32>,
    /// Whether kick `kick_id` (from `kick_id`) has still to complete: the
    /// kick being recorded is, from its first draw.
    pub kick_pending: Option<unsafe extern "C" fn(kick_id: u32) -> bool>,
    pub heap_base: Option<unsafe extern "C" fn(heap: GlesHeap) -> u64>,
    pub counters: Option<unsafe extern "C" fn(kicks: *mut u32, waits: *mut u32)>,
    /// Texel storage `[base_gpu, base_gpu + bytes)` is about to be released:
    /// called before the OSAL's free is scheduled (`src/backend.h`). `None`
    /// on a backend that keeps nothing for texel memory.
    pub texture_released: Option<unsafe extern "C" fn(base_gpu: u64, bytes: u64)>,
    /// `eglSwapBuffers` is posting the window surface whose colour buffer is
    /// at `surface_gpu`, before the swap's flush (`src/backend.h`): its
    /// depth/stencil are undefined afterwards (EGL 1.5 3.10.1). `None` on a
    /// backend that does nothing with it.
    pub surface_swapped: Option<unsafe extern "C" fn(surface_gpu: u64)>,
    /// `glTexImage2D` / `glTexSubImage2D` wrote the box of level `level` of
    /// the 2D texture `b` describes, after the GL core's own store (never a
    /// copy or a cube face). `src`: the caller's rows (pitch `stride` bytes:
    /// GL_UNPACK_ROW_LENGTH texels, or w, times 4, rounded up to
    /// GL_UNPACK_ALIGNMENT; valid for the call only) when those bytes are the
    /// stored texels (RGBA / UNSIGNED_BYTE, no swap); null, `stride` 0, when
    /// they were converted: the box's texels are in the storage.
    /// `prev_gen`: the stamp the texels had before this write, 0 when no copy
    /// of an earlier stamp differs from them by this box alone.
    /// `b`'s key fields (base_gpu, content_gen after this write, size, pitch,
    /// bytes, format, bgra) equal a later draw's; its sampling fields do not
    /// have to. The full contract is in `src/backend.h`. `None` on a backend
    /// that keeps nothing.
    #[allow(clippy::type_complexity)]
    pub texture_uploaded: Option<
        unsafe extern "C" fn(
            b: *const GlesTextureBind,
            level: u32,
            x: u32,
            y: u32,
            w: u32,
            h: u32,
            src: *const c_void,
            stride: u32,
            prev_gen: u32,
        ),
    >,
    /// The largest divisor an instanced draw's arrays may have to be handed
    /// over as one draw (`GlesAttrib::divisor`); 0 or 1: divisor 1 only.
    pub max_instance_divisor: u32,
    /// Wait until kick `kick_id` has completed, submitting nothing recorded
    /// after it (the kick being recorded is submitted first): 0, or a
    /// negative errno. The kick ids of every context are one sequence and
    /// the GPU runs the kicks in that order, so the kicks before it are
    /// complete too. It waits for no kick that `kick_pending(kick_id)` does
    /// not need: a later kick keeps running, whichever context recorded it.
    /// So the wait is for that kick and every kick before it, never for one
    /// after it; a kick that completed (or 0) returns 0 at once. Every
    /// backend that has it keeps this: the PowerVR (`pvr_backend_wait_kick`,
    /// by fence), the GC7000 (`gc_wait_kick`, the kick's own fence), the
    /// V3D (`v3d_wait_kick`, the outstanding job that answers to it) and the
    /// Mali (`mali_wait_kick`, the slots holding it and older kicks). The
    /// sync waits use it, the CPU's waits for one texture's kicks
    /// (`gl::texture`: a sub-image, a depth resolve), and the swap of a
    /// pipelined or EGL-double-buffered window, for the last kick of the
    /// window's previous frame. `None` keeps those waits on `finish` and the
    /// swap on `finish_previous`.
    pub wait_kick: Option<unsafe extern "C" fn(kick_id: u32) -> i32>,
    /// True when a draw never reads a texture's storage on the GPU (the
    /// backend samples CPU-made copies): a CPU write into a texture a
    /// pending kick only sampled needs no wait.
    pub samples_texel_copies: bool,
    /// The depth/stencil contents of GL object `id` are gone
    /// ([`attachment_gone`]): a backend that keeps a depth/stencil buffer for
    /// it frees that slot. `None` on a backend that keeps none.
    pub attachment_gone: Option<unsafe extern "C" fn(id: u32)>,
    /// Write the depth plane the backend keeps for GL object `id` into a
    /// depth texture's texels ([`depth_resolve`]; `src/backend.h`). `None`
    /// on a backend that keeps none or cannot read it back.
    pub depth_resolve: Option<unsafe extern "C" fn(id: u32, dst: *mut f32, w: u32, h: u32, pitch: u32) -> i32>,
    /// An occlusion query starts counting on `handle` ([`query_begin`]): reset
    /// its counter. 0, or a negative errno (no counter memory). `None`: the
    /// backend counts no samples, and glBeginQuery refuses the occlusion
    /// targets.
    pub query_begin: Option<unsafe extern "C" fn(handle: u32) -> i32>,
    /// The query counting on `handle` has ended; every draw it counts has
    /// been handed over ([`query_end`]). The backend may submit the open
    /// frame. Optional.
    pub query_end: Option<unsafe extern "C" fn(handle: u32)>,
    /// The samples (or any non-zero value when some passed) the draws
    /// counted on `handle` since its `query_begin` ([`query_result`]); every
    /// kick holding such a draw has completed. 0, or a negative errno.
    pub query_result: Option<unsafe extern "C" fn(handle: u32, samples: *mut u64) -> i32>,
    /// glGenerateMipmap on the 2D texture `b` describes, whose storage holds
    /// a chain of `levels` levels: a backend that keeps the texture's level 0
    /// as its jobs rendered it (the V3D's render image) may make the chain
    /// there itself, on the GPU, and answer 1. The GL core then filters
    /// nothing, leaves levels 1.. of its storage as they are, and calls
    /// [`YakoglBackend::return_mipmap_chain`] before it reads or writes those
    /// levels on the CPU. 0: the GL core box-filters the chain on the CPU, as
    /// without the entry. `2 + n` for n >= 1: the backend drew levels
    /// 1 ..= n into the storage and every kick of them has completed; the GL
    /// core filters the levels after n on the CPU with the GPU's own filter
    /// (one bilinear sample at each texel centre of the level above,
    /// [`MipChain::Prefix`]), and there is nothing to return. Called after
    /// every kick that rendered into the texture was handed to the backend
    /// (the backend waits for it itself) and before the texels' stamp would
    /// move. `None`: 0.
    pub generate_mipmap: Option<unsafe extern "C" fn(b: *const GlesTextureBind, levels: u32) -> i32>,
    /// The GL core is about to read or write levels 1.. of the texture `b`
    /// describes on the CPU (an upload, a copy, a CPU filter, a level above
    /// 0 attached to a framebuffer), and the last `generate_mipmap` on it
    /// answered 1: write the chain the backend made back into the storage
    /// (levels 1 .. `levels` - 1, each at the GL core's level offset and
    /// pitch for this backend's chain layout) before returning. Nothing when
    /// the backend no longer holds it (it then wrote it back already, or
    /// never had it). `None` on a backend that never answers 1.
    pub return_mipmap_chain: Option<unsafe extern "C" fn(b: *const GlesTextureBind, levels: u32)>,
    /// Non-zero when this GPU reads and writes linear images only at a row
    /// pitch that is a multiple of this many bytes, and the GL core then
    /// lays every row of storage it allocates out so: texture levels
    /// (compressed raster rows too), renderbuffers and the surfaces it owns
    /// (`gl::context::linear_pitch`). Zero (the default) keeps the
    /// pair-padded pitch, byte for byte.
    ///
    /// The Mali-G610's texture unit samples a linear image only at a row
    /// stride that is a multiple of 64 bytes (measured on the T6,
    /// 0dce654a8:tools/mali/board-ref/2026-10-19-texture), and Mesa lays out every
    /// linear image so (`pan_linear_or_tiled_row_align_req`, pan_mod.c:
    /// 741-746). Storage whose pitch its producer chose (an imported image,
    /// a native window) keeps it, and the backend refuses what it cannot
    /// read.
    pub linear_row_align: u32,
    /// True when the back end reads each draw's VS and FS uniform blocks from
    /// the host arrays only (`GlesDraw::vs_uniform_cpu`, `fs_uniform_cpu`),
    /// never from the GPU copy at `vs_uniform_gpu` / `fs_uniform_gpu`. The GL
    /// core then skips the upload of the blocks into the program's staging
    /// buffer (`staging_reserve` and the `put` calls) and still sets the
    /// addresses, `vs_uniform_dwords`, `fs_uniform_dwords` and the cpu
    /// pointers as ever. False (the default of every other back end) uploads.
    pub uniforms_host_only: bool,
    /// Write a rectangle of the depth or stencil plane the backend keeps for
    /// GL object `id` ([`ds_write`]; `src/backend.h`). `None` on a backend
    /// that keeps none or cannot be written: the GL core then refuses a
    /// glBlitFramebuffer into a depth/stencil renderbuffer.
    pub ds_write: Option<
        unsafe extern "C" fn(
            id: u32,
            plane: u32,
            src: *const c_void,
            x: u32,
            y: u32,
            w: u32,
            h: u32,
            pitch: u32,
        ) -> i32,
    >,
    /// Read the stencil plane the backend keeps for GL object `id` as bytes
    /// ([`stencil_resolve`]), as `depth_resolve` reads the depth. `None` on a
    /// backend that keeps none or cannot read it back.
    pub stencil_resolve: Option<unsafe extern "C" fn(id: u32, dst: *mut u8, w: u32, h: u32, pitch: u32) -> i32>,
    /// The largest sample count the back end can draw into and resolve for an
    /// FBO (a renderbuffer from `glRenderbufferStorageMultisample`). 0 means
    /// multisample FBOs are off, and the GL core then keeps its
    /// single-sample behaviour. PowerVR, V3D 4.2, GC7000UL and Mali say 4
    /// only with the cargo feature `msaa-fbo` (0 without it); V3D 7.1
    /// (`table71.rs`) stays 0. The GL core reads it for `GL_MAX_SAMPLES`,
    /// the stored samples of `glRenderbufferStorageMultisample` and the
    /// sample counts of `glGetInternalformativ` (`src/gl/msaa.rs`). The C
    /// mirror is `max_samples` in `src/backend.h` (offset 232, checked by
    /// `src/abi_layout.rs`). See `docs/notes/es3-msaa-renderbuffers.md`.
    pub max_samples: u32,
    /// The widest index, in bytes, this GPU reads from memory in an indexed
    /// draw. 4: its vertex fetch takes 32-bit indices, so the GL core hands
    /// GL_UNSIGNED_INT indices over as they are (`GlesDraw::index_size` 4,
    /// an element buffer read in place) and reports GL_MAX_ELEMENT_INDEX
    /// 2^24 - 1. 0 or 2 (the default): 16-bit indices only. The GL core then
    /// narrows 32-bit indices to u16, refuses a draw with an index above
    /// 0xffff (counted by [`note_draw_refused`], no GL error) and reports
    /// GL_MAX_ELEMENT_INDEX 0xffff, below ES 3.0's minimum of 2^24 - 1 (a
    /// known gap of such a back end, not hidden). 8-bit indices are widened
    /// to u16 on every back end. Each back end sets 4 only for a vertex
    /// fetch checked against Mesa or the hardware documentation (the
    /// comment at its table names the source). [`max_element_index`] reads
    /// it.
    pub max_index_size: u32,
}

// SAFETY: the table is immutable; `name` points at a static string.
unsafe impl Sync for YakoglBackend {}

#[cfg(not(feature = "host-test"))]
extern "C" {
    /// The GPU backend of this build (`extern const struct yakogl_backend
    /// *g_backend;`): the one the GPU feature selected, exactly one per build
    /// as in the C (`-DYAKOGL_GPU_VIVANTE`). The library defines it
    /// (`yakogl::backend::g_backend`, src/backend.rs), where the GPU's table
    /// is; this crate reads it.
    pub static mut g_backend: *const YakoglBackend;
}

/// Host test builds (`host-test`) start without a backend: the PowerVR table
/// would pull the driver's C command generators into every test binary. A test
/// installs its own table (`testutil::TestGl` installs a recording mock).
#[cfg(feature = "host-test")]
#[no_mangle]
pub static mut g_backend: *const YakoglBackend = core::ptr::null();

#[inline]
fn table() -> Option<&'static YakoglBackend> {
    // SAFETY: g_backend is null or points at a static table.
    unsafe { g_backend.as_ref() }
}

/* The core's view of the backend (the yakogl_* inlines of backend.h). Every
 * required entry is present in a well-formed table; a missing one reports
 * -ENODEV rather than crashing. */

pub fn init() -> i32 {
    // SAFETY: table entries are valid functions of the documented signature.
    table().and_then(|t| t.init).map_or(-crate::util::ENODEV, |f| unsafe { f() })
}

pub fn shutdown() {
    if let Some(f) = table().and_then(|t| t.shutdown) {
        // SAFETY: as above.
        unsafe { f() }
    }
}

/// `E2BIG`: a draw the backend cannot encode at its size (see [`draw`]).
pub const E2BIG: i32 = 7;

/// Hand one resolved draw to the backend.
///
/// The return contract (every backend implements it; the core maps it):
///
/// | value | meaning | the core |
/// |---|---|---|
/// | `0` | recorded (with `index_count == 0`: the clear was recorded) | nothing |
/// | `-ENOMEM` | not recorded: GPU memory ran out -- the draw does not fit an empty frame (staged arrays or indices larger than the backend's per-frame arenas), or allocating its sequential index buffer failed, or it tests or clears a depth/stencil attachment whose buffer could not be allocated (or whose contents were lost that way and no clear has covered since) | `GL_OUT_OF_MEMORY` |
/// | `-E2BIG` | not recorded: the draw is larger than the backend can encode (PowerVR: a non-indexed draw of more than 65535 vertices as a fan, a line loop, or with a vertex shader that reads gl_VertexID) | `GL_OUT_OF_MEMORY` |
/// | `-EINVAL` | not recorded: a malformed or unsupported table (no target, no linked shaders, 0 or more than 16 attributes, a non-float attribute, staged indices shorter than `index_count`, a program the command generators reject) -- a core bug or an unsupported feature, not an application error | `GL_OUT_OF_MEMORY` (see below) |
/// | `-ENOTSUP` | not recorded: the GL state is legal but the backend cannot render it yet (V3D: alpha-to-coverage); the backend's log names the cause -- a backend gap, not a core bug and not an application error | `GL_INVALID_OPERATION` (see below) |
/// | `-ENODEV` | no backend, or not initialised | `GL_OUT_OF_MEMORY` |
/// | any other negative value (`-EIO`, `-ETIMEDOUT`, a platform submit error) | a frame the draw had to submit first could not be submitted or waited for, or the backend's memory has no CPU mapping; the draw was not recorded (a frame that failed to submit is dropped: the next draw starts a new one) | `GL_OUT_OF_MEMORY` |
///
/// What the value means is fixed above; how the core reacts is the core's
/// choice. `gl::draw` treats every negative value alike (one log line and
/// `GL_OUT_OF_MEMORY`, the only error ES 3.0 offers for "the draw was
/// lost") except `-ENOTSUP`, which it reports as `GL_INVALID_OPERATION`:
/// a harness treats `GL_OUT_OF_MEMORY` as fatal and ends its run (dEQP's
/// ResourceError), while a backend gap should fail one case and let the run
/// go on. Either way a backend must return a negative value only for a draw
/// it did not record.
///
/// A draw the backend splits (a sequential draw of more than 65535 vertices
/// is recorded in pieces) can fail after some pieces were recorded: the
/// error is returned and those pieces stay in the frame. A draw that does
/// not fit the open frame is never an error: the backend submits the frame
/// and records the draw into the next one (that kick loads the colour back).
/// The return value is never positive.
pub fn draw(d: &GlesDraw) -> i32 {
    // SAFETY: `d` is a valid reference for the call.
    table().and_then(|t| t.draw).map_or(-crate::util::ENODEV, |f| unsafe { f(d) })
}

/// How many times the backend reported that submitted GPU work did not
/// complete: a flush that could not submit, or a wait that timed out, hit a
/// bus error, or found its kick thrown away by a GPU reset. Sticky: it only
/// grows, so a sample reads it once at the end and knows whether any picture
/// in the run was never drawn. [`yakogl_gpu_work_lost`] is the C view.
///
/// It exists because the loss used to be silent at the GL layer: the GC7000
/// driver resets the GPU after a fence timeout and says so (-ECANCELED), and
/// glReadPixels ignored that and read a target the lost kick never drew --
/// a plausible wrong picture with no error anywhere (color_clear on the
/// i.MX8MP, 2026-09-24). ES 2.0/3.0 have no error code for it
/// (GL_CONTEXT_LOST is robustness / ES 3.2), so none is invented: the data
/// is withheld, this counts, and the first loss is logged.
static GPU_WORK_LOST: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// Count a backend failure that lost GPU work; log the first one. A
/// backend calls it for a loss no core wrapper sees (a draw that could not
/// have its memory back from the GPU).
pub fn note_work_lost(what: &str, rc: i32) {
    let before = GPU_WORK_LOST.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    if before == 0 {
        glog!(
            "yakogl: GPU work lost: backend {} returned {}; results that depended on it are \
             withheld (yakogl_gpu_work_lost counts every loss)",
            what,
            rc
        );
    }
}

/// See [`GPU_WORK_LOST`].
pub fn gpu_work_lost() -> u32 {
    GPU_WORK_LOST.load(core::sync::atomic::Ordering::Relaxed)
}

/// C view of [`gpu_work_lost`]: how many times submitted GPU work did not
/// complete in this process. A sample reads it at the end of a run; non-zero
/// means some result it read may be of a picture that was never drawn.
#[no_mangle]
pub extern "C" fn yakogl_gpu_work_lost() -> u32 {
    gpu_work_lost()
}

/// Draws the GL core refused because it could not draw them as asked: an
/// internal program the draw needs (a blend variant, the GC7000's
/// front-face twin) does not exist, build, link or fit. Drawn with the
/// plain program instead they would be a picture of another state (the
/// PowerVR's subtract variants never built and fragment_ops drew them as
/// replaces, 2026-09-24). ES has no error for it, so none is invented:
/// counted, every one, and each cause logged when it first happens.
/// [`yakogl_draws_refused`] is the C view; read it as a difference (it
/// wraps at 2^32).
static DRAWS_REFUSED: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// Count a refused draw; log it the first time a draw is refused.
pub fn note_draw_refused(why: &str, key: u32) {
    let before = DRAWS_REFUSED.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    if before == 0 {
        glog!("yakogl: a draw was refused: {} (key 0x{:x}); yakogl_draws_refused counts every one", why, key);
    }
}

/// See [`DRAWS_REFUSED`].
pub fn draws_refused() -> u32 {
    DRAWS_REFUSED.load(core::sync::atomic::Ordering::Relaxed)
}

/// C view of [`draws_refused`]: how many draws the GL core refused in this
/// process because an internal program they need could not be had.
#[no_mangle]
pub extern "C" fn yakogl_draws_refused() -> u32 {
    draws_refused()
}

/// A backend entry point's result, counted when it lost work. No backend at
/// all (-ENODEV from the wrappers below) submitted nothing, so lost nothing.
fn counted(what: &str, rc: Option<i32>) -> i32 {
    match rc {
        None => -crate::util::ENODEV,
        Some(0) => 0,
        Some(rc) => {
            note_work_lost(what, rc);
            rc
        }
    }
}

pub fn flush() -> i32 {
    // SAFETY: as above.
    counted("flush", table().and_then(|t| t.flush).map(|f| unsafe { f() }))
}

/// Wait for every submitted kick. Non-zero means some of that work did not
/// complete: the caller must not read or hand out anything it produced (see
/// [`GPU_WORK_LOST`]).
pub fn finish() -> i32 {
    // SAFETY: as above.
    counted("finish", table().and_then(|t| t.finish).map(|f| unsafe { f() }))
}

pub fn finish_previous() -> i32 {
    // SAFETY: as above.
    counted("finish_previous", table().and_then(|t| t.finish_previous).map(|f| unsafe { f() }))
}

pub fn kick_id() -> u32 {
    // SAFETY: as above.
    table().and_then(|t| t.kick_id).map_or(0, |f| unsafe { f() })
}

pub fn kick_pending(id: u32) -> bool {
    // SAFETY: as above.
    table().and_then(|t| t.kick_pending).is_some_and(|f| unsafe { f(id) })
}

/// The vertex attribute source formats the backend fetches without help
/// (a mask of [`gles_attribf_bit`]); none when there is no backend.
pub fn native_attrib_formats() -> u32 {
    // SAFETY: as above.
    table().map_or(0, |t| t.native_attrib_formats)
}

/// True when the backend copies a draw's staged arrays and indices from their
/// CPU view and its GPU never reads them ([`GLES_ATTRIBF_STAGED_ON_HEAP`]).
pub fn staged_on_heap() -> bool {
    native_attrib_formats() & gles_attribf_bit(GLES_ATTRIBF_STAGED_ON_HEAP) != 0
}

/// True when the backend's pixel engine stores an RGBA8888 colour target as
/// B,G,R,A (`YakoglBackend::rt_rgba8888_is_bgra`).
pub fn rt_rgba8888_is_bgra() -> bool {
    // SAFETY: as above.
    table().is_some_and(|t| t.rt_rgba8888_is_bgra)
}

/// The byte alignment the backend wants each mip level's base at, and with it
/// one row pitch for the whole chain; 0 for the packed layout
/// (`YakoglBackend::mip_level_align`).
pub fn mip_level_align() -> u32 {
    // SAFETY: as above.
    table().map_or(0, |t| t.mip_level_align)
}

/// The byte multiple the backend wants every linear row pitch at; 0 for the
/// pair-padded pitch (`YakoglBackend::linear_row_align`).
pub fn linear_row_align() -> u32 {
    // SAFETY: as above.
    table().map_or(0, |t| t.linear_row_align)
}

/// True when the backend reads uniform blocks from the host arrays only
/// (`YakoglBackend::uniforms_host_only`): the GL core then skips the upload.
pub fn uniforms_host_only() -> bool {
    table().is_some_and(|t| t.uniforms_host_only)
}

/// True when the backend reads a block-compressed texture as raster rows of
/// blocks (`YakoglBackend::compressed_blocks_in_rows`).
pub fn compressed_blocks_in_rows() -> bool {
    // SAFETY: as above.
    table().is_some_and(|t| t.compressed_blocks_in_rows)
}

/// True when the backend's texture unit walks a layered texture itself
/// (`YakoglBackend::native_layered_textures`).
pub fn native_layered_textures() -> bool {
    // SAFETY: as above.
    table().is_some_and(|t| t.native_layered_textures)
}

/// True when the backend needs a separate binary per front-face winding
/// (`YakoglBackend::front_facing_shader_variant`).
pub fn front_facing_shader_variant() -> bool {
    // SAFETY: as above.
    table().is_some_and(|t| t.front_facing_shader_variant)
}

/// True when the GL core decodes ETC1 images at upload
/// The largest divisor an instanced draw's arrays may have to be handed over
/// as one draw (`YakoglBackend::max_instance_divisor`, 0 read as 1).
pub fn max_instance_divisor() -> u32 {
    table().map_or(1, |t| t.max_instance_divisor.max(1))
}

/// Whether the backend reads 32-bit indices from memory
/// (`YakoglBackend::max_index_size` 4). False with no backend.
pub fn takes_u32_indices() -> bool {
    table().is_some_and(|t| t.max_index_size >= 4)
}

/// GL_MAX_ELEMENT_INDEX: the largest index a draw may use on this backend.
/// 2^24 - 1 (ES 3.0's minimum, table 6.28) where the backend takes 32-bit
/// indices; 0xffff where it takes u16 only, since the GL core narrows every
/// index to u16 for it (`YakoglBackend::max_index_size`).
pub fn max_element_index() -> u32 {
    if takes_u32_indices() {
        0xFF_FFFF
    } else {
        0xFFFF
    }
}

/// Wait for kick `kick_id` (`YakoglBackend::wait_kick`): that kick, and so
/// the kicks submitted before it (the GPU runs them in order), never a kick
/// after it; the kick being recorded is submitted first. `None` when the
/// backend has no such wait, and the caller then finishes.
pub fn wait_kick(kick_id: u32) -> Option<i32> {
    // SAFETY: the backend's own entry point.
    table().and_then(|t| t.wait_kick).map(|f| counted("wait_kick", Some(unsafe { f(kick_id) })))
}

/// (`YakoglBackend::samples_texel_copies`).
pub fn samples_texel_copies() -> bool {
    table().is_some_and(|t| t.samples_texel_copies)
}

/// (`YakoglBackend::etc1_decoded_at_upload`).
pub fn etc1_decoded_at_upload() -> bool {
    // SAFETY: as above.
    table().is_some_and(|t| t.etc1_decoded_at_upload)
}

/// Tell the backend that texel storage is about to be released (see
/// [`YakoglBackend::texture_released`]); nothing when it keeps nothing.
pub fn texture_released(base_gpu: u64, bytes: u64) {
    if let Some(f) = table().and_then(|t| t.texture_released) {
        // SAFETY: a static table's entry, called with plain values.
        unsafe { f(base_gpu, bytes) }
    }
}

/// Tell the backend that the depth/stencil contents of the GL object `id`
/// are gone, so the slot it keeps for them is free
/// ([`YakoglBackend::attachment_gone`], `src/core/ds_retention.rs`). `id` is in
/// the form of [`GlesDraw::depth_id`]: a renderbuffer's serial, a texture's
/// serial with bit 30, or `0x8000_0000 | page` for a window surface's own
/// depth/stencil. The GL core calls it when the object is freed (deleted
/// and held by no framebuffer, or its share group's last context went),
/// when its storage is specified again (its old contents are undefined),
/// and when a surface is destroyed. A backend never learns this any other
/// way, and keeps a buffer that holds contents until it does: ES 2.0 4.4.3
/// keeps a renderbuffer's image across framebuffer switches.
///
/// The same id names a colour renderbuffer ([`GlesDraw::target_id`]): what
/// the backend keeps for it, the samples of a 4x renderbuffer, goes too
/// (docs/notes/es3-msaa-renderbuffers.md (b)6). For a multisample
/// renderbuffer the GL core also calls it on a whole-attachment
/// glInvalidateFramebuffer (not glInvalidateSubFramebuffer).
pub fn attachment_gone(id: u32) {
    if let Some(f) = table().and_then(|t| t.attachment_gone) {
        // SAFETY: a static table's entry, called with a plain value.
        unsafe { f(id) }
    }
}

/// Write the depth the backend keeps for GL object `id` (the
/// [`GlesDraw::depth_id`] form: a depth texture's serial with bit 30) into
/// `w` x `h` floats at `dst`, `pitch` floats a row: the depth in [0, 1] as
/// the texture's R32F texels hold it
/// ([`YakoglBackend::depth_resolve`]). The GL core calls it when a draw is
/// about to sample a depth texture, or the CPU is about to write one, after
/// a kick rendered into it; every kick that did has completed. 0: written;
/// 1: the backend holds nothing for it (never written, or undefined), and
/// the texels are left as they are; a negative errno otherwise. A backend
/// without the entry answers 1.
///
/// # Safety
/// `dst` holds `h` rows of `pitch` floats, `w <= pitch`.
pub unsafe fn depth_resolve(id: u32, dst: *mut f32, w: u32, h: u32, pitch: u32) -> i32 {
    match table().and_then(|t| t.depth_resolve) {
        // SAFETY: a static table's entry; the caller's contract covers `dst`.
        Some(f) => unsafe { f(id, dst, w, h, pitch) },
        None => 1,
    }
}

/// The depth plane of [`ds_write`].
pub const DS_PLANE_DEPTH: u32 = 0;
/// The stencil plane of [`ds_write`].
pub const DS_PLANE_STENCIL: u32 = 1;

/// Whether the backend can write a depth/stencil plane ([`ds_write`]).
pub fn can_ds_write() -> bool {
    table().is_some_and(|t| t.ds_write.is_some())
}

/// Whether the backend can read a stencil plane ([`stencil_resolve`]).
pub fn can_stencil_resolve() -> bool {
    table().is_some_and(|t| t.stencil_resolve.is_some())
}

/// Write the `w` x `h` rectangle at (`x`, `y`) of plane `plane`
/// ([`DS_PLANE_DEPTH`]: f32 depth in [0, 1]; [`DS_PLANE_STENCIL`]: u8) of GL
/// object `id` (the [`GlesDraw::depth_id`] form) from `src`, `pitch` elements
/// a row, rows top-down in the layout [`depth_resolve`] and
/// [`stencil_resolve`] read (`YakoglBackend::ds_write`). Every kick that
/// touched the object has completed. 0: written; 1: the backend holds nothing
/// for the plane (or has no entry) and nothing was written; a negative errno
/// otherwise. An empty rectangle (`w` or `h` 0) writes nothing and answers 0
/// only when a write could be made: the GL core asks before it copies, and
/// refuses a blit whose destination answers otherwise.
///
/// # Safety
/// `src` holds `h` rows of `pitch` elements of the plane's type, `w <= pitch`.
#[allow(clippy::too_many_arguments)]
pub unsafe fn ds_write(id: u32, plane: u32, src: *const c_void, x: u32, y: u32, w: u32, h: u32, pitch: u32) -> i32 {
    match table().and_then(|t| t.ds_write) {
        // SAFETY: a static table's entry; the caller's contract covers `src`.
        Some(f) => unsafe { f(id, plane, src, x, y, w, h, pitch) },
        None => 1,
    }
}

/// Write the stencil plane the backend keeps for GL object `id` into `w` x
/// `h` bytes at `dst`, `pitch` bytes a row (`YakoglBackend::stencil_resolve`);
/// the return codes of [`depth_resolve`].
///
/// # Safety
/// `dst` holds `h` rows of `pitch` bytes, `w <= pitch`.
pub unsafe fn stencil_resolve(id: u32, dst: *mut u8, w: u32, h: u32, pitch: u32) -> i32 {
    match table().and_then(|t| t.stencil_resolve) {
        // SAFETY: a static table's entry; the caller's contract covers `dst`.
        Some(f) => unsafe { f(id, dst, w, h, pitch) },
        None => 1,
    }
}

/// Tell the backend that `eglSwapBuffers` is posting the surface at
/// `surface_gpu` (see [`YakoglBackend::surface_swapped`]).
pub fn surface_swapped(surface_gpu: u64) {
    if let Some(f) = table().and_then(|t| t.surface_swapped) {
        // SAFETY: a static table's entry, called with a plain value.
        unsafe { f(surface_gpu) }
    }
}

/// Tell the backend that an upload wrote a box of a level (see
/// [`YakoglBackend::texture_uploaded`]).
///
/// # Safety
/// `src` is null or holds h rows of `stride` bytes, w texels each, for the
/// call.
#[allow(clippy::too_many_arguments)]
pub unsafe fn texture_uploaded(
    b: &GlesTextureBind,
    level: u32,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    src: *const c_void,
    stride: u32,
    prev_gen: u32,
) {
    if let Some(f) = table().and_then(|t| t.texture_uploaded) {
        // SAFETY: a static table's entry; `b` is live for the call and `src`
        // is null or holds h rows of `stride` bytes (the caller's contract).
        unsafe { f(b, level, x, y, w, h, src, stride, prev_gen) }
    }
}

pub fn heap_base(heap: GlesHeap) -> u64 {
    // SAFETY: as above.
    table().and_then(|t| t.heap_base).map_or(0, |f| unsafe { f(heap) })
}

/// Whether the backend counts occlusion samples ([`YakoglBackend::query_begin`]).
pub fn counts_occlusion() -> bool {
    table().is_some_and(|t| t.query_begin.is_some())
}

/// Start an occlusion query on `handle` (1 ..[`GLES_QUERY_HANDLES`]): the
/// backend resets the counter. The caller has made sure that every kick
/// that counted on `handle` before has completed. -ENODEV when the backend
/// counts nothing.
pub fn query_begin(handle: u32) -> i32 {
    // SAFETY: a static table's entry, called with a plain value.
    table().and_then(|t| t.query_begin).map_or(-crate::util::ENODEV, |f| unsafe { f(handle) })
}

/// The query on `handle` has ended (the backend may submit the open frame).
pub fn query_end(handle: u32) {
    if let Some(f) = table().and_then(|t| t.query_end) {
        // SAFETY: a static table's entry, called with a plain value.
        unsafe { f(handle) }
    }
}

/// The samples counted on `handle` since its [`query_begin`]; every kick
/// that counted on it has completed. `Err` with the backend's errno.
pub fn query_result(handle: u32) -> Result<u64, i32> {
    let Some(f) = table().and_then(|t| t.query_result) else {
        return Err(-crate::util::ENODEV);
    };
    let mut n = 0u64;
    // SAFETY: a static table's entry; `n` is a live u64 for the call.
    match unsafe { f(handle, &mut n) } {
        0 => Ok(n),
        rc => Err(rc),
    }
}

/// Ask the backend to make the mip chain of the 2D texture `b` describes
/// itself, `levels` levels, from the level 0 its jobs rendered
/// ([`YakoglBackend::generate_mipmap`]): what of the chain the backend made.
pub fn generate_mipmap(b: &GlesTextureBind, levels: u32) -> MipChain {
    match table().and_then(|t| t.generate_mipmap) {
        // SAFETY: a static table's entry; `b` is live for the call.
        Some(f) => MipChain::from_answer(unsafe { f(b, levels) }, levels),
        None => MipChain::None,
    }
}

/// What [`generate_mipmap`] left to the GL core.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MipChain {
    /// Nothing made: the GL core filters the chain (the default, a backend
    /// without the entry, and every answer it does not know).
    None,
    /// The whole chain is the backend's until [`return_mipmap_chain`].
    Whole,
    /// Levels 1 ..= n are in the storage, complete, with no kick of them in
    /// flight; the GL core filters from level n + 1 with the GPU's filter.
    Prefix(u32),
}

impl MipChain {
    /// The entry's answer for a chain of `levels` levels: 1 is `Whole`,
    /// `2 + n` a prefix of n levels (n = `levels` - 1 leaves the GL core
    /// nothing to filter); 0, a negative answer, n = 0 or n past the chain
    /// is `None`.
    #[doc(hidden)]
    pub fn from_answer(answer: i32, levels: u32) -> Self {
        match answer {
            1 => MipChain::Whole,
            a if a >= 3 && ((a - 2) as u32) < levels => MipChain::Prefix((a - 2) as u32),
            _ => MipChain::None,
        }
    }
}

/// The GL core is about to read or write levels 1.. of the texture `b`
/// describes on the CPU: have the backend write the chain it made back into
/// the storage first ([`YakoglBackend::return_mipmap_chain`]).
pub fn return_mipmap_chain(b: &GlesTextureBind, levels: u32) {
    if let Some(f) = table().and_then(|t| t.return_mipmap_chain) {
        // SAFETY: a static table's entry; `b` is live for the call.
        unsafe { f(b, levels) }
    }
}

#[cfg(test)]
mod draw_reset_tests {
    use super::*;

    /// A draw that was filled is an empty one again, whatever the record
    /// held, and a binding taken from it is a fresh one.
    #[test]
    fn a_reset_draw_is_empty() {
        // SAFETY: every field of the record is an integer, a float, a bool
        // or a pointer, for which 1 in each byte is a value.
        let mut d: GlesDraw = unsafe { core::mem::transmute([1u8; core::mem::size_of::<GlesDraw>()]) };
        d.reset();
        assert_eq!((d.num_textures, d.num_vs_textures), (0, 0));
        let z = GlesDraw::ZERO;
        for vertex in [false, true] {
            let all = if vertex { GLES_MAX_VS_TEX_BINDS } else { GLES_MAX_TEX_BINDS };
            for _ in 0..all {
                let t = *d.bind_texture(vertex).expect("a binding");
                assert_eq!((t.swizzle, t.wrap_r, t.depth_id), ([GLES_SWIZZLE_SAME; 4], GLES_WRAP_REPEAT, 0));
                assert_eq!((t.base_gpu, t.incomplete, t.owned), (0, 0, 0));
            }
            assert!(d.bind_texture(vertex).is_none());
        }
        /* the first and the last fields, and the ones next to the bindings */
        assert_eq!((d.target_gpu, d.target_alpha_bits, d.sample_mask), (z.target_gpu, 8, 0xf));
        assert_eq!((d.per_target_mask, d.target_color_mask), (z.per_target_mask, z.target_color_mask));
        assert_eq!((d.viewport, d.index_min, d.index_max), (z.viewport, z.index_min, z.index_max));
    }
}

#[cfg(test)]
mod wide128_lane_tests {
    use super::*;

    #[test]
    fn wide128_lane_sources_cases() {
        let same = [GLES_SWIZZLE_SAME; 4];
        assert_eq!(wide128_lane_sources(same, false), [0, 1, 2, 3]);
        let rgba = [GLES_SWIZZLE_RED, GLES_SWIZZLE_GREEN, GLES_SWIZZLE_BLUE, GLES_SWIZZLE_ALPHA];
        assert_eq!(wide128_lane_sources(rgba, false), [0, 1, 2, 3]);
        let bgra = [GLES_SWIZZLE_BLUE, GLES_SWIZZLE_GREEN, GLES_SWIZZLE_RED, GLES_SWIZZLE_ALPHA];
        assert_eq!(wide128_lane_sources(bgra, false), [2, 1, 0, 3]);
        let zozo = [GLES_SWIZZLE_ZERO, GLES_SWIZZLE_ONE, GLES_SWIZZLE_ZERO, GLES_SWIZZLE_ONE];
        assert_eq!(wide128_lane_sources(zozo, false), [4, 5, 4, 5]);
        assert_eq!(wide128_lane_sources(same, true), [0, 1, 2, 5]);
        assert_eq!(wide128_lane_sources([GLES_SWIZZLE_ALPHA; 4], true), [5, 5, 5, 5]);
    }
}
