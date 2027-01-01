// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The V3D 7.1 table's fill: a GL-shaped frame and its draws into the
//! descriptors of the C job builder `driver/src/v3d/v3d_job71.{c,h}`
//! (`ffi71::V3dJob71Target`, `V3dJob71Draw` with its state and programs,
//! `V3dJob71Clear`), or a named [`Refusal`] (roadmap P9; the Pi 5's V3D
//! 7.1.10; docs/notes/v3d71-gl-table.md sections 4 to 6).
//!
//! Pure: no FFI call, no feature cfg, no `crate::` path; nothing hooks it
//! into `src/v3d/mod.rs` yet (backend71 does that). The siblings are reached
//! as `super::{admit71, attr71, clearplan71, draw71, ffi71, prim71,
//! record71, rt71, uniform71, zskeep71}` (and admit71's own `format71`,
//! `ident71`, `limits71`): the same names when a test includes them with
//! `#[path]` at its crate root (tests/v3d71_fill.rs).
//!
//! # What it does
//!
//! [`fill_each`] takes what the GL core holds between two flushes of one
//! framebuffer: the framebuffer ([`Framebuffer`]: size, colour attachments,
//! the depth/stencil attachment), what its buffers hold ([`History`]), and
//! the operations in GL order ([`Op`]: `glClear` requests and draws). It
//! hands its sink one [`JobView`] per job the builder is to run (a flush is
//! one job unless a whole clear follows queued draws: clearplan71's
//! `new_job`), each with the history the next flush starts from. A job's
//! draws ([`DrawView`]) are written to a scratch the caller lends and
//! borrow the programs' uniform lists and the draws' GL uniform blocks; no
//! allocation is made (docs/notes/v3d71-nostd.md, item N5). A job with
//! more draws than the scratch has slots ends the fill with
//! [`FillEach::Full`]. [`Walk`] is the same fill for a caller that takes the
//! jobs one at a time (the table's flush, src/v3d/table71.rs). Under
//! host-test, [`fill`] collects the same jobs as owned [`FilledJob`]s. Every
//! decision is a merged module's:
//!
//! | decision | module |
//! |---|---|
//! | the frame's size, target count, colour and depth/stencil formats, clear kinds | `admit71::admit_frame` (rt71, format71, limits71) |
//! | a `glClear`: `Clear Render Targets` or a clear quad, or nothing | `clearplan71::plan_clear` |
//! | where a clear's depth and stencil go, and whether a new job opens | `zskeep71::route_clear` |
//! | each job's depth/stencil load, store and start value, and the next history | `zskeep71::decide` |
//! | the clear colour as the tile buffer holds it | `rt71::clear_words71` |
//! | a draw's state (viewport, scissor, clip, depth, stencil, blend, refusals) | `draw71::translate`, `viewport_xform`, `scissor_box` |
//! | the clear quad's state | `draw71::DrawState::blitter_clear` |
//! | the attribute records (no default-attribute BO) and the shader record | `admit71::admit_draw` (attr71, record71) |
//! | the uniform streams | `uniform71::fill` (checked; v3d_job71 writes the words) |
//! | the primitive, index type and counts | `prim71` |
//!
//! What this module adds is only the mapping onto the C structs and the
//! rules the C builder imposes that no module states (each a [`Refusal`]
//! named `fill71`, [`FILL71_REFUSALS`]):
//!
//! * the output image format of a GL colour format: RGBA8, RGB8 (stored as
//!   RGBA8 with no alpha) and SRGB8_ALPHA8 only for now ([`color_format`]);
//! * the depth/stencil image of a GL depth or stencil format
//!   ([`ds_format`]); `GL_STENCIL_INDEX8` is a D24S8 image moved as its
//!   stencil, Mesa's choice (tools/v3d/pi5/gl_fbods.clif, frames 6 to 9);
//!   `GL_DEPTH32F_STENCIL8` (a separate stencil image) is refused for now;
//! * v3d_job71 has one colour write mask and one blend state for every
//!   render target (RT 0's, v3d_job71.c `emit_state`), or its per-target
//!   form (`V3dJob71State::per_rt`), which this module fills only for a
//!   framebuffer that mixes targets with and without alpha (Mesa's two
//!   `BLEND_CFG`, gap G2 of docs/notes/v3d71-fragops.md); float attribute
//!   records only, no base vertex, base instance or primitive restart, and
//!   fixed record fields (Min input segments 1, output 0, no NaN
//!   propagation, no sample-rate shading).
//!
//! # Choices this module makes (documented, tested)
//!
//! * A format with no alpha (GL_RGB) keeps alpha 1 as the 4.2 table does
//!   (src/v3d/state.rs, "A format with no alpha"): its loads read alpha 1
//!   (`force_alpha_1`), no draw writes alpha (the draw's mask & 0x7), and its
//!   clears write alpha 1. For the clear plan, alpha is then a channel the
//!   mask does not need to hold (a clear of R, G and B is whole).
//! * A colour target is loaded when the job does not clear it with the tile
//!   buffer and it holds contents ([`History::colors`]); every
//!   target with a buffer is stored (v3d_job71 stores them all).
//! * The Z start value of a job is zskeep71's: the clear value, or 1.0 for an
//!   undefined plane the job uses (`UNDEFINED_Z_BITS`); a plane the job does
//!   not use, or loads, starts from 0.0, the value Mesa's zeroed job has.
//!   `zs_cleared` is set when the target has depth or stencil and loads
//!   neither (v3d_job71 then sets Early Depth/Stencil Clear unless it stores
//!   one, as Mesa does for every job with a Z/S buffer it does not keep).
//! * A clear quad (clearplan71's `Draw`) is Mesa's blitter clear: a
//!   TRIANGLE_FAN of 4 vertices over the target with the scissor off (the
//!   quad's vertices are the box, [`FilledDraw::quad`]), line width 0, the
//!   clear program the caller gives ([`ClearQuad`]) with the clear colour as
//!   its four GL uniform words, depth ALWAYS with writes for a depth clear,
//!   and for a stencil clear the REPLACE of the value through the mask.
//! * The depth and stencil tests of a draw are off on a framebuffer without
//!   that plane (ES 3.0 4.1.5, 4.1.4).
//!
//! # Textured draws (P10)
//!
//! [`fill`] refuses a program that reads a texture (`uniform71` names the
//! TMU configuration and texture size words). [`fill_each_textured`] (and
//! its collected host-test form [`fill_textured`]) takes, next to the
//! operations, one [`DrawTmu`] per [`Op::Draw`]: the draw's sampler
//! bindings as `v3d_job71_draw` takes them (`struct v3d_job71_tmu`, the
//! record addresses the table placed and the base level's size;
//! backend71tex places them). It checks every texture word of the draw's
//! streams against its table by v3d_job71.c's own rules (`tmu_config` and
//! the `TEXTURE_*` cases of `write_uniforms`: a binding given, an address
//! not 0 whose low bits are not a field of the word, no payload bit outside
//! the fields, a size not 0), stated again here as [`tmu_word`] (this module
//! reads no texuni71, whose P0 rule is Mesa's stricter 32-byte alignment),
//! and leaves the words to the C builder: the filled lists are the
//! program's own, texture words included, and [`TexFilledJob::ffi`] hands
//! `v3d_job71_draw` the tables. A draw without textures fills through
//! [`fill_textured`] exactly as through [`fill`] (with an empty [`DrawTmu`]).
//!
//! # Using the result
//!
//! In the sink, for the [`JobView`]: `v3d_job71_begin(&job, &view.target,
//! ...)`, for each draw `v3d_job71_draw(&job, &draw.ffi(), layout)` (the
//! pointers of [`DrawView::ffi`] point into the view's slot and the
//! borrowed lists, which must stay where they are until the call returns),
//! `v3d_job71_end(&job, &view.clear, ...)`. A clear quad's caller writes
//! [`DrawView::quad`] where its [`ClearQuad::attr`] reads before the job
//! runs. The same holds for each host-test [`FilledJob`] and its
//! [`FilledDraw::ffi`].

use super::admit71::reason;
use super::{admit71, attr71, clearplan71, draw71, ffi71, prim71, record71, rt71, uniform71, zskeep71};

pub use admit71::Refusal;

use ffi71::{V3dFsProg, V3dJob71Clear, V3dJob71Draw, V3dJob71State, V3dJob71StencilFace, V3dJob71Target, V3dUniform};

/// The refusals this module names itself (module `fill71`): the rules of
/// v3d_job71 that no other module states.
pub const FILL71_REFUSALS: [&str; 11] = [
    REF_COLOR_FORMAT,
    REF_DS_FORMAT,
    REF_MEMORY_FORMAT,
    REF_ONE_MASK,
    REF_ONE_BLEND,
    REF_FLOAT_ATTRS,
    REF_BASE,
    REF_RECORD_FIXED,
    REF_BASE_INSTANCE,
    REF_SEPARATE_STENCIL,
    REF_COLOR_COUNT,
];

const REF_COLOR_FORMAT: &str =
    "V3D 7.1: no output image format is chosen for this colour format yet (RGBA8, RGB8 and SRGB8_ALPHA8 are filled)";
const REF_DS_FORMAT: &str = "V3D 7.1: this depth/stencil format has no depth/stencil image row";
const REF_MEMORY_FORMAT: &str = "V3D 7.1: a memory format above UIF_XOR";
const REF_ONE_MASK: &str =
    "V3D 7.1: v3d_job71 writes one colour write mask for every render target (the targets' masks differ)";
const REF_ONE_BLEND: &str = "V3D 7.1: v3d_job71 writes one blend state for every render target (independent blend)";
const REF_FLOAT_ATTRS: &str = "V3D 7.1: v3d_job71 writes float vertex attribute records only";
const REF_BASE: &str = "V3D 7.1: v3d_job71 does not write a base vertex, a base instance or primitive restart";
const REF_RECORD_FIXED: &str = "V3D 7.1: v3d_job71 writes Min input segments 1, Min output segments 0, no NaN propagation and no sample-rate shading";
const REF_BASE_INSTANCE: &str = "V3D 7.1: v3d_job71 does not write a program reading gl_BaseInstance";
const REF_SEPARATE_STENCIL: &str = "V3D 7.1: a DEPTH32F_STENCIL8 buffer (a separate stencil image) is not filled yet";
const REF_COLOR_COUNT: &str = "V3D 7.1: more colour attachments than render targets";

/// The refusals of [`fill_each_textured`] (module `fill71`): the TMU table
/// rules of v3d_job71.c (`tmu_config`, `write_uniforms`) and the table count.
pub const FILL71_TEX_REFUSALS: [&str; 6] =
    [REF_TMU_COUNT, REF_TMU_TWICE, REF_TMU_UNIT, REF_TMU_ADDRESS, REF_TMU_PAYLOAD, REF_TMU_SIZE];

const REF_TMU_COUNT: &str = "V3D 7.1: the TMU tables are not one per draw of the flush";
const REF_TMU_TWICE: &str = "V3D 7.1: a stage's TMU table binds the same sampler unit twice";
const REF_TMU_UNIT: &str = "V3D 7.1: a texture uniform names a sampler unit the draw's TMU table does not bind";
const REF_TMU_ADDRESS: &str =
    "V3D 7.1: a TMU record address is 0 or has low bits that are a field of its configuration word";
