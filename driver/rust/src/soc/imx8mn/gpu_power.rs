// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Power, clocks and reset of the i.MX 8M Nano's GC7000UL: the GPU PLL, four CCM clock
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
//! - **GPU PLL.** The core and shader clocks come from the GPU PLL, as in
//!   NXP's BSP (the source tag `N6:` is NXP's `linux-imx` `lf-6.6.y` at
//!   5a0a5e71d2bd, the files and hashes of
//!   docs/notes/imx8mn-gc-differences.md section 6; `U:` is U-Boot v2023.10).
//!   NXP's GPU node assigns `IMX8MN_GPU_PLL` 1200 MHz and the core and
//!   shader dividers 600 MHz from `IMX8MN_GPU_PLL_OUT`
//!   [N6:imx8mn.dtsi:1351-1363]. The PLL is a PLL1416x with its general
//!   control at CCM_ANALOG + 0x64 and `DIV_CTL0` at + 0x68
//!   [N6:clk-imx8mn.c:395; N6:clk-pll14xx.c:20-21;
//!   U:arch/arm/include/asm/arch-imx8m/imx-regs.h:301-302] (CCM_ANALOG
//!   0x30360000, `anatop: clock-controller@30360000` [N6:imx8mn.dtsi:718-720]).
//!   1200 MHz is m 300, p 3, s 1: `24 MHz x 300 / (3 x 2^1)`
//!   [N6:clk-pll14xx.c:52 `PLL_1416X_RATE(1200000000U, 300, 3, 1)`;
//!   U:arch/arm/mach-imx/imx8m/clock_imx8mm.c:254-257, "24 * 0x12c / 3 / 2 ^
//!   1"], the `DIV_CTL0` word **0x0012C031** (m 21:12, p 9:4, s 2:0
//!   [N6:clk-pll14xx.c:28-30]); a 1416x has no k [N6:clk-pll14xx.c:290,353-354].
//!   The general control's bits: `LOCK` 31, `LOCK_SEL` 29 [N6:clk-pll14xx.c:23-24],
//!   the output's bypass mux 28 (`gpu_pll_bypass`, 0 = the PLL
//!   [N6:clk-imx8mn.c:34,407]), the output gate 11 (`gpu_pll_out`
//!   [N6:clk-imx8mn.c:417]), `RST` 9 (active low), `BYPASS` 4
//!   [N6:clk-pll14xx.c:26-27], the reference select 1:0 (0 = the 24 MHz
//!   oscillator [N6:clk-imx8mn.c:386]); the same bits in U-Boot
//!   [U:arch/arm/include/asm/arch-imx8m/clock_imx8mm.h:524-549]. The
//!   order is `clk_pll1416x_set_rate`'s [N6:clk-pll14xx.c:315-379]: lock
//!   select and bypass on with the reset held (one write here; Linux makes
//!   it three, U-Boot two [U:clock_imx8mm.c:286-289]), the dividers, 3 us,
//!   the reset released, the lock awaited (bounded by Linux's 10 ms
//!   [N6:clk-pll14xx.c:35], `-ETIMEDOUT` after it, the PLL then stays
//!   bypassed with its output closed and no root is changed), bypass off;
//!   then the output gate opened, as U-Boot does after the lock
//!   [U:clock_imx8mm.c:300-302]. The output is held closed while the PLL
//!   changes, as [`super::video_pll`] does. A PLL already locked at these
//!   dividers, out of bypass, from the oscillator and with its output open
//!   (NXP's Linux leaves it so) is not written.
//! - **Roots.** Core and shader at most 600 MHz [RM:305; DS:3], not the
//!   i.MX 8M Plus's 1000 MHz. They run from the GPU PLL (mux 001:
//!   `imx8mn_gpu_core_sels[1]` / `imx8mn_gpu_shader_sels[1]` =
//!   `gpu_pll_out` [N6:clk-imx8mn.c:48-53]) divided by 2: **600 MHz**, NXP's
//!   BSP rate, what the board's galcore reported
//!   (docs/notes/pre-study-imx8mn-evk.md 1.2). Mainline Linux assigns 400 MHz
//!   [L:imx8mn.dtsi:1285-1286]; until 2026-12-28 this module ran them at
//!   400 MHz from SYSTEM_PLL1 (mux 010, /2). AXI and AHB are unchanged and
//!   the BSP's: mux 001 = `sys_pll1_800m` (`imx8mn_gpu_axi_sels[1]`,
//!   `imx8mn_gpu_ahb_sels[1]` [L:clk-imx8mn.c:78-84; RM:305,307]), AXI
//!   undivided 800 MHz, AHB /2 400 MHz, the parent and rates both Linux
//!   trees assign [L:imx8mn.dtsi:1283-1284,1287-1288; N6:imx8mn.dtsi:1351-1363]
//!   and within the RM's maxima (800 / 400 MHz [RM:305,307]). A core slice
//!   has no pre divider, so pre stays /1. A diagnosis of the GPU hang,
//!   off by default (`CONFIG_YAKOGL_IMX8MN_GC_CLOCK_400`, [`roots`]),
//!   divides core and shader by 3 instead: **400 MHz**, mainline's rate,
//!   from the same PLL, so only their post divider differs.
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
//! The order: the GPU PLL, roots, gates, GPUMIX power-up, the reset pulse, the two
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
use crate::errno::ETIMEDOUT;
use crate::gpu::vivante::power::{PowerReport, Root};
use crate::mmio::Mmio;
use crate::soc::imx8mp::ccm::{self, RootSetting};
use crate::soc::imx8mp::regs;
use crate::ylog;

