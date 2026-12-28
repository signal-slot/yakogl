// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The back end's calls into a frame builder, over the GPU's arch
//! (docs/notes/mali-arch7-backend.md, stage 5): [`Arch`], implemented by
//! [`V10`] (src/mali/frame.rs: Valhall, CSF, the Mali-G610 and G310) and
//! [`Jm`] (src/mali/jm/: Bifrost, the job manager, the Mali-G31). The arch
//! is the GPU's (`pan_arch`, `GPU_ID` bits 31:28, Mesa 26.2.1
//! src/panfrost/lib/pan_props.h `pan_arch`), read once at the back end's
//! bring-up ([`ArchKind::of`]).
//!
//! The trait is the 13 calls the back end makes into a frame builder, each
//! with the arguments the CSF builder takes and, where the job manager
//! needs something CSF does not, one more that [`V10`] leaves unread:
//!
//! - the GPU-wide state: [`Arch::build_context`], [`Arch::tiler_max_levels`],
//!   [`Arch::user_regs`], [`Arch::queue_init`];
//! - a frame: [`Arch::begin_frame_slots`], [`Arch::begin_frame_depth_only`],
//!   [`Arch::add_draw`], [`Arch::add_draw_to_targets`],
//!   [`Arch::upload_program_cached`], [`Arch::end_frame`],
//!   [`Arch::resolve_frame`];
//! - its thread storage: [`Arch::alloc_thread_storage`],
//!   [`Arch::tls_total_bytes`].
//!
//! What differs is in the associated types: the context, the open frame,
//! the program and its description, the kick, and what a frame records
//! its work into beside its descriptor arena ([`Arch::Record`]: CSF's
//! command stream; the job manager's GPU-only varying arena, Mesa's
//! `invisible_pool`, as its jobs are descriptors and chain in the
//! descriptor arena).
//!
//! [`V10`] is each call of src/mali/frame.rs as it is, so the CSF back end
//! writes the same bytes through it. [`Jm`] builds what src/mali/jm/
//! builds, a frame of single-sampled colour targets or of none, and refuses
//! the rest by name ([`NOT_BUILT_JM_QUEUE`], [`NOT_BUILT_JM_RESOLVE`]).

use super::arena::{Arena, Pool};
use super::cs::Stream;
use super::draw::{DrawCall, GpuThreads, Target, ThreadStorage, ZsAttachment};
use super::frame::{self, FrameError, FrameShader, SampleStore, ShaderMeta, TileBudget, MAX_COLOUR_TARGETS};
use super::jm;

/// The job manager has no command-stream queue: nothing to initialise
/// (Mesa's `GENX(jm_init_context)` makes none, G/pan_jm.c).
pub const NOT_BUILT_JM_QUEUE: &str = "mali jm: the job manager has no command-stream queue to initialise";
/// A multisampled frame's resolve.
pub const NOT_BUILT_JM_RESOLVE: &str = "mali jm: a multisampled frame's resolve is not built yet";
/// A GPU of an arch this back end draws for on neither path.
pub const NOT_BUILT_ARCH: &str = "mali: the GPU is neither arch 10 (Valhall, CSF) nor arch 7 (Bifrost, job manager)";

/// The GPU's arch, as the back end draws for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchKind {
    /// Arch 10: [`V10`].
    V10,
    /// Arch 7: [`Jm`].
    Jm,
}

impl ArchKind {
    /// `pan_arch(gpu_id)` (`GPU_ID` bits 31:28) as the back end draws for
    /// it; `None` for any other arch ([`NOT_BUILT_ARCH`]).
    pub fn of(gpu_id: u32) -> Option<ArchKind> {
        match gpu_id >> 28 {
            10 => Some(ArchKind::V10),
            7 => Some(ArchKind::Jm),
            _ => None,
        }
    }
}

