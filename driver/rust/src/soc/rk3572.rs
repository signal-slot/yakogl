// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Rockchip RK3572 (Forlinx OK3572-C, issue #27010): the Mali-G310's
//! power and clocks, as the Mali kernel side needs them before the GPU's
//! first register read. Three parts, each over [`Mmio`] or an SMC conduit:
//!
//! - PMU domain 1, `RK3572_PD_GPU` ([`pd_gpu_on`], [`pd_gpu_off`]), with its
//!   QoS block and shaping word saved before a power-off and restored after
//!   the next power-on ([`QosSave`]);
//! - the CRU gates of the GPU's clocks ([`gpu_clk`], [`gpu_gates_open`]);
//! - the GPU's main clock, an SCMI clock served by the BL31 over SMC
//!   ([`SmcShmem`], [`gpu_clock_on`], [`gpu_clock_off`]).
//!
//! [`gpu_up`] and [`gpu_down`] are the whole sequence; the register map,
//! the order and how they differ from the RK3588 (`soc::rk3588`) are in
//! docs/notes/rk3572-gpu-power.md, with the unknowns the first board run
//! reads.
//!
//! Facts from Rockchip's kernel (github.com/rockchip-linux/kernel, branch
//! `develop-6.12`, commit 470f9dccbdc42e7b8a824d0a5c5640a10e9457d2;
//! GPL-2.0, the dt-bindings headers GPL-2.0-only OR MIT: facts and
//! file:line only, nothing transcribed). Paths are relative to that tree;
//! `pm-domains.c` is drivers/pmdomain/rockchip/pm-domains.c, `clk-rk3572.c`
//! drivers/clk/rockchip/clk-rk3572.c, `rk3572.dtsi`
//! arch/arm64/boot/dts/rockchip/rk3572.dtsi. Rockchip's U-Boot
//! (github.com/rockchip-linux/u-boot, branch `v5`, commit
//! 18e35f2e75dd2c97c704c8a52ee9bffeef239165) has no GPU clock or
//! power-domain code for the RK3572 (drivers/clk/rockchip/clk_rk3572.c names
//! no GPU clock; it sets only the CPU clocks over SCMI, :2498-2524): the GPU
//! is in the state the BL31 and the boot ROM leave.
//!
//! The SCMI clock's server is Rockchip's binary BL31; no source of it is
//! public. What it does for clock [`SCMI_CLK_GPU`] (the rate it makes of a
//! request, whether it moves the GPU onto its PVTPLL, whether its enable is
//! the CRU gate of the same number) is measured on the board, and the one
//! value the code checks against goes into [`MEASURED_RATE_HZ`].

use crate::firmware::scmi::{self, Transport};
use crate::mmio::Mmio;

/// The CRU (`clock-controller@26090000`, rk3572.dtsi:2119-2121).
pub const CRU_BASE: usize = 0x2609_0000;
/// The PMU (`power-management@26550000`, rk3572.dtsi:2225-2228), whose
/// `rockchip,grf` is [`SYS_GRF_BASE`].
pub const PMU_BASE: usize = 0x2655_0000;
/// SYS_GRF (`syscon@26010000`, rk3572.dtsi:1888-1891): the PMU driver's
/// `grf` (pm-domains.c:2170), which holds the firmware shift status.
pub const SYS_GRF_BASE: usize = 0x2601_0000;
/// The GPU's QoS block (`qos_gpu`, rk3572.dtsi:3419-3422, 0x20 bytes) and
/// its shaping word (`shaping_gpu`, :3424-3427), the `pm_qos` and
/// `pm_shaping` of PD_GPU (:2244-2248).
pub const QOS_GPU_BASE: usize = 0x2780_5000;
pub const SHAPING_GPU_BASE: usize = 0x2780_5088;
/// The GPU's PVTPLL (`gpu_pvtpll`, rk3572.dtsi:2158-2161) and GPU_GRF
/// (`gpu_grf`, :1913-1916), the OPP table's `rockchip,pvtpll` and
/// `rockchip,grf` (:5487, :5496). Named for the board run's reads; nothing
/// here touches them (the BL31 owns the PVTPLL).
pub const GPU_PVTPLL_BASE: usize = 0x2611_0000;
pub const GPU_GRF_BASE: usize = 0x2601_e000;
/// The GPU (`gpu@2d000000`, rk3572.dtsi:5447-5449, 2 MiB).
pub const GPU_BASE: usize = 0x2d00_0000;

/// The SCMI channel: `arm,scmi-smc` with `arm,smc-id` 0x82000010 and one
/// protocol, clock 0x14 (rk3572.dtsi:1178-1190); its shared memory
/// `scmi-shmem@4010f000`, 0x100 bytes (:5587-5590).
pub const SCMI_SMC_ID: u32 = 0x8200_0010;
pub const SCMI_SHMEM_BASE: usize = 0x4010_f000;
pub const SCMI_SHMEM_SIZE: usize = 0x100;

/// `RK3572_CLKGATE_CON(x)` (drivers/clk/rockchip/clk.h:591).
pub const fn clkgate_con(x: usize) -> usize {
    0x800 + 4 * x
}

