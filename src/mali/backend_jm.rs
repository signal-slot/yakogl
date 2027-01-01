// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The back end on an arch-7 Mali (Bifrost, the job manager: the Mali-G31;
//! docs/notes/mali-arch7-backend.md, stages 5 and 6): the bring-up, a GL
//! draw and the submit, through [`Jm`]'s calls of [`super::super::arch`].
//!
//! The bring-up finds the arch in `GPU_ID` ([`ArchKind::of`]), takes the
//! OSAL's growable tiler heap (`OSAL_QUERY_MALI_JM_HEAP`), the thread
//! counts with `THREAD_TLS_ALLOC` and the model's tile budget, and builds
//! the context (the sample positions) in the context buffer, and the
//! clear quad's program through the shader back end. There is no queue to
//! initialise.
//!
//! A frame takes a slot's buffers as the CSF frame does: descriptors in
//! `desc`, vertex data in `data`, the programs in `code`, and the slot's
//! `cs` buffer as the varying arena (Mesa's GPU-only `invisible_pool`,
//! G/pan_cmdstream.c:2556-2570). Its end is jm's ([`Jm::end_frame`]) and
//! its kick an [`OsalMaliJobKick`]: the vertex/tiler chain's first job and
//! the fragment job, which the OSAL submits in that order
//! (`GENX(jm_submit_batch)`, G/pan_jm.c:190-230). A block that does not
//! fit the frame's data or varyings grows that pool by a chunk, as Mesa's
//! pools take another BO; a frame whose room its draws have spent (every
//! chunk a pool chains taken, or the descriptors full) is submitted and
//! its next draw goes on in a frame that starts from its image, as on
//! arch 10. Mesa's pools chain any number of BOs, so Mesa never splits
//! such a frame: the pictures are the same, the kicks are two.
//!
//! A draw's programs are the program glLinkProgram compiled for the GPU
//! (feature `mali-bifrost`: the Bifrost compile,
//! src/shaderc/online/mali/snir/product_bifrost.rs), which the record of
//! the program's fragment shader holds (`MaliShader::arch7`) for as long
//! as the GL program does; a draw compiles nothing. No Valhall code is
//! generated on this path: the back end turns the compile to the GPU at
//! its bring-up (`mali_codegen::set_arch7_gpu`).
//!
//! A clear is taken as on arch 10: a whole one before any draw is the
//! frame's start value, any other (scissored, masked, after a draw) the
//! clear quad, drawn as an application's draw. A frame that does not start
//! from a whole colour clear keeps its target, and one whose draws use a
//! depth or stencil plane a past frame drew keeps that plane (the
//! attachment is the GL object's buffer of arch 10, a plane another pair's
//! buffer holds taken into this pair's first): the frame's end draws them
//! back with its frame shaders, which our Bifrost compile builds from the
//! NIR Mesa builds (src/shaderc/online/mali/snir/preload_bifrost.rs) at a
//! frame's first need ([`NOT_BUILT_JM_FRAME_SHADER`] when it refuses).
//!
//! A framebuffer object of a depth (or depth/stencil) attachment alone is a
//! frame of no colour target, as on arch 10: Mesa's dummy render target
//! (`jm::frame::begin_frame_depth_only`), every draw's colour writes off.
//!
//! What this path does not build is refused by name: an indexed draw read
//! in place whose bounds the GL core could not read
//! ([`NOT_BUILT_JM_INDEXED`]), a program naming a uniform buffer past the
//! uniforms' and the sysvals' ([`NOT_BUILT_JM_UNIFORMS`]), and, from
//! src/mali/jm/ and [`Jm`], multisampling, textures and
//! the rest. The user uniforms are the stage's pushed words and its block
//! in memory (UBO 0), uploaded at each draw from the GL core's values.

use super::*;
use crate::gl::hooks::Other;
use crate::mali::arch::{Arch, Heap, Jm, JmOpen};
use crate::mali::jm;
use crate::osal::mali::{OsalMaliJmHeap, OsalMaliJobKick, OSAL_QUERY_MALI_JM_HEAP};
#[cfg(feature = "mali-bifrost")]
use crate::shaderc::online::mali::snir::product_bifrost;

/// A frame shader (the colour preload, the depth/stencil preload) the
/// arch-7 compile refused, or one it cannot build in this build.
#[cfg_attr(not(feature = "mali-bifrost"), allow(dead_code))]
pub const NOT_BUILT_JM_FRAME_SHADER: &str = "mali jm: the arch-7 compile refused a frame shader (a preload)";
/// An indexed draw whose indices the back end reads in place from an
/// element buffer without their bounds: jm's vertex job shades the
/// vertices between the smallest and the largest index, which the GL core
/// gives this back end from its per-buffer cache of them
/// (`GlesDraw::index_bounds_valid`, `gl::index_bounds`; Mesa's
/// `panfrost_get_index_buffer_bounded`, pan_helpers.c:110-146). It has
/// none when the buffer has neither a CPU view nor an OSAL read.
#[cfg_attr(not(feature = "mali-bifrost"), allow(dead_code))]
pub const NOT_BUILT_JM_INDEXED: &str =
    "mali jm: an indexed draw from an element buffer read in place without its index bounds (no CPU read of the buffer)";
/// Index bounds the GL core gave whose smallest index is above its
/// largest.
#[cfg(feature = "mali-bifrost")]
pub const INVALID_INDEX_BOUNDS: &str = "mali jm: an in-place indexed draw's index bounds with min above max";
/// A program that names a uniform buffer past UBO 0 (the uniforms) and
/// the sysvals' (ES 2.0 has no uniform blocks): refused at its link by
/// the arch-7 compile, which says what this path fills.
#[cfg(feature = "mali-bifrost")]
pub const NOT_BUILT_JM_UNIFORMS: &str = product_bifrost::NOT_FED_UNIFORMS;
/// A fragment uniform the link moved into the vertex shader whose words
/// are not in the fragment stage's block or do not fit the vertex stage's.
#[cfg(feature = "mali-bifrost")]
pub const INVALID_MOVED: &str = "mali jm: a fragment uniform the link moved into the vertex shader is outside a block";
/// A build without the arch-7 compile.
#[cfg(not(feature = "mali-bifrost"))]
pub const NOT_BUILT_JM_COMPILE: &str = "mali jm: this build has no arch-7 compile (feature mali-bifrost)";
/// A compiled stage that reads a sysval the job manager's draw does not
/// fill (it fills the viewport's, the blend constants and the textures'
/// sizes).
#[cfg(feature = "mali-bifrost")]
pub const NOT_BUILT_JM_SYSVAL: &str = product_bifrost::NOT_FED_SYSVAL;
/// A compiled stage's pushed word of a kind the draw does not fill.
#[cfg(feature = "mali-bifrost")]
pub const NOT_BUILT_JM_PUSH: &str = product_bifrost::NOT_FED_PUSH;
/// A varying that is not a 16- or 32-bit vector at a generic location
/// (a built-in slot).
#[cfg(feature = "mali-bifrost")]
pub const NOT_BUILT_JM_VARYING: &str = product_bifrost::NOT_FED_VARYING;
/// A vertex input at a non-generic slot.
#[cfg(feature = "mali-bifrost")]
pub const NOT_BUILT_JM_ATTRIBUTE: &str = product_bifrost::NOT_FED_ATTRIBUTE;

/// The clear quad's fragment shader on an arch-7 GPU: the clear colour
/// from its one uniform, a highp one, as Mesa's clear shader reads it
/// (`st_nir_make_clearcolor_shader`, Mesa 26.2.1
/// src/mesa/state_tracker/st_nir_builtins.c:138-159: an fp32 uniform into
/// FRAG_RESULT_COLOR), so its four words are pushed as Mesa's are, and an
/// fp32 output. An fp16 one rounds the colour before the blend unit makes
/// it 8 bits: 0.1 is 25 there and 26 as the clear value of a frame's
/// start, an edge between two clears of one colour. The words of an
/// integer target's clear reach its BLEND whole too. Arch 10 keeps
/// [`CLEAR_FS`].
#[cfg(not(feature = "report-es2"))]
const CLEAR_FS_FP32: &[u8] = b"#version 300 es\nprecision highp float;\nuniform vec4 u_color;\n\
      layout(location = 0) out vec4 o0;\nvoid main() { o0 = u_color; }\n\0";
/// A `report-es2` build refuses GLSL ES 3.00, and GLSL ES 1.00 declares
/// gl_FragColor mediump (section 7.2): the output stays fp16
/// (jm_ref/gl/es2.allow `clear-fp16`).
#[cfg(feature = "report-es2")]
const CLEAR_FS_FP32: &[u8] =
    b"precision highp float;\nuniform vec4 u_color;\nvoid main() { gl_FragColor = u_color; }\n\0";

/// The back end's state on an arch-7 GPU.
pub(super) struct JmState {
    gpu_id: u32,
    ctx: jm::frame::Context,
    /// Where the context's memory has [`black_faces`], for every sampler
    /// with no texels: one address, so that two draws with one are alike.
    #[cfg(feature = "mali-bifrost")]
    black: u64,
    threads: Option<frame::GpuThreads>,
    open: Option<JmFrame>,
    /// The table arch 7's stands in for ([`enter_jm_table`]).
    base: *const YakoglBackend,
}

/// The shutdown of an arch-7 GPU: its table goes.
pub(super) fn leave(j: &JmState) {
    leave_jm_table(j.base);
}

/// The frame being recorded.
struct JmFrame {
    slot: usize,
    /// The slot's arenas and its varying pool ([`jm_arenas`]), open for as
    /// long as the frame, as Mesa's batch keeps its pools: a draw goes on
    /// where the last one stopped. The frame alone reaches the slot's memory
    /// and the copies ([`ArenaCopies`]) through them while it is open; its
    /// submit takes them with it.
    arenas: Arenas<'static>,
    vary: Pool<'static>,
    frame: JmOpen,
    key: TargetKey,
    /// The draws' target (read by the arch-7 compile's draws, and by a
    /// split's next frame).
    target: frame::Target,
    /// A frame of no colour target ([`open_frame`]'s `no_colour`).
    no_colour: bool,
    /// The depth/stencil attachment, as on arch 10 (`OpenZs`).
    zs: Option<OpenZs>,
    /// A draw of the frame tested or wrote depth or stencil: the frame
    /// writes its attachment back (arch 10's `OpenFrame::uses_zs`).
    uses_zs: bool,
    /// The GL core's record of the frame's last draw, by its address, while
    /// that draw may be drawn again ([`repeat`]).
    last: Option<LastDraw>,
    /// [`JmState::black`].
    #[cfg(feature = "mali-bifrost")]
    black: u64,
    /// The blend shader each target's slot got last in the frame's code, and
    /// its address: a draw of the same blend names it (Mesa uploads one once,
    /// pan_blend_cso.c).
    #[cfg(feature = "mali-bifrost")]
    blend: [Option<(crate::shaderc::online::mali::blend::Key, u64)>; frame::MAX_COLOUR_TARGETS],
}