const REF_TMU_PAYLOAD: &str =
    "V3D 7.1: a TMU configuration uniform has payload bits outside the word's fields (P0: 0..3, P1: 0..2)";
const REF_TMU_SIZE: &str = "V3D 7.1: a texture size uniform reads a size the TMU table leaves 0";

fn refuse(text: &str) -> Refusal {
    Refusal { module: "fill71", reason: reason(format_args!("{}", text)) }
}

fn named<E: core::fmt::Display>(module: &'static str) -> impl Fn(E) -> Refusal {
    move |e| Refusal { module, reason: reason(format_args!("{}", e)) }
}

/* ---- the framebuffer ------------------------------------------------------ */

/// GL sized formats this module maps (the rest are rt71's or admit71's).
pub const GL_RGBA8: u32 = 0x8058;
pub const GL_RGB8: u32 = 0x8051;
pub const GL_SRGB8_ALPHA8: u32 = 0x8C43;
/// An XRGB8888 surface, B,G,R,X in memory (Mesa's `B8G8R8X8_UNORM`,
/// v3dx_format_table.c:62): RGB8's row, loaded and stored with the R/B swap.
/// Not a GL enum ([`rt71::R_B_SWAP`]).
pub const GL_BGRX8: u32 = GL_RGB8 | rt71::R_B_SWAP;
pub const GL_DEPTH_COMPONENT16: u32 = 0x81A5;
pub const GL_DEPTH_COMPONENT24: u32 = 0x81A6;
pub const GL_DEPTH_COMPONENT32F: u32 = 0x8CAC;
pub const GL_DEPTH24_STENCIL8: u32 = 0x88F0;
pub const GL_DEPTH32F_STENCIL8: u32 = 0x8CAD;
pub const GL_STENCIL_INDEX8: u32 = 0x8D48;

/// One colour attachment: its GL format and its image in memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColorBuffer {
    /// GL sized internal format.
    pub gl_format: u32,
    /// GPU address of the level and layer drawn; 0: no buffer (GL_NONE).
    pub address: u32,
    /// `V3D_MEMORY_FORMAT_*`.
    pub memory_format: u32,
    /// Raster: the row stride in bytes; UIF: the padded height in UIF blocks.
    pub height_in_ub_or_stride: u32,
}

/// The depth/stencil attachment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DsBuffer {
    /// GL sized internal format (`GL_DEPTH24_STENCIL8`, `GL_DEPTH_COMPONENT16`,
    /// `GL_STENCIL_INDEX8`, ...).
    pub gl_format: u32,
    /// GPU address of its image; 0: the planes live in the tile buffer for
    /// one job only (zskeep71's `TileOnly`).
    pub address: u32,
    pub memory_format: u32,
    /// UIF: the padded height in UIF blocks; raster: the stride.
    pub height_in_ub: u32,
    /// 0: the stencil plane, when `gl_format` has one, is in this image.
    /// Else the GPU address of a separate stencil surface (zskeep71's
    /// `Split`, v3d_job71's `t->s`): a D24S8 image of this one's layout
    /// (`memory_format`, `height_in_ub`) moved as buffer Stencil, while this
    /// image holds the depth `gl_format` names. A depth renderbuffer and a
    /// stencil renderbuffer of one framebuffer are two objects with
    /// contents of their own (ES 2.0 4.4.3), so each has its own image, as
    /// Mesa keeps a separate stencil (`v3dx_rcl.c` `v3d_rcl_emit_loads`).
    /// Read only when `address` is not 0.
    pub stencil_address: u32,
}

/// The framebuffer of a flush.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Framebuffer<'a> {
    pub width: u32,
    pub height: u32,
    /// GPU address of the job's tile allocation memory, 64-byte aligned.
    pub tile_alloc: u32,
    /// A window whose first row in memory is the top of the picture; a
    /// framebuffer object is not flipped.
    pub flip_y: bool,
    pub colors: &'a [ColorBuffer],
    pub ds: Option<DsBuffer>,
}

/// What the framebuffer's buffers hold when no job is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct History {
    /// Colour attachment n holds contents a job must keep, so a job that does
    /// not clear it whole loads it. The table says so of every attachment
    /// with a buffer (src/v3d/table71.rs `history`).
    pub colors: [bool; ffi71::V3D_JOB71_MAX_RTS],
    pub z: zskeep71::Known71,
    pub s: zskeep71::Known71,
}

impl History {
    /// Fresh buffers: nothing written.
    pub const NEW: History = History {
        colors: [false; ffi71::V3D_JOB71_MAX_RTS],
        z: zskeep71::Known71::Untouched,
        s: zskeep71::Known71::Untouched,
    };
}

/// A colour format's row: the output image format and whether it has alpha.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColorRow {
    pub output_format: u32,
    pub has_alpha: bool,
}

/// The output image format of a GL colour format, or the `fill71` refusal.
/// The R/B-swapped value of a format ([`rt71::R_B_SWAP`]) has its format's
/// row: the swap is the job target's `r_b_swap`, not the image format.
pub fn color_format(gl: u32) -> Result<ColorRow, Refusal> {
    let (gl, swap) = rt71::split_r_b_swap(gl);
    if swap && rt71::rt_format71(gl | rt71::R_B_SWAP).is_err() {
        return Err(refuse(REF_COLOR_FORMAT));
    }
    Ok(match gl {
        GL_RGBA8 => ColorRow { output_format: ffi71::V3D_OUTPUT_IMAGE_FORMAT_RGBA8, has_alpha: true },
        GL_RGB8 => ColorRow { output_format: ffi71::V3D_OUTPUT_IMAGE_FORMAT_RGBA8, has_alpha: false },
        GL_SRGB8_ALPHA8 => ColorRow { output_format: ffi71::V3D_OUTPUT_IMAGE_FORMAT_SRGB8_ALPHA8, has_alpha: true },
        _ => return Err(refuse(REF_COLOR_FORMAT)),
    })
}

/// A depth/stencil format's row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DsRow {
    /// `V3D_OUTPUT_IMAGE_FORMAT_D16`, `_D24S8` or `_D32F`.
    pub output_format: u32,
    /// `V3D_INTERNAL_TYPE_DEPTH_*`.
    pub depth_type: u32,
    pub depth: bool,
    pub stencil: bool,
}

/// The depth/stencil image of a GL depth or stencil format. A format admit71
/// already refuses (a colour one, an unknown one) is not asked here.
pub fn ds_format(gl: u32) -> Result<DsRow, Refusal> {
    use ffi71::*;
    let row = |output_format, depth_type, depth, stencil| DsRow { output_format, depth_type, depth, stencil };
    Ok(match gl {
        GL_DEPTH_COMPONENT16 => row(V3D_OUTPUT_IMAGE_FORMAT_D16, V3D_INTERNAL_TYPE_DEPTH_16, true, false),
        GL_DEPTH_COMPONENT24 => row(V3D_OUTPUT_IMAGE_FORMAT_D24S8, V3D_INTERNAL_TYPE_DEPTH_24, true, false),
        GL_DEPTH24_STENCIL8 => row(V3D_OUTPUT_IMAGE_FORMAT_D24S8, V3D_INTERNAL_TYPE_DEPTH_24, true, true),
        GL_DEPTH_COMPONENT32F => row(V3D_OUTPUT_IMAGE_FORMAT_D32F, V3D_INTERNAL_TYPE_DEPTH_32F, true, false),
        /* Mesa keeps a stencil-only buffer as a D24S8 image moved as its
         * stencil (gl_fbods.clif: Internal Depth Type depth_24, LOAD/STORE
         * buffer Stencil of a D24S8) */
        GL_STENCIL_INDEX8 => row(V3D_OUTPUT_IMAGE_FORMAT_D24S8, V3D_INTERNAL_TYPE_DEPTH_24, false, true),
        GL_DEPTH32F_STENCIL8 => return Err(refuse(REF_SEPARATE_STENCIL)),
        _ => return Err(refuse(REF_DS_FORMAT)),
    })
}

/* ---- programs and operations ---------------------------------------------- */

/// The varying flags of the fragment program (`v3d_fs_prog`'s six words).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VaryingFlags {
    pub flat: [u32; 2],
    pub noperspective: [u32; 2],
    pub centroid: [u32; 2],
}

/// A linked program: the record's description and what the C program
/// structs carry besides.
#[derive(Clone, Copy, Debug)]
pub struct Program<'a> {
    /// The shader record's view of the three programs (record71).
    pub desc: record71::DrawDesc,
    /// The coordinate and vertex programs' `vattr_sizes`.
    pub cs_reads: [u8; attr71::MAX_ATTRS],
    pub vs_reads: [u8; attr71::MAX_ATTRS],
    pub cs_vcm_cache_size: u32,
    pub vs_vcm_cache_size: u32,
    /// The programs need separate VPM segments (refused by attr71).
    pub separate_segments: bool,
    pub varyings: VaryingFlags,
    /// The fragment program can discard (draw71's early-Z answer).
    pub discards: bool,
    /// The uniform streams, `(contents, data)` in the order the code reads.
    pub fs_uniforms: &'a [uniform71::Word],
    pub vs_uniforms: &'a [uniform71::Word],
    pub cs_uniforms: &'a [uniform71::Word],
}

/// A `glClear` with the state it reads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClearReq {
    /// `GL_COLOR_BUFFER_BIT`, with `glClearColor`.
    pub color: Option<[f32; 4]>,
    /// Bit n: colour attachment n is a draw buffer (glDrawBuffers).
    pub draw_buffers: u8,
    /// glColorMask, bit 0 R .. bit 3 A.
    pub color_mask: u8,
    /// `GL_DEPTH_BUFFER_BIT`, with `glClearDepthf` (0..1).
    pub depth: Option<f32>,
    pub depth_mask: bool,
    /// `GL_STENCIL_BUFFER_BIT`, with `glClearStencil`.
    pub stencil: Option<u32>,
    /// glStencilMask (front), 8 bits.
    pub stencil_mask: u8,
    /// glScissor x, y, w, h with the scissor test on.
    pub scissor: Option<[i32; 4]>,
}

impl ClearReq {
    /// `glClear(GL_COLOR_BUFFER_BIT)` of draw buffer 0 with GL's other state
    /// at its start values.
    pub const fn color(c: [f32; 4]) -> ClearReq {
        ClearReq {
            color: Some(c),
            draw_buffers: 1,
            color_mask: 0xf,
            depth: None,
            depth_mask: true,
            stencil: None,
            stencil_mask: 0xff,
            scissor: None,
        }
    }
}

/// The program and vertex array a clear quad is drawn with.
#[derive(Clone, Copy, Debug)]
pub struct ClearQuad<'a> {
    /// The clear program: its fragment stream reads the colour as GL uniform
    /// words 0 to 3 (`ours_clear`'s `u_color`).
    pub program: &'a Program<'a>,
    /// Attribute 0, the quad's positions; the caller writes
    /// [`FilledDraw::quad`] where it points.
    pub attr: attr71::Attr,
    /// A valid address of unused data (attr71's GFXH-930 dummy).
    pub dummy_addr: u32,
}

