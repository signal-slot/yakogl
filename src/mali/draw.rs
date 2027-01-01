// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! What a frame builder is given: one draw, its targets, its textures and
//! its shaders' uniform and sysval needs, as GL state in the words Mesa's
//! gallium driver keeps it before any descriptor is packed
//! (docs/notes/mali-arch7-backend.md, section 3). The back end
//! (src/mali/backend.rs) translates the GL core's draw into these types; an
//! arch's builder turns them into its descriptors and its submission: the
//! Mali-G610's (Valhall, arch 10, a command stream) is src/mali/frame.rs.
//!
//! Nothing here depends on how an arch lays out a descriptor. An arch's
//! descriptor values of one of these types (a target format's tile-buffer
//! and writeback formats, a texture's descriptor and planes, a topology's
//! draw mode) are that arch's builder's own `impl` blocks, not this file's.
//! The genxml enums named here are those v7.xml and v10.xml state
//! identically (the comparison of the two, the note's section 2), the
//! generated `genxml::shared` module, and this file imports from no other:
//! the compiler keeps an arch's type off the boundary. A fact an arch's
//! descriptor is derived from is stated as the fact (a texture's
//! [`TexelLayout`], not v10's clump format; a stage's [`StageInfo`], not an
//! arch's shader registers).
//!
//! The types are those frame.rs defined before the arch split, moved
//! unchanged; frame.rs re-exports them, so `frame::Target` and the other
//! paths stay.

use super::genxml::shared::{Func, MipmapMode, RtClear, SamplePattern, StencilOp, WrapMode};
use super::genxml::v10::Format;

/// A system value a shader reads from its sysval block (Mesa's
/// `PAN_SYSVAL_*`, uploaded by `panfrost_upload_sysvals`,
/// pan_cmdstream.c:1216-1240), one vec4 slot each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sysval {
    /// The viewport scale, x y z (pan_cmdstream.c:989-998).
    ViewportScale,
    /// The viewport offset, x y z (pan_cmdstream.c:1001-1010).
    ViewportOffset,
    /// The GL blend colour, r g b a (`panfrost_upload_blend_constants_sysval`,
    /// Mesa 26.2.1 pan_cmdstream.c:1281-1287): a fragment shader's first
    /// sysval slot whether it blends or not (pan_nir_lower_sysvals.c:258-261),
    /// pushed as its first four FAU words (`bi_pick_blend_constants`,
    /// bi_opt_push_ubo.c:91-114).
    BlendConstants,
    /// The size of the stage's texture `texture` at the level its look-ups
    /// count from, as ints: `dims` of its width, height and depth, then an
    /// array's layers (`panfrost_upload_txs_sysval`, pan_cmdstream.c:
    /// 1085-1125): what `textureSize` reads below arch 9.
    TextureSize { texture: usize, dims: usize, array: bool },
}

/// One 32-bit word of a shader's push constants (FAU), in FAU order: a
/// component of one slot of its sysval block (a relocation of the sysval
/// UBO), a word of the stage's uniform block (a relocation of UBO 0), or an
/// immediate the compiler promoted. Mesa copies the relocations from the
/// blocks it uploaded and the immediate as it is (`panfrost_emit_const_buf`,
/// Mesa 26.2.1 pan_cmdstream.c:1590-1651: `pan_fau_foreach_reloc`,
/// `pan_fau_foreach_imm`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PushWord {
    Sysval {
        sysval: usize,
        component: usize,
    },
    Constant(u32),
    /// Dword `dword` of the stage's GL uniform storage (the draw's
    /// `DrawCall::vs_uniforms` / `fs_uniforms`), as it is.
    Uniform {
        dword: usize,
    },
    /// Two dwords of the GL uniform storage as fp16, the first in the low
    /// half (Mesa's fp16 uniform block, `LowerPrecisionFloat16Uniforms`;
    /// st/mesa converts at glUniform time with `_mesa_float_to_half`,
    /// round to nearest even); `None` is a zero half.
    UniformHalves {
        lo: usize,
        hi: Option<usize>,
    },
    /// Component `component` of gl_FragCoord's y transform, the state
    /// uniform `gl_FbWposYTransform` (Mesa 26.2.1 prog_statevars.c:736-751,
    /// `STATE_FB_WPOS_Y_TRANSFORM`): `(1, 0, -1, height)` for a target stored
    /// bottom-up, `(-1, height, 1, 0)` for one stored top-down
    /// ([`DrawCall::flip_y`], Mesa's `FlipY`); [`fb_wpos_y_transform`].
    FbWposYTransform {
        component: usize,
    },
}

/// What a compiled stage needs from the descriptors and the frame that no
/// arch's shader registers hold: its sysvals, push words and uniform block,
/// its varyings, its outputs and what it writes (Mesa's `pan_shader_info`
/// outside its `bifrost`/`valhall` unions). An arch's meta adds its
/// registers (the G610's: src/mali/frame.rs `ShaderMeta`).
#[derive(Clone, Copy, Debug)]
pub struct StageInfo<'a> {
    /// The sysval block the shader's resource table names as its last UBO
    /// (UBO 0 without a [`StageInfo::ubo`] block, else UBO 1).
    pub sysvals: &'a [Sysval],
    /// The push constants, in FAU order.
    pub push: &'a [PushWord],
    /// The uniform block the shader loads from memory (UBO 0 of its
    /// resource table), in Mesa's packed layout; empty when every uniform
    /// read is pushed (Mesa's `ubo_mask` bit 0 clear: no block uploaded).
    pub ubo: &'a [UboRow],
    /// Vertex: the varyings written; fragment: read.
    pub varyings: u32,
    /// Vertex: the bytes of one vertex's generic varyings
    /// (`varyings.formats.generic_size_B`, the IDVS VARY_SIZE register;
    /// pan_nir_collect_varyings.c:415-444).
    pub varying_bytes: u32,
    /// Vertex, when the shader writes gl_PointSize (Mesa's
    /// `vs.writes_point_size`): the byte offset of the position program
    /// without the point size store (`vs.no_psiz_offset`), which a draw
    /// that is not of points runs. The program at offset 0 stores the
    /// point size.
    pub no_psiz_offset: Option<u32>,
    /// Fragment: the colour outputs written, bit n for target n.
    pub colour_outputs: u32,
    /// The shader samples one texture or more, texture i at index i of its
    /// stage's texture and sampler tables ([`DrawCall::textures`],
    /// [`DrawCall::vs_textures`]).
    pub samples_texture: bool,
    /// Mesa's `contains_barrier`: a barrier, or a fragment shader whose quads
    /// need their helper invocations (NIR's
    /// `needs_coarse_quad_helper_invocations`, an implicit-LOD look-up;
    /// `pan_shader_update_info`, Mesa 26.2.1 pan_compiler.c:217-218, 276):
    /// the SPD's "Requires helper threads" (pan_cmdstream.c:4518-4519).
    pub requires_helper_threads: bool,
    /// Fragment: anything that changes the depth/stencil pass or has a side
    /// effect. Only none is built.
    pub can_discard: bool,
    /// Fragment: the program loads a varying flat (Mesa's
    /// `info.bifrost.uses_flat_shading`): the draw allows no rotating
    /// primitives (`allow_rotating_primitives`, Mesa 26.2.1
    /// pan_cmdstream.h:311-317), so a flat value comes from the provoking
    /// vertex GL names.
    pub uses_flat_shading: bool,
    pub writes_depth: bool,
    pub writes_stencil: bool,
    pub writes_coverage: bool,
    pub writes_global: bool,
}

