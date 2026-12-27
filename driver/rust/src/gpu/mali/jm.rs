// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The kernel side of a job-manager Mali (arch below 10; the Mali-G31 of
//! the Allwinner H618, Orange Pi Zero 2W, issues #31625 and #33058): no MCU,
//! no firmware, no command stream: the host writes a job chain's first
//! header to a job slot and polls the slot's interrupt bits.
//!
//! What it shares with the CSF kernel side ([`super`]) and how:
//!
//! | part | shared | here |
//! | --- | --- | --- |
//! | identity words at 0x0-0x18, 0x100-0x124 | [`super::ident`]'s offsets | [`JmIdent`]: the job manager's own words too (`JS_PRESENT` at 0x1c, the thread and texture words) |
//! | the model | — | [`identify_jm`]: arch 7 product 3 (the G31); [`super::identify`] still refuses it |
//! | reset | [`super::reset_polled`] (clear, command, poll) | the command encoding (0x1 soft, 0x2 hard) and panfrost's waits ([`soft_reset`]) |
//! | power blocks | [`super::block_power_on`] | L2, then shader cores, then tiler ([`power_on`]); no coherency write |
//! | page tables | [`super::pgtable`] (the walk and both leaf formats) | the format and its `AS_*` words ([`PtFormat`], [`AsConfig`]); the 32 MiB-4 GiB window ([`VA_START`], [`VA_END`]) |
//! | AS registers | [`super::mmu::as_set_config`], [`super::mmu::lock`], `mair_to_memattr` | the flush is an `AS_COMMAND` ([`as_operation`]), not the CSF's `GPU_CMD` flush |
//! | page allocator | [`super::pages::PageRuns`] | used by the OSAL of stage 6, not here |
//!
//! Sources, read as facts (register offsets, bit positions, values,
//! sequences) and cited by file and line; nothing is transcribed. Linux
//! v6.18's panfrost (drivers/gpu/drm/panfrost/, GPL-2.0-only:
//! `panfrost_regs.h`, `panfrost_gpu.c`, `panfrost_mmu.c`, `panfrost_job.c`,
//! `panfrost_features.h`, `panfrost_issues.h`, `panfrost_device.[ch]`); the
//! job header and the write-value job's layout from Mesa 26.2.1's
//! src/panfrost/genxml/v7.xml (MIT, third_party/mesa-26.2.1). The G31's
//! register values the mock answers are the unit's reads under Armbian
//! (docs/notes/pre-study-orange-pi-zero-2w.md, section 6).
//!
//! Interrupts are not used: every wait polls the raw status, as the Zephyr
//! Mali OSAL of the NanoPC-T6 does; the interrupt masks are written 0.
//!
//! The bring-up ([`probe`]) ran on the board's G31; the address space and the
//! job slots are host-verified only (against [`mock`]) until
//! `board::orangepi_zero2w_tri` runs there.
//! What the board stages settle is in docs/notes/pre-study-orange-pi-zero-2w.md,
//! "The job-manager kernel side".

use super::mmu::{
    as_set_config, lock, mair_to_memattr, mmu_as, write_cmd, AS_COMMAND_FLUSH_MEM, AS_COMMAND_FLUSH_PT,
    AS_COMMAND_UNLOCK, AS_FAULTADDRESS, AS_FAULTSTATUS, AS_TRANSCFG_ADRMODE_AARCH64_4K, AS_TRANSCFG_ADRMODE_UNMAPPED,
    AS_TRANSCFG_PTW_MEMATTR_WB, AS_TRANSCFG_PTW_RA, MMU_INT_CLEAR, MMU_INT_MASK, MMU_INT_RAWSTAT,
};
use super::pgtable::{Leaf, Prot, PtRefusal, Shape, Table, Tables, MAIR, PAGE};
use super::{
    arch_major, block_power_on, prod_major, read64, reset_polled, Block, L2On, MaliRefusal, Reset, ResetPoll,
    GPU_INT_CLEAR, GPU_INT_MASK, GPU_INT_RAWSTAT, L2_WAIT_US,
};
use crate::mmio::Mmio;

// ---- registers (panfrost_regs.h) ----

/// `GPU_JS_PRESENT` (panfrost_regs.h:22): the job slots, at the offset a
/// CSF GPU has `CSF_ID`.
pub const GPU_JS_PRESENT: usize = 0x1c;
/// `GPU_LATEST_FLUSH_ID` (:58), `GPU_FAULT_STATUS` (:63),
/// `GPU_FAULT_ADDRESS` (:64-65).
pub const GPU_LATEST_FLUSH_ID: usize = 0x38;
pub const GPU_FAULT_STATUS: usize = 0x3c;
pub const GPU_FAULT_ADDRESS: usize = 0x40;
/// `GPU_AFBC_FEATURES` (:95).
pub const GPU_AFBC_FEATURES: usize = 0x4c;
/// The thread words (:86-91).
pub const GPU_THREAD_MAX_THREADS: usize = 0xa0;
pub const GPU_THREAD_MAX_WORKGROUP_SIZE: usize = 0xa4;
pub const GPU_THREAD_MAX_BARRIER_SIZE: usize = 0xa8;
pub const GPU_THREAD_FEATURES: usize = 0xac;
pub const GPU_THREAD_TLS_ALLOC: usize = 0x310;
/// `GPU_TEXTURE_FEATURES(n)` (:93) and `GPU_JS_FEATURES(n)` (:94).
pub const fn gpu_texture_features(n: usize) -> usize {
    0xb0 + 4 * n
}
pub const fn gpu_js_features(n: usize) -> usize {
    0xc0 + 4 * n
}
/// `GPU_STACK_PRESENT` (:109).
pub const GPU_STACK_PRESENT: usize = 0xe00;
/// The shader-core and tiler power blocks (:112-155): `*_READY`,
/// `*_PWRON`, `*_PWRTRANS`.
pub const SHADER_READY: usize = 0x140;
pub const TILER_READY: usize = 0x150;
pub const SHADER_PWRON: usize = 0x180;
pub const TILER_PWRON: usize = 0x190;
pub const SHADER_PWRTRANS: usize = 0x200;
pub const TILER_PWRTRANS: usize = 0x210;
/// The implementation-specific configuration words (:173-176).
pub const GPU_JM_CONFIG: usize = 0xf00;
pub const GPU_SHADER_CONFIG: usize = 0xf04;
pub const GPU_TILER_CONFIG: usize = 0xf08;
/// `SC_TLS_HASH_ENABLE` (:205).
pub const SC_TLS_HASH_ENABLE: u32 = 1 << 17;

/// `GPU_CMD_SOFT_RESET` and `GPU_CMD_HARD_RESET` (:48-49): the job
/// manager's encoding, not the CSF's `GPU_CMD_DEF(1, n)`.
pub const CMD_SOFT_RESET: u32 = 0x01;
pub const CMD_HARD_RESET: u32 = 0x02;
/// `GPU_IRQ_MASK_ALL` (:35-42): the bits panfrost clears after a reset.
pub const GPU_IRQ_MASK_ALL: u32 = 1 | 1 << 7 | 1 << 8 | 1 << 9 | 1 << 10 | 1 << 16 | 1 << 17;