/// One GL draw call with its state.
#[derive(Clone, Copy, Debug)]
pub struct DrawIn<'a> {
    /// The GL state (draw71). The target fields (`target_w`, `target_h`,
    /// `flip_y`, `nr_targets`, each target's `has_alpha`) and `polygon` are
    /// the framebuffer's and the primitive's: [`fill`] overwrites them.
    pub state: draw71::DrawState,
    pub line_width: f32,
    /// glBlendColor, already clamped to 0..1.
    pub blend_color: [f32; 4],
    pub program: &'a Program<'a>,
    /// The GL vertex attributes, index = attribute location (attr71).
    pub attrs: &'a [attr71::Attr],
    pub dummy_addr: u32,
    /// The draw call (prim71).
    pub prim: prim71::Draw,
    /// The stages' GL uniform blocks (the VS block serves the CS too).
    pub vs_words: &'a [u32],
    pub fs_words: &'a [u32],
    /// The occlusion query counter's address, 0 for none.
    pub oq_addr: u32,
}

/// One operation of a flush, in GL order (a draw is held apart: it is many
/// times a clear's size).
#[derive(Clone, Debug)]
pub enum Op<'a> {
    Clear(ClearReq),
    Draw(DrawBox<'a>),
}

/// A draw inside an [`Op`]: boxed under host-test (the tests build
/// `Op::Draw(Box::new(..))`), borrowed from a slot the caller lends in the
/// product build (no allocator; [`lend`]).
#[cfg(feature = "host-test")]
pub type DrawBox<'a> = Box<DrawIn<'a>>;
#[cfg(not(feature = "host-test"))]
pub type DrawBox<'a> = &'a DrawIn<'a>;

/// The host tests' constructor of a [`DrawBox`].
#[cfg(feature = "host-test")]
pub fn boxed(d: DrawIn<'_>) -> DrawBox<'_> {
    Box::new(d)
}

/// `d` as a [`DrawBox`]: written into `slot` and borrowed from it in the
/// product build, boxed under host-test (`slot` is then left unwritten).
#[cfg(feature = "host-test")]
pub fn lend<'a>(d: DrawIn<'a>, _slot: &'a mut core::mem::MaybeUninit<DrawIn<'a>>) -> DrawBox<'a> {
    Box::new(d)
}
#[cfg(not(feature = "host-test"))]
pub fn lend<'a>(d: DrawIn<'a>, slot: &'a mut core::mem::MaybeUninit<DrawIn<'a>>) -> DrawBox<'a> {
    slot.write(d)
}

/* ---- the result ------------------------------------------------------------ */

/* A program's uniform list is handed to v3d_job71 as it is: `Word` and
 * `struct v3d_uniform` (`V3dUniform`) are the same two u32 at the same
 * offsets, so a `&[Word]` is read as the C array without a copy. */
const _: () = {
    use core::mem::{align_of, offset_of, size_of};
    assert!(size_of::<uniform71::Word>() == size_of::<V3dUniform>());
    assert!(align_of::<uniform71::Word>() == align_of::<V3dUniform>());
    assert!(offset_of!(uniform71::Word, contents) == offset_of!(V3dUniform, contents));
    assert!(offset_of!(uniform71::Word, data) == offset_of!(V3dUniform, data));
};

/// A uniform list as v3d_job71's `const struct v3d_uniform *` (null when
/// empty); the layout is pinned above.
fn list_ptr(list: &[uniform71::Word]) -> *const V3dUniform {
    if list.is_empty() {
        core::ptr::null()
    } else {
        list.as_ptr().cast::<V3dUniform>()
    }
}

/// One draw's descriptors as [`fill_each`] lends them: the uniform lists and
/// the GL uniform blocks are borrowed from the [`Program`] and the
/// [`DrawIn`] (`'a`), everything else is held inline (the attribute records,
/// a clear quad's four colour words). The program structs' `uniforms`
/// pointers point at the borrowed lists, so the view can be copied and
/// moved; [`DrawView::ffi`] points into the view as well.
#[derive(Clone, Copy, Debug)]
pub struct DrawView<'a> {
    pub state: V3dJob71State,
    pub fs: V3dFsProg,
    pub vs: ffi71::V3dVsProg,
    pub cs: ffi71::V3dVsProg,
    pub fs_uniforms: &'a [uniform71::Word],
    pub vs_uniforms: &'a [uniform71::Word],
    pub cs_uniforms: &'a [uniform71::Word],
    /// The VS (and CS) GL uniform block.
    pub vs_words: &'a [u32],
    /// The FS GL uniform block of a GL draw; empty for a clear quad, whose
    /// block is [`DrawView::clear_words`] ([`DrawView::fs_block`]).
    pub fs_words: &'a [u32],
    /// A clear quad's FS block: the clear colour as four float words.
    pub clear_words: [u32; 4],
    /// The attribute records' arrays; the first `num_attrs` are used.
    pub attrs: [ffi71::V3dVertexAttr; ffi71::V3D_MAX_ATTRS],
    pub num_attrs: usize,
    /// `V3D_PRIM_*`.
    pub prim: u32,
    pub count: u32,
    pub first: u32,
    pub indexed: bool,
    pub index_type: u32,
    pub index_buffer: u32,
    pub index_buffer_bytes: u32,
    pub index_offset: u32,
    pub instances: u32,
    pub vs_writes_psiz: bool,
    /// A clear quad's four vertices (x, y, z, w in clip space, TRIANGLE_FAN
    /// order), for the caller to write where [`ClearQuad::attr`] reads.
    pub quad: Option<[[f32; 4]; 4]>,
    /// The quad of a clear (not a GL draw).
    pub is_clear: bool,
}

const EMPTY_VS: ffi71::V3dVsProg = ffi71::V3dVsProg {
    code: 0,
    threads: 0,
    single_seg: false,
    vpm_input_size: 0,
    vpm_output_size: 0,
    separate_segments: false,
    vcm_cache_size: 0,
    uses_vid: false,
    uses_iid: false,
    uses_biid: false,
    vattr_sizes: [0; 16],
    uniforms: core::ptr::null(),
    num_uniforms: 0,
};

const EMPTY_FS: V3dFsProg = V3dFsProg {
    code: 0,
    threads: 0,
    single_seg: false,
    num_inputs: 0,
    flat_shade_flags: 0,
    noperspective_flags: 0,
    centroid_flags: 0,
    flat_shade_flags_hi: 0,
    noperspective_flags_hi: 0,
    centroid_flags_hi: 0,
    writes_z: false,
    disable_ez: false,
    uses_center_w: false,
    lock_scoreboard_on_first_thrsw: false,
    uses_implicit_point_line_varyings: false,
    uses_pid: false,
    uniforms: core::ptr::null(),
    num_uniforms: 0,
};

impl<'a> DrawView<'a> {
    /// An unused scratch slot (no draw).
    pub fn new() -> DrawView<'a> {
        DrawView {
            state: V3dJob71State::default(),
            fs: EMPTY_FS,
            vs: EMPTY_VS,
            cs: EMPTY_VS,
            fs_uniforms: &[],
            vs_uniforms: &[],
            cs_uniforms: &[],
            vs_words: &[],
            fs_words: &[],
            clear_words: [0; 4],
            attrs: [ffi71::V3dVertexAttr { address: 0, stride: 0, components: 0, divisor: 0 }; ffi71::V3D_MAX_ATTRS],
            num_attrs: 0,
            prim: 0,
            count: 0,
            first: 0,
            indexed: false,
            index_type: 0,
            index_buffer: 0,
            index_buffer_bytes: 0,
            index_offset: 0,
            instances: 0,
            vs_writes_psiz: false,
            quad: None,
            is_clear: false,
        }
    }

    /// The attribute records' arrays.
    pub fn attrs(&self) -> &[ffi71::V3dVertexAttr] {
        &self.attrs[..self.num_attrs.min(ffi71::V3D_MAX_ATTRS)]
    }

    /// The FS GL uniform block v3d_job71 reads: the draw's, or a clear
    /// quad's colour.
    pub fn fs_block(&self) -> &[u32] {
        if self.is_clear {
            &self.clear_words
        } else {
            self.fs_words
        }
    }

    /// The `struct v3d_job71_draw` for `v3d_job71_draw`, pointing into `self`
    /// and the borrowed lists and blocks.
    pub fn ffi(&self) -> V3dJob71Draw {
        let words = |w: &[u32]| ffi71::V3dUniformStorage {
            words: if w.is_empty() { core::ptr::null() } else { w.as_ptr() },
            count: w.len() as u32,
        };
        let attrs = self.attrs();
        V3dJob71Draw {
            st: &self.state,
            fs: &self.fs,
            vs: &self.vs,
            cs: &self.cs,
            vs_storage: words(self.vs_words),
            fs_storage: words(self.fs_block()),
            attrs: if attrs.is_empty() { core::ptr::null() } else { attrs.as_ptr() },
            num_attrs: attrs.len() as u32,
            prim: self.prim,
            count: self.count,
            first: self.first,
            indexed: self.indexed,
            index_type: self.index_type,
            index_buffer: self.index_buffer,
            index_buffer_bytes: self.index_buffer_bytes,
            index_offset: self.index_offset,
            tmu: core::ptr::null(),
            num_tmu: 0,
            vs_tmu: core::ptr::null(),
            num_vs_tmu: 0,
            vs_writes_psiz: self.vs_writes_psiz,
            instances: self.instances,
        }
    }
}

impl Default for DrawView<'_> {
    fn default() -> Self {
        DrawView::new()
    }
}

/// One job as [`fill_each`] hands it to its sink: the job's draws are the
/// first slots of the caller's scratch, valid for the sink call only.
#[derive(Debug)]
pub struct JobView<'v, 'a> {
    pub target: V3dJob71Target,
    pub draws: &'v [DrawView<'a>],
    pub clear: V3dJob71Clear,
    /// What the buffers hold after the job: the next job's [`History`].
    pub after: History,
}

/// Why [`fill_each`] stopped.
#[derive(Clone, Debug, PartialEq)]
pub enum FillEach {
    /// A named refusal of the flush (or the sink's own).
    Refused(Refusal),
    /// The draw scratch is exhausted: op `op` (an index into `ops`) would
    /// have been the job's draw past the last slot. The jobs handed to the
    /// sink before are complete; the job `op` belongs to is not handed.
    Full { op: usize },
}

impl From<Refusal> for FillEach {
    fn from(r: Refusal) -> FillEach {
        FillEach::Refused(r)
    }
}