/// See [`JmFrame::last`].
#[derive(Clone, Copy)]
struct LastDraw {
    record: *const GlesDraw,
    /// The link moved fragment uniforms into the vertex shader.
    moved: bool,
}

/// Where a frame stood before a draw.
struct FrameMark {
    frame: jm::frame::Mark,
    arenas: ArenaMarks,
    vary: PoolMark,
}

impl JmFrame {
    fn mark(&self) -> FrameMark {
        FrameMark { frame: self.frame.frame.mark(), arenas: self.arenas.mark(), vary: self.vary.mark() }
    }

    /// The draw since `m` is refused: what it took is given back.
    fn undo(&mut self, m: FrameMark) {
        self.frame.frame.undo(m.frame);
        self.arenas.undo(m.arenas);
        self.vary.undo(m.vary);
        self.frame.programs.forget_from(self.arenas.code.top());
        self.last = None;
        #[cfg(feature = "mali-bifrost")]
        {
            self.blend = Default::default();
        }
    }
}

/// What the bring-up says in a build that reports ES 3.0, of which this path
/// draws a part so far (tools/mali/panfrost/README.md, "What the G31
/// supports").
#[cfg(not(feature = "report-es2"))]
pub(super) const ES3_NOT_COMPLETE: &str =
    "mali: warning: GL ES 3.0 on this GPU (arch 7) is not complete; build with report-es2 for GL ES 2.0";

/// The bring-up on an arch-7 GPU whose `OSAL_QUERY_MALI_GPU` answer is
/// `gpu` ([`bring_up`] for arch 10).
pub(super) fn bring_up(g: &mut MaliState, gpu: &OsalMaliGpu) -> Result<(), i32> {
    let mut heap = OsalMaliJmHeap::default();
    query(OSAL_QUERY_MALI_JM_HEAP, &mut heap)?;
    if heap.gpu == 0 || heap.size == 0 {
        glog!("{} (jm heap {:#x} of {:#x})", INVALID_OSAL_ANSWER, heap.gpu, heap.size);
        return Err(-EINVAL);
    }
    let Some(model) = super::super::model::model(gpu.gpu_id, gpu.core_features) else {
        glog!("{} (gpu_id {:#010x}, core_features {:#x})", NOT_BUILT_GPU_MODEL, gpu.gpu_id, gpu.core_features);
        return Err(-ENODEV);
    };
    g.model = Some(model);
    /* `THREAD_MAX_THREADS`, `THREAD_TLS_ALLOC` and the present cores
     * (`jm::gpu_threads`): optional, as on arch 10 */
    let threads = query_jm_threads();
    glog!(
        "mali: gpu_id {:#010x} ({}, arch 7, job manager), tiler_features {:#x}; tiler heap {:#x} of {:#x}",
        gpu.gpu_id,
        model.name,
        gpu.tiler_features,
        heap.gpu,
        heap.size
    );
    #[cfg(not(feature = "report-es2"))]
    glog_once!("{}", ES3_NOT_COMPLETE);
    alloc(CONTEXT_BYTES, OSAL_MEM_DATA, &mut g.context)?;
    for s in 0..SLOTS {
        for (r, &(_, size, flags)) in REGIONS.iter().enumerate() {
            alloc(size, flags, &mut g.slots[s].mem[r])?;
        }
    }
    alloc(QUERY_BYTES, OSAL_MEM_DATA, &mut g.queries)?;
    // SAFETY: just allocated; nothing has been submitted.
    let mut ctx_arena = Arena::new("context", g.context.gpu, unsafe { bytes_of(&g.context) }).map_err(|e| {
        glog!("{}", e);
        -EINVAL
    })?;
    let ctx = Jm::build_context(
        &mut ctx_arena,
        Heap { gpu: heap.gpu, chunk_size: 0, size: heap.size },
        0,
        Jm::tiler_max_levels(gpu.tiler_features),
        model.tile_budget(),
    )
    .map_err(frame_error)?;
    #[cfg(feature = "mali-bifrost")]
    let black = ctx_arena.upload(&black_faces(), u64::from(TEXTURE_ROW_ALIGN)).map_err(|e| {
        glog!("{}", e);
        -EINVAL
    })?;
    note_high_water(&mut g.high_water[5], "context", ctx_arena.high_water(), ctx_arena.capacity());
    // SAFETY: the context buffer, written above.
    unsafe { osal::cache_flush(g.context.cpu, g.context.size) };
    /* before the clear program below: its compile reads the limits */
    let base = enter_jm_table();
    g.jm = Some(JmState {
        gpu_id: gpu.gpu_id,
        ctx,
        #[cfg(feature = "mali-bifrost")]
        black: black.gpu,
        threads,
        open: None,
        base,
    });
    /* every compile from now on is for this GPU: a stage's record is its
     * reflection and glLinkProgram compiles the program with the Bifrost
     * compile; no Valhall code is generated (src/shaderc/online/
     * mali_codegen.rs `arch7_gpu`). No program is linked before the
     * bring-up (`eglInitialize`) */
    #[cfg(feature = "mali-bifrost")]
    crate::shaderc::online::mali_codegen::set_arch7_gpu(gpu.gpu_id);
    /* the clear quad's program, linked through the shader back end as an
     * application's, which compiles it for the GPU */
    g.clear_program = build_clear_program(CLEAR_FS_FP32);
    /* those of a frame of several targets, as on arch 10 ([`CLEAR_FS_MRT`];
     * their outputs are highp ones as this one's); an OpenGL ES 2.0 build
     * compiles no GLSL ES 3.00 and refuses such a clear by name */
    if !crate::REPORT_ES2 {
        for (p, fs) in g.clear_programs_mrt.iter_mut().zip(CLEAR_FS_MRT) {
            *p = build_clear_program(fs);
        }
    }
    Ok(())
}

/// [`query_threads`] with `THREAD_TLS_ALLOC` (`jm::gpu_threads`, Mesa's
/// arch-7 reading, panfrost_kmod.c:104-174).
fn query_jm_threads() -> Option<frame::GpuThreads> {
    let q = osal::ops().and_then(|o| o.query)?;
    let mut t = OsalMaliThreads::default();
    // SAFETY: `t` is a valid exclusive out-parameter of the size passed.
    let rc = unsafe {
        q(
            OSAL_QUERY_MALI_THREADS,
            (&mut t as *mut OsalMaliThreads).cast::<c_void>(),
            core::mem::size_of::<OsalMaliThreads>(),
        )
    };
    (rc == 0 && t.max_threads != 0 && t.shader_present != 0)
        .then(|| jm::gpu_threads(t.max_threads, t.tls_alloc, t.shader_present))
}

/// The arenas of slot `slot` resumed at `tops`, and its varying pool at
/// `vary`: the slot's `mem[4]` (arch 10's command stream region) and the
/// chunks grown after it ([`grow_varyings`]).
///
/// # Safety
/// As [`slot_arenas`].
unsafe fn jm_arenas<'m>(
    slot: &Slot,
    tops: Tops,
    vary: PoolTop,
    of: ArenasOf,
) -> Result<(Arenas<'m>, Pool<'m>), FrameError> {
    /* what the draws leave free for the frame's end */
    let reserve = |r: usize| match (of, r) {
        (ArenasOf::Draws, 0) => END_DESC_BYTES,
        (ArenasOf::Draws, 2) => END_CODE_BYTES,
        _ => 0,
    };
    let mk = |r: usize, top: usize| {
        let m = &slot.mem[r];
        // SAFETY: the caller's contract.
        let bytes = unsafe { bytes_of(m) };
        let len = bytes.len().saturating_sub(reserve(r));
        Arena::resume(REGIONS[r].0, m.gpu, &mut bytes[..len], top)
    };
    let chunks = core::array::from_fn(|k| {
        let m = if k == 0 { &slot.mem[1] } else { &slot.data_chunks[k - 1] };
        // SAFETY: the caller's contract; a chunk not grown has no memory.
        (!m.cpu.is_null()).then(|| (m.gpu, unsafe { bytes_of(m) }))
    });
    /* the program table compares each draw's programs with the ones in the
     * code arena (`Jm::upload_program_cached`): from the CPU-side copy, as
     * on arch 10, never from the slot's uncached memory */
    // SAFETY: the caller's contract: no other reference to the copies is
    // live while the open frame's arenas are.
    let copies = unsafe { ARENA_COPIES.get() };
    let a = Arenas {
        /* the descriptors are composed in cached memory and go out a stage
         * at a time, the last of them at the frame's end (`Arenas::tops`) */
        desc: mk(0, tops.desc)?.with_stage(&mut copies.stage.0),
        data: Pool::resume(REGIONS[1].0, chunks, tops.data)?,
        // SAFETY: the caller's contract.
        code: unsafe { copied_arena(slot, 2, tops.code, reserve(2), &mut copies.code) }?,
        spds: mk(3, tops.spds)?,
    };
    let vchunks = core::array::from_fn(|k| {
        let m = if k == 0 { &slot.mem[4] } else { &slot.vary_chunks[k - 1] };
        // SAFETY: the caller's contract; a chunk not grown has no memory.
        (!m.cpu.is_null()).then(|| (m.gpu, unsafe { bytes_of(m) }))
    });
    Ok((a, Pool::resume(VARYINGS, vchunks, vary)?))
}

/// Whose allocations [`jm_arenas`] makes arenas for. The draws' descriptor
/// and code arenas are shorter than the slot's memory by the frame end's
/// reserve, so a draw that does not fit is refused in its allocations,
/// before its job is linked into the chain ([`jm::job::Chain::add_job`]
/// writes the previous job's `Next`, which no rewind takes back), and a
/// frame that holds its draws can always be ended.
#[derive(Clone, Copy)]
enum ArenasOf {
    Draws,
    /// The frame's end, which has the whole of the slot's memory.
    End,
}

/// The descriptor bytes the draws leave for the frame's end: its
/// framebuffer descriptor, fragment job and preloads (several colour targets
/// with preload take about 2.4 KiB, four 4x targets about 4.3 KiB).
pub const END_DESC_BYTES: usize = 8 * 1024;

/// The code bytes the draws leave for the shaders the frame's end uploads.
pub const END_CODE_BYTES: usize = 8 * 1024;

/// The varying pool's label.
const VARYINGS: &str = "varyings";
/// The slab of a varying chunk grown after the first: Mesa's
/// `invisible_pool`, which holds the varying buffers, takes BOs of
/// `MAX2(65536, sz)` (G/pan_job.c:84-86, pan_mempool.c:162-164). Mesa's
/// pool takes as many as the batch needs; this one has a fixed number of
/// places, so a chunk is as large as all before it together, up to
/// [`VARY_SLAB_MOST`], where the OSAL has the memory: a frame of many small
/// draws ends with its descriptors, not with its varyings, and asks the OSAL
/// a few times instead of once every 64 KiB.
const VARY_SLAB: usize = 65536;

