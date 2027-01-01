// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Experiment only (feature `test-knobs`): a transfer-queue (TQ3D) context
//! and one `TQ_3D` job on it, so that a board session can time one transfer
//! job against one render kick (issue #1199, candidate 8 / path A;
//! docs/notes/pvr-tq-mipmap.md, "The smallest board experiment", arm 2).
//! Nothing in the product path uses it: the entry points are in the PowerVR
//! debug namespace (`pvr_debug_tq_*`, docs/notes/pvr-test-knobs.md) and the
//! module is not compiled without the feature.
//!
//! With the feature `pvr-tq-mipmap` (not a default feature; Kconfig
//! `YAKOGL_DRV_GPU_PVR_TQ_MIPMAP`, on by default for the AM62P's Zephyr
//! images) the same context carries the levels of a
//! glGenerateMipmap chain: [`submit_chain`] queues one `TQ_3D` job a level
//! behind a `FENCE` on the render kick that made level 0, all with one KICK,
//! and the `yd_pvr_tq_*` entry points are what driver/src/pvr_tq_mip.c
//! calls. The `pvr_debug_tq_*` entry points stay with `test-knobs`.
//!
//! What is built, each from the vendored DDK 25.2 kernel headers
//! (`third_party/ti-img-rogue-ddk-25.2`; the numbers are pins of
//! [`super::fwif`]) with the render context ([`super::render`]) as the
//! pattern:
//!
//! - the context: one `RGXFWIF_FWTRANSFERCONTEXT`, which is one
//!   `RGXFWIF_FWCOMMONCONTEXT sTQContext` "for TQ3D" (`rgx_fwif_km.h`), filled
//!   as the render context's 3D half is: its client CCB (the DDK's TQ3D size,
//!   `PVRSRV_RGX_LOG2_CLIENT_CCB_SIZE_TQ3D`) and control, a context state,
//!   the render service's firmware memory context, the 3D data master (this
//!   core has no 2D DM and no TDM, so TQ3D is its only transfer path);
//! - one block in the `RGX_TQ3DPARAMETERS_HEAP` for the job's host-built
//!   ISP input, mapped and acknowledged by the firmware (MMUCACHE);
//! - the job: one `RGXFWIF_CCB_CMD_TYPE_TQ_3D` command followed by an
//!   `UPDATE` of the context's own UFO word (the job's fence), one
//!   `RGXFWIF_KCCB_CMD_KICK`;
//! - the wait for that fence, and the destroy
//!   (`RGXFWIF_CLEANUP_FWCOMMONCONTEXT`).
//!
//! # What is NOT here: the words of the TQ_3D command
//!
//! The command's body is the caller's, word for word ([`submit`] copies it
//! behind the header and reads none of it). The DDK kernel does the same
//! with its client's command; the layout is not in the vendored kernel
//! headers and nothing in the tree states it:
//!
//! - `RGXFWIF_CMDTRANSFER` (the DDK 25.2 firmware's TQ_3D client command) is
//!   only named, in `rgx_fwif_alignchecks.h` (`sizeof(RGXFWIF_CMDTRANSFER)`,
//!   `offsetof(RGXFWIF_CMDTRANSFER, sTransRegs)`, the user-mode half of the
//!   table). Its definition is in the DDK's client headers, which are not
//!   vendored: its size, the fields before `sTransRegs`, the offset of
//!   `sTransRegs`, the registers in `sTransRegs` and their order, and its
//!   flags are unknown.
//! - Mesa's `CMD_TRANSFER` stream (`csbgen/rogue/kmd_stream.xml`, 43
//!   dwords) is the mainline firmware's order, not this firmware's: the
//!   render commands differ between the two in the same way
//!   ([`super::render`]'s header), so it is not used as a stand-in.
//! - What those registers point at is not vendored either (Mesa's
//!   `pvr_job_transfer.c`): the region headers and the ISP primitive block
//!   of the destination rectangle, and the background-object PDS program
//!   that runs the sampling USC program.
//!
//! So a blit (a copy or a 2x box-downsample of one RGBA8 surface to another)
//! needs a DDK capture of one TQ_3D command first (docs/notes/pvr-tq-mipmap.md,
//! "The work and the risks", step 1), replayed here with our addresses. No
//! firmware word is guessed in this file.
//!
//! The server context ID (4) is ours: the firmware only hands it back (the
//! render context's two are 2 and 3). Priority, compatibility flags, deadline
//! and PID are the render context's values.

use super::ccb::{kccb_post, put32, KccbCmd};
use super::fwif::*;
use super::km::{km, YdPvrKm};
use super::mem::{bo_alloc, heap_alloc, round_up, PvrGpuBo, L0_FLAGS_DATA};
use super::render::YdPvrRender;
use crate::errno;
use crate::km_log;
use core::mem::{offset_of, size_of};

/// The client CCB's size (the DDK's for a TQ3D context, 16 KiB).
pub const TQ_CCCB_SIZE: u32 = 1 << TQ3D_CCCB_LOG2_SIZE;
/// Firmware objects get their own 128-byte-aligned, 128-byte-padded block
/// (as [`super::render`]'s).
const FW_LINE: u32 = 128;
/// The context state's block, the size the render context's 3D half has.
const STATE_BYTES: u32 = 1024;
/// Each command occupies a whole number of 16-byte units (as the render's).
const CCB_CMD_ALIGN: u32 = 16;
/// The most bytes one command body may have: a quarter of the ring, far
/// above any 3D command (the render's is 320 bytes).
pub const TQ_CMD_MAX_BYTES: u32 = TQ_CCCB_SIZE / 4;
/// `RGXFWIF_FWCOMMONCONTEXT.ui32ServerCommonContextID` (ours, see the
/// module text).
const SERVER_CONTEXT_ID: u32 = 4;
/// `RGXFWIF_FWCOMMONCONTEXT.ui32MaxDeadlineMS`, the render context's value.
const FW_MAX_DEADLINE_MS: u32 = 40000;
/// How often [`wait`] reads the fence word.
pub const TQ_WAIT_POLL_US: u32 = 20;
/// How long an answer of the firmware is awaited (MMUCACHE, CLEANUP), in
/// steps of 50 us: 100 ms, the render service's.
const ANSWER_POLLS: u32 = 2000;

/// `struct pvr_debug_tq` (driver/rust/include/yakogl_drivers.h): the
/// transfer context's state, owned by the caller and zeroed before the first
/// [`create`]. The firmware heap and the render pool are bump allocators, so
/// [`destroy`] keeps the blocks and a later [`create`] builds the context in
/// them again: any number of create/destroy rounds takes the memory once.
#[repr(C)]
pub struct PvrDebugTq {
    /// 1 between a [`create`] and its [`destroy`].
    pub live: u32,
    /// The blocks below are allocated (kept across [`destroy`]).
    pub built: u32,
    /// `RGXFWIF_FWTRANSFERCONTEXT` and its client CCB, CCB control and
    /// context state (firmware-heap offsets).
    pub tc_off: u32,
    pub cccb_off: u32,
    pub cccbctl_off: u32,
    pub state_off: u32,
    /// The fence word: each job's `UPDATE` writes its sequence number here.
    pub ufo_off: u32,
    /// The MMUCACHE acknowledgement word and its last value.
    pub mc_sync_off: u32,
    pub mc_seq: u32,
    /// The client CCB's write offset (bytes, < [`TQ_CCCB_SIZE`]).
    pub wo: u32,
    /// The last job submitted (its fence).
    pub seq: u32,
    /// The TQ3DPARAMETERS heap's device-VA cursor and the block's bytes.
    pub params_bump: u32,
    pub params_bytes: u32,
    /// KICK commands posted (diagnostics).
    pub kicks: u32,
    /// The firmware acknowledged the parameter block's mapping (a create
    /// that saw no acknowledgement asks again the next time).
    pub params_acked: u32,
    /// The parameter block: `gpu` is its device address in the
    /// TQ3DPARAMETERS heap, `cpu` where the caller writes the job's ISP
    /// input. `cpu` null: none was asked for.
    pub params: PvrGpuBo,
}

const _: () = {
    assert!(offset_of!(PvrDebugTq, kicks) == 52);
    assert!(offset_of!(PvrDebugTq, params) == 64);
    assert!(size_of::<PvrDebugTq>() == 88);
    assert!(TQ_CCCB_SIZE.is_power_of_two());
    // PVR_DEBUG_TQ_CMD_MAX_BYTES (yakogl_drivers.h)
    assert!(TQ_CMD_MAX_BYTES == 4096);
};

// ---- helpers (the render service's, which are private to it) -------------------------

fn fw_alloc(k: &mut YdPvrKm, size: u32) -> u32 {
    heap_alloc(k, round_up(u64::from(size), u64::from(FW_LINE)) as u32, FW_LINE)
}

fn hrd(k: &YdPvrKm, off: u32, at: usize) -> u32 {
    // SAFETY: firmware-heap objects of this context.
    unsafe { rd32(k.heap_cpu(off), at) }
}

fn hwr(k: &YdPvrKm, off: u32, at: usize, v: u32) {
    // SAFETY: as above.
    unsafe { wr32(k.heap_cpu(off), at, v) }
}

/// Zero a firmware-heap block and clean it.
fn hzero(k: &YdPvrKm, off: u32, bytes: u32) {
    let p = k.heap_cpu(off);
    // SAFETY: a block of this context, `bytes` long.
    unsafe { core::ptr::write_bytes(p, 0, bytes as usize) };
    k.flush(p, bytes as usize);
}

/// The firmware address of the common context (what a KICK and a CLEANUP
/// name).
fn ctx_fwaddr(k: &YdPvrKm, tq: &PvrDebugTq) -> u32 {
    k.heap_fwaddr(tq.tc_off) + FWTRANSFERCONTEXT_TQ_CONTEXT as u32
}

/// Wrap-safe "the word has reached `want`" (the DDK's
/// PVRSRVHasCounter32Advanced).
fn advanced(v: u32, want: u32) -> bool {
    (v.wrapping_sub(want) as i32) >= 0
}

