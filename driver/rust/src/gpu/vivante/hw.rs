// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Identify, reset and the register init after reset ("milestone 1" and the
//! non-MMU half of milestone 2).
//!
//! Sources (driver/docs/vivante-kernel-rust.md has the full table):
//! - registers and fields: rnndb ([`super::regs`]);
//! - identity: galcore `gc_hal_kernel_hardware.c` `_IdentifyHardwareByDatabase`
//!   reads CHIP_IDENTITY, MODEL, REV, PRODUCT_ID, DATE, ECO, CUSTOMER_ID, the
//!   feature word and minor feature words 0..6 as registers, and takes the
//!   part's capabilities and limits from its feature database
//!   (`hal/kernel/inc/gc_feature_database.h`, `gcQueryFeatureDB`). [`DB`] is
//!   that database's rows for the parts this driver knows;
//! - reset: galcore `_ResetGPU` (same file): clock gating off, pulse eater,
//!   FSCALE load, isolate, soft reset (through MMUv2_AHB_CONTROL on a part
//!   with the secure AHB), release, check idle, MMU off;
//! - init after reset: galcore `gckHARDWARE_InitializeHardware` and its
//!   helpers (module clock gating, AXI cache attributes, the AHB non-secure
//!   grant, the pulse eater, the interrupt enable).
//!
//! Where galcore and the C that ran on the board differ in a value, the
//! board's value is kept and named here; the sequence is galcore's.

use super::regs::*;
use crate::env::Env;
use crate::errno::{EBUSY, EINVAL, ENODEV};
use crate::mmio::Mmio;
use crate::ylog;
use core::sync::atomic::{AtomicU32, Ordering};

use super::GcIdentity;

/// One part's row of the hardware database. The i.MX8MP's is galcore's
/// "gc7000UL_6200" (gc_feature_database.h, linux-imx lf-6.12.y): chipID
/// 0x7000, product 0x70003, an informal entry (formalRelease 0) that
/// `gcQueryFeatureDB` matches on revision & 0xfff0 == 0x6200. Field names
/// are galcore's. A row matches on model, revision (under `revision_mask`),
/// product, and eco and customer where the row gives them (`None` matches
/// any), and then on `board_revision`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DbEntry {
    pub name: &'static str,
    pub chip_id: u32,
    pub revision_mask: u32,
    pub revision: u32,
    pub product_id: u32,
    pub eco_id: Option<u32>,
    pub customer_id: Option<u32>,
    /// The one revision this driver's init has run on (the Verdin iMX8M
    /// Plus reports 0x6204; the STM32MP257F-DK 0x6205); others are refused
    /// as "not in the database".
    pub board_revision: u32,
    pub temp_registers: u32,
    pub thread_count: u32,
    pub num_shader_cores: u32,
    pub instruction_count: u32,
    pub number_of_constants: u32,
    pub num_pixel_pipes: u32,
    pub streams: u32,
    pub varying_count: u32,
    pub vertex_output_buffer_size: u32,
    pub vertex_cache_size: u32,
    /// gcFEATURE_BIT_REG_MMU: MMU version 2.
    pub reg_mmu: bool,
    /// gcFEATURE_BIT_SECURITY and gcFEATURE_BIT_SECURITY_AHB.
    pub security: bool,
    pub security_ahb: bool,
}

impl DbEntry {
    /// The row's rule against the identity registers.
    pub fn matches(&self, id: &GcIdentity) -> bool {
        id.model == self.chip_id
            && id.revision & self.revision_mask == self.revision
            && id.product_id == self.product_id
            && id.revision == self.board_revision
            && self.eco_id.is_none_or(|e| e == id.eco_id)
            && self.customer_id.is_none_or(|c| c == id.customer_id)
    }
}

/// The i.MX8MP's row (GC7000UL, galcore's informal "gc7000UL_6200"). Eco and
/// customer are not part of galcore's rule for it.
pub const DB_IMX8MP: DbEntry = DbEntry {
    name: "gc7000UL_6200",
    chip_id: 0x7000,
    revision_mask: 0xfff0,
    revision: 0x6200,
    product_id: 0x70003,
    eco_id: None,
    customer_id: None,
    board_revision: 0x6204,
    temp_registers: 0x40,
    thread_count: 0x200,
    num_shader_cores: 0x2,
    instruction_count: 0x200,
    number_of_constants: 0x140,
    num_pixel_pipes: 0x1,
    streams: 0x8,
    varying_count: 0x10,
    vertex_output_buffer_size: 0x400,
    vertex_cache_size: 0x10,
    reg_mmu: true,
    security: true,
    security_ahb: true,
};

/// The i.MX 8M Nano's row (GC7000UL revision 0x6203, customer 0x4), read on
/// the EVK (plan #598 first-light) and equal to Mesa's NXP hwdb row
/// `gc7000ULN_v122` (gc_feature_database.h :17945-17951). Every limit equals
/// [`DB_IMX8MP`]'s; only revision and customer differ
/// (`docs/notes/imx8mn-gc-differences.md`).
pub const DB_IMX8MN: DbEntry = DbEntry {
    name: "gc7000ULN_v122",
    revision_mask: 0xffff,
    revision: 0x6203,
    board_revision: 0x6203,
    customer_id: Some(0x4),
    ..DB_IMX8MP
};

/// The STM32MP257F's row, read on the DK (issue #1281): model 0x8000,
/// revision 0x6205, product 0x80003, eco 0, customer id 0x15 — read on the
/// board (`docs/notes/stm32mp257f-dk-bringup.md` step 4: the `mp2_gpu`
/// line `customer=0x15` and the `gpu-identity` verdict, matching Mesa's st
/// row and Linux's etnaviv entry). A part with another customer id is
/// refused. Limits from Mesa's st gc_feature_database.h `GCNANOULTRA31_VIP2`
/// row (:4720, model :4722, revision :4723, product :4724, streams :4756)
/// and the same facts in Linux's etnaviv_hwdb.c :199-216.
pub const DB_STM32MP257F: DbEntry = DbEntry {
    name: "GCNANOULTRA31_VIP2",
    chip_id: 0x8000,
    revision_mask: 0xffff,
    revision: 0x6205,
    product_id: 0x80003,
    eco_id: Some(0),
    customer_id: Some(0x15),
    board_revision: 0x6205,
    temp_registers: 0x40,
    thread_count: 0x200,
    num_shader_cores: 0x2,
    instruction_count: 0x200,
    number_of_constants: 0x140,
    num_pixel_pipes: 0x1,
    streams: 0x10,
    varying_count: 0x10,
    vertex_output_buffer_size: 0x400,
    vertex_cache_size: 0x10,
    reg_mmu: true,
    security: true,
    security_ahb: true,
};

/// The database: the parts this driver knows, searched in order.
pub const DB: [DbEntry; 3] = [DB_IMX8MP, DB_IMX8MN, DB_STM32MP257F];