/// The largest slab of a varying chunk; a larger block has a chunk of its
/// own size. A slot keeps its chunks, so after one draw of megabytes of
/// varyings each chunk as large as all before it would take tens of them.
const VARY_SLAB_MOST: usize = 1024 * 1024;

/// Grow the open frame's pool `label` (its data or its varyings) by a
/// chunk for a block of `need` bytes aligned to `align`, as arch 10's
/// `grow_data`: a frame's varying buffers grow with its vertices (one
/// draw of 6144 vertices takes 96 KiB of positions alone), where Mesa's
/// pool takes another BO. False when the pool cannot grow.
fn grow_pool(g: &mut MaliState, label: &str, need: usize, align: u64) -> bool {
    let MaliState { jm, slots, .. } = &mut *g;
    let Some(j) = jm.as_mut() else { return false };
    let Some(o) = j.open.as_mut() else { return false };
    let first = o.frame.draws == 0;
    let slot = &mut slots[o.slot];
    let (tops, vary) = (o.arenas.tops(), o.vary.top());
    let grown = if label == VARYINGS {
        let held: usize = slot.mem[4].size + slot.vary_chunks.iter().map(|m| m.size).sum::<usize>();
        [(held.clamp(VARY_SLAB, VARY_SLAB_MOST), false), (VARY_SLAB, first)]
            .into_iter()
            .any(|(slab, first)| grow_chunks(&mut slot.vary_chunks, vary.chunk, VARYINGS, slab, need, align, first))
    } else if label == REGIONS[1].0 {
        grow_chunks(&mut slot.data_chunks, tops.data.chunk, REGIONS[1].0, DATA_BYTES, need, align, first)
    } else {
        return false;
    };
    /* the frame's arenas again, over the slot as it is now: a chunk that was
     * too small may be gone, whether or not a new one came */
    // SAFETY: the open frame's slot; the arenas made before are replaced.
    match unsafe { jm_arenas(slot, tops, vary, ArenasOf::Draws) } {
        Ok(made) => (o.arenas, o.vary) = made,
        Err(e) => {
            j.open = None;
            frame_open_to_osal(false);
            backend::note_work_lost(FRAME_LOST, frame_error(e));
            return false;
        }
    }
    grown
}

/// Record one draw's or clear's part of the open frame on an arch-7 GPU
/// ([`record_in`] for arch 10).
pub(super) fn record_in(g: &mut MaliState, d: &GlesDraw) -> Result<(), Fail> {
    /* whatever becomes of `d`, the draw before it is no longer the last:
     * `add_draw` says which draw may be drawn again */
    if let Some(o) = open_mut(g) {
        o.last = None;
    }
    check(d)?;
    if !g.up || g.jm.is_none() {
        glog_once!("{}", NO_MALI_OSAL);
        return Err(Fail::Errno(-ENODEV));
    }
    let gpu_id = g.jm.as_ref().map_or(0, |j| j.gpu_id);
    /* a draw's programs are found (or refused) before the frame is
     * touched, as on arch 10 */
    if d.index_count != 0 {
        programs::check(d, gpu_id)?;
    }
    /* a depth-only draw's frame has no colour target: as on arch 10, its
     * target is the depth/stencil size at no address, no row stride, and
     * RGBA8, the format of Mesa's dummy render target
     * (`jm::frame::begin_frame_depth_only`) */
    let no_colour = depth_only(d);
    let format = if no_colour { frame::TargetFormat::Rgba8888 } else { target_format(d)? };
    let row_stride = if no_colour { 0 } else { target_row_stride(d, 0, format)? };
    let key = TargetKey::of(d, row_stride, format);
    if open_of(g).is_some_and(|o| o.key != key) {
        let rc = end_open(g);
        if rc != 0 {
            return Err(Fail::Errno(rc));
        }
    }
    let target = frame::Target {
        gpu: d.target_gpu,
        width: d.target_w,
        height: d.target_h,
        row_stride,
        format,
        samples: u32::from(d.samples.max(1)),
    };
    /* the targets a colour clear reaches, as on arch 10: every one, or
     * those of the draw buffers a glClearBuffer names. With no colour target
     * there is no colour to clear */
    let every = ((1u32 << (1 + key.more.iter().flatten().count())) - 1) as u8;
    let reached = match d.clear_target_mask {
        0 => every,
        _ if key.more[0].is_none() => every,
        m => dense_clear_mask(d, m) & every,
    };
    let do_clear = d.do_clear && !no_colour && reached != 0;
    /* the clear's parts, as on arch 10 ([`super::record_in`]): a whole one
     * is a start value while nothing of the frame has used its buffer; any
     * other is drawn, by the clear quad */
    let colour_whole = do_clear && !d.clear_quad && colour_clear_mask(d) == 0xf;
    let ds_whole = [d.do_clear_depth && !d.clear_quad, d.do_clear_stencil && !d.clear_quad];
    let values = [d.clear_depth.to_bits(), u32::from(d.clear_stencil)];
    let mut quad = QuadBuffers { colour: false, depth: false, stencil: false };
    if let Some(draws) = open_of(g).map(|o| o.frame.draws) {
        if do_clear {
            if colour_whole && draws == 0 {
                start_clear(g, reached, d.clear_rgba);
            } else {
                quad.colour = true;
            }
        }
    } else if colour_whole {
        /* the targets the clear does not reach start from their old images */
        open_frame(g, key, target, None, false)?;
        start_clear(g, reached, d.clear_rgba);
    } else if d.index_count == 0 && !do_clear && !d.clear_quad {
        /* a whole depth/stencil clear and no frame: the plane's value for
         * the next frame */
        for (aspect, whole) in ds_whole.iter().enumerate() {
            let (id, gen) = key.objects[aspect];
            let size = (key.ds_w, key.ds_h);
            if *whole && id != 0 && set_plane(g, id, gen, aspect, Plane::cleared(values[aspect]), 0, size).is_err() {
                return Err(Fail::Errno(ds_retention::refuse("mali", id, PLANES)));
            }
        }
        return Ok(());
    } else {
        /* no whole colour clear: the frame starts from the old image (the
         * colour preload, Mesa's pan_fb_preload.c), and a part clear is
         * drawn into it; a depth or stencil clear quad writes no colour
         * (st_cb_clear.c:224-240). A frame of no colour target has none
         * to keep (Mesa's dummy render target) */
        open_frame(g, key, target, None, no_colour)?;
        quad.colour = do_clear;
    }
    if let Some(o) = open_mut(g) {
        let uses_zs = o.uses_zs;
        for aspect in 0..2 {
            let cleared = [d.do_clear_depth, d.do_clear_stencil][aspect];
            let Some(z) = o.zs.as_mut().filter(|_| cleared && o.key.objects[aspect].0 != 0) else {
                continue;
            };
            if ds_whole[aspect] && !uses_zs {
                z.start[aspect] = Start::Value(values[aspect]);
            } else if aspect == 0 {
                quad.depth = true;
            } else {
                quad.stencil = true;
            }
        }
    }
    if quad.colour || quad.depth || quad.stencil {
        /* the clear quad (`clear_quad_draw`), its program compiled for the
         * GPU at its link in the bring-up, as an application's */
        if !g.clear_program.built {
            return Err(FrameError::NotBuilt(NOT_BUILT_CLEAR_PROGRAM).into());
        }
        /* in a frame of several slots, the program of its slot count, one
         * output a slot */
        let slots = 1 + key.more.iter().flatten().count() + key.empty.count_ones() as usize;
        let p = if quad.colour && slots > 1 { g.clear_programs_mrt[slots - 2] } else { g.clear_program };
        if !p.built {
            let why = if key.empty & 1 != 0 { NOT_BUILT_SHIFTED_CLEAR } else { NOT_BUILT_TARGETS_CLEAR };
            return Err(FrameError::NotBuilt(why).into());
        }
        let vertices = clear_quad_vertices(d.clear_depth);
        let colour = d.clear_rgba;
        let q = clear_quad_draw(d, quad, &p, &vertices, &colour);
        programs::check(&q, gpu_id)?;
        add_draw(g, &q, true)?;
    }
    if d.index_count != 0 {
        add_draw(g, d, false)?;
    }
    Ok(())
}

fn open_of(g: &MaliState) -> Option<&JmFrame> {
    g.jm.as_ref().and_then(|j| j.open.as_ref())
}

fn open_mut(g: &mut MaliState) -> Option<&mut JmFrame> {
    g.jm.as_mut().and_then(|j| j.open.as_mut())
}

/// A whole colour clear before any draw of the open frame: the start value
/// of the targets in `reached` (bit k: the k-th target with memory), instead
/// of their old images (Mesa's `fb->rts[i].clear`).
fn start_clear(g: &mut MaliState, reached: u8, rgba: [f32; 4]) {
    if let Some(o) = open_mut(g) {
        for (_, rt) in o.frame.frame.rts.iter_mut().flatten().enumerate().filter(|(k, _)| reached >> k & 1 != 0) {
            rt.clear = Some(rgba);
        }
    }
}

/// Open a frame of `target` and the key's other targets in the next slot,
/// from a whole clear to `clear`, or from the targets' old images (`None`:
/// the colour preload); with `no_colour` a frame of no colour target
/// over `target`'s size (Mesa's dummy render target).
fn open_frame(
    g: &mut MaliState,
    key: TargetKey,
    target: frame::Target,
    clear: Option<[f32; 4]>,
    no_colour: bool,
) -> Result<(), Fail> {
    let (more, n) = colour_targets(&key);
    /* refused here, at the draw, rather than when the frame ends */
    if !no_colour && !core::iter::once(&target).chain(&more[..n]).all(frame::Target::on_texture_rows) {
        return Err(FrameError::NotBuilt(frame::NOT_BUILT_PRELOAD_STRIDE).into());
    }
    let i = g.next;
    if let Err((rc, why)) = wait_slot(g, i) {
        backend::note_work_lost(why, rc);
        return Err(Fail::Errno(rc));
    }
    // SAFETY: the slot is free of the GPU since the wait above.
    let (mut a, mut vary) = unsafe { jm_arenas(&g.slots[i], Tops::ZERO, PoolTop::ZERO, ArenasOf::Draws) }?;
    let frame = if no_colour {
        Jm::begin_frame_depth_only(&mut a.desc, &mut vary, &target)?
    } else {
        Jm::begin_frame_slots(&mut a.desc, &mut vary, &target, clear, &more[..n], empty_slots(&key))?
    };
    let zs = key.has_zs().then(|| OpenZs {
        buf: usize::MAX,
        start: [start_of(g, &key, 0), start_of(g, &key, 1)],
        written: [false; 2],
    });
    let open = JmFrame {
        slot: i,
        arenas: a,
        vary,
        frame,
        key,
        target,
        no_colour,
        zs,
        uses_zs: false,
        last: None,
        #[cfg(feature = "mali-bifrost")]
        black: g.jm.as_ref().map_or(0, |j| j.black),
        #[cfg(feature = "mali-bifrost")]
        blend: Default::default(),
    };
    if let Some(j) = g.jm.as_mut() {
        j.open = Some(open);
    }
    frame_open_to_osal(true);
    Ok(())
}