/// The job interrupt block (:227-236): bit n a slot's job chain done, bit
/// 16 + n its error.
pub const JOB_INT_RAWSTAT: usize = 0x1000;
pub const JOB_INT_CLEAR: usize = 0x1004;
pub const JOB_INT_MASK: usize = 0x1008;
pub const JOB_INT_JS_STATE: usize = 0x1010;
pub const fn job_int_done(slot: u32) -> u32 {
    1 << slot
}
pub const fn job_int_err(slot: u32) -> u32 {
    1 << (16 + slot)
}

/// A job slot's block (:238-257): `JS_BASE` 0x1800, `JS_SLOT_STRIDE` 0x80.
pub const fn js(slot: u32) -> usize {
    0x1800 + 0x80 * slot as usize
}
pub const JS_HEAD: usize = 0x00;
pub const JS_TAIL: usize = 0x08;
pub const JS_AFFINITY: usize = 0x10;
pub const JS_CONFIG: usize = 0x18;
pub const JS_COMMAND: usize = 0x20;
pub const JS_STATUS: usize = 0x24;
pub const JS_HEAD_NEXT: usize = 0x40;
pub const JS_AFFINITY_NEXT: usize = 0x50;
pub const JS_CONFIG_NEXT: usize = 0x58;
pub const JS_COMMAND_NEXT: usize = 0x60;
pub const JS_FLUSH_ID_NEXT: usize = 0x70;

/// `JS_CONFIG` fields (:260-268).
pub const JS_CONFIG_START_FLUSH_CLEAN_INVALIDATE: u32 = 3 << 8;
pub const JS_CONFIG_START_MMU: u32 = 1 << 10;
pub const JS_CONFIG_JOB_CHAIN_FLAG: u32 = 1 << 11;
pub const JS_CONFIG_END_FLUSH_CLEAN_INVALIDATE: u32 = 3 << 12;
pub const JS_CONFIG_ENABLE_FLUSH_REDUCTION: u32 = 1 << 14;
pub const fn js_config_thread_pri(n: u32) -> u32 {
    n << 16
}
/// `JS_COMMAND_*` (:270-277).
pub const JS_COMMAND_NOP: u32 = 0x00;
pub const JS_COMMAND_START: u32 = 0x01;
pub const JS_COMMAND_SOFT_STOP: u32 = 0x02;
pub const JS_COMMAND_HARD_STOP: u32 = 0x03;

/// The slots a frame uses (panfrost_job.c:106-126, `panfrost_job_get_slot`):
/// 0 fragment, 1 vertex/tiler.
pub const SLOT_FRAGMENT: u32 = 0;
pub const SLOT_VERTEX_TILER: u32 = 1;

/// Exception codes of `JS_STATUS` and `AS_FAULTSTATUS` bits 7:0
/// (panfrost_device.h:248-316): the few this module names.
pub const EXCEPTION_DONE: u32 = 0x01;
pub const EXCEPTION_TERMINATED: u32 = 0x04;
pub const EXCEPTION_ACTIVE: u32 = 0x08;
/// Above it a code is a fault (`panfrost_exception_is_fault`, :318-322).
pub const EXCEPTION_MAX_NON_FAULT: u32 = 0x3f;
/// `TRANSLATION_FAULT_0` .. `_4` (0xc0-0xc4) and `PERM_FAULT_0` .. `_3`
/// (0xc8-0xcb), `ACCESS_FLAG_0` .. `_3` (0xd8-0xdb).
pub const EXCEPTION_TRANSLATION_FAULT_0: u32 = 0xc0;
pub const EXCEPTION_PERM_FAULT_0: u32 = 0xc8;
pub const EXCEPTION_ACCESS_FLAG_0: u32 = 0xd8;

/// The name of an exception code (panfrost_device.h:248-316), without the
/// level a family of codes has in its low bits.
pub const fn exception_name(code: u32) -> &'static str {
    match code {
        0x00 => "none",
        0x01 => "DONE",
        0x02 => "INTERRUPTED",
        0x03 => "STOPPED",
        0x04 => "TERMINATED",
        0x08 => "ACTIVE",
        0x40 => "JOB_CONFIG_FAULT",
        0x41 => "JOB_POWER_FAULT",
        0x42 => "JOB_READ_FAULT",
        0x43 => "JOB_WRITE_FAULT",
        0x44 => "JOB_AFFINITY_FAULT",
        0x48 => "JOB_BUS_FAULT",
        0x50 => "INSTR_INVALID_PC",
        0x51 => "INSTR_INVALID_ENC",
        0x52 => "INSTR_TYPE_MISMATCH",
        0x53 => "INSTR_OPERAND_FAULT",
        0x54 => "INSTR_TLS_FAULT",
        0x55 => "INSTR_BARRIER_FAULT",
        0x56 => "INSTR_ALIGN_FAULT",
        0x58 => "DATA_INVALID_FAULT",
        0x59 => "TILE_RANGE_FAULT",
        0x5a => "ADDR_RANGE_FAULT",
        0x5b => "IMPRECISE_FAULT",
        0x60 | 0x61 => "OOM",
        0x7f => "UNKNOWN",
        0x80 => "DELAYED_BUS_FAULT",
        0x88 | 0x89 => "SHAREABILITY_FAULT",
        0x8a => "CACHEABILITY_FAULT",
        0xc0..=0xc7 => "TRANSLATION_FAULT",
        0xc8..=0xcb => "PERMISSION_FAULT",
        0xd0..=0xd3 => "TRANSTAB_BUS_FAULT",
        0xd8..=0xdb => "ACCESS_FLAG_FAULT",
        0xe0..=0xe7 => "ADDRESS_SIZE_FAULT",
        0xe8..=0xef => "MEMORY_ATTRIBUTE_FAULT",
        _ => "unlisted",
    }
}

/// The access of an `AS_FAULTSTATUS`, bits 9:8 (panfrost_regs.h:365-369).
pub const fn access_name(fault_status: u32) -> &'static str {
    match (fault_status >> 8) & 3 {
        0 => "atomic",
        1 => "execute",
        2 => "read",
        _ => "write",
    }
}

// ---- the model ----

/// The job-manager GPUs this kernel side takes. panfrost keys its model
/// table on `GPU_ID >> 16` with bits 11:4 masked off (`panfrost_model_cmp`,
/// panfrost_device.h:221-228): arch major and product major; the G31 is
/// 0x7003 (panfrost_gpu.c:226-227) and the H618's reads 0x7093 (arch 7.0
/// revision 9, product 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JmModel {
    G31,
}

impl JmModel {
    pub const fn name(self) -> &'static str {
        match self {
            JmModel::G31 => "Mali-G31",
        }
    }

    /// What panfrost's model table gives the model, the bits this module
    /// acts on (panfrost_features.h:99-110, panfrost_issues.h:141-142 and
    /// :241-244): the G31's features and, for a revision below r1p0, only
    /// the issue every GPU has (`HW_ISSUE_9435`, which affects soft stops).
    /// The unit's panfrost printed features 0x27f7 and issues 0x400, which
    /// is this.
    pub const fn quirks(self) -> Quirks {
        match self {
            JmModel::G31 => Quirks {
                shader_config: Some(SC_TLS_HASH_ENABLE),
                tiler_config_or: 0,
                jm_config: None,
                flush_reduction: true,
                chain_disambiguation: true,
                start_mmu: false,
            },
        }
    }
}