/// The tiler heap the OSAL made: CSF's chunked heap (its first chunk and
/// the chunk size, `OSAL_QUERY_MALI_TILER_HEAP`) or the job manager's one
/// growable buffer (its address and size, `OSAL_QUERY_MALI_JM_HEAP`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Heap {
    pub gpu: u64,
    /// CSF: the chunk size; unread by the job manager.
    pub chunk_size: u32,
    /// The job manager: the buffer's size; unread by CSF.
    pub size: u64,
}

/// A frame builder: the calls the back end makes, by arch.
pub trait Arch {
    /// What every frame of the GPU shares.
    type Context: Copy;
    /// A frame being built.
    type Open;
    /// What a program is described by before its upload.
    type Meta<'a>;
    /// A program in GPU memory.
    type Program<'a>: Copy;
    /// What [`Arch::end_frame`] and [`Arch::resolve_frame`] give for the
    /// submit.
    type Kick;
    /// What a frame records into beside its descriptor arena.
    type Record<'r, 'm: 'r>;

    /// The GPU-wide state, built once into `arena`.
    fn build_context(
        arena: &mut Arena,
        heap: Heap,
        geometry_buffer: u64,
        tiler_max_levels: u32,
        tile_budget: TileBudget,
    ) -> Result<Self::Context, FrameError>;
    /// `TILER_FEATURES` bits 11:8.
    fn tiler_max_levels(tiler_features: u32) -> u32;
    /// The registers a command stream may name; `None` when there are none.
    fn user_regs(cs_reg_count: u32, unpreserved: u32) -> Option<u32>;
    /// The queue's initialisation, before the first frame.
    fn queue_init(rec: &mut Self::Record<'_, '_>, heap_ctx: u64) -> Result<(), FrameError>;
    /// A frame of colour target `target` (with `more` after it, `empty`
    /// slots between) starting from `clear` (`None`: the target's
    /// contents). CSF takes the target and the clear at the frame's end.
    fn begin_frame_slots(
        desc: &mut Arena,
        rec: &mut Self::Record<'_, '_>,
        target: &Target,
        clear: Option<[f32; 4]>,
        more: &[Target],
        empty: u8,
    ) -> Result<Self::Open, FrameError>;
    /// A frame with no colour target, `extent` the depth/stencil buffer's
    /// width and height (its other fields unread), which the job manager's
    /// frame takes at its start and CSF does not read.
    fn begin_frame_depth_only(
        desc: &mut Arena,
        rec: &mut Self::Record<'_, '_>,
        extent: &Target,
    ) -> Result<Self::Open, FrameError>;
    /// One draw; `bounds` are an indexed draw's index bounds, which the
    /// job manager's vertex job needs and CSF does not read.
    #[allow(clippy::too_many_arguments)]
    fn add_draw<'a>(
        open: &mut Self::Open,
        desc: &mut Arena,
        rec: &mut Self::Record<'_, '_>,
        ctx: &Self::Context,
        t: &Target,
        has_zs: bool,
        d: &DrawCall<'a, Self::Program<'a>>,
        bounds: Option<[u32; 2]>,
    ) -> Result<(), FrameError>;
    /// One draw with a colour mask a target.
    #[allow(clippy::too_many_arguments)]
    fn add_draw_to_targets<'a>(
        open: &mut Self::Open,
        desc: &mut Arena,
        rec: &mut Self::Record<'_, '_>,
        ctx: &Self::Context,
        t: &Target,
        has_zs: bool,
        d: &DrawCall<'a, Self::Program<'a>>,
        masks: &[u8; MAX_COLOUR_TARGETS],
    ) -> Result<(), FrameError>;
    /// A program's binary into `code` (and its descriptor into `spds`,
    /// where the arch has one), once a frame.
    fn upload_program_cached<'a>(
        open: &mut Self::Open,
        code: &mut Arena,
        spds: &mut Arena,
        binary: &[u8],
        meta: Self::Meta<'a>,
    ) -> Result<Self::Program<'a>, FrameError>;
    /// The frame's end: its last descriptors and the kick.
    #[allow(clippy::too_many_arguments)]
    fn end_frame(
        open: &mut Self::Open,
        desc: &mut Arena,
        rec: &mut Self::Record<'_, '_>,
        ctx: &Self::Context,
        t: &Target,
        clear: [f32; 4],
        zs: Option<ZsAttachment>,
    ) -> Result<Self::Kick, FrameError>;
    /// A multisampled frame's resolve, in the same kick.
    fn resolve_frame(
        desc: &mut Arena,
        rec: &mut Self::Record<'_, '_>,
        ctx: &Self::Context,
        t: &Target,
        store: SampleStore,
        preload: FrameShader,
    ) -> Result<Self::Kick, FrameError>;
    /// The frame's thread-local storage from `arena`, when its programs use
    /// some.
    fn alloc_thread_storage(open: &mut Self::Open, arena: &mut Arena, threads: GpuThreads) -> Result<(), FrameError>;
    /// The bytes of thread-local storage a frame needs.
    fn tls_total_bytes(tls_size: u32, threads: GpuThreads) -> Option<usize>;
}

