// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Raspberry Pi 5's V3D 7.1 table, `yakogl_backend_v3d71`: the build's
//! `g_backend` when `gpu-v3d71` is on (`v3d_table`, src/v3d/mod.rs), in
//! place of the 4.2 table `yakogl_backend_v3d` (roadmap stage 5, P9;
//! docs/notes/v3d71-table71.md, docs/notes/v3d71-gl-table.md section 4).
//!
//! # What it records (plan items `table71-draw`, `table71-cases`)
//!
//! The table keeps the **open frame**: one framebuffer (`glue71::Frame71`
//! and its depth/stencil objects, `rec::DsKeys`) and the GL core's draws and
//! clears on it since the last flush, each as an owned copy (the GlesDraw's
//! value fields, the program's description, the arrays staged into the data
//! arena; the program's uniform lists and the GL uniform blocks copied into
//! the list and word pools). A GlesDraw on another framebuffer ends the open
//! frame first, as the 4.2 table does.
//!
//! * **draw**: the 4.2 table's shared refusals first (`state::refusal`,
//!   `state::unsupported`, called, not copied), then `glue71` maps the
//!   GlesDraw and the fill runs dry with the new operations: the open frame
//!   keeps where the fill of its queue stands (`rec::Kept`: fill71's
//!   `Running`, the jobs' tally and the open job's texture plan), so only
//!   the new draw is filled and planned, and the result is the one
//!   `fill71::fill_each` over the whole queue gives (`rec::admit`;
//!   tests/v3d71_open_job_tally.rs compares the two after every draw). A
//!   refusal is this call's return value, logged by name once
//!   per cause, and leaves the queue as it was. When the dry run gives a job
//!   more than the queue alone (a whole clear after queued draws), the queue
//!   is flushed first, so `kick_id` after the call names the kick holding
//!   the draw (src/core/backend.rs, `YakoglBackend::kick_id`).
//! * **flush**: the fill for real, one walk over the queue (`fill71::Walk`),
//!   each job assembled as it closes by
//!   `backend71::assemble_view` with the C builder
//!   `driver/src/v3d/v3d_job71.c` (`backend71::CBuilder71` through `ffi71`),
//!   which checks what the builder wrote against the pure modules, then the
//!   submit of a `V3dKick` through the OSAL. A job that does not assemble is
//!   not submitted.
//! * **fixed capacity** (docs/notes/v3d71-nostd.md item N7): no allocator.
//!   The queue has [`QUEUE_CAP`] slots (a platform budget above it is
//!   clamped to it at init, and logged); the uniform lists, the GL uniform
//!   blocks and one job's predicted streams have their pools
//!   ([`LIST_POOL`], [`WORD_POOL`], [`STREAM_POOL`]); one fill's operations
//!   and draws and one job's plans and layouts have their scratch. All of
//!   it is a static of the recording path, never the stack. A draw that
//!   does not fit beside the queue submits the queue first; one that does
//!   not fit an empty queue is refused by name ([`REF_POOLS`], or the
//!   lists' own). Arrays the data arena cannot take are not such a case:
//!   the first draw of a queue stages them in GPU memory of their own
//!   ([`DRAW_SPILLS`] pieces at most, one per array and the indices), freed
//!   once the job that reads them has run (tests/v3d71_data_spill.rs).
//! * **memory**: one arena set (binning list, render list, indirect buffer,
//!   staged data) from the OSAL's data heap at init, as the 4.2 table
//!   allocates its own, and the binner's tile allocation and tile state,
//!   allocated for the framebuffer that opens a frame (they grow, never
//!   shrink). With one set, a job waits for the one before it: before the
//!   lists are written again and before a new queue stages its first array.
//! * **readback**: the colour target is stored raster at the GL core's own
//!   address and pitch (glue71's frame: `V3D_MEMORY_FORMAT_RASTER`, stride
//!   `draw_pitch * 4`), RGBA8 as R, G, B, A (`rt_rgba8888_is_bgra` false):
//!   what `glReadPixels` reads once the kick completed (`kick_pending`,
//!   `wait_kick`, `finish`). A texture that is rendered into and sampled is
//!   stored into its tiled copy instead (`rec::tex::home_targets`,
//!   table71tex's "A rendered colour target's home image"), and the GL
//!   core's CPU readers get level 0 written back ([`storage_current`]).
//!
//! * **clear quad**: a `glClear` the tile buffer cannot do (scissored, or
//!   under a partial colour or stencil mask: clearplan71's `Draw`) is
//!   fill71's clear quad, Mesa's blitter clear: a TRIANGLE_FAN of four
//!   vertices with the clear program, the 4.2 table's own source
//!   (`backend::CLEAR_VS`, `CLEAR_FS`: the position passes through, the
//!   colour is the uniform `u_color`). The program is built through the
//!   shader back end on the first quad (as an application's program is:
//!   compile, link, the code uploaded), checked as the 4.2 table checks its
//!   own (`u_color` at fragment dwords 0 to 3, render target 0 only, one
//!   attribute) and kept until shutdown. Each quad's four vertices
//!   (`FilledDraw::quad`) are written into the data arena at the flush, a
//!   64-byte slot a quad, and the quad's attribute record names its slot.
//!
//! # What this cut refuses by name
//!
//! * a clear quad when the clear program did not build
//!   ([`REF_CLEAR_PROGRAM`], the 4.2 table's string);
//! * what `backend71` does not assemble (an index type the packet does not
//!   have) and everything `glue71`, `fill71` and their modules refuse;
//! * what the texture path does not sample (texglue71's 3D and 2D array
//!   textures, table71tex's own; docs/notes/v3d71-refusals.md section 10);
//! * a read of depth/stencil an earlier job wrote on a target the table
//!   keeps no buffer for (every [`ZS_BUFS`] slot taken, or no memory: the
//!   planes then live in the tile buffer only, `glue71::DsPlace` at address
//!   0): zskeep71's refusal, the 4.2 table's string (`src/v3d/backend.rs`,
//!   `fn record`).
//!
//! # Depth and stencil kept between jobs
//!
//! Each depth/stencil object (`GlesDraw::depth_id`, `stencil_id`: a
//! renderbuffer, a texture, a window's own) gets a D24S8 buffer of its own
//! on its first draw with depth/stencil (`rec::ds_place`, the 4.2 table's
//! `zs_buf` without its lending and reclaiming): UIF without XOR, one level,
//! at a 4 KiB boundary, the size of the depth/stencil attachment (`ds_w` x
//! `ds_h`, else the target's), again at a new size when the object comes
//! back resized (the queue submitted and the job in flight waited for
//! first; the new one holds nothing). One object on both points is one
//! image: glue71 moves D24, S8 and D24S8 through it and zskeep71 decides per
//! job what is loaded and stored (`Combined`). A depth object and a stencil
//! object are two images, the depth's as depth only and the stencil's as
//! the separate stencil surface (`Split`), so framebuffers sharing one of
//! them share its contents (`rec::ds_keys`). A job that writes stencil
//! stores it and the next job that tests it loads it. A buffer lives until
//! its object's contents are gone (`attachment_gone`) or shutdown.
//!
//! # gl_test's six cases (P9; tests/v3d71_table_cases.rs runs them)
//!
//! * 5 (scissor), 58 (clear with scissor), 66 (clear not bounded by the
//!   viewport), 102 (clear under a partial colour mask): recorded whole. The
//!   scissored and the masked clears are clear quads.
//! * 59 (clear with write masks): recorded, four jobs. Its colour and depth
//!   parts and the stencil clear through the 0x0f mask (a quad with REPLACE
//!   through the mask) are three; the last draw tests the stencil the third
//!   stored into the window's kept buffer, and loads it.
//! * 67 (FBO limits): recorded, nine jobs. Frame 8's stencil box is stored
//!   into the `GL_STENCIL_INDEX8` framebuffer's kept buffer before the
//!   `glFinish` and loaded after it. The GL_RGB frame is drawn: the refusal
//!   "a colour format with fewer than 8 alpha bits" the Pi 4's first run met
//!   is no longer in the shared `state.rs` (tests/v3d71_refuse67.rs), so
//!   nothing produces it on either table.
//!
//! Both were refused by zskeep71's read-lost stencil name ("the draw reads
//! stencil an earlier job wrote, and the target has no depth/stencil buffer
//! to keep it in") while the table kept depth/stencil in the tile buffer
//! only (tests/v3d71_case59_67_refusal.rs pins that they are not any more,
//! tests/v3d71_case59_draws.rs their PASS and job counts).
//!
//! # The product build
//!
//! The recording path is core-only (no `Vec`, `String`, `Box`) and is in
//! every `gpu-v3d71` build: src/v3d/mod.rs opens the 7.1 modules, the
//! texture modules among them, and `backend71` to `gpu-v3d71`
//! (docs/notes/v3d71-nostd.md item N8). `backend71tex` is included here
//! with `#[path]`. The 7.1 image builds the C the texture path calls
//! (driver/src/v3d/v3d_tex71.c, v3d_tfu71.c and v3d_tiling_mesa.c), as the
//! host rig does (tests/v3d71_table_rig/mod.rs).
//!
//! # Textures and mip chains (P10; src/v3d/table71tex.rs)
//!
//! A draw whose program reads texture words samples each unit through a
//! tiled copy of the GL core's storage (`table71tex::Textures`, at most
//! `MAX_COPIES` live): texglue71 and texfill71 give the two records'
//! values, fill71 gets the program's lists with the texture words masked
//! (`backend71tex::masked`), and the flush assembles a textured job with
//! `backend71tex::assemble_filled`, which places the records in the job's
//! record arena ([`RECS_BYTES`]) and hands the bindings to v3d_job71. A
//! unit read with no binding samples the black stand-in. An evicted copy is
//! marked dead and freed only once the queue is empty and no job is in
//! flight. `glGenerateMipmap` of a 2D RGBA8 texture is the TFU's
//! (`v3d_tfu71_pack`, `osal_v3d71_tfu`), the chain kept in the copy until
//! `return_mipmap_chain`. `samples_texel_copies` is true: a draw reads the
//! copy made when it was recorded.
//!
//! A depth texture whose depth a job stored is sampled from its kept image,
//! with no copy and no CPU resolve (`rec::depth_sampled`, table71tex's
//! "Rendered depth, sampled in place"). Its texels' storage is still
//! allocated (`gl::hooks::defers_depth_storage` stays no at 7.1).
//!
//! The path is core-only, as the rest of the recording path (`rec::tex`):
//! a textured draw's bindings are kept in [`TEX_BINDS`] fixed slots, its
//! program's own lists beside the masked ones in the list pool, and a job
//! with a textured draw is assembled by `backend71tex::assemble_view_tex`
//! in the store's lent storage, in the flush's same walk over the queue as
//! an untextured one. A queue whose draws bind more than [`TEX_BINDS`]
//! units is submitted before the draw that does not fit, as for the
//! uniform pools.
//!
//! The hooks the design note leaves `None` in the first cut (depth/stencil
//! resolve and write, queries) are `None` here: the GL core then refuses by
//! name what needs them, or does it on the CPU.

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::backend::*;

#[allow(unused_imports)]
use super::{admit71, attr71, backend71, clearplan71, ffi71, fill71, ident71, record71, rt71, uniform71, zskeep71};
/// backend71tex's siblings (it is included below with `#[path]`).
#[allow(unused_imports)]
use super::{texfill71, texuni71};

/// The textured job assembly (P10): backend71's, with the sampler bindings.
#[allow(dead_code)]
#[path = "backend71tex.rs"]
mod backend71tex;

/// The table's name (`GL_RENDERER`'s backend half), as section 1 of
/// docs/notes/v3d71-table71.md names it.
pub const NAME: &core::ffi::CStr = c"Broadcom V3D 7.1 (Raspberry Pi 5)";

/// A `glClear` that needs a clear quad (masked or scissored) when the clear
/// program did not build: the 4.2 table's string (src/v3d/backend.rs
/// `clear_program`). Why it did not build is logged once, when it is built.
pub const REF_CLEAR_PROGRAM: &str = "the clear program did not build, so a clear the TLB cannot do is not drawn";
/// A clear quad's vertices in the data arena: four of x, y, z, w.
pub const QUAD_BYTES: usize = 64;

/// The log prefix of a refusal, as the 4.2 table's `yakogl/v3d: draw
/// refused: ` (src/v3d/backend.rs `count_refusal`).
pub const REFUSAL_PREFIX: &str = "yakogl/v3d71: draw refused: ";

/// The draws one job is sized for when the OSAL names no budget
/// (`OSAL_QUERY_V3D_DRAWS_PER_JOB`). Smaller than the 4.2 table's 1024: when
/// it was chosen every draw ran `fill71::fill` over the queue (it fills the
/// new draw alone now, `rec::admit`; the value is as it was).
pub const DEFAULT_DRAWS_PER_JOB: u32 = 256;
/// A draw's bytes in the binning list, an upper bound: v3d_job71 writes
/// every state packet for every draw (tests/v3d71_table_draw.rs measures a
/// draw against it).
pub const BCL_BYTES_PER_DRAW: u32 = 256;
/// The binning list's prologue and `v3d_job71_end`'s FLUSH.
pub const BCL_FIXED: u32 = 4096;
/// A draw's share of the indirect buffer the arena is sized by; a draw is
/// counted with what its streams and records take ([`BCL_BYTES_PER_DRAW`]'s
/// twin is computed per draw).
pub const IND_BYTES_PER_DRAW: u32 = 1024;
/// The indirect buffer's generic tile list (`IND_END_RESERVE` of
/// v3d_job71.c is 288 bytes) and slack.
pub const IND_FIXED: u32 = 8192;
/// The render list: about 100 bytes plus 3 per supertile (at most 256).
pub const RCL_BYTES: usize = 4 * 1024;
/// Arrays the GL core staged for one draw only, copied for the job's life
/// (the 4.2 table's `DATA_BYTES`).
pub const DATA_BYTES: usize = 1024 * 1024;
/// The pieces of one draw's arrays that can be staged in GPU memory of their
/// own (`rec::stage`): every attribute array and the indices, so a draw that
/// outgrows the data arena never meets a limit of pieces.
pub const DRAW_SPILLS: usize = 16 + 1;
/// A job's texture and sampler records (backend71tex's arena): 24 bytes
/// each, the texture record 32-byte aligned and the sampler 8-byte aligned.
pub const RECS_BYTES: usize = 64 * 1024;
/// The record bytes one sampled unit can take at most: a texture record
/// (32 with its alignment) and a sampler record (24, 8-aligned, up to 32).
pub const RECS_BYTES_PER_BINDING: usize = 64;

/// The queue's slots: the most draws one job holds (docs/notes/v3d71-nostd.md
/// item N7). A platform budget above it is clamped to it at init, and the
/// log says so.
pub const QUEUE_CAP: usize = 256;
/// The word pool: the queued draws' GL uniform blocks, copied (words).
pub const WORD_POOL: usize = 64 * 1024;
/// The list pool: the queued draws' programs' uniform lists, copied
/// (entries of 8 bytes).
pub const LIST_POOL: usize = 64 * 1024;
/// One job's predicted uniform streams, the pool backend71 is lent (words).
pub const STREAM_POOL: usize = 64 * 1024;
/// A draw whose uniforms do not fit the word, list or stream pool once the
/// queue before it was submitted (when they do not fit beside the queue, the
/// queue is submitted first).
pub const REF_POOLS: &str = "the draw's uniforms do not fit the 7.1 table's pools";
/// The sampler bindings the queued draws hold (P10): the texture units
/// each textured draw's program reads, both stages. A draw that does not
/// fit beside the queue has the queue submitted first, as for [`REF_POOLS`].
pub const TEX_BINDS: usize = 256;

/// The depth/stencil buffers kept between jobs: one per depth/stencil
/// object (`GlesDraw::depth_id`, `stencil_id`), as the 4.2 table's split
/// keys keep them (`ZsBuf`, `zs_keys`, src/v3d/backend.rs), each a D24S8
/// image allocated on the object's first draw. A draw whose object finds no
/// free slot, or no memory, keeps its planes in the tile buffer as before
/// (zskeep71's `TileOnly`, whose read across a kick is the named read-lost
/// refusal).
pub const ZS_BUFS: usize = 16;

static INITED: AtomicBool = AtomicBool::new(false);
/// The draws refused since init (the 4.2 table's `refused`).
static REFUSED: AtomicU32 = AtomicU32::new(0);

/// The admission check against the dry run of the whole queue, for
/// tests/v3d71_open_job_tally.rs (`rec::check`).
#[cfg(feature = "host-test")]
pub use rec::check as admission_check;

/// The flush's walk over the queue against the route it replaced, for
/// tests/v3d71_flush_once.rs (`rec::flush_check`).
#[cfg(feature = "host-test")]
pub use rec::flush_check;

/// The draws and clears refused since init.
pub fn refused_draws() -> u32 {
    REFUSED.load(Ordering::Relaxed)
}

/// The draws queued since init whose vertex program writes gl_PointSize, so
/// their shader-state record carries `Point size in shaded vertex data`
/// (`record71::DrawDesc::point_size`, v3d_job71.c's `vs_writes_psiz`).
static PSIZ_DRAWS: AtomicU32 = AtomicU32::new(0);

/// The 4.2 table's `v3d_psiz_draws` (src/v3d/backend.rs) for a `gpu-v3d71`
/// build: the draws recorded since init whose record says the VS writes the
/// point size. gl_test cases 110 (psizvpm) and 111 (points) read it to show
/// the path ran; 0 means no such draw reached a job, not that one drew
/// right. Wraps at 2^32; read it as a difference.
#[no_mangle]
pub extern "C" fn v3d_psiz_draws() -> u32 {
    PSIZ_DRAWS.load(Ordering::Relaxed)
}

/// Whether [`v3d71_init`] ran and no [`v3d71_shutdown`] since.
pub fn inited() -> bool {
    INITED.load(Ordering::Relaxed)
}

/// The recording path (module docs). The clear program is held inline:
/// there is no allocator to box it (docs/notes/v3d71-nostd.md), so
/// `ClearProgram` is large by design. A refusal is a 16-byte stored
/// `Reason71` in the product build (admit71), so `Fail` and the results
/// that carry it are small.
#[allow(clippy::large_enum_variant)]
mod rec {
    use crate::draw_steps::{Step, Timer};
    use core::ffi::c_void;
    use core::mem::MaybeUninit;
    use core::sync::atomic::Ordering;

    use super::backend71::{self, CBuilder71, LentBuilder71, List71, Table71};
    use super::backend71tex::{self, CTexBuilder71, TexLent71, TmuSpan71};
    use super::{
        BCL_BYTES_PER_DRAW, BCL_FIXED, DATA_BYTES, DEFAULT_DRAWS_PER_JOB, DRAW_SPILLS, IND_BYTES_PER_DRAW, IND_FIXED,
        INITED, LIST_POOL, PSIZ_DRAWS, QUAD_BYTES, QUEUE_CAP, RCL_BYTES, RECS_BYTES, RECS_BYTES_PER_BINDING,
        REFUSAL_PREFIX, REFUSED, REF_CLEAR_PROGRAM, REF_POOLS, STREAM_POOL, TEX_BINDS, WORD_POOL, ZS_BUFS,
    };
    use crate::backend::{GlesDraw, GlesTextureBind};
    use crate::kick_order;
    use crate::osal::{
        self, OsalGpuMem, OSAL_MEM_DATA, OSAL_QUERY_V3D_DRAWS_PER_JOB, OSAL_QUERY_V3D_HUB_IDENT,
        OSAL_QUERY_V3D_JOB_OPEN, OSAL_QUERY_V3D_VPM_BYTES,
    };
    use crate::shaderc::{ShcShader, ShcV3dUniform, ShcV3dVs, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX, SHC_V3D_NO_RECORD};
    use crate::util::{Global, EINVAL, EIO, ENODEV, ENOMEM, ENOTSUP};
    use crate::v3d::admit71::{self, FixedReason71, Reason71};
    use crate::v3d::backend::{CLEAR_FS, CLEAR_VS};
    use crate::v3d::kick::{V3dKick, V3D_KICK_MAGIC};
    use crate::v3d::table71tex::DepthImage71;
    use crate::v3d::zskeep71::Known71;
    use crate::v3d::{attr71, ffi71, fill71, glue71, record71, state, uniform71};

    pub use tex::{generate_mipmap, return_mipmap_chain, storage_current, texture_released, tiled_targets};
    #[cfg(feature = "host-test")]
    pub use tex::{sampled_by, texture_copies, tfu_counts};

    /// The data heap's base. The 7.1 OSAL places every allocation in its one
    /// carve-out and ignores it (`heap_base` answers 0 for the same reason).
    const HEAP: u64 = 0;
    /// The GFXH-930 dummy: the data arena's first bytes, kept zero.
    const DUMMY_BYTES: usize = 64;
    /// How long a job may run (the 4.2 table's `JOB_TIMEOUT_US`).
    const JOB_TIMEOUT_US: i64 = 1_000_000;
    /// Depth/stencil identities whose history is kept.
    const HISTORY: usize = 64;
    /// The refusal causes logged once per log epoch (the 4.2 table's 32).
    const LOGGED: usize = 32;
    /// fill71's operations of one fill: a clear and a draw per queued
    /// GlesDraw at most (glue71's `Ops71`).
    const OPS_CAP: usize = 2 * QUEUE_CAP;
    /// One job's draws: one per operation at most (a GL draw, or a clear's
    /// quad), so a queue that fits [`OPS_CAP`] fits these too.
    const JOB_DRAWS: usize = OPS_CAP;
    /// The clear program's uniform list kept, per stage (its own lists are a
    /// handful of words: `u_color` and the viewport).
    const CLEAR_LIST: usize = 32;
    /// v3d_frame.c `v3d_frame_alloc_sizes`: the binner's initial block a
    /// tile, the fixed part and the cap of the pool.
    const TILE_ALLOC_INITIAL_BLOCK: u64 = 128;
    const TILE_ALLOC_POOL_CAP: u64 = 512 * 1024;

    /// A run of a pool: `len` entries from `at`.
    #[derive(Clone, Copy, Debug, Default)]
    struct Span {
        at: usize,
        len: usize,
    }

    impl Span {
        const EMPTY: Span = Span { at: 0, len: 0 };

        fn of<T>(self, pool: &[T]) -> &[T] {
            &pool[self.at..self.at + self.len]
        }
    }

    /// A linked program's description (all but its uniform lists).
    #[derive(Clone, Copy)]
    struct ProgInfo {
        desc: record71::DrawDesc,
        cs_reads: [u8; attr71::MAX_ATTRS],
        vs_reads: [u8; attr71::MAX_ATTRS],
        cs_vcm_cache_size: u32,
        vs_vcm_cache_size: u32,
        separate_segments: bool,
        varyings: fill71::VaryingFlags,
        discards: bool,
    }

