// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The i.MX 8M Nano registers the GPU's power-up uses: GPC, SRC and the
//! block bases.
//!
//! Written by hand, not generated like `soc::imx8mp::regs`: hal_nxp's
//! `MIMX8MN6` device has no GPC or SRC peripheral header to generate from
//! (docs/notes/imx8mn-soc-vs-imx8mp.md, "Sources that were not available").
//! The CCM is the same block as the i.MX 8M Plus's and is reached through
//! `soc::imx8mp::ccm` (see [`super::gpu_power`]).
//!
//! Sources, tagged as in docs/notes/imx8mn-soc-vs-imx8mp.md:
//! - `L:<file>:<line>`: mainline Linux, tag v6.12 (`gpcv2.c` is
//!   `drivers/pmdomain/imx/gpcv2.c`, `reset-imx7.c` is
//!   `drivers/reset/reset-imx7.c`, `imx8mn.dtsi` is
//!   `arch/arm64/boot/dts/freescale/imx8mn.dtsi`);
//! - `RM:<page>`: the i.MX 8M Nano reference manual, IMX8MNRM Rev. 2,
//!   07/2022, at the pages that note gives (the PDF itself was not
//!   reachable from the machine this module was written on; every value
//!   below also has its Linux line, which was read);
//! - `IMX8MPRM`: the i.MX 8M Plus reference manual, Rev. 3, as
//!   `soc::imx8mp::gpc` cites it, for the one bit Linux does not name.

/// Physical block bases (the board maps them; the code takes the mapped
/// addresses).
pub mod base {
    /// CCM, `clk: clock-controller@30380000` [L:imx8mn.dtsi:637-639].
    pub const CCM: u64 = 0x3038_0000;
    /// SRC, `src: reset-controller@30390000` [L:imx8mn.dtsi:667-669].
    pub const SRC: u64 = 0x3039_0000;
    /// GPC, `gpc: gpc@303a0000` [L:imx8mn.dtsi:674-676; RM:610].
    pub const GPC: u64 = 0x303a_0000;
    /// GPU, `gpu: gpu@38000000`, 0x8000 bytes [L:imx8mn.dtsi:1267-1269;
    /// RM:23].
    pub const GPU: u64 = 0x3800_0000;
}

/// The General Power Controller. The i.MX 8M Nano uses the i.MX7 register
/// set (`imx8mn_pgc_domain_data.pgc_regs = &imx7_pgc_regs`
/// [L:gpcv2.c:1317-1321], `imx7_pgc_regs` [L:gpcv2.c:558-563]), not the
/// i.MX 8M Plus's offsets.
pub mod gpc {
    /// `GPC_PGC_CPU_MAPPING` [L:gpcv2.c:28; RM:605 `0x303A00EC`].
    pub const PGC_CPU_A53_MAPPING: u32 = 0x0ec;
    /// `GPC_PU_PGC_SW_PUP_REQ` [L:gpcv2.c:93; RM:605 `0x303A00F8`].
    pub const PU_PGC_SW_PUP_REQ: u32 = 0x0f8;
    /// `GPC_PU_PGC_SW_PDN_REQ` [L:gpcv2.c:94; RM:605 `0x303A0104`].
    pub const PU_PGC_SW_PDN_REQ: u32 = 0x104;
    /// `GPC_PU_PWRHSK` [L:gpcv2.c:159; RM:612].
    pub const PU_PWRHSK: u32 = 0x1fc;

    /// `GPC_PGC_CTRL(n)` = 0x800 + 0x40 n [L:gpcv2.c:265].
    pub const fn pgc_ctrl(n: u32) -> u32 {
        0x800 + n * 0x40
    }
    /// `GPC_PGC_SR(n)` = `GPC_PGC_CTRL(n)` + 0xC [L:gpcv2.c:266].
    pub const fn pgc_sr(n: u32) -> u32 {
        pgc_ctrl(n) + 0xc
    }
    /// `GPC_PGC_CTRL_PCR`, bit 0 of the PGC's control register
    /// [L:gpcv2.c:268].
    pub const PGC_CTRL_PCR: u32 = 1 << 0;
    /// `PSR`, bit 0 of the PGC's status register: "the domain was powered
    /// down", write 1 to clear. Linux names the register (`GPC_PGC_SR`, one
    /// macro for every GPCv2 SoC, [L:gpcv2.c:266]) but not the bit; the bit
    /// is the GPCv2 PGC block's as IMX8MPRM §5.2.11.12 gives it
    /// (`soc::imx8mp::gpc`). **To confirm** against IMX8MNRM's PGC chapter.
    pub const PGC_SR_PSR: u32 = 1 << 0;

    /// GPUMIX: PGC index 23 (`IMX8MN_PGC_GPUMIX` [L:gpcv2.c:240]), i.e. its
    /// block at 0xDC0 [RM:608 "0xDC0 ~ 0xDFF: GPUMIX"].
    pub const GPUMIX_PGC: u32 = 23;
    /// `IMX8MN_GPUMIX_SW_Pxx_REQ`, bit 7 of the PUP / PDN triggers
    /// [L:gpcv2.c:130; RM:605].
    pub const GPUMIX_SW_PXX_REQ: u32 = 1 << 7;
    /// `IMX8MN_GPUMIX_A53_DOMAIN`, bit 9 of the A53 mapping
    /// [L:gpcv2.c:65; RM:605].
    pub const GPUMIX_A53_DOMAIN: u32 = 1 << 9;
    /// The GPUMIX's two ADB400 bridges' active-low power-down requests,
    /// bits 11 and 9 (`IMX8MN_GPUMIX_HSK_PWRDNREQN` [L:gpcv2.c:182];
    /// RM:687-688). The RM's example sets 11 first, then 9 [RM:605].
    pub const GPUMIX_HSK_REQN_FIRST: u32 = 1 << 11;
    pub const GPUMIX_HSK_REQN_SECOND: u32 = 1 << 9;
    /// Their active-low acknowledges, bits 29 and 27
    /// (`IMX8MN_GPUMIX_HSK_PWRDNACKN` [L:gpcv2.c:179]; RM:687-688).
    pub const GPUMIX_HSK_ACKN: u32 = (1 << 29) | (1 << 27);
}

/// The System Reset Controller. The i.MX 8M Nano's SRC is compatible with
/// the i.MX 8M Quad's (`"fsl,imx8mn-src", "fsl,imx8mq-src"`
/// [L:imx8mn.dtsi:668]), whose table Linux uses for it
/// (`variant_imx8mq` [L:reset-imx7.c:390]).
pub mod src {
    /// `SRC_GPU_RCR` [L:reset-imx7.c:141; RM:893, address 0x3039_0040,
    /// section 6.5.4.8].
    pub const GPU_RCR: u32 = 0x40;
    /// `GPU_RESET`, bit 0 (`IMX8MQ_RESET_GPU_RESET = { SRC_GPU_RCR, BIT(0) }`
    /// [L:reset-imx7.c:198; RM:893]). Active high: assert writes 1,
    /// deassert 0 (`imx8mq_reset_set`: `value = assert ? bit : 0`, the GPU
    /// reset not among the inverted ones [L:reset-imx7.c:219-249]).
    pub const GPU_RCR_GPU_RESET: u32 = 1 << 0;
}