/// Arch 10 (src/mali/frame.rs), each call as it is.
pub struct V10;

impl Arch for V10 {
    type Context = frame::Context;
    type Open = frame::OpenFrame;
    type Meta<'a> = ShaderMeta<'a>;
    type Program<'a> = frame::Program<'a>;
    type Kick = frame::Frame;
    type Record<'r, 'm: 'r> = Stream<'m>;

    fn build_context(
        arena: &mut Arena,
        heap: Heap,
        geometry_buffer: u64,
        tiler_max_levels: u32,
        tile_budget: TileBudget,
    ) -> Result<frame::Context, FrameError> {
        frame::build_context(arena, heap.gpu, heap.chunk_size, geometry_buffer, tiler_max_levels, tile_budget)
    }

    fn tiler_max_levels(tiler_features: u32) -> u32 {
        frame::tiler_max_levels(tiler_features)
    }

    fn user_regs(cs_reg_count: u32, unpreserved: u32) -> Option<u32> {
        frame::user_regs(cs_reg_count, unpreserved)
    }

    fn queue_init(rec: &mut Stream<'_>, heap_ctx: u64) -> Result<(), FrameError> {
        frame::queue_init(rec, heap_ctx)
    }

    fn begin_frame_slots(
        desc: &mut Arena,
        rec: &mut Stream<'_>,
        _target: &Target,
        _clear: Option<[f32; 4]>,
        more: &[Target],
        empty: u8,
    ) -> Result<frame::OpenFrame, FrameError> {
        frame::begin_frame_slots(desc, rec, more, empty)
    }

    fn begin_frame_depth_only(
        desc: &mut Arena,
        rec: &mut Stream<'_>,
        _extent: &Target,
    ) -> Result<frame::OpenFrame, FrameError> {
        frame::begin_frame_depth_only(desc, rec)
    }