    impl ProgInfo {
        /// fill71's view with the FS, VS and CS lists.
        fn view<'a>(&self, [fs, vs, cs]: [&'a [uniform71::Word]; 3]) -> fill71::Program<'a> {
            fill71::Program {
                desc: self.desc,
                cs_reads: self.cs_reads,
                vs_reads: self.vs_reads,
                cs_vcm_cache_size: self.cs_vcm_cache_size,
                vs_vcm_cache_size: self.vs_vcm_cache_size,
                separate_segments: self.separate_segments,
                varyings: self.varyings,
                discards: self.discards,
                fs_uniforms: fs,
                vs_uniforms: vs,
                cs_uniforms: cs,
            }
        }
    }

    /// A queued draw's program: its lists copied into the list pool (the
    /// GlesDraw's `fs` lives for the call only).
    #[derive(Clone, Copy)]
    struct Prog {
        info: ProgInfo,
        /// The FS, VS and CS uniform lists in [`Store::lists`].
        lists: [Span; 3],
    }

    /// The clear quad's program (module docs), held inline: there is no
    /// allocator to box it, and the one value lives in the static [`State`].
    enum ClearProgram {
        NotBuilt,
        /// It did not build; why was logged, and every quad is refused.
        Failed,
        Built(BuiltClear),
    }

    struct BuiltClear {
        info: ProgInfo,
        /// The FS, VS and CS uniform lists, the first `lens` words of each.
        lists: [[uniform71::Word; CLEAR_LIST]; 3],
        lens: [usize; 3],
        /// The linked program's record (one reference, given back at
        /// shutdown) and its code where the V3D fetches it.
        fs: ShcShader,
        code: OsalGpuMem,
    }

    /// How many programs built again without the outputs of render targets
    /// that have no buffer ([`DropProgram`]) the table keeps; when they are
    /// all in use the oldest is given up, as the 4.2 table's
    /// `F32_RT_PROGRAMS`.
    const DROP_PROGRAMS: usize = 8;

    /// A program built again for a frame with GL_NONE draw buffers among its
    /// render targets (`shaderc::online::backend::v3d_rt_variant` with the
    /// `rt_drop` key, [`glue71::rt_drop`]): the GL core's program it was
    /// built from (`base`, one reference), the RTs whose outputs it leaves
    /// out (`drop`), the variant's record (one reference) and its code where
    /// the V3D fetches it. The 4.2 table's `F32RtProgram`, without the f32
    /// and a2c keys (refused at 7.1 before a variant is asked for). While
    /// the slot holds `base`, the plain program's code address names it and
    /// no other, so a draw finds its variant by that address.
    #[derive(Clone, Copy)]
    struct DropProgram {
        built: bool,
        base: ShcShader,
        drop: u8,
        fs: ShcShader,
        code: OsalGpuMem,
    }

    impl DropProgram {
        const NOT_BUILT: DropProgram =
            DropProgram { built: false, base: ShcShader::ZERO, drop: 0, fs: ShcShader::ZERO, code: OsalGpuMem::ZERO };
    }

    /// One GlesDraw of the open frame, owned: plain data, its lists and
    /// uniform blocks in the pools.
    #[derive(Clone, Copy)]
    struct Queued {
        /// The GlesDraw. Its pointers are dead after the call: glue71 reads
        /// the value fields, and of a pointer only whether it is null.
        d: GlesDraw,
        prog: Option<Prog>,
        /// The arrays in attribute record order (`record_of_location`), the
        /// first `nattrs`.
        attrs: [attr71::Attr; attr71::MAX_ATTRS],
        nattrs: usize,
        /// The VS and FS GL uniform blocks in [`Store::words`].
        vs_words: Span,
        fs_words: Span,
        indices: Option<glue71::IndexPlace>,
        /// A draw that samples textures: its bindings ([`Store::qtex`], P10).
        tex: Option<u32>,
    }

    impl Queued {
        fn of(d: &GlesDraw) -> Queued {
            Queued {
                /* depth texels are the call's (`draw_call` seeded them or
                 * refused the draw); the queue keeps no pointer to them */
                d: GlesDraw { depth_texels: core::ptr::null(), depth_texels_pitch: 0, ..*d },
                prog: None,
                attrs: [attr71::Attr::disabled(); attr71::MAX_ATTRS],
                nattrs: 0,
                vs_words: Span::EMPTY,
                fs_words: Span::EMPTY,
                indices: None,
                tex: None,
            }
        }
    }

    /// The kept buffers a frame's depth and stencil planes live in
    /// ([`ds_keys`]): each the GL object's id (`GlesDraw::depth_id`,
    /// `stencil_id`), 0 for a plane the frame does not have. One object
    /// holding both planes (a D24S8 renderbuffer on both points, a window's
    /// own) is both keys.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct DsKeys {
        z: u32,
        s: u32,
    }

    impl DsKeys {
        const NONE: DsKeys = DsKeys { z: 0, s: 0 };
    }

    /// The open frame.
    struct Open {
        frame: glue71::Frame71,
        /// The depth/stencil keys of a frame with depth/stencil, else
        /// [`DsKeys::NONE`]: two framebuffers sharing a colour texture
        /// differ in them.
        keys: DsKeys,
        /// The queued draws: the first `queued` slots of [`Store::queue`].
        queued: usize,
        /// The jobs the queue fills into (the last dry run's count).
        jobs: usize,
        /// The window surface the frame draws into was swapped while the
        /// queue held draws ([`surface_swapped`]): once the queue is
        /// flushed, its depth and stencil are undefined (EGL 1.5 3.10.1).
        swapped: bool,
        /// Where the fill of the queue stands ([`admit`]); `None` for an
        /// empty queue. Dropped with the queue: when it is flushed, and with
        /// the frame.
        kept: Option<Kept>,
    }

    /// One kept depth/stencil buffer: a D24S8 image (glue71 picks D24S8,
    /// D24 or S8 moved through it, all four bytes a pixel), UIF without
    /// XOR, as the 4.2 table lays out its own (only the TLB reads it). It
    /// belongs to one GL object, `id` (a [`DsKeys`] key): the planes that
    /// object has live in it, whatever framebuffer the object is attached
    /// to, and [`attachment_gone`] of `id` frees it.
    #[derive(Clone, Copy)]
    struct ZsBuf71 {
        id: u32,
        w: u32,
        h: u32,
        mem: OsalGpuMem,
        place: glue71::DsPlace,
        /// A draw sampled it in place ([`sampled_image`] says so once).
        sampled: bool,
    }

    impl ZsBuf71 {
        const NONE: ZsBuf71 = ZsBuf71 {
            id: 0,
            w: 0,
            h: 0,
            mem: OsalGpuMem::ZERO,
            place: glue71::DsPlace { gl_format: None, address: 0, memory_format: 0, height_in_ub: 0 },
            sampled: false,
        };

        fn live(&self) -> bool {
            self.place.address != 0
        }
    }

    #[derive(Clone, Copy)]
    struct InFlight {
        kick: u32,
        fence: i64,
        /// The stamp of a draw that ended the frame it was stamped for and
        /// is in this job (the 4.2 table's `InFlight::alias`).
        alias: u32,
    }

    struct State {
        inited: bool,
        table: Option<Table71>,
        /// `tex::tiled_storage_current`, set by [`init`]: the GL core's
        /// entry ([`tex::storage_current`]) reaches the write-back through
        /// it, so a test binary on the mock table (this package's unit
        /// tests) links that entry without the C it calls, as the 4.2
        /// table's does.
        storage_current: Option<fn(&mut State, &GlesTextureBind)>,
        draws_per_job: usize,
        bcl: OsalGpuMem,
        rcl: OsalGpuMem,
        ind: OsalGpuMem,
        data: OsalGpuMem,
        data_used: usize,
        /// Arrays of the queue's first draw that the data arena could not
        /// take, each piece in GPU memory of its own ([`stage`]): the first
        /// `nspills`, given back once no queued draw and no job in flight
        /// names them ([`retire_spills`]).
        spills: [OsalGpuMem; DRAW_SPILLS],
        nspills: usize,
        /// Pieces staged outside the arena since init.
        spills_made: u32,
        /// The pools' words used by the queue ([`Store::words`],
        /// [`Store::lists`]).
        words_used: usize,
        lists_used: usize,
        tile_alloc: OsalGpuMem,
        tile_state: OsalGpuMem,
        /// A job's texture and sampler records (backend71tex's arena).
        recs: OsalGpuMem,
        /// The texture path's state (P10).
        tex: tex::TexState,
        clear_program: ClearProgram,
        /// The programs without the outputs of RTs that have no buffer, and
        /// the slot given up next when every one is built.
        drop_programs: [DropProgram; DROP_PROGRAMS],
        drop_programs_next: usize,
        open: Option<Open>,
        open_alias: u32,
        in_flight: Option<InFlight>,
        kicks: u32,
        waits: u32,
        /// What each depth/stencil object ([`DsKeys`] key) holds, depth and
        /// stencil: the first `nds`.
        ds: [(u32, Known71, Known71); HISTORY],
        nds: usize,
        /// The depth/stencil buffers kept between jobs ([`ZsBuf71`]).
        zs: [ZsBuf71; ZS_BUFS],
        /// Depth textures and their rendered depth since init
        /// ([`super::depth_samples`]).
        depth_direct: u32,
        depth_resolves: u32,
        depth_refused: u32,
        depth_logs: u32,
        /// The refusals logged in `log_epoch`: the first `nlogged`.
        logged: [FixedReason71; LOGGED],
        nlogged: usize,
        log_epoch: u32,
    }

    impl State {
        const ZERO: State = State {
            inited: false,
            table: None,
            storage_current: None,
            draws_per_job: 0,
            bcl: OsalGpuMem::ZERO,
            rcl: OsalGpuMem::ZERO,
            ind: OsalGpuMem::ZERO,
            data: OsalGpuMem::ZERO,
            data_used: 0,
            spills: [OsalGpuMem::ZERO; DRAW_SPILLS],
            nspills: 0,
            spills_made: 0,
            words_used: 0,
            lists_used: 0,
            tile_alloc: OsalGpuMem::ZERO,
            tile_state: OsalGpuMem::ZERO,
            recs: OsalGpuMem::ZERO,
            tex: tex::TexState::NEW,
            clear_program: ClearProgram::NotBuilt,
            drop_programs: [DropProgram::NOT_BUILT; DROP_PROGRAMS],
            drop_programs_next: 0,
            open: None,
            open_alias: 0,
            in_flight: None,
            kicks: 0,
            waits: 0,
            ds: [(0, Known71::Untouched, Known71::Untouched); HISTORY],
            nds: 0,
            zs: [ZsBuf71::NONE; ZS_BUFS],
            depth_direct: 0,
            depth_resolves: 0,
            depth_refused: 0,
            depth_logs: 0,
            logged: [FixedReason71::empty(); LOGGED],
            nlogged: 0,
            log_epoch: 0,
        };
    }

    /// State's fixed storage: the queue, the pools its draws' lists and
    /// blocks are copied into, the textured draws' bindings, and one fill's
    /// and one job's scratch. About 3.3 MiB with the defaults, so it is a static of its own, all zero
    /// (`.bss`), and never a value on the stack: [`State`] is reset by
    /// value, this is not. The slots that hold values borrowing the pools
    /// (fill71's programs, operations and draw views) are typed with
    /// `'static` and lent with the borrow's lifetime ([`relife`]).
    struct Store {
        queue: [MaybeUninit<Queued>; QUEUE_CAP],
        /// The queued draws' GL uniform blocks (`vs_uniform_cpu`,
        /// `fs_uniform_cpu`).
        words: [u32; WORD_POOL],
        /// The queued draws' programs' uniform lists.
        lists: [uniform71::Word; LIST_POOL],
        /// One fill's programs (one per queued draw), operations and job
        /// draws (fill71's scratch).
        programs: [MaybeUninit<fill71::Program<'static>>; QUEUE_CAP],
        ops: [MaybeUninit<fill71::Op<'static>>; OPS_CAP],
        /// The draws the operations borrow (`fill71::lend`): one per queue
        /// entry at most.
        draws: [MaybeUninit<fill71::DrawIn<'static>>; QUEUE_CAP],
        views: [MaybeUninit<fill71::DrawView<'static>>; JOB_DRAWS],
        /// One job's predicted streams, plans and layouts (backend71's
        /// `Lent71`).
        streams: [u32; STREAM_POOL],
        plans: [MaybeUninit<backend71::LentPlan71>; JOB_DRAWS],
        layouts: [MaybeUninit<backend71::DrawLayout71>; JOB_DRAWS],
        /// The clear quad's program as the fill reads it (a copy of
        /// [`BuiltClear`]'s, so that a flush borrows the store alone).
        quad: Option<(ProgInfo, [[uniform71::Word; CLEAR_LIST]; 3], [usize; 3])>,
        /// The queued textured draws ([`Queued::tex`] indexes them) and the
        /// bindings they hold (P10).
        qtex: [tex::QTex; QUEUE_CAP],
        binds: [tex::QBind; TEX_BINDS],
        /// One job's draws' textured draw ([`tex::NO_TEX`]: none), its TMU
        /// tables and its records (backend71tex's `TexLent71`).
        jtex: [u32; JOB_DRAWS],
        tmus: [ffi71::V3dJob71Tmu; TEX_BINDS],
        tspans: [TmuSpan71; JOB_DRAWS],
        trecs: [(u32, ffi71::V3dTex71State); TEX_BINDS],
        tsamplers: [(u32, ffi71::V3dTex71Sampler); TEX_BINDS],
        /// The records of the open job's texture plan as the admission
        /// check keeps it between draws ([`tex::JobPlan`] counts them): not
        /// a fill's scratch, so a flush's records have slots of their own.
        ktex: [(u32, ffi71::V3dTex71State); TEX_BINDS],
        ksamplers: [(u32, ffi71::V3dTex71Sampler); TEX_BINDS],
    }

    static G: Global<State> = Global::new(State::ZERO);
    /// All zero is a valid [`Store`]: words, `MaybeUninit`s, an `Option`
    /// of plain data and plain structs of integers, floats and bools; `views`, `plans`, `layouts` and `quad` are written at
    /// each init before they are lent.
    static STORE: Global<Store> = Global::zeroed();

    fn g() -> &'static mut State {
        // SAFETY: single-threaded by contract; each entry point takes it once.
        unsafe { G.get() }
    }

    fn store() -> &'static mut Store {
        // SAFETY: as `g`; the store is a separate static.
        unsafe { STORE.get() }
    }

    /// Slots of a `'static`-typed scratch as slots of the same type with a
    /// shorter borrow: lifetimes do not change a type's layout.
    ///
    /// # Safety
    /// `U` is `T` with other lifetimes.
    unsafe fn relife<T, U>(slots: &mut [MaybeUninit<T>]) -> &mut [MaybeUninit<U>] {
        debug_assert!(core::mem::size_of::<T>() == core::mem::size_of::<U>());
        // SAFETY: the caller's contract; the same length and layout.
        unsafe { core::slice::from_raw_parts_mut(slots.as_mut_ptr().cast::<MaybeUninit<U>>(), slots.len()) }
    }

    /// The first `n` slots, written.
    ///
    /// # Safety
    /// They are initialized.
    unsafe fn written<T>(slots: &[MaybeUninit<T>], n: usize) -> &[T] {
        // SAFETY: the caller's contract.
        unsafe { core::slice::from_raw_parts(slots.as_ptr().cast::<T>(), n) }
    }

    /// As [`written`], mutable.
    ///
    /// # Safety
    /// As [`written`].
    unsafe fn written_mut<T>(slots: &mut [MaybeUninit<T>], n: usize) -> &mut [T] {
        // SAFETY: the caller's contract.
        unsafe { core::slice::from_raw_parts_mut(slots.as_mut_ptr().cast::<T>(), n) }
    }

    /// Why a draw is not queued.
    enum Fail {
        /// A named refusal: logged, counted, this errno.
        Refused(Reason71, i32),
        /// The data arena cannot take the draw's arrays.
        Full,
        /// The word or list pool cannot take the draw's uniforms.
        Pools,
        /// A submit or a wait failed (already logged).
        Lost(i32),
    }

    /// A refusal of this table, by its text.
    fn refused(why: &str, errno: i32) -> Fail {
        Fail::Refused(admit71::reason(format_args!("{}", why)), errno)
    }

    impl From<fill71::Refusal> for Fail {
        /// A 7.1 module's refusal: legal GL state this table cannot render
        /// yet (-ENOTSUP, `GL_INVALID_OPERATION` with the reason in the log,
        /// as `<module>: <reason>`). zskeep71's reasons are the 4.2 table's
        /// own strings (tests/v3d71_zskeep.rs pins them to backend.rs), so
        /// they are logged as the 4.2 table logs them, with no module in
        /// front: gl_test cases 59 and 67 name the same refusal on both
        /// boards.
        fn from(r: fill71::Refusal) -> Fail {
            let why = if r.module == "zskeep71" { r.reason } else { admit71::reason(format_args!("{}", r)) };
            Fail::Refused(why, -ENOTSUP)
        }
    }

    /// Count a refused draw and log its cause once per log epoch. The
    /// causes are kept as text (a 7.1 reason is formatted, it has no static
    /// address to key on as the 4.2 table's do); once [`LOGGED`] are kept, a
    /// new one is logged each time, as on 4.2.
    fn count_refusal(g: &mut State, why: &str) {
        REFUSED.fetch_add(1, Ordering::Relaxed);
        let epoch = osal::log_epoch();
        if g.log_epoch != epoch {
            g.log_epoch = epoch;
            g.nlogged = 0;
        }
        if g.logged[..g.nlogged].iter().any(|l| l.as_str() == why) {
            osal::note_log_repeat();
            return;
        }
        if g.nlogged < LOGGED {
            g.logged[g.nlogged] = admit71::fixed_reason(format_args!("{}", why));
            g.nlogged += 1;
        }
        glog!("{}{}", REFUSAL_PREFIX, why);
    }

    fn gpu32(a: u64) -> Option<u32> {
        u32::try_from(a).ok().filter(|&a| a != 0)
    }

    fn query_u32(what: u32) -> Option<u32> {
        let q = osal::ops().and_then(|o| o.query)?;
        let mut v = 0u32;
        // SAFETY: a u32 out-parameter of the size passed.
        (unsafe { q(what, &mut v as *mut u32 as *mut c_void, 4) } == 0).then_some(v)
    }

    /// Tell the OSAL a job is being recorded, so that it holds the frees of
    /// what the job may name (the 4.2 table's `job_open_to_osal`).
    fn job_open_to_osal(open: bool) {
        if let Some(q) = osal::ops().and_then(|o| o.query) {
            let mut v = open as u32;
            // SAFETY: a u32 in-parameter of the size passed.
            let _ = unsafe { q(OSAL_QUERY_V3D_JOB_OPEN, &mut v as *mut u32 as *mut c_void, 4) };
        }
    }

    fn alloc(mem: &mut OsalGpuMem, bytes: usize) -> bool {
        osal::gpu_alloc(HEAP, bytes, OSAL_MEM_DATA, mem) == 0 && !mem.cpu.is_null() && gpu32(mem.gpu).is_some()
    }

    fn free_all(g: &mut State) {
        if let ClearProgram::Built(mut b) = core::mem::replace(&mut g.clear_program, ClearProgram::NotBuilt) {
            crate::shaderc::release_shader(&b.fs);
            osal::gpu_free(&mut b.code);
        }
        for p in g.drop_programs.iter_mut() {
            release_drop_program(p);
        }
        g.tex.free_all();
        free_spills(g, 0);
        for b in g.zs.iter_mut().filter(|b| b.live()) {
            osal::gpu_free(&mut b.mem);
            *b = ZsBuf71::NONE;
        }
        /* an arena never allocated (init stopped early, or one made on the
         * first job) is size 0: freeing it would be the OSAL's refused free */
        for mem in [&mut g.bcl, &mut g.rcl, &mut g.ind, &mut g.data, &mut g.tile_alloc, &mut g.tile_state, &mut g.recs]
        {
            if mem.size != 0 {
                osal::gpu_free(mem);
            }
        }
    }

    pub fn init() -> i32 {
        let g = g();
        if g.inited {
            return 0;
        }
        *g = State::ZERO;
        REFUSED.store(0, Ordering::Relaxed);
        PSIZ_DRAWS.store(0, Ordering::Relaxed);

        /* the online compiler links every program for V3D_VPM_BYTES (the
         * 4.2 table's check) */
        let want = crate::shaderc::online::codegen::V3D_VPM_BYTES;
        let vpm = query_u32(OSAL_QUERY_V3D_VPM_BYTES);
        if vpm != Some(want) {
            glog!("yakogl/v3d71: the VPM is {:?} bytes, the programs are compiled for {}: not starting", vpm, want);
            return -ENODEV;
        }
        /* the hub's identity: only 7.1 with IPREV >= 10 (BCM2712 D0) */
        let mut ident = [0u32; 2];
        let rc = match osal::ops().and_then(|o| o.query) {
            // SAFETY: two u32 out-parameters of the size passed.
            Some(q) => unsafe { q(OSAL_QUERY_V3D_HUB_IDENT, ident.as_mut_ptr() as *mut c_void, 8) },
            None => -ENODEV,
        };
        if rc != 0 {
            glog!("yakogl/v3d71: the OSAL does not give the hub identity (query {}): not starting", rc);
            return -ENODEV;
        }
        let table = match backend71::init(ident[0], ident[1]) {
            Ok(t) => t,
            Err(r) => {
                glog!("yakogl/v3d71: {}: not starting", r);
                return -ENODEV;
            }
        };
        let (mut draws, from) = match query_u32(OSAL_QUERY_V3D_DRAWS_PER_JOB) {
            Some(n) if n != 0 => (n, "the platform's budget"),
            _ => (DEFAULT_DRAWS_PER_JOB, "the default"),
        };
        if draws as usize > QUEUE_CAP {
            glog!(
                "yakogl/v3d71: the platform's budget of {} draws a job is clamped to the queue's {}",
                draws,
                QUEUE_CAP
            );
            draws = QUEUE_CAP as u32;
        }
        let size = |fixed: u32, per: u32| draws.checked_mul(per)?.checked_add(fixed)?.checked_next_multiple_of(4096);
        let (Some(bcl_bytes), Some(ind_bytes)) =
            (size(BCL_FIXED, BCL_BYTES_PER_DRAW), size(IND_FIXED, IND_BYTES_PER_DRAW))
        else {
            glog!("yakogl/v3d71: a job of {} draws does not fit 32-bit arenas: not starting", draws);
            return -ENOMEM;
        };
        let mut short = None;
        for (mem, bytes) in [
            (&mut g.bcl, bcl_bytes as usize),
            (&mut g.rcl, RCL_BYTES),
            (&mut g.ind, ind_bytes as usize),
            (&mut g.data, DATA_BYTES),
            (&mut g.recs, RECS_BYTES),
        ] {
            if !alloc(mem, bytes) {
                short = Some(bytes);
                break;
            }
        }
        if let Some(bytes) = short {
            glog!("yakogl/v3d71: out of GPU memory for the job buffers ({} bytes)", bytes);
            free_all(g);
            return -ENOMEM;
        }
        // SAFETY: the data arena's CPU mapping is DATA_BYTES long.
        unsafe { core::ptr::write_bytes(g.data.cpu as *mut u8, 0, DUMMY_BYTES) };
        /* the slots lent as initialized values: written once here, and
         * every value written later is as valid (its borrows are of this
         * static store) */
        let s = store();
        for v in s.views.iter_mut() {
            v.write(fill71::DrawView::new());
        }
        for p in s.plans.iter_mut() {
            p.write(backend71::LentPlan71::empty());
        }
        for l in s.layouts.iter_mut() {
            l.write(backend71::DrawLayout71::default());
        }
        s.quad = None;
        glog!(
            "yakogl/v3d71: V3D {}.{}.{}; job arenas for {} draws ({}): BCL {}, indirect {} bytes",
            table.ident.ver / 10,
            table.ident.ver % 10,
            table.ident.iprev,
            draws,
            from,
            bcl_bytes,
            ind_bytes
        );
        g.table = Some(table);
        g.storage_current = Some(tex::tiled_storage_current);
        g.draws_per_job = draws as usize;
        g.data_used = DUMMY_BYTES;
        g.inited = true;
        INITED.store(true, Ordering::Relaxed);
        0
    }

    pub fn shutdown() {
        let g = g();
        if g.inited {
            /* nothing may read the buffers when they are freed */
            let _ = wait_in_flight(g);
            free_all(g);
        }
        *g = State::ZERO;
        store().quad = None;
        INITED.store(false, Ordering::Relaxed);
    }

    /* ---- waiting ---------------------------------------------------------------- */

    fn fence_done(fence: i64) -> bool {
        match osal::ops().and_then(|o| o.completed) {
            // SAFETY: a plain query.
            Some(c) => (unsafe { c() }) >= fence,
            None => false,
        }
    }

    /// Wait for the job in flight, if there is one: 0, or its error.
    fn wait_in_flight(g: &mut State) -> i32 {
        let Some(f) = g.in_flight.take() else {
            return 0;
        };
        let Some(wait) = osal::ops().and_then(|o| o.wait) else {
            return -ENODEV;
        };
        // SAFETY: a wait on a fence the OSAL returned.
        let rc = unsafe { wait(f.fence, JOB_TIMEOUT_US) };
        g.waits += 1;
        if rc != 0 {
            glog!("yakogl/v3d71: job {} did not complete ({})", f.kick, rc);
            return if rc < 0 { rc } else { -EIO };
        }
        0
    }

    /* ---- the framebuffer's history ------------------------------------------------ */

    /// What object `key`'s planes hold: (depth, stencil).
    fn known(g: &State, key: u32) -> (Known71, Known71) {
        match g.ds[..g.nds].iter().find(|e| e.0 == key) {
            Some(e) => (e.1, e.2),
            /* not in a full list: written and not kept, the answer that
             * refuses a read */
            None if g.nds >= HISTORY => (Known71::Written, Known71::Written),
            None => (Known71::Untouched, Known71::Untouched),
        }
    }

    fn history(g: &State, frame: &glue71::Frame71, keys: DsKeys) -> fill71::History {
        let mut h = fill71::History::NEW;
        /* every colour buffer holds contents, whoever wrote them: a job, an
         * upload, a copy or a clear of its storage. So a job loads each
         * target it does not clear whole, as the 4.2 table's does
         * (src/v3d/backend.rs `Job::ZERO`) */
        for (n, c) in frame.colors[..frame.n].iter().enumerate() {
            h.colors[n] = c.address != 0;
        }
        if let Some(b) = frame.ds {
            /* each plane from its own object's history; a plane the frame
             * lacks is untouched here, whatever its object's other plane
             * holds (a D24S8 renderbuffer attached as depth only) */
            if keys.z != 0 {
                h.z = known(g, keys.z).0;
            }
            if keys.s != 0 {
                h.s = known(g, keys.s).1;
            }
            /* a tile-only frame of objects that have kept buffers (no slot
             * for the other half): the contents are there but this job
             * cannot reach them, the answer that refuses a read */
            if b.address == 0 {
                for k in [&mut h.z, &mut h.s] {
                    if *k == Known71::Stored {
                        *k = Known71::Written;
                    }
                }
            }
        }
        h
    }

    fn record_history(g: &mut State, frame: &glue71::Frame71, keys: DsKeys, after: &fill71::History) {
        let Some(b) = frame.ds else { return };
        for (key, depth) in [(keys.z, true), (keys.s, false)] {
            /* a tile-only job leaves a kept buffer's memory as it was */
            if key == 0 || (b.address == 0 && g.zs.iter().any(|z| z.live() && z.id == key)) {
                continue;
            }
            let (z, st) = known(g, key);
            let (z, st) = if depth { (after.z, st) } else { (z, after.s) };
            set_history(g, key, z, st);
        }
    }

    /// Set depth/stencil object `id`'s history. A kept buffer's id is
    /// always in the list: when it is full, an id with no kept buffer gives
    /// its place (unknown again, it is answered as written and not kept,
    /// the answer that refuses a read: what it was at most).
    fn set_history(g: &mut State, id: u32, z: Known71, s: Known71) {
        let at = match g.ds[..g.nds].iter().position(|e| e.0 == id) {
            Some(i) => i,
            None if g.nds < HISTORY => {
                g.nds += 1;
                g.nds - 1
            }
            None => {
                let zs = &g.zs;
                match g.ds.iter().position(|e| !zs.iter().any(|b| b.live() && b.id == e.0)) {
                    Some(i) => i,
                    /* ZS_BUFS < HISTORY: never */
                    None => return,
                }
            }
        };
        g.ds[at] = (id, z, s);
    }

    /// The D24S8 image of a `w` x `h` kept buffer, UIF without XOR: the
    /// bytes and the height in UIF blocks (`Height in UB or Stride`). Mesa
    /// pads the width to four UIF blocks (32 pixels) and the height to one
    /// (8 rows, two utiles of 4 at 4 bytes a pixel; v3d_setup_slices), and
    /// its 64x64 zsbuf is UIF (No XOR) with a height of 8
    /// (tools/v3d/pi5/gl_writemask.clif). The page-cache padding Mesa adds
    /// for its XOR layout is left out, as the 4.2 table leaves it out.
    fn zs_layout(w: u32, h: u32) -> Option<(usize, u32)> {
        let pw = w.checked_next_multiple_of(32)?;
        let ph = h.checked_next_multiple_of(8)?;
        let bytes = (pw as usize).checked_mul(ph as usize)?.checked_mul(4)?;
        Some((bytes, ph / 8))
    }

    /// The kept buffers `d`'s depth and stencil planes live in: each the
    /// object at its attachment point (`GlesDraw::depth_id`, `stencil_id`),
    /// not the framebuffer's names (`GlesDraw::ds_id`). A renderbuffer's
    /// contents are its own (ES 2.0 4.4.3): two framebuffers sharing a depth
    /// renderbuffer share its depth whatever their stencils (dEQP
    /// fbo.render.shared_depthbuffer), and a framebuffer keeps its depth
    /// when its stencil renderbuffer is recreated, which the GL core
    /// renames, so `ds_id` moves while the depth object stays
    /// (recreate_stencilbuffer.no_rebind_*). The 4.2 table's split keys
    /// (`zs_keys`, src/v3d/backend.rs) and Mesa's separate stencil surface
    /// (`v3dx_rcl.c` `v3d_rcl_emit_loads`) keep them so too.
    fn ds_keys(d: &GlesDraw) -> DsKeys {
        DsKeys { z: d.depth_id, s: d.stencil_id }
    }

    /// The kept buffer of object `id` at `w` x `h`: its slot, allocated on
    /// the object's first use and again when it comes back at another size
    /// (its contents then undefined, ES 2.0 4.4.3: new storage); `None`
    /// when no slot is free or there is no memory.
    fn kept_buf(g: &mut State, s: &mut Store, id: u32, w: u32, h: u32) -> Result<Option<usize>, Fail> {
        if let Some(i) = g.zs.iter().position(|b| b.live() && b.id == id) {
            if (g.zs[i].w, g.zs[i].h) == (w, h) {
                return Ok(Some(i));
            }
            /* resized under the same id: the queue and the job in flight
             * may name the old buffer */
            drain_for_draw(g, s)?;
            osal::gpu_free(&mut g.zs[i].mem);
            g.zs[i] = ZsBuf71::NONE;
            set_history(g, id, Known71::Untouched, Known71::Untouched);
        }
        let Some(i) = g.zs.iter().position(|b| !b.live()) else {
            return Ok(None);
        };
        let Some((bytes, height_in_ub)) = zs_layout(w, h) else {
            return Ok(None);
        };
        /* the image at a 4 KiB boundary, as a Mesa BO */
        let mut mem = OsalGpuMem::ZERO;
        if !alloc(&mut mem, bytes + 4096) {
            glog_once!("yakogl/v3d71: no GPU memory for a depth/stencil buffer: kept in the tile buffer only");
            return Ok(None);
        }
        let Some(address) = gpu32(mem.gpu.next_multiple_of(4096)) else {
            osal::gpu_free(&mut mem);
            return Ok(None);
        };
        let place = glue71::DsPlace {
            gl_format: None,
            address,
            memory_format: ffi71::V3D_MEMORY_FORMAT_UIF_NO_XOR,
            height_in_ub,
        };
        g.zs[i] = ZsBuf71 { id, w, h, mem, place, sampled: false };
        /* a new buffer holds nothing GL defines */
        set_history(g, id, Known71::Untouched, Known71::Untouched);
        Ok(Some(i))
    }

    /// Where the table keeps `d`'s depth/stencil (`d.ds_persist`), and the
    /// separate stencil surface's address (0: none): the kept buffer of the
    /// one object holding the planes the draw has ([`ds_keys`]), or, for a
    /// depth object and a stencil object, the depth object's buffer as a
    /// depth image (D24 in a D24S8 image) and the stencil object's as the
    /// separate stencil (fill71's `DsBuffer::stencil_address`, zskeep71's
    /// `Split`). The tile buffer only (`DsPlace::default()`) when a buffer
    /// gets no slot or no memory.
    fn ds_place(g: &mut State, s: &mut Store, d: &GlesDraw) -> Result<(glue71::DsPlace, u32), Fail> {
        let (w, h) = if d.ds_w != 0 && d.ds_h != 0 { (d.ds_w, d.ds_h) } else { (d.target_w, d.target_h) };
        let keys = ds_keys(d);
        let tile_only = Ok((glue71::DsPlace::default(), 0));
        if keys.z == 0 || keys.s == 0 || keys.z == keys.s {
            let id = if keys.z != 0 { keys.z } else { keys.s };
            if id == 0 {
                return tile_only;
            }
            return Ok(match kept_buf(g, s, id, w, h)? {
                Some(i) => (g.zs[i].place, 0),
                None => (glue71::DsPlace::default(), 0),
            });
        }
        let Some(zi) = kept_buf(g, s, keys.z, w, h)? else {
            return tile_only;
        };
        let Some(si) = kept_buf(g, s, keys.s, w, h)? else {
            return tile_only;
        };
        let place = glue71::DsPlace { gl_format: Some(fill71::GL_DEPTH_COMPONENT24), ..g.zs[zi].place };
        Ok((place, g.zs[si].place.address))
    }

    /// Object `id`'s planes are undefined from now on: untouched again, its
    /// kept buffer (if any) left allocated for the next frame. An id the
    /// history does not name is untouched already.
    fn forget_planes(g: &mut State, id: u32) {
        if id != 0 && g.ds[..g.nds].iter().any(|e| e.0 == id) {
            set_history(g, id, Known71::Untouched, Known71::Untouched);
        }
    }

    /// `eglSwapBuffers` is posting the window surface at `surface_gpu`,
    /// before the swap's flush (`YakoglBackend::surface_swapped`). EGL 1.5
    /// 3.10.1: "The contents of ancillary buffers are always undefined after
    /// calling eglSwapBuffers", and the V3D drops them, as the 4.2 table
    /// does (src/v3d/backend.rs `v3d_surface_swapped`) and Mesa's
    /// `v3d_invalidate_resource` lets a driver: the window's own
    /// depth/stencil (`GlesDraw::ds_id` `0x8000_0000 | surface_gpu >> 12`,
    /// src/gl/draw.rs `resolve_ds_storage`) starts the next frame
    /// untouched, so a depth test with no depth clear tests against the
    /// undefined start value 1.0 (zskeep71 `UNDEFINED_Z_BITS`), never
    /// against the frame before (gl_test 172 swapzs). Draws of that surface
    /// still queued are flushed first ([`flush_queue`] forgets the planes
    /// after their jobs); with none queued the planes are forgotten now.
    pub fn surface_swapped(surface_gpu: u64) {
        let g = g();
        if !g.inited {
            return;
        }
        let id = crate::gl::context::ds_window_id(surface_gpu);
        if let Some(o) = g.open.as_mut().filter(|o| o.queued != 0 && (o.keys.z == id || o.keys.s == id)) {
            o.swapped = true;
        } else {
            forget_planes(g, id);
        }
    }

    /// The GL core says object `id`'s depth/stencil contents are gone (the
    /// renderbuffer or texture was deleted or respecified, a surface was
    /// destroyed): its kept buffer is freed and its slot is free again, and
    /// its history is untouched again. Another object's buffer (the depth
    /// beside a respecified stencil) keeps what it holds. The queue and the
    /// job in flight may name the buffer, so they go first.
    pub fn attachment_gone(id: u32) {
        let g = g();
        if !g.inited || id == 0 {
            return;
        }
        let Some(i) = g.zs.iter().position(|b| b.live() && b.id == id) else {
            /* no buffer: what the object held is gone all the same */
            if g.ds[..g.nds].iter().any(|e| e.0 == id) {
                set_history(g, id, Known71::Untouched, Known71::Untouched);
            }
            return;
        };
        let s = store();
        if flush_for_draw(g, s).is_err() {
            glog_once!("yakogl/v3d71: a kept depth/stencil buffer is not freed: its jobs did not go");
            return;
        }
        g.open = None;
        if wait_in_flight(g) < 0 {
            glog_once!("yakogl/v3d71: a kept depth/stencil buffer is not freed: a job did not complete");
            return;
        }
        osal::gpu_free(&mut g.zs[i].mem);
        g.zs[i] = ZsBuf71::NONE;
        set_history(g, id, Known71::Untouched, Known71::Untouched);
    }

    #[cfg(feature = "host-test")]
    pub fn kept_zs() -> usize {
        g().zs.iter().filter(|b| b.live()).count()
    }

    /* ---- depth texels the CPU wrote (the 4.2 table's `seed_depth`) ---------------------- */

    /// `struct pipe_box` (Mesa util/box.h), as src/v3d/table71tex.rs has it.
    #[repr(C)]
    struct SeedBox {
        x: i32,
        width: i32,
        y: i32,
        height: i32,
        z: i16,
        depth: i16,
    }

    extern "C" {
        /// Mesa's v3d_tiling.h (driver/src/v3d/v3d_tiling_mesa.c), the
        /// tiler table71tex's copies use: raster rows into the image.
        fn v3d_store_tiled_image(
            dst: *mut c_void,
            dst_stride: u32,
            src: *mut c_void,
            src_stride: u32,
            tiling: core::ffi::c_int,
            cpp: core::ffi::c_int,
            image_h: u32,
            b: *const SeedBox,
        );
        /// The same box back out into raster rows.
        fn v3d_load_tiled_image(
            dst: *mut c_void,
            dst_stride: u32,
            src: *mut c_void,
            src_stride: u32,
            tiling: core::ffi::c_int,
            cpp: core::ffi::c_int,
            image_h: u32,
            b: *const SeedBox,
        );
    }

    /// Mesa's `V3D_TILING_UIF_NO_XOR` (v3d_tiling.h `enum v3d_tiling_mode`),
    /// the kept buffers' layout (`ds_place`).
    const SEED_TILING: core::ffi::c_int = 4;
    /// The box the image is written in: one UIF block of D24S8 (8 x 8
    /// pixels, 256 bytes), whole utiles, on the stack.
    const SEED_BLOCK: u32 = 8;

    /// Write the depth texels `t` the CPU wrote (`GlesDraw::depth_texels`)
    /// into the kept D24S8 image of depth object `id` ([`ds_keys`]'s `z`)
    /// and mark its depth Stored, so the next job on it loads them at every
    /// tile's start and the draw tests against them (the 4.2 table's `seed_depth`, src/v3d/backend.rs).
    /// The queue goes first (its draws ran against the depth before the
    /// write), and the job in flight is waited for before the CPU writes.
    ///
    /// Each word is depth in bits 31..8 ([`crate::ds_retention::depth_unorm24`])
    /// and stencil in bits 7..0, row 0 at GL's y 0, tiled UIF without XOR by
    /// Mesa's `v3d_store_tiled_image` a UIF block at a time. What the image
    /// holds stays where the history says it holds something (a Stored half
    /// is read back first), a Cleared half takes its value, any other depth
    /// 1.0 and stencil 0, as the 4.2 table writes its level.
    ///
    /// `Ok(false)`: `id` has no kept image (its planes live in the tile
    /// buffer only), the caller's refusal.
    fn seed_depth(g: &mut State, s: &mut Store, id: u32, t: &crate::ds_retention::DepthTexels) -> Result<bool, Fail> {
        let Some(i) = g.zs.iter().position(|b| b.live() && b.id == id) else {
            return Ok(false);
        };
        drain_for_draw(g, s)?;
        let b = g.zs[i];
        let (z, st) =
            g.ds[..g.nds].iter().find(|e| e.0 == id).map_or((Known71::Untouched, Known71::Untouched), |e| (e.1, e.2));
        let Some((bytes, height_in_ub)) = zs_layout(b.w, b.h) else {
            return Ok(false);
        };
        let off = u64::from(b.place.address).wrapping_sub(b.mem.gpu) as usize;
        if b.mem.cpu.is_null() || off.checked_add(bytes).is_none_or(|e| e > b.mem.size) {
            return Ok(false);
        }
        let image = (b.mem.cpu as *mut u8).wrapping_add(off) as *mut c_void;
        let stride = b.w.next_multiple_of(32) * 4;
        let image_h = height_in_ub * 8;
        let depth_else = match z {
            Known71::Cleared(v) => Some(crate::ds_retention::depth_unorm24(f32::from_bits(v))),
            Known71::Stored => None,
            _ => Some(0xff_ffff),
        };
        let stencil = match st {
            Known71::Cleared(v) => Some(v & 0xff),
            Known71::Stored => None,
            _ => Some(0),
        };
        let kept = depth_else.is_none() || stencil.is_none();
        if kept {
            // SAFETY: the image's `bytes` lie in the live mapping (checked
            // above); no job uses it: the queue went and the job in flight
            // completed.
            unsafe { osal::cache_invd(image, bytes) };
        }
        let mut words = [0u32; (SEED_BLOCK * SEED_BLOCK) as usize];
        for by in (0..b.h).step_by(SEED_BLOCK as usize) {
            for bx in (0..b.w).step_by(SEED_BLOCK as usize) {
                let (bw, bh) = (SEED_BLOCK.min(b.w - bx), SEED_BLOCK.min(b.h - by));
                let r = SeedBox { x: bx as i32, width: bw as i32, y: by as i32, height: bh as i32, z: 0, depth: 1 };
                let rows = words.as_mut_ptr() as *mut c_void;
                if kept {
                    // SAFETY: the box lies in the image (`zs_layout`'s
                    // padded size), `words` holds its rows at
                    // `SEED_BLOCK * 4` bytes.
                    unsafe { v3d_load_tiled_image(rows, SEED_BLOCK * 4, image, stride, SEED_TILING, 4, image_h, &r) };
                }
                for y in 0..bh {
                    for x in 0..bw {
                        let (px, py) = (bx + x, by + y);
                        let w = &mut words[(y * SEED_BLOCK + x) as usize];
                        let depth = if px < t.w && py < t.h { Some(t.unorm24(px, py)) } else { depth_else };
                        let dz = depth.map_or(*w & 0xffff_ff00, |v| v << 8);
                        *w = dz | stencil.unwrap_or(*w & 0xff);
                    }
                }
                // SAFETY: as for the load.
                unsafe { v3d_store_tiled_image(image, stride, rows, SEED_BLOCK * 4, SEED_TILING, 4, image_h, &r) };
            }
        }
        // SAFETY: the image just written, inside the mapping.
        unsafe { osal::cache_flush(image, bytes) };
        set_history(g, id, Known71::Stored, st);
        Ok(true)
    }

    /* ---- depth the jobs stored, sampled in place (the 4.2 table's `depth_sample`) -------- */

    /// The kept buffers whose first sample in place is logged since init: a
    /// board log then has a line per scene, and an application that makes a
    /// depth texture a frame does not fill it.
    const DEPTH_LOGS: u32 = 8;

    /// The slot of the kept image the texture unit can read the depth of
    /// object `id` from: the object's own, of the texture's size, its depth
    /// stored by a submitted job. A `Cleared` plane is in no memory, an
    /// `Untouched` or `Written` one is nowhere: [`depth_resolve`] answers
    /// for those. The kept buffers are single-sampled (`max_samples` 0).
    fn stored_depth(g: &State, id: u32, w: u32, h: u32) -> Option<usize> {
        let i = g.zs.iter().position(|b| b.live() && b.id == id && (b.w, b.h) == (w, h))?;
        (known(g, id).0 == Known71::Stored).then_some(i)
    }

    /// Will the next draw sample the depth of object `id` (a `w` x `h` depth
    /// texture) from its kept image (`gl::hooks::samples_rendered_depth`)?
    /// A reading of the history: no submit and no wait. The GL core has
    /// submitted the kick that rendered the depth, so the history is whole;
    /// were a draw on the object still queued it would not be, and the
    /// answer is no (the resolve submits it).
    ///
    /// Yes needs nothing more of the draw: the job that stored the depth and
    /// the one that samples it never overlap (one arena set, `start_queue`
    /// waits), and the OSAL invalidates the texture caches before each job's
    /// bin and render (`v3d_caches_invalidate`, driver/src/v3d/v3d_hw.c). A
    /// kept image is freed or written by the CPU only after the queue went
    /// and the job in flight completed (`kept_buf`, `attachment_gone`,
    /// `seed_depth`). A draw into the depth buffer it samples is GL's
    /// feedback loop (ES 3.0.6 4.4.4.1, undefined).
    pub fn depth_sampled(id: u32, w: u32, h: u32) -> bool {
        let g = g();
        g.inited
            && id != 0
            && !g.open.as_ref().is_some_and(|o| o.queued != 0 && o.keys.z == id)
            && stored_depth(g, id, w, h).is_some()
    }

    /// The image binding `b` samples its depth from, or `None` when it is
    /// not there any more (`table71tex::REF_DEPTH_ID`).
    fn sampled_image(g: &mut State, b: &crate::backend::GlesTextureBind) -> Option<DepthImage71> {
        let found = stored_depth(g, b.depth_id, b.width, b.height);
        let image = found.and_then(|i| {
            let (z, (bytes, height_in_ub)) = (&g.zs[i], zs_layout(b.width, b.height)?);
            Some(DepthImage71 {
                address: z.place.address,
                bytes: u32::try_from(bytes).ok()?,
                ub_pad: height_in_ub - b.height.div_ceil(8),
            })
        });
        let (Some(i), Some(_)) = (found, image) else {
            g.depth_refused = g.depth_refused.wrapping_add(1);
            return None;
        };
        g.depth_direct = g.depth_direct.wrapping_add(1);
        if !core::mem::replace(&mut g.zs[i].sampled, true) && g.depth_logs < DEPTH_LOGS {
            g.depth_logs += 1;
            glog!(
                "yakogl/v3d71: a {}x{} depth texture is sampled from its depth buffer (DEPTH24_X8): no CPU resolve, \
                 no tiled copy",
                b.width,
                b.height
            );
        }
        image
    }

    pub fn depth_samples() -> (u32, u32, u32) {
        let g = g();
        (g.depth_direct, g.depth_resolves, g.depth_refused)
    }

    /* ---- depth the jobs stored, into the texels (the 4.2 table's `v3d_depth_resolve`) ---- */

    /// Write the depth object `id` holds (a depth texture's
    /// `GlesDraw::depth_id`, [`ds_keys`]'s `z`) into `w` x `h` floats at
    /// `dst`, `pitch` floats a row: `YakoglBackend::depth_resolve`, which the
    /// GL core calls before the CPU reads or writes the texels of a depth
    /// texture a job rendered, and before a draw samples one
    /// [`depth_sampled`] said no for (src/gl/texture.rs `resolve_depth`).
    /// Without it the GL core is
    /// answered "nothing kept" and the draw samples the texels as they were
    /// before the depth pass (glmark2 shadow and refract: zeros).
    ///
    /// The depth plane of a depth texture at the depth attachment is stored
    /// into its kept image (zskeep71: a written plane of a `Combined` or
    /// `Split` target), D24S8 UIF without XOR, depth in bits 31..8 whatever
    /// the texture's format (glue71 moves a depth object through
    /// `GL_DEPTH_COMPONENT24`). The texture is sampled as its R32F texels,
    /// so the image goes back into them: read by Mesa's
    /// `v3d_load_tiled_image` into the rows, each word's bits 31..8 then
    /// the float [`crate::ds_retention::unorm24_depth`] gives, row 0 at GL's
    /// y 0 (the reverse of [`seed_depth`]).
    ///
    /// * history `Cleared(v)` (TLB-cleared, not stored): `v` at every texel;
    /// * `Stored`: the image;
    /// * anything else (never written, discarded, no kept image): 1, the
    ///   texels stay as they are.
    ///
    /// A queued draw on the object goes first and the job in flight is
    /// waited for (the GL core waited for the kick it knows of already).
    ///
    /// # Safety
    /// `dst` holds `h` rows of `pitch` floats, `w <= pitch`.
    pub unsafe fn depth_resolve(id: u32, dst: *mut f32, w: u32, h: u32, pitch: u32) -> i32 {
        let g = g();
        if !g.inited || id == 0 || dst.is_null() || w > pitch {
            return 1;
        }
        if !g.zs.iter().any(|b| b.live() && b.id == id) {
            return 1;
        }
        if g.open.as_ref().is_some_and(|o| o.keys.z == id && o.queued != 0) {
            let rc = flush_queue(g, store());
            if rc != 0 {
                return rc;
            }
        }
        if g.in_flight.is_some_and(|f| !fence_done(f.fence)) {
            let rc = wait_in_flight(g);
            if rc < 0 {
                return rc;
            }
        }
        /* the flush may have moved it: found again */
        let Some(b) = g.zs.iter().find(|b| b.live() && b.id == id).copied() else {
            return 1;
        };
        match known(g, id).0 {
            Known71::Cleared(v) => {
                let v = f32::from_bits(v);
                // SAFETY: the caller's contract.
                unsafe { crate::ds_retention::write_depth_texels(dst, w, h, pitch, |_, _| Some(v)) };
                g.depth_resolves = g.depth_resolves.wrapping_add(1);
                return 0;
            }
            Known71::Stored => {}
            _ => return 1,
        }
        let Some((bytes, height_in_ub)) = zs_layout(b.w, b.h) else {
            return -EINVAL;
        };
        let off = u64::from(b.place.address).wrapping_sub(b.mem.gpu) as usize;
        if b.mem.cpu.is_null() || off.checked_add(bytes).is_none_or(|e| e > b.mem.size) {
            return -EINVAL;
        }
        let image = (b.mem.cpu as *mut u8).wrapping_add(off) as *mut c_void;
        let (rw, rh) = (w.min(b.w), h.min(b.h));
        // SAFETY: the image's `bytes` lie in the live mapping (checked
        // above); no job uses it (the queue went, the job in flight
        // completed).
        unsafe { osal::cache_invd(image, bytes) };
        let r = SeedBox { x: 0, width: rw as i32, y: 0, height: rh as i32, z: 0, depth: 1 };
        // SAFETY: the box lies in the image (`zs_layout`'s padded size);
        // `dst` holds `rh` rows of `pitch` floats, each at least `rw` words
        // (rw <= w <= pitch).
        unsafe {
            v3d_load_tiled_image(
                dst as *mut c_void,
                pitch * 4,
                image,
                b.w.next_multiple_of(32) * 4,
                SEED_TILING,
                4,
                height_in_ub * 8,
                &r,
            )
        };
        for y in 0..rh as usize {
            for x in 0..rw as usize {
                // SAFETY: inside the rows just written.
                unsafe {
                    let p = dst.add(y * pitch as usize + x);
                    p.write(crate::ds_retention::unorm24_depth(p.read().to_bits() >> 8));
                }
            }
        }
        g.depth_resolves = g.depth_resolves.wrapping_add(1);
        0
    }

    /* ---- GlesDraw to a queue entry ------------------------------------------------------ */

    /// Copy `n` bytes the GL core staged for this draw into the data arena:
    /// their GPU address. `own` is set for the first draw of a queue: the
    /// arena is as empty as it gets, so a piece it cannot take is staged in
    /// GPU memory of its own instead ([`spill`]; the 4.2 table's `stage`
    /// and `spill_ok`), and the arena keeps room for the draw's own clear
    /// quad. A later draw's `Full` submits the queue and stages the draw
    /// again as the first.
    fn stage(g: &mut State, src: *const c_void, n: usize, own: bool) -> Result<u32, Fail> {
        let at = g.data_used.next_multiple_of(16);
        if n == 0 {
            return Err(Fail::Full);
        }
        if own && at + n > DATA_BYTES - QUAD_BYTES {
            return spill(g, src, n);
        }
        if at + n > DATA_BYTES {
            return Err(Fail::Full);
        }
        // SAFETY: the arena's CPU mapping is DATA_BYTES long and `at + n`
        // fits; the GL core's staging holds `n` bytes at `src`.
        unsafe { core::ptr::copy_nonoverlapping(src as *const u8, (g.data.cpu as *mut u8).add(at), n) };
        g.data_used = at + n;
        Ok(g.data.gpu as u32 + at as u32)
    }

    /// `n` bytes of a draw's arrays in GPU memory of their own, kept in
    /// [`State::spills`] until the job that reads them has run: the GPU
    /// address, or `Full` when the memory is not there.
    fn spill(g: &mut State, src: *const c_void, n: usize) -> Result<u32, Fail> {
        let mut mem = OsalGpuMem::ZERO;
        if g.nspills >= DRAW_SPILLS {
            return Err(Fail::Full);
        }
        if osal::gpu_alloc(HEAP, n, OSAL_MEM_DATA, &mut mem) != 0 || mem.cpu.is_null() {
            glog_once!("yakogl/v3d71: no GPU memory for {} bytes of a draw's arrays", n);
            return Err(Fail::Full);
        }
        let Some(gpu) = gpu32(mem.gpu) else {
            osal::gpu_free(&mut mem);
            return Err(Fail::Full);
        };
        // SAFETY: the allocation's CPU view holds `n` bytes; the GL core's
        // staging holds `n` bytes at `src`.
        unsafe {
            core::ptr::copy_nonoverlapping(src as *const u8, mem.cpu as *mut u8, n);
            osal::cache_flush(mem.cpu, n);
        }
        if g.spills_made == 0 {
            glog!(
                "yakogl/v3d71: a draw's arrays outgrew the job's data arena ({} bytes): staged in GPU memory of its own",
                n
            );
        }
        g.spills_made = g.spills_made.wrapping_add(1);
        g.spills[g.nspills] = mem;
        g.nspills += 1;
        Ok(gpu)
    }

    /// Give back the spilled pieces from piece `from` on: nothing names
    /// them any more (a refused draw's, or after the job has run).
    fn free_spills(g: &mut State, from: usize) {
        let n = g.nspills;
        for mem in g.spills.iter_mut().take(n).skip(from) {
            osal::gpu_free(mem);
            *mem = OsalGpuMem::ZERO;
        }
        g.nspills = from.min(n);
    }

    /// Give back every spilled piece once the job that read them has run:
    /// nothing is queued and no job is in flight.
    fn retire_spills(g: &mut State) {
        if g.in_flight.is_none() && queued(g) == 0 {
            free_spills(g, 0);
        }
    }

    /// The pieces staged outside the data arena: `(live, since init)`.
    #[cfg(feature = "host-test")]
    pub fn data_spills() -> (usize, u32) {
        let g = g();
        (g.nspills, g.spills_made)
    }

    /// Copy a GL uniform block (`dwords` words at `cpu`) into the word pool.
    fn copy_words(g: &mut State, pool: &mut [u32], cpu: *const c_void, dwords: u16) -> Result<Span, Fail> {
        if cpu.is_null() || dwords == 0 {
            return Ok(Span::EMPTY);
        }
        let span = Span { at: g.words_used, len: dwords as usize };
        let out = pool.get_mut(span.at..span.at + span.len).ok_or(Fail::Pools)?;
        for (i, o) in out.iter_mut().enumerate() {
            // SAFETY: the GlesDraw's contract: `dwords` words at `cpu`. The
            // block may be unaligned for u32.
            *o = unsafe { (cpu as *const u32).add(i).read_unaligned() };
        }
        g.words_used += span.len;
        Ok(span)
    }

    /// Copy a program's uniform list into the list pool.
    fn copy_list(g: &mut State, pool: &mut [uniform71::Word], list: &[ShcV3dUniform]) -> Result<Span, Fail> {
        let span = Span { at: g.lists_used, len: list.len() };
        let out = pool.get_mut(span.at..span.at + span.len).ok_or(Fail::Pools)?;
        for (o, w) in out.iter_mut().zip(list) {
            *o = uniform71::Word { contents: w.contents, data: w.data };
        }
        g.lists_used += span.len;
        Ok(span)
    }

    /// The program of a draw, as the 4.2 table's `programs` reads it (the
    /// same checks and strings; -EINVAL, a malformed table): its description
    /// and its FS, VS and CS uniform lists, borrowed from `fs`.
    /// `code_gpu` is where the program's code was uploaded (`fs_usc_gpu`).
    fn program(code_gpu: u64, fs: &ShcShader) -> Result<(ProgInfo, [&[ShcV3dUniform]; 3]), Fail> {
        let bad = |why: &str| refused(why, -EINVAL);
        let p = &fs.v3d;
        if p.linked != 1 {
            return Err(bad("the fragment shader is not a program linked for the V3D"));
        }
        let bytes = fs.usc_dw as u64 * 4;
        let code = |off: u32, len: u32| -> Result<u32, Fail> {
            if !off.is_multiple_of(8) || len == 0 || off as u64 + len as u64 > bytes {
                return Err(bad("a program's code lies outside the uploaded code"));
            }
            gpu32(code_gpu + off as u64)
                .ok_or_else(|| bad("the program's code is outside the V3D's 32-bit address space"))
        };
        fn list<'s>(u: *const ShcV3dUniform, n: u32) -> &'s [ShcV3dUniform] {
            if u.is_null() {
                return &[];
            }
            // SAFETY: a linked program's list has `n` entries, alive as long
            // as the program the caller borrows.
            unsafe { core::slice::from_raw_parts(u, n as usize) }
        }
        let vertex = |h: &ShcV3dVs| -> Result<record71::VertexDesc, Fail> {
            Ok(record71::VertexDesc {
                prog: record71::ProgramDesc {
                    code: code(h.code_off, h.code_bytes)?,
                    uniforms: 0,
                    threads: h.threads as u32,
                    single_seg: h.single_seg != 0,
                    propagate_nans: false,
                },
                vpm_input_size: h.vpm_input_size,
                vpm_output_size: h.vpm_output_size,
                /* v3d_compute_vpm_config without a geometry shader, what
                 * v3d_job71 writes (fill71's REF_RECORD_FIXED) */
                min_input_segments: 1,
                min_output_segments: 0,
                uses_vid: h.uses_vid != 0,
                uses_iid: h.uses_iid != 0,
                uses_base_instance: h.uses_biid != 0,
                uses_base_vertex: false,
                uses_draw_index: false,
            })
        };
        let f = &p.fs;
        let desc = record71::DrawDesc {
            fs: record71::FragmentDesc {
                prog: record71::ProgramDesc {
                    code: code(f.code_off, f.code_bytes)?,
                    uniforms: 0,
                    threads: f.threads as u32,
                    single_seg: f.single_seg != 0,
                    propagate_nans: false,
                },
                writes_z: f.writes_z != 0,
                disable_ez: f.disable_ez != 0,
                num_varyings: f.num_inputs,
                uses_center_w: f.uses_center_w != 0,
                uses_pid: f.uses_pid != 0,
                lock_scoreboard_on_first_thrsw: f.lock_scoreboard_on_first_thrsw != 0,
                uses_implicit_point_line_varyings: f.uses_implicit_point_line_varyings != 0,
                sample_rate_shading: false,
            },
            vs: vertex(&p.vs)?,
            cs: vertex(&p.cs)?,
            point_size: p.vs.writes_psiz != 0,
        };
        let info = ProgInfo {
            desc,
            cs_reads: p.cs.vattr_sizes,
            vs_reads: p.vs.vattr_sizes,
            cs_vcm_cache_size: p.cs.vcm_cache_size,
            vs_vcm_cache_size: p.vs.vcm_cache_size,
            separate_segments: p.vs.separate_segments != 0 || p.cs.separate_segments != 0,
            varyings: fill71::VaryingFlags {
                flat: [f.flat_shade_flags, f.flat_shade_flags_hi],
                noperspective: [f.noperspective_flags, f.noperspective_flags_hi],
                centroid: [f.centroid_flags, f.centroid_flags_hi],
            },
            discards: fs.uses_discard != 0,
        };
        let lists = [
            list(f.uniforms, f.num_uniforms),
            list(p.vs.uniforms, p.vs.num_uniforms),
            list(p.cs.uniforms, p.cs.num_uniforms),
        ];
        Ok((info, lists))
    }

    /// Whether a uniform word is a texture word (texuni71's rule: the
    /// sampler unit is in it).
    fn is_texture_word(contents: u32) -> bool {
        matches!(
            contents,
            uniform71::TMU_CONFIG_P0
                | uniform71::TMU_CONFIG_P1
                | uniform71::TEXTURE_WIDTH
                | uniform71::TEXTURE_HEIGHT
                | uniform71::TEXTURE_DEPTH
                | uniform71::TEXTURE_ARRAY_SIZE
        )
    }

    /// One GlesDraw as queue entry `at`: its program, its arrays staged
    /// (the first entry's outside the arena when it cannot take them) and
    /// put in attribute record order, its uniform lists and blocks copied
    /// into the pools. On an error the slot and the pools' tails are
    /// garbage: the caller rolls the counts back.
    ///
    /// # Safety
    /// `d`'s pointers are live (the draw hook's contract).
    unsafe fn stage_entry(
        g: &mut State,
        s: &mut Store,
        at: usize,
        d: &GlesDraw,
        frame: &glue71::Frame71,
        clock: &mut Timer,
    ) -> Result<(), Fail> {
        let q = s.queue[at].write(Queued::of(d));
        if d.index_count == 0 {
            return Ok(()); /* a clear alone */
        }
        // SAFETY: the contract: null or a live linked shader.
        let Some(plain) = (unsafe { d.fs.as_ref() }) else {
            return Ok(()); /* glue71 names it: a draw with no linked program */
        };
        /* the outputs of the RTs with no buffer (GL_NONE draw buffers) are
         * left out: the program's variant without them */
        let variant;
        let (fs, code_gpu) = match glue71::rt_drop(frame, plain.v3d.fs.rt_mask) {
            0 => (plain, d.fs_usc_gpu),
            drop => {
                variant = drop_program(g, d, plain, drop)?;
                (&variant.0, variant.1)
            }
        };
        let (info, raw) = program(code_gpu, fs)?;
        clock.lap(Step::BackRest);
        let lists = [
            copy_list(g, &mut s.lists, raw[0])?,
            copy_list(g, &mut s.lists, raw[1])?,
            copy_list(g, &mut s.lists, raw[2])?,
        ];
        clock.lap(Step::BackUniforms);
        let reads = raw.iter().any(|l| l.iter().any(|w| is_texture_word(w.contents)));
        if d.num_textures != 0 || d.num_vs_textures != 0 || reads {
            q.tex = Some(tex::textures(g, &mut s.lists, &mut s.binds, &mut s.qtex, d, &lists)?);
        }
        clock.lap(Step::BackTextures);
        let v3d = &fs.v3d;
        let list = &d.attribs[..(d.num_attribs as usize).min(d.attribs.len())];
        /* stage what the program reads; an array it does not read is never
         * fetched, so it gets the dummy's address */
        let dummy = g.data.gpu as u32;
        let mut staged = [dummy; 16];
        for (k, a) in list.iter().enumerate() {
            let read = v3d.record_of_location.get(a.vi_reg as usize).is_some_and(|&r| r != SHC_V3D_NO_RECORD);
            if read && !a.cpu.is_null() {
                staged[k] = stage(g, a.cpu, a.cpu_bytes as usize, at == 0)?;
            }
        }
        let by_location = glue71::attrs_inline(d, &staged[..list.len()])?;
        /* attr71's index is the attribute record (the programs'
         * `vattr_sizes` are per record): the location's record, as the 4.2
         * table places them (`record_arrays_and_draw`) */
        q.nattrs = (v3d.num_records as usize).min(attr71::MAX_ATTRS);
        for (loc, a) in by_location.list().iter().enumerate() {
            let rec = v3d.record_of_location.get(loc).copied().unwrap_or(SHC_V3D_NO_RECORD) as usize;
            if a.enabled && rec < q.nattrs {
                q.attrs[rec] = *a;
            }
        }
        /* staged indices (client memory, or the GL core's scratch, u16 or
         * u32): a copy in the data arena for the job's life, aligned at 16
         * bytes (`stage`), a multiple of every index size; backend71 names
         * an index type the packet does not have (REF_INDEX_TYPE) */
        if !d.index_cpu.is_null() {
            let addr = stage(g, d.index_cpu, d.index_bytes as usize, at == 0)?;
            q.indices = Some(glue71::IndexPlace { addr, size: u64::from(d.index_bytes) });
        }
        clock.lap(Step::BackVertex);
        q.prog = Some(Prog { info, lists });
        q.vs_words = copy_words(g, &mut s.words, d.vs_uniform_cpu, d.vs_uniform_dwords)?;
        q.fs_words = copy_words(g, &mut s.words, d.fs_uniform_cpu, d.fs_uniform_dwords)?;
        clock.lap(Step::BackUniforms);
        Ok(())
    }

    /// Where the queue's staging stands, to roll a refused draw back.
    #[derive(Clone, Copy)]
    struct Marks {
        data: usize,
        spills: usize,
        words: usize,
        lists: usize,
        tex: tex::TexMark,
    }

    impl Marks {
        fn of(g: &State) -> Marks {
            Marks { data: g.data_used, spills: g.nspills, words: g.words_used, lists: g.lists_used, tex: g.tex.mark() }
        }

        /// The marks of an empty queue.
        fn empty() -> Marks {
            Marks { data: DUMMY_BYTES, spills: 0, words: 0, lists: 0, tex: tex::TexMark::EMPTY }
        }

        fn restore(self, g: &mut State) {
            g.data_used = self.data.min(g.data_used);
            /* the refused draw's pieces: no job names them */
            free_spills(g, self.spills);
            g.words_used = self.words.min(g.words_used);
            g.lists_used = self.lists.min(g.lists_used);
            g.tex.restore(self.tex);
        }
    }

    /* ---- the queue to fill71's jobs --------------------------------------------------- */

    /// What a fill of the queue gives, over its jobs (the most of each list
    /// over the jobs, and the quads of all of them).
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    struct Tally {
        jobs: usize,
        /// The binning list and the indirect buffer a job needs (uniform
        /// streams, the 32-byte record on a 32-byte boundary, the attribute
        /// records).
        bcl: usize,
        ind: usize,
        /// The stream pool words a job needs.
        streams: usize,
        quads: usize,
        /// The fill's scratch ran out (`fill71::FillEach::Full`).
        full: bool,
        /// The record arena takes each job's textures (P10).
        recs_fit: bool,
    }

    /// One job's draws as [`Tally`] counts them, summed draw by draw.
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    struct JobSum {
        draws: usize,
        ind: usize,
        streams: usize,
        quads: usize,
    }

    impl JobSum {
        /// Count one more draw of the job.
        fn draw(&mut self, d: &fill71::DrawView<'_>) {
            let words = d.fs_uniforms.len() + d.vs_uniforms.len() + d.cs_uniforms.len();
            self.draws += 1;
            self.ind += 4 * words + 64 + record71::RECORD_SIZE + attr71::RECORD_BYTES * d.num_attrs.max(1);
            self.streams += words;
            self.quads += d.quad.is_some() as usize;
        }
    }

    impl Tally {
        /// Count a job whose draws were summed ([`Tally::job`]'s counts).
        fn close(&mut self, j: &JobSum) {
            self.jobs += 1;
            self.bcl = self.bcl.max(j.draws * BCL_BYTES_PER_DRAW as usize);
            self.ind = self.ind.max(j.ind);
            self.streams = self.streams.max(j.streams);
            self.quads += j.quads;
        }

        /// Count one job's draws: `(uniform list words, attribute records,
        /// a clear quad)` each.
        #[cfg(feature = "host-test")]
        fn job(&mut self, draws: impl Iterator<Item = (usize, usize, bool)>) {
            let (mut n, mut ind, mut streams) = (0, 0, 0);
            for (words, attrs, quad) in draws {
                n += 1;
                ind += 4 * words + 64 + record71::RECORD_SIZE + attr71::RECORD_BYTES * attrs.max(1);
                streams += words;
                self.quads += quad as usize;
            }
            self.jobs += 1;
            self.bcl = self.bcl.max(n * BCL_BYTES_PER_DRAW as usize);
            self.ind = self.ind.max(ind);
            self.streams = self.streams.max(streams);
        }
    }

    /// [`fill`]'s answer for a clear quad before the clear program was
    /// built. Never logged: the caller builds the program and fills again.
    const NEEDS_CLEAR_PROGRAM: &str = "the clear program is not built yet";

    /// The refusal of a clear quad while the clear program is not built.
    fn no_clear_program(g: &State) -> fill71::Refusal {
        let reason = match g.clear_program {
            ClearProgram::NotBuilt => NEEDS_CLEAR_PROGRAM,
            _ => REF_CLEAR_PROGRAM,
        };
        fill71::Refusal { module: "table71", reason: admit71::reason(format_args!("{}", reason)) }
    }

    /// The stand-in for the clear quad's program until it is built: fill71
    /// takes one for every fill, and a job that then holds a quad is refused
    /// ([`no_clear_program`]), so it is never drawn.
    fn stand_in(dummy: u32) -> fill71::Program<'static> {
        let vertex = record71::VertexDesc {
            prog: record71::ProgramDesc { code: dummy, threads: 1, single_seg: true, ..Default::default() },
            vpm_input_size: 1,
            vpm_output_size: 1,
            min_input_segments: 1,
            ..Default::default()
        };
        let mut reads = [0u8; attr71::MAX_ATTRS];
        reads[0] = 4;
        fill71::Program {
            desc: record71::DrawDesc {
                fs: record71::FragmentDesc { prog: vertex.prog, ..Default::default() },
                vs: vertex,
                cs: vertex,
                point_size: false,
            },
            cs_reads: reads,
            vs_reads: reads,
            cs_vcm_cache_size: 1,
            vs_vcm_cache_size: 1,
            separate_segments: false,
            varyings: fill71::VaryingFlags::default(),
            discards: false,
            fs_uniforms: &[],
            vs_uniforms: &[],
            cs_uniforms: &[],
        }
    }

    /// The clear quad's attribute: the dummy here; the flush gives each quad
    /// its own slot (`place_quads`).
    fn quad_attr(dummy: u32) -> attr71::Attr {
        attr71::Attr { enabled: true, components: 4, stride: 16, buffer_addr: dummy, ..attr71::Attr::disabled() }
    }

    /// Copy the built clear program into the store, where the fills read it.
    fn lend_clear_program(g: &State, s: &mut Store) {
        s.quad = match &g.clear_program {
            ClearProgram::Built(b) => Some((b.info, b.lists, b.lens)),
            _ => None,
        };
    }

    /// The texture path's part of the store during one fill (`tex`): the
    /// queue, its textured draws and their bindings and lists, read; one
    /// job's textured draws and its lent TMU tables and records, written.
    struct TexCtx<'s> {
        queue: &'s [Queued],
        qtex: &'s [tex::QTex],
        binds: &'s [tex::QBind],
        lists: &'s [uniform71::Word],
        jtex: &'s mut [u32],
        tl: TexLent71<'s>,
        /// The open job's kept records ([`Store::ktex`], [`Store::ksamplers`]).
        ktex: &'s mut [(u32, ffi71::V3dTex71State)],
        ksamplers: &'s mut [(u32, ffi71::V3dTex71Sampler)],
    }

    /// fill71's operations of `queue[from..n]` on `frame`, with the clear
    /// quad, handed to `f` with the fill's draw scratch, one job's lent
    /// storage and the texture path's part of the store (the whole
    /// `queue[..n]` in it). The programs and operations are written into
    /// the store's scratch and dropped after `f`. A glue71 refusal of an
    /// entry is the result.
    fn with_ops<R>(
        s: &mut Store,
        frame: &glue71::Frame71,
        from: usize,
        n: usize,
        dummy: u32,
        f: impl for<'a> FnOnce(
            &'a [fill71::Op<'a>],
            &fill71::ClearQuad<'a>,
            &mut [fill71::DrawView<'a>],
            &mut backend71::Lent71<'_>,
            &mut TexCtx<'_>,
        ) -> R,
    ) -> Result<R, fill71::Refusal> {
        let Store {
            queue,
            words,
            lists,
            programs,
            ops,
            draws,
            views,
            streams,
            plans,
            layouts,
            quad,
            qtex,
            binds,
            jtex,
            tmus,
            tspans,
            trecs,
            tsamplers,
            ktex,
            ksamplers,
        } = s;
        // SAFETY: the first `n` entries are the queue (and the draw being
        // admitted), written by `stage_entry`.
        let queue = unsafe { written(&queue[..], n) };
        let (words, lists): (&[u32], &[uniform71::Word]) = (&words[..], &lists[..]);
        // SAFETY: the same type with the pools' borrow.
        let pslots = unsafe { relife::<fill71::Program<'static>, fill71::Program<'_>>(&mut programs[..]) };
        for (slot, q) in pslots.iter_mut().zip(queue).skip(from) {
            if let Some(p) = q.prog {
                slot.write(p.info.view(p.lists.map(|l| l.of(lists))));
            }
        }
        let progs: &[MaybeUninit<fill71::Program<'_>>] = pslots;
        // SAFETY: as above, the borrow of the programs.
        let oslots = unsafe { relife::<fill71::Op<'static>, fill71::Op<'_>>(&mut ops[..]) };
        // SAFETY: as above; a draw slot is written by `fill71::lend` before
        // the operation that borrows it, and a `DrawIn` has nothing to drop.
        let mut dslots = unsafe { relife::<fill71::DrawIn<'static>, fill71::DrawIn<'_>>(&mut draws[..]) }.iter_mut();
        let mut nops = 0;
        let mut refusal = None;
        'queue: for (i, q) in queue.iter().enumerate().skip(from) {
            let input = q.prog.map(|_| glue71::DrawInputs {
                // SAFETY: written above for an entry with a program.
                program: unsafe { progs[i].assume_init_ref() },
                attrs: &q.attrs[..q.nattrs],
                vs_words: q.vs_words.of(words),
                fs_words: q.fs_words.of(words),
                dummy_addr: dummy,
                oq_addr: 0,
                indices: q.indices,
            });
            /* a textured draw: its units are the table's to sample (P10),
             * so glue71 runs every check but the "textures" one on it, as
             * `draw_call` does */
            let mut d = q.d;
            if q.tex.is_some() {
                (d.num_textures, d.num_vs_textures) = (0, 0);
            }
            match glue71::ops_inline(&d, frame, input.as_ref()) {
                Ok(o) => {
                    /* each entry lends its own draw slot (QUEUE_CAP slots) */
                    let Some(dslot) = dslots.next() else { break 'queue };
                    for op in o.lend(dslot) {
                        /* a queue of QUEUE_CAP entries has OPS_CAP ops at most */
                        let Some(slot) = oslots.get_mut(nops) else { break 'queue };
                        slot.write(op);
                        nops += 1;
                    }
                }
                Err(r) => {
                    refusal = Some(r);
                    break;
                }
            }
        }
        let result = match refusal {
            Some(r) => Err(r),
            None => {
                let built = quad
                    .as_ref()
                    .map(|(info, l, lens)| info.view([&l[0][..lens[0]], &l[1][..lens[1]], &l[2][..lens[2]]]));
                let program = built.unwrap_or_else(|| stand_in(dummy));
                let cq = fill71::ClearQuad { program: &program, attr: quad_attr(dummy), dummy_addr: dummy };
                // SAFETY: the first `nops` ops were written above; the views,
                // plans and layouts at init (module docs of `Store`).
                let (ops_w, views, plans, layouts) = unsafe {
                    (
                        written(oslots, nops),
                        written_mut(relife::<_, fill71::DrawView<'_>>(&mut views[..]), JOB_DRAWS),
                        written_mut(&mut plans[..], JOB_DRAWS),
                        written_mut(&mut layouts[..], JOB_DRAWS),
                    )
                };
                let mut lent = backend71::Lent71 { pool: &mut streams[..], plans, layouts };
                let mut tc = TexCtx {
                    queue,
                    qtex: &qtex[..],
                    binds: &binds[..],
                    lists,
                    jtex: &mut jtex[..],
                    tl: TexLent71 {
                        tmus: &mut tmus[..],
                        spans: &mut tspans[..],
                        tex: &mut trecs[..],
                        samplers: &mut tsamplers[..],
                    },
                    ktex: &mut ktex[..],
                    ksamplers: &mut ksamplers[..],
                };
                Ok(f(ops_w, &cq, views, &mut lent, &mut tc))
            }
        };
        for o in &mut oslots[..nops] {
            // SAFETY: written above, dropped once (a boxed draw under
            // host-test; nothing to drop in the product build).
            unsafe { o.assume_init_drop() };
        }
        result
    }

    /// The dry run of the whole `queue[..n]` with nothing kept: every entry
    /// mapped, filled and planned again, as each draw's admission was until
    /// [`admit`] kept the fill between draws. For the tests only: what
    /// [`admit`] must give ([`check`]).
    #[cfg(feature = "host-test")]
    fn dry_run_full(
        g: &State,
        s: &mut Store,
        frame: &glue71::Frame71,
        keys: DsKeys,
        n: usize,
    ) -> Result<Tally, fill71::Refusal> {
        let dummy = g.data.gpu as u32;
        let rev = g.table.map_or(record71::BCM2712_D0, |t| t.rev);
        let hist = history(g, frame, keys);
        let fb = frame.framebuffer(g.tile_alloc.gpu as u32);
        lend_clear_program(g, s);
        let built = s.quad.is_some();
        with_ops(s, frame, 0, n, dummy, |ops, quad, views, lent, tc| {
            let mut t = Tally { recs_fit: true, ..Tally::default() };
            let mut drawn = 0;
            let r = fill71::fill_each(&fb, rev, &hist, quad, ops, views, |j| {
                for d in j.draws {
                    if d.is_clear && !built {
                        return Err(no_clear_program(g));
                    }
                    backend71::draw_of_view(d)?;
                }
                /* a textured job: what the flush will plan for it, run dry
                 * (a refusal of backend71tex or texuni71 is the draw's) */
                if tex::job_tex(tc, j.draws, &mut drawn) {
                    t.recs_fit &= tex::dry_job(g, j.draws, lent, tc)?;
                }
                t.job(j.draws.iter().map(|d| {
                    (d.fs_uniforms.len() + d.vs_uniforms.len() + d.cs_uniforms.len(), d.num_attrs, d.quad.is_some())
                }));
                Ok(())
            });
            match r {
                Ok(()) => Ok(t),
                Err(fill71::FillEach::Refused(r)) => Err(r),
                Err(fill71::FillEach::Full { .. }) => Ok(Tally { full: true, ..t }),
            }
        })?
    }

    /// Where the fill of the open frame's queue stands: what [`admit`] keeps
    /// between two draws, so that a new draw is filled, checked and planned
    /// alone. It is the dry run of `queue[..n]` stopped before the fill's
    /// end: fill71's own state ([`fill71::Running`]: the history after the
    /// jobs handed, the open job's clears and plane uses), the jobs handed
    /// as [`Tally`] counts them, and the open job's sums and texture plan.
    #[derive(Clone, Debug)]
    struct Kept {
        /// The queue entries it holds.
        n: usize,
        /// What the fill started from: the history before the queue and the
        /// binner's memory in the framebuffer. A kept state made from other
        /// values is not used ([`kept_for`]).
        hist: fill71::History,
        tile_alloc: u32,
        run: fill71::Running,
        /// The jobs the fill handed (closed by a whole clear behind draws).
        closed: Tally,
        /// The open job: the draws counted so far and their texture plan.
        job: JobSum,
        plan: tex::JobPlan,
    }

    /// The open frame's kept state when it is the fill of `queue[..at]` as
    /// a fill would run now: of that many entries, from the history and the
    /// binner's memory the frame has now. The history of a frame with a
    /// queue moves when the GL core says an object's contents are gone
    /// ([`attachment_gone`] of an object with no kept buffer); the fill then
    /// starts over ([`admit`] without a kept state).
    fn kept_for<'g>(g: &'g State, frame: &glue71::Frame71, keys: DsKeys, at: usize) -> Option<&'g Kept> {
        let k = g.open.as_ref()?.kept.as_ref()?;
        (at != 0 && k.n == at && k.tile_alloc == g.tile_alloc.gpu as u32 && k.hist == history(g, frame, keys))
            .then_some(k)
    }

    /// The dry run of `queue[..n]`, the last entry the draw being admitted:
    /// what its jobs need, or the refusal of one of its draws (fill71's,
    /// glue71's, backend71's own, and a clear quad without its program:
    /// [`REF_CLEAR_PROGRAM`]; [`NEEDS_CLEAR_PROGRAM`] while it has not been
    /// built, which the caller answers by building it).
    ///
    /// With `prior` (the fill of `queue[..prior.n]`, [`kept_for`]) only the
    /// entries after it are mapped, filled and planned, on a copy of it;
    /// without, the whole queue from the frame's history. Both are the same
    /// steps over the same values in the same order, so both give what
    /// `fill71::fill_each` over the whole queue gives, with one sink call a
    /// job: an entry `prior` holds was admitted by these steps and passes
    /// them again, and what a later draw's check reads of it is in the kept
    /// state (the job's sums, its records, the stream words used). The
    /// second result is the fill after entry `n - 1`, for the open frame to
    /// keep once the draw is admitted; `None` when the fill's scratch ran
    /// out (the draw is then never admitted as it is).
    fn admit(
        g: &State,
        s: &mut Store,
        frame: &glue71::Frame71,
        keys: DsKeys,
        prior: Option<&Kept>,
        n: usize,
    ) -> Result<(Tally, Option<Kept>), fill71::Refusal> {
        let dummy = g.data.gpu as u32;
        let rev = g.table.map_or(record71::BCM2712_D0, |t| t.rev);
        let hist = history(g, frame, keys);
        let fb = frame.framebuffer(g.tile_alloc.gpu as u32);
        lend_clear_program(g, s);
        let built = s.quad.is_some();
        let from = prior.map_or(0, |k| k.n);
        with_ops(s, frame, from, n, dummy, |ops, quad, views, lent, tc| {
            let mut k = match prior {
                Some(k) => k.clone(),
                None => Kept {
                    n: 0,
                    hist,
                    tile_alloc: fb.tile_alloc,
                    run: fill71::Running::begin(&fb, &hist)?,
                    closed: Tally { recs_fit: true, ..Tally::default() },
                    job: JobSum::default(),
                    plan: tex::JobPlan::NEW,
                },
            };
            let Kept { run, closed, job, plan, .. } = &mut k;
            /* the queue entries a GL draw of this call's operations comes
             * from, in order (`tex::job_tex`'s rule) */
            let queue = tc.queue;
            let mut entries = queue[from..].iter().filter(|q| q.d.index_count != 0 && q.prog.is_some());
            /* the last job, handed at the fill's end, stays open */
            let ending = core::cell::Cell::new(false);
            let mut last = None;
            let filled = {
                let mut sink = |j: &fill71::JobView<'_, '_>| -> Result<(), fill71::Refusal> {
                    /* the job's draws since it was handed last: the ones
                     * this call wrote */
                    let seen = job.draws.min(j.draws.len());
                    for d in &j.draws[seen..] {
                        if d.is_clear && !built {
                            return Err(no_clear_program(g));
                        }
                        backend71::draw_of_view(d)?;
                    }
                    /* what the flush will plan for a textured job (a
                     * refusal of backend71tex or texuni71 is the draw's) */
                    let fit = tex::plan_new(g, plan, j.draws, seen, &mut entries, lent, tc)?;
                    for d in &j.draws[seen..] {
                        job.draw(d);
                    }
                    let mut t = *closed;
                    t.recs_fit &= fit;
                    t.close(job);
                    if ending.get() {
                        last = Some(t);
                    } else {
                        (*closed, *job, *plan) = (t, JobSum::default(), tex::JobPlan::NEW);
                    }
                    Ok(())
                };
                let mut r = Ok(());
                for (i, op) in ops.iter().enumerate() {
                    r = run.step(&fb, rev, quad, i, op, None, views, &mut sink);
                    if r.is_err() {
                        break;
                    }
                }
                if r.is_ok() {
                    ending.set(true);
                    r = run.end(None, views, &mut sink);
                }
                r
            };
            match filled {
                Ok(()) => {
                    let t = last.unwrap_or(*closed);
                    k.n = n;
                    Ok((t, Some(k)))
                }
                Err(fill71::FillEach::Refused(r)) => Err(r),
                Err(fill71::FillEach::Full { .. }) => Ok((Tally { full: true, ..*closed }, None)),
            }
        })?
    }

    /// [`admit`] against the dry run of the whole queue, for the tests
    /// (tests/v3d71_open_job_tally.rs): while it is switched on, every
    /// admission of a draw is also run with nothing kept, by [`admit`] from
    /// the frame's history and by [`dry_run_full`], the dry run as it was
    /// before anything was kept, and what differs is noted.
    ///
    /// With `YAKOGL_V3D71_ADMISSION_CHECK=1` in the environment every
    /// host-test binary compares, switched on or not, and ends at the first
    /// difference with its line on stderr: any other test of the table then
    /// is a sequence of this one.
    #[cfg(feature = "host-test")]
    pub mod check {
        use super::*;
        use std::sync::Mutex;

        /// What the comparisons found since they were switched on.
        #[derive(Clone, Debug, Default)]
        pub struct Found {
            /// The admissions compared.
            pub admissions: u32,
            /// Those that went on from a kept state.
            pub kept: u32,
            /// Those of a draw behind queued ones that had no kept state to
            /// go on from, and filled the whole queue.
            pub whole: u32,
            /// Those that ended in a draw's refusal (the same one in each
            /// run); the answer that has the clear program built is not one.
            pub refused: u32,
            /// What differed, one line a difference.
            pub differences: Vec<String>,
        }

        static ON: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
        static FOUND: Mutex<Option<Found>> = Mutex::new(None);

        /// `YAKOGL_V3D71_ADMISSION_CHECK=1`: compare in every test.
        fn everywhere() -> bool {
            static SET: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
            *SET.get_or_init(|| std::env::var_os("YAKOGL_V3D71_ADMISSION_CHECK").is_some_and(|v| v == "1"))
        }

        /// Switch the comparisons on (and forget what was found) or off.
        pub fn switch(on: bool) {
            *FOUND.lock().unwrap_or_else(|e| e.into_inner()) = on.then(Found::default);
            ON.store(on, Ordering::Relaxed);
        }

        pub fn found() -> Found {
            FOUND.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default()
        }

        /// The kept records of `k`'s open job, as text.
        fn records(s: &Store, k: Option<&Kept>) -> String {
            let (ntex, nsamplers) = k.map_or((0, 0), |k| k.plan.records());
            format!("{:?} {:?}", &s.ktex[..ntex], &s.ksamplers[..nsamplers])
        }

        /// Compare `got`, [`admit`]'s result for `queue[..n]` from `prior`,
        /// with the two runs that keep nothing.
        pub(super) fn compare(
            g: &State,
            s: &mut Store,
            frame: &glue71::Frame71,
            keys: DsKeys,
            prior: Option<&Kept>,
            n: usize,
            got: &Result<(Tally, Option<Kept>), fill71::Refusal>,
        ) {
            if !ON.load(Ordering::Relaxed) && !everywhere() {
                return;
            }
            let mut differences = Vec::new();
            /* the kept state: the same fill from the frame's history */
            let got_records = records(s, got.as_ref().ok().and_then(|g| g.1.as_ref()));
            let again = admit(g, s, frame, keys, None, n);
            let again_records = records(s, again.as_ref().ok().and_then(|g| g.1.as_ref()));
            let (a, b) = (format!("{got:?} {got_records}"), format!("{again:?} {again_records}"));
            if a != b {
                differences.push(format!("queue[..{n}]: kept {a} != from the history {b}"));
            }
            /* the result: the dry run of the whole queue as it was */
            let full = dry_run_full(g, s, frame, keys, n);
            let result = got.as_ref().map(|g| g.0).map_err(Clone::clone);
            if result != full {
                differences.push(format!("queue[..{n}]: admit {result:?} != the whole dry run {full:?}"));
            }
            if everywhere() && !differences.is_empty() {
                eprintln!("yakogl/v3d71: YAKOGL_V3D71_ADMISSION_CHECK: {differences:#?}");
                std::process::abort();
            }
            let mut found = FOUND.lock().unwrap_or_else(|e| e.into_inner());
            let f = found.get_or_insert_with(Found::default);
            f.admissions += 1;
            f.kept += prior.is_some() as u32;
            f.whole += (prior.is_none() && n > 1) as u32;
            let build = |r: &fill71::Refusal| r.module == "table71" && r.reason == NEEDS_CLEAR_PROGRAM;
            f.refused += got.as_ref().is_err_and(|r| !build(r)) as u32;
            f.differences.append(&mut differences);
        }
    }

    /* ---- the programs without the outputs of RTs with no buffer ------------------ */

    /// Give a slot's records and code back; the slot is `NOT_BUILT`.
    fn release_drop_program(p: &mut DropProgram) {
        if p.built {
            crate::shaderc::release_shader(&p.fs);
            crate::shaderc::release_shader(&p.base);
            osal::gpu_free(&mut p.code);
        }
        *p = DropProgram::NOT_BUILT;
    }

    /// The draw's program `fs` built without the outputs of the RTs in
    /// `drop` ([`glue71::rt_drop`]), and the address of its code: the 4.2
    /// table's `f32_rt_program` with the drop key alone. The first draw of a
    /// (program, drop) key asks the compiler and uploads the code; the draws
    /// after it find the slot by the plain program's code address. A slot
    /// given up frees its code through the OSAL, which holds the free until
    /// every job that may fetch it has completed (as the 4.2 table's). `Err`
    /// refuses the draw by name; the compiler's reason is logged once.
    fn drop_program(g: &mut State, d: &GlesDraw, fs: &ShcShader, drop: u8) -> Result<(ShcShader, u64), Fail> {
        const NO_VARIANT: &str = "a variant of the program for the draw's colour targets could not be built";
        let held = |e: &DropProgram| e.built && e.drop == drop && e.base.usc == fs.usc && e.base.usc_dw == fs.usc_dw;
        if let Some(e) = g.drop_programs.iter().find(|e| held(e)) {
            return Ok((e.fs, e.code.gpu));
        }
        // SAFETY: the GL core's vertex shader of the draw's program, live for the draw, or null.
        let vs = unsafe { d.vs.as_ref() }.ok_or_else(|| refused(NO_VARIANT, -ENOTSUP))?;
        let mut log = [0 as core::ffi::c_char; 192];
        let mut v = ShcShader::ZERO;
        let rc = crate::shaderc::online::backend::v3d_rt_variant(vs, fs, 0, drop, false, &mut v, &mut log);
        if rc != 0 {
            glog_once!(
                "yakogl/v3d71: no program without the outputs of render targets {:#x} ({}): {}; its draws are refused",
                drop,
                rc,
                log_text(&log)
            );
            return Err(refused(NO_VARIANT, -ENOTSUP));
        }
        let bytes = v.usc_dw as usize * 4;
        let mut code = OsalGpuMem::ZERO;
        if bytes == 0 || v.usc.is_null() || !alloc(&mut code, bytes) {
            if !code.impl_.is_null() || code.gpu != 0 {
                osal::gpu_free(&mut code);
            }
            crate::shaderc::release_shader(&v);
            glog_once!("yakogl/v3d71: no GPU memory for the code of a program without some render targets");
            return Err(refused(NO_VARIANT, -ENOMEM));
        }
        // SAFETY: the allocation is `bytes` long, and the program's code is
        // `usc_dw` dwords.
        unsafe {
            core::ptr::copy_nonoverlapping(v.usc as *const u8, code.cpu as *mut u8, bytes);
            osal::cache_flush(code.cpu, bytes);
        }
        let i = match g.drop_programs.iter().position(|e| !e.built) {
            Some(i) => i,
            None => {
                /* the oldest slot */
                let i = g.drop_programs_next;
                g.drop_programs_next = (i + 1) % DROP_PROGRAMS;
                release_drop_program(&mut g.drop_programs[i]);
                i
            }
        };
        /* the slot's reference to the plain program: its code address stays
         * its own while the slot names it */
        crate::shaderc::retain_shader(fs);
        g.drop_programs[i] = DropProgram { built: true, base: *fs, drop, fs: v, code };
        Ok((v, code.gpu))
    }

    /* ---- the clear program ---------------------------------------------------------- */

    /// The text of a compiler log (NUL-terminated in `log`).
    fn log_text(log: &[core::ffi::c_char]) -> &str {
        // SAFETY: c_char and u8 have the same size and alignment.
        let bytes = unsafe { core::slice::from_raw_parts(log.as_ptr().cast::<u8>(), log.len()) };
        let n = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
        core::str::from_utf8(&bytes[..n]).unwrap_or("(the log is not UTF-8)")
    }

    /// Build the clear program and say once what happened: its code size, or
    /// the step that failed and the compiler's own error (the 4.2 table's
    /// `made_clear_program`).
    fn build_clear_program(g: &mut State) {
        let mut log = [0 as core::ffi::c_char; 256];
        g.clear_program = match clear_program(&mut log) {
            Ok(b) => {
                glog!("yakogl/v3d71: clear program built: {} bytes of code", b.fs.usc_dw * 4);
                ClearProgram::Built(b)
            }
            Err(why) => {
                glog!("yakogl/v3d71: clear program did not build: {}: {}", why, log_text(&log));
                ClearProgram::Failed
            }
        };
    }

    /// Compile and link the clear program through the shader back end, as
    /// the GL core compiles an application's, and upload its code: the 4.2
    /// table's `build_clear_program` with its checks and strings (the
    /// colour at fragment dwords 0 to 3, which is where fill71 puts it;
    /// render target 0 and no other; one attribute, the quad's positions).
    fn clear_program(log: &mut [core::ffi::c_char; 256]) -> Result<BuiltClear, &'static str> {
        use core::ffi::c_char;
        let be = crate::shaderc::backend().ok_or("no shader back end")?;
        let (compile, link) = match (be.compile, be.link) {
            (Some(c), Some(l)) => (c, l),
            _ => return Err("the shader back end cannot compile and link"),
        };
        let (mut vs, mut fs) = (ShcShader::ZERO, ShcShader::ZERO);
        // SAFETY: NUL-terminated sources, live out-parameters, a log of the
        // size given.
        let rc = unsafe {
            compile(SHC_STAGE_VERTEX, CLEAR_VS.as_ptr() as *const c_char, &mut vs, log.as_mut_ptr(), log.len())
        };
        if rc != 0 {
            return Err("the vertex shader did not compile");
        }
        // SAFETY: as above.
        let rc = unsafe {
            compile(SHC_STAGE_FRAGMENT, CLEAR_FS.as_ptr() as *const c_char, &mut fs, log.as_mut_ptr(), log.len())
        };
        if rc != 0 {
            crate::shaderc::release_shader(&vs);
            return Err("the fragment shader did not compile");
        }
        // SAFETY: two compiled shaders; `fs` becomes the linked program.
        let rc = unsafe { link(&vs, &mut fs, log.as_mut_ptr(), log.len()) };
        crate::shaderc::release_shader(&vs);
        if rc == 0 {
            log[0] = 0; /* what fails below is ours, not the compiler's */
        }
        let give_back = |fs: &ShcShader| crate::shaderc::release_shader(fs);
        if rc != 0 || fs.v3d.linked != 1 {
            give_back(&fs);
            return Err("the program did not link");
        }
        let placed =
            fs.uniform_table().iter().enumerate().any(|(k, u)| {
                crate::shaderc::uniform_row_name(&fs, k) == b"u_color" && u.dword_off == 0 && u.dwords == 4
            });
        if !placed {
            give_back(&fs);
            return Err("a colour uniform is not at its four dwords of the fragment block");
        }
        if fs.v3d.fs.rt_mask != 1 {
            give_back(&fs);
            return Err("the program does not write exactly the colour targets of the clear");
        }
        /* the quad's one array is attribute record 0 (fill71's ClearQuad) */
        if fs.v3d.num_records != 1 || !fs.v3d.record_of_location.contains(&0) {
            give_back(&fs);
            return Err("the program does not read exactly one attribute");
        }
        let bytes = fs.usc_dw as usize * 4;
        let mut code = OsalGpuMem::ZERO;
        if bytes == 0 || fs.usc.is_null() || !alloc(&mut code, bytes) {
            if !code.impl_.is_null() || code.gpu != 0 {
                osal::gpu_free(&mut code);
            }
            give_back(&fs);
            return Err("no GPU memory for its code");
        }
        // SAFETY: the allocation is `bytes` long, and the program's code is
        // `usc_dw` dwords.
        unsafe {
            core::ptr::copy_nonoverlapping(fs.usc as *const u8, code.cpu as *mut u8, bytes);
            osal::cache_flush(code.cpu, bytes);
        }
        let kept = match program(code.gpu, &fs) {
            Ok((info, raw)) if raw.iter().all(|l| l.len() <= CLEAR_LIST) => {
                let mut lists = [[uniform71::Word { contents: 0, data: 0 }; CLEAR_LIST]; 3];
                for (out, l) in lists.iter_mut().zip(raw) {
                    for (o, w) in out.iter_mut().zip(l) {
                        *o = uniform71::Word { contents: w.contents, data: w.data };
                    }
                }
                Ok((info, lists, raw.map(|l| l.len())))
            }
            Ok(_) => Err("its uniform lists are longer than the table keeps"),
            Err(_) => Err("the linked program's code table is malformed"),
        };
        match kept {
            Ok((info, lists, lens)) => Ok(BuiltClear { info, lists, lens, fs, code }),
            Err(why) => {
                give_back(&fs);
                osal::gpu_free(&mut code);
                Err(why)
            }
        }
    }

    /// The binner's memory for a `w` x `h` frame of `tile` pixels a tile:
    /// what `v3d_job71_alloc_sizes` can ask for any job on it.
    fn tile_memory(g: &mut State, w: u32, h: u32, tile: (u32, u32)) -> i32 {
        let tiles = u64::from(w.div_ceil(tile.0.max(1))) * u64::from(h.div_ceil(tile.1.max(1)));
        let page = u64::from(backend71::PAGE_SIZE);
        let alloc = ((tiles * TILE_ALLOC_INITIAL_BLOCK).next_multiple_of(4096) + 8192 + TILE_ALLOC_POOL_CAP)
            .next_multiple_of(page) as usize;
        let state = (tiles * 256).next_multiple_of(4096) as usize;
        if g.tile_alloc.size >= alloc && g.tile_state.size >= state {
            return 0;
        }
        /* the job in flight bins into the buffers being replaced */
        let rc = wait_in_flight(g);
        if rc < 0 {
            return rc;
        }
        for (mem, bytes) in [(&mut g.tile_alloc, alloc), (&mut g.tile_state, state)] {
            if mem.size >= bytes {
                continue;
            }
            osal::gpu_free(mem);
            if !alloc_mem(mem, bytes) {
                glog!("yakogl/v3d71: out of GPU memory for the binner's buffers ({} bytes)", bytes);
                return -ENOMEM;
            }
        }
        0
    }

    fn alloc_mem(mem: &mut OsalGpuMem, bytes: usize) -> bool {
        *mem = OsalGpuMem::ZERO;
        alloc(mem, bytes)
    }

    /* ---- flush ------------------------------------------------------------------------- */

    /// A list's CPU mapping.
    ///
    /// # Safety
    /// `m` is a live allocation with a CPU mapping, not aliased while the
    /// slice is.
    unsafe fn list<'m>(m: &OsalGpuMem) -> (&'m mut [u8], u32) {
        // SAFETY: the caller's contract.
        (unsafe { core::slice::from_raw_parts_mut(m.cpu as *mut u8, m.size) }, m.gpu as u32)
    }

    /// Write each clear quad's vertices into the data arena and point the
    /// quad's attribute record at them. False: the arena is full (the dry
    /// run counted the quads, so it is not).
    fn place_quads(g: &mut State, draws: &mut [fill71::DrawView<'_>]) -> bool {
        for d in draws {
            let Some(q) = d.quad else { continue };
            let Ok(at) = stage(g, q.as_ptr() as *const c_void, QUAD_BYTES, false) else {
                return false;
            };
            if d.num_attrs == 0 {
                return false;
            }
            d.attrs[0].address = at;
        }
        true
    }

    /// Submit one assembled job (the binner's `(tile_alloc_size,
    /// tile_state_size)`, the lists' bytes `used`, the record arena's
    /// `recs_used`) and note what it leaves: 0, or why it was not submitted.
    fn submit_job(
        g: &mut State,
        built: (u32, u32),
        used: [usize; 3],
        recs_used: usize,
        frame: &glue71::Frame71,
        keys: DsKeys,
        after: &fill71::History,
    ) -> i32 {
        let (tile_alloc_size, tile_state_size) = built;
        if tile_alloc_size as usize > g.tile_alloc.size || tile_state_size as usize > g.tile_state.size {
            glog!(
                "yakogl/v3d71: flush: the job bins into {} + {} bytes, the buffers hold {} + {}: not submitted",
                tile_alloc_size,
                tile_state_size,
                g.tile_alloc.size,
                g.tile_state.size
            );
            return -ENOMEM;
        }
        // SAFETY: the bytes written are inside the CPU mappings.
        unsafe {
            osal::cache_flush(g.bcl.cpu, used[0]);
            osal::cache_flush(g.rcl.cpu, used[1]);
            osal::cache_flush(g.ind.cpu, used[2]);
            osal::cache_flush(g.data.cpu, g.data_used);
            osal::cache_flush(g.recs.cpu, recs_used);
        }
        let kick = V3dKick {
            magic: V3D_KICK_MAGIC,
            bcl_start: g.bcl.gpu as u32,
            bcl_end: g.bcl.gpu as u32 + used[0] as u32,
            rcl_start: g.rcl.gpu as u32,
            rcl_end: g.rcl.gpu as u32 + used[1] as u32,
            tile_alloc: g.tile_alloc.gpu as u32,
            tile_alloc_size,
            tile_state: g.tile_state.gpu as u32,
            tile_state_size,
            pad: 0,
        };
        let Some(submit) = osal::ops().and_then(|o| o.submit) else {
            return -ENODEV;
        };
        // SAFETY: `kick` is a live V3dKick of the size passed.
        let fence = unsafe { submit(&kick as *const V3dKick as *const c_void, core::mem::size_of::<V3dKick>()) };
        if fence < 0 {
            glog!("yakogl/v3d71: submit failed ({})", fence);
            return -EIO;
        }
        g.kicks = kick_order::next(g.kicks);
        g.in_flight = Some(InFlight { kick: g.kicks, fence, alias: core::mem::take(&mut g.open_alias) });
        record_history(g, frame, keys, after);
        0
    }

    /// The flush's queue walked the old way, for the tests only: what the
    /// one walk of [`flush_lent`] must submit, and how often a flush fills
    /// each operation (tests/v3d71_flush_once.rs).
    #[cfg(feature = "host-test")]
    pub mod flush_check {
        use super::*;
        use std::sync::Mutex;

        /// How the flushes run while the check is switched on.
        #[derive(Clone, Copy, Debug, Default, PartialEq)]
        pub struct Mode {
            /// The old route: job k is a fill of the whole queue from its
            /// start, stopped once it is handed, and one more finds the end.
            pub replay: bool,
            /// A whole clear behind queued draws joins the queue, where the
            /// draw path submits the queue first: a flush of several jobs.
            pub join: bool,
        }

        /// One flush: the queue's entries, their fill71 operations, the jobs
        /// handed and the operations filled for them.
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub struct Flush {
            pub entries: usize,
            pub ops: usize,
            pub jobs: usize,
            pub visits: usize,
        }

        static ON: Mutex<Option<(Mode, Vec<Flush>)>> = Mutex::new(None);

        fn on<R>(f: impl FnOnce(&mut Option<(Mode, Vec<Flush>)>) -> R) -> R {
            f(&mut ON.lock().unwrap_or_else(|e| e.into_inner()))
        }

        /// Switch the check on in `mode` (and forget the flushes), or off.
        pub fn switch(mode: Option<Mode>) {
            on(|o| *o = mode.map(|m| (m, Vec::new())));
        }

        /// The flushes since the check was switched on.
        pub fn flushes() -> Vec<Flush> {
            on(|o| o.as_ref().map_or_else(Vec::new, |o| o.1.clone()))
        }

        fn mode() -> Mode {
            on(|o| o.as_ref().map_or_else(Mode::default, |o| o.0))
        }

        pub(super) fn joins() -> bool {
            mode().join
        }

        /// The flush running, noted when it ends.
        pub(super) struct Running {
            replay: bool,
            before: usize,
            flush: Flush,
        }

        impl Running {
            pub(super) fn begin(entries: usize, ops: usize) -> Running {
                let flush = Flush { entries, ops, jobs: 0, visits: 0 };
                Running { replay: mode().replay, before: fill71::visits(), flush }
            }

            /// `walk`'s next job, or the old route's.
            #[allow(clippy::too_many_arguments)]
            pub(super) fn next_job<'a>(
                &mut self,
                walk: &mut fill71::Walk,
                hist: &fill71::History,
                fb: &fill71::Framebuffer<'_>,
                rev: record71::Revision,
                quad: &fill71::ClearQuad<'a>,
                ops: &'a [fill71::Op<'a>],
                views: &mut [fill71::DrawView<'a>],
            ) -> Result<Option<fill71::ClosedJob>, fill71::FillEach> {
                let job = if self.replay {
                    let (mut seen, mut got) = (0, None);
                    let r = fill71::fill_each(fb, rev, hist, quad, ops, views, |j| {
                        if seen < self.flush.jobs {
                            seen += 1;
                            return Ok(());
                        }
                        let (target, clear, after) = (j.target, j.clear, j.after);
                        got = Some(fill71::ClosedJob { target, clear, after, draws: j.draws.len() });
                        Err(fill71::Refusal { module: "flush_check", reason: admit71::reason(format_args!("")) })
                    });
                    if got.is_none() {
                        r?;
                    }
                    got
                } else {
                    walk.next_job(fb, rev, quad, ops, views)?
                };
                self.flush.jobs += job.is_some() as usize;
                Ok(job)
            }
        }

        impl Drop for Running {
            fn drop(&mut self) {
                self.flush.visits = fill71::visits() - self.before;
                on(|o| o.iter_mut().for_each(|o| o.1.push(self.flush)));
            }
        }
    }

    /// Fill, build and submit `queue[..n]` of the open frame: one walk over
    /// the queue (`fill71::Walk`), each job through
    /// `backend71::assemble_view` as it closes (a job with a textured draw:
    /// `backend71tex::assemble_view_tex`) in the store's lent storage. 0, or
    /// the error of a job that was not submitted.
    fn flush_lent(g: &mut State, s: &mut Store, frame: &glue71::Frame71, keys: DsKeys, n: usize) -> i32 {
        let Some(table) = g.table else {
            return -ENODEV;
        };
        let dummy = g.data.gpu as u32;
        /* the walk starts from the history before the flush and carries it
         * from job to job; the submits move g's */
        let hist = history(g, frame, keys);
        /* a flush never moves the binner's memory (`tile_memory` is a draw's) */
        let fb = frame.framebuffer(g.tile_alloc.gpu as u32);
        lend_clear_program(g, s);
        let r = with_ops(s, frame, 0, n, dummy, |ops, quad, views, lent, tc| {
            let mut rc = 0;
            /* the GL draws of the jobs before (their textured draws) */
            let mut drawn = 0usize;
            let mut walk = fill71::Walk::begin(&fb, &hist)?;
            #[cfg(feature = "host-test")]
            let mut check = flush_check::Running::begin(n, ops.len());
            /* a job's draws are the first slots of `views`, the quads are
             * placed in them, and the next job's are written over them */
            loop {
                #[cfg(not(feature = "host-test"))]
                let next = walk.next_job(&fb, table.rev, quad, ops, views);
                #[cfg(feature = "host-test")]
                let next = check.next_job(&mut walk, &hist, &fb, table.rev, quad, ops, views);
                let fill71::ClosedJob { target, clear, after, draws: nd } = match next {
                    Ok(Some(j)) => j,
                    Ok(None) => break,
                    /* the dry run admitted every draw of it */
                    Err(fill71::FillEach::Refused(r)) => return Err(r),
                    Err(fill71::FillEach::Full { .. }) => {
                        glog!("yakogl/v3d71: flush: the queued draws do not fit the fill's scratch: not submitted");
                        return Ok(-EIO);
                    }
                };
                /* one arena set: the job in flight reads the lists */
                let waited = wait_in_flight(g);
                if waited < 0 {
                    rc = waited;
                }
                let draws = &mut views[..nd];
                if !place_quads(g, draws) {
                    glog!("yakogl/v3d71: flush: the clear quads do not fit the job's data arena: not submitted");
                    return Ok(-ENOMEM);
                }
                let job = fill71::JobView { target, draws: &*draws, clear, after };
                let textured = tex::job_tex(tc, job.draws, &mut drawn);
                let assembled = if textured {
                    /* backend71tex places the records in the record arena and
                     * hands the bindings to the builder */
                    // SAFETY: the four arenas are live, apart, and nothing
                    // else holds their mappings while the builders write them.
                    let mut b = unsafe {
                        CTexBuilder71::new(
                            list(&g.bcl),
                            list(&g.rcl),
                            list(&g.ind),
                            list(&g.recs),
                            backend71::PAGE_SIZE,
                        )
                    };
                    let (qtex, binds, lists, jtex) = (tc.qtex, tc.binds, tc.lists, &*tc.jtex);
                    let tex = |i: usize| tex::draw_tex(qtex, binds, lists, jtex, i);
                    backend71tex::assemble_view_tex(&table, &fb, &job, tex, &mut b, lent, &mut tc.tl).map(|a| {
                        let built = (a.built.tile_alloc_size, a.built.tile_state_size);
                        let used = [List71::Bcl, List71::Rcl, List71::Ind].map(|l| b.list_bytes(l).len());
                        (built, used, b.arena_written().len())
                    })
                } else {
                    // SAFETY: the three arenas are live, apart, and nothing
                    // else holds their mappings while the builder writes them.
                    let mut b =
                        unsafe { CBuilder71::new(list(&g.bcl), list(&g.rcl), list(&g.ind), backend71::PAGE_SIZE) };
                    backend71::assemble_view(&table, &fb, &job, &mut b, lent).map(|a| {
                        let built = (a.built.tile_alloc_size, a.built.tile_state_size);
                        (built, [List71::Bcl, List71::Rcl, List71::Ind].map(|l| b.list_bytes(l).len()), 0)
                    })
                };
                let (built, used, recs_used) = match assembled {
                    Ok(a) => a,
                    Err(r) => {
                        glog!("yakogl/v3d71: flush: the job does not assemble ({}): not submitted", r);
                        return Ok(-EIO);
                    }
                };
                let sub = submit_job(g, built, used, recs_used, frame, keys, &after);
                if sub < 0 {
                    return Ok(sub);
                }
                tex::note_job(g, tc, job.draws.len());
            }
            Ok(rc)
        });
        match r.and_then(|r| r) {
            Ok(rc) => rc,
            Err(r) => {
                glog!("yakogl/v3d71: flush: the queued draws are refused ({}): not submitted", r);
                -EIO
            }
        }
    }

    /// Fill, build and submit the open frame's queue; the frame stays open,
    /// its queue empty. 0, or the error of a job that was not submitted (the
    /// queue is dropped with it: the next draw starts a new one). An entry
    /// past the queue (a draw being admitted) is left as it is.
    fn flush_queue(g: &mut State, s: &mut Store) -> i32 {
        let Some(open) = g.open.as_mut() else {
            return 0;
        };
        let n = core::mem::take(&mut open.queued);
        open.jobs = 0;
        /* the queue ends here, submitted or lost: so does what was kept of
         * its fill */
        open.kept = None;
        let swapped = core::mem::take(&mut open.swapped);
        let (frame, keys) = (open.frame, open.keys);
        let rc = if n == 0 {
            0
        } else {
            job_open_to_osal(false);
            flush_lent(g, s, &frame, keys, n)
        };
        /* the swap's frame is in its jobs (or lost with them): the next
         * frame starts from undefined depth and stencil, whatever the last
         * job stored */
        if swapped {
            for key in [keys.z, keys.s] {
                forget_planes(g, key);
            }
        }
        rc
    }

    /* ---- draw --------------------------------------------------------------------------- */

    /// # Safety
    /// `draw` is null or a valid `GlesDraw` whose pointers are live.
    pub unsafe fn draw(draw: *const GlesDraw) -> i32 {
        let g = g();
        if !g.inited {
            return -ENODEV;
        }
        // SAFETY: the caller's contract.
        let Some(d) = (unsafe { draw.as_ref() }) else {
            return -EINVAL;
        };
        /* the id the GL core stamped this draw's target and buffers with */
        let stamped = kick_order::next(g.kicks);
        /* each part below is a step of draw_steps.rs; draw_call and
         * stage_entry lap their own, and what no lap names is BackRest */
        let mut clock = Timer::start();
        // SAFETY: the caller's contract, passed on.
        let rc = match unsafe { draw_call(g, store(), d, &mut clock) } {
            Ok(()) => 0,
            Err(Fail::Refused(why, errno)) => {
                count_refusal(g, &why);
                errno
            }
            Err(Fail::Full) => {
                count_refusal(g, "the draw's arrays do not fit the job's data arena");
                -ENOMEM
            }
            Err(Fail::Pools) => {
                count_refusal(g, REF_POOLS);
                -ENOMEM
            }
            Err(Fail::Lost(rc)) => rc,
        };
        if g.open.as_ref().is_some_and(|o| o.queued != 0) && !kick_order::is_recording(stamped, g.kicks) {
            /* the draw ended the frame it was stamped for and is in this
             * one: what it uses stays pending until this job has run (the
             * 4.2 table's `open_alias`) */
            g.open_alias = stamped;
        }
        clock.lap(Step::BackRest);
        rc
    }

    /// Before the first draw of an empty queue stages anything: the job in
    /// flight reads the data arena and the pieces staged outside it.
    fn start_queue(g: &mut State) -> Result<(), Fail> {
        let rc = wait_in_flight(g);
        if rc < 0 {
            return Err(Fail::Lost(rc));
        }
        g.data_used = DUMMY_BYTES;
        retire_spills(g);
        (g.words_used, g.lists_used) = (0, 0);
        g.tex.restore(tex::TexMark::EMPTY);
        /* nothing queued, nothing in flight: no draw names a dead copy */
        g.tex.free_dead();
        Ok(())
    }

    /// Whether `d` samples a texture whose rendering kick is still queued
    /// or in flight (`kick_pending`'s rule).
    fn renders_sampled(g: &State, d: &GlesDraw) -> bool {
        let fs = &d.textures[..(d.num_textures as usize).min(d.textures.len())];
        let vs = &d.vs_textures[..(d.num_vs_textures as usize).min(d.vs_textures.len())];
        fs.iter().chain(vs).any(|b| {
            let k = b.target_kick;
            k != 0
                && (kick_order::is_recording(k, g.kicks)
                    || g.in_flight
                        .is_some_and(|f| (kick_order::at_or_before(f.kick, k) || k == f.alias) && !fence_done(f.fence)))
        })
    }

    fn flush_for_draw(g: &mut State, s: &mut Store) -> Result<(), Fail> {
        match flush_queue(g, s) {
            0 => Ok(()),
            rc => Err(Fail::Lost(rc)),
        }
    }

    /// Submit the open frame, close it and wait for the job in flight: a
    /// draw that changes a kept buffer's memory from the CPU. The wait is
    /// inside a draw, so it is [`Step::BackFrame`]'s, where the other back
    /// ends count a submit and the wait for a kick (draw_steps.rs), and not
    /// the depth/stencil step's around it: a timer of its own takes it out.
    fn drain_for_draw(g: &mut State, s: &mut Store) -> Result<(), Fail> {
        let mut clock = Timer::start();
        flush_for_draw(g, s)?;
        g.open = None;
        let rc = wait_in_flight(g);
        clock.lap(Step::BackFrame);
        if rc < 0 {
            return Err(Fail::Lost(rc));
        }
        Ok(())
    }

    fn queued(g: &State) -> usize {
        g.open.as_ref().map_or(0, |o| o.queued)
    }

    /// # Safety
    /// `d`'s pointers are live.
    unsafe fn draw_call(g: &mut State, s: &mut Store, d: &GlesDraw, clock: &mut Timer) -> Result<(), Fail> {
        /* the shared 4.2 decisions, the same strings on both boards */
        if let Some(why) = state::refusal(d) {
            return Err(refused(why, -EINVAL));
        }
        if let Some(why) = state::unsupported(d) {
            return Err(refused(why, -ENOTSUP));
        }
        /* alpha to coverage: the 4.2 table draws it with a fragment-shader
         * variant (backend.rs `a2c_key`); chain71 has no such key yet
         * (link71.rs `A2C_NOT_YET`), so the 7.1 table keeps the refusal the
         * two tables shared, under the same string */
        if d.alpha_to_coverage {
            return Err(refused("alpha-to-coverage is not implemented", -ENOTSUP));
        }
        /* glue71's checks but its "textures" one: the table samples them
         * (P10), glue71::ops_textured runs the rest again with the units */
        let mut probe = *d;
        (probe.num_textures, probe.num_vs_textures) = (0, 0);
        /* depth texels the CPU wrote are seeded below; glue71 names them
         * only for a draw whose depth has no kept image */
        let texels_probe = probe;
        probe.depth_texels = core::ptr::null();
        if let Some(r) = glue71::refusal(&probe) {
            return Err(r.into());
        }
        clock.lap(Step::BackRest);
        /* depth/stencil is kept in a buffer of its own between jobs
         * (`ds_place`), so a later job loads what an earlier one stored */
        let mut frame = glue71::frame(d, glue71::DsPlace::default())?;
        if frame.ds.is_some() {
            let (place, stencil) = ds_place(g, s, d)?;
            frame = glue71::frame(d, place)?;
            /* a stencil object of its own: its kept buffer is the frame's
             * separate stencil surface */
            if let Some(b) = frame.ds.as_mut().filter(|b| b.address != 0) {
                b.stencil_address = stencil;
            }
        }
        let keys = if frame.ds.is_some() { ds_keys(d) } else { DsKeys::NONE };
        /* CPU-written depth texels go into the depth object's kept image;
         * a frame whose depth lives in the tile buffer only cannot take them */
        // SAFETY: the GL core's contract for the draw it hands over.
        if let Some(t) = unsafe { crate::ds_retention::DepthTexels::of(d) }.filter(|_| frame.ds.is_some()) {
            let kept = frame.ds.is_some_and(|b| b.address != 0);
            if !kept || !seed_depth(g, s, keys.z, &t)? {
                if let Some(r) = glue71::refusal(&texels_probe) {
                    return Err(r.into());
                }
            }
        }
        clock.lap(Step::BackDs);
        /* a texture the jobs render into tiled (table71tex's home image):
         * one the draw samples with more levels than it has goes back into
         * its storage, and each colour attachment is given its image, at
         * every draw, so that a switch is another frame below */
        tex::settle_sampled(g, s, d)?;
        tex::home_targets(g, s, d, &mut frame)?;
        /* BackFrame: the frame before submitted and this one opened; the
         * waits for the job in flight (`tile_memory`, `flush_queue`,
         * `start_queue`) are here, where the other back ends count a wait for
         * a kick */
        if g.open.as_ref().is_some_and(|o| o.frame != frame || o.keys != keys) {
            flush_for_draw(g, s)?;
            g.open = None;
        }
        if g.open.is_none() {
            let admitted = backend71::admit_framebuffer(&frame.framebuffer(0))?;
            match tile_memory(g, frame.width, frame.height, admitted.tile) {
                0 => {}
                rc if rc == -ENOMEM => return Err(refused("out of GPU memory for the binner's buffers", -ENOMEM)),
                rc => return Err(Fail::Lost(rc)),
            }
            g.open = Some(Open { frame, keys, queued: 0, jobs: 0, swapped: false, kept: None });
        }
        if queued(g) >= g.draws_per_job {
            flush_for_draw(g, s)?;
        }
        /* a texture a job still renders into is copied from its storage
         * once that job has run */
        if renders_sampled(g, d) {
            flush_for_draw(g, s)?;
        }
        if queued(g) == 0 {
            start_queue(g)?;
        }

        clock.lap(Step::BackFrame);

        /* the entry is written into the queue's next slot and counted only
         * once it is admitted */
        let mark = Marks::of(g);
        let mut at = queued(g);
        // SAFETY: the caller's contract.
        let staged = match unsafe { stage_entry(g, s, at, d, &frame, clock) } {
            Err(Fail::Full | Fail::Pools) if at != 0 => {
                /* the open frame's arrays or uniforms fill the arena or the
                 * pools: submit it and stage this draw into empty ones */
                mark.restore(g);
                flush_for_draw(g, s)?;
                start_queue(g)?;
                at = 0;
                /* the submit and its wait, not the next staging step's */
                clock.lap(Step::BackFrame);
                // SAFETY: as above.
                unsafe { stage_entry(g, s, 0, d, &frame, clock) }
            }
            r => r,
        };
        if let Err(e) = staged {
            mark.restore(g);
            return Err(e);
        }
        tex::touch_own_targets(g, d);
        let mark = if at == 0 { Marks::empty() } else { mark };

        /* the dry run: the refusal is this call's, the queue is untouched.
         * Only this entry is filled: the frame keeps the fill of the queue
         * before it (`admit`) */
        let mut tries = 0;
        let (jobs, kept) = loop {
            let prior = kept_for(g, &frame, keys, at);
            let run = admit(g, s, &frame, keys, prior, at + 1);
            #[cfg(feature = "host-test")]
            check::compare(g, s, &frame, keys, prior, at + 1, &run);
            let (t, kept) = match run {
                Ok(t) => t,
                Err(r) if r.module == "table71" && r.reason == NEEDS_CLEAR_PROGRAM => {
                    /* the first clear quad: build its program, fill again */
                    build_clear_program(g);
                    continue;
                }
                Err(r) => {
                    mark.restore(g);
                    return Err(r.into());
                }
            };
            /* the flush writes each quad's vertices after the arrays */
            let data = g.data_used.next_multiple_of(16) + t.quads * QUAD_BYTES;
            let lists_fit = t.bcl + BCL_FIXED as usize <= g.bcl.size
                && t.ind + IND_FIXED as usize <= g.ind.size
                && data <= DATA_BYTES
                && t.recs_fit;
            let pools_fit = !t.full && t.streams <= STREAM_POOL;
            let fits = lists_fit && pools_fit;
            /* a job more than the queue alone: a whole clear after queued
             * draws opens a job. The queue goes first, so that the kick
             * after this call holds the draw. The same when the lists or
             * the pools cannot take the draw with the queue. */
            let open_jobs = g.open.as_ref().map_or(0, |o| o.jobs);
            let opens_job = t.jobs > open_jobs.max(1);
            #[cfg(feature = "host-test")]
            let opens_job = opens_job && !flush_check::joins();
            let split = at != 0 && (opens_job || !fits);
            if split && tries == 0 {
                tries = 1;
                /* the dry run so far, then the submit (and its wait) */
                clock.lap(Step::BackEmit);
                flush_for_draw(g, s)?;
                clock.lap(Step::BackFrame);
                /* the entry becomes the queue's first; its staging stays
                 * where it is, past what the flushed queue used */
                s.queue[0] = s.queue[at];
                at = 0;
                continue;
            }
            if !fits {
                mark.restore(g);
                return Err(if pools_fit {
                    refused("the draw does not fit an empty job's control lists", -ENOMEM)
                } else {
                    Fail::Pools
                });
            }
            break (t.jobs, kept);
        };
        /* the dry run: the job's state and commands, planned */
        clock.lap(Step::BackEmit);
        if jobs == 0 {
            /* nothing to do (a clear every mask drops) */
            mark.restore(g);
            return Ok(());
        }
        if at == 0 {
            job_open_to_osal(true);
        }
        /* the draw is in the queue: a VS that writes gl_PointSize is counted,
         * as the 4.2 table counts the draw its builder took */
        // SAFETY: `stage_entry` wrote the entry at `at`.
        if unsafe { s.queue[at].assume_init_ref() }.prog.is_some_and(|p| p.info.desc.point_size) {
            PSIZ_DRAWS.fetch_add(1, Ordering::Relaxed);
        }
        let open = g.open.as_mut().expect("opened above");
        open.queued = at + 1;
        open.jobs = jobs;
        open.kept = kept;
        Ok(())
    }

    /* ---- the other hooks ------------------------------------------------------------------ */

    pub fn flush() -> i32 {
        let g = g();
        if !g.inited {
            return -ENODEV;
        }
        flush_queue(g, store())
    }

    pub fn finish() -> i32 {
        let g = g();
        if !g.inited {
            return -ENODEV;
        }
        let rc = flush_queue(g, store());
        let waited = wait_in_flight(g);
        if waited == 0 && queued(g) == 0 {
            g.tex.free_dead();
            retire_spills(g);
        }
        if rc < 0 {
            rc
        } else {
            waited
        }
    }

    /// One job is outstanding at most, and it is the last submitted.
    pub fn finish_previous() -> i32 {
        if g().inited {
            0
        } else {
            -ENODEV
        }
    }

    pub fn kick_id() -> u32 {
        kick_order::next(g().kicks)
    }

    /// Count on from `last` as the last kick submitted, for a test
    /// ([`super::set_last_kick`]).
    #[cfg(feature = "host-test")]
    pub fn set_last_kick(last: u32) {
        let g = g();
        assert!(queued(g) == 0 && g.in_flight.is_none(), "a job is open or outstanding");
        g.kicks = last;
    }

    pub fn kick_pending(kick_id: u32) -> bool {
        let g = g();
        kick_id != 0
            && (kick_order::is_recording(kick_id, g.kicks)
                || (queued(g) != 0 && kick_id == g.open_alias)
                || g.in_flight.is_some_and(|f| {
                    (kick_order::at_or_before(f.kick, kick_id) || kick_id == f.alias) && !fence_done(f.fence)
                }))
    }

    /// The jobs that keep `kick_pending(kick_id)` true, waited for: the
    /// open job (submitted first) when it is that kick or answers to it,
    /// the job in flight when it is that kick or answers to it, nothing for
    /// an older kick (the one job outstanding is the last submitted). A
    /// window swap waits this way for its previous frame's last job; the job
    /// in flight is then its own frame's, newer, and is not waited for.
    pub fn wait_kick(kick_id: u32) -> i32 {
        let g = g();
        if !g.inited {
            return -ENODEV;
        }
        if kick_id == 0 {
            return 0;
        }
        if kick_order::is_recording(kick_id, g.kicks) || (queued(g) != 0 && kick_id == g.open_alias) {
            let rc = flush_queue(g, store());
            let waited = wait_in_flight(g);
            if waited == 0 {
                retire_spills(g);
            }
            return if rc < 0 { rc } else { waited };
        }
        if g.in_flight.is_some_and(|f| kick_order::at_or_before(f.kick, kick_id) || f.alias == kick_id) {
            let waited = wait_in_flight(g);
            if waited == 0 {
                retire_spills(g);
            }
            waited
        } else {
            0
        }
    }

    pub fn counters() -> (u32, u32) {
        let g = g();
        (g.kicks, g.waits)
    }

    /* ---- textures (P10) ---------------------------------------------------------------- */

    /// The texture path: table71tex's copies, texglue71's and texfill71's
    /// records and backend71tex's assembly (module docs, "Textures and mip
    /// chains"), core-only as the rest of the recording path: the bindings
    /// in [`Store::binds`], each textured draw's in [`Store::qtex`], and a
    /// textured job assembled in the store's lent storage
    /// (`backend71tex::assemble_view_tex`).
    mod tex {
        use super::*;
        use crate::backend::{GlesTextureBind, GLES_MAX_TEX_BINDS, GLES_MAX_VS_TEX_BINDS};
        #[cfg(feature = "host-test")]
        use crate::v3d::table71tex::CopyInfo;
        use crate::v3d::table71tex::{self, Textures};
        use crate::v3d::texuni71;
        use backend71tex::{DrawTexOf, Lists71, TexBinding71};

        /// A job's draw slot with no textured draw ([`Store::jtex`]).
        pub(super) const NO_TEX: u32 = u32::MAX;
        /// The copies one draw binds at most, both stages: the copies a new
        /// one must not evict (`Textures::bind`'s `pinned`).
        const DRAW_UNITS: usize = GLES_MAX_TEX_BINDS + GLES_MAX_VS_TEX_BINDS;

        /// One sampler binding of a queued draw: the unit its program reads,
        /// the copy it samples and the two records' values (texfill71's,
        /// without the composition's layout).
        #[derive(Clone, Copy)]
        pub(super) struct QBind {
            unit: u32,
            /// The sampled image's GPU address, a copy's or a kept depth
            /// image's (kept for a test, [`sampled_by`]).
            #[cfg_attr(not(feature = "host-test"), allow(dead_code))]
            gpu: u32,
            state: ffi71::V3dTex71State,
            sampler: ffi71::V3dTex71Sampler,
            base: (u32, u32),
        }

        impl TexBinding71 for QBind {
            fn unit(&self) -> u32 {
                self.unit
            }

            fn state(&self) -> &ffi71::V3dTex71State {
                &self.state
            }

            fn sampler(&self) -> &ffi71::V3dTex71Sampler {
                &self.sampler
            }

            fn base_size(&self) -> (u32, u32) {
                self.base
            }
        }

        /// A queued textured draw: its bindings per stage in [`Store::binds`]
        /// (the vertex stage's serve the coordinate shader too), and its
        /// program's FS, VS and CS lists, texture words included, in the list
        /// pool (the queue's own lists are masked for fill71).
        #[derive(Clone, Copy)]
        pub(super) struct QTex {
            fs: Span,
            vs: Span,
            lists: [Span; 3],
        }

        /// The kicks' sampled copies, for a test ([`sampled_by`]; the last
        /// [`HISTORY`] kicks).
        #[cfg(feature = "host-test")]
        type Sampled = Vec<(u32, Vec<u32>)>;
        #[cfg(not(feature = "host-test"))]
        type Sampled = ();
        #[cfg(feature = "host-test")]
        const SAMPLED: Sampled = Vec::new();
        #[cfg(not(feature = "host-test"))]
        const SAMPLED: Sampled = ();

        /// Where the queue's textured draws and bindings stand, to roll a
        /// refused draw back.
        #[derive(Clone, Copy)]
        pub(super) struct TexMark {
            draws: usize,
            binds: usize,
        }

        impl TexMark {
            pub(super) const EMPTY: TexMark = TexMark { draws: 0, binds: 0 };
        }

        pub(super) struct TexState {
            /// The tiled copies the TMU samples.
            textures: Textures,
            /// The queue's textured draws ([`Store::qtex`]) and their
            /// bindings ([`Store::binds`]): the first of each.
            draws: usize,
            binds: usize,
            #[cfg_attr(not(feature = "host-test"), allow(dead_code))]
            sampled: Sampled,
        }

        impl TexState {
            pub(super) const NEW: TexState = TexState { textures: Textures::NEW, draws: 0, binds: 0, sampled: SAMPLED };

            pub(super) fn free_all(&mut self) {
                self.textures.free_all();
            }

            pub(super) fn free_dead(&mut self) {
                self.textures.free_dead();
            }

            pub(super) fn mark(&self) -> TexMark {
                TexMark { draws: self.draws, binds: self.binds }
            }

            /// Forget the textured draws and bindings staged after `m`.
            pub(super) fn restore(&mut self, m: TexMark) {
                self.draws = m.draws.min(self.draws);
                self.binds = m.binds.min(self.binds);
            }
        }

        /// The sampler unit a texture word names (texuni71's rule), or `None`
        /// for a word that is not one.
        fn tex_unit(w: &uniform71::Word) -> Option<u32> {
            match w.contents {
                texuni71::TMU_CONFIG_P0 | texuni71::TMU_CONFIG_P1 => Some(w.data >> 24),
                texuni71::TEXTURE_WIDTH
                | texuni71::TEXTURE_HEIGHT
                | texuni71::TEXTURE_DEPTH
                | texuni71::TEXTURE_ARRAY_SIZE => Some(w.data),
                _ => None,
            }
        }

        /// The copies a draw has bound so far (`Textures::bind`'s `pinned`).
        struct Pinned {
            copies: [usize; DRAW_UNITS],
            n: usize,
        }

        /// Bind one stage's textures: each unit its program reads, in order of
        /// first use, through a copy (`table71tex`), into `binds` after the
        /// bindings staged. A binding nobody reads gets no record. More units
        /// than the slots hold is [`Fail::Pools`] (the queue is submitted
        /// first).
        fn bind_stage(
            g: &mut State,
            binds: &mut [QBind],
            gl: &[GlesTextureBind],
            lists: [&[uniform71::Word]; 2],
            pinned: &mut Pinned,
        ) -> Result<Span, Fail> {
            let t = g.table.ok_or(Fail::Lost(-ENODEV))?;
            let words = || lists.iter().flat_map(|l| l.iter());
            let start = g.tex.binds;
            for unit in words().filter_map(tex_unit) {
                if binds[start..g.tex.binds].iter().any(|b| b.unit == unit) {
                    continue;
                }
                if g.tex.binds >= binds.len() || pinned.n >= DRAW_UNITS {
                    return Err(Fail::Pools);
                }
                /* a unit the GL core passes no binding for samples as an
                 * incomplete texture: the black stand-in (GL ES 2.0 3.7.10).
                 * Nothing bound, or a texture with no image (dEQP
                 * texture.completeness.cube.not_positive_level_0: a 0x0
                 * level 0) comes with no binding and so no type, and the
                 * program may read the unit as a cube. The 7.1 record has
                 * no type field (a cube is six layers a face apart): the
                 * stand-in of six black faces reads (0, 0, 0, 1) through a
                 * 2D, cube, array or 3D look-up alike, where a 2D one of
                 * one layer gave a cube look-up faces past its texel. */
                let none = GlesTextureBind {
                    unit: unit as u8,
                    incomplete: 1,
                    type_: crate::backend::GLES_TEXTYPE_CUBE,
                    layers: 6,
                    ..GlesTextureBind::ZERO
                };
                let b = gl.iter().find(|b| u32::from(b.unit) == unit).unwrap_or(&none);
                let p1 =
                    words().find(|w| w.contents == texuni71::TMU_CONFIG_P1 && w.data >> 24 == unit).map(|w| w.data);
                let (gpu, filled) = if table71tex::samples_depth_image(b) {
                    let filled = table71tex::bind_depth(b, sampled_image(g, b), p1, t.ident.ver, t.ident.iprev)?;
                    (filled.state.base, filled)
                } else {
                    let bound = g.tex.textures.bind(b, &pinned.copies[..pinned.n], p1, t.ident.ver, t.ident.iprev)?;
                    pinned.copies[pinned.n] = bound.copy;
                    pinned.n += 1;
                    (bound.gpu, bound.filled)
                };
                binds[g.tex.binds] = QBind {
                    unit,
                    gpu,
                    state: filled.state,
                    sampler: filled.sampler,
                    base: backend71tex::base_size(&filled),
                };
                g.tex.binds += 1;
            }
            Ok(Span { at: start, len: g.tex.binds - start })
        }

        /// A textured draw's bindings: the program's lists (`spans` in
        /// `lists`) are copied whole after the pool's used part, and masked
        /// where they are for fill71. The index of the draw in `qtex` is the
        /// result.
        pub(super) fn textures(
            g: &mut State,
            lists: &mut [uniform71::Word],
            binds: &mut [QBind],
            qtex: &mut [QTex],
            d: &GlesDraw,
            spans: &[Span; 3],
        ) -> Result<u32, Fail> {
            let index = g.tex.draws;
            if index >= qtex.len() {
                return Err(Fail::Pools);
            }
            let mut own = [Span::EMPTY; 3];
            for (o, sp) in own.iter_mut().zip(spans) {
                let at = g.lists_used;
                if at + sp.len > lists.len() {
                    return Err(Fail::Pools);
                }
                lists.copy_within(sp.at..sp.at + sp.len, at);
                g.lists_used += sp.len;
                *o = Span { at, len: sp.len };
            }
            let fs_gl = &d.textures[..(d.num_textures as usize).min(d.textures.len())];
            let vs_gl = &d.vs_textures[..(d.num_vs_textures as usize).min(d.vs_textures.len())];
            let mut pinned = Pinned { copies: [0; DRAW_UNITS], n: 0 };
            let fs = bind_stage(g, binds, fs_gl, [own[0].of(lists), &[]], &mut pinned)?;
            let vs = bind_stage(g, binds, vs_gl, [own[1].of(lists), own[2].of(lists)], &mut pinned)?;
            for sp in spans {
                backend71tex::mask(&mut lists[sp.at..sp.at + sp.len]);
            }
            qtex[index] = QTex { fs, vs, lists: own };
            g.tex.draws += 1;
            Ok(index as u32)
        }

        /// The bindings of a job's draw `i` as backend71tex takes them
        /// ([`NO_TEX`] in `jtex`: none).
        pub(super) fn draw_tex<'a>(
            qtex: &'a [QTex],
            binds: &'a [QBind],
            lists: &'a [uniform71::Word],
            jtex: &[u32],
            i: usize,
        ) -> DrawTexOf<'a, QBind> {
            let Some(q) = jtex.get(i).filter(|&&t| t != NO_TEX).and_then(|&t| qtex.get(t as usize)) else {
                return DrawTexOf::default();
            };
            let list = |sp: Span| backend71tex::ffi_list(sp.of(lists));
            DrawTexOf {
                fs: q.fs.of(binds),
                vs: q.vs.of(binds),
                lists: Some(Lists71 { fs: list(q.lists[0]), vs: list(q.lists[1]), cs: list(q.lists[2]) }),
            }
        }

        /// The textured draw of each draw of a job into `tc.jtex` ([`NO_TEX`]
        /// for a clear quad and an untextured draw): fill71 gives one draw per
        /// `fill71::Op::Draw`, in order, and each queued GlesDraw with indices
        /// and a program has one. `drawn` counts the GL draws of the jobs
        /// before this one, and this one's. Whether one of them is textured.
        pub(super) fn job_tex(tc: &mut TexCtx<'_>, draws: &[fill71::DrawView<'_>], drawn: &mut usize) -> bool {
            let mut entries = tc.queue.iter().filter(|q| q.d.index_count != 0 && q.prog.is_some()).skip(*drawn);
            let mut any = false;
            for (slot, d) in tc.jtex.iter_mut().zip(draws) {
                *slot = if d.is_clear {
                    NO_TEX
                } else {
                    *drawn += 1;
                    entries.next().and_then(|q| q.tex).unwrap_or(NO_TEX)
                };
                any |= *slot != NO_TEX;
            }
            any
        }

        /// The texture plan of the open job as [`admit`] keeps it between
        /// draws: `plan_views` over the job's draws so far, a draw at a
        /// time (`backend71tex::plan_more`). Every draw is planned when it
        /// arrives, a textured job's or not: [`dry_job`] plans a job only
        /// once it has a textured draw, and then all its draws, so the first
        /// refusal of the plan is kept and is a draw's only while the job
        /// is one [`dry_job`] plans.
        #[derive(Clone, Debug)]
        pub(super) struct JobPlan {
            /// A draw of the job samples a texture.
            textured: bool,
            /// The bindings of the job's textured draws.
            bindings: usize,
            /// The record arena after the draws planned; `None` before the
            /// first.
            arena: Option<backend71tex::Arena71>,
            /// What they placed; its records are the first of
            /// [`Store::ktex`] and [`Store::ksamplers`].
            placed: backend71tex::TexPlan71,
            /// The plan's first refusal; nothing is planned behind it.
            refusal: Option<fill71::Refusal>,
        }

        impl JobPlan {
            pub(super) const NEW: JobPlan = JobPlan {
                textured: false,
                bindings: 0,
                arena: None,
                placed: backend71tex::TexPlan71 { tmus: 0, tex: 0, samplers: 0, words: 0 },
                refusal: None,
            };

            /// The texture and sampler records placed (read by a test).
            #[cfg_attr(not(feature = "host-test"), allow(dead_code))]
            pub(super) fn records(&self) -> (usize, usize) {
                (self.placed.tex, self.placed.samplers)
            }
        }

        /// [`job_tex`] and [`dry_job`] for the draws a job got since it was
        /// handed last, `draws[from..]`, on its kept plan `p`: their textured
        /// draws into `tc.jtex` (`entries`: the queue entries the GL draws
        /// not yet handed come from, in order) and what the flush will plan
        /// for them. A refusal of backend71tex or texuni71 is the draw's.
        /// `Ok(false)`: the job's records do not fit the record arena.
        pub(super) fn plan_new<'e>(
            g: &State,
            p: &mut JobPlan,
            draws: &[fill71::DrawView<'_>],
            from: usize,
            entries: &mut impl Iterator<Item = &'e Queued>,
            lent: &mut backend71::Lent71<'_>,
            tc: &mut TexCtx<'_>,
        ) -> Result<bool, fill71::Refusal> {
            for (slot, d) in tc.jtex.iter_mut().zip(draws).skip(from) {
                *slot = if d.is_clear { NO_TEX } else { entries.next().and_then(|q| q.tex).unwrap_or(NO_TEX) };
                if let Some(q) = tc.qtex.get(*slot as usize) {
                    p.bindings += q.fs.len + q.vs.len;
                }
                p.textured |= *slot != NO_TEX;
            }
            let Some(table) = g.table else { return Ok(true) };
            if p.refusal.is_none() {
                let recs = u32::try_from(g.recs.gpu).unwrap_or(0);
                let ind = u32::try_from(g.ind.gpu).unwrap_or(0);
                let arena = match p.arena {
                    Some(a) => Ok(a),
                    None => backend71tex::Arena71::new(recs, RECS_BYTES as u32),
                };
                let planned = arena.and_then(|mut arena| {
                    let mut placed = p.placed;
                    let (qtex, binds, lists, jtex) = (tc.qtex, tc.binds, tc.lists, &*tc.jtex);
                    let tex = |i: usize| draw_tex(qtex, binds, lists, jtex, i);
                    /* the fill's TMU tables and spans, the kept records */
                    let mut tl = TexLent71 {
                        tmus: &mut *tc.tl.tmus,
                        spans: &mut *tc.tl.spans,
                        tex: &mut *tc.ktex,
                        samplers: &mut *tc.ksamplers,
                    };
                    backend71tex::plan_more(&table, draws, from, tex, ind, &mut arena, lent, &mut tl, &mut placed)?;
                    Ok((arena, placed))
                });
                match planned {
                    Ok((arena, placed)) => (p.arena, p.placed) = (Some(arena), placed),
                    Err(r) => p.refusal = Some(r),
                }
            }
            if !p.textured {
                return Ok(true);
            }
            if p.bindings * RECS_BYTES_PER_BINDING > RECS_BYTES {
                return Ok(false);
            }
            match &p.refusal {
                Some(r) => Err(r.clone()),
                None => Ok(true),
            }
        }

        /// What the flush will plan for a textured job (`draws`, its textured
        /// draws in `tc.jtex`), run dry: a refusal of backend71tex (texuni71's
        /// words, a binding twice) is the draw's. `Ok(false)`: the job's
        /// records do not fit the record arena. [`dry_run_full`]'s, so a
        /// test's only (it is compiled in every build, as the rest of this
        /// module: tests/v3d71_table_tex_product.rs); the draw path plans a
        /// draw at a time ([`plan_new`]).
        #[cfg_attr(not(feature = "host-test"), allow(dead_code))]
        pub(super) fn dry_job(
            g: &State,
            draws: &[fill71::DrawView<'_>],
            lent: &mut backend71::Lent71<'_>,
            tc: &mut TexCtx<'_>,
        ) -> Result<bool, fill71::Refusal> {
            let Some(table) = g.table else { return Ok(true) };
            let (qtex, binds, lists, jtex) = (tc.qtex, tc.binds, tc.lists, &*tc.jtex);
            let n: usize =
                jtex[..draws.len()].iter().filter_map(|&t| qtex.get(t as usize)).map(|q| q.fs.len + q.vs.len).sum();
            if n * RECS_BYTES_PER_BINDING > RECS_BYTES {
                return Ok(false);
            }
            let recs = u32::try_from(g.recs.gpu).unwrap_or(0);
            let mut arena = backend71tex::Arena71::new(recs, RECS_BYTES as u32)?;
            let tex = |i: usize| draw_tex(qtex, binds, lists, jtex, i);
            let ind = u32::try_from(g.ind.gpu).unwrap_or(0);
            backend71tex::plan_views(&table, draws, tex, ind, &mut arena, lent, &mut tc.tl)?;
            Ok(true)
        }

        /// Note the copies the job just submitted (its first `n` draws)
        /// samples, for a test ([`sampled_by`]).
        #[cfg(feature = "host-test")]
        pub(super) fn note_job(g: &mut State, tc: &TexCtx<'_>, n: usize) {
            let mut copies = Vec::new();
            for &t in tc.jtex[..n].iter().filter(|&&t| t != NO_TEX) {
                let q = &tc.qtex[t as usize];
                copies.extend(q.fs.of(tc.binds).iter().chain(q.vs.of(tc.binds)).map(|b| b.gpu));
            }
            if g.tex.sampled.len() >= HISTORY {
                g.tex.sampled.remove(0);
            }
            g.tex.sampled.push((g.kicks, copies));
        }

        /// Note the copies the job just submitted samples: kept for a test
        /// only.
        #[cfg(not(feature = "host-test"))]
        pub(super) fn note_job(_g: &mut State, _tc: &TexCtx<'_>, _n: usize) {}

        /// The bindings of both stages.
        fn bindings(d: &GlesDraw) -> impl Iterator<Item = &GlesTextureBind> {
            let fs = &d.textures[..(d.num_textures as usize).min(d.textures.len())];
            let vs = &d.vs_textures[..(d.num_vs_textures as usize).min(d.vs_textures.len())];
            fs.iter().chain(vs)
        }

        /// A draw that samples a home image with more levels than it has:
        /// the queue is submitted and waited for, and the image goes back
        /// into its storage, which the draw's copy is then made from.
        pub(super) fn settle_sampled(g: &mut State, s: &mut Store, d: &GlesDraw) -> Result<(), Fail> {
            if !bindings(d).any(|b| g.tex.textures.home_short(b)) {
                return Ok(());
            }
            drain_for_draw(g, s)?;
            for b in bindings(d) {
                if g.tex.textures.home_short(b) {
                    g.tex.textures.home_relayout(b);
                }
            }
            Ok(())
        }

        /// Give each colour attachment of `d` that has a home image that
        /// image in `frame` (its level 0: address, memory format, height in
        /// UIF blocks), promoting a copy that still holds what the storage
        /// holds (table71tex's module docs). A home image the render
        /// overlaps without being its target's is written back first, and
        /// so is the oldest one when there are `HOME_IMAGES`: both after the
        /// queue is submitted and the job in flight has run.
        pub(super) fn home_targets(
            g: &mut State,
            s: &mut Store,
            d: &GlesDraw,
            frame: &mut glue71::Frame71,
        ) -> Result<(), Fail> {
            use crate::backend::{GLES_MAX_TARGETS, GLES_SURF_RGBA8888};
            use table71tex::{Home, RenderTarget};
            if d.target_gpu == 0 {
                return Ok(());
            }
            let Some((shift, n)) = glue71::draw_buffers(d) else { return Ok(()) };
            /* glue71::frame's attachments: written target k is RT shift + k */
            let mut targets = [None; GLES_MAX_TARGETS];
            let mut keep = [0u64; GLES_MAX_TARGETS];
            for k in 0..n {
                let (gpu, w, h, surf) = if k == 0 {
                    (d.target_gpu, d.target_w, d.target_h, d.target_format)
                } else {
                    let t = &d.targets[k];
                    (t.gpu, t.w, t.h, t.format)
                };
                let c = &frame.colors[shift + k];
                if gpu == 0 || c.address == 0 {
                    continue;
                }
                let stride = c.height_in_ub_or_stride;
                targets[k] = Some(RenderTarget {
                    gpu,
                    bytes: u64::from(stride) * u64::from(h),
                    width: w,
                    height: h,
                    stride,
                    whole: (frame.width, frame.height) == (w, h)
                        && surf == GLES_SURF_RGBA8888
                        && c.gl_format == fill71::GL_RGBA8
                        && d.samples <= 1,
                });
                keep[k] = gpu;
            }
            if targets.iter().flatten().any(|t| g.tex.textures.render_stale(t)) {
                drain_for_draw(g, s)?;
                for t in targets.iter().flatten() {
                    g.tex.textures.render_back(t);
                }
            }
            for (k, t) in targets.iter().enumerate() {
                let Some(t) = t else { continue };
                /* a draw that samples its own target (undefined in GL) is
                 * not the one that makes the copy the target's image */
                let promote = !bindings(d).any(|b| b.base_gpu == t.gpu);
                let mut home = g.tex.textures.render_home(t, promote);
                if home == Home::Full {
                    drain_for_draw(g, s)?;
                    let room = g.tex.textures.evict_home(&keep);
                    home = g.tex.textures.render_home(t, promote && room);
                }
                if let Home::Image(i) = home {
                    let c = &mut frame.colors[shift + k];
                    (c.address, c.memory_format, c.height_in_ub_or_stride) =
                        (i.address, i.memory_format, i.height_in_ub);
                }
            }
            Ok(())
        }

        /// A draw that samples a texture it renders into as raster rows
        /// (undefined in GL): the copy its staging made is behind the
        /// storage once the draw has run, so it is never a later render's
        /// image (`home_targets` marks the copies there were before it).
        pub(super) fn touch_own_targets(g: &mut State, d: &GlesDraw) {
            let n = (d.num_targets.max(1) as usize).min(d.targets.len());
            for b in bindings(d) {
                if b.base_gpu != 0
                    && (b.base_gpu == d.target_gpu || d.targets[1..n].iter().any(|t| t.gpu == b.base_gpu))
                {
                    let _ = g.tex.textures.cpu_touch(b);
                }
            }
        }

        /// The GL core is about to read or write the texels of the 2D
        /// texture `b` on the CPU (`gl::hooks::storage_current`: the readers
        /// of docs/notes/v3d-lazy-raster.md): when the jobs render into its
        /// tiled image, the open frame is submitted if it stores into that
        /// image, the job in flight is waited for, and level 0 goes back into
        /// the storage, which is rendered raster from then on.
        pub fn storage_current(b: &GlesTextureBind) {
            let g = g();
            if !g.inited {
                return;
            }
            if let Some(f) = g.storage_current {
                f(g, b);
            }
        }

        pub(super) fn tiled_storage_current(g: &mut State, b: &GlesTextureBind) {
            if !g.tex.textures.cpu_touch(b) {
                return;
            }
            let mut rc = 0;
            let stores = g.open.as_ref().is_some_and(|o| {
                let addresses = o.frame.colors[..o.frame.n].iter().map(|c| c.address);
                let mut at = [0u32; ffi71::V3D_JOB71_MAX_RTS];
                at.iter_mut().zip(addresses).for_each(|(a, c)| *a = c);
                o.queued != 0 && g.tex.textures.home_among(b, &at)
            });
            if stores {
                rc = flush_queue(g, store());
            }
            let waited = wait_in_flight(g);
            if rc < 0 || waited < 0 {
                glog!("yakogl/v3d71: the job rendering into a texture the CPU reads failed");
            }
            g.tex.textures.cpu_back(b);
        }

        /// glGenerateMipmap (`YakoglBackend::generate_mipmap`): the chain by the
        /// TFU in a copy (1), or 0. The jobs that render into the texture are
        /// submitted and waited for first.
        ///
        /// # Safety
        /// `b` is null or a live binding.
        pub unsafe fn generate_mipmap(b: *const GlesTextureBind, levels: u32) -> i32 {
            let g = g();
            // SAFETY: the caller's contract.
            let (true, Some(b), Some(t)) = (g.inited, unsafe { b.as_ref() }, g.table) else {
                return 0;
            };
            let rc = flush_queue(g, store());
            if rc < 0 || wait_in_flight(g) < 0 {
                return 0;
            }
            g.tex.textures.free_dead();
            g.tex.textures.generate(b, levels, t.ident.ver, t.ident.iprev)
        }

        /// # Safety
        /// `b` is null or a live binding.
        pub unsafe fn return_mipmap_chain(b: *const GlesTextureBind) {
            let g = g();
            // SAFETY: the caller's contract.
            if let (true, Some(b)) = (g.inited, unsafe { b.as_ref() }) {
                g.tex.textures.return_chain(b);
            }
        }

        pub fn texture_released(base: u64, bytes: u64) {
            let g = g();
            if g.inited {
                g.tex.textures.released(base, bytes);
            }
        }

        #[cfg(feature = "host-test")]
        pub fn texture_copies() -> Vec<CopyInfo> {
            g().tex.textures.info()
        }

        #[cfg(feature = "host-test")]
        pub fn tfu_counts() -> (u32, u32) {
            let g = g();
            (g.tex.textures.tfu_jobs, g.tex.textures.tfu_failed)
        }

        #[cfg(feature = "host-test")]
        pub fn sampled_by(kick: u32) -> Option<Vec<u32>> {
            g().tex.sampled.iter().find(|s| s.0 == kick).map(|s| s.1.clone())
        }

        pub fn tiled_targets() -> (u32, u32) {
            let g = g();
            (g.tex.textures.homes_made, g.tex.textures.home_backs)
        }
    }
}