/// A `GPU_ID` [`identify_jm`] refuses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JmUnsupported {
    /// Arch 10 or above: a CSF GPU ([`super::identify`]'s).
    Csf(u32),
    /// A job-manager arch and product this module was not written for.
    Product { arch: u32, product: u32 },
}

/// The model of `gpu_id` when the caller asks for a job-manager GPU. Only
/// the G31 (arch 7, product 3) is taken: another Bifrost or Midgard GPU
/// would need its own quirk and issue rows first.
pub const fn identify_jm(gpu_id: u32) -> Result<JmModel, JmUnsupported> {
    match (arch_major(gpu_id), prod_major(gpu_id)) {
        (a, _) if a >= 10 => Err(JmUnsupported::Csf(a)),
        (7, 3) => Ok(JmModel::G31),
        (arch, product) => Err(JmUnsupported::Product { arch, product }),
    }
}

/// The per-model writes and submit bits of panfrost (`panfrost_gpu_init_quirks`,
/// panfrost_gpu.c:115-173; `panfrost_job_hw_submit`, panfrost_job.c:225-239).
/// For the G31 r0p0: none of the issues that set a `SHADER_CONFIG` bit is
/// in its rows, its model id 0x7003 is past the T6xx/T8xx ranges of the
/// attribute bits, and `HW_FEATURE_TLS_HASHING` sets `SC_TLS_HASH_ENABLE`;
/// `TILER_CONFIG` is read and written back unchanged (no
/// `HW_ISSUE_T76X_3953`); no `JM_CONFIG` write (not a T860/T880 or G71,
/// no `HW_FEATURE_IDVS_GROUP_SIZE`); the H616's match data has no vendor
/// quirk (panfrost_drv.c:856-861).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quirks {
    /// `GPU_SHADER_CONFIG`, written (not merged) when `Some`.
    pub shader_config: Option<u32>,
    /// OR-ed into `GPU_TILER_CONFIG`'s read value, which is written back.
    pub tiler_config_or: u32,
    /// `GPU_JM_CONFIG`, written when `Some`.
    pub jm_config: Option<u32>,
    /// `HW_FEATURE_FLUSH_REDUCTION`: `JS_CONFIG_ENABLE_FLUSH_REDUCTION` and
    /// `JS_FLUSH_ID_NEXT` from `GPU_LATEST_FLUSH_ID`.
    pub flush_reduction: bool,
    /// `HW_FEATURE_JOBCHAIN_DISAMBIGUATION`: the chain flag may alternate.
    pub chain_disambiguation: bool,
    /// `HW_ISSUE_10649`: `JS_CONFIG_START_MMU`.
    pub start_mmu: bool,
}

/// The identity block of a job-manager GPU, read with no write
/// (`panfrost_gpu_init_features`, panfrost_gpu.c:245-292).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct JmIdent {
    pub gpu_id: u32,
    pub l2_features: u32,
    pub core_features: u32,
    pub tiler_features: u32,
    pub mem_features: u32,
    pub mmu_features: u32,
    pub as_present: u32,
    pub js_present: u32,
    pub thread_max_threads: u32,
    pub thread_max_workgroup_size: u32,
    pub thread_max_barrier_size: u32,
    pub thread_features: u32,
    pub thread_tls_alloc: u32,
    pub coherency_features: u32,
    pub afbc_features: u32,
    pub texture_features: [u32; 4],
    /// `JS_FEATURES(n)` for the first three slots (the G31 has three; panfrost
    /// reads one per present slot).
    pub js_features: [u32; 3],
    pub shader_present: u64,
    pub tiler_present: u64,
    pub l2_present: u64,
    pub stack_present: u64,
}

impl JmIdent {
    pub const fn model(&self) -> Result<JmModel, JmUnsupported> {
        identify_jm(self.gpu_id)
    }

    /// The page-table widths `MMU_FEATURES` asks for (the G31's 0x2821: 33
    /// VA bits, 40 PA bits). The walk has four levels all the same
    /// ([`PtFormat`]).
    pub const fn mmu_shape(&self) -> Option<Shape> {
        Shape::from_mmu_features(self.mmu_features)
    }

    /// The cores the first core group has (`panfrost_get_core_mask`,
    /// panfrost_gpu.c:398-419): all when there is one L2.
    pub const fn core_mask(&self) -> u64 {
        if self.l2_present == 1 {
            u64::MAX
        } else {
            !(self.l2_present.wrapping_sub(1)) & self.l2_present.wrapping_sub(2)
        }
    }
}

/// Read the identity of the job-manager GPU at `base`. The caller has
/// powered, clocked and released it from reset (soc::h618::gpu_up).
pub fn ident(m: &impl Mmio, base: usize) -> JmIdent {
    let r = |o| m.read32(base + o);
    JmIdent {
        gpu_id: r(super::GPU_ID),
        l2_features: r(super::GPU_L2_FEATURES),
        core_features: r(super::GPU_CORE_FEATURES),
        tiler_features: r(super::GPU_TILER_FEATURES),
        mem_features: r(super::GPU_MEM_FEATURES),
        mmu_features: r(super::GPU_MMU_FEATURES),
        as_present: r(super::GPU_AS_PRESENT),
        js_present: r(GPU_JS_PRESENT),
        thread_max_threads: r(GPU_THREAD_MAX_THREADS),
        thread_max_workgroup_size: r(GPU_THREAD_MAX_WORKGROUP_SIZE),
        thread_max_barrier_size: r(GPU_THREAD_MAX_BARRIER_SIZE),
        thread_features: r(GPU_THREAD_FEATURES),
        thread_tls_alloc: r(GPU_THREAD_TLS_ALLOC),
        coherency_features: r(super::GPU_COHERENCY_FEATURES),
        afbc_features: r(GPU_AFBC_FEATURES),
        texture_features: [0, 1, 2, 3].map(|n| r(gpu_texture_features(n))),
        js_features: [0, 1, 2].map(|n| r(gpu_js_features(n))),
        shader_present: read64(m, base + super::GPU_SHADER_PRESENT),
        tiler_present: read64(m, base + super::GPU_TILER_PRESENT),
        l2_present: read64(m, base + super::GPU_L2_PRESENT),
        stack_present: read64(m, base + GPU_STACK_PRESENT),
    }
}

// ---- reset, quirks, power ----

/// panfrost's reset waits (`panfrost_gpu_soft_reset`, panfrost_gpu.c:70-84):
/// the soft reset polled every 10 µs for 10 ms, the hard reset after it
/// every 100 µs for 10 ms.
pub const SOFT_RESET_POLL: ResetPoll = ResetPoll { every_us: 10, budget_us: 10_000 };
pub const HARD_RESET_POLL: ResetPoll = ResetPoll { every_us: 100, budget_us: 10_000 };

/// What [`soft_reset`] saw: the soft reset's record, and the hard reset's
/// when the soft one timed out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct JmReset {
    pub soft: Option<Reset>,
    pub hard: Option<Reset>,
}

