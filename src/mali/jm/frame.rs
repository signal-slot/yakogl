// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The frame of the arch-7 builder outside its draws: the context (the
//! tiler heap, the sample positions, the GPU's tiler and tile buffer), the
//! open frame (the vertex/tiler chain, the tiler context and the local
//! storage, allocated at the first draw), and the frame's end (the local
//! storage's contents, the framebuffer descriptor with its ZS/CRC extension
//! and render target, the fragment job), with the plain data the kick
//! takes ([`JobKick`]).
//!
//! Mesa 26.2.1 (MIT): `L/` is src/panfrost/lib/, `G/` is
//! src/gallium/drivers/panfrost/. The pieces are those of
//! tools/mali/panfrost/src/frame.rs (branch work/zero2w-first-triangle),
//! whose frame passed on the board, generalised to the frame's target
//! formats and depth/stencil.

use super::super::arena::{Arena, Block};
use super::super::draw::{clear_colour, GpuThreads, Target, TargetFormat, ThreadStorage, ZsAttachment};
use super::super::frame::{FrameError, TileBudget, MAX_COLOUR_TARGETS};
use super::super::genxml::v7::{
    BlockFormat, ColorBufferInternalFormat, FragmentJob, FragmentJobPayload, FramebufferParameters, FramebufferPointer,
    JobType, LocalStorage, Msaa, PrePostFrameShaderMode, RgbRenderTarget, RtBuffer, SFormat, STarget, SamplePattern,
    TieBreakRule, TilerContext, TilerHeap, ZInternalFormat, ZsCrcExtension, ZsFormat, ZsTarget,
};
use super::job::Chain;
use super::packed::Packed;
use super::preload::{self, Preload, INVALID_PRELOAD};
use super::repeat::Repeat;
use super::target::{tile_format, TileFormat};

/// A frame the builder does not build yet.
pub const NOT_BUILT_TARGET: &str =
    "mali jm frame: a multisampled colour target, or one of a format without a tile buffer row, is not built";
/// The target's or the depth/stencil buffer's rows are not a multiple of 64
/// bytes. Mesa lays out every linear surface so from arch 7 on
/// (`pan_linear_or_tiled_row_align_req`, Mesa 26.2.1
/// src/panfrost/lib/pan_layout.h:164-230) and refuses one that is not
/// (src/panfrost/lib/pan_mod.c:741-750); the frame shaders read both as
/// textures. A depth/stencil preload of a buffer 2400 bytes a row never
/// finished on the G31 (gl_test case 168, issue #31625), the stride its
/// only difference from Mesa's frame.
pub const INVALID_ROW_STRIDE: &str =
    "mali jm frame: a target's address, or its or a depth/stencil buffer's rows, are not a multiple of 64 bytes";
/// The slots of a frame of several targets: more than a framebuffer has, an
/// empty last one, or two of different sizes.
pub const INVALID_SLOTS: &str = "mali jm frame: render target slots that are no frame's";
/// A draw that writes colour into a frame of no colour target
/// ([`begin_frame_depth_only`]).
pub const INVALID_DEPTH_ONLY_COLOUR: &str = "mali jm frame: a draw writes colour into a frame of no colour target";
/// The thread storage given at the frame's end is missing, too small or
/// not 16-byte aligned for the frame's programs.
pub const INVALID_THREAD_STORAGE: &str =
    "mali jm frame: thread-local storage missing, smaller than the programs need, or misaligned";

/// The Mali-G31's tile buffer budgets: its model's 8192 bytes for colour
/// and for depth (`MODEL_TB_SIZES(8192, 8192)`, Mesa 26.2.1
/// src/panfrost/model/pan_model.c:79), halved with pipelining off on arch 7
/// (`pan_query_optimal_tib_size`, `pan_query_optimal_z_tib_size`,
/// L/pan_props.h:46-72).
pub const G31_TILE_BUDGET: TileBudget = TileBudget { colour: 8192 / 2, z: 8192 / 2 };

/// `pan_max_effective_tile_size` below arch 10 (L/pan_props.h:84-93).
const MAX_EFFECTIVE_TILE: u32 = 16 * 16;

/// The row alignment of a linear surface from arch 7 on
/// (`pan_linear_or_tiled_row_align_req`, L/pan_layout.h:164-230).
const ROW_ALIGN: u32 = 64;