/// The interconnect's answer to a read nobody decodes on this SoC
/// (0xdeadde..). Measured on the board, 2026-09-22 (MMUv2_AHB_CONTROL reads
/// 0xdeadde.., driver/docs/vivante-kernel-rust.md, "Hardware findings that
/// still hold"); the RM does not state it.
pub fn reg_absent(v: u32) -> bool {
    v & 0xffff_ff00 == 0xdead_de00
}

/// Read a register, the base being the GPU block's.
fn rd(m: &impl Mmio, regs: usize, off: u32) -> u32 {
    m.read32(regs + off as usize)
}

fn wr(m: &impl Mmio, regs: usize, off: u32, v: u32) {
    m.write32(regs + off as usize, v)
}

/// Front-end registers 0x65c..0x670 read twice: on this family the first
/// read after a change can be stale. Board practice of the C driver's stall
/// dumps (the dump is the only consumer); galcore reads them once.
pub fn rd_fe(m: &impl Mmio, regs: usize, off: u32) -> u32 {
    let _ = rd(m, regs, off);
    rd(m, regs, off)
}

/// The vertex stream count the chip-specs words give, decoded as Linux's
/// etnaviv does (`etnaviv_hw_specs`): CHIP_SPECS_4's field when it is not
/// zero, else CHIP_SPECS'. 0: neither word holds a count.
pub fn spec_stream_count(specs: u32, specs4: u32) -> u32 {
    match (specs4 & VIVS_HI_CHIP_SPECS_4_STREAM_COUNT__MASK) >> VIVS_HI_CHIP_SPECS_4_STREAM_COUNT__SHIFT {
        0 => (specs & VIVS_HI_CHIP_SPECS_STREAM_COUNT__MASK) >> VIVS_HI_CHIP_SPECS_STREAM_COUNT__SHIFT,
        n => n,
    }
}

/// Identify the GPU. Refuses (-ENODEV) a block that does not answer: model 0,
/// all ones, or the interconnect's absent pattern. A part that answers but
/// is in no row of [`DB`] is identified from its registers alone (`from_table`
/// false) with a warning; nothing past the reset is expected to work on it.
pub fn identify(m: &impl Mmio, regs: usize, env: &impl Env) -> Result<GcIdentity, i32> {
    let mut id = GcIdentity::default();
    let identity = rd(m, regs, VIVS_HI_CHIP_IDENTITY);
    id.model = rd(m, regs, VIVS_HI_CHIP_MODEL);
    id.revision = rd(m, regs, VIVS_HI_CHIP_REV);
    id.date = rd(m, regs, VIVS_HI_CHIP_DATE);
    id.time = rd(m, regs, VIVS_HI_CHIP_TIME);
    id.customer_id = rd(m, regs, VIVS_HI_CHIP_CUSTOMER_ID);
    id.product_id = rd(m, regs, VIVS_HI_CHIP_PRODUCT_ID);
    id.eco_id = rd(m, regs, VIVS_HI_CHIP_ECO_ID);
    id.features = rd(m, regs, VIVS_HI_CHIP_FEATURE);
    id.minor_features[0] = rd(m, regs, VIVS_HI_CHIP_MINOR_FEATURE_0);
    if id.model == 0 || id.model == 0xffff_ffff || reg_absent(id.model) {
        ylog!(env, Err, "no GPU identity (model 0x{:08x}): domain or clock not up", id.model);
        return Err(-ENODEV);
    }
    // Minor feature words 1..5 (galcore reads them unconditionally; rnndb
    // has 1..5 as registers).
    for (i, off) in [
        VIVS_HI_CHIP_MINOR_FEATURE_1,
        VIVS_HI_CHIP_MINOR_FEATURE_2,
        VIVS_HI_CHIP_MINOR_FEATURE_3,
        VIVS_HI_CHIP_MINOR_FEATURE_4,
        VIVS_HI_CHIP_MINOR_FEATURE_5,
    ]
    .into_iter()
    .enumerate()
    {
        id.minor_features[i + 1] = rd(m, regs, off);
    }
    ylog!(
        env,
        Inf,
        "identity 0x{:08x}: GC{:x} rev 0x{:x} product 0x{:x} customer 0x{:x} eco {} (built {:08x} {:08x})",
        identity,
        id.model,
        id.revision,
        id.product_id,
        id.customer_id,
        id.eco_id,
        id.date,
        id.time
    );
    ylog!(
        env,
        Inf,
        "registers say: features 0x{:08x} minor0 0x{:08x} minor1 0x{:08x}",
        id.features,
        id.minor_features[0],
        id.minor_features[1]
    );
    // The i.MX 8M Nano's part only: the GPU's own stream count, which its
    // hwdb row and reference manual disagree on
    // (docs/notes/imx8mn-gc-differences.md section 4.2). Two reads; the
    // database's value stays in use.
    if id.model == DB_IMX8MN.chip_id && id.revision == DB_IMX8MN.revision {
        let specs = rd(m, regs, VIVS_HI_CHIP_SPECS);
        let specs4 = rd(m, regs, VIVS_HI_CHIP_SPECS_4);
        ylog!(env, Inf, "gc_specs: 048={specs:#010x} 09c={specs4:#010x} streams={}", spec_stream_count(specs, specs4));
    }

    if let Some(db) = DB.iter().find(|row| row.matches(&id)) {
        // The database's facts, folded into the feature words in rnndb's
        // layout so a reader of the words sees them too.
        if db.reg_mmu {
            id.minor_features[1] |= CHIP_MINOR_FEATURES1_MMU_VERSION;
        }
        if db.security {
            id.minor_features[7] |= CHIP_MINOR_FEATURES7_BIT_SECURITY;
        }
        if db.security_ahb {
            id.minor_features[10] |= CHIP_MINOR_FEATURES10_SECURITY_AHB;
        }
        id.stream_count = db.streams;
        id.register_max = db.temp_registers;
        id.thread_count = db.thread_count;
        id.shader_core_count = db.num_shader_cores;
        id.vertex_cache_size = db.vertex_cache_size;
        id.vertex_output_buffer_size = db.vertex_output_buffer_size;
        id.pixel_pipes = db.num_pixel_pipes;
        id.instruction_count = db.instruction_count;
        id.num_constants = db.number_of_constants;
        id.varyings_count = db.varying_count;
        id.from_table = true;
    } else {
        ylog!(
            env,
            Wrn,
            "GC{:x} rev 0x{:x} product 0x{:x} is not in the hardware database",
            id.model,
            id.revision,
            id.product_id
        );
    }
    id.secure_ahb = id.minor_features[7] & CHIP_MINOR_FEATURES7_BIT_SECURITY != 0
        && id.minor_features[10] & CHIP_MINOR_FEATURES10_SECURITY_AHB != 0;
    ylog!(
        env,
        Inf,
        "{}: MMU v{} secure AHB {}, {} shader cores, {} pixel pipe(s)",
        if id.from_table { "database" } else { "registers" },
        if id.minor_features[1] & CHIP_MINOR_FEATURES1_MMU_VERSION != 0 { 2 } else { 1 },
        if id.secure_ahb { "yes" } else { "no" },
        id.shader_core_count,
        id.pixel_pipes
    );
    Ok(id)
}