/// The job manager's reset (`panfrost_gpu_soft_reset`, panfrost_gpu.c:
/// 60-92): `GPU_INT_MASK` 0, then the soft reset ([`CMD_SOFT_RESET`]) and
/// its wait; on its timeout the hard reset ([`CMD_HARD_RESET`]) and its
/// wait; then every `GPU_INT_*` bit panfrost names cleared. panfrost then
/// unmasks its interrupts; here the mask stays 0 (everything is polled).
/// The refusal [`MaliRefusal::HardResetTimeout`] when neither completed.
pub fn soft_reset(m: &impl Mmio, base: usize, delay_us: &mut impl FnMut(u32)) -> Result<JmReset, (MaliRefusal, u32)> {
    m.write32(base + GPU_INT_MASK, 0);
    let mut out = JmReset::default();
    match reset_polled(m, base, CMD_SOFT_RESET, SOFT_RESET_POLL, delay_us) {
        Ok(r) => out.soft = Some(r),
        Err((MaliRefusal::ResetTimeout, _)) => {
            let hard = reset_polled(m, base, CMD_HARD_RESET, HARD_RESET_POLL, delay_us).map_err(|(why, raw)| {
                (if why == MaliRefusal::ResetTimeout { MaliRefusal::HardResetTimeout } else { why }, raw)
            })?;
            out.hard = Some(hard);
        }
        Err(e) => return Err(e),
    }
    m.write32(base + GPU_INT_CLEAR, GPU_IRQ_MASK_ALL);
    Ok(out)
}

/// What [`apply_quirks`] wrote: `SHADER_CONFIG` (when written), and
/// `TILER_CONFIG` as read and as written back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct QuirksDone {
    pub shader_config: Option<u32>,
    pub tiler_config_read: u32,
    pub tiler_config: u32,
    pub jm_config: Option<u32>,
}

/// panfrost's quirk writes for the model (`panfrost_gpu_init_quirks`, the
/// first step of `panfrost_gpu_power_on`, panfrost_gpu.c:427): see
/// [`Quirks`].
pub fn apply_quirks(m: &impl Mmio, base: usize, q: &Quirks) -> QuirksDone {
    let mut d = QuirksDone::default();
    if let Some(v) = q.shader_config {
        m.write32(base + GPU_SHADER_CONFIG, v);
        d.shader_config = Some(v);
    }
    d.tiler_config_read = m.read32(base + GPU_TILER_CONFIG);
    d.tiler_config = d.tiler_config_read | q.tiler_config_or;
    m.write32(base + GPU_TILER_CONFIG, d.tiler_config);
    if let Some(v) = q.jm_config {
        m.write32(base + GPU_JM_CONFIG, v);
        d.jm_config = Some(v);
    }
    d
}

/// panfrost's power waits (`panfrost_gpu_power_on`, panfrost_gpu.c:430-449):
/// the L2 and the shader cores 20 ms, the tiler 1 ms.
pub const SHADER_WAIT_US: u32 = 20_000;
pub const TILER_WAIT_US: u32 = 1_000;

const SHADER: Block = Block {
    pwron: SHADER_PWRON,
    ready: SHADER_READY,
    pwrtrans: SHADER_PWRTRANS,
    trans_timeout: MaliRefusal::ShaderTransTimeout,
    ready_timeout: MaliRefusal::ShaderReadyTimeout,
};
const TILER: Block = Block {
    pwron: TILER_PWRON,
    ready: TILER_READY,
    pwrtrans: TILER_PWRTRANS,
    trans_timeout: MaliRefusal::TilerTransTimeout,
    ready_timeout: MaliRefusal::TilerReadyTimeout,
};

/// What [`power_on`] did, block by block.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PowerOn {
    pub l2: L2On,
    pub shader: L2On,
    pub tiler: L2On,
}

/// `panfrost_gpu_power_on` after its quirk writes (panfrost_gpu.c:428-449):
/// the L2 of the first core group, its shader cores, the tiler, each
/// waited for in turn ([`block_power_on`]). Two differences, each the CSF
/// side's too: the wait is for every bit of the mask (panfrost's is an
/// equality of the low word), and the transition is waited out first.
pub fn power_on(
    m: &impl Mmio,
    base: usize,
    id: &JmIdent,
    delay_us: &mut impl FnMut(u32),
) -> Result<PowerOn, (MaliRefusal, u64)> {
    if id.l2_present == 0 {
        return Err((MaliRefusal::NoL2, 0));
    }
    let core_mask = id.core_mask();
    let mut o = PowerOn {
        l2: block_power_on(m, base, Block::L2, id.l2_present & core_mask, L2_WAIT_US, delay_us)?,
        ..PowerOn::default()
    };
    o.shader = block_power_on(m, base, SHADER, id.shader_present & core_mask, SHADER_WAIT_US, delay_us)?;
    o.tiler = block_power_on(m, base, TILER, id.tiler_present, TILER_WAIT_US, delay_us)?;
    Ok(o)
}

/// The job and MMU interrupt blocks quieted for polling: every bit
/// cleared, every mask 0 (panfrost's `panfrost_mmu_reset` and
/// `panfrost_job_enable_interrupts` clear and then unmask; here nothing is
/// unmasked).
pub fn irqs_quiet(m: &impl Mmio, base: usize) {
    m.write32(base + JOB_INT_MASK, 0);
    m.write32(base + JOB_INT_CLEAR, !0);
    m.write32(base + MMU_INT_MASK, 0);
    m.write32(base + MMU_INT_CLEAR, !0);
}

/// What [`probe`] read and did, in order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct JmProbe {
    pub ident: JmIdent,
    pub reset: JmReset,
    pub ident_after_reset: JmIdent,
    pub quirks: QuirksDone,
    pub power: PowerOn,
}

/// Why [`probe`] stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JmStop {
    /// `GPU_ID` is no job-manager GPU this module takes; nothing written.
    Unsupported(JmUnsupported),
    Reset(MaliRefusal, u32),
    Power(MaliRefusal, u64),
}

/// The GPU's part of a power-on, after the SoC's (soc::h618::gpu_up):
/// the identity and the model (refused before any write), the reset, the
/// identity again, the quirk writes, L2, shader cores and tiler, the
/// interrupt blocks quieted. panfrost's order: `panfrost_gpu_init` resets,
/// then reads the identity, then powers on (panfrost_gpu.c:484-512); the
/// identity is read before the reset here too, so that a GPU that is not
/// taken sees no write.
pub fn probe(m: &impl Mmio, base: usize, delay_us: &mut impl FnMut(u32), o: &mut JmProbe) -> Result<JmModel, JmStop> {
    o.ident = ident(m, base);
    let model = identify_jm(o.ident.gpu_id).map_err(JmStop::Unsupported)?;
    o.reset = soft_reset(m, base, delay_us).map_err(|(w, v)| JmStop::Reset(w, v))?;
    o.ident_after_reset = ident(m, base);
    o.quirks = apply_quirks(m, base, &model.quirks());
    o.power = power_on(m, base, &o.ident_after_reset, delay_us).map_err(|(w, v)| JmStop::Power(w, v))?;
    irqs_quiet(m, base);
    Ok(model)
}