/// Init: the VPM and hub identity checks and the job arenas (`host-test`);
/// nothing in a product build, which records nothing.
pub extern "C" fn v3d71_init() -> i32 {
    rec::init()
}

/// Shutdown: waits for the job in flight and frees what init allocated.
pub extern "C" fn v3d71_shutdown() {
    rec::shutdown();
    INITED.store(false, Ordering::Relaxed);
}

/// The draw (see [`crate::backend::draw`] for the contract): queued on the
/// open frame, or refused by name (module docs).
///
/// # Safety
/// `draw` is null or a valid `GlesDraw` whose pointers are live for the
/// call.
pub unsafe extern "C" fn v3d71_draw(draw: *const GlesDraw) -> i32 {
    // SAFETY: the caller's contract, passed on.
    unsafe { rec::draw(draw) }
}

/// Flush: submit the open frame's jobs; does not wait for them.
pub extern "C" fn v3d71_flush() -> i32 {
    rec::flush()
}

/// Finish: flush, then wait for the job in flight.
pub extern "C" fn v3d71_finish() -> i32 {
    rec::finish()
}

/// Finish the previous frame: at most one job is outstanding and it is the
/// last submitted (the 7.1 OSAL runs one job at a time), so there is none
/// before it to wait for.
pub extern "C" fn v3d71_finish_previous() -> i32 {
    rec::finish_previous()
}