/// The GPU PLL (a PLL1416x in CCM_ANALOG; the module text).
pub mod gpu_pll {
    /// General control, from the CCM_ANALOG base [N6:clk-imx8mn.c:395].
    pub const GNRL_CTL: usize = 0x64;
    /// Main, pre and post dividers [N6:clk-pll14xx.c:21].
    pub const DIV_CTL0: usize = 0x68;

    pub const LOCK: u32 = 1 << 31;
    pub const LOCK_SEL: u32 = 1 << 29;
    /// The output's bypass mux (`gpu_pll_bypass`): 1 = the reference.
    pub const EXT_BYPASS: u32 = 1 << 28;
    /// The output gate (`gpu_pll_out`).
    pub const CLKE: u32 = 1 << 11;
    /// Reset, active low: 1 runs the PLL.
    pub const RST: u32 = 1 << 9;
    pub const BYPASS: u32 = 1 << 4;
    /// Reference select; 0 is the 24 MHz oscillator.
    pub const REF_CLK_SEL: u32 = 0b11;

    /// m 21:12, p 9:4, s 2:0.
    pub const DIV_MASK: u32 = (0x3ff << 12) | (0x3f << 4) | 0x7;
    /// The 1200 MHz row [N6:clk-pll14xx.c:52].
    pub const M: u32 = 300;
    pub const P: u32 = 3;
    pub const S: u32 = 1;
    pub const DIV_CTL0_WORD: u32 = (M << 12) | (P << 4) | S;
    const _: () = assert!(DIV_CTL0_WORD == 0x0012_c031);

    /// The reference.
    pub const FIN_HZ: u64 = 24_000_000;
    /// `FIN x m / (p x 2^s)`.
    pub const HZ: u32 = (FIN_HZ * M as u64 / ((P as u64) << S)) as u32;
    const _: () = assert!(HZ == 1_200_000_000);

    /// The lock wait's bound in 1 us polls: Linux's `LOCK_TIMEOUT_US`
    /// [N6:clk-pll14xx.c:35].
    pub const LOCK_POLL_US: u32 = 10_000;
    /// From the dividers to the reset's release [N6:clk-pll14xx.c:356-363].
    pub const RESET_HOLD_US: u32 = 3;
}

/// Run the GPU PLL at [`gpu_pll::HZ`] (the module text's order);
/// `Ok(true)` when it already ran at those dividers and nothing was
/// written, `-ETIMEDOUT` when it did not lock within
/// [`gpu_pll::LOCK_POLL_US`].
pub fn gpu_pll_on(m: &impl Mmio, anatop_base: usize, env: &impl Env) -> Result<bool, i32> {
    use gpu_pll::*;
    let (gen, ctl) = (anatop_base + GNRL_CTL, anatop_base + DIV_CTL0);
    let g = m.read32(gen);
    let on = LOCK | RST | CLKE;
    if g & on == on && g & (BYPASS | EXT_BYPASS | REF_CLK_SEL) == 0 && m.read32(ctl) & DIV_MASK == DIV_CTL0_WORD {
        return Ok(true);
    }
    let hold = (g & !(LOCK | RST | CLKE | EXT_BYPASS | REF_CLK_SEL)) | LOCK_SEL | BYPASS;
    m.write32(gen, hold);
    m.write32(ctl, (m.read32(ctl) & !DIV_MASK) | DIV_CTL0_WORD);
    env.busy_wait_us(RESET_HOLD_US);
    m.write32(gen, hold | RST);
    let mut locked = false;
    for _ in 0..LOCK_POLL_US {
        if m.read32(gen) & LOCK != 0 {
            locked = true;
            break;
        }
        env.busy_wait_us(1);
    }
    if !locked {
        return Err(-ETIMEDOUT);
    }
    let run = (hold | RST) & !BYPASS;
    m.write32(gen, run);
    m.write32(gen, run | CLKE);
    Ok(false)
}

/// The roots, in the order they are set (the module text).
pub const ROOTS: [Root; 4] = [
    Root { name: "gpu_core", slice: 3, mux: 1, post: 2 },
    Root { name: "gpu_shader", slice: 4, mux: 1, post: 2 },
    Root { name: "gpu_axi", slice: 24, mux: 1, post: 1 },
    Root { name: "gpu_ahb", slice: 25, mux: 1, post: 2 },
];