/// The word of one sysval component for this draw. `flip_height` is the
/// target's height when it is top-down ([`DrawCall::flip_y`]); `textures`
/// the stage's.
#[inline]
pub fn sysval(
    s: Sysval,
    component: usize,
    v: &Viewport,
    flip_height: Option<u32>,
    blend_color: &[f32; 4],
    textures: &[SampledTexture],
) -> u32 {
    if let Sysval::TextureSize { texture, dims, array } = s {
        /* a texture the draw does not bind has no size */
        let Some(t) = textures.get(texture) else { return 0 };
        let depth = if t.volume { t.faces } else { 1 };
        return match component {
            c if c < dims => [t.width, t.height, depth].get(c).copied().unwrap_or(0),
            c if c == dims && array => t.faces,
            _ => 0,
        };
    }
    /* _mesa_get_viewport_xform (Mesa 26.2.1, src/mesa/main/viewport.c:535-561): GL's
     * lower-left origin, depth -1..1 */
    let mut half = [0.5 * v.width as f32, 0.5 * v.height as f32, 0.5 * (v.far - v.near)];
    let mut centre = [half[0] + v.x as f32, half[1] + v.y as f32, 0.5 * (v.near + v.far)];
    /* st_update_viewport for Y_0_TOP (st_atom_viewport.c:63-68) */
    if let Some(h) = flip_height {
        half[1] = -half[1];
        centre[1] = h as f32 - centre[1];
    }
    let value = match (s, component) {
        (Sysval::ViewportScale, c @ 0..=2) => half[c],
        (Sysval::ViewportOffset, c @ 0..=2) => centre[c],
        (Sysval::BlendConstants, c @ 0..=3) => blend_color[c],
        /* the fourth lane, which Mesa leaves as its stack had it */
        _ => 0.0,
    };
    value.to_bits()
}

/// The value of one push word for draw `d` (the stage's sysval block
/// `sysvals`, its GL uniform storage `uniforms` and its textures, the target
/// `target_height` rows high): what `panfrost_emit_const_buf` copies into the push block
/// (Mesa 26.2.1 pan_cmdstream.c:1590-1651) on every arch. The caller has
/// checked that the word names a slot of `sysvals` and dwords of
/// `uniforms`.
#[inline]
pub fn push_word<P>(
    w: PushWord,
    sysvals: &[Sysval],
    d: &DrawCall<'_, P>,
    target_height: u32,
    uniforms: &[u32],
    textures: &[SampledTexture],
) -> u32 {
    let flip = d.flip_y.then_some(target_height);
    match w {
        PushWord::Sysval { sysval: s, component } => {
            sysval(sysvals[s], component, &d.viewport, flip, &d.blend_color, textures)
        }
        PushWord::Constant(c) => c,
        PushWord::Uniform { dword } => uniforms[dword],
        PushWord::UniformHalves { lo, hi } => {
            let h = |k: Option<usize>| k.map_or(0, |k| f32_to_f16(uniforms[k]) as u32);
            h(Some(lo)) | h(hi) << 16
        }
        PushWord::FbWposYTransform { component } => fb_wpos_y_transform(d.flip_y, target_height, component).to_bits(),
    }
}

/// One uniform, or one element of a uniform array, of the block a shader
/// loads from memory with `LD_PKA` (a uniform array element read at a
/// run-time index, src/shaderc/online/mali/nir_fs.rs; Mesa's UBO 0, which
/// `ubo_mask` bit 0 makes `panfrost_emit_const_buf` upload, Mesa 26.2.1
/// pan_cmdstream.c:1557-1577): `comps` dwords of the stage's GL uniform
/// storage from `dword`, at Mesa's 32-bit `word` of the block, as fp16
/// `halves` (two a word, the low component first, `f32_to_f16`) or whole
/// words. The rows fill the block from word 0 up, in order; the block's
/// bytes are the last row's end ([`ubo_block_bytes`]: the exact `Size` of
/// the Buffer descriptor, 36 for case 122's `vec4 fcols[4]` and `int fidx`,
/// 0dce654a8:tools/mali/board-ref/2026-10-20-mesa-refs/mesa/mesa-uniidxi.pandecode:261).
/// Its fields are the compiler's (`u16`, select.rs `UboRow`), so a stage's
/// meta holds a block of up to 256 rows (src/mali/program.rs `StageMeta`,
/// on the draw's stack) in 2 KiB.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UboRow {
    pub dword: u16,
    pub word: u16,
    pub comps: u16,
    pub halves: bool,
}

impl UboRow {
    /// The 32-bit words the row takes.
    pub const fn words(&self) -> usize {
        let comps = self.comps as usize;
        if self.halves {
            comps.div_ceil(2)
        } else {
            comps
        }
    }

    /// Its first dword in the stage's GL uniform storage.
    pub const fn dword(&self) -> usize {
        self.dword as usize
    }

    /// Its first word in the block.
    pub const fn word(&self) -> usize {
        self.word as usize
    }

    /// Its components.
    pub const fn comps(&self) -> usize {
        self.comps as usize
    }
}

impl UboRow {
    /// Word `k` of the row (`k` < [`UboRow::words`]) from the stage's GL
    /// uniform storage: the dword as it is, or two of them as fp16 halves,
    /// the low first; a half past the row (a float, a vec3's last word) is
    /// zero.
    pub fn value(&self, k: usize, uniforms: &[u32]) -> u32 {
        if self.halves {
            let h = |c: usize| if c < self.comps() { f32_to_f16(uniforms[self.dword() + c]) as u32 } else { 0 };
            h(2 * k) | h(2 * k + 1) << 16
        } else {
            uniforms[self.dword() + k]
        }
    }
}

/// The bytes of a uniform block ([`UboRow`]): through its last row.
pub fn ubo_block_bytes(rows: &[UboRow]) -> usize {
    rows.iter().map(|r| 4 * (r.word() + r.words())).max().unwrap_or(0)
}

/// `_mesa_float_to_half` (yakogl-core's, as above).
pub use yakogl_core::gpu::mali::f32_to_f16;
/// The framebuffer's y transform a fragment shader's `gl_FragCoord` pushes
/// (yakogl-core's, which the code generator's tests read as well).
pub use yakogl_core::gpu::mali::fb_wpos_y_transform;

/// The thread-local storage instances a GPU runs at once: Mesa's
/// `dev->thread_tls_alloc` per core and `dev->core_id_range` cores, which
/// size the frame's buffer ([`tls_total_bytes`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GpuThreads {
    pub per_core: u32,
    pub core_id_range: u32,
}

impl GpuThreads {
    /// From the GPU's thread properties, as every arch's Mesa reads them:
    /// the TLS instances a core are `THREAD_TLS_ALLOC`, or the threads a
    /// core when it is 0 (`pan_query_thread_tls_alloc`, Mesa 26.2.1
    /// src/panfrost/lib/pan_props.c:58-61, and panfrost's own fallback,
    /// src/panfrost/lib/kmod/panfrost_kmod.c:171-174); the core id range is
    /// the highest present core's id plus one (`pan_query_core_id_range`,
    /// pan_props.c:48-55). Which of the GPU's registers an arch has is the
    /// arch's builder's (`frame::GpuThreads::of` for arch 10,
    /// `jm::gpu_threads` for arch 7).
    pub fn from_props(max_threads: u32, tls_alloc: u32, shader_present: u64) -> GpuThreads {
        let per_core = if tls_alloc != 0 { tls_alloc } else { max_threads };
        GpuThreads { per_core, core_id_range: 64 - shader_present.leading_zeros() }
    }
}

/// `pan_get_stack_shift` (Mesa 26.2.1 src/panfrost/lib/pan_scratch.c:45-52):
/// the descriptor's TLS Size, log2 of the 16-byte units a thread's storage
/// takes, rounded up; 0 for none.
pub fn tls_stack_shift(tls_size: u32) -> u32 {
    let units = tls_size.div_ceil(16);
    if units <= 1 {
        0
    } else {
        32 - (units - 1).leading_zeros()
    }
}

/// `pan_get_total_stack_size` (pan_scratch.c:56-65): one thread's storage
/// aligned to 16 bytes and rounded up to a power of two, for every
/// instance of every core. None when it does not fit a `usize`.
pub fn tls_total_bytes(tls_size: u32, threads: GpuThreads) -> Option<usize> {
    if tls_size == 0 {
        return Some(0);
    }
    let per_thread = u64::from(tls_size).next_multiple_of(16).checked_next_power_of_two()?;
    let total = per_thread.checked_mul(u64::from(threads.per_core))?.checked_mul(u64::from(threads.core_id_range))?;
    usize::try_from(total).ok()
}