/// The kick being recorded: the open frame's, or the next one's (the jobs
/// submitted + 1). 0, "no kick", before init and in a product build, which
/// submits nothing.
pub extern "C" fn v3d71_kick_id() -> u32 {
    if inited() {
        rec::kick_id()
    } else {
        0
    }
}

/// Whether `kick_id` has still to complete: the kick being recorded, and
/// the job in flight until the OSAL completed it.
pub extern "C" fn v3d71_kick_pending(kick_id: u32) -> bool {
    inited() && rec::kick_pending(kick_id)
}

/// Count on from `last` as the last kick submitted, for a test that crosses
/// the wrap of the counter (tests/v3d_kick_wrap.rs). Every job submitted has
/// been waited for and none is open.
#[cfg(feature = "host-test")]
pub fn set_last_kick(last: u32) {
    rec::set_last_kick(last);
}

/// Wait for `kick_id`: submits it first when it is the open frame.
pub extern "C" fn v3d71_wait_kick(kick_id: u32) -> i32 {
    rec::wait_kick(kick_id)
}

/// glGenerateMipmap through the 7.1 TFU (P10): 1 when the chain was made
/// (`MipChain::Whole`), 0 when the GL core filters on the CPU; always 0 in
/// a product build, which records nothing.
///
/// # Safety
/// `b` is null or a live binding for the call.
pub unsafe extern "C" fn v3d71_generate_mipmap(b: *const GlesTextureBind, levels: u32) -> i32 {
    // SAFETY: the caller's contract, passed on.
    unsafe { rec::generate_mipmap(b, levels) }
}