/// MMU cache invalidate (page tables + TLB) with its acknowledgement
/// awaited, as the render service's pre-kick command: the parameter block's
/// mapping is new to the firmware. 0, or -ETIMEDOUT with no acknowledgement
/// in 100 ms.
fn mmu_cache_sync(k: &mut YdPvrKm, tq: &mut PvrDebugTq) -> i32 {
    tq.mc_seq = tq.mc_seq.wrapping_add(1);
    let want = tq.mc_seq;
    let mut mc: KccbCmd = [0; KCCB_CMD_SIZE];
    put32(&mut mc, KCCB_CMD_TYPE, KCCB_CMD_MMUCACHE);
    put32(
        &mut mc,
        KCCB_MMUCACHE_FLAGS,
        MMUCACHEDATA_FLAGS_PT | MMUCACHEDATA_FLAGS_PD | MMUCACHEDATA_FLAGS_PC | MMUCACHEDATA_FLAGS_TLB,
    );
    put32(&mut mc, KCCB_MMUCACHE_SYNC, k.heap_fwaddr(tq.mc_sync_off));
    put32(&mut mc, KCCB_MMUCACHE_SYNC_VALUE, want);
    kccb_post(k, &mc);
    let sync = k.heap_cpu(tq.mc_sync_off);
    for _ in 0..ANSWER_POLLS {
        k.invd(sync, 4);
        if advanced(hrd(k, tq.mc_sync_off, 0), want) {
            return 0;
        }
        k.busy_wait_us(50);
    }
    km_log!(k, Wrn, "tq: MMUCACHE ack not seen (sync={} want={})", hrd(k, tq.mc_sync_off, 0), want);
    -errno::ETIMEDOUT
}

// ---- the context ------------------------------------------------------------------

/// Build the transfer context: the common context with its client CCB,
/// control and state, the fence word, and (the first time, when
/// `params_bytes` is not 0) a block of `params_bytes` in the TQ3DPARAMETERS
/// heap. `r` is the render service's state: the transfer context shares its
/// firmware memory context (one page catalogue).
///
/// 0; -EINVAL before the render service is up, on a context that is live, or
/// for more parameter bytes than the block built earlier has; -ESHUTDOWN on
/// a stopped render service; -ENOMEM when the render pool has no room for
/// the block; -ETIMEDOUT when the firmware did not acknowledge the mapping.
pub fn create(k: &mut YdPvrKm, r: &YdPvrRender, tq: &mut PvrDebugTq, params_bytes: u32) -> i32 {
    if r.inited == 0 || tq.live != 0 {
        return -errno::EINVAL;
    }
    if k.stop_cause != 0 {
        return -errno::ESHUTDOWN;
    }
    if tq.built == 0 {
        let mut params = PvrGpuBo { gpu: 0, cpu: core::ptr::null_mut(), heap_off: 0 };
        if params_bytes != 0 {
            params = bo_alloc(k, TQ3DPARAMETERS_HEAP_BASE, &mut tq.params_bump, params_bytes, L0_FLAGS_DATA);
            if params.cpu.is_null() {
                return -errno::ENOMEM;
            }
        }
        tq.params = params;
        tq.params_bytes = params_bytes;
        tq.tc_off = fw_alloc(k, FWTRANSFERCONTEXT_SIZE as u32);
        tq.cccb_off = fw_alloc(k, TQ_CCCB_SIZE);
        tq.cccbctl_off = fw_alloc(k, CCCB_CTL_SIZE as u32);
        tq.state_off = fw_alloc(k, STATE_BYTES);
        tq.ufo_off = fw_alloc(k, 8);
        tq.mc_sync_off = fw_alloc(k, 4);
        tq.mc_seq = 0;
        tq.params_acked = 0;
        tq.built = 1;
    } else if params_bytes > tq.params_bytes {
        return -errno::EINVAL;
    }

    // Everything the firmware reads starts from zero, the first time and
    // after a destroy (the CCB control's offsets, the context's lists).
    hzero(k, tq.tc_off, FWTRANSFERCONTEXT_SIZE as u32);
    hzero(k, tq.cccbctl_off, CCCB_CTL_SIZE as u32);
    hzero(k, tq.state_off, STATE_BYTES);
    hzero(k, tq.ufo_off, 8);
    hwr(k, tq.cccbctl_off, CCCB_CTL_WRAP_MASK, TQ_CCCB_SIZE - 1);
    k.flush(k.heap_cpu(tq.cccbctl_off), CCCB_CTL_SIZE);

    let c = k.heap_cpu(tq.tc_off).wrapping_add(FWTRANSFERCONTEXT_TQ_CONTEXT);
    let (ctl_fa, ccb_fa, state_fa, fmc_fa) = (
        k.heap_fwaddr(tq.cccbctl_off),
        k.heap_fwaddr(tq.cccb_off),
        k.heap_fwaddr(tq.state_off),
        k.heap_fwaddr(r.fmc_off),
    );
    // SAFETY: the transfer context's block (FWTRANSFERCONTEXT_SIZE bytes).
    unsafe {
        wr32(c, FWCOMMONCONTEXT_CCB_CTL, ctl_fa);
        wr32(c, FWCOMMONCONTEXT_CCB, ccb_fa);
        wr32(c, FWCOMMONCONTEXT_CONTEXT_STATE, state_fa);
        wr32(c, FWCOMMONCONTEXT_PRIORITY, 0);
        wr32(c, FWCOMMONCONTEXT_COMPAT_FLAGS, CONTEXT_COMPAT_FLAGS_HAS_DEFER_COUNT);
        wr32(c, FWCOMMONCONTEXT_MAX_DEADLINE_MS, FW_MAX_DEADLINE_MS);
        wr32(c, FWCOMMONCONTEXT_FW_MEM_CONTEXT, fmc_fa);
        wr32(c, FWCOMMONCONTEXT_SERVER_COMMON_CONTEXT_ID, SERVER_CONTEXT_ID);
        wr32(c, FWCOMMONCONTEXT_PID, 1);
        wr32(c, FWCOMMONCONTEXT_RANGE_CHECK_DM, DM_3D);
    }
    k.flush(k.heap_cpu(tq.tc_off), FWTRANSFERCONTEXT_SIZE);
    tq.wo = 0;
    tq.seq = 0;
    tq.kicks = 0;
    k.fence();

    if !tq.params.cpu.is_null() && tq.params_acked == 0 {
        let ret = mmu_cache_sync(k, tq);
        if ret != 0 {
            // Not live: the firmware was told of no context yet. The next
            // create asks for the acknowledgement again.
            return ret;
        }
        tq.params_acked = 1;
    }
    tq.live = 1;
    km_log!(
        k,
        Inf,
        "tq: context fw=0x{:08x} ccb {} KiB, params 0x{:x} +{} bytes",
        ctx_fwaddr(k, tq),
        TQ_CCCB_SIZE / 1024,
        tq.params.gpu,
        tq.params_bytes
    );
    0
}

// ---- the job ----------------------------------------------------------------------

/// Make room for `need` bytes at `*wo`: a group that would cross the ring's
/// end is preceded by a PADDING command that runs to the end.
fn ring_reserve(k: &YdPvrKm, ring: *mut u8, wo: &mut u32, need: u32) {
    if *wo + need > TQ_CCCB_SIZE {
        let ph = ring.wrapping_add(*wo as usize);
        let pad = TQ_CCCB_SIZE - *wo;
        // SAFETY: inside the ring.
        unsafe {
            core::ptr::write_bytes(ph, 0, CCB_CMD_HEADER_SIZE);
            wr32(ph, CCB_CMD_HEADER_TYPE, CCB_CMD_TYPE_PADDING);
            wr32(ph, CCB_CMD_HEADER_SIZE_FIELD, pad - CCB_CMD_HEADER_SIZE as u32);
        }
        k.flush(ph, pad as usize);
        *wo = 0;
    }
}

/// One command: header (`job_ref` its `ui32ExtJobRef`, which the firmware
/// copies into the job's HWPerf packets), body padded to 16 bytes.
fn ring_put(k: &YdPvrKm, ring: *mut u8, wo: &mut u32, ty: u32, job_ref: u32, body: &[u8]) {
    let h = ring.wrapping_add(*wo as usize);
    let padded = round_up(body.len() as u64, u64::from(CCB_CMD_ALIGN)) as u32;
    // SAFETY: the caller reserved the room.
    unsafe {
        core::ptr::write_bytes(h, 0, CCB_CMD_HEADER_SIZE + padded as usize);
        wr32(h, CCB_CMD_HEADER_TYPE, ty);
        wr32(h, CCB_CMD_HEADER_SIZE_FIELD, padded);
        wr32(h, CCB_CMD_HEADER_EXT_JOB_REF, job_ref);
        core::ptr::copy_nonoverlapping(body.as_ptr(), h.add(CCB_CMD_HEADER_SIZE), body.len());
    }
    k.flush(h, CCB_CMD_HEADER_SIZE + padded as usize);
    *wo = (*wo + CCB_CMD_HEADER_SIZE as u32 + padded) & (TQ_CCCB_SIZE - 1);
}

/// Queue one transfer job and kick it: `TQ_3D` with `body` as its command
/// (the caller's words, see the module text), then `UPDATE` of the fence
/// word to the job's sequence number, one KICK that names the transfer
/// context and no cleanup state. `fence_out` is the number [`wait`] takes.
///
/// 0; -EINVAL on a context that is not live or a body that is empty, not
/// whole dwords or over [`TQ_CMD_MAX_BYTES`]; -ESHUTDOWN on a stopped render
/// service.
pub fn submit(k: &mut YdPvrKm, tq: &mut PvrDebugTq, body: &[u8], fence_out: &mut u32) -> i32 {
    if tq.live == 0 || body.is_empty() || !body.len().is_multiple_of(4) || body.len() > TQ_CMD_MAX_BYTES as usize {
        return -errno::EINVAL;
    }
    if k.stop_cause != 0 {
        return -errno::ESHUTDOWN;
    }
    tq.seq = tq.seq.wrapping_add(1);
    let seq = tq.seq;
    let ring = k.heap_cpu(tq.cccb_off);
    let padded = round_up(body.len() as u64, u64::from(CCB_CMD_ALIGN)) as u32;
    let hdr = CCB_CMD_HEADER_SIZE as u32;
    let ufo_padded = round_up(UFO_SIZE as u64, u64::from(CCB_CMD_ALIGN)) as u32;
    let mut wo = tq.wo;
    ring_reserve(k, ring, &mut wo, hdr + padded + hdr + ufo_padded);
    ring_put(k, ring, &mut wo, CCB_CMD_TYPE_TQ_3D, seq, body);
    let mut ufo = [0u8; UFO_SIZE];
    ufo[UFO_ADDR..UFO_ADDR + 4].copy_from_slice(&k.heap_fwaddr(tq.ufo_off).to_le_bytes());
    ufo[UFO_VALUE..UFO_VALUE + 4].copy_from_slice(&seq.to_le_bytes());
    ring_put(k, ring, &mut wo, CCB_CMD_TYPE_UPDATE, seq, &ufo);
    tq.wo = wo;
    k.fence();

    let mut kick: KccbCmd = [0; KCCB_CMD_SIZE];
    put32(&mut kick, KCCB_CMD_TYPE, KCCB_CMD_KICK);
    put32(&mut kick, KCCB_KICK_CONTEXT, ctx_fwaddr(k, tq));
    put32(&mut kick, KCCB_KICK_CWOFF, wo);
    put32(&mut kick, KCCB_KICK_CWRAPMASK, TQ_CCCB_SIZE - 1);
    put32(&mut kick, KCCB_KICK_NUM_CLEANUP, 0);
    kccb_post(k, &kick);
    tq.kicks = tq.kicks.wrapping_add(1);
    *fence_out = seq;
    0
}