/// `PAN_BIN_LEVEL_COUNT` (L/pan_desc.h).
const BIN_LEVELS: usize = 12;

/// `MALI_TILE_SHIFT` (src/panfrost/genxml/pan_pack_helpers.h:177).
const TILE_SHIFT: u32 = 4;

/// The thread counts of an arch-7 GPU: panfrost's `THREAD_MAX_THREADS` and
/// `THREAD_TLS_ALLOC` (0 when the GPU has none: Mesa's fallback to the
/// threads a core, L/kmod/panfrost_kmod.c:104-174) and its present cores.
pub fn gpu_threads(max_threads: u32, tls_alloc: u32, shader_present: u64) -> GpuThreads {
    GpuThreads::from_props(max_threads, tls_alloc, shader_present)
}

/// `util_logbase2_ceil`.
fn log2_ceil(v: u32) -> u32 {
    if v <= 1 {
        0
    } else {
        32 - (v - 1).leading_zeros()
    }
}

/// `GENX(pan_select_tile_size)` (L/pan_desc.c:607-648) for arch 7: the
/// effective tile size in pixels and the colour buffer allocation in bytes
/// for `bytes_per_pixel` of colour (`pan_cbuf_bytes_per_pixel`) and
/// `samples` (depth counts 4 bytes a sample whether the frame has a depth
/// buffer or not, `pan_zsbuf_bytes_per_pixel`, L/pan_desc.h:242-259): the
/// colour budget's tile, bounded by the depth budget's, doubled when under
/// 16 pixels (:627-636, arch 7 is not arch 6), clamped to 16x16 (:639), the
/// allocation 1 KiB-aligned (:643).
pub fn tile_size(budget: TileBudget, bytes_per_pixel: u32, samples: u32) -> (u32, u32) {
    let mut tile = budget.colour >> log2_ceil(bytes_per_pixel);
    tile = tile.min(budget.z >> log2_ceil(4 * samples));
    if tile < 4 * 4 {
        tile *= 2;
    }
    tile = tile.min(MAX_EFFECTIVE_TILE);
    (tile, (bytes_per_pixel * tile).next_multiple_of(1024))
}

/// `pan_calc_bins_pointer_size` (L/pan_desc.c:1704-1743) below arch 12,
/// for the job manager's tile size 0 (16x16 bins at the finest level).
pub fn bins_pointer_size(width: u32, height: u32, hierarchy_mask: u32) -> u64 {
    let mut bx = width.div_ceil(16);
    let mut by = height.div_ceil(16);
    let mut enabled = 0u64;
    for i in 0..BIN_LEVELS {
        if hierarchy_mask & (1 << i) != 0 {
            enabled += u64::from(bx) * u64::from(by);
        }
        bx = bx.div_ceil(2);
        by = by.div_ceil(2);
    }
    enabled.div_ceil(8) * 8 * 8
}

/// `GENX(pan_select_tiler_hierarchy_mask)` (L/pan_desc.c:1745-1812) below
/// arch 12, with the tile size the job-manager driver passes, 0
/// (G/pan_jm.c:435-439). `max_levels` is bits 11:8 of TILER_FEATURES;
/// `heap_size` the tiler heap's bytes, the budget the bins must fit.
pub fn hierarchy_mask(width: u32, height: u32, max_levels: u32, heap_size: u64) -> u32 {
    let max_wh = width.max(height);
    let last_bit = 32 - max_wh.div_ceil(16).leading_zeros();
    let (mut mask, levels) = if max_levels < 8 {
        /* "spread the bits out somewhat" (pan_desc.c:1763-1768) */
        const DEFAULT: [u32; 8] = [0, 0x80, 0x82, 0xa2, 0xaa, 0xea, 0xee, 0xfe];
        (DEFAULT[max_levels as usize], 8)
    } else {
        ((1u32 << max_levels) - 1, max_levels)
    };
    if last_bit > levels {
        mask <<= last_bit - levels;
    }
    /* tile size 0: no level falls under it (pan_desc.c:1784-1789) */
    let mut disabled = 0;
    while disabled < BIN_LEVELS as u32 {
        if bins_pointer_size(width, height, mask) < heap_size {
            break;
        }
        disabled += 1;
        mask &= !((1u32 << disabled) - 1);
    }
    mask
}