/// `RK3572_CLKSEL_CON(x)` (clk.h:590).
pub const fn clksel_con(x: usize) -> usize {
    0x300 + 4 * x
}

/// A CRU gate: the `CLKGATE_CON` index and its bit. Every gate here is
/// `GFLAGS` (clk-rk3572.c:355): a set bit is the clock gated, and a write
/// changes only the bits whose twin in 31:16 is set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gate {
    pub con: usize,
    pub bit: u32,
}

/// Open `gate` in the CRU mapped at `cru`: `Ok(true)` when it was gated and
/// now reads open, `Ok(false)` when it already read open (nothing written),
/// `Err(read_back)` when it still reads gated after the write.
///
/// # Panics
/// On a bit above 15, a programming error.
pub fn gate_open(m: &impl Mmio, cru: usize, gate: Gate) -> Result<bool, u32> {
    assert!(gate.bit < 16, "{gate:?}");
    let addr = cru + clkgate_con(gate.con);
    let bit = 1u32 << gate.bit;
    if m.read32(addr) & bit == 0 {
        return Ok(false);
    }
    m.write32(addr, bit << 16);
    let now = m.read32(addr);
    if now & bit != 0 {
        return Err(now);
    }
    Ok(true)
}

/// The GPU's clocks in the CRU (clk-rk3572.c:1549-1563, the "pd_gpu"
/// branches; ids from include/dt-bindings/clock/rockchip,rk3572-cru.h:
/// 476-480).
///
/// - `clk_gpu_src` (461): mux `CLKSEL_CON(202)` bits 7:5 over GPLL, CPLL,
///   AUPLL, SPLL and a dummy BPLL (clk-rk3572.c:373), divider bits 4:0;
///   gate `CLKGATE_CON(84)` bit 1. No PVTPLL input: the kernel's CRU table
///   cannot put the GPU on its PVTPLL (the RK3588's `CLKSEL_CON(158)` bit 14
///   can, `rk3588::gpu_clk::PVTPLL`).
/// - `clk_gpu` (462), gate bit 3; `clk_gpu_coregroup` (463), divider
///   `CLKSEL_CON(202)` bits 13:9, gate bit 5; `clk_gpu_stacks` (464),
///   divider `CLKSEL_CON(203)` bits 4:0, gate bit 6: all three from
///   `clk_gpu_src`, the GPU node's `clocks` beside the SCMI clock
///   (rk3572.dtsi:5455-5458).
/// - `pclk_gpu_root` (465): mux `CLKSEL_CON(203)` bits 6:5 over CPLL/10,
///   CPLL/20 and xin24m (clk-rk3572.c:383), gate bit 7. No clock of the
///   kernel's table hangs from it; the GPU OPP table names it in
///   `rockchip,opp-clocks` beside `CLK_GPU` (rk3572.dtsi:5503). It is
///   opened with the others; whether the GPU's registers need it is a
///   board reading (`CLKGATE_CON(84)` under Linux with the GPU active).
///
/// The CRU node assigns `CLK_GPU` 200 MHz at boot (rk3572.dtsi:2126-2140).
pub mod gpu_clk {
    use super::Gate;

    pub const SEL_CON: usize = 202;
    pub const STACKS_SEL_CON: usize = 203;
    pub const SRC_DIV_MASK: u32 = 0x1f;
    pub const SRC_MUX_SHIFT: u32 = 5;
    pub const SRC_MUX_MASK: u32 = 0x7 << SRC_MUX_SHIFT;
    pub const COREGROUP_DIV_SHIFT: u32 = 9;
    pub const COREGROUP_DIV_MASK: u32 = 0x1f << COREGROUP_DIV_SHIFT;
    pub const STACKS_DIV_MASK: u32 = 0x1f;
    pub const PCLK_MUX_SHIFT: u32 = 5;
    pub const PCLK_MUX_MASK: u32 = 0x3 << PCLK_MUX_SHIFT;

    pub const GATE_CON: usize = 84;
    pub const SRC: Gate = Gate { con: GATE_CON, bit: 1 };
    pub const CORE: Gate = Gate { con: GATE_CON, bit: 3 };
    pub const COREGROUP: Gate = Gate { con: GATE_CON, bit: 5 };
    pub const STACKS: Gate = Gate { con: GATE_CON, bit: 6 };
    pub const PCLK_ROOT: Gate = Gate { con: GATE_CON, bit: 7 };

    /// Opened in this order, the source before the clocks it feeds.
    pub const GATES: [Gate; 5] = [SRC, CORE, COREGROUP, STACKS, PCLK_ROOT];

    /// The CRU ids (rockchip,rk3572-cru.h:476-480).
    pub const CLK_GPU_SRC: u32 = 461;
    pub const CLK_GPU: u32 = 462;
    pub const CLK_GPU_COREGROUP: u32 = 463;
    pub const CLK_GPU_STACKS: u32 = 464;
    pub const PCLK_GPU_ROOT: u32 = 465;
}