/// The bytes [`submit_chain`] writes for `count` jobs of `body_bytes` each:
/// the `FENCE` (with `after`), then a `TQ_3D` and its `UPDATE` a job.
#[cfg(feature = "pvr-tq-mipmap")]
fn chain_bytes(body_bytes: u32, count: u32, after: u32) -> u32 {
    let hdr = CCB_CMD_HEADER_SIZE as u32;
    let ufo = hdr + round_up(UFO_SIZE as u64, u64::from(CCB_CMD_ALIGN)) as u32;
    let job = hdr + round_up(u64::from(body_bytes), u64::from(CCB_CMD_ALIGN)) as u32 + ufo;
    (if after != 0 { ufo } else { 0 }) + count * job
}

/// The most jobs one [`submit_chain`] takes: the levels above 0 of the
/// longest chain (4096 texels a side, 13 levels).
#[cfg(feature = "pvr-tq-mipmap")]
pub const TQ_CHAIN_MAX_JOBS: u32 = 12;

/// Queue a chain of transfer jobs and kick it once: `bodies` holds `count`
/// command bodies of `body_bytes` each (the caller's words, as [`submit`]'s),
/// run in that order, each followed by the `UPDATE` of the context's fence
/// word to its own sequence number. With `after` not 0 the chain starts with
/// a `FENCE` on the render service's fragment fence word (`r.fufo_off`)
/// holding `after`: the firmware starts the first job once render kick
/// `after` has completed. That test is an equality test, so the caller keeps
/// every later render kick back until the chain has completed (the word then
/// still holds `after` whenever the firmware looks). `fence_out` is the last
/// job's number, what [`wait`] takes for the chain.
///
/// With the feature `pvr-tq-fence` the caller may instead queue the next
/// render kick at once, naming `fence_out` in it
/// (`PvrRenderKick::tq_after`), and the equality stays valid: that kick's
/// fragment commands are behind a FENCE on this context's fence word
/// holding `fence_out` ([`super::render::submit`], "the chain's fence"),
/// which the chain's last UPDATE writes. So the kick cannot finish, and so
/// cannot write the render fence word, before the whole chain has run, and
/// no later kick can either: the fragment CCB runs its commands in order.
/// The render fence word therefore holds `after` from the moment kick
/// `after` completes until this chain's last job has. What the caller must
/// keep is that EVERY render kick it submits while a chain may not have
/// started names the newest chain's fence.
///
/// A mapping made since the last render kick is new to the firmware: the MMU
/// caches are invalidated first, acknowledged, as before a render kick.
///
/// 0; -EINVAL on a context that is not live, before the render service is
/// up, for no job or more than [`TQ_CHAIN_MAX_JOBS`], a body that is empty,
/// not whole dwords or over [`TQ_CMD_MAX_BYTES`], or `bodies` of another
/// length; -ESHUTDOWN on a stopped render service; -EBUSY when the client
/// CCB has no room yet (the firmware has not read the jobs before it;
/// nothing was written); -ETIMEDOUT when the firmware did not acknowledge
/// the MMU invalidate (nothing was written, and the next kick asks again).
#[cfg(feature = "pvr-tq-mipmap")]
#[allow(clippy::too_many_arguments)] // the chain, its fence and the three states it is queued on
pub fn submit_chain(
    k: &mut YdPvrKm,
    r: &YdPvrRender,
    tq: &mut PvrDebugTq,
    bodies: &[u8],
    body_bytes: u32,
    count: u32,
    after: u32,
    fence_out: &mut u32,
) -> i32 {
    if tq.live == 0
        || r.inited == 0
        || count == 0
        || count > TQ_CHAIN_MAX_JOBS
        || body_bytes == 0
        || !body_bytes.is_multiple_of(4)
        || body_bytes > TQ_CMD_MAX_BYTES
        || bodies.len() != (body_bytes * count) as usize
    {
        return -errno::EINVAL;
    }
    if k.stop_cause != 0 {
        return -errno::ESHUTDOWN;
    }
    // Room: the chain is one group (never split by the ring's end), and one
    // byte stays free so that a full ring is not read as an empty one.
    let need = chain_bytes(body_bytes, count, after);
    k.invd(k.heap_cpu(tq.cccbctl_off), CCCB_CTL_SIZE);
    let ro = hrd(k, tq.cccbctl_off, CCCB_CTL_READ_OFFSET) & (TQ_CCCB_SIZE - 1);
    let used = tq.wo.wrapping_sub(ro) & (TQ_CCCB_SIZE - 1);
    let pad = if tq.wo + need > TQ_CCCB_SIZE { TQ_CCCB_SIZE - tq.wo } else { 0 };
    if used + pad + need >= TQ_CCCB_SIZE {
        return -errno::EBUSY;
    }
    if super::mmu::take_dirty(k) {
        let ret = mmu_cache_sync(k, tq);
        if ret != 0 {
            k.mmu_dirty = 1;
            return ret;
        }
    }

    let ring = k.heap_cpu(tq.cccb_off);
    let mut wo = tq.wo;
    ring_reserve(k, ring, &mut wo, need);
    let ufo_of = |addr: u32, value: u32| {
        let mut ufo = [0u8; UFO_SIZE];
        ufo[UFO_ADDR..UFO_ADDR + 4].copy_from_slice(&addr.to_le_bytes());
        ufo[UFO_VALUE..UFO_VALUE + 4].copy_from_slice(&value.to_le_bytes());
        ufo
    };
    if after != 0 {
        let fufo_fa = k.heap_fwaddr(r.fufo_off);
        ring_put(k, ring, &mut wo, CCB_CMD_TYPE_FENCE, tq.seq.wrapping_add(1), &ufo_of(fufo_fa, after));
    }
    let tq_ufo_fa = k.heap_fwaddr(tq.ufo_off);
    // the word a render kick that follows the chain on the GPU tests
    #[cfg(feature = "pvr-tq-fence")]
    super::render::set_tq_fence_word(tq_ufo_fa);
    for body in bodies.chunks_exact(body_bytes as usize) {
        tq.seq = tq.seq.wrapping_add(1);
        ring_put(k, ring, &mut wo, CCB_CMD_TYPE_TQ_3D, tq.seq, body);
        ring_put(k, ring, &mut wo, CCB_CMD_TYPE_UPDATE, tq.seq, &ufo_of(tq_ufo_fa, tq.seq));
    }
    tq.wo = wo;
    k.fence();

    let mut kick: KccbCmd = [0; KCCB_CMD_SIZE];
    put32(&mut kick, KCCB_CMD_TYPE, KCCB_CMD_KICK);
    put32(&mut kick, KCCB_KICK_CONTEXT, ctx_fwaddr(k, tq));
    put32(&mut kick, KCCB_KICK_CWOFF, wo);
    put32(&mut kick, KCCB_KICK_CWRAPMASK, TQ_CCCB_SIZE - 1);
    put32(&mut kick, KCCB_KICK_NUM_CLEANUP, 0);
    kccb_post(k, &kick);
    tq.kicks = tq.kicks.wrapping_add(1);
    *fence_out = tq.seq;
    0
}

/// The last fence the firmware wrote (0: none, or no context).
pub fn completed(k: &YdPvrKm, tq: &PvrDebugTq) -> u32 {
    if tq.live == 0 {
        return 0;
    }
    k.invd(k.heap_cpu(tq.ufo_off), 4);
    hrd(k, tq.ufo_off, 0)
}

/// Wait until the firmware wrote `fence` (or a later one), reading the
/// fence word every [`TQ_WAIT_POLL_US`]. Nothing else is done while it
/// waits: no doorbell is rung again and no kick is posted again, so the time
/// the caller measures around it is the job's alone. 0; -EINVAL on a context
/// that is not live; -ETIMEDOUT after `timeout_us`, with one line.
pub fn wait(k: &mut YdPvrKm, tq: &PvrDebugTq, fence: u32, timeout_us: u32) -> i32 {
    if tq.live == 0 {
        return -errno::EINVAL;
    }
    let mut waited = 0u32;
    loop {
        if advanced(completed(k, tq), fence) {
            return 0;
        }
        if waited >= timeout_us {
            break;
        }
        k.busy_wait_us(TQ_WAIT_POLL_US);
        waited = waited.saturating_add(TQ_WAIT_POLL_US);
    }
    k.invd(k.heap_cpu(tq.cccbctl_off), CCCB_CTL_SIZE);
    km_log!(
        k,
        Wrn,
        "tq: fence {} not reached after {} us (ufo {}, ccb wo {} ro {})",
        fence,
        timeout_us,
        hrd(k, tq.ufo_off, 0),
        tq.wo,
        hrd(k, tq.cccbctl_off, CCCB_CTL_READ_OFFSET)
    );
    -errno::ETIMEDOUT
}

/// Ask the firmware to let go of the context (the DDK's
/// RGXScheduleCleanupCommand: a CLEANUP of the common context, its answer
/// awaited for 100 ms in the command's KCCB return slot). 0 and the context
/// is no longer live (a later [`create`] builds it again in the same
/// blocks); -EBUSY when the firmware still has work of it (wait for the last
/// fence and call again; the context stays live); -ETIMEDOUT with no answer
/// (stays live); -EINVAL when it is not live.
pub fn destroy(k: &mut YdPvrKm, tq: &mut PvrDebugTq) -> i32 {
    if tq.live == 0 {
        return -errno::EINVAL;
    }
    let mut c: KccbCmd = [0; KCCB_CMD_SIZE];
    put32(&mut c, KCCB_CMD_TYPE, KCCB_CMD_CLEANUP);
    put32(&mut c, KCCB_CLEANUP_TYPE, CLEANUP_FWCOMMONCONTEXT);
    put32(&mut c, KCCB_CLEANUP_DATA, ctx_fwaddr(k, tq));
    let slot = kccb_post(k, &c);
    let rtn = k.kccb_rtn_off;
    let mut v = KCCB_RTN_SLOT_NO_RESPONSE;
    for _ in 0..ANSWER_POLLS {
        k.invd(k.heap_cpu(rtn).wrapping_add(slot as usize * 4), 4);
        v = hrd(k, rtn, slot as usize * 4);
        if v & KCCB_RTN_SLOT_CMD_EXECUTED != 0 {
            break;
        }
        k.busy_wait_us(50);
    }
    if v & KCCB_RTN_SLOT_CMD_EXECUTED == 0 {
        km_log!(k, Wrn, "tq: context cleanup not answered (slot {} = 0x{:x})", slot, v);
        return -errno::ETIMEDOUT;
    }
    if v & KCCB_RTN_SLOT_CLEANUP_BUSY != 0 {
        return -errno::EBUSY;
    }
    tq.live = 0;
    km_log!(k, Inf, "tq: context released after {} kick(s)", tq.kicks);
    0
}