/// One draw's descriptors, owned (the host-test form [`fill`] returns). Not
/// `Clone`: the program structs point at the uniform lists this value owns.
#[cfg(feature = "host-test")]
#[derive(Debug)]
pub struct FilledDraw {
    pub state: V3dJob71State,
    pub fs: V3dFsProg,
    pub vs: ffi71::V3dVsProg,
    pub cs: ffi71::V3dVsProg,
    pub fs_uniforms: Vec<V3dUniform>,
    pub vs_uniforms: Vec<V3dUniform>,
    pub cs_uniforms: Vec<V3dUniform>,
    /// The VS (and CS) and FS GL uniform blocks.
    pub vs_words: Vec<u32>,
    pub fs_words: Vec<u32>,
    pub attrs: Vec<ffi71::V3dVertexAttr>,
    /// `V3D_PRIM_*`.
    pub prim: u32,
    pub count: u32,
    pub first: u32,
    pub indexed: bool,
    pub index_type: u32,
    pub index_buffer: u32,
    pub index_buffer_bytes: u32,
    pub index_offset: u32,
    pub instances: u32,
    pub vs_writes_psiz: bool,
    /// A clear quad's four vertices (x, y, z, w in clip space, TRIANGLE_FAN
    /// order), for the caller to write where [`ClearQuad::attr`] reads.
    pub quad: Option<[[f32; 4]; 4]>,
    /// The quad of a clear (not a GL draw).
    pub is_clear: bool,
}

#[cfg(feature = "host-test")]
impl FilledDraw {
    /// The owned copy of a lent draw, its program structs pointing at its
    /// own lists.
    pub fn from_view(v: &DrawView<'_>) -> FilledDraw {
        let own = |l: &[uniform71::Word]| -> Vec<V3dUniform> {
            l.iter().map(|w| V3dUniform { contents: w.contents, data: w.data }).collect()
        };
        let ptr = |v: &Vec<V3dUniform>| if v.is_empty() { core::ptr::null() } else { v.as_ptr() };
        let (fs_uniforms, vs_uniforms, cs_uniforms) = (own(v.fs_uniforms), own(v.vs_uniforms), own(v.cs_uniforms));
        let (mut fs, mut vs, mut cs) = (v.fs, v.vs, v.cs);
        fs.uniforms = ptr(&fs_uniforms);
        vs.uniforms = ptr(&vs_uniforms);
        cs.uniforms = ptr(&cs_uniforms);
        FilledDraw {
            state: v.state,
            fs,
            vs,
            cs,
            fs_uniforms,
            vs_uniforms,
            cs_uniforms,
            vs_words: v.vs_words.to_vec(),
            fs_words: v.fs_block().to_vec(),
            attrs: v.attrs().to_vec(),
            prim: v.prim,
            count: v.count,
            first: v.first,
            indexed: v.indexed,
            index_type: v.index_type,
            index_buffer: v.index_buffer,
            index_buffer_bytes: v.index_buffer_bytes,
            index_offset: v.index_offset,
            instances: v.instances,
            vs_writes_psiz: v.vs_writes_psiz,
            quad: v.quad,
            is_clear: v.is_clear,
        }
    }

    /// The `struct v3d_job71_draw` for `v3d_job71_draw`, pointing into `self`.
    pub fn ffi(&self) -> V3dJob71Draw {
        let words = |w: &Vec<u32>| ffi71::V3dUniformStorage {
            words: if w.is_empty() { core::ptr::null() } else { w.as_ptr() },
            count: w.len() as u32,
        };
        V3dJob71Draw {
            st: &self.state,
            fs: &self.fs,
            vs: &self.vs,
            cs: &self.cs,
            vs_storage: words(&self.vs_words),
            fs_storage: words(&self.fs_words),
            attrs: if self.attrs.is_empty() { core::ptr::null() } else { self.attrs.as_ptr() },
            num_attrs: self.attrs.len() as u32,
            prim: self.prim,
            count: self.count,
            first: self.first,
            indexed: self.indexed,
            index_type: self.index_type,
            index_buffer: self.index_buffer,
            index_buffer_bytes: self.index_buffer_bytes,
            index_offset: self.index_offset,
            tmu: core::ptr::null(),
            num_tmu: 0,
            vs_tmu: core::ptr::null(),
            num_vs_tmu: 0,
            vs_writes_psiz: self.vs_writes_psiz,
            instances: self.instances,
        }
    }
}

/// One job's descriptors, owned (the host-test form [`fill`] returns).
#[cfg(feature = "host-test")]
#[derive(Debug)]
pub struct FilledJob {
    pub target: V3dJob71Target,
    pub draws: Vec<FilledDraw>,
    pub clear: V3dJob71Clear,
    /// What the buffers hold after the job: the next job's [`History`].
    pub after: History,
}

#[cfg(feature = "host-test")]
impl FilledJob {
    /// The owned copy of a lent job.
    pub fn from_view(j: &JobView<'_, '_>) -> FilledJob {
        FilledJob {
            target: j.target,
            draws: j.draws.iter().map(FilledDraw::from_view).collect(),
            clear: j.clear,
            after: j.after,
        }
    }
}

/* ---- the fill ---------------------------------------------------------------- */

fn rt_err(text: &str) -> Refusal {
    Refusal { module: "rt71", reason: reason(format_args!("{}", text)) }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Frame {
    target: V3dJob71Target,
    /// The colour targets' rows; the first `nrows` are the framebuffer's.
    rows: [(rt71::Rt71, ColorRow); ffi71::V3D_JOB71_MAX_RTS],
    nrows: usize,
    zs: zskeep71::Target71,
}

impl Frame {
    fn rows(&self) -> &[(rt71::Rt71, ColorRow)] {
        &self.rows[..self.nrows]
    }
}

fn frame(fb: &Framebuffer<'_>) -> Result<Frame, Refusal> {
    if fb.colors.len() > ffi71::V3D_JOB71_MAX_RTS {
        return Err(refuse(REF_COLOR_COUNT));
    }
    let unused = admit71::ColorTarget {
        gl_format: GL_RGBA8,
        uses: admit71::BufferUse::default(),
        clear_color: None,
        sampled: false,
    };
    let mut colors = [unused; ffi71::V3D_JOB71_MAX_RTS];
    for (t, c) in colors.iter_mut().zip(fb.colors) {
        t.gl_format = c.gl_format;
    }
    let ds = fb.ds.map(|d| admit71::DepthStencil {
        gl_format: d.gl_format,
        depth: admit71::BufferUse::default(),
        stencil: admit71::BufferUse::default(),
    });
    admit71::admit_frame(&admit71::Frame {
        width: fb.width,
        height: fb.height,
        colors: &colors[..fb.colors.len()],
        depth_stencil: ds,
        msaa: false,
        double_buffer: false,
    })?;

    let mut t = V3dJob71Target {
        width: fb.width,
        height: fb.height,
        tile_alloc: fb.tile_alloc,
        rts: fb.colors.len() as u32,
        depth_type: ffi71::V3D_INTERNAL_TYPE_DEPTH_32F,
        ..V3dJob71Target::default()
    };
    /* the slots past the framebuffer's targets hold RGBA8's row, unread */
    let blank = (rt71::rt_format71(GL_RGBA8).map_err(|e| rt_err(e.as_str()))?, color_format(GL_RGBA8)?);
    let mut rows = [blank; ffi71::V3D_JOB71_MAX_RTS];
    for (n, c) in fb.colors.iter().enumerate() {
        let rt = rt71::rt_format71(c.gl_format).map_err(|e| rt_err(e.as_str()))?;
        let row = color_format(c.gl_format)?;
        if c.memory_format > ffi71::V3D_MEMORY_FORMAT_UIF_XOR {
            return Err(refuse(REF_MEMORY_FORMAT));
        }
        if c.address != 0 {
            t.rt[n] = ffi71::V3dJob71Rt {
                address: c.address,
                format: row.output_format,
                memory_format: c.memory_format,
                height_in_ub_or_stride: c.height_in_ub_or_stride,
                /* B,G,R(,X) in memory: the load and the store swap
                 * (rt71::R_B_SWAP, Mesa's swap_rb) */
                r_b_swap: rt71::split_r_b_swap(c.gl_format).1,
                force_alpha_1: !row.has_alpha,
                pad: [0; 2],
            };
        }
        rows[n] = (rt, row);
    }
    let mut zs = zskeep71::Target71 { layout: zskeep71::Layout71::TileOnly, depth: false, stencil: false };
    if let Some(d) = fb.ds {
        let row = ds_format(d.gl_format)?;
        if d.memory_format > ffi71::V3D_MEMORY_FORMAT_UIF_XOR {
            return Err(refuse(REF_MEMORY_FORMAT));
        }
        t.depth_type = row.depth_type;
        let split = d.address != 0 && d.stencil_address != 0;
        if d.address != 0 {
            t.zs = ffi71::V3dJob71Zs {
                address: d.address,
                format: row.output_format,
                memory_format: d.memory_format,
                height_in_ub: d.height_in_ub,
            };
        }
        if split {
            t.s = ffi71::V3dJob71Zs {
                address: d.stencil_address,
                format: ffi71::V3D_OUTPUT_IMAGE_FORMAT_D24S8,
                memory_format: d.memory_format,
                height_in_ub: d.height_in_ub,
            };
        }
        zs = zskeep71::Target71 {
            layout: match (d.address != 0, split) {
                (false, _) => zskeep71::Layout71::TileOnly,
                (true, false) => zskeep71::Layout71::Combined,
                (true, true) => zskeep71::Layout71::Split,
            },
            depth: row.depth,
            /* a split target's stencil is the separate surface's: zskeep71
             * refuses a split whose depth image has no depth by name */
            stencil: row.stencil || split,
        };
    }
    Ok(Frame { target: t, rows, nrows: fb.colors.len(), zs })
}

/// The open job; its draws are the first `draws` slots of the scratch.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Open {
    colors: [Option<[u32; 4]>; ffi71::V3D_JOB71_MAX_RTS],
    z: zskeep71::PlaneUse71,
    s: zskeep71::PlaneUse71,
    draws: usize,
    touched: bool,
}

impl Open {
    fn new() -> Open {
        Open {
            colors: [None; ffi71::V3D_JOB71_MAX_RTS],
            z: zskeep71::PlaneUse71::NONE,
            s: zskeep71::PlaneUse71::NONE,
            draws: 0,
            touched: false,
        }
    }
}

fn zs_err(e: zskeep71::ZsRefusal71) -> Refusal {
    Refusal { module: "zskeep71", reason: reason(format_args!("{}", e.message())) }
}

/// The clear colour a target is cleared to: alpha 1 on a format without one.
fn clear_rgba(c: [f32; 4], has_alpha: bool) -> [f32; 4] {
    if has_alpha {
        c
    } else {
        [c[0], c[1], c[2], 1.0]
    }
}

/// The colour mask the clear plan sees for a target: alpha is free on a
/// format without it (writing 1 is what it holds).
fn plan_mask(mask: u8, has_alpha: bool) -> u8 {
    let m = mask & 0xf;
    if has_alpha {
        m
    } else if m & 0x7 == 0 {
        0
    } else {
        m | 0x8
    }
}

/// The one colour mask v3d_job71 writes for every target: the targets' own
/// masks must agree (a target without a buffer does not count).
fn one_mask(fb: &Framebuffer<'_>, masks: impl Iterator<Item = u8>) -> Result<u32, Refusal> {
    let mut one: Option<u8> = None;
    for (c, m) in fb.colors.iter().zip(masks) {
        if c.address == 0 {
            continue;
        }
        match one {
            None => one = Some(m),
            Some(o) if o != m => return Err(refuse(REF_ONE_MASK)),
            _ => {}
        }
    }
    Ok(u32::from(one.unwrap_or(0xf)))
}