    fn add_draw<'a>(
        open: &mut frame::OpenFrame,
        desc: &mut Arena,
        rec: &mut Stream<'_>,
        ctx: &frame::Context,
        t: &Target,
        has_zs: bool,
        d: &DrawCall<'a, frame::Program<'a>>,
        _bounds: Option<[u32; 2]>,
    ) -> Result<(), FrameError> {
        frame::add_draw(open, desc, rec, ctx, t, has_zs, d)
    }

    fn add_draw_to_targets<'a>(
        open: &mut frame::OpenFrame,
        desc: &mut Arena,
        rec: &mut Stream<'_>,
        ctx: &frame::Context,
        t: &Target,
        has_zs: bool,
        d: &DrawCall<'a, frame::Program<'a>>,
        masks: &[u8; MAX_COLOUR_TARGETS],
    ) -> Result<(), FrameError> {
        frame::add_draw_to_targets(open, desc, rec, ctx, t, has_zs, d, masks)
    }

    fn upload_program_cached<'a>(
        open: &mut frame::OpenFrame,
        code: &mut Arena,
        spds: &mut Arena,
        binary: &[u8],
        meta: Self::Meta<'a>,
    ) -> Result<Self::Program<'a>, FrameError> {
        frame::upload_program_cached(&mut open.programs, code, spds, binary, meta)
    }

    fn end_frame(
        open: &mut frame::OpenFrame,
        desc: &mut Arena,
        rec: &mut Stream<'_>,
        ctx: &frame::Context,
        t: &Target,
        clear: [f32; 4],
        zs: Option<ZsAttachment>,
    ) -> Result<frame::Frame, FrameError> {
        frame::end_frame(open, desc, rec, ctx, t, clear, zs)
    }

    fn resolve_frame(
        desc: &mut Arena,
        rec: &mut Stream<'_>,
        ctx: &frame::Context,
        t: &Target,
        store: SampleStore,
        preload: FrameShader,
    ) -> Result<frame::Frame, FrameError> {
        frame::resolve_frame(desc, rec, ctx, t, store, preload)
    }

    fn alloc_thread_storage(
        open: &mut frame::OpenFrame,
        arena: &mut Arena,
        threads: GpuThreads,
    ) -> Result<(), FrameError> {
        frame::alloc_thread_storage(open, arena, threads)
    }

    fn tls_total_bytes(tls_size: u32, threads: GpuThreads) -> Option<usize> {
        frame::tls_total_bytes(tls_size, threads)
    }
}

/// Arch 7 (src/mali/jm/).
pub struct Jm;

impl Jm {
    /// [`Arch::end_frame`] of a frame that keeps its target or its
    /// depth/stencil buffer, loaded by the frame shaders of `preload`
    /// (`jm::frame::end_frame_preloaded`): the attachment as the frame
    /// ends with it, then jm's end with the
    /// storage [`Arch::alloc_thread_storage`] gave. The job manager's
    /// frame shaders have no place in the CSF trait.
    pub fn end_frame_preloaded(
        open: &mut JmOpen,
        desc: &mut Arena,
        ctx: &jm::frame::Context,
        zs: Option<ZsAttachment>,
        preload: &jm::preload::Preload,
    ) -> Result<jm::frame::FrameEnd, FrameError> {
        open.frame.zs = zs;
        jm::frame::end_frame_preloaded(desc, ctx, &mut open.frame, open.storage, preload)
    }
}

impl Jm {
    /// jm's draw with what it does with each target of the frame, by slot
    /// (`jm::draw::add_draw_outputs`).
    pub fn add_draw_outputs<'a>(
        open: &mut JmOpen,
        desc: &mut Arena,
        rec: &mut Pool<'_>,
        ctx: &jm::frame::Context,
        d: &DrawCall<'a, jm::program::Program<'a>>,
        outputs: &jm::draw::Outputs,
        bounds: Option<[u32; 2]>,
    ) -> Result<(), FrameError> {
        if jm::draw::add_draw_outputs(desc, rec, ctx, &mut open.frame, d, outputs, bounds)?.is_some() {
            open.draws += 1;
        }
        Ok(())
    }
}

/// A job-manager frame being built: jm's, and the thread storage
/// [`Arch::alloc_thread_storage`] gave it, which its end names.
#[derive(Clone, Copy, Debug)]
pub struct JmOpen {
    pub frame: jm::frame::OpenFrame,
    pub storage: Option<ThreadStorage>,
    /// The draws added so far.
    pub draws: u32,
    /// The program binaries the frame has uploaded.
    pub programs: JmProgramCache,
}

/// The program binaries a job-manager frame has uploaded, as arch 10's
/// [`frame::ProgramCache`]: a draw (or a frame shader) whose binary the
/// code arena already holds, padded, points at that copy. Mesa uploads a
/// program once, when it is compiled (`panfrost_shader_get`), so a frame
/// of many draws of one program costs its code once, not once a draw
/// (gl_test case 183 draws one program many times in a frame). Arch 7 has
/// no shader program descriptor: the binary is the whole of it. The table
/// keeps the last [`frame::PROGRAM_CACHE_ENTRIES`] binaries; one it no
/// longer holds is uploaded again, which costs room and is never wrong.
#[derive(Clone, Copy, Debug, Default)]
pub struct JmProgramCache {
    entries: [Option<super::arena::Block>; frame::PROGRAM_CACHE_ENTRIES],
    next: usize,
    /// The binaries of the programs drawn last, by [`JmBinary`].
    named: [Option<(JmBinary, super::arena::Block)>; frame::PROGRAM_CACHE_ENTRIES],
    next_named: usize,
    /// Uploads a lookup saved.
    pub hits: u32,
}