/// The chain the TFU made goes back into the GL core's storage.
///
/// # Safety
/// `b` is null or a live binding for the call.
pub unsafe extern "C" fn v3d71_return_mipmap_chain(b: *const GlesTextureBind, levels: u32) {
    let _ = levels;
    // SAFETY: the caller's contract, passed on.
    unsafe { rec::return_mipmap_chain(b) };
}

/// Texel storage is released: the copies of it are dropped (once no job
/// can sample them).
pub extern "C" fn v3d71_texture_released(base_gpu: u64, bytes: u64) {
    rec::texture_released(base_gpu, bytes);
}

/// The GL core is about to read or write the texels of the 2D texture `b`
/// on the CPU: level 0 the jobs stored in the texture's tiled image alone
/// goes into its storage first (`rec::tex::storage_current`). Nothing
/// before init.
pub fn storage_current(b: &GlesTextureBind) {
    rec::storage_current(b);
}

/// The GL core says the depth/stencil contents of object `id` are gone: the
/// kept buffer of it is freed and its slot can be used again.
pub extern "C" fn v3d71_attachment_gone(id: u32) {
    rec::attachment_gone(id);
}

/// `eglSwapBuffers` is posting the window surface at `surface_gpu`: its
/// depth and stencil are undefined in the next frame (`rec::surface_swapped`).
pub extern "C" fn v3d71_surface_swapped(surface_gpu: u64) {
    rec::surface_swapped(surface_gpu);
}