/// The CRU words of the GPU's clocks at one moment, kept for the record:
/// what the BL31 made of the SCMI request shows here or does not.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GpuCru {
    pub sel202: u32,
    pub sel203: u32,
    pub gate84: u32,
}

impl GpuCru {
    pub fn read(m: &impl Mmio, cru: usize) -> GpuCru {
        GpuCru {
            sel202: m.read32(cru + clksel_con(gpu_clk::SEL_CON)),
            sel203: m.read32(cru + clksel_con(gpu_clk::STACKS_SEL_CON)),
            gate84: m.read32(cru + clkgate_con(gpu_clk::GATE_CON)),
        }
    }

    /// The `clk_gpu_src` mux index (0 GPLL, 1 CPLL, 2 AUPLL, 3 SPLL, 4 BPLL).
    pub const fn src_mux(&self) -> u32 {
        (self.sel202 & gpu_clk::SRC_MUX_MASK) >> gpu_clk::SRC_MUX_SHIFT
    }

    /// The `clk_gpu_src` divider (the field plus one).
    pub const fn src_div(&self) -> u32 {
        (self.sel202 & gpu_clk::SRC_DIV_MASK) + 1
    }
}

/// Open the GPU's CRU gates ([`gpu_clk::GATES`]): a bit mask of the
/// `CLKGATE_CON(84)` bits it opened, or the gate that stayed gated and the
/// word read back.
pub fn gpu_gates_open(m: &impl Mmio, cru: usize) -> Result<u32, (Gate, u32)> {
    let mut opened = 0;
    for g in gpu_clk::GATES {
        match gate_open(m, cru, g) {
            Ok(true) => opened |= 1 << g.bit,
            Ok(false) => {}
            Err(now) => return Err((g, now)),
        }
    }
    Ok(opened)
}

/// The PMU registers of `rk3572_pmu` (pm-domains.c:2706-2722). A domain's
/// word of each is the offset plus its row's word offset ([`pd_gpu::WORD`]);
/// every control word takes a write-enable twin of its bits in 31:16
/// (`DOMAIN_M_O_R_G_V_F`, pm-domains.c:406-429: `pwr_w_mask`, `req_w_mask`,
/// and `rockchip_pmu_ungate_clk` :641-659).
pub mod pmu {
    pub const REQ: usize = 0x110;
    pub const ACK: usize = 0x120;
    pub const IDLE: usize = 0x130;
    pub const CLK_UNGATE: usize = 0x150;
    pub const PWR: usize = 0x210;
    pub const VD: usize = 0x220;
    pub const STATUS: usize = 0x230;
    pub const CHAIN_STATUS: usize = 0x250;
    pub const MEM_STATUS: usize = 0x260;
    pub const MEM_PWR: usize = 0x300;
    pub const REPAIR_STATUS: usize = 0x570;
    /// The firmware shift status, in SYS_GRF, not in the PMU
    /// (`fw_status_offset`, read through `pmu->grf`, pm-domains.c:694-703).
    pub const GRF_FW_STATUS: usize = 0x140;

    /// Linux's bound for every poll (pm-domains.c:717, :758, :767, :1129,
    /// :1147, :1160, and `rockchip_do_pmu_set_power_domain`'s).
    pub const WAIT_US: u32 = 10_000;
    /// The pause after the memory chain reads on, before the memory power
    /// pulse (pm-domains.c:1140).
    pub const MEM_SETTLE_US: u32 = 60;
}

/// PD_GPU: `RK3572_PD_GPU` = 1 (include/dt-bindings/power/
/// rockchip,rk3572-power-controller.h:13), the row of `rk3572_pm_domains`
/// at pm-domains.c:2456 through `DOMAIN_RK3572` (:498-499), which
/// expands to `DOMAIN_M_O_R_G_V_F` (:406-429) with the memory word and mask
/// equal to the power ones and the idle, acknowledge and clock-ungate
/// words and masks equal to the request ones.
///
/// - `PWR` + 4 bit 2: 1 = off.
/// - `MEM_STATUS` / `CHAIN_STATUS` + 4 bit 2: 1 = off
///   (`rockchip_pmu_domain_is_mem_on`, `_is_chain_on`, :1084-1106;
///   `rk3572_pmu` sets no `is_chain_on`, so the RK3588's opposite polarity
///   is not used). `MEM_PWR` + 4 bit 2 pulses the memory.
/// - `REPAIR_STATUS` bit 15: 1 = powered (`rockchip_pmu_domain_is_on`,
///   :1063-1082; the row's `status` is 0).
/// - `REQ` + 4 bit 3: 1 = idle requested; `ACK` + 4 and `IDLE` + 4 bit 3
///   follow (`rockchip_pmu_set_idle_request`, :728-783).
/// - `CLK_UNGATE` + 4 bit 3: 1 = the PMU holds the domain's clocks ungated
///   while it switches (:641-659, set at :1255, cleared at :1283).
/// - SYS_GRF `0x140` bit 29: the firmware shift is ready after the domain
///   leaves idle (`rockchip_pmu_wait_fw_shift_ready`, :705-726, called at
///   :1275). Linux panics when it does not come in 10 ms.
/// - `v_en` 0: no voltage-domain write (`rockchip_pmu_vd_on`, :679-692).
///   No `mem_num`, no `delay_us`.
pub mod pd_gpu {
    pub const ID: u32 = 1;
    pub const WORD: usize = 4;
    pub const PWR_BIT: u32 = 1 << 2;
    pub const MEM_BIT: u32 = PWR_BIT;
    pub const REPAIR_BIT: u32 = 1 << 15;
    pub const REQ_BIT: u32 = 1 << 3;
    pub const IDLE_BIT: u32 = REQ_BIT;
    pub const UNGATE_BIT: u32 = REQ_BIT;
    pub const FW_BIT: u32 = 1 << 29;
}

