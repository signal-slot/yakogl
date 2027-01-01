// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2023 Imagination Technologies Ltd.
// Derived from Mesa 26.2.1 src/imagination (MIT): the tiling constants of
// common/device_info/bxs-4-64.h, the macrotile arithmetic after
// pvr_arch_rt_mtile_info_init, the sample positions after
// pvr_rogue_get_cr_multisamplectl_val. The upstream part stays under its
// licence (LICENSES/MIT.txt); our code is Apache-2.0. See NOTICE.
//! The render service's firmware side: the render context, the per-size
//! render-target datasets (HWRT data), the client CCBs, the submit of one
//! geometry + fragment render, and the wait for its fence.
//!
//! The structures are the DDK's (`rgx_fwif_km.h`, `rgx_fwif_shared.h`:
//! `RGXFWIF_FWMEMCONTEXT`, `RGXFWIF_FWRENDERCONTEXT`, `RGXFWIF_CCCB_CTL`,
//! `RGXFWIF_HWRTDATA[_COMMON]`, `RGXFWIF_CCB_CMD_HEADER`, `RGXFWIF_UFO`, the
//! KCCB kick, MMU-cache and cleanup commands; offsets in [`super::fwif`],
//! pinned). The sequences follow the DDK's `rgxta3d.c` (render context,
//! HWRT data, the combined kick) and `rgxmem.c` (the pre-kick MMU cache
//! command). The client commands past `CMDTA3D_SHARED` (the dword indices of
//! the geometry and fragment commands below), their flags, the context IDs,
//! the deadline and `execute_count` are values from a DDK capture: the DDK's
//! user-mode client headers are not in the vendored kernel source and Mesa
//! 26.2.1 submits through drm/imagination, whose commands are the mainline
//! firmware's (docs/source-form.md group G).
//!
//! Before docs/source-form.md step 7 this was C in `driver/src/pvr_render.c`
//! (ours). What stays C there: the static PDS/USC areas (they call the
//! command-stream generators of group B), the parameter buffer and freelist
//! sizing, the render pool's API (its free lists are Rust: [`super::pool`]),
//! the run-time switches and the Zephyr-facing API. Same bytes,
//! cleans, barriers, register accesses and log lines as the C
//! (`tools/pvr/km`, scenario `render`).

use super::ccb::{
    full_list, fwccb_all_read, fwccb_service_with, kccb_doorbell, kccb_post, kccb_probe_slot, put32, KccbCmd,
};
use super::fwif::*;
use super::irq_wait;
use super::kick_times::{self, PostRing, YdPvrKickTimes};
use super::km::{km, YdPvrKm, FL_MAX};
use super::mem::{bo_alloc, bo_alloc_pm, heap_alloc, round_up, PvrGpuBo, L0_FLAGS_DATA};
use super::mmu;
use super::pr_diag;
use super::rgxlayer::read64;
use super::wait_knobs::WaitKnobs;
use crate::errno;
use crate::km_log;
use crate::mmio::Mmio;
use core::cell::Cell;
use core::ffi::{c_char, c_void, CStr};
use core::mem::{offset_of, size_of};
use core::sync::atomic::{AtomicBool, Ordering};

/// Client CCB ring size per data master (32 KiB; wrap mask = size - 1).
pub const CCCB_SIZE: u32 = 32 * 1024;
/// Firmware objects get their own 128-byte-aligned, 128-byte-padded block,
/// so no firmware cache line is shared between two objects (the DDK
/// allocates every such object as a separate PMR).
const FW_LINE: u32 = 128;
/// One geometry UFO word per in-flight kick, indexed by the kick sequence.
pub const GEOM_UFO_SLOTS: u32 = 16;
/// Where the UPDATE behind a 3D_PR writes, in the block of the fragment
/// fence word (`fufo_off`, 8 bytes): the word after it. Nothing tests or
/// reads this word ([`submit`] says why it must not be the timeline).
const FUFO_PR_DONE: u32 = 4;
/// Two PBE register words per colour attachment in this firmware's 3D
/// command, four dwords apart (measured on the board).
const PBE_STRIDE_DW: usize = 4;
/// How many colour attachments one render may write (`PVR_RENDER_MAX_RT`):
/// the kick carries a PBE pair for each ([`submit`] writes the first
/// `num_rt`).
pub const MAX_RT: usize = 4;
/// How many colour attachments the kick's PBE words and the end-of-tile
/// programs cover (`PVR_RENDER_EOT_MAX_RT`): as many as a render may write.
pub const EOT_MAX_RT: usize = 4;
/// The size of the partial render's render-target-array accounting
/// (`sRTACtl.ui32MaxRTs`, the dwords of its two arrays). It was
/// `PVR_RENDER_MAX_RT` while that was three, and stays three now that a
/// render may write four colour attachments: RGXFWIF_RTA_CTL counts the
/// render targets of a render-target ARRAY (rgx_fwif_shared.h:1218-1229,
/// layers), not colour attachments, so the HWRT data keeps its bytes.
pub const RTA_MAX_RTS: usize = 3;
/// Render-target tiling constants for this core (Mesa bxs-4-64.h): 16x16
/// tiles, simple internal parameter format v2, 4x4 macrotiles.
const TILE_SIZE: u32 = 16;
const NUM_MACROTILES: u32 = 16;
const MACROTILES_XY: u32 = 4;
/// One region header per 2x2 tile group (SIPF v2).
const RGN_HEADER_BYTES: u32 = 6;
const TAIL_POINTER_SZ: u32 = 8;
/// The VHeap table's VA slot (value from DDK capture).
const VHEAP_BYTES: u32 = 0x2000;
const MLIST_BYTES: u32 = 0x1000;
/// Render-target datasets, each kept for one target size ([`hwrt_get`]).
pub const HWRT_SETS: usize = 32;
/// The most datasets one target size takes: as many renders of one size as
/// can be in flight at once. The GL back end records at most its frame sets
/// ahead of the GPU (src/pvr/backend.rs `PVR_BACKEND_FRAME_SETS`, 4), so a
/// size with four members never waits for one of its own renders before the
/// back end's frame-set reuse would wait anyway. With two (the pair this
/// replaced) a run of kicks of one size -- the levels of a mipmap chain
/// (`mip_chain_gpu`: glmark2 terrain asks for four chains of 8 and 9 levels
/// a frame) -- waited at every kick from the third for the one two before
/// it, a wait that ends on a whole millisecond without `pvr-fine-wait`
/// (#42).
pub const HWRT_MEMBERS: usize = 4;
/// The FW trace tail a failed frame dumps (a serial console cannot take more).
const TRACE_DUMP_DWORDS: u32 = 240;
/// RGXFWIF_CMDTA flags (value from DDK capture).
const GEOM_FLAGS_FIRSTKICK: u32 = 0x1;
const GEOM_FLAGS_LASTKICK: u32 = 0x2;
/// RGXFWIF_FWCOMMONCONTEXT.ui32MaxDeadlineMS: the DDK server's workload
/// deadline (value from DDK capture).
const FW_MAX_DEADLINE_MS: u32 = 40000;
/// Each command occupies a whole number of 16-byte units (the stricter of
/// the mainline header's "must be aligned to 16 bytes" and the DDK's 8).
const CCB_CMD_ALIGN: u32 = 16;

pub(super) fn geom_ufo_slot(seq: u32) -> u32 {
    seq & (GEOM_UFO_SLOTS - 1)
}

// A kick's fence is its sequence number, 32 bits wide because the firmware's
// fence words are. The counter wraps, so two fences are ordered by distance
// ([`mc_advanced`], [`in_flight`]; the rule of src/core/kick_order.rs, which
// this crate cannot depend on), and 0, "no kick" everywhere, is no kick's.
// src/osal/fence32.h is the same rule in C.

/// The fence of the kick after `last` (0: before the first). Never 0.
pub(super) fn next_seq(last: u32) -> u32 {
    last.wrapping_add(1).max(1)
}

/// How many kicks after `a` kick `b` is, `a` not being after `b`.
fn kicks_since(a: u32, b: u32) -> u32 {
    b.wrapping_sub(a) - u32::from(b < a) // 0, which the wrap left out
}

/// Is `seq` one of the kicks after `done`, the last completed, up to
/// `last`, the last submitted? Right for a fence of any age, which a
/// distance to `done` alone is not past 2^31 kicks.
fn in_flight(seq: u32, done: u32, last: u32) -> bool {
    seq != 0 && last.wrapping_sub(seq) < last.wrapping_sub(done)
}

// ---- the shared structs ---------------------------------------------------------

/// `struct pvr_render_kick` (driver/src/pvr_render.h).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct PvrRenderKick {
    pub width: u32,
    pub height: u32,
    pub samples: u32,
    /// The GL context that submitted the kick (0: none named), recorded with
    /// the post time for the HWPerf drain ([`super::kick_times::PostRing`]).
    /// The firmware never sees it.
    pub ctx: u32,
    pub geom: PvrRenderGeomRegs,
    pub frag: PvrRenderFragRegs,
    /// The partial-render block (zero: no partial-render state, [`submit`]).
    pub frag_pr: PvrRenderFragPr,
    /// The transfer queue's fence this kick's FRAGMENT commands wait for on
    /// the GPU (0: none): the number of the last blit of the newest mipmap
    /// chain queued before the kick ([`super::transfer::submit_chain`]'s
    /// `fence_out`). Read with the feature `pvr-tq-fence` only ([`submit`],
    /// "the chain's fence"); without it the back end leaves it 0.
    pub tq_after: u32,
    /// Not 0: the kick's GEOMETRY waits for `tq_after` too (a vertex shader
    /// of the kick samples a chain still on the transfer queue).
    pub tq_geom: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct PvrRenderGeomRegs {
    pub vdm_ctrl_stream_base: u64,
    pub ppp_ctrl: u32,
    pub te_psg: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct PvrRenderFragRegs {
    pub usc_pixel_output_ctrl: u32,
    pub usc_clear_register: [u32; 4],
    pub isp_bgobjdepth: u32,
    pub isp_bgobjvals: u32,
    pub isp_aa: u32,
    pub isp_ctl: u32,
    pub event_pixel_pds_info: u32,
    pub event_pixel_pds_data: u32,
    pub pbe_word: [[u64; 2]; EOT_MAX_RT],
    pub num_rt: u32,
    pub pds_bgnd: [u64; 3],
    pub isp_scissor_base: u64,
    pub isp_dbias_base: u64,
    pub isp_zlsctl: u64,
    pub isp_zload_store_base: u64,
    pub isp_stencil_load_store_base: u64,
    pub cmd_flags: u32,
    /// Not a fragment register: the newest earlier kick whose fragment
    /// phase must have completed before this kick's GEOMETRY starts (0:
    /// none), because a vertex shader of this kick samples what that kick
    /// writes ([`submit`], "the geometry's fence"). It fills what was
    /// padding before `isp_oclqry_base`: no offset moved.
    pub geom_after: u32,
    /// CR_ISP_OCLQRY_BASE: the visibility-test counters (RGXFWIF_CMD3D
    /// dwords 22-23), 0 when no object of the render tests.
    pub isp_oclqry_base: u64,
}

/// `struct pvr_render_frag_pr`: what the 3D_PR (the firmware's partial-render
/// fragment command) differs in from the 3D command (docs/notes/pvr-render-pool.md
/// "Design: the firmware's partial render", part 2). All zero: no
/// partial-render state. With the knob [`submit`] then queues no 3D_PR for a
/// kick that stores colour, and a byte copy of the 3D command for one that
/// stores none. Not all zero, with the knob: the 3D_PR takes its PBE
/// register words (the whole array) and its EOT PDS data (dword 15) from
/// here, its ISP_ZLSCTL (dwords 24-25) from `isp_zlsctl` when that is not
/// zero, and both commands carry `FRAG_FLAGS_SPMSCRATCHBUFFER`.
/// `spm_scratch_*` and `eot_pds_data_bytes` are the backend's bookkeeping
/// (no command word); `pds_pr_bgnd` goes where `cfg.pr_bgnd_placement` says
/// ([`pr_bgnd_dw`]).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct PvrRenderFragPr {
    /// The SPM colour scratch: device address (0: none) and bytes.
    pub spm_scratch_gpu: u64,
    pub spm_scratch_bytes: u32,
    /// Padding, zero.
    pub reserved: u32,
    /// PBE REG_WORD0/1 per slot of the PR command (the whole array).
    pub pbe_word: [[u64; 2]; EOT_MAX_RT],
    /// The PR EOT program's PDS DATA segment: heap offset and bytes.
    pub eot_pds_data: u32,
    pub eot_pds_data_bytes: u32,
    /// CR_PDS_PR_BGRND0/1/3: the PR background-object PDS. Written where
    /// `cfg.pr_bgnd_placement` says ([`pr_bgnd_dw`]: into which command and
    /// where); at [`PR_BGND_PLACEMENT_NONE`], nowhere.
    pub pds_pr_bgnd: [u64; 3],
    /// The 3D_PR's CR_ISP_ZLSCTL: the frame's with the depth/stencil stores
    /// on (src/pvr/pr_zs.rs, docs/notes/pvr-pr-zs.md). 0: the 3D's word.
    pub isp_zlsctl: u64,
}

impl PvrRenderFragPr {
    /// No partial-render state: every field (the padding too) is zero.
    fn is_zero(&self) -> bool {
        self.spm_scratch_gpu == 0
            && self.spm_scratch_bytes == 0
            && self.reserved == 0
            && self.pbe_word.iter().flatten().all(|&w| w == 0)
            && self.eot_pds_data == 0
            && self.eot_pds_data_bytes == 0
            && self.pds_pr_bgnd.iter().all(|&w| w == 0)
            && self.isp_zlsctl == 0
    }
}

/// RGXFWIF_CMD3D flag "partial render must write to scratch buffer": Mesa's
/// srvkm ROGUE_FWIF_RENDERFLAGS_SPMSCRATCHBUFFER (fw-api/pvr_rogue_fwif.h:
/// 74-75; Linux ROGUE_FRAG_FLAGS_SCRATCHBUFFER, bit 19), which "also forces
/// the full screen copy expected to be present on the last render after all
/// partial renders have completed" (pvr_drm.h:1129-1132). Set on both the 3D
/// and the 3D_PR of a kick whose `frag_pr` is filled (docs/notes/
/// pvr-render-pool.md, "The PR frame side" (3): inferred, Mesa sets it for a
/// barrier store). RGXFWIF_CMD3D is the DDK's user-mode structure, not in
/// the vendored headers, so driver/tools/offsetof cannot pin it (as
/// src/pvr/backend.rs's FRAG_FLAGS_GETVISRESULTS of the same flag set).
const FRAG_FLAGS_SPMSCRATCHBUFFER: u32 = 0x0008_0000;

/// `cfg.pr_bgnd_placement` (`CONFIG_YAKOGL_DRV_GPU_PVR_PR_BGND_PLACEMENT`)
/// 0: neither command carries `frag_pr.pds_pr_bgnd`, every word is what it
/// was before the option existed. Measured wrong with gl_test case 217.
pub const PR_BGND_PLACEMENT_NONE: u32 = 0;
/// Placement A (1): `pds_pr_bgnd` at dwords 64..=69 of both commands, just
/// before `pds_bgnd` (70..=75): eight PBE slots of PBE_STRIDE_DW (30..=61),
/// the 64-bit tpu_border_colour_table (62-63), then the PR words. Measured:
/// not read as a background program ([`pr_bgnd_dw`]).
pub const PR_BGND_PLACEMENT_A: u32 = 1;
/// Placement B (2): `pds_pr_bgnd` at dwords 62..=67 of both commands, right
/// after eight PBE slots, the border table after them. Measured: not read as
/// a background program ([`pr_bgnd_dw`]).
pub const PR_BGND_PLACEMENT_B: u32 = 2;
/// Placement C (3), a diagnostic that must never become a default: the final
/// 3D runs the scratch load (`pds_pr_bgnd`) in its own background slot,
/// dwords 70..=75, instead of the clear; the 3D_PR keeps the clear there,
/// because the first partial render starts from the clear. The 3D of a kick
/// that had no partial render then loads whatever the scratch held before.
pub const PR_BGND_PLACEMENT_C: u32 = 3;
/// Placement D (4): the two triples swapped in both commands, `pds_bgnd` at
/// dwords 64..=69 and `pds_pr_bgnd` at 70..=75: the order of Mesa's stream
/// description (csbgen/rogue/kmd_stream.xml, CMD_FRAG: pds_bgnd, then
/// pds_pr_bgnd). Kconfig's default under the partial-render knob: gl_test
/// case 217 gave the right picture
/// (tools/cts/log/2026-12-30-am62p-gltest-08ae0984-pr-217/). An ordinary
/// frame (no partial render) at D is right too: gl_test case 268, every pixel
/// equal, also after case 217 had filled the same scratch; measured at one
/// size, RGBA8, one sample, with depth
/// (tools/cts/log/2026-12-30-am62p-gltest-7b443bde-pr-final217/).
pub const PR_BGND_PLACEMENT_D: u32 = 4;

/// The background slot of the 3D command: `pds_bgnd`'s first dword without a
/// probe, the one slot known to be run as the background program.
const BGND_DW: usize = 70;

/// Where one fragment command carries its two background-object triples
/// (three words, lo/hi pairs, six dwords each): the first dword, or `None`
/// when the command does not carry it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BgndDw {
    /// `frag.pds_bgnd`: the clear.
    pub clear: Option<usize>,
    /// `frag_pr.pds_pr_bgnd`: the load of the SPM scratch.
    pub load: Option<usize>,
}

/// The background triples of the 3D and of the 3D_PR at one placement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrBgndDw {
    pub d3: BgndDw,
    pub d3_pr: BgndDw,
}

/// Where the two commands of a kick with a filled `frag_pr` carry their
/// background triples at placement `p`: the one description of every
/// placement. [`PR_BGND_PLACEMENT_NONE`]'s, the words without the option,
/// are also those of any value Kconfig's range refuses.
///
/// The firmware reads these words from RGXFWIF_CMD3D's register block, a DDK
/// user-mode struct (rgx_fwif_client.h) that the vendored headers name only
/// in rgx_fwif_alignchecks.h (sizeof and the offset of s3DRegs), so
/// driver/tools/offsetof pins no placement. A and B were measured on the
/// AM62P (gl_test case 217, 2026-12-29, pull request #35104): the same wrong
/// picture as at none, so the firmware does not read either as a background
/// program. C and D gave the right picture there (2026-12-30,
/// tools/cts/log/2026-12-30-am62p-gltest-08ae0984-pr-217/); D is the default,
/// C a diagnostic. An ordinary frame at D is right too (case 268; one size,
/// RGBA8, one sample, with depth:
/// tools/cts/log/2026-12-30-am62p-gltest-7b443bde-pr-final217/). Dwords
/// 62..=69 are zero at [`PR_BGND_PLACEMENT_NONE`] (past the four PBE slots,
/// 30..=45, and before 70).
pub const fn pr_bgnd_dw(p: u32) -> PrBgndDw {
    const fn at(clear: Option<usize>, load: Option<usize>) -> BgndDw {
        BgndDw { clear, load }
    }
    const fn both(c: BgndDw) -> PrBgndDw {
        PrBgndDw { d3: c, d3_pr: c }
    }
    match p {
        PR_BGND_PLACEMENT_A => both(at(Some(BGND_DW), Some(64))),
        PR_BGND_PLACEMENT_B => both(at(Some(BGND_DW), Some(62))),
        PR_BGND_PLACEMENT_C => PrBgndDw { d3: at(None, Some(BGND_DW)), d3_pr: at(Some(BGND_DW), None) },
        PR_BGND_PLACEMENT_D => both(at(Some(64), Some(BGND_DW))),
        _ => both(at(Some(BGND_DW), None)),
    }
}

/// Set by the first kick with the knob on whose `frag_pr` is filled: its
/// "render: frag_pr filled (placement N)" line is said once per boot, so a
/// board log shows that the back end's fill reached the driver.
static FRAG_PR_FILLED_LOGGED: AtomicBool = AtomicBool::new(false);

/// Set by the first kick with the knob on that queued no 3D_PR
/// ([`stores_colour`] with a zero `frag_pr`): [`submit`]'s "no 3D_PR queued"
/// line is said once per boot. The stop line that names such a kick
/// ([`say_stopped_without_3d_pr`]) does not look at this flag: with the knob
/// on it is said at the 10 s stop of a wait, and at the early stop at a
/// list's maximum ([`stuck_without_3d_pr`]), each time only if the oldest
/// kick that did not complete queued no 3D_PR ([`kick_without_3d_pr`]).
static NO_3D_PR_LOGGED: AtomicBool = AtomicBool::new(false);

/// True the first time it is called on `flag`, false after (the submit path
/// is serialised; a load and a store, no read-modify-write).
fn first_time(flag: &AtomicBool) -> bool {
    if flag.load(Ordering::Relaxed) {
        return false;
    }
    flag.store(true, Ordering::Relaxed);
    true
}

const _: () = {
    // At every placement each command has exactly one triple in the
    // background slot (so its six dwords are always written), and the other,
    // if carried, between the PBE slots and that slot.
    const fn check(c: BgndDw) {
        let other = match (c.clear, c.load) {
            (Some(BGND_DW), o) | (o, Some(BGND_DW)) => o,
            _ => panic!("no triple in the background slot"),
        };
        if let Some(o) = other {
            assert!(o >= 30 + EOT_MAX_RT * PBE_STRIDE_DW && o + 6 <= BGND_DW);
        }
    }
    let mut p = PR_BGND_PLACEMENT_NONE;
    while p <= PR_BGND_PLACEMENT_D {
        check(pr_bgnd_dw(p).d3);
        check(pr_bgnd_dw(p).d3_pr);
        p += 1;
    }
};

const _: () = {
    assert!(size_of::<PvrRenderKick>() == 360);
    assert!(offset_of!(PvrRenderKick, tq_after) == 352);
    assert!(offset_of!(PvrRenderKick, tq_geom) == 356);
    assert!(offset_of!(PvrRenderKick, ctx) == 12);
    assert!(offset_of!(PvrRenderKick, geom) == 16);
    assert!(offset_of!(PvrRenderKick, frag) == 32);
    assert!(offset_of!(PvrRenderKick, frag) + offset_of!(PvrRenderFragRegs, pbe_word) == 80);
    assert!(offset_of!(PvrRenderKick, frag) + offset_of!(PvrRenderFragRegs, num_rt) == 144);
    assert!(offset_of!(PvrRenderKick, frag) + offset_of!(PvrRenderFragRegs, pds_bgnd) == 152);
    assert!(offset_of!(PvrRenderKick, frag) + offset_of!(PvrRenderFragRegs, isp_scissor_base) == 176);
    assert!(offset_of!(PvrRenderKick, frag) + offset_of!(PvrRenderFragRegs, cmd_flags) == 216);
    assert!(offset_of!(PvrRenderKick, frag) + offset_of!(PvrRenderFragRegs, geom_after) == 220);
    assert!(offset_of!(PvrRenderKick, frag) + offset_of!(PvrRenderFragRegs, isp_oclqry_base) == 224);
    assert!(offset_of!(PvrRenderKick, frag_pr) == 232);
    assert!(size_of::<PvrRenderFragPr>() == 120);
    assert!(offset_of!(PvrRenderFragPr, spm_scratch_gpu) == 0);
    assert!(offset_of!(PvrRenderFragPr, spm_scratch_bytes) == 8);
    assert!(offset_of!(PvrRenderFragPr, reserved) == 12);
    assert!(offset_of!(PvrRenderFragPr, pbe_word) == 16);
    assert!(offset_of!(PvrRenderFragPr, eot_pds_data) == 80);
    assert!(offset_of!(PvrRenderFragPr, eot_pds_data_bytes) == 84);
    assert!(offset_of!(PvrRenderFragPr, pds_pr_bgnd) == 88);
    assert!(offset_of!(PvrRenderFragPr, isp_zlsctl) == 112);
};

/// `struct yd_pvr_hwrt`: one render-target dataset (an HWRT data and its
/// buffers).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct YdPvrHwrt {
    pub used: u32,
    pub w: u32,
    pub h: u32,
    pub samples: u32,
    pub hcmn_off: u32,
    pub hrt_off: u32,
    pub hrt_fwaddr: u32,
    /// The partial render's render-target arrays, firmware-heap offsets
    /// (`partial_render`; the HWRT data's sRTACtl points at them,
    /// `hwrt_get`). 0 when the knob never built them.
    pub rta_valid_off: u32,
    pub tpc: PvrGpuBo,
    pub vheap: PvrGpuBo,
    pub rgnhdr: PvrGpuBo,
    pub macrotile: PvrGpuBo,
    /// The PM's memory list of this RT data: one per RT data (Mesa
    /// pvr_rt_mlist_data_init allocates mlist_size * num_rt_datas): kick
    /// N+1's geometry appends to its list while kick N's fragment phase still
    /// releases through the other.
    pub mlist: PvrGpuBo,
    /// Bytes behind tpc / rgnhdr (reused on a recycle).
    pub tpc_alloc: u32,
    pub rgn_alloc: u32,
    /// The HWRT data structures are allocated.
    pub fw_built: u32,
    /// The last kick that used this RT data.
    pub last_seq: u32,
    /// Which member of the pair the next render of this size takes (kept on
    /// the even slot).
    pub next: u32,
    /// The partial render's per-render-target partial-render counts array
    /// (`rta_valid_off`'s partner).
    pub rta_partial_off: u32,
}

/// `struct yd_pvr_render_cfg`: the render service's run-time switches
/// (driver/src/pvr_render.c has what each one is for), 0 or 1 but
/// `mmu_ack_reping` (ms).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct YdPvrRenderCfg {
    pub combined_kick: u32,
    pub wait_rering: u32,
    pub wait_repost: u32,
    pub mmu_ack: u32,
    pub mmu_gate: u32,
    pub mmu_ack_probe: u32,
    pub mmu_ack_reping: u32,
    pub hwrt_refuse: u32,
    pub hwrt_cleanup: u32,
    pub hwrt_reinit: u32,
    /// PVR_RENDER_VERBOSE: dumps after every frame and while a kick runs.
    pub verbose: u32,
    /// Serve a freelist grow the reserve and the shared grow pool cannot
    /// serve with pages from the render pool, when the firmware asks
    /// (`CONFIG_YAKOGL_DRV_GPU_PVR_FL_GROW_ON_DEMAND`; the C then builds the
    /// lists with no reserve).
    pub fl_grow_on_demand: u32,
    /// Hand the firmware its partial render: the geometry command's PR fence
    /// words and, per kick, a FENCE_PR, a 3D_PR (built from the kick's
    /// `frag_pr` when that is filled, a copy of the 3D command when the kick
    /// stores no colour) and an UPDATE; a kick that stores colour with a
    /// zero `frag_pr` gets none of these, only the timeline's UPDATE
    /// ([`submit`]). The PR fences test a timeline word only the geometry writes
    /// (`CONFIG_YAKOGL_DRV_GPU_PVR_PARTIAL_RENDER`; docs/notes/pvr-render-pool.md,
    /// "Design: the firmware's partial render"). Without it every command
    /// and word is what it was without the knob.
    pub partial_render: u32,
    /// Under `partial_render`: where a filled `frag_pr`'s
    /// `pds_pr_bgnd` goes in the 3D command and the 3D_PR
    /// ([`PR_BGND_PLACEMENT_NONE`] 0: not at all, [`PR_BGND_PLACEMENT_A`] 1,
    /// [`PR_BGND_PLACEMENT_B`] 2, [`PR_BGND_PLACEMENT_C`] 3,
    /// [`PR_BGND_PLACEMENT_D`] 4; [`pr_bgnd_dw`])
    /// (`CONFIG_YAKOGL_DRV_GPU_PVR_PR_BGND_PLACEMENT`, default D).
    pub pr_bgnd_placement: u32,
}

/// `struct yd_pvr_render_ops`: what the render side borrows from the C.
#[repr(C)]
pub struct YdPvrRenderOps {
    pub ctx: *mut c_void,
    /// Give a render-pool block back (the pool's free lists, C).
    pub free_bo: unsafe extern "C" fn(ctx: *mut c_void, bo: *const PvrGpuBo, size: u32),
}

/// `struct yd_pvr_render`: the render service's firmware-side state, owned
/// by driver/src/pvr_render.c.
#[repr(C)]
pub struct YdPvrRender {
    pub cfg: YdPvrRenderCfg,
    pub ops: *const YdPvrRenderOps,
    pub inited: u32,
    /// The general heap's device-VA cursor (shared with the C allocations).
    pub gen_b: u32,
    /// The freelists (FW heap offsets of their RGXFWIF_FREELIST), set by the C.
    pub gfl_off: u32,
    pub gfl2_off: u32,
    pub fl_off: u32,
    /// The render context and its client CCBs (FW heap offsets).
    pub fmc_off: u32,
    pub rc_off: u32,
    pub gcccb_off: u32,
    pub gcccbctl_off: u32,
    pub gstate_off: u32,
    pub gufo_off: u32,
    pub fcccb_off: u32,
    pub fcccbctl_off: u32,
    pub fstate_off: u32,
    pub fufo_off: u32,
    /// The client CCB write offsets (bytes, < CCCB_SIZE).
    pub gwo: u32,
    pub fwo: u32,
    pub mc_sync_off: u32,
    pub mc_seq: u32,
    /// The completion fence sequence.
    pub seq: u32,
    /// The firmware's HWR counter at the last successful wait.
    pub hwr_seen: u32,
    /// The dataset the last kick used (-1: none).
    pub last_hs: i32,
    /// The last kick's VDM stream base (diagnostics).
    pub dbg_vdm: u64,
    pub vdm_cs: PvrGpuBo,
    /// Kicks re-posted by the wait (the mitigation, see `wait_for`).
    pub reposts: u32,
    /// How often the reuse wait found the pair member still in flight.
    pub hwrt_busy_reuse: u32,
    pub stall_dumped: u32,
    pub stall_dumped_after_refusal: u32,
    /// The MMUCACHE probes' state.
    pub mc_unseen: u32,
    pub mc_io_armed: u32,
    pub mc_io_want: u32,
    pub mc_io_slot: u32,
    /// The last kick(s) posted, for the re-post.
    pub last_kick_n: u32,
    pub last_frag_seq: u32,
    /// The last fragment command (dumped on a timeout or a HWR).
    pub last_frag_cmd: [u32; 80],
    pub last_kick: [KccbCmd; 2],
    pub hwrt: [YdPvrHwrt; HWRT_SETS],
    /// Per-kick timestamps (feature `pvr-kick-times`; zero without it).
    pub kick_times: YdPvrKickTimes,
    /// The application's scene mark (feature `pvr-grow-scene`; zero
    /// without it).
    pub grow_scene: YdPvrGrowScene,
    /// Each kick's post time by `seq` (feature `pvr-hwperf`; zero without
    /// it), for the HWPerf drain's kick-to-start join.
    pub post_ring: PostRing,
    /// The dump of the first kick that had a partial render
    /// ([`pr_dump_poll`]; zero without `cfg.partial_render`).
    pub pr_dump: YdPvrPrDump,
}

/// `struct yd_pvr_pr_dump`: the state of [`pr_dump_poll`].
#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct YdPvrPrDump {
    /// 1 once the dump is printed: it is printed once per boot.
    pub said: u32,
    /// The kick the firmware's partial-render notice belongs to (0: no
    /// notice yet).
    pub kick: u32,
    /// Each kick's `frag_pr.spm_scratch_gpu`, by [`geom_ufo_slot`].
    pub scratch: [u64; GEOM_UFO_SLOTS as usize],
    /// The last kick an out-of-memory notice would leave without a way on
    /// ([`no_way_on_at_maximum`]; 0: none yet).
    pub no_way_on: u32,
    pub pad: u32,
}

/// `struct yd_pvr_grow_scene`: where the application's current scene began
/// ([`yd_pvr_render_scene_begin`], feature `pvr-grow-scene`), for the grow
/// line's scene context.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct YdPvrGrowScene {
    /// Scenes marked so far (0: none, and the grow line says nothing more).
    pub n: u32,
    /// The last kick submitted when the scene was marked.
    pub seq0: u32,
    /// The clock at the mark (`kick_times::clock` ticks).
    pub t0: u64,
}

const _: () = {
    assert!(size_of::<YdPvrHwrt>() == 176);
    assert!(offset_of!(YdPvrHwrt, tpc) == 32);
    assert!(offset_of!(YdPvrHwrt, mlist) == 128);
    assert!(offset_of!(YdPvrHwrt, tpc_alloc) == 152);
    assert!(offset_of!(YdPvrHwrt, next) == 168);
    // cfg is 56 bytes, so `ops` (a pointer) starts at 56 on any target this
    // crate is built for (lp64).
    assert!(size_of::<YdPvrRenderCfg>() == 56);
    assert!(size_of::<YdPvrRenderOps>() == 16);
    assert!(offset_of!(YdPvrRender, ops) == 56);
    assert!(offset_of!(YdPvrRender, inited) == 64);
    assert!(offset_of!(YdPvrRender, gen_b) == 68);
    assert!(offset_of!(YdPvrRender, gfl_off) == 72);
    assert!(offset_of!(YdPvrRender, last_hs) == 148);
    assert!(offset_of!(YdPvrRender, dbg_vdm) == 152);
    assert!(offset_of!(YdPvrRender, vdm_cs) == 160);
    assert!(offset_of!(YdPvrRender, reposts) == 184);
    assert!(offset_of!(YdPvrRender, last_kick_n) == 216);
    assert!(offset_of!(YdPvrRender, last_frag_cmd) == 224);
    assert!(offset_of!(YdPvrRender, last_kick) == 544);
    assert!(offset_of!(YdPvrRender, hwrt) == 864);
    assert!(offset_of!(YdPvrRender, kick_times) == 864 + 176 * HWRT_SETS);
    assert!(offset_of!(YdPvrRender, grow_scene) == 864 + 176 * HWRT_SETS + size_of::<YdPvrKickTimes>());
    assert!(offset_of!(YdPvrRender, post_ring) == 864 + 176 * HWRT_SETS + size_of::<YdPvrKickTimes>() + 16);
    assert!(size_of::<YdPvrGrowScene>() == 16);
    assert!(size_of::<YdPvrPrDump>() == 16 + 8 * GEOM_UFO_SLOTS as usize);
    assert!(
        offset_of!(YdPvrRender, pr_dump)
            == 864 + 176 * HWRT_SETS + size_of::<YdPvrKickTimes>() + 16 + size_of::<PostRing>()
    );
    assert!(size_of::<YdPvrRender>() == offset_of!(YdPvrRender, pr_dump) + size_of::<YdPvrPrDump>());
};

// ---- helpers ----------------------------------------------------------------------

fn fw_alloc(k: &mut YdPvrKm, size: u32) -> u32 {
    heap_alloc(k, round_up(u64::from(size), u64::from(FW_LINE)) as u32, FW_LINE)
}

/// A volatile word of shared memory at heap offset `off` (+ `at` bytes).
fn hrd(k: &YdPvrKm, off: u32, at: usize) -> u32 {
    // SAFETY: firmware-heap objects of this context.
    unsafe { rd32(k.heap_cpu(off), at) }
}
/// [`hrd`] for [`super::kick_times`].
#[cfg(feature = "pvr-kick-times")]
pub(super) fn read_heap32(k: &YdPvrKm, off: u32, at: usize) -> u32 {
    hrd(k, off, at)
}
fn hwr(k: &YdPvrKm, off: u32, at: usize, v: u32) {
    // SAFETY: as above.
    unsafe { wr32(k.heap_cpu(off), at, v) }
}

impl YdPvrKm {
    fn reg32(&self, off: u32) -> u32 {
        self.bus().read32(self.regs + off as usize)
    }
    fn reg64(&self, off: u32) -> u64 {
        read64(&self.bus(), self.regs + off as usize)
    }
}

/// The unit a BIF fault came from (rgxmhdefs_km.h MH tag encodings, the XE
/// numbering this core uses): [`MH_TAGS`] is indexed by the encoding.
pub const MH_TAGS: [(&str, &str); 56] = [
    ("MMU", "MMU"),
    ("CPU_MMU", "CPU MMU"),
    ("CPU_IFU", "CPU IFU"),
    ("CPU_LSU", "CPU LSU"),
    ("MIPS", "MIPS"),
    ("CDM_STG0", "CDM stage 0"),
    ("CDM_STG1", "CDM stage 1"),
    ("CDM_STG2", "CDM stage 2"),
    ("CDM_STG3", "CDM stage 3"),
    ("VDM_STG0", "VDM stage 0"),
    ("VDM_STG1", "VDM stage 1"),
    ("VDM_STG2", "VDM stage 2"),
    ("VDM_STG3", "VDM stage 3"),
    ("VDM_STG4", "VDM stage 4"),
    ("PDS_0", "PDS req 0"),
    ("PDS_1", "PDS req 1"),
    ("MCU_USCA", "MCU USCA"),
    ("MCU_USCB", "MCU USCB"),
    ("MCU_USCC", "MCU USCC"),
    ("MCU_USCD", "MCU USCD"),
    ("MCU_PDS_USCA", "MCU PDS USCA"),
    ("MCU_PDS_USCB", "MCU PDS USCB"),
    ("MCU_PDS_USCC", "MCU PDS USCC"),
    ("MCU_PDS_USCD", "MCU PDS USCD"),
    ("MCU_PDSRW", "MCU PDSRW"),
    ("TCU_0", "TCU 0"),
    ("TCU_1", "TCU 1"),
    ("FBCDC_0", "FBCDC 0"),
    ("FBCDC_1", "FBCDC 1"),
    ("FBCDC_2", "FBCDC 2"),
    ("FBCDC_3", "FBCDC 3"),
    ("USC", "USC"),
    ("ISP_ZLS", "ISP ZLS"),
    ("ISP_DS", "ISP DS"),
    ("TPF", "TPF"),
    ("TPF_PBCDBIAS", "TPF PBCDBIAS"),
    ("TPF_SPF", "TPF SPF"),
    ("IPF_CREQ", "IPF CREQ"),
    ("IPF_OTHERS", "IPF others"),
    ("VDM_STG5", "VDM stage 5"),
    ("TA_PPP", "TA PPP"),
    ("TA_TPWRTC", "TA TPWRTC"),
    ("TA_TEACRTC", "TA TEACRTC"),
    ("TA_PSGRTC", "TA PSGRTC"),
    ("TA_PSGREGION", "TA PSGREGION"),
    ("TA_PSGSTREAM", "TA PSGSTREAM"),
    ("TA_TPW", "TA TPW"),
    ("TA_TPC", "TA TPC"),
    ("PM_ALLOC", "PM alloc"),
    ("PM_DEALLOC", "PM dealloc"),
    ("TDM_DMA", "TDM DMA"),
    ("TDM_CTL", "TDM ctl"),
    ("PBE0", "PBE0"),
    ("PBE1", "PBE1"),
    ("PBE2", "PBE2"),
    ("PBE3", "PBE3"),
];

fn mh_tag_name(tag: u32) -> &'static str {
    MH_TAGS.get(tag as usize).map_or("?", |t| t.1)
}

/// The MH tag table for the host check: entry `i`'s encoding name suffix.
///
/// # Safety
/// `name`, `len` valid for writing.
#[no_mangle]
pub unsafe extern "C" fn yd_pvr_mh_tag(i: u32, name: *mut *const u8, len: *mut usize) -> bool {
    match MH_TAGS.get(i as usize) {
        Some(t) => {
            // SAFETY: the caller's contract.
            unsafe {
                *name = t.0.as_ptr();
                *len = t.0.len();
            }
            true
        }
        None => false,
    }
}

// ---- the render context -------------------------------------------------------------

/// The render context: the firmware memory context (-> the page catalogue),
/// the two common contexts (geometry, fragment) with their client CCBs and
/// context states, the VDM call stack, the UFO words and the MMU-cache sync
/// word. The freelists are built (`r.gfl_off` ...).
pub fn ctx_init(k: &mut YdPvrKm, r: &mut YdPvrRender) {
    let rc_sz = FWRENDERCONTEXT_SIZE as u32;

    r.fmc_off = fw_alloc(k, FWMEMCONTEXT_SIZE as u32);
    {
        let fmc = k.heap_cpu(r.fmc_off);
        // SAFETY: the memory context just allocated.
        unsafe {
            wr64(fmc, FWMEMCONTEXT_PC_DEV_PADDR, k.pc_phys());
            wr32(fmc, FWMEMCONTEXT_PAGE_CAT_BASE_REG_SET, 0xFFFF_FFFF);
        }
        k.flush(fmc, FWMEMCONTEXT_SIZE);
    }

    r.rc_off = fw_alloc(k, rc_sz);
    r.gcccb_off = fw_alloc(k, CCCB_SIZE);
    r.gcccbctl_off = fw_alloc(k, CCCB_CTL_SIZE as u32);
    r.gstate_off = fw_alloc(k, 1024);
    // One geometry UFO word per in-flight kick: the fragment phase waits on
    // it with the firmware's plain UFO check, an EQUALITY test, so a single
    // word that a geometry phase running ahead moves past the awaited value
    // would never match again. The word after the slots is the geometry
    // timeline of the partial render (`partial_render`, Option A of
    // docs/notes/pvr-render-pool.md, "Design: the firmware's partial
    // render"): monotonic, written only by one UPDATE per geometry command
    // and tested only by the PR fences, so neither the slot ring's wrap nor
    // an older kick's fragments can move it away from the value a pending
    // partial render waits for.
    r.gufo_off = fw_alloc(k, 4 * GEOM_UFO_SLOTS + 4);
    r.fcccb_off = fw_alloc(k, CCCB_SIZE);
    r.fcccbctl_off = fw_alloc(k, CCCB_CTL_SIZE as u32);
    r.fstate_off = fw_alloc(k, 1024);
    r.fufo_off = fw_alloc(k, 8);
    r.mc_sync_off = fw_alloc(k, 4);

    hwr(k, r.gcccbctl_off, CCCB_CTL_WRAP_MASK, CCCB_SIZE - 1);
    hwr(k, r.fcccbctl_off, CCCB_CTL_WRAP_MASK, CCCB_SIZE - 1);
    k.flush(k.heap_cpu(r.gcccbctl_off), CCCB_CTL_SIZE);
    k.flush(k.heap_cpu(r.fcccbctl_off), CCCB_CTL_SIZE);

    // The VDM call stack the geometry context state points at.
    r.vdm_cs = bo_alloc(k, GENERAL_HEAP_BASE, &mut r.gen_b, 4096, L0_FLAGS_DATA);
    // SAFETY: the geometry context state (1024 bytes).
    unsafe { wr64(k.heap_cpu(r.gstate_off), TACTX_STATE_VDM_CALL_STACK_POINTER_INIT, r.vdm_cs.gpu) };
    k.flush(k.heap_cpu(r.gstate_off), 1024);

    // RGXFWIF_FWRENDERCONTEXT: the fields the firmware reads. HAS_DEFER_COUNT
    // and the deadline are required or the firmware defers the kick forever.
    // The geometry context-switch base registers stay 0 (the firmware
    // manages them itself on a first kick). Server context IDs 2 and 3 and
    // PID 1 are the values from the DDK capture.
    let ctxs = [
        (FWRENDERCONTEXT_TA_CONTEXT, r.gcccbctl_off, r.gcccb_off, r.gstate_off, 2u32, DM_GEOM),
        (FWRENDERCONTEXT_3D_CONTEXT, r.fcccbctl_off, r.fcccb_off, r.fstate_off, 3u32, DM_3D),
    ];
    for (at, ctl, ccb, state, id, dm) in ctxs {
        let c = k.heap_cpu(r.rc_off).wrapping_add(at);
        let (ctl_fa, ccb_fa, state_fa, fmc_fa) =
            (k.heap_fwaddr(ctl), k.heap_fwaddr(ccb), k.heap_fwaddr(state), k.heap_fwaddr(r.fmc_off));
        // SAFETY: the render context just allocated (912 bytes).
        unsafe {
            wr32(c, FWCOMMONCONTEXT_CCB_CTL, ctl_fa);
            wr32(c, FWCOMMONCONTEXT_CCB, ccb_fa);
            wr32(c, FWCOMMONCONTEXT_CONTEXT_STATE, state_fa);
            wr32(c, FWCOMMONCONTEXT_PRIORITY, 0);
            wr32(c, FWCOMMONCONTEXT_COMPAT_FLAGS, CONTEXT_COMPAT_FLAGS_HAS_DEFER_COUNT);
            wr32(c, FWCOMMONCONTEXT_MAX_DEADLINE_MS, FW_MAX_DEADLINE_MS);
            wr32(c, FWCOMMONCONTEXT_FW_MEM_CONTEXT, fmc_fa);
            wr32(c, FWCOMMONCONTEXT_SERVER_COMMON_CONTEXT_ID, id);
            wr32(c, FWCOMMONCONTEXT_PID, 1);
            wr32(c, FWCOMMONCONTEXT_RANGE_CHECK_DM, dm);
        }
    }
    k.flush(k.heap_cpu(r.rc_off), rc_sz as usize);

    // The slots and the timeline word: a zeroed timeline is below every seq,
    // so the first kick's partial-render fence simply waits.
    for i in 0..GEOM_UFO_SLOTS + 1 {
        hwr(k, r.gufo_off, (i * 4) as usize, 0);
    }
    hwr(k, r.fufo_off, 0, 0);
    hwr(k, r.mc_sync_off, 0, 0);
    k.flush(k.heap_cpu(r.gufo_off), (4 * GEOM_UFO_SLOTS + 4) as usize);
    k.flush(k.heap_cpu(r.fufo_off), 8);
    k.flush(k.heap_cpu(r.mc_sync_off), 4);
    r.gwo = 0;
    r.fwo = 0;
    r.seq = 0;
    r.mc_seq = 0;

    let hib = k.heap_cpu(k.hwrinfobuf_off);
    k.invd(hib, HWRINFOBUF_SIZE);
    r.hwr_seen = hrd(k, k.hwrinfobuf_off, HWRINFOBUF_HWR_COUNTER);
}

// ---- the render-target datasets -----------------------------------------------------

fn npot2(v: u32) -> u32 {
    let mut p = 1u32;
    while p < v {
        p <<= 1;
    }
    p
}

/// CR_PPP_MULTISAMPLECTL: sample positions in 1/16 pixel, x/y nibbles per
/// sample (Mesa pvr_rogue_get_cr_multisamplectl_val); the "flipped" word has
/// y mirrored (16 - y).
fn multisamplectl(samples: u32, flipped: bool) -> u64 {
    const SX: [[u8; 4]; 3] = [[8, 0, 0, 0], [12, 4, 0, 0], [6, 14, 2, 10]];
    const SY: [[u8; 4]; 3] = [[8, 0, 0, 0], [12, 4, 0, 0], [2, 6, 10, 14]];
    let idx = if samples == 4 {
        2
    } else if samples == 2 {
        1
    } else {
        0
    };
    let n = if samples != 0 { samples } else { 1 };
    let mut v = 0u64;
    for i in 0..(n.min(4) as usize) {
        let y = if flipped { 16u32.wrapping_sub(u32::from(SY[idx][i])) } else { u32::from(SY[idx][i]) };
        v |= u64::from(SX[idx][i]) << (8 * i);
        v |= u64::from(y & 0xF) << (8 * i + 4);
    }
    v
}

fn free_bo(r: &YdPvrRender, bo: &PvrGpuBo, size: u32) {
    // SAFETY: the C side's hook (required).
    let o = unsafe { &*r.ops };
    // SAFETY: as above; the hook reads the block for the call.
    unsafe { (o.free_bo)(o.ctx, bo, size) }
}

/// One CLEANUP command, the DDK's RGXScheduleCleanupCommand sequence: post
/// it, wait (100 ms) for the firmware's answer in its KCCB return slot, and
/// read CLEANUP_BUSY as "still in use". Returns 0 released, -EBUSY in use,
/// -ETIMEDOUT no answer; `answer` the raw slot value.
fn kccb_cleanup(k: &mut YdPvrKm, ty: u32, fwaddr: u32, answer: &mut u32) -> i32 {
    let mut c: KccbCmd = [0; KCCB_CMD_SIZE];
    put32(&mut c, KCCB_CMD_TYPE, KCCB_CMD_CLEANUP);
    put32(&mut c, KCCB_CLEANUP_TYPE, ty);
    // one union, one u32: which member is named is documentation
    put32(&mut c, KCCB_CLEANUP_DATA, fwaddr);
    let slot = kccb_post(k, &c); // clears the slot before the command lands
    let rtn = k.kccb_rtn_off;
    let mut v = KCCB_RTN_SLOT_NO_RESPONSE;
    for _ in 0..2000 {
        k.invd(k.heap_cpu(rtn).wrapping_add(slot as usize * 4), 4);
        v = hrd(k, rtn, slot as usize * 4);
        if v & KCCB_RTN_SLOT_CMD_EXECUTED != 0 {
            break;
        }
        k.busy_wait_us(50);
    }
    *answer = v;
    if v & KCCB_RTN_SLOT_CMD_EXECUTED == 0 {
        return -errno::ETIMEDOUT;
    }
    if v & KCCB_RTN_SLOT_CLEANUP_BUSY != 0 {
        -errno::EBUSY
    } else {
        0
    }
}

/// The dataset for a `w` x `h` target with `samples` samples (Mesa
/// pvr_arch_rt_mtile_info_init and friends, specialised to this core), built
/// or reused; `None` when none can be handed out. Built in pairs, used
/// alternately (the DDK's RGXFWIF_NUM_RTDATAS): the firmware runs kick N+1's
/// geometry while kick N's fragment phase still reads its region headers. A
/// size whose members are all in flight takes a second pair while a pair is
/// free, up to [`HWRT_MEMBERS`], rather than wait (Mesa's pvr has a dataset
/// per framebuffer, so several of one size are the firmware's ordinary
/// case); only then does a render wait for a member of its size.
pub fn hwrt_get(k: &mut YdPvrKm, r: &mut YdPvrRender, w: u32, h: u32, samples: u32) -> Option<usize> {
    // samples spread over x/y (Mesa pvr_get_samples_in_xy): the region
    // headers and tail pointers cover tiles of samples, not pixels
    let sx = if samples == 4 { 2 } else { 1 };
    let sy = if samples >= 2 { 2 } else { 1 };
    let samples = if samples == 0 { 1 } else { samples };
    let mut hs: Option<usize> = None;
    // The size's pair whose next member's last kick is the oldest, while
    // every member seen is in flight: (pair, member, its last kick).
    let mut busy: Option<(usize, usize, u32)> = None;
    let mut pairs = 0usize;
    let mut second = false;

    let mut i = 0;
    while i + 1 < HWRT_SETS {
        let p = &r.hwrt[i];
        if p.used != 0 && p.w == w && p.h == h && p.samples == samples {
            if r.hwrt[i + 1].used == 0 {
                hs = Some(i + 1); // second member still to build
                second = true;
                break;
            }
            // The pair alternates per render OF THIS SIZE: a frame that
            // interleaves sizes advances the global sequence by more than one
            // between two renders of the same size. A member is handed out
            // again once its last kick has completed.
            pairs += 1;
            let pick = i + (r.hwrt[i].next & 1) as usize;
            let last = r.hwrt[pick].last_seq;
            if !in_flight(last, completed(k, r), r.seq) {
                r.hwrt[i].next ^= 1;
                return Some(pick);
            }
            if busy.is_none_or(|(_, _, l)| mc_advanced(l, last)) {
                busy = Some((i, pick, last));
            }
        } else if hs.is_none() && p.used == 0 {
            hs = Some(i);
        }
        i += 2;
    }
    // Every member of the size seen is in flight. Another pair while one is
    // free and the size stays within HWRT_MEMBERS (built below: the new
    // pair's first member); else wait for the oldest member's last kick
    // before handing it out again. A pair whose second member is still to
    // build is built instead.
    if let (false, Some((pair, pick, last))) = (second, busy) {
        if hs.is_none() || 2 * (pairs + 1) > HWRT_MEMBERS {
            r.hwrt[pair].next ^= 1;
            let wrc = wait_for(k, r, last, 20000, "HWRT member in flight");
            if wrc != 0 {
                r.hwrt_busy_reuse += 1;
                km_log!(
                    k,
                    Err,
                    "render: {}x{} set {} still busy at seq {} ({}){}",
                    w,
                    h,
                    pick,
                    last,
                    wrc,
                    if r.cfg.hwrt_refuse != 0 { ": refusing to reuse it" } else { ": handing it out anyway" }
                );
                if r.cfg.hwrt_refuse != 0 {
                    return None;
                }
            }
            return Some(pick);
        }
    }
    let hs = match hs {
        Some(x) => x,
        None => {
            // Every pair is taken: recycle the least recently kicked pair,
            // once its last kick is complete (the firmware reads the RT data
            // until its fragment phase ends).
            let seq = r.seq;
            // a member never kicked is the oldest there is
            let age = |last: u32| if last == 0 { u32::MAX } else { seq.wrapping_sub(last) };
            let newest = |i: usize| {
                let (a, b) = (r.hwrt[i].last_seq, r.hwrt[i + 1].last_seq);
                if age(a) < age(b) {
                    a
                } else {
                    b
                }
            };
            let mut victim = 0usize;
            let mut i = 2;
            while i + 1 < HWRT_SETS {
                if age(newest(i)) > age(newest(victim)) {
                    victim = i;
                }
                i += 2;
            }
            let oldest = newest(victim);
            if in_flight(oldest, completed(k, r), seq) && wait_for(k, r, oldest, 2000, "HWRT pair recycle") != 0 {
                km_log!(k, Err, "render: no free HWRT slot for {}x{} (pair {} busy at seq {})", w, h, victim, oldest);
                return None;
            }
            // Is the firmware finished with the pair? The DDK tracks a
            // per-HWRT lifetime in cleanup_state; logged here, acted on only
            // with hwrt_cleanup.
            for m in 0..2 {
                let v = r.hwrt[victim + m];
                if v.fw_built != 0 {
                    k.invd(k.heap_cpu(v.hrt_off), HWRTDATA_SIZE);
                    km_log!(
                        k,
                        Inf,
                        "render: HWRT recycle: pair {} member {} state={} cleanup sub/exec={}/{}",
                        victim,
                        m,
                        hrd(k, v.hrt_off, HWRTDATA_STATE),
                        hrd(k, v.hrt_off, HWRTDATA_CLEANUP_SUBMITTED),
                        hrd(k, v.hrt_off, HWRTDATA_CLEANUP_EXECUTED)
                    );
                }
            }
            // The DDK's sequence before the memory is reused: CLEANUP the two
            // HWRT datas -- and only those, not the freelists (they are
            // separate objects with their own lifetime, shared by every
            // pair) -- and refuse the recycle on a "busy".
            if r.cfg.hwrt_cleanup != 0 {
                let (mut ans0, mut ans1) = (0u32, 0u32);
                let (mut rc0, mut rc1) = (0i32, 0i32);
                if r.hwrt[victim].fw_built != 0 {
                    let fa = r.hwrt[victim].hrt_fwaddr;
                    rc0 = kccb_cleanup(k, CLEANUP_HWRTDATA, fa, &mut ans0);
                }
                if r.hwrt[victim + 1].fw_built != 0 {
                    let fa = r.hwrt[victim + 1].hrt_fwaddr;
                    rc1 = kccb_cleanup(k, CLEANUP_HWRTDATA, fa, &mut ans1);
                }
                km_log!(
                    k,
                    Inf,
                    "render: HWRT cleanup: pair {} answers {:08x}/{:08x} ({}/{})",
                    victim,
                    ans0,
                    ans1,
                    rc0,
                    rc1
                );
                if rc0 != 0 || rc1 != 0 {
                    km_log!(
                        k,
                        Err,
                        "render: HWRT pair {} refused for {}x{}: firmware {}",
                        victim,
                        w,
                        h,
                        if rc0 == -errno::EBUSY || rc1 == -errno::EBUSY { "says busy" } else { "did not answer" }
                    );
                    return None;
                }
            }
            km_log!(
                k,
                Inf,
                "render: HWRT pair {} ({}x{}) recycled for {}x{}",
                victim,
                r.hwrt[victim].w,
                r.hwrt[victim].h,
                w,
                h
            );
            r.hwrt[victim].used = 0;
            r.hwrt[victim + 1].used = 0;
            victim
        }
    };

    let ntx = w.div_ceil(TILE_SIZE);
    let nty = h.div_ceil(TILE_SIZE);
    let mtx1 = ntx.div_ceil(8) * 2;
    let mty1 = nty.div_ceil(8) * 2;
    let xmax = round_up(u64::from(ntx), 2) as u32 - 1;
    let ymax = round_up(u64::from(nty), 2) as u32 - 1;
    let tiles_x = MACROTILES_XY * mtx1 * sx;
    let tiles_y = MACROTILES_XY * mty1 * sy;
    let rgn_count = mtx1 * sx * mty1 * sy * NUM_MACROTILES / 4;
    let rgn_bytes = round_up(u64::from((tiles_x / 2) * (tiles_y / 2) * RGN_HEADER_BYTES), 64) as u32;
    let m = npot2(tiles_x).max(npot2(tiles_y));
    let tpc_bytes = m * m / 4 * TAIL_POINTER_SZ;

    // The buffers: the self-test's minimums (they rendered), grown from the
    // formulas for bigger targets. A recycled set keeps buffers that are big
    // enough; a too-small one goes back to the pool's free list (the set is
    // not in flight here: the waits above saw to that).
    {
        let tpc_alloc = if tpc_bytes * 2 > 0x4000 { round_up(u64::from(tpc_bytes * 2), 4096) as u32 } else { 0x4000 };
        let rgn_alloc = if rgn_bytes * 4 > 0x10000 { round_up(u64::from(rgn_bytes * 4), 4096) as u32 } else { 0x10000 };
        if r.hwrt[hs].tpc.cpu.is_null() || r.hwrt[hs].tpc_alloc < tpc_alloc {
            if !r.hwrt[hs].tpc.cpu.is_null() {
                free_bo(r, &r.hwrt[hs].tpc, r.hwrt[hs].tpc_alloc);
            }
            r.hwrt[hs].tpc = bo_alloc(k, GENERAL_HEAP_BASE, &mut r.gen_b, tpc_alloc, L0_FLAGS_DATA);
            r.hwrt[hs].tpc_alloc = tpc_alloc;
        }
        if r.hwrt[hs].vheap.cpu.is_null() {
            r.hwrt[hs].vheap = bo_alloc(k, GENERAL_HEAP_BASE, &mut r.gen_b, VHEAP_BYTES, L0_FLAGS_DATA);
        }
        if r.hwrt[hs].rgnhdr.cpu.is_null() || r.hwrt[hs].rgn_alloc < rgn_alloc {
            if !r.hwrt[hs].rgnhdr.cpu.is_null() {
                free_bo(r, &r.hwrt[hs].rgnhdr, r.hwrt[hs].rgn_alloc);
            }
            r.hwrt[hs].rgnhdr = bo_alloc(k, GENERAL_HEAP_BASE, &mut r.gen_b, rgn_alloc, L0_FLAGS_DATA);
            r.hwrt[hs].rgn_alloc = rgn_alloc;
        }
        if r.hwrt[hs].macrotile.cpu.is_null() {
            r.hwrt[hs].macrotile = bo_alloc(k, GENERAL_HEAP_BASE, &mut r.gen_b, 4096, L0_FLAGS_DATA);
        }
        if r.hwrt[hs].mlist.cpu.is_null() {
            let mut pm = k.pm_bump;
            r.hwrt[hs].mlist = bo_alloc_pm(k, PMMETA_PROTECT_HEAP_BASE, &mut pm, MLIST_BYTES);
            k.pm_bump = pm;
        }
    }
    {
        let s = &r.hwrt[hs];
        if s.tpc.cpu.is_null()
            || s.vheap.cpu.is_null()
            || s.rgnhdr.cpu.is_null()
            || s.macrotile.cpu.is_null()
            || s.mlist.cpu.is_null()
        {
            km_log!(k, Err, "render: no pool memory for the {}x{} x{} HWRT", w, h, samples);
            return None;
        }
    }

    if r.hwrt[hs].fw_built == 0 {
        r.hwrt[hs].hcmn_off = fw_alloc(k, HWRTDATA_COMMON_SIZE as u32);
    }
    let hc_off = r.hwrt[hs].hcmn_off;
    let hc = k.heap_cpu(hc_off);
    let te_screen = (xmax & 0xFFF) | ((ymax & 0xFFF) << 12);
    let teaa = (if samples >= 2 { 0x1 } else { 0 }) | (if samples >= 4 { 0x8 } else { 0 });
    // SAFETY: the HWRT data common structure (88 bytes).
    unsafe {
        wr32(hc, HWRTDATA_COMMON_SCREEN_PIXEL_MAX, (w.wrapping_sub(1) & 0xFFFF) | ((h.wrapping_sub(1) & 0xFFFF) << 16));
        wr32(hc, HWRTDATA_COMMON_TE_SCREEN, te_screen);
        wr32(hc, HWRTDATA_COMMON_TE_MTILE1, mtx1 << 18);
        wr32(hc, HWRTDATA_COMMON_TE_MTILE2, mty1 << 18);
        wr32(hc, HWRTDATA_COMMON_ISP_MTILE_SIZE, (mtx1 << 16) | mty1);
        wr32(hc, HWRTDATA_COMMON_MTILE_STRIDE, mtx1 * mty1);
        // CR_TE_AA for an ISP with 4 samples per pixel (Mesa
        // pvr_rogue_ct_te_init): x2 [0] from 2 samples, y2 [3] from 4.
        wr32(hc, HWRTDATA_COMMON_TE_AA, teaa);
        wr64(hc, HWRTDATA_COMMON_MULTI_SAMPLE_CTL, multisamplectl(samples, false));
        wr64(hc, HWRTDATA_COMMON_FLIPPED_MULTI_SAMPLE_CTL, multisamplectl(samples, true));
        wr32(hc, HWRTDATA_COMMON_TPC_STRIDE, 0);
        wr32(hc, HWRTDATA_COMMON_TPC_SIZE, tpc_bytes);
        wr32(hc, HWRTDATA_COMMON_RGN_HEADER_SIZE, rgn_count);
        hc.add(HWRTDATA_COMMON_TA_CACHES_NEED_ZEROING).write_volatile(0);
    }
    k.flush(hc, HWRTDATA_COMMON_SIZE);

    if r.hwrt[hs].fw_built == 0 {
        r.hwrt[hs].hrt_off = fw_alloc(k, HWRTDATA_SIZE as u32);
    }
    r.hwrt[hs].fw_built = 1;
    let hrt_off = r.hwrt[hs].hrt_off;
    let hrt = k.heap_cpu(hrt_off);
    // The DDK builds this struct from a zero buffer every time it creates one
    // (RGXCreateHWRTData_aux); we set our fields and leave the rest, which on
    // a first build is the same thing and on a recycle is not, unless
    // hwrt_reinit.
    if r.cfg.hwrt_reinit != 0 {
        // SAFETY: the HWRT data (256 bytes).
        unsafe { core::ptr::write_bytes(hrt, 0, HWRTDATA_SIZE) };
    }
    // The partial render's render-target accounting (knob only, so with the
    // knob off these words stay what they were, new and recycled). Two
    // dword arrays the HWRT data's sRTACtl points at: the valid render
    // target indices, and the partial renders counted per render target
    // (RGXFWIF_RTA_CTL, rgx_fwif_shared.h:1218-1235; the firmware names a
    // null ValidRenderTargets an invalid setup, rgx_fwif_sf.h:569). The
    // arrays hold RTA_MAX_RTS dwords, what sRTACtl.ui32MaxRTs names.
    let pr = r.cfg.partial_render != 0;
    if pr {
        let s = &mut r.hwrt[hs];
        let counts_new = s.rta_partial_off == 0;
        for off in [&mut s.rta_valid_off, &mut s.rta_partial_off] {
            if *off == 0 {
                *off = fw_alloc(k, 4 * RTA_MAX_RTS as u32);
                // SAFETY: the RTA_MAX_RTS dwords just allocated.
                unsafe { core::ptr::write_bytes(k.heap_cpu(*off), 0, 4 * RTA_MAX_RTS) };
                k.flush(k.heap_cpu(*off), 4 * RTA_MAX_RTS);
            }
        }
        // The partial-render counts start at zero for every build: a
        // rebuilt slot is a new dataset to the firmware (the DDK creates
        // each from zeroed memory), so the counts the firmware left in it
        // for the slot's previous target go (just allocated: zero already).
        if !counts_new {
            let p = k.heap_cpu(s.rta_partial_off);
            // SAFETY: the RTA_MAX_RTS dwords of the slot's count array.
            unsafe { core::ptr::write_bytes(p, 0, 4 * RTA_MAX_RTS) };
            k.flush(p, 4 * RTA_MAX_RTS);
        }
        // Valid render targets: the index array. The partial-render counts
        // are the firmware's to count from there.
        let v = k.heap_cpu(s.rta_valid_off);
        // SAFETY: RTA_MAX_RTS dwords.
        unsafe {
            for i in 0..RTA_MAX_RTS {
                wr32(v, 4 * i, i as u32);
            }
        }
        k.flush(v, 4 * RTA_MAX_RTS);
    }
    let (hc_fa, fl_fa, gfl_fa, gfl2_fa) =
        (k.heap_fwaddr(hc_off), k.heap_fwaddr(r.fl_off), k.heap_fwaddr(r.gfl_off), k.heap_fwaddr(r.gfl2_off));
    let s = r.hwrt[hs];
    // SAFETY: as above.
    unsafe {
        wr32(hrt, HWRTDATA_COMMON_FWADDR, hc_fa);
        wr32(hrt, HWRTDATA_STATE, RTDATA_STATE_NONE);
        wr32(hrt, HWRTDATA_FREELISTS + 4 * LOCAL_FREELIST, fl_fa);
        wr32(hrt, HWRTDATA_FREELISTS + 4 * GLOBAL_FREELIST, gfl_fa);
        wr32(hrt, HWRTDATA_FREELISTS + 4 * GLOBAL2_FREELIST, gfl2_fa);
        wr64(hrt, HWRTDATA_TAIL_PTRS_DEVVADDR, s.tpc.gpu);
        wr64(hrt, HWRTDATA_VHEAP_TABLE_DEVVADDR, s.vheap.gpu);
        wr64(hrt, HWRTDATA_PM_MLIST_DEVVADDR, s.mlist.gpu);
        wr64(hrt, HWRTDATA_RGN_HEADER_DEVVADDR, s.rgnhdr.gpu);
        wr64(hrt, HWRTDATA_MACROTILE_ARRAY_DEVVADDR, s.macrotile.gpu);
        wr64(hrt, HWRTDATA_RTC_DEVVADDR, 0);
        if pr {
            wr32(hrt, HWRTDATA_RTA_CTL + RTA_CTL_VALID_RENDER_TARGETS, k.heap_fwaddr(s.rta_valid_off));
            wr32(hrt, HWRTDATA_RTA_CTL + RTA_CTL_NUM_PARTIAL_RENDERS, k.heap_fwaddr(s.rta_partial_off));
            wr32(hrt, HWRTDATA_RTA_CTL + RTA_CTL_MAX_RTS, RTA_MAX_RTS as u32);
            // ui32HWRTDataFlags are the firmware's: PARTIAL_RENDERED is the
            // firmware's to set and use; the host only drops it with a
            // reconstruction (freelist::reset_hwrts), as upstream does.
        }
    }
    k.flush(hrt, HWRTDATA_SIZE);
    r.hwrt[hs].hrt_fwaddr = k.heap_fwaddr(hrt_off);
    r.hwrt[hs].w = w;
    r.hwrt[hs].h = h;
    r.hwrt[hs].samples = samples;
    r.hwrt[hs].used = 1;
    {
        // SAFETY: as above, 88 and 256 bytes.
        let a = |i: usize| unsafe { rd32(hc, 4 * i) };
        km_log!(
            k,
            Inf,
            "render: hc dwords: {:08x} {:08x} {:08x} {:08x} {:08x} {:08x} {:08x} {:08x} {:08x} {:08x} {:08x} {:08x} {:08x} {:08x} {:08x} {:08x}",
            a(0),
            a(1),
            a(2),
            a(3),
            a(4),
            a(5),
            a(6),
            a(7),
            a(8),
            a(9),
            a(10),
            a(11),
            a(12),
            a(13),
            a(14),
            a(15)
        );
        // SAFETY: as above.
        let b = |i: usize| unsafe { rd32(hrt, 4 * i) };
        let mut i = 0;
        while i + 8 <= HWRTDATA_SIZE / 4 {
            km_log!(
                k,
                Inf,
                "render: hrt[{}]: {:08x} {:08x} {:08x} {:08x} {:08x} {:08x} {:08x} {:08x}",
                i,
                b(i),
                b(i + 1),
                b(i + 2),
                b(i + 3),
                b(i + 4),
                b(i + 5),
                b(i + 6),
                b(i + 7)
            );
            i += 8;
        }
    }
    km_log!(
        k,
        Inf,
        "render: HWRT {}x{} x{} te_screen=0x{:08x} mtile1=0x{:08x} mtile2=0x{:08x} isp_mtile=0x{:08x} stride={} rgn={} tpc={} teaa={}",
        w,
        h,
        samples,
        te_screen,
        mtx1 << 18,
        mty1 << 18,
        (mtx1 << 16) | mty1,
        mtx1 * mty1,
        rgn_count,
        tpc_bytes,
        teaa
    );
    // A set built now is the one this render uses, so the pair's next render
    // of this size takes the other member.
    let pair = (hs / 2) * 2;
    r.hwrt[pair].next = if hs == pair { 1 } else { 0 };
    Some(hs)
}

// ---- the client CCBs ------------------------------------------------------------------

/// The bytes of a FENCE, a 3D (or 3D_PR) and an UPDATE in the fragment CCB.
/// A kick writes one such trio, or two when it queues a 3D_PR.
const FRAG_TRIO_BYTES: u32 = 16 + 16 + 16 + 320 + 16 + 16;

/// Make room for `need` bytes at `*wo`; a command that would cross the end
/// is preceded by a PADDING command that runs to the end, and the ring wraps.
fn ring_reserve(k: &YdPvrKm, ring: *mut u8, wo: &mut u32, need: u32) {
    if *wo + need > CCCB_SIZE {
        let ph = ring.wrapping_add(*wo as usize);
        let pad = CCCB_SIZE - *wo;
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

/// One command: header, body padded to 16 bytes. `job_ref` is the kick's
/// seq, written as the header's `ui32ExtJobRef` (the firmware copies it into
/// the HWPerf packets of the kick, docs/notes/pvr-hwperf.md).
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
    // A command that ends at the ring's end leaves the offset at 0, the
    // firmware's masked write offset (a CCCB_SIZE here would make the next
    // reserve a zero-length padding command).
    *wo = (*wo + CCB_CMD_HEADER_SIZE as u32 + padded) & (CCCB_SIZE - 1);
}

/// The firmware address of the fence word of the transfer context that took
/// the last mipmap chain (0: no chain yet): where a kick's `tq_after` is
/// tested. [`super::transfer::submit_chain`] names it with every chain. The
/// kick descriptor carries a value only, as `geom_after` does, and the back
/// end does not know the driver's addresses. One a test thread in the unit
/// tests, which run side by side.
#[cfg(all(feature = "pvr-tq-fence", not(test)))]
static TQ_FENCE_WORD: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
#[cfg(all(feature = "pvr-tq-fence", test))]
std::thread_local! {
    static TQ_FENCE_WORD_T: Cell<u32> = const { Cell::new(0) };
}

/// See [`TQ_FENCE_WORD`].
#[cfg(feature = "pvr-tq-fence")]
#[cfg_attr(not(any(feature = "pvr-tq-mipmap", test)), allow(dead_code))] // named by the chain submit
pub(super) fn set_tq_fence_word(fwaddr: u32) {
    #[cfg(not(test))]
    TQ_FENCE_WORD.store(fwaddr, Ordering::Relaxed);
    #[cfg(test)]
    TQ_FENCE_WORD_T.with(|w| w.set(fwaddr));
}

#[cfg(feature = "pvr-tq-fence")]
fn tq_fence_word() -> u32 {
    #[cfg(not(test))]
    return TQ_FENCE_WORD.load(Ordering::Relaxed);
    #[cfg(test)]
    TQ_FENCE_WORD_T.with(|w| w.get())
}

/// The chain's fence of a kick ([`submit`]): the firmware address of the
/// transfer context's fence word when the kick names a transfer fence and
/// the build reads it (feature `pvr-tq-fence`), else 0, and the kick's
/// commands are what they are without the field.
fn tq_fence_of(kick: &PvrRenderKick) -> u32 {
    #[cfg(feature = "pvr-tq-fence")]
    if kick.tq_after != 0 {
        return tq_fence_word();
    }
    let _ = kick;
    0
}

/// Two fences in one FENCE command: the body is an array of
/// `RGXFWIF_UFO` (up to `RGXFWIF_CCB_CMD_MAX_UFOS`), every one of which
/// must hold before the firmware goes on. Its 16 bytes are the padded size
/// of a FENCE with one.
fn ufo2_bytes(a: (u32, u32), b: (u32, u32)) -> [u8; 16] {
    let mut u = [0u8; 16];
    u[..8].copy_from_slice(&ufo_bytes(a.0, a.1));
    u[8..].copy_from_slice(&ufo_bytes(b.0, b.1));
    u
}

fn ufo_bytes(addr: u32, value: u32) -> [u8; 8] {
    let mut u = [0u8; 8];
    u[UFO_ADDR..UFO_ADDR + 4].copy_from_slice(&addr.to_le_bytes());
    u[UFO_VALUE..UFO_VALUE + 4].copy_from_slice(&value.to_le_bytes());
    u
}

fn words_bytes<const N: usize, const B: usize>(w: &[u32; N]) -> [u8; B] {
    let mut b = [0u8; B];
    for (i, x) in w.iter().enumerate() {
        b[4 * i..4 * i + 4].copy_from_slice(&x.to_le_bytes());
    }
    b
}

/// The word `sync` (an acknowledgement, a fence) has reached or passed
/// `want`, compared wrap-safely (the DDK's PVRSRVHasCounter32Advanced).
fn mc_advanced(sync: u32, want: u32) -> bool {
    (sync.wrapping_sub(want) as i32) >= 0
}

/// MMU cache invalidate (page tables + TLB), the DDK's
/// RGXPreKickCacheCommand, sent when a mapping changed (`mmu_gate`), its
/// acknowledgement awaited (`mmu_ack`, 100 ms at 50 us): posting only gets
/// the command accepted, and the fragment phase can otherwise start against
/// a stale TLB (measured 2026-09-22: 7 fence timeouts to 0).
fn mmu_cache_sync(k: &mut YdPvrKm, r: &mut YdPvrRender) {
    let dirty = mmu::take_dirty(k);
    // take_dirty is consumed whether or not the gate is in use.
    if r.cfg.mmu_gate != 0 && !dirty {
        return;
    }
    r.mc_seq = r.mc_seq.wrapping_add(1);
    let want = r.mc_seq;
    let mut mc: KccbCmd = [0; KCCB_CMD_SIZE];
    put32(&mut mc, KCCB_CMD_TYPE, KCCB_CMD_MMUCACHE);
    put32(
        &mut mc,
        KCCB_MMUCACHE_FLAGS,
        MMUCACHEDATA_FLAGS_PT | MMUCACHEDATA_FLAGS_PD | MMUCACHEDATA_FLAGS_PC | MMUCACHEDATA_FLAGS_TLB,
    );
    put32(&mut mc, KCCB_MMUCACHE_SYNC, k.heap_fwaddr(r.mc_sync_off));
    put32(&mut mc, KCCB_MMUCACHE_SYNC_VALUE, want);
    let slot = kccb_post(k, &mc);
    if r.cfg.mmu_ack_probe != 0 {
        kccb_probe_slot(k, slot, "post");
    }
    if r.cfg.mmu_ack == 0 {
        if r.cfg.mmu_ack_probe != 0 {
            r.mc_io_armed = 1;
            r.mc_io_want = want;
            r.mc_io_slot = slot;
        }
        return;
    }
    let sync = k.heap_cpu(r.mc_sync_off);
    let mut rings = 0u32;
    for i in 0..2000u32 {
        k.invd(sync, 4);
        if mc_advanced(hrd(k, r.mc_sync_off, 0), want) {
            if rings != 0 {
                km_log!(
                    k,
                    Inf,
                    "render: MMUCACHE want={} released by re-ring after {} ring(s), {} us",
                    want,
                    rings,
                    i * 50
                );
            }
            if r.cfg.mmu_ack_probe != 0 {
                km_log!(k, Inf, "render: MMUCACHE probe: want={} slot={} acked after {} us", want, slot, i * 50);
            }
            return;
        }
        if r.cfg.mmu_ack_reping != 0 && i > 0 && i % (r.cfg.mmu_ack_reping * 20) == 0 {
            kccb_doorbell(k);
            rings += 1;
        }
        k.busy_wait_us(50);
    }
    k.invd(sync, 4);
    km_log!(k, Wrn, "render: MMUCACHE ack not seen (sync={} want={})", hrd(k, r.mc_sync_off, 0), want);
    if r.cfg.mmu_ack_probe != 0 {
        kccb_probe_slot(k, slot, "miss");
        mc_probe_miss(k, r, slot, want);
    }
}

/// mmu_ack_probe, after a miss: the KCCB state, then the sync word for a
/// further 50 ms at 1 ms steps.
fn mc_probe_miss(k: &mut YdPvrKm, r: &mut YdPvrRender, slot: u32, want: u32) {
    let kctl = k.heap_cpu(k.kccb_ctl_off);
    let rtn = k.heap_cpu(k.kccb_rtn_off).wrapping_add(slot as usize * 4);
    let sync = k.heap_cpu(r.mc_sync_off);
    k.invd(kctl, CCB_CTL_SIZE);
    k.invd(rtn, 4);
    km_log!(
        k,
        Wrn,
        "render: MMUCACHE probe: miss want={} slot={}: KCCB r/w={}/{} rtn[slot]=0x{:x}",
        want,
        slot,
        hrd(k, k.kccb_ctl_off, CCB_CTL_READ_OFFSET),
        hrd(k, k.kccb_ctl_off, CCB_CTL_WRITE_OFFSET),
        hrd(k, k.kccb_rtn_off, slot as usize * 4)
    );
    let (mut at10, mut at50, mut seen_ms, mut seen) = (0u32, 0u32, 0u32, false);
    for ms in 1..=50u32 {
        k.busy_wait_us(1000);
        k.invd(sync, 4);
        let v = hrd(k, r.mc_sync_off, 0);
        if !seen && mc_advanced(v, want) {
            seen = true;
            seen_ms = ms;
        }
        if ms == 10 {
            at10 = hrd(k, r.mc_sync_off, 0);
        }
        if ms == 50 {
            at50 = hrd(k, r.mc_sync_off, 0);
        }
    }
    k.invd(kctl, CCB_CTL_SIZE);
    let (kr, kw) = (hrd(k, k.kccb_ctl_off, CCB_CTL_READ_OFFSET), hrd(k, k.kccb_ctl_off, CCB_CTL_WRITE_OFFSET));
    if seen {
        km_log!(
            k,
            Wrn,
            "render: MMUCACHE probe: want={}: sync +10 ms={} +50 ms={}; want seen {} ms after the miss; KCCB r/w={}/{}",
            want,
            at10,
            at50,
            seen_ms,
            kr,
            kw
        );
    } else {
        km_log!(
            k,
            Wrn,
            "render: MMUCACHE probe: want={}: sync +10 ms={} +50 ms={}; want NOT seen within 50 ms; KCCB r/w={}/{}",
            want,
            at10,
            at50,
            kr,
            kw
        );
        r.mc_unseen = want;
    }
}

/// mmu_ack_probe with mmu_ack off: after the kick, poll (10 us steps, up to
/// 200 ms) for the sync word, the kick's geometry fence and its fragment
/// fence, and say whether the invalidate ran before the kick's first progress.
/// Print only.
fn mc_probe_in_order(k: &mut YdPvrKm, r: &mut YdPvrRender, seq: u32) {
    let sync = k.heap_cpu(r.mc_sync_off);
    let gat = (geom_ufo_slot(seq) * 4) as usize;
    let gufo = k.heap_cpu(r.gufo_off).wrapping_add(gat);
    let fufo = k.heap_cpu(r.fufo_off);
    const NEVER: u32 = u32::MAX;
    let (mut t_sync, mut t_geom, mut t_frag) = (NEVER, NEVER, NEVER);
    r.mc_io_armed = 0;
    let mut i = 0u32;
    while i < 20000 && (t_sync == NEVER || t_geom == NEVER || t_frag == NEVER) {
        k.invd(sync, 4);
        k.invd(gufo, 4);
        k.invd(fufo, 4);
        if t_sync == NEVER && mc_advanced(hrd(k, r.mc_sync_off, 0), r.mc_io_want) {
            t_sync = i;
        }
        if t_geom == NEVER && hrd(k, r.gufo_off, gat) == seq {
            t_geom = i;
        }
        if t_frag == NEVER && mc_advanced(hrd(k, r.fufo_off, 0), seq) {
            t_frag = i;
        }
        k.busy_wait_us(10);
        i += 1;
    }
    if t_geom == NEVER {
        km_log!(
            k,
            Wrn,
            "render: MMUCACHE in-order: want={} seq={}: sync {}, geom fence never, frag fence {} within 200 ms; invalidate executed before kick: unknown",
            r.mc_io_want,
            seq,
            if t_sync == NEVER { "never" } else { "seen" },
            if t_frag == NEVER { "never" } else { "seen" }
        );
        return;
    }
    if t_sync == NEVER {
        km_log!(
            k,
            Wrn,
            "render: MMUCACHE in-order: want={} seq={}: sync never within 200 ms, geom fence at {} us, frag fence {}; invalidate executed before kick: no (not within 200 ms)",
            r.mc_io_want,
            seq,
            t_geom * 10,
            if t_frag == NEVER { "never" } else { "seen" }
        );
        return;
    }
    km_log!(
        k,
        Inf,
        "render: MMUCACHE in-order: want={} seq={}: sync at {} us, geom fence at {} us, frag fence at {} us; invalidate executed before kick: {}, delta {} us",
        r.mc_io_want,
        seq,
        t_sync * 10,
        t_geom * 10,
        if t_frag == NEVER { -1 } else { (t_frag * 10) as i32 },
        if t_sync <= t_geom { "yes" } else { "no" },
        (t_geom as i32 - t_sync as i32) * 10
    );
}

/// mmu_ack_probe: a miss the re-read never saw, read again after the kick
/// that followed it.
fn mc_probe_after_kick(k: &mut YdPvrKm, r: &mut YdPvrRender) {
    let sync = k.heap_cpu(r.mc_sync_off);
    let want = r.mc_unseen;
    r.mc_unseen = 0;
    let mut ms = 0u32;
    while ms <= 20 {
        k.invd(sync, 4);
        if mc_advanced(hrd(k, r.mc_sync_off, 0), want) {
            break;
        }
        k.busy_wait_us(1000);
        ms += 1;
    }
    let v = hrd(k, r.mc_sync_off, 0);
    km_log!(
        k,
        Wrn,
        "render: MMUCACHE probe: want={} after the kick doorbell: sync={} ({}, {} ms)",
        want,
        v,
        if mc_advanced(v, want) { "seen" } else { "not seen" },
        ms
    );
}

// ---- submit -------------------------------------------------------------------------

/// How many colour attachments the 3D command of `f` carries PBE words for.
fn frag_num_rt(f: &PvrRenderFragRegs) -> usize {
    (if f.num_rt != 0 { f.num_rt } else { 1 }).min(EOT_MAX_RT as u32) as usize
}

/// The kick's 3D stores colour: a PBE word it carries is not zero (the back
/// end leaves them zero for a depth-only frame).
fn stores_colour(f: &PvrRenderFragRegs) -> bool {
    f.pbe_word[..frag_num_rt(f)].iter().flatten().any(|&w| w != 0)
}

/// What a 3D command's words (`dk`) tell about why its kick has no
/// partial-render state: the colour stores (PBE pairs not zero) and the
/// reason. Two stores with multisampling may be one attachment and its
/// sample store, so only CR_ISP_AA 0 (dword 11) makes two of them two
/// attachments. The back end's own reasons do not reach the driver.
fn no_pr_state_reason(dk: &[u32; 80]) -> (usize, &'static str) {
    let pair = |i: usize| 30 + i * PBE_STRIDE_DW;
    let stores = (0..EOT_MAX_RT).filter(|&i| dk[pair(i)..pair(i) + 4].iter().any(|&w| w != 0)).count();
    let why = if stores > 2 || (stores == 2 && dk[11] == 0) {
        "several colour attachments"
    } else {
        "the back end gave none: its option off, a frame it does not cover, or no scratch"
    };
    (stores, why)
}

/// Kick one render (geometry then fragment) with the caller's register
/// blocks; `fence_out` is the sequence `wait_for` waits on.
/// Experiment only (feature `test-knobs`, gl_test case 254, issue #29907):
/// when set, the next geometry command reads its VDM control stream from
/// [`FAULT_VDM_VA`], a general-heap address no allocation reaches. The
/// geometry phase faults while the kicks before it still hold parameter
/// pages: a GPU recovery with a freelist reconstruction, on purpose. Cleared
/// by the kick that takes it. Never in a product archive
/// (docs/notes/pvr-test-knobs.md).
#[cfg(feature = "test-knobs")]
pub static FAULT_NEXT_GEOM: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
/// The general heap's base plus 252 GiB: past every mapping this driver
/// makes (the carveout is at most a few hundred MiB).
#[cfg(feature = "test-knobs")]
const FAULT_VDM_VA: u64 = GENERAL_HEAP_BASE + 0x3F_0000_0000;

/// Arm [`FAULT_NEXT_GEOM`] (gl_test case 254).
#[cfg(feature = "test-knobs")]
#[no_mangle]
pub extern "C" fn pvr_debug_fault_next_geom() {
    FAULT_NEXT_GEOM.store(true, core::sync::atomic::Ordering::Relaxed);
}

pub fn submit(k: &mut YdPvrKm, r: &mut YdPvrRender, kick: &PvrRenderKick, fence_out: &mut u32) -> i32 {
    if r.inited == 0 {
        return -errno::EINVAL;
    }
    // A stopped render service takes no kick ([`super::freelist::stop`]).
    if k.stop_cause != 0 {
        return -errno::ESHUTDOWN;
    }
    let t_submit = kick_times::mark();
    let Some(hs) = hwrt_get(k, r, kick.width, kick.height, kick.samples) else {
        return -errno::ENOMEM;
    };
    // A geometry UFO slot is reused every GEOM_UFO_SLOTS kicks, and its value
    // must not be overwritten while the 3D that waits for it is queued.
    let oldest = next_seq(r.seq).wrapping_sub(GEOM_UFO_SLOTS);
    if in_flight(oldest, completed(k, r), r.seq) {
        let _ = wait_for(k, r, oldest, 20000, "geometry UFO ring throttle");
    }
    // The waits above (a member in flight, the ring throttle) may have found
    // the stop.
    if k.stop_cause != 0 {
        return -errno::ESHUTDOWN;
    }
    // The kick before this one: what a fence on "every earlier kick" tests.
    // Not `seq - 1`, which is 0 after the wrap, a value no word ever takes.
    let prev = r.seq;
    r.seq = next_seq(prev);
    let seq = r.seq;
    r.hwrt[hs].last_seq = seq;
    r.last_hs = hs as i32;
    r.dbg_vdm = kick.geom.vdm_ctrl_stream_base;
    let gring = k.heap_cpu(r.gcccb_off);
    let fring = k.heap_cpu(r.fcccb_off);
    let hrt_fwaddr = r.hwrt[hs].hrt_fwaddr;
    let gufo_base = k.heap_fwaddr(r.gufo_off);
    let gufo_fa = gufo_base + geom_ufo_slot(seq) * 4;
    // With the partial-render knob: the geometry timeline word (the word
    // after the UFO slots, ctx_init). Only the geometry CCB writes it, in
    // kick order, so it never goes back: it is seq - 1 while this kick's
    // geometry runs and at least seq from then on. The PR fences use it as
    // upstream uses its geometry queue's timeline: the geometry command
    // references seq - 1, the fragment PR fence references seq
    // (Linux drm/imagination pvr_queue.c, "Holds the TA/3D fence value to
    // allow the 3D partial render command to go through"; Mesa srvkm
    // pvr_arch_srv_job_render.c:531-569). Option A of docs/notes/
    // pvr-render-pool.md, "Design: the firmware's partial render".
    let pr = r.cfg.partial_render != 0;
    let timeline_fa = gufo_base + 4 * GEOM_UFO_SLOTS;
    // Whether this kick offers the firmware a partial render. Not when it
    // stores colour and the back end gave it no partial-render state (a zero
    // `frag_pr`): its 3D_PR would be a copy of the 3D, and a partial render
    // would go ahead without keeping the tiles' colour, a wrong picture with
    // no word of it (tools/cts/log/2026-11-pr-217/, 217-on.log). Such a kick
    // carries the fence words and the fragment commands of the knob off, and
    // is named (below, and by the 10 s stop). A kick that stores no colour
    // has none to lose and keeps the copy.
    let pr_state = !kick.frag_pr.is_zero();
    let pr_cmd = pr && (pr_state || !stores_colour(&kick.frag));
    // The chain's fence: the transfer context's fence word, when the kick
    // waits for a mipmap chain on the GPU (0: it does not).
    let tq_fa = tq_fence_of(kick);

    // GEOM: RGXFWIF_CMDTA (16 dwords; past CMDTA3D_SHARED a value from DDK
    // capture) + UPDATE (geometry UFO = seq); with the knob a second UPDATE
    // to the timeline (value = seq, once the GEOM command itself has run),
    // of every kick, because the PR fences of the kicks after it count on
    // it; and with `pr_cmd` the PR fence words {timeline, seq - 1} in the
    // command.
    {
        let mut dk = [0u32; 16];
        dk[CMDTA3D_SHARED_HWRT_DATA / 4] = hrt_fwaddr;
        dk[4] = kick.geom.vdm_ctrl_stream_base as u32;
        dk[5] = (kick.geom.vdm_ctrl_stream_base >> 32) as u32;
        #[cfg(feature = "test-knobs")]
        if FAULT_NEXT_GEOM.swap(false, core::sync::atomic::Ordering::Relaxed) {
            dk[4] = FAULT_VDM_VA as u32;
            dk[5] = (FAULT_VDM_VA >> 32) as u32;
            crate::km_log!(
                k,
                Wrn,
                "render: test knob: the geometry of fence {} reads its control stream from an unmapped address",
                seq
            );
        }
        dk[8] = kick.geom.ppp_ctrl;
        dk[9] = kick.geom.te_psg;
        dk[12] = GEOM_FLAGS_FIRSTKICK | GEOM_FLAGS_LASTKICK;
        dk[13] = gufo_fa; // partial-render fence address
        dk[14] = 0; // ... and value, unwritten today
        if pr_cmd {
            // The words after the flags are the command's partial-render
            // fence (RGXFWIF_CMDTA.partial_render_ta_3d_fence, Mesa
            // pvr_rogue_fwif.h; dk[13] already carries the address today,
            // the value never). The offsets are the captured layout
            // (driver/src/pvr_selftest.c's CMDTA3D_SHARED copy; the DDK's
            // own CMDTA struct is not in the vendored headers, so this is
            // as far as a pin reaches).
            dk[13] = timeline_fa;
            dk[14] = prev;
        }
        // The geometry's fence. Nothing else orders a geometry phase behind
        // an earlier kick's fragment phase: the geometry CCB runs its
        // commands in order, and so does the fragment CCB, but this kick's
        // geometry starts as soon as the one before it has finished,
        // whatever the fragment phases of the earlier kicks are doing. A
        // vertex shader that samples what kick `geom_after` renders would
        // read it half written (glmark2 terrain's height and normal maps,
        // tools/cts/log/2026-12-23-am62p-glmark2-b593a1dd-hwperf/). So,
        // while that kick has not completed, a FENCE comes first in the
        // geometry CCB (Mesa: the geometry job waits on the barrier's sync,
        // src/imagination/vulkan/pvr_arch_queue.c; Linux pvr_queue.c queues
        // a job's fences before its command in every queue).
        //
        // It tests the fragment fence word for seq - 1, the kick submitted
        // just before this one, not for `geom_after`: the firmware's plain
        // UFO check is an equality test and that word is one word every
        // kick's UPDATE overwrites (`ctx_init`), so a value below seq - 1
        // may already have been passed when the firmware looks, and the
        // queue would never move. seq - 1 cannot be missed: the word
        // reaches it when every earlier fragment phase has run (the kick
        // `geom_after` among them) and leaves it only at this kick's own
        // fragment UPDATE, which runs after this geometry. A kick that
        // names none, or one that has completed, queues no command: its
        // bytes are what they were.
        let geom_fence = kick.frag.geom_after != 0 && in_flight(kick.frag.geom_after, completed(k, r), prev);
        // The chain's fence, for the geometry: a vertex shader of the kick
        // samples a mipmap chain that is still on the transfer queue
        // (`tq_geom`). The same FENCE then also tests the transfer
        // context's fence word for `tq_after` (see the fragment commands
        // below for why that value cannot be missed); alone, it is a FENCE
        // of its own, the size of the one above.
        let geom_tq = if kick.tq_geom != 0 { tq_fa } else { 0 };
        let mut gwo = r.gwo;
        let fenced = if geom_fence || geom_tq != 0 { 16 + 16 } else { 0 };
        ring_reserve(k, gring, &mut gwo, fenced + 16 + 64 + 16 + 16 + if pr { 16 + 16 } else { 0 }); // bodies padded to 16
        let fufo_fa = k.heap_fwaddr(r.fufo_off);
        if geom_fence && geom_tq != 0 {
            let both = ufo2_bytes((fufo_fa, prev), (geom_tq, kick.tq_after));
            ring_put(k, gring, &mut gwo, CCB_CMD_TYPE_FENCE, seq, &both);
        } else if geom_fence {
            ring_put(k, gring, &mut gwo, CCB_CMD_TYPE_FENCE, seq, &ufo_bytes(fufo_fa, prev));
        } else if geom_tq != 0 {
            ring_put(k, gring, &mut gwo, CCB_CMD_TYPE_FENCE, seq, &ufo_bytes(geom_tq, kick.tq_after));
        }
        ring_put(k, gring, &mut gwo, CCB_CMD_TYPE_GEOM, seq, &words_bytes::<16, 64>(&dk));
        ring_put(k, gring, &mut gwo, CCB_CMD_TYPE_UPDATE, seq, &ufo_bytes(gufo_fa, seq));
        if pr {
            ring_put(k, gring, &mut gwo, CCB_CMD_TYPE_UPDATE, seq, &ufo_bytes(timeline_fa, seq));
        }
        r.gwo = gwo;
    }

    // FRAG: with `pr_cmd` the PR trio FENCE_PR (geometry timeline) + 3D_PR +
    // UPDATE (a word of its own), then FENCE (geometry UFO) + RGXFWIF_CMD3D
    // (80 dwords; past CMDTA3D_SHARED a value from DDK capture; the 3D_PR
    // body is a copy of it, or with a filled `frag_pr` that copy with the
    // PR's PBE and EOT words) + UPDATE (fragment UFO = seq).
    {
        let f = &kick.frag;
        let mut dk = [0u32; 80];
        dk[CMDTA3D_SHARED_HWRT_DATA / 4] = hrt_fwaddr;
        dk[4] = f.usc_pixel_output_ctrl;
        dk[5..9].copy_from_slice(&f.usc_clear_register);
        dk[9] = f.isp_bgobjdepth;
        dk[10] = f.isp_bgobjvals;
        dk[11] = f.isp_aa;
        dk[12] = f.isp_ctl;
        dk[13] = f.event_pixel_pds_info;
        dk[15] = f.event_pixel_pds_data;
        // dw18..29: isp_scissor/dbias/oclqry/zlsctl/zload/stencil bases
        // (docs/gpu-recipes/coeff_base_analysis.md, the DDK 25.2 layout)
        let lohi = |dk: &mut [u32; 80], i: usize, v: u64| {
            dk[i] = v as u32;
            dk[i + 1] = (v >> 32) as u32;
        };
        lohi(&mut dk, 18, f.isp_scissor_base);
        lohi(&mut dk, 20, f.isp_dbias_base);
        lohi(&mut dk, 22, f.isp_oclqry_base);
        lohi(&mut dk, 24, f.isp_zlsctl);
        lohi(&mut dk, 26, f.isp_zload_store_base);
        lohi(&mut dk, 28, f.isp_stencil_load_store_base);
        // pbe_word[8][3] in the firmware's 3D registers, PBE_STRIDE_DW apart
        for (i, pbe) in f.pbe_word.iter().enumerate().take(frag_num_rt(f)) {
            let o = 30 + i * PBE_STRIDE_DW;
            lohi(&mut dk, o, pbe[0]);
            lohi(&mut dk, o + 2, pbe[1]);
        }
        for (j, &w) in f.pds_bgnd.iter().enumerate() {
            lohi(&mut dk, BGND_DW + 2 * j, w);
        }
        dk[76] = f.cmd_flags; // RGXFWIF_CMD3D.flags (dw77/78: zls/sls stride, RTAs only)
        dk[79] = 0x0000_0001; // execute_count: value from DDK capture

        // With the knob and a filled `frag_pr` (a scratch PR: the PR stores
        // the tiles to the SPM scratch and the background load reads them
        // back), the 3D_PR differs from the 3D command where Mesa's does
        // (pvr_arch_job_render.c:1388-1406): the PBE register words, the
        // whole array (slot 0 the scratch's, the others zero, written
        // whatever the frame's num_rt), and the EOT PDS data (dword 15). The
        // EOT PDS info (dword 13) stays: the PR EOT program is built to fit
        // the frame's (docs/notes/pvr-pr-eot.md 3.4-3.6). Both commands
        // carry the scratch flag. CMDTA3D_SHARED.asPRBuffer (dwords 2-3)
        // stays 0 in both, as Mesa and Linux leave it: a non-zero slot
        // raises FWCCB requests the driver does not answer
        // (docs/notes/pvr-render-pool.md, pr-fwccb-read). A non-zero
        // `isp_zlsctl` replaces the 3D_PR's ISP_ZLSCTL (dwords 24-25): the
        // frame's word with the depth/stencil stores on, which a swapped
        // frame's 3D has off (docs/notes/pvr-pr-zs.md); the Z/S bases stay
        // the 3D's. A zero block, or the knob off, leaves every word as it
        // was.
        let pr_block = pr && pr_state;
        if pr_block {
            dk[76] |= FRAG_FLAGS_SPMSCRATCHBUFFER;
        }
        if pr {
            r.pr_dump.scratch[geom_ufo_slot(seq) as usize] = kick.frag_pr.spm_scratch_gpu;
        }
        let mut dk_pr = dk;
        if pr_block {
            let p = &kick.frag_pr;
            dk_pr[15] = p.eot_pds_data;
            for (i, pbe) in p.pbe_word.iter().enumerate() {
                let o = 30 + i * PBE_STRIDE_DW;
                lohi(&mut dk_pr, o, pbe[0]);
                lohi(&mut dk_pr, o + 2, pbe[1]);
            }
            if p.isp_zlsctl != 0 {
                lohi(&mut dk_pr, 24, p.isp_zlsctl);
            }
            // The two background triples at the probe's placement (by
            // default the clear at BGND_DW as above and no load). Mesa
            // carries pds_pr_bgnd in the fragment command and the PR
            // command is a copy of it (pvr_arch_job_render.c:1077-1083,
            // 1385-1406); the render that resumes after a partial render is
            // the final 3D, so that is where the stored tiles are reloaded.
            let at = pr_bgnd_dw(r.cfg.pr_bgnd_placement);
            for (cmd, at) in [(&mut dk, at.d3), (&mut dk_pr, at.d3_pr)] {
                for (o, words) in [(at.clear, &f.pds_bgnd), (at.load, &p.pds_pr_bgnd)] {
                    let Some(o) = o else { continue };
                    for (j, &w) in words.iter().enumerate() {
                        lohi(cmd, o + 2 * j, w);
                    }
                }
            }
            if first_time(&FRAG_PR_FILLED_LOGGED) {
                km_log!(k, Inf, "render: frag_pr filled (placement {})", r.cfg.pr_bgnd_placement);
            }
        }
        if pr && !pr_cmd && first_time(&NO_3D_PR_LOGGED) {
            let (stores, why) = no_pr_state_reason(&dk);
            km_log!(
                k,
                Wrn,
                "render: kick {} has no partial-render state ({} colour store(s); {}): no 3D_PR queued (said once)",
                seq,
                stores,
                why
            );
        }
        if r.cfg.verbose != 0 {
            let mut i = 0;
            while i < 80 {
                km_log!(
                    k,
                    Inf,
                    "render: cmd3d[{:2}]: {:08x} {:08x} {:08x} {:08x} {:08x} {:08x} {:08x} {:08x}",
                    i,
                    dk[i],
                    dk[i + 1],
                    dk[i + 2],
                    dk[i + 3],
                    dk[i + 4],
                    dk[i + 5],
                    dk[i + 6],
                    dk[i + 7]
                );
                i += 8;
            }
        }
        let mut fwo = r.fwo;
        // One trio (FENCE + 3D + UPDATE) today's shape; the PR trio adds an
        // equal amount (bodies padded to 16), whether its 3D_PR is the copy
        // or `dk_pr` (the same 80 dwords).
        let need = FRAG_TRIO_BYTES;
        ring_reserve(k, fring, &mut fwo, if pr_cmd { 2 * need } else { need });
        if pr_cmd {
            // The partial-render trio first, the order of Linux
            // drm/imagination's fragment queue (pvr_queue.c:698-737):
            // FENCE_PR on the geometry timeline at seq (a ">=" test, met
            // once this kick's geometry UPDATE has run), the 3D_PR, and its
            // UPDATE. With a filled `frag_pr` the 3D_PR body is `dk_pr`
            // above; without one (a kick that stores no colour) it is a byte
            // copy of the 3D command below. The firmware never executes it
            // unless a partial render is pending.
            //
            // The UPDATE behind it runs once per kick, after the geometry,
            // whether or not a partial render did; a partial render itself
            // runs no UPDATE (the firmware traces of tools/cts/log/
            // 2026-12-30-am62p-gltest-7b443bde-pr-final217/). By then later
            // kicks' geometries may have finished, so it must not write the
            // timeline: it would take it back below what a later FENCE_PR
            // needs, and that kick would wait for ever (tools/cts/log/
            // 2026-12-30-am62p-gltest-bbe61da5-pr-regress/). It writes
            // FUFO_PR_DONE, which no fence tests, as upstream's writes the
            // fragment queue's own timeline and not the geometry queue's
            // that the PR fences test (pvr_queue.c:718-737).
            let pr_done_fa = k.heap_fwaddr(r.fufo_off) + FUFO_PR_DONE;
            ring_put(k, fring, &mut fwo, CCB_CMD_TYPE_FENCE_PR, seq, &ufo_bytes(timeline_fa, seq));
            ring_put(k, fring, &mut fwo, CCB_CMD_TYPE_3D_PR, seq, &words_bytes::<80, 320>(&dk_pr));
            ring_put(k, fring, &mut fwo, CCB_CMD_TYPE_UPDATE, seq, &ufo_bytes(pr_done_fa, seq));
        }
        // The FENCE on the geometry UFO first: the firmware schedules a 3D as
        // soon as its kick arrives, so without it the 3D can run before the
        // TA has tiled (observed: an empty frame).
        //
        // The chain's fence (`tq_after`, feature `pvr-tq-fence`): the kick
        // follows a mipmap chain on the transfer queue that the back end
        // has not seen complete, and was submitted without waiting for it.
        // The same FENCE then tests a second word, the transfer context's
        // fence word for `tq_after`, the number of the newest chain's last
        // blit: the 3D starts once the chain's last UPDATE has run. The
        // command keeps its 16 body bytes (one UFO and its padding before,
        // two UFOs now), so the fragment ring's layout does not change.
        //
        // That test is an equality too, and cannot be missed: the word
        // reaches `tq_after` when the newest chain queued before this kick
        // has run (the transfer CCB runs its jobs in order, so every older
        // chain has run too), and the first chain queued after this kick
        // starts behind a FENCE on a render kick that is this one or a
        // later one, whose fragment phase is behind this very FENCE.
        //
        // With the partial-render knob the PR trio above is not behind it:
        // a partial render of this kick is not held back for the chain.
        if tq_fa != 0 {
            ring_put(k, fring, &mut fwo, CCB_CMD_TYPE_FENCE, seq, &ufo2_bytes((gufo_fa, seq), (tq_fa, kick.tq_after)));
        } else {
            ring_put(k, fring, &mut fwo, CCB_CMD_TYPE_FENCE, seq, &ufo_bytes(gufo_fa, seq));
        }
        r.last_frag_cmd = dk;
        r.last_frag_seq = seq;
        ring_put(k, fring, &mut fwo, CCB_CMD_TYPE_3D, seq, &words_bytes::<80, 320>(&dk));
        let fufo_fa = k.heap_fwaddr(r.fufo_off);
        ring_put(k, fring, &mut fwo, CCB_CMD_TYPE_UPDATE, seq, &ufo_bytes(fufo_fa, seq));
        r.fwo = fwo;
    }
    k.fence();

    // Pre-kick MMU cache invalidate, acknowledged through a sync word.
    let (t_mmu, mc_before) = (kick_times::mark(), r.mc_seq);
    mmu_cache_sync(k, r);
    let (mmu_ticks, mmu_synced) = (kick_times::mark().saturating_sub(t_mmu), r.mc_seq != mc_before);

    if pr && !pr_cmd && no_way_on_at_maximum(k, r, seq) {
        r.pr_dump.no_way_on = seq;
    }

    // Both kicks up front (geometry then fragment): the firmware orders them
    // through the 3D's fence. One COMBINED_TA_3D_KICK (the DDK's normal
    // path: rgxta3d.c sets bUseSingleFWCommand for every ordinary render) or
    // two separate KICKs (its exception path).
    {
        let cleanup = hrt_fwaddr + HWRTDATA_CLEANUP_STATE as u32;
        let kick_data = |ctx: u32, cwoff: u32| {
            let mut d = [0u8; KCCB_KICK_DATA_SIZE];
            let at = |f: usize| f - KCCB_KICK_CONTEXT;
            d[at(KCCB_KICK_CONTEXT)..at(KCCB_KICK_CONTEXT) + 4].copy_from_slice(&ctx.to_le_bytes());
            d[at(KCCB_KICK_CWOFF)..at(KCCB_KICK_CWOFF) + 4].copy_from_slice(&cwoff.to_le_bytes());
            d[at(KCCB_KICK_CWRAPMASK)..at(KCCB_KICK_CWRAPMASK) + 4].copy_from_slice(&(CCCB_SIZE - 1).to_le_bytes());
            d[at(KCCB_KICK_NUM_CLEANUP)..at(KCCB_KICK_NUM_CLEANUP) + 4].copy_from_slice(&1u32.to_le_bytes());
            d[at(KCCB_KICK_CLEANUP_CTL)..at(KCCB_KICK_CLEANUP_CTL) + 4].copy_from_slice(&cleanup.to_le_bytes());
            d
        };
        let rc_fa = k.heap_fwaddr(r.rc_off);
        let gdata = kick_data(rc_fa + FWRENDERCONTEXT_TA_CONTEXT as u32, r.gwo);
        let fdata = kick_data(rc_fa + FWRENDERCONTEXT_3D_CONTEXT as u32, r.fwo);
        let mut gkick: KccbCmd = [0; KCCB_CMD_SIZE];
        put32(&mut gkick, KCCB_CMD_TYPE, KCCB_CMD_KICK);
        gkick[KCCB_KICK_CONTEXT..KCCB_KICK_CONTEXT + KCCB_KICK_DATA_SIZE].copy_from_slice(&gdata);
        let mut fkick: KccbCmd = [0; KCCB_CMD_SIZE];
        put32(&mut fkick, KCCB_CMD_TYPE, KCCB_CMD_KICK);
        fkick[KCCB_KICK_CONTEXT..KCCB_KICK_CONTEXT + KCCB_KICK_DATA_SIZE].copy_from_slice(&fdata);

        r.last_kick_n = 0;
        if r.cfg.combined_kick != 0 {
            let mut ck: KccbCmd = [0; KCCB_CMD_SIZE];
            put32(&mut ck, KCCB_CMD_TYPE, KCCB_CMD_COMBINED_TA_3D_KICK);
            ck[KCCB_COMBINED_TA..KCCB_COMBINED_TA + KCCB_KICK_DATA_SIZE].copy_from_slice(&gdata);
            ck[KCCB_COMBINED_3D..KCCB_COMBINED_3D + KCCB_KICK_DATA_SIZE].copy_from_slice(&fdata);
            r.last_kick[0] = ck;
            r.last_kick_n = 1;
            kccb_post(k, &ck);
        } else {
            r.last_kick[0] = gkick;
            r.last_kick[1] = fkick;
            r.last_kick_n = 2;
            kccb_post(k, &gkick);
            kccb_post(k, &fkick);
        }
    }
    if r.mc_unseen != 0 {
        mc_probe_after_kick(k, r);
    }
    if r.mc_io_armed != 0 {
        mc_probe_in_order(k, r, seq);
    }
    km_log!(
        k,
        Dbg,
        "render: kick #{} {}x{} vdm=0x{:x} epds=0x{:x} bgnd0=0x{:x} gwo={} fwo={}",
        seq,
        kick.width,
        kick.height,
        kick.geom.vdm_ctrl_stream_base,
        kick.frag.event_pixel_pds_data,
        kick.frag.pds_bgnd[0],
        r.gwo,
        r.fwo
    );
    kick_times::posted(k, r, seq, t_submit, mmu_ticks, mmu_synced);
    kick_times::post_recorded(r, seq, kick.ctx);
    *fence_out = seq;
    0
}

// ---- completion and the wait --------------------------------------------------------

/// The last fragment fence the firmware wrote (0 before init).
pub fn completed(k: &YdPvrKm, r: &YdPvrRender) -> u32 {
    if r.inited == 0 {
        return 0;
    }
    k.invd(k.heap_cpu(r.fufo_off), 4);
    hrd(k, r.fufo_off, 0)
}

/// Bring-up diagnostics: how many words of a buffer are non-zero.
fn nz_count(k: &YdPvrKm, p: *const u8, bytes: u32) -> u32 {
    k.invd(p, bytes as usize);
    (0..bytes / 4)
        // SAFETY: the buffer is at least `bytes` long.
        .filter(|&i| unsafe { rd32(p, 4 * i as usize) } != 0)
        .count() as u32
}

fn lookup_log(k: &YdPvrKm, what: &str, va: u64) {
    let pte = mmu::lookup(k, va);
    km_log!(
        k,
        Inf,
        "render:   map {:<10} va=0x{:010x} pte=0x{:016x}{}",
        what,
        va,
        pte,
        if pte != 0 { "" } else { "  <-- UNMAPPED" }
    );
}

/// The CPU address of a mapped device VA (through its leaf entry).
fn va_cpu(k: &YdPvrKm, pte: u64, va: u64) -> *const u8 {
    k.cpu_at(((pte & 0x0000_00FF_FFFF_F000) - k.phys) + (va & 0xFFF))
}

/// Resolve every address the last kick's geometry phase touches.
fn debug_mappings(k: &YdPvrKm, r: &YdPvrRender) {
    let hs = (0..HWRT_SETS).rev().find(|&i| r.hwrt[i].used != 0);
    lookup_log(k, "PB", GENERAL_HEAP_BASE);
    lookup_log(k, "vdm", r.dbg_vdm);
    if r.dbg_vdm != 0 {
        let v = va_cpu(k, mmu::lookup(k, r.dbg_vdm), r.dbg_vdm);
        // SAFETY: a VDM stream in the carveout (13 words).
        let w = |i: usize| unsafe { rd32(v, 4 * i) };
        let ppp = (u64::from(w(0) & 0xFF) << 32) | u64::from(w(1) & 0xFFFF_FFFC);
        let pds_d = PDSCODEDATA_HEAP_BASE + u64::from(w(3) & !0xF);
        let pds_c = PDSCODEDATA_HEAP_BASE + u64::from(w(4) & !0xF);
        let idx = (u64::from(w(7) & 0xFF) << 32) | u64::from(w(8) & 0xFFFF_FFFC);
        km_log!(
            k,
            Inf,
            "render:   vdm words: {:08x} {:08x} {:08x} {:08x} {:08x} {:08x} {:08x} {:08x} {:08x} {:08x} {:08x} {:08x} {:08x}",
            w(0),
            w(1),
            w(2),
            w(3),
            w(4),
            w(5),
            w(6),
            w(7),
            w(8),
            w(9),
            w(10),
            w(11),
            w(12)
        );
        lookup_log(k, "ppp", ppp);
        lookup_log(k, "vs_pds_d", pds_d);
        lookup_log(k, "vs_pds_c", pds_c);
        lookup_log(k, "index", idx);
        let pte = mmu::lookup(k, pds_d);
        if pte != 0 {
            let d = va_cpu(k, pte, pds_d);
            // SAFETY: a PDS data segment in the carveout (8 words).
            let dw = |i: usize| unsafe { rd32(d, 4 * i) };
            let vtx = (u64::from(dw(5)) << 32) | u64::from(dw(4));
            km_log!(
                k,
                Inf,
                "render:   vs pds data @mem: {:08x} {:08x} {:08x} {:08x} {:08x} {:08x} {:08x} {:08x}",
                dw(0),
                dw(1),
                dw(2),
                dw(3),
                dw(4),
                dw(5),
                dw(6),
                dw(7)
            );
            lookup_log(k, "vs_usc", USCCODE_HEAP_BASE + u64::from(dw(0)));
            lookup_log(k, "vertex", vtx);
        }
    }
    lookup_log(k, "pds0", PDSCODEDATA_HEAP_BASE);
    lookup_log(k, "usc0", USCCODE_HEAP_BASE);
    lookup_log(k, "fl_global1", 0xFA_0000_0000);
    lookup_log(k, "fl_local", 0xFA_0000_8000);
    if let Some(i) = hs {
        let s = &r.hwrt[i];
        lookup_log(k, "mlist", s.mlist.gpu);
        lookup_log(k, "vheap", s.vheap.gpu);
        lookup_log(k, "tpc", s.tpc.gpu);
        lookup_log(k, "rgnhdr", s.rgnhdr.gpu);
        lookup_log(k, "macrotile", s.macrotile.gpu);
    }
}

fn trace_tail(k: &YdPvrKm, lvl_err: bool, label: &str, keep: u32) {
    let tb = k.heap_cpu(k.trace_buf_off);
    let tptr = hrd(k, k.tracebuf_off, TRACEBUF_TRACE_POINTER);
    let wrapc = hrd(k, k.tracebuf_off, TRACEBUF_WRAP_COUNT);
    let from = tptr.saturating_sub(keep);
    k.invd(tb, tptr as usize * 4);
    if lvl_err {
        km_log!(k, Err, "render: {}TracePointer={} WrapCount={} (dumping {}..{})", label, tptr, wrapc, from, tptr);
    } else {
        km_log!(k, Inf, "render: {}TracePointer={} WrapCount={} (dumping {}..{})", label, tptr, wrapc, from, tptr);
    }
    let mut i = from;
    while i + 6 <= tptr {
        // SAFETY: the trace ring (12000 words; tptr is inside it).
        let t = |j: u32| unsafe { rd32(tb, 4 * j as usize) };
        if lvl_err {
            km_log!(
                k,
                Err,
                " t[{}]: {:08x} {:08x} {:08x} {:08x} {:08x} {:08x}",
                i,
                t(i),
                t(i + 1),
                t(i + 2),
                t(i + 3),
                t(i + 4),
                t(i + 5)
            );
        } else {
            km_log!(
                k,
                Inf,
                " t[{}]: {:08x} {:08x} {:08x} {:08x} {:08x} {:08x}",
                i,
                t(i),
                t(i + 1),
                t(i + 2),
                t(i + 3),
                t(i + 4),
                t(i + 5)
            );
        }
        i += 6;
    }
}

fn render_debug_after(k: &mut YdPvrKm, r: &mut YdPvrRender, fence: u32, waited_ms: u32) {
    let gufo = k.heap_cpu(r.gufo_off);
    let fufo = k.heap_cpu(r.fufo_off);
    // The set the LAST KICK used, not merely the last one allocated.
    let hs = if r.last_hs >= 0 { Some(r.last_hs as usize) } else { None };
    k.invd(gufo, 4);
    k.invd(fufo, 4);
    km_log!(
        k,
        Inf,
        "render: fence {} done after {} ms: geom_ufo={} frag_ufo={}",
        fence,
        waited_ms,
        hrd(k, r.gufo_off, 0),
        hrd(k, r.fufo_off, 0)
    );
    debug_mappings(k, r);
    if !mc_advanced(hrd(k, r.gufo_off, 0), fence) {
        let mut i = 0u32;
        while i < 500 {
            k.invd(gufo, 4);
            if mc_advanced(hrd(k, r.gufo_off, 0), fence) {
                break;
            }
            fwccb_service_r(k, r);
            k.busy_wait_us(1000);
            i += 1;
        }
        km_log!(
            k,
            Inf,
            "render: geom_ufo={} after +{} ms; TA_CYCLE(0x6020)=0x{:x} TA_PHASE(0x6008)=0x{:x} TE_SIG(0x5028)=0x{:x} VCE(0x5030)=0x{:x} VDM_CTX_STORE(0x430)=0x{:x} CLK_STATUS=0x{:x}",
            hrd(k, r.gufo_off, 0),
            i,
            k.reg32(0x6020),
            k.reg32(0x6008),
            k.reg32(0x5028),
            k.reg32(0x5030),
            k.reg32(0x0430),
            k.reg64(0x0008)
        );
        km_log!(
            k,
            Inf,
            "render: MMU_FS1(0xE150)=0x{:x} MMU_FS_PM(0xE130)=0x{:x} EVENT_STATUS(0x130)=0x{:x} BIF_MMU(0x1358)=0x{:x}",
            k.reg64(0xE150),
            k.reg64(0xE130),
            k.reg32(0x0130),
            k.reg32(0x1358)
        );
    }
    if let Some(i) = hs {
        let s = r.hwrt[i];
        km_log!(k, Inf, "render: TA-out for the {}x{} set (seq {}):", s.w, s.h, s.last_seq);
        km_log!(
            k,
            Inf,
            "render: TA-out rgnhdr nz={}/256 vheap nz={}/512 tpc nz={}/32 mlist nz={}/1024 macrotile nz={}/1024",
            nz_count(k, s.rgnhdr.cpu, 1024),
            nz_count(k, s.vheap.cpu, 2048),
            nz_count(k, s.tpc.cpu, 128),
            nz_count(k, s.mlist.cpu, 4096),
            nz_count(k, s.macrotile.cpu, 4096)
        );
    }
    {
        let rtn = k.heap_cpu(k.kccb_rtn_off);
        k.invd(k.heap_cpu(r.gcccbctl_off), CCCB_CTL_SIZE);
        k.invd(k.heap_cpu(r.fcccbctl_off), CCCB_CTL_SIZE);
        k.invd(rtn, 16 * 4);
        let rt = |i: usize| hrd(k, k.kccb_rtn_off, 4 * i);
        km_log!(
            k,
            Inf,
            "render: geom cccb r/w={}/{} frag cccb r/w={}/{} KCCB rtn[0..5]={:08x} {:08x} {:08x} {:08x} {:08x} {:08x}",
            hrd(k, r.gcccbctl_off, CCCB_CTL_READ_OFFSET),
            r.gwo,
            hrd(k, r.fcccbctl_off, CCCB_CTL_READ_OFFSET),
            r.fwo,
            rt(0),
            rt(1),
            rt(2),
            rt(3),
            rt(4),
            rt(5)
        );
        if let Some(i) = hs {
            let off = r.hwrt[i].hrt_off;
            k.invd(k.heap_cpu(off), HWRTDATA_SIZE);
            km_log!(
                k,
                Inf,
                "render: hwrt state={} cleanup submitted/executed={}/{}",
                hrd(k, off, HWRTDATA_STATE),
                hrd(k, off, HWRTDATA_CLEANUP_SUBMITTED),
                hrd(k, off, HWRTDATA_CLEANUP_EXECUTED)
            );
        }
    }
    // The DDK FW trace tail (raw dwords; decode with tools/sfdecode/sfdecode.py).
    trace_tail(k, false, "DDK FW trace ", TRACE_DUMP_DWORDS);
}

fn dump_last_frag_cmd(k: &YdPvrKm, r: &YdPvrRender, fence: u32) {
    km_log!(k, Err, "render: last FRAG cmd3d (seq {}), fence {}:", r.last_frag_seq, fence);
    let c = &r.last_frag_cmd;
    let mut i = 0;
    while i < 80 {
        km_log!(
            k,
            Err,
            " c3d[{:2}]: {:08x} {:08x} {:08x} {:08x} {:08x} {:08x} {:08x} {:08x}",
            i,
            c[i],
            c[i + 1],
            c[i + 2],
            c[i + 3],
            c[i + 4],
            c[i + 5],
            c[i + 6],
            c[i + 7]
        );
        i += 8;
    }
}

/// Forwards each line of what is written to `km_log!`; a line
/// longer than the buffer is cut. No allocation: the crate is `no_std`.
struct LogLines<'a> {
    k: &'a YdPvrKm,
    /// Err level (a stall), else Inf.
    err: bool,
    buf: [u8; 320],
    len: usize,
}

impl core::fmt::Write for LogLines<'_> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        for &c in s.as_bytes() {
            if c == b'\n' {
                let line = core::str::from_utf8(&self.buf[..self.len]).unwrap_or("?");
                if self.err {
                    km_log!(self.k, Err, "{}", line);
                } else {
                    km_log!(self.k, Inf, "{}", line);
                }
                self.len = 0;
            } else if self.len < self.buf.len() {
                self.buf[self.len] = c;
                self.len += 1;
            }
        }
        Ok(())
    }
}

/// The knob-on stall dump's partial-render section (`pr_diag::fmt_pr_stall`):
/// the firmware's assert buffer, the last kick's HWRT data, the last fragment
/// command's words and the last kick's buffers by name. Only called with
/// `cfg.partial_render` set. (The kick keeps no 3D_PR command: `c3d_pr` None.)
fn pr_stall_dump(k: &YdPvrKm, r: &YdPvrRender) {
    let ab = k.heap_cpu(k.tracebuf_off + TRACEBUF_ASSERT_BUF as u32);
    k.invd(ab, FILE_INFO_BUF_LINE_NUM + 4);
    // SAFETY: the trace buffer's assert record, inside the firmware heap.
    let assert_b = unsafe { core::slice::from_raw_parts(ab, FILE_INFO_BUF_LINE_NUM + 4) };
    let hs = if r.last_hs >= 0 { r.hwrt.get(r.last_hs as usize).filter(|h| h.fw_built != 0) } else { None };
    let hwrt_b = hs.map(|h| {
        let p = k.heap_cpu(h.hrt_off);
        k.invd(p, HWRTDATA_SIZE);
        // SAFETY: the HWRT data, inside the firmware heap.
        unsafe { core::slice::from_raw_parts(p, HWRTDATA_SIZE) }
    });
    let mut ranges = [("", 0u64, 0u64); 4];
    let mut n = 0;
    if let Some(h) = hs {
        ranges = [
            ("tpc", h.tpc.gpu, h.tpc_alloc as u64),
            ("vheap", h.vheap.gpu, VHEAP_BYTES as u64),
            ("rgnhdr", h.rgnhdr.gpu, h.rgn_alloc as u64),
            ("macrotile", h.macrotile.gpu, 4096),
        ];
        n = ranges.len();
    }
    let mut addrs = [0u64; 4];
    for (a, x) in addrs.iter_mut().zip(&ranges[..n]) {
        *a = x.1;
    }
    let mut w = LogLines { k, err: true, buf: [0; 320], len: 0 };
    let _ = pr_diag::fmt_pr_stall(&mut w, Some(assert_b), hwrt_b, &r.last_frag_cmd, None, &addrs[..n], &ranges[..n]);
}

/// The 80 words of kick `seq`'s command `ty` (3D or 3D_PR), read back from
/// the fragment client CCB: a command stays there until the ring comes round
/// (40 kicks or more with the knob on). A kick writes one trio or two, a
/// round starts at 0 and only the ring's end is padded, so every trio starts
/// at a multiple of its size, whatever kicks came before it.
fn frag_cmd_in_ring(k: &YdPvrKm, r: &YdPvrRender, seq: u32, ty: u32) -> Option<[u32; 80]> {
    let trio = FRAG_TRIO_BYTES;
    for g in 0..CCCB_SIZE / trio {
        let mut at = 0;
        while at < trio {
            let word = |i: usize| hrd(k, r.fcccb_off + g * trio + at, i);
            let size = word(CCB_CMD_HEADER_SIZE_FIELD);
            if word(CCB_CMD_HEADER_EXT_JOB_REF) != seq || size > trio - at - CCB_CMD_HEADER_SIZE as u32 {
                break; // another kick's trio, or none
            }
            if word(CCB_CMD_HEADER_TYPE) == ty && size == 320 {
                return Some(core::array::from_fn(|i| word(CCB_CMD_HEADER_SIZE + 4 * i)));
            }
            at += CCB_CMD_HEADER_SIZE as u32 + size;
        }
    }
    None
}

/// The 3D command of kick `seq` when that kick queued no 3D_PR because it
/// stores colour without partial-render state ([`submit`]), read from the
/// fragment client CCB. Only for the last [`GEOM_UFO_SLOTS`] kicks (every
/// kick in flight is one): their commands are all still in the ring, so a
/// 3D_PR not found was not queued. With the knob on.
fn kick_without_3d_pr(k: &YdPvrKm, r: &YdPvrRender, seq: u32) -> Option<[u32; 80]> {
    if seq == 0 || r.seq.wrapping_sub(seq) >= GEOM_UFO_SLOTS {
        return None;
    }
    let dk = frag_cmd_in_ring(k, r, seq, CCB_CMD_TYPE_3D)?;
    frag_cmd_in_ring(k, r, seq, CCB_CMD_TYPE_3D_PR).is_none().then_some(dk)
}

/// Asked just before kick `seq`, which queues no 3D_PR, is posted (knob on):
/// if its geometry runs out of memory, is there certainly no way on? True
/// when all of this holds:
/// - Every earlier kick has completed. Its 3D gave its pages back before the
///   firmware wrote the fence (the firmware trace of tools/cts/log/
///   2027-01-01-am62p-gltest-bbe9c628-pr-paths/270-f-on.log: the list's
///   stack top is back before "UFO Updates"), so no memory is still to come.
///   The kicks behind this one cannot free any either: their 3Ds wait behind
///   its own in the fragment CCB.
/// - The FWCCB holds nothing unread. The firmware wrote an earlier kick's
///   notices before that kick's fence, so an out-of-memory notice read from
///   now on is this kick's, or one behind it, whose geometry starts only
///   once this kick's has finished.
/// - Every list that grows is at its maximum, by the host's count, and the
///   firmware holds no ready pages of it and no grow under way. With ready
///   pages (it keeps a served grow's own pages so, whatever the answer's
///   READY says; docs/notes/pvr-render-pool.md) a notice at a full list is
///   no end: the firmware takes them and goes on.
///
/// The lists come first: with room in one, nothing of the device is read.
fn no_way_on_at_maximum(k: &YdPvrKm, r: &YdPvrRender, seq: u32) -> bool {
    let mut lists = k.fls[..(k.nfls as usize).min(FL_MAX)].iter().filter(|f| f.grow != 0).peekable();
    lists.peek().is_some()
        && lists.clone().all(|f| full_list(f.npages, f.ready, f.maxpages, f.grow))
        && next_seq(completed(k, r)) == seq
        && fwccb_all_read(k)
        && lists.all(|f| {
            let fl = k.heap_cpu(f.heap_off);
            k.invd(fl, FREELIST_SIZE);
            // SAFETY: the list's RGXFWIF_FREELIST.
            let pending = unsafe { fl.add(FREELIST_GROW_PENDING).read_volatile() };
            pending == 0 && hrd(k, f.heap_off, FREELIST_READY_PAGES) == 0
        })
}

/// Asked after an out-of-memory notice at a list's maximum (knob on):
/// whether it is kick `no_way_on`'s ([`no_way_on_at_maximum`]) and that kick
/// is still in its geometry. `done`: the last fragment fence, `geom`: the
/// kick's geometry UFO slot. The kick is then the oldest in flight, and with
/// no 3D_PR queued the firmware stays in "PR blocked" for good.
fn stuck_without_3d_pr(no_way_on: u32, done: u32, geom: u32) -> bool {
    no_way_on != 0 && next_seq(done) == no_way_on && geom != no_way_on
}

/// A stop with the knob on: the kick that did not complete is the oldest one
/// in flight; when it queued no 3D_PR, name it with the reason. Said by the
/// 10 s stop, and by the at-maximum stop of such a kick.
fn say_stopped_without_3d_pr(k: &YdPvrKm, r: &YdPvrRender) {
    let seq = next_seq(completed(k, r));
    if let Some(dk) = kick_without_3d_pr(k, r, seq) {
        let (stores, why) = no_pr_state_reason(&dk);
        km_log!(
            k,
            Err,
            "render: kick {}, the oldest that did not complete, has no partial-render state ({} colour store(s); {}): it queued no 3D_PR",
            seq,
            stores,
            why
        );
    }
}

/// With the partial-render knob on, once per boot: when the firmware has
/// reported a partial render (UPDATE_STATS element 1) and the kick it
/// belongs to has completed, print that kick's SPM scratch address, its 3D's
/// and 3D_PR's words and the firmware's trace from the kick's start. A
/// picture that is wrong after a partial render has no stall dump, which
/// only a kick that does not complete prints. Called when a wait saw its
/// fence and after every FWCCB service of a wait (the notice may be served
/// only then); it waits for the completion because the trace must reach past
/// the final 3D's kick. A stopped service prints its own dump, not this.
///
/// The kick is the one the trace names (its "Kick 3D" with "Partial
/// render:1" carries the kick's seq); without such an entry, the oldest kick
/// not complete when the notice was served.
///
/// At most 283 lines: the kick, the scratch, 11 for each command, the
/// trace's section line, its extent and [`pr_diag::TRACE_ENTRIES_MAX`] (256)
/// entries, and one more when the trace does not name the kick. That is
/// about 45 KB when every entry is a kick's (the longest line), 4 s at
/// 115200 baud, within the board's 20 s alive window.
fn pr_dump_poll(k: &YdPvrKm, r: &mut YdPvrRender) {
    let reported = k.fw_stats[FWCCB_STATS_PARTIAL_RENDERS as usize] != 0;
    if r.cfg.partial_render == 0 || r.pr_dump.said != 0 || !reported || k.stop_cause != 0 || r.seq == 0 {
        return;
    }
    let done = completed(k, r);
    if r.pr_dump.kick != 0 && !mc_advanced(done, r.pr_dump.kick) {
        return;
    }
    let tbuf = k.heap_cpu(k.tracebuf_off);
    k.invd(tbuf, TRACEBUF_SIZE);
    let dwords = hrd(k, k.tracebuf_off, TRACEBUF_SIZE_IN_DWORDS).min(TRACE_BUF_DEFAULT_SIZE_IN_DWORDS);
    let ring = k.heap_cpu(k.trace_buf_off);
    k.invd(ring, dwords as usize * 4);
    // SAFETY: word i of the trace ring, i < dwords.
    let read = |i: u32| unsafe { rd32(ring, 4 * i as usize) };
    let trace = pr_diag::FwTrace::new(read, dwords, hrd(k, k.tracebuf_off, TRACEBUF_TRACE_POINTER));

    let named = pr_diag::trace_pr_kick(trace, r.seq);
    if named.is_some() || r.pr_dump.kick == 0 {
        r.pr_dump.kick = named.unwrap_or(if done == r.seq { done } else { next_seq(done) });
    }
    let seq = r.pr_dump.kick;
    if !mc_advanced(done, seq) {
        return;
    }
    r.pr_dump.said = 1;
    km_log!(k, Inf, "render: pr: kick {} had a partial render and completed (fence {})", seq, done);
    if named.is_none() {
        km_log!(k, Inf, "render: pr: the kick is a guess, the oldest in flight at the notice: the FW trace names none");
    }
    if r.seq.wrapping_sub(seq) < GEOM_UFO_SLOTS {
        km_log!(k, Inf, "render: pr spm scratch 0x{:x}", r.pr_dump.scratch[geom_ufo_slot(seq) as usize]);
    } else {
        km_log!(k, Inf, "render: pr: the kick's scratch address is no longer kept");
    }
    let mut w = LogLines { k, err: false, buf: [0; 320], len: 0 };
    for (what, ty) in [("3D", CCB_CMD_TYPE_3D), ("3D_PR", CCB_CMD_TYPE_3D_PR)] {
        if ty == CCB_CMD_TYPE_3D_PR && kick_without_3d_pr(k, r, seq).is_some() {
            km_log!(k, Inf, "render: pr: 3D_PR: the kick queued none");
            continue;
        }
        let c = frag_cmd_in_ring(k, r, seq, ty);
        let _ = pr_diag::fmt_pr_cmd(&mut w, what, c.as_ref().map(|c| &c[..]));
    }
    // The section line of driver/src/pvr_fw_trace_decode.c.
    let log_type = hrd(k, k.tracebuf_off, TRACEBUF_LOG_TYPE);
    km_log!(k, Inf, "FWT| === FW trace: log_type=0x{:08x} size={} dw ===", log_type, dwords);
    let _ = pr_diag::fmt_trace(&mut w, trace, seq);
}

/// The commands a client CCB holds but the firmware has not read, and what
/// each FENCE/UPDATE needs (`from` the firmware's read offset, `to` ours).
fn dump_cccb_pending(k: &YdPvrKm, what: &str, ring: *const u8, from: u32, to: u32) {
    if from == to {
        km_log!(k, Err, "render: stall: {} ccb has nothing unread", what);
        return;
    }
    let mut off = from;
    let mut n = 0u32;
    while off != to && n < 8 {
        let h = ring.wrapping_add((off & (CCCB_SIZE - 1)) as usize);
        let body = (off + CCB_CMD_HEADER_SIZE as u32) & (CCCB_SIZE - 1);
        // SAFETY: inside the ring.
        let (ty, size) = unsafe { (rd32(h, CCB_CMD_HEADER_TYPE), rd32(h, CCB_CMD_HEADER_SIZE_FIELD)) };
        if size > CCCB_SIZE {
            km_log!(k, Err, "render: stall: {}[{}] off={} bad cmd_size={} (type=0x{:08x})", what, n, off, size, ty);
            return;
        }
        if ty == CCB_CMD_TYPE_FENCE || ty == CCB_CMD_TYPE_FENCE_PR || ty == CCB_CMD_TYPE_UPDATE {
            let u = ring.wrapping_add(body as usize);
            // SAFETY: as above.
            let (addr, value) = unsafe { (rd32(u, UFO_ADDR), rd32(u, UFO_VALUE)) };
            let fwbase = k.heap_fwaddr(0);
            let kind = if ty == CCB_CMD_TYPE_UPDATE {
                "UPDATE"
            } else if ty == CCB_CMD_TYPE_FENCE_PR {
                "FENCE_PR"
            } else {
                "FENCE"
            };
            if addr >= fwbase && addr - fwbase < k.fw_main_size {
                let w = k.heap_cpu(addr - fwbase);
                k.invd(w, 4);
                let is = hrd(k, addr - fwbase, 0);
                let note = if ty == CCB_CMD_TYPE_UPDATE {
                    ""
                } else if is >= value {
                    "  (MET - the firmware should be running this)"
                } else {
                    "  (UNMET - this is what it is waiting for)"
                };
                km_log!(
                    k,
                    Err,
                    "render: stall: {}[{}] off={} {} ufo 0x{:08x} needs {}, is {}{}",
                    what,
                    n,
                    off,
                    kind,
                    addr,
                    value,
                    is,
                    note
                );
            } else {
                km_log!(
                    k,
                    Err,
                    "render: stall: {}[{}] off={} {} ufo 0x{:08x} needs {} (outside the FW heap)",
                    what,
                    n,
                    off,
                    kind,
                    addr,
                    value
                );
            }
        } else {
            km_log!(k, Err, "render: stall: {}[{}] off={} type=0x{:08x} size={}", what, n, off, ty, size);
        }
        off = (off + CCB_CMD_HEADER_SIZE as u32 + size) & (CCCB_SIZE - 1);
        n += 1;
    }
}

/// The step, in microseconds, between two reads of the fragment UFO inside
/// each millisecond of [`wait_for`]. Without the feature `pvr-fine-wait` it
/// is the whole millisecond: one read per ms, so a wait ends on the first
/// whole millisecond after the fence moved
/// (docs/notes/pvr-fence-wait.md). With it, the UFO is read
/// every 20 us; the once-per-ms work (FWCCB service, re-ring, re-post, HWR
/// check) and the timeout stay per ms.
#[cfg(feature = "pvr-fine-wait")]
pub const WAIT_POLL_US: u32 = 20;
#[cfg(not(feature = "pvr-fine-wait"))]
pub const WAIT_POLL_US: u32 = 1000;
const _: () = assert!(WAIT_POLL_US > 0 && 1000 % WAIT_POLL_US == 0);

/// The millisecond of [`wait_for`] at which the waited kick is re-posted
/// (`cfg.wait_repost`): 20. With the feature `pvr-repost-early` (an
/// experiment arm, candidate 1 of docs/notes/am62p-slow-terrain.md) it is
/// the build's `YAKOGL_PVR_REPOST_MS` (1-20; a Zephyr image passes
/// CONFIG_YAKOGL_DRV_GPU_PVR_REPOST_MS), 2 when the build names none.
#[cfg(feature = "pvr-repost-early")]
pub const WAIT_REPOST_MS: u32 = match option_env!("YAKOGL_PVR_REPOST_MS") {
    Some(s) => {
        let (b, mut i, mut v) = (s.as_bytes(), 0, 0u32);
        assert!(!b.is_empty() && b.len() <= 2, "YAKOGL_PVR_REPOST_MS is 1-20");
        while i < b.len() {
            assert!(b[i].is_ascii_digit(), "YAKOGL_PVR_REPOST_MS is 1-20");
            v = v * 10 + (b[i] - b'0') as u32;
            i += 1;
        }
        v
    }
    None => 2,
};
#[cfg(not(feature = "pvr-repost-early"))]
pub const WAIT_REPOST_MS: u32 = WAIT_KNOBS.repost_ms;
const _: () = assert!(WAIT_REPOST_MS >= 1 && WAIT_REPOST_MS <= 20, "YAKOGL_PVR_REPOST_MS is 1-20");

/// The build's fence-wait knobs, which every [`wait_for`] reads: the
/// re-ring period `YAKOGL_PVR_WAIT_RERING_MS` (0, none, without it) and the
/// re-post's millisecond `YAKOGL_PVR_WAIT_REPOST_MS` (20 without it) of
/// the build's environment; a Zephyr image passes
/// CONFIG_YAKOGL_DRV_GPU_PVR_WAIT_RERING_MS and
/// CONFIG_YAKOGL_DRV_GPU_PVR_WAIT_REPOST_MS. The two experiment features
/// win over them: `pvr-rering-every-ms` is the period 1 and
/// `pvr-repost-early` its own millisecond ([`WAIT_REPOST_MS`]). Without
/// the values and the features this is [`WaitKnobs::DEFAULT`].
pub const WAIT_KNOBS: WaitKnobs = WaitKnobs::build(
    option_env!("YAKOGL_PVR_WAIT_RERING_MS"),
    option_env!("YAKOGL_PVR_WAIT_REPOST_MS"),
    cfg!(feature = "pvr-rering-every-ms"),
    REPOST_EARLY_MS,
);
#[cfg(feature = "pvr-repost-early")]
const REPOST_EARLY_MS: Option<u32> = Some(WAIT_REPOST_MS);
#[cfg(not(feature = "pvr-repost-early"))]
const REPOST_EARLY_MS: Option<u32> = None;

/// The fence wait sleeps on the GPU interrupt for the rest of each
/// millisecond instead of the [`WAIT_POLL_US`] spin (feature `pvr-irq-wait`,
/// `CONFIG_YAKOGL_DRV_GPU_PVR_IRQ_WAIT`, off by default; [`irq_wait`]).
pub const IRQ_WAIT: bool = cfg!(feature = "pvr-irq-wait");

/// One fence of one wait, as [`irq_wait::rest_of_ms`] reads it.
struct FenceWait<'a> {
    k: &'a YdPvrKm,
    r: &'a mut YdPvrRender,
    fence: u32,
}

impl irq_wait::MsWait for FenceWait<'_> {
    fn reached(&mut self) -> bool {
        fence_reached(self.k, self.r, self.fence)
    }
    fn busy_wait_us(&mut self, us: u32) {
        self.k.busy_wait_us(us);
    }
    fn wait_irq_us(&mut self, us: u32) -> i32 {
        self.k.wait_irq_us(us)
    }
}

/// Has the firmware written fence `fence` (or a later one) to the fragment
/// UFO? (With `pvr-kick-times`, every kick in flight is stamped first.)
fn fence_reached(k: &YdPvrKm, r: &mut YdPvrRender, fence: u32) -> bool {
    kick_times::poll(k, r);
    k.invd(k.heap_cpu(r.fufo_off), 4);
    mc_advanced(hrd(k, r.fufo_off, 0), fence)
}

/// The FWCCB service of the render path: with `cfg.fl_grow_on_demand`, a
/// freelist grow the reserve and the shared pool cannot serve takes its pages
/// from the render pool's bump, mapped in the general heap as the lists' own
/// backing is (`bo_alloc`, as `freelist::build` and the grow pool allocate).
/// It does not take blocks from the pool's free lists: those are the C
/// render service's, and reaching them from here would re-enter it.
fn fwccb_service_r(k: &mut YdPvrKm, r: &mut YdPvrRender) -> i32 {
    let (reqs, done) = (k.fl_grow_reqs, k.fl_grows_done);
    let mut snap = None;
    let stuck = Cell::new(false);
    let n = fwccb_service_r_inner(k, r, &mut snap, &stuck);
    if stuck.get() {
        say_stopped_without_3d_pr(k, r);
    }
    if let Some(s) = snap.filter(|_| k.fl_grow_reqs != reqs) {
        s.say(k);
    }
    let served = k.fl_grows_done.wrapping_sub(done);
    if cfg!(feature = "pvr-grow-scene") && served >= RUNAWAY_BATCH {
        runaway_dump(k, r, served);
    }
    pr_dump_poll(k, r);
    n
}

/// Grows served in one FWCCB batch from which the batch is a runaway's
/// (`runaway_dump`). In every clean run each served grow was alone in
/// its batch; fwccb-2 served 12 in one batch, and ab3-on 12. d320c8a5's
/// terrain served 2 in one, and its run was otherwise clean.
pub const RUNAWAY_BATCH: u32 = 2;

/// The runaway batch's dump (feature `pvr-grow-scene`): when one FWCCB
/// batch served [`RUNAWAY_BATCH`] grows or more, the firmware took each
/// answer's pages at once and asked again. That is the runaway of fwccb-2
/// and ab3-on (docs/notes/pvr-render-pool.md), where a
/// bump-height TA used 3328 pages more and never finished, and the ack words
/// alone could not say why. One line, after the batch:
/// - the TA's registers the wait's progress line reads;
/// - the PM's catalogue bases, allocation and stack registers (the stall
///   dump's set);
/// - the last kick's HWRT data: state, flags, and the PM's ALIST and MList
///   stack pointers the firmware keeps there;
/// - the last kick's VDM stream base.
///
/// It reads only. It comes after the batch's synchronous prints, so the
/// registers are tens of ms after the first request: a TA still out of
/// memory is still there, and one that went on is not.
fn runaway_dump(k: &YdPvrKm, r: &YdPvrRender, served: u32) {
    let hs = r.last_hs;
    let (state, flags, alist_sp, mlist_sp) = if hs >= 0 && (hs as usize) < HWRT_SETS {
        let h = k.heap_cpu(r.hwrt[hs as usize].hrt_off);
        k.invd(h, HWRTDATA_SIZE);
        // SAFETY: an HWRT data the render service built (256 bytes).
        unsafe {
            (
                rd32(h, HWRTDATA_STATE),
                rd32(h, HWRTDATA_FLAGS),
                rd64(h, HWRTDATA_PM_ALIST_STACK_POINTER),
                rd32(h, HWRTDATA_PM_MLIST_STACK_POINTER),
            )
        }
    } else {
        (0, 0, 0, 0)
    };
    km_log!(
        k,
        Wrn,
        "render: runaway batch: {} grows served in one FWCCB batch; TA_CYCLE=0x{:x} TA_PHASE=0x{:x} TE_SIG=0x{:x} VCE=0x{:x} VDM_CTX_STORE=0x{:x}; PM_CAT VCE0=0x{:x} TE0=0x{:x} ALIST0=0x{:x} PM 0x190=0x{:x} 0x288=0x{:x} stack 0x270=0x{:x} 0x280=0x{:x} 0x2c0=0x{:x}; HWRT set {} (last kick {}): state {} flags 0x{:x} alist_sp 0x{:x} mlist_sp 0x{:x}; vdm 0x{:x}",
        served,
        k.reg32(0x6020),
        k.reg32(0x6008),
        k.reg32(0x5028),
        k.reg32(0x5030),
        k.reg32(0x0430),
        k.reg64(0x1248),
        k.reg64(0x1250),
        k.reg64(0x1260),
        k.reg32(0x0190),
        k.reg32(0x0288),
        k.reg64(0x0270),
        k.reg64(0x0280),
        k.reg64(0x02c0),
        hs,
        r.seq,
        state,
        flags,
        alist_sp,
        mlist_sp,
        r.dbg_vdm
    );
}

/// The kicks in flight when a FWCCB batch was first read, said when the
/// batch held a freelist grow request: "render: at grow request N (sampled
/// when the batch was first read): last submitted S, last fragment done D;
/// K kicks in flight: A with TA done and 3D pending, B with TA pending".
/// The parameter manager's pages are held by kicks whose geometry has run
/// and whose fragment has not, so A (and the size of their geometry) is what
/// makes a list run out (docs/notes/pvr-render-pool.md, "the
/// grow scene"). A kick's geometry is done when its geometry UFO slot holds its
/// sequence or a later one; the slots are reused every [`GEOM_UFO_SLOTS`]
/// kicks, and `submit` keeps the kicks in flight within that.
///
/// The sample is taken before any command of the batch is handled or said.
/// 157b76e3 took it after the batch, behind its synchronous console lines
/// (tens of ms at 115200 baud), and read "0 kicks in flight" at every
/// request on the AM62P.
///
/// With `pvr-grow-scene` and a scene marked, the line ends "; scene S: K
/// kicks since its start (the first F), T ms": the kicks submitted since the
/// application's mark and the time since it, at the same sample. The
/// firmware's freelist words are not a live measure of the TA's use (its
/// allocated count reads 4 at every request of 70b79a74, and the stack top is
/// current - 1 - that), so two runs' grows are compared on the host's side.
#[derive(Clone, Copy)]
struct InFlight {
    seq: u32,
    done: u32,
    inflight: u32,
    ta_done: u32,
    /// The scene context: (scene, kicks since its mark, its first kick, ms).
    scene: Option<(u32, u32, u32, u32)>,
}

/// The scene context at sequence `seq` (see [`InFlight`]).
fn scene_context(gs: YdPvrGrowScene, seq: u32) -> Option<(u32, u32, u32, u32)> {
    if !cfg!(feature = "pvr-grow-scene") || gs.n == 0 {
        return None;
    }
    let (now, hz) = kick_times::clock()?;
    let ms = (now.wrapping_sub(gs.t0) * 1000 / u64::from(hz)) as u32;
    Some((gs.n, kicks_since(gs.seq0, seq), next_seq(gs.seq0), ms))
}

impl InFlight {
    fn take(k: &YdPvrKm, seq: u32, fufo_off: u32, gufo_off: u32, gs: YdPvrGrowScene) -> InFlight {
        k.invd(k.heap_cpu(fufo_off), 4);
        k.invd(k.heap_cpu(gufo_off), GEOM_UFO_SLOTS as usize * 4);
        let done = hrd(k, fufo_off, 0);
        // a fragment fence at or past the last submitted one: nothing in
        // flight (sequences compared as distances, as the UFOs wrap)
        let inflight = if mc_advanced(done, seq) { 0 } else { kicks_since(done, seq).min(GEOM_UFO_SLOTS) };
        let ta_done = (0..=inflight)
            .map(|i| seq.wrapping_sub(i))
            .filter(|&s| s != 0) // no kick's: the wrap left it out
            .take(inflight as usize)
            .filter(|&s| hrd(k, gufo_off, (geom_ufo_slot(s) * 4) as usize).wrapping_sub(s) as i32 >= 0)
            .count() as u32;
        InFlight { seq, done, inflight, ta_done, scene: scene_context(gs, seq) }
    }

    fn say(&self, k: &YdPvrKm) {
        if let Some((n, kicks, first, ms)) = self.scene {
            km_log!(
                k,
                Inf,
                "render: at grow request {} (sampled when the batch was first read): last submitted {}, last fragment done {}; {} kicks in flight: {} with TA done and 3D pending, {} with TA pending; scene {}: {} kicks since its start (the first {}), {} ms",
                k.fl_grow_reqs,
                self.seq,
                self.done,
                self.inflight,
                self.ta_done,
                self.inflight - self.ta_done,
                n,
                kicks,
                first,
                ms
            );
            return;
        }
        km_log!(
            k,
            Inf,
            "render: at grow request {} (sampled when the batch was first read): last submitted {}, last fragment done {}; {} kicks in flight: {} with TA done and 3D pending, {} with TA pending",
            k.fl_grow_reqs,
            self.seq,
            self.done,
            self.inflight,
            self.ta_done,
            self.inflight - self.ta_done
        );
    }
}

/// The application's scene starts now (feature `pvr-grow-scene`): the
/// grow lines that follow count kicks and time from here. Without the
/// feature it does nothing, and the grow line is the old one.
pub fn scene_begin(r: &mut YdPvrRender) {
    if !cfg!(feature = "pvr-grow-scene") {
        return;
    }
    let t0 = kick_times::clock().map_or(0, |(t, _)| t);
    r.grow_scene = YdPvrGrowScene { n: r.grow_scene.n.wrapping_add(1), seq0: r.seq, t0 };
}

/// The words [`yd_pvr_render_fl_counters`] writes.
pub const FL_COUNTERS: usize = 9;

/// The freelist and FWCCB counters a reproducer reads between its phases
/// (gl_test case 174, the lost FWCCB command): grow requests, grows served,
/// grows refused, the firmware's out-of-memory notices, FWCCB slots read
/// empty and of those filled within the check's bound (both 0 without
/// `CONFIG_YAKOGL_DRV_GPU_PVR_FWCCB_CHECK`), the wait's re-posts, the stop
/// cause (0: running), and the firmware's partial renders (UPDATE_STATS
/// element 1: 0 in every run so far, the partial-render gap).
pub fn fl_counters(k: &YdPvrKm, r: &YdPvrRender) -> [u32; FL_COUNTERS] {
    [
        k.fl_grow_reqs,
        k.fl_grows_done,
        k.fl_no_grow,
        k.fw_stats[FWCCB_STATS_OUT_OF_MEMORY as usize],
        k.fwccb_empty,
        k.fwccb_filled,
        r.reposts,
        k.stop_cause,
        k.fw_stats[FWCCB_STATS_PARTIAL_RENDERS as usize],
    ]
}

/// # Safety
/// `k`, `r` valid; `out` has [`FL_COUNTERS`] words.
#[no_mangle]
pub unsafe extern "C" fn yd_pvr_render_fl_counters(k: *const YdPvrKm, r: *const YdPvrRender, out: *mut u32) {
    // SAFETY: the caller's contract.
    let c = unsafe { fl_counters(&*k, &*r) };
    // SAFETY: as above.
    unsafe { core::ptr::copy_nonoverlapping(c.as_ptr(), out, FL_COUNTERS) };
}

/// One pass of the fence wait's FWCCB service outside a wait: the firmware
/// may queue a notice (UPDATE_STATS) after the last fence completed, and
/// with no later wait nothing would read it. It is the wait's own service
/// ([`fwccb_service_r`]), so a grow request is answered as a wait answers
/// it; like a wait, it takes nothing before init or once the render service
/// stopped. It waits for no fence and posts no kick. Returns the commands
/// taken, -EINVAL before init, -ESHUTDOWN when the service is stopped
/// (before the pass or by it).
pub fn service(k: &mut YdPvrKm, r: &mut YdPvrRender) -> i32 {
    if r.inited == 0 {
        return -errno::EINVAL;
    }
    if k.stop_cause != 0 {
        return -errno::ESHUTDOWN;
    }
    let n = fwccb_service_r(k, r);
    if k.stop_cause != 0 {
        return -errno::ESHUTDOWN;
    }
    n
}

/// # Safety
/// `k`, `r` valid and used by nobody else for the call (no submit or wait
/// running), as for [`yd_pvr_render_wait`].
#[no_mangle]
pub unsafe extern "C" fn yd_pvr_render_service(k: *mut YdPvrKm, r: *mut YdPvrRender) -> i32 {
    // SAFETY: the caller's contract.
    unsafe { service(km(k), &mut *r) }
}

/// # Safety
/// `r` valid (the render service's state, owned by driver/src/pvr_render.c,
/// not in use by a submit or wait for the call).
#[no_mangle]
pub unsafe extern "C" fn yd_pvr_render_scene_begin(r: *mut YdPvrRender) {
    // SAFETY: the caller's contract.
    scene_begin(unsafe { &mut *r })
}

/// [`fwccb_service_r`]'s pass over the ring. `stuck` is set when the service
/// stopped for a kick that has no 3D_PR and no other way on.
fn fwccb_service_r_inner(k: &mut YdPvrKm, r: &mut YdPvrRender, snap: &mut Option<InFlight>, stuck: &Cell<bool>) -> i32 {
    let (seq, fufo_off, gufo_off, gs) = (r.seq, r.fufo_off, r.gufo_off, r.grow_scene);
    // the partial-render knob: the at-maximum case awaits the firmware's
    // partial render instead of stopping (ccb::at_maximum_awaits_pr), but
    // for a kick that queued none and has no other way on
    let no_way_on = r.pr_dump.no_way_on;
    let is_stuck = |k: &YdPvrKm| {
        k.invd(k.heap_cpu(fufo_off), 4);
        k.invd(k.heap_cpu(gufo_off), GEOM_UFO_SLOTS as usize * 4);
        let geom = hrd(k, gufo_off, geom_ufo_slot(no_way_on) as usize * 4);
        stuck.set(stuck_without_3d_pr(no_way_on, hrd(k, fufo_off, 0), geom));
        stuck.get()
    };
    let pr: Option<&dyn Fn(&YdPvrKm) -> bool> = if r.cfg.partial_render != 0 { Some(&is_stuck) } else { None };
    let mut first = |k: &YdPvrKm| *snap = Some(InFlight::take(k, seq, fufo_off, gufo_off, gs));
    // the HWRT datas a freelist reconstruction resets: every built member
    let mut hwrts = [0u32; HWRT_SETS];
    let mut n = 0;
    for s in r.hwrt.iter().filter(|s| s.fw_built != 0) {
        hwrts[n] = s.hrt_off;
        n += 1;
    }
    if r.cfg.fl_grow_on_demand == 0 {
        return fwccb_service_with(k, None, &hwrts[..n], Some(&mut first), pr);
    }
    let gen_b = &mut r.gen_b;
    let mut src = |k: &mut YdPvrKm, bytes: u32| {
        let bo = bo_alloc(k, GENERAL_HEAP_BASE, gen_b, bytes, L0_FLAGS_DATA);
        (!bo.cpu.is_null()).then_some(bo)
    };
    fwccb_service_with(k, Some(&mut src), &hwrts[..n], Some(&mut first), pr)
}

/// The time a fence may stand still before the render service stops
/// ([`super::freelist::STOP_KICK_TIMEOUT`]), in every configuration. Half the board's
/// "alive" window (`CONFIG_YAKOGL_BOARD_ALIVE_S`, 20 s): the stop then
/// prints the driver's run-end lines (about 15 lines at 115200 baud, about
/// 0.2 s) and the record well before the watchdog. It is over 12 times the
/// longest frame on record (refract 435 ms; phong in the 536-recovery loop
/// 787 ms). `YD_PVR_STOP_WAIT_MS` in yakogl_drivers.h is the same number,
/// and pvr_render.c asserts the window is at least twice it.
pub const STOP_WAIT_MS: u32 = 10_000;

/// A wait that saw its fence in its millisecond `i`: the verbose dump, and
/// with `irq` the hook's "a kick completed", which turns the interrupt on
/// the first time ([`super::km::YdPvrKmOps::wait_irq_us`]), and the
/// partial render's dump ([`pr_dump_poll`]). 0.
fn wait_done(k: &mut YdPvrKm, r: &mut YdPvrRender, fence: u32, i: u32, irq: bool) -> i32 {
    if r.cfg.verbose != 0 {
        render_debug_after(k, r, fence, i);
    }
    if irq {
        k.wait_irq_us(0);
    }
    pr_dump_poll(k, r);
    0
}

/// A wait on a stopped render service ([`super::freelist::stop`]): the
/// fence is not waited for. The first one is said and its fence kept for
/// the record. -ESHUTDOWN.
fn stopped(k: &mut YdPvrKm, fence: u32, who: &str) -> i32 {
    if k.stop_fence == 0 {
        k.stop_fence = fence;
    }
    if k.stop_said == 0 {
        k.stop_said = 1;
        km_log!(
            k,
            Err,
            "render: fence {} ({}) cannot complete: the render service stopped ({}); not waited for",
            fence,
            who,
            super::freelist::stop_name(k.stop_cause)
        );
    }
    -errno::ESHUTDOWN
}

/// Wait for fragment fence `fence`, `timeout_ms` at 1 ms, serving the
/// firmware's FWCCB requests meanwhile; `who` names the call site in the
/// log. The UFO is read every [`WAIT_POLL_US`]. 0, -EIO on a hardware
/// recovery during the wait, -ESHUTDOWN once the render service stopped
/// (`stopped`), -ETIMEDOUT.
pub fn wait_for(k: &mut YdPvrKm, r: &mut YdPvrRender, fence: u32, timeout_ms: u32, who: &str) -> i32 {
    wait_for_at(k, r, fence, timeout_ms, who, who)
}

/// [`wait_for`] with the backend's wait site (`site`: frame set, swap,
/// finish, ...), which the 20 ms re-post line adds after its "(M so far)"
/// as ` site=<site> last_posted=<newest posted fence>`; only the log
/// differs from `wait_for`.
pub fn wait_for_at(k: &mut YdPvrKm, r: &mut YdPvrRender, fence: u32, timeout_ms: u32, who: &str, site: &str) -> i32 {
    wait_for_knobs(k, r, fence, timeout_ms, who, site, &WAIT_KNOBS, IRQ_WAIT)
}

/// [`wait_for_at`] under the fence-wait knobs `knobs` and, with `irq`, the
/// interrupt sleep (the build's, [`WAIT_KNOBS`] and [`IRQ_WAIT`], for every
/// caller but the tests). Each pass of the loop is one millisecond of
/// waiting ([`irq_wait::rest_of_ms`]), so `i` is the elapsed milliseconds
/// with or without `irq`.
#[allow(clippy::too_many_arguments)]
fn wait_for_knobs(
    k: &mut YdPvrKm,
    r: &mut YdPvrRender,
    fence: u32,
    timeout_ms: u32,
    who: &str,
    site: &str,
    knobs: &WaitKnobs,
    irq: bool,
) -> i32 {
    if r.inited == 0 {
        return -errno::EINVAL;
    }
    let hib = k.heap_cpu(k.hwrinfobuf_off);
    kick_times::wait_begins(r, fence);
    for i in 0..timeout_ms {
        if fence_reached(k, r, fence) {
            return wait_done(k, r, fence, i, irq);
        }
        // A fence that has not moved for STOP_WAIT_MS stops the render
        // service, before the board's watchdog ends the run without a record.
        // In every configuration: with the knob off the old 20 s wait tied
        // with the 20 s alive window (the common set's round 2).
        if i == STOP_WAIT_MS {
            super::freelist::stop(k, super::freelist::STOP_KICK_TIMEOUT, 0, 0);
            // The cause-4 stop returns below, before the timeout path's
            // dump: with the knob on, name the kick when it queued no 3D_PR,
            // and say the full stall dump and the partial-render section
            // once here (log only).
            if r.cfg.partial_render != 0 {
                say_stopped_without_3d_pr(k, r);
                stall_dump(k, r, fence);
                pr_stall_dump(k, r);
            }
        }
        if k.stop_cause != 0 {
            return stopped(k, fence, who);
        }
        // Serve the firmware's requests (freelist grow / reconstruction), so
        // a recovering firmware is never left waiting on the host.
        fwccb_service_r(k, r);
        if k.stop_cause != 0 {
            return stopped(k, fence, who);
        }
        // Re-ring the doorbell (wait_rering, a probe for a missed
        // notification): every 8th millisecond. With a build-time period
        // (`knobs.rering_ms`; the feature `pvr-rering-every-ms`, an
        // experiment arm, is the period 1) on every millisecond that is a
        // multiple of it, from the first, whatever wait_rering says.
        if knobs.rering(r.cfg.wait_rering != 0, i) {
            kccb_doorbell(k);
        }
        // Once, 20 ms in (`knobs.repost_ms`), send the same kick again,
        // unchanged (wait_repost: ON by default as a mitigation, 2026-09-24:
        // the firmware sits on a posted kick until another command arrives;
        // 0 of 60 runs of gl_test case 13 stalled with it, about half
        // without). The command is the kick posted last with the same
        // client-CCB write offsets, so it brings the firmware no new work;
        // that a second copy is harmless is those runs' finding for a kick
        // 20 ms old, not a property read from the firmware, and
        // `pvr-repost-early` sends it to kicks that are still running.
        if knobs.repost(r.cfg.wait_repost != 0, i) {
            for c in &r.last_kick[..r.last_kick_n as usize] {
                kccb_post(k, c);
            }
            r.reposts = r.reposts.wrapping_add(1);
            // the first few, then every 256th: console output costs
            if r.reposts <= 8 || (r.reposts & 0xff) == 0 {
                km_log!(
                    k,
                    Wrn,
                    "render: fence {} ({}) not moved at {} ms, re-posted {} kick(s) ({} so far) site={} last_posted={}",
                    fence,
                    who,
                    knobs.repost_ms,
                    r.last_kick_n,
                    r.reposts,
                    site,
                    r.seq
                );
            }
        }
        if r.cfg.verbose != 0 && (i == 2 || i == 10) {
            verbose_regs(k, r, i);
        }
        k.invd(hib, HWRINFOBUF_SIZE);
        let ctr = hrd(k, k.hwrinfobuf_off, HWRINFOBUF_HWR_COUNTER);
        if ctr != r.hwr_seen {
            km_log!(k, Err, "render: HWR during fence {} (counter {} -> {})", fence, r.hwr_seen, ctr);
            r.hwr_seen = ctr;
            for e in 0..HWINFO_MAX as usize {
                let b = HWRINFOBUF_HWR_INFO + e * HWRINFO_SIZE;
                let evt = hrd(k, k.hwrinfobuf_off, b + HWRINFO_EVENT_STATUS);
                let ty = hrd(k, k.hwrinfobuf_off, b + HWRINFO_HWR_TYPE);
                let dm = hrd(k, k.hwrinfobuf_off, b + HWRINFO_DM);
                // SAFETY: the HWR info buffer.
                let (mmu, req, pc) = unsafe {
                    (
                        rd64(hib, b + HWRINFO_BIF_MMU_STATUS),
                        rd64(hib, b + HWRINFO_BIF_REQ_STATUS),
                        rd64(hib, b + HWRINFO_BIF_PC_ADDRESS),
                    )
                };
                if evt == 0 && ty == 0 && dm == 0 && mmu == 0 {
                    continue;
                }
                // BIF_FAULT_BANK_REQ_STATUS, __XE_MEM__ layout (this core has
                // XE_MEMORY_HIERARCHY): ADDRESS 39..4, TAG_ID 45..40, TAG_SB
                // 51..46, read-not-write 52 (rgx_cr_defs_km.h,
                // RGX_CR_BIF_FAULT_BANK0_REQ_STATUS__XE_MEM__*).
                let tag_id = ((req >> 40) & 0x3F) as u32;
                let tag_sb = ((req >> 46) & 0x3F) as u32;
                km_log!(
                    k,
                    Err,
                    "  HWR[{}] dm={} type={} evt=0x{:08x} rflags=0x{:08x} hwrno={} BIF {} VA=0x{:010x} {} tag_id={} tag_sb={} (req=0x{:016x}) mmu=0x{:016x} pc=0x{:016x}",
                    e,
                    dm,
                    ty,
                    evt,
                    hrd(k, k.hwrinfobuf_off, b + HWRINFO_RECOVERY_FLAGS),
                    hrd(k, k.hwrinfobuf_off, b + HWRINFO_HWR_NUMBER),
                    if req & (1u64 << 52) != 0 { "read" } else { "write" },
                    req & 0x0000_00FF_FFFF_FFF0,
                    mh_tag_name(tag_id),
                    tag_id,
                    tag_sb,
                    req,
                    mmu,
                    pc
                );
            }
            render_debug_after(k, r, fence, i);
            dump_last_frag_cmd(k, r, fence);
            return -errno::EIO;
        }
        // The rest of this millisecond: WAIT_POLL_US steps with a read
        // after each but the last (the next iteration's read is that one),
        // or with `irq` sleeps on the GPU interrupt that add up to the
        // millisecond. With the 1000 us step this is one busy_wait_us(1000),
        // the call sequence of before the knob.
        if irq_wait::rest_of_ms(&mut FenceWait { k, r, fence }, irq, WAIT_POLL_US) {
            return wait_done(k, r, fence, i, irq);
        }
    }
    km_log!(k, Err, "render: fence {} timeout (ufo={}) waiting on the {}", fence, hrd(k, r.fufo_off, 0), who);
    dump_last_frag_cmd(k, r, fence);
    // The first stall is the one worth explaining: dump the firmware's trace
    // tail and the freelist the PM is tiling into -- twice: the first stall
    // of a boot, and the first after the host had to refuse a grow.
    let refused = k.fl_no_grow > 0;
    if r.stall_dumped == 0 || (refused && r.stall_dumped_after_refusal == 0) {
        r.stall_dumped = 1;
        r.stall_dumped_after_refusal = refused as u32;
        stall_dump(k, r, fence);
    }
    if r.cfg.partial_render != 0 {
        pr_stall_dump(k, r);
    }
    -errno::ETIMEDOUT
}

/// The stall dump (log only): the PM's catalogue and stack registers, the
/// client and kernel CCB offsets with what the client CCBs hold unread, the
/// global freelist's counters and the firmware's trace tail. The fence
/// timeout's first stall prints it, and with the partial-render knob on the
/// cause-4 stop too (after its `render: stopped` line).
fn stall_dump(k: &YdPvrKm, r: &YdPvrRender, fence: u32) {
    let gfl = k.heap_cpu(r.gfl_off);
    k.invd(gfl, FREELIST_SIZE);
    // The PM's own view: its catalogue bases and the stack it pops from.
    km_log!(
        k,
        Err,
        "render: stall: PM_CAT VCE0=0x{:x} TE0=0x{:x} ALIST0=0x{:x}  PM alloc 0x190=0x{:x} 0x288=0x{:x}  stack 0x270=0x{:x} 0x280=0x{:x} 0x2c0=0x{:x}",
        k.reg64(0x1248),
        k.reg64(0x1250),
        k.reg64(0x1260),
        k.reg32(0x0190),
        k.reg32(0x0288),
        k.reg64(0x0270),
        k.reg64(0x0280),
        k.reg64(0x02c0)
    );
    {
        // Three offsets per client CCB: the firmware's read, the
        // firmware's write (set from the kick, never by the host) and
        // ours; fw_w < host means the kick never took effect.
        let (g, f, kc) = (r.gcccbctl_off, r.fcccbctl_off, k.kccb_ctl_off);
        k.invd(k.heap_cpu(g), CCCB_CTL_SIZE);
        k.invd(k.heap_cpu(f), CCCB_CTL_SIZE);
        k.invd(k.heap_cpu(kc), CCB_CTL_SIZE);
        k.invd(k.heap_cpu(r.gufo_off), 4);
        k.invd(k.heap_cpu(r.fufo_off), 4);
        k.invd(k.heap_cpu(g), CCCB_CTL_SIZE);
        k.invd(k.heap_cpu(f), CCCB_CTL_SIZE);
        km_log!(
            k,
            Err,
            "render: stall: geom rd={} fw_w={} host={} | frag rd={} fw_w={} host={} | KCCB rd={} w={} | gufo[seq {}]={} (slot0={}) fufo={} seq={} fl_refusals={}",
            hrd(k, g, CCCB_CTL_READ_OFFSET),
            hrd(k, g, CCCB_CTL_WRITE_OFFSET),
            r.gwo,
            hrd(k, f, CCCB_CTL_READ_OFFSET),
            hrd(k, f, CCCB_CTL_WRITE_OFFSET),
            r.fwo,
            hrd(k, kc, CCB_CTL_READ_OFFSET),
            hrd(k, kc, CCB_CTL_WRITE_OFFSET),
            fence,
            hrd(k, r.gufo_off, (geom_ufo_slot(fence) * 4) as usize),
            hrd(k, r.gufo_off, 0),
            hrd(k, r.fufo_off, 0),
            r.seq,
            k.fl_no_grow
        );
        let (grd, frd) = (hrd(k, g, CCCB_CTL_READ_OFFSET), hrd(k, f, CCCB_CTL_READ_OFFSET));
        dump_cccb_pending(k, "geom", k.heap_cpu(r.gcccb_off), grd, r.gwo);
        dump_cccb_pending(k, "frag", k.heap_cpu(r.fcccb_off), frd, r.fwo);
    }
    // grow_pending is written by the firmware; the counters say whether
    // we saw the request and answered.
    // SAFETY: the global freelist's RGXFWIF_FREELIST.
    let pending = unsafe { gfl.add(FREELIST_GROW_PENDING).read_volatile() };
    km_log!(
        k,
        Err,
        "render: stall: freelist1 cur={} top={} max={} grow={} ready={} pending={} alloc={}/{}; fwccb grow req/done={}/{}",
        hrd(k, r.gfl_off, FREELIST_CURRENT_PAGES),
        hrd(k, r.gfl_off, FREELIST_CURRENT_STACK_TOP),
        hrd(k, r.gfl_off, FREELIST_MAX_PAGES),
        hrd(k, r.gfl_off, FREELIST_GROW_PAGES),
        hrd(k, r.gfl_off, FREELIST_READY_PAGES),
        pending,
        hrd(k, r.gfl_off, FREELIST_ALLOCATED_PAGE_COUNT),
        hrd(k, r.gfl_off, FREELIST_ALLOCATED_MMU_PAGE_COUNT),
        k.fl_grow_reqs,
        k.fl_grows_done
    );
    trace_tail(k, true, "stall: FW trace ", 600);
}

/// PVR_RENDER_VERBOSE while a kick runs (t+2 / t+10 ms): the BIF/MMU fault
/// banks, the geometry, PM and freelist-load registers, and at t+10 the FW
/// trace.
fn verbose_regs(k: &YdPvrKm, r: &YdPvrRender, i: u32) {
    km_log!(
        k,
        Inf,
        "render: t+{}ms TEXAS_BIF fault(0x1430)=0x{:x} req(0x1438)=0x{:x} (VA=0x{:x}) MMU_FS1(0xE150)=0x{:x} FS2(0xE158)=0x{:x} PM(0xE130)=0x{:x} META(0xE160)=0x{:x} SAFETY=0x{:x}",
        i,
        k.reg64(0x1430),
        k.reg64(0x1438),
        (k.reg64(0x1438) >> 4) << 4,
        k.reg64(0xE150),
        k.reg64(0xE158),
        k.reg64(0xE130),
        k.reg64(0xE160),
        k.reg32(0xF398)
    );
    km_log!(
        k,
        Inf,
        "render: t+{}ms GEOM: TA_CYCLE=0x{:x} TA_PHASE=0x{:x} TE_SIG=0x{:x} TE_CKSM=0x{:x} VCE=0x{:x} PPP_SIG=0x{:x} USC_UVS0=0x{:x} PDS_DOUTM=0x{:x} VDM_CTX_STORE=0x{:x} CLK=0x{:x} SPU_EN=0x{:x}",
        i,
        k.reg32(0x6020),
        k.reg32(0x6008),
        k.reg32(0x5028),
        k.reg32(0x5110),
        k.reg32(0x5030),
        k.reg32(0x5020),
        k.reg32(0x5000),
        k.reg32(0x5060),
        k.reg32(0x0430),
        k.reg64(0x0008),
        k.reg32(0x0050)
    );
    km_log!(
        k,
        Inf,
        "render: t+{}ms PM: CAT_VCE0=0x{:x} TE0=0x{:x} ALIST0=0x{:x} 0x3d0=0x{:x} 0x270=0x{:x} 0x280=0x{:x} BIF_CTRL=0x{:x} MTS_INT=0x{:x}",
        i,
        k.reg64(0x1248),
        k.reg64(0x1250),
        k.reg64(0x1260),
        k.reg32(0x03d0),
        k.reg64(0x0270),
        k.reg64(0x0280),
        k.reg64(0x12a8),
        k.reg32(0x0bb0)
    );
    km_log!(
        k,
        Inf,
        "render: t+{}ms FLLOAD: 0x200=0x{:x} 0x208=0x{:x} base 0x210=0x{:x} 0x218=0x{:x} stack 0x220=0x{:x} 0x230=0x{:x} gate 0x388=0x{:x} alloc 0x390=0x{:x} 0x398=0x{:x} 0x2d8=0x{:x} 0x268=0x{:x} 0x2b8=0x{:x} BIFCAT_IDX=0x{:x} CAT0=0x{:x} CAT1=0x{:x} CAT2=0x{:x}",
        i,
        k.reg32(0x0200),
        k.reg32(0x0208),
        k.reg64(0x0210),
        k.reg64(0x0218),
        k.reg64(0x0220),
        k.reg64(0x0230),
        k.reg32(0x0388),
        k.reg64(0x0390),
        k.reg64(0x0398),
        k.reg64(0x02d8),
        k.reg64(0x0268),
        k.reg64(0x02b8),
        k.reg64(0x1240),
        k.reg64(0x1200),
        k.reg64(0x1208),
        k.reg64(0x1210)
    );
    if i == 10 {
        let tb = k.heap_cpu(k.trace_buf_off);
        let tptr = hrd(k, k.tracebuf_off, TRACEBUF_TRACE_POINTER);
        let from = tptr.saturating_sub(420);
        k.invd(tb, tptr as usize * 4);
        km_log!(
            k,
            Inf,
            "render: t+10ms SAFETY_EVT(0xF398)=0x{:x} EVENT_STATUS=0x{:x} TA_CYCLE=0x{:x} TA_PHASE=0x{:x} geom_ufo={} trace ptr={}",
            k.reg32(0xF398),
            k.reg32(0x0130),
            k.reg32(0x6020),
            k.reg32(0x6008),
            hrd(k, r.gufo_off, 0),
            tptr
        );
        let mut j = from;
        while j + 6 <= tptr {
            // SAFETY: the trace ring.
            let t = |x: u32| unsafe { rd32(tb, 4 * x as usize) };
            km_log!(
                k,
                Inf,
                " e[{}]: {:08x} {:08x} {:08x} {:08x} {:08x} {:08x}",
                j,
                t(j),
                t(j + 1),
                t(j + 2),
                t(j + 3),
                t(j + 4),
                t(j + 5)
            );
            j += 6;
        }
    }
}

// ---- C entry points ---------------------------------------------------------------
//
// Every one: `k` is the C driver's `struct yd_pvr_km` (see [`km`]) and `r` the
// render service's `struct yd_pvr_render`, both valid and used by nobody else
// for the call.

/// # Safety
/// See the section comment.
#[no_mangle]
pub unsafe extern "C" fn yd_pvr_render_ctx_init(k: *mut YdPvrKm, r: *mut YdPvrRender) {
    // SAFETY: the caller's contract.
    unsafe { ctx_init(km(k), &mut *r) }
}

/// # Safety
/// See the section comment; `kick` and `fence_out` valid.
#[no_mangle]
pub unsafe extern "C" fn yd_pvr_render_submit(
    k: *mut YdPvrKm,
    r: *mut YdPvrRender,
    kick: *const PvrRenderKick,
    fence_out: *mut u32,
) -> i32 {
    if kick.is_null() || fence_out.is_null() {
        return -errno::EINVAL;
    }
    // SAFETY: the caller's contract.
    unsafe { submit(km(k), &mut *r, &*kick, &mut *fence_out) }
}

/// # Safety
/// See the section comment; `who` and `site` NUL-terminated strings (or null; a null `site` is `who`).
#[no_mangle]
pub unsafe extern "C" fn yd_pvr_render_wait(
    k: *mut YdPvrKm,
    r: *mut YdPvrRender,
    fence: u32,
    timeout_ms: u32,
    who: *const c_char,
    site: *const c_char,
) -> i32 {
    let name = |p: *const c_char| {
        if p.is_null() {
            ""
        } else {
            // SAFETY: the caller's contract.
            unsafe { CStr::from_ptr(p) }.to_str().unwrap_or("?")
        }
    };
    let who = name(who);
    let site = if site.is_null() { who } else { name(site) };
    // SAFETY: the caller's contract.
    unsafe { wait_for_at(km(k), &mut *r, fence, timeout_ms, who, site) }
}

/// # Safety
/// See the section comment.
#[no_mangle]
pub unsafe extern "C" fn yd_pvr_render_completed(k: *const YdPvrKm, r: *const YdPvrRender) -> u32 {
    // SAFETY: the caller's contract.
    unsafe { completed(&*k, &*r) }
}

// ---- the run-end owner report ------------------------------------------------

/// Pool bytes of one driver owner, per device-VA heap: [general, pds, usc,
/// pm meta].
#[derive(Clone, Copy, Default)]
struct DrvTally {
    blocks: u32,
    bytes: [u64; 4],
}

impl DrvTally {
    fn add(&mut self, heap: usize, bytes: u64) {
        if bytes == 0 {
            return;
        }
        self.blocks += 1;
        self.bytes[heap] += round_up(bytes, 4096);
    }

    fn add_bo(&mut self, bo: &PvrGpuBo, bytes: u32) {
        if bo.cpu.is_null() {
            return;
        }
        let heap =
            if bo.gpu >= PMMETA_PROTECT_HEAP_BASE && bo.gpu < PMMETA_PROTECT_HEAP_BASE + 0x4000_0000 { 3 } else { 0 };
        self.add(heap, u64::from(bytes));
    }

    /// "pool owner <name>: N blocks, K KiB (general a, pds b, usc c, pm d)";
    /// returns K.
    fn report(&self, k: &YdPvrKm, name: &str) -> u64 {
        let kib = |i: usize| self.bytes[i] / 1024;
        let total = self.bytes.iter().sum::<u64>() / 1024;
        km_log!(
            k,
            Inf,
            "pool owner {}: {} blocks, {} KiB (general {}, pds {}, usc {}, pm {})",
            name,
            self.blocks,
            total,
            kib(0),
            kib(1),
            kib(2),
            kib(3)
        );
        total
    }
}

/// The driver's lines of the run-end owner report
/// (`CONFIG_YAKOGL_PVR_POOL_OWNERS`,
/// docs/notes/pvr-render-pool.md): the render service's
/// one-time objects (`statics`: their page-rounded bytes per heap [general,
/// pds, usc], counted by the C side that made them, in
/// `nstatics` blocks), the freelists (backing pages, PFN arrays, the shared
/// grow pool), the render context's VDM stream, and the HWRT sets with the
/// target sizes they were built for. Returns their KiB.
pub fn pool_owners(k: &YdPvrKm, r: &YdPvrRender, statics: [u32; 3], nstatics: u32) -> u64 {
    let mut st = DrvTally { blocks: nstatics, ..DrvTally::default() };
    for (i, b) in statics.iter().enumerate() {
        st.bytes[i] = u64::from(*b);
    }
    let mut fl = DrvTally::default();
    for f in &k.fls[..(k.nfls as usize).min(FL_MAX)] {
        fl.add(0, u64::from(f.backed + f.reserve) * 4096);
        fl.add(3, round_up(u64::from(f.maxpages) * 4, 0x4000));
        /* the blocks taken from the render pool for on-demand grows and
         * refills, each one grow + 3 pages (freelist::ondemand_bytes) */
        let each = u64::from(super::freelist::ondemand_bytes(f.grow));
        let taken = u64::from(f.pool_kib) * 1024;
        for _ in 0..taken.checked_div(each).unwrap_or(0) {
            fl.add(0, each);
        }
        fl.add(0, taken.checked_rem(each).unwrap_or(taken));
    }
    fl.add(0, u64::from(k.fl_pool_pages) * 4096);
    let mut ctx = DrvTally::default();
    ctx.add_bo(&r.vdm_cs, 4096);
    let mut hw = DrvTally::default();
    let mut sizes = 0u32;
    for s in r.hwrt.iter() {
        // Every block a member holds is counted, built or not: a member whose
        // build was refused part way keeps what it got (hwrt_get), and that
        // is pool memory too (the AM62P, 4c25118c: a 1600x1200 member held
        // only its 8 KiB vheap, which this report used to skip). "Members
        // built" counts the complete ones.
        let blocks = [&s.tpc, &s.vheap, &s.rgnhdr, &s.macrotile, &s.mlist];
        if blocks.iter().all(|b| !b.cpu.is_null()) {
            sizes += 1;
        }
        hw.add_bo(&s.tpc, s.tpc_alloc);
        hw.add_bo(&s.vheap, VHEAP_BYTES);
        hw.add_bo(&s.rgnhdr, s.rgn_alloc);
        hw.add_bo(&s.macrotile, 4096);
        hw.add_bo(&s.mlist, round_up(u64::from(MLIST_BYTES), 0x4000) as u32);
    }
    let kib = st.report(k, "render statics") + fl.report(k, "freelists") + ctx.report(k, "render context");
    let hkib = hw.report(k, "hwrt sets");
    km_log!(k, Inf, "pool owner hwrt sets: {} members built of {}", sizes, HWRT_SETS);
    kib + hkib
}

/// # Safety
/// `k` and `r` are the C driver's, valid and not used by anyone else for the
/// call; `statics` points at 3 words.
#[no_mangle]
pub unsafe extern "C" fn yd_pvr_render_pool_owners(
    k: *mut YdPvrKm,
    r: *const YdPvrRender,
    statics: *const u32,
    nstatics: u32,
) -> u64 {
    // SAFETY: the caller's contract.
    let (k, r, st) = unsafe { (km(k), &*r, core::slice::from_raw_parts(statics, 3)) };
    pool_owners(k, r, [st[0], st[1], st[2]], nstatics)
}

// ---- freelist grows and GPU recoveries, for a run's end ------------------------

/// The firmware's hardware-recovery counter (`RGXFWIF_HWRINFOBUF`,
/// `ui32HwrCounter`): it counts every recovery since the firmware booted.
pub fn hwr_counter(k: &YdPvrKm) -> u32 {
    hrd(k, k.hwrinfobuf_off, HWRINFOBUF_HWR_COUNTER)
}

/// # Safety
/// `k` is the C driver's, valid for the call.
#[no_mangle]
pub unsafe extern "C" fn yd_pvr_render_hwr_counter(k: *const YdPvrKm) -> u32 {
    // SAFETY: the caller's contract.
    hwr_counter(unsafe { &*k })
}

/// The run-end lines of the freelists' grows and the GPU's recoveries:
/// "render freelists: R grow requests, S served, U unserved, K KiB taken on
/// demand; GPU recoveries N (HWR counter C)", then the refills the render
/// pool refused and the firmware's UPDATE_STATS notices by element
/// ([`super::ccb::update_stats`]). `since` is the HWR counter when the render
/// service started.
pub fn grow_report(k: &mut YdPvrKm, since: u32) {
    let kib: u32 = k.fls[..(k.nfls as usize).min(FL_MAX)].iter().map(|f| f.pool_kib).sum();
    let c = hwr_counter(k);
    km_log!(
        k,
        Inf,
        "render freelists: {} grow requests, {} served, {} unserved, {} KiB taken on demand; GPU recoveries {} (HWR counter {})",
        k.fl_grow_reqs,
        k.fl_grows_done,
        k.fl_no_grow,
        kib,
        c.wrapping_sub(since),
        c
    );
    let s = k.fw_stats;
    km_log!(
        k,
        Inf,
        "render freelists: reserve refills refused {} ({} KiB); firmware UPDATE_STATS: partial renders {}, out of memory {}, TA stores {}, 3D stores {}, CDM stores {}, TDM stores {}, other {}",
        k.fl_refills_refused,
        k.fl_refill_refused_kib,
        s[1],
        s[2],
        s[3],
        s[4],
        s[5],
        s[6],
        s[0]
    );
    if k.fwccb_check != 0 {
        km_log!(
            k,
            Inf,
            "render fwccb: slots read empty {} (filled within 2000 us {}, still empty {}); write offset went back {}",
            k.fwccb_empty,
            k.fwccb_filled,
            k.fwccb_empty.wrapping_sub(k.fwccb_filled),
            k.fwccb_wo_back
        );
    }
}

/// # Safety
/// `k` is the C driver's, valid for the call.
#[no_mangle]
pub unsafe extern "C" fn yd_pvr_render_grow_report(k: *mut YdPvrKm, since: u32) {
    // SAFETY: the caller's contract.
    grow_report(unsafe { km(k) }, since)
}

#[cfg(test)]
mod owner_tests {
    use super::*;
    use crate::gpu::pvr::km::YdPvrKmOps;
    use std::boxed::Box;
    use std::cell::RefCell;
    use std::string::String;
    use std::vec::Vec;

    std::thread_local! {
        static LOG: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }
    unsafe extern "C" fn nop_range(_: *mut c_void, _: *const c_void, _: usize) {}
    unsafe extern "C" fn nop_fence(_: *mut c_void) {}
    unsafe extern "C" fn nop_wait(_: *mut c_void, _: u32) {}
    unsafe extern "C" fn log(_: *mut c_void, _: u32, buf: *const u8, len: usize) {
        // SAFETY: the crate passes `len` valid bytes.
        let s = unsafe { core::slice::from_raw_parts(buf, len) };
        LOG.with(|l| l.borrow_mut().push(String::from_utf8_lossy(s).into_owned()));
    }

    fn bo(gpu: u64) -> PvrGpuBo {
        PvrGpuBo { gpu, cpu: 0x1000 as *mut u8, heap_off: 0 }
    }

    /// The driver's owner lines, from the formulas in
    /// docs/notes/pvr-render-pool.md: two global freelists of
    /// the 64 MiB carveout (1536 backing pages, 4096-entry PFN arrays) and the
    /// local one (26 pages, 32 entries), the render context's VDM stream, and
    /// one HWRT member at its minimum sizes (TPC 16, VHEAP 8, region headers
    /// 64, macrotile 4 KiB, MList 16 KiB in the PM heap).
    #[test]
    fn the_driver_owner_lines_follow_the_formulas() {
        let ops = Box::new(YdPvrKmOps {
            ctx: core::ptr::null_mut(),
            flush: nop_range,
            invd: nop_range,
            fence: nop_fence,
            busy_wait_us: nop_wait,
            log,
            wait_irq_us: None,
        });
        // SAFETY: all-zero is the documented state before the first call.
        let (mut k, mut r): (Box<YdPvrKm>, Box<YdPvrRender>) =
            unsafe { (Box::new(core::mem::zeroed()), Box::new(core::mem::zeroed())) };
        k.ops = &*ops;
        for (i, (backed, reserve, max)) in [(512, 1024, 4096), (512, 1024, 4096), (26, 0, 32)].into_iter().enumerate() {
            k.fls[i].backed = backed;
            k.fls[i].reserve = reserve;
            k.fls[i].maxpages = max;
        }
        k.nfls = 3;
        r.vdm_cs = bo(GENERAL_HEAP_BASE);
        let s = &mut r.hwrt[0];
        (s.tpc, s.vheap, s.rgnhdr, s.macrotile) =
            (bo(GENERAL_HEAP_BASE), bo(GENERAL_HEAP_BASE), bo(GENERAL_HEAP_BASE), bo(GENERAL_HEAP_BASE));
        s.mlist = bo(PMMETA_PROTECT_HEAP_BASE);
        (s.tpc_alloc, s.rgn_alloc) = (0x4000, 0x10000);
        LOG.with(|l| l.borrow_mut().clear());
        let kib = pool_owners(&k, &r, [2048 * 1024 + 4096 + 2 * 32768, 4096, 3 * 4096], 8);
        let logs = LOG.with(|l| l.borrow().clone());
        assert_eq!(
            logs,
            [
                "pool owner render statics: 8 blocks, 2132 KiB (general 2116, pds 4, usc 12, pm 0)",
                "pool owner freelists: 6 blocks, 12440 KiB (general 12392, pds 0, usc 0, pm 48)",
                "pool owner render context: 1 blocks, 4 KiB (general 4, pds 0, usc 0, pm 0)",
                "pool owner hwrt sets: 5 blocks, 108 KiB (general 92, pds 0, usc 0, pm 16)",
                "pool owner hwrt sets: 1 members built of 32",
            ]
        );
        assert_eq!(kib, 2132 + 12440 + 4 + 108);
    }

    fn km_with_log(ops: &YdPvrKmOps) -> Box<YdPvrKm> {
        // SAFETY: all-zero is the documented state before the first call.
        let mut k: Box<YdPvrKm> = unsafe { Box::new(core::mem::zeroed()) };
        k.ops = ops;
        LOG.with(|l| l.borrow_mut().clear());
        k
    }

    fn ops() -> Box<YdPvrKmOps> {
        Box::new(YdPvrKmOps {
            ctx: core::ptr::null_mut(),
            flush: nop_range,
            invd: nop_range,
            fence: nop_fence,
            busy_wait_us: nop_wait,
            log,
            wait_irq_us: None,
        })
    }

    /// The knob's lists at glmark2's close (gate 3's prediction for the
    /// refill): each global list keeps one grow (256 pages) behind its 512,
    /// list 1 took two refills of 1036 KiB. Every block taken from the render
    /// pool is its own block: 6 + 2 = 8 (gate 3's line counted list 1's two
    /// on-demand blocks as one, "7 blocks, 6320 KiB").
    #[test]
    fn each_block_taken_on_demand_is_its_own_owner_block() {
        let ops = ops();
        let mut k = km_with_log(&ops);
        // SAFETY: all-zero is a valid render state for the report.
        let r: Box<YdPvrRender> = unsafe { Box::new(core::mem::zeroed()) };
        for (i, (backed, reserve, max, grow, kib)) in
            [(768, 0, 4096, 256, 2072), (512, 256, 4096, 256, 0), (26, 0, 32, 0, 0)].into_iter().enumerate()
        {
            let f = &mut k.fls[i];
            (f.backed, f.reserve, f.maxpages, f.grow, f.pool_kib) = (backed, reserve, max, grow, kib);
        }
        k.nfls = 3;
        pool_owners(&k, &r, [0, 0, 0], 0);
        let logs = LOG.with(|l| l.borrow().clone());
        assert_eq!(logs[1], "pool owner freelists: 8 blocks, 8368 KiB (general 8320, pds 0, usc 0, pm 48)");
    }

    /// A member whose build was refused after its vheap was served (the
    /// AM62P, 4c25118c, a 1600x1200 member: tpc refused, vheap 8 KiB served,
    /// rgnhdr, macrotile and mlist refused) holds 8 KiB of the pool. It is
    /// counted in "hwrt sets" and is not a built member. The report used to
    /// skip a member with neither tpc nor rgnhdr, so this was "unaccounted 8
    /// KiB".
    #[test]
    fn a_half_built_hwrt_member_is_counted_and_not_built() {
        let ops = ops();
        let k = km_with_log(&ops);
        // SAFETY: all-zero is a valid render state for the report.
        let mut r: Box<YdPvrRender> = unsafe { Box::new(core::mem::zeroed()) };
        r.hwrt[0].vheap = bo(GENERAL_HEAP_BASE);
        pool_owners(&k, &r, [0, 0, 0], 0);
        let logs = LOG.with(|l| l.borrow().clone());
        assert_eq!(
            logs[3..5],
            [
                "pool owner hwrt sets: 1 blocks, 8 KiB (general 8, pds 0, usc 0, pm 0)",
                "pool owner hwrt sets: 0 members built of 32",
            ]
        );
    }

    /// The run-end lines: the existing one unchanged, then the refused
    /// refills and the firmware's notices by element.
    #[test]
    fn the_grow_report_says_refills_and_notices() {
        let ops = ops();
        let mut k = km_with_log(&ops);
        let mut hib = std::vec![0u8; HWRINFOBUF_HWR_COUNTER + 4];
        hib[HWRINFOBUF_HWR_COUNTER] = 3;
        k.cpu = hib.as_mut_ptr();
        k.size = hib.len() as u64;
        k.fw_config_off = u32::MAX; // heap offsets map 1:1 to the buffer
        (k.fl_grow_reqs, k.fl_grows_done, k.fl_no_grow) = (3, 2, 1);
        k.fls[0].pool_kib = 2072;
        k.nfls = 1;
        (k.fl_refills_refused, k.fl_refill_refused_kib) = (1, 1036);
        k.fw_stats = [1, 0, 2, 0, 0, 0, 0];
        grow_report(&mut k, 1);
        let logs = LOG.with(|l| l.borrow().clone());
        assert_eq!(
            logs,
            [
                "render freelists: 3 grow requests, 2 served, 1 unserved, 2072 KiB taken on demand; GPU recoveries 2 (HWR counter 3)",
                "render freelists: reserve refills refused 1 (1036 KiB); firmware UPDATE_STATS: partial renders 0, out of memory 2, TA stores 0, 3D stores 0, CDM stores 0, TDM stores 0, other 1",
            ]
        );
    }
}

#[cfg(test)]
mod wait_tests {
    //! [`wait_for`] on a simulated clock: the mock's `busy_wait_us` advances
    //! time and writes the fence to the fragment UFO once the "GPU" has
    //! finished, so a test reads how long the wait spun past the completion.
    use super::*;
    use crate::gpu::pvr::km::YdPvrKmOps;
    use std::cell::{Cell, RefCell};

    /// Carveout offsets of the objects the wait reads (all in the firmware
    /// heap's main region: `fw_config_off` is past the buffer, so heap
    /// offsets map 1:1). The FWCCB control block stays zero (nothing
    /// pending), and so does the HWR counter.
    const FWCCB_CTL: u32 = 0x100;
    const FUFO: u32 = 0x200;
    /// The geometry UFO slots (GEOM_UFO_SLOTS words).
    const GUFO: u32 = 0x300;
    const HWRINFO: u32 = 0x1000;
    /// The fragment client CCB (empty), which the knob-on 10 s stop reads.
    const FCCCB: u32 = 0x2000;
    const CARVEOUT_WORDS: usize = (FCCCB + CCCB_SIZE) as usize / 4;
    /// The kick-times clock at the start of a rig (us).
    const T0: u64 = 1_000_000;

    struct Sim {
        /// Microseconds of busy wait so far.
        now_us: Cell<u64>,
        /// When the fence is written (None: never).
        done_at_us: Option<u64>,
        /// When the geometry fence is written (None: never).
        geom_at_us: Cell<Option<u64>>,
        fence: u32,
        ufo: *mut u32,
        gufo: *mut u32,
        steps: RefCell<Vec<u32>>,
        /// The rig's register block.
        regs: usize,
        /// The simulated time (us) of each write of the KCCB doorbell
        /// register through the recording bus: a re-ring, or a post's ring.
        rings: RefCell<Vec<u64>>,
        lines: RefCell<Vec<String>>,
        /// Write the fence to the fragment UFO when a line is said: the kick
        /// completes while the console prints (115200 baud on the AM62P).
        complete_on_log: Cell<bool>,
        /// The fake interrupt of `wait_irq_us` ([`Rig::irq`]): None, the
        /// hook answers -EAGAIN (not on yet); Some(p), an interrupt every
        /// p us of the sleep (stale ones, or another kick's) besides the
        /// one at the completion; Some(0), every sleep answers 0 at once.
        irq_every_us: Cell<Option<u32>>,
        /// The `us` of each `wait_irq_us` call, and the microseconds each
        /// sleep said it slept.
        irq_calls: RefCell<Vec<(u32, i32)>>,
    }

    unsafe extern "C" fn nop_range(_: *mut c_void, _: *const c_void, _: usize) {}
    unsafe extern "C" fn nop(_: *mut c_void) {}
    unsafe extern "C" fn busy_wait(ctx: *mut c_void, us: u32) {
        // SAFETY: ctx is the test's Sim.
        let s = unsafe { &*(ctx as *const Sim) };
        s.steps.borrow_mut().push(us);
        advance(s, us);
    }
    /// The fake `wait_irq_us`: a sleep that ends at the completion, at the
    /// next of the periodic interrupts, or after `us`.
    unsafe extern "C" fn wait_irq(ctx: *mut c_void, us: u32) -> i32 {
        // SAFETY: ctx is the test's Sim.
        let s = unsafe { &*(ctx as *const Sim) };
        let rc = match (us, s.irq_every_us.get()) {
            (0, _) => 0,
            (_, None) => -errno::EAGAIN,
            (_, Some(0)) => 0,
            (_, Some(p)) => {
                let now = s.now_us.get();
                let mut end = now + u64::from(us);
                end = end.min((now / u64::from(p) + 1) * u64::from(p));
                if let Some(t) = s.done_at_us.filter(|&t| t > now) {
                    end = end.min(t);
                }
                let slept = (end - now) as u32;
                advance(s, slept);
                slept as i32
            }
        };
        s.irq_calls.borrow_mut().push((us, rc));
        rc
    }
    /// `us` of simulated time: the "GPU" writes what is due by then.
    fn advance(s: &Sim, us: u32) {
        s.now_us.set(s.now_us.get() + u64::from(us));
        // The kick-times clock reads the same simulated time, from T0 (a
        // stamp of 0 means "not yet").
        super::kick_times::test_clock::set(T0 + s.now_us.get());
        if s.geom_at_us.get().is_some_and(|t| s.now_us.get() >= t) {
            // SAFETY: the fence's geometry UFO slot of the test's carveout.
            unsafe { s.gufo.add(geom_ufo_slot(s.fence) as usize).write_volatile(s.fence) };
        }
        if s.done_at_us.is_some_and(|t| s.now_us.get() >= t) {
            // SAFETY: the UFO word of the test's carveout.
            unsafe { s.ufo.write_volatile(s.fence) };
        }
    }
    unsafe extern "C" fn log(ctx: *mut c_void, _: u32, b: *const u8, n: usize) {
        // SAFETY: ctx is the test's Sim; b is valid for n bytes.
        let s = unsafe { &*(ctx as *const Sim) };
        let t = String::from_utf8_lossy(unsafe { core::slice::from_raw_parts(b, n) }).into_owned();
        s.lines.borrow_mut().push(t);
        if s.complete_on_log.get() {
            // SAFETY: the UFO word of the test's carveout.
            unsafe { s.ufo.write_volatile(s.fence) };
        }
    }

    /// A recording register bus ([`Rig::record_rings`]): nothing is behind
    /// it but the doorbell's record.
    unsafe extern "C" fn bus_read(_: *mut c_void, _: usize) -> u32 {
        0
    }
    unsafe extern "C" fn bus_write(ctx: *mut c_void, addr: usize, _: u32) {
        // SAFETY: ctx is the test's Sim.
        let s = unsafe { &*(ctx as *const Sim) };
        if addr == s.regs + CR_MTS_SCHEDULE as usize {
            s.rings.borrow_mut().push(s.now_us.get());
        }
    }
    unsafe extern "C" fn bus_barrier(_: *mut c_void, _: usize) {}

    struct Rig {
        mem: Vec<u32>,
        sim: Box<Sim>,
        /// Kept alive for `k.ops`.
        _ops: Box<YdPvrKmOps>,
        /// Kept alive for `k.bus` ([`Rig::record_rings`]).
        bus: Box<super::super::rgxlayer::YdPvrBus>,
        /// The register block `k.regs` points at: the doorbell register
        /// is written by a re-ring and by a re-post.
        _regs: Vec<u32>,
        k: Box<YdPvrKm>,
        r: Box<YdPvrRender>,
    }

    /// A wait on `fence`, the "GPU" writing it after `done_at_us` of busy
    /// wait (None: never); the UFO starts at `ufo0`.
    fn rig(fence: u32, ufo0: u32, done_at_us: Option<u64>) -> Rig {
        let mut mem = vec![0u32; CARVEOUT_WORDS];
        mem[FUFO as usize / 4] = ufo0;
        let cpu = mem.as_mut_ptr() as *mut u8;
        let mut regs = vec![0u32; 0x400];
        let sim = Box::new(Sim {
            now_us: Cell::new(0),
            done_at_us,
            geom_at_us: Cell::new(None),
            fence,
            ufo: cpu.wrapping_add(FUFO as usize) as *mut u32,
            gufo: cpu.wrapping_add(GUFO as usize) as *mut u32,
            steps: RefCell::new(Vec::new()),
            regs: regs.as_mut_ptr() as usize,
            rings: RefCell::new(Vec::new()),
            lines: RefCell::new(Vec::new()),
            complete_on_log: Cell::new(false),
            irq_every_us: Cell::new(None),
            irq_calls: RefCell::new(Vec::new()),
        });
        let bus = Box::new(super::super::rgxlayer::YdPvrBus {
            ctx: &*sim as *const Sim as *mut c_void,
            read32: bus_read,
            write32: bus_write,
            barrier: bus_barrier,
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
        // SAFETY: both are repr(C) structs of integers, raw pointers and
        // arrays of them; all-zero is a valid value of each.
        let mut k: Box<YdPvrKm> = Box::new(unsafe { core::mem::zeroed() });
        let mut r: Box<YdPvrRender> = Box::new(unsafe { core::mem::zeroed() });
        k.cpu = cpu;
        k.size = (CARVEOUT_WORDS * 4) as u64;
        k.ops = &*ops;
        k.regs = sim.regs;
        k.fw_main_size = (CARVEOUT_WORDS * 4) as u32;
        k.fw_config_off = u32::MAX;
        k.fwccb_ctl_off = FWCCB_CTL;
        k.fwccb_cmds_off = FWCCB_CTL + 0x40;
        k.hwrinfobuf_off = HWRINFO;
        r.inited = 1;
        r.fcccb_off = FCCCB;
        r.fufo_off = FUFO;
        r.gufo_off = GUFO;
        super::kick_times::test_clock::set(T0);
        // The first stall's register dump reads MMIO, which a host test
        // has not got: mark it done, so a timeout only logs.
        r.stall_dumped = 1;
        Rig { mem, sim, _ops: ops, bus, _regs: regs, k, r }
    }

    impl Rig {
        fn wait(&mut self, timeout_ms: u32) -> i32 {
            let fence = self.sim.fence;
            wait_for(&mut self.k, &mut self.r, fence, timeout_ms, "test")
        }
        /// A wait with the interrupt sleep on (`pvr-irq-wait`, whatever the
        /// build's), the fake interrupt `every_us` ([`Sim::irq_every_us`])
        /// behind the ops hook, and the build's knobs.
        fn wait_irq(&mut self, timeout_ms: u32, every_us: Option<u32>) -> i32 {
            self.sim.irq_every_us.set(every_us);
            let mut ops = Box::new(YdPvrKmOps { wait_irq_us: Some(wait_irq), ..*self._ops });
            core::mem::swap(&mut self._ops, &mut ops);
            self.k.ops = &*self._ops;
            let fence = self.sim.fence;
            wait_for_knobs(&mut self.k, &mut self.r, fence, timeout_ms, "test", "test", &WAIT_KNOBS, true)
        }
        fn waited_us(&self) -> u64 {
            self.sim.now_us.get()
        }
        /// From here the doorbell's writes are recorded (`sim.rings`)
        /// instead of stored, and the KCCB a re-post writes is in place.
        fn record_rings(&mut self) {
            self.k.regs = self.sim.regs;
            self.k.bus = &*self.bus;
            (self.k.kccb_ctl_off, self.k.kccb_cmds_off, self.k.kccb_rtn_off) = (0x400, 0x500, 0x800);
        }
        fn ufo(&self) -> u32 {
            self.mem[FUFO as usize / 4]
        }
        fn log(&self) -> String {
            self.sim.lines.borrow().join("\n")
        }
    }

    #[test]
    fn a_wait_ends_on_the_first_poll_step_after_the_fence_moved() {
        // The GPU finishes 1,130 us into the wait.
        let mut t = rig(7, 6, Some(1130));
        assert_eq!(t.wait(100), 0, "log:\n{}", t.log());
        assert_eq!(t.ufo(), 7);
        // Every step is WAIT_POLL_US, and the wait stops on the first step
        // that ends at or after the completion.
        assert!(t.sim.steps.borrow().iter().all(|&s| s == WAIT_POLL_US), "steps {:?}", t.sim.steps.borrow());
        assert_eq!(t.waited_us(), 1130u64.div_ceil(u64::from(WAIT_POLL_US)) * u64::from(WAIT_POLL_US));
        // Each arm's number, so the two arms are told apart: the 1 ms read
        // rounds 1,130 us up to 2,000 (glmark2's 2,016-2,017 us swaps on
        // the AM62P, 2026-10-03), the 20 us read to 1,140.
        #[cfg(feature = "pvr-fine-wait")]
        assert_eq!(t.waited_us(), 1140);
        #[cfg(not(feature = "pvr-fine-wait"))]
        assert_eq!(t.waited_us(), 2000);
        assert!(t.log().is_empty(), "a clean wait logs nothing: {}", t.log());
    }

    #[test]
    fn the_20_ms_repost_line_names_the_site_and_the_last_posted_fence() {
        // A fence that moves at 30 ms: the wait re-posts once at 20 ms.
        let mut t = rig(7, 6, Some(30_000));
        // The re-post writes a KCCB slot and rings the doorbell register.
        let mut regs = vec![0u32; 0x400];
        t.k.regs = regs.as_mut_ptr() as usize;
        (t.k.kccb_ctl_off, t.k.kccb_cmds_off, t.k.kccb_rtn_off) = (0x400, 0x500, 0x800);
        t.r.cfg.wait_repost = 1;
        t.r.last_kick_n = 1;
        t.r.seq = 9;
        let fence = t.sim.fence;
        assert_eq!(wait_for_at(&mut t.k, &mut t.r, fence, 100, "frame fence", "swap"), 0, "log:\n{}", t.log());
        assert_eq!(t.r.reposts, 1);
        // 20 ms, the literal, in every build without `pvr-repost-early`.
        #[cfg(not(feature = "pvr-repost-early"))]
        assert_eq!(WAIT_REPOST_MS, 20);
        let want = format!(
            "render: fence 7 (frame fence) not moved at {WAIT_REPOST_MS} ms, re-posted 1 kick(s) (1 so far) site=swap last_posted=9"
        );
        assert!(t.log().lines().any(|l| l == want), "log:\n{}", t.log());
        // `wait_for` keeps its caller's label as the site.
        let mut u = rig(7, 6, Some(30_000));
        u.k.regs = regs.as_mut_ptr() as usize;
        (u.k.kccb_ctl_off, u.k.kccb_cmds_off, u.k.kccb_rtn_off) = (0x400, 0x500, 0x800);
        u.r.cfg.wait_repost = 1;
        u.r.last_kick_n = 1;
        u.r.seq = 8;
        assert_eq!(u.wait(100), 0);
        let want = format!(
            "render: fence 7 (test) not moved at {WAIT_REPOST_MS} ms, re-posted 1 kick(s) (1 so far) site=test last_posted=8"
        );
        assert!(u.log().lines().any(|l| l == want), "log:\n{}", u.log());
    }

    /// The doorbell's writes of a wait that ends 30 ms in: without
    /// `pvr-rering-every-ms` none with wait_rering off and one at 7, 15 and
    /// 23 ms with it on; with the feature one at every millisecond from the
    /// first, whatever wait_rering says.
    #[test]
    fn a_wait_rerings_every_8th_ms_under_wait_rering_or_every_ms_with_the_feature() {
        for rering in [0, 1] {
            let mut t = rig(7, 6, Some(30_000));
            t.record_rings();
            t.r.cfg.wait_rering = rering;
            assert_eq!(t.wait(100), 0, "log:\n{}", t.log());
            assert_eq!(t.waited_us(), 30_000);
            let want: Vec<u64> = if cfg!(feature = "pvr-rering-every-ms") {
                (1..30).map(|ms| ms * 1000).collect()
            } else if rering != 0 {
                vec![7000, 15_000, 23_000]
            } else {
                Vec::new()
            };
            assert_eq!(*t.sim.rings.borrow(), want, "wait_rering={rering}");
            assert!(t.log().is_empty(), "a re-ring logs nothing: {}", t.log());
        }
        // A wait that ends inside its first millisecond rings nothing.
        let mut t = rig(7, 6, Some(900));
        t.record_rings();
        assert_eq!(t.wait(100), 0);
        assert!(t.sim.rings.borrow().is_empty(), "rings {:?}", t.sim.rings.borrow());
    }

    /// The re-post is once a wait, at WAIT_REPOST_MS: 20 ms, or with
    /// `pvr-repost-early` the build's value (2 when it names none). Its
    /// kicks ring the doorbell at that millisecond; a wait that ends before
    /// it re-posts nothing, and wait_repost off re-posts nothing at all.
    #[test]
    fn the_repost_is_once_at_wait_repost_ms() {
        let at = u64::from(WAIT_REPOST_MS) * 1000;
        #[cfg(feature = "pvr-repost-early")]
        assert_eq!(WAIT_REPOST_MS, option_env!("YAKOGL_PVR_REPOST_MS").map_or(2, |s| s.parse().unwrap()));
        let run = |repost: u32, done_ms: u64| {
            let mut t = rig(7, 6, Some(done_ms * 1000));
            t.record_rings();
            t.r.cfg.wait_repost = repost;
            t.r.last_kick_n = 2;
            assert_eq!(t.wait(100), 0, "log:\n{}", t.log());
            // The rings other than the every-millisecond re-rings: the posts'.
            let mut posts = t.sim.rings.borrow().clone();
            if cfg!(feature = "pvr-rering-every-ms") {
                for ms in 1..done_ms {
                    let i = posts.iter().position(|&us| us == ms * 1000).expect("a re-ring every ms");
                    posts.remove(i);
                }
            }
            (t.r.reposts, posts, t.log())
        };
        let (n, posts, log) = run(1, 30);
        assert_eq!(n, 1);
        assert_eq!(posts, [at; 2], "log:\n{log}");
        assert_eq!(log.lines().filter(|l| l.contains("re-posted 2 kick(s) (1 so far)")).count(), 1, "log:\n{log}");
        assert!(log.contains(&format!("not moved at {WAIT_REPOST_MS} ms")), "log:\n{log}");
        // The fence moves in the millisecond before: no re-post.
        let (n, posts, log) = run(1, u64::from(WAIT_REPOST_MS) - 1);
        assert_eq!((n, posts.len()), (0, 0), "log:\n{log}");
        assert!(log.is_empty(), "log:\n{log}");
        // The run-time switch still decides.
        let (n, posts, _) = run(0, 30);
        assert_eq!((n, posts.len()), (0, 0));
    }

    /// One wait under `knobs` and the two run-time switches, whose fence
    /// moves `done_ms` in: the microseconds of the doorbell's writes, the
    /// re-post count and the log. (Not the build's knobs: the same in every
    /// feature set.)
    fn wait_under(knobs: WaitKnobs, rering: u32, repost: u32, done_ms: u64) -> (Vec<u64>, u32, String) {
        let mut t = rig(7, 6, Some(done_ms * 1000));
        t.record_rings();
        (t.r.cfg.wait_rering, t.r.cfg.wait_repost) = (rering, repost);
        t.r.last_kick_n = 1;
        let fence = t.sim.fence;
        let rc = wait_for_knobs(&mut t.k, &mut t.r, fence, 100, "test", "test", &knobs, false);
        assert_eq!(rc, 0, "log:\n{}", t.log());
        assert_eq!(t.waited_us(), done_ms * 1000);
        let rings = t.sim.rings.borrow().clone();
        (rings, t.r.reposts, t.log())
    }

    /// The default knobs are the wait as it was before there were any: no
    /// doorbell without the run-time switch, one at 7, 15 and 23 ms with
    /// it, and under wait_repost one re-post at 20 ms.
    #[test]
    fn the_default_wait_knobs_ring_only_under_the_switch_and_repost_at_20_ms() {
        let d = WaitKnobs::DEFAULT;
        assert_eq!((d.rering_ms, d.repost_ms), (0, 20));
        // A build with neither experiment feature nor a value has them.
        #[cfg(not(any(feature = "pvr-rering-every-ms", feature = "pvr-repost-early")))]
        if option_env!("YAKOGL_PVR_WAIT_RERING_MS").is_none() && option_env!("YAKOGL_PVR_WAIT_REPOST_MS").is_none() {
            assert_eq!(WAIT_KNOBS, d);
        }
        let (rings, reposts, log) = wait_under(d, 0, 0, 30);
        assert_eq!((rings.len(), reposts), (0, 0));
        assert!(log.is_empty(), "log:\n{log}");
        let (rings, reposts, log) = wait_under(d, 1, 0, 30);
        assert_eq!((rings, reposts), (vec![7000, 15_000, 23_000], 0));
        assert!(log.is_empty(), "log:\n{log}");
        let (rings, reposts, log) = wait_under(d, 0, 1, 30);
        assert_eq!((rings, reposts), (vec![20_000], 1));
        let want = "render: fence 7 (test) not moved at 20 ms, re-posted 1 kick(s) (1 so far) site=test last_posted=0";
        assert_eq!(log.lines().filter(|l| *l == want).count(), 1, "log:\n{log}");
        // A wait that ends at 20 ms was not re-posted.
        let (rings, reposts, log) = wait_under(d, 0, 1, 20);
        assert_eq!((rings.len(), reposts), (0, 0));
        assert!(log.is_empty(), "log:\n{log}");
    }

    /// A re-ring period rings on its multiples whatever the switch says;
    /// a re-post millisecond moves the one re-post and its line, still
    /// under wait_repost.
    #[test]
    fn non_default_wait_knobs_move_the_rerings_and_the_repost() {
        for switch in [0, 1] {
            let (rings, reposts, log) = wait_under(WaitKnobs { rering_ms: 3, repost_ms: 20 }, switch, 0, 11);
            assert_eq!((rings, reposts), (vec![3000, 6000, 9000], 0), "wait_rering={switch}");
            assert!(log.is_empty(), "a re-ring logs nothing: {log}");
            let (rings, _, _) = wait_under(WaitKnobs { rering_ms: 1, repost_ms: 20 }, switch, 0, 5);
            assert_eq!(rings, [1000, 2000, 3000, 4000], "wait_rering={switch}");
            // A period the wait does not reach rings nothing, the 8 ms of
            // the switch included.
            let (rings, _, _) = wait_under(WaitKnobs { rering_ms: 25, repost_ms: 20 }, switch, 0, 24);
            assert!(rings.is_empty(), "wait_rering={switch}: {rings:?}");
        }
        let early = WaitKnobs { rering_ms: 0, repost_ms: 5 };
        let (rings, reposts, log) = wait_under(early, 0, 1, 30);
        assert_eq!((rings, reposts), (vec![5000], 1));
        let want = "render: fence 7 (test) not moved at 5 ms, re-posted 1 kick(s) (1 so far) site=test last_posted=0";
        assert_eq!(log.lines().filter(|l| *l == want).count(), 1, "log:\n{log}");
        let (rings, reposts, _) = wait_under(early, 0, 1, 5);
        assert_eq!((rings.len(), reposts), (0, 0));
        let (rings, reposts, _) = wait_under(early, 0, 0, 30);
        assert_eq!((rings.len(), reposts), (0, 0), "wait_repost off re-posts nothing");
        // Both: the re-post's doorbell at 4 ms beside the re-ring's.
        let (rings, reposts, _) = wait_under(WaitKnobs { rering_ms: 2, repost_ms: 4 }, 0, 1, 7);
        assert_eq!((rings, reposts), (vec![2000, 4000, 4000, 6000], 1));
    }

    /// The build's knobs follow the two experiment features: every
    /// millisecond under `pvr-rering-every-ms`, the early re-post's own
    /// millisecond under `pvr-repost-early`.
    #[test]
    fn the_builds_wait_knobs_follow_the_experiment_features() {
        if cfg!(feature = "pvr-rering-every-ms") {
            assert_eq!(WAIT_KNOBS.rering_ms, 1);
        }
        assert_eq!(WAIT_KNOBS.repost_ms, WAIT_REPOST_MS);
        let b = WaitKnobs::build;
        assert_eq!(b(None, None, false, None), WaitKnobs::DEFAULT);
        assert_eq!(b(Some("0"), Some("20"), false, None), WaitKnobs::DEFAULT);
        assert_eq!(b(Some("4"), Some("3"), false, None), WaitKnobs { rering_ms: 4, repost_ms: 3 });
        assert_eq!(b(Some("4"), Some("3"), true, Some(2)), WaitKnobs { rering_ms: 1, repost_ms: 2 });
        assert_eq!(b(None, None, true, None), WaitKnobs { rering_ms: 1, repost_ms: 20 });
        assert_eq!(b(Some("1000"), None, false, Some(7)), WaitKnobs { rering_ms: 1000, repost_ms: 7 });
    }

    #[test]
    fn a_fence_already_written_returns_without_waiting() {
        let mut t = rig(7, 9, None);
        assert_eq!(t.wait(100), 0);
        assert_eq!(t.waited_us(), 0);
        assert!(t.sim.steps.borrow().is_empty());
    }

    #[test]
    fn a_fence_that_never_moves_times_out_after_exactly_the_timeout() {
        let mut t = rig(7, 6, None);
        assert_eq!(t.wait(3), -errno::ETIMEDOUT);
        // The bound is the same with either step: the timeout in whole ms.
        assert_eq!(t.waited_us(), 3000);
        assert_eq!(t.sim.steps.borrow().len(), 3000 / WAIT_POLL_US as usize);
        let log = t.log();
        assert!(log.contains("render: fence 7 timeout (ufo=6) waiting on the test"), "log:\n{log}");
    }

    /// With the interrupt sleep (`pvr-irq-wait`) a wake ends the wait at
    /// the completion, not on a poll step, and the first completed wait
    /// says "a kick completed" (`wait_irq_us(0)`) once.
    #[test]
    fn an_irq_wait_ends_at_the_completion_and_then_turns_the_interrupt_on() {
        let mut t = rig(7, 6, Some(1130));
        assert_eq!(t.wait_irq(100, Some(1000)), 0, "log:\n{}", t.log());
        assert_eq!(t.waited_us(), 1130);
        assert!(t.sim.steps.borrow().is_empty(), "no spin: {:?}", t.sim.steps.borrow());
        // A sleep of the first millisecond, one of what is left of the
        // second (ended by the completion), then the "completed" call.
        assert_eq!(*t.sim.irq_calls.borrow(), [(1000, 1000), (1000, 130), (0, 0)]);
        assert!(t.log().is_empty(), "log:\n{}", t.log());
        // A fence already written: no sleep, the "completed" call only.
        let mut t = rig(7, 9, None);
        assert_eq!(t.wait_irq(100, Some(1000)), 0);
        assert_eq!(*t.sim.irq_calls.borrow(), [(0, 0)]);
    }

    /// Interrupts that end every sleep early (every 100 us, or a hook that
    /// answers 0 at once) do not bring the re-post or the timeout early:
    /// the wait counts elapsed time, not passes of its loop. The re-post is
    /// at WAIT_KNOBS' millisecond and the timeout after exactly 30 ms, as
    /// with the poll.
    #[test]
    fn early_irq_wakes_keep_the_repost_and_the_timeout_at_their_elapsed_times() {
        for every in [Some(100), Some(7), Some(0)] {
            let mut t = rig(7, 6, None);
            t.record_rings();
            t.r.cfg.wait_repost = 1;
            t.r.last_kick_n = 1;
            assert_eq!(t.wait_irq(30, every), -errno::ETIMEDOUT, "every {every:?}");
            let calls = t.sim.irq_calls.borrow().clone();
            if every == Some(0) {
                // No time passes in the sleeps: each counts 1 us, a
                // millisecond is 1000 wakes and the clock stands still.
                assert_eq!(calls.len(), 30 * 1000, "every {every:?}");
                assert_eq!(t.waited_us(), 0);
            } else {
                assert_eq!(t.waited_us(), 30_000, "every {every:?}");
                assert!(calls.iter().all(|&(us, slept)| slept > 0 && slept as u32 <= us), "{calls:?}");
            }
            assert!(t.sim.steps.borrow().is_empty(), "no spin: every {every:?}");
            assert_eq!(t.r.reposts, 1, "every {every:?}");
            let posts: Vec<u64> = t.sim.rings.borrow().clone();
            if every != Some(0) && WAIT_KNOBS.rering_ms == 0 {
                assert_eq!(posts, [u64::from(WAIT_KNOBS.repost_ms) * 1000], "every {every:?}");
            }
            let log = t.log();
            assert!(log.contains(&format!("not moved at {} ms", WAIT_KNOBS.repost_ms)), "log:\n{log}");
            assert!(log.contains("render: fence 7 timeout (ufo=6) waiting on the test"), "log:\n{log}");
        }
    }

    /// Before the interrupt is on (the hook answers -EAGAIN) a wait polls
    /// the millisecond as without the knob.
    #[test]
    fn an_irq_wait_before_the_interrupt_is_on_polls() {
        let mut t = rig(7, 6, Some(1130));
        assert_eq!(t.wait_irq(100, None), 0, "log:\n{}", t.log());
        assert!(t.sim.steps.borrow().iter().all(|&s| s == WAIT_POLL_US), "steps {:?}", t.sim.steps.borrow());
        assert_eq!(t.waited_us(), 1130u64.div_ceil(u64::from(WAIT_POLL_US)) * u64::from(WAIT_POLL_US));
        let calls = t.sim.irq_calls.borrow().clone();
        assert_eq!(calls.first(), Some(&(1000, -errno::EAGAIN)));
        assert_eq!(calls.last(), Some(&(0, 0)));
    }

    /// The knob-on stall dump carries the pr_diag section, the knob-off one
    /// no `render: stall: FW assert` / `HWRT` / `c3d` line of it.
    #[test]
    fn the_knob_on_stall_dump_prints_the_pr_diag_section() {
        let mut t = rig(7, 6, None);
        t.r.cfg.partial_render = 1;
        assert_eq!(t.wait(3), -errno::ETIMEDOUT);
        let log = t.log();
        let lines: Vec<&str> = log.lines().collect();
        let at = lines.iter().position(|l| l.starts_with("render: stall: FW assert")).expect(&log);
        assert_eq!(lines[at], "render: stall: FW assert none");
        assert_eq!(lines[at + 1], "render: stall: HWRT unread");
        assert!(lines[at + 2].starts_with("render: stall: c3d: 80 words"), "log:\n{log}");

        let mut off = rig(7, 6, None);
        assert_eq!(off.wait(3), -errno::ETIMEDOUT);
        assert!(!off.log().contains("render: stall:"), "log:\n{}", off.log());
    }

    #[test]
    fn a_wait_before_init_is_refused_without_waiting() {
        let mut t = rig(7, 6, Some(10));
        t.r.inited = 0;
        assert_eq!(t.wait(100), -errno::EINVAL);
        assert_eq!(t.waited_us(), 0);
    }

    /// Put one UPDATE_STATS notice (element `e`) in the FWCCB: slot 0,
    /// written, not yet read.
    fn post_stats(t: &mut Rig, e: u32) {
        let w = |t: &mut Rig, off: u32, v: u32| t.mem[off as usize / 4] = v;
        let cmd = FWCCB_CTL + 0x40;
        w(t, cmd + FWCCB_CMD_TYPE as u32, FWCCB_CMD_UPDATE_STATS);
        w(t, cmd + FWCCB_STATS_ELEMENT as u32, e);
        w(t, cmd + FWCCB_STATS_ADJUST as u32, 1);
        w(t, FWCCB_CTL + CCB_CTL_WRITE_OFFSET as u32, 1);
        w(t, FWCCB_CTL + CCB_CTL_WRAP_MASK as u32, 7);
    }

    /// Freelist 1 at its maximum (the probe's 512 of 512), growing by 256.
    fn list_at_maximum(t: &mut Rig) {
        let f = &mut t.k.fls[0];
        (f.id, f.npages, f.maxpages, f.grow) = (1, 512, 512, 256);
        t.k.nfls = 1;
    }

    /// The probe's case (0efa0642): an out-of-memory notice, no grow
    /// request, the list at its maximum. With the knob the wait returns at
    /// once, by name, instead of spinning to its timeout (the probe's kick
    /// waited 20 s, twice, and the watchdog ended the run).
    #[test]
    fn the_probes_case_ends_the_wait_at_once_with_the_knob() {
        let mut t = rig(7, 6, None);
        list_at_maximum(&mut t);
        post_stats(&mut t, FWCCB_STATS_OUT_OF_MEMORY);
        t.r.cfg.fl_grow_on_demand = 1;
        assert_eq!(t.wait(20000), -errno::ESHUTDOWN, "log:\n{}", t.log());
        assert_eq!(t.waited_us(), 0, "not waited for");
        assert_eq!((t.k.stop_cause, t.k.stop_fl, t.k.stop_fence), (super::super::freelist::STOP_AT_MAXIMUM, 1, 7));
        assert_eq!(
            t.log(),
            "FWCCB: UPDATE_STATS element=2 (out of memory) adjust=1 (seen 1)\n\
             render: stopped: the parameter manager out of memory with its freelist at the maximum (list 1, 0 KiB); \
             no kick is waited for or taken from now on\n\
             render: fence 7 (test) cannot complete: the render service stopped (the parameter manager out of \
             memory with its freelist at the maximum); not waited for"
        );
        // Every later wait returns at once, and says nothing more.
        assert_eq!(t.wait(20000), -errno::ESHUTDOWN);
        assert_eq!(t.sim.lines.borrow().len(), 3);
    }

    /// The same FWCCB without the knob: the stop is the same. The knob-off
    /// default used to wait out its timeout here, and the watchdog ended the
    /// run with no record.
    #[test]
    fn without_the_knob_the_probes_case_ends_the_wait_too() {
        let mut t = rig(7, 6, None);
        list_at_maximum(&mut t);
        post_stats(&mut t, FWCCB_STATS_OUT_OF_MEMORY);
        assert_eq!(t.wait(20000), -errno::ESHUTDOWN, "log:\n{}", t.log());
        assert_eq!(t.waited_us(), 0, "not waited for");
        assert_eq!((t.k.stop_cause, t.k.stop_fl, t.k.fw_stats[2]), (super::super::freelist::STOP_AT_MAXIMUM, 1, 1));
    }

    /// With the knob, a list below its maximum: the notice is a grow's (or
    /// unexplained), not a stop.
    #[test]
    fn an_out_of_memory_notice_with_room_left_is_no_stop() {
        let mut t = rig(7, 6, Some(1000));
        list_at_maximum(&mut t);
        t.k.fls[0].maxpages = 4096;
        post_stats(&mut t, FWCCB_STATS_OUT_OF_MEMORY);
        t.r.cfg.fl_grow_on_demand = 1;
        assert_eq!(t.wait(100), 0, "log:\n{}", t.log());
        assert_eq!(t.k.stop_cause, 0);
    }

    /// The knob-on at-maximum line (ccb::at_maximum_awaits_pr), as
    /// tools/cts/pr-verdict.py reads it.
    const AWAIT_LINE: &str =
        "render: at maximum (list 1, 512 pages), awaiting the firmware's partial render for up to 10 s";

    /// Put UPDATE_STATS notices `es` in FWCCB slots `from..`, publishing them
    /// (write offset `from + es.len()`).
    fn post_stats_from(t: &mut Rig, from: u32, es: &[u32]) {
        for (j, &e) in es.iter().enumerate() {
            let cmd = FWCCB_CTL + 0x40 + (from + j as u32) * FWCCB_CMD_SIZE as u32;
            t.mem[(cmd + FWCCB_CMD_TYPE as u32) as usize / 4] = FWCCB_CMD_UPDATE_STATS;
            t.mem[(cmd + FWCCB_STATS_ELEMENT as u32) as usize / 4] = e;
            t.mem[(cmd + FWCCB_STATS_ADJUST as u32) as usize / 4] = 1;
        }
        t.mem[(FWCCB_CTL + CCB_CTL_WRITE_OFFSET as u32) as usize / 4] = from + es.len() as u32;
        t.mem[(FWCCB_CTL + CCB_CTL_WRAP_MASK as u32) as usize / 4] = 7;
    }

    /// (ii) The probe's case with the partial-render knob on (case 217's
    /// knob-on run, tools/cts/log/2026-11-02-pr-217probe): no stop, one
    /// warning line, and the wait goes on to the fence the firmware completes
    /// after its partial render.
    #[test]
    fn with_the_partial_render_knob_the_probes_case_waits_on() {
        let mut t = rig(7, 6, Some(50_000));
        list_at_maximum(&mut t);
        post_stats(&mut t, FWCCB_STATS_OUT_OF_MEMORY);
        (t.r.cfg.fl_grow_on_demand, t.r.cfg.partial_render) = (1, 1);
        assert_eq!(t.wait(20000), 0, "log:\n{}", t.log());
        assert_eq!(t.k.stop_cause, 0);
        assert!(t.waited_us() >= 50_000, "waited for the fence: {} us", t.waited_us());
        let log = t.log();
        assert_eq!(log.lines().filter(|l| *l == AWAIT_LINE).count(), 1, "log:\n{log}");
        assert!(!log.lines().any(|l| l.starts_with("render: stopped")), "log:\n{log}");
        // a second notice at the same list is not said again
        post_stats_from(&mut t, 1, &[FWCCB_STATS_OUT_OF_MEMORY]);
        fwccb_service_r(&mut t.k, &mut t.r);
        assert_eq!(t.k.stop_cause, 0);
        assert_eq!(t.log().lines().filter(|l| *l == AWAIT_LINE).count(), 1, "log:\n{}", t.log());
    }

    /// (iii) Knob on, no partial render: the existing stop still bounds the
    /// wait, at STOP_WAIT_MS with cause 4 (no timer of its own).
    #[test]
    fn with_the_partial_render_knob_and_no_partial_render_the_10_s_stop_fires() {
        let mut t = rig(7, 6, None);
        list_at_maximum(&mut t);
        post_stats(&mut t, FWCCB_STATS_OUT_OF_MEMORY);
        (t.r.cfg.fl_grow_on_demand, t.r.cfg.partial_render) = (1, 1);
        // the knob-on stop's stall dump reads the PM registers
        let mut regs = vec![0u32; STALL_REGS_WORDS];
        t.k.regs = regs.as_mut_ptr() as usize;
        assert_eq!(t.wait(20000), -errno::ESHUTDOWN, "log:\n{}", t.log());
        assert_eq!(t.waited_us(), u64::from(STOP_WAIT_MS) * 1000);
        assert_eq!(t.k.stop_cause, super::super::freelist::STOP_KICK_TIMEOUT);
        assert_eq!(t.k.stop_cause, 4);
        let log = t.log();
        let lines: Vec<&str> = log.lines().collect();
        assert_eq!(lines.iter().filter(|l| **l == AWAIT_LINE).count(), 1, "log:\n{log}");
        let at = lines.iter().position(|l| *l == AWAIT_LINE).unwrap();
        let stop = lines.iter().position(|l| l.starts_with("render: stopped: a kick that did not complete")).unwrap();
        assert!(at < stop, "the wait line before the stop:\n{log}");
        // the cause-4 stop prints the pr_diag stall section, once
        assert_eq!(lines.iter().filter(|l| l.starts_with("render: stall: FW assert")).count(), 1, "log:\n{log}");
        assert!(lines.iter().position(|l| l.starts_with("render: stall: FW assert")).unwrap() > stop, "log:\n{log}");
    }

    /// Words of register space the stall dump's PM_CAT line reads (up to
    /// 0x1260 + 8 bytes).
    const STALL_REGS_WORDS: usize = 0x1300 / 4;

    /// The knob-on cause-4 stop prints the full stall dump after its
    /// `render: stopped` line, in the timeout path's order: PM_CAT, the CCB
    /// offsets, the freelist counters, the FW trace tail, then the pr_diag
    /// section.
    #[test]
    fn the_knob_on_cause_4_stop_prints_the_full_stall_dump() {
        let mut t = rig(7, 6, None);
        t.r.cfg.partial_render = 1;
        let mut regs = vec![0u32; STALL_REGS_WORDS];
        regs[0x1248 / 4] = 0xabc0;
        regs[0x0270 / 4] = 0x1234;
        t.k.regs = regs.as_mut_ptr() as usize;
        (t.r.gwo, t.r.fwo, t.r.seq, t.k.fl_no_grow) = (0, 0, 7, 2);
        assert_eq!(t.wait(20000), -errno::ESHUTDOWN, "log:\n{}", t.log());
        assert_eq!(t.k.stop_cause, super::super::freelist::STOP_KICK_TIMEOUT);
        let log = t.log();
        let lines: Vec<&str> = log.lines().collect();
        let at = |p: &str| lines.iter().position(|l| l.starts_with(p)).unwrap_or_else(|| panic!("no {p:?}:\n{log}"));
        let stop = at("render: stopped: a kick that did not complete");
        assert_eq!(stop, 0, "the stop line comes first:\n{log}");
        let pm = at("render: stall: PM_CAT ");
        assert_eq!(
            lines[pm],
            "render: stall: PM_CAT VCE0=0xabc0 TE0=0x0 ALIST0=0x0  PM alloc 0x190=0x0 0x288=0x0  stack 0x270=0x1234 0x280=0x0 0x2c0=0x0"
        );
        let ccb = at("render: stall: geom rd=");
        assert!(lines[ccb].ends_with("seq=7 fl_refusals=2"), "log:\n{log}");
        let fl = at("render: stall: freelist1 ");
        let tr = at("render: stall: FW trace TracePointer=");
        let pr = at("render: stall: FW assert");
        assert!(stop < pm && pm < ccb && ccb < fl && fl < tr && tr < pr, "order:\n{log}");
        // once each
        for p in [
            "render: stall: PM_CAT ",
            "render: stall: geom rd=",
            "render: stall: freelist1 ",
            "render: stall: FW trace ",
        ] {
            assert_eq!(lines.iter().filter(|l| l.starts_with(p)).count(), 1, "{p:?}:\n{log}");
        }
    }

    /// The knob-off cause-4 stop is unchanged: the stop line and the wait's
    /// refusal, and none of the stall dump's lines.
    #[test]
    fn the_knob_off_cause_4_stop_prints_no_stall_dump() {
        let mut t = rig(7, 6, None);
        assert_eq!(t.r.cfg.partial_render, 0);
        let mut regs = vec![0u32; STALL_REGS_WORDS];
        t.k.regs = regs.as_mut_ptr() as usize;
        // the first stall not yet dumped: the stop still dumps nothing
        t.r.stall_dumped = 0;
        assert_eq!(t.wait(20000), -errno::ESHUTDOWN, "log:\n{}", t.log());
        assert_eq!(t.k.stop_cause, super::super::freelist::STOP_KICK_TIMEOUT);
        assert_eq!(
            t.log(),
            "render: stopped: a kick that did not complete in the stop's time (list 0, 0 KiB); no kick is waited for or taken from now on\n\
             render: fence 7 (test) cannot complete: the render service stopped (a kick that did not complete in the stop's time); not waited for"
        );
    }

    /// (iv) Knob on: a partial-render notice after the at-maximum notice
    /// clears the wait, and the fence then completes with no stop.
    #[test]
    fn with_the_partial_render_knob_a_partial_render_clears_the_wait() {
        let mut t = rig(7, 6, Some(5_000));
        list_at_maximum(&mut t);
        post_stats(&mut t, FWCCB_STATS_OUT_OF_MEMORY);
        (t.r.cfg.fl_grow_on_demand, t.r.cfg.partial_render) = (1, 1);
        fwccb_service_r(&mut t.k, &mut t.r);
        let awaiting = 1u32 << super::super::ccb::ATMAX_AWAITING_SHIFT;
        assert_eq!(t.k.atmax_pr & awaiting, awaiting, "armed: log:\n{}", t.log());
        post_stats_from(&mut t, 1, &[FWCCB_STATS_PARTIAL_RENDERS]);
        assert_eq!(t.wait(20000), 0, "log:\n{}", t.log());
        assert_eq!((t.k.stop_cause, t.k.atmax_pr & awaiting), (0, 0), "log:\n{}", t.log());
        assert_eq!(t.k.fw_stats[FWCCB_STATS_PARTIAL_RENDERS as usize], 1);
        let log = t.log();
        assert!(
            log.lines().any(|l| l == "render: partial render after the at-maximum notice (list 1); its wait is over"),
            "log:\n{log}"
        );
        assert_eq!(log.lines().filter(|l| *l == AWAIT_LINE).count(), 1, "log:\n{log}");
    }

    /// (i) The knob off (`partial_render` 0) is the stop as before, with
    /// nothing armed.
    #[test]
    fn without_the_partial_render_knob_the_probes_case_still_stops() {
        let mut t = rig(7, 6, None);
        list_at_maximum(&mut t);
        post_stats(&mut t, FWCCB_STATS_OUT_OF_MEMORY);
        t.r.cfg.fl_grow_on_demand = 1;
        assert_eq!(t.r.cfg.partial_render, 0);
        assert_eq!(t.wait(20000), -errno::ESHUTDOWN, "log:\n{}", t.log());
        assert_eq!(t.waited_us(), 0);
        assert_eq!((t.k.stop_cause, t.k.atmax_pr), (super::super::freelist::STOP_AT_MAXIMUM, 0));
        assert!(!t.log().contains("awaiting"), "log:\n{}", t.log());
    }

    /// The line at a grow request: kicks 7..=10 in flight (fragment done at
    /// 6), geometry done for 7 and 8 (their UFO slots hold 7 and 8), slot 9
    /// still holding an older sequence and slot 10 nothing.
    #[test]
    fn the_grow_context_counts_the_kicks_that_hold_pm_pages() {
        let mut t = rig(10, 6, None);
        const GUFO: u32 = 0x300;
        t.r.gufo_off = GUFO;
        t.r.seq = 10;
        t.k.fl_grow_reqs = 3;
        for (s, v) in [(7u32, 7u32), (8, 8), (9, 8u32.wrapping_sub(16)), (10, 0)] {
            t.mem[(GUFO / 4 + geom_ufo_slot(s)) as usize] = v;
        }
        InFlight::take(&t.k, t.r.seq, t.r.fufo_off, GUFO, t.r.grow_scene).say(&t.k);
        assert_eq!(
            t.log(),
            "render: at grow request 3 (sampled when the batch was first read): last submitted 10, last fragment done 6; 4 kicks in flight: 2 with TA done and 3D pending, 2 with TA pending"
        );
    }

    /// With `pvr-grow-scene`: the application marked its scene when kick 4
    /// was the last submitted, 1.5 s before the request; the line then says
    /// scene 2, 6 kicks since its start (the first 5), 1500 ms. Without a
    /// mark (the test above) the line is the old one.
    #[cfg(feature = "pvr-grow-scene")]
    #[test]
    fn the_grow_line_says_the_scenes_kicks_and_time() {
        let mut t = rig(10, 6, None);
        const GUFO: u32 = 0x300;
        t.r.gufo_off = GUFO;
        t.k.fl_grow_reqs = 3;
        for (s, v) in [(7u32, 7u32), (8, 8), (9, 8u32.wrapping_sub(16)), (10, 0)] {
            t.mem[(GUFO / 4 + geom_ufo_slot(s)) as usize] = v;
        }
        super::kick_times::test_clock::set(1_000_000);
        t.r.seq = 2;
        scene_begin(&mut t.r);
        t.r.seq = 4;
        scene_begin(&mut t.r);
        super::kick_times::test_clock::set(2_500_000);
        t.r.seq = 10;
        InFlight::take(&t.k, t.r.seq, t.r.fufo_off, GUFO, t.r.grow_scene).say(&t.k);
        assert_eq!(
            t.log(),
            "render: at grow request 3 (sampled when the batch was first read): last submitted 10, last fragment done 6; 4 kicks in flight: 2 with TA done and 3D pending, 2 with TA pending; scene 2: 6 kicks since its start (the first 5), 1500 ms"
        );
    }

    /// The sample is taken when the batch is first read, before the grow is
    /// served and said. In the rig, the kick completes as soon as a line is
    /// said (as the AM62P's console takes tens of ms per batch). Sampled
    /// after the batch, as 157b76e3 did, the line read "0 kicks in flight"
    /// at every request of the board run (fl-kt-glmark2-on-1).
    #[test]
    fn the_grow_line_is_sampled_before_the_batch_is_served() {
        let mut t = rig(10, 6, None);
        const GUFO: u32 = 0x300;
        const KCTL: u32 = 0x400;
        (t.r.gufo_off, t.r.seq) = (GUFO, 10);
        for (s, v) in [(7u32, 7u32), (8, 8)] {
            t.mem[(GUFO / 4 + geom_ufo_slot(s)) as usize] = v;
        }
        // a FREELIST_GROW for list 1 in FWCCB slot 0
        let w = |t: &mut Rig, off: u32, v: u32| t.mem[off as usize / 4] = v;
        let cmd = FWCCB_CTL + 0x40;
        w(&mut t, cmd + FWCCB_CMD_TYPE as u32, FWCCB_CMD_FREELIST_GROW);
        w(&mut t, cmd + FWCCB_FL_GS_ID as u32, 1);
        w(&mut t, FWCCB_CTL + CCB_CTL_WRITE_OFFSET as u32, 1);
        w(&mut t, FWCCB_CTL + CCB_CTL_WRAP_MASK as u32, 7);
        // the KCCB the answer is posted to (one slot), and a register file
        // for the doorbell
        (t.k.kccb_ctl_off, t.k.kccb_cmds_off, t.k.kccb_rtn_off) = (KCTL, KCTL + 0x40, KCTL + 0x200);
        let mut regs = vec![0u32; 0x1000];
        t.k.regs = regs.as_mut_ptr() as usize;
        // list 1: 512 pages listed, its own reserve serves the grow
        let mut arr = vec![0u32; 4096];
        let f = &mut t.k.fls[0];
        (f.id, f.npages, f.maxpages, f.grow, f.backed, f.reserve) = (1, 512, 4096, 256, 512, 1024);
        f.arr = arr.as_mut_ptr();
        f.heap_off = 0x800;
        t.k.nfls = 1;
        t.sim.complete_on_log.set(true);
        fwccb_service_r(&mut t.k, &mut t.r);
        let line = t.sim.lines.borrow().iter().find(|l| l.starts_with("render: at grow request")).cloned();
        assert_eq!(
            line.as_deref(),
            Some("render: at grow request 1 (sampled when the batch was first read): last submitted 10, last fragment done 6; 4 kicks in flight: 2 with TA done and 3D pending, 2 with TA pending"),
            "log:\n{}",
            t.log()
        );
        assert_eq!(t.ufo(), 10, "the kick did complete while the batch was said");
    }

    /// A FWCCB batch of `grows` FREELIST_GROW requests for list 1 (its own
    /// reserve serves them all), with a register file and the last kick's
    /// HWRT data holding known words. Returns the log.
    #[cfg(feature = "pvr-grow-scene")]
    fn runaway_rig(grows: u32) -> String {
        let mut t = rig(10, 6, None);
        const GUFO: u32 = 0x300;
        const KCTL: u32 = 0x400;
        const HRT: u32 = 0x1400;
        (t.r.gufo_off, t.r.seq) = (GUFO, 10);
        let w = |t: &mut Rig, off: u32, v: u32| t.mem[off as usize / 4] = v;
        for i in 0..grows {
            let cmd = FWCCB_CTL + 0x40 + i * FWCCB_CMD_SIZE as u32;
            w(&mut t, cmd + FWCCB_CMD_TYPE as u32, FWCCB_CMD_FREELIST_GROW);
            w(&mut t, cmd + FWCCB_FL_GS_ID as u32, 1);
        }
        w(&mut t, FWCCB_CTL + CCB_CTL_WRITE_OFFSET as u32, grows);
        w(&mut t, FWCCB_CTL + CCB_CTL_WRAP_MASK as u32, 7);
        (t.k.kccb_ctl_off, t.k.kccb_cmds_off, t.k.kccb_rtn_off) = (KCTL, KCTL + 0x40, KCTL + 0x200);
        let mut regs = vec![0u32; 0x2000];
        for (off, v) in [(0x6020u32, 0x85f303u32), (0x6008, 0x11), (0x5028, 0xa1e7), (0x5030, 0xb9c5), (0x0430, 1)] {
            regs[off as usize / 4] = v;
        }
        regs[0x0270 / 4] = 0x1234;
        t.k.regs = regs.as_mut_ptr() as usize;
        // the last kick's HWRT data: state 3, flags 0x9, ALIST 0x40080, MList 0x12
        (t.r.last_hs, t.r.hwrt[1].hrt_off, t.r.dbg_vdm) = (1, HRT, 0x8000_f2c0);
        w(&mut t, HRT + HWRTDATA_STATE as u32, 3);
        w(&mut t, HRT + HWRTDATA_FLAGS as u32, 9);
        w(&mut t, HRT + HWRTDATA_PM_ALIST_STACK_POINTER as u32, 0x40080);
        w(&mut t, HRT + HWRTDATA_PM_MLIST_STACK_POINTER as u32, 0x12);
        let mut arr = vec![0u32; 4096];
        let f = &mut t.k.fls[0];
        (f.id, f.npages, f.maxpages, f.grow, f.backed, f.reserve) = (1, 512, 4096, 256, 512, 1024);
        f.arr = arr.as_mut_ptr();
        f.heap_off = 0x800;
        t.k.nfls = 1;
        fwccb_service_r(&mut t.k, &mut t.r);
        drop(regs);
        t.log()
    }

    /// Two grows served in one batch: the runaway line, with the rig's
    /// registers and HWRT words. Today's code prints no such line.
    #[cfg(feature = "pvr-grow-scene")]
    #[test]
    fn a_batch_of_two_served_grows_dumps_the_runaway_line() {
        let log = runaway_rig(2);
        let line = log.lines().find(|l| l.starts_with("render: runaway batch"));
        assert_eq!(
            line,
            Some("render: runaway batch: 2 grows served in one FWCCB batch; TA_CYCLE=0x85f303 TA_PHASE=0x11 TE_SIG=0xa1e7 VCE=0xb9c5 VDM_CTX_STORE=0x1; PM_CAT VCE0=0x0 TE0=0x0 ALIST0=0x0 PM 0x190=0x0 0x288=0x0 stack 0x270=0x1234 0x280=0x0 0x2c0=0x0; HWRT set 1 (last kick 10): state 3 flags 0x9 alist_sp 0x40080 mlist_sp 0x12; vdm 0x8000f2c0"),
            "log:\n{log}"
        );
    }

    /// One grow in its batch (every clean run's shape): no runaway line.
    #[cfg(feature = "pvr-grow-scene")]
    #[test]
    fn a_batch_of_one_grow_dumps_nothing() {
        let log = runaway_rig(1);
        assert!(log.contains("FREELIST_GROW id=1 -> +256 pages"), "log:\n{log}");
        assert!(!log.contains("runaway batch"), "log:\n{log}");
    }

    /// With the knob, a fence that never moves stops the render service at
    /// STOP_WAIT_MS (10 s), half the board's 20 s alive window, so the run
    /// ends with a GPU_STOP record. fwccb-2's wait ran its full 20 s and
    /// the watchdog fired in the same second, with no record.
    #[test]
    fn with_the_knob_a_still_fence_stops_before_the_watchdog() {
        let mut t = rig(7, 6, None);
        t.r.cfg.fl_grow_on_demand = 1;
        assert_eq!(t.wait(20000), -errno::ESHUTDOWN, "log:\n{}", t.log());
        assert_eq!(t.waited_us(), u64::from(STOP_WAIT_MS) * 1000);
        assert_eq!(t.k.stop_cause, super::super::freelist::STOP_KICK_TIMEOUT);
        assert!(
            t.log().contains("render: stopped: a kick that did not complete in the stop's time (list 0, 0 KiB)"),
            "log:\n{}",
            t.log()
        );
    }

    /// Without the knob the stop is the same: at STOP_WAIT_MS, cause 4. The
    /// knob-off default used to wait its full 20 s, in the same second as the
    /// board's alive window, and the watchdog ended the AM62P's run with no
    /// record (the common set's round 2, 52be99c3).
    #[test]
    fn without_the_knob_a_still_fence_stops_before_the_watchdog_too() {
        let mut t = rig(7, 6, None);
        assert_eq!(t.r.cfg.fl_grow_on_demand, 0);
        assert_eq!(t.wait(20000), -errno::ESHUTDOWN, "log:\n{}", t.log());
        assert_eq!(t.waited_us(), u64::from(STOP_WAIT_MS) * 1000);
        assert_eq!(t.k.stop_cause, super::super::freelist::STOP_KICK_TIMEOUT);
    }

    /// The reproducer's counters, word by word from their fields.
    #[test]
    fn the_fl_counters_are_the_fields_in_order() {
        let mut t = rig(7, 6, None);
        (t.k.fl_grow_reqs, t.k.fl_grows_done, t.k.fl_no_grow) = (9, 3, 6);
        t.k.fw_stats[FWCCB_STATS_OUT_OF_MEMORY as usize] = 11;
        (t.k.fwccb_empty, t.k.fwccb_filled, t.r.reposts, t.k.stop_cause) = (2, 1, 8, 4);
        t.k.fw_stats[FWCCB_STATS_PARTIAL_RENDERS as usize] = 5;
        assert_eq!(fl_counters(&t.k, &t.r), [9, 3, 6, 11, 2, 1, 8, 4, 5]);
        let mut out = [0u32; FL_COUNTERS];
        // SAFETY: the rig's live state; `out` has FL_COUNTERS words.
        unsafe { yd_pvr_render_fl_counters(&*t.k, &*t.r, out.as_mut_ptr()) };
        assert_eq!(out, [9, 3, 6, 11, 2, 1, 8, 4, 5]);
    }

    /// Case 217 at the 512-page cap: the partial-render notice is queued
    /// after the fence completed. The counters alone never see it; one
    /// service call with no kick in flight counts it, without waiting, and a
    /// second finds nothing.
    #[test]
    fn a_partial_render_notice_after_the_fence_is_counted_by_one_service_call() {
        let mut t = rig(7, 6, Some(100));
        t.r.cfg.partial_render = 1;
        assert_eq!(t.wait(100), 0, "log:\n{}", t.log());
        assert_eq!(t.ufo(), 7, "no kick in flight");
        post_stats(&mut t, FWCCB_STATS_PARTIAL_RENDERS);
        assert_eq!(fl_counters(&t.k, &t.r)[8], 0, "queued, not read");
        let waited = t.waited_us();
        // SAFETY: the rig's live state.
        assert_eq!(unsafe { yd_pvr_render_service(&mut *t.k, &mut *t.r) }, 1, "log:\n{}", t.log());
        assert_eq!(fl_counters(&t.k, &t.r)[8], 1);
        assert_eq!(service(&mut t.k, &mut t.r), 0);
        assert_eq!(fl_counters(&t.k, &t.r)[8], 1);
        assert_eq!((t.waited_us(), t.k.stop_cause), (waited, 0));
    }

    /// The service call keeps the wait's rules: nothing is taken before init
    /// or after a stop, and the at-maximum notice stops it as it stops a wait
    /// (knob off).
    #[test]
    fn the_service_call_refuses_and_stops_as_a_wait_does() {
        let mut t = rig(7, 7, None);
        list_at_maximum(&mut t);
        post_stats(&mut t, FWCCB_STATS_OUT_OF_MEMORY);
        t.r.inited = 0;
        assert_eq!(service(&mut t.k, &mut t.r), -errno::EINVAL);
        assert_eq!(t.k.fw_stats[FWCCB_STATS_OUT_OF_MEMORY as usize], 0);
        t.r.inited = 1;
        assert_eq!(service(&mut t.k, &mut t.r), -errno::ESHUTDOWN);
        assert_eq!(t.k.stop_cause, super::super::freelist::STOP_AT_MAXIMUM);
        assert_eq!(t.k.fw_stats[FWCCB_STATS_OUT_OF_MEMORY as usize], 1);
        post_stats_from(&mut t, 1, &[FWCCB_STATS_PARTIAL_RENDERS]);
        assert_eq!(service(&mut t.k, &mut t.r), -errno::ESHUTDOWN);
        assert_eq!(t.k.fw_stats[FWCCB_STATS_PARTIAL_RENDERS as usize], 0, "not read once stopped");
    }

    /// A wait shorter than the stop's time is unchanged: its own timeout.
    #[test]
    fn a_wait_shorter_than_the_stop_times_out_as_before() {
        let mut t = rig(7, 6, None);
        assert_eq!(t.wait(5000), -errno::ETIMEDOUT);
        assert_eq!(t.waited_us(), 5_000_000);
        assert_eq!(t.k.stop_cause, 0);
    }

    /// The C side's YD_PVR_STOP_WAIT_MS (yakogl_drivers.h, which
    /// pvr_render.c's BUILD_ASSERT checks against the alive window) is
    /// STOP_WAIT_MS.
    #[test]
    fn the_headers_stop_wait_is_the_rust_one() {
        let h = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/include/yakogl_drivers.h")).unwrap();
        let v: u32 = h
            .lines()
            .find_map(|l| l.strip_prefix("#define YD_PVR_STOP_WAIT_MS "))
            .and_then(|v| v.trim().parse().ok())
            .expect("YD_PVR_STOP_WAIT_MS in yakogl_drivers.h");
        assert_eq!(v, STOP_WAIT_MS);
    }

    /// A stopped render service takes no kick: the submit returns before it
    /// builds or posts anything.
    #[test]
    fn a_stopped_render_service_takes_no_kick() {
        let mut t = rig(7, 6, None);
        t.k.stop_cause = super::super::freelist::STOP_AT_MAXIMUM;
        // SAFETY: all-zero is a valid kick for a submit that returns first.
        let kick: PvrRenderKick = unsafe { core::mem::zeroed() };
        let mut fence = 0u32;
        assert_eq!(submit(&mut t.k, &mut t.r, &kick, &mut fence), -errno::ESHUTDOWN);
        assert_eq!((t.r.seq, fence), (0, 0));
    }

    // ---- kick times (feature pvr-kick-times) ----------------------------

    use super::kick_times::{self as kt, YdPvrKickUs};
    #[cfg(feature = "pvr-kick-times")]
    use super::kick_times::{KICK_US_GEOM_SEEN, KICK_US_PREV, KICK_US_WAITED};

    fn last(t: &Rig) -> (i32, YdPvrKickUs) {
        let mut o = YdPvrKickUs::default();
        let rc = kt::last_kick_us(&t.r, &mut o);
        (rc, o)
    }

    /// Round `us` up to the poll step: when a wait's read first sees an event.
    #[cfg(feature = "pvr-kick-times")]
    fn seen_at(us: u64) -> u32 {
        us.div_ceil(u64::from(WAIT_POLL_US)) as u32 * WAIT_POLL_US
    }

    #[cfg(not(feature = "pvr-kick-times"))]
    #[test]
    fn without_the_feature_the_reader_answers_not_supported() {
        let mut t = rig(7, 6, Some(1130));
        kt::posted(&t.k, &mut t.r, 7, T0, 0, false);
        assert_eq!(t.wait(100), 0);
        assert_eq!(last(&t).0, -errno::ENOTSUP);
    }

    #[cfg(feature = "pvr-kick-times")]
    #[test]
    fn before_any_kick_completed_the_reader_answers_no_data() {
        let mut t = rig(7, 6, None);
        assert_eq!(last(&t).0, -errno::ENOTSUP, "nothing posted yet: the clock is not started");
        kt::posted(&t.k, &mut t.r, 7, T0, 0, false);
        assert_eq!(last(&t).0, -errno::ENODATA);
    }

    #[cfg(feature = "pvr-kick-times")]
    #[test]
    fn a_waited_kick_is_split_into_geometry_and_fragment_with_error_bars() {
        // Posted at T0 after 100 us in submit (40 of them in the MMU
        // invalidate); the geometry fence lands 400 us in, the fragment fence
        // 1,130 us in, and a wait starts right after the post.
        let mut t = rig(7, 6, Some(1130));
        t.sim.geom_at_us.set(Some(400));
        kt::posted(&t.k, &mut t.r, 7, T0 - 100, 40, true);
        assert_eq!(t.wait(100), 0, "log:\n{}", t.log());
        let (rc, o) = last(&t);
        assert_eq!(rc, 0);
        assert_eq!(o.seq, 7);
        assert_eq!((o.submit_us, o.mmu_us, o.mmu_synced), (100, 40, 1));
        assert_eq!(o.flags, KICK_US_GEOM_SEEN | KICK_US_WAITED, "no earlier kick: no fence-to-fence");
        // Each event is seen by the first read after it, and the error bar
        // is one poll step (the read before it missed).
        assert_eq!(o.kick_geom_us, seen_at(400));
        assert_eq!(o.geom_err_us, WAIT_POLL_US);
        assert_eq!(o.kick_frag_us, seen_at(1130));
        assert_eq!(o.frag_err_us, WAIT_POLL_US);
        assert_eq!(o.wait_us, o.kick_frag_us, "the wait began at the post");
        assert_eq!((o.done, o.lost), (1, 0));
    }

    #[cfg(feature = "pvr-kick-times")]
    #[test]
    fn the_next_kick_reports_fence_to_fence_time() {
        let mut t = rig(7, 6, Some(1130));
        kt::posted(&t.k, &mut t.r, 7, T0, 0, false);
        assert_eq!(t.wait(100), 0);
        let first = last(&t).1.kick_frag_us;
        // Kick 8, posted now; its fence lands 300 us later.
        let posted_at = t.waited_us();
        kt::posted(&t.k, &mut t.r, 8, T0 + posted_at, 0, false);
        let mut t2 = t;
        // The same simulated GPU, now finishing kick 8 (the box stays where
        // k.ops' context points).
        *t2.sim = Sim { done_at_us: Some(posted_at + 300), fence: 8, ..*t2.sim };
        assert_eq!(t2.wait(100), 0, "log:\n{}", t2.log());
        let (rc, o) = last(&t2);
        assert_eq!(rc, 0);
        assert_eq!(o.seq, 8);
        assert_ne!(o.flags & KICK_US_PREV, 0);
        assert_eq!(o.kick_frag_us, seen_at(300));
        assert_eq!(o.frag_frag_us, (posted_at as u32 - first) + o.kick_frag_us);
        assert_eq!(o.flags & KICK_US_GEOM_SEEN, 0, "kick 8's geometry fence was never written");
        assert_eq!(o.done, 2);
    }

    #[cfg(feature = "pvr-kick-times")]
    #[test]
    fn a_kick_nobody_read_while_it_moved_has_the_whole_interval_as_its_error() {
        let mut t = rig(7, 6, None);
        kt::posted(&t.k, &mut t.r, 7, T0, 0, false);
        // The fence lands unobserved; the next read is 5 ms later.
        t.mem[FUFO as usize / 4] = 7;
        kt::test_clock::set(T0 + 5000);
        kt::poll(&t.k, &mut t.r);
        let (rc, o) = last(&t);
        assert_eq!(rc, 0);
        assert_eq!((o.kick_frag_us, o.frag_err_us), (5000, 5000));
        assert_eq!(o.flags & KICK_US_WAITED, 0);
    }

    #[cfg(feature = "pvr-kick-times")]
    #[test]
    fn a_ring_slot_reused_before_its_kick_completed_counts_as_lost() {
        let mut t = rig(7, 0, None);
        for seq in 1..=(kt::KT_RING as u32 + 1) {
            kt::posted(&t.k, &mut t.r, seq, T0, 0, false);
        }
        assert_eq!(t.r.kick_times.lost, 1);
        // Completing the newest completes every older one still tracked, in
        // order, and the last one is the newest.
        t.mem[FUFO as usize / 4] = kt::KT_RING as u32 + 1;
        kt::test_clock::set(T0 + 10);
        kt::poll(&t.k, &mut t.r);
        let (_, o) = last(&t);
        assert_eq!(o.seq, kt::KT_RING as u32 + 1);
        assert_eq!((o.done, o.lost), (kt::KT_RING as u32, 1));
    }

    // ---- the wrap of the 32-bit fence (issue #29208) --------------------------------

    /// A wait orders the fence word by distance: the word at the last kick
    /// before the wrap has not reached kick 1, and the word at kick 1 has
    /// passed the kicks before it.
    #[test]
    fn a_wait_across_the_wrap_ends_at_its_own_fence() {
        let mut t = rig(1, u32::MAX, None);
        assert_eq!(t.wait(100), -errno::ETIMEDOUT, "kick 1 still runs");
        let mut t = rig(1, u32::MAX, Some(3_000));
        assert_eq!(t.wait(100), 0);
        assert!(t.waited_us() >= 3_000, "waited {} us", t.waited_us());
        for passed in [u32::MAX, u32::MAX - 1] {
            let mut t = rig(passed, 1, None);
            assert_eq!((t.wait(100), t.waited_us()), (0, 0), "kick {passed} completed before kick 1");
        }
    }

    /// The grow line's sample and the no-way-on test, whose kick is the one
    /// after the last completed, on both sides of the wrap.
    #[test]
    fn the_kicks_in_flight_are_counted_across_the_wrap() {
        let mut t = rig(1, u32::MAX - 1, None);
        t.r.seq = 2;
        t.mem[GUFO as usize / 4 + geom_ufo_slot(u32::MAX) as usize] = u32::MAX;
        let i = InFlight::take(&t.k, t.r.seq, FUFO, GUFO, t.r.grow_scene);
        assert_eq!((i.inflight, i.ta_done), (3, 1), "kicks u32::MAX, 1 and 2");
        for done in [0, u32::MAX] {
            assert!(stuck_without_3d_pr(1, done, 0), "kick 1 is the oldest in flight after {done}");
        }
        assert!(!stuck_without_3d_pr(1, u32::MAX - 1, 0) && !stuck_without_3d_pr(1, 1, 0));
    }

    /// The partial-render dump's guess, the oldest kick in flight at the
    /// notice, and its wait for that kick.
    #[test]
    fn the_partial_render_dump_waits_for_kick_1_after_the_wrap() {
        let mut t = rig(1, u32::MAX, None);
        (t.r.cfg.partial_render, t.r.seq) = (1, 2);
        t.k.fw_stats[FWCCB_STATS_PARTIAL_RENDERS as usize] = 1;
        pr_dump_poll(&t.k, &mut t.r);
        assert_eq!((t.r.pr_dump.kick, t.r.pr_dump.said), (1, 0), "log:\n{}", t.log());
        t.mem[FUFO as usize / 4] = 1;
        pr_dump_poll(&t.k, &mut t.r);
        assert_eq!((t.r.pr_dump.kick, t.r.pr_dump.said), (1, 1), "log:\n{}", t.log());
    }
}

#[cfg(test)]
mod submit_tests {
    //! The client CCB bytes of [`submit`], knob off and on
    //! (docs/notes/pvr-render-pool.md, "Design: the firmware's partial
    //! render", host tests): with the knob, the fragment CCB of one kick
    //! holds, in this order, FENCE_PR {timeline, seq}, 3D_PR (the 3D
    //! command's size), UPDATE (a word no fence tests), then
    //! FENCE, 3D, UPDATE, and the geometry command's PR fence words are
    //! {timeline, seq - 1}. A kick that stores colour with a zero `frag_pr`
    //! ([`unfilled`]) has the knob-off commands and the timeline's UPDATE.
    //! Without the knob, the bytes are today's (the km
    //! render record unchanged).
    //! Today's code fails the first test: it is the design's known negative.
    use super::*;
    use crate::gpu::pvr::km::YdPvrKmOps;
    use std::cell::RefCell;

    /// Carveout layout (byte offsets; the wait tests' pattern, all objects
    /// in the firmware heap's main region). The rings hold whole kicks, so
    /// a command never wraps during a test.
    const FUFO: u32 = 0x300;
    const MC_SYNC: u32 = 0x310;
    const GUFO: u32 = 0x400;
    const KCTL: u32 = 0x1000;
    const KCMD: u32 = 0x1040; // 8 slots of KCCB commands
    const KRTN: u32 = 0x1600;
    const HWRINFO: u32 = 0x2000;
    const HC0: u32 = 0x3000; // the seeded pair's HWRT data commons and datas
    const HRT0: u32 = 0x3080;
    const HC1: u32 = 0x3180;
    const HRT1: u32 = 0x3200;
    // The pair's partial-render render-target arrays, pre-seeded so the rig
    // never allocates (RTA_MAX_RTS dwords each; regions past all of the above).
    const RTA0V: u32 = 0x3400;
    const RTA0P: u32 = 0x3410;
    const RTA1V: u32 = 0x3500;
    const RTA1P: u32 = 0x3510;
    // A second pair of the same kind, for a size that takes two
    // (`a_size_with_every_member_in_flight_takes_a_second_pair`).
    const HC2: u32 = 0x3600;
    const HRT2: u32 = 0x3680;
    const HC3: u32 = 0x3780;
    const HRT3: u32 = 0x3800;
    const RTA2V: u32 = 0x3a00;
    const RTA2P: u32 = 0x3a10;
    const RTA3V: u32 = 0x3b00;
    const RTA3P: u32 = 0x3b10;
    const GCCCB: u32 = 0x8000;
    const FCCCB: u32 = 0x10000;
    const CARVEOUT_BYTES: usize = 0x40000;
    const KICK_W: u32 = 8;
    const KICK_H: u32 = 8;

    struct Sim {
        lines: RefCell<Vec<String>>,
    }

    unsafe extern "C" fn nop_range(_: *mut c_void, _: *const c_void, _: usize) {}
    unsafe extern "C" fn nop(_: *mut c_void) {}
    unsafe extern "C" fn busy_wait(_: *mut c_void, _: u32) {}
    unsafe extern "C" fn log(ctx: *mut c_void, _: u32, b: *const u8, n: usize) {
        // SAFETY: ctx is the test's Sim; b is valid for n bytes.
        let s = unsafe { &*(ctx as *const Sim) };
        s.lines.borrow_mut().push(String::from_utf8_lossy(unsafe { core::slice::from_raw_parts(b, n) }).into_owned());
    }

    struct Rig {
        mem: Vec<u32>,
        /// The KCCB doorbell registers `k.regs` points at (alive while k is).
        _regs: Vec<u32>,
        sim: Box<Sim>,
        /// Kept alive for `k.ops`.
        _ops: Box<YdPvrKmOps>,
        k: Box<YdPvrKm>,
        r: Box<YdPvrRender>,
    }

    /// A rig with the two rings, the geometry UFO slots and timeline word,
    /// the KCCB, and one 8x8 render-target pair already "built" - enough of
    /// a context for [`submit`] to write a kick, with nothing in flight
    /// (no waits, no re-post, no grow). `partial_render` is the knob.
    fn rig(partial_render: u32) -> Rig {
        let mut mem = vec![0u32; CARVEOUT_BYTES / 4];
        let cpu = mem.as_mut_ptr() as *mut u8;
        let sim = Box::new(Sim { lines: RefCell::new(Vec::new()) });
        let ops = Box::new(YdPvrKmOps {
            ctx: &*sim as *const Sim as *mut c_void,
            flush: nop_range,
            invd: nop_range,
            fence: nop,
            busy_wait_us: busy_wait,
            log,
            wait_irq_us: None,
        });
        // SAFETY: both are repr(C) structs of integers, raw pointers and
        // arrays of them; all-zero is a valid value of each.
        let mut k: Box<YdPvrKm> = Box::new(unsafe { core::mem::zeroed() });
        let mut r: Box<YdPvrRender> = Box::new(unsafe { core::mem::zeroed() });
        let mut regs = vec![0u32; 0x4000];
        k.cpu = cpu;
        k.size = CARVEOUT_BYTES as u64;
        k.ops = &*ops;
        k.fw_main_size = CARVEOUT_BYTES as u32;
        k.fw_config_off = u32::MAX;
        k.fwccb_ctl_off = 0x100;
        k.fwccb_cmds_off = 0x140;
        k.kccb_ctl_off = KCTL;
        k.kccb_cmds_off = KCMD;
        k.kccb_rtn_off = KRTN;
        k.hwrinfobuf_off = HWRINFO;
        k.regs = regs.as_mut_ptr() as usize;
        // The KCCB's wrap mask, eight slots.
        mem[KCTL as usize / 4 + CCB_CTL_WRAP_MASK / 4] = 7;

        r.inited = 1;
        r.cfg.partial_render = partial_render;
        r.gcccb_off = GCCCB;
        r.fcccb_off = FCCCB;
        r.gufo_off = GUFO;
        r.fufo_off = FUFO;
        r.mc_sync_off = MC_SYNC;
        // Two pairs, every member free but built: buffers "allocated" (the
        // rig only needs non-null block handles), HWRT data and RTA arrays
        // at the seeded offsets, nobody in flight (last_seq 0). Kick 1 then
        // builds member 0, kick 2 the pair's second member: every handout
        // walks the build path, which rewrites the HWRT data words at the
        // seeded offsets without allocating. The second pair is taken only
        // by a size whose first pair is all in flight.
        for (m, (hc, hrt, rtav, rtap)) in [
            (0usize, (HC0, HRT0, RTA0V, RTA0P)),
            (1, (HC1, HRT1, RTA1V, RTA1P)),
            (2, (HC2, HRT2, RTA2V, RTA2P)),
            (3, (HC3, HRT3, RTA3V, RTA3P)),
        ] {
            let s = &mut r.hwrt[m];
            (s.used, s.w, s.h, s.samples, s.fw_built) = (0, 0, 0, 0, 1);
            (s.hcmn_off, s.hrt_off) = (hc, hrt);
            (s.rta_valid_off, s.rta_partial_off) = (rtav, rtap);
            s.hrt_fwaddr = k.heap_fwaddr(hrt);
            let bo = |base: u32| PvrGpuBo {
                gpu: GENERAL_HEAP_BASE + u64::from(base),
                cpu: cpu.wrapping_add(base as usize),
                heap_off: base,
            };
            s.tpc = bo(0x20000);
            s.vheap = bo(0x24000);
            s.rgnhdr = bo(0x28000);
            s.macrotile = bo(0x2c000);
            s.mlist = bo(0x30000);
            s.tpc_alloc = 0x4000;
            s.rgn_alloc = 0x10000;
        }
        super::kick_times::test_clock::set(1_000_000);
        Rig { mem, _regs: regs, sim, _ops: ops, k, r }
    }

    /// An 8x8 kick with distinguishable non-zero registers (tag picks the
    /// values, so a command of kick 1 and of kick 2 differ word by word).
    /// Control-register values use only high bits: submit reads meaning out
    /// of the low bits of ISP CTL, PPP CTRL or the command flags (z-buffer
    /// bits, GETVISRESULTS), and a test value must not claim any of them,
    /// nor the scratch flag a filled `frag_pr` adds (bit 19).
    /// One colour attachment with its partial-render state, as the back end
    /// hands out an ordinary frame.
    fn kick(tag: u32) -> PvrRenderKick {
        let mut c = unfilled(tag);
        c.frag_pr.spm_scratch_gpu = GENERAL_HEAP_BASE + 0xA000;
        c.frag_pr.spm_scratch_bytes = 1_920_000;
        c.frag_pr.pbe_word = [[0xB0, 0xB1], [0xB2, 0xB3], [0xB4, 0xB5], [0xB6, 0xB7]];
        c.frag_pr.eot_pds_data = 0xC0;
        c.frag_pr.eot_pds_data_bytes = 44;
        c.frag_pr.pds_pr_bgnd = [0xD0, 0xD1, 0xD2];
        c
    }

    /// `kick(tag)` as a depth-only frame: no colour store, so no
    /// partial-render state (a zero `frag_pr`).
    fn depth_only(tag: u32) -> PvrRenderKick {
        let mut c = unfilled(tag);
        c.frag.pbe_word = [[0; 2]; EOT_MAX_RT];
        c
    }

    /// `kick(tag)` with a zero `frag_pr`: it stores colour and the back end
    /// gave it no partial-render state.
    fn unfilled(tag: u32) -> PvrRenderKick {
        // SAFETY: every field is a plain integer or an array of them.
        let mut c: PvrRenderKick = unsafe { core::mem::zeroed() };
        let o = |x: u32| x * 0x1000 + tag; // heap offsets (u32)
        let v = |x: u32| u64::from(o(x)); // ... as GPU VAs (u64)
        let r = |x: u32| x * 0x10000 + tag; // control-register values (u32)
        (c.width, c.height, c.samples) = (KICK_W, KICK_H, 1);
        c.geom.vdm_ctrl_stream_base = GENERAL_HEAP_BASE + v(0xF0);
        c.geom.ppp_ctrl = r(0x11);
        c.geom.te_psg = r(0x22);
        c.frag.usc_pixel_output_ctrl = r(0x33);
        c.frag.isp_ctl = r(0x44);
        c.frag.event_pixel_pds_data = o(0x50);
        c.frag.pbe_word[0] = [v(0x60), v(0x70)];
        c.frag.num_rt = 1;
        c.frag.pds_bgnd[0] = v(0x80);
        c.frag.isp_scissor_base = v(0x90);
        c.frag.cmd_flags = r(0x91);
        c
    }

    impl Rig {
        /// The commands written into a client CCB so far, as (type, size,
        /// body dwords). The rings never wrapped during a test (the reserve
        /// checks hold in the asserts below).
        fn cmds(&self, ring: u32, woff: u32) -> Vec<(u32, u32, Vec<u32>)> {
            let mut out = Vec::new();
            let mut o = 0u32;
            while o < woff {
                let b = (ring + o) as usize / 4;
                let (ty, size) = (self.mem[b], self.mem[b + 1]);
                out.push((ty, size, self.mem[b + 4..b + 4 + (size / 4) as usize].to_vec()));
                o += 16 + size;
            }
            out
        }
        fn types(&self, ring: u32, woff: u32) -> Vec<u32> {
            self.cmds(ring, woff).into_iter().map(|(ty, _, _)| ty).collect()
        }
        /// The fence's {address, value} of an UPDATE / FENCE / FENCE_PR body.
        fn ufo(body: &[u32]) -> (u32, u32) {
            (body[0], body[1])
        }
        fn log(&self) -> String {
            self.sim.lines.borrow().join("\n")
        }
        /// A carveout dword at a byte offset.
        fn word(&self, at: usize) -> u32 {
            self.mem[at / 4]
        }
        /// The carveout dwords at a byte offset.
        fn words(&self, at: usize, n: usize) -> Vec<u32> {
            self.mem[at / 4..at / 4 + n].to_vec()
        }
    }

    /// The bytes one kick writes into a ring: 16-byte header per command
    /// plus body, [knob off, knob on].
    const GEOM_BYTES: [u32; 2] = [16 + 64 + 16 + 16, 16 + 64 + 16 + 16 + 16 + 16];
    const FRAG_BYTES: [u32; 2] = [16 + 16 + 16 + 320 + 16 + 16, 2 * (16 + 16 + 16 + 320 + 16 + 16)];

    /// With the knob: the fragment CCB gains FENCE_PR (on the geometry
    /// timeline) + 3D_PR + UPDATE (on a word of its own, FUFO_PR_DONE)
    /// before today's trio, and the geometry command carries
    /// {timeline, seq - 1} and a second UPDATE to the timeline. The kicks
    /// store no colour and have no partial-render state: their 3D_PR is a
    /// copy of the 3D command.
    #[test]
    fn with_the_knob_the_pr_trio_comes_first_on_both_ccbs() {
        let mut t = rig(1);
        let gufo_base = t.k.heap_fwaddr(GUFO);
        let timeline = gufo_base + 4 * GEOM_UFO_SLOTS;
        let (mut f1, mut f2) = (0u32, 0u32);
        assert_eq!(submit(&mut t.k, &mut t.r, &depth_only(1), &mut f1), 0, "log:\n{}", t.log());
        assert_eq!(submit(&mut t.k, &mut t.r, &depth_only(2), &mut f2), 0, "log:\n{}", t.log());
        assert_eq!((f1, f2), (1, 2));
        assert_eq!((t.r.gwo, t.r.fwo), (2 * GEOM_BYTES[1], 2 * FRAG_BYTES[1]));

        let g = t.cmds(GCCCB, t.r.gwo);
        let f = t.cmds(FCCCB, t.r.fwo);
        assert_eq!(
            g.iter().map(|c| c.0).collect::<Vec<_>>(),
            [CCB_CMD_TYPE_GEOM, CCB_CMD_TYPE_UPDATE, CCB_CMD_TYPE_UPDATE].repeat(2)
        );
        assert_eq!(
            f.iter().map(|c| c.0).collect::<Vec<_>>(),
            [
                CCB_CMD_TYPE_FENCE_PR,
                CCB_CMD_TYPE_3D_PR,
                CCB_CMD_TYPE_UPDATE,
                CCB_CMD_TYPE_FENCE,
                CCB_CMD_TYPE_3D,
                CCB_CMD_TYPE_UPDATE
            ]
            .repeat(2)
        );

        // Kick 2 (the geometry ring's commands 3..=5, the fragment ring's
        // 6..=11). Its geometry PR fence words are {timeline, 2 - 1}.
        let g2 = &g[3];
        assert_eq!((g2.1, g2.2.len()), (64, 16));
        assert_eq!((g2.2[13], g2.2[14]), (timeline, 1));
        assert_eq!(g2.2[1], t.k.heap_fwaddr(HRT1)); // the member this kick took
        assert_eq!(Rig::ufo(&g[4].2), (gufo_base + geom_ufo_slot(2) * 4, 2));
        assert_eq!(Rig::ufo(&g[5].2), (timeline, 2));

        // The fragment PR trio: FENCE_PR waits at the timeline's value seq,
        // the 3D_PR is the 3D command's own bytes (its size 320), and the
        // UPDATE writes seq to the word after the fragment fence.
        let fp = &f[6];
        assert_eq!((fp.1, fp.2.len()), (16, 4));
        assert_eq!(Rig::ufo(&fp.2), (timeline, 2));
        assert_eq!((f[7].1, f[7].2.len()), (320, 80));
        assert_eq!(f[7].2, f[10].2, "the 3D_PR body is the 3D command's");
        assert!(f[7].2.iter().any(|&w| w != 0), "the copy carries the kick's words");
        assert_eq!(Rig::ufo(&f[8].2), (t.k.heap_fwaddr(FUFO) + FUFO_PR_DONE, 2));
        // And today's trio after it, unchanged: FENCE on the kick's own
        // geometry slot, 3D, UPDATE on the fragment UFO.
        assert_eq!(Rig::ufo(&f[9].2), (gufo_base + geom_ufo_slot(2) * 4, 2));
        assert_eq!(Rig::ufo(&f[11].2), (t.k.heap_fwaddr(FUFO), 2));
    }

    /// What the firmware does with the queued kicks' fences and updates: its
    /// words by address, and the words the partial-render fences test (a
    /// FENCE_PR's and the geometry command's), which no write may lower.
    #[derive(Clone)]
    struct FwWords {
        words: std::collections::BTreeMap<u32, u32>,
        tested: std::collections::BTreeSet<u32>,
    }

    impl FwWords {
        fn get(&self, addr: u32) -> u32 {
            self.words.get(&addr).copied().unwrap_or(0)
        }
        /// An UPDATE command: `Err` when it lowers a tested word.
        fn update(&mut self, body: &[u32]) -> Result<(), String> {
            let (addr, value) = Rig::ufo(body);
            let was = self.words.insert(addr, value).unwrap_or(0);
            if self.tested.contains(&addr) && value < was {
                return Err(format!("the tested word {addr:#x} goes back from {was} to {value}"));
            }
            Ok(())
        }
    }

    type Cmd = (u32, u32, Vec<u32>);

    /// `kicks` queued with the knob on: each kick's commands in the
    /// geometry and in the fragment ring, and the words before any ran.
    fn queued_kicks(kicks: &[PvrRenderKick]) -> (Vec<Vec<Cmd>>, Vec<Vec<Cmd>>, FwWords) {
        let mut t = rig(1);
        let (mut g, mut f) = (Vec::new(), Vec::new());
        let (mut ng, mut nf) = (0, 0);
        for (i, c) in kicks.iter().enumerate() {
            assert_eq!(submit_ok(&mut t, c), i as u32 + 1);
            let (gc, fc) = (t.cmds(GCCCB, t.r.gwo), t.cmds(FCCCB, t.r.fwo));
            g.push(gc[ng..].to_vec());
            f.push(fc[nf..].to_vec());
            (ng, nf) = (gc.len(), fc.len());
        }
        let mut tested = std::collections::BTreeSet::new();
        for c in g.iter().chain(&f).flatten() {
            if c.0 == CCB_CMD_TYPE_GEOM {
                tested.insert(c.2[13]);
            } else if c.0 == CCB_CMD_TYPE_FENCE_PR {
                tested.insert(Rig::ufo(&c.2).0);
            }
        }
        (g, f, FwWords { words: Default::default(), tested })
    }

    /// One kick's geometry: while it runs, its own partial-render fence must
    /// hold (the firmware's special PR check is an equality,
    /// rgx_fwif_sf.h MAIN 79), or an out-of-memory event finds no partial
    /// render to run; then its UPDATEs.
    fn run_geometry(w: &mut FwWords, cmds: &[Cmd]) -> Result<(), String> {
        let geom = &cmds[0].2;
        if w.get(geom[13]) != geom[14] {
            return Err(format!("the geometry's PR fence needs {}, is {}", geom[14], w.get(geom[13])));
        }
        cmds[1..].iter().try_for_each(|c| w.update(&c.2))
    }

    /// One kick's fragment commands: a FENCE_PR passes at its value or above
    /// (MAIN 19), a FENCE at its value (MAIN 17). The UPDATE behind the 3D_PR
    /// runs whether or not a partial render did.
    fn run_fragment(w: &mut FwWords, cmds: &[Cmd]) -> Result<(), String> {
        for c in cmds {
            let (addr, value) = Rig::ufo(&c.2);
            match c.0 {
                CCB_CMD_TYPE_FENCE_PR if w.get(addr) < value => {
                    return Err(format!("FENCE_PR needs {value}, is {}: the queue never moves", w.get(addr)));
                }
                CCB_CMD_TYPE_FENCE if w.get(addr) != value => {
                    return Err(format!("FENCE needs {value}, is {}", w.get(addr)));
                }
                CCB_CMD_TYPE_UPDATE => w.update(&c.2)?,
                _ => {}
            }
        }
        Ok(())
    }

    /// The order of the AM62P stop (tools/cts/log/
    /// 2026-12-30-am62p-gltest-bbe61da5-pr-regress/, "What the dump shows"),
    /// N = 3: the firmware has passed the FENCE_PRs of N - 2 and N - 1, the
    /// geometry of N finishes, then the UPDATEs of the fragments of N - 2 and
    /// N - 1 run. No word a partial-render fence tests goes back, and the
    /// FENCE_PR of N is met. With the UPDATE behind the 3D_PR on the geometry
    /// timeline, as it was, these took it from 3 to 1 and 2, and kick 3
    /// waited for ever.
    #[test]
    fn a_geometry_ahead_of_two_queued_fragments_keeps_its_fence_pr_met() {
        let (g, f, mut w) = queued_kicks(&[kick(1), kick(2), kick(3)]);
        assert_eq!(w.tested.len(), 1, "one timeline");
        let mut errors = Vec::new();
        for k in &g {
            errors.extend(run_geometry(&mut w, k).err());
        }
        for c in f[..2].iter().flatten().filter(|c| c.0 == CCB_CMD_TYPE_UPDATE) {
            errors.extend(w.update(&c.2).err());
        }
        errors.extend(run_fragment(&mut w, &f[2]).err());
        assert!(errors.is_empty(), "{errors:#?}");
    }

    /// The same for every order the two queues allow for four kicks (a
    /// kick's fragments after its geometry): no tested word goes back, no
    /// fence is left unmet, and each geometry's own PR fence holds while it
    /// runs, whichever fragments finish meanwhile. For every mix of kicks
    /// with partial-render state, kicks that store colour without it (no
    /// 3D_PR) and depth-only ones.
    #[test]
    fn no_order_of_the_two_queues_moves_the_timeline_back() {
        fn walk(g: &[Vec<Cmd>], f: &[Vec<Cmd>], w: &FwWords, at: (usize, usize), orders: &mut u32) {
            if at.1 == f.len() {
                *orders += 1;
                return;
            }
            if at.0 < g.len() {
                let mut w = w.clone();
                run_geometry(&mut w, &g[at.0]).unwrap_or_else(|e| panic!("after {at:?} (geometries, fragments): {e}"));
                walk(g, f, &w, (at.0 + 1, at.1), orders);
            }
            if at.1 < at.0 {
                let mut w = w.clone();
                run_fragment(&mut w, &f[at.1]).unwrap_or_else(|e| panic!("after {at:?} (geometries, fragments): {e}"));
                walk(g, f, &w, (at.0, at.1 + 1), orders);
            }
        }
        let kinds = [kick, unfilled, depth_only];
        for mix in 0..81usize {
            let kicks: [PvrRenderKick; 4] =
                core::array::from_fn(|i| kinds[mix / 3usize.pow(i as u32) % 3](i as u32 + 1));
            let (g, f, w) = queued_kicks(&kicks);
            let mut orders = 0;
            walk(&g, &f, &w, (0, 0), &mut orders);
            assert!(orders > 1, "more than one order was tried");
        }
    }

    /// Knob on, a kick that stores colour with a zero `frag_pr`: the
    /// fragment ring is the knob-off one byte for byte (FENCE, 3D, UPDATE:
    /// no FENCE_PR, no 3D_PR, no UPDATE behind it), and so is the geometry
    /// command, its fence words {the kick's UFO slot, 0} included. Only the
    /// UPDATE of the geometry timeline is added. The same for a kick with
    /// several attachments, and for one whose only store is not the first.
    #[test]
    fn a_colour_kick_without_pr_state_queues_the_knob_off_commands_and_the_timeline_update() {
        let mut several = unfilled(1);
        several.frag.num_rt = 3;
        several.frag.pbe_word[1] = [0x61, 0x71];
        several.frag.pbe_word[2] = [0x62, 0x72];
        let mut second = several;
        second.frag.pbe_word[0] = [0; 2];
        for c in [unfilled(1), several, second] {
            let (mut on, mut off) = (rig(1), rig(0));
            submit_ok(&mut on, &c);
            submit_ok(&mut off, &c);
            assert_eq!((on.r.gwo, on.r.fwo), (GEOM_BYTES[1], FRAG_BYTES[0]));
            assert_eq!(on.types(FCCCB, on.r.fwo), [CCB_CMD_TYPE_FENCE, CCB_CMD_TYPE_3D, CCB_CMD_TYPE_UPDATE]);
            let ring = (FCCCB as usize, CCCB_SIZE as usize / 4);
            assert_eq!(on.words(ring.0, ring.1), off.words(ring.0, ring.1), "the fragment ring");
            let (g, h) = (on.cmds(GCCCB, on.r.gwo), off.cmds(GCCCB, off.r.gwo));
            assert_eq!(g[..2], h[..], "GEOM and the UPDATE of the kick's slot");
            let gufo_base = on.k.heap_fwaddr(GUFO);
            assert_eq!((g[0].2[13], g[0].2[14]), (gufo_base + geom_ufo_slot(1) * 4, 0));
            assert_eq!((g.len(), g[2].0), (3, CCB_CMD_TYPE_UPDATE));
            assert_eq!(Rig::ufo(&g[2].2), (gufo_base + 4 * GEOM_UFO_SLOTS, 1));
        }
        // PBE words past `num_rt` go into no command: not a colour store.
        let mut past = depth_only(1);
        past.frag.pbe_word[1] = [0x61, 0x71];
        let mut t = rig(1);
        submit_ok(&mut t, &past);
        assert_eq!(t.r.fwo, FRAG_BYTES[1]);
    }

    /// A kick with partial-render state right behind one without: its fences
    /// are {timeline, 1} and {timeline, 2}, and the timeline holds 1 while
    /// its geometry runs, because the first kick still updates it.
    #[test]
    fn a_filled_kick_after_one_without_pr_state_finds_the_timeline_at_its_value() {
        let (g, f, mut w) = queued_kicks(&[unfilled(1), kick(2)]);
        assert_eq!((f[0].len(), f[1].len()), (3, 6));
        let (timeline, value) = Rig::ufo(&f[1][0].2);
        assert_eq!((f[1][0].0, value), (CCB_CMD_TYPE_FENCE_PR, 2));
        assert_eq!((g[1][0].2[13], g[1][0].2[14]), (timeline, 1));
        assert_eq!(run_geometry(&mut w, &g[0]), Ok(()));
        assert_eq!(w.get(timeline), 1);
        assert_eq!(run_geometry(&mut w, &g[1]), Ok(()));
        assert_eq!(w.get(timeline), 2);
        for k in &f {
            assert_eq!(run_fragment(&mut w, k), Ok(()));
        }
        assert_eq!(w.get(timeline), 2);
    }

    /// The log lines that name a kick without partial-render state.
    fn no_state_lines(t: &Rig) -> Vec<String> {
        t.log().lines().filter(|l| l.contains("has no partial-render state")).map(str::to_string).collect()
    }

    /// The 10 s stop (cause 4) names the kick that did not complete when it
    /// queued no 3D_PR, after the stop line and before the stall dump; the
    /// wait is on a later kick. A kick with a 3D_PR (filled, or depth-only)
    /// is not named, nor is any with the knob off.
    #[test]
    fn the_cause_4_stop_names_a_kick_without_pr_state() {
        let stop_at_2 = |knob: u32, second: PvrRenderKick| {
            let mut t = pr_rig(knob);
            submit_ok(&mut t, &kick(1));
            submit_ok(&mut t, &second);
            submit_ok(&mut t, &unfilled(3));
            complete(&mut t, 1);
            t.sim.lines.borrow_mut().clear();
            assert_eq!(wait_for(&mut t.k, &mut t.r, 3, 20000, "test"), -errno::ESHUTDOWN, "log:\n{}", t.log());
            assert_eq!(t.k.stop_cause, super::super::freelist::STOP_KICK_TIMEOUT);
            t
        };
        let mut several = unfilled(2);
        several.frag.num_rt = 2;
        several.frag.pbe_word[1] = [0x61, 0x71];
        let gave_none = "the back end gave none: its option off, a frame it does not cover, or no scratch";
        for (c, stores, why) in [(unfilled(2), 1, gave_none), (several, 2, "several colour attachments")] {
            let t = stop_at_2(1, c);
            let want = format!(
                "render: kick 2, the oldest that did not complete, has no partial-render state \
                 ({stores} colour store(s); {why}): it queued no 3D_PR"
            );
            assert_eq!(no_state_lines(&t), [want.as_str()]);
            let log = t.log();
            let at = |p: &str| log.lines().position(|l| l.starts_with(p)).unwrap_or_else(|| panic!("no {p:?}:\n{log}"));
            assert!(at("render: stopped: ") < at(&want) && at(&want) < at("render: stall: "), "log:\n{log}");
        }
        for (knob, c) in [(1, kick(2)), (1, depth_only(2)), (0, unfilled(2))] {
            assert_eq!(no_state_lines(&stop_at_2(knob, c)), [""; 0], "knob {knob}");
        }
    }

    // ---- out of memory at the list's maximum, by kick ----

    /// The firmware's RGXFWIF_FREELIST of list 1 in the carveout (zero: no
    /// ready pages, no grow under way).
    const FL1: u32 = 0x34000;
    const WAITS: &str = "render: at maximum (list 1, 512 pages), awaiting the firmware's partial render for up to 10 s";

    /// [`pr_rig`] with list 1 at its maximum (270-f-on.log's 512 of 512).
    fn full_rig(knob: u32) -> Rig {
        let mut t = pr_rig(knob);
        let f = &mut t.k.fls[0];
        (f.id, f.npages, f.maxpages, f.grow, f.heap_off) = (1, 512, 512, 256, FL1);
        t.k.nfls = 1;
        t
    }
    /// The firmware puts one UPDATE_STATS notice behind those it has put.
    fn fw_notice(t: &mut Rig, element: u32) {
        let ctl = t.k.fwccb_ctl_off as usize;
        let wo = t.mem[(ctl + CCB_CTL_WRITE_OFFSET) / 4];
        assert!(wo < 2, "the rig's ring has room for two");
        let cmd = t.k.fwccb_cmds_off as usize + wo as usize * FWCCB_CMD_SIZE;
        t.mem[(cmd + FWCCB_CMD_TYPE) / 4] = FWCCB_CMD_UPDATE_STATS;
        t.mem[(cmd + FWCCB_STATS_ELEMENT) / 4] = element;
        t.mem[(cmd + FWCCB_STATS_ADJUST) / 4] = 1;
        t.mem[(ctl + CCB_CTL_WRITE_OFFSET) / 4] = wo + 1;
        t.mem[(ctl + CCB_CTL_WRAP_MASK) / 4] = 7;
    }
    fn wait_ms(t: &mut Rig, fence: u32, ms: u32) -> i32 {
        wait_for(&mut t.k, &mut t.r, fence, ms, "test")
    }
    fn two_attachments(tag: u32) -> PvrRenderKick {
        let mut c = unfilled(tag);
        c.frag.num_rt = 2;
        c.frag.pbe_word[1] = [0x61, 0x71];
        c
    }
    /// The notice was left to the 10 s stop: no stop now, the line said.
    fn assert_waits(t: &mut Rig, fence: u32, what: &str) {
        assert_eq!(wait_ms(t, fence, 50), -errno::ETIMEDOUT, "{what}: log:\n{}", t.log());
        assert_eq!(t.k.stop_cause, 0, "{what}");
        assert!(t.log().lines().any(|l| l == WAITS), "{what}: log:\n{}", t.log());
    }

    /// 270-f-on.log's kick 2: nothing in flight before it, no 3D_PR, one
    /// out-of-memory notice at the full list. The wait ends at once with
    /// cause 2 and the kick's name, and no partial render is announced. The
    /// same with a kick queued behind it, which cannot free memory first.
    #[test]
    fn a_lone_kick_without_a_3d_pr_at_the_maximum_stops_at_once() {
        for behind in [false, true] {
            let mut t = full_rig(1);
            submit_ok(&mut t, &two_attachments(1));
            complete(&mut t, 1);
            submit_ok(&mut t, &two_attachments(2));
            let last = if behind { submit_ok(&mut t, &kick(3)) } else { 2 };
            t.sim.lines.borrow_mut().clear();
            fw_notice(&mut t, FWCCB_STATS_OUT_OF_MEMORY);
            // one millisecond is enough: the first service stops
            assert_eq!(wait_ms(&mut t, last, 1), -errno::ESHUTDOWN, "log:\n{}", t.log());
            assert_eq!((t.k.stop_cause, t.k.stop_fl), (super::super::freelist::STOP_AT_MAXIMUM, 1));
            assert_eq!(t.k.atmax_pr, 0, "nothing awaited");
            assert_eq!(
                t.log(),
                format!(
                    "FWCCB: UPDATE_STATS element=2 (out of memory) adjust=1 (seen 1)\n\
                     render: stopped: the parameter manager out of memory with its freelist at the maximum \
                     (list 1, 0 KiB); no kick is waited for or taken from now on\n\
                     render: kick 2, the oldest that did not complete, has no partial-render state \
                     (2 colour store(s); several colour attachments): it queued no 3D_PR\n\
                     render: fence {last} (test) cannot complete: the render service stopped (the parameter \
                     manager out of memory with its freelist at the maximum); not waited for"
                )
            );
        }
    }

    /// A kick with a 3D_PR (filled, or depth-only) alone at the maximum
    /// still waits, and completes after its partial render.
    #[test]
    fn a_lone_kick_with_a_3d_pr_at_the_maximum_waits_and_completes() {
        for c in [kick(1), depth_only(1)] {
            let mut t = full_rig(1);
            submit_ok(&mut t, &c);
            fw_notice(&mut t, FWCCB_STATS_OUT_OF_MEMORY);
            assert_waits(&mut t, 1, "a 3D_PR");
            fw_notice(&mut t, FWCCB_STATS_PARTIAL_RENDERS);
            fwccb_service_r(&mut t.k, &mut t.r);
            complete(&mut t, 1);
            assert_eq!(t.k.stop_cause, 0);
            assert!(t.log().contains("render: partial render after the at-maximum notice (list 1)"), "{}", t.log());
            assert!(!t.log().contains("render: stopped"), "{}", t.log());
        }
    }

    /// A kick without a 3D_PR behind an unfinished one: the earlier 3D may
    /// still free memory, so the notice is waited out, also when the earlier
    /// kick completes before the notice is read. The kick then completes, or
    /// the 10 s stop names it as before.
    #[test]
    fn a_kick_without_a_3d_pr_behind_an_unfinished_kick_waits() {
        for (first, done_before_the_read) in
            [(kick(1), false), (kick(1), true), (unfilled(1), false), (unfilled(1), true)]
        {
            let run = || {
                let mut t = full_rig(1);
                // as 1 submitted when list 1 had room: only kick 2 is judged
                t.k.fls[0].npages = 256;
                submit_ok(&mut t, &first);
                t.k.fls[0].npages = 512;
                submit_ok(&mut t, &unfilled(2));
                fw_notice(&mut t, FWCCB_STATS_OUT_OF_MEMORY);
                if done_before_the_read {
                    t.mem[FUFO as usize / 4] = 1;
                }
                assert_waits(&mut t, 2, "behind an unfinished kick");
                t
            };
            let mut t = run();
            complete(&mut t, 2);
            assert!(!t.log().contains("render: stopped"), "{}", t.log());
            let mut t = run();
            t.mem[FUFO as usize / 4] = 1;
            assert_eq!(wait_ms(&mut t, 2, 20000), -errno::ESHUTDOWN);
            assert_eq!(t.k.stop_cause, super::super::freelist::STOP_KICK_TIMEOUT);
            assert!(no_state_lines(&t).iter().any(|l| l.starts_with("render: kick 2, the oldest")), "{}", t.log());
        }
    }

    /// Everything else that leaves the kick a way on, or the notice's kick
    /// in doubt, waits as before.
    #[test]
    fn a_lone_kick_without_a_3d_pr_waits_while_anything_is_in_doubt() {
        type Change = fn(&mut Rig);
        let none: Change = |_| {};
        let cases: [(&str, Change, Change); 6] = [
            ("the firmware holds ready pages", |t| t.mem[(FL1 as usize + FREELIST_READY_PAGES) / 4] = 256, none),
            ("a grow is under way", |t| t.mem[(FL1 as usize + FREELIST_GROW_PENDING) / 4] = 1, none),
            (
                "a second list has room",
                |t| {
                    let f = &mut t.k.fls[1];
                    (f.id, f.npages, f.maxpages, f.grow, f.heap_off) = (2, 512, 4096, 256, FL1 + 0x100);
                    t.k.nfls = 2;
                },
                none,
            ),
            ("the list had room when the kick was posted", |t| t.k.fls[0].npages = 256, |t| t.k.fls[0].npages = 512),
            ("an unread notice may be an earlier kick's", |t| fw_notice(t, FWCCB_STATS_OUT_OF_MEMORY), none),
            ("the geometry has finished", none, |t| {
                t.mem[(GUFO + 4 * geom_ufo_slot(1)) as usize / 4] = 1;
            }),
        ];
        for (what, before, after) in cases {
            let mut t = full_rig(1);
            before(&mut t);
            submit_ok(&mut t, &unfilled(1));
            after(&mut t);
            fw_notice(&mut t, FWCCB_STATS_OUT_OF_MEMORY);
            assert_waits(&mut t, 1, what);
        }
    }

    /// Knob off: the at-maximum stop as it was, for any kick, and no kick is
    /// named or noted.
    #[test]
    fn knob_off_the_at_maximum_stop_names_no_kick() {
        for c in [kick(1), unfilled(1)] {
            let mut t = full_rig(0);
            submit_ok(&mut t, &c);
            assert_eq!(t.r.pr_dump, YdPvrPrDump::default());
            t.sim.lines.borrow_mut().clear();
            fw_notice(&mut t, FWCCB_STATS_OUT_OF_MEMORY);
            assert_eq!(wait_ms(&mut t, 1, 1), -errno::ESHUTDOWN);
            assert_eq!(
                t.log(),
                "FWCCB: UPDATE_STATS element=2 (out of memory) adjust=1 (seen 1)\n\
                 render: stopped: the parameter manager out of memory with its freelist at the maximum \
                 (list 1, 0 KiB); no kick is waited for or taken from now on\n\
                 render: fence 1 (test) cannot complete: the render service stopped (the parameter manager \
                 out of memory with its freelist at the maximum); not waited for"
            );
        }
    }

    /// The submit path says a kick without partial-render state at most once
    /// per boot (the flag is the process's, as for "frag_pr filled"), and
    /// never for another kick or with the knob off.
    #[test]
    fn a_kick_without_pr_state_is_said_at_most_once_at_submit() {
        let mut t = rig(1);
        submit_ok(&mut t, &unfilled(1));
        submit_ok(&mut t, &unfilled(2));
        assert!(NO_3D_PR_LOGGED.load(Ordering::Relaxed));
        let said = no_state_lines(&t);
        assert!(said.len() <= 1, "{said:?}");
        for l in said {
            assert!(l.starts_with("render: kick 1 has no partial-render state (1 colour store(s); "), "{l}");
            assert!(l.ends_with(": no 3D_PR queued (said once)"), "{l}");
        }
        for (knob, c) in [(1, kick(1)), (1, depth_only(1)), (0, unfilled(1))] {
            let mut t = rig(knob);
            submit_ok(&mut t, &c);
            assert_eq!(no_state_lines(&t), [""; 0], "knob {knob}");
        }
    }

    /// Two stores of a multisampled kick may be one attachment and its
    /// sample store: only without multisampling are they two attachments.
    #[test]
    fn the_reason_counts_attachments_only_where_the_words_tell() {
        let words = |stores: usize, aa: u32| {
            let mut dk = [0u32; 80];
            dk[11] = aa;
            // the low word of a pair may be zero
            (0..stores).for_each(|i| dk[30 + i * PBE_STRIDE_DW + 3] = 1);
            dk
        };
        for (stores, aa, several) in
            [(1, 0, false), (1, 2, false), (2, 0, true), (2, 2, false), (3, 2, true), (4, 0, true)]
        {
            let (n, why) = no_pr_state_reason(&words(stores, aa));
            assert_eq!((n, why == "several colour attachments"), (stores, several), "{stores} stores, aa {aa}");
        }
    }

    /// Kicks of one size that have not completed (#42: the levels of a
    /// mipmap chain, one kick each at the chain's one target size). Kicks 1
    /// and 2 build the pair; kick 3 finds both members in flight and takes a
    /// second pair instead of waiting for kick 1, kick 4 builds that pair's
    /// second member; once kick 1 has completed, kick 5 takes its member
    /// again. No wait, nothing handed out busy. With the pair alone (before
    /// HWRT_MEMBERS) kick 3 waited for kick 1, and kick 4 for kick 2.
    #[test]
    fn a_size_with_every_member_in_flight_takes_a_second_pair() {
        let mut t = rig(0);
        let mut f = [0u32; 5];
        for (n, fence) in f.iter_mut().enumerate().take(4) {
            assert_eq!(submit(&mut t.k, &mut t.r, &kick(n as u32 + 1), fence), 0, "log:\n{}", t.log());
        }
        // the fragment UFO: kick 1 done, kicks 2..4 still in flight
        // SAFETY: the UFO word of the rig's carveout, written as the GPU
        // writes it.
        unsafe { (t.k.cpu.wrapping_add(FUFO as usize) as *mut u32).write_volatile(1) };
        assert_eq!(submit(&mut t.k, &mut t.r, &kick(5), &mut f[4]), 0, "log:\n{}", t.log());
        assert_eq!(f, [1, 2, 3, 4, 5]);
        let g = t.cmds(GCCCB, t.r.gwo);
        let members: Vec<u32> = (0..5).map(|n| g[2 * n].2[1]).collect();
        let fa = |o: u32| t.k.heap_fwaddr(o);
        assert_eq!(members, [fa(HRT0), fa(HRT1), fa(HRT2), fa(HRT3), fa(HRT0)], "log:\n{}", t.log());
        assert_eq!(t.r.hwrt_busy_reuse, 0);
        assert!(!t.log().contains("still busy"), "log:\n{}", t.log());
        assert_eq!((t.r.hwrt[0].last_seq, t.r.hwrt[2].last_seq, t.r.hwrt[3].last_seq), (5, 3, 4));
    }

    /// Without the knob: the commands are the ones every board record holds
    /// today - GEOM + one UPDATE per kick, FENCE + 3D + UPDATE per kick -
    /// the old partial-render fence words of the geometry command untouched
    /// (the slot address, value 0), and no FENCE_PR or 3D_PR anywhere.
    #[test]
    fn without_the_knob_the_commands_are_todays() {
        let mut t = rig(0);
        let gufo_base = t.k.heap_fwaddr(GUFO);
        let (mut f1, mut f2) = (0u32, 0u32);
        assert_eq!(submit(&mut t.k, &mut t.r, &kick(1), &mut f1), 0, "log:\n{}", t.log());
        assert_eq!(submit(&mut t.k, &mut t.r, &kick(2), &mut f2), 0, "log:\n{}", t.log());
        assert_eq!((f1, f2), (1, 2));
        assert_eq!((t.r.gwo, t.r.fwo), (2 * GEOM_BYTES[0], 2 * FRAG_BYTES[0]));

        assert_eq!(t.types(GCCCB, t.r.gwo), [CCB_CMD_TYPE_GEOM, CCB_CMD_TYPE_UPDATE].repeat(2));
        assert_eq!(t.types(FCCCB, t.r.fwo), [CCB_CMD_TYPE_FENCE, CCB_CMD_TYPE_3D, CCB_CMD_TYPE_UPDATE].repeat(2));
        let g2 = &t.cmds(GCCCB, t.r.gwo)[2];
        assert_eq!((g2.2[13], g2.2[14]), (gufo_base + geom_ufo_slot(2) * 4, 0));
        assert_eq!(Rig::ufo(&t.cmds(FCCCB, t.r.fwo)[0].2), (gufo_base + geom_ufo_slot(1) * 4, 1));
        assert_eq!(Rig::ufo(&t.cmds(FCCCB, t.r.fwo)[2].2), (t.k.heap_fwaddr(FUFO), 1));
    }

    /// The knob adds the PR commands and their geometry words, and nothing
    /// else: the 3D body, the FENCE and the trailing UPDATE, and every other
    /// geometry word, are byte-identical between knob on and knob off for
    /// the same kick (one without partial-render state; a filled block also
    /// sets the 3D's scratch flag, G3).
    #[test]
    fn the_knob_changes_only_the_pr_commands_and_the_geometry_fence_words() {
        // Both rigs start at seq 0, so the same kick sequence lines up.
        let (mut on, mut off) = (rig(1), rig(0));
        for tag in 1..=2u32 {
            let (mut a, mut b) = (0u32, 0u32);
            assert_eq!(submit(&mut on.k, &mut on.r, &depth_only(tag), &mut a), 0, "log:\n{}", on.log());
            assert_eq!(submit(&mut off.k, &mut off.r, &depth_only(tag), &mut b), 0, "log:\n{}", off.log());
            // GEOM: knob off writes 2 commands per kick, knob on 3.
            let g = on.cmds(GCCCB, on.r.gwo);
            let h = off.cmds(GCCCB, off.r.gwo);
            let (geom_on, geom_off) = (&g[3 * (tag - 1) as usize], &h[2 * (tag - 1) as usize]);
            assert_eq!((geom_on.0, geom_on.1), (geom_off.0, geom_off.1));
            for i in 0..16 {
                if i != 13 && i != 14 {
                    assert_eq!(geom_on.2[i], geom_off.2[i], "GEOM dw{i} of kick {tag}");
                }
            }
            // The fragment ring's ordinary trio (knob on: 6 commands per
            // kick, the trio the last three).
            let f = on.cmds(FCCCB, on.r.fwo);
            let e = off.cmds(FCCCB, off.r.fwo);
            let i_on = 6 * (tag - 1) as usize;
            let i_off = 3 * (tag - 1) as usize;
            for (x, y) in f[i_on + 3..i_on + 6].iter().zip(&e[i_off..i_off + 3]) {
                assert_eq!((x.0, x.1, &x.2), (y.0, y.1, &y.2), "fragment command of kick {tag}");
            }
        }
    }

    /// With the knob, building an HWRT dataset fills its partial-render
    /// accounting (design Part 4): sRTACtl names the two render-target
    /// arrays and ui32MaxRTs, the valid array holds the render target
    /// indices, the counts array is zero for the firmware to count into.
    /// Asserted on both pair members (each kick builds one).
    #[test]
    fn with_the_knob_the_hwrt_data_carries_the_partial_render_accounting() {
        let mut t = rig(1);
        let (mut f1, mut f2) = (0u32, 0u32);
        assert_eq!(submit(&mut t.k, &mut t.r, &kick(1), &mut f1), 0, "log:\n{}", t.log());
        assert_eq!(submit(&mut t.k, &mut t.r, &kick(2), &mut f2), 0, "log:\n{}", t.log());
        for (hrt, rtav, rtap) in [(HRT0, RTA0V, RTA0P), (HRT1, RTA1V, RTA1P)] {
            let ctl = hrt as usize + HWRTDATA_RTA_CTL;
            assert_eq!(t.word(ctl + RTA_CTL_VALID_RENDER_TARGETS), t.k.heap_fwaddr(rtav));
            assert_eq!(t.word(ctl + RTA_CTL_NUM_PARTIAL_RENDERS), t.k.heap_fwaddr(rtap));
            // three: a render-target array's, not the colour attachments
            // (RTA_MAX_RTS); the HWRT data's bytes from before MAX_RT was 4
            assert_eq!(t.word(ctl + RTA_CTL_MAX_RTS), 3);
            // The counters and flags words are the firmware's; the host
            // hands them out zero.
            assert_eq!(t.words(ctl, 4), [0; 4]);
            assert_eq!(t.word(ctl + RTA_CTL_FLAGS), 0);
            assert_eq!(t.words(rtav as usize, RTA_MAX_RTS), [0, 1, 2]);
            assert_eq!(t.words(rtap as usize, RTA_MAX_RTS), [0; RTA_MAX_RTS]);
        }
    }

    /// The 3D command's 80 dwords for `kick(tag)` as [`submit`] has written
    /// them since before the kick carried a `frag_pr` block: the captured
    /// DDK 25.2 layout, field by field (the HWRT data at dword 1, the
    /// registers at 4..=15, the bases at 18..=29, the PBE pairs from 30,
    /// the background words at 70..=75, the flags at 76, execute_count 1).
    fn todays_3d_words(t: &Rig, hrt: u32, c: &PvrRenderKick) -> Vec<u32> {
        let mut dk = vec![0u32; 80];
        let lohi = |dk: &mut Vec<u32>, i: usize, v: u64| {
            dk[i] = v as u32;
            dk[i + 1] = (v >> 32) as u32;
        };
        dk[1] = t.k.heap_fwaddr(hrt);
        dk[4] = c.frag.usc_pixel_output_ctrl;
        dk[12] = c.frag.isp_ctl;
        dk[15] = c.frag.event_pixel_pds_data;
        lohi(&mut dk, 18, c.frag.isp_scissor_base);
        lohi(&mut dk, 30, c.frag.pbe_word[0][0]);
        lohi(&mut dk, 32, c.frag.pbe_word[0][1]);
        lohi(&mut dk, 70, c.frag.pds_bgnd[0]);
        dk[76] = c.frag.cmd_flags;
        dk[79] = 1;
        dk
    }

    /// `kick(1)`, for the tests of its filled `frag_pr` (the shape
    /// bgload-pds hands out for a scratch PR).
    fn filled_frag_pr() -> PvrRenderKick {
        kick(1)
    }

    /// The 3D and (with the knob) the 3D_PR body of a rig's one kick.
    fn threed_bodies(t: &Rig) -> (Vec<u32>, Option<Vec<u32>>) {
        let f = t.cmds(FCCCB, t.r.fwo);
        let body = |ty: u32| {
            f.iter().find(|c| c.0 == ty).map(|c| {
                assert_eq!(c.1, 320, "command type {ty:#x}");
                c.2.clone()
            })
        };
        (body(CCB_CMD_TYPE_3D).expect("a 3D command"), body(CCB_CMD_TYPE_3D_PR))
    }

    /// G1 (kick-abi): a kick whose `frag_pr` block is zero writes today's 3D
    /// command words, knob off and on. With the knob it queues no 3D_PR when
    /// it stores colour, and one with the 3D's words when it stores none.
    /// Without the knob a filled block changes no command byte either. With
    /// the knob a filled block builds the 3D_PR (G3).
    #[test]
    fn g1_a_zeroed_frag_pr_leaves_the_3d_words_as_todays_and_a_colour_kick_queues_no_3d_pr() {
        let zero = unfilled(1);
        let bytes = |c: &PvrRenderKick| {
            // SAFETY: a repr(C) struct of integers, read as its own bytes.
            unsafe { core::slice::from_raw_parts(c as *const PvrRenderKick as *const u8, size_of::<PvrRenderKick>()) }
                .to_vec()
        };
        let pr_at = offset_of!(PvrRenderKick, frag_pr);
        assert!(bytes(&zero)[pr_at..].iter().all(|&b| b == 0), "unfilled() leaves the block zero");
        let filled = filled_frag_pr();
        assert_eq!(bytes(&filled)[..pr_at], bytes(&zero)[..pr_at], "the block is past every other field");

        for (knob, c, n) in [(0u32, zero, 1), (1, zero, 1), (0, depth_only(1), 1), (1, depth_only(1), 2)] {
            let mut z = rig(knob);
            submit_ok(&mut z, &c);
            let want = todays_3d_words(&z, HRT0, &c);
            let zc = z.cmds(FCCCB, z.r.fwo);
            let threed: Vec<&(u32, u32, Vec<u32>)> =
                zc.iter().filter(|c| c.0 == CCB_CMD_TYPE_3D || c.0 == CCB_CMD_TYPE_3D_PR).collect();
            assert_eq!(threed.len(), n, "knob {knob}");
            for c in threed {
                assert_eq!((c.1, &c.2), (320, &want), "knob {knob}: command type {:#x}", c.0);
            }
        }
        // Knob off: the whole fragment ring and the whole geometry ring are
        // the same bytes for the filled block as for the zero one.
        let (mut z, mut f) = (rig(0), rig(0));
        let (mut fz, mut ff) = (0u32, 0u32);
        assert_eq!(submit(&mut z.k, &mut z.r, &zero, &mut fz), 0, "log:\n{}", z.log());
        assert_eq!(submit(&mut f.k, &mut f.r, &filled, &mut ff), 0, "log:\n{}", f.log());
        assert_eq!(f.cmds(FCCCB, f.r.fwo), z.cmds(FCCCB, z.r.fwo), "knob off: the fragment CCB ignores frag_pr");
        assert_eq!(f.cmds(GCCCB, f.r.gwo), z.cmds(GCCCB, z.r.gwo), "knob off: the geometry CCB too");
    }

    /// G3 (pr-frame-colour): with the knob, a filled `frag_pr` builds the
    /// 3D_PR from it: the PR PBE words at dwords 30.., the PR EOT data at
    /// dword 15 (not the frame's), the scratch flag. The 3D command is
    /// today's but for that flag, asPRBuffer (dwords 2-3) stays 0 in both,
    /// and everything else of the 3D_PR is the 3D command's, the EOT info
    /// word (13) included. The ring sizes and the geometry ring are as for a
    /// zero block.
    #[test]
    fn g3_with_the_knob_a_filled_frag_pr_builds_the_3d_pr_from_it() {
        let c = filled_frag_pr();
        let (mut t, mut z) = (rig(1), rig(1));
        let (mut f1, mut fz) = (0u32, 0u32);
        assert_eq!(submit(&mut t.k, &mut t.r, &c, &mut f1), 0, "log:\n{}", t.log());
        assert_eq!(submit(&mut z.k, &mut z.r, &kick(1), &mut fz), 0, "log:\n{}", z.log());
        assert_eq!((t.r.gwo, t.r.fwo), (GEOM_BYTES[1], FRAG_BYTES[1]), "the reservation's sizes");
        assert_eq!(t.types(FCCCB, t.r.fwo), z.types(FCCCB, z.r.fwo));
        assert_eq!(t.cmds(GCCCB, t.r.gwo), z.cmds(GCCCB, z.r.gwo), "the geometry CCB ignores frag_pr");

        let today = todays_3d_words(&t, HRT0, &c);
        assert_eq!(today[76] & FRAG_FLAGS_SPMSCRATCHBUFFER, 0, "kick() leaves the flag clear");
        let (d3, pr) = threed_bodies(&t);
        let pr = pr.expect("a 3D_PR with the knob");

        // The 3D command: today's words, the scratch flag added.
        let mut want3d = today.clone();
        want3d[76] |= FRAG_FLAGS_SPMSCRATCHBUFFER;
        assert_eq!(d3, want3d);
        // The 3D_PR: the PR EOT data, a different slot from the frame's,
        // under the frame's EOT info word.
        assert_eq!(pr[15], c.frag_pr.eot_pds_data);
        assert_ne!(pr[15], d3[15], "the PR EOT data is not the frame's");
        assert_eq!(pr[13], d3[13], "the EOT info word is the frame's");
        // ... the PR PBE words, the whole array.
        for (i, pbe) in c.frag_pr.pbe_word.iter().enumerate() {
            let o = 30 + i * PBE_STRIDE_DW;
            let want = [pbe[0] as u32, (pbe[0] >> 32) as u32, pbe[1] as u32, (pbe[1] >> 32) as u32];
            assert_eq!(pr[o..o + 4], want, "PR PBE slot {i}");
        }
        assert_ne!(pr[30..34], d3[30..34], "the PR PBE words are not the frame's");
        // ... the flag; asPRBuffer 0 in both.
        assert_eq!(pr[76], d3[76]);
        assert_eq!((d3[2], d3[3], pr[2], pr[3]), (0, 0, 0, 0), "CMDTA3D_SHARED.asPRBuffer");
        // ... and nothing else differs (pds_pr_bgnd is not written).
        let pbe = 30..30 + EOT_MAX_RT * PBE_STRIDE_DW;
        for i in (0..80).filter(|&i| i != 15 && !pbe.contains(&i)) {
            assert_eq!(pr[i], d3[i], "3D_PR dw{i}");
        }
        // The driver's record of the last 3D command is the 3D's.
        assert_eq!(t.r.last_frag_cmd.to_vec(), d3);
    }

    /// G4 (pr-frame-colour): a 4-target frame's scratch PR writes the PR
    /// array whole: slots 1 to 3 are the block's zeros, not the frame's
    /// real targets the 3D command keeps.
    #[test]
    fn g4_the_pr_pbe_array_replaces_every_slot_of_a_four_target_frame() {
        let mut c = filled_frag_pr();
        c.frag.num_rt = 4;
        c.frag.pbe_word[1] = [0xE0_0000_0001, 0xE1_0000_0002];
        c.frag.pbe_word[2] = [0xE2_0000_0003, 0xE3_0000_0004];
        c.frag.pbe_word[3] = [0xE4_0000_0005, 0xE5_0000_0006];
        c.frag_pr.pbe_word = [[0xB0, 0xB1], [0, 0], [0, 0], [0, 0]];
        let mut t = rig(1);
        let mut f1 = 0u32;
        assert_eq!(submit(&mut t.k, &mut t.r, &c, &mut f1), 0, "log:\n{}", t.log());
        let (d3, pr) = threed_bodies(&t);
        let pr = pr.expect("a 3D_PR with the knob");
        assert_eq!(pr[30..34], [0xB0, 0, 0xB1, 0]);
        assert_eq!(pr[34..46], [0; 12], "PR slots 1 to 3");
        assert_eq!(d3[34..46], [1, 0xE0, 2, 0xE1, 3, 0xE2, 4, 0xE3, 5, 0xE4, 6, 0xE5], "the frame's slots 1 to 3");
    }

    /// RC14 (pvr-render): with MAX_RT 4, a kick of 1, 2 or 3 targets writes
    /// the 3D command it wrote at MAX_RT 3 (its own PBE pairs, the slots
    /// after them zero even when the kick's array holds more), and a kick of
    /// four writes the fourth pair at dwords 42..=45; knob off and on.
    #[test]
    fn rc14_the_fourth_pbe_pair_is_written_for_four_targets_only() {
        assert_eq!(MAX_RT, EOT_MAX_RT);
        for knob in [0, 1] {
            for n in 1..=MAX_RT {
                let mut c = unfilled(1);
                for (i, pair) in c.frag.pbe_word.iter_mut().enumerate() {
                    *pair = [0xF0_0000_0010 + i as u64, 0xF1_0000_0020 + i as u64];
                }
                c.frag.num_rt = n as u32;
                let mut t = rig(knob);
                let mut f1 = 0u32;
                assert_eq!(submit(&mut t.k, &mut t.r, &c, &mut f1), 0, "log:\n{}", t.log());
                let (d3, _) = threed_bodies(&t);
                let mut want = todays_3d_words(&t, HRT0, &c);
                for i in 1..n {
                    let o = 30 + i * PBE_STRIDE_DW;
                    want[o..o + 4].copy_from_slice(&[0x10 + i as u32, 0xF0, 0x20 + i as u32, 0xF1]);
                }
                assert_eq!(d3, want, "{n} target(s), knob {knob}");
                let fourth = &d3[42..46];
                if n == 4 {
                    assert_eq!(fourth, [0x13, 0xF0, 0x23, 0xF1], "the fourth pair");
                } else {
                    assert_eq!(fourth, [0; 4], "no fourth pair for {n} target(s)");
                }
            }
        }
    }

    /// G2 (kick-abi): the block's size and every offset, as bytes: each
    /// field written with its own value lands where pvr_render.h,
    /// src/abi_layout.rs and src/pvr/ffi_layout_check.c say it does (the
    /// kick crosses the OSAL as raw bytes, so the C and the Rust must agree
    /// without compiler help; the numbers are pinned once, in the layout
    /// assertions above).
    #[test]
    fn g2_the_frag_pr_block_is_the_last_field_and_fixed_width() {
        let pr_at = offset_of!(PvrRenderKick, frag_pr);
        // the two transfer fence words (`tq_after`, `tq_geom`) follow the
        // block and end the kick
        assert_eq!(pr_at + size_of::<PvrRenderFragPr>(), offset_of!(PvrRenderKick, tq_after));
        assert_eq!(offset_of!(PvrRenderKick, tq_geom) + 4, size_of::<PvrRenderKick>());
        assert_eq!(
            offset_of!(PvrRenderFragPr, pbe_word) + EOT_MAX_RT * 16,
            offset_of!(PvrRenderFragPr, eot_pds_data),
            "PBE pairs for every end-of-tile target, no padding"
        );
        // SAFETY: every field is a plain integer or an array of them.
        let mut c: PvrRenderKick = unsafe { core::mem::zeroed() };
        c.frag_pr.spm_scratch_gpu = 0x1111_1111_1111_1111;
        c.frag_pr.spm_scratch_bytes = 0x2222_2222;
        c.frag_pr.reserved = 0x3333_3333;
        for (i, pair) in c.frag_pr.pbe_word.iter_mut().enumerate() {
            *pair = [0x4040_4040_4040_4040 + i as u64, 0x5050_5050_5050_5050 + i as u64];
        }
        c.frag_pr.eot_pds_data = 0x6666_6666;
        c.frag_pr.eot_pds_data_bytes = 0x7777_7777;
        c.frag_pr.pds_pr_bgnd = [0x8080_8080_8080_8080, 0x8181_8181_8181_8181, 0x8282_8282_8282_8282];
        c.frag_pr.isp_zlsctl = 0x9090_9090_9090_9090;
        // SAFETY: a repr(C) struct of integers, read as its own bytes.
        let b =
            unsafe { core::slice::from_raw_parts(&c as *const PvrRenderKick as *const u8, size_of::<PvrRenderKick>()) };
        let at = |o: usize| pr_at + o;
        let u32_at = |o: usize| u32::from_le_bytes(b[at(o)..at(o) + 4].try_into().unwrap());
        let u64_at = |o: usize| u64::from_le_bytes(b[at(o)..at(o) + 8].try_into().unwrap());
        assert!(b[..pr_at].iter().all(|&x| x == 0), "nothing before the block");
        assert_eq!(u64_at(offset_of!(PvrRenderFragPr, spm_scratch_gpu)), 0x1111_1111_1111_1111);
        assert_eq!(u32_at(offset_of!(PvrRenderFragPr, spm_scratch_bytes)), 0x2222_2222);
        assert_eq!(u32_at(offset_of!(PvrRenderFragPr, reserved)), 0x3333_3333);
        let pbe = offset_of!(PvrRenderFragPr, pbe_word);
        for i in 0..EOT_MAX_RT {
            assert_eq!(u64_at(pbe + 16 * i), 0x4040_4040_4040_4040 + i as u64, "pbe_word[{i}][0]");
            assert_eq!(u64_at(pbe + 16 * i + 8), 0x5050_5050_5050_5050 + i as u64, "pbe_word[{i}][1]");
        }
        assert_eq!(u32_at(offset_of!(PvrRenderFragPr, eot_pds_data)), 0x6666_6666);
        assert_eq!(u32_at(offset_of!(PvrRenderFragPr, eot_pds_data_bytes)), 0x7777_7777);
        let bg = offset_of!(PvrRenderFragPr, pds_pr_bgnd);
        assert_eq!(u64_at(bg), 0x8080_8080_8080_8080);
        assert_eq!(u64_at(bg + 8), 0x8181_8181_8181_8181);
        assert_eq!(u64_at(bg + 16), 0x8282_8282_8282_8282);
        assert_eq!(u64_at(offset_of!(PvrRenderFragPr, isp_zlsctl)), 0x9090_9090_9090_9090);
        assert_eq!(
            offset_of!(PvrRenderFragPr, isp_zlsctl) + 8,
            size_of::<PvrRenderFragPr>(),
            "isp_zlsctl ends the block"
        );
    }

    /// G5 (pr-zs-wire): with the knob, a filled `frag_pr` whose `isp_zlsctl`
    /// is not zero gives the 3D_PR that ISP_ZLSCTL (dwords 24-25); the 3D
    /// command keeps the frame's, and every other 3D_PR word is as G3 has
    /// it. Without the knob the field changes no command byte.
    #[test]
    fn g5_a_non_zero_frag_pr_isp_zlsctl_is_the_3d_pr_zlsctl() {
        let mut c = filled_frag_pr();
        c.frag.isp_zlsctl = 0x0000_0012_0003_0400;
        c.frag_pr.isp_zlsctl = 0x0000_0012_0303_0400;
        let mut base = filled_frag_pr();
        base.frag.isp_zlsctl = c.frag.isp_zlsctl;
        let (mut t, mut z) = (rig(1), rig(1));
        let (mut f1, mut fz) = (0u32, 0u32);
        assert_eq!(submit(&mut t.k, &mut t.r, &c, &mut f1), 0, "log:\n{}", t.log());
        assert_eq!(submit(&mut z.k, &mut z.r, &base, &mut fz), 0, "log:\n{}", z.log());
        let (d3, pr) = threed_bodies(&t);
        let (zd3, zpr) = threed_bodies(&z);
        let (pr, zpr) = (pr.expect("a 3D_PR"), zpr.expect("a 3D_PR"));
        assert_eq!(d3, zd3, "the 3D command ignores frag_pr.isp_zlsctl");
        assert_eq!((d3[24], d3[25]), (0x0003_0400, 0x12), "the 3D keeps the frame's ZLSCTL");
        assert_eq!((pr[24], pr[25]), (0x0303_0400, 0x12), "the 3D_PR takes frag_pr's ZLSCTL");
        for i in (0..80).filter(|&i| i != 24 && i != 25) {
            assert_eq!(pr[i], zpr[i], "3D_PR dw{i}");
        }
        // Knob off: the field changes no byte of either ring.
        let (mut t, mut z) = (rig(0), rig(0));
        assert_eq!(submit(&mut t.k, &mut t.r, &c, &mut f1), 0, "log:\n{}", t.log());
        assert_eq!(submit(&mut z.k, &mut z.r, &base, &mut fz), 0, "log:\n{}", z.log());
        assert_eq!(t.cmds(FCCCB, t.r.fwo), z.cmds(FCCCB, z.r.fwo), "knob off: the fragment CCB");
        assert_eq!(t.cmds(GCCCB, t.r.gwo), z.cmds(GCCCB, z.r.gwo), "knob off: the geometry CCB");
    }

    /// `filled_frag_pr` with `pds_pr_bgnd` words whose high halves are not
    /// zero, so a lo/hi swap or a one-dword shift shows.
    fn filled_frag_pr_bgnd() -> PvrRenderKick {
        let mut c = filled_frag_pr();
        c.frag_pr.pds_pr_bgnd = [0xD0D0_0001_D000_0010, 0xD1D1_0002_D100_0020, 0xD2D2_0003_D200_0030];
        c
    }

    /// One kick of `c` on a knob-on rig at `placement`: (the 3D, the 3D_PR,
    /// the fragment ring, the geometry ring).
    #[allow(clippy::type_complexity)]
    fn bgnd_run(
        knob: u32,
        placement: u32,
        c: &PvrRenderKick,
    ) -> (Vec<u32>, Option<Vec<u32>>, Vec<(u32, u32, Vec<u32>)>, Vec<(u32, u32, Vec<u32>)>) {
        let mut t = rig(knob);
        t.r.cfg.pr_bgnd_placement = placement;
        let mut f = 0u32;
        assert_eq!(submit(&mut t.k, &mut t.r, c, &mut f), 0, "log:\n{}", t.log());
        let (d3, pr) = threed_bodies(&t);
        assert_eq!(t.r.last_frag_cmd.to_vec(), d3, "the driver's record is the 3D's");
        (d3, pr, t.cmds(FCCCB, t.r.fwo), t.cmds(GCCCB, t.r.gwo))
    }

    /// G6 (pr-bgnd-knob): at placement none (0, and any value out of
    /// Kconfig's range) a filled `frag_pr` builds G3's 3D_PR: no
    /// `pds_pr_bgnd` word anywhere, dwords 62..=69 zero, and both rings the
    /// bytes of a rig whose option was never set.
    #[test]
    fn g6_at_placement_none_the_3d_pr_is_todays() {
        let c = filled_frag_pr_bgnd();
        assert_eq!(rig(1).r.cfg.pr_bgnd_placement, PR_BGND_PLACEMENT_NONE, "the rig's cfg sets none");
        let clear_only = BgndDw { clear: Some(70), load: None };
        let none = PrBgndDw { d3: clear_only, d3_pr: clear_only };
        assert_eq!(pr_bgnd_dw(PR_BGND_PLACEMENT_NONE), none);
        let (d3, pr, fring, gring) = bgnd_run(1, PR_BGND_PLACEMENT_NONE, &c);
        let pr = pr.expect("a 3D_PR with the knob");
        assert_eq!(pr[62..70], [0; 8], "no pds_pr_bgnd word in the 3D_PR");
        assert_eq!(d3[62..70], [0; 8], "nor in the 3D");
        let words: Vec<u32> = c.frag_pr.pds_pr_bgnd.iter().flat_map(|&w| [w as u32, (w >> 32) as u32]).collect();
        for w in words {
            assert!(!pr.contains(&w) && !d3.contains(&w), "{w:#x} written");
        }
        // G3's 3D_PR: the frame's words but the PR EOT data and PBE array.
        let pbe = 30..30 + EOT_MAX_RT * PBE_STRIDE_DW;
        for i in (0..80).filter(|&i| i != 15 && !pbe.contains(&i)) {
            assert_eq!(pr[i], d3[i], "3D_PR dw{i}");
        }
        for p in [5, 7, u32::MAX] {
            assert_eq!(pr_bgnd_dw(p), none, "placement {p}");
            let (_, _, f, g) = bgnd_run(1, p, &c);
            assert_eq!((f, g), (fring.clone(), gring.clone()), "placement {p} is none");
        }
    }

    /// G7 (pr-bgnd-knob, pr-bgnd-3dcmd): at placement A (dwords 64..=69)
    /// or B (62..=67) a filled `frag_pr` puts its three `pds_pr_bgnd` words,
    /// lo/hi, at those dwords of the 3D command and of the 3D_PR (the final
    /// 3D is the render that resumes after a partial render); every other
    /// word of either command, the fragment ring's command types and sizes
    /// and the geometry ring are as at placement none. A zero block (no
    /// 3D_PR) and the knob off change no byte of either ring at either
    /// placement.
    #[test]
    fn g7_placements_a_and_b_put_pds_pr_bgnd_at_their_dwords_of_the_3d_and_the_3d_pr() {
        let c = filled_frag_pr_bgnd();
        let (n3, npr, nf, ng) = bgnd_run(1, PR_BGND_PLACEMENT_NONE, &c);
        let npr = npr.expect("a 3D_PR with the knob");
        let w = c.frag_pr.pds_pr_bgnd;
        let want_words =
            [w[0] as u32, (w[0] >> 32) as u32, w[1] as u32, (w[1] >> 32) as u32, w[2] as u32, (w[2] >> 32) as u32];
        for (p, dw) in [(PR_BGND_PLACEMENT_A, 64usize), (PR_BGND_PLACEMENT_B, 62)] {
            let both = BgndDw { clear: Some(70), load: Some(dw) };
            assert_eq!(pr_bgnd_dw(p), PrBgndDw { d3: both, d3_pr: both }, "placement {p}");
            let (d3, pr, f, g) = bgnd_run(1, p, &c);
            let pr = pr.expect("a 3D_PR with the knob");
            assert_eq!(g, ng, "placement {p}: the geometry ring");
            let shape = |r: &[(u32, u32, Vec<u32>)]| r.iter().map(|x| (x.0, x.1)).collect::<Vec<_>>();
            assert_eq!(shape(&f), shape(&nf), "placement {p}: the fragment ring's commands and sizes");
            assert_eq!(d3[dw..dw + 6], want_words, "placement {p}: pds_pr_bgnd at dw{dw} of the 3D");
            assert_eq!(pr[dw..dw + 6], want_words, "placement {p}: pds_pr_bgnd at dw{dw} of the 3D_PR");
            for i in (0..80).filter(|&i| !(dw..dw + 6).contains(&i)) {
                assert_eq!(d3[i], n3[i], "placement {p}: 3D dw{i}");
                assert_eq!(pr[i], npr[i], "placement {p}: 3D_PR dw{i}");
            }
            // Only the 3D and 3D_PR bodies differ in the fragment ring.
            for (a, b) in f.iter().zip(&nf) {
                if a.0 != CCB_CMD_TYPE_3D_PR && a.0 != CCB_CMD_TYPE_3D {
                    assert_eq!(a, b, "placement {p}: command type {:#x}", a.0);
                }
            }
            // A zero block: the 3D does not change, and there is no 3D_PR.
            let zero = unfilled(1);
            let (z3, zpr, zf, zg) = bgnd_run(1, p, &zero);
            let (zn3, _, zfn, zgn) = bgnd_run(1, PR_BGND_PLACEMENT_NONE, &zero);
            assert_eq!(z3, zn3, "placement {p}, zero block: the 3D");
            assert!(zpr.is_none(), "placement {p}, zero block: no 3D_PR");
            assert_eq!((zf, zg), (zfn, zgn), "placement {p}, zero block: both rings");
            // The knob off: the option changes no byte either.
            let (o3, opr, of, og) = bgnd_run(0, p, &c);
            let (on3, _, ofn, ogn) = bgnd_run(0, PR_BGND_PLACEMENT_NONE, &c);
            assert!(opr.is_none(), "knob off: no 3D_PR");
            assert_eq!(o3, on3, "placement {p}, knob off: the 3D");
            assert_eq!(o3[62..70], [0; 8], "placement {p}, knob off: no pds_pr_bgnd word in the 3D");
            assert_eq!((of, og), (ofn, ogn), "placement {p}, knob off: both rings");
        }
    }

    /// G8 (pr-probe-cd): the exact background words of both commands at
    /// placement C (the 3D: `pds_pr_bgnd` at dwords 70..=75 in place of the
    /// clear; the 3D_PR: the clear there; 62..=69 zero in both) and D (both
    /// commands: `pds_bgnd` at 64..=69, `pds_pr_bgnd` at 70..=75). Every
    /// other word of either command, the rest of the fragment ring and the
    /// geometry ring are as at placement none. A zero block and the knob off
    /// change no byte of either ring.
    #[test]
    fn g8_placements_c_and_d_put_both_background_triples_at_their_dwords() {
        let mut c = filled_frag_pr_bgnd();
        c.frag.pds_bgnd = [0xA0A0_0001_A000_0010, 0xA1A1_0002_A100_0020, 0xA2A2_0003_A200_0030];
        let clear = [0xA000_0010, 0xA0A0_0001, 0xA100_0020, 0xA1A1_0002, 0xA200_0030, 0xA2A2_0003u32];
        let load = [0xD000_0010, 0xD0D0_0001, 0xD100_0020, 0xD1D1_0002, 0xD200_0030, 0xD2D2_0003u32];
        // Dwords 62..=75 of a command: 62-63, 64..=69, 70..=75.
        let span = |mid: [u32; 6], slot: [u32; 6]| [&[0; 2][..], &mid, &slot].concat();

        let (n3, npr, nf, ng) = bgnd_run(1, PR_BGND_PLACEMENT_NONE, &c);
        let npr = npr.expect("a 3D_PR with the knob");
        assert_eq!(n3[62..76], span([0; 6], clear), "placement none: the 3D");
        assert_eq!(npr[62..76], span([0; 6], clear), "placement none: the 3D_PR");
        let zero = PvrRenderKick { frag: c.frag, ..unfilled(1) };
        let zero_none = bgnd_run(1, PR_BGND_PLACEMENT_NONE, &zero);
        let off_none = bgnd_run(0, PR_BGND_PLACEMENT_NONE, &c);

        for (p, want3, want_pr) in [
            (PR_BGND_PLACEMENT_C, span([0; 6], load), span([0; 6], clear)),
            (PR_BGND_PLACEMENT_D, span(clear, load), span(clear, load)),
        ] {
            let (d3, pr, f, g) = bgnd_run(1, p, &c);
            let pr = pr.expect("a 3D_PR with the knob");
            assert_eq!(d3[62..76], want3, "placement {p}: the 3D's background words");
            assert_eq!(pr[62..76], want_pr, "placement {p}: the 3D_PR's background words");
            for i in (0..80).filter(|i| !(62..76).contains(i)) {
                assert_eq!(d3[i], n3[i], "placement {p}: 3D dw{i}");
                assert_eq!(pr[i], npr[i], "placement {p}: 3D_PR dw{i}");
            }
            assert_eq!(g, ng, "placement {p}: the geometry ring");
            assert_eq!(f.len(), nf.len(), "placement {p}: the fragment ring's commands");
            for (a, b) in f.iter().zip(&nf) {
                assert_eq!((a.0, a.1), (b.0, b.1), "placement {p}: type and size");
                if a.0 != CCB_CMD_TYPE_3D_PR && a.0 != CCB_CMD_TYPE_3D {
                    assert_eq!(a, b, "placement {p}: command type {:#x}", a.0);
                }
            }
            assert_eq!(bgnd_run(1, p, &zero), zero_none, "placement {p}, zero block");
            assert_eq!(bgnd_run(0, p, &c), off_none, "placement {p}, knob off");
        }
        // The knob off: the frame's own words, no 3D_PR.
        assert!(off_none.1.is_none(), "knob off: no 3D_PR");
        assert_eq!(off_none.0[62..76], span([0; 6], clear), "knob off: the 3D");
    }

    /// pr-bgnd-3dcmd: the once flag answers true exactly once.
    #[test]
    fn first_time_is_true_once() {
        let f = AtomicBool::new(false);
        assert!(first_time(&f));
        assert!(!first_time(&f));
        assert!(!first_time(&f));
    }

    /// pr-bgnd-3dcmd: the "frag_pr filled" line is said at most once per
    /// boot (the flag is the process's, so another test may have taken it:
    /// at most once here), names the placement when it is said, and never
    /// comes from a zero block or the knob off.
    #[test]
    fn the_frag_pr_filled_line_is_said_at_most_once_and_only_for_a_filled_block() {
        let line = "render: frag_pr filled";
        let mut t = rig(1);
        t.r.cfg.pr_bgnd_placement = PR_BGND_PLACEMENT_B;
        let c = filled_frag_pr_bgnd();
        let (mut f1, mut f2) = (0u32, 0u32);
        assert_eq!(submit(&mut t.k, &mut t.r, &c, &mut f1), 0, "log:\n{}", t.log());
        assert_eq!(submit(&mut t.k, &mut t.r, &c, &mut f2), 0, "log:\n{}", t.log());
        assert!(FRAG_PR_FILLED_LOGGED.load(Ordering::Relaxed), "a filled block sets the flag");
        let log = t.log();
        let said: Vec<&str> = log.lines().filter(|l| l.contains(line)).collect();
        assert!(said.len() <= 1, "said {} times:\n{log}", said.len());
        for l in said {
            assert!(l.contains("(placement 2)"), "{l}");
        }
        for knob in [0, 1] {
            let mut z = rig(knob);
            let mut f = 0u32;
            let k = if knob == 0 { filled_frag_pr_bgnd() } else { unfilled(1) };
            assert_eq!(submit(&mut z.k, &mut z.r, &k, &mut f), 0, "log:\n{}", z.log());
            assert!(!z.log().contains(line), "knob {knob}:\n{}", z.log());
        }
    }

    // The firmware's trace for the partial-render dump: its control
    // structure and a ring of TRACE_DW words, past the rig's buffers.
    const TRACEBUF: u32 = 0x38000;
    const TRACE: u32 = 0x39000;
    const TRACE_DW: u32 = 600;

    /// Append one entry (rgx_fwif_sf.h's ID word, a time stamp, `args`) to
    /// the rig's trace ring.
    fn fw_says(t: &mut Rig, id: u32, args: &[u32]) {
        assert_eq!(args.len() as u32, (id >> 16) & 0xf);
        let at = |off: usize| (TRACEBUF as usize + off) / 4;
        t.mem[at(TRACEBUF_SIZE_IN_DWORDS)] = TRACE_DW;
        let mut p = t.mem[at(TRACEBUF_TRACE_POINTER)];
        for &w in [id, 0, 1000 + p].iter().chain(args) {
            t.mem[TRACE as usize / 4 + p as usize] = w;
            p = (p + 1) % TRACE_DW;
        }
        t.mem[at(TRACEBUF_TRACE_POINTER)] = p;
    }
    fn fw_kicks_ta(t: &mut Rig, seq: u32) {
        fw_says(t, 0x700b_1077, &[0x10, 0, HRT0, 1, 1, 0, 1, 0, 0, seq, 0]);
    }
    fn fw_kicks_3d(t: &mut Rig, seq: u32, partial: u32) {
        fw_says(t, 0x700a_1078, &[0x10, 0, HRT0, partial, 0, 1, 0, 0, seq, 0]);
    }
    /// The FWCCB's first notice: UPDATE_STATS, a partial render.
    fn fw_reports_a_partial_render(t: &mut Rig) {
        let cmd = t.k.fwccb_cmds_off as usize;
        t.mem[(cmd + FWCCB_CMD_TYPE) / 4] = FWCCB_CMD_UPDATE_STATS;
        t.mem[(cmd + FWCCB_STATS_ELEMENT) / 4] = FWCCB_STATS_PARTIAL_RENDERS;
        t.mem[(cmd + FWCCB_STATS_ADJUST) / 4] = 1;
        let ctl = t.k.fwccb_ctl_off as usize;
        t.mem[(ctl + CCB_CTL_WRITE_OFFSET) / 4] = 1;
        t.mem[(ctl + CCB_CTL_WRAP_MASK) / 4] = 7;
    }
    fn pr_rig(knob: u32) -> Rig {
        let mut t = rig(knob);
        (t.k.tracebuf_off, t.k.trace_buf_off) = (TRACEBUF, TRACE);
        t
    }
    fn submit_ok(t: &mut Rig, c: &PvrRenderKick) -> u32 {
        let mut f = 0;
        assert_eq!(submit(&mut t.k, &mut t.r, c, &mut f), 0, "log:\n{}", t.log());
        f
    }
    /// The firmware completes kick `fence`; the wait for it.
    fn complete(t: &mut Rig, fence: u32) {
        t.mem[FUFO as usize / 4] = fence;
        assert_eq!(wait_for(&mut t.k, &mut t.r, fence, 10, "test"), 0, "log:\n{}", t.log());
    }
    /// Kick 1 without and kick 2 with a partial render, both complete.
    fn a_kick_with_a_partial_render(knob: u32) -> Rig {
        let mut t = pr_rig(knob);
        submit_ok(&mut t, &kick(1));
        let mut c = filled_frag_pr();
        c.frag.event_pixel_pds_data = 0x5555;
        submit_ok(&mut t, &c);
        for (seq, partial) in [(1, &[0][..]), (2, &[1, 0])] {
            fw_kicks_ta(&mut t, seq);
            for &p in partial {
                if p != 0 {
                    fw_says(&mut t, 0x7002_6011, &[0, 0xB000]); // SPM 17, ZStore
                    fw_reports_a_partial_render(&mut t);
                    fwccb_service_r(&mut t.k, &mut t.r);
                    assert!(!t.log().contains("render: pr"), "not at the notice:\n{}", t.log());
                }
                fw_kicks_3d(&mut t, seq, p);
            }
            complete(&mut t, seq);
            assert_eq!(t.log().contains("render: pr"), knob != 0 && seq == 2, "kick {seq}:\n{}", t.log());
        }
        t
    }

    /// Knob on: the dump comes when the kick with the partial render has
    /// completed, once, with both commands' words as the ring holds them, the
    /// scratch and the trace from the kick's start past the final 3D's kick.
    /// (`--nocapture` prints it, for tools/cts/pvr-cmd3d-decode.py and
    /// tools/cts/pvr-fwtrace-pr.py.)
    #[test]
    fn a_completed_kick_with_a_partial_render_is_dumped_once() {
        let mut t = a_kick_with_a_partial_render(1);
        let log = t.log();
        println!("{log}");
        let d: Vec<&str> =
            log.lines().skip_while(|l| !l.starts_with("render: pr:")).filter(|l| !l.contains("FWCCB")).collect();
        assert_eq!(d[0], "render: pr: kick 2 had a partial render and completed (fence 2)");
        assert_eq!(d[1], format!("render: pr spm scratch 0x{:x}", GENERAL_HEAP_BASE + 0xA000));
        let cmds = t.cmds(FCCCB, t.r.fwo);
        for (at, what, ty) in [(2, "3D", CCB_CMD_TYPE_3D), (13, "3D_PR", CCB_CMD_TYPE_3D_PR)] {
            assert_eq!(d[at], format!("render: pr: {what}: 80 words"));
            let body = &cmds.iter().filter(|c| c.0 == ty).nth(1).expect("kick 2's").2;
            for (i, w) in body.chunks(8).enumerate() {
                let hex: String = w.iter().map(|v| format!(" {v:08x}")).collect();
                assert_eq!(d[at + 1 + i], format!("render: pr: c3d[{:2}]:{hex}", 8 * i));
            }
        }
        assert!(d[24].starts_with("FWT| === FW trace: log_type=0x"));
        assert_eq!(d[25], "render: pr: FW trace from the kick's start: 4 of 4 entries");
        let tr = &d[26..];
        assert_eq!(tr.len(), 4, "{log}");
        assert!(tr[0].contains("Kick TA: ") && tr[0].contains("ext:0x00000002"));
        assert!(tr[1].ends_with("PR ZStore address 0x000000000000b000"));
        assert!(tr[2].contains("Partial render:1") && tr[3].contains("Partial render:0"));

        // Once: neither the next notice and kick nor a later wait repeats it.
        let f = submit_ok(&mut t, &filled_frag_pr());
        fw_kicks_ta(&mut t, f);
        fw_kicks_3d(&mut t, f, 1);
        update_stats_again(&mut t);
        fw_kicks_3d(&mut t, f, 0);
        complete(&mut t, f);
        assert_eq!(t.log().matches("had a partial render and completed").count(), 1, "{}", t.log());
    }
    fn update_stats_again(t: &mut Rig) {
        super::super::ccb::update_stats(&mut t.k, FWCCB_STATS_PARTIAL_RENDERS, 1);
        fwccb_service_r(&mut t.k, &mut t.r);
    }

    /// Knob on, no partial render reported; and the knob off with one
    /// reported: nothing is printed or kept.
    #[test]
    fn no_dump_without_a_partial_render_or_without_the_knob() {
        let mut t = pr_rig(1);
        let f = submit_ok(&mut t, &filled_frag_pr());
        fw_kicks_ta(&mut t, f);
        fw_kicks_3d(&mut t, f, 0);
        complete(&mut t, f);
        assert!(!t.log().contains("render: pr") && !t.log().contains("FWT|"), "{}", t.log());

        let t = a_kick_with_a_partial_render(0);
        assert_eq!(t.k.fw_stats[FWCCB_STATS_PARTIAL_RENDERS as usize], 1);
        assert_eq!(t.r.pr_dump, YdPvrPrDump::default());
        assert!(!t.log().contains("FWT|"), "{}", t.log());
    }

    /// The notice served only by the next kick's wait still names the kick
    /// it belongs to, and the dump does not wait for the next one.
    #[test]
    fn a_notice_served_late_dumps_the_kick_the_trace_names() {
        let mut t = pr_rig(1);
        let f = submit_ok(&mut t, &filled_frag_pr());
        fw_kicks_ta(&mut t, f);
        fw_kicks_3d(&mut t, f, 1);
        fw_kicks_3d(&mut t, f, 0);
        complete(&mut t, f);
        assert!(!t.log().contains("render: pr"), "{}", t.log());
        submit_ok(&mut t, &kick(2));
        fw_reports_a_partial_render(&mut t);
        fwccb_service_r(&mut t.k, &mut t.r);
        assert!(t.log().contains("render: pr: kick 1 had a partial render and completed (fence 1)"), "{}", t.log());
    }

    /// A trace that names no kick: the oldest in flight at the notice, said
    /// to be a guess. A stopped service prints nothing.
    #[test]
    fn a_silent_trace_gives_a_guess_and_a_stop_gives_nothing() {
        for stop in [0, 4] {
            let mut t = pr_rig(1);
            let f = submit_ok(&mut t, &filled_frag_pr());
            fw_reports_a_partial_render(&mut t);
            fwccb_service_r(&mut t.k, &mut t.r);
            assert_eq!(t.r.pr_dump.kick, 1);
            t.k.stop_cause = stop;
            complete(&mut t, f);
            let log = t.log();
            assert_eq!(log.contains("render: pr: the kick is a guess"), stop == 0, "{log}");
            assert_eq!(log.contains("0 of 0 entries"), stop == 0, "{log}");
        }
    }

    /// Kicks past the ring's wrap: the commands read back are the asked
    /// kick's, and one the ring has overwritten is not found.
    #[test]
    fn the_commands_are_read_back_after_the_ring_wrapped() {
        let mut t = pr_rig(1);
        for seq in 1..=50u32 {
            let mut c = filled_frag_pr();
            c.frag.isp_ctl = 0x7000_0000 + seq * 0x100;
            assert_eq!(submit_ok(&mut t, &c), seq);
            complete(&mut t, seq);
        }
        for seq in [11, 40, 41, 50] {
            let d3 = frag_cmd_in_ring(&t.k, &t.r, seq, CCB_CMD_TYPE_3D).expect("in the ring");
            let pr = frag_cmd_in_ring(&t.k, &t.r, seq, CCB_CMD_TYPE_3D_PR).expect("in the ring");
            assert_eq!((d3[12], pr[12], pr[15]), (0x7000_0000 + seq * 0x100, 0x7000_0000 + seq * 0x100, 0xC0));
        }
        assert_eq!(frag_cmd_in_ring(&t.k, &t.r, 10, CCB_CMD_TYPE_3D), None);
    }

    /// The same with kicks of one trio and of two in the ring, in every
    /// phase of the pattern at its wraps: after each kick, every kick that
    /// can be in flight is read back with its own words, and the kicks
    /// without a 3D_PR are the ones that queued none.
    #[test]
    fn the_commands_are_read_back_from_a_ring_of_mixed_groups() {
        let mut t = pr_rig(1);
        let filled = |seq: u32| seq % 5 < 2;
        let isp_ctl = |seq: u32| 0x7000_0000 + seq * 0x100;
        let mut wraps = 0;
        for seq in 1..=400u32 {
            let mut c = if filled(seq) { kick(1) } else { unfilled(1) };
            c.frag.isp_ctl = isp_ctl(seq);
            let was = t.r.fwo;
            assert_eq!(submit_ok(&mut t, &c), seq);
            wraps += u32::from(t.r.fwo < was);
            complete(&mut t, seq);
            for s in seq.saturating_sub(GEOM_UFO_SLOTS - 1).max(1)..=seq {
                let dw12 = |ty: u32| frag_cmd_in_ring(&t.k, &t.r, s, ty).map(|c| c[12]);
                assert_eq!(dw12(CCB_CMD_TYPE_3D), Some(isp_ctl(s)), "kick {s} after {seq}");
                assert_eq!(dw12(CCB_CMD_TYPE_3D_PR), filled(s).then_some(isp_ctl(s)), "kick {s} after {seq}");
                assert_eq!(kick_without_3d_pr(&t.k, &t.r, s).is_some(), !filled(s), "kick {s} after {seq}");
            }
        }
        assert!(wraps > 3, "{wraps} wraps");
    }

    /// The partial-render dump of a kick that queued no 3D_PR says so.
    #[test]
    fn the_dump_of_a_kick_without_a_3d_pr_says_it_queued_none() {
        let mut t = pr_rig(1);
        let f = submit_ok(&mut t, &unfilled(1));
        fw_reports_a_partial_render(&mut t);
        fwccb_service_r(&mut t.k, &mut t.r);
        complete(&mut t, f);
        let log = t.log();
        assert!(log.contains("render: pr: 3D: 80 words"), "{log}");
        assert!(log.contains("render: pr: 3D_PR: the kick queued none"), "{log}");
        assert!(!log.contains("no longer in the client CCB"), "{log}");
    }

    /// Without the knob, none of that is written: the sRTACtl words and the
    /// two array regions stay zero, so a built HWRT data is byte-for-byte
    /// what it was before the feature existed.
    #[test]
    fn without_the_knob_the_partial_render_words_stay_zero() {
        let mut t = rig(0);
        let (mut f1, mut f2) = (0u32, 0u32);
        assert_eq!(submit(&mut t.k, &mut t.r, &kick(1), &mut f1), 0, "log:\n{}", t.log());
        assert_eq!(submit(&mut t.k, &mut t.r, &kick(2), &mut f2), 0, "log:\n{}", t.log());
        for (hrt, rtav, rtap) in [(HRT0, RTA0V, RTA0P), (HRT1, RTA1V, RTA1P)] {
            assert_eq!(t.words(hrt as usize + HWRTDATA_RTA_CTL, HWRTDATA_RTA_CTL_SIZE / 4), [0; 8]);
            assert_eq!(t.words(rtav as usize, RTA_MAX_RTS), [0; RTA_MAX_RTS]);
            assert_eq!(t.words(rtap as usize, RTA_MAX_RTS), [0; RTA_MAX_RTS]);
        }
    }

    /// Kicks 1 and 2 build the 8x8 pair; then every other pair is taken by
    /// another size, none kicked before kick 2, both 8x8 kicks complete (the
    /// fragment UFO at 2), and kick 3, at 16x16, recycles pair 0: member 0 is built
    /// again (the slot's HWRT data, common and RTA arrays already exist).
    /// Between the builds, `seed` writes into the carveout what the
    /// firmware left there. Returns the geometry commands' HWRT data of the
    /// three kicks.
    fn rebuild_member0(t: &mut Rig, seed: impl FnOnce(&mut Rig)) -> [u32; 3] {
        let mut f = [0u32; 3];
        assert_eq!(submit(&mut t.k, &mut t.r, &kick(1), &mut f[0]), 0, "log:\n{}", t.log());
        assert_eq!(submit(&mut t.k, &mut t.r, &kick(2), &mut f[1]), 0, "log:\n{}", t.log());
        seed(t);
        for s in &mut t.r.hwrt[2..HWRT_SETS] {
            (s.used, s.w, s.h, s.samples, s.last_seq) = (1, 99, 99, 1, 2);
        }
        // SAFETY: the UFO word of the rig's carveout, written as the GPU
        // writes it.
        unsafe { (t.k.cpu.wrapping_add(FUFO as usize) as *mut u32).write_volatile(2) };
        let mut c = kick(3);
        (c.width, c.height) = (2 * KICK_W, 2 * KICK_H);
        assert_eq!(submit(&mut t.k, &mut t.r, &c, &mut f[2]), 0, "log:\n{}", t.log());
        assert_eq!(f, [1, 2, 3]);
        assert!(t.log().contains("HWRT pair 0 (8x8) recycled for 16x16"), "log:\n{}", t.log());
        let g = t.cmds(GCCCB, t.r.gwo);
        let per_kick = g.len() / 3;
        [0, 1, 2].map(|n| g[per_kick * n].2[1])
    }

    /// With the knob, a rebuilt slot's partial-render count array is zero
    /// again: counts the firmware left for the slot's previous dataset do
    /// not carry over (pvr-pr-landed open item 4). The valid array is the
    /// index array again, and sRTACtl names both.
    #[test]
    fn with_the_knob_a_rebuilt_hwrt_slot_zeroes_its_partial_render_counts() {
        let mut t = rig(1);
        let hrts = rebuild_member0(&mut t, |t| {
            for i in 0..RTA_MAX_RTS {
                t.mem[RTA0P as usize / 4 + i] = 5 + i as u32;
                t.mem[RTA0V as usize / 4 + i] = 0xDEAD_0000 + i as u32;
            }
        });
        let fa = |o: u32| t.k.heap_fwaddr(o);
        assert_eq!(hrts, [fa(HRT0), fa(HRT1), fa(HRT0)], "kick 3 rebuilds member 0; log:\n{}", t.log());
        assert_eq!(t.words(RTA0P as usize, RTA_MAX_RTS), [0; RTA_MAX_RTS]);
        assert_eq!(t.words(RTA0V as usize, RTA_MAX_RTS), [0, 1, 2]);
        let ctl = HRT0 as usize + HWRTDATA_RTA_CTL;
        assert_eq!(t.word(ctl + RTA_CTL_VALID_RENDER_TARGETS), fa(RTA0V));
        assert_eq!(t.word(ctl + RTA_CTL_NUM_PARTIAL_RENDERS), fa(RTA0P));
        assert_eq!(t.word(ctl + RTA_CTL_MAX_RTS), RTA_MAX_RTS as u32);
    }

    /// Without the knob, the rebuild writes none of it: whatever the RTA
    /// regions and sRTACtl held stays, byte for byte, and the rings are the
    /// ones of a knob-off rig that saw no such words.
    #[test]
    fn without_the_knob_a_rebuilt_hwrt_slot_leaves_the_rta_words_alone() {
        let seeded: Vec<u32> = (0..RTA_MAX_RTS as u32).map(|i| 5 + i).collect();
        let mut t = rig(0);
        let hrts = rebuild_member0(&mut t, |t| {
            for i in 0..RTA_MAX_RTS {
                t.mem[RTA0P as usize / 4 + i] = seeded[i];
                t.mem[RTA0V as usize / 4 + i] = seeded[i];
            }
        });
        let fa = |o: u32| t.k.heap_fwaddr(o);
        assert_eq!(hrts, [fa(HRT0), fa(HRT1), fa(HRT0)], "kick 3 rebuilds member 0; log:\n{}", t.log());
        assert_eq!(t.words(RTA0P as usize, RTA_MAX_RTS), seeded);
        assert_eq!(t.words(RTA0V as usize, RTA_MAX_RTS), seeded);
        assert_eq!(t.words(HRT0 as usize + HWRTDATA_RTA_CTL, HWRTDATA_RTA_CTL_SIZE / 4), [0; 8]);
        let mut z = rig(0);
        rebuild_member0(&mut z, |_| {});
        assert_eq!(t.cmds(GCCCB, t.r.gwo), z.cmds(GCCCB, z.r.gwo), "knob off: the geometry CCB");
        assert_eq!(t.cmds(FCCCB, t.r.fwo), z.cmds(FCCCB, z.r.fwo), "knob off: the fragment CCB");
        // The HWRT data and common of the rebuilt member, the same bytes.
        let n = (RTA0V - HC0) as usize / 4;
        assert_eq!(t.words(HC0 as usize, n), z.words(HC0 as usize, n));
    }

    /// The commands of a client CCB between two offsets, as (offset, type,
    /// size): the wrap tests read a ring that did wrap.
    fn ring_walk(t: &Rig, ring: u32, from: u32, to: u32) -> Vec<(u32, u32, u32)> {
        let mut out = Vec::new();
        let mut o = from;
        while o < to {
            let b = (ring + o) as usize / 4;
            out.push((o, t.mem[b], t.mem[b + 1]));
            o += 16 + t.mem[b + 1];
        }
        out
    }

    /// The fragment kick's group at the end of the ring, knob on and off.
    /// The firmware reads a command whole, so a group that does not fit is
    /// preceded by a PADDING command that runs to the end of the ring (its
    /// size field the bytes after its header: rgxfwif's PADDING, "skip
    /// without action"), and the group starts at 0. Knob off the group is
    /// today's 400 bytes, knob on 800, or 400 for a kick without a 3D_PR.
    #[test]
    fn a_fragment_group_at_the_ring_end_follows_a_padding_command() {
        let off_types = [CCB_CMD_TYPE_FENCE, CCB_CMD_TYPE_3D, CCB_CMD_TYPE_UPDATE];
        let on_types = [CCB_CMD_TYPE_FENCE_PR, CCB_CMD_TYPE_3D_PR, CCB_CMD_TYPE_UPDATE]
            .into_iter()
            .chain(off_types)
            .collect::<Vec<_>>();
        for (knob, c, group, group_types) in [
            (0u32, kick(1), FRAG_BYTES[0], &off_types[..]),
            (1, kick(1), FRAG_BYTES[1], &on_types[..]),
            (1, unfilled(1), FRAG_BYTES[0], &off_types[..]),
        ] {
            for room in [group - 16, group / 2, 16] {
                let mut t = rig(knob);
                t.r.fwo = CCCB_SIZE - room;
                submit_ok(&mut t, &c);
                assert_eq!(t.r.fwo, group, "knob {knob} room {room}: the group starts at 0");
                let pad = ring_walk(&t, FCCCB, CCCB_SIZE - room, CCCB_SIZE);
                assert_eq!(pad, [(CCCB_SIZE - room, CCB_CMD_TYPE_PADDING, room - 16)], "knob {knob} room {room}");
                assert_eq!(t.types(FCCCB, t.r.fwo), group_types, "knob {knob} room {room}");
                let body = FCCCB + CCCB_SIZE - room + 16;
                assert!(t.words(body as usize, (room as usize - 16) / 4).iter().all(|&w| w == 0));
                assert_eq!(t.words((FCCCB + CCCB_SIZE) as usize, 4), [0; 4], "knob {knob} room {room}");
            }
        }
    }

    /// A group that fits to the last byte is not padded: knob off with 400
    /// bytes of room, knob on with 800. A following kick must start at 0
    /// without writing a zero-length padding header past the ring.
    #[test]
    fn a_fragment_group_that_fits_exactly_is_not_padded_and_the_next_kick_wraps() {
        for (knob, group) in [(0u32, FRAG_BYTES[0]), (1, FRAG_BYTES[1])] {
            let mut t = rig(knob);
            t.r.fwo = CCCB_SIZE - group;
            let (mut f1, mut f2) = (0u32, 0u32);
            assert_eq!(submit(&mut t.k, &mut t.r, &kick(1), &mut f1), 0, "log:\n{}", t.log());
            let walk = ring_walk(&t, FCCCB, CCCB_SIZE - group, CCCB_SIZE);
            assert!(walk.iter().all(|c| c.1 != CCB_CMD_TYPE_PADDING), "knob {knob}: {walk:?}");
            assert_eq!(walk.len(), if knob == 1 { 6 } else { 3 });
            let end = t.r.fwo;
            assert!(end == CCCB_SIZE || end == 0, "knob {knob}: write offset {end}");
            assert_eq!(submit(&mut t.k, &mut t.r, &kick(2), &mut f2), 0, "log:\n{}", t.log());
            assert_eq!(t.r.fwo, group, "knob {knob}: the second kick's group starts at 0");
            assert_eq!(t.words((FCCCB + CCCB_SIZE) as usize, 4), [0; 4], "knob {knob}: nothing past the ring");
            assert_eq!(t.cmds(FCCCB, group).len(), if knob == 1 { 6 } else { 3 });
        }
    }

    /// The geometry ring wraps the same way (knob on 144 bytes, off 112).
    #[test]
    fn a_geometry_group_at_the_ring_end_follows_a_padding_command() {
        for (knob, group) in [(0u32, GEOM_BYTES[0]), (1, GEOM_BYTES[1])] {
            let mut t = rig(knob);
            let room = group - 16;
            t.r.gwo = CCCB_SIZE - room;
            let mut f = 0u32;
            assert_eq!(submit(&mut t.k, &mut t.r, &kick(1), &mut f), 0, "log:\n{}", t.log());
            assert_eq!(t.r.gwo, group);
            assert_eq!(
                ring_walk(&t, GCCCB, CCCB_SIZE - room, CCCB_SIZE),
                [(CCCB_SIZE - room, CCB_CMD_TYPE_PADDING, room - 16)]
            );
            assert_eq!(t.types(GCCCB, t.r.gwo).len(), if knob == 1 { 3 } else { 2 });
        }
    }

    // ---- ui32ExtJobRef (docs/notes/pvr-hwperf.md, "Still to do") ----

    /// The header dword `i` (0 type, 1 size, 2 ext job ref, 3 int job ref)
    /// of every command written into a client CCB so far.
    fn header_dw(t: &Rig, ring: u32, woff: u32, i: usize) -> Vec<u32> {
        let mut out = Vec::new();
        let mut o = 0u32;
        while o < woff {
            let b = (ring + o) as usize / 4;
            out.push(t.mem[b + i]);
            o += CCB_CMD_HEADER_SIZE as u32 + t.mem[b + 1];
        }
        out
    }

    /// FNV-1a over the whole carveout with every client-CCB command's
    /// `ui32ExtJobRef` dword set to zero.
    fn carveout_hash_without_ext_job_ref(t: &Rig) -> u64 {
        let mut mem = t.mem.clone();
        for (ring, woff) in [(GCCCB, t.r.gwo), (FCCCB, t.r.fwo)] {
            let mut o = 0u32;
            while o < woff {
                let b = (ring + o) as usize / 4;
                mem[b + CCB_CMD_HEADER_EXT_JOB_REF / 4] = 0;
                o += CCB_CMD_HEADER_SIZE as u32 + mem[b + 1];
            }
        }
        mem.iter()
            .flat_map(|w| w.to_le_bytes())
            .fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
    }

    /// Three kicks, knob off and on: every command a kick writes (GEOM and
    /// its UPDATEs; FENCE_PR, 3D_PR, FENCE, 3D and UPDATEs) carries the
    /// kick's seq in `ui32ExtJobRef`, so consecutive kicks carry consecutive
    /// refs, the same number as the kick's fence and kick_times' seq.
    /// `ui32IntJobRef` (the services' own) stays zero.
    #[test]
    fn each_kick_writes_its_seq_as_the_ext_job_ref() {
        for (knob, per) in [(0u32, [2usize, 3]), (1, [3, 6])] {
            let mut t = rig(knob);
            for tag in 1..=3u32 {
                let mut f = 0u32;
                assert_eq!(submit(&mut t.k, &mut t.r, &kick(tag), &mut f), 0, "log:\n{}", t.log());
                assert_eq!(f, tag);
            }
            for ((ring, woff), n) in [(GCCCB, t.r.gwo), (FCCCB, t.r.fwo)].into_iter().zip(per) {
                let want: Vec<u32> = (1..=3u32).flat_map(|s| core::iter::repeat_n(s, n)).collect();
                assert_eq!(
                    header_dw(&t, ring, woff, CCB_CMD_HEADER_EXT_JOB_REF / 4),
                    want,
                    "knob {knob}, ring {ring:#x}"
                );
                assert_eq!(header_dw(&t, ring, woff, 3), vec![0; 3 * n], "knob {knob}, ring {ring:#x}");
            }
        }
    }

    /// Apart from the `ui32ExtJobRef` dwords, the carveout after three kicks
    /// (knob off and on) is the bytes the code wrote before the field was
    /// written: the knob-off hash was taken from the parent of the commit
    /// that added the write, where the field was zero. The knob-on ones, of
    /// kicks with partial-render state and of depth-only kicks, were taken
    /// from the parent of the commit that queues no 3D_PR for a kick that
    /// stores colour without that state: these two kinds did not move.
    #[test]
    fn apart_from_the_ext_job_ref_every_byte_is_as_before() {
        type Kind = fn(u32) -> PvrRenderKick;
        let kinds: [(u32, Kind, u64); 3] =
            [(0, kick, 5242436709775769920), (1, kick, 18423015104311082149), (1, depth_only, 11193434071246348301)];
        for (knob, kind, before) in kinds {
            let mut t = rig(knob);
            for tag in 1..=3u32 {
                submit_ok(&mut t, &kind(tag));
            }
            assert_eq!(carveout_hash_without_ext_job_ref(&t), before, "knob {knob}");
        }
    }

    // ---- the geometry's fence (`PvrRenderFragRegs::geom_after`) --------------------

    /// `kick(tag)` whose vertex stage samples what kick `after` writes.
    fn kick_after(tag: u32, after: u32) -> PvrRenderKick {
        let mut c = kick(tag);
        c.frag.geom_after = after;
        c
    }
    /// The firmware completes kick `fence` (nothing waits).
    fn fw_completes(t: &mut Rig, fence: u32) {
        t.mem[FUFO as usize / 4] = fence;
    }
    /// The two client CCBs' bytes written so far.
    fn ring_bytes(t: &Rig) -> (Vec<u32>, Vec<u32>) {
        let words = |ring: u32, woff: u32| t.mem[ring as usize / 4..(ring + woff) as usize / 4].to_vec();
        (words(GCCCB, t.r.gwo), words(FCCCB, t.r.fwo))
    }

    /// Kicks 1 and 2 in flight, kick 3's vertex stage samples kick 1's
    /// target: its geometry command is queued behind a FENCE on the fragment
    /// fence word holding 2 (the kick before it: an equality the firmware
    /// cannot miss, and kick 1 has completed by then). The fragment CCB and
    /// the kicks before it are what they are without the field.
    #[test]
    fn a_geometry_that_samples_a_kick_in_flight_is_queued_behind_a_fence() {
        for knob in [0u32, 1] {
            let (mut t, mut plain) = (rig(knob), rig(knob));
            for (tag, after) in [(1, 0), (2, 0), (3, 1)] {
                assert_eq!(submit_ok(&mut t, &kick_after(tag, after)), tag);
                assert_eq!(submit_ok(&mut plain, &kick(tag)), tag);
            }
            let k = knob as usize;
            assert_eq!((t.r.gwo, t.r.fwo), (3 * GEOM_BYTES[k] + 32, 3 * FRAG_BYTES[k]), "knob {knob}");
            let g = t.cmds(GCCCB, t.r.gwo);
            let per = GEOM_BYTES[k] as usize / 32 - 2 + 1; // GEOM and its UPDATE(s)
            let mut want = vec![CCB_CMD_TYPE_GEOM];
            want.resize(per, CCB_CMD_TYPE_UPDATE);
            let mut types = [want.clone(), want.clone()].concat();
            types.push(CCB_CMD_TYPE_FENCE);
            types.extend(&want);
            assert_eq!(g.iter().map(|c| c.0).collect::<Vec<_>>(), types, "knob {knob}");
            // The FENCE: 16 bytes, {the fragment fence word, 3 - 1}, and the
            // kick's job reference like its other commands.
            let fence = &g[2 * per];
            assert_eq!((fence.1, Rig::ufo(&fence.2)), (16, (t.k.heap_fwaddr(FUFO), 2)), "knob {knob}");
            assert_eq!(header_dw(&t, GCCCB, t.r.gwo, CCB_CMD_HEADER_EXT_JOB_REF / 4)[2 * per], 3);
            // Everything else is the bytes of three kicks that name nothing.
            let ((g_t, f_t), (g_p, f_p)) = (ring_bytes(&t), ring_bytes(&plain));
            let at = 2 * GEOM_BYTES[k] as usize / 4;
            assert_eq!(g_t[..at], g_p[..at], "knob {knob}: kicks 1 and 2");
            assert_eq!(g_t[at + 8..], g_p[at..], "knob {knob}: kick 3's GEOM and UPDATE(s)");
            assert_eq!(f_t, f_p, "knob {knob}: the fragment CCB");
        }
    }

    /// No command is added when the kick named has completed, when none is
    /// named, or when the name cannot be an earlier kick: the carveout is
    /// then byte for byte that of kicks without the field.
    #[test]
    fn a_geometry_that_samples_a_completed_kick_or_none_writes_no_fence() {
        for knob in [0u32, 1] {
            let mut plain = rig(knob);
            for tag in 1..=3 {
                if tag == 3 {
                    fw_completes(&mut plain, 1);
                }
                submit_ok(&mut plain, &kick(tag));
            }
            // kick 3 names: kick 1 (completed), itself, a kick not yet
            // submitted
            for after in [1u32, 3, 4, u32::MAX] {
                let mut t = rig(knob);
                submit_ok(&mut t, &kick(1));
                submit_ok(&mut t, &kick(2));
                fw_completes(&mut t, 1);
                submit_ok(&mut t, &kick_after(3, after));
                assert_eq!((t.r.gwo, t.r.fwo), (plain.r.gwo, plain.r.fwo), "knob {knob}, after {after}");
                assert_eq!(t.mem, plain.mem, "knob {knob}, after {after}");
            }
            // ... and kick 2, which has not: the fence.
            let mut t = rig(knob);
            submit_ok(&mut t, &kick(1));
            submit_ok(&mut t, &kick(2));
            fw_completes(&mut t, 1);
            submit_ok(&mut t, &kick_after(3, 2));
            assert_eq!(t.r.gwo, plain.r.gwo + 32, "knob {knob}");
            // The first kick of all names nothing a fence could test.
            let (mut t, mut plain) = (rig(knob), rig(knob));
            submit_ok(&mut t, &kick_after(1, 1));
            submit_ok(&mut plain, &kick(1));
            assert_eq!(t.mem, plain.mem, "knob {knob}");
        }
    }

    /// The firmware's two queues, modelled as the tests above model them (a
    /// FENCE passes at its value only, an equality): with kicks 1 to 4 in
    /// flight and kick 4's vertex stage sampling kick 1's or kick 2's
    /// target, every order the two queues can run in runs all eight phases,
    /// and kick 4's geometry never before the fragment phase of the kick it
    /// names. A FENCE on the named kick's own value would be missed in some
    /// orders (the word has moved on): the reason the command tests seq - 1.
    #[test]
    fn in_every_order_of_the_two_queues_the_fenced_geometry_runs_after_the_fragment_it_names() {
        use std::collections::BTreeMap;
        type Cmds = Vec<(u32, u32, Vec<u32>)>;
        /// One queue's commands by kick: [FENCE*, job, UPDATE*].
        fn by_kick(cmds: Cmds, job: u32) -> Vec<Cmds> {
            let mut out: Vec<Cmds> = Vec::new();
            for c in cmds {
                let has_job = out.last().is_some_and(|k| k.iter().any(|x| x.0 == job));
                if out.is_empty() || (has_job && (c.0 == CCB_CMD_TYPE_FENCE || c.0 == job)) {
                    out.push(Vec::new());
                }
                out.last_mut().unwrap().push(c);
            }
            out
        }
        /// Run one kick of a queue if its fences hold; its UPDATEs then.
        fn run(w: &mut BTreeMap<u32, u32>, k: &Cmds) -> bool {
            let get = |w: &BTreeMap<u32, u32>, a: u32| w.get(&a).copied().unwrap_or(0);
            if k.iter().any(|c| c.0 == CCB_CMD_TYPE_FENCE && get(w, c.2[0]) != c.2[1]) {
                return false;
            }
            for c in k.iter().filter(|c| c.0 == CCB_CMD_TYPE_UPDATE) {
                w.insert(c.2[0], c.2[1]);
            }
            true
        }
        /// Every order from (gi, fi) on: the orders that ran everything.
        fn walk(
            g: &[Cmds],
            f: &[Cmds],
            (gi, fi): (usize, usize),
            w: &BTreeMap<u32, u32>,
            named: usize,
            ends: &mut u32,
        ) -> Result<(), String> {
            if gi == g.len() && fi == f.len() {
                *ends += 1;
                return Ok(());
            }
            let mut moved = false;
            if gi < g.len() {
                let mut w2 = w.clone();
                if run(&mut w2, &g[gi]) {
                    if gi + 1 == g.len() && fi < named {
                        return Err(format!("geometry {} ran with {fi} fragment phases done", gi + 1));
                    }
                    moved = true;
                    walk(g, f, (gi + 1, fi), &w2, named, ends)?;
                }
            }
            if fi < f.len() {
                let mut w2 = w.clone();
                if run(&mut w2, &f[fi]) {
                    moved = true;
                    walk(g, f, (gi, fi + 1), &w2, named, ends)?;
                }
            }
            if moved {
                Ok(())
            } else {
                Err(format!("neither queue moves at geometry {gi}, fragment {fi}"))
            }
        }
        for named in [1u32, 2, 3] {
            let mut t = rig(0);
            for (tag, after) in [(1, 0), (2, 0), (3, 0), (4, named)] {
                submit_ok(&mut t, &kick_after(tag, after));
            }
            let g = by_kick(t.cmds(GCCCB, t.r.gwo), CCB_CMD_TYPE_GEOM);
            let f = by_kick(t.cmds(FCCCB, t.r.fwo), CCB_CMD_TYPE_3D);
            assert_eq!((g.len(), f.len()), (4, 4));
            assert_eq!(g[3][0].0, CCB_CMD_TYPE_FENCE, "kick 4's geometry is fenced");
            let mut ends = 0;
            let r = walk(&g, &f, (0, 0), &BTreeMap::new(), named as usize, &mut ends);
            assert_eq!(r, Ok(()), "kick 4 samples kick {named}");
            assert!(ends > 0);

            // The same queues with the FENCE on the named kick's own value:
            // an order exists in which the word has passed it.
            let mut naive = g.clone();
            naive[3][0].2[1] = named;
            let r = walk(&naive, &f, (0, 0), &BTreeMap::new(), named as usize, &mut 0);
            assert_eq!(r.is_err(), named != 3, "kick 4 samples kick {named}: {r:?}");
        }
    }

    // ---- the chain's fence (`PvrRenderKick::tq_after`, `tq_geom`) ------------------

    /// The transfer context's fence word in these tests (a firmware address).
    #[cfg(feature = "pvr-tq-fence")]
    const TQW: u32 = 0x0e00_1230;

    /// `kick(tag)` behind the transfer fence `tq_after`, its geometry too
    /// with `tq_geom`.
    fn kick_tq(tag: u32, tq_after: u32, tq_geom: u32) -> PvrRenderKick {
        let mut c = kick(tag);
        (c.tq_after, c.tq_geom) = (tq_after, tq_geom);
        c
    }

    /// A kick that names a transfer fence: the FENCE before its 3D tests two
    /// words, the kick's geometry fence word for its own number and the
    /// transfer context's fence word for the value named. The command keeps
    /// its size, and every other byte of the two rings is that of a kick
    /// that names nothing.
    #[cfg(feature = "pvr-tq-fence")]
    #[test]
    fn a_kick_behind_a_chain_tests_the_transfer_fence_word_in_its_fragment_fence() {
        for knob in [0u32, 1] {
            let (mut t, mut plain) = (rig(knob), rig(knob));
            set_tq_fence_word(TQW);
            for (tag, tq) in [(1, 0), (2, 7)] {
                assert_eq!(submit_ok(&mut t, &kick_tq(tag, tq, 0)), tag);
                assert_eq!(submit_ok(&mut plain, &kick(tag)), tag);
            }
            let k = knob as usize;
            assert_eq!((t.r.gwo, t.r.fwo), (2 * GEOM_BYTES[k], 2 * FRAG_BYTES[k]), "knob {knob}: no byte more");
            let gufo_fa = t.k.heap_fwaddr(GUFO) + geom_ufo_slot(2) * 4;
            let f = t.cmds(FCCCB, t.r.fwo);
            let fences: Vec<&(u32, u32, Vec<u32>)> = f.iter().filter(|c| c.0 == CCB_CMD_TYPE_FENCE).collect();
            assert_eq!(fences.len(), 2, "knob {knob}: one FENCE a kick");
            assert_eq!((fences[0].1, fences[0].2[2], fences[0].2[3]), (16, 0, 0), "knob {knob}: kick 1 names nothing");
            assert_eq!((fences[1].1, &fences[1].2[..]), (16, &[gufo_fa, 2, TQW, 7][..]), "knob {knob}: kick 2");
            // the FENCE is the command before the 3D
            let at = f.iter().rposition(|c| c.0 == CCB_CMD_TYPE_3D).unwrap();
            assert_eq!(f[at - 1].2, fences[1].2, "knob {knob}");
            // nothing else differs: the geometry ring, and the fragment
            // ring but for the second UFO
            let ((g_t, mut f_t), (g_p, f_p)) = (ring_bytes(&t), ring_bytes(&plain));
            assert_eq!(g_t, g_p, "knob {knob}: the geometry CCB");
            let differ: Vec<usize> = (0..f_t.len()).filter(|&i| f_t[i] != f_p[i]).collect();
            assert_eq!(differ.len(), 2, "knob {knob}: the second UFO's two words");
            assert_eq!((differ[1], [f_t[differ[0]], f_t[differ[1]]]), (differ[0] + 1, [TQW, 7]), "knob {knob}");
            (f_t[differ[0]], f_t[differ[1]]) = (0, 0);
            assert_eq!(f_t, f_p, "knob {knob}");
        }
    }

    /// `tq_geom`: the geometry command is queued behind a FENCE on the
    /// transfer fence word too. Alone it is a FENCE of its own; with the
    /// geometry's fence on an earlier kick (`geom_after`) the one FENCE
    /// tests both words.
    #[cfg(feature = "pvr-tq-fence")]
    #[test]
    fn a_geometry_that_samples_a_chain_in_flight_is_queued_behind_the_transfer_fence() {
        for knob in [0u32, 1] {
            let k = knob as usize;
            let per = GEOM_BYTES[k] as usize / 32 - 2 + 1; // GEOM and its UPDATE(s)
            let fufo_fa = rig(knob).k.heap_fwaddr(FUFO);

            // alone
            let (mut t, mut plain) = (rig(knob), rig(knob));
            set_tq_fence_word(TQW);
            for (tag, tq) in [(1, 0), (2, 9)] {
                submit_ok(&mut t, &kick_tq(tag, tq, tq));
                submit_ok(&mut plain, &kick_tq(tag, tq, 0));
            }
            assert_eq!((t.r.gwo, t.r.fwo), (2 * GEOM_BYTES[k] + 32, 2 * FRAG_BYTES[k]), "knob {knob}");
            let g = t.cmds(GCCCB, t.r.gwo);
            assert_eq!(g[per].0, CCB_CMD_TYPE_FENCE, "knob {knob}: before kick 2's GEOM");
            assert_eq!((g[per].1, &g[per].2[..]), (16, &[TQW, 9, 0, 0][..]), "knob {knob}");
            assert_eq!(g[per + 1].0, CCB_CMD_TYPE_GEOM, "knob {knob}");
            assert_eq!(header_dw(&t, GCCCB, t.r.gwo, CCB_CMD_HEADER_EXT_JOB_REF / 4)[per], 2);
            let ((g_t, f_t), (g_p, f_p)) = (ring_bytes(&t), ring_bytes(&plain));
            let at = GEOM_BYTES[k] as usize / 4;
            assert_eq!(g_t[..at], g_p[..at], "knob {knob}: kick 1");
            assert_eq!(g_t[at + 8..], g_p[at..], "knob {knob}: kick 2's GEOM and UPDATE(s)");
            assert_eq!(f_t, f_p, "knob {knob}: the fragment CCB of the kick without tq_geom");

            // with the geometry's fence on kick 1, in flight
            let mut t = rig(knob);
            set_tq_fence_word(TQW);
            submit_ok(&mut t, &kick(1));
            submit_ok(&mut t, &kick(2));
            let mut c = kick_tq(3, 9, 1);
            c.frag.geom_after = 1;
            submit_ok(&mut t, &c);
            assert_eq!(t.r.gwo, 3 * GEOM_BYTES[k] + 32, "knob {knob}: one FENCE for both");
            let g = t.cmds(GCCCB, t.r.gwo);
            assert_eq!(g[2 * per].0, CCB_CMD_TYPE_FENCE, "knob {knob}");
            assert_eq!(&g[2 * per].2[..], &[fufo_fa, 2, TQW, 9][..], "knob {knob}");
            assert_eq!(g.iter().filter(|c| c.0 == CCB_CMD_TYPE_FENCE).count(), 1, "knob {knob}");
        }
    }

    /// Nothing is added for a kick that names no transfer fence (`tq_geom`
    /// alone says nothing), or before any chain has named the word.
    #[cfg(feature = "pvr-tq-fence")]
    #[test]
    fn a_kick_that_names_no_transfer_fence_or_before_any_chain_is_the_kick_without_the_fields() {
        for knob in [0u32, 1] {
            let mut plain = rig(knob);
            submit_ok(&mut plain, &kick(1));
            for (word, tq_after, tq_geom) in [(TQW, 0, 1), (0, 5, 1), (0, 5, 0)] {
                let mut t = rig(knob);
                set_tq_fence_word(word);
                submit_ok(&mut t, &kick_tq(1, tq_after, tq_geom));
                assert_eq!(t.mem, plain.mem, "knob {knob}: word {word:#x}, tq_after {tq_after}, tq_geom {tq_geom}");
            }
        }
    }

    /// A build without `pvr-tq-fence` does not read the two fields.
    #[cfg(not(feature = "pvr-tq-fence"))]
    #[test]
    fn without_the_feature_the_transfer_fence_fields_are_not_read() {
        let (mut t, mut plain) = (rig(0), rig(0));
        submit_ok(&mut t, &kick_tq(1, 5, 1));
        submit_ok(&mut plain, &kick(1));
        assert_eq!(t.mem, plain.mem);
    }

    /// The firmware's three queues with every test an equality (a FENCE
    /// passes when each of its words holds its value): the geometry and
    /// fragment CCBs as [`submit`] writes them, and the transfer CCB as
    /// `transfer::submit_chain` does (a FENCE on the render fence word for
    /// the kick the chain runs after, then a job and the UPDATE of the
    /// transfer fence word a level).
    ///
    /// Kicks 1 and 2, a chain of three levels after kick 2, kick 3 (its
    /// vertex stage samples the chain), a chain of two levels after kick 3
    /// and kick 4 (its vertex stage samples the second chain and kick 3's
    /// target), every kick submitted at once. In every order the
    /// three queues can run in, everything runs, no fragment phase runs
    /// before the chains queued before its kick, and no fenced geometry
    /// either: so the chains' own FENCE on the render fence word is never
    /// missed, although later kicks were already queued.
    ///
    /// Without the kicks naming the chains, some order passes the value a
    /// chain waits for and the transfer queue never moves: the CPU wait the
    /// feature replaces was what prevented it.
    #[cfg(feature = "pvr-tq-fence")]
    #[test]
    fn in_every_order_of_the_three_queues_a_kick_runs_after_the_chains_queued_before_it() {
        use std::collections::BTreeMap;
        type Cmd = (u32, u32, Vec<u32>);
        type Words = BTreeMap<u32, u32>;
        const JOB_TQ: u32 = 0xffff_0001; // a transfer job, which no ring of the rig holds
        /// One queue's commands by job: [FENCE*, job, UPDATE*].
        fn by_job(cmds: Vec<Cmd>, job: u32) -> Vec<Vec<Cmd>> {
            let mut out: Vec<Vec<Cmd>> = Vec::new();
            for c in cmds {
                let has_job = out.last().is_some_and(|k| k.iter().any(|x| x.0 == job));
                if out.is_empty() || (has_job && (c.0 == CCB_CMD_TYPE_FENCE || c.0 == job)) {
                    out.push(Vec::new());
                }
                out.last_mut().unwrap().push(c);
            }
            out
        }
        /// Run one job of a queue if its fences hold; its UPDATEs then.
        fn run(w: &mut Words, k: &[Cmd]) -> bool {
            let holds = |u: &[u32]| u[0] == 0 || w.get(&u[0]).copied().unwrap_or(0) == u[1];
            if k.iter().any(|c| c.0 == CCB_CMD_TYPE_FENCE && !c.2.chunks(2).all(holds)) {
                return false;
            }
            for c in k.iter().filter(|c| c.0 == CCB_CMD_TYPE_UPDATE) {
                w.insert(c.2[0], c.2[1]);
            }
            true
        }
        struct Queues {
            g: Vec<Vec<Cmd>>,
            f: Vec<Vec<Cmd>>,
            q: Vec<Vec<Cmd>>,
            /// The transfer jobs that must have run before kick i + 1's
            /// fragment phase, and before its geometry.
            frag_after: Vec<usize>,
            geom_after: Vec<usize>,
        }
        /// Every order from `at` on: Ok(the orders that ran everything).
        fn walk(x: &Queues, at: (usize, usize, usize), w: &Words) -> Result<u32, String> {
            let (gi, fi, qi) = at;
            if gi == x.g.len() && fi == x.f.len() && qi == x.q.len() {
                return Ok(1);
            }
            let mut ends = 0;
            let mut moved = false;
            if gi < x.g.len() {
                let mut w2 = w.clone();
                if run(&mut w2, &x.g[gi]) {
                    if qi < x.geom_after[gi] {
                        return Err(format!("geometry {} ran with {qi} transfer jobs done", gi + 1));
                    }
                    moved = true;
                    ends += walk(x, (gi + 1, fi, qi), &w2)?;
                }
            }
            if fi < x.f.len() && fi < gi {
                // (a 3D's FENCE on its geometry word holds only after the
                // geometry: fi < gi is what that FENCE gives)
                let mut w2 = w.clone();
                if run(&mut w2, &x.f[fi]) {
                    if qi < x.frag_after[fi] {
                        return Err(format!("fragment {} ran with {qi} transfer jobs done", fi + 1));
                    }
                    moved = true;
                    ends += walk(x, (gi, fi + 1, qi), &w2)?;
                }
            }
            if qi < x.q.len() {
                let mut w2 = w.clone();
                if run(&mut w2, &x.q[qi]) {
                    moved = true;
                    ends += walk(x, (gi, fi, qi + 1), &w2)?;
                }
            }
            if moved {
                Ok(ends)
            } else {
                Err(format!("no queue moves at geometry {gi}, fragment {fi}, transfer {qi}"))
            }
        }
        /// The queues of the scene; `named`: the kicks name the chains.
        fn scene(named: bool) -> Queues {
            let mut t = rig(0);
            set_tq_fence_word(TQW);
            let fufo_fa = t.k.heap_fwaddr(FUFO);
            let n = |v: u32| if named { v } else { 0 };
            submit_ok(&mut t, &kick(1));
            submit_ok(&mut t, &kick(2));
            // chain 1: fences 1..=3, after kick 2
            submit_ok(&mut t, &kick_tq(3, n(3), n(1)));
            // chain 2: fences 4..=5, after kick 3
            let mut k4 = kick_tq(4, n(5), n(1));
            k4.frag.geom_after = 3;
            submit_ok(&mut t, &k4);
            let mut q: Vec<Cmd> = Vec::new();
            for (after, fences) in [(2u32, 1u32..=3), (3, 4..=5)] {
                q.push((CCB_CMD_TYPE_FENCE, 16, vec![fufo_fa, after, 0, 0]));
                for f in fences {
                    q.push((JOB_TQ, 16, vec![0; 4]));
                    q.push((CCB_CMD_TYPE_UPDATE, 16, vec![TQW, f, 0, 0]));
                }
            }
            Queues {
                g: by_job(t.cmds(GCCCB, t.r.gwo), CCB_CMD_TYPE_GEOM),
                f: by_job(t.cmds(FCCCB, t.r.fwo), CCB_CMD_TYPE_3D),
                q: by_job(q, JOB_TQ),
                frag_after: vec![0, 0, 3, 5],
                geom_after: vec![0, 0, 3, 5],
            }
        }
        let x = scene(true);
        assert_eq!((x.g.len(), x.f.len(), x.q.len()), (4, 4, 5));
        let ends = walk(&x, (0, 0, 0), &Words::new());
        assert!(matches!(ends, Ok(n) if n > 1), "{ends:?}");

        // the same kicks naming no chain: an order exists that is wrong
        let r = walk(&scene(false), (0, 0, 0), &Words::new());
        assert!(r.is_err(), "{r:?}");
    }

    // ---- the wrap of the 32-bit fence (issue #29208) --------------------------------

    /// Every kick up to `seq` was submitted and has completed.
    fn start_at(t: &mut Rig, seq: u32) {
        t.r.seq = seq;
        fw_completes(t, seq);
        t.mem[(GUFO + 4 * GEOM_UFO_SLOTS) as usize / 4] = seq;
    }

    /// Kicks from u32::MAX - 2 to 5, at most three in flight, each sampling
    /// the target of the kick two before it. No kick is 0; every geometry is
    /// behind a FENCE on the kick just before it, a value the fence word
    /// takes (u32::MAX for kick 1, not 0), and with the knob so are its
    /// partial-render words; no render target is waited for.
    #[test]
    fn a_geometry_fence_names_the_kick_before_across_the_wrap() {
        for knob in [0u32, 1] {
            let mut t = rig(knob);
            start_at(&mut t, u32::MAX - 3);
            let mut f: Vec<u32> = vec![u32::MAX - 3];
            for n in 1..=8usize {
                if n > 3 {
                    fw_completes(&mut t, f[n - 3]);
                }
                let after = if n > 2 { f[n - 2] } else { 0 };
                let fence = submit_ok(&mut t, &kick_after(n as u32, after));
                f.push(fence);
            }
            let m = u32::MAX;
            assert_eq!(f, [m - 3, m - 2, m - 1, m, 1, 2, 3, 4, 5], "knob {knob}");
            let g = t.cmds(GCCCB, t.r.gwo);
            let word = t.k.heap_fwaddr(FUFO);
            let fences: Vec<_> = g.iter().filter(|c| c.0 == CCB_CMD_TYPE_FENCE).map(|c| Rig::ufo(&c.2)).collect();
            let want: Vec<_> = f[2..8].iter().map(|&prev| (word, prev)).collect();
            assert_eq!(fences, want, "knob {knob}: kicks 3 to 8 sample a kick in flight");
            if knob == 1 {
                let pr: Vec<u32> = g.iter().filter(|c| c.0 == CCB_CMD_TYPE_GEOM).map(|c| c.2[14]).collect();
                assert_eq!(pr, f[..8], "the geometry timeline while each geometry runs");
            }
            assert_eq!(t.r.hwrt_busy_reuse, 0);
            assert!(!t.log().contains("cannot complete"), "knob {knob}: log:\n{}", t.log());
        }
    }

    /// A geometry fence slot is not overwritten while the kick that used it
    /// last is in flight. The wrap leaves 0 out, so a slot used on both sides
    /// of it comes round after 15 kicks, not 16.
    #[test]
    fn the_geometry_slot_throttle_holds_across_the_wrap() {
        for (start, free) in [(0u32, 16), (100, 16), (u32::MAX - 3, 15), (u32::MAX, 16)] {
            let mut t = rig(0);
            start_at(&mut t, start);
            for n in 1..=free {
                submit_ok(&mut t, &kick(n));
                t.r.hwrt.iter_mut().for_each(|s| s.last_seq = 0); // no wait for a render target
            }
            assert_eq!(t.log().matches("throttle").count(), 0, "from {start}: log:\n{}", t.log());
            let (oldest, mut fence) = (next_seq(start), 0);
            let rc = submit(&mut t.k, &mut t.r, &kick(99), &mut fence);
            assert_eq!(rc, -errno::ESHUTDOWN, "from {start}: nothing completes, so the throttle's wait stops");
            let want = format!("render: fence {oldest} (geometry UFO ring throttle) cannot complete");
            assert!(t.log().contains(&want), "from {start}: no {want:?} in\n{}", t.log());
        }
    }

    /// A render target is free once its last kick has completed, whatever
    /// that kick's age: before the wrap, or more than 2^31 kicks ago.
    #[test]
    fn a_render_target_of_an_old_kick_is_handed_out_without_a_wait() {
        for (last, now) in [(u32::MAX, 2), (u32::MAX - 1, 1), (5, 0x9000_0000), (0x1000_0000, 1)] {
            let mut t = rig(0);
            submit_ok(&mut t, &kick(1));
            submit_ok(&mut t, &kick(2));
            t.r.hwrt[..2].iter_mut().for_each(|s| s.last_seq = last);
            start_at(&mut t, now);
            let got = hwrt_get(&mut t.k, &mut t.r, KICK_W, KICK_H, 1);
            assert!(matches!(got, Some(0 | 1)), "last kick {last}, now {now}: {got:?}");
            assert!(!t.log().contains("HWRT member"), "last kick {last}, now {now}: log:\n{}", t.log());
        }
    }

    /// With every pair taken, the one recycled is the one kicked longest ago,
    /// not the one with the smallest number.
    #[test]
    fn the_pair_recycled_across_the_wrap_is_the_oldest() {
        let mut t = rig(0);
        for i in 0..HWRT_SETS {
            let s = &mut t.r.hwrt[i];
            (s.used, s.w, s.h, s.samples) = (1, 1000 + i as u32 / 2, 8, 1);
            s.last_seq = 3 + (i as u32 & 1);
        }
        (t.r.hwrt[0].last_seq, t.r.hwrt[1].last_seq) = (1, 2);
        (t.r.hwrt[2].last_seq, t.r.hwrt[3].last_seq) = (u32::MAX - 1, u32::MAX);
        start_at(&mut t, 4);
        assert_eq!(hwrt_get(&mut t.k, &mut t.r, KICK_W, KICK_H, 1), Some(2), "log:\n{}", t.log());
    }
}