/// Write the depth object `id`'s jobs stored into the GL core's R32F
/// texels: 0, or 1 when the table keeps nothing for it (`rec::depth_resolve`).
///
/// # Safety
/// `dst` holds `h` rows of `pitch` floats, `w <= pitch`.
pub unsafe extern "C" fn v3d71_depth_resolve(id: u32, dst: *mut f32, w: u32, h: u32, pitch: u32) -> i32 {
    // SAFETY: the caller's contract, passed on.
    unsafe { rec::depth_resolve(id, dst, w, h, pitch) }
}

/// Will the next draw sample the rendered depth of object `id`, a `w` x `h`
/// depth texture, from the image the table keeps
/// (`gl::hooks::samples_rendered_depth`, `rec::depth_sampled`)?
pub fn depth_sampled(id: u32, w: u32, h: u32) -> bool {
    rec::depth_sampled(id, w, h)
}

/// Depth textures and their rendered depth since init, as the 4.2 table's
/// `v3d_depth_samples` counts them: the bindings sampled from the kept image
/// in place, the CPU resolves that wrote texels, and the bindings refused
/// because the image was not there (`table71tex::REF_DEPTH_ID`).
pub fn depth_samples() -> (u32, u32, u32) {
    rec::depth_samples()
}

/// The kept depth/stencil buffers live (a host test's view).
#[cfg(feature = "host-test")]
pub fn kept_zs() -> usize {
    rec::kept_zs()
}