/// The thread-local storage a frame's local storage descriptor names: its
/// address (4096-aligned, as Mesa's packed addressing requires) and the
/// bytes a thread it was sized for ([`tls_total_bytes`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThreadStorage {
    pub gpu: u64,
    pub tls_size: u32,
}

/// The colour target: linear, one sample.
#[derive(Clone, Copy, Debug)]
pub struct Target {
    pub gpu: u64,
    pub width: u32,
    pub height: u32,
    /// Bytes from one row to the next.
    pub row_stride: u32,
    pub format: TargetFormat,
    /// Samples a pixel in the tile buffer, 1 or 4 (any other is refused,
    /// [`NOT_BUILT_SAMPLES`]): a 4x target is rasterised with 4 samples on
    /// chip and averaged into its single-sampled memory on writeback
    /// (src/backend.h `samples`; Mesa's EXT_multisampled_render_to_texture,
    /// `writeback_msaa` AVERAGE in pan_prepare_rt).
    ///
    /// [`NOT_BUILT_SAMPLES`]: super::frame::NOT_BUILT_SAMPLES
    pub samples: u32,
}

impl Target {
    /// Whether the texture unit can read the target, as a frame's preload
    /// does: its address and its rows are multiples of 64 bytes
    /// (`pan_linear_or_tiled_row_align_req`, Mesa 26.2.1 pan_layout.h:165-227;
    /// a slice of a 3D texture 32 bytes past one was a DATA_INVALID_FAULT on
    /// the Mali-G31, issue #37636).
    pub(super) fn on_texture_rows(&self) -> bool {
        self.gpu.is_multiple_of(64) && self.row_stride.is_multiple_of(64)
    }

    /// The tile buffer's sample pattern: the rotated 4x grid Mesa takes
    /// for 4 samples (`pan_sample_pattern`, pan_desc.h).
    pub(super) fn sample_pattern(&self) -> SamplePattern {
        if self.samples == 4 {
            SamplePattern::ROTATED_4X_GRID
        } else {
            SamplePattern::SINGLE_SAMPLED
        }
    }
}

/// A colour target's memory layout (the GL core's `GLES_SURF_*`), each as
/// Mesa draws the pipe format of the same layout (`pan_blendable_formats`,
/// Mesa 26.2.1 pan_format.c:85-101; the board's dumps,
/// 0dce654a8:tools/mali/board-ref/2026-10-19-formats/mesa).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetFormat {
    /// R, G, B, A bytes (`PIPE_FORMAT_R8G8B8A8_UNORM`).
    Rgba8888,
    /// B, G, R, X bytes, DRM XRGB8888 (`PIPE_FORMAT_B8G8R8X8_UNORM`).
    Xrgb8888,
    /// 16 bits, red in the high 5, DRM RGB565 (`PIPE_FORMAT_B5G6R5_UNORM`).
    Rgb565,
    /// R, G, B, A bytes, the colour sRGB-encoded
    /// (`PIPE_FORMAT_R8G8B8A8_SRGB`, GL_SRGB8_ALPHA8): blended in linear
    /// space and encoded by the blend unit. Drawn on arch 7 only
    /// (src/mali/jm/target.rs); arch 10's builder refuses it.
    Srgb8A8,
    /// R, G, B, A halves (`PIPE_FORMAT_R16G16B16A16_FLOAT`), as the board's
    /// Mesa 25.0.7 draws a `GL_RGBA16F` face (tools/mali/board-dump/
    /// f16rt-2026-10-24.txt; docs/notes/mali-frame-formats.md sections 4, 6):
    /// RAW64 in the tile buffer while every draw of the frame writes every
    /// channel opaquely; RGBA16F there, as Mesa 26.2.1 keeps it
    /// (`BFMT_FLOAT`), in a frame with a blended or colour-masked draw
    /// ([`OpenFrame::float_blend`], docs/notes/mali-blend-shaders.md).
    ///
    /// [`OpenFrame::float_blend`]: super::frame::OpenFrame::float_blend
    Rgba16f,
    /// R, G, B, A signed 32-bit integers (`PIPE_FORMAT_R32G32B32A32_SINT`,
    /// GL_RGBA32I). No blendable format: Mesa stores it raw, RAW128 in the
    /// tile buffer and on writeback (`get_rt_formats`, Mesa 26.2.1
    /// pan_desc.c:678-713), and the blend descriptor converts into the
    /// format itself (`pan_dithered_format_from_pipe_format`,
    /// pan_format.h:355-363: RGBA32I RGBA, pan_format.c:547). The fragment
    /// shader's BLEND names the register format (`.s32`, or `.s16` for a
    /// mediump or lowp output: the compiler's `bir::RegFmt`); v10's blend
    /// descriptor has none. Never blended, never preloaded (the colour
    /// preload's program is a float one: `backend::NOT_BUILT_INT_LOAD`, arch 10).
    Rgba32i,
    /// R, G, B, A unsigned 32-bit integers (`PIPE_FORMAT_R32G32B32A32_UINT`,
    /// GL_RGBA32UI), as [`TargetFormat::Rgba32i`] (RGBA32UI RGBA,
    /// pan_format.c:443; BLEND `.u32` or `.u16`).
    Rgba32ui,
    /// R, G, B 10 bits and A 2, red lowest (`PIPE_FORMAT_R10G10B10A2_UNORM`,
    /// GL_RGB10_A2). Arch 7 only, as [`TargetFormat::Srgb8A8`].
    Rgb10A2,
    /// Any other half float or integer format, which the tile buffer holds
    /// raw (GL_R16F, GL_R8I .. GL_RGBA16UI, GL_RGB10_A2UI). Arch 7 only, as
    /// [`TargetFormat::Srgb8A8`].
    Raw(RawFormat),
}

/// A format the tile buffer holds raw: its channels, red lowest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RawFormat {
    /// 1, 2 or 4.
    pub channels: u8,
    /// Bits a channel: 8, 16 or 32; 10 for RGB10_A2UI, whose alpha has 2.
    pub bits: u8,
    pub ty: RawType,
}

/// What a raw format's channels are. `Float` is a half float.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RawType {
    Float,
    Int,
    Uint,
}

impl RawFormat {
    /// Bytes a pixel.
    pub const fn bytes(self) -> u32 {
        if self.bits == 10 {
            4
        } else {
            self.channels as u32 * self.bits as u32 / 8
        }
    }
}

impl TargetFormat {
    /// The raw format this layout is, if it is one.
    pub const fn raw(self) -> Option<RawFormat> {
        match self {
            TargetFormat::Rgba16f => Some(RawFormat { channels: 4, bits: 16, ty: RawType::Float }),
            TargetFormat::Rgba32i => Some(RawFormat { channels: 4, bits: 32, ty: RawType::Int }),
            TargetFormat::Rgba32ui => Some(RawFormat { channels: 4, bits: 32, ty: RawType::Uint }),
            TargetFormat::Raw(r) => Some(r),
            _ => None,
        }
    }

    /// Bytes a pixel.
    pub fn bytes(self) -> u32 {
        match self {
            TargetFormat::Rgb565 => 2,
            _ => self.raw().map_or(4, RawFormat::bytes),
        }
    }

    /// An integer layout: its words are stored as the shader computed them,
    /// never blended, and a clear's four values are their bit patterns
    /// (`GlesDraw::clear_rgba`).
    pub fn is_integer(self) -> bool {
        self.raw().is_some_and(|r| r.ty != RawType::Float)
    }

    /// Bytes a sample in the tile buffer (`pan_format_tib_size`,
    /// pan_format.h:127-139): 4 for the blendable layouts, a raw one's own
    /// bytes, a power of two (the board's 16F frames: `Color Buffer
    /// Allocation` 8192 where RGBA8 has 4096).
    pub(super) fn tib_bytes(self) -> u32 {
        self.raw().map_or(4, RawFormat::bytes)
    }