// ---- the C ABI (the PowerVR debug namespace) ------------------------------------------
//
// `km` is the context of the PowerVR kernel side, `r` the render service's
// state and `tq` the caller's `struct pvr_debug_tq`, all valid and used by
// nobody else for the call.

/// # Safety
/// See the section comment.
#[cfg(feature = "test-knobs")]
#[no_mangle]
pub unsafe extern "C" fn pvr_debug_tq_create(
    k: *mut YdPvrKm,
    r: *const YdPvrRender,
    tq: *mut PvrDebugTq,
    params_bytes: u32,
) -> i32 {
    if k.is_null() || r.is_null() || tq.is_null() {
        return -errno::EINVAL;
    }
    // SAFETY: the caller's contract.
    unsafe { create(km(k), &*r, &mut *tq, params_bytes) }
}

/// # Safety
/// See the section comment; `cmd` valid for `cmd_bytes`, `fence_out` for
/// writing.
#[cfg(feature = "test-knobs")]
#[no_mangle]
pub unsafe extern "C" fn pvr_debug_tq_submit(
    k: *mut YdPvrKm,
    tq: *mut PvrDebugTq,
    cmd: *const u32,
    cmd_bytes: u32,
    fence_out: *mut u32,
) -> i32 {
    if k.is_null() || tq.is_null() || cmd.is_null() || fence_out.is_null() || cmd_bytes > TQ_CMD_MAX_BYTES {
        return -errno::EINVAL;
    }
    // SAFETY: the caller's contract.
    unsafe {
        let body = core::slice::from_raw_parts(cmd as *const u8, cmd_bytes as usize);
        submit(km(k), &mut *tq, body, &mut *fence_out)
    }
}

/// # Safety
/// See the section comment.
#[cfg(feature = "test-knobs")]
#[no_mangle]
pub unsafe extern "C" fn pvr_debug_tq_wait(k: *mut YdPvrKm, tq: *const PvrDebugTq, fence: u32, timeout_us: u32) -> i32 {
    if k.is_null() || tq.is_null() {
        return -errno::EINVAL;
    }
    // SAFETY: the caller's contract.
    unsafe { wait(km(k), &*tq, fence, timeout_us) }
}

/// # Safety
/// See the section comment.
#[cfg(feature = "test-knobs")]
#[no_mangle]
pub unsafe extern "C" fn pvr_debug_tq_completed(k: *const YdPvrKm, tq: *const PvrDebugTq) -> u32 {
    if k.is_null() || tq.is_null() {
        return 0;
    }
    // SAFETY: the caller's contract.
    unsafe { completed(&*k, &*tq) }
}

/// # Safety
/// See the section comment.
#[cfg(feature = "test-knobs")]
#[no_mangle]
pub unsafe extern "C" fn pvr_debug_tq_destroy(k: *mut YdPvrKm, tq: *mut PvrDebugTq) -> i32 {
    if k.is_null() || tq.is_null() {
        return -errno::EINVAL;
    }
    // SAFETY: the caller's contract.
    unsafe { destroy(km(k), &mut *tq) }
}

// ---- the C ABI of the mipmap chain (feature `pvr-tq-mipmap`) -------------------------
//
// What driver/src/pvr_tq_mip.c calls; the contract is the section above's.

/// [`create`] without a parameter block (the chain's blits have no
/// host-built ISP input).
///
/// # Safety
/// See the section comment.
#[cfg(feature = "pvr-tq-mipmap")]
#[no_mangle]
pub unsafe extern "C" fn yd_pvr_tq_create(k: *mut YdPvrKm, r: *const YdPvrRender, tq: *mut PvrDebugTq) -> i32 {
    if k.is_null() || r.is_null() || tq.is_null() {
        return -errno::EINVAL;
    }
    // SAFETY: the caller's contract.
    unsafe { create(km(k), &*r, &mut *tq, 0) }
}

/// [`submit_chain`].
///
/// # Safety
/// See the section comment; `bodies` valid for `count` * `body_bytes`,
/// `fence_out` for writing.
#[cfg(feature = "pvr-tq-mipmap")]
#[allow(clippy::too_many_arguments)] // submit_chain's, through C
#[no_mangle]
pub unsafe extern "C" fn yd_pvr_tq_submit_chain(
    k: *mut YdPvrKm,
    r: *const YdPvrRender,
    tq: *mut PvrDebugTq,
    bodies: *const u32,
    body_bytes: u32,
    count: u32,
    after: u32,
    fence_out: *mut u32,
) -> i32 {
    if k.is_null()
        || r.is_null()
        || tq.is_null()
        || bodies.is_null()
        || fence_out.is_null()
        || body_bytes > TQ_CMD_MAX_BYTES
        || count > TQ_CHAIN_MAX_JOBS
    {
        return -errno::EINVAL;
    }
    // SAFETY: the caller's contract.
    unsafe {
        let all = core::slice::from_raw_parts(bodies as *const u8, (body_bytes * count) as usize);
        submit_chain(km(k), &*r, &mut *tq, all, body_bytes, count, after, &mut *fence_out)
    }
}

/// [`wait`].
///
/// # Safety
/// See the section comment.
#[cfg(feature = "pvr-tq-mipmap")]
#[no_mangle]
pub unsafe extern "C" fn yd_pvr_tq_wait(k: *mut YdPvrKm, tq: *const PvrDebugTq, fence: u32, timeout_us: u32) -> i32 {
    if k.is_null() || tq.is_null() {
        return -errno::EINVAL;
    }
    // SAFETY: the caller's contract.
    unsafe { wait(km(k), &*tq, fence, timeout_us) }
}

/// [`completed`].
///
/// # Safety
/// See the section comment.
#[cfg(feature = "pvr-tq-mipmap")]
#[no_mangle]
pub unsafe extern "C" fn yd_pvr_tq_completed(k: *const YdPvrKm, tq: *const PvrDebugTq) -> u32 {
    if k.is_null() || tq.is_null() {
        return 0;
    }
    // SAFETY: the caller's contract.
    unsafe { completed(&*k, &*tq) }
}

#[cfg(test)]
mod tests {
    //! The transfer context's bytes and the job's encoding on a host
    //! carveout, against the DDK's sizes and offsets:
    //!
    //! ```text
    //! cargo test -p yakogl-drivers --features pvr,test-knobs gpu::pvr::transfer
    //! ```
    use super::*;
    use crate::gpu::pvr::km::YdPvrKmOps;
    use crate::gpu::pvr::mmu;
    use core::ffi::c_void;
    use std::cell::{Cell, RefCell};

    // The carveout: the firmware heap's main region, then the page-table
    // area, then the render pool.
    const KCTL: u32 = 0x1000;
    const KCMD: u32 = 0x1040; // 8 slots of KCCB commands
    const KRTN: u32 = 0x1600;
    const FMC: u32 = 0x2000; // the render service's memory context
    const HEAP0: u32 = 0x4000; // where the test's heap allocations start
    const MAIN_BYTES: u32 = 0x40000;
    const PT_END: u32 = 0x50000;
    const CARVEOUT_BYTES: usize = 0x80000;
    const PHYS: u64 = 0x9_0000_0000;

    /// The firmware's side: what it answers while the host waits.
    struct Sim {
        lines: RefCell<Vec<String>>,
        mem: Cell<*mut u8>,
        /// The MMUCACHE word (heap offset) and whether the firmware answers.
        ack_mmu: Cell<bool>,
        /// What the firmware writes into every KCCB return slot (0: nothing).
        rtn: Cell<u32>,
        /// The fence word (heap offset; 0: none yet), the value the firmware
        /// writes there, and after how many waits.
        ufo: Cell<u32>,
        done_seq: Cell<u32>,
        done_after: Cell<u32>,
        waits: Cell<u32>,
        waited_us: Cell<u64>,
    }

    unsafe extern "C" fn nop_range(_: *mut c_void, _: *const c_void, _: usize) {}
    unsafe extern "C" fn nop(_: *mut c_void) {}
    unsafe extern "C" fn busy_wait(ctx: *mut c_void, us: u32) {
        // SAFETY: ctx is the test's Sim, mem its carveout.
        let s = unsafe { &*(ctx as *const Sim) };
        let mem = s.mem.get();
        s.waits.set(s.waits.get() + 1);
        s.waited_us.set(s.waited_us.get() + u64::from(us));
        // SAFETY: every offset below is inside the carveout.
        unsafe {
            if s.ack_mmu.get() {
                // The last KCCB command, if an MMUCACHE: write its value to
                // its sync word.
                let wo = rd32(mem, KCTL as usize + CCB_CTL_WRITE_OFFSET);
                let cmd = mem.add(KCMD as usize + ((wo.wrapping_sub(1) & 7) as usize) * KCCB_CMD_SIZE);
                if rd32(cmd, KCCB_CMD_TYPE) == KCCB_CMD_MMUCACHE {
                    let sync = rd32(cmd, KCCB_MMUCACHE_SYNC) & 0x0FFF_FFFF;
                    wr32(mem, sync as usize, rd32(cmd, KCCB_MMUCACHE_SYNC_VALUE));
                }
            }
            if s.rtn.get() != 0 {
                for slot in 0..8 {
                    wr32(mem, KRTN as usize + slot * 4, s.rtn.get());
                }
            }
            if s.ufo.get() != 0 && s.waits.get() >= s.done_after.get() {
                wr32(mem, s.ufo.get() as usize, s.done_seq.get());
            }
        }
    }
    unsafe extern "C" fn log(ctx: *mut c_void, _: u32, b: *const u8, n: usize) {
        // SAFETY: ctx is the test's Sim; b is valid for n bytes.
        let s = unsafe { &*(ctx as *const Sim) };
        s.lines.borrow_mut().push(String::from_utf8_lossy(unsafe { core::slice::from_raw_parts(b, n) }).into_owned());
    }

    struct Rig {
        mem: Vec<u32>,
        _regs: Vec<u32>,
        sim: Box<Sim>,
        _ops: Box<YdPvrKmOps>,
        k: Box<YdPvrKm>,
        r: Box<YdPvrRender>,
        tq: Box<PvrDebugTq>,
    }