/// The pieces of draws' arrays staged outside the data arena, live and
/// since init (a host test's view).
#[cfg(feature = "host-test")]
pub fn data_spills() -> (usize, u32) {
    rec::data_spills()
}

/// The tiled copies the table holds (a host test's view).
#[cfg(feature = "host-test")]
pub fn texture_copies() -> Vec<crate::v3d::table71tex::CopyInfo> {
    rec::texture_copies()
}

/// The TFU jobs run and failed since init (a host test's view).
#[cfg(feature = "host-test")]
pub fn tfu_counts() -> (u32, u32) {
    rec::tfu_counts()
}

/// The colour targets rendered into their tiled image and the write-backs
/// of one into its storage, since init (as [`depth_samples`] counts the
/// depth textures).
pub fn tiled_targets() -> (u32, u32) {
    rec::tiled_targets()
}

/// The GPU addresses of the copies and depth images kick `kick` samples (a host test's
/// view; the last 64 kicks).
#[cfg(feature = "host-test")]
pub fn sampled_by(kick: u32) -> Option<Vec<u32>> {
    rec::sampled_by(kick)
}

/// The heaps' bases: 0. The 7.1 OSAL places every allocation in its one
/// carve-out and ignores the base (`src/osal/zephyr_v3d71.c`, `z_gpu_alloc`);
/// a base of 0 also keeps the owner tally from sorting blocks into heaps
/// (`src/core/osal/mod.rs`, `OwnerTally::add`).
pub extern "C" fn v3d71_heap_base(_heap: GlesHeap) -> u64 {
    0
}