/// A program's binary by name: the program's serial
/// (`KeptProgram::serial`) and whether it is the vertex stage's. The same
/// name is the same bytes, which need no look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JmBinary {
    pub serial: core::num::NonZeroU32,
    pub vertex: bool,
}

impl JmProgramCache {
    /// Forget the binaries at or past offset `top` of the code arena, which
    /// was rewound there: a refused draw's own.
    pub fn forget_from(&mut self, top: usize) {
        for e in &mut self.entries {
            if e.is_some_and(|b| b.offset + b.len > top) {
                *e = None;
            }
        }
        for e in &mut self.named {
            if e.is_some_and(|(_, b)| b.offset + b.len > top) {
                *e = None;
            }
        }
    }
}

impl Jm {
    /// [`Arch::upload_program_cached`] of the binary `name`: found by its
    /// name when the frame has drawn it, else by its bytes (two programs may
    /// share a stage's) or uploaded, and then found by its name.
    pub fn upload_named<'a>(
        open: &mut JmOpen,
        code: &mut Arena,
        name: JmBinary,
        binary: &[u8],
        meta: jm::program::ProgramInfo<'a>,
    ) -> Result<jm::program::Program<'a>, FrameError> {
        let cache = &mut open.programs;
        if let Some((_, b)) = cache.named.iter().flatten().find(|(n, _)| *n == name) {
            cache.hits += 1;
            return Ok(jm::program::Program { binary: b.gpu, serial: Some(name.serial), info: meta });
        }
        let (block, program) = Self::upload_binary(open, code, binary, meta)?;
        let cache = &mut open.programs;
        cache.named[cache.next_named] = Some((name, block));
        cache.next_named = (cache.next_named + 1) % cache.named.len();
        Ok(jm::program::Program { serial: Some(name.serial), ..program })
    }

    /// [`Arch::upload_program_cached`], with the binary's block.
    fn upload_binary<'a>(
        open: &mut JmOpen,
        code: &mut Arena,
        binary: &[u8],
        meta: jm::program::ProgramInfo<'a>,
    ) -> Result<(super::arena::Block, jm::program::Program<'a>), FrameError> {
        let len = binary.len().next_multiple_of(128).max(128);
        let cache = &mut open.programs;
        for e in cache.entries.iter().flatten() {
            if e.len == len && code.bytes(*e)?[..binary.len()] == *binary {
                cache.hits += 1;
                return Ok((*e, jm::program::Program { binary: e.gpu, serial: None, info: meta }));
            }
        }
        let b = code.alloc(len, 128)?;
        code.write(b, 0, binary)?;
        const ZEROS: [u8; 128] = [0; 128];
        let tail = len - binary.len();
        if tail > 0 {
            code.write(b, binary.len(), &ZEROS[..tail.min(128)])?;
        }
        cache.entries[cache.next] = Some(b);
        cache.next = (cache.next + 1) % cache.entries.len();
        Ok((b, jm::program::Program { binary: b.gpu, serial: None, info: meta }))
    }
}

impl Arch for Jm {
    type Context = jm::frame::Context;
    type Open = JmOpen;
    type Meta<'a> = jm::program::ProgramInfo<'a>;
    type Program<'a> = jm::program::Program<'a>;
    type Kick = jm::frame::FrameEnd;
    type Record<'r, 'm: 'r> = Pool<'m>;