/// Reset attempts before giving up, and the wait between them (the C's;
/// galcore loops without a bound and waits 1 ms).
pub const RESET_ATTEMPTS: u32 = 100;
pub const RESET_RETRY_US: u32 = 10_000;
/// Soft reset held for this long. galcore: 1 ms (`gckOS_Delay(Os, 1)`);
/// the board has run 20 us since 2026-09-20.
pub const RESET_HOLD_US: u32 = 20;
/// The pulse eater galcore's `_ResetGPU` writes: 0x015B0880, i.e.
/// 0x01590880 with bit 17 (rnndb UNK17) set.
pub const PULSE_EATER_RESET: u32 = 0x015b_0880;
/// FSCALE 64 of 64: full speed (galcore writes 0x00070900, whose FSCALE
/// field is the same 64).
pub const FSCALE_FULL: u32 = 64;

/// The diagnostic read-backs of reset and init, for a fence that does not
/// retire (the STM32MP257F's first gc_fence). They read and log; they write
/// nothing and change no write's order or value. Every offset is below
/// 0x800: the CPU never reads the 0x800+ state space
/// (driver/docs/vivante-kernel-rust.md, "Hardware findings that still
/// hold"). One line per stage, at Inf, prefix `gc diag: `:
///
/// ```text
/// gc diag: reset-attempt n=<1..100> 004=0x<8 hex> 000=0x<8 hex>
/// gc diag: after-reset 3a8=0x<8 hex> 10c=0x<8 hex>
/// gc diag: after-init 3a8=0x<8 hex> 10c=0x<8 hex>
/// ```
///
/// `reset-attempt` comes after the de-isolate write of every attempt,
/// before its idle check; `after-reset` on the way out of [`reset`],
/// whether it succeeded or not; `after-init` at the end of [`init`].
///
/// What galcore 6.4.21 (ST's gcnano-binaries, gcnano-driver-stm32mp/hal/
/// kernel/arch/gc_hal_kernel_hardware.c) does with them:
/// - 0x000 CLOCK_CONTROL ("reset register" in `_ResetGPU`): FSCALE, isolate
///   (bit 19), soft reset (bit 12) when the part has no secure AHB.
/// - 0x004 IDLE_STATE ("idle register"): read once per `_ResetGPU` pass.
/// - 0x3A8 MMUv2_AHB_CONTROL: bit 0 the soft reset on a secure-AHB part in
///   "secure in normal" mode, which `_ResetGPU` sets and then writes back to
///   0 ("Release soft reset"); bit 1 the non-secure grant, which
///   `gckHARDWARE_InitializeHardware` writes as 0x2 alone (no read first, so
///   bit 0 is cleared there too); bit 3 / bit 4 the cancel-job request
///   and its done flag (`gckHARDWARE_CancelJob`); bit 5 the VGPU reset done.
///   By default [`reset`] does not write bit 0 back to 0 and [`init`]
///   preserves it: a 1 here is the state galcore clears that we do not.
///   With [`HwOptions::ahb_reset_release`] on, both lines read back what
///   galcore leaves: bit 0 clear.
/// - 0x10C PM_PULSE_EATER (the "shader clock" of `_PmClockControl`):
///   `_ResetGPU` writes it three times, `gckHARDWARE_InitializeHardware`
///   writes it ("Disable internal DFS"); galcore reads no neighbouring
///   register (0x108, 0x110) with it.
pub const DIAG_REGS: [u32; 4] =
    [VIVS_HI_CLOCK_CONTROL, VIVS_HI_IDLE_STATE, VIVS_MMUv2_AHB_CONTROL, VIVS_PM_PULSE_EATER];
const _: () = {
    let mut i = 0;
    while i < DIAG_REGS.len() {
        assert!(DIAG_REGS[i] < 0x800);
        i += 1;
    }
};