/// The colour mask of a framebuffer whose targets' masks differ only by the
/// alpha a format lacks (an RGBA8 and an RGB8 target under one GL mask):
/// RT 0's GL mask, which [`per_rt`] writes per target. `None` when the
/// masks differ in R, G or B, or in A between targets with alpha.
fn mixed_alpha_mask(fb: &Framebuffer<'_>, fr: &Frame, st: &draw71::DrawState) -> Option<u32> {
    let eff = |i: usize| if st.independent_blend { st.targets[i] } else { st.targets[0] };
    let mut rgb: Option<u8> = None;
    let mut rgba: Option<u8> = None;
    for (i, (c, (_, row))) in fb.colors.iter().zip(fr.rows()).enumerate() {
        if c.address == 0 {
            continue;
        }
        let m = eff(i).color_mask & 0xf;
        if *rgb.get_or_insert(m & 0x7) != m & 0x7 || (row.has_alpha && *rgba.get_or_insert(m) != m) {
            return None;
        }
    }
    Some(u32::from(eff(0).color_mask & 0xf))
}

/// The per-target `BLEND_ENABLES`, `BLEND_CFG` and `COLOR_WRITE_MASKS`
/// (`V3dJob71State::per_rt`), when the one-state form of v3d_job71 cannot
/// write the draw's packets: draw71's two `BLEND_CFG` of a framebuffer that
/// mixes targets with and without alpha (Mesa 26.2.1 `v3dx_emit.c:540-558`,
/// gap G2; with independent blend, packets whose factors differ after
/// `dst_alpha_one`), or masks that differ by the alpha a format lacks. Each
/// target without alpha keeps its alpha unwritten (the choice above), so
/// its nibble disables A; a target without a buffer gets `colormask`, as
/// in the one-state form.
fn per_rt(
    fb: &Framebuffer<'_>,
    fr: &Frame,
    st: &draw71::DrawState,
    pk: &draw71::StatePackets71,
    colormask: u32,
) -> Option<(u8, [ffi71::V3dJob71BlendCfg; ffi71::V3D_JOB71_MAX_RTS], u8, u32)> {
    let eff = |i: usize| if st.independent_blend { st.targets[i] } else { st.targets[0] };
    /* `fr` is `frame(fb)`: one row per colour buffer, the slots past them
     * get `colormask` */
    let targets = fr.rows().iter().zip(fb.colors).map(Some).chain(core::iter::repeat(None));
    let mut write_masks = 0u32;
    for (i, target) in targets.take(ffi71::V3D_JOB71_MAX_RTS).enumerate() {
        let m = match target {
            Some(((_, row), c)) if c.address != 0 => {
                u32::from(eff(i).color_mask) & if row.has_alpha { 0xf } else { 0x7 }
            }
            _ => colormask & 0xf,
        };
        write_masks |= (!m & 0xf) << (4 * i);
    }
    let one = (0..ffi71::V3D_JOB71_MAX_RTS).fold(0u32, |w, i| w | ((!colormask & 0xf) << (4 * i)));
    let cfgs = pk.blend_cfg.iter().take(pk.blend_cfg_count).flatten();
    let differ = cfgs.clone().any(|b| {
        let first = pk.blend_cfg[0].map(|f| draw71::BlendCfg { render_target_mask: b.render_target_mask, ..f });
        first != Some(*b)
    });
    let split = pk.blend_cfg_count > 1 && (!st.independent_blend || differ);
    if !split && write_masks == one {
        return None;
    }
    let mut cfg_words = [ffi71::V3dJob71BlendCfg::default(); ffi71::V3D_JOB71_MAX_RTS];
    for (c, b) in cfg_words.iter_mut().zip(cfgs) {
        *c = ffi71::V3dJob71BlendCfg {
            rt_mask: b.render_target_mask,
            color_mode: b.color_blend_mode as u8,
            color_src: b.color_blend_src_factor as u8,
            color_dst: b.color_blend_dst_factor as u8,
            alpha_mode: b.alpha_blend_mode as u8,
            alpha_src: b.alpha_blend_src_factor as u8,
            alpha_dst: b.alpha_blend_dst_factor as u8,
            pad: 0,
        };
    }
    Some((pk.blend_enables.mask, cfg_words, pk.blend_cfg_count as u8, write_masks))
}

fn compare_code(c: draw71::Compare) -> u32 {
    c as u8 as u32
}

fn face(f: &draw71::StencilFace) -> V3dJob71StencilFace {
    V3dJob71StencilFace {
        func: compare_code(f.func),
        sfail_op: f.sfail as u8 as u32,
        zfail_op: f.zfail as u8 as u32,
        zpass_op: f.zpass as u8 as u32,
        ref_: f.reference.min(0xff),
        value_mask: f.value_mask & 0xff,
        write_mask: f.write_mask & 0xff,
    }
}

fn face_writes(f: &draw71::StencilFace) -> bool {
    use draw71::StencilOp::Keep;
    f.write_mask & 0xff != 0 && (f.sfail != Keep || f.zfail != Keep || f.zpass != Keep)
}

/// The blend colour as IEEE halves: rt71's RGBA16F clear packing is exactly
/// that conversion (round to nearest even, no clamp).
fn halves(c: [f32; 4]) -> Result<[u16; 4], Refusal> {
    let row = rt71::rt_format71(0x881A).map_err(|e| rt_err(e.as_str()))?;
    let w = rt71::clear_words71(&row, rt71::ClearColor::Float(c)).map_err(|e| rt_err(e.as_str()))?.words;
    Ok([w[0] as u16, (w[0] >> 16) as u16, w[1] as u16, (w[1] >> 16) as u16])
}

/// What a filled draw borrows: the program whose lists it hands on, and the
/// GL uniform blocks (empty for a clear quad, whose colour is inline).
struct Lent<'a> {
    program: &'a Program<'a>,
    vs_words: &'a [u32],
    fs_words: &'a [u32],
}