/// PD_GPU's words at one moment (the board record reads them before and
/// after each switch).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PdGpuRegs {
    pub pwr: u32,
    pub mem_status: u32,
    pub chain_status: u32,
    pub idle_req: u32,
    pub idle_ack: u32,
    pub idle_st: u32,
    pub repair: u32,
    pub ungate: u32,
    pub fw_status: u32,
}

/// Where the blocks the sequence touches are mapped (not the physical
/// addresses on the board when the image maps them elsewhere).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bases {
    pub cru: usize,
    pub pmu: usize,
    pub grf: usize,
    pub qos: usize,
    pub shaping: usize,
}

impl Bases {
    /// The physical addresses, for an identity map and the host tests.
    pub const PHYS: Bases =
        Bases { cru: CRU_BASE, pmu: PMU_BASE, grf: SYS_GRF_BASE, qos: QOS_GPU_BASE, shaping: SHAPING_GPU_BASE };
}

impl PdGpuRegs {
    /// Read PD_GPU's words. Nothing is written; the PMU and SYS_GRF are
    /// always powered.
    pub fn read(m: &impl Mmio, b: &Bases) -> PdGpuRegs {
        let w = pd_gpu::WORD;
        PdGpuRegs {
            pwr: m.read32(b.pmu + pmu::PWR + w),
            mem_status: m.read32(b.pmu + pmu::MEM_STATUS + w),
            chain_status: m.read32(b.pmu + pmu::CHAIN_STATUS + w),
            idle_req: m.read32(b.pmu + pmu::REQ + w),
            idle_ack: m.read32(b.pmu + pmu::ACK + w),
            idle_st: m.read32(b.pmu + pmu::IDLE + w),
            repair: m.read32(b.pmu + pmu::REPAIR_STATUS),
            ungate: m.read32(b.pmu + pmu::CLK_UNGATE + w),
            fw_status: m.read32(b.grf + pmu::GRF_FW_STATUS),
        }
    }

    /// Powered: the repair status bit.
    pub const fn powered(&self) -> bool {
        self.repair & pd_gpu::REPAIR_BIT != 0
    }

    /// Powered and out of idle: no request, acknowledge or idle-state bit.
    /// The GPU's and the QoS block's registers can be read only then.
    pub const fn usable(&self) -> bool {
        self.powered() && (self.idle_req | self.idle_ack | self.idle_st) & pd_gpu::IDLE_BIT == 0
    }
}

/// The QoS words Linux saves before PD_GPU goes off and writes back after
/// it is on again: `QOS_PRIORITY` 0x08 .. `QOS_EXTCONTROL` 0x18 of the one
/// block, then the shaping word `SHAPING_NBPKTMAX0` 0x0
/// (pm-domains.c:110-117; save :917-944 with :873-882, restore :946-973
/// with :884-893). The GPU's `qos_gpu` node carries no init values, so a
/// first power-on writes none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct QosSave {
    pub words: [u32; 5],
    pub shaping: u32,
}

/// The QoS word offsets, in the order Linux saves and restores them.
pub const QOS_WORDS: [usize; 5] = [0x08, 0x0c, 0x10, 0x14, 0x18];

impl QosSave {
    pub fn save(m: &impl Mmio, b: &Bases) -> QosSave {
        QosSave { words: QOS_WORDS.map(|o| m.read32(b.qos + o)), shaping: m.read32(b.shaping) }
    }

    pub fn restore(&self, m: &impl Mmio, b: &Bases) {
        for (o, v) in QOS_WORDS.iter().zip(self.words) {
            m.write32(b.qos + o, v);
        }
        m.write32(b.shaping, self.shaping);
    }
}

/// Why a PD_GPU switch stopped (Linux panics at each of these). The value
/// crosses to C, one number per cause.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum PdRefusal {
    /// The repair status did not reach the state asked for.
    PowerTimeout = 2,
    /// The idle acknowledge did not.
    IdleAckTimeout = 3,
    /// The idle state did not.
    IdleTimeout = 4,
    /// The memory chain did not read on (power-on memory reset).
    MemChainTimeout = 5,
    /// The memory status did not read off during the memory pulse.
    MemOffTimeout = 6,
    /// The memory status did not read on again after it.
    MemOnTimeout = 7,
    /// The firmware shift status did not read ready.
    FwShiftTimeout = 10,
}