/// Opt-ins of [`reset_with`] and [`init_with`] where galcore's sequence and
/// the one every board has run differ. All off by default: [`reset`] and
/// [`init`] are `reset_with` / `init_with` with `HwOptions::default()`, and
/// write exactly what they wrote before the options existed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HwOptions {
    /// galcore 6.4.21's secure-AHB soft reset (gcnano-driver-stm32mp,
    /// hal/kernel/arch/gc_hal_kernel_hardware.c): `_ResetGPU` sets
    /// MMUv2_AHB_CONTROL (0x3A8) = 0x1 ("Set soft reset") and writes it
    /// straight back to 0x0 ("Release soft reset") before its "Wait for
    /// reset" delay and the de-isolate; `gckHARDWARE_InitializeHardware`
    /// writes 0x3A8 = 0x2 (the non-secure grant) with no read first, so bit
    /// 0 is cleared there too. Both only on a part with the secure AHB in
    /// "secure in normal" mode, which here is [`GcIdentity::secure_ahb`] for
    /// the reset; [`init`] writes the grant on every part, and so does this.
    ///
    /// On: [`reset_with`] writes 0x3A8 = 0x0 right after its 0x3A8 = 0x1,
    /// before the hold; [`init_with`] writes 0x3A8 = 0x2 in place of the
    /// read value | 0x2 (the read and its absent-pattern warning stay).
    /// Nothing else changes. Off: 0x3A8 bit 0 stays as the reset left it.
    /// galcore-init-diff's suspect 1 for the STM32MP257F's first fence.
    ///
    /// From C: `yd_gc_ahb_reset_release(true)` (ffi/vivante.rs) before the
    /// device's reset, i.e. in the board layer's `gc_board_power_on`
    /// (driver/zephyr/lib/board/stm32mp2/gc_power_mp2.c) for the
    /// STM32MP257F-DK alone. It holds for every later `yd_gc_reset` and
    /// `yd_gc_hw_init`, recovery resets included.
    pub ahb_reset_release: bool,
    /// The PPU flop reset of the STM32MP257F's GCNANOULTRA31_VIP2 (plan
    /// #548, issue #29705; docs/notes/stm32mp257f-dk-lane-z.md sections 5
    /// and 6.1). galcore 6.4.21 runs it at the end of
    /// `gckHARDWARE_InitializeHardware` on every power-on and recovery
    /// (gc_hal_kernel_hardware.c :2940-2953, :5873, :8793); Linux etnaviv
    /// queues it at the start of every ring init (etnaviv_buffer.c
    /// :106-108).
    ///
    /// On, and only on the ST identity ([`flop_reset_applies`]):
    /// [`super::cmdbuf::ring_init_with`] puts the job
    /// ([`super::flop_reset`], galcore's encoding) into the ring right
    /// after the idle loop is running and waits for the front end to come
    /// back to its idle loop with every module but the front end idle (the
    /// FE spinning there reads busy; [`super::cmdbuf::WAITLINK_IDLE_MASK`]).
    /// Every ring init runs
    /// it: the bring-up's, a recovery's (`reset_reinit`) and a power cycle's
    /// (`gc_reinit`), before any client's submit. Nothing else changes; no
    /// register write is added. Off: the ring is what it always was.
    ///
    /// From C: `yd_gc_flop_reset(true)` (ffi/vivante.rs) in the board
    /// layer's `gc_board_power_on` (gc_power_mp2.c, Kconfig
    /// `YAKOGL_STM32MP2_GC_FLOP_RESET`, default y: the DK runs the job
    /// unless an image turns it off).
    pub flop_reset: bool,
    /// galcore 6.4.21 turns SH_EU module clock gating off (PM_MODULE_CONTROLS
    /// bit 10, 0x400) on a chip without SH_CONFORMANCE_BRUTEFORCE_FIX
    /// (gc_hal_kernel_hardware.c :2803-2818); the ST row has none (hwdb
    /// :5555 = 0). The second candidate of the init-diff study (issue
    /// #29705; docs/notes/stm32mp257f-dk-lane-z.md section 6.1).
    ///
    /// On, and only on the ST identity ([`st_part`], read from the chip
    /// model and revision registers): [`init_with`] ORs 0x400 into the
    /// PM_MODULE_CONTROLS value it writes. Nothing else changes. Off: no
    /// extra register read, the write sequence is what it always was.
    ///
    /// From C: `yd_gc_sh_eu_cg_off(true)` (ffi/vivante.rs) in the board
    /// layer's `gc_board_power_on` (gc_power_mp2.c, Kconfig
    /// `YAKOGL_STM32MP2_GC_SH_EU_CG_OFF`, default n).
    pub sh_eu_cg_off: bool,
    /// The part's (model, revision) as read from CHIP_MODEL and CHIP_REV, for
    /// the clock-gating workaround of [`init_with`] (etnaviv's, on model
    /// 0x7000 revisions 0x6202 and 0x6203). `None`: no workaround and no
    /// extra register read, the write sequence is what it always was. The
    /// caller supplies it so `init_with` adds no read to the recorded
    /// traces.
    pub clock_gate_part: Option<(u32, u32)>,
    /// Two diagnostic choices for the GPU hang of the i.MX 8M Nano's GC7000UL
    /// revision 0x6203 in glmark2's `[loop]` scenes (issue #36745). That clock
    /// gating causes it is a hypothesis these make testable. They act only
    /// when [`HwOptions::clock_gate_part`] is model 0x7000 revision 0x6203.
    /// Off (the default): the write sequence is what it always was.
    ///
    /// From C: `yd_gc_rev6203_gating` (ffi/vivante.rs) in the board layer's
    /// `gc_board_power_on` (gc_power_imx8mn.c, Kconfig
    /// `YAKOGL_IMX8MN_GC_GPIPE_CG_OFF` and `YAKOGL_IMX8MN_GC_MODULE_CG_OFF`,
    /// both default n). It holds for every later `yd_gc_hw_init`, a
    /// recovery's and a power cycle's included.
    pub rev6203_gating: Rev6203Gating,
    /// The first of those choices on the i.MX8MP's GC7000UL revision 0x6204,
    /// which hangs in the same list with the same stall shape (issue #36745):
    /// [`init_with`] also sets PM_MODULE_CONTROLS bit 22, as NXP's galcore
    /// does there by the same rule as on 0x6203. A diagnostic, not a known
    /// fix. It acts only when [`HwOptions::clock_gate_part`] is model 0x7000
    /// revision 0x6204. Off (the default): the write sequence is what it
    /// always was.
    ///
    /// From C: `yd_gc_rev6204_gpipe_cg_off` (ffi/vivante.rs) in the board
    /// layer's `gc_board_gpu_powered` (imx8mp/gc_diag_imx8mp.c, Kconfig
    /// `YAKOGL_IMX8MP_GC_GPIPE_CG_OFF`, default n). It holds for every later
    /// `yd_gc_hw_init`, a recovery's and a power cycle's included.
    pub rev6204_gpipe_cg_off: bool,
    /// The register init NXP's galcore gives the i.MX 8M Nano's GC7000UL
    /// revision 0x6203, as one diagnostic for the GPU hang in glmark2's
    /// `[loop]` scenes (issue #36745); not a known fix. It acts only on model
    /// 0x7000 revision 0x6203 ([`galcore_init_applies`]): the reset's in
    /// [`reset_with`] (the pulse eater's third write and the soft reset's
    /// release), the init's in [`init_with`] ([`init_as_galcore`] in place of
    /// the usual writes, so [`HwOptions::rev6203_gating`] has no effect then)
    /// and the MMU setup stream's in [`super::mmu::enable_with`]. Off (the
    /// default): every write is what it always was.
    ///
    /// From C: `yd_gc_rev6203_init_as_galcore` (ffi/vivante.rs) in the board
    /// layer's `gc_board_power_on` (gc_power_imx8mn.c, Kconfig
    /// `YAKOGL_IMX8MN_GC_INIT_AS_GALCORE`, default n). It holds for every
    /// later reset, init and MMU enable, a recovery's and a power cycle's
    /// included.
    pub rev6203_init_as_galcore: bool,
}

/// [`HwOptions::rev6203_gating`]'s choices; each holds without the other.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rev6203Gating {
    /// [`init_with`] also sets PM_MODULE_CONTROLS bit 22, as NXP's galcore
    /// does on a chip with NEW_GPIPE and without GPIPE_CLOCK_GATE_FIX
    /// (gc_hal_kernel_hardware.c, linux-imx lf-6.12.y).
    pub gpipe_cg_off: bool,
    /// [`init_with`] leaves PM_POWER_CONTROLS bit 0
    /// (ENABLE_MODULE_CLOCK_GATING) clear: no module is clock-gated.
    pub module_cg_off: bool,
}

/// PM_MODULE_CONTROLS bit 10: SH_EU module clock gating disabled.
pub const VIVS_PM_MODULE_CONTROLS_DISABLE_MODULE_CLOCK_GATING_SH_EU: u32 = 0x0000_0400;

/// PM_MODULE_CONTROLS bit 7: TX module clock gating disabled.
pub const VIVS_PM_MODULE_CONTROLS_DISABLE_MODULE_CLOCK_GATING_TX: u32 = 0x0000_0080;
/// PM_MODULE_CONTROLS bits 5 and 6: SE and RA module clock gating disabled.
pub const VIVS_PM_MODULE_CONTROLS_DISABLE_MODULE_CLOCK_GATING_SE_RA: u32 = 0x0000_0020 | 0x0000_0040;

/// PM_MODULE_CONTROLS bit 22: galcore's "Disable GPIPE clock gating". rnndb
/// has no name for it.
pub const VIVS_PM_MODULE_CONTROLS_DISABLE_MODULE_CLOCK_GATING_GPIPE: u32 = 0x0040_0000;