    impl Rig {
        fn w(&self, off: u32) -> u32 {
            self.mem[off as usize / 4]
        }
        fn bytes(&self, off: u32, n: usize) -> Vec<u8> {
            (0..n).map(|i| (self.w(off + (i as u32 & !3)) >> (8 * (i % 4))) as u8).collect()
        }
        fn fa(&self, off: u32) -> u32 {
            self.k.heap_fwaddr(off)
        }
        /// The KCCB command in `slot`, as dwords.
        fn kccb(&self, slot: u32) -> Vec<u32> {
            (0..KCCB_CMD_SIZE as u32 / 4).map(|i| self.w(KCMD + slot * KCCB_CMD_SIZE as u32 + 4 * i)).collect()
        }
        fn kccb_wo(&self) -> u32 {
            self.w(KCTL + CCB_CTL_WRITE_OFFSET as u32)
        }
        fn lines(&self) -> Vec<String> {
            self.sim.lines.borrow().clone()
        }
    }

    /// A kernel side with a firmware heap, page tables and a render pool,
    /// the render service "up" (its memory context at [`FMC`]), and a
    /// firmware that acknowledges MMUCACHE commands.
    fn rig() -> Rig {
        let mut mem = vec![0u32; CARVEOUT_BYTES / 4];
        let cpu = mem.as_mut_ptr() as *mut u8;
        let sim = Box::new(Sim {
            lines: RefCell::new(Vec::new()),
            mem: Cell::new(cpu),
            ack_mmu: Cell::new(true),
            rtn: Cell::new(0),
            ufo: Cell::new(0),
            done_seq: Cell::new(0),
            done_after: Cell::new(0),
            waits: Cell::new(0),
            waited_us: Cell::new(0),
        });
        let ops = Box::new(YdPvrKmOps {
            ctx: &*sim as *const Sim as *mut c_void,
            flush: nop_range,
            invd: nop_range,
            fence: nop,
            busy_wait_us: busy_wait,
            log,
            wait_irq_us: None,
        });
        // SAFETY: repr(C) structs of integers, raw pointers and arrays of
        // them; all-zero is a valid value of each.
        let mut k: Box<YdPvrKm> = Box::new(unsafe { core::mem::zeroed() });
        let mut r: Box<YdPvrRender> = Box::new(unsafe { core::mem::zeroed() });
        let tq: Box<PvrDebugTq> = Box::new(unsafe { core::mem::zeroed() });
        let mut regs = vec![0u32; 0x4000];
        k.cpu = cpu;
        k.phys = PHYS;
        k.size = CARVEOUT_BYTES as u64;
        k.ops = &*ops;
        k.fw_main_size = MAIN_BYTES;
        k.fw_config_off = u32::MAX;
        k.heap_next = HEAP0;
        k.pt_area_off = MAIN_BYTES;
        k.pt_next = MAIN_BYTES;
        k.pt_area_end = PT_END;
        k.pool_off = PT_END;
        k.pool_next = PT_END;
        k.kccb_ctl_off = KCTL;
        k.kccb_cmds_off = KCMD;
        k.kccb_rtn_off = KRTN;
        k.regs = regs.as_mut_ptr() as usize;
        mem[KCTL as usize / 4 + CCB_CTL_WRAP_MASK / 4] = 7;
        mmu::init(&mut k);
        r.inited = 1;
        r.fmc_off = FMC;
        Rig { mem, _regs: regs, sim, _ops: ops, k, r, tq }
    }

    fn created(params_bytes: u32) -> Rig {
        let mut t = rig();
        assert_eq!(create(&mut t.k, &t.r, &mut t.tq, params_bytes), 0);
        t
    }

    fn words(n: u32) -> Vec<u8> {
        (0..n).flat_map(|i| (0xC0DE_0000u32 + i).to_le_bytes()).collect()
    }