    /// Channel 0's bits, the size Mesa packs the blend constant at
    /// (`format_desc->channel[0].size`: B of B8G8R8X8 and of B5G6R5).
    pub(super) fn chan_size(self) -> u32 {
        match self {
            TargetFormat::Rgb565 => 5,
            TargetFormat::Rgb10A2 => 10,
            _ => self.raw().map_or(8, |r| u32::from(r.bits)),
        }
    }

    /// The layout has an alpha channel (`util_format_has_alpha`).
    pub(super) fn has_alpha(self) -> bool {
        match self {
            TargetFormat::Xrgb8888 | TargetFormat::Rgb565 => false,
            _ => self.raw().is_none_or(|r| r.channels == 4),
        }
    }

    /// The channels a draw writes into this layout: GL's mask (bit 0 R ..
    /// 3 A) without alpha when the GL format has no alpha (`alpha_bits` 0,
    /// `GlesDraw::target_alpha_bits`) but the layout stores one. The GL
    /// core keeps a `GL_RGB565` (or `GL_RGB8`, `GL_RGB`) colour buffer in
    /// RGBA8 storage, and such a buffer reads alpha 1 (ES 2.0 4.3.1): the
    /// clear stores 1 (the GL core quantises the clear's alpha to 0 bits)
    /// and no draw may overwrite it (the colour preload reads it as 1,
    /// [`TargetFormat::preload_swizzle`]). Mesa draws `GL_RGB565` into an
    /// R5G6B5 target that holds no alpha (zs-refs'
    /// `stencil_clear__rbo_rgb565_*.txt`: `Internal Format: R5G6B5A0`,
    /// `Writeback Format: R5G6B5`), so its alpha reads 1 the same; the V3D
    /// back end masks it so (src/v3d/state.rs). A layout without alpha
    /// (XRGB8888, RGB565) keeps GL's mask, as Mesa's blend descriptors do.
    pub fn draw_mask(self, gl_mask: u8, alpha_bits: u8) -> u8 {
        let mask = gl_mask & 0xf;
        if self.has_alpha() && alpha_bits == 0 {
            mask & 0x7
        } else {
            mask
        }
    }

    /// The swizzle of the colour preload's texture (frame.rs `colour_preload_dcd`):
    /// alpha 1 where [`TargetFormat::draw_mask`] keeps the stored alpha (a GL
    /// format without alpha in a layout that stores one), else the identity.
    /// The tile then starts from alpha 1 whatever the storage holds: the
    /// GL core zeroes new storage, and a frame that preloads it and clears
    /// the colour with the quad (whose mask is `draw_mask`'s too) would
    /// write that 0 back. The V3D back end loads such a target with alpha 1
    /// the same way (src/v3d/backend.rs, `force_alpha_1`).
    pub fn preload_swizzle(self, alpha_bits: u8) -> u32 {
        if self.has_alpha() && alpha_bits == 0 {
            SWIZZLE_RGB1
        } else {
            SWIZZLE_RGBA
        }
    }
}

/// The GL viewport and depth range of the draw, the target bottom-up (an
/// FBO).
#[derive(Clone, Copy, Debug)]
pub struct Viewport {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub near: f32,
    pub far: f32,
}

/// A vertex buffer: where it starts and how many bytes it has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VertexBuffer {
    pub gpu: u64,
    pub size: u32,
}

/// What an array's element is made of, as its record's pixel format names it.
/// Every one of them is a format Mesa fetches in place on arch 7 and 10, by
/// `glVertexAttribPointer`'s type and normalized flag
/// (`_mesa_set_vertex_format`; the integers unnormalized are its SCALED
/// formats, whose records are the integer ones), or by an integer array's
/// type (pan_format.c:356-387, 396-459, 486-497, 535-548).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ComponentType {
    /// 32-bit floats, or the 32-bit integers an integer input's load moves.
    #[default]
    Word32,
    Half,
    Fixed,
    Unorm8,
    Snorm8,
    Uint8,
    Sint8,
    Unorm16,
    Snorm16,
    Uint16,
    Sint16,
}

impl ComponentType {
    /// The number of the pixel format of `components` (1 to 4) of these, the
    /// same on arch 7 and 10: 8 between one component count and the next,
    /// but for the fixed ones (genxml `Format`).
    pub const fn format(self, components: u32) -> u32 {
        let (one, step) = match self {
            ComponentType::Word32 => (Format::R32F, 8),
            ComponentType::Half => (Format::R16F, 8),
            ComponentType::Fixed => (Format::R32_FIXED, 1),
            ComponentType::Unorm8 => (Format::R8_UNORM, 8),
            ComponentType::Snorm8 => (Format::R8_SNORM, 8),
            ComponentType::Uint8 => (Format::R8UI, 8),
            ComponentType::Sint8 => (Format::R8I, 8),
            ComponentType::Unorm16 => (Format::R16_UNORM, 8),
            ComponentType::Snorm16 => (Format::R16_SNORM, 8),
            ComponentType::Uint16 => (Format::R16UI, 8),
            ComponentType::Sint16 => (Format::R16I, 8),
        };
        one.0 + step * (components - 1)
    }
}

/// One vertex attribute: one to four components per vertex, its own buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VertexAttribute {
    pub buffer: VertexBuffer,
    pub offset: u32,
    pub stride: u32,
    pub components: u32,
    pub component: ComponentType,
    /// 0: one element per vertex; n: one element per n instances (ES 3.0
    /// `glVertexAttribDivisor`). A power of two is `1D POT Divisor`, any
    /// other `1D NPOT Divisor` ([`npot_divisor`]): the board's dump shows 1
    /// (tools/mali/board-dump/instsplit-2026-10-24.txt), case 141's
    /// reference 2 (tools/mali/testdata/instdiv_141_es3instdiv.expect.json),
    /// case 221's 3 and the shim's 4, 7 and 65535
    /// (src/mali/frame_instance_tests.rs).
    ///
    /// [`npot_divisor`]: super::frame::npot_divisor
    pub instance_divisor: u32,
}

/// One stencil face as the Depth/stencil descriptor holds it (Mesa's
/// `panfrost_create_depth_stencil_state`, Mesa 26.2.1 pan_cmdstream.c:
/// 4252-4270, and the reference value of `panfrost_emit_depth_stencil`,
/// :879-882).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StencilFace {
    pub func: Func,
    pub fail: StencilOp,
    pub depth_fail: StencilOp,
    pub depth_pass: StencilOp,
    pub value_mask: u8,
    pub write_mask: u8,
    pub reference: u8,
}

impl StencilFace {
    /// A face of a disabled `pipe_stencil_state` (all zero: NEVER, KEEP,
    /// masks 0) with GL's reference value, which Mesa writes whether the
    /// test is on or not.
    pub const fn off(reference: u8) -> StencilFace {
        StencilFace {
            func: Func::NEVER,
            fail: StencilOp::KEEP,
            depth_fail: StencilOp::KEEP,
            depth_pass: StencilOp::KEEP,
            value_mask: 0,
            write_mask: 0,
            reference,
        }
    }
}

/// The depth and stencil state of one draw. `depth_func` is ALWAYS when the
/// test is off (Mesa: `zsa->depth_enabled ? depth_func : ALWAYS`,
/// pan_cmdstream.c:4232-4233), and `depth_write` is GL's write mask only
/// when the test is on (ES 2.0 4.1.6; st/mesa's `depth_writemask`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DepthStencilState {
    pub depth_func: Func,
    pub depth_write: bool,
    pub stencil_test: bool,
    /// Front, back: the faces as Mesa packs them; [`StencilFace::off`] when
    /// the test is off.
    pub faces: [StencilFace; 2],
}

impl DepthStencilState {
    /// Depth and stencil off.
    pub const OFF: DepthStencilState = DepthStencilState {
        depth_func: Func::ALWAYS,
        depth_write: false,
        stencil_test: false,
        faces: [StencilFace::off(0), StencilFace::off(0)],
    };