/// The registers only [`init_as_galcore`] writes. rnndb's constants in
/// [`super::regs`] have none of them; the names say what galcore's comments do.
const MEMORY_COUNTER_RESET: u32 = 0x03c;
const HI_090: u32 = 0x090;
const HI_090_BIT6: u32 = 1 << 6;
const MEMORY_DEBUG: u32 = 0x414;
const MEMORY_DEBUG_FAST_CLEAR_BYPASS: u32 = 1 << 20;
const MEMORY_DEBUG_COMPRESSION_BYPASS: u32 = 1 << 21;
const NO_L2_55C: u32 = 0x55c;

/// Whether [`HwOptions::rev6203_init_as_galcore`] acts on the part: the option
/// is on and the part is the i.MX 8M Nano's ([`DB_IMX8MN`]).
pub fn galcore_init_applies(opts: HwOptions, model: u32, rev: u32) -> bool {
    opts.rev6203_init_as_galcore && (model, rev) == (DB_IMX8MN.chip_id, DB_IMX8MN.revision)
}

/// The part's (model, revision) registers, for [`HwOptions::clock_gate_part`].
pub fn part_of(m: &impl Mmio, regs: usize) -> (u32, u32) {
    (rd(m, regs, VIVS_HI_CHIP_MODEL), rd(m, regs, VIVS_HI_CHIP_REV))
}

/// The extra PM_MODULE_CONTROLS bits Linux's etnaviv sets for the model
/// 0x7000 revisions that need them (`etnaviv_gpu.c` `etnaviv_hw_reset`'s
/// init, v6.12 :645-655): TX on 0x6202 and 0x6203, SE and RA on 0x6202 only.
/// Revision 0x6204 (the i.MX8MP) gets none. PM_POWER_CONTROLS bit 0 stays
/// on, as in etnaviv.
fn clock_gate_workaround(model: u32, rev: u32) -> u32 {
    if model != 0x7000 {
        return 0;
    }
    match rev {
        0x6202 => {
            VIVS_PM_MODULE_CONTROLS_DISABLE_MODULE_CLOCK_GATING_TX
                | VIVS_PM_MODULE_CONTROLS_DISABLE_MODULE_CLOCK_GATING_SE_RA
        }
        0x6203 => VIVS_PM_MODULE_CONTROLS_DISABLE_MODULE_CLOCK_GATING_TX,
        _ => 0,
    }
}

/// Whether the model and revision registers read as the ST part's
/// ([`DB_STM32MP257F`]'s model and revision).
fn st_part(m: &impl Mmio, regs: usize) -> bool {
    rd(m, regs, VIVS_HI_CHIP_MODEL) == DB_STM32MP257F.chip_id
        && rd(m, regs, VIVS_HI_CHIP_REV) == DB_STM32MP257F.board_revision
}

/// Whether [`HwOptions::flop_reset`] runs the job on the part `id`: the
/// option is on and the part is model 0x8000 revision 0x6205
/// ([`DB_STM32MP257F`]'s model and revision). The GC7000UL never runs it.
pub fn flop_reset_applies(id: &GcIdentity, opts: HwOptions) -> bool {
    opts.flop_reset && id.model == DB_STM32MP257F.chip_id && id.revision == DB_STM32MP257F.board_revision
}

/// The `gc diag: after-reset` / `after-init` line (see [`DIAG_REGS`]).
fn diag_readback(m: &impl Mmio, regs: usize, env: &impl Env, stage: &str) {
    let ahb = rd(m, regs, VIVS_MMUv2_AHB_CONTROL);
    let pe = rd(m, regs, VIVS_PM_PULSE_EATER);
    ylog!(env, Inf, "gc diag: {} 3a8=0x{:08x} 10c=0x{:08x}", stage, ahb, pe);
}

/// Reset the GPU to idle. galcore `_ResetGPU`'s sequence:
/// 1. clock gating off, the pulse eater programmed and its DISABLE pulsed;
/// 2. FSCALE loaded (CMD_LOAD up then down);
/// 3. isolate; soft reset -- through MMUv2_AHB_CONTROL.RESET when the part
///    has the secure AHB (galcore: SECURITY_AHB in "secure in normal"
///    mode), CLOCK_CONTROL.SOFT_RESET otherwise; hold; release; de-isolate;
/// 4. idle: IDLE_STATE (every module but AXI_LP), CLOCK_CONTROL IDLE_3D
///    and IDLE_2D, and the MMU control's ENABLE clear (SEC_CONTROL on the
///    secure AHB, CONTROL otherwise), else retry;
/// 5. debug registers enabled.
///
/// Values that are the board's rather than galcore's: clock gating is
/// turned off in PM_POWER_CONTROLS (galcore writes 0 to PM_MODULE_CONTROLS),
/// the pulse eater is written twice not three times, CLOCK_CONTROL is
/// written with FSCALE alone (galcore also writes the read-only idle bits
/// and DISABLE_DEBUG_REGISTERS), every module must be idle (galcore checks
/// FE only), one clean pass suffices (galcore wants two) and the waits are
/// RESET_HOLD_US / RESET_RETRY_US. That is the sequence that has reset
/// this GPU on every board run. galcore also writes the secure-AHB soft
/// reset back to 0 before its wait; that is the opt-in
/// [`HwOptions::ahb_reset_release`] of [`reset_with`].
pub fn reset(m: &impl Mmio, regs: usize, env: &impl Env, id: &GcIdentity) -> Result<(), i32> {
    reset_with(m, regs, env, id, HwOptions::default())
}