/// SYSTEM_PLL1's rate, the AXI and AHB roots' source (`sys_pll1_800m`).
pub const SYS_PLL1_HZ: u32 = 800_000_000;
/// The core and shader clock these roots give: the GPU PLL / 2.
pub const CORE_HZ: u32 = gpu_pll::HZ / 2;
/// The RM's maximum of the core and shader roots [RM:305].
pub const CORE_MAX_HZ: u32 = 600_000_000;
const _: () = assert!(CORE_HZ <= CORE_MAX_HZ);

/// The core and shader post divider of the 400 MHz diagnosis of the GPU
/// hang (issue #36745); to be removed when the hang is settled.
const CORE_400_POST: u32 = 3;

/// [`ROOTS`], or with `clock_400` the same with the core and shader roots at
/// 400 MHz.
pub const fn roots(clock_400: bool) -> [Root; 4] {
    let mut r = ROOTS;
    if clock_400 {
        r[0].post = CORE_400_POST;
        r[1].post = CORE_400_POST;
    }
    r
}

/// The core and shader clock [`roots`] gives; [`CORE_HZ`] without
/// `clock_400`.
pub const fn core_hz(clock_400: bool) -> u32 {
    gpu_pll::HZ / roots(clock_400)[0].post
}

/// [`clocks_on_at`] at the default rate, [`CORE_HZ`].
pub fn clocks_on(m: &impl Mmio, anatop_base: usize, ccm_base: usize, env: &impl Env) -> Result<u32, i32> {
    clocks_on_at(m, anatop_base, ccm_base, env, false)
}

/// The GPU PLL ([`gpu_pll_on`]), then the four [`roots`]; the bits of the
/// roots written, as [`PowerReport::roots_written`] counts them. A PLL that
/// does not lock is its error and no root is written.
pub fn clocks_on_at(
    m: &impl Mmio,
    anatop_base: usize,
    ccm_base: usize,
    env: &impl Env,
    clock_400: bool,
) -> Result<u32, i32> {
    let ran = gpu_pll_on(m, anatop_base, env).inspect_err(|_| {
        ylog!(env, Err, "GPU PLL: no lock at {} Hz within {} us", gpu_pll::HZ, gpu_pll::LOCK_POLL_US);
    })?;
    ylog!(env, Inf, "GPU PLL: {} Hz ({})", gpu_pll::HZ, if ran { "already running" } else { "programmed" });
    let mut written = 0;
    for (i, r) in roots(clock_400).iter().enumerate() {
        if ccm::set_root(m, ccm_base, r.slice, RootSetting::on(r.mux, 1, r.post))? {
            written |= 1 << i;
        }
    }
    Ok(written)
}

/// Read the GPU PLL's general control and `DIV_CTL0` and the core and
/// shader roots, and print their raw words on one line, for a board session
/// to quote (docs/notes/imx8mn-gc-differences.md section 6.4). Reads only.
/// The addresses in the line are the physical ones.
pub fn log_clock_regs(m: &impl Mmio, anatop_base: usize, ccm_base: usize, env: &impl Env) {
    let root = |i: usize| m.read32(ccm_base + regs::ccm::target_root(ROOTS[i].slice) as usize);
    let gen = m.read32(anatop_base + gpu_pll::GNRL_CTL);
    let div = m.read32(anatop_base + gpu_pll::DIV_CTL0);
    let (core, shader) = (root(0), root(1));
    ylog!(env, Inf, "clk 30360064={gen:#010x} 30360068={div:#010x} 30388180={core:#010x} 30388200={shader:#010x}");
}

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
    /// The GPU PLL and the four clock roots ([`super::clocks_on`]).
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

/// [`power_on_marked_at`] at the default rate, [`CORE_HZ`].
pub fn power_on_marked(
    m: &impl Mmio,
    anatop_base: usize,
    ccm_base: usize,
    gpc_base: usize,
    src_base: Option<usize>,
    env: &impl Env,
    mark: &mut impl FnMut(u32),
) -> Result<PowerReport, i32> {
    power_on_marked_at(m, anatop_base, ccm_base, gpc_base, src_base, env, mark, false)
}

/// Clock the GPU (`anatop_base` is the mapped CCM_ANALOG, for the GPU PLL),
/// power GPUMIX, pulse the GPU reset when `src_base` is
/// given, open the bridges (the module text's order). `mark` is called with
/// a [`step`] number before each sub-step; it must not touch the CCM, the
/// GPC, the SRC or the GPU.
///
/// The report's `was_down` has one bit, GPUMIX's; `adb_no_ack` is set when
/// either acknowledge did not come. `clock_400` picks the [`roots`].
#[allow(clippy::too_many_arguments)] // power_on_marked's, with the rate
pub fn power_on_marked_at(
    m: &impl Mmio,
    anatop_base: usize,
    ccm_base: usize,
    gpc_base: usize,
    src_base: Option<usize>,
    env: &impl Env,
    mark: &mut impl FnMut(u32),
    clock_400: bool,
) -> Result<PowerReport, i32> {
    let mut rep = PowerReport::default();
    mark(step::ROOTS);
    rep.roots_written = clocks_on_at(m, anatop_base, ccm_base, env, clock_400)?;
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
    log_clock_regs(m, anatop_base, ccm_base, env);
    Ok(rep)
}