    /// `pipe_zs_always_passes` (Mesa 26.2.1 pan_cmdstream.c:4207-4220).
    pub(super) fn always_passes(&self) -> bool {
        self.depth_func == Func::ALWAYS && !(self.stencil_test && self.faces.iter().any(|f| f.func != Func::ALWAYS))
    }

    /// `util_writes_depth_stencil` (Mesa 26.2.1 src/gallium/auxiliary/util/
    /// u_inlines.h:961-982, the ZSA CSO's `writes_zs`, pan_cmdstream.c:
    /// 4290-4291): the depth is written (the test on with the write mask,
    /// and not NEVER, which writes nothing), or a stencil face writes (the
    /// test on, its write mask non-zero, an op other than KEEP).
    pub fn writes_zs(&self) -> bool {
        let depth = self.depth_write && self.depth_func != Func::NEVER;
        let face = |f: &StencilFace| {
            f.write_mask != 0 && [f.fail, f.depth_fail, f.depth_pass].iter().any(|op| *op != StencilOp::KEEP)
        };
        depth || (self.stencil_test && self.faces.iter().any(face))
    }

    /// Whether the draw reads or writes the depth/stencil attachment.
    pub fn uses_attachment(&self) -> bool {
        self.depth_func != Func::ALWAYS || self.depth_write || self.stencil_test
    }
}

/// The frame's depth/stencil attachment: a linear D24S8 buffer (depth in
/// the low 24 bits, stencil in the high byte, Mesa's
/// `PIPE_FORMAT_Z24_UNORM_S8_UINT`, `MALI_ZS_FORMAT_D24S8`, pan_desc.c:
/// 188-189), and the values the tile buffer starts at (Mesa's
/// `fb->zs.clear_value`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZsAttachment {
    pub gpu: u64,
    /// Bytes from one row to the next (4 a pixel).
    pub row_stride: u32,
    pub clear_depth: f32,
    pub clear_stencil: u8,
}

/// The primitives a draw makes: GL's modes, each the Mali draw mode of the
/// same name (`pan_draw_mode`, Mesa 26.2.1 pan_cmdstream.h:161-186).
/// Points take the vertex shader's point size, or [`FIXED_POINT_SIZE`]
/// from a shader that does not write it.
///
/// [`FIXED_POINT_SIZE`]: super::frame::FIXED_POINT_SIZE
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Topology {
    Triangles,
    TriangleStrip,
    TriangleFan,
    Lines,
    LineStrip,
    LineLoop,
    Points,
}

/// The winding of the faces a triangle draw culls (`GlesDraw::cull`):
/// glEnable(GL_CULL_FACE) with glCullFace and glFrontFace folded into the
/// winding of the culled faces. Points and lines are never culled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cull {
    None,
    Cw,
    Ccw,
}

impl Topology {
    /// Mesa's `u_reduced_prim(mode) == TRIANGLES`.
    pub(super) fn polygon(self) -> bool {
        matches!(self, Topology::Triangles | Topology::TriangleStrip | Topology::TriangleFan)
    }

    /// `u_reduced_prim(mode) == MESA_PRIM_LINES`.
    pub(super) fn lines(self) -> bool {
        matches!(self, Topology::Lines | Topology::LineStrip | Topology::LineLoop)
    }
}

/// How a texture's texels are stored ([`SampledTexture::layout`]): plain
/// texels of a size, or one of the block formats the GL core keeps
/// compressed (ETC2, with ETC1 as its RGB8 subset).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TexelLayout {
    /// Texels of 1 byte (R8 SNORM and the 8-bit integers).
    Texel8,
    /// Texels of 2 bytes (R16F, RGB565).
    Texel16,
    /// Texels of 4 bytes (RGBA8, R32F, Z24X8).
    Texel32,
    /// Texels of 8 bytes (RGBA16F).
    Texel64,
    /// Texels of 16 bytes (RGBA32I, RGBA32UI).
    Texel128,
    /// ETC2 RGB8 (and ETC1) blocks, 8 bytes a 4x4 block.
    Etc2Rgb8,
    /// ETC2 RGBA8 (EAC alpha) blocks, 16 bytes a 4x4 block.
    Etc2Rgba8,
    /// ETC2 RGB8 with punch-through alpha, 8 bytes a 4x4 block.
    Etc2Rgb8A1,
}

impl TexelLayout {
    /// The bytes of a texel; 0 for a block format.
    pub const fn texel_bytes(self) -> u32 {
        match self {
            TexelLayout::Texel8 => 1,
            TexelLayout::Texel16 => 2,
            TexelLayout::Texel32 => 4,
            TexelLayout::Texel64 => 8,
            TexelLayout::Texel128 => 16,
            TexelLayout::Etc2Rgb8 | TexelLayout::Etc2Rgba8 | TexelLayout::Etc2Rgb8A1 => 0,
        }
    }
}

/// The levels a texture descriptor names (`MAX_TEXTURE_LEVELS`: a 2D image
/// of at most 65536 texels a side has 17; the GL core keeps 16,
/// `CAP_MIP_LEVELS`).
pub const MAX_TEXTURE_LEVELS: usize = 16;

/// One level of a [`SampledTexture`]: its linear texels at `gpu`,
/// `row_stride` bytes a row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextureLevel {
    pub gpu: u64,
    pub row_stride: u32,
}

/// The textures (and samplers) one stage's tables hold
/// ([`DrawCall::textures`]): GL_MAX_TEXTURE_IMAGE_UNITS, the GL core's
/// `CAP_SAMPLERS` (src/core/gl_limits.rs).
pub const MAX_STAGE_TEXTURES: usize = 16;

/// The layers of a 2D array texture: ES 3.0's GL_MAX_ARRAY_TEXTURE_LAYERS
/// minimum, 256 (the descriptor's `Array size` holds 65536).
pub const MAX_ARRAY_LAYERS: u32 = 256;

/// The slices of a 3D texture: ES 3.0's GL_MAX_3D_TEXTURE_SIZE minimum, 256
/// (the descriptor's `Depth` holds 65536).
pub const MAX_3D_DEPTH: u32 = 256;