/// A refused switch: why, and the word the step polled, read last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PdError {
    pub why: PdRefusal,
    pub read: u32,
}

/// What [`pd_gpu_on`] or [`pd_gpu_off`] did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PdSwitch {
    /// The domain already read in the state asked for; nothing written.
    pub was_there: bool,
    /// The memory reset ran (power-on of a domain whose memory read on).
    pub mem_reset: bool,
    /// Microseconds each wait took: power, idle acknowledge, idle state,
    /// firmware shift.
    pub waited_us: [u32; 4],
    /// The QoS words read before a power-off ([`pd_gpu_off`] only).
    pub saved: Option<QosSave>,
}

/// Poll the word at `addr` once per microsecond for at most
/// [`pmu::WAIT_US`] until `bits` of it read `want`: the microseconds it
/// took, or `why` with the word read last.
fn wait_bits(
    m: &impl Mmio,
    addr: usize,
    bits: u32,
    want: u32,
    why: PdRefusal,
    delay_us: &mut impl FnMut(u32),
) -> Result<u32, PdError> {
    for t in 0..=pmu::WAIT_US {
        if m.read32(addr) & bits == want {
            return Ok(t);
        }
        delay_us(1);
    }
    Err(PdError { why, read: m.read32(addr) })
}

/// Ask for idle or release it, then wait for the acknowledge and the idle
/// state (pm-domains.c:728-783; one bit, so Linux's "all set" and "not all
/// set" are the bit set and clear).
fn idle_request(m: &impl Mmio, b: &Bases, idle: bool, delay_us: &mut impl FnMut(u32)) -> Result<[u32; 2], PdError> {
    let w = pd_gpu::WORD;
    let bit = pd_gpu::REQ_BIT;
    m.write32(b.pmu + pmu::REQ + w, (bit << 16) | if idle { bit } else { 0 });
    let want = if idle { bit } else { 0 };
    let ack = wait_bits(m, b.pmu + pmu::ACK + w, bit, want, PdRefusal::IdleAckTimeout, delay_us)?;
    let st = wait_bits(m, b.pmu + pmu::IDLE + w, bit, want, PdRefusal::IdleTimeout, delay_us)?;
    Ok([ack, st])
}

/// The PMU's clock ungate of PD_GPU on or off (pm-domains.c:641-659).
fn ungate(m: &impl Mmio, b: &Bases, on: bool) {
    let bit = pd_gpu::UNGATE_BIT;
    m.write32(b.pmu + pmu::CLK_UNGATE + pd_gpu::WORD, (bit << 16) | if on { bit } else { 0 });
}

/// The memory reset after the power write, for a domain whose memory read
/// on before it (pm-domains.c:1120-1169, read at :1185, run at :1197): wait for
/// the chain to read on, pause [`pmu::MEM_SETTLE_US`], memory power off and
/// wait, memory power on and wait.
fn mem_reset(m: &impl Mmio, b: &Bases, delay_us: &mut impl FnMut(u32)) -> Result<(), PdError> {
    let w = pd_gpu::WORD;
    let bit = pd_gpu::MEM_BIT;
    wait_bits(m, b.pmu + pmu::CHAIN_STATUS + w, bit, 0, PdRefusal::MemChainTimeout, delay_us)?;
    delay_us(pmu::MEM_SETTLE_US);
    m.write32(b.pmu + pmu::MEM_PWR + w, (pd_gpu::PWR_BIT << 16) | pd_gpu::PWR_BIT);
    wait_bits(m, b.pmu + pmu::MEM_STATUS + w, bit, bit, PdRefusal::MemOffTimeout, delay_us)?;
    m.write32(b.pmu + pmu::MEM_PWR + w, pd_gpu::PWR_BIT << 16);
    wait_bits(m, b.pmu + pmu::MEM_STATUS + w, bit, 0, PdRefusal::MemOnTimeout, delay_us)?;
    Ok(())
}