/// The tiler heap: one growable buffer (Linux: a `PANFROST_BO_HEAP` buffer
/// the kernel grows on the tiler's faults; Mesa makes 128 MiB,
/// G/pan_device.c:101-102).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeapRange {
    pub base: u64,
    pub size: u64,
}

/// What every frame of a GPU shares.
#[derive(Clone, Copy, Debug)]
pub struct Context {
    pub heap: HeapRange,
    /// The sample position tables (`frame::sample_positions`, Mesa's
    /// `sample_positions` buffer, G/pan_device.c:110-115): the single
    /// sampled one first.
    pub sample_positions: u64,
    /// Bits 11:8 of TILER_FEATURES (`dev->tiler_features.max_levels`).
    pub tiler_max_levels: u32,
    pub tile_budget: TileBudget,
}

/// The values a frame's tiles start at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clear {
    /// The colour, as GL gives it; `None` keeps the target's contents
    /// (the colour preload of [`end_frame_preloaded`]).
    pub colour: Option<[f32; 4]>,
}

/// One render target of a frame: a slot of its framebuffer that has memory.
#[derive(Clone, Copy, Debug)]
pub struct Rt {
    pub target: Target,
    /// The colour its tiles start at, as GL gives it; `None` keeps the
    /// target's contents (the colour preload of [`end_frame_preloaded`]).
    pub clear: Option<[f32; 4]>,
}

/// A frame being built.
#[derive(Clone, Copy, Debug)]
pub struct OpenFrame {
    /// The frame's size, as its first colour target; of a frame of none
    /// ([`begin_frame_depth_only`]) the depth/stencil buffer's.
    pub target: Target,
    /// The render targets, by slot: slot i takes fragment output i. An empty
    /// one below [`OpenFrame::rt_count`] is a GL_NONE draw buffer (Mesa's
    /// `cbufs[i]` without a texture): a dummy target nothing is written to.
    pub rts: [Option<Rt>; MAX_COLOUR_TARGETS],
    /// The slots (`nr_cbufs`): 0 is a frame of no colour target.
    pub rt_count: usize,
    pub zs: Option<ZsAttachment>,
    /// The vertex/tiler chain.
    pub vtc: Chain,
    /// The tiler heap and context descriptors, made at the first tiling
    /// job (`jm_emit_tiler_desc`, G/pan_jm.c:409-460).
    pub tiler_context: Option<u64>,
    /// The local storage descriptor, at the first draw; its contents at the
    /// frame's end (`emit_tls`, G/pan_cmdstream.c:2960-2972, at submit).
    pub local_storage: Option<Block>,
    /// The largest thread-local storage a draw's programs use
    /// (`batch->stack_size`).
    pub tls_size: u32,
    /// The descriptors its draws repeat.
    pub packed: Packed,
    /// The blocks of its last draw.
    pub repeat: Repeat,
}

/// What a draw changes of an [`OpenFrame`] and a refused one gives back.
#[derive(Clone, Copy, Debug)]
pub struct Mark {
    vtc: Chain,
    tiler_context: Option<u64>,
    local_storage: Option<Block>,
    tls_size: u32,
}

impl OpenFrame {
    pub fn mark(&self) -> Mark {
        Mark {
            vtc: self.vtc,
            tiler_context: self.tiler_context,
            local_storage: self.local_storage,
            tls_size: self.tls_size,
        }
    }

    /// The frame as it was at `m`; the arenas are the caller's to rewind.
    pub fn undo(&mut self, m: Mark) {
        (self.vtc, self.tiler_context, self.local_storage, self.tls_size) =
            (m.vtc, m.tiler_context, m.local_storage, m.tls_size);
        self.repeat = Repeat::default();
    }
}

/// The data a kick takes: the vertex/tiler chain's first job and the
/// fragment job (`GENX(jm_submit_batch)`, G/pan_jm.c:190-230; the note's
/// `OsalMaliJobKick`). Either may be 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JobKick {
    pub vertex_tiler: u64,
    pub fragment: u64,
}

/// What [`end_frame`] wrote.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameEnd {
    pub kick: JobKick,
    /// The framebuffer descriptor (parameters, padding, ZS/CRC extension
    /// when there is one, render target).
    pub framebuffer: Block,
    /// The tag `pan_emit_fbd` returns, which the fragment job ORs into the
    /// descriptor's address.
    pub tag: u64,
    pub fragment_job: Block,
}