/// A 2D texture, a cube map, a 2D array or a 3D texture, `levels` of its chain linear in
/// memory, and the GL sampler state it is read with: what a shader's
/// look-up reads at its index of the stage's texture and sampler tables.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SampledTexture {
    /// Level 0's extent (one face's for a cube); level l is `max(w >> l,
    /// 1)` x `max(h >> l, 1)`.
    pub width: u32,
    pub height: u32,
    /// Level l's face 0: face f of level l follows at `f * rows *
    /// row_stride` (the GL core stacks a level's faces on one pitch,
    /// `chain_layout_npot`, src/gl/texture.rs).
    pub level: [TextureLevel; MAX_TEXTURE_LEVELS],
    /// The levels the descriptor names, 1 or more.
    pub levels: u32,
    /// The faces: 1 for a 2D image, 6 for a cube map (`Dimension = Cube`,
    /// the planes face-major, level-minor: "faces as extra layers",
    /// Mesa 26.2.1 pan_texture.c:1074-1100); for a 2D array
    /// ([`SampledTexture::array`]) its layers, stacked as a cube's faces
    /// are (the GL core's level-major stack, `chain_layout_npot`); for a
    /// 3D texture ([`SampledTexture::volume`]) its level 0 slices.
    pub faces: u32,
    /// A 2D array: `Dimension = 2D`, `Array size` = [`SampledTexture::faces`]
    /// layers, a plane a layer and level, layer-major as a cube's
    /// (pan_texture.c:1074-1100, :1198-1217; the shim's texmore_46 and
    /// texmore_206_array traces).
    pub array: bool,
    /// A 3D texture of [`SampledTexture::faces`] slices at level 0 (level l
    /// has `max(faces >> l, 1)`): `Dimension = 3D`, `Depth` the slices, one
    /// plane a level whose slice stride steps from one slice to the next
    /// (`emit_generic_plane`, Mesa 26.2.1 pan_texture.c:410-421; the shim's
    /// texmore_48 and texmore_206_vol traces). A level's slices are stacked
    /// as a cube's faces are (slice s at [`SampledTexture::face_gpu`]).
    pub volume: bool,
    /// The texture descriptor's format word (`MALI_PACK_FMT`).
    pub format: u32,
    /// How the texels are stored: texels of 2, 4, 8 or 16 bytes, or a
    /// block format's 4x4 blocks (ETC2). An arch derives its own words from
    /// it: v10's plane clump format (`pan_clump_format`, Mesa 26.2.1
    /// pan_texture.c:303-323), v7's texture format for a block format
    /// (pan_format.c, the `PAN_ARCH <= 8` table).
    pub layout: TexelLayout,
    /// A block format's bytes a 4x4 block, 0 for texels: a block
    /// format's texels are interleaved (`texel_interleave`,
    /// pan_texture.c:1310-1311) and a row stride is a row of blocks.
    pub block_bytes: u32,
    /// `pan_translate_swizzle_4` of the channels the shader reads.
    pub swizzle: u32,
    /// GL_TEXTURE_MIN_FILTER and _MAG_FILTER are GL_NEAREST or
    /// GL_NEAREST_MIPMAP_* (minification), GL_NEAREST (magnification).
    pub min_nearest: bool,
    pub mag_nearest: bool,
    /// From the minification filter's mipmap part (`pan_pipe_to_mipmode`,
    /// Mesa 26.2.1 pan_cmdstream.c:152-170): none, nearest, trilinear.
    pub mipmap: MipmapMode,
    pub wrap_s: WrapMode,
    pub wrap_t: WrapMode,
    /// GL_TEXTURE_WRAP_R, which st/mesa passes for every target (REPEAT,
    /// GL's default, unless set); a cube map's is clamped whatever it is.
    pub wrap_r: WrapMode,
    /// GL_TEXTURE_MIN_LOD and GL_TEXTURE_MAX_LOD, counted from the first
    /// level of [`SampledTexture::level`]: [`DEFAULT_LOD_RANGE`] unless set.
    pub lod_range: (f32, f32),
    /// GL_TEXTURE_COMPARE_FUNC under GL_COMPARE_REF_TO_TEXTURE, in GL's
    /// order (GL's codes less GL_NEVER are the `Func` values); `None` when
    /// the compare mode is GL_NONE. [`SampledTexture::sampler`] flips it.
    pub compare: Option<Func>,
}

/// GL's defaults of GL_TEXTURE_MIN_LOD and GL_TEXTURE_MAX_LOD.
pub const DEFAULT_LOD_RANGE: (f32, f32) = (-1000.0, 1000.0);

/// The largest LOD the sampler's unsigned 5.8 fields hold: Mesa clamps the
/// two there (`util_bitpack_ufixed_clamp`, the `ulod` type, Mesa 26.2.1
/// src/panfrost/genxml/gen_pack.py:354-357; the board's dump reads "Maximum
/// LOD: 31.996094" for GL's default 1000), our packer refuses a value it
/// cannot hold, so the clamp is [`SampledTexture::sampler_lods`].
const SAMPLER_MAX_LOD: f32 = 8191.0 / 256.0;

/// The sampler's compare function for GL's `f`: the Mali compares the
/// texel with the reference, GL the reference with the texel, so the
/// orders swap (`pan_flip_compare_func`, Mesa 26.2.1 pan_encoder.h:160-175,
/// called by `panfrost_sampler_compare_func`, pan_cmdstream.c:140-149).
pub fn flip_compare(f: Func) -> Func {
    match f {
        Func::LESS => Func::GREATER,
        Func::GREATER => Func::LESS,
        Func::LEQUAL => Func::GEQUAL,
        Func::GEQUAL => Func::LEQUAL,
        other => other,
    }
}

/// Seamless cube-map filtering in this build's context. Mesa 26.2.1 turns
/// it on in a GLES 3 context only ("OpenGL ES 2.0 specified that a single
/// cube map face be selected and used for filtering", main/version.c:682-690,
/// `CubeMapSeamless = _mesa_is_gles3(ctx)`), and st/mesa hands the flag to
/// every sampler (st_atom_sampler.c:71), which panfrost writes as `Seamless
/// Cube Map` (pan_cmdstream.c:231); here a cube map's sampler takes it
/// ([`SampledTexture::sampler_with`]). An ES 2.0 build (`report-es2`) is
/// dEQP-GLES2's non-seamless context (es2fVertexTextureTests.cpp:1154,
/// `seamlessCubeMap = m_isES3Capable`); docs/notes/mali-cube-textures.md (i).
pub const SEAMLESS_CUBE_MAP: bool = !crate::REPORT_ES2;

/// `pan_translate_swizzle_4` (Mesa 26.2.1 src/panfrost/lib/pan_format.h):
/// three bits a channel, R in the low three; a source channel X, Y, Z, W is
/// 0..3, the constant 0 is 4 and 1 is 5.
pub const fn swizzle4(r: u32, g: u32, b: u32, a: u32) -> u32 {
    r | g << 3 | b << 6 | a << 9
}

/// The swizzle of a view, `view` its own (what each GL component of the
/// texture's base format reads of the storage), under GL's texture swizzle
/// `gl` ([`crate::backend::GlesTextureBind::swizzle`]): Mesa's
/// `util_format_compose_swizzles`. The identity `gl` leaves `view`.
pub fn compose_swizzle(view: u32, gl: [crate::backend::GlesSwizzle; 4]) -> u32 {
    let of = |k: usize| match crate::backend::swizzle_source(k, gl[k]) {
        /* a channel of the base format: what the view reads for it */
        c @ 0..=3 => view >> (3 * c) & 7,
        /* the constants 0 (4) and 1 (5) are the descriptor's own codes */
        c => c as u32,
    };
    swizzle4(of(0), of(1), of(2), of(3))
}

/// The identity (R, G, B, A).
pub const SWIZZLE_RGBA: u32 = swizzle4(0, 1, 2, 3);
/// RGB read as stored, alpha 1: a GL base format without alpha kept in
/// RGBA8 storage.
pub const SWIZZLE_RGB1: u32 = swizzle4(0, 1, 2, 5);
/// Storage in B, G, R, A order read as R, G, B, A.
pub const SWIZZLE_BGRA: u32 = swizzle4(2, 1, 0, 3);
/// BGRA storage of a format without alpha.
pub const SWIZZLE_BGR1: u32 = swizzle4(2, 1, 0, 5);
/// The red channel in R, G and B, alpha 1: GL_OES_depth_texture's luminance
/// form `(d, d, d, 1.0)` over a one-channel depth storage, Mesa's `.XXXX`
/// composition for a depth view (pan_cmdstream.c
/// `panfrost_create_sampler_view_bo`); the board's `Swizzle: 2560 (RRR1)`.
pub const SWIZZLE_RRR1: u32 = swizzle4(0, 0, 0, 5);

impl SampledTexture {
    /// No texture: what room for one holds before it is written.
    pub const EMPTY: SampledTexture = SampledTexture {
        width: 0,
        height: 0,
        level: [TextureLevel { gpu: 0, row_stride: 0 }; MAX_TEXTURE_LEVELS],
        levels: 0,
        faces: 0,
        array: false,
        volume: false,
        format: 0,
        layout: TexelLayout::Texel32,
        block_bytes: 0,
        swizzle: 0,
        min_nearest: false,
        mag_nearest: false,
        mipmap: MipmapMode::NONE,
        wrap_s: WrapMode::REPEAT,
        wrap_t: WrapMode::REPEAT,
        wrap_r: WrapMode::REPEAT,
        lod_range: (0.0, 0.0),
        compare: None,
    };

    /// The texture as from its level `base` (GL_TEXTURE_BASE_LEVEL): Mesa's
    /// view of `first_level` = `base`, whose level 0 is that level, its
    /// extent and (a 3D texture's) depth halved `base` times
    /// (`pan_texture_get_extent`, pan_texture.c:1218-1228), so the LOD, its
    /// clamps and `textureSize` count from it (ES 3.0.6 3.8.10). `base` is
    /// one of the levels.
    pub fn from_level(mut self, base: u32) -> SampledTexture {
        let base = base.min(self.levels.saturating_sub(1));
        if base == 0 {
            return self;
        }
        (self.width, self.height) = self.extent(base);
        self.faces = self.slices(base);
        self.levels -= base;
        self.level.copy_within(base as usize.., 0);
        self
    }

