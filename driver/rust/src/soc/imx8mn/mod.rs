// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! i.MX 8M Nano SoC glue: the display chain's clocks and block control, and
//! the chain put together (eLCDIF -> DSIM -> ADV7535).

pub mod disp_clk;
pub mod display;
pub mod video_pll;