/// [`reset`] with the opt-ins of `opts` ([`HwOptions`]).
pub fn reset_with(m: &impl Mmio, regs: usize, env: &impl Env, id: &GcIdentity, opts: HwOptions) -> Result<(), i32> {
    let idle_mask = !VIVS_HI_IDLE_STATE_AXI_LP;
    let mmu_v2 = id.minor_features[1] & CHIP_MINOR_FEATURES1_MMU_VERSION != 0;
    let as_galcore = galcore_init_applies(opts, id.model, id.revision);
    let ahb_release = (opts.ahb_reset_release || as_galcore) && id.secure_ahb;
    if ahb_release {
        ylog!(env, Inf, "reset: AHB soft reset released as galcore does (0x3a8 = 0x1 then 0x0; opt-in)");
    }
    for attempt in 0..RESET_ATTEMPTS {
        // 1. clock gating off, pulse eater
        wr(m, regs, VIVS_PM_POWER_CONTROLS, 0);
        let _ = rd(m, regs, VIVS_PM_POWER_CONTROLS);
        let mut pe = PULSE_EATER_RESET;
        wr(m, regs, VIVS_PM_PULSE_EATER, pe);
        pe |= VIVS_PM_PULSE_EATER_DISABLE;
        wr(m, regs, VIVS_PM_PULSE_EATER, pe);
        if as_galcore {
            // galcore's third write (`_ResetGPU`, :8792): DISABLE clear again.
            wr(m, regs, VIVS_PM_PULSE_EATER, PULSE_EATER_RESET);
        }
        let _ = rd(m, regs, VIVS_PM_PULSE_EATER);

        // 2. FSCALE
        let mut control = vivs_hi_clock_control_fscale_val(FSCALE_FULL);
        wr(m, regs, VIVS_HI_CLOCK_CONTROL, control | VIVS_HI_CLOCK_CONTROL_FSCALE_CMD_LOAD);
        wr(m, regs, VIVS_HI_CLOCK_CONTROL, control);

        // 3. isolate, soft reset, release, de-isolate
        control |= VIVS_HI_CLOCK_CONTROL_ISOLATE_GPU;
        wr(m, regs, VIVS_HI_CLOCK_CONTROL, control);
        if id.secure_ahb {
            wr(m, regs, VIVS_MMUv2_AHB_CONTROL, VIVS_MMUv2_AHB_CONTROL_RESET);
            if ahb_release {
                // galcore's "Release soft reset", before its wait.
                wr(m, regs, VIVS_MMUv2_AHB_CONTROL, 0);
            }
        } else {
            control |= VIVS_HI_CLOCK_CONTROL_SOFT_RESET;
            wr(m, regs, VIVS_HI_CLOCK_CONTROL, control);
        }
        env.busy_wait_us(RESET_HOLD_US);
        control &= !VIVS_HI_CLOCK_CONTROL_SOFT_RESET;
        wr(m, regs, VIVS_HI_CLOCK_CONTROL, control);
        control &= !VIVS_HI_CLOCK_CONTROL_ISOLATE_GPU;
        wr(m, regs, VIVS_HI_CLOCK_CONTROL, control);
        let diag_idle = rd(m, regs, VIVS_HI_IDLE_STATE);
        let diag_clk = rd(m, regs, VIVS_HI_CLOCK_CONTROL);
        ylog!(env, Inf, "gc diag: reset-attempt n={} 004=0x{:08x} 000=0x{:08x}", attempt + 1, diag_idle, diag_clk);

        // 4. idle?
        let idle = rd(m, regs, VIVS_HI_IDLE_STATE);
        if idle & idle_mask != idle_mask {
            env.busy_wait_us(RESET_RETRY_US);
            continue;
        }
        control = rd(m, regs, VIVS_HI_CLOCK_CONTROL);
        if control & VIVS_HI_CLOCK_CONTROL_IDLE_3D == 0 || control & VIVS_HI_CLOCK_CONTROL_IDLE_2D == 0 {
            env.busy_wait_us(RESET_RETRY_US);
            continue;
        }
        if mmu_v2 {
            let mmu = rd(m, regs, if id.secure_ahb { VIVS_MMUv2_SEC_CONTROL } else { VIVS_MMUv2_CONTROL });
            if mmu & VIVS_MMUv2_CONTROL_ENABLE != 0 {
                env.busy_wait_us(RESET_RETRY_US);
                continue;
            }
        }
        // 5. debug registers on
        control &= !VIVS_HI_CLOCK_CONTROL_DISABLE_DEBUG_REGISTERS;
        wr(m, regs, VIVS_HI_CLOCK_CONTROL, control);
        ylog!(env, Inf, "reset to idle: CLOCK_CONTROL=0x{:08x} IDLE_STATE=0x{:08x}", control, idle);
        diag_readback(m, regs, env, "after-reset");
        return Ok(());
    }
    let idle = rd(m, regs, VIVS_HI_IDLE_STATE);
    let control = rd(m, regs, VIVS_HI_CLOCK_CONTROL);
    let not = |b: bool| if b { "" } else { "not " };
    ylog!(
        env,
        Err,
        "GPU failed to reset: FE {}idle, 3D {}idle, 2D {}idle (IDLE=0x{:08x} CLK=0x{:08x})",
        not(idle & VIVS_HI_IDLE_STATE_FE != 0),
        not(control & VIVS_HI_CLOCK_CONTROL_IDLE_3D != 0),
        not(control & VIVS_HI_CLOCK_CONTROL_IDLE_2D != 0),
        idle,
        control
    );
    diag_readback(m, regs, env, "after-reset");
    Err(-EBUSY)
}

/// A write whose posting must complete before what follows (read back).
fn wr_sync(m: &impl Mmio, regs: usize, off: u32, v: u32) {
    wr(m, regs, off, v);
    let _ = rd(m, regs, off);
}

/// The register init after reset. galcore `gckHARDWARE_InitializeHardware`
/// writes the same registers: PM_POWER_CONTROLS bit 0, PM_MODULE_CONTROLS
/// (RA_HZ and RA_EZ unconditionally), the AHB non-secure grant (0x2 on a
/// secure-AHB part), the pulse eater by read-modify-write, INTR_ENBL all
/// ones. Values that are the board's, not galcore's (driver/docs/
/// vivante-kernel-rust.md "Where galcore differs"): galcore ends with
/// module clock gating *off* on revision 0x6202 and sets four more
/// MODULE_CONTROLS bits there (0x004300e0 in all); on 0x6203 and 0x6204 it
/// leaves gating on and sets two more (TX and GPIPE, 0x00430080 in all). It
/// writes AXI_CONFIG only on older parts, and does not set the pulse eater's
/// INTERNAL_DFS without gcdDVFS: it sets bit 17 and keeps bit 16 as read
/// (gc_hal_kernel_hardware.c :2853-2867, linux-imx `df24f942`; each ORed term
/// keeps the other's old bit). This is the init every board run since
/// 2026-09-20 has used. On the i.MX 8M Nano (0x6203) NXP's driver 6.4.11.p4
/// was read to hold 0x00140021 in 0x100 and 0x00430080 in 0x104 while
/// rendering (issue #36961); [`HwOptions::rev6203_init_as_galcore`] gives that
/// part galcore's writes.
pub fn init(m: &impl Mmio, regs: usize, env: &impl Env) {
    init_with(m, regs, env, HwOptions::default())
}

