// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Raspberry Pi 5's V3D 7.1 table, `yakogl_backend_v3d71`: the build's
//! `g_backend` when `gpu-v3d71` is on (src/backend.rs, `v3d_table`), in
//! place of the 4.2 table `yakogl_backend_v3d` (roadmap stage 5, P9;
//! docs/notes/v3d71-table71.md, docs/notes/v3d71-gl-table.md section 4).
//!
//! # What it records (plan items `table71-draw`, `table71-cases`)
//!
//! The table keeps the **open frame**: one framebuffer (`glue71::Frame71`
//! and the depth/stencil identity `ds_id`) and the GL core's draws and
//! clears on it since the last flush, each as an owned copy (the GlesDraw's
//! value fields, the program's description, the arrays staged into the data
//! arena; the program's uniform lists and the GL uniform blocks copied into
//! the list and word pools). A GlesDraw on another framebuffer ends the open
//! frame first, as the 4.2 table does.
//!
//! * **draw**: the 4.2 table's shared refusals first (`state::refusal`,
//!   `state::unsupported`, called, not copied), then `glue71` maps the
//!   GlesDraw and `fill71::fill_each` runs dry over the queue with the new
//!   operations. A refusal is this call's return value, logged by name once
//!   per cause, and leaves the queue as it was. When the dry run gives a job
//!   more than the queue alone (a whole clear after queued draws), the queue
//!   is flushed first, so `kick_id` after the call names the kick holding
//!   the draw (src/backend.rs, `YakoglBackend::kick_id`).
//! * **flush**: `fill71::fill_each` for real, each job it hands assembled by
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
//!   arena's or the lists' own).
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
//!   `wait_kick`, `finish`).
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
//! * what `backend71` does not assemble (8-bit and 32-bit indices) and
//!   everything `glue71`, `fill71` and their modules refuse;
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
//! Each `GlesDraw::ds_id` gets a D24S8 buffer of its own on its first draw
//! with depth/stencil (`rec::ds_place`, the 4.2 table's `zs_buf` without its
//! lending and reclaiming): UIF without XOR, one level, at a 4 KiB boundary,
//! the size of the depth/stencil attachment (`ds_w` x `ds_h`, else the
//! target's), again at a new size when the id comes back resized (the queue
//! submitted and the job in flight waited for first; the new one holds
//! nothing). glue71 moves D24, S8 and D24S8 through it; zskeep71 decides per
//! job what is loaded and stored (`Combined`), so a job that writes stencil
//! stores it and the next job that tests it loads it. The buffers live until
//! shutdown.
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
//!   is no longer in the shared `state.rs` (src/v3d/tests71/v3d71_refuse67.rs), so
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
//! every `gpu-v3d71` build: src/v3d/mod.rs opens the 7.1 modules and
//! `backend71` to `gpu-v3d71` (docs/notes/v3d71-nostd.md item N8). The
//! texture path stays `host-test`; `backend71tex` is included here with
//! `#[path]` for it. When the texture path leaves `host-test`, the 7.1 image
//! must build its C too (driver/src/v3d/v3d_tex71.c, v3d_tfu71.c and
//! v3d_tiling_mesa.c; the 7.1 list of zephyr/CMakeLists.txt has v3d_job71.c
//! only), as the host rig does (tests/v3d71_table_rig/mod.rs).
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
//! The texture modules are host-test only, and so is this path (`rec::tex`,
//! with owned lists; a queue holding a textured draw fills and flushes
//! through fill71's and backend71's owned forms). Without it a draw that
//! samples a texture is refused by [`REF_NO_TEXTURES`].
//!
//! The hooks the design note leaves `None` in the first cut (depth/stencil
//! resolve and write, queries) are `None` here: the GL core then refuses by
//! name what needs them, or does it on the CPU.

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::backend::*;

#[allow(unused_imports)]
use super::{admit71, attr71, backend71, clearplan71, ffi71, fill71, ident71, record71, rt71, uniform71, zskeep71};
/// backend71tex's siblings (it is included below with `#[path]`).
#[cfg(feature = "host-test")]
#[allow(unused_imports)]
use super::{texfill71, texuni71};

/// The textured job assembly (P10): backend71's, with the sampler bindings.
#[cfg(feature = "host-test")]
#[allow(dead_code)]
#[path = "backend71tex.rs"]
pub(super) mod backend71tex;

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
/// (`OSAL_QUERY_V3D_DRAWS_PER_JOB`). Smaller than the 4.2 table's 1024: every
/// draw runs `fill71::fill` over the queue.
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
/// A draw that samples a texture in a build without the texture path: the
/// texture modules are host-test only (P10).
pub const REF_NO_TEXTURES: &str =
    "V3D 7.1: the table samples no texture in this build (the texture path is host-test only)";

/// The depth/stencil buffers kept between jobs: one per `GlesDraw::ds_id`,
/// as the 4.2 table keeps them (`ZsBuf`, src/v3d/backend.rs), each a D24S8
/// image allocated on the id's first draw. An id that finds no free slot,
/// or no memory, keeps its planes in the tile buffer as before (zskeep71's
/// `TileOnly`, whose read across a kick is the named read-lost refusal).
pub const ZS_BUFS: usize = 16;

static INITED: AtomicBool = AtomicBool::new(false);
/// The draws refused since init (the 4.2 table's `refused`).
static REFUSED: AtomicU32 = AtomicU32::new(0);

