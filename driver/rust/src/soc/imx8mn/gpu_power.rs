// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Power, clocks and reset of the i.MX 8M Nano's GC7000UL: four CCM clock
//! roots, two gates, the GPC's GPUMIX domain with its two ADB400 bridges,
//! and the optional pulse of `SRC_GPU_RCR`.
//!
//! The i.MX 8M Plus's sequence is `gpu::vivante::power`; what differs here,
//! each with its source (tags as in [`super::regs`]; the comparison is
//! docs/notes/imx8mn-soc-vs-imx8mp.md section 7, rows 5-12):
//!
//! - **CCM.** The same block as the i.MX 8M Plus's, so `soc::imx8mp::ccm`
//!   writes it: the same base 0x30380000 [L:imx8mn.dtsi:637-639], roots at
//!   0x8000 + 0x80 n (`gpu_core` 0x8180 = slice 3, `gpu_shader` 0x8200 =
//!   4, `gpu_axi` 0x8C00 = 24, `gpu_ahb` 0x8C80 = 25
//!   [L:drivers/clk/imx/clk-imx8mn.c:435-436,455-456; RM:305,307]), gates
//!   at 0x4000 + 0x10 n (`gpu_core_root_clk` 0x44F0 = CCGR79, `gpu_root_clk`
//!   0x4570 = CCGR87 [L:clk-imx8mn.c:566,572; RM:346-347]); the root fields
//!   as the i.MX 8M composite clock reads them (mux bits 26:24, enable 28,
//!   post divider from bit 0, three bits wide on a core slice
//!   [L:drivers/clk/imx/clk-composite-8m.c:18-26,266-268]) and the gate's
//!   two-bit field at bit 0 (`imx_clk_hw_gate4(..., 0)`, a gate2 of two bits
//!   [L:drivers/clk/imx/clk.h:193-197]) are the fields `soc::imx8mp::ccm`
//!   writes.
//! - **Roots.** Core and shader at most 600 MHz [RM:305; DS:3], not the
//!   i.MX 8M Plus's 1000 MHz, so not SYSTEM_PLL1 undivided (800 MHz). They
//!   run from SYSTEM_PLL1 (mux 010: `imx8mn_gpu_core_sels[2]` /
//!   `imx8mn_gpu_shader_sels[2]` = `sys_pll1_800m` [L:clk-imx8mn.c:46-52;
//!   RM:305]) divided by 2: **400 MHz**, the rate mainline Linux assigns
//!   [L:imx8mn.dtsi:1285-1286]. Linux takes it from the GPU PLL (1200 MHz,
//!   [L:imx8mn.dtsi:1281-1282,1289]) and NXP's BSP runs 600 MHz from it (the
//!   board's galcore reported 600 MHz, docs/notes/pre-study-imx8mn-evk.md
//!   1.2); this module does not program the GPU PLL (Anatop 0x64,
//!   [L:clk-imx8mn.c:354-385]), whose programming no source read here gives,
//!   so it depends only on SYSTEM_PLL1, which the boot firmware runs at
//!   800 MHz as on the i.MX 8M Plus. AXI and AHB are the i.MX 8M Plus's:
//!   mux 001 = `sys_pll1_800m` (`imx8mn_gpu_axi_sels[1]`,
//!   `imx8mn_gpu_ahb_sels[1]` [L:clk-imx8mn.c:78-84; RM:305,307]), AXI
//!   undivided 800 MHz, AHB /2 400 MHz, the parent and rates Linux assigns
//!   [L:imx8mn.dtsi:1283-1284,1287-1288] and within the RM's maxima (800 / 400 MHz
//!   [RM:305,307]). A core slice has no pre divider, so pre stays /1.
//! - **Gates.** CCGR87 (GPU bus: AXI and AHB) then CCGR79 (GPU3D: core and
//!   shader) [RM:346-347,605; L:clk-imx8mn.c:566,572]; the i.MX 8M Plus's
//!   CCGR70 does not exist for the GPU here.
//! - **Domain.** One: GPUMIX ([`gpc::GPUMIX`]); no GPU3D domain
//!   [L:gpcv2.c:1257-1269].
//! - **Reset.** `SRC_GPU_RCR` bit 0, which the RM's GPUMIX example asserts
//!   and releases after the clocks are on and before the handshake [RM:605];
//!   Linux's GPU and GPUMIX nodes carry no `resets` [L:imx8mn.dtsi:695-702,
//!   1267-1291], so Linux never pulses it. Optional here (a mapped SRC
//!   base or none): which of the two a cold GPU needs is for the board.
//!   The pulse holds the reset for [`RESET_US`], the 5 us Linux's power-up
//!   gives "for reset to propagate" [L:gpcv2.c:348,375].
//!
//! The order: roots, gates, GPUMIX power-up, the reset pulse, the two
//! handshake requests, their acknowledges, the settle delay. Clocks before
//! the domain is the order of Linux's power-up (`clk_bulk_prepare_enable`
//! before the trigger [L:gpcv2.c:341-361]) and of the i.MX 8M Plus path;
//! the RM's example triggers the domain first and turns the clocks on after
//! [RM:605]. The reset and the handshake follow the RM's example (and
//! Linux's: deassert, then the ADB400 request [L:gpcv2.c:377-385]).
//!
//! A missing handshake acknowledge is a warning, not a failure, as on the
//! i.MX 8M Plus: the identity read that follows decides.