/// [`init`] with the opt-ins of `opts` ([`HwOptions`]).
pub fn init_with(m: &impl Mmio, regs: usize, env: &impl Env, opts: HwOptions) {
    if opts.clock_gate_part.is_some_and(|(model, rev)| galcore_init_applies(opts, model, rev)) {
        init_as_galcore(m, regs, env);
        log_init(m, regs, env);
        return;
    }
    // Module-level clock gating on, the rasteriser's HZ and EZ gating
    // disabled.
    let mut ppc = rd(m, regs, VIVS_PM_POWER_CONTROLS) | VIVS_PM_POWER_CONTROLS_ENABLE_MODULE_CLOCK_GATING;
    let mut pmc = rd(m, regs, VIVS_PM_MODULE_CONTROLS)
        | VIVS_PM_MODULE_CONTROLS_DISABLE_MODULE_CLOCK_GATING_RA_HZ
        | VIVS_PM_MODULE_CONTROLS_DISABLE_MODULE_CLOCK_GATING_RA_EZ;
    if let Some((model, rev)) = opts.clock_gate_part {
        pmc |= clock_gate_workaround(model, rev);
        if (model, rev) == (DB_IMX8MN.chip_id, DB_IMX8MN.revision) {
            if opts.rev6203_gating.gpipe_cg_off {
                pmc |= VIVS_PM_MODULE_CONTROLS_DISABLE_MODULE_CLOCK_GATING_GPIPE;
            }
            if opts.rev6203_gating.module_cg_off {
                ppc &= !VIVS_PM_POWER_CONTROLS_ENABLE_MODULE_CLOCK_GATING;
            }
        }
        if (model, rev) == (DB_IMX8MP.chip_id, DB_IMX8MP.board_revision) && opts.rev6204_gpipe_cg_off {
            pmc |= VIVS_PM_MODULE_CONTROLS_DISABLE_MODULE_CLOCK_GATING_GPIPE;
        }
    }
    if opts.sh_eu_cg_off && st_part(m, regs) {
        pmc |= VIVS_PM_MODULE_CONTROLS_DISABLE_MODULE_CLOCK_GATING_SH_EU;
    }
    wr_sync(m, regs, VIVS_PM_POWER_CONTROLS, ppc);
    wr_sync(m, regs, VIVS_PM_MODULE_CONTROLS, pmc);

    // AXI cache attributes: AWCACHE and ARCACHE 2 (cacheable, no allocate).
    wr(
        m,
        regs,
        VIVS_HI_AXI_CONFIG,
        (2 << VIVS_HI_AXI_CONFIG_AWCACHE__SHIFT) | (2 << VIVS_HI_AXI_CONFIG_ARCACHE__SHIFT),
    );

    // The secure AHB starts refusing non-secure accesses: grant them. A
    // read of the absent pattern is not folded back (measured, see
    // [`reg_absent`]).
    let mut ahb = rd(m, regs, VIVS_MMUv2_AHB_CONTROL);
    if reg_absent(ahb) {
        ylog!(
            env,
            Wrn,
            "AHB_CONTROL (0x{:03x}) reads 0x{:08x}: the interconnect's pattern for an address no slave decodes; writing the non-secure grant alone",
            VIVS_MMUv2_AHB_CONTROL,
            ahb
        );
        ahb = 0;
    }
    if opts.ahb_reset_release {
        // galcore writes the grant alone, which clears the soft reset bit.
        ahb = 0;
    }
    wr(m, regs, VIVS_MMUv2_AHB_CONTROL, ahb | VIVS_MMUv2_AHB_CONTROL_NONSEC_ACCESS);

    // Pulse eater: read-modify-write of the internal-DFS bit.
    let pe = rd(m, regs, VIVS_PM_PULSE_EATER) | VIVS_PM_PULSE_EATER_INTERNAL_DFS;
    wr_sync(m, regs, VIVS_PM_PULSE_EATER, pe);

    // Every event bit and both error bits; there is no per-event enable.
    wr(m, regs, VIVS_HI_INTR_ENBL, 0xffff_ffff);
    log_init(m, regs, env);
}

/// galcore's register init for the GC7000UL revision 0x6203, in galcore's
/// order ([`HwOptions::rev6203_init_as_galcore`]).
///
/// Lines are gc_hal_kernel_hardware.c's of NXP's linux-imx at `df24f942`;
/// "DB" is the part's row in gc_feature_database.h (:17945, `gc7000ULN_v122`).
/// The first three writes are `gckHARDWARE_Construct`'s, which galcore makes
/// once after its first reset (0x414 again after a power-up, :6065). They are
/// made in every init here, because a reset or a power cycle may undo them.
/// The rest is `gckHARDWARE_InitializeHardware`'s. AXI_CONFIG (0x008) is not
/// written: galcore's list of parts for it does not name this one
/// (:2837-2845). galcore sets the MMU up between 0x100 and 0x104 (:2618); here
/// it follows the init, as in every init of this driver, and nothing but its
/// setup stream runs before both are done.
fn init_as_galcore(m: &impl Mmio, regs: usize, env: &impl Env) {
    // :2006-2010, no 64K L2 cache (the feature is always false, :1214).
    wr(m, regs, NO_L2_55C, 0x00ff_ffff);
    // `gckHARDWARE_SetFastClear`, :5644-5665: neither fast clear (DB:18057)
    // nor compression (the default less depth, never none) is bypassed.
    let debug = rd(m, regs, MEMORY_DEBUG);
    wr(m, regs, MEMORY_DEBUG, debug & !(MEMORY_DEBUG_FAST_CLEAR_BYPASS | MEMORY_DEBUG_COMPRESSION_BYPASS));
    // :2043-2056, without gcdDEC_ENABLE_AHB.
    let hi = rd(m, regs, HI_090);
    wr(m, regs, HI_090, hi & !HI_090_BIT6);

    // :2407-2414, the non-secure grant alone (SECURITY_AHB, DB:18388).
    wr(m, regs, VIVS_MMUv2_AHB_CONTROL, VIVS_MMUv2_AHB_CONTROL_NONSEC_ACCESS);
    // :2415-2420, "Reset memory counters".
    wr(m, regs, MEMORY_COUNTER_RESET, 0xffff_ffff);
    wr(m, regs, MEMORY_COUNTER_RESET, 0);
    // :2440-2462, module clock gating on.
    let ppc = rd(m, regs, VIVS_PM_POWER_CONTROLS);
    wr_sync(m, regs, VIVS_PM_POWER_CONTROLS, ppc | VIVS_PM_POWER_CONTROLS_ENABLE_MODULE_CLOCK_GATING);
    // :2669-2729 and :2809-2814: TX by the revision list, GPIPE (NEW_GPIPE,
    // DB:18302, and never GPIPE_CLOCK_GATE_FIX, :1320), RA_HZ and RA_EZ.
    let pmc = rd(m, regs, VIVS_PM_MODULE_CONTROLS);
    wr_sync(
        m,
        regs,
        VIVS_PM_MODULE_CONTROLS,
        pmc | VIVS_PM_MODULE_CONTROLS_DISABLE_MODULE_CLOCK_GATING_TX
            | VIVS_PM_MODULE_CONTROLS_DISABLE_MODULE_CLOCK_GATING_GPIPE
            | VIVS_PM_MODULE_CONTROLS_DISABLE_MODULE_CLOCK_GATING_RA_HZ
            | VIVS_PM_MODULE_CONTROLS_DISABLE_MODULE_CLOCK_GATING_RA_EZ,
    );
    // :2847-2868 without gcdDVFS: bit 17 set, bit 16 as read, bit 18 not set.
    let pe = rd(m, regs, VIVS_PM_PULSE_EATER);
    wr_sync(m, regs, VIVS_PM_PULSE_EATER, pe | VIVS_PM_PULSE_EATER_UNK17);
    // :2909-2910.
    wr(m, regs, VIVS_HI_INTR_ENBL, 0xffff_ffff);

    ylog!(
        env,
        Inf,
        "hw init: as galcore (rev 0x6203 diagnosis): 100=0x{:08x} 104=0x{:08x} 090=0x{:08x} 414=0x{:08x} 55c=0x{:08x}",
        rd(m, regs, VIVS_PM_POWER_CONTROLS),
        rd(m, regs, VIVS_PM_MODULE_CONTROLS),
        rd(m, regs, HI_090),
        rd(m, regs, MEMORY_DEBUG),
        rd(m, regs, NO_L2_55C)
    );
}