/// One GL draw into the open frame, or with `quad` the clear quad's; a
/// refusal leaves the frame as it was.
fn add_draw(g: &mut MaliState, d: &GlesDraw, quad: bool) -> Result<(), Fail> {
    /* the depth/stencil attachment the draw uses: its pair's buffer, made
     * at the frame's first use. A plane a past frame of this pair drew is
     * preloaded at the frame's end (`Start::Unloaded`); one another pair's
     * buffer holds is copied into this pair's first, as on arch 10
     * (`take_plane`, docs/notes/mali-zs-sharing.md), and is then preloaded
     * as any */
    let zs = depth_stencil_state(d);
    if zs.uses_attachment() {
        let o = open_of(g).ok_or(FrameError::Invalid(frame::INVALID_OPEN_FRAME))?;
        let (key, mut z) = (o.key, o.zs.ok_or(FrameError::Invalid(frame::INVALID_NO_ZS))?);
        if z.start.contains(&Start::Elsewhere) {
            if z.buf == usize::MAX {
                z.buf = zs_buffer(g, &key)?;
            }
            for aspect in 0..2 {
                if z.start[aspect] == Start::Elsewhere {
                    take_plane(g, &key, z.buf, aspect)?;
                    z.start[aspect] = Start::Unloaded;
                }
                /* each plane taken is recorded at once */
                if let Some(o) = open_mut(g) {
                    o.zs = Some(z);
                }
            }
        }
        if z.buf == usize::MAX {
            z.buf = zs_buffer(g, &key)?;
            if let Some(o) = open_mut(g) {
                o.zs = Some(z);
            }
        }
    }
    /* the sampled textures as on arch 10: a render into one still running
     * is waited for, a depth texture reads its buffer's view */
    texture_ready(g, d)?;
    let key = open_of(g).ok_or(FrameError::Invalid(frame::INVALID_OPEN_FRAME))?.key;
    let mut room = core::mem::MaybeUninit::uninit();
    let views = depth_views(g, d, &key, &mut room)?;
    /* the query counts the application's draws, not a clear */
    let counter = if quad { None } else { query_counter(g, d.occlusion_query) };
    let j = g.jm.as_mut().ok_or(FrameError::Invalid(frame::INVALID_OPEN_FRAME))?;
    let o = j.open.as_mut().ok_or(FrameError::Invalid(frame::INVALID_OPEN_FRAME))?;
    /* the frame is drawn into where it is, not in a copy of it (2 KiB, each
     * way, a draw); a refused draw puts back what it changed */
    let before = o.mark();
    let drawn = programs::draw(d, quad, counter, j.gpu_id, &j.ctx, views, o);
    match drawn {
        Err(_) => o.undo(before),
        Ok(job) => {
            let in_place =
                read_in_place(&d.vs_textures, d.num_vs_textures) && read_in_place(&d.textures, d.num_textures);
            o.last = job.filter(|_| !quad && in_place).map(|moved| LastDraw { record: d, moved });
        }
    }
    let (key, target, no_colour, draws) = (o.key, o.target, o.no_colour, o.frame.draws);
    match drawn {
        Ok(_) => {
            if zs.uses_attachment() {
                o.uses_zs = true;
                if let Some(z) = o.zs.as_mut() {
                    let w = writes(&zs);
                    z.written = [z.written[0] || w[0], z.written[1] || w[1]];
                }
            }
            Ok(())
        }
        /* a block that does not fit the frame's data or varyings: the
         * pool grows by a chunk that holds it and the draw is made again
         * (every block of the frame stays where it is) */
        Err(FrameError::Arena(ArenaError::Full { label, need, align, .. })) if grow_pool(g, label, need, align) => {
            add_draw(g, d, quad)
        }
        /* the frame's room is spent by its earlier draws (its descriptor
         * arena, which does not grow): submit it and go on in a fresh frame
         * of the same target from its image, as arch 10 does
         * (`add_to_open`) and as `backend::draw`'s contract asks (a draw
         * that does not fit the open frame is never an error); a draw that
         * does not fit an empty frame is refused as it is. Mesa's batch
         * grows instead (its pools take more BOs) and splits only past
         * 10000 draws (pan_cmdstream.c:3538-3548); the descriptor arena
         * ends a frame long before that, which also keeps its job chain
         * far under the Job Header's 16-bit index
         * ([`jm::job::INVALID_JOB_INDEX`]) */
        Err(e) if draws > 0 && no_room(&e) => {
            let rc = end_open(g);
            if rc != 0 {
                return Err(Fail::Errno(rc));
            }
            open_frame(g, key, target, None, no_colour)?;
            add_draw(g, d, quad)
        }
        Err(e) => Err(e.into()),
    }
}

/// The open frame's last draw again, `d` its record with the new indices and
/// what is `other` ([`crate::gl::hooks::RepeatDraw`]). What the frame knows of its draws
/// (that one uses the depth/stencil attachment, the thread storage) it knows
/// from that one. False when the last draw is not `d`'s or left no job to
/// repeat, and when the frame has no room: the draw then comes as any other,
/// which makes the room.
pub(super) fn repeat(g: &mut MaliState, d: &GlesDraw, other: Other) -> bool {
    let Some(j) = g.jm.as_mut() else { return false };
    let Some(o) = j.open.as_mut() else { return false };
    let Some(last) = o.last.filter(|l| core::ptr::eq(l.record, d)) else { return false };
    let before = o.mark();
    match programs::repeat(d, other, last.moved, j.gpu_id, o) {
        Ok(true) => {
            o.frame.draws += 1;
            true
        }
        Ok(false) => false,
        Err(_) => {
            o.undo(before);
            false
        }
    }
}

/// End the open frame, if any, and submit it ([`end_open`] for arch 10).
pub(super) fn end_open(g: &mut MaliState) -> i32 {
    if open_of(g).is_none() {
        return 0;
    }
    let rc = submit_open(g);
    frame_open_to_osal(false);
    rc
}

fn submit_open(g: &mut MaliState) -> i32 {
    let Some(j) = g.jm.as_mut() else { return 0 };
    let Some(mut o) = j.open.take() else { return 0 };
    let (ctx, threads, gpu_id) = (j.ctx, j.threads, j.gpu_id);
    let lost = |rc: i32| {
        backend::note_work_lost(FRAME_LOST, rc);
        rc
    };
    /* the draws' thread-local storage, in the slot's own buffer */
    if o.frame.frame.tls_size != 0 {
        let Some(threads) = threads else { return lost(frame_error(FrameError::NotBuilt(NOT_BUILT_THREAD_COUNTS))) };
        let Some(bytes) = Jm::tls_total_bytes(o.frame.frame.tls_size, threads).and_then(|b| b.checked_add(4096)) else {
            return lost(frame_error(FrameError::NotBuilt(frame::NOT_BUILT_TLS_SIZE)));
        };
        let m = &mut g.slots[o.slot].tls;
        if m.cpu.is_null() || m.size < bytes {
            osal::gpu_free(m);
            if alloc(bytes, OSAL_MEM_DATA, m).is_err() {
                osal::gpu_free(m);
                return lost(frame_error(FrameError::NotBuilt(frame::NOT_BUILT_TLS_SIZE)));
            }
        }
        // SAFETY: the slot's own buffer, which the GPU does not read.
        let r = Arena::new("tls", m.gpu, unsafe { bytes_of(m) })
            .map_err(FrameError::from)
            .and_then(|mut arena| Jm::alloc_thread_storage(&mut o.frame, &mut arena, threads));
        if let Err(e) = r {
            return lost(frame_error(e));
        }
    }
    let slot = g.slots[o.slot];
    // SAFETY: the open frame's slot, which the GPU does not read until the
    // submit below.
    /* the attachment the frame writes back, when a draw used it: its
     * buffer and the values its planes start from (a clear's, else the
     * D24S8 defaults, as arch 10's `end_open`) */
    /* the planes a past frame drew, which the depth/stencil frame shader
     * loads; the others start from their values (Mesa preloads what the
     * batch does not clear, pan_job.c:629-651) */
    let zs_kept = match o.zs {
        Some(z) if o.uses_zs => z.start.map(|s| s == Start::Unloaded),
        _ => [false; 2],
    };
    let zs = match o.zs {
        Some(z) if o.uses_zs => {
            let buf = &g.zsbufs[z.buf];
            let value = |s: Start, default: u32| if let Start::Value(v) = s { v } else { default };
            Some(frame::ZsAttachment {
                gpu: buf.mem.gpu,
                row_stride: buf.row_stride(),
                clear_depth: f32::from_bits(value(z.start[0], 1.0f32.to_bits())),
                clear_stencil: value(z.start[1], 0) as u8,
            })
        }
        _ => None,
    };
    let (tops, vary) = (o.arenas.tops(), o.vary.top());
    let built = unsafe { jm_arenas(&slot, tops, vary, ArenasOf::End) }.and_then(|(mut a, _vary)| {
        let end = programs::end_frame(&mut o, &mut a, &ctx, gpu_id, zs, zs_kept)?;
        Ok((end, a.tops()))
    });
    let (end, tops) = match built {
        Ok(t) => t,
        Err(e) => return lost(frame_error(e)),
    };
    let used = [tops.desc, tops.data.tops[0], tops.code, tops.spds, 0];
    for (r, &(label, size, _)) in REGIONS.iter().enumerate() {
        note_high_water(&mut g.high_water[r], label, used[r], size);
        // SAFETY: the slot's buffer; `used` is within it.
        unsafe { osal::cache_flush(slot.mem[r].cpu, used[r]) };
    }
    for (m, &n) in slot.data_chunks.iter().zip(&tops.data.tops[1..]) {
        if n != 0 {
            // SAFETY: a grown data chunk of the slot; its top is within it.
            unsafe { osal::cache_flush(m.cpu, n) };
        }
    }
    if !slot.tls.cpu.is_null() && o.frame.storage.is_some() {
        // SAFETY: the slot's thread storage, which the CPU never wrote; the
        // flush only orders it.
        unsafe { osal::cache_flush(slot.tls.cpu, slot.tls.size) };
    }
    let kick = OsalMaliJobKick { vertex_tiler: end.kick.vertex_tiler, fragment: end.kick.fragment };
    let Some(s) = osal::ops().and_then(|o| o.submit) else { return lost(-ENODEV) };
    // SAFETY: `kick` is a live OsalMaliJobKick of the size passed.
    let fence =
        unsafe { s((&kick as *const OsalMaliJobKick).cast::<c_void>(), core::mem::size_of::<OsalMaliJobKick>()) };
    if fence < 0 {
        glog_once!(
            "mali jm: submit of the chain at {:#x} and the fragment job at {:#x} failed ({})",
            kick.vertex_tiler,
            kick.fragment,
            fence
        );
        return lost(-EIO);
    }
    g.kicks = kick_order::next(g.kicks);
    g.slots[o.slot].in_flight = Some(InFlight { kick: g.kicks, fence, wait_failed: false });
    g.next = (o.slot + 1) % SLOTS;
    if let Some(z) = o.zs {
        note_planes(g, &o.key, &z);
    }
    0
}