// ---- the address space ----

/// The GPU VA a job-manager VM hands out: 32 MiB to 4 GiB, panfrost's
/// `drm_mm_init(&mmu->mm, SZ_32M >> PAGE_SHIFT, (SZ_4G - SZ_32M) >>
/// PAGE_SHIFT)` (panfrost_mmu.c:745-746). The G31's 33 VA bits hold it.
pub const VA_START: u64 = 32 << 20;
pub const VA_END: u64 = 4 << 30;

/// The page-table format of the address space. Both walk four levels from a
/// level-0 root whatever VA bits `MMU_FEATURES` gives, because every driver
/// that ran this GPU does (facts, read 2026-12-26; both sources are GPL only
/// and nothing is transcribed):
///
/// - panfrost on the H616 takes [`PtFormat::MaliLpae`] (`ARM_MALI_LPAE` with
///   `AS_TRANSCFG_ADRMODE_LEGACY`, panfrost_mmu.c:206-218, :727-736), and
///   io-pgtable forces four levels for it: "Mali seems to need a full 4-level
///   table regardless of IAS" (io-pgtable-arm.c:1200-1204). This is what the
///   unit's own GPU ran under Linux, so it is the default.
/// - Arm's kbase takes [`PtFormat::Aarch64_4k`] on a job-manager GPU, with a
///   level-0 root (`MIDGARD_MMU_TOPLEVEL`, mali_kbase_defs.h:100) and **no**
///   input size in `AS_TRANSCFG` (mmu/backend/mali_kbase_mmu_jm.c:47-49,
///   mmu/mali_kbase_mmu_hw_direct.c:331-346; Rockchip's develop-5.10 tree).
///   panfrost's own AArch64 configuration (`INA_BITS(55 - ias)` and io-pgtable's
///   shorter walk, panfrost_mmu.c:220-242) runs only under the quirk of three
///   MediaTek SoCs whose GPUs are Valhall (panfrost_drv.c:903-928), so it is
///   not built.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(non_camel_case_types)]
pub enum PtFormat {
    /// Mali's LPAE format, the legacy address mode.
    #[default]
    MaliLpae,
    /// VMSAv8-64 stage 1, 4 KiB granule, as kbase configures it.
    Aarch64_4k,
}

impl PtFormat {
    pub const fn name(self) -> &'static str {
        match self {
            PtFormat::MaliLpae => "Mali LPAE",
            PtFormat::Aarch64_4k => "AArch64 4K",
        }
    }

    /// The tables of this format in `pages` at physical `pa`, empty: 48 VA
    /// bits (four levels), the PA bits of `mmu_features`.
    pub fn tables<'a>(self, pages: &'a mut [Table], pa: u64, mmu_features: u32) -> Result<Tables<'a>, AsRefusal> {
        let Some(gpu) = Shape::from_mmu_features(mmu_features) else { return Err(AsRefusal::Features) };
        let leaf = match self {
            PtFormat::MaliLpae => Leaf::MaliLpae,
            PtFormat::Aarch64_4k => Leaf::Aarch64,
        };
        Tables::with_leaf(pages, pa, Shape { va_bits: Shape::MAX_BITS, ..gpu }, leaf).map_err(AsRefusal::Tables)
    }
}

/// `AS_TRANSCFG_ADRMODE_LEGACY` (panfrost_regs.h:330): `AS_TRANSTAB` holds the
/// mode.
pub const AS_TRANSCFG_ADRMODE_LEGACY: u64 = 0;
/// `AS_TRANSTAB` in the legacy mode (panfrost_regs.h:350-355): walk a table,
/// read it through the inner cache. `SHARE_OUTER` (bit 4) is a coherent GPU's.
pub const AS_TRANSTAB_LPAE_ADRMODE_TABLE: u64 = 3;
pub const AS_TRANSTAB_LPAE_READ_INNER: u64 = 1 << 2;
/// `AS_MEMATTR` of the legacy mode, by attribute index (io-pgtable-arm.c:144-145,
/// :1205-1218): 0 and 2 the implementation's policy (0x88), 1 write-allocate
/// (0x8d).
pub const MEMATTR_LPAE: u64 = 0x88 | 0x8d << 8 | 0x88 << 16;

/// Why an address-space step refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AsRefusal {
    /// `MMU_FEATURES` gives widths no table here serves.
    Features,
    /// The root is not 4 KiB aligned.
    RootUnaligned,
    /// A mapping outside [`VA_START`]..[`VA_END`].
    OutsideWindow,
    /// The table builder refused ([`PtRefusal`]).
    Tables(PtRefusal),
    /// An `AS_COMMAND` wait ([`MaliRefusal::AsActiveStuck`]).
    Mmu(MaliRefusal, u32),
}

/// The three words an address space is enabled with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AsConfig {
    pub transtab: u64,
    pub memattr: u64,
    pub transcfg: u64,
}

impl AsConfig {
    /// The configuration of tables of `format` rooted at `root_pa` on a GPU
    /// that is not coherent (the H616's node has no `dma-coherent`;
    /// `COHERENCY_FEATURES` reads 0): see [`PtFormat`].
    pub const fn new(format: PtFormat, root_pa: u64) -> Result<AsConfig, AsRefusal> {
        if root_pa & (PAGE - 1) != 0 {
            return Err(AsRefusal::RootUnaligned);
        }
        Ok(match format {
            PtFormat::MaliLpae => AsConfig {
                transtab: root_pa | AS_TRANSTAB_LPAE_READ_INNER | AS_TRANSTAB_LPAE_ADRMODE_TABLE,
                memattr: MEMATTR_LPAE,
                transcfg: AS_TRANSCFG_ADRMODE_LEGACY,
            },
            PtFormat::Aarch64_4k => AsConfig {
                transtab: root_pa,
                memattr: mair_to_memattr(MAIR, false),
                transcfg: AS_TRANSCFG_PTW_MEMATTR_WB | AS_TRANSCFG_PTW_RA | AS_TRANSCFG_ADRMODE_AARCH64_4K,
            },
        })
    }
}

/// Map `size` bytes at `va` to `pa` in `t`, refused outside the VM's
/// window ([`VA_START`]..[`VA_END`]) before any descriptor is written.
pub fn map(t: &mut Tables, va: u64, pa: u64, size: u64, prot: Prot) -> Result<(), AsRefusal> {
    if va < VA_START || va.checked_add(size).is_none_or(|e| e > VA_END) {
        return Err(AsRefusal::OutsideWindow);
    }
    t.map(va, pa, size, prot).map_err(AsRefusal::Tables)
}

/// What [`as_operation`] did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct JmOp {
    /// The `AS_LOCKADDR` written (0 when nothing was locked) and the polls
    /// of the LOCK.
    pub lockaddr: u64,
    pub lock_polls: [u32; 2],
    /// The polls of the operation (before, after).
    pub op_polls: [u32; 2],
}

