// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! SoC glue: register maps generated from the vendor's permissive headers,
//! and the clock and power steps a driver needs on that SoC.

#[cfg(any(feature = "imx8mp", test))]
pub mod imx8mp;

/// An i.MX 8M Nano build without the i.MX 8M Plus: only the generated
/// register map, which `ip::samsung_dsim` takes its DSIM registers from
/// (the 8MN's DSIM has the same offsets).
#[cfg(all(feature = "imx8mn", not(any(feature = "imx8mp", test))))]
pub mod imx8mp {
    #[path = "regs.rs"]
    pub mod regs;
}

#[cfg(any(feature = "imx8mn", test))]
pub mod imx8mn;

#[cfg(any(feature = "am62p", test))]
pub mod am62p;

#[cfg(any(feature = "h618", test))]
pub mod h618;
#[cfg(any(feature = "h618", test))]
pub mod h618_display;
#[cfg(any(feature = "h618", test))]
pub mod h618_display_chain;
#[cfg(test)]
pub mod h618_display_golden;

#[cfg(any(feature = "imx95", test))]
pub mod imx95;

#[cfg(any(feature = "rk3572", test))]
pub mod rk3572;

#[cfg(any(feature = "rk3588", test))]
pub mod rk3588;

#[cfg(any(feature = "rk3588", test))]
pub mod rk3588_display;

#[cfg(any(feature = "rk3588", test))]
pub mod rk3588_display_chain;

#[cfg(test)]
mod rk3588_display_golden;

#[cfg(any(feature = "rk3588", test))]
pub mod rk3588_pinctrl;

#[cfg(test)]
mod rk3588_clock_exhaustive;

#[cfg(any(feature = "stm32mp2", test))]
pub mod stm32mp2;