/// The programs: the one glLinkProgram compiled for the GPU, from the
/// record that holds it; the frame shaders, compiled at a frame's first
/// need and kept.
#[cfg(feature = "mali-bifrost")]
mod programs {
    extern crate alloc;
    use alloc::vec::Vec;

    use super::*;
    use crate::mali::arch::JmBinary;
    use crate::mali::draw::{DrawCall, PushWord, StageInfo, Sysval, UboRow};
    use crate::mali::genxml::v7::{Format, RegisterFileFormat, RgbComponentOrder};
    use crate::mali::jm::draw::{Output, Outputs};
    use crate::mali::jm::program::{
        AttributeBase, MessagePreload, Program as JmProgram, ProgramInfo, Secondary, Stage, Varying, VaryingSlot,
        MAX_BLEND_TYPES,
    };
    use crate::shaderc::online::mali::blend::Key as BlendKey;
    use crate::shaderc::online::mali::fau::FauWord;
    use crate::shaderc::online::mali::snir::blend_bifrost::{self, BifrostBlend};
    use crate::shaderc::online::mali::snir::io_vs;
    use crate::shaderc::online::mali::snir::preload_bifrost::{self, BifrostPreload, ColourType, Kept, COLOUR_TARGETS};
    use crate::shaderc::online::mali::snir::product_bifrost::{
        BiMessagePreload, BiPush, KeptProgram, KeptStage, VsVarying, VERT_ATTRIB_GENERIC0,
    };
    use crate::shaderc::online::mali::snir::AluType;

    /// `VARYING_SLOT_VAR0` (shader_enums.h).
    const VARYING_SLOT_VAR0: u8 = 32;

    /// One stage's tables, as [`ProgramInfo`] borrows them.
    struct Tables {
        sysvals: Vec<Sysval>,
        push: Vec<PushWord>,
        /// The uniform block's rows, when the stage reads it from memory.
        ubo: Vec<UboRow>,
        varyings: Vec<Varying>,
    }

    impl Tables {
        const EMPTY: Tables = Tables { sysvals: Vec::new(), push: Vec::new(), ubo: Vec::new(), varyings: Vec::new() };

        fn clear(&mut self) {
            self.sysvals.clear();
            self.push.clear();
            self.ubo.clear();
            self.varyings.clear();
        }
    }

    /// A draw's tables: both stages', (GL location, attribute record) of
    /// each record, and the scalar type of each record's variable.
    struct DrawTables {
        /// The program they are of ([`KeptProgram::serial`]); None while they
        /// are being filled, and when that was refused.
        of: Option<core::num::NonZeroU32>,
        vs: Tables,
        fs: Tables,
        attributes: Vec<(u8, u8)>,
        attribute_types: Vec<AttributeBase>,
    }

    /// The tables of the programs drawn last. A program's follow from its
    /// record alone, so they are made at its first draw and again only after
    /// this many others; the room of the ones they replace is used again, so
    /// a draw asks the allocator for nothing once each place has held the
    /// largest program.
    struct KeptTables {
        kept: [DrawTables; 4],
        next: usize,
    }

    static DRAW_TABLES: Global<KeptTables> = Global::new(KeptTables {
        kept: [const {
            DrawTables {
                of: None,
                vs: Tables::EMPTY,
                fs: Tables::EMPTY,
                attributes: Vec::new(),
                attribute_types: Vec::new(),
            }
        }; 4],
        next: 0,
    });