impl OpenFrame {
    /// The frame has no colour target ([`begin_frame_depth_only`]).
    pub fn no_colour(&self) -> bool {
        self.rt_count == 0
    }

    /// The slots `f` holds of, as a mask (bit i: slot i); an empty one never.
    fn slots(&self, f: impl Fn(&Rt) -> bool) -> u32 {
        self.rts.iter().enumerate().fold(0, |m, (i, rt)| m | u32::from(rt.as_ref().is_some_and(&f)) << i)
    }

    /// The slots with memory (`ctx->fb_rt_mask`).
    pub fn backed(&self) -> u32 {
        self.slots(|_| true)
    }

    /// The slots that keep what their target holds, which the colour
    /// preload draws back.
    pub fn kept(&self) -> u32 {
        self.slots(|rt| rt.clear.is_none())
    }
}

/// A frame of one colour target, with `zs` its depth/stencil attachment.
pub fn begin_frame(target: Target, zs: Option<ZsAttachment>, clear: Clear) -> Result<OpenFrame, FrameError> {
    begin_frame_slots(&[Some(Rt { target, clear: clear.colour })], zs)
}

/// A frame of the render targets `rts`, by slot (Mesa's `cbufs`; the last
/// has memory), each of the first one's size.
pub fn begin_frame_slots(rts: &[Option<Rt>], zs: Option<ZsAttachment>) -> Result<OpenFrame, FrameError> {
    let not_built = FrameError::NotBuilt(NOT_BUILT_TARGET);
    let first = rts.iter().flatten().next().ok_or(not_built)?.target;
    if rts.len() > MAX_COLOUR_TARGETS || rts.last().is_none_or(|r| r.is_none()) {
        return Err(FrameError::Invalid(INVALID_SLOTS));
    }
    for t in rts.iter().flatten().map(|r| r.target) {
        if t.samples != 1 || tile_format(t.format).is_none() || t.width == 0 || t.height == 0 {
            return Err(FrameError::NotBuilt(NOT_BUILT_TARGET));
        }
        if (t.width, t.height) != (first.width, first.height) {
            return Err(FrameError::Invalid(INVALID_SLOTS));
        }
    }
    let mut slots = [None; MAX_COLOUR_TARGETS];
    slots[..rts.len()].copy_from_slice(rts);
    Ok(OpenFrame {
        target: first,
        rts: slots,
        rt_count: rts.len(),
        zs,
        vtc: Chain::default(),
        tiler_context: None,
        local_storage: None,
        tls_size: 0,
        packed: Packed::default(),
        repeat: Repeat::default(),
    })
}

/// A frame of no colour target (a framebuffer object of a depth or
/// depth/stencil attachment alone, Mesa's `rt_count` 0) over `extent`'s
/// width, height and sample count (the depth/stencil buffer's: a
/// multisampled one is refused as a colour target of it is; its address,
/// rows and format are not read). Its end writes Mesa's dummy render target
/// (`pan_emit_rt`'s `!rt` branch, L/pan_desc.c:997-1015: RGBA8 tile
/// buffer, nothing written back) and sizes the tiles for it
/// (`pan_cbuf_bytes_per_pixel`, :569-594: 4 bytes a pixel); a draw into it
/// writes no colour ([`INVALID_DEPTH_ONLY_COLOUR`]).
pub fn begin_frame_depth_only(extent: Target, zs: Option<ZsAttachment>) -> Result<OpenFrame, FrameError> {
    if extent.width == 0 || extent.height == 0 {
        return Err(FrameError::NotBuilt(NOT_BUILT_TARGET));
    }
    let target = Target { gpu: 0, row_stride: 0, format: TargetFormat::Rgba8888, ..extent };
    let open = begin_frame(target, zs, Clear { colour: None })?;
    Ok(OpenFrame { rts: [None; MAX_COLOUR_TARGETS], rt_count: 0, ..open })
}

/// The frame's local storage descriptor, allocated once (`batch->tls`,
/// G/pan_jm.c:25-38).
pub(super) fn local_storage_block(arena: &mut Arena, open: &mut OpenFrame) -> Result<u64, FrameError> {
    if let Some(b) = open.local_storage {
        return Ok(b.gpu);
    }
    let b = arena.alloc(LocalStorage::LENGTH, LocalStorage::ALIGN as u64)?;
    open.local_storage = Some(b);
    Ok(b.gpu)
}

