<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# The i.MX 8M Nano EVK's display path from official sources

The picture of the NXP i.MX 8M Nano EVK (8MNANOD4-EVK, `imx8mn` in the tree) leaves the SoC through the eLCDIF display controller (0x32E0_0000), the Samsung DSIM MIPI-DSI host with its D-PHY PLL (0x32E1_0000) and the ADV7535 DSI-to-HDMI bridge on the MIPI-DSI to HDMI adapter card (EVK connector J801), whose I2C bus is the SoC's I2C2. This note gives each block's registers, clocks, power and wiring, every fact cited, and says what the tree's drivers already cover and lack.

Scope: the path's blocks only. Mode limits and why 800x800 was refused are the items `panel-timing`, `display-survey` and `dsim-mode-fit`; the GPU, its power and clocks are `sources` and `soc-power`; the SoC-wide comparison with the i.MX 8M Plus is the `sources` item's note (`docs/notes/imx8mn-soc-vs-imx8mp.md`, not on this tip when this was written; not repeated here). Board addresses, IPs and credentials do not belong in this file; the SoC's own register addresses do.

## Sources and how they are cited

- **RM** = *i.MX 8M Nano Applications Processor Reference Manual*, document IMX8MNRM, **Rev. 2, 07/2022**, read from `https://www.nxp.com/docs/en/reference-manual/IMX8MNRM.pdf`. Cited by section and the manual's printed page, "RM 13.3.4.1 p.2926".
- **K:path:line** = NXP's `linux-imx` (`github.com/nxp-imx/linux-imx`) at tag **`lf-6.18.20-2.0.0`**, the release the board's own image runs (kernel `6.18.20-2.0.0`, `docs/notes/pre-study-imx8mn-evk.md`, which also records the board's U-Boot "Video Link 0 (1920 x 1080)" through `lcdif@32e00000`, `dsi@32e10000`, `adv7535@3d`). Paths are relative to the kernel tree; `dts/` is `arch/arm64/boot/dts/freescale/`. Line numbers are of that tag.
- **QSG** = *i.MX 8M Nano EVK Quick Start Guide* (`https://www.NXP.com/docs/en/quick-reference-guide/8MNANOLPD4EVKQSG.pdf`).
- **Not obtained:** the EVK hardware user's guide (IMX8MNEVKHUG) and the EVK schematic. NXP's download links needed a login or returned no file here, and the one mirror found refused the request. Every fact that would come from them is taken from the kernel's device tree for the EVK instead and marked "DT only". Pin-level facts of connector J801 and of the adapter card's schematic are therefore **not** stated.
- `driver/...` lines are this repository at the tip the note was written on.

Which device tree the board runs: `dts/imx8mn-evk.dtsi:8` includes `imx8mn-nxp-display.dtsi`, which deletes the generic `lcdif` and `mipi_dsi` nodes of `imx8mn.dtsi` and declares NXP's own (K:dts/imx8mn-nxp-display.dtsi:6-7,13-67). So the NXP image drives the chain with NXP's drivers `drivers/gpu/imx/lcdif/lcdif-common.c` plus `drivers/gpu/drm/imx/lcdif/` for the controller and `drivers/gpu/drm/imx/sec_mipi_dsim-imx.c` plus `drivers/gpu/drm/bridge/sec-dsim.c` for the DSI host; the generic nodes (`fsl,imx8mn-lcdif` + `fsl,imx6sx-lcdif`, `fsl,imx8mn-mipi-dsim` + `fsl,imx8mm-mipi-dsim`, K:dts/imx8mn.dtsi:1125-1172) match the upstream `mxsfb` and `samsung-dsim` drivers. Both views are cited below where they differ. Which of the two the running kernel binds was not observed; the survey recorded only the DRM result.

## (a) The display controller: eLCDIF

**It is the old eLCDIF (mxsfb) block, not LCDIFv3.** RM 13.3 "Enhanced LCD Interface (eLCDIF)" (p.2850); base `0x32E0_0000`, 64 KB, "LCDIF" in the AIPS4 map (RM Table 2-6 p.30; K:dts/imx8mn.dtsi:1125-1127), interrupt SPI 5 (K:dts/imx8mn.dtsi:1132). Evidence that it is not LCDIFv3 (`driver/rust/src/ip/lcdifv3.rs`, the i.MX 8M Plus's block at 0x32E8_0000, registers `DISP_PARA`, `CTRLDESCL0_5`, `SHADOW_LOAD_EN`, `lcdifv3.rs:13-24`):

- the register set is `LCDIF_CTRL` 0x00, `CTRL1` 0x10, `CTRL2` 0x20, `TRANSFER_COUNT` 0x30, `CUR_BUF` 0x40, `NEXT_BUF` 0x50, `VDCTRL0` 0x70, `VDCTRL1` 0x80, `VDCTRL2` 0x90, `VDCTRL3` 0xA0, `VDCTRL4` 0xB0, `DATA` 0x180, `BM_ERROR_STAT` 0x190, `CRC_STAT` 0x1A0, `STAT` 0x1B0, `THRES` 0x200, pigeon registers 0x380.. and 0x800.. (RM memory map p.2867-2869, 13.3.4.1-13.3.4.22);
- each of `CTRL`, `CTRL1`, `CTRL2`, `VDCTRL0` and the pigeon controls has `_SET` (+4), `_CLR` (+8) and `_TOG` (+0xC) aliases (RM p.2866-2867); LCDIFv3 has none of this;
- Linux's `mxsfb` driver is the same family: `mxsfb_regs.h` has the same offsets (K:drivers/gpu/drm/mxsfb/mxsfb_regs.h:15-26, the `V4` set: `TRANSFER_COUNT` 0x30, `CUR_BUF` 0x40, `NEXT_BUF` 0x50), and the dtsi names it `fsl,imx6sx-lcdif` as the fallback (K:dts/imx8mn.dtsi:1126), driver table entry `MXSFB_V6` (K:drivers/gpu/drm/mxsfb/mxsfb_drv.c:344).
- NXP's register header for the block (K:drivers/gpu/imx/lcdif/lcdif-regs.h:23-33, `LCDIF_CTRL`..`LCDIF_VDCTRL4`, `REG_SET` 4, `REG_CLR` 8) and its probe table (`fsl,imx8mn-lcdif`, K:drivers/gpu/imx/lcdif/lcdif-common.c:75-77) agree with the manual.

**Reset and clock gate.** `CTRL` resets to `0xC000_0000`: `SFTRST` bit 31 and `CLKGATE` bit 30 are both set (RM 13.3.4.1 p.2926 reset value; fields RM p.2871-2872). Both must be 0 for normal operation. The reset sequence is: ungate (`CLKGATE`=0), set `SFTRST`, wait until `CLKGATE` asserts, ungate again, clear `SFTRST`; `apb_clk` and `pix_clk` must run before either bit is touched (RM 13.3.2.6 p.2865). NXP's resume path only writes 0 to `CTRL` after releasing the display block's reset (K:drivers/gpu/imx/lcdif/lcdif-common.c:827-828).

**Fields of the registers a video-mode scanout needs** (RM 13.3.4.1 p.2871-2875; 13.3.4.7 p.2880; bit positions as in K:drivers/gpu/imx/lcdif/lcdif-regs.h:50-122):

| register | fields used |
|---|---|
| `CTRL` | `BYPASS_COUNT` 19 (must be 1 in DOTCLK mode, RM p.2872), `DOTCLK_MODE` 17, `INPUT_DATA_SWIZZLE` 15:14, `CSC_DATA_SWIZZLE` 13:12, `LCD_DATABUS_WIDTH` 11:10 (3 = 24 bit), `WORD_LENGTH` 9:8 (3 = 24 bit), `MASTER` 5, `DATA_FORMAT_24_BIT` 1, `RUN` 0 |
| `CTRL1` | `FIFO_CLEAR` 21, `BYTE_PACKING_FORMAT` 19:16 (0xF = all four bytes valid, 0x7 = three), `RECOVERY_ON_UNDERFLOW` 24, `CUR_FRAME_DONE_IRQ` 9, `CUR_FRAME_DONE_IRQ_EN` 13 |
| `CTRL2` | `OUTSTANDING_REQS` 23:21, `BURST_LEN_8` (RM 13.3.2.1.2 p.2852) |
| `TRANSFER_COUNT` | `V_COUNT` 31:16, `H_COUNT` 15:0 (RM 13.3.4.4 p.2933) |
| `NEXT_BUF` / `CUR_BUF` | frame buffer address; at the end of a frame `CUR_BUF` takes `NEXT_BUF` (RM 13.3.2.1.1 p.2851) |
| `VDCTRL0` | `ENABLE_PRESENT` 28, `VSYNC_POL` 27, `HSYNC_POL` 26, `DOTCLK_POL` 25, `ENABLE_POL` 24, `VSYNC_PERIOD_UNIT` 21, `VSYNC_PULSE_WIDTH_UNIT` 20 (both 1 = count in lines, "horizontal line should be used in the DOTCLK mode", RM p.2880), `VSYNC_PULSE_WIDTH` 17:0 |
| `VDCTRL1` | `VSYNC_PERIOD` (lines per frame) |
| `VDCTRL2` | `HSYNC_PULSE_WIDTH` 31:18, `HSYNC_PERIOD` 17:0 |
| `VDCTRL3` | `HORIZONTAL_WAIT_CNT` 27:16, `VERTICAL_WAIT_CNT` 15:0 |
| `VDCTRL4` | `SYNC_SIGNALS_ON` 18, `DOTCLK_H_VALID_DATA_CNT` 17:0 ("`DOTCLK_V_VALID_DATA_CNT` is implicitly `TRANSFER_COUNT[V_COUNT]`", RM 13.3.2.3.1 p.2861) |

**Sequence for a video-mode scanout to DSI.** RM's own DOTCLK example (13.3.2.3.1 p.2861) and the common initialisation (13.3.3.1 p.2865-2866: IO and clocks, release soft reset, set `MASTER`, swizzle, `WORD_LENGTH`, `BYTE_PACKING_FORMAT`, `LCD_DATABUS_WIDTH`, interrupts) with NXP's implementation (K:drivers/gpu/imx/lcdif/lcdif-common.c:431-562):

1. clocks running, block out of reset (above);
2. `CTRL1.FIFO_CLEAR` set then cleared (:444-445); pixel clock set to the mode's pixel clock (:448-450);
3. `TRANSFER_COUNT` = vactive:hactive (:453);
4. `VDCTRL0` = `ENABLE_PRESENT`, both `*_UNIT` bits, vsync width in lines, polarity bits (:463-499); `VDCTRL1` = vtotal (:501-503); `VDCTRL2` = hsync width and htotal (:505-509); `VDCTRL3` = (hsync + hback) and (vsync + vback) wait counts (:511-513); `VDCTRL4` = hactive (:515-516);
5. enable: `CTRL2.OUTSTANDING_REQS` (16 in NXP's code, :527-528), `CTRL` set `BYPASS_COUNT | DOTCLK_MODE` (:547), `VDCTRL4.SYNC_SIGNALS_ON` first (":551 enable the SYNC signals first, then the DMA engine"), `CTRL1.RECOVERY_ON_UNDERFLOW` (:556), then `CTRL.MASTER` and `CTRL.RUN` (:560-561);
6. stop: clear `RUN`, clear `DOTCLK_MODE`; the block finishes the FIFO contents, clears `RUN` by itself and raises `CUR_FRAME_DONE` (RM p.2861; K:...:565-587).

The i.MX 8M Nano's pixel format into the DSI is 24-bit RGB (`LCD_DATABUS_WIDTH` 3), which is what the DSIM's "RGB I/F" takes (RM 13.6.1.1.1 p.3018 "RGB 24"; the programming model's first step, "set RGB I/F in Display Controller (RGB888)", RM 13.6.8.1.1 p.3039). NXP's polarity convention for this SoC is an inversion: `imx8mm_pdata` sets `hsync_invert`, `vsync_invert`, `de_invert` (K:drivers/gpu/imx/lcdif/lcdif-common.c:69-73), so a "low" sync flag of the mode becomes the register's active-high bit (:470-494); the manual describes only the register meaning (RM `VDCTRL0` p.2880). The flags it inverts are not the sink's: the DSIM has by then turned the mode into +h +v and DE high (K:drivers/gpu/drm/bridge/sec-dsim.c:1568-1590), so all three bits are 0 for every mode. The reason is glue between the two blocks that inverts the three signals (Linux v6.12 drivers/gpu/drm/bridge/samsung-dsim.c:1587-1603); the rule is `DSIM_INPUT` in `driver/rust/src/soc/imx8mn/display.rs`.

The mode check of the controller is the pixel clock round trip: `lcdif_crtc_mode_valid` accepts a CEA/DMT mode only if `clk_round_rate(pix, clock)` equals the mode clock, other modes pass (K:drivers/gpu/drm/imx/lcdif/lcdif-crtc.c:230-264). Upstream `mxsfb_crtc_mode_valid` checks only memory bandwidth against `max_bw` (K:drivers/gpu/drm/mxsfb/mxsfb_kms.c:384-404).

## (b) The MIPI DSI host and D-PHY, against `samsung_dsim.rs`

**Base and interface.** MIPI_DSI base `0x32E1_0000`, 64 KB (RM Table 2-6 p.30; RM 13.6.9.1.1 p.3045-3046; K:dts/imx8mn.dtsi:1143-1145), interrupt SPI 18 (K:dts/imx8mn.dtsi:1149). The i.MX 8M Plus's block is at 0x32E6_0000 (`samsung_dsim.rs:3`). RM 13.6.1.2 p.3018-3019: DSI Standard V1.01r11, "maximum resolution ranges up to 1920x1200p60", 1-4 data lanes, 16/18/24 bpp, PPI to a "1.0Gbps / 1.5Gbps MIPI D-PHY", RGB interface for video, S-i80 for command mode, "PMS control interface for PLL", escape-clock prescaler from the byte clock. The D-PHY is a separate chapter (RM 13.7 "MIPI D-PHY" p.3090-): D-PHY spec v1.2 compatible, HS 80-1500 Mbit/s (RM 13.7.1.2 p.3091-3092).

**Register map.** RM 13.6.9.1.1 (p.3045-3046): `VERSION` 0x00 (reset 0x0106_0100), `STATUS` 0x04, `RGB_STATUS` 0x08, `SWRST` 0x0C, `CLKCTRL` 0x10 (reset 0x0000_FFFF), `TIMEOUT` 0x14, `CONFIG` 0x18, `ESCMODE` 0x1C, `MDRESOL` 0x20, `MVPORCH` 0x24, `MHPORCH` 0x28, `MSYNC` 0x2C, `SDRESOL` 0x30, `INTSRC` 0x34, `INTMSK` 0x38, `PKTHDR` 0x3C, `PAYLOAD` 0x40, `RXFIFO` 0x44, `FIFOTHLD` 0x48, `FIFOCTRL` 0x4C, `MEMACCHR` 0x50, `MULTI_PKT` 0x78, **`PLLCTRL_1G` 0x90**, `PLLCTRL` 0x94, **`PLLCTRL1` 0x98, `PLLCTRL2` 0x9C**, `PLLTMR` 0xA0 (reset 0xFFFF_FFFF), `PHYCTRL_B1` 0xA4, `_B2` 0xA8, `_M1` 0xAC, `_M2` 0xB0, `PHYTIMING` 0xB4, `PHYTIMING1` 0xB8, `PHYTIMING2` 0xBC.

**Register by register against what `samsung_dsim.rs` relies on.** The module's register offsets come from `crate::soc::imx8mp::regs::mipi_dsi` (`driver/rust/src/soc/imx8mp/regs.rs:2606-`), which defines `VERSION` 0x0, `STATUS` 0x4, `SWRST` 0xC, `CLKCTRL` 0x10, `TIMEOUT` 0x14, `CONFIG` 0x18, `ESCMODE` 0x1C, `MDRESOL` 0x20, `MVPORCH` 0x24, `MHPORCH` 0x28, `MSYNC` 0x2C, `INTSRC` 0x34, `INTMSK` 0x38, `FIFOCTRL` 0x4C, `PLLCTRL` 0x94, `PLLTMR` 0xA0, `PHYCTRL_B1` 0xA4, `PHYTIMING` 0xB4, `PHYTIMING1` 0xB8, `PHYTIMING2` 0xBC. Every one of these has the same offset in the 8MN map above. The fields were checked where the driver uses them:

| item | i.MX 8M Plus (`samsung_dsim.rs`, `regs.rs`) | i.MX 8M Nano (RM Rev. 2) | same? |
|---|---|---|---|
| base | 0x32E6_0000 | 0x32E1_0000 | **differs** |
| `STATUS` | `StopstateDat` 3:0, `StopstateClk` 8, `TxReadyHsClk` 10, `SwRstRls` 20, `PllStable` 31 (`regs.rs:2614-2633`) | same status register and interrupt-source bit "PllStable ... set when the timer value in PLL timer register reads 0x00000000" (RM 13.6.5 p.3038) | yes (`PllStable` 31, `SwRstRls` 20, `TxReadyHsClk` 10, `StopstateClk` 8, `StopstateDat` 3:0, RM 13.6.9.1.3 p.3047-3049) |
| `CLKCTRL` | `EscPrescaler` 15:0, `LaneEscClkEn` 23:19, `ByteClkEn` 24, `ByteClkSrc` 26:25, `PLLBypass` 27, `EscClkEn` 28, `Dphy_sel` 29, `TxRequestHsClk` 31 (`regs.rs:2644-2663`) | the same fields at the same bits; `ByteClkSrc` "must be 2'b00" (D-PHY PLL, byte clock = PLL out / 8), `PLLBypass` "must be set to 0", `Dphy_sel` 0 = 1.5 Gbps D-PHY (default) / 1 = 1 Gbps, escape clock "up to 20MHz", `EscClk = ByteClk / EscPrescaler` (RM 13.6.9.1.6 p.3053) | yes |
| `PLLCTRL` | `PllEn` 23, `PMS` 19:1 (`samsung_dsim.rs:23`) | `DpDnSwap_CLK` 25, `DpDnSwap_DAT` 24, `PllEn` 23, `PMS` 19:1 (RM 13.6.9.1.25 p.3081-3082); NXP splits PMS as P 18:13, M 12:3, S 2:0 of the field, i.e. P 19:14, M 13:4, S 3:1 of the register (K:drivers/gpu/drm/bridge/sec-dsim.c:211-215) | yes, **and this settles the split `samsung_dsim.rs` could only infer** (its module text, "Not stated in IMX8MPRM") |
| PLL formula | `Fout = Fin x M / (P x 2^S)`; Fin 6-300 MHz, Fin/P 2-30 MHz, P 1-63, M 64-1023, 2^S in 1,2,4,8, Fout 32.8125-1500 MHz (`samsung_dsim.rs:44-52`) | the same formula and Table 13-28 "DPHY PLL Parameters": Fin 6-300 MHz, Fin_pll 2-30 MHz, VCO_out 1050-**1500** MHz, Fout 32.8125-1500 MHz, P 1-63, M 64-1023, S 1,2,4,8 (RM 13.7.2.4 p.3093-3094); NOTE in the same section: "The VCO output frequency ... range ... is from 1050 MHz to **2100** MHz" | yes, including the same internal conflict between the NOTE and the table; NXP's table uses the NOTE's range (K:drivers/gpu/drm/imx/sec_mipi_pll_1432x.h:36-37, `fvco` 1050000-2100000 kHz) |
| PLL input | the code's `pll_ref_hz`; the board's Linux ran 12 MHz on the 8MP | the PHY's "nominal reference frequency is 26MHz" (RM 13.7.2.3 p.3092); NXP's kernel asks for 12 MHz (`PHY_REF_CLK 12000` kHz, K:drivers/gpu/drm/imx/sec_mipi_dsim-imx.c:41,247-260; K:dts/imx8mn-nxp-display.dtsi:53-58 sets the root to 12 MHz from the 24 MHz oscillator) | parameter |
| PLL timer | `PLLTMR` = 3000 PFD periods at 200 MHz PCLK, `pll_timer()` (`samsung_dsim.rs:117-119,222`) | `PllTimer` 31:0, reset 0xFFFF_FFFF, "System clock cycle base" (RM 13.6.9.1.28 p.3083-3084); NXP writes a fixed `0x8000` (K:drivers/gpu/drm/bridge/sec-dsim.c:842) | same register; the 8MN's PCLK is DISPLAY_APB, 200 MHz at most (RM Table 5-1 p.304, slice 21 `DISPLAY_APB_CLK_ROOT` 0x8A80, 200 MHz), the same bound as the 8MP's MEDIA_APB |
| lane rate | D-PHY 80-1500 Mbit/s (`samsung_dsim.rs:30-32`) | HS 80-1500 Mbit/s (RM 13.7.1.2 p.3092); NXP: `max_data_rate = 1500000000`, `max_data_lanes = 4` (K:drivers/gpu/drm/imx/sec_mipi_dsim-imx.c:286-289) | yes |
| D-PHY timing | `dphy_timing::compute` from the D-PHY v1.2 minimums, byte-clock units | NXP's driver uses one table, `dphy_timing_ln14lpp_v1p2`, for `fsl,imx8mm-`, `imx8mn-` **and `imx8mp-mipi-dsim`** alike (K:drivers/gpu/drm/imx/sec_mipi_dsim-imx.c:286-310; table K:drivers/gpu/drm/imx/sec_mipi_dphy_ln14lpp.h) | same PHY family in NXP's eyes |
| not in the 8MP code | - | `PLLCTRL_1G` 0x90 (`HSzeroCtl` 15:12, `Freq_Band` 11:8, `PREPRCtl` 6:4, `PRPRCtlClk` 2:0, RM 13.6.9.1.24 p.3079-3080); the programming model writes `PLLCTRL = {4'h0, Freq_band, 4'h8, PMS}` (RM Table 13-27 case 1 step 9, p.3040); `PLLCTRL1` 0x98 (`SSCG_EN`), `PLLCTRL2` 0x9C (spread-spectrum controls) (RM p.3082-3083) | **differs** (NXP's Linux never writes 0x90, 0x98 or 0x9C; `sec-dsim.c:837-850` writes only `PLLTMR` and `PLLCTRL`) |
| bring-up | `samsung_dsim.rs` follows the 8MP's Table 13-26 case 1 and sets the PLL before the software reset | the 8MN's Table 13-27 case 1 (RM p.3040-3041): `CLKCTRL`, `MDRESOL`, `MVPORCH`, `MHPORCH`, `MSYNC` (ignored in sync-event mode), `CONFIG`, then `PLLCTRL`, wait 100 us-1 ms, clear `ForceStopstate`, wait for `StopstateClk`/`StopstateDat` | the 8MN chapter has **no** step for waiting on the PLL or for a software reset; the order the 8MP code uses is a superset and still valid |

**Can `samsung_dsim.rs` be reused with only a base address and a parameter change?** Nearly, and not quite:

- *Yes, for the arithmetic and the sequence.* `pll_pms`, `pll_timer`, `plan`, `clkctrl`, `config` and `attach` take `base` and a `Link` (`pll_ref_hz`, lanes, lane rate, escape maximum, `burst`) as arguments (`samsung_dsim.rs:152,222,229-244,299,392,401,416`); the 8MN needs `base` 0x32E1_0000 and a 12 MHz `pll_ref_hz` (or whatever the DSI_PHY_REF root is set to, section (c)). The PMS split, the PLL's limits, the escape-clock limit, `Dphy_sel` = 0 and `ByteClkSrc` = 0 are the same.
- *No, for the register constants:* the module imports `crate::soc::imx8mp::regs::mipi_dsi as r` (`samsung_dsim.rs:121-`), so the code is tied to an i.MX 8M Plus module path although the 8MN offsets are identical. The module was not copied and keeps that path: a build with the feature `imx8mn` and without `imx8mp` compiles the generated `regs.rs` alone under it (`driver/rust/src/soc/mod.rs`), and what differs for the 8MN is the `Variant` `samsung_dsim::IMX8MN`.
- *The block that is not reusable* is everything in front of the DSIM: the DISPLAY_BLK_CTRL reset and clock enables (section (d)), which differ from the 8MP's MEDIA_BLK_CTRL, and the D-PHY's `GPR_MIPI_*` registers that live in DISPLAY_BLK_CTRL on the 8MN (section (d)). `samsung_dsim.rs:80-` leaves `PHYCTRL_B1` at reset 0 "as on the board's Linux", and the 8MN's own `PHYCTRL_B1` description points to "B_DPHYCTL register in Media Block Control chapter" (RM 13.6.9.1.29 p.3084-3085), so the same decision holds unless a measurement says otherwise.
- *Open:* whether the PLL lock time, the 3000 PFD periods, is also the 8MN's (that comes from the 8MP's Figure 13-69; the 8MN chapter has no such figure, its Figure 13-53 p.3039 gives "100uS ~ 1mS" after power-on). The code's `PLLTMR` value is the longer of the two bounds only if the PFD period is the same; with a 12 MHz reference and P = 5 it is.

## (c) The clocks

All offsets are the CCM's (CCM base 0x3038_0000, RM Table 2-6 and memory map p.1858 of the extracted text; CCM_ANALOG 0x3036_0000) and the root slice's `TARGET_ROOT` register. Roots from RM Table 5-1 "Clock Root Table" (5.1.2, p.304-), cross-checked with the kernel's table (K:drivers/clk/imx/clk-imx8mn.c, lines below):

| root | slice | TARGET_ROOT offset | max | sources, `MUX` value (RM Table 5-1) | Linux (K) |
|---|---|---|---|---|---|
| `DISPLAY_AXI_CLK_ROOT` | 20 | 0x8A00 | 500 MHz | 000 24M, 001 SYS_PLL2 (1000 MHz), 010 SYS_PLL1 (800 MHz), 011 SYS_PLL3, 100 SYS_PLL1_DIV20, 101 AUDIO_PLL2, 110 EXT_CLK_1, 111 EXT_CLK_4 | `clk-imx8mn.c:68-70,484`; DT: parent SYS_PLL2_1000M, 500 MHz (`imx8mn-nxp-display.dtsi:24-31`) |
| `DISPLAY_APB_CLK_ROOT` | 21 | 0x8A80 | 200 MHz | 000 24M, 001 SYS_PLL2_DIV8, 010 SYS_PLL1, 011 SYS_PLL3, 100 SYS_PLL1_DIV20, 101 AUDIO_PLL2, 110 EXT_CLK_1, 111 EXT_CLK_3 | `clk-imx8mn.c:72-74,485`; DT: SYS_PLL1_800M, 200 MHz |
| `DISPLAY_PIXEL_CLK_ROOT` | 74 | 0xA500 | 250 MHz | 000 24M, 001 **VIDEO_PLL**, 010 AUDIO_PLL2, 011 AUDIO_PLL1, 100 SYS_PLL1, 101 SYS_PLL2, 110 SYS_PLL3, 111 EXT_CLK_4 | `clk-imx8mn.c:108-110,505` (the pixel gate has `CLK_SET_RATE_PARENT`, so a rate request reaches the video PLL); DT: parent VIDEO_PLL1_OUT, listed as 594 MHz (`assigned-clock-rate`, :24-31, the property is spelled `assigned-clock-rate`, not the `assigned-clock-rates` the clock core reads, so it may be ignored; the blk-ctrl node of `imx8mn.dtsi:1235` says 24 MHz) |
| `MIPI_DSI_CORE_CLK_ROOT` (DSIM `PCLK`/bus) | 118 | 0xBB00 | 266 MHz | 000 24M, 001 SYS_PLL1_DIV3, 010 SYS_PLL2_DIV4, 011 SYS_PLL1, 100 SYS_PLL2, 101 SYS_PLL3, 110 AUDIO_PLL2, 111 VIDEO_PLL | `clk-imx8mn.c:264-266,545`; DT: SYS_PLL1_266M, 266 MHz (`imx8mn-nxp-display.dtsi:53-58`) |
| `DISPLAY_DSI_PHY_REF_CLK_ROOT` (D-PHY PLL reference) | 119 | 0xBB80 | 125 MHz | 000 24M, 001 SYS_PLL2_DIV8, 010 SYS_PLL2_DIV10, 011 SYS_PLL1, 100 SYS_PLL2, 101 EXT_CLK_2, 110 AUDIO_PLL2, 111 VIDEO_PLL | `clk-imx8mn.c:268-270,546`; DT: parent 24M, 12 MHz (`imx8mn-nxp-display.dtsi:53-58`) |
| `I2C2_CLK_ROOT` (the ADV7535's bus) | 91 | 0xAD80 | 66 MHz | 000 24M, 001 SYS_PLL1_DIV5, 010 SYS_PLL2_DIV20, 011 SYS_PLL3, 100 AUDIO_PLL1, 101 VIDEO_PLL, 110 AUDIO_PLL2, 111 SYS_PLL1_DIV6 | `clk-imx8mn.c:168-170,519` |

The `TARGET_ROOT` offsets and maxima are the table's; the slice-number-to-offset rule (offset = 0x8000 + 0x80 x slice) is the same one Linux uses as the literal addresses. Note that the manual's list order of sources is not the kernel's array order; the kernel table is indexed by the `MUX` value (`clk-imx8mn.c:68`), the manual's by the listed code.

**Clock gates.** The display roots share one gate: Linux gates `DISP_AXI_ROOT`, `DISP_APB_ROOT`, `CAMERA_PIXEL_ROOT` and `DISP_PIXEL_ROOT` all on `CCM_CCGR93` (0x45D0 from the CCM base, one share count; K:drivers/clk/imx/clk-imx8mn.c:608-611); the manual's gate table assigns the display clocks to CCGR93 (RM 5.1 clock-to-gate table p.323). `I2C2_ROOT` is CCGR24 (0x4180, K:clk-imx8mn.c:573; RM gate table p.327, "clk_enable_i2c2 (CCGR24)"). The DSI core and PHY-reference gates are not CCGRs: they are the DISPLAY_BLK_CTRL `CLK_EN_CSR` bits 0 and 1 (section (d)).

**Video PLL.** `VIDEO_PLL1` is in CCM_ANALOG: `GEN_CTRL` 0x3036_0028, `FDIV_CTL0` 0x3036_002C, `FDIV_CTL1` 0x3036_0030, `SSCG_CTRL` 0x3036_0034 (RM 5.1.8.11-5.1.8.14 p.586-589; reset `GEN_CTRL` 0x0000_2010). `GEN_CTRL` fields: `PLL_LOCK` 31, `PLL_EXT_BYPASS` 16, `PLL_CLKE` 13, `PLL_RST` 9 (active low), `PLL_BYPASS` 4, `PLL_REF_CLK_SEL` 1:0 (RM p.586-588). Linux: reference mux and PLL at base+0x28 (`video_pll_ref_sel` bits 1:0, bypass bit 16, output gate bit 13; K:clk-imx8mn.c:384,393,405,415), PLL type `imx_1443x_pll`. The DT puts the pixel root under `VIDEO_PLL1_OUT` and the blk-ctrl asks for it at 24 MHz initially (K:dts/imx8mn.dtsi:1225,1230,1235), so the video PLL's real rate is set when the pixel clock is requested (K:drivers/gpu/imx/lcdif/lcdif-common.c:448-450).

**What the clocks decide for a mode** (the limits are for `dsim-mode-fit`; here only the sources): the pixel clock comes from the video PLL through the root's `PRE`/`POST` dividers (max 250 MHz); the lane rate is 24 bit x pixel clock / lanes (K:drivers/gpu/drm/bridge/sec-dsim.c:1262-1263) from the D-PHY PLL, whose reference is the DSI_PHY_REF root; the byte clock is the lane rate / 8, the escape clock the byte clock / `EscPrescaler`, at most 20 MHz (K:sec-dsim.c:1106-1108,238). The pixel clock and the DSIM's `MHPORCH`/`MSYNC` byte-clock counts are independent clock domains; the DSIM line buffer joins them (RM 13.6.2.8.4 p.3037).

## (d) Power and reset

**Power domains.** Two GPC power domains serve the display chain, both in the A53's PGC list (RM 6.2 GPC, "0xC00 ~ 0xC3F: PGC for MIPI PHY ... 0xE80 ~ 0xEBF: DISPMIX", RM p.609; GPC base 0x303A_0000): `DISPMIX` (PGC 0xE80, K:drivers/pmdomain/imx/gpcv2.c:243 `IMX8MN_PGC_DISPMIX 26`, software request bit `DISPMIX_SW_Pxx_REQ` bit 10, A53 map bit 12, handshake `DISPMIX_HSK_PWRDNREQN` bit 7 / `ACKN` bit 25; gpcv2.c:66,131,182,185) and `MIPI` (PGC 0xC00, `IMX8MN_PGC_MIPI 16`, request bit 0, map bit 2; gpcv2.c:70,135,239), which sits under DISPMIX (K:dts/imx8mn.dtsi:759-770: `pgc_mipi` has `power-domains = <&pgc_dispmix>`; `pgc_dispmix` lists the `DISP_AXI_ROOT` and `DISP_APB_ROOT` clocks it needs). The GPU's domain and the SoC's power sequence are `soc-power`'s.

**Display block control (DISPLAY_BLK_CTRL).** Base `0x32E2_8000` (RM 13.2.1 p.2810; K:dts/imx8mn.dtsi:1198-1200). It carries one bit per block in two registers (RM 13.2.2.1.2-3 p.2812-2815):

| register | offset | bit | meaning (0 = reset asserted / clock gated) | block |
|---|---|---|---|---|
| `SFT_RSTN_CSR` / `CLK_EN_CSR` (reset 0 both) | 0x00 / 0x04 | 0 | `SFT_EN_MIPI_DSI_PCLK` | DSIM bus (DSI core root) |
| | | 1 | `SFT_EN_MIPI_DSI_CLKREF` | D-PHY PLL reference |
| | | 2, 3 | `MIPI_CSI_PCLK`, `MIPI_CSI_ACLK` | camera (not this chain) |
| | | 4 | `SFT_EN_LCDIF_PIXEL_CLK` | eLCDIF pixel clock domain |
| | | 5 | `SFT_EN_LCDIF_APB_CLK` | eLCDIF register/AXI side |
| | | 6, 7 | `ISI_PROC_CLK`, `ISI_APB_CLK` | ISI (not this chain) |
| | | 8 | `SFT_EN_BUS_BLK_CLK` | the block's bus; Linux sets it and the matching reset bit on every power-up of any display domain (K:drivers/pmdomain/imx/imx8m-blk-ctrl.c:685-708) |
| `GPR_MIPI_RESET_DIV` | 0x08 | 17 | `GPR_MIPI_M_RESETN` (0 = D-PHY master reset asserted, 1 = released) | D-PHY |
| | | 16 | `GPR_MIPI_S_RESETN` | CSI's PHY slave |
| | | 26-23 | DP/DN swap for master/slave clock and data lanes | D-PHY lane polarity |
| | | 22-18 | `GPR_CTRL_*_BIASEN` | PHY bias |
| `GPR_MIPI_M_PLLPMS`, `_PLLCTL_LOW/HIGH`, `_B/M/S_DPHYCTL_*` | 0x0C-0x2C | | PLL and PHY analog controls of the same PHY; `M_PLLPMS` has P 18:13, M 12:3, S 2:0 (RM 13.2.2.1.5 p.2817-2818) | D-PHY (the DSIM drives its PMS through `PLLCTRL` instead, section (b)) |
| `GPR_LCDIF_ARCACHE_CTRL`, `GPR_ISI_CACHE_CTRL` | 0x4C, 0x50 | | AXI cache attributes of the controller's reads | eLCDIF |

Which bits release which block, as Linux does it (K:drivers/pmdomain/imx/imx8m-blk-ctrl.c:710-746; the generic domain code at :128-186):

- **eLCDIF** (domain `lcdif`): reset bits and clock bits **4 and 5** (`rst_mask = clk_mask = BIT(4)|BIT(5)`, :729-736); the domain's clocks are `lcdif-axi`, `lcdif-apb`, `lcdif-pix`.
- **DSIM** (domain `mipi-dsi`): reset and clock bits **0 and 1** (`BIT(0)|BIT(1)`, :711-719), and the PHY reset bit **17** of `MIPI_RESET_DIV` (`mipi_phy_rst_mask`); clocks `dsi-pclk`, `dsi-ref`.
- The order of the generic power-on (:128-186): bring the bus domain up; clear the reset bits (and the PHY reset bit); enable the upstream clocks; set the `CLK_EN` bits; power the GPC domain; wait 5 us; **set** the reset bits (release) and the PHY reset bit; the upstream clocks are then released again (:176-177).
- The `bus` domain also sets `CLK_EN` bit 8 and `SFT_RSTN` bit 8 on every power-up and waits 5 us (:695-704).

**The eLCDIF's own reset** is `SFTRST` (section (a)); the DSIM's is `SWRST` (RM 13.6.4 p.3038: "Software reset and Function reset that resets all FF in MIPI DSI"; release flagged by `STATUS[SwRstRls]` and `INTSRC[SwRstRelease]`). The SRC (system reset controller, RM 6.5) does not hold the display blocks in this path.

## (e) The ADV7535 as wired on the EVK

**DT only** (the user's guide and schematic were not obtained, see above). `dts/imx8mn-evk.dtsi` (included by both `imx8mn-evk.dts` and `imx8mn-ddr4-evk.dts`, K:dts/imx8mn-evk.dts:9, dts/imx8mn-ddr4-evk.dts:9; the DDR4 file's display chain is unchanged):

- bus: **I2C2** (`&i2c2`, K:dts/imx8mn-evk.dtsi:272-293): controller `i2c@30a30000` (K:dts/imx8mn.dtsi:969-977, interrupt SPI 36, clock `I2C2_ROOT`; the `i2c1 = &i2c2` alias at :29 is Linux's bus numbering), 400 kHz (`clock-frequency = <400000>`, :273);
- pads: `pinctrl_i2c2` = `MX8MN_IOMUXC_I2C2_SCL_I2C2_SCL` and `..._SDA_I2C2_SDA`, pad control 0x400001C3 (K:dts/imx8mn-evk.dtsi:701-705, with SION set by the `0x4000_0000` bit); the bit-bang recovery set is `GPIO5_IO16` (SCL) and `GPIO5_IO17` (SDA) (:274-278,708-712);
- addresses: main **0x3D** (`adv7535@3d`, `reg = <0x3d>`, :281-283); CEC **0x3B** (`adi,addr-cec = <0x3b>`, :284); the EDID and packet pages are not set in the DT, so Linux derives them from the main address: EDID = main + 4 in the chip's 8-bit form, i.e. 7-bit **0x3F**, packet = main - 0xA, i.e. 7-bit **0x38** (K:drivers/gpu/drm/bridge/adv7511/adv7511_drv.c:1238-1241,1283-1291; the CEC default would be main - 2 = 0x3C, overridden to 0x3B);
- DSI lanes: **4** (`adi,dsi-lanes = <4>`, :285);
- compatible `adi,adv7535` (:282) -> `adv7535_chip_info`: `max_mode_clock_khz` **148500**, `max_lane_freq_khz` **891000**, `has_dsi`, `hpd_override_enable` (K:adv7511_drv.c:1512-1522; for the ADV7533 80000 and 800000, :1501-1510). The bridge's `mode_valid` (K:adv7511_drv.c:845-855 -> `adv7533_mode_valid`, K:adv7533.c:136-147) refuses a mode when `mode->clock x bpp > max_lane_freq_khz x num_dsi_lanes` (`MODE_CLOCK_HIGH`); the pixel clock limit is applied by the core's generic bridge code against `max_mode_clock_khz`;
- **interrupt: none** (the node has no `interrupts` property, :281-293; Linux then polls: `adv7511->i2c_main->irq` is 0 in the paths at K:adv7511_drv.c:313,467,500). The HPD override bit `ADV7535_REG_POWER2_HPD_OVERRIDE` is set for this part (K:adv7511_drv.c:335-340, K:adv7511.h:172);
- **power / enable GPIOs: none in the node.** The EVK dtsi defines a pad group `pinctrl_mipi_dsi_en` (`GPIO1_IO8`, :747-751) but no node in `imx8mn-evk.dtsi`, `imx8mn-evk.dts` or `imx8mn-ddr4-evk.dts` references it. The TCA6416 expander on I2C3 at 0x20 is hogged for the audio codecs' resets only (:334-350). Whether a GPIO or a power rail on the adapter card enables the ADV7535 is a schematic fact that was **not** obtained;
- the DSI side: `&mipi_dsi` port@1 -> `adv7535_from_dsim`, with `attach-bridge` (K:dts/imx8mn-evk.dtsi:421-431). The bridge sits behind J801, the "Mini-SAS MIPI-DSI connector for display"; the kit's "IMX-MIPI-HDMI Accessory Card, MIPI-DSI to HDMI adapter board" has a mini-SAS connector and an HDMI connector (QSG, "Get to know the i.MX 8M Nano EVK" and Table 1). Whether the card's HDMI receptacle is wired to the ADV7535's HPD or DDC lines directly is a schematic fact not read here.

## What the tree has and what it lacks for this board

The chain is put together by `driver/rust/src/soc/imx8mn/display.rs` (Cargo feature `imx8mn`): `prepare` powers and clocks the blocks and chooses the mode from the sink's EDID (`choose`, else 1920x1080@60; `prepare_forced` always takes that one), and `start_format` starts the scanout. C calls it through the `yd_imx8mn_display_*` functions of `driver/rust/include/yakogl_drivers.h`.

| block | in the tree | still missing |
|---|---|---|
| eLCDIF | `driver/rust/src/ip/elcdif.rs`: `Elcdif` (`reset`, `configure`, `set_framebuffer`, `enable`, `disable`, `flip`, `flip_done`, `status`), `Timing`, `Polarity`, `Format` | no interrupt: `flip_done` reads `CUR_BUF` and `NEXT_BUF`, and the caller polls it. The block has no stride register, so a buffer is the mode's size |
| MIPI DSI host | `driver/rust/src/ip/samsung_dsim.rs`: the `Variant` `IMX8MN` with `plan_for`, `attach_for`, `dphy_timing_for` and NXP's D-PHY table `NXP_LN14LPP_V1P2`, then `video_start`; `driver/rust/src/ip/samsung_dsim/mode_fit.rs`: `mode_fit::fit` (the chain's mode limits) and `IMX8MN_DSIM_REF_HZ` (12 MHz); `driver/rust/src/ip/dphy_timing.rs` (`compute`, for a rate with no row in a variant's table); `driver/rust/src/ip/dsi_flags.rs` (what the bridge asks of the link) | `PLLCTRL_1G`/`PLLCTRL1/2` are not written, as in NXP's driver (section (b)) |
| display block control | `driver/rust/src/soc/imx8mn/disp_clk.rs`: `bus_release` (bit 8) and `lcdif_release` (bits 4, 5); `driver/rust/src/soc/imx8mn/display.rs`: `dsim_release` (bits 0, 1 and `GPR_MIPI_RESET_DIV` bit 17) | the `LCDIF_ARCACHE_CTRL` hurry levels are not written |
| GPC power | `driver/rust/src/soc/imx8mn/display.rs`, module `gpc`: `DISPMIX`, `MIPI`, `power_up`, `is_up` (`driver/rust/src/soc/imx8mn/gpc.rs` is the GPU's domain, not these) | no power-down of the two domains, and no stop of the display chain as a whole |
| clocks | `driver/rust/src/soc/imx8mn/disp_clk.rs`: the roots `DISP_AXI`, `DISP_APB`, `DSI_CORE`, `DSI_PHY_REF`, `pixel_root` and `I2C2` (`set_root`), the gates CCGR93 and CCGR24 (`open_gate`), `enable_display_roots`, `enable_i2c2`; `driver/rust/src/soc/imx8mn/video_pll.rs`: `plan_pixel_clock`, `program`, `set_for_plan` for VIDEO_PLL1 | SYS_PLL1 and SYS_PLL2, sources of the AXI, APB and DSI core roots, are taken as the boot loader left them and not checked |
| ADV7535 | `driver/rust/src/ip/adv7535.rs`: `Bridge` (`init`, `wait_hpd`, `read_edid_block`, `start_nxp`), `Config::as_wired`, `sink_caps`, `DSI_MODE_FLAGS`; `driver/rust/src/ip/edid.rs`: `preferred`, the mode of the EDID. The Zephyr wrapper `driver/drivers/display/bridge_adv7535.c` is not used for this board | polled, no interrupt and no hot-plug handling: the mode is chosen once, in `prepare`. No audio, no CEC |
| I2C controller | `driver/rust/src/ip/imx_i2c.rs`: `ImxI2c`, a polled master (`init`, `write`, `write_read`, `recover`), and `Adv7535Bus` with `ADV7535_ADDRS`; the rate is `display::I2C_HZ` | the SCL pulses that free a bus whose SDA a target holds low (they need the pins as GPIO): `recover` only resets the controller |
| Zephyr side | `driver/zephyr/lib/board/imx8mn/`: `display_i2c2.dtsi` (the I2C2 pads), `display_imx8mn.c` (`imx8mn_display_map`, `imx8mn_display_env`), `screen_imx8mn.c` (`imx8mn_screen_show`, `imx8mn_screen_wait_vblank`: `board_show()` under `CONFIG_YAKOGL_BOARD_IMX8MN_SCREEN`, called from `driver/zephyr/lib/board/imx8mp/board_imx8mp.c`); the sample `driver/samples/imx8mn_display800/` | no Zephyr display device driver and no devicetree node for the eLCDIF or the DSIM. `board_show()` takes only a window of the mode's size with packed rows: nothing is scaled or copied |

## Facts for reading the code

What the code was left to take from the sections above, and where it does otherwise. Sections 4.7 to 4.9 and 5 of `docs/notes/imx8mn-display-800x800.md` say what the board showed and what is changed or left different from NXP's Linux.

- eLCDIF timing: `Elcdif::configure` writes `VDCTRL1` in lines and `VDCTRL2.HSYNC_PERIOD` in pixel clocks, sets both pulse-width units to lines (RM p.2880) and puts hsync + hback and vsync + vback in `VDCTRL3` (K:lcdif-common.c:511-513).
- eLCDIF polarity: `display::lcdif_timing` takes `DSIM_INPUT` for every mode, HS, VS and DE active low, so the three polarity bits of `VDCTRL0` are 0 (section (a)). The sink's sync polarity is the ADV7535's to make (800x800 note, 4.7).
- eLCDIF reset: `Elcdif::reset` releases `SFTRST` and `CLKGATE` and stops a block it finds running; it runs the manual's soft reset of section (a) only when `RUN` does not clear, following Linux's `mxsfb_reset_block` (the module text of `elcdif.rs`).
- Pixel clock: VIDEO_PLL1 is the parent of the pixel root. `mode_fit::fit` holds the root's 250 MHz maximum (`PIXEL_ROOT_MAX_HZ`) and asks for an exact rate through its own PLL search (`pixel_pll`); what is programmed is `video_pll::plan_pixel_clock`'s choice, and `start_format` warns when its rate is not the mode's.
- `PLLTMR`: the code does not write NXP's 0x8000 but `samsung_dsim::pll_timer`'s 3000 PFD periods at the fastest APB clock. It only times the PLL's stable flag and is left so (800x800 note, 5.3).
- DSIM bring-up order: `attach_for` sets the PLL, resets the block by software and then writes every register, as `samsung_dsim.rs` does for the 8MP. That has steps the 8MN's Table 13-27 does not (section (b)) and is not NXP's order; the data lanes stay in stop state until the eLCDIF runs (800x800 note, 5.3).
- DISPMIX: `gpc::power_up` calls `disp_clk::bus_release` between the handshake request and the wait for its acknowledge, not in the order of section (d), because the acknowledge does not come without the block control's bus clock (800x800 note, 4.9).
- ADV7535 polling: `wait_hpd` wants HPD high for `HPD_STABLE_MS` before the EDID is read, and the read is tried `EDID_TRIES` times (800x800 note, 4.7).
- ADV7535 addresses: main 0x3D, EDID 0x3F, packet 0x38 and CEC 0x3B (`Config::as_wired`, `ADV7535_ADDRS`; the CEC address in the 800x800 note, 5.3).
- ADV7535 link: four lanes for every mode (`display::DT_LANES`, `LaneRule::AsWired`) and sync pulses (`adv7535::DSI_MODE_FLAGS`), for the reasons of the 800x800 note, 4.7. The enable is `start_nxp`, NXP's, not the `start` that `adv7535.rs` ported from ST's tree (800x800 note, section 5).
- The code drives no enable or reset GPIO for the bridge (the env's `gpio_set` returns `-ENOTSUP`), and the cold start of the 800x800 note, 4.9, ran that way. That does not say how the adapter card wires an enable line or a rail.
- Everything stated "DT only" or "not obtained" above stays open until the EVK hardware guide and the adapter card's schematic are read; do not take pin or enable facts from this note beyond what is cited.