    /// The sampler's `Minimum LOD` and `Maximum LOD`
    /// (`panfrost_create_sampler_state`: st/mesa's `min_lod` and `max_lod`,
    /// each clamped to what the field holds).
    pub fn sampler_lods(&self) -> (f32, f32) {
        let clamp = |v: f32| v.clamp(0.0, SAMPLER_MAX_LOD);
        (clamp(self.lod_range.0), clamp(self.lod_range.1))
    }

    /// A cube map: six faces that are not a 2D array's layers.
    pub fn is_cube(&self) -> bool {
        self.faces == 6 && !self.array && !self.volume
    }

    /// The planes the descriptor names: one a level for a 3D texture, one a
    /// face (or layer) and level otherwise.
    pub fn plane_count(&self) -> u32 {
        if self.volume {
            self.levels
        } else {
            self.faces * self.levels
        }
    }

    /// The slices of a 3D texture's level `l` (its depth halved `l` times,
    /// ES 3.0.6 3.8.14), the faces (or layers) of any other.
    pub fn slices(&self, l: u32) -> u32 {
        if self.volume {
            (self.faces >> l).max(1)
        } else {
            self.faces
        }
    }

    /// Level `l`'s extent.
    pub fn extent(&self, l: u32) -> (u32, u32) {
        ((self.width >> l).max(1), (self.height >> l).max(1))
    }

    /// The bytes of a texel of a format that is not a block format
    /// ([`TexelLayout::texel_bytes`]).
    pub fn texel_bytes(&self) -> u32 {
        self.layout.texel_bytes()
    }

    /// Level `l`'s rows of texels, or of 4x4 blocks.
    pub(super) fn rows(&self, l: u32) -> u32 {
        let h = self.extent(l).1;
        if self.block_bytes != 0 {
            h.div_ceil(4)
        } else {
            h
        }
    }

    /// Face `face`'s address at level `l`: the GL core's face stride is the
    /// level's rows (`face * lh` rows, src/gl/texture.rs
    /// `cube_faces_are_stacked_rows_of_one_storage`).
    pub fn face_gpu(&self, face: u32, l: u32) -> u64 {
        let lv = self.level[l as usize];
        lv.gpu + u64::from(face) * u64::from(self.rows(l)) * u64::from(lv.row_stride)
    }
}

/// The indices of an indexed draw: [`DrawCall::vertex_count`] of them at
/// `gpu`, Mesa's `batch->indices`, `size` bytes each: 2 (u16) or 4 (u32).
/// The GL core widens u8 indices to u16 (`GlesDraw::index_size`), so these
/// are the two types here. The tiler reads either: Mesa 26.2.1 writes the
/// flags override's index type from the index size
/// (`panfrost_translate_index_size`, pan_cmdstream.h:189-197, U32 for 4;
/// pan_csf.c:1668) and INDEX_BUFFER_SIZE as `index_size * count`
/// (pan_csf.c:1712-1714).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Indices {
    pub gpu: u64,
    pub size: u32,
}

impl Indices {
    /// u16 indices at `gpu`.
    pub const fn u16(gpu: u64) -> Indices {
        Indices { gpu, size: 2 }
    }

    /// u32 indices at `gpu`.
    pub const fn u32(gpu: u64) -> Indices {
        Indices { gpu, size: 4 }
    }
}

/// One draw: `vertex_count` vertices from `first_vertex`, or, with
/// `indices`, `vertex_count` indices.
///
/// `P` is the arch's compiled program as its builder uploaded it: the
/// G610's is [`super::frame::Program`] (its Shader Program descriptors and
/// meta), and `frame::DrawCall` names this struct over it. Everything else
/// the draw carries is GL state that no arch's descriptors change.
#[derive(Clone, Copy, Debug)]
pub struct DrawCall<'a, P> {
    pub vs: &'a P,
    pub fs: &'a P,
    pub primitive: Topology,
    pub first_vertex: u32,
    pub vertex_count: u32,
    pub instance_count: u32,
    pub indices: Option<Indices>,
    pub attributes: &'a [VertexAttribute],
    pub viewport: Viewport,
    /// The GL scissor box (x, y, width, height) when the test is on.
    pub scissor: Option<[i32; 4]>,
    /// The GL line width, which Mesa puts in the primitive size of every
    /// draw that is not points (`panfrost_emit_primitive_size`).
    pub line_width: f32,
    /// The target is stored top-down (a window surface): Mesa's Y_0_TOP
    /// framebuffer. The viewport transform is mirrored (scale y negated,
    /// offset y = height - offset y, st_atom_viewport.c:63-68), and so are
    /// the draw's box (from the mirrored viewport, pan_cmdstream.c:723-724,
    /// and the scissor, st_atom_scissor.c:86-94) and the front face
    /// (st_atom_rasterizer.c:83-93 inverts it for an FBO, not for a
    /// window).
    pub flip_y: bool,
    /// The GL blend colour (`glBlendColor`), the fragment shader's
    /// [`Sysval::BlendConstants`].
    pub blend_color: [f32; 4],
    /// Blending on: the equations ([`super::blend`]); None for off.
    pub blend: Option<super::blend::Blending>,
    /// The GPU address of the blend shader of target 0, when its blend is
    /// one Mesa runs in a blend shader (`super::blend::needs_shader`): the
    /// descriptor is then in Shader mode and the fragment shader's
    /// `BRANCHZI` calls it (src/shaderc/online/mali/blend.rs). None
    /// otherwise.
    pub blend_shader: Option<u64>,
    /// GL_POLYGON_OFFSET_FILL on: glPolygonOffset's (factor, units).
    pub polygon_offset: Option<[f32; 2]>,
    /// The samples a 4x draw writes (bit n: sample n; glSampleCoverage,
    /// `GlesDraw::sample_mask`); not read for a single-sampled target.
    pub sample_mask: u8,
    /// The two stages' GL uniform storage, one dword per component in the
    /// front end's layout (`GlesDraw::vs_uniform_cpu`, `fs_uniform_cpu`):
    /// what [`PushWord::Uniform`] and [`PushWord::UniformHalves`] name.
    pub vs_uniforms: &'a [u32],
    pub fs_uniforms: &'a [u32],
    /// The depth test and write and the stencil test.
    pub zs: DepthStencilState,
    /// glColorMask (bit 0 R .. 3 A). 0 is a draw without a fragment shader
    /// (Mesa's `panfrost_fs_required`): it writes only depth and stencil.
    /// Every target's mask for [`add_draw`]; [`add_draw_to_targets`] takes
    /// one a target instead.
    ///
    /// [`add_draw`]: super::frame::add_draw
    /// [`add_draw_to_targets`]: super::frame::add_draw_to_targets
    pub colour_mask: u8,
    /// glFrontFace(GL_CW): which winding the stencil's front face is.
    pub front_cw: bool,
    /// The winding of the faces to cull (triangles only).
    pub cull: Cull,
    /// The textures the fragment shader samples, texture i (and its
    /// sampler) at index i of the stage's texture and sampler tables
    /// (`MaliShader::samplers`: GL sampler binding `samplers[i]`'s); empty
    /// when it samples none ([`StageInfo::samples_texture`]). At most
    /// [`MAX_STAGE_TEXTURES`].
    ///
    /// [`StageInfo::samples_texture`]: StageInfo::samples_texture
    pub textures: &'a [SampledTexture],
    /// The textures the vertex shader samples, texture i (and its sampler)
    /// at index i of the vertex stage's texture and sampler tables, as for
    /// the fragment stage (`panfrost_emit_texture_descriptors` and
    /// `panfrost_emit_sampler_descriptors` are per stage, Mesa 26.2.1
    /// pan_cmdstream.c:1935-1985, 2024-2043); empty when it samples none.
    /// Both IDVS programs read them from the vertex resource table
    /// (pan_csf.c:1726-1727 selects the vertex SRT for the varying shader).
    /// At most [`MAX_STAGE_TEXTURES`].
    pub vs_textures: &'a [SampledTexture],
    /// The occlusion counter this draw's samples set, when an occlusion
    /// query counts it: its GPU address, 8-byte aligned. ES 3.0's targets
    /// (GL_ANY_SAMPLES_PASSED and its conservative twin) are gallium's
    /// OCCLUSION_PREDICATE pair, so the mode is always PREDICATE: the
    /// hardware sets the first qword to 1 when a sample passes (the board's
    /// Mesa, 0dce654a8:tools/mali/board-ref/2026-10-20-query).
    pub occlusion_query: Option<u64>,
    /// GL_SAMPLE_ALPHA_TO_COVERAGE on a multisampled target
    /// (`GlesDraw::alpha_to_coverage`): the fragment's alpha takes samples
    /// out of its coverage. The program does not change (every fragment
    /// shader ends with ATEST, whose datum the hardware feeds from DCD0's
    /// `Alpha To Coverage`); the draw's DCD0 does (Mesa 26.2.1
    /// pan_csf.c:1585-1614).
    pub alpha_to_coverage: bool,
}