/// `mmu_hw_do_operation_locked` (panfrost_mmu.c:138-152): unless the
/// operation is an UNLOCK, lock the region ([`super::mmu::lock`]); then the
/// operation itself as an `AS_COMMAND` (`AS_COMMAND_FLUSH_MEM` or
/// `AS_COMMAND_FLUSH_PT`), and its wait. No `GPU_CMD` cache flush: on a
/// job-manager GPU the address space's command flushes the caches
/// (panfrost_regs.h:290-294).
pub fn as_operation(
    m: &impl Mmio,
    base: usize,
    as_nr: u32,
    iova: u64,
    size: u64,
    op: u32,
    delay_us: &mut impl FnMut(u32),
) -> Result<JmOp, (MaliRefusal, u32)> {
    let mut o = JmOp::default();
    if op != AS_COMMAND_UNLOCK {
        if let Some((region, polls)) = lock(m, base, as_nr, iova, size, delay_us)? {
            (o.lockaddr, o.lock_polls) = (region, polls);
        }
    }
    o.op_polls = write_cmd(m, base, as_nr, op, delay_us)?;
    Ok(o)
}

/// What [`as_enable`] did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct JmAsEnable {
    pub flush: JmOp,
    pub update_polls: [u32; 2],
}

/// `panfrost_mmu_enable` (panfrost_mmu.c:166-188): `FLUSH_MEM` over the
/// whole VA, then the configuration and `AS_COMMAND_UPDATE`
/// ([`super::mmu::as_set_config`], the CSF side's own second half).
pub fn as_enable(
    m: &impl Mmio,
    base: usize,
    as_nr: u32,
    cfg: &AsConfig,
    delay_us: &mut impl FnMut(u32),
) -> Result<JmAsEnable, (MaliRefusal, u32)> {
    let flush = as_operation(m, base, as_nr, 0, !0, AS_COMMAND_FLUSH_MEM, delay_us)?;
    let update_polls = as_set_config(m, base, as_nr, cfg.transtab, cfg.transcfg, cfg.memattr, delay_us)?;
    Ok(JmAsEnable { flush, update_polls })
}

/// `panfrost_mmu_disable` (panfrost_mmu.c:190-204): `FLUSH_MEM` over the
/// whole VA, then `AS_TRANSTAB` 0, `AS_MEMATTR` 0, `AS_TRANSCFG`
/// `ADRMODE_UNMAPPED`, `AS_COMMAND_UPDATE`. A job still running in the space
/// is killed by it (panfrost's fault path, :873-874).
pub fn as_disable(
    m: &impl Mmio,
    base: usize,
    as_nr: u32,
    delay_us: &mut impl FnMut(u32),
) -> Result<JmAsEnable, (MaliRefusal, u32)> {
    let flush = as_operation(m, base, as_nr, 0, !0, AS_COMMAND_FLUSH_MEM, delay_us)?;
    let update_polls = as_set_config(m, base, as_nr, 0, AS_TRANSCFG_ADRMODE_UNMAPPED, 0, delay_us)?;
    Ok(JmAsEnable { flush, update_polls })
}

/// After a change of the tables of a live space: `FLUSH_PT` over the
/// changed range (panfrost's `panfrost_mmu_flush_range`, which runs
/// `mmu_hw_do_operation` with `AS_COMMAND_FLUSH_PT`).
pub fn flush_range(
    m: &impl Mmio,
    base: usize,
    as_nr: u32,
    iova: u64,
    size: u64,
    delay_us: &mut impl FnMut(u32),
) -> Result<JmOp, (MaliRefusal, u32)> {
    as_operation(m, base, as_nr, iova, size, AS_COMMAND_FLUSH_PT, delay_us)
}

// ---- job slots ----

/// The `JS_CONFIG_NEXT` of a submit (`panfrost_job_hw_submit`,
/// panfrost_job.c:216-236): the address space in bits 3:0, thread
/// priority 8, the caches cleaned and invalidated at the chain's start and
/// end, the chain flag, flush reduction when the model has it, and
/// `START_MMU` for `HW_ISSUE_10649`.
pub const fn js_config(as_nr: u32, chain_flag: bool, q: &Quirks) -> u32 {
    let mut c = (as_nr & 0xf)
        | js_config_thread_pri(8)
        | JS_CONFIG_START_FLUSH_CLEAN_INVALIDATE
        | JS_CONFIG_END_FLUSH_CLEAN_INVALIDATE;
    if chain_flag && q.chain_disambiguation {
        c |= JS_CONFIG_JOB_CHAIN_FLAG;
    }
    if q.flush_reduction {
        c |= JS_CONFIG_ENABLE_FLUSH_REDUCTION;
    }
    if q.start_mmu {
        c |= JS_CONFIG_START_MMU;
    }
    c
}

/// A chain to start: its slot, the GPU VA of its first header, the cores
/// (`JS_AFFINITY`; panfrost's is `shader_present`, panfrost_job.c:128-143),
/// its address space and its chain flag.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SlotJob {
    pub slot: u32,
    pub head: u64,
    pub affinity: u64,
    pub as_nr: u32,
    pub chain_flag: bool,
}

/// What [`submit`] wrote: the job, its `JS_CONFIG_NEXT` and its
/// `JS_FLUSH_ID_NEXT`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Submitted {
    pub job: SlotJob,
    pub config: u32,
    pub flush_id: Option<u32>,
}

/// Why a job did not complete.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct JobFault {
    pub slot: u32,
    /// `JS_COMMAND_NEXT` read non-zero before the submit: the slot's next
    /// job is taken (nothing was written).
    pub busy: Option<u32>,
    /// `JS_STATUS`, `JS_HEAD`, `JS_TAIL` when the slot reported an error
    /// (`panfrost_job_handle_err`, panfrost_job.c:431-449).
    pub js_status: u32,
    pub head: u64,
    pub tail: u64,
    /// `AS_FAULTSTATUS` and `AS_FAULTADDRESS` when the space faulted
    /// (`panfrost_mmu_irq_handler_thread`, panfrost_mmu.c:833-840), and the
    /// `MMU_INT_RAWSTAT` bits seen.
    pub mmu_status: u32,
    pub mmu_address: u64,
    pub mmu_raw: u32,
    /// Neither bit rose within the budget: the slot was hard-stopped.
    pub timed_out: bool,
    /// The address space was disabled after the error, and whether that
    /// refused (an `AS_ACTIVE` that stayed set: the value of `AS_STATUS`).
    pub as_disabled: bool,
    pub as_disable_refused: Option<u32>,
    /// Microseconds polled.
    pub waited_us: u32,
}

impl JobFault {
    /// The exception code, `JS_STATUS` bits 7:0.
    pub const fn exception(&self) -> u32 {
        self.js_status & 0xff
    }
}