/// The frame's tiler context, made once (`jm_emit_tiler_desc`,
/// G/pan_jm.c:409-460): the Tiler Heap descriptor over the whole heap, then
/// the Bifrost Tiler Context with the frame's hierarchy mask and size, the
/// polygon list left 0 (the tiler takes it from the heap).
pub(super) fn tiler_context(arena: &mut Arena, ctx: &Context, open: &mut OpenFrame) -> Result<u64, FrameError> {
    if let Some(t) = open.tiler_context {
        return Ok(t);
    }
    let h = ctx.heap;
    let heap = TilerHeap { size: h.size as u32, base: h.base, bottom: h.base, top: h.base + h.size };
    let heap_desc = arena.upload(&heap.pack()?, TilerHeap::ALIGN as u64)?;
    let t = open.target;
    let tiler = TilerContext {
        hierarchy_mask: hierarchy_mask(t.width, t.height, ctx.tiler_max_levels, h.size),
        sample_pattern: SamplePattern::SINGLE_SAMPLED,
        fb_width: t.width,
        fb_height: t.height,
        heap: heap_desc.gpu,
        ..TilerContext::default()
    };
    let b = arena.upload(&tiler.pack()?, TilerContext::ALIGN as u64)?;
    open.tiler_context = Some(b.gpu);
    Ok(b.gpu)
}

/// The words of a target's layout, which [`begin_frame`] checked.
pub(super) fn tile(f: TargetFormat) -> Result<TileFormat, FrameError> {
    tile_format(f).ok_or(FrameError::NotBuilt(NOT_BUILT_TARGET))
}

/// One Render Target descriptor (`pan_emit_rt`, L/pan_desc.c:993-1059, and
/// `GENX(pan_emit_linear_color_attachment)`, :821-843) at `offset` bytes of
/// the tile buffer: clean tiles written when the frame clears it, dithering
/// on, single sampled, linear, the clear colour packed as the tile buffer
/// holds it (`pan_pack_color`, draw.rs `clear_colour`). Without a target
/// Mesa's dummy (the `!rt` branch, :997-1015): nothing cleared or written
/// back (write enable clear), an RGBA8 tile buffer in the interleaved block
/// format.
fn render_target(rt: Option<&Rt>, offset: u32) -> Result<RgbRenderTarget, FrameError> {
    let Some(Rt { target: t, clear }) = rt else {
        return Ok(RgbRenderTarget {
            internal_buffer_offset: offset,
            dithering_enable: true,
            internal_format: ColorBufferInternalFormat::R8G8B8A8,
            writeback_block_format: BlockFormat::TILED_U_INTERLEAVED,
            ..RgbRenderTarget::default()
        });
    };
    let f = tile(t.format)?;
    Ok(RgbRenderTarget {
        internal_buffer_offset: offset,
        clean_tile_write_enable: clear.is_some(),
        dithering_enable: true,
        internal_format: f.internal,
        write_enable: true,
        writeback_format: f.writeback,
        writeback_block_format: BlockFormat::LINEAR,
        writeback_msaa: Msaa::SINGLE,
        swizzle: f.swizzle,
        srgb: f.srgb,
        writeback_buffer: RtBuffer { base: t.gpu, row_stride: t.row_stride, surface_stride: t.row_stride * t.height },
        clear: clear.map_or_else(Default::default, |c| clear_colour(c, t.format)),
        ..RgbRenderTarget::default()
    })
}