    /// A program as the frame builder reads it: the record's program, and
    /// its tables in the frame builder's types ([`KeptTables`]; made from the
    /// record, which the link compiled; nothing is compiled here).
    pub(super) struct Compiled<'k> {
        program: &'k KeptProgram<'k>,
        tables: &'k DrawTables,
    }

    /// The draw's program: the one its link compiled for GPU `gpu_id`,
    /// which the record of its fragment shader holds
    /// (`MaliShader::arch7`). A program without one (a record of another
    /// GPU's compile) is no program of this GPU.
    fn of(d: &GlesDraw, gpu_id: u32) -> Result<&KeptProgram<'_>, FrameError> {
        super::arch7_program(d).filter(|p| p.gpu_id == gpu_id).ok_or(FrameError::NotBuilt(NO_MALI_PROGRAM))
    }

    fn sysval(s: u32) -> Result<Sysval, FrameError> {
        match s {
            io_vs::PAN_SYSVAL_VIEWPORT_SCALE => Ok(Sysval::ViewportScale),
            io_vs::PAN_SYSVAL_VIEWPORT_OFFSET => Ok(Sysval::ViewportOffset),
            io_vs::PAN_SYSVAL_BLEND_CONSTANTS => Ok(Sysval::BlendConstants),
            _ => {
                let (texture, dims, array) =
                    io_vs::texture_size_sysval(s).ok_or(FrameError::NotBuilt(NOT_BUILT_JM_SYSVAL))?;
                Ok(Sysval::TextureSize { texture: texture as usize, dims: dims as usize, array })
            }
        }
    }

    /// Into `t`, the stage's sysvals, push words and uniform block: a word of the
    /// sysval buffer (UBO 1, `PAN_UBO_SYSVALS`) is a component of its
    /// 16-byte slot; one of the uniform block (UBO 0) is the GL uniform
    /// storage's dword (or two as fp16 halves) the compile named, which
    /// the draw copies as `panfrost_emit_const_buf` copies its relocations
    /// (pan_cmdstream.c:1590-1651); the block's rows when the stage reads
    /// it from memory. A stage naming a uniform buffer past those two is
    /// refused ([`NOT_BUILT_JM_UNIFORMS`]: ES 2.0 has no uniform blocks).
    fn stage_tables(s: &KeptStage, t: &mut Tables) -> Result<(), FrameError> {
        t.clear();
        for &v in s.sysvals {
            t.sysvals.push(sysval(v)?);
        }
        for p in s.push {
            t.push.push(match *p {
                BiPush::Sysval { offset } => {
                    PushWord::Sysval { sysval: usize::from(offset / 16), component: usize::from(offset % 16 / 4) }
                }
                BiPush::Uniform(FauWord::Uniform { dword }) => PushWord::Uniform { dword: usize::from(dword) },
                BiPush::Uniform(FauWord::UniformHalves { lo, hi }) => {
                    PushWord::UniformHalves { lo: usize::from(lo), hi: hi.map(usize::from) }
                }
                BiPush::Uniform(FauWord::FbWposYTransform(c)) => {
                    PushWord::FbWposYTransform { component: usize::from(c) }
                }
                BiPush::Uniform(_) => return Err(FrameError::NotBuilt(NOT_BUILT_JM_PUSH)),
            });
        }
        if s.ubo_count > 2 {
            return Err(FrameError::NotBuilt(NOT_BUILT_JM_UNIFORMS));
        }
        t.ubo.extend(s.ubo.iter().map(|r| UboRow { dword: r.dword, word: r.word, comps: r.comps, halves: r.halves }));
        Ok(())
    }

    /// `pan_varying_format` (src/panfrost/compiler/pan_nir_collect_varyings.c:
    /// 15-55: 32- and 16-bit floats, uints and ints) and the format table's
    /// entry for it (src/panfrost/lib/pan_format.c:434-547; on arch 7 R001
    /// and RG01 are RGB1, pan_format.h:305-306), as
    /// tools/mali/panfrost/src/tri.rs `varying_format` does for floats. A
    /// vertex shader's highp generic store is a uint (Mesa types every
    /// untrusted 32-bit flat access so, pan_nir_collect_varyings.c:155-173),
    /// and the fragment reads it at its own base type.
    fn varying_format(ty: AluType, ncomps: u8) -> Result<u32, FrameError> {
        use RgbComponentOrder as O;
        let row: [Format; 4] = match (ty.base(), ty.size()) {
            (AluType::FLOAT, 32) => [Format::R32F, Format::RG32F, Format::RGB32F, Format::RGBA32F],
            (AluType::UINT, 32) => [Format::R32UI, Format::RG32UI, Format::RGB32UI, Format::RGBA32UI],
            (AluType::INT, 32) => [Format::R32I, Format::RG32I, Format::RGB32I, Format::RGBA32I],
            (AluType::FLOAT, 16) => [Format::R16F, Format::RG16F, Format::RGB16F, Format::RGBA16F],
            (AluType::UINT, 16) => [Format::R16UI, Format::RG16UI, Format::RGB16UI, Format::RGBA16UI],
            (AluType::INT, 16) => [Format::R16I, Format::RG16I, Format::RGB16I, Format::RGBA16I],
            _ => return Err(FrameError::NotBuilt(NOT_BUILT_JM_VARYING)),
        };
        let (f, o) = match ncomps {
            1..=3 => (row[usize::from(ncomps) - 1], O::RGB1),
            4 => (row[3], O::RGBA),
            _ => return Err(FrameError::NotBuilt(NOT_BUILT_JM_VARYING)),
        };
        Ok(f.0 << 12 | o.0)
    }

    fn generic(location: u8) -> Result<VaryingSlot, FrameError> {
        location
            .checked_sub(VARYING_SLOT_VAR0)
            .map(VaryingSlot::Generic)
            .ok_or(FrameError::NotBuilt(NOT_BUILT_JM_VARYING))
    }

    /// `pan_blend_type_from_nir` (src/panfrost/lib/pan_blend.c:646-667); a
    /// target the program does not write has type 0, whose format is 0, F16
    /// (:649-650).
    fn blend_format(t: u8) -> RegisterFileFormat {
        let t = AluType(t);
        match (t.base(), t.size()) {
            _ if t.0 == 0 => RegisterFileFormat::F16,
            (AluType::FLOAT, 16) => RegisterFileFormat::F16,
            (AluType::INT, 32) => RegisterFileFormat::I32,
            (AluType::UINT, 32) => RegisterFileFormat::U32,
            (AluType::INT, 16) => RegisterFileFormat::I16,
            (AluType::UINT, 16) => RegisterFileFormat::U16,
            _ => RegisterFileFormat::F32,
        }
    }

    fn tables<'k>(p: &'k KeptProgram<'k>, all: &'k mut KeptTables) -> Result<Compiled<'k>, FrameError> {
        if let Some(i) = all.kept.iter().position(|t| t.of == Some(p.serial)) {
            return Ok(Compiled { program: p, tables: &all.kept[i] });
        }
        let i = all.next;
        all.next = (i + 1) % all.kept.len();
        let t = &mut all.kept[i];
        t.of = None;
        stage_tables(&p.vs.stage, &mut t.vs)?;
        stage_tables(&p.fs.stage, &mut t.fs)?;
        for v in p.vs.varyings {
            t.vs.varyings.push(match *v {
                VsVarying::Position => Varying { slot: VaryingSlot::Position, format: 0, offset: 0 },
                VsVarying::PointSize => Varying { slot: VaryingSlot::PointSize, format: 0, offset: 0 },
                VsVarying::Generic { location, alu_type, ncomps, offset } => {
                    Varying { slot: generic(location)?, format: varying_format(alu_type, ncomps)?, offset }
                }
            });
        }
        /* a fragment slot reads the vertex slot of its location: the base
         * type its own, the size and the count the vertex shader's
         * (`panfrost_bi_emit_varying_descs`, G/pan_cmdstream.c:2737-2824) */
        for &(location, ty) in p.fs.varyings {
            let vs = p.vs.varyings.iter().find_map(|v| match *v {
                VsVarying::Generic { location: l, alu_type, ncomps, offset } if l == location => {
                    Some((alu_type, ncomps, offset))
                }
                _ => None,
            });
            let slot = generic(location)?;
            t.fs.varyings.push(match vs {
                Some((vty, ncomps, offset)) => {
                    let t = AluType(ty.base().0 | vty.size());
                    Varying { slot, format: varying_format(t, ncomps)?, offset }
                }
                None => Varying { slot, format: Format::CONSTANT.0 << 12 | RgbComponentOrder::RGBA.0, offset: 0 },
            });
        }
        t.attributes.clear();
        t.attribute_types.clear();
        for (r, &(slot, base)) in p.vs.attributes.iter().enumerate() {
            let loc = slot.checked_sub(VERT_ATTRIB_GENERIC0).ok_or(FrameError::NotBuilt(NOT_BUILT_JM_ATTRIBUTE))?;
            t.attributes.push((loc, r as u8));
            t.attribute_types.push(match base {
                product_bifrost::AttributeBase::Float => AttributeBase::Float,
                product_bifrost::AttributeBase::Int => AttributeBase::Int,
                product_bifrost::AttributeBase::Uint => AttributeBase::Uint,
            });
        }
        t.of = Some(p.serial);
        Ok(Compiled { program: p, tables: t })
    }

    fn stage_info<'a>(t: &'a Tables, varying_bytes: u32, colour_outputs: u32) -> StageInfo<'a> {
        StageInfo {
            sysvals: &t.sysvals,
            push: &t.push,
            ubo: &t.ubo,
            varyings: t.varyings.len() as u32,
            varying_bytes,
            no_psiz_offset: None,
            colour_outputs,
            samples_texture: false,
            requires_helper_threads: false,
            can_discard: false,
            uses_flat_shading: false,
            writes_depth: false,
            writes_stencil: false,
            writes_coverage: false,
            writes_global: false,
        }
    }

    /// The two programs' descriptions, as the frame builder reads them
    /// (tools/mali/panfrost/tests/jm_tri.rs gives Mesa's for `pf_tri`).
    pub(super) fn infos<'c>(c: &'c Compiled<'_>) -> (ProgramInfo<'c>, ProgramInfo<'c>) {
        let (v, f) = (&c.program.vs, &c.program.fs);
        let vs = ProgramInfo {
            stage: Stage::Vertex,
            info: stage_info(&c.tables.vs, v.generic_size, 0),
            work_reg_count: v.stage.work_reg_count,
            preload: v.stage.preload,
            attribute_count: c.tables.attributes.len() as u32,
            attribute_types: &c.tables.attribute_types,
            varyings: &c.tables.vs.varyings,
            ubo_count: v.stage.ubo_count,
            texture_count: 0,
            sampler_count: 0,
            idvs: v.idvs,
            secondary: v.secondary.map(|(offset, work_reg_count, preload)| Secondary {
                offset,
                work_reg_count,
                preload,
            }),
            messages: [MessagePreload::default(); 2],
            wait_6: false,
            wait_7: false,
            blend_types: [RegisterFileFormat::F32; MAX_BLEND_TYPES],
            blend_returns: [0; MAX_BLEND_TYPES],
            untyped_colour_outputs: false,
            can_fpk: false,
            early_fragment_tests: false,
            tls_size: v.stage.tls_size,
        };
        let msg = |m: &BiMessagePreload| MessagePreload {
            enabled: m.enabled,
            texture: m.texture,
            fp16: m.fp16,
            varying_index: m.varying_index,
            texture_index: m.texture_index,
            num_components: m.num_components,
            skip: m.skip,
            zero_lod: m.zero_lod,
        };
        /* the colour targets the program's BLENDs write (`outputs_written`
         * names all 8 for gl_FragColor, `nir_lower_fragcolor`, whose
         * stores past the colour buffers the compile removed) */
        let colour_outputs =
            f.blend_types.iter().enumerate().fold(0u32, |m, (rt, &ty)| if ty != 0 { m | 1 << rt } else { m });
        let mut info = stage_info(&c.tables.fs, 0, colour_outputs);
        /* `contains_barrier` (pan_compiler.c:276) */
        info.requires_helper_threads = f.helper_threads;
        info.can_discard = f.can_discard;
        info.writes_depth = f.writes_depth;
        info.writes_stencil = f.writes_stencil;
        info.writes_coverage = f.writes_coverage;
        info.writes_global = f.writes_global;
        let fs = ProgramInfo {
            stage: Stage::Fragment,
            info,
            work_reg_count: f.stage.work_reg_count,
            preload: f.stage.preload,
            attribute_count: 0,
            attribute_types: &[],
            varyings: &c.tables.fs.varyings,
            ubo_count: f.stage.ubo_count,
            texture_count: 0,
            sampler_count: 0,
            idvs: false,
            secondary: None,
            messages: [msg(&f.messages[0]), msg(&f.messages[1])],
            wait_6: f.wait_6,
            wait_7: f.wait_7,
            blend_types: f.blend_types.map(blend_format),
            blend_returns: f.blend_returns,
            untyped_colour_outputs: false,
            /* `info.fs.can_fpk` (pan_compiler.c:269-271) */
            can_fpk: !f.writes_depth
                && !f.writes_stencil
                && !f.writes_coverage
                && !f.can_discard
                && f.outputs_read == 0,
            early_fragment_tests: false,
            tls_size: f.stage.tls_size,
        };
        (vs, fs)
    }

    /// The program of `d` for GPU `gpu_id`, so that a draw without one is
    /// refused before it touches the frame.
    pub(super) fn check(d: &GlesDraw, gpu_id: u32) -> Result<(), FrameError> {
        of(d, gpu_id).map(|_| ())
    }

    /// The frame shaders compiled so far, by what each draws back.
    static FRAME_SHADERS: Global<Vec<(Kept, BifrostPreload)>> = Global::new(Vec::new());

    /// The frame shader of `kept`, by its index in [`FRAME_SHADERS`]: built
    /// at a frame's first need, by our Bifrost compile from the NIR Mesa
    /// builds (src/shaderc/online/mali/snir/preload_bifrost.rs).
    fn frame_shader(kept: Kept, gpu_id: u32) -> Result<usize, FrameError> {
        // SAFETY: the back end's single-threaded contract; no other
        // reference to the table is live.
        let table = unsafe { FRAME_SHADERS.get() };
        if let Some(k) = table.iter().position(|(c, _)| *c == kept) {
            return Ok(k);
        }
        let p = crate::shaderc::online::store::with_scratch(|scratch| preload_bifrost::compile(kept, gpu_id, scratch))
            .ok_or(FrameError::NotBuilt(NOT_BUILT_JM_FRAME_SHADER))?
            .map_err(|e| {
                glog_once!("mali jm: the arch-7 compile refused a frame shader ({:?}): {:?}", kept, e);
                FrameError::NotBuilt(NOT_BUILT_JM_FRAME_SHADER)
            })?;
        table.push((kept, p));
        Ok(table.len() - 1)
    }

    /// The blend shaders compiled so far, newest first, at most
    /// [`BLEND_SHADERS`] (arch 10's bound, backend.rs): Mesa caches them
    /// on the key without the constants (pan_blend_cso.c:59-98), so one
    /// serves every glBlendColor; a full table drops its oldest.
    static JM_BLEND_SHADERS: Global<Vec<(BlendKey, BifrostBlend)>> = Global::new(Vec::new());

    /// `nir_type_float16`, `nir_type_float32`: the colour types a blend
    /// shader is built for (`col0_type`, the fragment program's
    /// `blend[0].type`, G/pan_context.c:210-216).
    const FLOAT16: u8 = 144;
    const FLOAT32: u8 = 160;
    /// `nir_type_int16`, `_int32`, `_uint16`, `_uint32`: an integer output's.
    const INT16: u8 = 18;
    const INT32: u8 = 34;
    const UINT16: u8 = 20;
    const UINT32: u8 = 36;

    /// The draw's blend into a target of `format`; None when it is off, as
    /// it is into an integer target (ES 3.0 4.1.7). A target without alpha
    /// reads 1 for it (st/mesa's `fix_xrgb_alpha`, a target).
    fn draw_blending(d: &GlesDraw, format: frame::TargetFormat) -> Result<Option<blend::Blending>, FrameError> {
        if !d.blend || format.is_integer() {
            return Ok(None);
        }
        let b = blending(d)?;
        Ok(Some(if format.has_alpha() || format.raw().is_some() { b } else { blend::without_dst_alpha(&b) }))
    }

    /// What draw `d` does with each target of the open frame, by slot: draw
    /// buffer k's mask (its own when the draw has one a target,
    /// `GlesDraw::per_target_mask`) limited to the channels its GL format
    /// has, and the blend; without the blend shaders.
    fn draw_outputs(d: &GlesDraw, open: &JmOpen) -> Result<Outputs, FrameError> {
        let mut out = Outputs::default();
        if !d.color_write {
            return Ok(out);
        }
        let lead = usize::from(d.targets[0].out_shift);
        for (slot, rt) in open.frame.rts.iter().enumerate() {
            let Some(rt) = rt else { continue };
            /* the draw's target of the slot (`TargetKey::of`) */
            let k = slot.checked_sub(lead).filter(|&k| k < DRAW_TARGETS);
            let k = k.ok_or(FrameError::Invalid(jm::frame::INVALID_SLOTS))?;
            let mask = if d.per_target_mask { d.target_color_mask[k] } else { d.color_mask };
            let alpha_bits = if k == 0 { d.target_alpha_bits } else { d.target_alpha_bits_rt[k] };
            let format = rt.target.format;
            out[slot] =
                Output { mask: format.draw_mask(mask, alpha_bits), blend: draw_blending(d, format)?, shader: None };
        }
        Ok(out)
    }

    /// The blend shader of `key` (src/shaderc/online/mali/snir/
    /// blend_bifrost.rs), from [`JM_BLEND_SHADERS`] or compiled now; None when
    /// the compile refuses it (the frame builder then refuses the draw by
    /// name).
    fn blend_shader(key: BlendKey, gpu_id: u32) -> Option<BifrostBlend> {
        // SAFETY: the back end's single-threaded contract; no other
        // reference to the table is live.
        let table = unsafe { JM_BLEND_SHADERS.get() };
        if let Some((_, b)) = table.iter().find(|(k, _)| *k == key) {
            return Some(b.clone());
        }
        let b = match crate::shaderc::online::store::with_scratch(|sc| blend_bifrost::compile(key, gpu_id, sc)) {
            Some(Ok(b)) => b,
            Some(Err(e)) => {
                glog_once!("mali jm: the arch-7 compile refused the blend shader of {:?}: {:?}", key, e);
                return None;
            }
            None => {
                glog!("mali jm: the blend shader of {:?} did not build: the compiler's scratch arena is held", key);
                return None;
            }
        };
        table.insert(0, (key, b.clone()));
        table.truncate(BLEND_SHADERS);
        Some(b)
    }

    /// The address of the blend shader draw `d` needs
    /// (`jm::draw::needs_shader`) for the target of slot `rt`, of layout
    /// `format`, with its mask and blend in `o`, uploaded into the frame's code (in the fragment
    /// program's 4 GiB window: the descriptor holds the low 32 bits of
    /// its address); None for a draw that needs none or whose key is not
    /// built (the frame builder refuses that one by name).
    /// `colour_type` is the fragment program's `blend[rt].type`.
    fn draw_blend_shader(
        d: &GlesDraw,
        gpu_id: u32,
        o: &Output,
        format: frame::TargetFormat,
        rt: usize,
        colour_type: u8,
        a: &mut Arenas,
        last: &mut Option<(BlendKey, u64)>,
    ) -> Result<Option<u64>, FrameError> {
        let (mask, b) = (o.mask & 0xf, o.blend);
        let opaque = b.as_ref().is_none_or(blend::is_opaque) && mask == 0xf;
        if mask == 0 || opaque || !jm::draw::needs_shader(b.as_ref(), &d.blend_color, format, rt) {
            return Ok(None);
        }
        /* the colour's size: its base type is the target's
         * (`nir_convert_with_rounding`, pan_blend.c:847-851), and a program
         * that writes none counts as fp32 (`src0_type ?: nir_type_float32`) */
        let colour_f16 = match colour_type {
            FLOAT16 | INT16 | UINT16 => true,
            0 | FLOAT32 | INT32 | UINT32 => false,
            _ => return Ok(None),
        };
        let Some(t) = jm::target::blend_target(format) else { return Ok(None) };
        let b = b.unwrap_or(blend::Blending::REPLACE);
        /* single-sampled, as every frame of this path */
        let Some(key) = blend::shader_key_of(&b, u32::from(mask), 1, t, colour_f16, rt as u8) else {
            return Ok(None);
        };
        if let Some((_, gpu)) = last.filter(|(k, _)| *k == key) {
            return Ok(Some(gpu));
        }
        let Some(p) = blend_shader(key, gpu_id) else { return Ok(None) };
        let gpu = a.code.upload(&p.code, 128)?.gpu;
        *last = Some((key, gpu));
        Ok(Some(gpu))
    }

    /// The coordinate varying of the frame shaders: RGB32F
    /// (`pan_preload_emit_varying`, Mesa 26.2.1
    /// src/gallium/drivers/panfrost/pan_fb_preload.c:761-784).
    static FRAME_SHADER_VARYINGS: [Varying; 1] = [Varying {
        slot: VaryingSlot::Generic(0),
        format: Format::RGB32F.0 << 12 | RgbComponentOrder::RGB1.0,
        offset: 0,
    }];

    /// A frame shader's description, as the frame builder reads it: its
    /// coordinate varying, its textures and samplers (one a surface), the
    /// colour it writes or the depth and stencil, its registers and
    /// message preloads from the compile (tools/mali/panfrost/tests/
    /// jm_programs.rs gives Mesa's).
    fn frame_shader_info(kept: Kept, p: &BifrostPreload) -> ProgramInfo<'static> {
        let outputs = match kept {
            Kept::Colour(c) => c.iter().enumerate().fold(0, |m, (i, t)| m | u32::from(t.is_some()) << i),
            Kept::DepthStencil { .. } => 0,
        };
        let mut info = stage_info(&NO_TABLES, 0, outputs);
        info.varyings = 1;
        info.samples_texture = true;
        if let Kept::DepthStencil { z, s } = kept {
            (info.writes_depth, info.writes_stencil) = (z, s);
        }
        let msg = |m: &BiMessagePreload| MessagePreload {
            enabled: m.enabled,
            texture: m.texture,
            fp16: m.fp16,
            varying_index: m.varying_index,
            texture_index: m.texture_index,
            num_components: m.num_components,
            skip: m.skip,
            zero_lod: m.zero_lod,
        };
        ProgramInfo {
            stage: Stage::Fragment,
            info,
            work_reg_count: p.work_reg_count,
            preload: p.preload,
            attribute_count: 0,
            attribute_types: &[],
            varyings: &FRAME_SHADER_VARYINGS,
            ubo_count: 0,
            texture_count: p.textures,
            sampler_count: p.textures,
            idvs: false,
            secondary: None,
            messages: [msg(&p.messages[0]), msg(&p.messages[1])],
            wait_6: p.wait_6,
            wait_7: p.wait_7,
            blend_types: p.blend_types.map(blend_format),
            blend_returns: [0; MAX_BLEND_TYPES],
            untyped_colour_outputs: false,
            /* `info.fs.can_fpk`: a frame shader is built with
             * `is_blit` and reads its target (pan_compiler.c:269-271) */
            can_fpk: false,
            early_fragment_tests: false,
            tls_size: 0,
        }
    }

    /// What the colour preload loads a target of `f` as.
    fn colour_type(f: frame::TargetFormat) -> ColourType {
        match f.raw().map(|r| r.ty) {
            Some(frame::RawType::Int) => ColourType::Int,
            Some(frame::RawType::Uint) => ColourType::Uint,
            _ => ColourType::Float,
        }
    }

    /// The tables of a program with none (a frame shader's).
    static NO_TABLES: Tables = Tables::EMPTY;

    /// The end of the open frame `o`: its frame shaders, when it keeps a
    /// target (no colour clear of it) or the planes `zs_kept` of its
    /// depth/stencil attachment `zs`, compiled at their first need and
    /// uploaded into the frame's code, then jm's end
    /// ([`Jm::end_frame_preloaded`]). A frame shader the compile refuses
    /// refuses the frame ([`NOT_BUILT_JM_FRAME_SHADER`]).
    pub(super) fn end_frame(
        o: &mut JmFrame,
        a: &mut Arenas,
        ctx: &jm::frame::Context,
        gpu_id: u32,
        zs: Option<frame::ZsAttachment>,
        zs_kept: [bool; 2],
    ) -> Result<jm::frame::FrameEnd, FrameError> {
        /* the types of the targets it keeps, by slot: one program draws
         * them all back */
        let mut kept = [None; COLOUR_TARGETS];
        for (k, rt) in kept.iter_mut().zip(&o.frame.frame.rts) {
            *k = rt.filter(|r| r.clear.is_none()).map(|r| colour_type(r.target.format));
        }
        let mut upload = |kept: Kept| -> Result<JmProgram<'static>, FrameError> {
            let k = frame_shader(kept, gpu_id)?;
            // SAFETY: as in `draw`; `frame_shader` holds no reference.
            let (_, p) = &unsafe { FRAME_SHADERS.get() }[k];
            let info = frame_shader_info(kept, p);
            Jm::upload_program_cached(&mut o.frame, &mut a.code, &mut a.spds, &p.code, info)
        };
        let colour = if kept != [None; COLOUR_TARGETS] { Some(upload(Kept::Colour(kept))?) } else { None };
        let [z, s] = zs_kept;
        let zs_program = match zs {
            Some(_) if z || s => Some(upload(Kept::DepthStencil { z, s })?),
            _ => None,
        };
        let preload = jm::preload::Preload {
            colour: colour.as_ref(),
            zs: zs_program.as_ref(),
            zs_cleared: [!z, !s],
            /* EARLY_ZS_ALWAYS from 7.2 (`PAN_ARCH_MINOR`, pan_model.h:26;
             * pan_fb_preload.c:1235-1245) */
            early_zs_always: gpu_id >> 28 == 7 && (gpu_id >> 24) & 0xf >= 2,
        };
        Jm::end_frame_preloaded(&mut o.frame, &mut a.desc, ctx, zs, &preload)
    }

    /// The draw of `d` into the open frame `o`, its program the one its
    /// link compiled for GPU `gpu_id`. None for a draw that recorded no job
    /// which [`repeat`] may record again (one that leaves no pixel records
    /// none at all); else whether the link moved fragment uniforms into the
    /// vertex shader.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw(
        d: &GlesDraw,
        quad: bool,
        occlusion_query: Option<u64>,
        gpu_id: u32,
        ctx: &jm::frame::Context,
        views: &DepthViews,
        o: &mut JmFrame,
    ) -> Result<Option<bool>, FrameError> {
        let JmFrame { arenas: a, vary, frame: open, blend, black, .. } = o;
        let black = Some(*black);
        let mut clock = Timer::start();
        // SAFETY: the back end's single-threaded contract; the tables are
        // read until this draw is built, and no other draw is meanwhile.
        let c = tables(of(d, gpu_id)?, unsafe { DRAW_TABLES.get() })?;
        let (mut vi, mut fi) = infos(&c);
        /* the clear's gl_FragColor holds the bits of an integer target's
         * clear values */
        fi.untyped_colour_outputs = quad;
        /* each stage's texture and sampler tables: index i holds the
         * texture of the sampler binding the compile named for index i
         * (`KeptStage::samplers`, which `stage_textures` binds), as Mesa
         * binds `SamplerUnits[i]` there */
        for (info, stage) in [(&mut vi, &c.program.vs.stage), (&mut fi, &c.program.fs.stage)] {
            let n = stage.samplers.len() as u32;
            info.texture_count = n;
            info.sampler_count = n;
            info.info.samples_texture = n != 0;
        }
        clock.lap(Step::BackRest);
        let name = |vertex| JmBinary { serial: c.program.serial, vertex };
        let vs = Jm::upload_named(open, &mut a.code, name(true), c.program.vs.stage.code, vi)?;
        let fs = Jm::upload_named(open, &mut a.code, name(false), c.program.fs.stage.code, fi)?;
        let mut outputs = draw_outputs(d, open)?;
        for (rt, (out, last)) in outputs.iter_mut().zip(blend).enumerate() {
            let Some(t) = open.frame.rts[rt] else { continue };
            out.shader = draw_blend_shader(d, gpu_id, out, t.target.format, rt, c.program.fs.blend_types[rt], a, last)?;
        }
        clock.lap(Step::BackFrame);
        let mut attributes = [NO_ATTRIBUTE; 16];
        let n = vertex_attributes(d, &c.tables.attributes, &mut a.data, &mut attributes)?;
        /* the data arena's order as on arch 10: the attributes, then the
         * indices (`super::indices`) */
        let bounds = index_bounds(d)?;
        let indices = super::indices(d, &mut a.data)?;
        // SAFETY: as the tables above.
        let [fs_room, vs_room] = unsafe { super::STAGE_TEXTURES.get() };
        let fs_tex = super::stage_textures(d, false, views, black, &mut a.data, fs_room)?;
        let vs_tex = super::stage_textures(d, true, views, black, &mut a.data, vs_room)?;
        clock.lap(Step::BackVertex);
        let vs_words = super::uniform_words(d.vs_uniform_cpu, d.vs_uniform_dwords);
        let fs_words = super::uniform_words(d.fs_uniform_cpu, d.fs_uniform_dwords);
        // SAFETY: as the tables above.
        let vs_uniforms = with_moved(vs_words, fs_words, c.program.vs.moved, unsafe { VS_WORDS.get() })?;
        clock.lap(Step::BackUniforms);
        let draw: DrawCall<'_, JmProgram<'_>> = DrawCall {
            vs: &vs,
            fs: &fs,
            primitive: topology(d.prim)?,
            first_vertex: 0,
            vertex_count: d.index_count,
            instance_count: d.instance_count,
            indices,
            attributes: &attributes[..n],
            viewport: frame::Viewport {
                x: d.viewport[0],
                y: d.viewport[1],
                width: d.viewport[2],
                height: d.viewport[3],
                near: d.depth_range[0],
                far: d.depth_range[1],
            },
            scissor: d.scissor.then_some(d.scissor_rect),
            line_width: d.line_width,
            flip_y: d.flip_y,
            blend_color: d.blend_color,
            /* a target's own are in `outputs` */
            blend: None,
            polygon_offset: d.polygon_offset.then_some([d.polygon_offset_factor, d.polygon_offset_units]),
            sample_mask: d.sample_mask,
            vs_uniforms,
            fs_uniforms: fs_words,
            zs: depth_stencil_state(d),
            colour_mask: 0,
            front_cw: d.front_cw,
            cull: cull(d.cull)?,
            textures: fs_tex,
            vs_textures: vs_tex,
            occlusion_query,
            blend_shader: None,
            alpha_to_coverage: d.alpha_to_coverage,
        };
        let drawn = Jm::add_draw_outputs(open, &mut a.desc, vary, ctx, &draw, &outputs, bounds);
        clock.lap(Step::BackEmit);
        drawn.map(|()| open.frame.repeat.last.map(|_| !c.program.vs.moved.is_empty()))
    }

    /// The last draw of `o` again ([`super::repeat`]). Its program is looked
    /// up only for arrays that lie elsewhere, and for uniforms that the link
    /// `mixed` into the vertex shader's.
    pub(super) fn repeat(
        d: &GlesDraw,
        other: Other,
        mixed: bool,
        gpu_id: u32,
        o: &mut JmFrame,
    ) -> Result<bool, FrameError> {
        let JmFrame { arenas: a, vary, frame: open, black, .. } = o;
        let words = [
            super::uniform_words(d.vs_uniform_cpu, d.vs_uniform_dwords),
            super::uniform_words(d.fs_uniform_cpu, d.fs_uniform_dwords),
        ];
        let mut again = jm::draw::Again {
            primitive: topology(d.prim)?,
            index_count: d.index_count,
            indices: d.index_buf_gpu,
            bounds: match d.index_buf_gpu {
                0 => [0, d.index_count.saturating_sub(1)],
                _ => [d.index_min, d.index_max],
            },
            uniforms: words,
            arrays: None,
            textures: [None; 2],
        };
        if other.textures != [false; 2] {
            // SAFETY: as in `draw`.
            let [fs_room, vs_room] = unsafe { super::STAGE_TEXTURES.get() };
            let stages = [
                (true, &d.vs_textures[..], d.num_vs_textures, vs_room),
                (false, &d.textures[..], d.num_textures, fs_room),
            ];
            for (k, (vertex, binds, n, room)) in stages.into_iter().enumerate().filter(|(k, _)| other.textures[*k]) {
                if !read_in_place(binds, n) {
                    return Ok(false);
                }
                let (views, black) = (&NO_DEPTH_VIEWS, Some(*black));
                again.textures[k] = Some(super::stage_textures(d, vertex, views, black, &mut a.data, room)?);
            }
        }
        if !other.arrays && !mixed {
            return jm::draw::repeat_draw(&mut a.desc, vary, &mut open.frame, &again);
        }
        // SAFETY: as in `draw`.
        let c = tables(of(d, gpu_id)?, unsafe { DRAW_TABLES.get() })?;
        // SAFETY: as in `draw`.
        again.uniforms[0] = with_moved(words[0], words[1], c.program.vs.moved, unsafe { VS_WORDS.get() })?;
        let mut attributes = [NO_ATTRIBUTE; 16];
        if other.arrays {
            let n = vertex_attributes(d, &c.tables.attributes, &mut a.data, &mut attributes)?;
            let inputs = jm::draw::VertexInputs { count: c.tables.attributes.len(), types: &c.tables.attribute_types };
            again.arrays = Some((inputs, &attributes[..n]));
        }
        jm::draw::repeat_draw(&mut a.desc, vary, &mut open.frame, &again)
    }

    const NO_ATTRIBUTE: frame::VertexAttribute = frame::VertexAttribute {
        buffer: frame::VertexBuffer { gpu: 0, size: 0 },
        offset: 0,
        stride: 0,
        components: 0,
        component: frame::ComponentType::Word32,
        instance_divisor: 0,
    };

    /// The room [`with_moved`] puts a draw's words together in: 6 KiB, which
    /// a draw writes only as far as its words go.
    static VS_WORDS: Global<[u32; super::super::program::UNIFORM_WORDS_MAX]> = Global::zeroed();

    /// The vertex stage's uniform words `vs` with the fragment uniforms
    /// the link moved into the vertex shader (`moved`,
    /// `BifrostVertex::moved`) after them, from the fragment stage's words
    /// `fs`: a write of such a uniform reaches both stages' words in Mesa
    /// too (`nir_clone_uniform_variable`, nir_opt_varyings.c, before
    /// `gl_nir_link_uniforms`). `vs` itself when none moved.
    fn with_moved<'a>(
        vs: &'a [u32],
        fs: &[u32],
        moved: &[product_bifrost::MovedRow],
        buf: &'a mut [u32; super::super::program::UNIFORM_WORDS_MAX],
    ) -> Result<&'a [u32], FrameError> {
        let Some(end) = moved.iter().map(|r| usize::from(r.vs_dword) + usize::from(r.dwords)).max() else {
            return Ok(vs);
        };
        const OUTSIDE: FrameError = FrameError::Invalid(INVALID_MOVED);
        let n = end.max(vs.len());
        let (own, after) = buf.get_mut(..n).ok_or(OUTSIDE)?.split_at_mut(vs.len());
        own.copy_from_slice(vs);
        /* the words between them that no row gives */
        after.fill(0);
        for r in moved {
            let (to, from, len) = (usize::from(r.vs_dword), usize::from(r.fs_dword), usize::from(r.dwords));
            let src = fs.get(from..from + len).ok_or(OUTSIDE)?;
            buf.get_mut(to..to + len).ok_or(OUTSIDE)?.copy_from_slice(src);
        }
        buf.get(..n).ok_or(OUTSIDE)
    }

    /// An indexed draw's smallest and largest index: read from the GL
    /// core's staged copy (`index_cpu`), or, for indices read in place
    /// from an element buffer, the ones the GL core found in its
    /// per-buffer cache of them (`index_bounds_valid`, Mesa's
    /// `panfrost_get_index_buffer_bounded`, pan_helpers.c:110-146, which
    /// this back end asks for: `needs_index_bounds`); `None` for a draw
    /// without indices. In place without them ([`NOT_BUILT_JM_INDEXED`]).
    fn index_bounds(d: &GlesDraw) -> Result<Option<[u32; 2]>, FrameError> {
        if d.index_buf_gpu == 0 && d.index_cpu.is_null() {
            return Ok(None);
        }
        if d.index_cpu.is_null() {
            return match d.index_bounds_valid {
                true if d.index_min <= d.index_max => Ok(Some([d.index_min, d.index_max])),
                true => Err(FrameError::Invalid(INVALID_INDEX_BOUNDS)),
                false => Err(FrameError::NotBuilt(NOT_BUILT_JM_INDEXED)),
            };
        }
        let size = usize::from(d.index_size);
        if !matches!(size, 2 | 4) || u64::from(d.index_bytes) != size as u64 * u64::from(d.index_count) {
            return Err(FrameError::Invalid(INVALID_INDEX_SIZE));
        }
        // SAFETY: the GL core's contract for `index_cpu`: `index_bytes`
        // readable bytes that live until the draw returns.
        let bytes = unsafe { core::slice::from_raw_parts(d.index_cpu.cast::<u8>(), d.index_bytes as usize) };
        let mut b = [u32::MAX, 0];
        for i in bytes.chunks_exact(size) {
            let v = match size {
                2 => u32::from(u16::from_ne_bytes([i[0], i[1]])),
                _ => u32::from_ne_bytes([i[0], i[1], i[2], i[3]]),
            };
            b = [b[0].min(v), b[1].max(v)];
        }
        Ok((b[0] <= b[1]).then_some(b))
    }
}