/// The draw's state, programs and arrays (a GL draw, or a clear quad). `d`
/// is read during the call (its blocks are the ones the streams are checked
/// against); what the result keeps is `lent`'s.
#[allow(clippy::too_many_arguments)]
fn build_draw<'a>(
    fr: &Frame,
    fb: &Framebuffer<'_>,
    rev: record71::Revision,
    d: &DrawIn<'_>,
    lent: Lent<'a>,
    tmu: Option<&DrawTmu<'_>>,
    open: &mut Open,
    is_clear: bool,
) -> Result<DrawView<'a>, Refusal> {
    let mode = prim71::prim_mode(d.prim.mode).map_err(named("prim71"))?;
    prim71::draw_packed(&d.prim).map_err(named("prim71"))?;
    if d.prim.base_vertex != 0 || d.prim.base_instance != 0 || d.prim.indices.is_some_and(|i| i.restart) {
        return Err(refuse(REF_BASE));
    }
    let polygon = u32::from(mode) >= ffi71::V3D_PRIM_TRIANGLES;

    /* the GL state on this framebuffer */
    let mut st = d.state;
    st.target_w = fb.width;
    st.target_h = fb.height;
    st.flip_y = fb.flip_y;
    st.nr_targets = fb.colors.len() as u32;
    st.polygon = polygon;
    for (i, (_, row)) in fr.rows().iter().enumerate() {
        st.targets[i].has_alpha = row.has_alpha;
    }
    st.depth_test &= fr.zs.depth;
    st.stencil_test &= fr.zs.stencil;
    let p = lent.program;
    st.frag = draw71::FragProgram { writes_z: p.desc.fs.writes_z, discards: p.discards };
    let pk = draw71::translate(&st)
        .map_err(|e| Refusal { module: "draw71", reason: reason(format_args!("{}", e.message())) })?;
    if st.independent_blend {
        let n = st.nr_targets as usize;
        if (1..n).any(|i| {
            st.targets[i].blend_enable != st.targets[0].blend_enable
                || (st.targets[0].blend_enable && st.targets[i].blend != st.targets[0].blend)
        }) {
            return Err(refuse(REF_ONE_BLEND));
        }
    }
    /* a blend reading destination alpha on a target without it: draw71
     * refuses it on a framebuffer without alpha (glue71 has rewritten the
     * factors there) and splits a mixed one into Mesa's two BLEND_CFG */
    let eff = |i: usize| if st.independent_blend { st.targets[i] } else { st.targets[0] };
    let alpha_of = |i: usize| if fr.rows()[i].1.has_alpha { 0xf } else { 0x7 };
    let colormask = one_mask(fb, (0..fr.rows().len()).map(|i| eff(i).color_mask & alpha_of(i)))
        .or_else(|e| mixed_alpha_mask(fb, fr, &st).ok_or(e))?;
    let rt = per_rt(fb, fr, &st, &pk, colormask);

    let (scale, translate) = draw71::viewport_xform(&st);
    /* the y transform of gl_FragCoord, gl_PointCoord and dFdy on this
     * framebuffer (v3d_wpos_gl; state::wpos on 4.2): v3d_job71.c fills the
     * FB_* words of the streams from the job state's copy */
    let wpos = uniform71::Wpos::gl(fb.flip_y, fb.height);
    let mut s = V3dJob71State {
        vp: ffi71::V3dViewport { scale, translate },
        wpos: ffi71::V3dWpos { y_scale: wpos.y_scale, y_offset: wpos.y_offset },
        front_ccw: pk.cfg.clockwise_primitives,
        cull_front: polygon && matches!(st.cull, draw71::Cull::Front | draw71::Cull::FrontAndBack),
        cull_back: polygon && matches!(st.cull, draw71::Cull::Back | draw71::Cull::FrontAndBack),
        offset_tri: st.polygon_offset && polygon,
        offset_units: st.offset_units,
        offset_scale: st.offset_factor,
        offset_clamp: st.offset_clamp,
        line_width: d.line_width,
        depth_enabled: st.depth_test,
        depth_writemask: pk.cfg.z_updates_enable,
        depth_func: compare_code(st.depth_func),
        stencil_enabled: st.stencil_test,
        stencil_back_enabled: st.stencil_test && st.stencil_two_sided,
        colormask,
        blend_color_f16: halves(d.blend_color)?,
        sample_mask: 0xf,
        oq_addr: d.oq_addr,
        ..V3dJob71State::default()
    };
    if let Some([minx, miny, maxx, maxy]) = draw71::scissor_box(&st) {
        (s.scissor, s.scissor_minx, s.scissor_miny, s.scissor_maxx, s.scissor_maxy) = (true, minx, miny, maxx, maxy);
    }
    if st.stencil_test {
        s.stencil_front = face(&st.stencil_front);
        if st.stencil_two_sided {
            s.stencil_back = face(&st.stencil_back);
        }
    }
    if let Some((enables, cfgs, n, write_masks)) = rt {
        (s.per_rt, s.blend_enables, s.blend_cfg, s.n_blend_cfg, s.write_masks) = (true, enables, cfgs, n, write_masks);
    }
    if let Some(b) = pk.blend_cfg[0] {
        s.blend_enabled = true;
        (s.rgb_func, s.rgb_src, s.rgb_dst) =
            (b.color_blend_mode as u32, b.color_blend_src_factor as u32, b.color_blend_dst_factor as u32);
        (s.alpha_func, s.alpha_src, s.alpha_dst) =
            (b.alpha_blend_mode as u32, b.alpha_blend_src_factor as u32, b.alpha_blend_dst_factor as u32);
    }

    /* the programs: attr71's records and record71's description */
    let desc = &p.desc;
    let adm = admit71::admit_draw(
        rev,
        &admit71::Draw {
            attrs: d.attrs,
            cs_reads: p.cs_reads,
            vs_reads: p.vs_reads,
            cs_builtins: desc.cs.uses_vid || desc.cs.uses_iid,
            dummy_addr: d.dummy_addr,
            separate_segments: p.separate_segments,
            programs: *desc,
        },
    )?;
    if [&desc.vs, &desc.cs].iter().any(|v| v.min_input_segments != 1 || v.min_output_segments != 0)
        || [desc.fs.prog, desc.vs.prog, desc.cs.prog].iter().any(|g| g.propagate_nans)
        || desc.fs.sample_rate_shading
    {
        return Err(refuse(REF_RECORD_FIXED));
    }
    if desc.vs.uses_base_instance || desc.cs.uses_base_instance {
        return Err(refuse(REF_BASE_INSTANCE));
    }
    let mut out = DrawView::new();
    for r in adm.attrs.records.iter().take(d.attrs.len().min(ffi71::V3D_MAX_ATTRS)) {
        if r.ty != attr71::TYPE_FLOAT || r.signed || r.normalized || r.read_as_int {
            return Err(refuse(REF_FLOAT_ATTRS));
        }
        out.attrs[out.num_attrs] = ffi71::V3dVertexAttr {
            address: r.address,
            stride: r.stride,
            components: if r.vec_size == 0 { 4 } else { u32::from(r.vec_size) },
            divisor: u32::from(r.divisor),
        };
        out.num_attrs += 1;
    }

    /* the uniform streams: every word must be one 7.1 fills (checked word by
     * word, as uniform71::fill does; nothing is kept) */
    let vp = uniform71::Viewport { scale, translate };
    let none: &[ffi71::V3dJob71Tmu] = &[];
    let (fs_tmu, vs_tmu) = tmu.map_or((none, none), |t| (t.fs, t.vs));
    for (list, words, table) in
        [(p.fs_uniforms, d.fs_words, fs_tmu), (p.vs_uniforms, d.vs_words, vs_tmu), (p.cs_uniforms, d.vs_words, vs_tmu)]
    {
        match tmu {
            /* fill: the texture words are uniform71's refusal */
            None => {
                for w in list {
                    uniform71::word_y(*w, &vp, &wpos, fb.height, words).map_err(named("uniform71"))?;
                }
            }
            /* fill_textured: each texture word of the list is checked
             * against the table first, then every word is uniform71's, a
             * texture word as the CONSTANT v3d_job71 writes for it */
            Some(_) => {
                for w in list {
                    if let Some(r) = tmu_word(w.contents, w.data, table) {
                        r?;
                    }
                }
                for w in list {
                    let w = match tmu_word(w.contents, w.data, table) {
                        None => *w,
                        Some(v) => uniform71::Word { contents: uniform71::CONSTANT, data: v? },
                    };
                    uniform71::word_y(w, &vp, &wpos, fb.height, words).map_err(named("uniform71"))?;
                }
            }
        }
    }

    out.fs = V3dFsProg {
        code: desc.fs.prog.code,
        threads: desc.fs.prog.threads,
        single_seg: desc.fs.prog.single_seg,
        num_inputs: desc.fs.num_varyings,
        flat_shade_flags: p.varyings.flat[0],
        noperspective_flags: p.varyings.noperspective[0],
        centroid_flags: p.varyings.centroid[0],
        flat_shade_flags_hi: p.varyings.flat[1],
        noperspective_flags_hi: p.varyings.noperspective[1],
        centroid_flags_hi: p.varyings.centroid[1],
        writes_z: desc.fs.writes_z,
        disable_ez: desc.fs.disable_ez,
        uses_center_w: desc.fs.uses_center_w,
        lock_scoreboard_on_first_thrsw: desc.fs.lock_scoreboard_on_first_thrsw,
        uses_implicit_point_line_varyings: desc.fs.uses_implicit_point_line_varyings,
        uses_pid: desc.fs.uses_pid,
        uniforms: list_ptr(p.fs_uniforms),
        num_uniforms: p.fs_uniforms.len() as u32,
    };
    let vsp =
        |v: &record71::VertexDesc, reads: [u8; attr71::MAX_ATTRS], vcm: u32, u: &[uniform71::Word]| ffi71::V3dVsProg {
            code: v.prog.code,
            threads: v.prog.threads,
            single_seg: v.prog.single_seg,
            vpm_input_size: v.vpm_input_size,
            vpm_output_size: v.vpm_output_size,
            separate_segments: p.separate_segments,
            vcm_cache_size: vcm,
            uses_vid: v.uses_vid,
            uses_iid: v.uses_iid,
            uses_biid: v.uses_base_instance,
            vattr_sizes: reads,
            uniforms: list_ptr(u),
            num_uniforms: u.len() as u32,
        };
    out.vs = vsp(&desc.vs, p.vs_reads, p.vs_vcm_cache_size, p.vs_uniforms);
    out.cs = vsp(&desc.cs, p.cs_reads, p.cs_vcm_cache_size, p.cs_uniforms);

    /* the planes and targets the draw uses */
    open.z.draw(st.depth_test, st.depth_test && st.depth_write);
    let s_writes = face_writes(&st.stencil_front) || (st.stencil_two_sided && face_writes(&st.stencil_back));
    open.s.draw(st.stencil_test, st.stencil_test && s_writes);
    open.touched = true;

    let (indexed, index_type, index_buffer, index_buffer_bytes, index_offset) = match d.prim.indices {
        Some(i) => {
            let (ty, _) = prim71::index_type(i.gl_type).map_err(named("prim71"))?;
            (true, u32::from(ty), i.addr, i.size as u32, i.offset as u32)
        }
        None => (false, 0, 0, 0, 0),
    };
    out.state = s;
    out.fs_uniforms = p.fs_uniforms;
    out.vs_uniforms = p.vs_uniforms;
    out.cs_uniforms = p.cs_uniforms;
    out.vs_words = lent.vs_words;
    out.fs_words = lent.fs_words;
    out.prim = u32::from(mode);
    out.count = d.prim.count as u32;
    out.first = if indexed { 0 } else { d.prim.first as u32 };
    out.indexed = indexed;
    out.index_type = index_type;
    out.index_buffer = index_buffer;
    out.index_buffer_bytes = index_buffer_bytes;
    out.index_offset = index_offset;
    out.instances = d.prim.instances as u32;
    out.vs_writes_psiz = desc.point_size;
    out.is_clear = is_clear;
    Ok(out)
}

const GL_TRIANGLE_FAN: u32 = 6;

/// The clear quad of clearplan71's `Draw`.
fn clear_quad<'a>(
    fr: &Frame,
    fb: &Framebuffer<'_>,
    rev: record71::Revision,
    q: &ClearQuad<'a>,
    req: &ClearReq,
    cd: &clearplan71::ClearDraw,
    open: &mut Open,
) -> Result<DrawView<'a>, Refusal> {
    let nt = fb.colors.len();
    /* the one mask: what the quad writes of each target with a buffer */
    let mut masks = [0u8; ffi71::V3D_JOB71_MAX_RTS];
    for (i, m) in masks.iter_mut().enumerate().take(nt) {
        let has_alpha = fr.rows()[i].1.has_alpha;
        if cd.targets & (1 << i) != 0 {
            *m = cd.color_masks[i] & if has_alpha { 0xf } else { 0x7 };
        }
    }
    let mask = one_mask(fb, masks[..nt].iter().copied())? as u8;
    let stencil = cd.stencil.then(|| (req.stencil.unwrap_or(0) & 0xff, u32::from(cd.stencil_mask)));
    let mut st = draw71::DrawState::blitter_clear(fb.width, fb.height, fb.flip_y, nt as u32, mask, stencil);
    if cd.depth {
        st.depth_test = true;
        st.depth_func = draw71::Compare::Always;
        st.depth_write = true;
    }
    let z = if cd.depth { 2.0 * req.depth.unwrap_or(1.0) - 1.0 } else { 0.0 };
    let r = cd.rect;
    let (w, h) = (fb.width as f32, fb.height as f32);
    let x0 = 2.0 * r.x as f32 / w - 1.0;
    let x1 = 2.0 * (r.x + r.w) as f32 / w - 1.0;
    let y0 = 2.0 * r.y as f32 / h - 1.0;
    let y1 = 2.0 * (r.y + r.h) as f32 / h - 1.0;
    let color = req.color.unwrap_or([0.0; 4]);
    /* one colour for the quad: alpha 1 where a target has none (its mask
     * leaves alpha alone anyway) */
    let all_alpha = fr.rows().iter().all(|(_, r)| r.has_alpha);
    let fs_words = clear_rgba(color, all_alpha).map(f32::to_bits);
    let attrs = [q.attr];
    let d = DrawIn {
        state: st,
        line_width: 0.0,
        blend_color: [0.0; 4],
        program: q.program,
        attrs: &attrs,
        dummy_addr: q.dummy_addr,
        prim: prim71::Draw::arrays(GL_TRIANGLE_FAN, 0, 4),
        vs_words: &[],
        fs_words: &fs_words,
        oq_addr: 0,
    };
    let lent = Lent { program: q.program, vs_words: &[], fs_words: &[] };
    let mut fd = build_draw(fr, fb, rev, &d, lent, None, open, true)?;
    fd.clear_words = fs_words;
    fd.quad = Some([[x0, y0, z, 1.0], [x1, y0, z, 1.0], [x1, y1, z, 1.0], [x0, y1, z, 1.0]]);
    Ok(fd)
}

/// The job's clear descriptor and the history after it.
fn end_job(fr: &Frame, hist: &History, open: &Open) -> Result<(V3dJob71Clear, History), Refusal> {
    let job = zskeep71::Job71 { z: open.z, s: open.s, discard: false };
    let dec = zskeep71::decide(&fr.zs, hist.z, hist.s, &job).map_err(zs_err)?;
    let f = dec.frame();
    let mut c = V3dJob71Clear::default();
    let mut after = *hist;
    for (n, rt) in fr.target.rt.iter().enumerate().take(fr.target.rts as usize) {
        if rt.address == 0 {
            continue;
        }
        match open.colors[n] {
            Some(w) => c.color[n] = w,
            None if hist.colors[n] => c.load_rts |= 1 << n,
            None => {}
        }
        after.colors[n] = true;
    }
    if f.zs_surface {
        let aspects = |z: bool, s: bool| {
            (if z { ffi71::V3D_JOB71_ZS_DEPTH } else { 0 }) | (if s { ffi71::V3D_JOB71_ZS_STENCIL } else { 0 })
        };
        c.zs_load = f.zs_load_z || f.zs_load_s;
        c.zs_store = f.zs_store_z || f.zs_store_s;
        c.zs_load_aspects = if c.zs_load { aspects(f.zs_load_z, f.zs_load_s) } else { 0 };
        c.zs_store_aspects = if c.zs_store { aspects(f.zs_store_z, f.zs_store_s) } else { 0 };
    }
    if f.stencil_surface {
        (c.s_load, c.s_store) = (f.stencil_load, f.stencil_store);
    }
    /* the start values: a clear's, zskeep71's 1.0 for an undefined depth the
     * job uses, 0 (Mesa's zeroed job) for a plane loaded or unused */
    c.z = match dec.z.start {
        zskeep71::Start71::Clear(v) => f32::from_bits(v),
        zskeep71::Start71::Undefined if open.z.needs() => f32::from_bits(f.z_clear_bits),
        _ => 0.0,
    };
    c.stencil = match dec.s.start {
        zskeep71::Start71::Clear(v) => v & 0xff,
        _ => 0,
    };
    c.zs_cleared = (fr.zs.depth || fr.zs.stencil) && !c.zs_load && !c.s_load;
    after.z = dec.z.next;
    after.s = dec.s.next;
    Ok((c, after))
}

