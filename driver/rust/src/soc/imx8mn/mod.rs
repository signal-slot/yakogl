// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The NXP i.MX 8M Nano (the 8M Nano EVK, stage 5 of ROADMAP.md, issue #7).
//!
//! [`disp_clk`] and [`video_pll`] are the display chain's clocks and block
//! control, and [`display`] is the chain put together (eLCDIF -> DSIM ->
//! ADV7535). [`regs`] holds the GPC and SRC addresses the GPU needs (written
//! by hand with a source per value; hal_nxp has no header to generate them
//! from), [`gpc`] powers a PU domain and opens its ADB400 bridges, and
//! [`gpu_power`] is the GC7000UL's clocks, GPUMIX and reset, which
//! `gpu::vivante::power` selects with the `imx8mn` feature. The CCM is the
//! i.MX 8M Plus's block and is written through `soc::imx8mp::ccm`.

pub mod disp_clk;
pub mod display;
pub mod gpc;
#[cfg(any(feature = "vivante", test))]
pub mod gpu_power;
#[cfg(test)]
mod gpu_power_tests;
pub mod regs;
pub mod video_pll;