/// [`unorm`] for an RGBA8 tile buffer.
fn unorm8(f: f32) -> u32 {
    unorm(f, 8)
}

/// Mesa's `float_to_fixed(f, bits, 0, false)` (pan_clear.c:61-73), before
/// the shift by the fraction bits: saturate, scale by 2^bits - 1, round
/// half to even. The product is exact here (24 bits by 8 fit an f64):
/// Mesa's 32-bit one is rounded before it is rounded to an integer, which
/// makes 0.9 (0.89999998, 229.499994) 229.5 and then 230, where the blend
/// unit gives a clear quad of the same colour 229 (measured on the G31).
pub fn unorm(f: f32, bits: u32) -> u32 {
    /* SATURATE; NaN is not > 0, so it saturates to 0 */
    let f = if f > 0.0 {
        if f < 1.0 {
            f
        } else {
            1.0
        }
    } else {
        0.0
    };
    let v = f64::from(f) * f64::from((1u32 << bits) - 1);
    let t = v as u32;
    let frac = v - f64::from(t);
    if frac > 0.5 || (frac == 0.5 && t & 1 == 1) {
        t + 1
    } else {
        t
    }
}

/// `pan_pack_color`, undithered (a clear, `panfrost_batch_clear`,
/// pan_job.c:815-816): each channel in the tile buffer's layout
/// (`tib_layouts`, pan_clear.c:68-75: R8G8B8A8 8.0 bits a channel,
/// R5G6B5A0 R 5.5, G 6.4, B 5.5, A 0.2), R lowest, the integer bits above
/// the fraction, alpha 1.0 for a layout without it, the 32-bit pattern in
/// all four words (pan_clear.c:49-54, 104-160). A raw layout's
/// pixel (`pan_pack_raw`, pan_clear.c:61-113; [`raw_clear`]) fills the 16
/// bytes by repetition (the board's 16F blue: 0, 0x3C003C00, 0,
/// 0x3C003C00). An sRGB layout's
/// red, green and blue are encoded first (pan_clear.c:134-138,
/// `util_format_linear_to_srgb_float`). The byte here comes from
/// src/gl/srgb.rs, whose curve has the exponent 1/2.4; ES 3.0 (4.1.8, eq.
/// 4.1) prints 0.41666, and Mesa uses that. The two give the same byte but
/// for inputs next to a rounding edge, where they are one step apart.
pub fn clear_colour(rgba: [f32; 4], format: TargetFormat) -> RtClear {
    if let Some(r) = format.raw() {
        let w = raw_clear(rgba, r);
        return RtClear { color_0: w[0], color_1: w[1], color_2: w[2], color_3: w[3] };
    }
    let alpha = if format.has_alpha() { rgba[3] } else { 1.0 };
    let v = match format {
        TargetFormat::Rgb565 => {
            /* float_to_fixed undithered: the integer bits above the
             * fraction; alpha has no integer bit (0.2), so it is 0 */
            unorm(rgba[0], 5) << 5 | unorm(rgba[1], 6) << 4 << 10 | unorm(rgba[2], 5) << 5 << 20
        }
        /* tib_layouts' 10.0, 10.0, 10.0, 2.0 */
        TargetFormat::Rgb10A2 => {
            unorm(rgba[0], 10) | unorm(rgba[1], 10) << 10 | unorm(rgba[2], 10) << 20 | unorm(alpha, 2) << 30
        }
        TargetFormat::Srgb8A8 => {
            let e = |c: usize| u32::from(crate::gl::srgb::encode(rgba[c]));
            e(0) | e(1) << 8 | e(2) << 16 | unorm8(alpha) << 24
        }
        _ => unorm8(rgba[0]) | unorm8(rgba[1]) << 8 | unorm8(rgba[2]) << 16 | unorm8(alpha) << 24,
    };
    RtClear { color_0: v, color_1: v, color_2: v, color_3: v }
}

/// A raw format's pixel of `rgba`, repeated to 16 bytes: halves, or the
/// integers whose bit patterns `rgba` holds (`GlesDraw::clear_rgba`), each
/// clamped to its channel (`util_pack_color` of a pure integer format).
fn raw_clear(rgba: [f32; 4], r: RawFormat) -> [u32; 4] {
    let mut pixel = 0u128;
    let mut at = 0;
    for (c, v) in rgba.iter().enumerate().take(r.channels as usize) {
        let bits = if r.bits == 10 && c == 3 { 2 } else { u32::from(r.bits) };
        let v = v.to_bits();
        let mask = u32::MAX >> (32 - bits);
        let v = match r.ty {
            RawType::Float => u32::from(f32_to_f16(v)),
            RawType::Uint => v.min(mask),
            RawType::Int => (v as i32).clamp(i32::MIN >> (32 - bits), i32::MAX >> (32 - bits)) as u32 & mask,
        };
        pixel |= u128::from(v) << at;
        at += bits;
    }
    while at < 128 {
        pixel |= pixel << at;
        at *= 2;
    }
    [0, 32, 64, 96].map(|s| (pixel >> s) as u32)
}

/// The scissor of one draw as Mesa derives it (`panfrost_emit_viewport`,
/// pan_cmdstream.c:709-775): the viewport's rectangle clamped to the
/// target, cut by the GL scissor; `[min, max)`, or `None` when empty
/// (Mesa then draws nothing, `scissor_culls_everything`).
pub fn draw_box<P>(d: &DrawCall<'_, P>, t: &Target) -> Option<[u32; 4]> {
    let v = &d.viewport;
    let clamp = |a: i64, hi: u32| a.clamp(0, i64::from(hi)) as u32;
    let (vx, vy) = (i64::from(v.x), i64::from(v.y));
    let mut minx = clamp(vx, t.width);
    let mut maxx = clamp(vx + i64::from(v.width), t.width);
    let mut miny = clamp(vy, t.height);
    let mut maxy = clamp(vy + i64::from(v.height), t.height);
    if let Some([x, y, w, h]) = d.scissor {
        let (x, y) = (i64::from(x), i64::from(y));
        minx = minx.max(clamp(x, t.width));
        miny = miny.max(clamp(y, t.height));
        maxx = maxx.min(clamp(x + i64::from(w), t.width));
        maxy = maxy.min(clamp(y + i64::from(h), t.height));
    }
    if minx >= maxx || miny >= maxy {
        return None;
    }
    /* a top-down target's rows: Mesa clamps the mirrored viewport and the
     * mirrored scissor; mirroring maps [0, height] onto itself, so it may
     * as well come after the clamp and the cut */
    if d.flip_y {
        (miny, maxy) = (t.height - maxy, t.height - miny);
    }
    Some([minx, miny, maxx, maxy])
}