/// Without the arch-7 compile every draw is refused.
#[cfg(not(feature = "mali-bifrost"))]
mod programs {
    use super::*;

    pub(super) fn draw(
        _d: &GlesDraw,
        _quad: bool,
        _occlusion_query: Option<u64>,
        _gpu_id: u32,
        _ctx: &jm::frame::Context,
        _views: &DepthViews,
        _o: &mut JmFrame,
    ) -> Result<Option<bool>, FrameError> {
        Err(FrameError::NotBuilt(NOT_BUILT_JM_COMPILE))
    }

    pub(super) fn repeat(
        _d: &GlesDraw,
        _other: Other,
        _mixed: bool,
        _gpu_id: u32,
        _o: &mut JmFrame,
    ) -> Result<bool, FrameError> {
        Ok(false)
    }

    pub(super) fn check(_d: &GlesDraw, _gpu_id: u32) -> Result<(), FrameError> {
        Err(FrameError::NotBuilt(NOT_BUILT_JM_COMPILE))
    }

    /// A frame of a whole colour clear and no draw (no other is opened
    /// without the compile: [`super::record_in`] refuses the rest first).
    pub(super) fn end_frame(
        o: &mut JmFrame,
        a: &mut Arenas,
        ctx: &jm::frame::Context,
        _gpu_id: u32,
        zs: Option<frame::ZsAttachment>,
        zs_kept: [bool; 2],
    ) -> Result<jm::frame::FrameEnd, FrameError> {
        if o.frame.frame.kept() != 0 || zs_kept.contains(&true) {
            return Err(FrameError::NotBuilt(NOT_BUILT_JM_COMPILE));
        }
        Jm::end_frame_preloaded(&mut o.frame, &mut a.desc, ctx, zs, &jm::preload::Preload::default())
    }
}