/// The jobs submitted and the CPU waits since init.
///
/// # Safety
/// Both pointers are null or writable.
pub unsafe extern "C" fn v3d71_counters(kicks: *mut u32, waits: *mut u32) {
    let (k, w) = if inited() { rec::counters() } else { (0, 0) };
    // SAFETY: the caller's contract.
    unsafe {
        if let Some(p) = kicks.as_mut() {
            *p = k;
        }
        if let Some(p) = waits.as_mut() {
            *p = w;
        }
    }
}

/// The V3D 7.1 table (`g_backend` on a `gpu-v3d71` build).
#[no_mangle]
pub static yakogl_backend_v3d71: YakoglBackend = YakoglBackend {
    name: NAME.as_ptr(),
    /* fill71 takes float records only (REF_FLOAT_ATTRS); the GL core
     * converts the rest, as for 4.2 */
    native_attrib_formats: gles_attribf_bit(GLES_ATTRIBF_FLOAT32)
        /* `stage` copies staged data into the job's data arena */
        | gles_attribf_bit(GLES_ATTRIBF_STAGED_ON_HEAP),
    /* rt71 keeps r_b_swap false: the RGBA8 store writes R, G, B, A */
    rt_rgba8888_is_bgra: false,
    /* the texture answers stay the 4.2 table's (section 1): right for P10 */
    mip_level_align: 0,
    compressed_blocks_in_rows: true,
    native_layered_textures: true,
    front_facing_shader_variant: false,
    etc1_decoded_at_upload: true,
    init: Some(v3d71_init),
    shutdown: Some(v3d71_shutdown),
    draw: Some(v3d71_draw),
    flush: Some(v3d71_flush),
    finish: Some(v3d71_finish),
    finish_previous: Some(v3d71_finish_previous),
    kick_id: Some(v3d71_kick_id),
    kick_pending: Some(v3d71_kick_pending),
    heap_base: Some(v3d71_heap_base),
    counters: Some(v3d71_counters),
    texture_released: Some(v3d71_texture_released),
    surface_swapped: Some(v3d71_surface_swapped),
    texture_uploaded: None,
    /* backend71 draws instanced arrays in one draw (Mesa's
     * VERTEX_ARRAY_INSTANCED_PRIMS); a divisor is the attribute record's
     * 16-bit Instance Divisor (attr71::MAX_DIVISOR), as the 4.2 table's */
    max_instance_divisor: 0xffff,
    wait_kick: Some(v3d71_wait_kick),
    /* a draw samples a copy made when it was recorded (table71tex) */
    samples_texel_copies: true,
    attachment_gone: Some(v3d71_attachment_gone),
    /* the depth a job stored into a depth texture's kept image goes back
     * into its texels before a draw samples them */
    depth_resolve: Some(v3d71_depth_resolve),
    query_begin: None,
    query_end: None,
    query_result: None,
    generate_mipmap: Some(v3d71_generate_mipmap),
    return_mipmap_chain: Some(v3d71_return_mipmap_chain),
    linear_row_align: 0,
    /* fill71 takes the uniform blocks as host words */
    uniforms_host_only: true,
    ds_write: None,
    stencil_resolve: None,
    max_samples: 0,
    /* the packets' Index type takes 32 bits at 7.1 as at 4.2 (Mesa 26.2.1
     * v3d_packet.xml:562-605 has no version bound on it; v3dx_draw.c:1312,
     * 1324); glue71::prim maps index_size 4 to GL_UNSIGNED_INT and
     * backend71 passes V3D_INDEX_TYPE_32 to v3d_job71.c */
    max_index_size: 4,
};