/// The open job handed to the sink; the scratch is free again after.
fn hand<'a, F>(
    fr: &Frame,
    hist: &History,
    open: &Open,
    draws: &[DrawView<'a>],
    sink: &mut F,
) -> Result<History, Refusal>
where
    F: FnMut(&JobView<'_, 'a>) -> Result<(), Refusal>,
{
    let (clear, after) = end_job(fr, hist, open)?;
    sink(&JobView { target: fr.target, draws: &draws[..open.draws], clear, after })?;
    Ok(after)
}

/// A draw into the open job's next scratch slot, or `Full`.
fn place<'a>(draws: &mut [DrawView<'a>], open: &mut Open, d: DrawView<'a>, op: usize) -> Result<(), FillEach> {
    let slot = draws.get_mut(open.draws).ok_or(FillEach::Full { op })?;
    *slot = d;
    open.draws += 1;
    Ok(())
}

/// Fill the jobs of one flush of `fb` (see the module docs) and hand each to
/// `sink` as it closes. `hist` is what the buffers hold before the flush;
/// each job's [`JobView::after`] is the next job's. `quad` draws the clears
/// the tile buffer cannot do. `draws` is the scratch a job's draws are
/// written to (one slot for each GL draw and clear quad of the job); the
/// slots are reused for the next job once the sink returns. A flush with
/// nothing to do hands nothing. Stops at the first refusal (the flush's or
/// the sink's) or with [`FillEach::Full`] when a job has more draws than
/// `draws` has slots.
pub fn fill_each<'a, F>(
    fb: &Framebuffer<'_>,
    rev: record71::Revision,
    hist: &History,
    quad: &ClearQuad<'a>,
    ops: &'a [Op<'a>],
    draws: &mut [DrawView<'a>],
    mut sink: F,
) -> Result<(), FillEach>
where
    F: FnMut(&JobView<'_, 'a>) -> Result<(), Refusal>,
{
    fill_core(fb, rev, hist, quad, ops, None, draws, &mut sink)
}

/// A fill between two operations: the framebuffer's rows, what its buffers
/// hold once the jobs handed so far have run, and the open job. [`fill_each`]
/// is [`Running::begin`], a [`Running::step`] per operation and
/// [`Running::end`]; a caller that keeps the value between two calls
/// continues the same fill with the operations that came since, without the
/// earlier ones (the table's admission check, src/v3d/table71.rs; [`Walk`]).
/// Only the
/// draw slots a call wrote are read by it: the sink of a job that began in an
/// earlier call is handed the scratch's first slots as they are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Running {
    fr: Frame,
    hist: History,
    open: Open,
    next_tmu: usize,
}

impl Running {
    /// The fill of `fb` before its first operation; `hist` is what the
    /// buffers hold.
    pub fn begin(fb: &Framebuffer<'_>, hist: &History) -> Result<Running, Refusal> {
        Ok(Running { fr: frame(fb)?, hist: *hist, open: Open::new(), next_tmu: 0 })
    }

    /// The draws of the open job: the scratch's first slots.
    pub fn open_draws(&self) -> usize {
        self.open.draws
    }