    /// The heap as one growable buffer, and the sample position tables in
    /// `arena` ([`frame::sample_positions`], Mesa's per-device buffer,
    /// G/pan_device.c:110-115). The job manager has no geometry buffer.
    fn build_context(
        arena: &mut Arena,
        heap: Heap,
        _geometry_buffer: u64,
        tiler_max_levels: u32,
        tile_budget: TileBudget,
    ) -> Result<jm::frame::Context, FrameError> {
        let positions = frame::sample_positions(arena)?;
        Ok(jm::frame::Context {
            heap: jm::frame::HeapRange { base: heap.gpu, size: heap.size },
            sample_positions: positions.gpu,
            tiler_max_levels,
            tile_budget,
        })
    }

    /// Bits 11:8 on every arch (Mesa pan_props.c `pan_query_tiler_features`).
    fn tiler_max_levels(tiler_features: u32) -> u32 {
        frame::tiler_max_levels(tiler_features)
    }

    /// No command stream.
    fn user_regs(_cs_reg_count: u32, _unpreserved: u32) -> Option<u32> {
        None
    }

    fn queue_init(_rec: &mut Pool<'_>, _heap_ctx: u64) -> Result<(), FrameError> {
        Err(FrameError::NotBuilt(NOT_BUILT_JM_QUEUE))
    }

    fn begin_frame_slots(
        _desc: &mut Arena,
        _rec: &mut Pool<'_>,
        target: &Target,
        clear: Option<[f32; 4]>,
        more: &[Target],
        empty: u8,
    ) -> Result<JmOpen, FrameError> {
        /* no clear: the frame keeps the targets, which its end loads with
         * the colour preload program ([`Jm::end_frame_preloaded`]) */
        let mut rts = [None; MAX_COLOUR_TARGETS];
        let mut n = 0;
        for t in core::iter::once(target).chain(more) {
            while empty >> n & 1 != 0 {
                n += 1;
            }
            let rt = rts.get_mut(n).ok_or(FrameError::Invalid(jm::frame::INVALID_SLOTS))?;
            *rt = Some(jm::frame::Rt { target: *t, clear });
            n += 1;
        }
        let frame = jm::frame::begin_frame_slots(&rts[..n], None)?;
        Ok(JmOpen { frame, storage: None, draws: 0, programs: JmProgramCache::default() })
    }

    /// jm's frame of no colour target (`jm::frame::begin_frame_depth_only`:
    /// Mesa's dummy render target); its depth/stencil attachment is named
    /// at its end, as a colour frame's.
    fn begin_frame_depth_only(_desc: &mut Arena, _rec: &mut Pool<'_>, extent: &Target) -> Result<JmOpen, FrameError> {
        let frame = jm::frame::begin_frame_depth_only(*extent, None)?;
        Ok(JmOpen { frame, storage: None, draws: 0, programs: JmProgramCache::default() })
    }