/// Ends the frame: the local storage's contents (`GENX(pan_emit_tls)`,
/// L/pan_desc.c:903-938: a frame whose programs use none is the default,
/// else `storage` with Mesa's stack shift and its address as it is, no
/// packed addressing below arch 9), the framebuffer descriptor and the
/// fragment job.
///
/// The framebuffer (`GENX(pan_emit_fbd)`, L/pan_desc.c:1369-1514): the
/// single sampled positions, no pre- or post-frame shader, the tiler
/// context, the whole target as the bounding box, Mesa's tile size and
/// allocation ([`tile_size`]), the tie-break rule of fewer than 16
/// samples, a render target a slot, D24 when there is no depth buffer, the
/// depth and stencil clear values, Z written back when there is a depth
/// buffer (`fb->zs.discard.z` is clear for a buffer the frame keeps); a
/// combined D24S8 buffer has no separate stencil view, so `S Write Enable`
/// stays clear (G/pan_job.c:555-611). The ZS/CRC extension
/// (`pan_emit_zs_crc_ext`, :502-560, `GENX(pan_emit_linear_zs_attachment)`,
/// :357-374) when there is a depth/stencil buffer: no CRC, linear D24S8.
/// The render targets are [`render_target`]'s.
///
/// The fragment job (`jm_emit_fragment_job`, G/pan_jm.c:280-297, and
/// `GENX(pan_emit_fragment_job_payload)`, L/pan_desc.c:1681-1701): every
/// tile, the tagged framebuffer, index 1 of its own chain.
pub fn end_frame(
    arena: &mut Arena,
    ctx: &Context,
    open: &mut OpenFrame,
    storage: Option<ThreadStorage>,
) -> Result<FrameEnd, FrameError> {
    end_frame_preloaded(arena, ctx, open, storage, &Preload::default())
}