use super::gpc;
use super::regs::src;
use crate::env::Env;
use crate::gpu::vivante::power::{PowerReport, Root};
use crate::mmio::Mmio;
use crate::soc::imx8mp::ccm::{self, RootSetting};
use crate::ylog;

/// The roots, in the order they are set (the module text).
pub const ROOTS: [Root; 4] = [
    Root { name: "gpu_core", slice: 3, mux: 2, post: 2 },
    Root { name: "gpu_shader", slice: 4, mux: 2, post: 2 },
    Root { name: "gpu_axi", slice: 24, mux: 1, post: 1 },
    Root { name: "gpu_ahb", slice: 25, mux: 1, post: 2 },
];

/// SYSTEM_PLL1's rate, the roots' source (`sys_pll1_800m`).
pub const SYS_PLL1_HZ: u32 = 800_000_000;
/// The core clock these roots give: SYSTEM_PLL1 / 2.
pub const CORE_HZ: u32 = SYS_PLL1_HZ / 2;
/// The RM's maximum of the core and shader roots [RM:305].
pub const CORE_MAX_HZ: u32 = 600_000_000;
const _: () = assert!(CORE_HZ <= CORE_MAX_HZ);

/// CCGR87 "GPU" (bus) then CCGR79 "GPU3D" (core and shader).
pub const GATES: [u32; 2] = [87, 79];

/// How long the reset is held (Linux's `udelay(5)`).
pub const RESET_US: u32 = 5;

/// After the handshake, before the first GPU register access: the
/// i.MX 8M Plus path's 50 us (`gpu::vivante::power::SETTLE_US`).
pub const SETTLE_US: u32 = 50;

/// The sub-steps, as [`power_on_marked`] reports them: each is passed to
/// the mark callback just before that sub-step's first register access.
/// The numbers are this SoC's own; 1 and 2 mean what they mean on the
/// i.MX 8M Plus (`gpu::vivante::power::step`).
pub mod step {
    /// The four clock roots ([`super::ROOTS`]).
    pub const ROOTS: u32 = 1;
    /// The two gates ([`super::GATES`]).
    pub const GATES: u32 = 2;
    /// The GPUMIX power-up.
    pub const DOMAIN: u32 = 3;
    /// The `SRC_GPU_RCR` pulse (only when an SRC base is given).
    pub const RESET: u32 = 4;
    /// The two ADB400 requests and the wait for their acknowledges.
    pub const HANDSHAKE: u32 = 5;
    /// The settle delay.
    pub const SETTLE: u32 = 6;
}

/// Clock the GPU, power GPUMIX, pulse the GPU reset when `src_base` is
/// given, open the bridges (the module text's order). `mark` is called with
/// a [`step`] number before each sub-step; it must not touch the CCM, the
/// GPC, the SRC or the GPU.
///
/// The report's `was_down` has one bit, GPUMIX's; `adb_no_ack` is set when
/// either acknowledge did not come.
pub fn power_on_marked(
    m: &impl Mmio,
    ccm_base: usize,
    gpc_base: usize,
    src_base: Option<usize>,
    env: &impl Env,
    mark: &mut impl FnMut(u32),
) -> Result<PowerReport, i32> {
    let mut rep = PowerReport::default();
    mark(step::ROOTS);
    for (i, r) in ROOTS.iter().enumerate() {
        if ccm::set_root(m, ccm_base, r.slice, RootSetting::on(r.mux, 1, r.post))? {
            rep.roots_written |= 1 << i;
        }
    }
    mark(step::GATES);
    for (i, &g) in GATES.iter().enumerate() {
        if ccm::gate_on(m, ccm_base, g)? {
            rep.gates_opened |= 1 << i;
        }
    }
    let d = &gpc::GPUMIX;
    mark(step::DOMAIN);
    let up = gpc::power_up(m, gpc_base, env, d).map_err(|f| {
        ylog!(env, Err, "GPC: {} power-up failed: {:?}", d.name, f);
        f.errno()
    })?;
    if up.was_down {
        rep.was_down |= 1;
    }
    if let Some(s) = src_base {
        mark(step::RESET);
        let rcr = s + src::GPU_RCR as usize;
        m.write32(rcr, m.read32(rcr) | src::GPU_RCR_GPU_RESET);
        env.busy_wait_us(RESET_US);
        m.write32(rcr, m.read32(rcr) & !src::GPU_RCR_GPU_RESET);
    }
    mark(step::HANDSHAKE);
    gpc::adb_request_up(m, gpc_base, d);
    if let Err(f) = gpc::adb_wait_up(m, gpc_base, env, d) {
        rep.adb_no_ack = true;
        ylog!(env, Wrn, "GPC: {} handshake not acknowledged ({:?}); going on to the identity read", d.name, f);
    }
    ylog!(env, Inf, "GPC: {} on", d.name);
    mark(step::SETTLE);
    env.busy_wait_us(SETTLE_US);
    Ok(rep)
}