/// Start `job` (`panfrost_job_hw_submit`, panfrost_job.c:198-258:
/// `JS_HEAD_NEXT`, `JS_AFFINITY_NEXT`, `JS_CONFIG_NEXT`, `JS_FLUSH_ID_NEXT`
/// with flush reduction, then `JS_COMMAND_NEXT` = START). Refused, with
/// nothing written, when `JS_COMMAND_NEXT` reads non-zero (:212-214).
pub fn submit(m: &impl Mmio, base: usize, job: &SlotJob, q: &Quirks) -> Result<Submitted, JobFault> {
    let SlotJob { slot, head, affinity, as_nr, chain_flag } = *job;
    let s = base + js(slot);
    let busy = m.read32(s + JS_COMMAND_NEXT);
    if busy != 0 {
        return Err(JobFault { slot, busy: Some(busy), ..JobFault::default() });
    }
    let config = js_config(as_nr, chain_flag, q);
    let flush_id = if q.flush_reduction { Some(m.read32(base + GPU_LATEST_FLUSH_ID)) } else { None };
    m.write32(s + JS_HEAD_NEXT, head as u32);
    m.write32(s + JS_HEAD_NEXT + 4, (head >> 32) as u32);
    m.write32(s + JS_AFFINITY_NEXT, affinity as u32);
    m.write32(s + JS_AFFINITY_NEXT + 4, (affinity >> 32) as u32);
    m.write32(s + JS_CONFIG_NEXT, config);
    if let Some(id) = flush_id {
        m.write32(s + JS_FLUSH_ID_NEXT, id);
    }
    m.write32(s + JS_COMMAND_NEXT, JS_COMMAND_START);
    Ok(Submitted { job: *job, config, flush_id })
}

/// How long a chain may run, and the poll: panfrost's job timeout is
/// 500 ms (`JOB_TIMEOUT_MS`, panfrost_job.c:25); the soft stop's 10 ms
/// (:680-683) is the hard stop's here.
pub const JOB_WAIT_US: u32 = 500_000;
pub const JOB_POLL_US: u32 = 10;
pub const STOP_WAIT_US: u32 = 10_000;

/// What a completed chain left.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct JobDone {
    pub slot: u32,
    pub js_status: u32,
    pub waited_us: u32,
}

/// What one look at a started chain found ([`look`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Running,
    /// Its done bit, now cleared; the slot's `JS_STATUS`.
    Done(u32),
    /// Its error bit or a fault of its address space: nothing was cleared,
    /// [`wait`] reads and clears it.
    Stopped,
}

/// One look at the chain on `slot`, with no wait: what the job interrupt and
/// a poll between other work do. `Done` under the condition [`wait`] has.
pub fn look(m: &impl Mmio, base: usize, slot: u32, as_nr: u32) -> Look {
    let fault = m.read32(base + MMU_INT_RAWSTAT) & (1 << as_nr | 1 << (16 + as_nr)) != 0;
    let raw = m.read32(base + JOB_INT_RAWSTAT);
    if fault || raw & job_int_err(slot) != 0 {
        return Look::Stopped;
    }
    if raw & job_int_done(slot) == 0 {
        return Look::Running;
    }
    m.write32(base + JOB_INT_CLEAR, job_int_done(slot));
    Look::Done(m.read32(base + js(slot) + JS_STATUS))
}

/// The job interrupt on for the ends, good or bad, of the chains of the two
/// slots a frame uses, or off (`panfrost_job_enable_interrupts`,
/// panfrost_job.c, takes the bits of every slot).
pub fn job_irqs(m: &impl Mmio, base: usize, on: bool) {
    let bits = |s| job_int_done(s) | job_int_err(s);
    m.write32(base + JOB_INT_MASK, if on { bits(SLOT_VERTEX_TILER) | bits(SLOT_FRAGMENT) } else { 0 });
}

/// The job interrupt's bits no running chain owns, cleared so that they do
/// not hold the line up: all but `running`'s, whose end may come now.
pub fn job_irqs_clear(m: &impl Mmio, base: usize, running: Option<u32>) {
    m.write32(base + JOB_INT_CLEAR, !running.map_or(0, |s| job_int_done(s) | job_int_err(s)));
}

/// Wait for the chain on `slot` (address space `as_nr`) by polling
/// `JOB_INT_RAWSTAT` and `MMU_INT_RAWSTAT` every [`JOB_POLL_US`] for at most
/// `budget_us`:
///
/// - the slot's done bit: cleared, `Ok`;
/// - a fault of the space (bit `as_nr`, a page fault, or `16 + as_nr`, a
///   bus fault, panfrost_mmu.c:824-846): `AS_FAULTSTATUS` and
///   `AS_FAULTADDRESS` read, the bits cleared, the space disabled
///   ([`as_disable`], which kills the chain, :871-874), and the wait goes
///   on for the slot's bit;
/// - the slot's error bit: `JS_STATUS`, `JS_HEAD`, `JS_TAIL` read, the bit
///   cleared, `JS_COMMAND_NEXT` NOP (panfrost_job.c:521-527), the space
///   disabled if it is not yet: `Err`;
/// - neither within the budget: `JS_COMMAND_NEXT` NOP, `JS_COMMAND`
///   HARD_STOP, up to [`STOP_WAIT_US`] for a bit, then as an error.
pub fn wait(
    m: &impl Mmio,
    base: usize,
    slot: u32,
    as_nr: u32,
    budget_us: u32,
    delay_us: &mut impl FnMut(u32),
) -> Result<JobDone, JobFault> {
    let s = base + js(slot);
    let mut f = JobFault { slot, ..JobFault::default() };
    let as_mask = (1u32 << as_nr) | (1 << (16 + as_nr));
    let (done, err) = (job_int_done(slot), job_int_err(slot));
    let mut t = 0u32;
    let mut stopping = false;
    loop {
        let mmu_raw = m.read32(base + MMU_INT_RAWSTAT);
        if mmu_raw & as_mask != 0 && !f.as_disabled {
            let a = base + mmu_as(as_nr);
            f.mmu_raw = mmu_raw & as_mask;
            f.mmu_status = m.read32(a + AS_FAULTSTATUS);
            f.mmu_address = read64(m, a + AS_FAULTADDRESS);
            m.write32(base + MMU_INT_CLEAR, as_mask);
            disable_after(m, base, as_nr, &mut f, delay_us);
        }
        let raw = m.read32(base + JOB_INT_RAWSTAT);
        if raw & done != 0 && raw & err == 0 && f.mmu_raw == 0 && !stopping {
            m.write32(base + JOB_INT_CLEAR, done);
            return Ok(JobDone { slot, js_status: m.read32(s + JS_STATUS), waited_us: t });
        }
        if raw & (err | done) != 0 {
            f.js_status = m.read32(s + JS_STATUS);
            f.head = read64(m, s + JS_HEAD);
            f.tail = read64(m, s + JS_TAIL);
            m.write32(base + JOB_INT_CLEAR, raw & (err | done));
            m.write32(s + JS_COMMAND_NEXT, JS_COMMAND_NOP);
            if !f.as_disabled {
                disable_after(m, base, as_nr, &mut f, delay_us);
            }
            f.waited_us = t;
            return Err(f);
        }
        if !stopping && t >= budget_us {
            f.timed_out = true;
            stopping = true;
            m.write32(s + JS_COMMAND_NEXT, JS_COMMAND_NOP);
            m.write32(s + JS_COMMAND, JS_COMMAND_HARD_STOP);
        } else if stopping && t >= budget_us.saturating_add(STOP_WAIT_US) {
            f.js_status = m.read32(s + JS_STATUS);
            f.head = read64(m, s + JS_HEAD);
            f.tail = read64(m, s + JS_TAIL);
            if !f.as_disabled {
                disable_after(m, base, as_nr, &mut f, delay_us);
            }
            f.waited_us = t;
            return Err(f);
        }
        delay_us(JOB_POLL_US);
        t = t.saturating_add(JOB_POLL_US);
    }
}