/// [`end_frame`] of a frame that keeps a target (`Rt::clear` `None`)
/// or its depth/stencil buffer (`preload.zs`), each loaded into the tile
/// buffers by its pre-frame shader ([`preload`]): the target's clean tiles
/// are then not written (`GENX(pan_get_clean_tile_info)`,
/// L/pan_desc.c:1262-1300: only a cleared buffer's are, and the
/// depth/stencil buffer's when either plane is cleared) and a kept plane's
/// clear value is 0 (`fb->zs.clear_value`, set only for a cleared plane,
/// G/pan_job.c:616-624). The colour program is that of the kept targets
/// ([`OpenFrame::kept`]). A kept target without the colour program, a
/// depth/stencil program without a buffer, or one that draws back no
/// plane, is refused.
pub fn end_frame_preloaded(
    arena: &mut Arena,
    ctx: &Context,
    open: &mut OpenFrame,
    storage: Option<ThreadStorage>,
    preload: &Preload,
) -> Result<FrameEnd, FrameError> {
    let rows_ok = |stride: u32| stride.is_multiple_of(ROW_ALIGN);
    if open.rts.iter().flatten().any(|r| !r.target.on_texture_rows()) || open.zs.is_some_and(|z| !rows_ok(z.row_stride))
    {
        return Err(FrameError::Invalid(INVALID_ROW_STRIDE));
    }
    /* a frame of no colour target keeps none (and its colour preload is
     * refused below) */
    let keep_colour = open.kept() != 0;
    let keep_zs = preload.zs.is_some();
    let kept = preload::zs_planes(preload);
    if keep_colour != preload.colour.is_some() || (keep_zs && (open.zs.is_none() || kept == [false; 2])) {
        return Err(FrameError::Invalid(INVALID_PRELOAD));
    }
    for p in [preload.colour, preload.zs].into_iter().flatten() {
        open.tls_size = open.tls_size.max(p.info.tls_size);
    }
    /* a frame with no draw (a clear alone) has no tiler context: Mesa
     * makes it at the first tiling job (`jm_emit_tiler_desc`,
     * G/pan_jm.c:412-456), so the framebuffer's stays 0 (:276) and the
     * kick has no vertex/tiler chain */
    let tiler = open.tiler_context.unwrap_or(0);
    /* the pre-frame shaders use the frame's local storage (`tsd`, G/pan_fb_preload.c:1029),
     * so it is made before its contents are written */
    let dcds = if keep_colour || keep_zs {
        let tsd = local_storage_block(arena, open)?;
        preload::frame_shader_dcds(arena, open, preload, tsd)?
    } else {
        None
    };
    let t = open.target;
    if let Some(ls) = open.local_storage {
        let tls = if open.tls_size == 0 {
            LocalStorage::default()
        } else {
            let s = storage
                .filter(|s| s.tls_size >= open.tls_size && s.gpu.is_multiple_of(16))
                .ok_or(FrameError::Invalid(INVALID_THREAD_STORAGE))?;
            LocalStorage {
                tls_size: super::super::draw::tls_stack_shift(open.tls_size),
                tls_base_pointer: s.gpu,
                ..LocalStorage::default()
            }
        };
        arena.write(ls, 0, &tls.pack()?)?;
    }
    /* `pan_cbuf_bytes_per_pixel` (L/pan_desc.c:569-594): every target's
     * bytes; with an empty slot (or none at all) at least the dummy's 4 */
    let slots = &open.rts[..open.rt_count];
    let rt_count = slots.len().max(1) as u32;
    let mut bytes_per_pixel = slots.iter().flatten().map(|r| r.target.format.tib_bytes()).sum::<u32>();
    if slots.iter().flatten().count() < rt_count as usize {
        bytes_per_pixel = bytes_per_pixel.max(4);
    }
    let (tile_px, cbuf) = tile_size(ctx.tile_budget, bytes_per_pixel, 1);
    let zs = open.zs;
    /* the depth/stencil tiles are written clean when the frame clears a
     * plane (both without a preload) */
    let zs_clean = zs.is_some() && kept != [true; 2];
    let (pre_frame_0, pre_frame_1) = preload::modes(preload, open.kept() != open.backed() || zs_clean);
    let params = FramebufferParameters {
        sample_locations: ctx.sample_positions,
        pre_frame_0,
        pre_frame_1,
        frame_shader_dcds: dcds.map_or(0, |b| b.gpu),
        post_frame: PrePostFrameShaderMode::NEVER,
        tiler,
        width: t.width,
        height: t.height,
        bound_min_x: 0,
        bound_min_y: 0,
        bound_max_x: t.width - 1,
        bound_max_y: t.height - 1,
        effective_tile_size: tile_px,
        tie_break_rule: TieBreakRule::MINUS_180_IN_0_OUT,
        render_target_count: rt_count,
        /* `pan_get_z_internal_format` of Z24_UNORM_S8_UINT is D24, as the
         * default without a buffer */
        z_internal_format: ZInternalFormat::D24,
        z_clear: zs.filter(|_| !kept[0]).map_or(0.0, |z| z.clear_depth),
        s_clear: zs.filter(|_| !kept[1]).map_or(0, |z| u32::from(z.clear_stencil)),
        z_write_enable: zs.is_some(),
        color_buffer_allocation: cbuf,
        sample_count: 1,
        sample_pattern: SamplePattern::SINGLE_SAMPLED,
        has_zs_crc_extension: zs.is_some(),
        ..FramebufferParameters::default()
    };
    let ext_len = if zs.is_some() { ZsCrcExtension::LENGTH } else { 0 };
    let rts_at = FramebufferParameters::LENGTH + 64 + ext_len;
    let fbd = arena.alloc(rts_at + RgbRenderTarget::LENGTH * rt_count as usize, 64)?;
    arena.write(fbd, 0, &params.pack()?)?;
    /* the Framebuffer's Padding section stays zero */
    if let Some(z) = zs {
        let ext = ZsCrcExtension {
            zs: ZsTarget {
                write_format: ZsFormat::D24S8,
                block_format: BlockFormat::LINEAR,
                msaa: Msaa::SINGLE,
                /* `pan_clean_tile_write_zs_enabled`: the frame clears the
                 * buffer's depth or its stencil (D24S8 having one),
                 * `GENX(pan_get_clean_tile_info)`, L/pan_desc.c:1281-1290 */
                clean_tile_write_enable: zs_clean,
                base: z.gpu,
                row_stride: z.row_stride,
                surface_stride: z.row_stride * t.height,
            },
            /* no separate stencil: Mesa leaves S's Write Format 0, which
             * v7.xml names no value of and the packer refuses unset; it is
             * packed as S8 and its four bits (112..115) cleared after */
            s: STarget { write_format: SFormat::S8, ..STarget::default() },
            ..ZsCrcExtension::default()
        };
        let mut bytes = ext.pack()?;
        bytes[14] &= !0xf;
        arena.write(fbd, FramebufferParameters::LENGTH + 64, &bytes)?;
    }
    /* `pan_emit_rts` (L/pan_desc.c:1323-1341): each target's part of the
     * tile buffer after the ones before it; an empty slot takes none */
    let mut offset = 0;
    for i in 0..rt_count as usize {
        let rt = open.rts[i];
        arena.write(fbd, rts_at + RgbRenderTarget::LENGTH * i, &render_target(rt.as_ref(), offset)?.pack()?)?;
        offset += rt.map_or(0, |r| r.target.format.tib_bytes() * tile_px);
    }
    let tag = FramebufferPointer {
        zs_crc_extension_present: zs.is_some(),
        render_target_count: rt_count,
        pointer: 0,
        ..FramebufferPointer::default()
    }
    .pack()?;
    let tag = u64::from_le_bytes(tag);
    let job = arena.alloc(FragmentJob::LENGTH, FragmentJob::ALIGN as u64)?;
    let payload = FragmentJobPayload {
        bound_min_x: 0,
        bound_min_y: 0,
        bound_max_x: (t.width - 1) >> TILE_SHIFT,
        bound_max_y: (t.height - 1) >> TILE_SHIFT,
        framebuffer: fbd.gpu | tag,
        ..FragmentJobPayload::default()
    };
    arena.write(job, FragmentJob::PAYLOAD_OFFSET, &payload.pack()?)?;
    let mut chain = Chain::default();
    chain.add_job(arena, job, JobType::FRAGMENT, false, 0)?;
    Ok(FrameEnd {
        kick: JobKick { vertex_tiler: open.vtc.first_job, fragment: chain.first_job },
        framebuffer: fbd,
        tag,
        fragment_job: job,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tile_size_is_mesas_for_the_g31() {
        /* pf_tri's trace: "Effective Tile Size: 256", "Color Buffer
         * Allocation: 1024" for one RGBA8 target */
        assert_eq!(tile_size(G31_TILE_BUDGET, 4, 1), (256, 1024));
    }

    #[test]
    fn rows_not_on_64_bytes_are_refused() {
        /* gl_test case 168: a 600-wide depth/stencil buffer at 4 bytes a
         * pixel, 2400 bytes a row (Mesa's: 2432) */
        let mut mem = vec![0u8; 64 * 1024];
        let mut arena = Arena::new("desc", 0x1000_0000, &mut mem).unwrap();
        let ctx = Context {
            heap: HeapRange { base: 0x8000_0000, size: 128 << 20 },
            sample_positions: 0x2000_0000,
            tiler_max_levels: 2,
            tile_budget: G31_TILE_BUDGET,
        };
        let target = Target {
            gpu: 0x3000_0000,
            width: 600,
            height: 600,
            row_stride: 2432,
            format: TargetFormat::Rgba8888,
            samples: 1,
        };
        let clear = Clear { colour: Some([0.0, 0.0, 0.0, 1.0]) };
        let zs = |row_stride| ZsAttachment { gpu: 0x4000_0000, row_stride, clear_depth: 1.0, clear_stencil: 0 };
        let mut open = begin_frame(target, Some(zs(2400)), clear).unwrap();
        assert_eq!(end_frame(&mut arena, &ctx, &mut open, None).unwrap_err(), FrameError::Invalid(INVALID_ROW_STRIDE));
        let mut open = begin_frame(Target { row_stride: 2400, ..target }, None, clear).unwrap();
        assert_eq!(end_frame(&mut arena, &ctx, &mut open, None).unwrap_err(), FrameError::Invalid(INVALID_ROW_STRIDE));
        let mut open = begin_frame(Target { gpu: target.gpu + 32, ..target }, None, clear).unwrap();
        assert_eq!(end_frame(&mut arena, &ctx, &mut open, None).unwrap_err(), FrameError::Invalid(INVALID_ROW_STRIDE));
        let mut open = begin_frame(target, Some(zs(2432)), clear).unwrap();
        assert!(end_frame(&mut arena, &ctx, &mut open, None).is_ok());
    }

    #[test]
    fn hierarchy_mask_is_mesas() {
        /* TILER_FEATURES 0x209 (the board): two levels, 0x82 for 64x64
         * with the 128 MiB heap, as the trace's "Hierarchy Mask: 130" */
        assert_eq!(hierarchy_mask(64, 64, 2, 128 << 20), 0x82);
        assert_eq!(hierarchy_mask(4096, 16, 2, 128 << 20), 0x82 << 1);
        assert_eq!(hierarchy_mask(64, 64, 8, 128 << 20), 0xff);
        assert_eq!(bins_pointer_size(64, 64, 0xff), 4 * 64);
        assert_eq!(hierarchy_mask(64, 64, 8, 4 * 64), 0xfe);
    }
}