/// [`PerfUngate`]'s modes: 0 writes nothing.
pub const PERF_UNGATE_OFF: u32 = 0;
/// PM_POWER_CONTROLS (0x100) bit 0 clear: no module clock gating.
pub const PERF_UNGATE_MODULES: u32 = 1;
/// That, and PM_PULSE_EATER (0x10C) bit 16 clear.
pub const PERF_UNGATE_PULSE_EATER: u32 = 2;

/// Module clock gating off while a measurement reads the module counters
/// (MC_PROFILE), which read 0 on the STM32MP257F-DK and the i.MX8MP with the
/// gating [`init`] leaves on. That the gating is the cause is an inference.
/// Linux etnaviv clears 0x100 bit 0 around a submit it measures; galcore
/// clears it while it profiles, and 0x10C bit 16 too.
///
/// Off by default, and then nothing is read or written. Going on saves the
/// registers it changes and going off writes them back. A reset and the init
/// after it turn the gating on again: [`Self::after_init`] saves the init's
/// values and applies the mode once more.
#[derive(Debug, Default)]
pub struct PerfUngate {
    mode: AtomicU32,
    /// PM_POWER_CONTROLS and PM_PULSE_EATER before the mode was applied.
    power: AtomicU32,
    pulse: AtomicU32,
}

impl PerfUngate {
    pub const fn new() -> PerfUngate {
        PerfUngate { mode: AtomicU32::new(PERF_UNGATE_OFF), power: AtomicU32::new(0), pulse: AtomicU32::new(0) }
    }

    /// Change the mode, with no kick in flight and no reset running (the
    /// caller's to ensure). The mode in force: nothing is done. -EINVAL for
    /// one that does not exist.
    pub fn set(&self, m: &impl Mmio, regs: usize, env: &impl Env, mode: u32) -> Result<(), i32> {
        if mode > PERF_UNGATE_PULSE_EATER {
            return Err(-EINVAL);
        }
        let old = self.mode.swap(mode, Ordering::Relaxed);
        if mode == old {
            return Ok(());
        }
        if old == PERF_UNGATE_PULSE_EATER {
            wr_sync(m, regs, VIVS_PM_PULSE_EATER, self.pulse.load(Ordering::Relaxed));
        }
        if old != PERF_UNGATE_OFF {
            wr_sync(m, regs, VIVS_PM_POWER_CONTROLS, self.power.load(Ordering::Relaxed));
        }
        self.apply(m, regs);
        self.log(m, regs, env);
        Ok(())
    }

    /// After every [`init_with`]: the mode in force, on the init's values.
    pub fn after_init(&self, m: &impl Mmio, regs: usize, env: &impl Env) {
        if self.mode.load(Ordering::Relaxed) != PERF_UNGATE_OFF {
            self.apply(m, regs);
            self.log(m, regs, env);
        }
    }

    fn apply(&self, m: &impl Mmio, regs: usize) {
        let mode = self.mode.load(Ordering::Relaxed);
        if mode != PERF_UNGATE_OFF {
            let power = rd(m, regs, VIVS_PM_POWER_CONTROLS);
            self.power.store(power, Ordering::Relaxed);
            wr_sync(m, regs, VIVS_PM_POWER_CONTROLS, power & !VIVS_PM_POWER_CONTROLS_ENABLE_MODULE_CLOCK_GATING);
        }
        if mode == PERF_UNGATE_PULSE_EATER {
            let pulse = rd(m, regs, VIVS_PM_PULSE_EATER);
            self.pulse.store(pulse, Ordering::Relaxed);
            wr_sync(m, regs, VIVS_PM_PULSE_EATER, pulse & !VIVS_PM_PULSE_EATER_UNK16);
        }
    }

    fn log(&self, m: &impl Mmio, regs: usize, env: &impl Env) {
        ylog!(
            env,
            Inf,
            "perf ungate: mode {}: 100=0x{:08x} 10c=0x{:08x}",
            self.mode.load(Ordering::Relaxed),
            rd(m, regs, VIVS_PM_POWER_CONTROLS),
            rd(m, regs, VIVS_PM_PULSE_EATER)
        );
    }
}

/// What an init left, read back: its log lines.
fn log_init(m: &impl Mmio, regs: usize, env: &impl Env) {
    let axi = rd(m, regs, VIVS_HI_AXI_CONFIG);
    let ahb = rd(m, regs, VIVS_MMUv2_AHB_CONTROL);
    let intr = rd(m, regs, VIVS_HI_INTR_ENBL);
    ylog!(
        env,
        Inf,
        "hw init: AXI_CONFIG 0x{:08x}{} AHB_CONTROL 0x{:08x}{} INTR_ENBL 0x{:08x}",
        axi,
        if axi == 0 { " (write-only or absent)" } else { "" },
        ahb,
        if reg_absent(ahb) { " (absent: no slave at that address)" } else { "" },
        intr
    );
    diag_readback(m, regs, env, "after-init");
}

/// The busy modules of an IDLE_STATE word (a set bit means idle), as
/// " FE PE SH": the stall dump's decode.
pub fn busy_modules(idle: u32, out: &mut [u8; 32]) -> usize {
    const MODS: [(&[u8; 2], u32); 9] = [
        (b"FE", VIVS_HI_IDLE_STATE_FE),
        (b"DE", VIVS_HI_IDLE_STATE_DE),
        (b"PE", VIVS_HI_IDLE_STATE_PE),
        (b"SH", VIVS_HI_IDLE_STATE_SH),
        (b"PA", VIVS_HI_IDLE_STATE_PA),
        (b"SE", VIVS_HI_IDLE_STATE_SE),
        (b"RA", VIVS_HI_IDLE_STATE_RA),
        (b"TX", VIVS_HI_IDLE_STATE_TX),
        (b"MC", VIVS_HI_IDLE_STATE_MC),
    ];
    let mut n = 0;
    for (name, bit) in MODS {
        if idle & bit == 0 {
            out[n] = b' ';
            out[n + 1..n + 3].copy_from_slice(name);
            n += 3;
        }
    }
    n
}

/// Log which modules are busy.
pub fn log_idle_state(env: &impl Env, idle: u32) {
    let mut b = [0u8; 32];
    let n = busy_modules(idle, &mut b);
    if n == 0 {
        ylog!(env, Err, "idle: every module idle (0x{:08x})", idle);
    } else {
        let s = core::str::from_utf8(&b[..n]).unwrap_or("?");
        ylog!(env, Err, "idle: BUSY ->{} (0x{:08x}; a set bit means idle)", s, idle);
    }
}