fn disable_after(m: &impl Mmio, base: usize, as_nr: u32, f: &mut JobFault, delay_us: &mut impl FnMut(u32)) {
    f.as_disabled = true;
    if let Err((_, status)) = as_disable(m, base, as_nr, delay_us) {
        f.as_disable_refused = Some(status);
    }
}

/// The two chains of a frame, by the GPU VA of each chain's first header
/// (src/core/osal/mali.rs `OsalMaliJobKick` on the job-manager back end's
/// branch): either may be 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Kick {
    pub vertex_tiler: u64,
    pub fragment: u64,
}

/// What [`run_kick`] completed: one record per chain run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KickDone {
    pub vertex_tiler: Option<JobDone>,
    pub fragment: Option<JobDone>,
}

/// A frame as Mesa's `jm_submit_batch` orders it (src/gallium/drivers/
/// panfrost/pan_jm.c:66-230 at 26.2.1): the vertex/tiler chain on slot 1,
/// waited for, then the fragment chain on slot 0, waited for. A chain of 0
/// is not submitted. The first error stops the kick (the fragment chain is
/// not started after a vertex/tiler fault). `affinity` is the cores'
/// mask (panfrost's `shader_present`).
pub fn run_kick(
    m: &impl Mmio,
    base: usize,
    as_nr: u32,
    kick: Kick,
    affinity: u64,
    q: &Quirks,
    delay_us: &mut impl FnMut(u32),
) -> Result<KickDone, JobFault> {
    let mut d = KickDone::default();
    for (slot, head) in [(SLOT_VERTEX_TILER, kick.vertex_tiler), (SLOT_FRAGMENT, kick.fragment)] {
        if head == 0 {
            continue;
        }
        submit(m, base, &SlotJob { slot, head, affinity, as_nr, chain_flag: false }, q)?;
        let done = wait(m, base, slot, as_nr, JOB_WAIT_US, delay_us)?;
        *(if slot == SLOT_FRAGMENT { &mut d.fragment } else { &mut d.vertex_tiler }) = Some(done);
    }
    Ok(d)
}

// ---- the end ----

/// What [`quiesce`] saw: a value that stayed means the GPU did not obey.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Quiesced {
    /// `JOB_INT_JS_STATE` before, and after the stops and their wait.
    pub js_before: u32,
    pub js_after: u32,
    /// `AS_STATUS` of a space whose disable did not complete.
    pub as_stuck: Option<u32>,
    /// The reset's refusal and its value.
    pub reset_refused: Option<(MaliRefusal, u32)>,
}

/// The GPU left with nothing to do and nothing to walk, before its clocks and
/// its power go (soc::h618::gpu_down): the interrupts masked; on every slot
/// the next job dropped and the running one hard-stopped, `JOB_INT_JS_STATE`
/// polled until no slot is busy ([`STOP_WAIT_US`]); space `as_nr` flushed and
/// disabled; the reset, which panfrost also takes when a stop does not help.
/// Every wait is bounded and no refusal ends the sequence.
pub fn quiesce(m: &impl Mmio, base: usize, as_nr: u32, delay_us: &mut impl FnMut(u32)) -> Quiesced {
    let mut o = Quiesced { js_before: m.read32(base + JOB_INT_JS_STATE), ..Quiesced::default() };
    irqs_quiet(m, base);
    for slot in 0..3 {
        m.write32(base + js(slot) + JS_COMMAND_NEXT, JS_COMMAND_NOP);
        m.write32(base + js(slot) + JS_COMMAND, JS_COMMAND_HARD_STOP);
    }
    let mut t = 0;
    loop {
        o.js_after = m.read32(base + JOB_INT_JS_STATE);
        if o.js_after == 0 || t >= STOP_WAIT_US {
            break;
        }
        delay_us(JOB_POLL_US);
        t += JOB_POLL_US;
    }
    if let Err((_, status)) = as_disable(m, base, as_nr, delay_us) {
        o.as_stuck = Some(status);
    }
    o.reset_refused = soft_reset(m, base, delay_us).err();
    irqs_quiet(m, base);
    o
}

// ---- job headers (Mesa 26.2.1 src/panfrost/genxml/v7.xml) ----

/// A job header's size and the write-value job's (v7.xml:1334-1351,
/// :1396-1399: the header at 0, the payload at 32).
pub const JOB_HEADER_BYTES: usize = 32;
pub const WRITE_VALUE_JOB_BYTES: usize = 64;
/// `Job Type` (v7.xml:37-49).
pub const JOB_TYPE_NULL: u32 = 1;
pub const JOB_TYPE_WRITE_VALUE: u32 = 2;
pub const JOB_TYPE_VERTEX: u32 = 5;
pub const JOB_TYPE_TILER: u32 = 7;
pub const JOB_TYPE_FRAGMENT: u32 = 9;
pub const JOB_TYPE_INDEXED_VERTEX: u32 = 10;
/// `Write Value Type` (v7.xml:1368-1376): `Immediate 32` 6, `Immediate 64` 7.
pub const WRITE_VALUE_IMMEDIATE_32: u32 = 6;
pub const WRITE_VALUE_IMMEDIATE_64: u32 = 7;

/// A job header (v7.xml:1334-1351): word 0 the exception status (0 before
/// the GPU runs it), words 2-3 the fault pointer, word 4 `Is 64b` (bit 0),
/// the type (bits 7:1), barrier (bit 8), the index (bits 31:16), word 5
/// the two dependencies, words 6-7 the next header's address.
pub fn job_header(out: &mut [u8], job_type: u32, index: u16, next: u64) {
    out[..JOB_HEADER_BYTES].fill(0);
    let w4 = 1 | (job_type & 0x7f) << 1 | u32::from(index) << 16;
    out[16..20].copy_from_slice(&w4.to_le_bytes());
    out[24..32].copy_from_slice(&next.to_le_bytes());
}

/// A write-value job (v7.xml:1378-1382, :1396-1399): its header, then the
/// target address, the `Immediate 64` type and `value`.
pub fn write_value_job(out: &mut [u8; WRITE_VALUE_JOB_BYTES], index: u16, next: u64, target: u64, value: u64) {
    job_header(&mut out[..], JOB_TYPE_WRITE_VALUE, index, next);
    out[32..40].copy_from_slice(&target.to_le_bytes());
    out[40..44].copy_from_slice(&WRITE_VALUE_IMMEDIATE_64.to_le_bytes());
    out[44..48].fill(0);
    out[48..56].copy_from_slice(&value.to_le_bytes());
    out[56..64].fill(0);
}

/// The fault words of the GPU control block, read with no write.
pub fn gpu_fault(m: &impl Mmio, base: usize) -> (u32, u64, u32) {
    (m.read32(base + GPU_FAULT_STATUS), read64(m, base + GPU_FAULT_ADDRESS), m.read32(base + GPU_INT_RAWSTAT))
}

#[cfg(test)]
pub(crate) mod mock;

#[cfg(test)]
mod tests;