    /// One more operation, `ops[n]` of the flush (`fb`, `rev`, `quad` and
    /// `tex` as [`Running::begin`]'s fill was given them). A job the
    /// operation closes is handed to `sink`. After an error the value is
    /// not a fill any more.
    #[allow(clippy::too_many_arguments)]
    pub fn step<'a, F>(
        &mut self,
        fb: &Framebuffer<'_>,
        rev: record71::Revision,
        quad: &ClearQuad<'a>,
        n: usize,
        op: &'a Op<'a>,
        tex: Option<&[DrawTmu<'_>]>,
        draws: &mut [DrawView<'a>],
        sink: &mut F,
    ) -> Result<(), FillEach>
    where
        F: FnMut(&JobView<'_, 'a>) -> Result<(), Refusal>,
    {
        #[cfg(feature = "host-test")]
        VISITS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        let nt = fb.colors.len();
        match op {
            Op::Draw(d) => {
                let d: &'a DrawIn<'a> = d;
                let t = match tex {
                    None => None,
                    Some(list) => {
                        let t = list.get(self.next_tmu).copied().ok_or_else(|| refuse(REF_TMU_COUNT))?;
                        self.next_tmu += 1;
                        Some(t)
                    }
                };
                let lent = Lent { program: d.program, vs_words: d.vs_words, fs_words: d.fs_words };
                let fd = build_draw(&self.fr, fb, rev, d, lent, t.as_ref(), &mut self.open, false)?;
                place(draws, &mut self.open, fd, n)?;
            }
            Op::Clear(req) => {
                let mut targets = [clearplan71::TargetIn { cleared: false, mask: 0 }; clearplan71::MAX_TARGETS];
                for (i, c) in fb.colors.iter().enumerate() {
                    /* an RT with no buffer (a GL_NONE draw buffer) holds
                     * nothing a clear could keep or lose: it counts as
                     * cleared whole, so {ATT0, NONE, ATT2} is the tile
                     * clear of RT 0 and RT 2, as Mesa's (v3d_tlb_clear
                     * skips a NULL cbuf). Counted as not cleared it made the
                     * clear quad, whose program writes RT 0 only, and RT 2
                     * kept its old colour (gl_test 106 on the Pi 5). The
                     * clear never writes it: the tile clear below and the
                     * quad's one mask skip address 0. */
                    targets[i] = if c.address == 0 {
                        clearplan71::TargetIn { cleared: req.color.is_some(), mask: clearplan71::MASK_RGBA }
                    } else {
                        clearplan71::TargetIn {
                            cleared: req.color.is_some() && req.draw_buffers & (1 << i) != 0,
                            mask: plan_mask(req.color_mask, self.fr.rows()[i].1.has_alpha),
                        }
                    };
                }
                let (x, y, w, h) = req.scissor.map_or((0, 0, 0, 0), |s| (s[0], s[1], s[2], s[3]));
                let plan = clearplan71::plan_clear(&clearplan71::ClearIn {
                    fb_w: fb.width,
                    fb_h: fb.height,
                    n_targets: nt,
                    targets,
                    has_depth: self.fr.zs.depth,
                    has_stencil: self.fr.zs.stencil,
                    clear_depth: req.depth.is_some(),
                    clear_stencil: req.stencil.is_some(),
                    depth_mask: req.depth_mask,
                    stencil_mask: req.stencil_mask,
                    scissor: clearplan71::ScissorIn { enabled: req.scissor.is_some(), x, y, w, h },
                    ds_valid: self.open.z.needs() || self.open.s.needs(),
                    draws_queued: self.open.draws != 0,
                })
                .map_err(named("clearplan71"))?;
                match plan {
                    clearplan71::ClearPlan::Nothing => {}
                    clearplan71::ClearPlan::TileClear { targets: tt, depth, stencil, new_job } => {
                        if new_job {
                            self.hist = hand(&self.fr, &self.hist, &self.open, draws, sink)?;
                            self.open = Open::new();
                        }
                        let zk = |on: bool, v: u32| {
                            if on {
                                zskeep71::ClearKind71::Full(v)
                            } else {
                                zskeep71::ClearKind71::None
                            }
                        };
                        let route = zskeep71::route_clear(
                            &self.fr.zs,
                            self.open.draws != 0,
                            tt != 0,
                            zk(depth, req.depth.unwrap_or(1.0).clamp(0.0, 1.0).to_bits()),
                            zk(stencil, req.stencil.unwrap_or(0) & 0xff),
                        )
                        .map_err(zs_err)?;
                        self.open.z.apply(route.z);
                        self.open.s.apply(route.s);
                        for i in 0..nt {
                            if tt & (1 << i) == 0 || fb.colors[i].address == 0 {
                                continue;
                            }
                            let (rt, row) = &self.fr.rows()[i];
                            let words = rt71::clear_words71(
                                rt,
                                rt71::ClearColor::Float(clear_rgba(req.color.unwrap_or([0.0; 4]), row.has_alpha)),
                            )
                            .map_err(|e| rt_err(e.as_str()))?;
                            self.open.colors[i] = Some(words.words);
                        }
                        self.open.touched = true;
                    }
                    clearplan71::ClearPlan::Draw(cd) => {
                        let kind =
                            |on: bool| if on { zskeep71::ClearKind71::Partial } else { zskeep71::ClearKind71::None };
                        let route = zskeep71::route_clear(
                            &self.fr.zs,
                            self.open.draws != 0,
                            false,
                            kind(cd.depth),
                            kind(cd.stencil),
                        )
                        .map_err(zs_err)?;
                        let fd = clear_quad(&self.fr, fb, rev, quad, req, &cd, &mut self.open)?;
                        /* the quad's own draw state already marked a depth
                         * write and a stencil write; the routes add the
                         * partial-clear use */
                        self.open.z.apply(route.z);
                        self.open.s.apply(route.s);
                        place(draws, &mut self.open, fd, n)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// The flush ends here: the open job, when it holds anything, is handed
    /// to `sink`. The value is left as it is, so the fill can go on with a
    /// later operation.
    pub fn end<'a, F>(&self, tex: Option<&[DrawTmu<'_>]>, draws: &[DrawView<'a>], sink: &mut F) -> Result<(), FillEach>
    where
        F: FnMut(&JobView<'_, 'a>) -> Result<(), Refusal>,
    {
        if tex.is_some_and(|list| list.len() != self.next_tmu) {
            return Err(refuse(REF_TMU_COUNT).into());
        }
        if self.open.touched {
            hand(&self.fr, &self.hist, &self.open, draws, sink)?;
        }
        Ok(())
    }
}

/// The operations filled since the process started ([`Running::step`]'s
/// calls), for a test that counts what a flush visits
/// (tests/v3d71_flush_once.rs).
#[cfg(feature = "host-test")]
static VISITS: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

#[cfg(feature = "host-test")]
pub fn visits() -> usize {
    VISITS.load(core::sync::atomic::Ordering::Relaxed)
}

/// A job [`Walk::next_job`] hands: [`JobView`]'s values, its draws the first
/// `draws` slots of the scratch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClosedJob {
    pub target: V3dJob71Target,
    pub clear: V3dJob71Clear,
    pub after: History,
    pub draws: usize,
}

impl ClosedJob {
    /// The job with its draws in `scratch`, the slots the walk filled.
    pub fn view<'v, 'a>(&self, scratch: &'v [DrawView<'a>]) -> JobView<'v, 'a> {
        JobView { target: self.target, draws: &scratch[..self.draws], clear: self.clear, after: self.after }
    }
}

/// [`fill_each`] a job at a time: each [`Walk::next_job`] goes on from the
/// operation after the one that closed the job before, so a flush fills
/// every operation once, however many jobs it has. The jobs, their order and
/// the end (all handed, a refusal, a full scratch) are [`fill_each`]'s.
///
/// Between two calls the job's slots are the caller's, to read and to write:
/// the operation that closes a job is a clear of the tile buffer and fills
/// no slot, and the next job's draws are written over them.
#[derive(Clone, Debug)]
pub struct Walk {
    run: Running,
    /// The next operation.
    next: usize,
    /// The fill's end was reached.
    ended: bool,
    /// What the operation that closed the job handed last was refused for:
    /// the job before it stands, so it is the next call's answer.
    late: Option<FillEach>,
}

impl Walk {
    /// The fill of `fb` before its first operation; `hist` is what the
    /// buffers hold.
    pub fn begin(fb: &Framebuffer<'_>, hist: &History) -> Result<Walk, Refusal> {
        Ok(Walk { run: Running::begin(fb, hist)?, next: 0, ended: false, late: None })
    }

    /// The next job, or `None` behind the last. The arguments are the same
    /// at every call (`fb` [`Walk::begin`]'s). After an error the walk is
    /// over.
    pub fn next_job<'a>(
        &mut self,
        fb: &Framebuffer<'_>,
        rev: record71::Revision,
        quad: &ClearQuad<'a>,
        ops: &'a [Op<'a>],
        draws: &mut [DrawView<'a>],
    ) -> Result<Option<ClosedJob>, FillEach> {
        if let Some(e) = self.late.take() {
            return Err(e);
        }
        while !self.ended {
            let mut job = None;
            let mut sink = |j: &JobView<'_, 'a>| {
                job = Some(ClosedJob { target: j.target, clear: j.clear, after: j.after, draws: j.draws.len() });
                Ok(())
            };
            let n = self.next;
            let r = match ops.get(n) {
                Some(op) => {
                    self.next += 1;
                    self.run.step(fb, rev, quad, n, op, None, draws, &mut sink)
                }
                None => {
                    self.ended = true;
                    self.run.end(None, draws, &mut sink)
                }
            };
            if job.is_some() {
                self.late = r.err();
                return Ok(job);
            }
            r?;
        }
        Ok(None)
    }
}

/// [`fill_each`] with the draws' TMU tables (`tex` given: one per
/// [`Op::Draw`], in order) or without (`None`: the refusal of every texture
/// word).
#[allow(clippy::too_many_arguments)]
fn fill_core<'a, F>(
    fb: &Framebuffer<'_>,
    rev: record71::Revision,
    hist: &History,
    quad: &ClearQuad<'a>,
    ops: &'a [Op<'a>],
    tex: Option<&[DrawTmu<'_>]>,
    draws: &mut [DrawView<'a>],
    sink: &mut F,
) -> Result<(), FillEach>
where
    F: FnMut(&JobView<'_, 'a>) -> Result<(), Refusal>,
{
    let mut run = Running::begin(fb, hist)?;
    for (n, op) in ops.iter().enumerate() {
        run.step(fb, rev, quad, n, op, tex, draws, sink)?;
    }
    run.end(tex, draws, sink)
}

/// Fill the jobs of one flush of `fb`, collected: the host-test form of
/// [`fill_each`], with a scratch of one slot for each op, so it is never
/// full. An empty result is a flush with nothing to do.
#[cfg(feature = "host-test")]
pub fn fill(
    fb: &Framebuffer<'_>,
    rev: record71::Revision,
    hist: &History,
    quad: &ClearQuad<'_>,
    ops: &[Op<'_>],
) -> Result<Vec<FilledJob>, Refusal> {
    let mut scratch = vec![DrawView::new(); ops.len().max(1)];
    let mut jobs = Vec::new();
    let r = fill_each(fb, rev, hist, quad, ops, &mut scratch, |j| {
        jobs.push(FilledJob::from_view(j));
        Ok(())
    });
    match r {
        Ok(()) => Ok(jobs),
        Err(FillEach::Refused(r)) => Err(r),
        Err(FillEach::Full { op }) => unreachable!("fill71::fill: a scratch of one slot an op is full at op {op}"),
    }
}

/* ---- textured draws (P10) ------------------------------------------------------ */

/// One draw's sampler bindings, as `v3d_job71_draw` takes them: the
/// fragment stream's (`tmu`) and the vertex and coordinate streams'
/// (`vs_tmu`). Empty: a draw that samples nothing.
#[derive(Clone, Copy, Debug, Default)]
pub struct DrawTmu<'a> {
    pub fs: &'a [ffi71::V3dJob71Tmu],
    pub vs: &'a [ffi71::V3dJob71Tmu],
}

/// A stage's TMU table names each sampler unit once.
fn units_once(tmu: &[DrawTmu<'_>]) -> Result<(), Refusal> {
    for t in tmu {
        for table in [t.fs, t.vs] {
            if table.iter().enumerate().any(|(i, a)| table[..i].iter().any(|b| b.unit == a.unit)) {
                return Err(refuse(REF_TMU_TWICE));
            }
        }
    }
    Ok(())
}

/// [`fill_each`] for draws that sample textures: `tmu` holds one
/// [`DrawTmu`] per [`Op::Draw`] of `ops`, in order (an empty one for a draw
/// without textures). See the module docs, "Textured draws (P10)". The
/// views' lists are the programs' own, texture words included; the sink
/// gives `v3d_job71_draw` the tables (a view's GL draws take `tmu`'s
/// entries in order, counted over the flush; a clear quad takes none).
#[allow(clippy::too_many_arguments)]
pub fn fill_each_textured<'a, F>(
    fb: &Framebuffer<'_>,
    rev: record71::Revision,
    hist: &History,
    quad: &ClearQuad<'a>,
    ops: &'a [Op<'a>],
    tmu: &[DrawTmu<'_>],
    draws: &mut [DrawView<'a>],
    mut sink: F,
) -> Result<(), FillEach>
where
    F: FnMut(&JobView<'_, 'a>) -> Result<(), Refusal>,
{
    units_once(tmu)?;
    fill_core(fb, rev, hist, quad, ops, Some(tmu), draws, &mut sink)
}

/// One job of [`fill_textured`]: the job and, per draw of
/// [`FilledJob::draws`], its sampler bindings (empty for a clear quad).
#[cfg(feature = "host-test")]
#[derive(Debug)]
pub struct TexFilledJob<'a> {
    pub job: FilledJob,
    pub tmu: Vec<DrawTmu<'a>>,
}

#[cfg(feature = "host-test")]
impl TexFilledJob<'_> {
    /// Draw `n`'s `struct v3d_job71_draw` ([`FilledDraw::ffi`]) with its
    /// TMU tables; the pointers point into `self` and the caller's tables.
    pub fn ffi(&self, n: usize) -> V3dJob71Draw {
        let mut d = self.job.draws[n].ffi();
        let t = self.tmu[n];
        let ptr = |v: &[ffi71::V3dJob71Tmu]| if v.is_empty() { core::ptr::null() } else { v.as_ptr() };
        (d.tmu, d.num_tmu) = (ptr(t.fs), t.fs.len() as u32);
        (d.vs_tmu, d.num_vs_tmu) = (ptr(t.vs), t.vs.len() as u32);
        d
    }
}

/// [`fill`] for draws that sample textures: `tmu` holds one [`DrawTmu`]
/// per [`Op::Draw`] of `ops`, in order (an empty one for a draw without
/// textures). See the module docs, "Textured draws (P10)".
#[cfg(feature = "host-test")]
pub fn fill_textured<'t>(
    fb: &Framebuffer<'_>,
    rev: record71::Revision,
    hist: &History,
    quad: &ClearQuad<'_>,
    ops: &[Op<'_>],
    tmu: &[DrawTmu<'t>],
) -> Result<Vec<TexFilledJob<'t>>, Refusal> {
    units_once(tmu)?;
    let mut scratch = vec![DrawView::new(); ops.len().max(1)];
    let mut jobs = Vec::new();
    let mut next = 0usize;
    let r = fill_core(fb, rev, hist, quad, ops, Some(tmu), &mut scratch, &mut |j: &JobView<'_, '_>| {
        /* a GL draw takes the next table, a clear quad none (fill_core
         * checked the count) */
        let tables = j
            .draws
            .iter()
            .map(|d| {
                if d.is_clear {
                    DrawTmu::default()
                } else {
                    next += 1;
                    tmu.get(next - 1).copied().unwrap_or_default()
                }
            })
            .collect();
        jobs.push(TexFilledJob { job: FilledJob::from_view(j), tmu: tables });
        Ok(())
    });
    match r {
        Ok(()) => Ok(jobs),
        Err(FillEach::Refused(r)) => Err(r),
        Err(FillEach::Full { op }) => {
            unreachable!("fill71::fill_textured: a scratch of one slot an op is full at op {op}")
        }
    }
}

/// The word v3d_job71 writes for a texture uniform (`contents` 40, 41 or
/// 44 to 47) of a stream bound to `table`, or the refusal for what it would
/// not write (v3d_job71.c `tmu_config` and `write_uniforms`). `None`: not a
/// texture uniform.
pub fn tmu_word(contents: u32, data: u32, table: &[ffi71::V3dJob71Tmu]) -> Option<Result<u32, Refusal>> {
    use uniform71::{TEXTURE_ARRAY_SIZE, TEXTURE_DEPTH, TEXTURE_HEIGHT, TEXTURE_WIDTH, TMU_CONFIG_P0, TMU_CONFIG_P1};
    let find = |unit: u32| table.iter().find(|t| t.unit == unit).ok_or_else(|| refuse(REF_TMU_UNIT));
    Some(match contents {
        TMU_CONFIG_P0 | TMU_CONFIG_P1 => find(data >> 24).and_then(|t| {
            let p0 = contents == TMU_CONFIG_P0;
            let fields = if p0 { 0xf } else { 0x7 };
            let addr = if p0 { t.tex_state } else { t.sampler };
            let payload = data & 0x00ff_ffff;
            if addr == 0 || addr & fields != 0 {
                Err(refuse(REF_TMU_ADDRESS))
            } else if payload & !fields != 0 {
                Err(refuse(REF_TMU_PAYLOAD))
            } else {
                Ok(addr | payload)
            }
        }),
        TEXTURE_WIDTH | TEXTURE_HEIGHT | TEXTURE_DEPTH | TEXTURE_ARRAY_SIZE => find(data).and_then(|t| {
            let v = match contents {
                TEXTURE_WIDTH => t.width,
                TEXTURE_HEIGHT => t.height,
                TEXTURE_DEPTH => t.depth,
                _ => t.array_size,
            };
            if v == 0 {
                Err(refuse(REF_TMU_SIZE))
            } else {
                Ok(v)
            }
        }),
        _ => return None,
    })
}