    /// jm's draw; the target is the frame's own and the depth/stencil
    /// attachment is named at its end, so `t` and `has_zs` are unread.
    fn add_draw<'a>(
        open: &mut JmOpen,
        desc: &mut Arena,
        rec: &mut Pool<'_>,
        ctx: &jm::frame::Context,
        _t: &Target,
        _has_zs: bool,
        d: &DrawCall<'a, jm::program::Program<'a>>,
        bounds: Option<[u32; 2]>,
    ) -> Result<(), FrameError> {
        /* a frame of no colour target takes no colour write (the back end
         * masks every channel off, as arch 10's does) */
        if open.frame.no_colour() && d.colour_mask & 0xf != 0 {
            return Err(FrameError::Invalid(jm::frame::INVALID_DEPTH_ONLY_COLOUR));
        }
        if jm::draw::add_draw(desc, rec, ctx, &mut open.frame, d, bounds)?.is_some() {
            open.draws += 1;
        }
        Ok(())
    }

    /// The draw's one blend with a mask a target, `masks[k]` the k-th
    /// target with memory's ([`Jm::add_draw_outputs`] with more a target).
    fn add_draw_to_targets<'a>(
        open: &mut JmOpen,
        desc: &mut Arena,
        rec: &mut Pool<'_>,
        ctx: &jm::frame::Context,
        _t: &Target,
        _has_zs: bool,
        d: &DrawCall<'a, jm::program::Program<'a>>,
        masks: &[u8; MAX_COLOUR_TARGETS],
    ) -> Result<(), FrameError> {
        let mut outputs = jm::draw::Outputs::default();
        let backed = (0..MAX_COLOUR_TARGETS).filter(|i| open.frame.backed() >> i & 1 != 0);
        for (i, &mask) in backed.zip(masks) {
            let shader = if i == 0 { d.blend_shader } else { None };
            outputs[i] = jm::draw::Output { mask, blend: d.blend, shader };
        }
        Jm::add_draw_outputs(open, desc, rec, ctx, d, &outputs, None)
    }

    /// The binary into `code` at a 128-byte boundary, as the compile gave
    /// it: the compile pads it with the zeros the prefetcher reads past the
    /// last clause (`BIFROST_SHADER_PREFETCH`, Mesa 26.2.1
    /// src/panfrost/compiler/bifrost/bifrost_compile.c:29-31, 4258-4266);
    /// the block's rest up to the next 128 bytes is zeroed too. A binary
    /// the frame already uploaded is not uploaded again
    /// ([`JmProgramCache`]). Arch 7 has no shader program descriptor:
    /// `spds` is unread.
    fn upload_program_cached<'a>(
        open: &mut JmOpen,
        code: &mut Arena,
        _spds: &mut Arena,
        binary: &[u8],
        meta: Self::Meta<'a>,
    ) -> Result<Self::Program<'a>, FrameError> {
        Ok(Self::upload_binary(open, code, binary, meta)?.1)
    }

    /// The clear colour of every target the frame clears and the
    /// depth/stencil attachment as the frame ends with them, then jm's end with the storage
    /// [`Arch::alloc_thread_storage`] gave.
    fn end_frame(
        open: &mut JmOpen,
        desc: &mut Arena,
        _rec: &mut Pool<'_>,
        ctx: &jm::frame::Context,
        _t: &Target,
        clear: [f32; 4],
        zs: Option<ZsAttachment>,
    ) -> Result<jm::frame::FrameEnd, FrameError> {
        for rt in open.frame.rts.iter_mut().flatten() {
            rt.clear = rt.clear.map(|_| clear);
        }
        Jm::end_frame_preloaded(open, desc, ctx, zs, &jm::preload::Preload::default())
    }

    fn resolve_frame(
        _desc: &mut Arena,
        _rec: &mut Pool<'_>,
        _ctx: &jm::frame::Context,
        _t: &Target,
        _store: SampleStore,
        _preload: FrameShader,
    ) -> Result<jm::frame::FrameEnd, FrameError> {
        Err(FrameError::NotBuilt(NOT_BUILT_JM_RESOLVE))
    }

    /// `panfrost_batch_get_scratchpad` (G/pan_job.c:421-441) as for arch
    /// 10: [`frame::tls_total_bytes`] for the GPU's threads, 4096-aligned
    /// (jm's end needs 16).
    fn alloc_thread_storage(open: &mut JmOpen, arena: &mut Arena, threads: GpuThreads) -> Result<(), FrameError> {
        let need = open.frame.tls_size;
        if need == 0 || open.storage.is_some_and(|s| s.tls_size >= need) {
            return Ok(());
        }
        let bytes = frame::tls_total_bytes(need, threads)
            .filter(|&b| b > 0)
            .ok_or(FrameError::NotBuilt(frame::NOT_BUILT_TLS_SIZE))?;
        let b = arena.alloc(bytes, 4096)?;
        open.storage = Some(ThreadStorage { gpu: b.gpu, tls_size: need });
        Ok(())
    }

    fn tls_total_bytes(tls_size: u32, threads: GpuThreads) -> Option<usize> {
        frame::tls_total_bytes(tls_size, threads)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The arch is `GPU_ID` bits 31:28: the T6's G610, the i.MX 95's G310,
    /// the Orange Pi Zero 2W's G31; a G57 (arch 9) is neither.
    #[test]
    fn the_arch_is_gpu_id_31_28() {
        assert_eq!(ArchKind::of(0xa867_0005), Some(ArchKind::V10));
        assert_eq!(ArchKind::of(0xac74_0001), Some(ArchKind::V10));
        assert_eq!(ArchKind::of(0x7093_0000), Some(ArchKind::Jm));
        assert_eq!(ArchKind::of(0x9001_0000), None);
    }

    /// What jm does not build is refused by name, before anything is
    /// written.
    #[test]
    fn jm_refuses_what_it_does_not_build_by_name() {
        let mut mem = [0u8; 4096];
        let mut a = Arena::new("desc", 0x1_0000, &mut mem).unwrap();
        let mut vmem = [0u8; 256];
        let mut v = Pool::new("varyings", 0x2_0000, &mut vmem).unwrap();
        let t = Target {
            gpu: 0x3_0000,
            width: 16,
            height: 16,
            row_stride: 64,
            format: super::super::draw::TargetFormat::Rgba8888,
            samples: 1,
        };
        let refused = |r: Result<JmOpen, FrameError>| match r {
            Err(FrameError::NotBuilt(w)) => w,
            other => panic!("not refused: {other:?}"),
        };
        let four = Target { samples: 4, ..t };
        assert_eq!(refused(Jm::begin_frame_slots(&mut a, &mut v, &t, None, &[four], 0)), jm::frame::NOT_BUILT_TARGET);
        assert!(matches!(Jm::queue_init(&mut v, 0), Err(FrameError::NotBuilt(NOT_BUILT_JM_QUEUE))));
        assert_eq!(Jm::user_regs(96, 4), None);
        assert_eq!(a.top(), 0);
        let open = Jm::begin_frame_slots(&mut a, &mut v, &t, Some([0.0; 4]), &[], 0).unwrap();
        assert_eq!(open.draws, 0);
        let open = Jm::begin_frame_slots(&mut a, &mut v, &t, None, &[], 0).unwrap();
        assert_eq!((open.frame.backed(), open.frame.kept()), (1, 1));
        assert!(!open.frame.no_colour());
        /* the slots: a GL_NONE draw buffer before a target, and between two */
        let open = Jm::begin_frame_slots(&mut a, &mut v, &t, None, &[], 0b1).unwrap();
        assert_eq!((open.frame.rt_count, open.frame.backed()), (2, 0b10));
        let open = Jm::begin_frame_slots(&mut a, &mut v, &t, Some([0.0; 4]), &[t], 0b10).unwrap();
        assert_eq!((open.frame.rt_count, open.frame.backed(), open.frame.kept()), (3, 0b101, 0));
        let small = Target { width: 8, ..t };
        assert!(matches!(
            Jm::begin_frame_slots(&mut a, &mut v, &t, None, &[small], 0),
            Err(FrameError::Invalid(jm::frame::INVALID_SLOTS))
        ));
        /* a frame of no colour target: the extent's size, the dummy
         * target's layout, nothing kept */
        let extent = Target { gpu: 0x5_0000, row_stride: 128, ..t };
        let open = Jm::begin_frame_depth_only(&mut a, &mut v, &extent).unwrap();
        assert!(open.frame.no_colour());
        assert_eq!((open.frame.target.width, open.frame.target.height), (16, 16));
        assert_eq!((open.frame.target.gpu, open.frame.target.row_stride), (0, 0));
        assert_eq!((open.frame.rt_count, open.frame.kept()), (0, 0));
        let empty = Target { width: 0, ..t };
        assert_eq!(refused(Jm::begin_frame_depth_only(&mut a, &mut v, &empty)), jm::frame::NOT_BUILT_TARGET);
        let msaa = Target { samples: 4, ..t };
        assert_eq!(refused(Jm::begin_frame_depth_only(&mut a, &mut v, &msaa)), jm::frame::NOT_BUILT_TARGET);
    }
}