/// Power PD_GPU on in the order of `rockchip_pd_power` (pm-domains.c:
/// 1213-1295) for this row: PMU clock ungate on; read whether the memory is
/// on; power write; the memory reset when it was; wait for the repair
/// status; release the idle request and wait for the acknowledge and the
/// idle state; wait for the firmware shift; write back `saved` (the words
/// [`pd_gpu_off`] read, if this image powered the domain off before); PMU
/// clock ungate off.
///
/// A domain already usable is not written at all, as Linux skips a domain
/// already on (:1229). One powered with its idle request still set runs
/// the sequence: the power wait passes at once and the idle step releases
/// it; it gets no memory reset (that is for a domain coming from off).
///
/// Not done here: the supply (`vdd_gpu_s0`, always on in the board's
/// tree, the caller checks it), the voltage-domain write (`v_en` 0 for this
/// row) and the CRU gates and the SCMI clock, which [`gpu_up`] opens after
/// the domain, as Linux's genpd powers a domain before its device's runtime
/// resume enables the device's clocks (drivers/pmdomain/core.c:1221 before
/// :1236). The domain node lists no clocks (rk3572.dtsi:2244-2248), so
/// Linux's own `clk_bulk_enable` (:1248) enables nothing for it.
///
/// On a refusal the sequence stops where it is: the ungate stays on and
/// nothing is undone (Linux panics there).
pub fn pd_gpu_on(
    m: &impl Mmio,
    b: &Bases,
    saved: Option<&QosSave>,
    delay_us: &mut impl FnMut(u32),
) -> Result<PdSwitch, PdError> {
    let mut out = PdSwitch::default();
    let now = PdGpuRegs::read(m, b);
    if now.usable() {
        out.was_there = true;
        return Ok(out);
    }
    let w = pd_gpu::WORD;
    ungate(m, b, true);
    out.mem_reset = !now.powered() && m.read32(b.pmu + pmu::MEM_STATUS + w) & pd_gpu::MEM_BIT == 0;
    m.write32(b.pmu + pmu::PWR + w, pd_gpu::PWR_BIT << 16);
    if out.mem_reset {
        mem_reset(m, b, delay_us)?;
    }
    out.waited_us[0] = wait_bits(
        m,
        b.pmu + pmu::REPAIR_STATUS,
        pd_gpu::REPAIR_BIT,
        pd_gpu::REPAIR_BIT,
        PdRefusal::PowerTimeout,
        delay_us,
    )?;
    let [ack, st] = idle_request(m, b, false, delay_us)?;
    out.waited_us[1] = ack;
    out.waited_us[2] = st;
    out.waited_us[3] =
        wait_bits(m, b.grf + pmu::GRF_FW_STATUS, pd_gpu::FW_BIT, pd_gpu::FW_BIT, PdRefusal::FwShiftTimeout, delay_us)?;
    if let Some(q) = saved {
        q.restore(m, b);
    }
    ungate(m, b, false);
    Ok(out)
}

/// Power PD_GPU off in `rockchip_pd_power`'s order (pm-domains.c:
/// 1213-1295): PMU clock ungate on; save the QoS words ([`PdSwitch::saved`],
/// for the next [`pd_gpu_on`]); ask for idle and wait for the acknowledge
/// and the idle state; power write; wait for the repair status to clear;
/// PMU clock ungate off. The caller has stopped the GPU and its clock. A
/// domain that reads off is not written.
pub fn pd_gpu_off(m: &impl Mmio, b: &Bases, delay_us: &mut impl FnMut(u32)) -> Result<PdSwitch, PdError> {
    let mut out = PdSwitch::default();
    if !PdGpuRegs::read(m, b).powered() {
        out.was_there = true;
        return Ok(out);
    }
    let w = pd_gpu::WORD;
    ungate(m, b, true);
    out.saved = Some(QosSave::save(m, b));
    let [ack, st] = idle_request(m, b, true, delay_us)?;
    out.waited_us[1] = ack;
    out.waited_us[2] = st;
    m.write32(b.pmu + pmu::PWR + w, (pd_gpu::PWR_BIT << 16) | pd_gpu::PWR_BIT);
    out.waited_us[0] =
        wait_bits(m, b.pmu + pmu::REPAIR_STATUS, pd_gpu::REPAIR_BIT, 0, PdRefusal::PowerTimeout, delay_us)?;
    ungate(m, b, false);
    Ok(out)
}

/// The SCMI shared-memory channel layout (Zephyr at the workspace pin,
/// include/zephyr/drivers/firmware/scmi/shmem.h:33, :42, :51-64; Arm
/// DEN0056's shared memory transport): word offsets in the channel.
pub mod smt {
    pub const CHANNEL_STATUS: usize = 0x04;
    pub const FLAGS: usize = 0x10;
    pub const LENGTH: usize = 0x14;
    pub const HEADER: usize = 0x18;
    /// Channel status bit 0: 1 = free (the platform has answered).
    pub const STATUS_FREE: u32 = 1 << 0;
    /// Channel status bit 1: the platform saw a channel error.
    pub const STATUS_ERROR: u32 = 1 << 1;

    /// The transport's own failure codes ([`super::SmcShmem`]).
    pub const ERR_BUSY: i32 = -1;
    pub const ERR_TOO_LONG: i32 = -2;
    pub const ERR_SMC: i32 = -3;
    pub const ERR_NOT_FREED: i32 = -4;
    pub const ERR_CHANNEL: i32 = -5;
    pub const ERR_LENGTH: i32 = -6;
}

/// SCMI over SMC with a shared-memory channel, as Zephyr's
/// `ARM_SCMI_SMC_TRANSPORT` does it (drivers/firmware/scmi/smc.c:27-52,
/// shmem.c:96-146, :148-195, core.c:127-137 at the pin): write flags 0 (polling),
/// the length, the header and the payload; mark the channel busy; one
/// `smc` with the channel's function id; then the reply in the same
/// memory. Rockchip's BL31 answers within the SMC (Linux's channel is in
/// polling mode, the pre-study's `dmesg`), so the channel must read free
/// when the call returns; one that does not is refused, not waited on.
///
/// `smc` makes the call with x0 = the function id and x1..x7 = 0 and
/// returns x0; the board's conduit is the image's, the host tests' a model
/// of the BL31. The memory must be mapped uncached (device or normal
/// non-cacheable), as the BL31 reads it with its own attributes.
pub struct SmcShmem<'a, M: Mmio, S: FnMut(u32) -> u64> {
    pub m: &'a M,
    pub shmem: usize,
    pub size: usize,
    pub fid: u32,
    pub smc: S,
    /// x0 of the last call (0 = the firmware took it).
    pub last_x0: u64,
}

