// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The back end on an arch-7 Mali (Bifrost, the job manager: the Mali-G31;
//! docs/notes/mali-arch7-backend.md, stages 5 and 6): the bring-up, a GL
//! draw and the submit, through [`Jm`]'s calls of [`super::super::arch`].
//!
//! The bring-up finds the arch in `GPU_ID` ([`ArchKind::of`]), takes the
//! OSAL's growable tiler heap (`OSAL_QUERY_MALI_JM_HEAP`), the thread
//! counts with `THREAD_TLS_ALLOC` and the model's tile budget, and builds
//! the context (the sample positions) in the context buffer. There is no
//! queue to initialise and no clear or preload program: the job manager
//! starts every frame here from a whole colour clear.
//!
//! A frame takes a slot's buffers as the CSF frame does: descriptors in
//! `desc`, vertex data in `data`, the programs in `code`, and the slot's
//! `cs` buffer as the varying arena (Mesa's GPU-only `invisible_pool`,
//! G/pan_cmdstream.c:2556-2570). Its end is jm's ([`Jm::end_frame`]) and
//! its kick an [`OsalMaliJobKick`]: the vertex/tiler chain's first job and
//! the fragment job, which the OSAL submits in that order
//! (`GENX(jm_submit_batch)`, G/pan_jm.c:190-230).
//!
//! A draw needs its programs compiled for the GPU, which this stage does
//! not have yet: every draw is refused ([`NOT_BUILT_JM_COMPILE`]); the
//! clears and the submit are built.
//!
//! What this path does not build is refused by name: a frame that does not
//! start from a whole colour clear ([`NOT_BUILT_JM_PRELOAD`]), a colour
//! clear that is not one ([`NOT_BUILT_JM_CLEAR`]), a draw that tests or
//! writes depth or stencil ([`NOT_BUILT_JM_ZS`]), an indexed draw
//! ([`NOT_BUILT_JM_INDEXED`]), and, from src/mali/jm/ and [`Jm`], several
//! targets, multisampling, textures and the rest.

use super::*;
use crate::mali::arch::{Arch, Heap, Jm, JmOpen, NOT_BUILT_JM_DEPTH_ONLY, NOT_BUILT_JM_TARGETS};
use crate::mali::jm;
use crate::osal::mali::{OsalMaliJmHeap, OsalMaliJobKick, OSAL_QUERY_MALI_JM_HEAP};

/// A frame that does not start from a whole colour clear: the colour
/// preload is not built for the job manager yet.
pub const NOT_BUILT_JM_PRELOAD: &str =
    "mali jm: a frame that does not start from a whole colour clear (a colour preload) is not built yet";
/// A scissored or masked colour clear, or one after a draw (a clear quad).
pub const NOT_BUILT_JM_CLEAR: &str =
    "mali jm: a colour clear that is not a whole clear before any draw is not built yet";
/// A draw or clear that uses a depth or stencil buffer.
pub const NOT_BUILT_JM_ZS: &str = "mali jm: depth and stencil buffers are not built yet";
/// An indexed draw (jm's vertex job needs the index bounds).
pub const NOT_BUILT_JM_INDEXED: &str = "mali jm: indexed draws are not built yet";
/// A draw: the arch-7 compile is not in the back end yet.
pub const NOT_BUILT_JM_COMPILE: &str = "mali jm: the arch-7 compile is not built yet";

/// The back end's state on an arch-7 GPU.
#[derive(Clone, Copy)]
pub(super) struct JmState {
    gpu_id: u32,
    ctx: jm::frame::Context,
    threads: Option<frame::GpuThreads>,
    open: Option<JmFrame>,
}

/// The frame being recorded.
#[derive(Clone, Copy)]
struct JmFrame {
    slot: usize,
    tops: Tops,
    /// The varying arena's top.
    vary: usize,
    frame: JmOpen,
    key: TargetKey,
    target: frame::Target,
    clear: [f32; 4],
}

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
    alloc(CONTEXT_BYTES, OSAL_MEM_DATA, &mut g.context)?;
    for s in 0..SLOTS {
        for (r, &(_, size, flags)) in REGIONS.iter().enumerate() {
            alloc(size, flags, &mut g.slots[s].mem[r])?;
        }
    }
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
    note_high_water(&mut g.high_water[5], "context", ctx_arena.high_water(), ctx_arena.capacity());
    // SAFETY: the context buffer, written above.
    unsafe { osal::cache_flush(g.context.cpu, g.context.size) };
    g.jm = Some(JmState { gpu_id: gpu.gpu_id, ctx, threads, open: None });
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

/// The arenas of slot `slot` resumed at `tops`, and its varying arena at
/// `vary`.
///
/// # Safety
/// As [`slot_arenas`].
unsafe fn jm_arenas<'m>(slot: &Slot, tops: Tops, vary: usize) -> Result<(Arenas<'m>, Arena<'m>), FrameError> {
    let mk = |r: usize, top: usize| {
        let m = &slot.mem[r];
        // SAFETY: the caller's contract.
        Arena::resume(REGIONS[r].0, m.gpu, unsafe { bytes_of(m) }, top)
    };
    let chunks = core::array::from_fn(|k| {
        let m = if k == 0 { &slot.mem[1] } else { &slot.data_chunks[k - 1] };
        // SAFETY: the caller's contract; a chunk not grown has no memory.
        (!m.cpu.is_null()).then(|| (m.gpu, unsafe { bytes_of(m) }))
    });
    let a = Arenas {
        desc: mk(0, tops.desc)?,
        data: Pool::resume(REGIONS[1].0, chunks, tops.data)?,
        code: mk(2, tops.code)?,
        spds: mk(3, tops.spds)?,
    };
    Ok((a, Arena::resume("varyings", slot.mem[4].gpu, unsafe { bytes_of(&slot.mem[4]) }, vary)?))
}