/// The draws and clears refused since init.
pub fn refused_draws() -> u32 {
    REFUSED.load(Ordering::Relaxed)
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
    use core::ffi::c_void;
    use core::mem::MaybeUninit;
    use core::sync::atomic::Ordering;

    use super::backend71::{self, CBuilder71, LentBuilder71, List71, Table71};
    use super::{
        BCL_BYTES_PER_DRAW, BCL_FIXED, DATA_BYTES, DEFAULT_DRAWS_PER_JOB, IND_BYTES_PER_DRAW, IND_FIXED, INITED,
        LIST_POOL, QUAD_BYTES, QUEUE_CAP, RCL_BYTES, RECS_BYTES, REFUSAL_PREFIX, REFUSED, REF_CLEAR_PROGRAM, REF_POOLS,
        STREAM_POOL, WORD_POOL, ZS_BUFS,
    };
    use crate::backend::GlesDraw;
    use crate::osal::{
        self, OsalGpuMem, OSAL_MEM_DATA, OSAL_QUERY_V3D_DRAWS_PER_JOB, OSAL_QUERY_V3D_HUB_IDENT,
        OSAL_QUERY_V3D_JOB_OPEN, OSAL_QUERY_V3D_VPM_BYTES,
    };
    use crate::shaderc::{ShcShader, ShcV3dUniform, ShcV3dVs, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX, SHC_V3D_NO_RECORD};
    use crate::util::{Global, EINVAL, EIO, ENODEV, ENOMEM, ENOTSUP};
    use crate::v3d::admit71::{self, FixedReason71, Reason71};
    use crate::v3d::backend::{CLEAR_FS, CLEAR_VS};
    use crate::v3d::kick::{V3dKick, V3D_KICK_MAGIC};
    use crate::v3d::zskeep71::Known71;
    use crate::v3d::{attr71, ffi71, fill71, glue71, record71, state, uniform71};

    pub use tex::{generate_mipmap, return_mipmap_chain, texture_released};
    #[cfg(feature = "host-test")]
    pub use tex::{sampled_by, texture_copies, tfu_counts};

    /// The data heap's base. The 7.1 OSAL places every allocation in its one
    /// carve-out and ignores it (`heap_base` answers 0 for the same reason).
    const HEAP: u64 = 0;
    /// The GFXH-930 dummy: the data arena's first bytes, kept zero.
    const DUMMY_BYTES: usize = 64;
    /// How long a job may run (the 4.2 table's `JOB_TIMEOUT_US`).
    const JOB_TIMEOUT_US: i64 = 1_000_000;
    /// Colour buffers and depth/stencil identities whose history is kept.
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
        /// A draw that samples textures: its bindings (the texture path's,
        /// host-test only, P10).
        tex: Option<u32>,
    }

    impl Queued {
        fn of(d: &GlesDraw) -> Queued {
            Queued {
                d: *d,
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

    /// The open frame.
    struct Open {
        frame: glue71::Frame71,
        /// `GlesDraw::ds_id` of a frame with depth/stencil, else 0: two
        /// framebuffers sharing a colour texture differ in it.
        ds_id: u32,
        /// The queued draws: the first `queued` slots of [`Store::queue`].
        queued: usize,
        /// The jobs the queue fills into (the last dry run's count).
        jobs: usize,
    }

    /// One kept depth/stencil buffer: a D24S8 image (glue71 picks D24S8,
    /// D24 or S8 moved through it, all four bytes a pixel), UIF without
    /// XOR, as the 4.2 table lays out its own (only the TLB reads it).
    #[derive(Clone, Copy)]
    struct ZsBuf71 {
        id: u32,
        /// `GlesDraw::depth_id` and `stencil_id` of the draw that made it
        /// (0: that half's object is gone): what [`attachment_gone`] names.
        depth_id: u32,
        stencil_id: u32,
        w: u32,
        h: u32,
        mem: OsalGpuMem,
        place: glue71::DsPlace,
    }

    impl ZsBuf71 {
        const NONE: ZsBuf71 = ZsBuf71 {
            id: 0,
            depth_id: 0,
            stencil_id: 0,
            w: 0,
            h: 0,
            mem: OsalGpuMem::ZERO,
            place: glue71::DsPlace { gl_format: None, address: 0, memory_format: 0, height_in_ub: 0 },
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
        draws_per_job: usize,
        bcl: OsalGpuMem,
        rcl: OsalGpuMem,
        ind: OsalGpuMem,
        data: OsalGpuMem,
        data_used: usize,
        /// The pools' words used by the queue ([`Store::words`],
        /// [`Store::lists`]).
        words_used: usize,
        lists_used: usize,
        tile_alloc: OsalGpuMem,
        tile_state: OsalGpuMem,
        /// A job's texture and sampler records (backend71tex's arena).
        recs: OsalGpuMem,
        /// The texture path's state (P10; host-test only).
        tex: tex::TexState,
        clear_program: ClearProgram,
        open: Option<Open>,
        open_alias: u32,
        in_flight: Option<InFlight>,
        kicks: u32,
        waits: u32,
        /// The colour buffers a job stored, by address: the first `nstored`.
        stored: [u32; HISTORY],
        nstored: usize,
        /// What each depth/stencil identity holds: the first `nds`.
        ds: [(u32, Known71, Known71); HISTORY],
        nds: usize,
        /// The depth/stencil buffers kept between jobs ([`ZsBuf71`]).
        zs: [ZsBuf71; ZS_BUFS],
        /// The refusals logged in `log_epoch`: the first `nlogged`.
        logged: [FixedReason71; LOGGED],
        nlogged: usize,
        log_epoch: u32,
    }

    impl State {
        const ZERO: State = State {
            inited: false,
            table: None,
            draws_per_job: 0,
            bcl: OsalGpuMem::ZERO,
            rcl: OsalGpuMem::ZERO,
            ind: OsalGpuMem::ZERO,
            data: OsalGpuMem::ZERO,
            data_used: 0,
            words_used: 0,
            lists_used: 0,
            tile_alloc: OsalGpuMem::ZERO,
            tile_state: OsalGpuMem::ZERO,
            recs: OsalGpuMem::ZERO,
            tex: tex::TexState::NEW,
            clear_program: ClearProgram::NotBuilt,
            open: None,
            open_alias: 0,
            in_flight: None,
            kicks: 0,
            waits: 0,
            stored: [0; HISTORY],
            nstored: 0,
            ds: [(0, Known71::Untouched, Known71::Untouched); HISTORY],
            nds: 0,
            zs: [ZsBuf71::NONE; ZS_BUFS],
            logged: [FixedReason71::empty(); LOGGED],
            nlogged: 0,
            log_epoch: 0,
        };
    }

    /// State's fixed storage: the queue, the pools its draws' lists and
    /// blocks are copied into, and one fill's and one job's scratch. About
    /// 3.2 MiB with the defaults, so it is a static of its own, all zero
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
    }

    static G: Global<State> = Global::new(State::ZERO);
    /// All zero is a valid [`Store`]: words, `MaybeUninit`s and an `Option`
    /// of plain data; `views`, `plans`, `layouts` and `quad` are written at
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
        /// own strings (src/v3d/tests71/v3d71_zskeep.rs pins them to backend.rs), so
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
        g.tex.free_all();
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

    fn history(g: &State, frame: &glue71::Frame71, ds_id: u32) -> fill71::History {
        let mut h = fill71::History::NEW;
        let stored = &g.stored[..g.nstored];
        /* a buffer not in a full list counts as stored: a load of contents
         * nobody kept is harmless, a load left out loses a picture */
        let unknown = g.nstored >= HISTORY;
        for (n, c) in frame.colors[..frame.n].iter().enumerate() {
            h.colors[n] = unknown || stored.contains(&c.address);
        }
        if frame.ds.is_some() {
            (h.z, h.s) = match g.ds[..g.nds].iter().find(|e| e.0 == ds_id) {
                Some(e) => (e.1, e.2),
                /* not in a full list: written and not kept, the answer
                 * that refuses a read */
                None if g.nds >= HISTORY => (Known71::Written, Known71::Written),
                None => (Known71::Untouched, Known71::Untouched),
            };
        }
        h
    }

    fn record_history(g: &mut State, frame: &glue71::Frame71, ds_id: u32, after: &fill71::History) {
        for (n, c) in frame.colors[..frame.n].iter().enumerate() {
            if after.colors[n] && !g.stored[..g.nstored].contains(&c.address) && g.nstored < HISTORY {
                g.stored[g.nstored] = c.address;
                g.nstored += 1;
            }
        }
        if frame.ds.is_some() {
            match g.ds[..g.nds].iter().position(|e| e.0 == ds_id) {
                Some(i) => g.ds[i] = (ds_id, after.z, after.s),
                None if g.nds < HISTORY => {
                    g.ds[g.nds] = (ds_id, after.z, after.s);
                    g.nds += 1;
                }
                None => {}
            }
        }
    }

    /// Set depth/stencil identity `id`'s history. A kept buffer's id is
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

    /// Where the table keeps `d`'s depth/stencil (`d.ds_persist`): the kept
    /// buffer of `d.ds_id`, allocated on its first use and again when the
    /// id comes back at another size (its contents then undefined, ES 2.0
    /// 4.4.3: new storage), or the tile buffer only
    /// (`DsPlace::default()`) when no slot is free or there is no memory.
    fn ds_place(g: &mut State, s: &mut Store, d: &GlesDraw) -> Result<glue71::DsPlace, Fail> {
        let (w, h) = if d.ds_w != 0 && d.ds_h != 0 { (d.ds_w, d.ds_h) } else { (d.target_w, d.target_h) };
        let id = d.ds_id;
        if let Some(i) = g.zs.iter().position(|b| b.live() && b.id == id) {
            if (g.zs[i].w, g.zs[i].h) == (w, h) {
                return Ok(g.zs[i].place);
            }
            /* resized under the same id: the queue and the job in flight
             * may name the old buffer */
            flush_for_draw(g, s)?;
            g.open = None;
            let rc = wait_in_flight(g);
            if rc < 0 {
                return Err(Fail::Lost(rc));
            }
            osal::gpu_free(&mut g.zs[i].mem);
            g.zs[i] = ZsBuf71::NONE;
            set_history(g, id, Known71::Untouched, Known71::Untouched);
        }
        let Some(i) = g.zs.iter().position(|b| !b.live()) else {
            return Ok(glue71::DsPlace::default());
        };
        let Some((bytes, height_in_ub)) = zs_layout(w, h) else {
            return Ok(glue71::DsPlace::default());
        };
        /* the image at a 4 KiB boundary, as a Mesa BO */
        let mut mem = OsalGpuMem::ZERO;
        if !alloc(&mut mem, bytes + 4096) {
            glog_once!("yakogl/v3d71: no GPU memory for a depth/stencil buffer: kept in the tile buffer only");
            return Ok(glue71::DsPlace::default());
        }
        let Some(address) = gpu32(mem.gpu.next_multiple_of(4096)) else {
            osal::gpu_free(&mut mem);
            return Ok(glue71::DsPlace::default());
        };
        let place = glue71::DsPlace {
            gl_format: None,
            address,
            memory_format: ffi71::V3D_MEMORY_FORMAT_UIF_NO_XOR,
            height_in_ub,
        };
        g.zs[i] = ZsBuf71 { id, depth_id: d.depth_id, stencil_id: d.stencil_id, w, h, mem, place };
        /* a new buffer holds nothing GL defines */
        set_history(g, id, Known71::Untouched, Known71::Untouched);
        Ok(place)
    }

    /// The GL core says object `id`'s depth/stencil contents are gone (the
    /// renderbuffer or texture was deleted or respecified, a surface was
    /// destroyed). A kept buffer left with no object is freed and its slot
    /// is free again; one whose other half's object lives keeps that half.
    /// The queue and the job in flight may name the buffer, so they go first.
    pub fn attachment_gone(id: u32) {
        let g = g();
        if !g.inited || id == 0 || !g.zs.iter().any(|b| b.live() && (b.depth_id == id || b.stencil_id == id)) {
            return;
        }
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
        for i in 0..g.zs.len() {
            let b = g.zs[i];
            if !b.live() || (b.depth_id != id && b.stencil_id != id) {
                continue;
            }
            let depth_id = if b.depth_id == id { 0 } else { b.depth_id };
            let stencil_id = if b.stencil_id == id { 0 } else { b.stencil_id };
            if depth_id == 0 && stencil_id == 0 {
                osal::gpu_free(&mut g.zs[i].mem);
                g.zs[i] = ZsBuf71::NONE;
                set_history(g, b.id, Known71::Untouched, Known71::Untouched);
            } else {
                g.zs[i].depth_id = depth_id;
                g.zs[i].stencil_id = stencil_id;
                let at = g.ds[..g.nds].iter().position(|e| e.0 == b.id);
                let (z, st) = at.map_or((Known71::Untouched, Known71::Untouched), |a| (g.ds[a].1, g.ds[a].2));
                let z = if depth_id == 0 { Known71::Untouched } else { z };
                let st = if stencil_id == 0 { Known71::Untouched } else { st };
                set_history(g, b.id, z, st);
            }
        }
    }

    #[cfg(feature = "host-test")]
    pub fn kept_zs() -> usize {
        g().zs.iter().filter(|b| b.live()).count()
    }

    /* ---- GlesDraw to a queue entry ------------------------------------------------------ */

    /// Copy `n` bytes the GL core staged for this draw into the data arena.
    fn stage(g: &mut State, src: *const c_void, n: usize) -> Result<u32, Fail> {
        let at = g.data_used.next_multiple_of(16);
        if n == 0 || at + n > DATA_BYTES {
            return Err(Fail::Full);
        }
        // SAFETY: the arena's CPU mapping is DATA_BYTES long and `at + n`
        // fits; the GL core's staging holds `n` bytes at `src`.
        unsafe { core::ptr::copy_nonoverlapping(src as *const u8, (g.data.cpu as *mut u8).add(at), n) };
        g.data_used = at + n;
        Ok(g.data.gpu as u32 + at as u32)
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

    /// One GlesDraw as queue entry `at`: its program, its arrays staged and
    /// put in attribute record order, its uniform lists and blocks copied
    /// into the pools. On an error the slot and the pools' tails are
    /// garbage: the caller rolls the counts back.
    ///
    /// # Safety
    /// `d`'s pointers are live (the draw hook's contract).
    unsafe fn stage_entry(g: &mut State, s: &mut Store, at: usize, d: &GlesDraw) -> Result<(), Fail> {
        let q = s.queue[at].write(Queued::of(d));
        if d.index_count == 0 {
            return Ok(()); /* a clear alone */
        }
        // SAFETY: the contract: null or a live linked shader.
        let Some(fs) = (unsafe { d.fs.as_ref() }) else {
            return Ok(()); /* glue71 names it: a draw with no linked program */
        };
        let (info, raw) = program(d.fs_usc_gpu, fs)?;
        let lists = [
            copy_list(g, &mut s.lists, raw[0])?,
            copy_list(g, &mut s.lists, raw[1])?,
            copy_list(g, &mut s.lists, raw[2])?,
        ];
        let reads = raw.iter().any(|l| l.iter().any(|w| is_texture_word(w.contents)));
        if d.num_textures != 0 || d.num_vs_textures != 0 || reads {
            q.tex = Some(tex::textures(g, &mut s.lists, d, &raw, &lists)?);
        }
        let v3d = &fs.v3d;
        let list = &d.attribs[..(d.num_attribs as usize).min(d.attribs.len())];
        /* stage what the program reads; an array it does not read is never
         * fetched, so it gets the dummy's address */
        let dummy = g.data.gpu as u32;
        let mut staged = [dummy; 16];
        for (k, a) in list.iter().enumerate() {
            let read = v3d.record_of_location.get(a.vi_reg as usize).is_some_and(|&r| r != SHC_V3D_NO_RECORD);
            if read && !a.cpu.is_null() {
                staged[k] = stage(g, a.cpu, a.cpu_bytes as usize)?;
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
        /* staged indices (client memory, or the GL core's u16 scratch): a
         * copy in the data arena for the job's life. backend71 assembles u16
         * indices only and names the other types (REF_INDEX_TYPE), so those
         * are not copied: the dummy stands in until the refusal */
        if !d.index_cpu.is_null() {
            let addr = if d.index_size == 2 { stage(g, d.index_cpu, d.index_bytes as usize)? } else { dummy };
            q.indices = Some(glue71::IndexPlace { addr, size: u64::from(d.index_bytes) });
        }
        q.prog = Some(Prog { info, lists });
        q.vs_words = copy_words(g, &mut s.words, d.vs_uniform_cpu, d.vs_uniform_dwords)?;
        q.fs_words = copy_words(g, &mut s.words, d.fs_uniform_cpu, d.fs_uniform_dwords)?;
        Ok(())
    }

    /// Where the queue's staging stands, to roll a refused draw back.
    #[derive(Clone, Copy)]
    struct Marks {
        data: usize,
        words: usize,
        lists: usize,
        tex: usize,
    }

    impl Marks {
        fn of(g: &State) -> Marks {
            Marks { data: g.data_used, words: g.words_used, lists: g.lists_used, tex: g.tex.draws() }
        }

        /// The marks of an empty queue.
        fn empty() -> Marks {
            Marks { data: DUMMY_BYTES, words: 0, lists: 0, tex: 0 }
        }

        fn restore(self, g: &mut State) {
            g.data_used = self.data.min(g.data_used);
            g.words_used = self.words.min(g.words_used);
            g.lists_used = self.lists.min(g.lists_used);
            g.tex.truncate(self.tex);
        }
    }

    /* ---- the queue to fill71's jobs --------------------------------------------------- */

    /// What a fill of the queue gives, over its jobs (the most of each list
    /// over the jobs, and the quads of all of them).
    #[derive(Clone, Copy, Default)]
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

    impl Tally {
        /// Count one job's draws: `(uniform list words, attribute records,
        /// a clear quad)` each.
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

    /// The module of the refusal a flush's sink stops `fill_each` with once
    /// it holds the job it wants (never a draw's refusal).
    const STOP: &str = "table71: the job wanted";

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

    /// fill71's operations of `queue[..n]` on `frame`, with the clear quad,
    /// handed to `f` with the fill's draw scratch and one job's lent
    /// storage. The programs and operations are written into the store's
    /// scratch and dropped after `f`. A glue71 refusal of an entry is the
    /// result.
    fn with_ops<R>(
        s: &mut Store,
        frame: &glue71::Frame71,
        n: usize,
        dummy: u32,
        f: impl for<'a> FnOnce(
            &'a [fill71::Op<'a>],
            &fill71::ClearQuad<'a>,
            &mut [fill71::DrawView<'a>],
            &mut backend71::Lent71<'_>,
        ) -> R,
    ) -> Result<R, fill71::Refusal> {
        let Store { queue, words, lists, programs, ops, draws, views, streams, plans, layouts, quad } = s;
        // SAFETY: the first `n` entries are the queue (and the draw being
        // admitted), written by `stage_entry`.
        let queue = unsafe { written(&queue[..], n) };
        let (words, lists): (&[u32], &[uniform71::Word]) = (&words[..], &lists[..]);
        // SAFETY: the same type with the pools' borrow.
        let pslots = unsafe { relife::<fill71::Program<'static>, fill71::Program<'_>>(&mut programs[..]) };
        for (slot, q) in pslots.iter_mut().zip(queue) {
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
        'queue: for (i, q) in queue.iter().enumerate() {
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
            match glue71::ops_inline(&q.d, frame, input.as_ref()) {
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
                Ok(f(ops_w, &cq, views, &mut lent))
            }
        };
        for o in &mut oslots[..nops] {
            // SAFETY: written above, dropped once (a boxed draw under
            // host-test; nothing to drop in the product build).
            unsafe { o.assume_init_drop() };
        }
        result
    }

    /// The dry run of `queue[..n]`, the last entry the draw being admitted:
    /// what its jobs need, or the refusal of one of its draws (fill71's,
    /// glue71's, backend71's own, and a clear quad without its program:
    /// [`REF_CLEAR_PROGRAM`]; [`NEEDS_CLEAR_PROGRAM`] while it has not been
    /// built, which the caller answers by building it).
    fn dry_run(
        g: &State,
        s: &mut Store,
        frame: &glue71::Frame71,
        ds_id: u32,
        n: usize,
    ) -> Result<Tally, fill71::Refusal> {
        if tex::any(s, n) {
            return tex::dry_run(g, s, frame, ds_id, n);
        }
        let dummy = g.data.gpu as u32;
        let rev = g.table.map_or(record71::BCM2712_D0, |t| t.rev);
        let hist = history(g, frame, ds_id);
        let fb = frame.framebuffer(g.tile_alloc.gpu as u32);
        lend_clear_program(g, s);
        let built = s.quad.is_some();
        with_ops(s, frame, n, dummy, |ops, quad, views, _lent| {
            let mut t = Tally { recs_fit: true, ..Tally::default() };
            let r = fill71::fill_each(&fb, rev, &hist, quad, ops, views, |j| {
                for d in j.draws {
                    if d.is_clear && !built {
                        return Err(no_clear_program(g));
                    }
                    backend71::draw_of_view(d)?;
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
        let placed = fs
            .uniform_table()
            .iter()
            .any(|u| crate::util::name_bytes(&u.name) == b"u_color" && u.dword_off == 0 && u.dwords == 4);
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
            let Ok(at) = stage(g, q.as_ptr() as *const c_void, QUAD_BYTES) else {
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
        ds_id: u32,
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
        g.kicks += 1;
        g.in_flight = Some(InFlight { kick: g.kicks, fence, alias: core::mem::take(&mut g.open_alias) });
        record_history(g, frame, ds_id, after);
        0
    }

    /// Fill, build and submit `queue[..n]` of the open frame (no textured
    /// draw among them): job by job, each through `fill71::fill_each` and
    /// `backend71::assemble_view` in the store's lent storage. 0, or the
    /// error of a job that was not submitted.
    fn flush_lent(g: &mut State, s: &mut Store, frame: &glue71::Frame71, ds_id: u32, n: usize) -> i32 {
        let Some(table) = g.table else {
            return -ENODEV;
        };
        let dummy = g.data.gpu as u32;
        /* every job's fill starts from the history before the flush; the
         * submits move g's */
        let hist = history(g, frame, ds_id);
        lend_clear_program(g, s);
        let r = with_ops(s, frame, n, dummy, |ops, quad, views, lent| {
            let mut rc = 0;
            /* job k: fill_each stops once it is handed, its draws the first
             * slots of `views`, and the quads are placed in them */
            for k in 0.. {
                let fb = frame.framebuffer(g.tile_alloc.gpu as u32);
                let mut seen = 0usize;
                let mut got = None;
                let r = fill71::fill_each(&fb, table.rev, &hist, quad, ops, views, |j| {
                    if seen < k {
                        seen += 1;
                        return Ok(());
                    }
                    got = Some((j.target, j.clear, j.after, j.draws.len()));
                    Err(fill71::Refusal { module: STOP, reason: admit71::reason(format_args!("")) })
                });
                match r {
                    Ok(()) => break,
                    Err(fill71::FillEach::Refused(r)) if r.module == STOP => {}
                    Err(fill71::FillEach::Refused(r)) => {
                        /* the dry run admitted every draw of it */
                        glog!("yakogl/v3d71: flush: the queued draws are refused ({}): not submitted", r);
                        return -EIO;
                    }
                    Err(fill71::FillEach::Full { .. }) => {
                        glog!("yakogl/v3d71: flush: the queued draws do not fit the fill's scratch: not submitted");
                        return -EIO;
                    }
                }
                let Some((target, clear, after, nd)) = got else { break };
                /* one arena set: the job in flight reads the lists */
                let waited = wait_in_flight(g);
                if waited < 0 {
                    rc = waited;
                }
                let draws = &mut views[..nd];
                if !place_quads(g, draws) {
                    glog!("yakogl/v3d71: flush: the clear quads do not fit the job's data arena: not submitted");
                    return -ENOMEM;
                }
                let job = fill71::JobView { target, draws: &*draws, clear, after };
                // SAFETY: the three arenas are live, apart, and nothing else
                // holds their mappings while the builder writes them.
                let mut b = unsafe { CBuilder71::new(list(&g.bcl), list(&g.rcl), list(&g.ind), backend71::PAGE_SIZE) };
                let built = match backend71::assemble_view(&table, &fb, &job, &mut b, lent) {
                    Ok(a) => (a.built.tile_alloc_size, a.built.tile_state_size),
                    Err(r) => {
                        glog!("yakogl/v3d71: flush: the job does not assemble ({}): not submitted", r);
                        return -EIO;
                    }
                };
                let used = [List71::Bcl, List71::Rcl, List71::Ind].map(|l| b.list_bytes(l).len());
                let sub = submit_job(g, built, used, 0, frame, ds_id, &after);
                if sub < 0 {
                    return sub;
                }
                g.tex.sampled_kick(g.kicks);
            }
            rc
        });
        match r {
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
        let (frame, ds_id) = (open.frame, open.ds_id);
        if n == 0 {
            return 0;
        }
        job_open_to_osal(false);
        if tex::any(s, n) {
            tex::flush(g, s, &frame, ds_id, n)
        } else {
            flush_lent(g, s, &frame, ds_id, n)
        }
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
        let stamped = g.kicks.wrapping_add(1);
        // SAFETY: the caller's contract, passed on.
        let rc = match unsafe { draw_call(g, store(), d) } {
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
        if g.open.as_ref().is_some_and(|o| o.queued != 0) && g.kicks.wrapping_add(1) != stamped {
            /* the draw ended the frame it was stamped for and is in this
             * one: what it uses stays pending until this job has run (the
             * 4.2 table's `open_alias`) */
            g.open_alias = stamped;
        }
        rc
    }

    /// Before the first draw of an empty queue stages anything: the job in
    /// flight reads the data arena.
    fn start_queue(g: &mut State) -> Result<(), Fail> {
        let rc = wait_in_flight(g);
        if rc < 0 {
            return Err(Fail::Lost(rc));
        }
        g.data_used = DUMMY_BYTES;
        (g.words_used, g.lists_used) = (0, 0);
        g.tex.truncate(0);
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
                && (k > g.kicks || g.in_flight.is_some_and(|f| (k >= f.kick || k == f.alias) && !fence_done(f.fence)))
        })
    }

    fn flush_for_draw(g: &mut State, s: &mut Store) -> Result<(), Fail> {
        match flush_queue(g, s) {
            0 => Ok(()),
            rc => Err(Fail::Lost(rc)),
        }
    }

    fn queued(g: &State) -> usize {
        g.open.as_ref().map_or(0, |o| o.queued)
    }

    /// # Safety
    /// `d`'s pointers are live.
    unsafe fn draw_call(g: &mut State, s: &mut Store, d: &GlesDraw) -> Result<(), Fail> {
        /* the shared 4.2 decisions, the same strings on both boards */
        if let Some(why) = state::refusal(d) {
            return Err(refused(why, -EINVAL));
        }
        if let Some(why) = state::unsupported(d) {
            return Err(refused(why, -ENOTSUP));
        }
        /* glue71's checks but its "textures" one: the table samples them
         * (P10), glue71::ops_textured runs the rest again with the units */
        let mut probe = *d;
        (probe.num_textures, probe.num_vs_textures) = (0, 0);
        if let Some(r) = glue71::refusal(&probe) {
            return Err(r.into());
        }
        /* depth/stencil is kept in a buffer of its own between jobs
         * (`ds_place`), so a later job loads what an earlier one stored */
        let mut frame = glue71::frame(d, glue71::DsPlace::default())?;
        if frame.ds.is_some() {
            frame = glue71::frame(d, ds_place(g, s, d)?)?;
        }
        let ds_id = if frame.ds.is_some() { d.ds_id } else { 0 };
        if g.open.as_ref().is_some_and(|o| o.frame != frame || o.ds_id != ds_id) {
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
            g.open = Some(Open { frame, ds_id, queued: 0, jobs: 0 });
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

        /* the entry is written into the queue's next slot and counted only
         * once it is admitted */
        let mark = Marks::of(g);
        let mut at = queued(g);
        // SAFETY: the caller's contract.
        let staged = match unsafe { stage_entry(g, s, at, d) } {
            Err(Fail::Full | Fail::Pools) if at != 0 => {
                /* the open frame's arrays or uniforms fill the arena or the
                 * pools: submit it and stage this draw into empty ones */
                mark.restore(g);
                flush_for_draw(g, s)?;
                start_queue(g)?;
                at = 0;
                // SAFETY: as above.
                unsafe { stage_entry(g, s, 0, d) }
            }
            r => r,
        };
        if let Err(e) = staged {
            mark.restore(g);
            return Err(e);
        }
        let mark = if at == 0 { Marks::empty() } else { mark };

        /* the dry run: the refusal is this call's, the queue is untouched */
        let mut tries = 0;
        let jobs = loop {
            let t = match dry_run(g, s, &frame, ds_id, at + 1) {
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
            let split = at != 0 && (t.jobs > open_jobs.max(1) || !fits);
            if split && tries == 0 {
                tries = 1;
                flush_for_draw(g, s)?;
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
            break t.jobs;
        };
        if jobs == 0 {
            /* nothing to do (a clear every mask drops) */
            mark.restore(g);
            return Ok(());
        }
        if at == 0 {
            job_open_to_osal(true);
        }
        let open = g.open.as_mut().expect("opened above");
        open.queued = at + 1;
        open.jobs = jobs;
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
        g().kicks.wrapping_add(1)
    }

    pub fn kick_pending(kick_id: u32) -> bool {
        let g = g();
        kick_id != 0
            && (kick_id > g.kicks
                || (queued(g) != 0 && kick_id == g.open_alias)
                || g.in_flight.is_some_and(|f| (kick_id >= f.kick || kick_id == f.alias) && !fence_done(f.fence)))
    }

    pub fn wait_kick(kick_id: u32) -> i32 {
        let g = g();
        if !g.inited {
            return -ENODEV;
        }
        if kick_id == 0 {
            return 0;
        }
        if kick_id > g.kicks {
            let rc = flush_queue(g, store());
            let waited = wait_in_flight(g);
            return if rc < 0 { rc } else { waited };
        }
        if g.in_flight.is_some_and(|f| f.kick >= kick_id || f.alias == kick_id) {
            wait_in_flight(g)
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
    /// chains"). Those modules are host-test only (src/v3d/mod.rs), so this
    /// is too, with its owned lists; a queue holding a textured draw fills
    /// and flushes through the owned forms (`fill71::fill`,
    /// `backend71::assemble_filled`, `backend71tex::assemble_filled`).
    #[cfg(feature = "host-test")]
    mod tex {
        use super::super::backend71tex::{self, Binding71, CTexBuilder71, DrawTex71, Lists71, TexBuilder71};
        use super::super::RECS_BYTES_PER_BINDING;
        use super::*;
        use crate::backend::GlesTextureBind;
        use crate::v3d::table71tex::{CopyInfo, Textures};
        use crate::v3d::{ffi71, texfill71, texuni71};

        /// The sampler bindings of a textured draw (P10).
        struct QTex {
            /// (unit, the records' values) per stage; the vertex stage's serve
            /// the coordinate shader too.
            fs: Vec<(u32, texfill71::Filled71)>,
            vs: Vec<(u32, texfill71::Filled71)>,
            /// The units the GlesDraw binds, read or not (glue71's TexInputs).
            fs_units: Vec<ffi71::V3dJob71Tmu>,
            vs_units: Vec<ffi71::V3dJob71Tmu>,
            /// The program's FS, VS and CS lists, texture words included.
            lists: [Vec<ffi71::V3dUniform>; 3],
            /// The copies sampled (their GPU addresses).
            copies: Vec<u32>,
        }

        pub(super) struct TexState {
            /// The tiled copies the TMU samples.
            textures: Textures,
            /// The queue's textured draws (`Queued::tex` indexes it).
            draws: Vec<QTex>,
            /// Per submitted kick, the copies its draws sample (the last
            /// [`HISTORY`] kicks), for a test.
            sampled: Vec<(u32, Vec<u32>)>,
        }

        impl TexState {
            pub(super) const NEW: TexState =
                TexState { textures: Textures::NEW, draws: Vec::new(), sampled: Vec::new() };

            pub(super) fn free_all(&mut self) {
                self.textures.free_all();
            }

            pub(super) fn free_dead(&mut self) {
                self.textures.free_dead();
            }

            /// The textured draws staged.
            pub(super) fn draws(&self) -> usize {
                self.draws.len()
            }

            /// Forget the textured draws from the `n`th on.
            pub(super) fn truncate(&mut self, n: usize) {
                self.draws.truncate(n);
            }

            /// Kick `kick` samples nothing.
            pub(super) fn sampled_kick(&mut self, kick: u32) {
                self.note(kick, Vec::new());
            }

            fn note(&mut self, kick: u32, copies: Vec<u32>) {
                if self.sampled.len() >= HISTORY {
                    self.sampled.remove(0);
                }
                self.sampled.push((kick, copies));
            }
        }

        /// Whether `queue[..n]` holds a textured draw.
        pub(super) fn any(s: &Store, n: usize) -> bool {
            // SAFETY: the first `n` entries are written (`with_ops`).
            unsafe { written(&s.queue[..], n) }.iter().any(|q| q.tex.is_some())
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

        /// Bind one stage's textures: each binding its program reads, through a
        /// copy (`table71tex`); `pinned` gathers the copies this draw holds.
        fn bind_stage(
            g: &mut State,
            binds: &[GlesTextureBind],
            lists: [&[uniform71::Word]; 2],
            pinned: &mut Vec<usize>,
            copies: &mut Vec<u32>,
        ) -> Result<Vec<(u32, texfill71::Filled71)>, Fail> {
            let t = g.table.ok_or(Fail::Lost(-ENODEV))?;
            let words = || lists.iter().flat_map(|l| l.iter());
            /* the units the program reads, in order of first use; a binding
             * nobody reads gets no record */
            let mut units: Vec<u32> = Vec::new();
            for u in words().filter_map(tex_unit) {
                if !units.contains(&u) {
                    units.push(u);
                }
            }
            let mut out = Vec::with_capacity(units.len());
            for unit in units {
                /* a unit the GL core passes no binding for samples as an
                 * incomplete texture: the black stand-in (GL ES 2.0 3.7.10) */
                let none = GlesTextureBind { unit: unit as u8, incomplete: 1, ..GlesTextureBind::ZERO };
                let b = binds.iter().find(|b| u32::from(b.unit) == unit).unwrap_or(&none);
                let p1 =
                    words().find(|w| w.contents == texuni71::TMU_CONFIG_P1 && w.data >> 24 == unit).map(|w| w.data);
                let bound = g.tex.textures.bind(b, pinned, p1, t.ident.ver, t.ident.iprev)?;
                pinned.push(bound.copy);
                copies.push(bound.gpu);
                out.push((unit, bound.filled));
            }
            Ok(out)
        }

        /// A textured draw's bindings: the program's lists (`spans` in
        /// `pool`) are masked there for fill71 and kept whole in the
        /// bindings. The index of the bindings is the result.
        pub(super) fn textures(
            g: &mut State,
            pool: &mut [uniform71::Word],
            d: &GlesDraw,
            _raw: &[&[ShcV3dUniform]; 3],
            spans: &[Span; 3],
        ) -> Result<u32, Fail> {
            let own = |l: &[uniform71::Word]| -> Vec<uniform71::Word> { l.to_vec() };
            let [fs_l, vs_l, cs_l] = spans.map(|sp| own(sp.of(pool)));
            let fs_binds = &d.textures[..(d.num_textures as usize).min(d.textures.len())];
            let vs_binds = &d.vs_textures[..(d.num_vs_textures as usize).min(d.vs_textures.len())];
            let (mut pinned, mut copies) = (Vec::new(), Vec::new());
            let fs = bind_stage(g, fs_binds, [&fs_l, &[]], &mut pinned, &mut copies)?;
            let vs = bind_stage(g, vs_binds, [&vs_l, &cs_l], &mut pinned, &mut copies)?;
            let ffi = |l: &[uniform71::Word]| -> Vec<ffi71::V3dUniform> {
                l.iter().map(|w| ffi71::V3dUniform { contents: w.contents, data: w.data }).collect()
            };
            let lists = [ffi(&fs_l), ffi(&vs_l), ffi(&cs_l)];
            for sp in spans {
                let masked = backend71tex::masked(sp.of(pool));
                pool[sp.at..sp.at + sp.len].copy_from_slice(&masked);
            }
            let units = |bs: &[GlesTextureBind]| -> Vec<ffi71::V3dJob71Tmu> {
                bs.iter().map(|b| ffi71::V3dJob71Tmu { unit: u32::from(b.unit), ..Default::default() }).collect()
            };
            g.tex.draws.push(QTex { fs, vs, fs_units: units(fs_binds), vs_units: units(vs_binds), lists, copies });
            Ok(g.tex.draws.len() as u32 - 1)
        }

        /// A queued draw's program view over the pools.
        fn view<'p>(s: &'p Store, p: &Prog) -> fill71::Program<'p> {
            p.info.view(p.lists.map(|l| l.of(&s.lists[..])))
        }

        /// The textured draw of each draw of `jobs` (`None` for a clear quad and
        /// an untextured draw), as an index into `TexState::draws`: fill71
        /// gives one draw per [`fill71::Op::Draw`], in order, and each queued
        /// GlesDraw with indices has one.
        fn tex_of(all: &[Queued], jobs: &[fill71::FilledJob]) -> Vec<Vec<Option<usize>>> {
            let mut drawn = all.iter().filter(|q| q.d.index_count != 0 && q.prog.is_some());
            jobs.iter()
                .map(|j| {
                    j.draws
                        .iter()
                        .map(|d| if d.is_clear { None } else { drawn.next().and_then(|q| q.tex).map(|t| t as usize) })
                        .collect()
                })
                .collect()
        }

        /// [`tex_of`]'s indices as the bindings.
        fn tex_refs<'q>(g: &'q State, tex: &[Option<usize>]) -> Vec<Option<&'q QTex>> {
            tex.iter().map(|t| t.map(|i| &g.tex.draws[i])).collect()
        }

        /// The bindings of one textured draw as backend71tex takes them.
        fn bindings(v: &[(u32, texfill71::Filled71)]) -> Vec<Binding71<'_>> {
            v.iter().map(|(unit, filled)| Binding71 { unit: *unit, filled }).collect()
        }

        /// `fill71::fill` over `queue[..n]` on the open frame, with what the
        /// builder path would refuse later (backend71's own refusals, a clear
        /// quad without its program).
        fn fill(
            g: &State,
            s: &Store,
            frame: &glue71::Frame71,
            ds_id: u32,
            n: usize,
        ) -> Result<Vec<fill71::FilledJob>, fill71::Refusal> {
            // SAFETY: the first `n` entries are written.
            let all = unsafe { written(&s.queue[..], n) };
            let dummy = g.data.gpu as u32;
            let programs: Vec<Option<fill71::Program<'_>>> =
                all.iter().map(|q| q.prog.as_ref().map(|p| view(s, p))).collect();
            let mut ops = Vec::with_capacity(all.len() + 1);
            for (q, p) in all.iter().zip(&programs) {
                let input = p.as_ref().map(|program| glue71::DrawInputs {
                    program,
                    attrs: &q.attrs[..q.nattrs],
                    vs_words: q.vs_words.of(&s.words[..]),
                    fs_words: q.fs_words.of(&s.words[..]),
                    dummy_addr: dummy,
                    oq_addr: 0,
                    indices: q.indices,
                });
                match q.tex {
                    /* fill71 gets the masked lists; the units named here are
                     * what glue71 checks against the GlesDraw */
                    Some(t) => {
                        let t = &g.tex.draws[t as usize];
                        ops.extend(
                            glue71::ops_textured(
                                &q.d,
                                frame,
                                input.as_ref(),
                                &glue71::TexInputs { fs: &t.fs_units, vs: &t.vs_units },
                            )?
                            .ops,
                        )
                    }
                    None => ops.extend(glue71::ops(&q.d, frame, input.as_ref())?),
                }
            }
            let built = s
                .quad
                .as_ref()
                .map(|(info, l, lens)| info.view([&l[0][..lens[0]], &l[1][..lens[1]], &l[2][..lens[2]]]));
            let program = built.unwrap_or_else(|| stand_in(dummy));
            let quad = fill71::ClearQuad { program: &program, attr: quad_attr(dummy), dummy_addr: dummy };
            let fb = frame.framebuffer(g.tile_alloc.gpu as u32);
            let rev = g.table.map_or(record71::BCM2712_D0, |t| t.rev);
            let jobs = fill71::fill(&fb, rev, &history(g, frame, ds_id), &quad, &ops)?;
            for j in &jobs {
                for d in &j.draws {
                    if d.is_clear && built.is_none() {
                        return Err(no_clear_program(g));
                    }
                    backend71::draw_of(d)?;
                }
            }
            Ok(jobs)
        }

        /// What the flush will plan for the textured draws of `jobs`, run dry:
        /// a refusal of backend71tex (texuni71's words, a binding twice) is the
        /// draw's. `Ok(false)`: a job's records do not fit the record arena.
        fn check_textured(g: &State, all: &[Queued], jobs: &[fill71::FilledJob]) -> Result<bool, fill71::Refusal> {
            let Some(table) = g.table else { return Ok(true) };
            let recs = u32::try_from(g.recs.gpu).unwrap_or(0);
            for (job, tex) in jobs.iter().zip(tex_of(all, jobs)) {
                let tex = tex_refs(g, &tex);
                let n: usize = tex.iter().flatten().map(|t| t.fs.len() + t.vs.len()).sum();
                if n * RECS_BYTES_PER_BINDING > RECS_BYTES {
                    return Ok(false);
                }
                let mut arena = backend71tex::Arena71::new(recs, RECS_BYTES as u32)?;
                let mut records = backend71tex::Records71::default();
                for (fd, t) in job.draws.iter().zip(tex) {
                    let Some(t) = t else { continue };
                    let d = backend71::draw_of(fd)?;
                    let d = backend71::Draw71 {
                        fs_uniforms: &t.lists[0],
                        vs_uniforms: &t.lists[1],
                        cs_uniforms: &t.lists[2],
                        ..d
                    };
                    let (fs, vs) = (bindings(&t.fs), bindings(&t.vs));
                    let x = DrawTex71 { fs: &fs, vs: &vs, lists: None };
                    backend71tex::plan_draw(
                        &table,
                        &d,
                        &x,
                        u32::try_from(g.ind.gpu).unwrap_or(0),
                        &mut arena,
                        &mut records,
                    )?;
                }
            }
            Ok(true)
        }

        /// [`super::dry_run`] for a queue with a textured draw.
        pub(super) fn dry_run(
            g: &State,
            s: &mut Store,
            frame: &glue71::Frame71,
            ds_id: u32,
            n: usize,
        ) -> Result<Tally, fill71::Refusal> {
            lend_clear_program(g, s);
            let jobs = fill(g, s, frame, ds_id, n)?;
            // SAFETY: the first `n` entries are written.
            let all = unsafe { written(&s.queue[..], n) };
            let recs_fit = check_textured(g, all, &jobs)?;
            let mut t = Tally { recs_fit, ..Tally::default() };
            for j in &jobs {
                t.job(j.draws.iter().map(|d| {
                    (d.fs_uniforms.len() + d.vs_uniforms.len() + d.cs_uniforms.len(), d.attrs.len(), d.quad.is_some())
                }));
            }
            Ok(t)
        }

        /// Write each clear quad's vertices into the data arena and point the
        /// quad's attribute record at them (the owned form).
        fn place_quads(g: &mut State, job: &mut fill71::FilledJob) -> bool {
            for d in &mut job.draws {
                let Some(q) = d.quad else { continue };
                let Ok(at) = stage(g, q.as_ptr() as *const c_void, QUAD_BYTES) else {
                    return false;
                };
                match d.attrs.first_mut() {
                    Some(a) => a.address = at,
                    None => return false,
                }
            }
            true
        }

        /// [`super::flush_lent`] for a queue with a textured draw, through the
        /// owned forms.
        pub(super) fn flush(g: &mut State, s: &mut Store, frame: &glue71::Frame71, ds_id: u32, n: usize) -> i32 {
            lend_clear_program(g, s);
            let mut jobs = match fill(g, s, frame, ds_id, n) {
                Ok(j) => j,
                Err(r) => {
                    /* the dry run admitted every draw of it */
                    glog!("yakogl/v3d71: flush: the queued draws are refused ({}): not submitted", r);
                    return -EIO;
                }
            };
            /* the quads' vertices, after the draws' arrays; every job of the
             * flush before the first is submitted (a job in flight reads the
             * arena, and nothing it reads is written again) */
            for job in &mut jobs {
                if !place_quads(g, job) {
                    glog!("yakogl/v3d71: flush: the clear quads do not fit the job's data arena: not submitted");
                    return -ENOMEM;
                }
            }
            let Some(table) = g.table else {
                return -ENODEV;
            };
            // SAFETY: the first `n` entries are written.
            let all = unsafe { written(&s.queue[..], n) };
            let texs = tex_of(all, &jobs);
            let mut rc = 0;
            for (job, tex) in jobs.iter().zip(&texs) {
                /* one arena set: the job in flight reads the lists */
                let waited = wait_in_flight(g);
                if waited < 0 {
                    rc = waited;
                }
                let fb = frame.framebuffer(g.tile_alloc.gpu as u32);
                let tex = tex_refs(g, tex);
                let sampled: Vec<u32> = tex.iter().flatten().flat_map(|t| t.copies.iter().copied()).collect();
                let assembled = if tex.iter().all(Option::is_none) {
                    // SAFETY: the three arenas are live, apart, and nothing else
                    // holds their mappings while the builder writes them.
                    let mut b =
                        unsafe { CBuilder71::new(list(&g.bcl), list(&g.rcl), list(&g.ind), backend71::PAGE_SIZE) };
                    backend71::assemble_filled(&table, &fb, job, &mut b).map(|a| {
                        let sizes = (a.built.tile_alloc_size, a.built.tile_state_size);
                        (sizes, [List71::Bcl, List71::Rcl, List71::Ind].map(|l| b.list_bytes(l).len()), 0)
                    })
                } else {
                    /* a textured job: backend71tex places the records in the
                     * record arena and hands the bindings to the builder */
                    let binds: Vec<(Vec<Binding71<'_>>, Vec<Binding71<'_>>)> = tex
                        .iter()
                        .map(|t| t.map_or((Vec::new(), Vec::new()), |t| (bindings(&t.fs), bindings(&t.vs))))
                        .collect();
                    let draws: Vec<DrawTex71<'_>> = tex
                        .iter()
                        .zip(&binds)
                        .map(|(t, (fs, vs))| match t {
                            Some(t) => DrawTex71 {
                                fs,
                                vs,
                                lists: Some(Lists71 { fs: &t.lists[0], vs: &t.lists[1], cs: &t.lists[2] }),
                            },
                            None => DrawTex71::default(),
                        })
                        .collect();
                    // SAFETY: the four arenas are live, apart, and nothing else
                    // holds their mappings while the builders write them.
                    let mut b = unsafe {
                        CTexBuilder71::new(
                            list(&g.bcl),
                            list(&g.rcl),
                            list(&g.ind),
                            list(&g.recs),
                            backend71::PAGE_SIZE,
                        )
                    };
                    backend71tex::assemble_filled(&table, &fb, job, &draws, &mut b).map(|a| {
                        let sizes = (a.built.tile_alloc_size, a.built.tile_state_size);
                        (
                            sizes,
                            [List71::Bcl, List71::Rcl, List71::Ind].map(|l| b.bytes(l).len()),
                            b.arena_bytes().len(),
                        )
                    })
                };
                let (built, used, recs_used) = match assembled {
                    Ok(a) => a,
                    Err(r) => {
                        glog!("yakogl/v3d71: flush: the job does not assemble ({}): not submitted", r);
                        return -EIO;
                    }
                };
                drop(tex);
                let after = job.after;
                let sub = submit_job(g, built, used, recs_used, frame, ds_id, &after);
                if sub < 0 {
                    return sub;
                }
                g.tex.note(g.kicks, sampled);
            }
            rc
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

        pub fn texture_copies() -> Vec<CopyInfo> {
            g().tex.textures.info()
        }

        pub fn tfu_counts() -> (u32, u32) {
            let g = g();
            (g.tex.textures.tfu_jobs, g.tex.textures.tfu_failed)
        }

        pub fn sampled_by(kick: u32) -> Option<Vec<u32>> {
            g().tex.sampled.iter().find(|s| s.0 == kick).map(|s| s.1.clone())
        }
    }

    /// The texture path in a product build: the texture modules are
    /// host-test only (P10), so a draw that samples a texture is refused by
    /// name ([`super::REF_NO_TEXTURES`]) and the mip hooks do nothing.
    #[cfg(not(feature = "host-test"))]
    mod tex {
        use super::*;
        use crate::backend::GlesTextureBind;

        pub(super) struct TexState;

        impl TexState {
            pub(super) const NEW: TexState = TexState;

            pub(super) fn free_all(&mut self) {}

            pub(super) fn free_dead(&mut self) {}

            pub(super) fn draws(&self) -> usize {
                0
            }

            pub(super) fn truncate(&mut self, _n: usize) {}

            pub(super) fn sampled_kick(&mut self, _kick: u32) {}
        }

        pub(super) fn any(_s: &Store, _n: usize) -> bool {
            false
        }

        pub(super) fn textures(
            _g: &mut State,
            _pool: &mut [uniform71::Word],
            _d: &GlesDraw,
            _raw: &[&[ShcV3dUniform]; 3],
            _spans: &[Span; 3],
        ) -> Result<u32, Fail> {
            Err(refused(super::super::REF_NO_TEXTURES, -ENOTSUP))
        }

        pub(super) fn dry_run(
            _g: &State,
            _s: &mut Store,
            _frame: &glue71::Frame71,
            _ds_id: u32,
            _n: usize,
        ) -> Result<Tally, fill71::Refusal> {
            Err(fill71::Refusal {
                module: "table71",
                reason: admit71::reason(format_args!("{}", super::super::REF_NO_TEXTURES)),
            })
        }

        pub(super) fn flush(_g: &mut State, _s: &mut Store, _f: &glue71::Frame71, _ds_id: u32, _n: usize) -> i32 {
            -EIO
        }

        /// # Safety
        /// None: nothing is read.
        pub unsafe fn generate_mipmap(_b: *const GlesTextureBind, _levels: u32) -> i32 {
            0
        }

        /// # Safety
        /// None: nothing is read.
        pub unsafe fn return_mipmap_chain(_b: *const GlesTextureBind) {}

        pub fn texture_released(_base: u64, _bytes: u64) {}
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

/// The GL core says the depth/stencil contents of object `id` are gone: the
/// kept buffer of it is freed and its slot can be used again.
pub extern "C" fn v3d71_attachment_gone(id: u32) {
    rec::attachment_gone(id);
}

/// The kept depth/stencil buffers live (a host test's view).
#[cfg(feature = "host-test")]
pub fn kept_zs() -> usize {
    rec::kept_zs()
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

/// The GPU addresses of the copies kick `kick` samples (a host test's
/// view; the last 64 kicks).
#[cfg(feature = "host-test")]
pub fn sampled_by(kick: u32) -> Option<Vec<u32>> {
    rec::sampled_by(kick)
}

/// The heaps' bases: 0. The 7.1 OSAL places every allocation in its one
/// carve-out and ignores the base (`src/osal/zephyr_v3d71.c`, `z_gpu_alloc`);
/// a base of 0 also keeps the owner tally from sorting blocks into heaps
/// (`src/osal/mod.rs`, `OwnerTally::add`).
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
    native_attrib_formats: gles_attribf_bit(GLES_ATTRIBF_FLOAT32),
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
    surface_swapped: None,
    texture_uploaded: None,
    /* backend71 draws instanced arrays in one draw (Mesa's
     * VERTEX_ARRAY_INSTANCED_PRIMS); a divisor is the attribute record's
     * 16-bit Instance Divisor (attr71::MAX_DIVISOR), as the 4.2 table's */
    max_instance_divisor: 0xffff,
    wait_kick: Some(v3d71_wait_kick),
    /* a draw samples a copy made when it was recorded (table71tex) */
    samples_texel_copies: true,
    attachment_gone: Some(v3d71_attachment_gone),
    depth_resolve: None,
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
};