impl<'a, M: Mmio, S: FnMut(u32) -> u64> SmcShmem<'a, M, S> {
    /// The board's channel ([`SCMI_SHMEM_SIZE`], [`SCMI_SMC_ID`]) mapped at
    /// `shmem`.
    pub fn new(m: &'a M, shmem: usize, smc: S) -> Self {
        SmcShmem { m, shmem, size: SCMI_SHMEM_SIZE, fid: SCMI_SMC_ID, smc, last_x0: 0 }
    }
}

impl<M: Mmio, S: FnMut(u32) -> u64> Transport for SmcShmem<'_, M, S> {
    fn transfer(&mut self, tx: &[u8], rx: &mut [u8]) -> Result<usize, i32> {
        let s = self.shmem;
        if self.m.read32(s + smt::CHANNEL_STATUS) & smt::STATUS_FREE == 0 {
            return Err(smt::ERR_BUSY);
        }
        if tx.len() < 4 || !tx.len().is_multiple_of(4) || smt::HEADER + tx.len() > self.size {
            return Err(smt::ERR_TOO_LONG);
        }
        self.m.write32(s + smt::FLAGS, 0);
        self.m.write32(s + smt::LENGTH, tx.len() as u32);
        for (i, w) in tx.as_chunks::<4>().0.iter().enumerate() {
            self.m.write32(s + smt::HEADER + 4 * i, u32::from_le_bytes(*w));
        }
        self.m.write32(s + smt::CHANNEL_STATUS, 0);
        self.last_x0 = (self.smc)(self.fid);
        if self.last_x0 != 0 {
            return Err(smt::ERR_SMC);
        }
        let status = self.m.read32(s + smt::CHANNEL_STATUS);
        if status & smt::STATUS_ERROR != 0 {
            return Err(smt::ERR_CHANNEL);
        }
        if status & smt::STATUS_FREE == 0 {
            return Err(smt::ERR_NOT_FREED);
        }
        let len = self.m.read32(s + smt::LENGTH) as usize;
        if len < 4 || !len.is_multiple_of(4) || len > rx.len() || smt::HEADER + len > self.size {
            return Err(smt::ERR_LENGTH);
        }
        for i in 0..len / 4 {
            rx[4 * i..4 * i + 4].copy_from_slice(&self.m.read32(s + smt::HEADER + 4 * i).to_le_bytes());
        }
        Ok(len)
    }
}

/// The GPU's main clock in the SCMI clock protocol: the GPU node's
/// `<&scmi_clk CLK_GPU>` (rk3572.dtsi:5455), the CRU binding's `CLK_GPU`
/// number (rockchip,rk3572-cru.h:477) used as the SCMI clock id, as the
/// CPU clocks use `ARMCLK_L0` (:19) with `scmi_clk` (rk3572.dtsi:432).
pub const SCMI_CLK_GPU: u32 = gpu_clk::CLK_GPU;

/// The GPU OPP table's rates and their base voltages, µV (`gpu-opp-table`,
/// rk3572.dtsi:5470-5566, `opp-microvolt`'s first value). The 800 and 900
/// MHz rows have leakage variants above the base (`opp-microvolt-L0`..`L4`,
/// up to 775000 µV): from 800 MHz up the voltage depends on the chip.
pub const GPU_OPP: [(u64, u32); 9] = [
    (300_000_000, 712_500),
    (400_000_000, 712_500),
    (500_000_000, 712_500),
    (600_000_000, 712_500),
    (700_000_000, 712_500),
    (800_000_000, 712_500),
    (900_000_000, 712_500),
    (1_000_000_000, 825_000),
    (1_050_000_000, 850_000),
];

/// The rate asked for: the table's lowest, whose voltage has no leakage
/// variant and is the supply's boot voltage on the OK3572-C.
pub const DEFAULT_RATE_HZ: u64 = 300_000_000;

/// The rate CLOCK_RATE_GET reads after CLOCK_RATE_SET of
/// [`DEFAULT_RATE_HZ`], measured on the OK3572-C on 2026-12-12 by the probe
/// `tools/probes/ok3572_c/ok3572_gpu` (pre-study item B3): the BL31 answers
/// the rate asked for, exactly (it held 786431952 Hz at hand-over from
/// U-Boot). Every other answer is refused. With `None` any rate above 0
/// and not above the table's highest is accepted and kept in
/// [`GpuClock::rate_hz`] for the record.
pub const MEASURED_RATE_HZ: Option<u64> = Some(300_000_000);