/// Record one draw's or clear's part of the open frame on an arch-7 GPU
/// ([`record_in`] for arch 10).
pub(super) fn record_in(g: &mut MaliState, d: &GlesDraw) -> Result<(), Fail> {
    check(d)?;
    if !g.up || g.jm.is_none() {
        glog_once!("{}", NO_MALI_OSAL);
        return Err(Fail::Errno(-ENODEV));
    }
    if depth_only(d) {
        return Err(FrameError::NotBuilt(NOT_BUILT_JM_DEPTH_ONLY).into());
    }
    let format = target_format(d)?;
    let row_stride =
        backend::draw_pitch(d).checked_mul(format.bytes()).ok_or(FrameError::Invalid(INVALID_ROW_STRIDE))?;
    let key = TargetKey::of(d, row_stride, format);
    if key.more[0].is_some() || key.empty != 0 {
        return Err(FrameError::NotBuilt(NOT_BUILT_JM_TARGETS).into());
    }
    let zs_used = d.do_clear_depth || d.do_clear_stencil || depth_stencil_state(d).uses_attachment();
    if zs_used && key.has_zs() {
        return Err(FrameError::NotBuilt(NOT_BUILT_JM_ZS).into());
    }
    if d.index_count != 0 && (d.index_buf_gpu != 0 || !d.index_cpu.is_null()) {
        return Err(FrameError::NotBuilt(NOT_BUILT_JM_INDEXED).into());
    }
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
    if d.do_clear {
        let whole = !d.clear_quad && colour_clear_mask(d) == 0xf;
        match open_of(g).map(|o| o.frame.draws) {
            None if whole => open_frame(g, key, target, d.clear_rgba)?,
            Some(0) if whole => {
                if let Some(o) = open_mut(g) {
                    o.clear = d.clear_rgba;
                }
            }
            _ => return Err(FrameError::NotBuilt(NOT_BUILT_JM_CLEAR).into()),
        }
    }
    if d.index_count == 0 {
        return Ok(());
    }
    if open_of(g).is_none() {
        return Err(FrameError::NotBuilt(NOT_BUILT_JM_PRELOAD).into());
    }
    add_draw(g, d)
}

fn open_of(g: &MaliState) -> Option<&JmFrame> {
    g.jm.as_ref().and_then(|j| j.open.as_ref())
}

fn open_mut(g: &mut MaliState) -> Option<&mut JmFrame> {
    g.jm.as_mut().and_then(|j| j.open.as_mut())
}

/// Open a frame of `target` in the next slot, from a whole clear to `rgba`.
fn open_frame(g: &mut MaliState, key: TargetKey, target: frame::Target, rgba: [f32; 4]) -> Result<(), Fail> {
    let i = g.next;
    if let Err((rc, why)) = wait_slot(g, i) {
        backend::note_work_lost(why, rc);
        return Err(Fail::Errno(rc));
    }
    // SAFETY: the slot is free of the GPU since the wait above.
    let (mut a, mut vary) = unsafe { jm_arenas(&g.slots[i], Tops::ZERO, 0) }?;
    let frame = Jm::begin_frame_slots(&mut a.desc, &mut vary, &target, Some(rgba), &[], 0)?;
    let open = JmFrame { slot: i, tops: a.tops(), vary: vary.top(), frame, key, target, clear: rgba };
    if let Some(j) = g.jm.as_mut() {
        j.open = Some(open);
    }
    frame_open_to_osal(true);
    Ok(())
}

/// One GL draw into the open frame; a refusal leaves the frame as it was.
fn add_draw(g: &mut MaliState, d: &GlesDraw) -> Result<(), Fail> {
    let j = g.jm.as_ref().ok_or(FrameError::Invalid(frame::INVALID_OPEN_FRAME))?;
    let (ctx, gpu_id, mut o) = (j.ctx, j.gpu_id, j.open.ok_or(FrameError::Invalid(frame::INVALID_OPEN_FRAME))?);
    let slot = g.slots[o.slot];
    // SAFETY: the open frame's slot: the GPU does not read it until it is
    // submitted.
    let (mut a, mut vary) = unsafe { jm_arenas(&slot, o.tops, o.vary) }?;
    match programs::draw(d, gpu_id, &ctx, &mut o, &mut a, &mut vary) {
        Ok(()) => {
            (o.tops, o.vary) = (a.tops(), vary.top());
            if let Some(j) = g.jm.as_mut() {
                j.open = Some(o);
            }
            Ok(())
        }
        Err(e) => {
            a.rewind(o.tops);
            Err(e.into())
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
    let (ctx, threads) = (j.ctx, j.threads);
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
    let built = unsafe { jm_arenas(&slot, o.tops, o.vary) }.and_then(|(mut a, mut vary)| {
        let end = Jm::end_frame(&mut o.frame, &mut a.desc, &mut vary, &ctx, &o.target, o.clear, None)?;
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
    g.kicks += 1;
    g.slots[o.slot].in_flight = Some(InFlight { kick: g.kicks, fence, wait_failed: false });
    g.next = (o.slot + 1) % SLOTS;
    0
}

/// The programs: compiled for the GPU at their first draw, kept.
/// Without the arch-7 compile every draw is refused.
mod programs {
    use super::*;

    pub(super) fn draw(
        _d: &GlesDraw,
        _gpu_id: u32,
        _ctx: &jm::frame::Context,
        _o: &mut JmFrame,
        _a: &mut Arenas,
        _vary: &mut Arena,
    ) -> Result<(), FrameError> {
        Err(FrameError::NotBuilt(NOT_BUILT_JM_COMPILE))
    }
}