    /// The numbers this module adds to [`super::super::fwif`], each against
    /// the expression that names it in the vendored DDK headers with the
    /// AM62P configuration (the flags of driver/tools/offsetof/ddk-cflags.sh,
    /// one `_Static_assert` a pin, as tools/pvr/km/pins_check.c does for the
    /// whole list in the gate).
    #[test]
    fn the_transfer_numbers_are_the_ddk_headers() {
        let root = format!("{}/../..", env!("CARGO_MANIFEST_DIR"));
        let wanted = [
            "sizeof(RGXFWIF_FWTRANSFERCONTEXT)",
            "offsetof(RGXFWIF_FWTRANSFERCONTEXT, sTQContext)",
            "RGXFWIF_CCB_CMD_TYPE_TQ_3D",
            "PVRSRV_RGX_LOG2_CLIENT_CCB_SIZE_TQ3D",
            "RGX_TQ3DPARAMETERS_HEAP_BASE",
            "RGXFWIF_CLEANUP_FWCOMMONCONTEXT",
        ];
        let pins: Vec<_> = wanted
            .iter()
            .map(|w| PINS.iter().find(|(c, _)| c == w).unwrap_or_else(|| panic!("no pin for {w}")))
            .collect();
        let mut src = String::from("#define TEE_DDK\n#include <stddef.h>\n#include \"pvr_ddk.h\"\n");
        for (c, v) in &pins {
            src += &format!("_Static_assert((unsigned long long)({c}) == {v}ull, \"{c}\");\n");
        }
        // What the module assumes of the structures beside the pins: the
        // transfer context is exactly one common context, and a UFO fits
        // one 16-byte command unit.
        src +=
            "_Static_assert(sizeof(RGXFWIF_FWTRANSFERCONTEXT) == sizeof(RGXFWIF_FWCOMMONCONTEXT), \"one context\");\n";
        src += "_Static_assert(sizeof(RGXFWIF_UFO) <= 16, \"UFO\");\n";
        let flags = std::process::Command::new("sh")
            .arg(format!("{root}/driver/tools/offsetof/ddk-cflags.sh"))
            .output()
            .expect("ddk-cflags.sh");
        assert!(flags.status.success());
        let flags = String::from_utf8(flags.stdout).unwrap();
        let mut cc = std::process::Command::new("cc")
            .args(["-std=gnu11", "-fsyntax-only", "-w", "-x", "c", "-"])
            .args(flags.split_whitespace())
            .stdin(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .expect("cc");
        {
            use std::io::Write;
            cc.stdin.take().unwrap().write_all(src.as_bytes()).unwrap();
        }
        let out = cc.wait_with_output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        // The values themselves, so that a pin edited together with the
        // module is seen here.
        assert_eq!(CCB_CMD_TYPE_TQ_3D, CCB_CMD_TYPE_GEOM + 1);
        assert_eq!(CCB_CMD_TYPE_TQ_3D + 1, CCB_CMD_TYPE_3D);
        assert_eq!(TQ_CCCB_SIZE, 16 * 1024);
        assert_eq!(FWTRANSFERCONTEXT_SIZE, FWRENDERCONTEXT_3D_CONTEXT);
    }

    #[test]
    fn create_fills_the_common_context_at_the_ddk_offsets() {
        let t = created(0x3000);
        let tq = &t.tq;
        assert_eq!((tq.live, tq.built), (1, 1));
        let c = tq.tc_off + FWTRANSFERCONTEXT_TQ_CONTEXT as u32;
        assert_eq!(t.w(c + FWCOMMONCONTEXT_CCB_CTL as u32), t.fa(tq.cccbctl_off));
        assert_eq!(t.w(c + FWCOMMONCONTEXT_CCB as u32), t.fa(tq.cccb_off));
        assert_eq!(t.w(c + FWCOMMONCONTEXT_CONTEXT_STATE as u32), t.fa(tq.state_off));
        assert_eq!(t.w(c + FWCOMMONCONTEXT_PRIORITY as u32), 0);
        assert_eq!(t.w(c + FWCOMMONCONTEXT_COMPAT_FLAGS as u32), CONTEXT_COMPAT_FLAGS_HAS_DEFER_COUNT);
        assert_eq!(t.w(c + FWCOMMONCONTEXT_MAX_DEADLINE_MS as u32), 40000);
        assert_eq!(t.w(c + FWCOMMONCONTEXT_FW_MEM_CONTEXT as u32), t.fa(FMC));
        assert_eq!(t.w(c + FWCOMMONCONTEXT_SERVER_COMMON_CONTEXT_ID as u32), 4);
        assert_eq!(t.w(c + FWCOMMONCONTEXT_PID as u32), 1);
        assert_eq!(t.w(c + FWCOMMONCONTEXT_RANGE_CHECK_DM as u32), DM_3D);
        // Nothing else of the context is written.
        let named = [
            FWCOMMONCONTEXT_CCB_CTL,
            FWCOMMONCONTEXT_CCB,
            FWCOMMONCONTEXT_CONTEXT_STATE,
            FWCOMMONCONTEXT_COMPAT_FLAGS,
            FWCOMMONCONTEXT_MAX_DEADLINE_MS,
            FWCOMMONCONTEXT_FW_MEM_CONTEXT,
            FWCOMMONCONTEXT_SERVER_COMMON_CONTEXT_ID,
            FWCOMMONCONTEXT_PID,
            FWCOMMONCONTEXT_RANGE_CHECK_DM,
        ];
        for at in (0..FWTRANSFERCONTEXT_SIZE).step_by(4) {
            if !named.contains(&at) {
                assert_eq!(t.w(c + at as u32), 0, "context word at {at}");
            }
        }
        // The CCB control: the DDK's TQ3D ring, both offsets at 0.
        assert_eq!(t.w(tq.cccbctl_off + CCCB_CTL_WRAP_MASK as u32), 16 * 1024 - 1);
        assert_eq!(t.w(tq.cccbctl_off + CCCB_CTL_WRITE_OFFSET as u32), 0);
        assert_eq!(t.w(tq.cccbctl_off + CCCB_CTL_READ_OFFSET as u32), 0);
        // Every block on its own 128-byte line, none overlapping.
        let blocks = [
            (tq.tc_off, FWTRANSFERCONTEXT_SIZE as u32),
            (tq.cccb_off, TQ_CCCB_SIZE),
            (tq.cccbctl_off, CCCB_CTL_SIZE as u32),
            (tq.state_off, 1024),
            (tq.ufo_off, 8),
            (tq.mc_sync_off, 4),
        ];
        for (i, &(o, n)) in blocks.iter().enumerate() {
            assert_eq!(o % 128, 0);
            assert!(o >= HEAP0);
            for &(o2, _) in &blocks[i + 1..] {
                assert!(o2 >= (o + n).next_multiple_of(128), "block at {o:#x}+{n:#x} and {o2:#x}");
            }
        }
    }

    #[test]
    fn create_maps_the_parameter_block_in_the_tq3dparameters_heap_and_has_it_acknowledged() {
        let t = created(0x3000);
        let p = t.tq.params;
        assert_eq!(p.gpu, 0xE4_0000_0000);
        assert_eq!(t.tq.params_bytes, 0x3000);
        assert_eq!(p.cpu as usize, t.mem.as_ptr() as usize + PT_END as usize);
        for page in 0..3u64 {
            let pte = mmu::lookup(&t.k, p.gpu + page * 0x1000);
            assert_ne!(pte, 0, "page {page} unmapped");
            assert_eq!(pte & 0xFF_FFFF_F000, PHYS + u64::from(PT_END) + page * 0x1000);
        }
        assert_eq!(mmu::lookup(&t.k, p.gpu + 0x3000), 0);
        // One KCCB command so far: the MMUCACHE, acknowledged in the
        // context's own sync word.
        assert_eq!(t.kccb_wo(), 1);
        let mc = t.kccb(0);
        assert_eq!(mc[KCCB_CMD_TYPE / 4], KCCB_CMD_MMUCACHE);
        assert_eq!(
            mc[KCCB_MMUCACHE_FLAGS / 4],
            MMUCACHEDATA_FLAGS_PT | MMUCACHEDATA_FLAGS_PD | MMUCACHEDATA_FLAGS_PC | MMUCACHEDATA_FLAGS_TLB
        );
        assert_eq!(mc[KCCB_MMUCACHE_SYNC / 4], t.fa(t.tq.mc_sync_off));
        assert_eq!(mc[KCCB_MMUCACHE_SYNC_VALUE / 4], 1);
        assert_eq!(t.w(t.tq.mc_sync_off), 1);
    }

    #[test]
    fn create_without_a_parameter_block_posts_nothing() {
        let t = created(0);
        assert!(t.tq.params.cpu.is_null());
        assert_eq!(t.kccb_wo(), 0);
        assert_eq!(t.k.pool_next, PT_END);
    }

    #[test]
    fn create_is_refused_without_a_render_service_twice_or_when_stopped() {
        let mut t = rig();
        t.r.inited = 0;
        assert_eq!(create(&mut t.k, &t.r, &mut t.tq, 0), -errno::EINVAL);
        t.r.inited = 1;
        t.k.stop_cause = 4;
        assert_eq!(create(&mut t.k, &t.r, &mut t.tq, 0), -errno::ESHUTDOWN);
        t.k.stop_cause = 0;
        assert_eq!(t.k.heap_next, HEAP0, "a refused create allocates nothing");
        assert_eq!(create(&mut t.k, &t.r, &mut t.tq, 0), 0);
        assert_eq!(create(&mut t.k, &t.r, &mut t.tq, 0), -errno::EINVAL);
    }

    #[test]
    fn create_with_no_pool_left_or_no_acknowledgement_leaves_no_live_context() {
        let mut t = rig();
        assert_eq!(create(&mut t.k, &t.r, &mut t.tq, CARVEOUT_BYTES as u32), -errno::ENOMEM);
        assert_eq!((t.tq.live, t.tq.built), (0, 0));
        assert_eq!(t.k.heap_next, HEAP0);

        t.sim.ack_mmu.set(false);
        assert_eq!(create(&mut t.k, &t.r, &mut t.tq, 0x1000), -errno::ETIMEDOUT);
        assert_eq!(t.tq.live, 0);
        assert!(t.lines().iter().any(|l| l.contains("tq: MMUCACHE ack not seen (sync=0 want=1)")), "{:?}", t.lines());
        assert_eq!(t.sim.waited_us.get(), 100_000);
        // The block stays, and the next create asks the firmware again
        // before the context is live.
        assert_eq!((t.tq.built, t.tq.params_acked, t.kccb_wo()), (1, 0, 1));
        t.sim.ack_mmu.set(true);
        assert_eq!(create(&mut t.k, &t.r, &mut t.tq, 0x1000), 0);
        assert_eq!((t.tq.live, t.tq.params_acked, t.kccb_wo()), (1, 1, 2));
        assert_eq!(t.kccb(1)[KCCB_MMUCACHE_SYNC_VALUE / 4], 2);
    }

    /// The job's bytes: a TQ_3D command with the caller's words, then the
    /// UPDATE of the fence word, each an `RGXFWIF_CCB_CMD_HEADER` and a body
    /// in 16-byte units; one KICK that names the context.
    #[test]
    fn submit_writes_a_tq_3d_command_its_update_and_one_kick() {
        let mut t = created(0);
        let body = words(43); // 172 bytes: padded to 176
        let mut fence = 0;
        assert_eq!(submit(&mut t.k, &mut t.tq, &body, &mut fence), 0);
        assert_eq!(fence, 1);
        let ring = t.tq.cccb_off;
        // the TQ_3D header
        assert_eq!(t.w(ring + CCB_CMD_HEADER_TYPE as u32), 0x2ABC_80CA);
        assert_eq!(t.w(ring + CCB_CMD_HEADER_SIZE_FIELD as u32), 176);
        assert_eq!(t.w(ring + CCB_CMD_HEADER_EXT_JOB_REF as u32), 1);
        assert_eq!(t.w(ring + 12), 0, "ui32IntJobRef");
        // the caller's words, untouched, and the padding zero
        assert_eq!(t.bytes(ring + 16, 172), body);
        assert_eq!(t.w(ring + 16 + 172), 0);
        // the UPDATE
        let u = ring + 16 + 176;
        assert_eq!(t.w(u + CCB_CMD_HEADER_TYPE as u32), CCB_CMD_TYPE_UPDATE);
        assert_eq!(t.w(u + CCB_CMD_HEADER_SIZE_FIELD as u32), 16);
        assert_eq!(t.w(u + CCB_CMD_HEADER_EXT_JOB_REF as u32), 1);
        assert_eq!(t.w(u + 16 + UFO_ADDR as u32), t.fa(t.tq.ufo_off));
        assert_eq!(t.w(u + 16 + UFO_VALUE as u32), 1);
        assert_eq!(t.tq.wo, 16 + 176 + 16 + 16);
        // the KICK
        assert_eq!(t.kccb_wo(), 1);
        let kick = t.kccb(0);
        assert_eq!(kick[KCCB_CMD_TYPE / 4], KCCB_CMD_KICK);
        assert_eq!(kick[KCCB_KICK_CONTEXT / 4], t.fa(t.tq.tc_off));
        assert_eq!(kick[KCCB_KICK_CWOFF / 4], t.tq.wo);
        assert_eq!(kick[KCCB_KICK_CWRAPMASK / 4], TQ_CCCB_SIZE - 1);
        assert_eq!(kick[KCCB_KICK_NUM_CLEANUP / 4], 0);
        assert!(kick[KCCB_KICK_CLEANUP_CTL / 4..].iter().all(|&w| w == 0));
        // The host never writes the client CCB's control: the KICK carries
        // the new write offset.
        assert_eq!(t.w(t.tq.cccbctl_off + CCCB_CTL_WRITE_OFFSET as u32), 0);
    }

    #[test]
    fn a_second_job_follows_the_first_with_the_next_fence() {
        let mut t = created(0);
        let (mut f1, mut f2) = (0, 0);
        assert_eq!(submit(&mut t.k, &mut t.tq, &words(4), &mut f1), 0);
        assert_eq!(submit(&mut t.k, &mut t.tq, &words(4), &mut f2), 0);
        assert_eq!((f1, f2), (1, 2));
        let second = t.tq.cccb_off + 64;
        assert_eq!(t.w(second + CCB_CMD_HEADER_TYPE as u32), CCB_CMD_TYPE_TQ_3D);
        assert_eq!(t.w(second + CCB_CMD_HEADER_EXT_JOB_REF as u32), 2);
        assert_eq!(t.w(second + 32 + 16 + UFO_VALUE as u32), 2);
        assert_eq!(t.kccb(1)[KCCB_KICK_CWOFF / 4], 128);
        assert_eq!(t.tq.kicks, 2);
    }

    /// The firmware reads a command whole: a job that does not fit before
    /// the ring's end follows a PADDING command that runs to the end.
    #[test]
    fn a_job_at_the_ring_end_follows_a_padding_command() {
        let mut t = created(0);
        t.tq.wo = TQ_CCCB_SIZE - 48;
        let mut fence = 0;
        assert_eq!(submit(&mut t.k, &mut t.tq, &words(4), &mut fence), 0);
        let ring = t.tq.cccb_off;
        let pad = ring + TQ_CCCB_SIZE - 48;
        assert_eq!(t.w(pad + CCB_CMD_HEADER_TYPE as u32), CCB_CMD_TYPE_PADDING);
        assert_eq!(t.w(pad + CCB_CMD_HEADER_SIZE_FIELD as u32), 32);
        assert_eq!(t.w(ring + CCB_CMD_HEADER_TYPE as u32), CCB_CMD_TYPE_TQ_3D);
        assert_eq!(t.tq.wo, 64);

        // A job that ends exactly at the ring's end is not padded, and the
        // offset the KICK carries is the masked one.
        t.tq.wo = TQ_CCCB_SIZE - 64;
        assert_eq!(submit(&mut t.k, &mut t.tq, &words(4), &mut fence), 0);
        assert_eq!(t.w(ring + TQ_CCCB_SIZE - 64 + CCB_CMD_HEADER_TYPE as u32), CCB_CMD_TYPE_TQ_3D);
        assert_eq!(t.tq.wo, 0);
        assert_eq!(t.kccb(1)[KCCB_KICK_CWOFF / 4], 0);
    }

    #[test]
    fn submit_refuses_a_body_it_cannot_frame_and_a_context_that_is_not_live() {
        let mut t = rig();
        let mut fence = 9;
        assert_eq!(submit(&mut t.k, &mut t.tq, &words(4), &mut fence), -errno::EINVAL);
        assert_eq!(create(&mut t.k, &t.r, &mut t.tq, 0), 0);
        assert_eq!(submit(&mut t.k, &mut t.tq, &[], &mut fence), -errno::EINVAL);
        assert_eq!(submit(&mut t.k, &mut t.tq, &[0; 6], &mut fence), -errno::EINVAL);
        let big = vec![0u8; TQ_CMD_MAX_BYTES as usize + 4];
        assert_eq!(submit(&mut t.k, &mut t.tq, &big, &mut fence), -errno::EINVAL);
        t.k.stop_cause = 4;
        assert_eq!(submit(&mut t.k, &mut t.tq, &words(4), &mut fence), -errno::ESHUTDOWN);
        assert_eq!((fence, t.tq.seq, t.tq.wo, t.kccb_wo()), (9, 0, 0, 0));
        t.k.stop_cause = 0;
        assert_eq!(submit(&mut t.k, &mut t.tq, &big[..TQ_CMD_MAX_BYTES as usize], &mut fence), 0);
    }

    #[test]
    fn wait_ends_on_the_first_read_after_the_fence_moved() {
        let mut t = created(0);
        let mut fence = 0;
        assert_eq!(submit(&mut t.k, &mut t.tq, &words(4), &mut fence), 0);
        assert_eq!(completed(&t.k, &t.tq), 0);
        t.sim.ufo.set(t.tq.ufo_off);
        t.sim.done_seq.set(1);
        t.sim.done_after.set(5);
        assert_eq!(wait(&mut t.k, &t.tq, fence, 10_000), 0);
        assert_eq!(t.sim.waits.get(), 5);
        assert_eq!(t.sim.waited_us.get(), 5 * u64::from(TQ_WAIT_POLL_US));
        assert_eq!(completed(&t.k, &t.tq), 1);
        // already reached: no wait at all, and an older fence is reached too
        assert_eq!(wait(&mut t.k, &t.tq, fence, 0), 0);
        assert_eq!(t.sim.waits.get(), 5);
        // nothing was posted or rung while it waited
        assert_eq!(t.kccb_wo(), 1);
    }

    #[test]
    fn wait_times_out_after_exactly_the_timeout_with_one_line() {
        let mut t = created(0);
        let mut fence = 0;
        assert_eq!(submit(&mut t.k, &mut t.tq, &words(4), &mut fence), 0);
        assert_eq!(wait(&mut t.k, &t.tq, fence, 1000), -errno::ETIMEDOUT);
        assert_eq!(t.sim.waited_us.get(), 1000);
        let lines = t.lines();
        let said: Vec<_> = lines.iter().filter(|l| l.contains("not reached")).collect();
        assert_eq!(said, ["tq: fence 1 not reached after 1000 us (ufo 0, ccb wo 64 ro 0)"]);
        assert_eq!(t.kccb_wo(), 1);
    }

    /// The destroy is a CLEANUP of the common context; a later create builds
    /// the context again in the same blocks, so rounds of create, use and
    /// destroy take the memory once.
    #[test]
    fn destroy_cleans_the_context_up_and_a_new_create_reuses_its_blocks() {
        let mut t = created(0x2000);
        let mut fence = 0;
        assert_eq!(submit(&mut t.k, &mut t.tq, &words(8), &mut fence), 0);
        let (heap_next, pool_next) = (t.k.heap_next, t.k.pool_next);
        let (tc, ccb, params) = (t.tq.tc_off, t.tq.cccb_off, t.tq.params);

        // still running: the context stays live
        t.sim.rtn.set(KCCB_RTN_SLOT_CMD_EXECUTED | KCCB_RTN_SLOT_CLEANUP_BUSY);
        assert_eq!(destroy(&mut t.k, &mut t.tq), -errno::EBUSY);
        assert_eq!(t.tq.live, 1);
        let c = t.kccb(2);
        assert_eq!(c[KCCB_CMD_TYPE / 4], KCCB_CMD_CLEANUP);
        assert_eq!(c[KCCB_CLEANUP_TYPE / 4], 0, "RGXFWIF_CLEANUP_FWCOMMONCONTEXT");
        assert_eq!(c[KCCB_CLEANUP_DATA / 4], t.fa(tc));

        t.sim.rtn.set(KCCB_RTN_SLOT_CMD_EXECUTED);
        assert_eq!(destroy(&mut t.k, &mut t.tq), 0);
        assert_eq!((t.tq.live, t.tq.built), (0, 1));
        assert_eq!(destroy(&mut t.k, &mut t.tq), -errno::EINVAL);
        assert_eq!(submit(&mut t.k, &mut t.tq, &words(8), &mut fence), -errno::EINVAL);
        assert_eq!(wait(&mut t.k, &t.tq, 1, 0), -errno::EINVAL);
        assert_eq!(completed(&t.k, &t.tq), 0);

        // The firmware's leftovers in the context and the control go.
        let (tcw, ctl) = (tc as usize / 4, t.tq.cccbctl_off as usize / 4);
        t.mem[tcw + 5] = 0xDEAD;
        t.mem[ctl + CCCB_CTL_READ_OFFSET / 4] = 64;
        let posts = t.kccb_wo();
        assert_eq!(create(&mut t.k, &t.r, &mut t.tq, 0x2000), 0);
        assert_eq!((t.k.heap_next, t.k.pool_next), (heap_next, pool_next));
        assert_eq!((t.tq.tc_off, t.tq.cccb_off, t.tq.params), (tc, ccb, params));
        assert_eq!((t.tq.wo, t.tq.seq), (0, 0));
        assert_eq!(t.mem[tcw + 5], 0);
        assert_eq!(t.mem[ctl + CCCB_CTL_READ_OFFSET / 4], 0);
        assert_eq!(t.w(t.tq.ufo_off), 0);
        // the mapping is not new: no second MMUCACHE
        assert_eq!(t.kccb_wo(), posts);
        assert_eq!(submit(&mut t.k, &mut t.tq, &words(8), &mut fence), 0);
        assert_eq!(fence, 1);
        // a bigger block than the one built cannot be had
        assert_eq!(destroy(&mut t.k, &mut t.tq), 0);
        assert_eq!(create(&mut t.k, &t.r, &mut t.tq, 0x3000), -errno::EINVAL);
        assert_eq!(t.tq.live, 0);
    }

    #[test]
    fn a_destroy_the_firmware_does_not_answer_times_out_and_stays_live() {
        let mut t = created(0);
        assert_eq!(destroy(&mut t.k, &mut t.tq), -errno::ETIMEDOUT);
        assert_eq!(t.tq.live, 1);
        assert_eq!(t.sim.waited_us.get(), 100_000);
        assert!(t.lines().iter().any(|l| l.contains("tq: context cleanup not answered (slot 0 = 0x0)")));
    }

    /// The render service's fragment fence word in the chain tests (a heap
    /// offset of the rig's, below [`HEAP0`]).
    #[cfg(feature = "pvr-tq-mipmap")]
    const FUFO: u32 = 0x3000;

    #[cfg(feature = "pvr-tq-mipmap")]
    fn chain_rig() -> Rig {
        let mut t = created(0);
        t.r.fufo_off = FUFO;
        t.k.mmu_dirty = 0;
        t
    }

    /// The command at `at` of the ring: (type, body size, job reference).
    #[cfg(feature = "pvr-tq-mipmap")]
    fn cmd(t: &Rig, at: u32) -> (u32, u32, u32) {
        let c = t.tq.cccb_off + at;
        (
            t.w(c + CCB_CMD_HEADER_TYPE as u32),
            t.w(c + CCB_CMD_HEADER_SIZE_FIELD as u32),
            t.w(c + CCB_CMD_HEADER_EXT_JOB_REF as u32),
        )
    }

    /// A chain is a FENCE on the render's fence word, then a TQ_3D and the
    /// UPDATE of the context's own word a level, and one KICK for all of it.
    #[cfg(feature = "pvr-tq-mipmap")]
    #[test]
    fn a_chain_is_one_fence_then_a_job_and_its_update_a_level_and_one_kick() {
        let mut t = chain_rig();
        let bodies = words(3 * 40); // three bodies of 160 bytes
        let mut fence = 0;
        assert_eq!(submit_chain(&mut t.k, &t.r, &mut t.tq, &bodies, 160, 3, 77, &mut fence), 0);
        assert_eq!((fence, t.tq.seq), (3, 3));
        let ring = t.tq.cccb_off;
        // the FENCE: render kick 77's word, by equality
        assert_eq!(cmd(&t, 0), (CCB_CMD_TYPE_FENCE, 16, 1));
        assert_eq!(t.w(ring + 16 + UFO_ADDR as u32), t.fa(FUFO));
        assert_eq!(t.w(ring + 16 + UFO_VALUE as u32), 77);
        // the jobs, each with its words and its own fence value
        let job = 16 + 160 + 16 + 16;
        for l in 0..3u32 {
            let at = 32 + l * job;
            assert_eq!(cmd(&t, at), (CCB_CMD_TYPE_TQ_3D, 160, l + 1));
            assert_eq!(t.bytes(ring + at + 16, 160), bodies[(l * 160) as usize..((l + 1) * 160) as usize]);
            let u = at + 16 + 160;
            assert_eq!(cmd(&t, u), (CCB_CMD_TYPE_UPDATE, 16, l + 1));
            assert_eq!(t.w(ring + u + 16 + UFO_ADDR as u32), t.fa(t.tq.ufo_off));
            assert_eq!(t.w(ring + u + 16 + UFO_VALUE as u32), l + 1);
        }
        assert_eq!(t.tq.wo, 32 + 3 * job);
        assert_eq!(chain_bytes(160, 3, 77), t.tq.wo);
        // one KICK, no MMUCACHE: no mapping was new
        assert_eq!((t.kccb_wo(), t.tq.kicks), (1, 1));
        let kick = t.kccb(0);
        assert_eq!(kick[KCCB_CMD_TYPE / 4], KCCB_CMD_KICK);
        assert_eq!(kick[KCCB_KICK_CONTEXT / 4], t.fa(t.tq.tc_off));
        assert_eq!(kick[KCCB_KICK_CWOFF / 4], t.tq.wo);
        // the render service's word is only named, never written
        assert_eq!(t.w(FUFO), 0);
    }

    #[cfg(feature = "pvr-tq-mipmap")]
    #[test]
    fn a_chain_after_no_kick_has_no_fence_and_the_next_chain_goes_on_counting() {
        let mut t = chain_rig();
        let (mut f1, mut f2) = (0, 0);
        assert_eq!(submit_chain(&mut t.k, &t.r, &mut t.tq, &words(8), 16, 2, 0, &mut f1), 0);
        assert_eq!(cmd(&t, 0), (CCB_CMD_TYPE_TQ_3D, 16, 1));
        assert_eq!(cmd(&t, 32), (CCB_CMD_TYPE_UPDATE, 16, 1));
        assert_eq!(cmd(&t, 64), (CCB_CMD_TYPE_TQ_3D, 16, 2));
        assert_eq!(t.tq.wo, 128);
        assert_eq!(submit_chain(&mut t.k, &t.r, &mut t.tq, &words(4), 16, 1, 5, &mut f2), 0);
        assert_eq!((f1, f2), (2, 3));
        assert_eq!(cmd(&t, 128), (CCB_CMD_TYPE_FENCE, 16, 3));
        assert_eq!(cmd(&t, 160), (CCB_CMD_TYPE_TQ_3D, 16, 3));
        assert_eq!(t.kccb(1)[KCCB_KICK_CWOFF / 4], 128 + 32 + 64);
    }

    /// A chain is never written over jobs the firmware has not read: the
    /// room is counted against the control's read offset, the padding that
    /// keeps the chain in one piece included.
    #[cfg(feature = "pvr-tq-mipmap")]
    #[test]
    fn a_chain_with_no_room_in_the_ring_is_refused_whole() {
        let mut t = chain_rig();
        let mut fence = 9;
        let bodies = words(12 * 40);
        let need = chain_bytes(160, 12, 1);
        // a ring the firmware has read 16 bytes of since it was full
        t.tq.wo = TQ_CCCB_SIZE - need;
        let ctl = (t.tq.cccbctl_off as usize + CCCB_CTL_READ_OFFSET) / 4;
        t.mem[ctl] = TQ_CCCB_SIZE - need + 16;
        assert_eq!(submit_chain(&mut t.k, &t.r, &mut t.tq, &bodies, 160, 12, 1, &mut fence), -errno::EBUSY);
        assert_eq!((fence, t.tq.seq, t.tq.wo, t.kccb_wo()), (9, 0, TQ_CCCB_SIZE - need, 0));
        // it has read up to the write offset: the chain fits to the end
        t.mem[ctl] = TQ_CCCB_SIZE - need;
        assert_eq!(submit_chain(&mut t.k, &t.r, &mut t.tq, &bodies, 160, 12, 1, &mut fence), 0);
        assert_eq!((fence, t.tq.wo), (12, 0));
        // a chain that would cross the end is padded, and the padding counts
        t.tq.wo = TQ_CCCB_SIZE - 64;
        t.mem[ctl] = need; // free: from the write offset round to `need`, less one
        assert_eq!(submit_chain(&mut t.k, &t.r, &mut t.tq, &bodies, 160, 12, 1, &mut fence), -errno::EBUSY);
        t.mem[ctl] = need + 16;
        assert_eq!(submit_chain(&mut t.k, &t.r, &mut t.tq, &bodies, 160, 12, 1, &mut fence), 0);
        assert_eq!(cmd(&t, TQ_CCCB_SIZE - 64).0, CCB_CMD_TYPE_PADDING);
        assert_eq!(cmd(&t, 0).0, CCB_CMD_TYPE_FENCE);
        assert_eq!(t.tq.wo, need);
    }

    /// A mapping made since the last render kick (the blocks the bodies
    /// point at, a new texture) is invalidated before the chain's KICK, as
    /// before a render kick; without the acknowledgement nothing is queued
    /// and the next kick asks again.
    #[cfg(feature = "pvr-tq-mipmap")]
    #[test]
    fn a_chain_after_a_new_mapping_invalidates_the_mmu_caches_first() {
        let mut t = chain_rig();
        let mut fence = 0;
        t.k.mmu_dirty = 1;
        t.sim.ack_mmu.set(false);
        assert_eq!(submit_chain(&mut t.k, &t.r, &mut t.tq, &words(4), 16, 1, 1, &mut fence), -errno::ETIMEDOUT);
        assert_eq!((t.k.mmu_dirty, t.tq.seq, t.tq.wo, t.kccb_wo()), (1, 0, 0, 1));
        t.sim.ack_mmu.set(true);
        assert_eq!(submit_chain(&mut t.k, &t.r, &mut t.tq, &words(4), 16, 1, 1, &mut fence), 0);
        assert_eq!(t.k.mmu_dirty, 0);
        assert_eq!(t.kccb(1)[KCCB_CMD_TYPE / 4], KCCB_CMD_MMUCACHE);
        assert_eq!(t.kccb(1)[KCCB_MMUCACHE_SYNC / 4], t.fa(t.tq.mc_sync_off));
        assert_eq!(t.kccb(2)[KCCB_CMD_TYPE / 4], KCCB_CMD_KICK);
        assert_eq!(t.kccb_wo(), 3);
    }

    #[cfg(feature = "pvr-tq-mipmap")]
    #[test]
    fn a_chain_is_refused_unframed_too_long_or_without_a_live_context() {
        let mut t = rig();
        t.r.fufo_off = FUFO;
        let mut fence = 9;
        let b = words(13 * 4);
        assert_eq!(submit_chain(&mut t.k, &t.r, &mut t.tq, &b[..16], 16, 1, 1, &mut fence), -errno::EINVAL);
        assert_eq!(create(&mut t.k, &t.r, &mut t.tq, 0), 0);
        t.k.mmu_dirty = 0;
        assert_eq!(submit_chain(&mut t.k, &t.r, &mut t.tq, &[], 16, 0, 1, &mut fence), -errno::EINVAL);
        assert_eq!(submit_chain(&mut t.k, &t.r, &mut t.tq, &b, 16, 13, 1, &mut fence), -errno::EINVAL);
        assert_eq!(submit_chain(&mut t.k, &t.r, &mut t.tq, &b[..12], 6, 2, 1, &mut fence), -errno::EINVAL);
        assert_eq!(submit_chain(&mut t.k, &t.r, &mut t.tq, &b[..16], 16, 2, 1, &mut fence), -errno::EINVAL);
        t.r.inited = 0;
        assert_eq!(submit_chain(&mut t.k, &t.r, &mut t.tq, &b[..16], 16, 1, 1, &mut fence), -errno::EINVAL);
        t.r.inited = 1;
        t.k.stop_cause = 4;
        assert_eq!(submit_chain(&mut t.k, &t.r, &mut t.tq, &b[..16], 16, 1, 1, &mut fence), -errno::ESHUTDOWN);
        assert_eq!((fence, t.tq.seq, t.tq.wo, t.kccb_wo()), (9, 0, 0, 0));
    }

    #[cfg(feature = "pvr-tq-mipmap")]
    #[test]
    fn the_chain_entry_points_refuse_null_and_do_the_same_work() {
        let mut t = rig();
        t.r.fufo_off = FUFO;
        let (k, r, tq): (*mut YdPvrKm, *const YdPvrRender, *mut PvrDebugTq) = (&mut *t.k, &*t.r, &mut *t.tq);
        let bodies = words(8);
        let mut fence = 0u32;
        // SAFETY: the rig's objects, alive for the test; nulls are refused.
        unsafe {
            let null = core::ptr::null_mut();
            assert_eq!(yd_pvr_tq_create(null, r, tq), -errno::EINVAL);
            assert_eq!(yd_pvr_tq_create(k, core::ptr::null(), tq), -errno::EINVAL);
            assert_eq!(yd_pvr_tq_create(k, r, null.cast()), -errno::EINVAL);
            assert_eq!(yd_pvr_tq_create(k, r, tq), 0);
            (*k).mmu_dirty = 0;
            let b = bodies.as_ptr().cast();
            assert_eq!(yd_pvr_tq_submit_chain(null, r, tq, b, 16, 2, 3, &mut fence), -errno::EINVAL);
            assert_eq!(yd_pvr_tq_submit_chain(k, r, tq, core::ptr::null(), 16, 2, 3, &mut fence), -errno::EINVAL);
            assert_eq!(yd_pvr_tq_submit_chain(k, r, tq, b, 16, 2, 3, core::ptr::null_mut()), -errno::EINVAL);
            assert_eq!(yd_pvr_tq_submit_chain(k, r, tq, b, TQ_CMD_MAX_BYTES + 4, 1, 3, &mut fence), -errno::EINVAL);
            assert_eq!(yd_pvr_tq_submit_chain(k, r, tq, b, 16, TQ_CHAIN_MAX_JOBS + 1, 3, &mut fence), -errno::EINVAL);
            assert_eq!(yd_pvr_tq_submit_chain(k, r, tq, b, 16, 2, 3, &mut fence), 0);
            assert_eq!(fence, 2);
            assert_eq!(yd_pvr_tq_completed(k, tq), 0);
            assert_eq!(yd_pvr_tq_completed(core::ptr::null(), tq), 0);
            assert_eq!(yd_pvr_tq_wait(k, core::ptr::null(), 2, 0), -errno::EINVAL);
            assert_eq!(yd_pvr_tq_wait(k, tq, 2, 40), -errno::ETIMEDOUT);
        }
        t.sim.ufo.set(t.tq.ufo_off);
        t.sim.done_seq.set(2);
        // SAFETY: as above.
        unsafe {
            assert_eq!(yd_pvr_tq_wait(k, tq, 2, 40), 0);
            assert_eq!(yd_pvr_tq_completed(k, tq), 2);
        }
        assert_eq!(t.w(t.tq.cccb_off + 32 + CCB_CMD_HEADER_TYPE as u32), CCB_CMD_TYPE_TQ_3D);
    }

    #[cfg(feature = "test-knobs")]
    #[test]
    fn the_c_entry_points_refuse_null_and_do_the_same_work() {
        let mut t = rig();
        let (k, r, tq): (*mut YdPvrKm, *const YdPvrRender, *mut PvrDebugTq) = (&mut *t.k, &*t.r, &mut *t.tq);
        let body = words(4);
        let mut fence = 0u32;
        // SAFETY: the rig's objects, alive for the test; nulls are refused.
        unsafe {
            let null = core::ptr::null_mut();
            assert_eq!(pvr_debug_tq_create(null, r, tq, 0), -errno::EINVAL);
            assert_eq!(pvr_debug_tq_create(k, core::ptr::null(), tq, 0), -errno::EINVAL);
            assert_eq!(pvr_debug_tq_create(k, r, core::ptr::null_mut(), 0), -errno::EINVAL);
            assert_eq!(pvr_debug_tq_create(k, r, tq, 0), 0);
            assert_eq!(pvr_debug_tq_submit(k, tq, core::ptr::null(), 16, &mut fence), -errno::EINVAL);
            assert_eq!(pvr_debug_tq_submit(k, tq, body.as_ptr().cast(), 16, core::ptr::null_mut()), -errno::EINVAL);
            assert_eq!(
                pvr_debug_tq_submit(k, tq, body.as_ptr().cast(), TQ_CMD_MAX_BYTES + 4, &mut fence),
                -errno::EINVAL
            );
            assert_eq!(pvr_debug_tq_submit(k, tq, body.as_ptr().cast(), 16, &mut fence), 0);
            assert_eq!(fence, 1);
            assert_eq!(pvr_debug_tq_completed(k, tq), 0);
            assert_eq!(pvr_debug_tq_completed(core::ptr::null(), tq), 0);
            assert_eq!(pvr_debug_tq_wait(k, core::ptr::null(), 1, 0), -errno::EINVAL);
            assert_eq!(pvr_debug_tq_wait(k, tq, 1, 40), -errno::ETIMEDOUT);
            t.sim.rtn.set(KCCB_RTN_SLOT_CMD_EXECUTED);
            assert_eq!(pvr_debug_tq_destroy(null, tq), -errno::EINVAL);
            assert_eq!(pvr_debug_tq_destroy(k, tq), 0);
        }
        assert_eq!(t.bytes(t.tq.cccb_off + 16, 16), body);
    }
}