/// The SCMI message a clock failure happened in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockStep {
    RateSet,
    Enable,
    RateGet,
    Disable,
}

/// A refused clock step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockError {
    /// The message failed (transport, SCMI status or a malformed reply).
    Scmi(ClockStep, scmi::Error),
    /// The rate read back is not one this module accepts
    /// ([`MEASURED_RATE_HZ`]).
    Rate(u64),
}

/// What [`gpu_clock_on`] made.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GpuClock {
    pub asked_hz: u64,
    pub rate_hz: u64,
}

/// Whether `got` is an acceptable answer to a request for
/// [`DEFAULT_RATE_HZ`].
pub const fn rate_accepted(got: u64) -> bool {
    match MEASURED_RATE_HZ {
        Some(v) => got == v,
        None => got > 0 && got <= GPU_OPP[GPU_OPP.len() - 1].0,
    }
}

/// The GPU clock on: CLOCK_RATE_SET of [`SCMI_CLK_GPU`] to `hz`
/// (synchronous, rounded by the firmware), CLOCK_CONFIG_SET enabled,
/// CLOCK_RATE_GET. The rate is set before the enable so the GPU never runs
/// at a rate it was not asked for.
pub fn gpu_clock_on<T: Transport>(c: &mut scmi::Client<T>, hz: u64) -> Result<GpuClock, ClockError> {
    c.clock_rate_set(SCMI_CLK_GPU, hz).map_err(|e| ClockError::Scmi(ClockStep::RateSet, e))?;
    c.clock_config_set(SCMI_CLK_GPU, scmi::CLOCK_ENABLE).map_err(|e| ClockError::Scmi(ClockStep::Enable, e))?;
    let got = c.clock_rate_get(SCMI_CLK_GPU).map_err(|e| ClockError::Scmi(ClockStep::RateGet, e))?;
    if !rate_accepted(got) {
        return Err(ClockError::Rate(got));
    }
    Ok(GpuClock { asked_hz: hz, rate_hz: got })
}

/// The GPU clock off: CLOCK_CONFIG_SET disabled. The rate is left.
pub fn gpu_clock_off<T: Transport>(c: &mut scmi::Client<T>) -> Result<(), ClockError> {
    c.clock_config_set(SCMI_CLK_GPU, scmi::CLOCK_DISABLE).map_err(|e| ClockError::Scmi(ClockStep::Disable, e))
}

/// Where [`gpu_up`] or [`gpu_down`] stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpError {
    Domain(PdError),
    Gate { gate: Gate, read: u32 },
    Clock(ClockError),
}

/// What [`gpu_up`] did, for the image to print.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GpuUp {
    /// PD_GPU's words before anything was written.
    pub pd_before: PdGpuRegs,
    pub pd: PdSwitch,
    /// The GPU's CRU words before the gates were opened, and after the SCMI
    /// clock was on (what the BL31 changed there).
    pub cru_before: GpuCru,
    pub cru_after: GpuCru,
    /// The `CLKGATE_CON(84)` bits opened.
    pub opened: u32,
    pub clock: GpuClock,
}

/// The GPU on, before the Mali kernel side's first register read: PD_GPU
/// ([`pd_gpu_on`], with `saved` written back), then the CRU gates
/// ([`gpu_gates_open`]), then the SCMI clock at [`DEFAULT_RATE_HZ`]
/// ([`gpu_clock_on`]). The supply is the caller's. The first refusal ends
/// it there; what was switched on stays on.
pub fn gpu_up<T: Transport>(
    m: &impl Mmio,
    b: &Bases,
    c: &mut scmi::Client<T>,
    saved: Option<&QosSave>,
    delay_us: &mut impl FnMut(u32),
) -> Result<GpuUp, UpError> {
    let mut up = GpuUp { pd_before: PdGpuRegs::read(m, b), ..GpuUp::default() };
    up.pd = pd_gpu_on(m, b, saved, delay_us).map_err(UpError::Domain)?;
    up.cru_before = GpuCru::read(m, b.cru);
    up.opened = gpu_gates_open(m, b.cru).map_err(|(gate, read)| UpError::Gate { gate, read })?;
    up.clock = gpu_clock_on(c, DEFAULT_RATE_HZ).map_err(UpError::Clock)?;
    up.cru_after = GpuCru::read(m, b.cru);
    Ok(up)
}

/// The GPU off, after the Mali kernel side has stopped it: the SCMI clock
/// off, then PD_GPU off. The CRU gates are left open (they are outside the
/// domain). The QoS words read on the way down are in the result's
/// [`PdSwitch::saved`], for the next [`gpu_up`].
pub fn gpu_down<T: Transport>(
    m: &impl Mmio,
    b: &Bases,
    c: &mut scmi::Client<T>,
    delay_us: &mut impl FnMut(u32),
) -> Result<PdSwitch, UpError> {
    gpu_clock_off(c).map_err(UpError::Clock)?;
    pd_gpu_off(m, b, delay_us).map_err(UpError::Domain)
}

#[cfg(test)]
#[path = "rk3572/tests.rs"]
pub(crate) mod tests;
