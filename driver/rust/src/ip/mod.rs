// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Drivers for one IP block or part each, independent of the SoC around it:
//! they get the block's base address and its input clock rate (or, for a
//! part on a bus, the bus through [`crate::env::Env`]), and nothing else.
//! Register names and bits come from the generated map of the SoC the block
//! was first written for, or, for an external part, from its data sheet.

/// The ADV7535 HDMI transmitter on I2C, fed by MIPI DSI.
#[cfg(any(feature = "stm32mp2", feature = "imx8mn", test))]
pub mod adv7535;
/// The AXP313A PMIC's registers (read only), on any I2C host.
#[cfg(any(feature = "h618", test))]
pub mod axp313a;
#[cfg(any(feature = "am62p", test))]
pub mod cdns_dphy;
#[cfg(any(feature = "am62p", test))]
pub mod cdns_dsi;
/// D-PHY timing arithmetic, any SoC with a D-PHY transmitter.
#[cfg(any(feature = "imx8mp", feature = "stm32mp2", feature = "imx8mn", test))]
pub mod dphy_timing;
/// What a DSI device asks of its host (`mode_flags`).
#[cfg(any(feature = "imx8mp", feature = "imx8mn", feature = "stm32mp2", feature = "imx95", test))]
pub mod dsi_flags;
/// The DesignWare HDMI TX controller with its own gen-2 PHY, HDMI mode.
#[cfg(any(feature = "h618", test))]
pub mod dw_hdmi_gen2;
/// The DesignWare HDMI QP TX controller and its RK3588 GRF glue.
#[cfg(any(feature = "rk3588", test))]
pub mod dw_hdmi_qp;
/// The DesignWare HDMI TX controller: its registers, a DVI-mode picture.
#[cfg(any(feature = "imx8mp", feature = "h618", test))]
pub mod dw_hdmi_tx;
/// The Synopsys DesignWare MIPI DSI host controller.
#[cfg(any(feature = "stm32mp2", feature = "imx95", test))]
pub mod dw_mipi_dsi;
/// The DesignWare APB watchdog, armed by an image that no earlier stage
/// armed (the RK3588's WDT0).
#[cfg(any(feature = "rk3588", test))]
pub mod dw_wdt;
/// An EDID base block's detailed timings as [`crate::video::VideoMode`],
/// for `samsung_dsim::mode_fit`.
#[cfg(any(feature = "imx8mn", test))]
pub mod edid;
/// The i.MX 8M Nano's eLCDIF (the mxsfb family) in DOTCLK mode.
#[cfg(any(feature = "imx8mn", test))]
pub mod elcdif;
/// The RK3588 Samsung HDMI/DP combo PHY (HDPTX) in HDMI TMDS mode.
#[cfg(any(feature = "rk3588", test))]
pub mod hdptx;
#[cfg(any(feature = "imx8mp", test))]
pub mod imx8mp_hdmi_phy;
/// NXP's classic i.MX I2C controller as a polled master (the i.MX 8M
/// Nano's I2C1-I2C4), with `ip::adv7535`'s bus over it.
#[cfg(any(feature = "imx8mn", test))]
pub mod imx_i2c;
#[cfg(any(feature = "imx8mp", test))]
pub mod imx_pwm;
/// The i.MX WDOG, armed by an image that no earlier stage may have armed.
#[cfg(any(feature = "imx8mp", test))]
pub mod imx_wdog;
#[cfg(any(feature = "imx8mp", test))]
pub mod lcdifv3;
/// A 16550's transmit side, polled, as an earlier stage left it: the
/// NanoPC-T6's first output, before any driver.
#[cfg(any(feature = "rk3588", test))]
pub mod ns16550_tx;
/// The RK806 PMIC's read frames (read only), on any SPI host.
#[cfg(any(feature = "rk3588", test))]
pub mod rk806;
/// The Rockchip IOMMU of a display controller, switched off (the RK3588's
/// vop_mmu).
#[cfg(any(feature = "rk3588", test))]
pub mod rk_iommu;
/// The Rockchip SPI controller as a polled host (the RK3588's SPI2).
#[cfg(any(feature = "rk3588", test))]
pub mod rockchip_spi;
#[cfg(any(feature = "imx8mp", feature = "imx8mn", test))]
pub mod samsung_dsim;
/// On I2C only, on any SoC: always built.
pub mod sn65dsi8x;
/// ST's DSI wrapper and its D-PHY PLL on the STM32MP25.
#[cfg(any(feature = "stm32mp2", test))]
pub mod stm32_dsi_phy;
/// The STM32MP25 GPIO bank: pin mux, drive, level and per-pin RIF.
#[cfg(any(feature = "stm32mp2", test))]
pub mod stm32_gpio;
/// The STM32 I2C v2 controller as a polled master.
#[cfg(any(feature = "stm32mp2", test))]
pub mod stm32_i2c;
/// ST's LCD-TFT display controller (LTDC).
#[cfg(any(feature = "stm32mp2", test))]
pub mod stm32_ltdc;
/// Allwinner's display engine 3.3: mixer 0, one layer.
#[cfg(any(feature = "h618", test))]
pub mod sun_de33;
/// Allwinner's TV timing controller and the TCON TOP.
#[cfg(any(feature = "h618", test))]
pub mod sun_tcon_tv;
/// Allwinner's two-wire interface as a polled master that reads registers.
#[cfg(any(feature = "h618", test))]
pub mod sunxi_twi;
#[cfg(any(feature = "am62p", test))]
pub mod ti_dss7;
#[cfg(any(feature = "imx95", test))]
pub mod tpm_pwm;
/// The RK3588's VOP2: one Esmart window on one video port, for HDMI.
#[cfg(any(feature = "rk3588", test))]
pub mod vop2;
/// The NXP WDOG32 (the i.MX 95's WDOG3), armed by an image that U-Boot may
/// have left running with its own timeout.
#[cfg(any(feature = "imx95", test))]
pub mod wdog32;
