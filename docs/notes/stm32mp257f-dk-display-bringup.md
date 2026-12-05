<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK display bring-up: Q7, and who sets the clocks, resets, RIF and supplies

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `548f960c`, `9d66f26f`, `f8917a01`, `104df653`, `af17c0c8aa2a`, `21176f74`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

Date 2026-11-12, base `1e4eefe8`. Plan #353, item display-study (roadmap
P8, `pre-study-stm32mp257f-dk.md:904`; issues #1281 and #7). A host study
from sources: **nothing here ran on the board, no code changed.** It answers
the pre-study's Q7 (`pre-study-stm32mp257f-dk.md:822`), lists every clock,
reset, supply, RIF entry and pin the path LTDC -> DSI -> ADV7535 -> HDMI
needs with who sets it before our image runs, what the image sets itself and
what it asks OP-TEE for, and proposes where the frame buffer goes.

Plan #349's display study, `docs/notes/stm32mp257f-dk-display.md` (on main
at `42dae4ba`, not in this note's base; cited **D349:**`line`), already
describes the register maps, the DSI PHY PLL search and the Linux order of
the chain. This note does not repeat those; it checks them against the trees
and adds what they leave open: the SCMI clock *enables* (not only the rates),
the HDMI 5 V supply, the I2C bus's clocks and pins, the LTDC's bus master,
the 720p numbers and the frame buffer. Where this note differs from D349 it
says so. #349's other DK note, the board-run record
`docs/notes/stm32mp257f-dk-bringup.md` (main `b5af4554`; cited **B349:**`line`),
carries the run order and the supply guide every board item of this path
follows; "Plan #349's notes: cross-check" cites it against this note.

## Sources, and how to read the citations

| Tag | Tree | Version |
| --- | --- | --- |
| **L** | ST Linux, `STMicroelectronics/linux` | tag `v6.6-stm32mp-r3.1` (commit `548f960c`), the kernel the board runs (6.6.129, pre-study table) |
| **M** | Linux mainline, `torvalds/linux` | `master` at `9d66f26f` (7.4-rc2), depth 1, fetched 2026-11-12 |
| **O** | ST OP-TEE, `STMicroelectronics/optee_os` | tag `4.0.0-stm32mp-r3.1` (commit `00635366`), the pre-study's tag |
| **U** | ST U-Boot, `STMicroelectronics/u-boot` | tag `v2023.10-stm32mp-r3.1` (commit `f8917a01`) |
| **T** | ST TF-A, `STMicroelectronics/arm-trusted-firmware` | tag `v2.10-stm32mp-r3.1` (commit `104df653`) |
| **P** | this repository | base `1e4eefe8` |
| **D349** | `docs/notes/stm32mp257f-dk-display.md` (#349's display study) | main `42dae4ba`; in this tree since that merge |
| **B349** | `docs/notes/stm32mp257f-dk-bringup.md` (#349's board-run record: the eight steps, the supply guide, its *not run yet* verdicts) | main `b5af4554`, unchanged since; its supply-sources study has no note of its own, and B349:271-273 says so |

All five trees are cloned (depth 1) under `$CONNECTED_DEPS_DIR/st-src/`
(`linux-r3.1`, `linux-mainline`, `st-optee-r3.1`, `u-boot-r3.1`,
`tfa-r3.1`). A citation is `tag:file:line`; DT files of L are under
`arch/arm64/boot/dts/st/`, of O under `core/arch/arm/dts/`. The GPL and BSD
trees are read for facts only; nothing is copied (pre-study, "What was
read"). **[D]** marks a fact that is derived (computed, or concluded from
several citations) and not stated by one source. The repository's own
`driver/docs/stm32mp257f-dk-display-allow.txt` was checked against those
trees in `57ffb670`: the RIFSC base 0x42080000 and the entry layout match
ST's dtsi and RIFSC driver; the DSI read list skips the offsets ST's tree
marks reserved; `DSI_WIER` / `DSI_WIFCR` rest on the convention "WIER enables
what a read may return, WIFCR clears the flagged cause" — no source read
spells it out [D]. The board's own OP-TEE,
TF-A and U-Boot binaries are not known to be exactly these tags (pre-study
table, rows *OP-TEE, TF-A* and *ST U-Boot*): every "left set by" below is
what the tag's code and configuration do, to be confirmed by the read-only
probe of item state-probe.

**Not read.** RM0457 (reference manual), UM3385 (user manual) and MB1605
(schematic). This pass tried again: RM0457's public URL answers, but the PDF
is larger than the fetch tool's 10 MiB limit and a plain download needs a
permission this run did not have; UM3385 downloaded (6.3 MB) but its text is
in CID-encoded fonts and no PDF text tool is installed on this host. So, as
in the pre-study (`:85-98`), **every register offset and bit below is the
drivers' and unconfirmed against the manual**, and the board-level facts
(supplies, pull-ups, the HPD wiring) are the device trees', not the
schematic's. A second pass for RM0457 on this farm failed the same way, so
open questions 1, 7, 8, 9 and 12 are answered from ST's Linux and OP-TEE
sources only, and **provisional**: they stand until the manuals are read.

## The chain on one page

```
 OP-TEE (SCMI)                        RCC (non-secure, guarded by the peripheral's RIFSC entry)
 FLEXGEN_27  PLL8 594/4 = 148.5 MHz -> RCC_LTDCCFGR 0x840 (gate b1, reset b0) -> ck_ker_ltdc
 FLEXGEN_28  PLL8 594/22 = 27 MHz  --> RCC_DSICFGR  0x844 (gate b1, reset b0, DSIPHYCKREFSEL b15 = FLEX28) -> DSI PHY ref
 FLEXGEN_12  PLL4 1200/12 = 100 MHz -> RCC_I2C2CFGR 0x7A8 (gate b1, reset b0) -> I2C2 kernel clock
 ICN_DISPLAY (critical, always on); GPIOB, GPIOF bus clocks (SCMI 90, 94)

 SYSCFG 0x44235000 DISPLAYCLKCR = 2 (ck_ker_ltdc) -> LTDC pixel clock

 DDR (RISAF4 region 9 or 10, CID0 r/w) --AXI, RIMU master--> LTDC 0x48010000 --RGB888 DPI--> DSI 0x48000000
                                                               SPI 158/159          4 lanes, non-burst sync pulses
                                                                                       |
 I2C2 0x40130000, PF2 SCL / PF0 SDA AF9, 400 kHz  --control--> ADV7535 0x3d (cec 0x3c, edid 0x3f, packet 0x38)
 PB6 reset (active low), PB4 interrupt (falling)                v1v8 = BUCK5, v3p3 = BUCK7 (SCMI 14, 16, always on)
                                                                  |  TMDS
                                                    HDMI type A, +5 V = LDO5 (SCMI voltage domain 21, NOT always on)
```

## Q7, answered from the sources

### The LTDC

- **Block.** `st,stm32mp25-ltdc` at 0x48010000, 0x400 bytes, GIC SPI 158 and
  159 level high, clocks `bus` (`CK_BUS_LTDC` 206) and `lcd` (`CK_KER_LTDC`
  339), reset `LTDC_R` (76), power domain `d1_pd`, RIFSC entries 80 (`cmn`),
  119 (`l1l2`), 120 (`l3`), 121 (`rot`) (L:`stm32mp251.dtsi:2150-2177`); on
  the MP255/257 two more clocks, `ref` (the SYSCFG pixel-clock mux) and
  `lvds` (L:`stm32mp255.dtsi:30-33`). Identity `LTDC_IDR` at 0, version
  0x40100 or 0x40101 (L:`drivers/gpu/drm/stm/ltdc.c:2552-2553`; M:`ltdc.c:56-57`
  the same two).
- **Layers.** The driver reads `LTDC_LCR` and clamps it to 1..4
  (L:`ltdc.c:2413-2415`); on this version layer *n* is at `n * 0x100`
  (D349:89-97), so the 0x400 window holds layers 1 to 3 [D]. Layers 1 and 2
  share RIFSC entry 119, layer 3 has 120; if 120 cannot be granted, Linux
  hides layer 3 and the CRC ("reserved for secure application",
  L:`ltdc.c:2445-2465`, `:2588-2589`). **Our image uses layer 1 only.**
- **CRC support.** For this hardware ST's driver sets `caps.crc` (L:`ltdc.c:2566`,
  the 0x40100/0x40101 branch) and clears it only when layer 3 is secure — for
  `st,stm32mp25-ltdc`, `if (is_layer_secured) ldev->caps.crc = false;`
  (L:`ltdc.c:2589-2590`; the flag is set at `:2460` when layer 3's RIF cannot
  be granted, declared `:2407`). `caps.crc` selects the CRTC's CRC-capable
  function table (L:`ltdc.c:2280-2282`, `:1548`). On the DK layer 3 is
  non-secure (row 1), so the CRC is reachable for the probe too: `GCR_CRCEN`
  (bit 19, L:`ltdc.c:142`), the computed value in `LTDC_CCRCR` (0x007C,
  `:89`, read per frame at `:1054`), the error flag `ISR_CRCIF` (bit 7,
  `:204`) with its enable `IER_CRCIE` (`:193`), and the driver skipping the
  first two frames (`CRC_SKIP_FRAMES` 2, `:274`, used at `:1017`). **What
  `CCRCR` computes is stated in none of the sources read** [D]; ltdc-crc-study
  fixed the probe's use as comparative: `CCRCR` stable across frames of one
  pattern and different when the pattern changes [D]. The algorithm waits for
  RM0457 (open question 12).
- **Formats.** `LxPFCR` codes on this version: 0 ARGB8888, 1 ABGR8888,
  2 RGBA8888, 3 BGRA8888, 4 RGB565, 5 BGR565, 6 RGB888, 7 none
  (L:`ltdc.c:318-326`); the rest through the flexible-format registers
  (D349:104-115). Test pattern and GPU buffer: ARGB8888, code 0, with
  constant alpha 255 [D].
- **Stride and alignment.** `LxCFBAR` = buffer address; `LxCFBLR` = pitch in
  bytes << 16 | (bytes per line + bus width / 8 - 1); `LxCFBLNR` = lines
  (L:`ltdc.c:1850-1870`). The pitch is a 16-bit field (D349:117-126). **No
  source read states an address or pitch alignment**; Linux's DMA pool on the
  DK aligns to 8 KiB (`alignment = <0x0 0x2000>`, L:`stm32mp257f-dk-resmem.dtsi:186-193`),
  which is an allocator choice, not a hardware rule. Proposal: base 4 KiB
  aligned, pitch a multiple of 64 bytes (both 1280 and 1920 ARGB8888 lines,
  5120 and 7680 bytes, already are) [D]. The bus width (`GC2R` bits 6:4,
  D349:121) is read at the board.
- **The secure layer.** The DK's tree reserves two `no-map` areas for it,
  8 MiB `ltdc-sec-layer@fe800000` and 16 MiB `ltdc-sec-rotation@ff000000`
  (L:`stm32mp257f-dk-resmem.dtsi:175-183`; O:`stm32mp257f-dk-ca35tdcid-resmem.dtsi:132-140`).
  On the plain DK variant both are RISAF4 regions 13 and 14, **non-secure**,
  read/write for CID0 and CID1 (O:`stm32mp257f-dk-ca35tdcid-rif.dtsi:988-994`,
  `:1001`), and nothing on the DK uses them: only the EV1 board points the
  LTDC's `rotation-memory` at the second (L:`stm32mp257f-ev1.dts:580`; the
  driver reads that property, L:`ltdc.c:2819-2820`). They are the areas a
  secured variant would make secure, so **our image does not place anything
  there** [D].
- **Timing registers** for 1280x720@60 (CTA-861 VIC 4: 74.25 MHz, H 1280 /
  1390 / 1430 / 1650, V 720 / 725 / 730 / 750, positive syncs,
  L:`drivers/gpu/drm/drm_edid.c:753-756`), with Linux's conversion
  (L:`ltdc.c:1183-1209`) [D]: `SSCR` 0x00270004, `BPCR` 0x01030018,
  `AWCR` 0x060302E8, `TWCR` 0x067102ED, `LIPCR` 745, `GCR` `HSPOL | VSPOL`
  (L:`ltdc.c:1214-1218`). For 1080p60 (VIC 16, 148.5 MHz, H 1920 / 2008 /
  2052 / 2200, V 1080 / 1084 / 1089 / 1125, L:`drm_edid.c:820-823`) the same
  formulas give `SSCR` 0x002B0004, `BPCR` 0x00BF0028, `AWCR` 0x083F0460,
  `TWCR` 0x08970464, `LIPCR` 1121 [D].

### The DSI host and its PHY

- **Block.** `st,stm32mp25-dsi` at 0x48000000, 0x800 bytes, clocks `pclk`
  (`CK_BUS_DSI` 205), `ref` (`CK_KER_DSIPHY` 289), `px_clk` (`CK_KER_LTDC`),
  reset `DSI_R` (77) named `apb`, RIFSC 81, `d1_pd`; it is also a clock
  provider (`#clock-cells = <0>`, its byte clock feeds the RCC,
  L:`stm32mp255.dtsi:116`, `:123-135`). Supplies `vdd` = `scmi_vddcore`
  (BUCK2) and `vdda18` = `scmi_v1v8` (BUCK5) (L:`stm32mp257f-dk.dts:328-331`;
  the driver enables both, L:`drivers/gpu/drm/stm/dw_mipi_dsi-stm.c:1296-1322`).
  Version register `DSI_VERSION` (0) upper 24 bits = 0x313431, "1.41"
  (L:`dw_mipi_dsi-stm.c:27-29`, `:1344-1352`).
- **Lanes: 4** (`adi,dsi-lanes = <4>`, L:`stm32mp257f-dk.dts:433`; the MP25
  variant allows 4, L:`dw_mipi_dsi-stm.c:1249-1253`), 80 to 2500 Mbit/s a
  lane (`:127-128`).
- **Video mode.** What the ADV7535 asks: RGB888, `VIDEO | VIDEO_SYNC_PULSE |
  NO_EOT_PACKET | VIDEO_HSE`, virtual channel 0 (L:`bridge/adv7511/adv7533.c:162-195`),
  so non-burst with sync pulses and no EoTp; the host sequence is the
  generic DesignWare core's (D349:229-242). The DesignWare core pulses the
  `apb` reset (assert, 10-20 us, deassert) only when the host is not already
  powered up (L:`bridge/synopsys/dw-mipi-dsi.c:1213-1238`).
- **PHY PLL.** Lane rate = 2 x PLL out; PLL out = ref x NDIV / (IDF x ODF),
  IDF 1-16, NDIV 64-625, ODF from the rate table, `CCF = (ref MHz - 17) x 4`
  (L:`dw_mipi_dsi-stm.c:109-112`, `:198-207`, `:273-397`; D349:213-227).
  With the 27 MHz reference OP-TEE sets (below) [D]:

| Mode | Lanes | Lane rate | PLL out | IDF | NDIV | ODF | rate row (`hsfreq`, `vco`, `prop`) | `delay_to_lp` vs hfp (`:1209-1221`) |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 720p60 | 4 | 445.5 Mbit/s | 222.75 MHz | 4 | 66 | 2 | 450 (0x16, 9, 0x0b) | HSTT(450): ceil((49+23)x4x8/2/24) = 48 <= 110: passes |
| 720p60 | 3 | 594 Mbit/s | 297 MHz | 3 | 66 | 2 | 600 (0x07, 9, 0x0b) | 46 <= 110 (D349:524) |
| 1080p60 | 4 | 891 Mbit/s | 445.5 MHz | 4 | 66 | 1 | 900 (0x29, 9, 0x0b) | 82 <= 88 (D349:519-523) |

  All three are exact (0 ppm against the 5 per mille the driver allows,
  `:1020-1021`, `:1170-1186`). `CCF` = 40.

  **The lane count at 720p is a difference between the trees.** ST's
  ADV7535 driver re-attaches the DSI device with 3 lanes when the pixel clock
  is at most 80 MHz (L:`adv7533.c:123-146`); mainline has no such fix-up and
  keeps the DT's lane count (M:`drivers/gpu/drm/bridge/adv7511/adv7533.c:99-110`,
  no `mode_fixup`). Both pass the DSI host's checks (table). The board runs
  ST's (3 lanes at 720p); the first try should therefore be 720p on 3 lanes
  (`CEC 0x1c = 3 << 4`, divider `CEC 0x16 = 4 << 3`, L:`adv7533.c:32`, `:42-43`,
  `:74`), and 4 lanes is the comparison (open question 4).
- **Mainline has no MP25 DSI.** M's `dw_mipi_dsi-stm.c` matches only
  `st,stm32-dsi` with 2 lanes (M:`drivers/gpu/drm/stm/dw_mipi_dsi-stm.c:594`,
  `:600`), and M's DK tree sends the LTDC to the LVDS bridge
  (M:`stm32mp257f-dk.dts:274-281`). So the DSI PHY 1.41 and its wrapper are
  documented only by ST's tree among the sources read [D].

### The ADV7535

- **Bus.** I2C2 (`st,stm32mp25-i2c` at 0x40130000, SPI 110, kernel clock
  `CK_KER_I2C2` 263, reset `I2C2_R` 43, RIFSC 42, analog filter,
  L:`stm32mp251.dtsi:935-951`), 400 kHz, SCL rise 108 ns and fall 12 ns
  (L:`stm32mp257f-dk.dts:395-402`), pins PF2 SCL and PF0 SDA, AF9, open
  drain, no bias (L:`stm32mp25-pinctrl.dtsi:276-284`). Shared with the camera
  at 0x1a and the touch controller at 0x41 (L:`stm32mp257f-dk.dts:407`, `:473-480`).
  Zephyr has no driver for this I2C on the A35 (plan, item ip-i2c).
- **Addresses.** `reg = <0x3d>, <0x3c>, <0x3f>, <0x38>`, names main, cec,
  edid, packet (L:`stm32mp257f-dk.dts:428-431`); the driver writes the
  ancillary addresses into the main map (`EDID_I2C_ADDR` 0x43 and the others,
  L:`adv7511.h:56-58`, `adv7511_drv.c:1282-1299`; D349:280-285). Chip
  revision register 0x00 (L:`adv7511.h:21`, read at L:`adv7511_drv.c:1265`);
  ST's U-Boot expects 0x14 there (U:`board/st/stm32mp2/stm32mp2.c:249-272`).
- **Supplies.** `avdd`, `dvdd`, `pvdd`, `a2vdd`, `v1p2` = `scmi_v1v8`;
  `v3p3` = `scmi_v3v3` (L:`stm32mp257f-dk.dts:439-444`; the names the driver
  asks for, L:`adv7511_drv.c:1007-1013`). These are **SCMI voltage domains**
  14 (`STPMIC2_BUCK5`, 1.8 V) and 16 (`STPMIC2_BUCK7`, 3.3 V)
  (L:`stm32mp257f-dk.dts:736-743`, `include/dt-bindings/regulator/st,stm32mp25-regulator.h:28`, `:30`),
  both `regulator-always-on` in OP-TEE's DK file (O:`stm32mp257f-dk.dts:169-173`,
  `:216-220`) and exported to the A35 agent (O:`stm32mp257f-dk.dts:446-454`).
  The connector's `hdmi-pwr-supply` is `scmi_v5v_hdmi`, domain 21
  (`STPMIC2_LDO5`, 5 V bypass) (L:`stm32mp257f-dk.dts:129-140`, `:752-755`;
  `st,stm32mp25-regulator.h:35`), which is **neither always-on nor boot-on**
  (O:`stm32mp257f-dk.dts:293-300`), exported to the agent
  (O:`:456-459`); OP-TEE's SCMI server marks it disabled for the agent at
  boot because only always-on and boot-on regulators start enabled
  (O:`core/lib/scmi-server/scmi_regulator_consumer.c:102-117`). D349 says
  the same ("not marked always-on or boot-on", D349:294-297). Checked
  further for this pass: the DT declares the rail in bypass mode
  (`st,regulator-bypass-microvolt = <5000000>`, O:`stm32mp257f-dk.dts:297`),
  but the bypass bit reaches the PMIC only when a driver sets the rail's
  voltage to the bypass level (written at O:`core/drivers/stm32mp_pmic2.c:208-211`,
  cleared otherwise `:222-224`) — with the domain off at boot, nothing
  writes it. Nothing in OP-TEE turns LDO5 on: `regulator_enable` is called
  only for boot-on regulators (O:`scmi_regulator_consumer.c:111-117`), the
  domain's initial state is a cached flag (`:149-153`; `default_enabled` fed
  from it, O:`core/lib/scmi-server/SCP-firmware/product/optee-stm32mp2/fw/config_all.c:915`),
  and the voltage `CONFIG_GET` answers from that cache, never from the PMIC
  (O:`core/lib/scmi-server/SCP-firmware/module/optee/voltd_regulator/src/mod_optee_voltd_regulator.c:71-75`,
  `:348`); only `CONFIG_SET` drives the PMIC (`:112-130`). So a `CONFIG_GET`
  on domain 21 is OP-TEE's bookkeeping: it reads OFF for as long as no
  agent's `CONFIG_SET` succeeded, whatever the PMIC output is, and LDO5's
  real state at hand-over stays open question 3. `st,pwrctrl-sel = <0>` and
  `st,pwrctrl-enable` (O:`stm32mp257f-dk.dts:298-299`) are among the
  properties written to the PMIC at its DT init (property table
  O:`core/drivers/stm32mp_pmic2.c:93-102`, applied `:455-470`); what the
  PWRCTRL line does for LDO5 is the STPMIC25 datasheet's, unread.
- **Reset and power-down.** `reset-gpios = <&gpiob 6 GPIO_ACTIVE_LOW>`
  (L:`stm32mp257f-dk.dts:438`). Linux's driver never drives it: the only GPIO
  it takes is an optional `pd` (L:`adv7511_drv.c:1248`), which the DK's node
  does not have. U-Boot pulses the reset line (1 ms asserted, 10 ms released,
  U:`stm32mp2.c:186-203`) only in its bridge detection, and that runs on the
  **EV1 only** (`board_stm32mp25x_eval_init`, U:`stm32mp2.c:292-327`,
  `:622-623`); the DK's init does panel detection alone (U:`:329-354`,
  `:625-626`). So **nothing in ST's chain ever drives PB6 on a DK** [D]; our
  image pulses it like U-Boot's EV1 code before the first access.
- **Interrupt and HPD.** `interrupts = <4 IRQ_TYPE_EDGE_FALLING>` on GPIOB,
  i.e. PB4 (L:`stm32mp257f-dk.dts:436-437`). For the ADV7535 Linux sets
  `POWER2.HPD_OVERRIDE` (0xd6 bit 6) on power-on, so the HPD pin is ignored
  (L:`adv7511_drv.c:352-364`, `adv7511.h:86`, `:172`); the plug state is
  `STATUS` 0x42 bit 6 (L:`adv7511.h:55`, `:155`) and the interrupt causes
  are `INT(0)` bit 7 HPD and bit 2 EDID ready (L:`adv7511.h:71`, `:105`,
  `:108`). Linux works without the interrupt line too, polling every 25 ms
  (L:`adv7511_drv.c:513-534`): **the first probe polls; PB4 is read only as a
  level** [D].
- **EDID.** With the chip powered (`POWER` 0x41 bit 6 cleared,
  L:`adv7511.h:54`, `:124`): if `DDC_STATUS` (0xc8) is not 2, write the
  segment to `EDID_SEGMENT` (0xc4) and wait for EDID ready (200 ms), then read
  256 bytes from the EDID map (0x3f) in four 64-byte reads, register offset 0
  (L:`adv7511_drv.c:536-592`, `adv7511.h:81-82`). A sink needs the +5 V on
  the connector to answer DDC [D], so LDO5 goes on first.
- **CEC clock.** A fixed 24 MHz oscillator on the board, `clk_ext_cec`
  (L:`stm32mp257f-dk.dts:51-55`, `:434-435`): nothing to set.
- **Register sequences** (fixed patches, timing generator, lane count, power
  on/off): L:`adv7533.c:10-25`, `:27-93`; D349:299-329. The DK does not set
  `adi,disable-timing-generator`, so the timing generator is used
  (L:`adv7533.c:212-213`).

### Backlight

None on the HDMI path: the ADV7535 drives TMDS and a monitor has its own.
The DK's only backlight is the LVDS panel's `pwm-backlight` (PWM3 channel 1,
panel enable PI4, L:`stm32mp257f-dk.dts:147-184`), not on this path and not
touched. D349:434-440 agrees.

### The mode

The first picture is **1280x720@60, CTA-861 VIC 4, 74.25 MHz** (numbers
above), as the plan asks; 1080p60 (VIC 16, 148.5 MHz) is the ADV7535's
ceiling (`mode->clock <= 148500`, lane rate <= 891 Mbit/s,
L:`adv7533.c:103-121`; mainline the same, M:`adv7511_drv.c:1444-1454`) and
the second step. EDID decides only after the first picture: the probe reads
and prints it, then uses VIC 4 unless the sink lists neither VIC 4 nor 16.

## Clocks, resets, supplies, RIF and pins: who sets what

"Left set by" is what ST's chain at the tags does before U-Boot's `go`
hands over at EL2 with caches off (`tools/board-stm32mp2.sh:37-40`,
pre-study `:475-484`). "Image" is a register our image writes itself;
"SCMI" is a request to OP-TEE's server, agent 1, channel 0, over the OP-TEE
pseudo-TA (O:`stm32mp25-st-scmi-cfg.dtsi:18-22`; pre-study section 4 for the
transport). SCMI message ids: clock 0x14 `RATE_SET` 0x5, `RATE_GET` 0x6,
`CONFIG_SET` 0x7 (O:`core/drivers/scmi-msg/clock.h:22-26`); voltage domain
0x17 `CONFIG_SET` 0x5, `CONFIG_GET` 0x6 (O:`core/drivers/scmi-msg/voltage_domain.h:20-27`),
config 0x7 = on and 0 = off in architectural mode
(O:`core/lib/scmi-server/SCP-firmware/module/scmi_voltage_domain/include/internal/scmi_voltage_domain.h:81-96`).

| # | Resource | Left set by TF-A / OP-TEE / U-Boot | Set by the image | Via SCMI (protocol, id, message) |
| --- | --- | --- | --- | --- |
| 1 | LTDC registers: RIFSC 80 `cmn`, 119 `l1l2`, 120 `l3`, 121 `rot` | OP-TEE: non-secure, non-privileged, unlocked, CID filter off (O:`stm32mp257f-dk-ca35tdcid-rif.dtsi:82-85`; ids O:`core/include/dt-bindings/soc/stm32mp25-rifsc.h:85`, `:118-120`) | nothing; read `RIFSC_RISC_SECCFGRx` (0x10 + 4 x (id / 32)) and `PERx_CIDCFGR` (0x100 + 8 x id) at RIFSC 0x42080000 to confirm (O:`core/drivers/firewall/stm32_rifsc.c:25-28`, `:84`; L:`stm32mp251.dtsi:434`) | none |
| 2 | DSI registers: RIFSC 81 `cmn`, 122 `trig`, 123 `rdfifo` | OP-TEE: same (O:`...-rif.dtsi:86-88`; ids O:`stm32mp25-rifsc.h:86`, `:121-122`) | nothing; read as row 1 | none |
| 3 | I2C2 registers: RIFSC 42 | OP-TEE: same (O:`...-rif.dtsi:50`; O:`stm32mp25-rifsc.h:51`) | nothing; read as row 1 | none |
| 4 | LTDC's DMA master (RIMU) | OP-TEE: RIMU 11, 12 and 13, the only masters without a peripheral pairing, are CID0, non-secure, privileged, CID from the master (`RIF_CIDSEL_M`) (O:`...-rif.dtsi:636-638`; pairing table O:`stm32_rifsc.c:146-211`). **Which RIMU is the LTDC is not named in any source read** (open question 1) | nothing | none |
| 5 | Frame-buffer memory (RISAF4) | OP-TEE: region 9 `linuxkernel1` 0x84000000-0xfa7fffff and region 10 `gpu_reserved` 0xfa800000-0xfe7fffff non-secure, read/write CID0 and CID1 (O:`...-rif.dtsi:980-986`, `:1001`; areas O:`stm32mp257f-dk-ca35tdcid-resmem.dtsi:122-129`) | place the buffer there (section "Frame buffer") | none |
| 6 | LTDC bus + kernel clock gate, `RCC_LTDCCFGR` (0x44200840) bit 1; reset bit 0 | U-Boot: its LTDC probe **does run** on a DK (paragraph below) and enables both clocks (U:`drivers/video/stm32/stm32_ltdc.c:897-921`; the gate write is `RCC_LTDCCFGR` bit 1, U:`drivers/clk/stm32/clk-stm32-core.c:186-220` for the gate of U:`drivers/clk/stm32/clk-stm32mp25.c:453`); it releases the LTDC reset only after a panel was found (`:1002-1008`), and on a DK every port fails its panel search, so `return ret` at (`:979-981`) leaves the gate on and the reset as the ROM left it (D349:409-432) | assert reset, gate on, release reset, read back (`set` asserts, L:`drivers/clk/stm32/clk-stm32mp25.c:550`, `:2329`; polarity D349:400-405). Guarded by RIFSC 80 (L:`clk-stm32mp25.c:2115`, `:2242`) | none |
| 7 | DSI gate `RCC_DSICFGR` (0x44200844) bit 1, reset bit 0; muxes `DSIBLSEL` bit 12, `DSIPHYCKREFSEL` bit 15 | OP-TEE boot: PHY ref = FLEXGEN_28, lane byte = DSI PHY (O:`stm32mp257f-dk-ca35tdcid-rcc.dtsi:105-106`); U-Boot: the DSI bridge probe, reached from the LTDC probe (U:`drivers/video/stm32/stm32_ltdc.c:771-772`), enables `pclk` (U:`drivers/video/stm32/stm32_dsi.c:991`) and releases the DSI reset (`:1010`) — and its rollback (`:1026-1030`) does not run when the panel search later fails at the LTDC; whether the supply requests the probe makes first (row 18's domains) succeed from U-Boot is one of the two sub-cases of the paragraph below, decided by the `RCC_DSICFGR` read | gate on, reset pulse; **keep the two mux bits** (L:`clk-stm32mp25.c:233-234`, `:491`, `:2330`); guarded by RIFSC 81 (`:2114`, `:2238-2239`) | none |
| 8 | Pixel-clock mux `SYSCFG_DISPLAYCLKCR` (0x44235000) = 2, `ck_ker_ltdc` | U-Boot writes 2 in its LTDC probe, before that probe's panel search fails (U:`stm32_ltdc.c:321-323`, `:887`; the probe runs — paragraph below) | write 2 and read back (L:`drivers/clk/stm32/clk-stm32mp25-syscfg.c:13-17`, `:56-63`; Linux picks `ck_ker_ltdc` for any non-LVDS encoder, L:`ltdc.c:1114-1130`) | none |
| 9 | `FLEXGEN_27`, the LTDC kernel clock's source | OP-TEE boot: cross-bar PLL8, divider 4: 148.5 MHz (O:`stm32mp257f-dk-ca35tdcid-rcc.dtsi:64`, `:189-196`; `rate / (findiv + 1)`, O:`core/drivers/clk/clk-stm32mp25.c:2987-3019`); the channel's cross-bar is enabled (`XBARxEN`, O:`clk-stm32mp25.c:2170-2181`) but the **output enable `FINDIVxEN` is not** (`:3178-3219`) and nothing in the chain is shown to set it on a DK (open question 2). TF-A sets no flexgen 12, 27, 28 and no PLL8 (T:`fdts/stm32mp257f-dk-ca35tdcid-rcc.dtsi`, by search) | nothing: the flexgen registers are RCC resource 27, secure, CID1 (O:`...-rif.dtsi:733`) | clock 0x14, id 27 (O:`core/include/dt-bindings/clock/stm32mp25-clks.h:427`): `CONFIG_SET` enable; for 720p `RATE_SET` 74 250 000 Hz (`ALLOW_SET_RATE`, O:`stm32mp25-st-scmi-cfg.dtsi:243-249`; 594 / 8 exactly, divider search O:`clk-stm32mp25.c:3025-3068`, set only the dividers, `:3140-3176`); `RATE_GET` back |
| 10 | `FLEXGEN_28`, the DSI PHY reference | OP-TEE boot: PLL8 / 22 = 27 MHz (O:`...-rcc.dtsi:65`); output enable as row 9 | nothing (RCC resource 28 secure, O:`...-rif.dtsi:734`) | clock 0x14, id 28 (O:`stm32mp25-clks.h:428`): `CONFIG_SET` enable, `RATE_GET`; no rate change allowed (O:`stm32mp25-st-scmi-cfg.dtsi:251-256`) |
| 11 | `ICN_DISPLAY`, the display interconnect | OP-TEE: critical in the ca35tdcid build, always on (O:`clk-stm32mp25.c:3554-3556`, `:3770`) | nothing | clock 0x14, id 3: `CONFIG_SET` enable is harmless; optional (O:`stm32mp25-st-scmi-cfg.dtsi:70-75`) |
| 12 | `ICN_APB4` (LTDC, DSI APB) and `ICN_APB1` (I2C2 APB) | dividers of `ck_icn_ls_mcu`, no gate (O:`clk-stm32mp25.c:3843`, `:3846`); OP-TEE: `DIV_APB1`, `DIV_APB4` = 0 (O:`...-rcc.dtsi:29-32`) | nothing | none needed |
| 13 | I2C2 kernel clock `FLEXGEN_12` (PLL4 1200 MHz / 12 = 100 MHz) | OP-TEE boot (O:`...-rcc.dtsi:49`, `:152-158`); output enable: U-Boot's touch-panel detection on the DK reads I2C2 (U:`stm32mp2.c:223-247`, `:336`; `CONFIG_SYS_I2C_STM32F7`, U:`configs/stm32mp25_defconfig:98-99`) — the bus probe writes row 14's gate and pulses the reset, so it is probably on [D] | nothing (RCC resource 12 secure, O:`...-rif.dtsi:718`) | clock 0x14, id 12 (O:`stm32mp25-clks.h:412`): `CONFIG_SET` enable; `RATE_GET` for the I2C timing |
| 14 | I2C2 gate `RCC_I2C2CFGR` (0x442007A8) bit 1, reset bit 0 | U-Boot: on — its I2C2 bus probe enables the gate and releases the reset (U:`drivers/i2c/stm32f7_i2c.c:899`, `:907`, `:909`), reached from its panel detection (U:`board/st/stm32mp2/stm32mp2.c:138`, called at `:238`); `go` runs no teardown (paragraph below) | gate on, reset pulse (L:`clk-stm32mp25.c:514`, `:1100-1136`, `:2296`; offset L:`drivers/clk/stm32/stm32mp25_rcc.h:405`); guarded by RIFSC 42 (`:2075`, `:2150`) | none |
| 15 | GPIOB, GPIOF bus clocks | U-Boot's pin control for I2C2 (GPIOF) and its LED/button GPIOs [D]; a probed GPIO bank enables its bus clock (U:`drivers/gpio/stm32_gpio.c:415`, `:419`), but whether the GPIOB or GPIOF banks were probed on a DK is not established — open question 6's board read decides | nothing (an SCMI clock, L:`stm32mp251.dtsi:2778`, `:2826`) | clock 0x14, ids 90 (GPIOB) and 94 (GPIOF) (O:`stm32mp25-clks.h:489`, `:493`; O:`stm32mp25-st-scmi-cfg.dtsi:641-646`, `:669-674`): `CONFIG_SET` enable |
| 16 | Pins PF0, PF2 (I2C2 SDA, SCL): pin RIF | OP-TEE: non-secure, unlocked (O:`...-rif.dtsi:429-433`) | mode AF, AF9, open drain, no pull (`MODER` 0x00, `OTYPER` 0x04, `PUPDR` 0x0c, `AFRL` 0x20, L:`drivers/pinctrl/stm32/pinctrl-stm32.c:41-50`); GPIOF at 0x44290000 (L:`stm32mp251.dtsi:2819-2829`) | none |
| 17 | PB6 (ADV7535 reset), PB4 (its interrupt): pin RIF | OP-TEE: non-secure (O:`...-rif.dtsi:347-364`, pins 4 and 6 at `:353`, `:355`); nothing drives PB6 on a DK (above) | PB6 output, push-pull, low 1 ms, high, wait 10 ms (as U:`stm32mp2.c:186-203`); PB4 input, read `IDR` (0x10); GPIOB at 0x44250000 (L:`stm32mp251.dtsi:2771-2781`) | none |
| 18 | ADV7535 1.8 V (`BUCK5`) and 3.3 V (`BUCK7`); DSI `vdda18` (`BUCK5`), `vdd` (`BUCK2`, vddcore) | OP-TEE: always on (O:`stm32mp257f-dk.dts:106-110`, `:169-173`, `:216-220`) | nothing | voltage 0x17, ids 14, 16, 11: `CONFIG_GET` reads OP-TEE's flag — ON for these always-on domains, whatever the PMIC output is ("The ADV7535"); no set needed |
| 19 | HDMI +5 V, `LDO5` | not always on, not boot on (O:`stm32mp257f-dk.dts:293-300`); its hardware state at hand-over is the PMIC's (open question 3) | nothing | voltage 0x17, id 21: `CONFIG_GET`, then `CONFIG_SET` 0x7, `CONFIG_GET` back — the `CONFIG_GET`s read OP-TEE's flag (OFF until some `CONFIG_SET` succeeded), only `CONFIG_SET` drives the PMIC ("The ADV7535") |
| 20 | Power domain `d1_pd` (LTDC, DSI, I2C2) | the generic `st,stm32mp-pm-domain` (L:`stm32mp251.dtsi:189-193`); no SCMI domain behind it | nothing [D] | none |
| 21 | Display interconnect QoS `SYSCFG_ICNLTDCBWLCR` (SYSCFG + 0x202C) | TF-A leaves it at its reset value; its write is commented out (T:`plat/st/stm32mp2/stm32mp2_syscfg.c:112`, `:545-561`) | nothing | none |

**U-Boot's run on a DK, checked line by line (corrects uboot-ltdc-study).**
The study handed in (issue #1281) that ST's U-Boot on a DK binds no LTDC,
DSI, LVDS or I2C2 driver, writes none of `RCC_LTDCCFGR`, `RCC_DSICFGR`,
`RCC_I2C2CFGR` and `SYSCFG DISPLAYCLKCR`, and that rows 6, 7, 8, 14 are
therefore TF-A's or OP-TEE's. Checked against the r3.1 tag this premise does
not hold; the verified chain:

- **Bound, then probed.** `dm_init_and_scan(false)` binds every driver
  without probing (U:`common/board_r.c:247`); the init sequence then calls
  `stdio_add_devices` (U:`common/board_r.c:725` → U:`common/stdio.c:314`),
  which — when the console is not in the environment, and
  `CONFIG_SYS_CONSOLE_IS_IN_ENV` has no Kconfig entry in this tag and no
  line in `stm32mp25_defconfig` [D] — probes **every video device**
  (U:`common/stdio.c:343-364`, loop at `:356-364`), printing
  `"Failed to probe video device"` for one that fails (`:362`): a DK boot
  log should carry that line naming the LTDC, readable by the state probe's
  capture [D]. Video and both bridge drivers are in the defconfig
  (U:`configs/stm32mp25_defconfig:168-178`).
- **The LTDC probe on a DK.** It first asks for the RIFSC grants of row 1
  (U:`stm32_ltdc.c:844-869`), writes `DISPLAYCLKCR = 2` — "Set default
  pixel clock to enable register access" (`:887`, constants `:321-323`) —
  enables the bus and lcd clocks (`:904`, `:917`), and only then reads
  `LTDC_IDR` (`:923`), accepting 0x40100/0x40101 (`:942-946`). It walks the
  LTDC ports, "first for the DSI node and then for the LVDS" (comment
  `:952-960`, loop `:969-977`); each attempt probes the bridge device
  (`stm32_ltdc_display_init`, `:771-772`) and searches a panel behind it
  (`:780`); a DK has no panel under either bridge, so the last port's error
  returns at `:979-981`. Unreached after it: the panel timings,
  `clk_set_rate`, the LTDC reset (`:1002-1008`), the bridge-dependent
  `DISPLAYCLKCR` rewrites (`:1013-1018`), the backlight (`:1067`) — and
  nothing already written is unwound. The gate stays on, `DISPLAYCLKCR`
  stays 2, the LTDC reset stays as the ROM left it.
- **The DSI bridge was probed before that failure**, from the DSI port
  attempt: it requests its supplies `vdd` and `vdda18`
  (U:`drivers/video/stm32/stm32_dsi.c:958`, `:971` — the SCMI regulators
  `scmi_vddcore`/`scmi_v1v8` of U-Boot's DK file,
  U:`arch/arm/dts/stm32mp257f-dk.dts:329-330`, domains 11 and 14) and
  enables them (`:966`, `:979`). Two sub-cases, not decidable from the
  sources: if a supply request errors on the board, the probe unwinds
  (`:1026-1030`: clock off, supplies off) and `RCC_DSICFGR` is left as
  OP-TEE's boot left it; if they pass, `pclk` is enabled (`:991`; the gate
  of U:`drivers/clk/stm32/clk-stm32mp25.c:454`, `:595`) and the DSI reset
  released (`:1010`), the version read passes at 1.41 (`:1013-1023`) — and
  the probe returns `0` (`:1025`), so the panel failure afterwards is the
  LTDC's and does not roll the DSI back. The board read of `RCC_DSICFGR`
  (open question 6) decides which happened.
- **I2C2 was probed too**: the panel detection's `i2c_read`
  (U:`board/st/stm32mp2/stm32mp2.c:138`, called at `:238`) obtains the bus
  device, whose probe enables the I2C2 bus clock and pulses its reset
  (U:`drivers/i2c/stm32f7_i2c.c:899`, `:907`, `:909`).
- **`go` runs no teardown — that is why these writes stand.** `do_go_exec`
  (U:`cmd/boot.c:18`, called at `:41`) goes straight to the boot payload;
  the driver-model teardown (`dm_remove_devices_flags`,
  U:`drivers/core/root.c:225`, which frees drivers flagged
  `DM_FLAG_OS_PREPARE`, U:`include/dm/device.h:59-63`, `:109` — a flag the
  LTDC driver carries, U:`stm32_ltdc.c:1121`, and the GPIO driver too,
  U:`drivers/gpio/stm32_gpio.c:463`) is called only from
  `announce_and_cleanup` (U:`arch/arm/lib/bootm.c:54`, `:77`, `:80`), the
  Linux bootm path. This image is handed over with `go`
  (`tools/board-stm32mp2.sh:37-40`), so none of the enables is removed
  before our image runs.

So rows 6, 7, 8, 13, 14 above name U-Boot as the setter: the four registers
are written by U-Boot proper on a DK, and the study's "no driver bound, so
TF-A/OP-TEE left them" does not survive the check. What the study gets right
is the last point — no teardown at `go` — and it is the reason the writes
stand. What stays open to the board, read by
`tools/probes/stm32mp257f_dk/mp2_display_state` (open question 6): which DSI
sub-case happened, the absolute flexgen rates and output enables OP-TEE left
(open question 2), and which GPIO bank gates were touched (row 15).

What changes against D349: D349 says "1080p60 needs no SCMI clock request
at all" (D349:362). The *rate* needs none, but OP-TEE's flexgen boot
configuration does not set the output enable (row 9), and OP-TEE's SCMI
server starts every exported clock as disabled for the agent ("Default OFF
for RIF issues", O:`core/lib/scmi-server/scmi_clock_consumer.c:275-280`;
`SCMI_CLOCK_DEFAULT_ENABLED` is parsed and masked, O:`:210-215`, but never
acted on in this file). So **the image enables FLEXGEN_27, FLEXGEN_28,
FLEXGEN_12, GPIOB and GPIOF through SCMI `CONFIG_SET` in every case**, and
sets the 74.25 MHz rate for 720p. OP-TEE never turns an unused clock off
(`clk_disable_unused` is behind `CFG_STM32_CLK_DISABLE_UNUSED`,
O:`core/drivers/clk/clk-stm32-core.c:708-716`, which no makefile in the tag
sets), so a clock U-Boot enabled stays on, which the state probe will show.

**The non-secure side cannot set these clocks directly.** The flexgen
dividers are RCC resources 0 to 63, all secure and CID1 on this variant
(O:`...-rif.dtsi:706-769`), and OP-TEE's `set_rate` returns success without
writing when it has no access (O:`clk-stm32mp25.c:3150-3151`). A flexgen
divider that does not settle makes OP-TEE `panic()` (`:3155-3173`): every
SCMI clock request is logged before it is sent, as the GPU's are
(`driver/rust/src/soc/stm32mp2/power.rs:24-31`).

**Our SCMI codec has no voltage-domain protocol yet.** `firmware::scmi`
defines base, power, performance, clock and reset (0x10, 0x11, 0x13, 0x14,
0x16; `driver/rust/src/firmware/scmi.rs:16-20`), not 0x17. Rows 18 and 19
need it (item soc-display). And the SCMI transport from our image has not
run on the board in this tree (`tools/probes/stm32mp257f_dk/mp2_gpu/README.md:93`,
"Not yet run on the board"; the open session question is pre-study Q3).

**SCMI request rules (delivered by scmi-session-study).** Our image is agent
1 on channel 0 of the OP-TEE pseudo-TA (O:`stm32mp25-st-scmi-cfg.dtsi:18-22`);
its transport is still unproven (paragraph above) and the SCMI group of
`tools/probes/stm32mp257f_dk/mp2_display_state` is the run that records it.
The rules, and the server behaviour that makes each one a rule:

- **Enable with `CONFIG_SET`, then verify the resource, never the reply
  alone.** The server's state for a clock or voltage domain is its own
  cached flag, answered from the cache: clocks through
  `ctx->enabled` (O:`core/lib/scmi-server/SCP-firmware/module/optee/clock/src/mod_optee_clock.c:110-163`,
  initial value `:426`), voltages likewise (O:`.../voltd_regulator/src/mod_optee_voltd_regulator.c:71-75`,
  `:348` — "The ADV7535" above), and exported clocks start disabled for the
  agent whatever runs in hardware ("Default OFF for RIF issues",
  O:`core/lib/scmi-server/scmi_clock_consumer.c:275-280`, cited above).
  So each `CONFIG_SET` is followed by `CLOCK_ATTRIBUTES`/`RATE_GET` and,
  for what the display depends on, by the RCC read-backs of open question
  2 and 6 — an SCMI success is intent, not state [D].
- **`RATE_SET` only on 27.** Of the display clocks only FLEXGEN_27's export
  carries `SCMI_CLOCK_ALLOW_SET_RATE` (O:`stm32mp25-st-scmi-cfg.dtsi:243-249`);
  FLEXGEN_12 and FLEXGEN_28 are exported with `SCMI_CLOCK_DEFAULT_ENABLED`
  only (`:134-139`, `:251-256`) — the server refuses rate changes on them,
  and neither rate is ours to change.
- **Never `CONFIG_SET` disable** [D]. Disabling FLEXGEN_12 stops I2C2's
  kernel clock that the ADV7535 bus runs on; disabling 27 or 28 stops the
  picture and the PHY reference; the server would carry the order out
  (O:`mod_optee_clock.c:110-125`) — the restraint is ours, not the
  server's.

## The LTDC pixel clock on the MP25

The LTDC's pixel clock is the SYSCFG mux `clk_pix_ltdc`, `DISPLAYCLKCR`
bits 1:0 at SYSCFG + 0x5000: 0 = `txbyteclk` (the DSI PHY's byte clock), 1 =
`clk_pix_lvds` (the LVDS PHY's), 2 = `ck_ker_ltdc` (L:`clk-stm32mp25-syscfg.c:13-17`,
`:56-63`). For a DSI sink both Linux and U-Boot select **2**, the RCC path
(L:`ltdc.c:1122-1130`; U:`stm32_ltdc.c:887`, `:1013-1021`), not the DSI's
byte clock. `ck_ker_ltdc` is the gate of `RCC_LTDCCFGR` on `FLEXGEN_27`
(L:`clk-stm32mp25.c:897-907`; O:`clk-stm32mp25.c:4171`), and `FLEXGEN_27`
is PLL8 (594 MHz, `cfg = <297 5 1 4>` from the 40 MHz HSE,
O:`stm32mp257f-dk-ca35tdcid-rcc.dtsi:7`, `:189-196`) divided by
`findiv + 1` (and a pre-divider 1, 2, 4 or 1024). Linux sets the rate on the
mux, which passes it to `FLEXGEN_27` (`CLK_SET_RATE_PARENT`,
L:`clk-stm32mp25-syscfg.c:56-59`, `ltdc.c:1132`), and for the non-secure side
that is SCMI `CLOCK_RATE_SET` on clock 27, the one display clock with
`ALLOW_SET_RATE` (row 9). Exact rates from PLL8 [D]: 148.5 (/4), 99 (/6),
74.25 (/8), 59.4 (/10) MHz. The DSI's PHY reference is separate:
`CK_KER_DSIPHY`, `FLEXGEN_28` (27 MHz) or the HSE (40 MHz) by
`DSIPHYCKREFSEL` (L:`clk-stm32mp25.c:166-175`; D349:191-211).

## Frame buffer placement

Our image is linked at 0xa0000000 and owns 256 MiB as `zephyr,sram`
(`driver/boards/st/stm32mp257f_dk/stm32mp257f_dk_stm32mp257fxx_a35.dts:22-24`,
`:44-53`); the GPU's 64 MiB carveout is `no-map` at 0xfa800000 (`:55-68`).

**Proposal.**

1. **The test pattern (mp2_display): a new `no-map` reserved area at
   0xb0000000, 32 MiB**, directly above `zephyr,sram` (0xa0000000 +
   256 MiB), declared in the probe's own overlay, not in the board file
   (which plan #349 owns). It is inside System RAM and RISAF4 region 9,
   non-secure and read/write for CID0 and CID1 (row 5), so the LTDC master
   reaches it if it carries CID0 or CID1 (row 4). It holds two 1080p ARGB8888
   buffers (2 x 8 294 400 bytes) or four 720p ones [D]. Nothing of ST's chain
   uses it after `go`: U-Boot's load addresses are below 0x90500000 and U-Boot
   relocates to the top of usable RAM (board file `:13-24`); TF-A and OP-TEE
   live below 0x84000000 (pre-study `:623-628`). The image maps it
   non-cacheable (or write-combine), like the GPU carveout (pre-study
   `:638-641`), so the CPU's pattern needs no cache clean before the LTDC
   reads it; if it is mapped cacheable instead, clean to the point of
   coherency before the reload.
2. **The GPU-rendered frame (item gpu-scanout): scan out the render target
   where the GPU wrote it, inside the carveout** (RISAF4 region 10, the same
   CID0 and CID1 access, row 5), by pointing `L1CFBAR` at it: no copy. The
   carveout is below 4 GiB, so the LTDC's 32-bit `CFBAR` reaches it [D].
   Alignment: as above (4 KiB base, 64-byte pitch); the Vivante side's own
   resolve alignment is the stricter one and comes from item gpu-scanout.
3. **Not** the two LTDC secure-layer areas at 0xfe800000 and 0xff000000
   (see "The secure layer"), not inside `zephyr,sram` (the image's own heap
   and stacks; also cacheable).

### GPU buffer format (from scanout-format-study)

The linear target `gc_triangle` resolves is the PE's `X8R8G8B8`:
`VIVS_PE_COLOR_FORMAT_FORMAT(PE_FORMAT_X8R8G8B8)` with the four-component
mask and `OVERWRITE` (P:`driver/src/vivante/gc_draw.c:476-479`), named
`B8G8R8X8_UNORM` in the driver's own words (P:`driver/src/vivante/gc_draw.h:28`);
the format table vendored in this tree equates `PIPE_FORMAT_XRGB8888_UNORM`
with `PIPE_FORMAT_B8G8R8X8_UNORM` (P:`driver/src/v3d/generated/util/format/u_format_gen.h:616`).
In memory the byte order is B, G, R, X, so a little-endian A35 reads one
pixel as the word `0x00RRGGBB` [D]. The LTDC takes it unchanged through its
format code 0 (ARGB8888 with constant alpha — the "Formats" bullet and
L:`ltdc.c:318-326`): no byte or word swap on the scan-out side [D]. The
buffer is mode-shaped: `OUT_W x OUT_H` at
`OUT_PITCH = ROUND_UP(OUT_W * 4, 64)` (P:`driver/samples/zephyr/gc_triangle/src/main.c:266`,
asserted `:272-276`), 4096-byte aligned by `gc_render_alloc` when
`CONFIG_GC_TRIANGLE_LINEAR_OUT_ADDR` is 0 (`:297`), and the run prints its
physical address (`gc_triangle: linear: ... phys 0x...`, `:347-349`). That
`phys` is what `L1CFBAR` takes, unchanged: a DDR address inside the carveout,
below 4 GiB (item 2 above). Its cache rules are item (3) of "Cache
maintenance" below — the LTDC scans GPU-written memory needing no maintenance
of its own.

## Framebuffer memory and bus-master access

Why it matters: the LTDC (and later the GPU) reads and writes DDR as a bus
master. A master passes two gates, the RIF master configuration in RIFSC
(RIMU: security, privilege and CID it presents) and the DDR firewall RISAF4
(regions that name the CIDs allowed to read and to write). A region that does
not grant the master's CID fails the access with no error at the LTDC; the
screen stays black. Citations as in "Sources" (O = ST OP-TEE `core/`, T = ST
TF-A). ST's Linux and U-Boot trees were **not** re-read for this section (the
sparse checkouts of this pass were refused); the L and U facts reused here
are the ones cited above. RM0457's RIMU and RISAF chapters are unread, so the
RIMU-to-master mapping of the LTDC is **not** in any source (item 1).

### 1. RIMU settings (who the LTDC and the GPU are on the bus)

- **Fields.** OP-TEE writes one `RIFSC_RIMC_ATTRx` per `st,rimu` entry at
  RIFSC + 0xC10 + 4 x n: bit 2 `CIDSEL` (0 = the CID comes from the master's
  peripheral entry, "RISUP", 1 = from the RIMU's own `MCID`), bits 6:4
  `MCID`, bit 8 `MSEC`, bit 9 `MPRIV` (O:`drivers/firewall/stm32_rifsc.c:30-31`,
  `:102-107`, `:618-632`; DT macro O:`include/dt-bindings/soc/stm32mp25-rifsc.h:151-172`,
  `RIF_CIDSEL_P` = config from RISUP, `RIF_CIDSEL_M` = config from RIMU).
- **GPU = RIMU 9**, paired with the GPU's RISUP entry
  (O:`stm32_rifsc.c:183-186`, pair table `:146-211`). The DK file programs
  it `RIF_UNUSED` CID, **non-secure, privileged, `CIDSEL_P`** (inherit)
  (O:`dts/stm32mp257f-dk-ca35tdcid-rif.dtsi:634`). Its RISUP entry (RIFSC 79)
  is non-secure, non-privileged, unlocked, **CID filter off**
  (`RIF_CFDIS`, `:81`). With the filter off OP-TEE's own check treats the
  inherited CID as CID0 ("inheritance mode with CID0", O:`stm32_rifsc.c:596-612`;
  that check runs only with `st,errata-ahbrisab`, which no DK file sets), so
  the GPU reaches RISAF4 as **CID0, non-secure** [D].
- **LTDC = not named.** RIMU 11, 12, 13 are the only entries without a
  RISUP pairing (`risup_id = 0`, O:`stm32_rifsc.c:191-202`); the DK file sets
  all three to **CID0, non-secure, privileged, `CIDSEL_M`** (O:`...-rif.dtsi:636-638`).
  The LTDC has three RIFSC entries `l1l2`, `l3`, `rot` (RIFSC 119 to 121,
  O:`...-rif.dtsi:83-85`) and no pairing of its own, so the three
  unpaired RIMUs are the likely LTDC masters [D, unconfirmed]. All three
  present CID0 and non-secure; nothing in TF-A touches a display RIMU (TF-A
  programs only RIMU 4, USB3DR, and only for USB boot: T:`plat/st/stm32mp2/bl2_plat_setup.c:612-625`,
  `stm32mp2_def.h:745-749`). RIMU 0 (CID1, non-secure, privileged, `CIDSEL_M`,
  `...-rif.dtsi:625`) has no peripheral either and may be a different master
  (open question: board item 1 below).
- **What the image must do.** Nothing: the RIFSC grants of the DK file are
  already the ones that let CID0 masters through; our image runs at EL2
  non-secure and cannot write RIMU anyway (RIFSC RIMC is secure-written by
  OP-TEE at its boot). The image only reads them back.

### 2. RISAF4 on the DK's DDR

- **Instance.** RISAF4 at 0x420D0000 (T:`stm32mp2_def.h:699`;
  O:`dts/stm32mp251.dtsi:748-754`), covers `st,mem-map` 0x80000000 + 4 GiB
  (`:752`), the whole 4 GiB DDR of the DK (O:`dts/stm32mp257f-dk.dts:35-37`).
  Region n sits at RISAF4 + 0x40 + 0x40 x n: `CFGR` (+0, `BREN` bit 0,
  `SEC` bit 8, `ENC` bit 15, `PRIVC` bits 23:16), `STARTR` (+4) and `ENDR`
  (+8) as offsets from 0x80000000, `CIDCFGR` (+0xC, read CIDs bits 7:0, write
  CIDs bits 23:16) (O:`drivers/firewall/stm32_risaf.c:66-79`, `:98-128`,
  `:540-551`). A CID `c` may read when bit `c` of `CIDCFGR[7:0]` is set, and
  write when bit `16 + c` is set (`:125-128`).
- **Regions of the DK (O:`...-rif.dtsi:905-1001`, areas O:`...-resmem.dtsi`).**

  | Region | Area (resmem) | Range | Sec | Read CIDs | Write CIDs | Note |
  | --- | --- | --- | --- | --- | --- | --- |
  | 1 | `tfm_code` (`:82`) | 0x80000000, 1 MiB | S | 2 | 2 | enc. (`:949`) |
  | 2 | `cm33_cube_fw` | 0x80100000, 8 MiB | NS | 0,1,2 | 0,1,2 | (`:953`) |
  | 3 | `tfm_data` | 0x80900000, 1 MiB | S | 2 | 2 | (`:957`) |
  | 4 | `cm33_cube_data` | 0x80a00000, 8 MiB | NS | 0,1,2 | 0,1,2 | (`:961`) |
  | 5 | `ipc_shmem` (`:102`) | 0x81200000, 1 MiB | NS | 0,1,2 | 0,1,2 | (`:965`) |
  | 6 | `spare1` (`:107`) | 0x81300000, 0xcc0000 | NS | 0,1,2 | 0,1,2 | (`:969`) |
  | 7 | `bl31_context` (`:112`) | 0x81fc0000, 256 KiB | S | 0,1 | 0,1 | enc. (`:973`) |
  | 8 | `op_tee` (`:117`) | 0x82000000, 32 MiB | S | 0,1 | 0,1 | enc. (`:977`) |
  | 9 | `linuxkernel1` (`:122`) | **0x84000000, 0x76800000 (to 0xfa7fffff)** | **NS** | **0,1** | **0,1** | (`:981`) |
  | 10 | `gpu_reserved` (`:127`) | **0xfa800000, 64 MiB (to 0xfe7fffff)** | **NS** | **0,1** | **0,1** | (`:985`) |
  | 13 | `ltdc_sec_layer` (`:132`) | 0xfe800000, 8 MiB | **NS** | 0,1 | 0,1 | (`:989`) |
  | 14 | `ltdc_sec_rotation` (`:137`) | 0xff000000, 16 MiB | **NS** | 0,1 | 0,1 | (`:993`) |
  | 15 | `linuxkernel2` (`:142`) | 0x100000000, 2 GiB | NS | 0,1 | 0,1 | (`:997`) |

  The `PRIVC` list is `RIF_UNUSED` (0) for every non-secure region, so
  non-privileged and privileged accesses both pass (O:`stm32mp25-risaf.h:62-69`,
  the `cid_priv_list` argument). The region table is applied by
  `&risaf4 { memory-region = ... }` (O:`...-rif.dtsi:1000-1001`). The areas are
  contiguous from 0x80000000 to 0xffffffff and 0x100000000 to 0x17fffffff,
  so no part of the DDR is left to the reset default [D]; the RISAF's
  behaviour for an address outside every enabled region is RM0457's and is
  not asserted here.
- **Consequence.** A master with **CID0 or CID1, non-secure**, reads and
  writes everything from 0x84000000 up (regions 9, 10, 13, 14, 15). CID2 (the
  M33) is not allowed there. The GPU is CID0 (item 1) and the LTDC, if it is
  RIMU 11 to 13, is CID0: both pass. If the LTDC's CID were anything but 0
  or 1 (for example if RIMU 11-13 are not its masters and the board resets
  them to a different CID), it fails at every address of the table; the
  state probe's RIMC read (board item 1) decides.
- The area below 0x84000000 is OP-TEE's and the M33's (regions 1 to 8), CID2,
  secure or encrypted: **never** a framebuffer. Internal RAM (RISAB 3/4/5)
  is not considered: TF-A and OP-TEE keep BL31 and the SCMI buffers there
  (O:`...-resmem.dtsi:12-45`), and the RISAB errata forbids CID0 masters on
  RISAB 3/4/5 once CID filtering is on there (O:`stm32_rifsc.c:546-552`).

### 3. The two LTDC secure-layer areas at 0xfe800000

- **What they are.** 8 MiB `ltdc-sec-layer@fe800000` and 16 MiB
  `ltdc-sec-rotation@ff000000`, `no-map`, directly above the GPU carveout
  and the last 24 MiB below 4 GiB (O:`...-resmem.dtsi:132-140`; the same in
  ST's Linux tree, `stm32mp257f-dk-resmem.dtsi:175-183`, from the section
  "The secure layer" above). RISAF4 regions 13 and 14 (table above).
- **On this DK variant they are not secure.** OP-TEE's DK file marks both
  `RIF_NSEC`, CID0 and CID1 read/write (O:`...-rif.dtsi:989`, `:993`), so a
  non-secure CID0 master would pass. The reasons the framebuffer still stays
  out [D]: (a) they are the areas ST's configuration reserves for a
  *secured* LTDC layer 3 and a rotation buffer; Linux hides layer 3
  as "reserved for secure application" when RIFSC 120 is not granted
  (section "The LTDC", L:`ltdc.c:2445-2465`), and on any other variant of
  OP-TEE's DT (secure or CID-filtered) regions 13 and 14 become secure or
  CID-limited, so an image that uses them works only on this DK file;
  (b) the EV1 board points the LTDC's `rotation-memory` at the second area
  (L:`stm32mp257f-ev1.dts:580`), so the area is owned by a driver feature
  we do not use but ST's tree would, and a later Linux boot of the same
  board assumes it is free; (c) they are only 24 MiB and are the top of the
  map, where U-Boot relocates (board file `:13-24`), while the region 9
  range above is large and free. None of these is a hardware measurement.

### 4. Where the image lives and the proposed framebuffer

| Range | What | Source |
| --- | --- | --- |
| 0x84000000 - 0x9fffffff | System RAM, U-Boot's load addresses (kernel 0x84000000/0x8a000000, FDT 0x90000000, ramdisk 0x90400000) | `driver/boards/st/stm32mp257f_dk/stm32mp257f_dk_stm32mp257fxx_a35.dts:10-24`, `:36-41` |
| 0xa0000000 - 0xaFFFFFFF | **our image**, `zephyr,sram`, 256 MiB, link and load address | board `.dts:22-24`, `:44-47`; `tools/board-stm32mp2.sh:189-190`, `:449-456` (image footprint is rejected above `LOAD_END` 0xb0000000) |
| 0xb0000000 - 0xfa7fffff | free System RAM (RISAF4 region 9) | this section |
| 0xfa800000 - 0xfe7fffff | GPU carveout, `no-map` (region 10) | board `.dts:55-68` |
| 0xfe800000 - 0xffffffff | LTDC secure-layer areas (regions 13, 14), not used | above |

**Proposal.**

- **LTDC test pattern and display buffers:** base **0xb0000000**, 32 MiB
  reserved, declared `no-map` in the probe's own overlay (not the board file).
  It is directly past `LOAD_END`, so the load script can never overlap it,
  inside region 9 (CID0/1, non-secure, read/write), clear of U-Boot's low
  load addresses and of its relocation at the top of RAM (board file `:13-24`),
  and below 4 GiB, so the LTDC's 32-bit `CFBAR` reaches it [D].
  - 1280x720 XRGB8888: pitch 5120 B, 3 686 400 B (0x384000) per frame:
    frame 0 at 0xb0000000, frame 1 at 0xb0400000.
  - 1920x1080 XRGB8888: pitch 7680 B, 8 294 400 B (0x7E9000) per frame:
    frame 0 at 0xb0000000, frame 1 at 0xb0800000 (8 MiB steps; each fits
    with 94 208 B to spare).
  - Base is 4 KiB aligned and each pitch a multiple of 64 B, the stricter of
    the two alignments the repository already asserts for the GPU side
    (`driver/samples/zephyr/gc_triangle/src/main.c:272-276`); the LTDC's own
    requirement is not in any source read (RM0457).
- **GPU-rendered frame (gc_triangle's target):** leave it in the carveout
  (region 10, same access) and point `L1CFBAR` at the address
  gc_triangle prints (`gc_triangle: linear: ... phys 0x...`,
  `gc_triangle/src/main.c:38`), as `CONFIG_GC_TRIANGLE_LINEAR_OUT_ADDR` = 0
  does; or, to keep the LTDC's pitch fixed, set that option to 0xb0000000 (it
  imports a 64-byte aligned, below-4-GiB, non-secure address, and
  `CONFIG_GC_TRIANGLE_LINEAR_OUT_PITCH` must be a multiple of 64; Kconfig
  `:57-66`). Both ranges are readable and writable for the GPU and the
  LTDC by the table. The carveout is the better choice: the GPU driver already
  maps it, and an address in it must lie past what the pool hands out
  (Kconfig `:64-66`).
- **Not** inside `zephyr,sram` (cacheable, the heap), not 0xfe800000 and up.

**Cache maintenance.** The LTDC and the GPU are not cache-coherent with the
A35 in any source read (pre-study Q14, "Coherence is in no tree",
`docs/notes/pre-study-stm32mp257f-dk.md:640-641`). So:
(1) Map the framebuffer **non-cacheable** (`K_MEM_CACHE_NONE`, as every other
device or carveout mapping of this image, e.g. `gpu_vivante_gc_rust.c:231`,
`tools/probes/stm32mp257f_dk/mp2_gpu/src/main.c:88`): the CPU then writes
straight to DDR, a `dsb sy` before the LTDC is enabled or the address
register reloaded is the only barrier needed. (2) If it is mapped cacheable
(the default for RAM under `zephyr,sram`), the CPU must clean the written
range to the point of coherency (`sys_cache_data_flush_range`, `dc cvac` +
`dsb sy`) before the reload, and must not write the buffer again while the
LTDC scans it without repeating that. (3) After the GPU writes a frame the
LTDC needs no maintenance (it reads DDR), but the CPU must **invalidate**
(`dc ivac`, `sys_cache_data_invd_range`) before it reads the GPU's frame, as
gc_triangle does (`gc_render_cache_flush`, `main.c:313`). (4) No stale dirty
line may exist for the buffer before the first LTDC read: U-Boot hands over
with caches off (`tools/board-stm32mp2.sh:37-40`), so nothing of ours is dirty
at entry; the first frame written non-cacheable never is.

### 5. What only the board can confirm (registers state-probe reads)

All read-only, from EL2 non-secure; any read that bus-errors is itself the
answer (the entry is secure to us).

| # | Read | Answer |
| --- | --- | --- |
| 1 | `RIFSC_RIMC_ATTRn` = RIFSC 0x42080000 + 0xC10 + 4n, for n = 0, 9, 11, 12, 13 (and all 16) | `CIDSEL` bit 2, `MCID` bits 6:4, `MSEC` bit 8, `MPRIV` bit 9. Expected: n = 9 `CIDSEL` 0, MSEC 0; n = 11 to 13 `CIDSEL` 1, MCID 0, MSEC 0, MPRIV 1 (the DK file). Which of 11 to 13 is the LTDC: the one whose value changes when the LTDC reads (compare before and after the first frame), or RM0457 |
| 2 | `RIFSC_RIMC_CR` (RIFSC + 0xC00) | `GLOCK` bit 0, `TDCID` bits 6:4 (O:`stm32_rifsc.c:30`, `:73-74`) |
| 3 | `PERx_CIDCFGR` = RIFSC + 0x100 + 8x for x = 79 (GPU), 80, 119, 120, 121 (LTDC) | `CFEN` 0 expected, so inherited CID = 0 |
| 4 | `RISAF4_REGn_CFGR/STARTR/ENDR/CIDCFGR` = 0x420D0000 + 0x40 + 0x40 n + {0, 4, 8, 0xC} for n = 9, 10, 13, 14, 15 (and 1 to 8) | `BREN`, `SEC` 0 for the non-secure ones; start/end as the table (offset from 0x80000000); `CIDCFGR` 0x00030003 (read 0,1; write 0,1). A bus error means RISAF4's register page is secure to us (then only SCMI/OP-TEE can say) |
| 5 | `RISAF4_SR` (+0x04), `_IASR` (+0x08), `_IAESR0/1` (+0x20, +0x28), `_IADDR0/1` (+0x24, +0x2C) | after the first LTDC frame: an illegal-access record names the failing address and CID (O:`stm32_risaf.c:26-32`) |
| 6 | `LTDC_L1CFBAR` / `_CFBLR` / `_CFBLNR` readback, `LTDC_CDSR`, and the LTDC's FIFO underrun interrupt flag | the buffer address landed; a DMA that is denied shows as an underrun or a constant colour [D] |
| 7 | `GPU` (RIFSC 79) entry and the first GPU write | gc_triangle's `phys` readback verifies the GPU side; the same RISAF4 record (item 5) names a denied GPU write |
| 8 | the image's own loader: `md.l 0xb0000000` from U-Boot (non-secure, CID0 read) | reads back what a CPU write left; shows the region is real DDR and not a fault |

## Open questions for the board

Each is a question with what answers it; the state probe (item state-probe)
answers most of them by reading, before anything is written.

1. **Which RIMU entry is the LTDC's master, and its CID.** The DK file sets
   RIMU 11 to 13 to CID0, non-secure, master-chosen CID (row 4) and names
   none of them; the LTDC has three RIF-guarded parts (`l1l2`, `l3`, `rot`),
   which fits three masters but is an inference [D]. RM0457's RIMU table;
   on the board, `RIFSC_RIMC_ATTRx` (RIFSC + 0xC10 + 4 x n,
   O:`stm32_rifsc.c:30-31`, fields `:102-107`). If the LTDC is CID0 or CID1,
   both proposed buffers pass RISAF4. D349's open question 2 is the same.
2. **Are FLEXGEN_27, 28 and 12 running at hand-over?** Read `FINDIVxCFGR`
   (RCC + 0x1224 + 4 x n, bit `FINDIVxEN`, L:`stm32mp25_rcc.h:601`) for
   n = 12, 27, 28, and the SCMI `CLOCK_ATTRIBUTES` and `RATE_GET` replies.
   The plan above enables them regardless.
3. **Is LDO5 on at hand-over, and what does `st,pwrctrl-sel = <0>` with
   `st,pwrctrl-enable` mean for it** (O:`stm32mp257f-dk.dts:298-299`; the
   PMIC's PWRCTRL handling, O:`core/drivers/stpmic2.c:509-529`)? SCMI
   voltage `CONFIG_GET` on domain 21 answers the first half; the STPMIC25
   datasheet the second.
4. **720p on 3 or 4 lanes.** ST's driver drops to 3 lanes below 80 MHz
   (L:`adv7533.c:123-146`), mainline keeps 4. Whether the ADV7535 locks on 4
   lanes at 445.5 Mbit/s is a board test (try 3 first, then 4).
5. **The ADV7535's state with PB6 never driven.** Does 0x3d answer before our
   reset pulse (the pad's reset state and the board's pull, MB1605)? The
   probe reads 0x00 once before and once after the pulse.
6. **What U-Boot left of the LTDC.** Closed at the sources: ST's U-Boot
   probes the LTDC, the DSI bridge and the LVDS bridge on a DK and I2C2 in
   its panel detection, and writes `DISPLAYCLKCR` = 2 and the LTDC gate
   before its panel search fails (paragraph "U-Boot's run on a DK"). Open to
   the board, read by `tools/probes/stm32mp257f_dk/mp2_display_state`:
   `RCC_LTDCCFGR`, `RCC_DSICFGR` (which DSI sub-case happened — supplies via
   SCMI or not), `RCC_I2C2CFGR`, `DISPLAYCLKCR`, `LTDC_IDR` (only if the gate
   is on), the RIFSC entries of rows 1 to 3, the GPIO bank gates of row 15,
   and the `RATE_GET`/`CLOCK_ATTRIBUTES` answers naming the absolute flexgen
   values (open question 2). D349's open question 4.
7. **Can the non-secure side write SYSCFG + 0x5000?** Linux does (through a
   syscon regmap), so yes on this variant [D]; RM0457 says which SYSCFG
   registers are secure-only. Read it back after the write.
8. **The LTDC's bus width, and which IRQ line carries which flags.**
   `GC2R` bits 6:4 at the board; RM0457 for the IRQ split (D349:158-164).
9. **Frame buffer alignment.** No source states one (above). RM0457's LTDC
   chapter.
10. **The SCMI session from a non-Linux agent** (pre-study Q3, `:818`): the
    display needs it for rows 9 to 19. The GPU's first board run answers it.
11. **I2C2's timing.** The kernel clock is 100 MHz [D, row 13]; `TIMINGR` for
    400 kHz with 108 ns rise and 12 ns fall is computed by item ip-i2c from
    the I2C chapter of RM0457 or ST's driver (`drivers/i2c/busses/i2c-stm32f7.c`);
    a scope or a first transfer confirms it. The camera (0x1a) and touch
    controller (0x41) on the same bus are left alone.
12. **RM0457, UM3385, MB1605.** Unread (see "Sources"); every offset and bit
    above waits for RM0457, the supplies and the HPD wiring for MB1605.

## Plan #349's notes: cross-check

Plan #349 has merged. Its two DK notes are committed: `docs/notes/stm32mp257f-dk-display.md` (main `42dae4ba`; the **D349** of "Sources", now in this tree) and `docs/notes/stm32mp257f-dk-bringup.md` (main `b5af4554`; **B349**), the board-run record the DK's board items follow — its eight steps (B349:26-43) run the return trial and the GPU path before this one, and it hands P8 to the two display notes (B349:329-332). Both notes read the same ST tags, so a confirmation below is a second pair of eyes on the same citations, not a re-derivation. #349's supply-sources study produced no note of its own: its findings live in B349's supply section, and B349:271-273 itself warns that the study's report is not in the tree.

**Confirmations.**

- **The display path.** B349:329-332 names P8 as LTDC → DSI → ADV7535 → HDMI; D349's chain and register tables (D349:30-45, D349:56-72) match "The chain on one page" block for block — LTDC 0x48010000 with SPI 158/159, DSI 0x48000000 on four lanes, I2C2 0x40130000 with PF2 SCL / PF0 SDA AF9, PB6 reset, PB4 interrupt, the ADV7535 maps 0x3d / 0x3c / 0x3f / 0x38. The LVDS finding is the same in both (ST's board file enables the bridge, U-Boot unbinds it without a panel; D349:546-551, here in "Corrections").
- **The HDMI connector.** D349:43-44 and D349:293-297: type A connector, +5 V from `LDO5` (`v5v_hdmi`), not marked always-on or boot-on in OP-TEE's DK file — row 19 and "The ADV7535" hold the same; this note adds the SCMI domain id 21 and the server-side "starts disabled for the agent". Both leave the same two questions to the board (D349:505-507 against open question 3): `LDO5`'s state at hand-over, and the connector's pull-up wiring, which waits for MB1605 in both notes. This note's [D] that a sink needs +5 V on the connector to answer DDC meets no opposite claim in D349.
- **The ADV7535's supplies.** D349:293-295 (1.8 V from `BUCK5` for `avdd`, `dvdd`, `pvdd`, `a2vdd`, `v1p2`; 3.3 V from `BUCK7` for `v3p3`) is the same device-tree reading as row 18; D349:453-455 ("Rails": the BUCKs are on because the board is already running — "check, do not assume") is the caution row 18's `CONFIG_GET` implements.
- **Hand-over.** The runner starts our image with `go` after `dcache off; icache off` (B349:59-60); the `mp2-handover:` readings of #349's steps 1-4 (B349:64-83) will print EL2 with MMU and caches off — the premise of item (4) in "Cache maintenance": nothing of ours dirty at entry.
- **U-Boot's residue.** D349:407-432 reaches this note's conclusion for row 6: on a DK with no panel the LTDC probe fails and nothing lights up. This note's pass sharpens it from *may* to *does* (paragraph "U-Boot's run on a DK", open question 6): the probe runs, the gate and `DISPLAYCLKCR` = 2 are written, and the DSI bridge and I2C2 are probed as a side effect. Both notes ask the board to read `RCC_LTDCCFGR`, `RCC_DSICFGR` and `DISPLAYCLKCR` first; the reads are now confirmation of a traced chain, not discovery.

**Extensions.**

- **The board's own supply — the rule this note lacked.** This note covers the rails at PMIC level; the board-level supply is B349's: the DK's only supply is its USB-C cable (B349:262-263, pre-study `:783-785`), a brown-out can reboot or stall mid-run and reads like a hardware fault, and the discriminator is the new boot's BL2 `Reset reason:` line, which the runner's capture already holds (B349:264-282; the supply-sources study's report is not in the tree, B349:271-273, so neither note quotes the line's exact text). A power-on-class reset, or no BL2 lines at all, names a supply loss (B349:282). The order B349:284-289 gives — the cable and the supply **before** any register-level theory, before blaming SCMI, the GIC or the GPU — is what every board row below reads first; the plan states the same for this path.
- **The SCMI session is answered upstream of this path.** B349:130-136: `mp2_gpu`'s run is the first session from our image to the SCMI pseudo-TA; whether OP-TEE accepts a non-Linux client's `TEE_LOGIN_REE_KERNEL` is open there, "ACCESS_DENIED here is a finding, not a fault", and every request is logged before it is sent — the same rule rows 9 and 10 cite. #349 runs that step before any display board item (B349:26-33), so open question 10 has an answer on file before this path sends its clock and voltage requests. scmi-session-study has since delivered: its rules are recorded in this note under "SCMI request rules"; the transport itself remains unproven until `mp2_display_state`'s SCMI group (or the GPU's next run) records it.
- **Coherence, and a 720p-shaped buffer.** B349:221-227: `gc_triangle`'s run also exercises the carveout at 0xfa800000 with the CPU reading back GPU-written memory — pre-study Q14, the question "Cache maintenance" says no source answers — and `CONFIG_GC_TRIANGLE_LINEAR_OUT` resolves a 1280x720 linear scan-out-shaped buffer, named there as groundwork for this display step. Both land on "Frame buffer placement": the maintenance rules and the 720p sizes.
- **The scan-out buffer's home.** D349:393-398 concludes that any normal DDR the A35 can write is the scan-out buffer, the carveout included, *if* the LTDC master passes the RISAF filter as the GPU master does (D349's open question 2, the same as open question 1 here). "Frame buffer placement" and "Framebuffer memory and bus-master access" narrow that: 0xb0000000 for the test pattern, the carveout for the GPU's frame, the LTDC secure-layer areas out. No conflict; the narrowing is this note's.

**Contradictions, explicit.**

1. **The safe first mode.** D349:272-273: "the safe first mode is 1080p60, 4 lanes, which needs no lane change" — 720p moved to 3 lanes by ST's own fix-up (D349:269-271), 1080p60 sitting exactly on the bridge's 148.5 MHz ceiling (D349:265-267), and D349's open question 11 again says "First run: fixed 1080p60" (D349:534-536). This note, following the plan's 1280x720, runs 720p first — 3 lanes as the board's own ST driver does, 4 lanes as the comparison ("The lane count at 720p is a difference between the trees", open question 4). **The two notes recommend opposite first runs.** Both recommendations are [D]; no source decides. The lane question stays open question 4, and what the farm's HDMI capture accepts (item kvm-mode-study) may decide which picture can be judged at all. Recorded as a disagreement, not resolved here.
2. **SCMI at 1080p60.** D349:362: "1080p60 needs no SCMI clock request at all". This note's rows 9 to 10 and "What changes against D349": the *rate* needs none, the *enables* (FLEXGEN_27, FLEXGEN_28, FLEXGEN_12, GPIOB, GPIOF) go through SCMI `CONFIG_SET` in every case. Flagged against D349 when this section was written; it stands. scmi-session-study has delivered its rules ("SCMI request rules"); whether our image's agent may switch these on at all still waits for a recorded session — B349:130-133 is the run that first tests the transport.

## Board scan-out record (board-display2, 2026-11-23)

Second DK display session, run with `tools/board-stm32mp2.sh` only (build
23514c2f, Zephyr af17c0c8aa2a, both images built with the READMEs' west lines
for `stm32mp257f_dk/stm32mp257fxx/a35`). The shape is
`driver/docs/imx8mp-display-cold.md`'s "Board plan": the runs in order, what
each read back, then the picture. **Neither probe reached its result line;
no picture was scanned out, and no colour bars or GPU frame were seen on the
HDMI capture.** No `PASS` is claimed.

How it ran. The console is a farm device this host reaches only through its
MCP server; the runner has no local device or bridge for `BOARD_UART`, so
each run was the runner's blind run (`MP2_NO_CONSOLE=1`, `MP2_HOLD_S=30`)
with the console captured over MCP during the run and handed to the runner's
own `judge <rundir> <console-file>` verb afterwards (`console=external` in the
verdict). The runner's `hold: result seen at` line needs the runner's own
console, so it was not printed; it would not have helped here, because
neither image printed a result line. The runner's `install` (undo printed
first) added the hook before the runs and its `uninstall` removed it after
them. Nothing else on the board was written.

| commit | image | runner | verdict lines | observation | stock boot files |
| --- | --- | --- | --- | --- | --- |
| 23514c2f | `mp2_display` (sha256 f2b3d48d…, 115096 bytes) | `MP2_HOLD_S=30 MP2_NO_CONSOLE=1 tools/board-stm32mp2.sh run build/zephyr-werror/mp2_display/zephyr/zephyr.bin <rec> mp2_display`, then `judge` (record `20261123-0545-mp2_display-f2b3d48d`) | `board-stm32mp2.sh stm32mp257f-dk mp2_display rc=0 verdict=returned boot=uboot-sd blind boot_verdict=no_console result=none back_after=44s`; judged: `board-stm32mp2.sh stm32mp257f-dk mp2_display rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=none back_after=44s console=external` | no result line, no `crc:` line: the image stops at `ERROR: CONFIG_MAX_XLAT_TABLES is too small` right after `display_power: up`, before `*** Booting Zephyr OS ***`; `mp2: fatal error 4`, `mp2: fatal error: PSCI SYSTEM_RESET at 2065 ms` | staged image removed (read back); `stock boot files: unchanged since install` |
| 23514c2f | `mp2_gpu_scanout` (sha256 76ada5a3…, 160152 bytes) | the same call with `mp2_gpu_scanout` (record `20261123-0547-mp2_gpu_scanout-76ada5a3`) | `board-stm32mp2.sh stm32mp257f-dk mp2_gpu_scanout rc=0 verdict=returned boot=uboot-sd blind boot_verdict=no_console result=none back_after=60s`; judged: `board-stm32mp2.sh stm32mp257f-dk mp2_gpu_scanout rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=none back_after=60s console=external` | see "GPU buffer scan-out" below: a CPU exception after `I: adv7535: chip revision 0x14`; no `ltdc`, `crc:` or result line | staged image removed (read back); `stock boot files: unchanged since install`; after `uninstall`: `unhooked: no preboot of ours, no yako_* variable, bootcmd 'run bootcmd_stm32mp' (not written), /boot/yakogl removed` |

What the runs read back, in order (both images, the same board layer):

1. U-Boot's one-shot: `yakogl-mp2: hook`, `once=...`, `cleared`, `go
   0xa0000000`; the layer's `MP2:B console up`, the hand-over at EL2, the
   OP-TEE watchdog armed (32 s).
2. RIF: RIFSC ids 80, 119, 81, 42, 120 to 123 all `sec 0 priv 0 cidcfgr 0`
   (`Ok`); RIMU 11 to 13 `0x00000204` (`cidsel 1 mcid 0 msec 0 mpriv 1`);
   summary `rif refused 0x0, rimc 0x00000204 0x00000204 0x00000204, fb region
   0 verdict 7`. In `mp2_gpu_scanout`'s later check: `fb 0xb0000000 +
   0x800000: risaf4 region 9`, `region 9 verdict 0 rc 0`.
3. SCMI through OP-TEE (every frame logged): clocks 90 and 94 (GPIOB, GPIOF)
   on at 200 MHz, 12 (I2C2) at 100 MHz, 28 (DSI PHY reference) at 27 MHz, 27
   (LTDC) at 148.5 MHz; `hdmi 5v 0 -> 7`, `supplies 0x7`. The SCMI transport
   from our image works for the display's clocks and the HDMI 5 V.
4. RCC: `i2c2cfgr`, `dsicfgr`, `ltdccfgr` all `0x00000006 -> 0x00000006`;
   `rcc dsicfgr: PHY reference is not FLEXGEN_28 (kept as found)`; SYSCFG
   `displayclkcr 0x00000002`.
5. Pins and bridge reset: `gpiob moder 0xffffdcff gpiof moder 0xffffffea afrl
   0x000009a9`, `adv7535 reset pulsed on PB6; pb4 0`, `display_power: up`.
6. `mp2_display` stops here (the xlat tables, above). `mp2_gpu_scanout` goes
   on: GPU identity `GC8000 rev 0x6205 product 0x80003 customer 0x15 eco 0`,
   milestone 1 complete at 800 MHz, `mp2_gpu_scanout: build 23514c2f, hold 60
   s`, I2C2 at 400 kHz (`TIMINGR 0x00c0727f`), and the ADV7535 answers on
   I2C (`chip revision 0x14`) before the exception.

The picture. The KVM (`resource:<dk-hdmi-kvm>`, 1920x1080) answered
throughout. Both images reset within 3 s of starting, before any LTDC
enable, so there was no hold to capture; the screenshot taken after the runs
shows ST's Weston launcher (OpenSTLinux demo grid), the board's own Linux
display, not a probe picture. Judged for the record:
`colorbars: FAIL: partial: 2 of 8 bars (white black)` and `triangle: FAIL:
missing vertex colour: red, blue`, as expected for that screen.

Supply. Neither failure looks like a hardware fault: both are software
exceptions with a register dump, the board came back to Linux on its own in
44 s and 60 s, and the `hdmi 5v` and SCMI clock requests were answered.

## Board scan-out record (board-display3, 2026-11-23)

Third DK display session, the rerun after vivante-st-selector's fixes
(368e7875: main stack 16 KiB under the display path, `mp2_display` 64 xlat
tables, `CONFIG_STACK_SENTINEL` in both probes). Run with
`tools/board-stm32mp2.sh` only, both images built at 368e7875 with the
READMEs' west lines for `stm32mp257f_dk/stm32mp257fxx/a35` (Zephyr
af17c0c8aa2a; `.config`: `MAIN_STACK_SIZE=16384` in both, `MAX_XLAT_TABLES`
64 and 256, `STACK_SENTINEL=y`). Same procedure as board-display2: blind runs
(`MP2_NO_CONSOLE=1`, `MP2_HOLD_S=30`), the console captured over the console
resource's MCP server and handed to the runner's `judge` verb (an excerpt
with the logged OP-TEE/SCMI frames left out, marked as such in the file),
`install` (undo printed first) before the runs and `uninstall` after them.

**Both fixes held, and both probes now fail at the same, later step: the
whole chain comes up (LTDC enabled with its reload taken, DSI host and PHY
up, ADV7535 started) and then no LTDC line interrupt arrives within the
first-frame wait: `FAIL: frame -116` (-ETIMEDOUT), the chain is taken down
again, and no picture reaches the HDMI capture.** No `PASS` is claimed.

| commit | image | runner | verdict lines | observation | stock boot files |
| --- | --- | --- | --- | --- | --- |
| 368e7875 | `mp2_display` (sha256 ad3f957130d941c1…, 119192 bytes) | `MP2_HOLD_S=30 MP2_NO_CONSOLE=1 tools/board-stm32mp2.sh run build/zephyr-werror/mp2_display/zephyr/zephyr.bin <rec> mp2_display`, then `judge` (record `20261123-1905-mp2_display-ad3f9571`) | `board-stm32mp2.sh stm32mp257f-dk mp2_display rc=0 verdict=returned boot=uboot-sd blind boot_verdict=no_console result=none back_after=208s`; judged: `board-stm32mp2.sh stm32mp257f-dk mp2_display rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=fail:mp2_display back_after=208s console=external` | reaches `*** Booting Zephyr OS ***` and `main()`; HPD 1, EDID read (CEA extension), 1920x1080@60 chosen; `mp2_display: FAIL: frame -116`; no `crc:` or `hold:` line; `mp2: lifetime over: PSCI SYSTEM_RESET at 150000 ms` | staged image removed by the run |
| 368e7875 | `mp2_gpu_scanout` (sha256 e26261858e6aadec…, 160152 bytes) | the same call with `mp2_gpu_scanout` (record `20261123-1910-mp2_gpu_scanout-e2626185`) | `board-stm32mp2.sh stm32mp257f-dk mp2_gpu_scanout rc=0 verdict=returned boot=uboot-sd blind boot_verdict=no_console result=none back_after=191s`; judged: `board-stm32mp2.sh stm32mp257f-dk mp2_gpu_scanout rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=fail:mp2_gpu_scanout back_after=191s console=external` | past HPD/EDID to the `mode` line; the GPU renders the 1080p triangle and its linear copy (`linear: PASS ... 0 failing checks`); LTDC, DSI and ADV7535 report up, then `E: chain step 12 failed (-116)`, `mp2_gpu_scanout: FAIL: frame -116`; same lifetime reset | `status` before `uninstall`: `stock boot files: unchanged since install`; `uninstall`: `stock boot files: unchanged since install`, `unhooked: no preboot of ours, no yako_* variable, bootcmd 'run bootcmd_stm32mp' (not written), /boot/yakogl removed. Nothing was rebooted.` |

What the runs read back, in order:

1. U-Boot's one-shot as before (`yakogl-mp2: hook`, `once=...`, `cleared`,
   `go 0xa0000000`), the layer's `MP2:B console up`, hand-over at EL2,
   the OP-TEE watchdog armed (32 s, petted to 150 s).
2. RIF, SCMI, RCC, pins and the bridge reset exactly as in board-display2
   (clocks 90, 94 at 200 MHz, 12 at 100 MHz, 28 at 27 MHz, 27 at 148.5 MHz;
   `hdmi 5v 0 -> 7, supplies 0x7`; `rcc dsicfgr: PHY reference is not
   FLEXGEN_28 (kept as found)`; `syscfg displayclkcr 0x00000002`;
   `display_power: up`). No `CONFIG_MAX_XLAT_TABLES` error, no exception, no
   `Stack sentinel` or `fatal error 2` line in either image: the
   vivante-st-selector diagnosis (xlat tables; main stack overrunning the
   idle stack) is confirmed by the absence of both failures.
3. `mp2_display` (console):

   ```
   *** Booting Zephyr OS build af17c0c8aa2a ***
   mp2_display: build 368e7875, hold 60 s
   display_power: fb 0xb0000000 + 0x800000: risaf4 region 9
   display_power: fb 0xb0000000 + 0x800000: region 9 verdict 0 rc 0
   mp2_display: bars: equal to the crate's
   mp2_display: chain step frame err -116, hpd 1, edid 1 (header 00 ff, ext 1), choice 0
   mp2_display: mode 1920x1080 148500000 Hz h 88/44/148 v 4/5/36 flags 0x0, hdmi vic 16
   mp2_display: ltdc hwver 0x040101 bus 8 layers 3 on 0, pitch 7680, fb 0xb0000000, clock 148500000 Hz
   mp2_display: dsi on 0 lanes 4 lane 891000 kbit/s (timings 891 Mbit/s) pll idf 4 ndiv 66 odf 1, hline 1650, failed step 0 errno 0
   mp2_display: adv7535 rev 0x14 hpd 1 started 0
   mp2_display: FAIL: frame -116
   mp2: lifetime over: PSCI SYSTEM_RESET at 150000 ms
   ```

   The failure is inside `display_get_capabilities()` (the chain owner
   brings the chain up there), so the `on 0` / `started 0` fields are the
   state after `ltdc_chain_down()`; `mp2_gpu_scanout`'s driver log (item 4)
   shows each stage did come up first.
4. `mp2_gpu_scanout` (console, the GPU's lines shortened):

   ```
   I: adv7535: chip revision 0x14
   I: mode 1920x1080 148500000 Hz (choice 0, hpd 1, edid 1), hdmi vic 16
   mp2_gpu_scanout: mode 1920x1080, buffer pitch 7680
   mp2_gpu_scanout: target 1920x1080 stride 7680 at GPU 0xfa860000
   mp2_gpu_scanout: linear: PASS 1920x1080 pitch 7680 at GPU 0xfb04e000 phys 0xfb04e000 (0 failing checks)
   display_power: fb 0xfb04e000 + 0x7e9000: region 10 verdict 0 rc 0
   I: ltdc: version 0x040101, 3 layers, 8-byte bus
   I: DSI PHY: ref 27000 kHz, idf 4 ndiv 66 odf 1: 891000 kbit/s per lane
   I: DSI up: 4 lanes at 891 Mbit/s, esc div 6, line 1650 lbcc
   I: adv7535: up, 1920x1080 at 148500000 Hz, 4 lanes
   E: chain step 12 failed (-116)
   mp2_gpu_scanout: FAIL: frame -116
   ```

What step 12 is. `ltdc_chain_up()`
(`driver/drivers/display/display_yakogl_stm32_ltdc.c:288-388`) enables the
LTDC (`yd_mp25_ltdc_enable`: `LTDCEN` plus a vertical-blanking reload that
must be taken within two 24 Hz frames, else "ltdc: reload not taken, no
pixel clock?" — it was taken, no such line), sets the DSI mode, attaches the
DSI device, starts the ADV7535, clears the LTDC's status and then waits for
one line interrupt flag (`ISR.LIF` at `LIPCR`, `ip::stm32_ltdc::wait_frame`,
83 ms by polling, `IER` has only the error bits). That wait timed out. So
the timing generator reached a vertical blank once at enable, but no `LIF`
was seen after the DSI host started streaming. Not decided by this session
(the driver prints neither `ISR` nor the current position at the timeout):

- whether the MP25's LTDC (0x040101) latches `LIF` in `ISR` while `IER.LIE`
  is clear (ST's `ltdc.c` always sets `LIE` before it relies on the line
  interrupt);
- whether the scan position stops once the DSI host is in video mode (the
  pixel clock path: `SYSCFG DISPLAYCLKCR` 0x2 found as left by ST's boot,
  and the DSI PHY reference "not FLEXGEN_28, kept as found");
- or whether 83 ms is too short for the first frame after the bridge start.

The next fix (an item, not made here): on the frame timeout, log `ISR`,
`CPSR` (current position, read twice), `CDSR` and `GCR` before the chain is
taken down, and pin the MP25's `LIF`/`LIE` behaviour against ST's r3.1
`ltdc.c`; if `CPSR` does not move, the pixel clock source after the DSI
start (`DISPLAYCLKCR`, `RCC_DSICFGR`) is the next suspect.

The picture. The KVM answered throughout (1920x1080 JPEG). The screenshot
during `mp2_display`'s hold, taken right after its `FAIL` line, shows ST's
Weston launcher (OpenSTLinux demo grid) with the taskbar clock at the minute
Linux rebooted for the run: a frame held from the board's own Linux, not a
probe picture. The screenshot during `mp2_gpu_scanout`'s hold shows ST's
OpenSTLinux splash (yellow "STM32MPU" banner, penguin, city skyline): again a
frame from ST's boot chain, no triangle. Judged (JPEG converted to PPM with a
stdlib baseline-JPEG decoder kept outside the tree):
`colorbars: FAIL: partial: 2 of 8 bars (white black)` and
`triangle: FAIL: missing vertex colour: red, green, blue`.

Supply. No hardware fault: both images ran to the layer's own lifetime reset
(`Reset reason: System reset (SYSRST) (0x2074). Warm boot.` in BL2 after
each), and the board came back to ST's Linux in 208 s and 191 s (the probes
keep running to 150 s by design).

Board state after the session: ST's Linux answering, `/boot/yakogl`
removed, no `preboot` or `yako_*` variable, `bootcmd` ST's own, stock boot
files unchanged since install (runner lines above). Nothing else on the board
was written.

## Board scan-out record (board-display4, crc-driver, 2026-11-25)

Fourth DK display session, after the first-frame wait was changed to what
ST's r3.1 `ltdc.c` relies on (commit 21176f74: `IER.LIE` set for the wait,
`ltdc_crtc_enable_vblank` :1454-1456, `ltdc_crtc_set_crc_source`
:1488-1490; `CPSR.CYPOS` wrapping as a second witness, :1413-1415; the
LTDC's `ISR`/`IER`/`CPSR` x2/`CDSR`/`GCR`/`L1RCR` read on a frame timeout).
Both images built at 21176f74 with the READMEs' west lines for
`stm32mp257f_dk/stm32mp257fxx/a35` (Zephyr af17c0c8aa2a, `-DYAKOGL_WERROR=ON`;
`mp2_display_state` built too). Same procedure as board-display3: `install`
(undo printed first), blind runs (`MP2_NO_CONSOLE=1`, `MP2_HOLD_S=30`), the
console captured over the console resource's MCP server and handed to
`judge` (an excerpt from BL2's reset line to the lifetime line, 136
OP-TEE/SCMI frame lines left out, marked as such in the file), a KVM
screenshot after each result line, then `status` and `uninstall`.

**The first-frame timeout is gone: both probes bring the whole chain up
(`chain step none err 0`, LTDC, DSI and ADV7535 `on`/`started` 1) and pass
the frame wait, and the pictures reach HDMI: the KVM showed `mp2_display`'s
eight colour bars (`colorbars: PASS`) and `mp2_gpu_scanout`'s GPU triangle
(`triangle: PASS`) during the images' holds. Both probes still print `FAIL:
crc -5`: their CRC self-check fails, so neither printed its `PASS` line and
none is claimed.** The first run of each showed ST's held frame on the KVM
because the NanoKVM needs about 20 s to lock on to a new signal and the
screenshot was taken right after the result line; each probe was run a
second time in the same session, from the same images, with screenshots
taken through the hold (rows 3 and 4).

| commit | image | runner | verdict lines | observation | stock boot files |
| --- | --- | --- | --- | --- | --- |
| 21176f74 | `mp2_display` (sha256 962b6ab0e7fa8d7d0ce81027795eb02c5fe8eaa9b924e323a24a22aa1569bb10, 119192 bytes) | `MP2_HOLD_S=30 MP2_NO_CONSOLE=1 tools/board-stm32mp2.sh run build/zephyr-werror/mp2_display/zephyr/zephyr.bin <rec> mp2_display`, then `judge` (record `20261125-1213-mp2_display-962b6ab0`) | `board-stm32mp2.sh stm32mp257f-dk mp2_display rc=0 verdict=returned boot=uboot-sd blind boot_verdict=no_console result=none back_after=192s`; judged: `board-stm32mp2.sh stm32mp257f-dk mp2_display rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=fail:mp2_display back_after=192s console=external` | chain up, 1920x1080@60 (VIC 16), every frame of the probe's frame loop came; CRC `0x00002fab` four times and again after two pixels changed: `mp2_display: crc: FAIL unchanged with changed pixels 0x00002fab`, `mp2_display: FAIL: crc -5`; `mp2: lifetime over: PSCI SYSTEM_RESET at 150000 ms` | staged image removed by the run |
| 21176f74 | `mp2_gpu_scanout` (sha256 83b9adf2aed00244f9f194ece15867e8ec71cf29bc53beb1f65529bab7265e09, 160152 bytes) | the same call with `mp2_gpu_scanout` (record `20261125-1217-mp2_gpu_scanout-83b9adf2`) | `board-stm32mp2.sh stm32mp257f-dk mp2_gpu_scanout rc=0 verdict=returned boot=uboot-sd blind boot_verdict=no_console result=none back_after=207s`; judged: `board-stm32mp2.sh stm32mp257f-dk mp2_gpu_scanout rc=4 verdict=failed boot=uboot-sd row boot_verdict=image_started result=fail:mp2_gpu_scanout back_after=207s console=external` | the GPU render and its linear copy pass (`linear: PASS 1920x1080 pitch 7680 at GPU 0xfb04e000 phys 0xfb04e000 (0 failing checks)`), `I: chain up: ltdc 0x040101, 1920x1080 pitch 7680 at 0xb0000000`, the layer moved to 0xfb04e000; CRC `0x00007f01` then `0x0000da5b`: `mp2_gpu_scanout: crc: FAIL unstable 0x0000da5b vs 0x00007f01`, `mp2_gpu_scanout: FAIL: crc -5`, then `mp2_gpu_scanout: hold: 60 frames ok, 0 failed` and the lifetime reset (its line interleaved with the log thread: `: lifetime over: ...`, hence `boot_verdict=image_started`) | `status` before `uninstall`: `stock boot files: unchanged since install`, `left behind: nothing recorded`; `uninstall`: `stock boot files: unchanged since install`, `unhooked: no preboot of ours, no yako_* variable, bootcmd 'run bootcmd_stm32mp' (not written), /boot/yakogl removed. Nothing was rebooted.` |
| 21176f74 | `mp2_display`, the same image (962b6ab0...), `install` again first | the same call (record `20261125-1223-mp2_display-962b6ab0`) | `board-stm32mp2.sh stm32mp257f-dk mp2_display rc=0 verdict=returned boot=uboot-sd blind boot_verdict=no_console result=none back_after=190s`; judged: `board-stm32mp2.sh stm32mp257f-dk mp2_display rc=4 verdict=failed boot=uboot-sd row boot_verdict=image_started result=fail:mp2_display back_after=190s console=external` | the same console as row 1 (`crc: FAIL unchanged with changed pixels 0x00002fab`, `mp2_display: FAIL: crc -5`); KVM right after the result line: ST's held Weston frame; about 20 s later and 75 s later: **eight full-height vertical bars, white, yellow, cyan, green, magenta, red, blue, black, equal widths at 1920x1080**, judged `colorbars: PASS: 8 bars white yellow cyan green magenta red blue black` | staged image removed by the run |
| 21176f74 | `mp2_gpu_scanout`, the same image (83b9adf2...) | the same call (record `20261125-1227-mp2_gpu_scanout-83b9adf2`) | `board-stm32mp2.sh stm32mp257f-dk mp2_gpu_scanout rc=0 verdict=returned boot=uboot-sd blind boot_verdict=no_console result=none back_after=207s`; judged: `board-stm32mp2.sh stm32mp257f-dk mp2_gpu_scanout rc=4 verdict=failed boot=uboot-sd row boot_verdict=image_started result=fail:mp2_gpu_scanout back_after=207s console=external` | `mp2_gpu_scanout: crc: FAIL unstable 0x0000da5b vs 0x00008895`, `mp2_gpu_scanout: FAIL: crc -5`, `hold: 60 frames ok, 0 failed`; KVM 25 s after the result line: row 3's bars still (the capture not yet re-locked); 45 s after it: **gc_triangle's picture, a Gouraud triangle on the dark blue-grey clear colour, red apex top centre, green bottom left, blue bottom right, filling the 1920x1080 frame**, judged `triangle: PASS: red apex top, green bottom left, blue bottom right, box 1530x858 at 195,111 (red(0.49,0.23) green(0.19,0.88) blue(0.82,0.88))` | `status`: `install: ok`, `left behind: nothing recorded`, `stock boot files: unchanged since install`; `uninstall`: `stock boot files: unchanged since install`, `unhooked: no preboot of ours, no yako_* variable, bootcmd 'run bootcmd_stm32mp' (not written), /boot/yakogl removed. Nothing was rebooted.` |

What the board answered about the frame wait (`mp2_gpu_scanout` has
`CONFIG_LOG`; `mp2_display` prints no log lines). Every frame boundary was
the `CPSR` witness, never `LIF`, although `IER.LIE` was set for each wait:

```
I: adv7535: up, 1920x1080 at 148500000 Hz, 4 lanes
I: chain up: ltdc 0x040101, 1920x1080 pitch 7680 at 0xb0000000
mp2_gpu_scanout: layer at phys 0xfb04e000 (GPU 0xfb04e000)
W: ltdc: frame seen by CPSR (line 1124 -> 3), ISR.LIF not set (ISR 0x0)
W: ltdc: frame seen by CPSR (line 1124 -> 2), ISR.LIF not set (ISR 0x0)
W: ltdc: frame seen by CPSR (line 1123 -> 1), ISR.LIF not set (ISR 0x0)
  (33 such lines in the capture, the last value 1121 to 1124, the next 0 to 3)
mp2_gpu_scanout: crc: base 0x00007f01
mp2_gpu_scanout: crc: again 0x0000da5b
mp2_gpu_scanout: crc: FAIL unstable 0x0000da5b vs 0x00007f01
```

Findings, in the order they constrain the next step:

1. **The timing generator runs at the mode's frame.** `CPSR.CYPOS` counts to
   1121..1124 and wraps to 0..3: `TWCR`'s total height is 1124 (1125 lines,
   1080 + 4 + 5 + 36), so the pixel clock reaches the LTDC after the DSI
   start. `SYSCFG DISPLAYCLKCR` 0x2 selects `ck_ker_ltdc`
   (`clk-stm32mp25-syscfg.c:13-16`), the parent r3.1 `ltdc.c` sets for a
   DSI encoder (`:1122-1130`, probe `:2809-2810`): no board-layer clock
   change was needed or made.
2. **`ISR` reads 0 throughout, with `IER.LIE` set**, and no error flag either
   (no `FUWIF`, `TERRIF`, `FUEIF`). The 83 ms timeout of board-display3 was
   therefore not the `LIE`-clear poll alone: on this block, as our image
   drives it, `LIF` never shows. The next suspect is why `ISR` stays 0 (read
   `IER` back after the write, `LIPCR`, and RM0457's LTDC interrupt chapter:
   whether the MP25's flags need the interrupt line routed, or live in
   another register for the non-secure side).
3. **The CRC does not follow the picture.** `mp2_display`'s CPU-written bars
   give a constant `0x2fab` that does not change when two pixels change;
   `mp2_gpu_scanout`'s static GPU buffer gives two different values on
   consecutive frames. Both are read at the `CPSR` wrap, not at `LIF` as
   `ltdc_irq` does (`:1051-1054`). The layer is fetched (finding 4), so the
   CRC is the check that is wrong, not the scan-out: the read point (`LIF`
   never comes), the CRC's own update rule (RM0457), or both. Until that is
   settled the probes' CRC self-check cannot pass on this board.
4. **The picture reaches HDMI.** With screenshots taken through the hold,
   the KVM showed the colour bars (`colorbars: PASS`) and the GPU triangle
   (`triangle: PASS`), both full-frame at 1920x1080. The NanoKVM needs about
   20 s after the signal changes (Linux's mode, then ours) before its
   screenshot shows the new picture, and it keeps the last picture after the
   signal changes back (the triangle was still on it after `uninstall`, with
   ST's Linux answering). The first two runs' screenshots, taken right after
   the result lines, therefore showed ST's held frame; board-display3's may
   have had the same cause.

The pictures, judged (JPEG converted to PPM with a stdlib baseline-JPEG
decoder kept outside the tree): rows 1 and 2, screenshot right after the
result line, `colorbars: FAIL: partial: 2 of 8 bars (white black)` and
`triangle: FAIL: missing vertex colour: red, blue` (ST's held Weston
launcher); row 3, about 20 s later,
`colorbars: PASS: 8 bars white yellow cyan green magenta red blue black`;
row 4, 45 s later, `triangle: PASS: red apex top, green bottom left, blue
bottom right, box 1530x858 at 195,111 (red(0.49,0.23) green(0.19,0.88)
blue(0.82,0.88))`. A KVM `PASS` is not the probe's: both probes printed
`FAIL: crc -5`, and this session gives the note no probe `PASS` line.

Supply. No hardware fault: all four images ran to the layer's own lifetime
reset (`Reset reason: System reset (SYSRST) (0x2074). Warm boot.` in BL2
before each return) and the board came back to ST's Linux in 190 s to
207 s.

Board state after the session: ST's Linux answering over ssh (the KVM still
held the triangle at the end), `/boot/yakogl` removed, no `preboot` or `yako_*` variable, `bootcmd`
ST's own, stock boot files unchanged since install (runner lines above).
Nothing else on the board was written; no module loaded or unloaded.

### CRC and frame wait

Host study of 2026-11-25 (plan #415, item crc-study; no board, no code
changed). It answers findings 2 and 3 above from ST's r3.1 `ltdc.c` (**L:**
`drivers/gpu/drm/stm/ltdc.c`, tag `v6.6-stm32mp-r3.1`, commit `548f960c`,
read in full on these points; cloned under `$CONNECTED_DEPS_DIR/st-linux-r3.1-full`)
and writes the register sequence the next items implement. **RM0457 was not
read again**: this run's attempt to download it was refused (the note's
"Not read" paragraph: the PDF is over the fetch tool's limit), so every
statement about what the hardware *does* with a register is **provisional**
and marked so; the statements about what ST's driver does are read from the
file and are not.

**Update 2026-11-26 (item rm0457-read).** RM0457's LTDC chapter **has now
been read**: not from ST's server (the download failed again from this farm
machine: `curl --http1.1 --retry 3 --max-time 600` on the URL Zephyr's
`boards/st/stm32mp257f_dk/doc/index.rst:212` names, 600 s, exit 28, 0 bytes;
the HTTP/2 attempt returns a stream error; the stmcu.jp portal answers 404 /
redirects to its home page), but from a full-text HTML mirror of **RM0457
Rev 5** (19-Sep-2024 — the revision history's last row, and the chapter
pages' own "RM0457 Rev 5" footer), saved with provenance under
`$CONNECTED_DEPS_DIR/st-docs/rm0457-rev5/`. A citation **R5:** gives a
section, table or register number of that chapter (its §53 is the LTDC
chapter). The mirror is an unofficial converted copy (the site says
conversion may introduce errors); the two glitches found — `LTDC_IE2R` for
`LTDC_IER2` in Table 502, and the `FUTR` reset row `0x10` against the section
text's `0x80`, which ST's driver's `FUT = 128` follows — are recorded in the
provenance file, and every offset and bit cited below also matches L's
regmap (:82-84, :188-205). Rev 5 is what this farm can fetch; whether a
newer published Rev changed this chapter is unknown. In (a) to (c) below,
each point the chapter settles now carries an **R5:** citation and lost its
provisional mark; where the chapter is silent the mark stays, listed at the
end of each block. A manual says what hardware is designed to do; it does not
prove what the running image reads — the read-backs stay.

**What ST's driver does, and what ours already matches.** One table, so the
answers below can cite it.

| Step | L line | Ours |
| --- | --- | --- |
| `LIPCR` = `accum_act_h + 1`, written in `ltdc_crtc_mode_set_nofb` with the other timings, no reload after it | :1209 (`accum_act_h` :1189) | `configure` writes `acc_h + 1` = 1121 for 1080p (`stm32_ltdc.rs:428`); the CPSR wrap values 1121..1124 -> 0..3 (finding 1) show `TWCR` 1124 and the line 1121 passed every frame |
| `IER.LIE` set by `ltdc_crtc_enable_vblank` and by `ltdc_crtc_set_crc_source("auto")`, cleared when neither needs it | :1454-1456, :1488-1490, :1472-1473, :1494-1495 | `wait_frame` sets it |
| `ltdc_crtc_atomic_enable` unmasks only `FUWIE|FUEIE|TERRIE` (0x46) | :1266 | `configure` does (`IER` 0x46, test pins it) |
| IRQ handler: `ISR` read (:1051), the same value written to `ICR` (:1052), then `CCRCR` read if `crc_active` (:1053-1054) | :1051-1054 | `wait_frame`, then `read_crc` (separate calls) |
| Thread: on `ISR_LIF` the vblank, and the CRC reported only after `CRC_SKIP_FRAMES` (2) LIF events since the enable (`crc_skip_count` cleared in `set_crc_source`); error flags counted from the same `ISR` value | :1012-1035, :274, :1017-1018, :1501 | no skip: the first frame after the enable is read |
| CRC on: `GCR |= GCR_CRCEN` (bit 19), no reload | :1491, :142 | `crc_enable` |
| Layer register commit: `L1RCR` `VBR` for a MP25 (`plane_reg_shadow` true for 0x040100/0x040101); `SRCR` only where it is false | :2015, :2082, :1270, :1358, :2566 | `set_fb`/`enable` write `L1RCR` `VBR` and `wait_reload` it |
| `CPSR.CYPOS` read for the scan-out position | :1413-1415 | `poll_frame` |
| `CCRCR` is read **only** at :1054 with `readl_relaxed`; it is not in the regmap's readable or volatile lists (:525-560, :655-670) | :1054 | |

**(a) Why `ISR` stays 0: RM0457 settles the register semantics; the cause
is still the board's to show.** ST's file offers no explanation, and the
table shows our wait is the same sequence ST relies on, so the cause is not
a missing step of ST's. What the sources settle:

- *A second, secure interrupt register set exists — Correction, and our set
  is the right one.* R5:§53.8.20-23 and Table 502 place `IER2`/`ISR2`/`ICR2`/`LIPCR2`
  at 0x64/0x68/0x6C/0x70; R5:§53.6: "The following **non-secure** registers
  are used to handle the interrupts: `LTDC_LIPCR`, `LTDC_IER`, `LTDC_ISR`,
  `LTDC_ICR`, `LTDC_CPSR`, `LTDC_FUTR`", and "the duplicated **secure**
  registers ... `LTDC_LIPCR2`, `LTDC_IER2`, `LTDC_ISR2`, `LTDC_ICR2`" — the
  first set (0x34/0x38/0x3C/0x40, ours and Linux's) is the open set for
  non-secure software; the duplicated set is the secure one. `GC2R` (0x020)
  bit 11 `SISA`, "second interrupt set ability", reads 1 in its reset value
  0xBF30 (R5:§53.8.9), so the duplication is implemented. `ltdc.c` still has
  no `IER2` handling (its register list has none, :82-84; its only security
  code is the layer-3 RIFSC check that clears `caps.crc`, :2407,
  :2453-2460, :2588-2590); the DT gives the block one access controller for
  the common registers (`rifsc 80` "cmn", L:`stm32mp251.dtsi:2162`) and one
  per layer group (119, 120, 121, `:2165-2177`), and R5:§9.3 Table 38 lists
  exactly those as RISUP 80 `LTDC common` and 119/120/121
  `LTDC_L1L2`/`LTDC_L3`/`LTDC_ROT`. Our image reads `ISR` from the
  non-secure window at 0x48010000, the same registers Linux reads
  [D].
- *The two GIC lines, and what each carries: settled.* `nb_irq` is 2 for
  0x040100 and 0x040101 (:2562) and the DT's SPIs 158 and 159
  (L:`stm32mp251.dtsi:2155-2156`) are, in R5:§31's interrupt list, `LTDC`
  "LTDC global interrupt" and `LTDC_ER` "LTDC global error interrupt"
  (160/161 are `LTDC_SEC`/`LTDC_SEC_ER`, the secure pair no software here
  requests). R5:Table 501 assigns the events: `LIF`, `RRIF`, `FUWIF` drive
  the working signal `ltdc_lo_li` (SPI 158); `FUIF`, `FURIF`, `TERRIF`,
  `CRCIF` drive the error signal `ltdc_lo_err_it` (SPI 159);
  `ltdc_probe` requests the same handler on both (:2751-2763). So which SPI
  carries which cause **is** documented. And a flag in `ISR` is read from
  the register, not from the GIC, so routing is not in the question anyway.
- *`LIPCR` and `IER` are not shadowed — settled: "needs a reload" is out as
  a mechanism.* R5:§53.5.20: "The non-layer registers (not prefixed with
  `LTDC_Lx`) are **all non-shadowed**. They contain static configurations
  ... They do not require update during an ongoing display", and
  R5:§53.8.10 (`SRCR`) limits the shadow set to the layer registers;
  reload control lives in `SRCR` (`IMR`/`VBR`, §53.8.10) and per layer in
  `LxRCR` (`GRMSK`/`IMR`/`VBR`, §53.8.33, reset 0x4: `GRMSK` = 1, layer 1
  follows the global reload). `LIPCR` (0x40, field `LIPOS[11:0]`, §53.8.16)
  and `IER` (0x34) therefore take effect as written; ST writes them with no
  reload after (:1209, :1456) and Linux works that way, as the manual
  intends. The `LIPCR`/`IER` read-backs stay as step 1/2 of the spec below,
  but they now test the *write path* (bus, RIFSC gate), not reload
  semantics. What `LIF` is: `ISR` bit 0, "line interrupt generated when a
  programmed line is reached" (§53.8.14), `LIPOS` in the same absolute line
  numbers as the timing registers (§53.5.18, Figure 474) [D] — so 1121 =
  `AAH + 1` for our mode is "the beginning of the first line after the
  active display area" (§53.8.10 `VBR`'s reload position, the same line)
  [D], reached every frame the CPSR runs (observed 1121..1124 -> 0..3).
- *`ISR` flags vs the mask: settled; flag latching on this board stays open
  — that is the one thing RM0457 cannot close from here.* R5:§53.8.13: `IER`
  "determines which status flags generate an interrupt request, by setting
  the corresponding bit to 1" — the status flags exist per event and `IER`
  gates only the request generation, so our poll design (read `ISR` without
  a GIC route) is what the manual describes; the study's assumption gets
  manual support [D]. It then sharpens the board question: `LIPCR` resets to
  0 (Table 502), so even with a `LIPCR` write that never landed the line
  event would fire at line 0 of every frame — both candidate `LIPOS` values,
  reset 0 and written 1121, are lines the observed `CYPOS` passes — and a
  flag, once set, stands until `ICR` clears it (§53.8.15). Per the manual a
  running frame must leave a non-zero `ISR` at some 50 us poll step; the
  board's every-sample 0 therefore says the `LIF` flag is not being set at
  all. The discriminating one-frame experiment is `RRIF` (check 12 below):
  `RRIF` "is generated when a vertical blanking reload occurs (and the first
  line after the active area is reached)" (§53.8.14 bit 3) and our `set_fb`
  does exactly such a `VBR` reload — `RRIF` seen but no `LIF` pins the fault
  on the `LIPOS`/line-compare path; `RRIF` absent pins it on flag latching
  itself, and check 12 then reports `errors: unobservable` as the spec says.

So (a) is: **the cause is not in what ST's driver does. RM0457 documents the
line interrupt fully (its event, position, flag, clear bit and pin group —
nothing in the chapter makes `LIF` conditional on a GIC route, a mask or a
reload), so (iii) closes as "no documented behaviour exempts it"; what is
left is (i) the `LIPCR`/`IER` write not landing at the bus (not a shadow
effect — §53.5.20) or (ii) the flag not latching as §53.8.13-15 describe —
either way a board fact, not a manual one.** The spec below does not wait
for the answer: it takes the frame from `CPSR`, and adds the read-backs and
the `RRIF` experiment that tell (i) and (ii) apart on the next board
session.

**(b) When `CCRCR` is valid: ST's rule is read; RM0457 settles what
`CCRCR` is; the line where its value becomes final is the chapter's one
silent point.** What ST does: set `GCR_CRCEN` (:1491), set `LIE` (:1490), and
consume **no** value until two line interrupts have passed since the enable
(`CRC_SKIP_FRAMES` 2, :274, :1017-1018, `crc_skip_count = 0` :1501), the
comment at :270-273 giving the reason: "to be sure CRC value is relevant for
the frame" (the enable may land mid-frame). The value is then read in the
handler right after `ISR` is read and cleared (:1051-1054), once per LIF,
which is the line `LIPCR` = end of the active area + 1 (:1209), now
confirmed by R5:§53.8.16/§53.8.14 (and the same line the `VBR` reload
completes on, §53.8.10): the CRC is read **after** the frame's active area,
before the next one starts.
No reload is involved: ST does not touch `SRCR` or `L1RCR` for the CRC
(:1491); the manual agrees — CRC control is a `GCR` bit and two common
registers, not part of the shadow set (R5:§53.5.17/§53.5.20). Our code
differs in two ways, both mattering: it reads the first frame after the
enable (the skip would drop it), and it reads at the `CPSR` wrap, line
1121..1124 of the *old* frame or 0..3 of the next, with a poll step of 50 us
(3 lines), so the read lands at an arbitrary line in a ~7-line window
around the frame end instead of at the LIF line. **`CCRCR` is a per-frame
value, not a running one — settled:** R5:§53.5.17, "The CRC operator allows
a 16-bit signature to be extracted **for each frame**, by hashing the R,G,B
components of all the frame pixels", and R5:§53.8.25, `CCRC[15:0]`, "This
register returns the computed CRC of a frame" (0x07C); the hardware is built
to compare the computed CRC against `ECRCR` (`ECRC[15:0]`, 0x078, §53.8.24)
and raise `CRCIF` (`ISR` bit 7, error group, Table 501) on a mismatch — a
comparison that only makes sense against a finished frame's value [D]. What
the chapter does **not** say: at which line that value becomes final (the
comparison happens at the frame boundary — LIF at 1121 is the *first line
after the active area*, not the frame end; the frame ends at the `CYPOS`
wrap, `TOTALH` 1124 -> 0 [D]) and whether a read inside the active area
returns a partial accumulation — so the read point stays a logged
diagnostic. What the chapter does pin is the expectation: **a static
displayed frame must hash the same every frame** [D]. The GPU probe's
`0x7f01`, `0xda5b`, `0x8895` on a static buffer break that expectation, and
the board can now split the two explanations without any guess: pin
`ECRCR` to a value read once and enable `IER.CRCIE` (bit 7) — over the
following frames, **no** `CRCIF` means every frame hashes to the pinned
value and the `CCRCR` variation is a read-point artifact, while `CRCIF`
means the hardware itself saw frames that hash differently — the content
changes frame to frame. `mp2_display`'s constant `0x2fab` under two changed
pixels is the other half of the same experiment: pinned `0x2fab` with a
changed picture should raise `CRCIF`, and a silence there says the change
never reached the hashed stream.

**(c) What it covers: settled by RM0457.** R5:§53.5.17: the signature is
"16-bit ... **for each frame**, by hashing the R,G,B components of all the
frame pixels", and §53.8.25's field is `CCRC[15:0]` — the width is stated
(the board's four values `0x2fab`, `0x7f01`, `0xda5b`, `0x8895` fitting in
16 bits [D] is what the chapter predicts). ST registers it as the CRTC's
CRC: `drm_crtc_add_crc_entry(crtc, ...)` with source `"auto"`
(:1020-1023, :1488), and the manual agrees it is the output, not a layer:
the CRC operator sits in the output pipeline between dithering (§53.5.16)
and the timing generator (§53.5.18), and `ECRCR`/`CCRCR` are common
registers (§53.8.24/25), with §53.5.22 listing the CRC configuration as one
securable block — a CRC of the composited pixel stream, not of one layer.
Background-colour pixels are blended in (§53.5.12; `BCCR` 0x02C,
§53.8.12), so they are among "all the frame pixels" [D]; blanking enters
nothing — §53.8.7 calls blanking "no data/pixel" (`GCR` bit 29 `DEPOL`) and
the frame pixels are the active-area output [D]. What the chapter still
does **not** state: the polynomial, the seed and the per-pixel packing —
open, and irrelevant for a diagnostic that only compares the value of the
same output stream frame to frame.
*Cache.* A cached CPU buffer would not be seen by the LTDC's AXI fetch, but
the probe's buffer is normal non-cacheable with a barrier after the write
(`display_yakogl_stm32_ltdc.c:15`, `:584`, `:638`), and the KVM showed the
pictures, so the CPU-written data does reach DDR; the cache is **not** why
`CCRCR` did not follow the two changed pixels. The probe flips bytes 0 and 1
of line 0 (`mp2_display/src/main.c:174-181`: the first pixel's blue and
green): a change in the first active pixel that the KVM would not resolve, so
the changed picture is not independently confirmed to have been fetched
either. What the board *does* show is that over 4 + 1 + 1 frame reads
`mp2_display`'s `CCRCR` was the same value and `mp2_gpu_scanout`'s was
different on a static buffer: **a `CCRCR` read this way does not behave as a
per-frame CRC of the displayed picture** [D].

**Verdict: the CRC is still not usable as a pass criterion on this path.**
RM0457 now says *what it is* (a 16-bit per-frame hash of the composited
frame's pixels, R5:§53.5.17) but not *where its value is final on this
block*, and the board shows it not behaving as a per-frame hash today
(findings 2 and 3); the missing fact is the latch point, which is a board
read-back matter, not a manual one. The read point can be fixed
now (it is cheap and follows ST's order), the value kept as a logged
diagnostic, and PASS rests on checks that fail when scan-out is broken.
Whichever way the CRC turns out, the fix below never lets it decide PASS
or FAIL alone: it can only be promoted after a session shows `CCRCR` stable
across frames of a static buffer and different with a visible change — and
the `ECRCR`/`CRCIE` test sketched in (b) is that promotion test in
hardware, run by the hardware itself at the frame boundary it uses (an
item for after the diagnostics below).

**Fix spec (the sequence the next items implement).** Names are `stm32_ltdc.rs`'s
(`IER`, `ICR`, `CPSR`, ...); the L line each step follows is given. Host
tests pin the steps against those lines.

*Setup, once, in `configure` and `enable`:*

1. `SSCR`, `BPCR`, `AWCR`, `TWCR` as now, then `LIPCR` = `accum_act_h + 1`
   (L:`:1209`; 1121 for 1080p60; field `LIPOS[11:0]`, R5:§53.8.16). **Read
   `LIPCR` back** and keep it in the diagnostic record (new; discriminates
   (a)(i)). Value is a test: equals `AWCR.AAH + 1`. Not shadowed
   (R5:§53.5.20), so a mismatch is a write-path fault, not a pending
   reload.
2. `IER |= FUWIE|FUEIE|TERRIE` (0x46, L:`:1266`) as now, then **read `IER`
   back**; the record keeps both (new; (a)(i)). **Correction (R5:Table 501,
   §53.8.13):** the chapter names bit 6 `FUIE`/`FUIF` (ltdc.c names the same
   bit `FUEIE`) — the mask 0x46 = bits 1/2/6 stands; the register also has
   `CRCIE` (7) and `FURIE` (8), and `IER` is not shadowed either.
3. Layer, reload and enable as now (`L1RCR` `VBR`, `wait_reload`, L:`:2015`,
   `:2082`). After the reload `wait_reload` returns, **read back**
   `LxCFBAR` (= the buffer's physical address) and `LxCR` (`LEN` set,
   `LxCR & 1`) and `GCR.LTDCEN`; a mismatch is an error `-EIO` from
   `enable`/`set_fb`, not a log line (L reads layer registers back through
   the regmap as readable/volatile, `:563`, `:583`).

*Frame wait, replaces `wait_frame` (the primary event is the `CPSR` wrap):*

4. `IER |= LIE` if clear (L:`:1456`, `:1490`); `ICR` <- `LIF` (L:`:1052`).
5. Sample `CPSR.CYPOS` (L:`:1413-1415`) every `POLL_STEP_US` (50 us) and
   **also** read `ISR`. A frame event is the first of: `CYPOS` smaller than
   the previous sample (a wrap), or `ISR.LIF`. Return which one fired and the
   samples (`line_before`, `line_after`, `isr`); the wrap is no longer a
   warning, `LIF` not latching is logged once per run, not per frame.
6. Timeout two frame times (83 ms) -> `-ETIMEDOUT`, with `frame_diag` as now.
   The test: with a model whose `LIF` never sets and whose `CPSR` runs, the
   wait succeeds and reports `Wrap`; with `LIF` set and a stopped `CPSR`
   it succeeds with `Lif`; with both stopped it times out.
7. Per event: `isr` as read, then `ICR` <- that `isr` (L:`:1051-1052`)
   **before anything else**, and the error bits are taken from this value
   (step 10).

*CRC (diagnostic):*

8. `crc_enable(on)`: `IER |= LIE`, then `GCR |= CRCEN` (L:`:1490-1491`); keep
   the frame counter at 0 (L:`:1501`). `frame_crc` waits
   `CRC_SKIP_FRAMES` = 2 frame events (L:`:274`, `:1017-1018`) and then one
   more, and only returns that third frame's value (the current code reads the
   first).
9. The CRC read is in the **same step as step 7**, right after `ICR` is
   written and before any other work: `CCRCR` (L:`:1053-1054`, 0x7C,
   `CCRC[15:0]`, R5:§53.8.25), together with the `CPSR` sample taken in
   that step (so the log shows at which line the read landed). Reads at the
   `CPSR` wrap happen within one poll step of the wrap, so lines 0..3 of the
   next frame [D]; the spec keeps the read there and logs the line, which is
   the diagnostic that tells whether the read point decides the value. The
   logged value per frame is `mp2_*: crc: <what> 0x<ccrcr> line <cypos> via
   <wrap|lif>`; no value decides PASS. R5 line arithmetic for the log
   [D]: a `lif`-triggered read lands at `LIPOS` 1121 — 4 lines, ~59 us at
   2200 px/line and 148.5 MHz, **before** the wrap — so `lif` is ST's
   position and the earlier one; `wrap` reads are 4..7 lines past it.
   Addition for the board session (the promotion test of (b), diagnostic
   only): with `crc_enable` on, also write the frame's `CCRCR` into `ECRCR`
   (0x78, `ECRC[15:0]`, R5:§53.8.24) and set `IER.CRCIE` (bit 7); `CRCIF`
   (`ISR` bit 7) then reports *hardware* frame-to-frame CRC stability,
   independent of our read point. `CRCIF` is logged as the experiment's
   result; it is not a scan-out error and does not fail check 12.

*PASS checks (what the probes' PASS rests on; each fails on a broken
scan-out, none on the CRC):*

10. **Frame count.** At least N frame events (the probes already run 60 or
    more frames in their hold loops), each within two frame times of the
    one before. A stopped timing generator, a missing pixel clock or a
    wrong `TWCR` fails it; the check is per-event `Wrap` or `Lif`, so a
    `LIF`-only sequence passes too.
11. **Layer read back.** `LxCFBAR` equals the address handed in, `LxCR.LEN`
    is set and `GCR.LTDCEN` is set, read back after the reload of steps 3
    and again after the last frame (the layer must still be on).
12. **No error flag.** Over all frames no `ISR` value (step 7's) has `FUIF`
    (bit 6; ltdc.c's name for it is `FUEIF` — R5:Table 501/§53.8.14 names
    the bit `FUIF`) or `TERRIF` (bit 2); `FUWIF` (bit 1) is counted and
    logged and fails too (ST counts the three, :1028-1033; the DK showed
    none); `FURIF` (bit 8, rotation FIFO underrun — our probes do not
    rotate) is counted and logged, and fails if seen. The three
    underrun/error semantics are as ST assumed: `FUWIF` "if one of the layer
    FIFO is empty and pixel data is read from the FIFO", `FUIF` when "many
    pixel data are read" from an empty FIFO, the warning-to-error point set
    by `FUTR.THRE` (0x90; R5:§53.8.30's text gives the default `0x80` = 128
    words of 64 bits, which our `FUT = 128` follows — Table 502's reset row
    there reads `0x10`, a mirror glitch noted in the provenance file).
    **Positive control**, because `ISR` stayed 0 for a reason not yet
    known: with `IER.RRIE` (bit 3) set, one `L1RCR` **`VBR`** reload (not
    `IMR`) must show `ISR.RRIF` (bit 3, L:`:191`, `:202`: defined, never used
    by ST). **Correction (R5:§53.8.14 bit 3):** `RRIF` "is generated when a
    vertical blanking reload occurs (and the first line after the active
    area is reached)" — the control is valid only for a `VBR` reload, and
    `RRIF` must be read *after* that line has passed (at the `CYPOS` wrap of
    the same frame, step 5's event); the flag stands until `ICR.CRRIF`
    (§53.8.15 bit 3); and by §53.8.13 the flag exists whatever `RRIE` says
    (the enable gates only the GIC request), so the control tests latching
    itself. `L1RCR` resets to 0x4 (`GRMSK` = 1, R5:§53.8.33): the global
    `SRCR` reload already covers layer 1. If `RRIF` is seen the error check
    counts as verified (`errors: none`), if not it is reported `errors:
    unobservable (ISR latched nothing)` and does **not** count as a pass of
    the check, and the probe prints that line next to its result: this keeps
    check 12 from passing vacuously on a register that reads 0 whatever
    happens. Checks 10 and 11 stay real in that case. (The `RRIF` read is
    the experiment that also answers (a)(ii), and — if it appears while
    `LIF` does not — (a)(i)'s surviving variant.)
13. `mp2_*: PASS` is printed only when checks 10 and 11 hold and check 12
    did not fail; the CRC lines and the diagnostic record (`LIPCR`, `IER`
    read back, `ISR` samples, `RRIF` result) are printed in every case.

*Order of the next items.* crc-rust: steps 1-9 and the model (the model
needs a `CPSR` that wraps independently of a settable `LIF`, a `LIPCR` that
can be made to ignore writes, and an `ISR` that latches `RRIF` on reload),
with tests pinning each step to the L line above. crc-probes: checks 10-13
in the Zephyr driver and both `main.c`. board-display5 reads the diagnostic
record: `LIPCR`/`IER` read back and the `RRIF` result settle (a)(i)/(ii),
and the `ECRCR`/`CRCIE` run settles the CRC latch point of (b). RM0457's
LTDC chapter has now been read (Rev 5 mirror,
`$CONNECTED_DEPS_DIR/st-docs/rm0457-rev5/`): (a)(iii) closed — the chapter
documents the line interrupt (`LIF` at the programmed line, §53.8.14/16,
grouped with `RRIF`/`FUWIF` onto the working pin `ltdc_lo_li` = SPI 158,
Table 501 with §31's `LTDC`/`LTDC_ER`), (b) settled as to what `CCRCR` is
(§53.5.17, §53.8.25) with its latch line left to the board, (c) settled.
What remains open is board-side only: (a)(i)/(ii) and the CRC latch point —
so the CRC stays a diagnostic.

## Board scan-out record (board-display5, crc-probes, 2026-11-26)

Fifth DK display session (plan #415, item board-display5), the first after
crc-rust and crc-probes (`f814af0f`, `e2cd0d2a`): the frame event is
`ISR.LIF` or the `CPSR` wrap, PASS rests on the scan-out check (checks
10-13 of the fix spec above), the CRC is a logged diagnostic read in the
event step. All three images built at c8fbf34e with the READMEs' west lines
for `stm32mp257f_dk/stm32mp257fxx/a35` (Zephyr af17c0c8aa2a,
`-DYAKOGL_WERROR=ON`, `-d build/zephyr-werror/<probe>`); each build exited 0
and linked:

```
mp2_display:       [151/151] Linking C executable zephyr/zephyr.elf
mp2_gpu_scanout:   [156/157] Linking C executable zephyr/zephyr.elf
mp2_display_state: [137/137] Linking C executable zephyr/zephyr.elf
```

Procedure as board-display4: `install` (undo printed first), one blind run
per probe (`MP2_HOLD_S=60 MP2_NO_CONSOLE=1`), the console captured over the
console resource's MCP server and handed to `judge` as an excerpt (BL2's
reset line to the image's last line; the OP-TEE/SCMI frame lines, the
BL2/BL31 `INFO` lines and the GPU bring-up lines left out, marked as such in
each file), KVM screenshots about 25 s and 45 s after the result line,
judged with `display_check/colorbars.py` and `triangle.py` (JPEG converted
to PNG outside the tree), then `status` and `uninstall`. Each probe ran
once.

**`mp2_display` and `mp2_gpu_scanout` both printed their PASS lines, and the
KVM judged the pictures: `mp2_display: PASS: 1920x1080 argb8888 60 frames`
with `colorbars: PASS`, `mp2_gpu_scanout: PASS: 1920x1080 pitch 7680 phys
0xfb04e000 60 frames` with `triangle: PASS`.** Every frame of both scan-out
checks came by `LIF` (`lif 60 wrap 0`), the layer read back right, and no
error flag was set. `mp2_display_state` did not finish: it stopped at its
`ltdc` block with `ERROR: CONFIG_MAX_XLAT_TABLES is too small` (finding 5).

| commit | image | runner | verdict lines | observation | stock boot files |
| --- | --- | --- | --- | --- | --- |
| c8fbf34e | `mp2_display` (sha256 f0701ddc7ccd599929614a7ce921a164de0646faae6104f9d21ba4ce9a4f944d, 123288 bytes) | `MP2_HOLD_S=60 MP2_NO_CONSOLE=1 tools/board-stm32mp2.sh run build/zephyr-werror/mp2_display/zephyr/zephyr.bin <rec> mp2_display`, then `judge` (record `20261126-0715-mp2_display-f0701ddc`) | `board-stm32mp2.sh stm32mp257f-dk mp2_display rc=0 verdict=returned boot=uboot-sd blind boot_verdict=no_console result=none back_after=195s`; judged: `board-stm32mp2.sh stm32mp257f-dk mp2_display rc=4 verdict=no_end_line boot=uboot-sd row boot_verdict=image_started result=pass:mp2_display back_after=195s console=external` | chain up (`chain step none err 0`, `adv7535 rev 0x14 hpd 1 started 1`), 1920x1080@60 (VIC 16); `mp2_display: scanout: frames 60/60 (lif 60 wrap 0) max wait 16550 us, layer fb 0xb0000000 want 0xb0000000 lxcr 0x00000001 gcr 0xc0002221 ok 1/1, lipcr 0x461 want 0x461 ier 0x00000046`, `... isr_or 0x00000001 fuwif 0 fuif 0 terrif 0 furif 0 crcif 0, failed 0x0 rrif_seen 0 rc 0`, `scanout: errors: unobservable (no RRIF after the control reload)`; CRC `0x00002fab` for base, again x3, changed and restored, `crc: diagnostic: stable y changed n restored y`; **`mp2_display: PASS: 1920x1080 argb8888 60 frames`**, `hold: 60 frames ok, 0 failed`; the layer's lifetime line arrived without its first byte (`p2: lifetime over: PSCI SYSTEM_RESET at 150000 ms`, finding 6), hence `no_end_line`. KVM 25 s after the result line: ST's held Weston launcher, `colorbars: FAIL: partial: 2 of 8 bars (white black)`; 45 s after it: **eight full-height bars, white, yellow, cyan, green, magenta, red, blue, black**, `colorbars: PASS: 8 bars white yellow cyan green magenta red blue black` | staged image removed by the run |
| c8fbf34e | `mp2_gpu_scanout` (sha256 d51752ee861ba665fbba9544ff0c960cc89f99ddebac4b1926925dd262bef006, 164248 bytes) | the same call with `mp2_gpu_scanout` (record `20261126-0719-mp2_gpu_scanout-d51752ee`) | `board-stm32mp2.sh stm32mp257f-dk mp2_gpu_scanout rc=0 verdict=returned boot=uboot-sd blind boot_verdict=no_console result=none back_after=206s`; judged: `board-stm32mp2.sh stm32mp257f-dk mp2_gpu_scanout rc=8 verdict=lifetime boot=uboot-sd row boot_verdict=complete result=pass:mp2_gpu_scanout back_after=206s console=external lifetime_after=150s` | render and linear copy pass (`linear: PASS 1920x1080 pitch 7680 at GPU 0xfb04e000 phys 0xfb04e000 (0 failing checks)`), chain up, layer at 0xfb04e000; `ltdc: errors unobservable (ISR latched no RRIF after a VBR reload)`; `mp2_gpu_scanout: scanout: frames 60/60 (lif 60 wrap 0) max wait 16550 us, layer fb 0xfb04e000 want 0xfb04e000 lxcr 0x00000001 gcr 0xc0002221 ok 1/1, lipcr 0x461 want 0x461 ier 0x00000046`, `... isr_or 0x00000001 fuwif 0 fuif 0 terrif 0 furif 0 crcif 0, failed 0x0 rrif_seen 0 rc 0`; CRC base/again x3 `0x0000da5b`, changed `0x00004803`, restored `0x0000da5b`, `crc: diagnostic: stable y changed y restored y`; **`mp2_gpu_scanout: PASS: 1920x1080 pitch 7680 phys 0xfb04e000 60 frames`**, `_gpu_scanout: hold: 60 frames ok, 0 failed` (first bytes lost, finding 6), `mp2: lifetime over: PSCI SYSTEM_RESET at 150000 ms`. KVM 25 s after the result line: row 1's bars still (`triangle: FAIL: too much colour: 88% of the picture is lit`); 45 s after it: **gc_triangle's picture, red apex top centre, green bottom left, blue bottom right on the dark blue-grey clear colour, full frame**, `triangle: PASS: red apex top, green bottom left, blue bottom right, box 1530x960 at 195,111 (red(0.49,0.21) green(0.19,0.79) blue(0.82,0.79))` | staged image removed by the run |
| c8fbf34e | `mp2_display_state` (sha256 6e2c32bb4771ad0bf9544fc181a3ca4109eaef84d739d8492cd062728e418a2f, 49544 bytes) | the same call with `mp2_display_state` (record `20261126-0723-mp2_display_state-6e2c32bb`) | `board-stm32mp2.sh stm32mp257f-dk mp2_display_state rc=0 verdict=returned boot=uboot-sd blind boot_verdict=no_console result=none back_after=45s`; judged: `board-stm32mp2.sh stm32mp257f-dk mp2_display_state rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=none back_after=45s console=external` | blocks `rifsc` and `rcc` read in full, then in block `ltdc`, after `rifsc sem_id121 0x420804cc = 0x00000000`: `ERROR: CONFIG_MAX_XLAT_TABLES is too small`, `ESR_ELn: 0x0000000056000002`, `EC: 0x15 (Unknown)`, `mp2: fatal error 4`, `mp2: fatal error: PSCI SYSTEM_RESET at 394 ms`; no `mp2_display_state: PASS` or `FAIL` line (`result=none`; `verdict=done` only because the fatal-error reset matches the layer's end line, finding 5) | `status` before `uninstall`: `install: ok`, `left behind: nothing recorded`, `stock boot files: unchanged since install`; `uninstall`: `stock boot files: unchanged since install`, `unhooked: no preboot of ours, no yako_* variable, bootcmd 'run bootcmd_stm32mp' (not written), /boot/yakogl removed. Nothing was rebooted.` |

Findings, in the order they constrain the next step:

1. **`LIF` latches on this session; the `LIPCR`/`IER` writes land.** Both
   probes read `lipcr 0x461` (1121 = `AAH + 1`, `want 0x461`) and `ier
   0x00000046` back, and all 60 frame events of each check were `LIF`
   (`lif 60 wrap 0`, `isr_or 0x00000001`), with a frame wait of at most
   16550 us (one 60 Hz frame). This answers the open (a)(i)/(ii) of "CRC and
   frame wait" for the image at c8fbf34e: the write lands and the flag
   latches. Board-display4's `ISR 0x0` throughout (finding 2 there) is not
   reproduced; this session does not show which difference of the old wait
   (21176f74) caused it.
2. **The `RRIF` positive control did not see `RRIF`** (`rrif_seen 0`,
   `ltdc: errors unobservable (ISR latched no RRIF after a VBR reload)`),
   so check 12 reports `errors: unobservable` and does not count as passed;
   PASS was printed because checks 10 and 11 held and check 12 did not fail
   (step 13). Since `ISR` demonstrably latches (`LIF` in every event), the
   missing `RRIF` points at the control itself (the `VBR` reload completing
   before the probe clears and samples `ISR`, or `RRIF` needing `RRIE`),
   not at a dead `ISR`; no error flag (`fuwif fuif terrif furif crcif` all
   0) was seen in any of the 120 event `ISR` values.
3. **The CRC, now read at `LIF`** (`line 1121`..`1124 via lif`):
   `mp2_gpu_scanout`'s static GPU buffer hashed `0x0000da5b` on four
   consecutive reads, `0x00004803` with the corner pixel (0,0) inverted and
   `0x0000da5b` again when restored (`stable y changed y restored y`): the
   per-frame-hash behaviour RM0457 describes (R5:§53.5.17), on this probe.
   `mp2_display`'s CPU-written bars hashed `0x00002fab` on every read,
   including after its two bytes of line 0 were inverted (`changed n`), as
   in board-display4. Board-display4's unstable `0xda5b`/`0x7f01`/`0x8895`
   was therefore the wrap read point; `mp2_display`'s unchanged CRC is still
   open (whether its `display_write()` change reaches the scanned buffer).
   One session and one probe do not meet the promotion rule above (stable
   and different with a visible change, on both), so the CRC stays a
   diagnostic.
4. **The KVM again needs about 20 s to show a new signal**: at 25 s it
   showed the previous picture (ST's launcher, then `mp2_display`'s bars),
   at 45 s the probe's. The 45 s triangle screenshot also has an 80x4 pixel
   blue-grey strip at x 1600..1679, y 1069..1072 (right edge at the blue
   bar's right edge, 1679, of the previous picture), which is why
   `triangle.py`'s box is 1530x960 here against 1530x858 in board-display4;
   probably a stale capture block of the previous picture, not confirmed.
5. **`mp2_display_state` runs out of translation tables** at its `ltdc`
   block (the built `.config` has `CONFIG_MAX_XLAT_TABLES=8`, Zephyr's
   default; `mp2_display` has 64, `mp2_gpu_scanout` 256), the same fault
   `mp2_display` had in board-display3 before its `prj.conf` raised the
   value. `judge` counts that run `verdict=done rc=0` with `result=none`,
   because the layer's `mp2: fatal error: PSCI SYSTEM_RESET at 394 ms`
   matches its end-line pattern: a crash with no result line reads as a
   clean end.
6. **The console lost the first bytes of the line after each 60 s hold**:
   `p2: lifetime over: ...` (`mp2_display`) and `_gpu_scanout: hold: ...`
   (`mp2_gpu_scanout`), exactly as received over the console resource. For
   `mp2_display` that hid the layer's end line, so `judge` printed
   `no_end_line` although the image printed its PASS line and reached its
   lifetime reset (`Reset reason: System reset (SYSRST) (0x2074). Warm
   boot.` follows on the console).

Supply. No hardware fault: all three images ended in a system reset
(`Reset reason: System reset (SYSRST) (0x2074). Warm boot.` in BL2 before
each return) and the board came back to ST's Linux in 45 s to 206 s.

Board state after the session: ST's Linux answering over ssh,
`/boot/yakogl` removed, no `preboot` or `yako_*` variable, `bootcmd` ST's
own, stock boot files unchanged since install (runner lines above). The KVM
showed the triangle at the end of `mp2_gpu_scanout`'s hold. Nothing else on
the board was written; no module loaded or unloaded.

## GPU buffer scan-out

**board-display5 (c8fbf34e, record `20261126-0719-mp2_gpu_scanout-d51752ee`):
achieved.** The probe printed `mp2_gpu_scanout: PASS: 1920x1080 pitch 7680
phys 0xfb04e000 60 frames`, after `scanout: frames 60/60 (lif 60 wrap 0)`,
the layer read back at 0xfb04e000 (`ok 1/1`) and `failed 0x0` (error check
`unobservable`: no `RRIF` after the control reload, see board-display5
finding 2). 45 s after the result line the KVM showed gc_triangle's picture
(red apex top centre, green bottom left, blue bottom right on the dark
blue-grey clear colour, full frame), judged `triangle: PASS: red apex top,
green bottom left, blue bottom right, box 1530x960 at 195,111
(red(0.49,0.21) green(0.19,0.79) blue(0.82,0.79))`. The diagnostic CRC was
stable on the static buffer and followed the one-pixel change
(`0x0000da5b`, `0x00004803`, `0x0000da5b`).

**board-display4 (21176f74, records `20261125-1217-mp2_gpu_scanout-83b9adf2`
and `20261125-1227-mp2_gpu_scanout-83b9adf2`): the GPU-rendered buffer is
on HDMI, but the probe does not pass.** The chain comes up, the layer is
pointed at gc_triangle's linear copy at 0xfb04e000 (`linear: PASS ... 0
failing checks`), and 45 s after the result line the KVM showed the
triangle (red apex top centre, green bottom left, blue bottom right on the
dark clear colour, full frame), judged `triangle: PASS: red apex top, green
bottom left, blue bottom right, box 1530x858 at 195,111`. The probe itself
printed `mp2_gpu_scanout: crc: FAIL unstable 0x0000da5b vs 0x00008895` and
`mp2_gpu_scanout: FAIL: crc -5` (the LTDC CRC, see findings 2 and 3 of the
board-display4 record): no PASS line from `mp2_gpu_scanout`, so c5 is not
claimed.

**board-display3 (368e7875, record `20261123-1910-mp2_gpu_scanout-e2626185`):
not achieved.** The GPU half works on the board: gc_triangle's render at
1920x1080 and its linear copy at 0xfb04e000 (RISAF4 region 10, verdict 0)
pass every probe check (`linear: PASS ... 0 failing checks`). The scan-out
half stops at the chain's first-frame wait (`E: chain step 12 failed
(-116)`, `mp2_gpu_scanout: FAIL: frame -116`), the same failure as
`mp2_display`; see "Board scan-out record (board-display3, ...)" above. The
EC 0xe exception below is gone at 368e7875.

Earlier: not achieved at commit 23514c2f (record `20261123-0547-mp2_gpu_scanout-76ada5a3`).
`mp2_gpu_scanout` printed no `mp2_gpu_scanout: PASS` or `FAIL` line. The
console around the failure (x6 to lr shortened to one line):

```
display_power: fb 0xb0000000 + 0x800000: risaf4 region 9
display_power: fb 0xb0000000 + 0x800000: region 9 verdict 0 rc 0
I: adv7535: chip revision 0x14
E: ELR_ELn: 0x00000000a0002b8c
E: ESR_ELn: 0x000000003a000000
E:   EC:  0xe (Illegal Execution state)
E:   IL:  0x1
E:   ISS: 0x0
E: TPIDRRO: 0x01000000a0134290
E: x0:  0x00000000a0009630  x1:  0x00000000a0134290
E: x2:  0x0000000000000000  x3:  0x0000000000000000
E: x4:  0xffffffffffffffff  x5:  0xffffffffffffffff
  (x6 to x18 and lr all 0xffffffffffffffff)
E: >>> ZEPHYR FATAL ERROR 0: CPU exception on CPU 0
E: Current thread: 0xa01340a0 (unknown)
mp2: fatal error 0
mp2: fatal error: PSCI SYSTEM_RESET at 2903 ms
```

No LTDC status or CRC line was printed: the failure is before the chain's
`ltdc` record and before the CRC self-check. An illegal-execution-state
exception with x4 to lr all ones looks like a return through a clobbered
exception frame or stack (a thread whose stack overflowed, or an `eret`
with a bad SPSR) during the ADV7535 bring-up, right after its first I2C
read. That diagnosis is unconfirmed and is the fix item's job.

`mp2_display`'s failure (excerpt; the full register dump is in the record):

```
display_power: up
ERROR: CONFIG_MAX_XLAT_TABLES is too small
ELR_ELn: 0x00000000a00031a4
ESR_ELn: 0x0000000056000002
  EC:  0x15 (Unknown)
  ISS: 0x2
mp2: fatal error 4
mp2: fatal error: PSCI SYSTEM_RESET at 2065 ms
```

The built `.config` has `CONFIG_MAX_XLAT_TABLES=8` (Zephyr's default) for
`mp2_display` and `256` for `mp2_gpu_scanout` (which pulls in the GPU's
settings), so `mp2_display`'s device and frame-buffer mappings run out of
translation tables before `main()`. The fix (a probe `prj.conf` or board
default) belongs to a fix item. After that, `mp2_display` may well reach the
same ADV7535 step that `mp2_gpu_scanout` crashes in.

## Golden comparison against the real Linux dump (state-probe, host only)

`driver/docs/stm32mp257f-dk-display-dump-linux.txt` (217 registers, 0 ERR,
1920x1080@60, committed as 171f4876) is in the tree. `cd driver/rust && cargo
test -p yakogl-drivers --features stm32mp2 --lib -- --ignored
linux_dump_matches` **fails**: 20 registers differ, so the `#[ignore]` in
`model_mp25_display/golden.rs` stays and no allow-list entry was added (none
was justified by a session record). The mismatches, by group:

- `DSI_WPCR0` (0x48000418): ours 0x0, Linux 0x10.
- `LTDC_LCR` (0x48010004): ours 0x2, Linux 0x3 (layer count bit 0).
- `LTDC_GCR` (0x48010018): ours 0xc0000001, Linux 0xc0002221 (bits 0x2220).
- `LTDC_GC1R`, `LTDC_GC2R`: Linux has 0x6be4d888 and 0xbf30; the model has 0
  and 0x30.
- Layers 1 to 3 (0x48010100 to 0x48010378): Linux's reset or leftover layer
  registers (0xff50a075, 0x80000007, 0x21100, 0x123110, ...) against zeros in
  the model, which Linux leaves set but our driver does not program.

These are the host model's reset values against a live Linux state, not yet
decided register by register: each is either a model default to correct or an
allow-list entry with a reason, and that is the next item's work.

**Board session:** the runner verdict lines, the KVM observation and the
restored boot files of board-display2 are in "Board scan-out record" and
"GPU buffer scan-out" above; neither probe reached its result line, so no
PASS is claimed.

## Corrections and additions to the pre-study and to D349 (not made there)

- Pre-study `:219-222` ("the DK board file does not enable" the LVDS
  bridge): ST's tree enables it (L:`stm32mp257f-dk.dts:555-578`); D349:546-551
  found the same. U-Boot disables it again without a panel
  (U:`stm32mp2.c:342-349`, `:739`).
- Pre-study Q7 (`:822`): answered above, except the items in "Open questions".
- D349:362 and its step 1 (D349:456-460): the FLEXGEN_27 and FLEXGEN_28
  *enables* go through SCMI even when the rate is kept (rows 9 and 10), and
  the I2C2 kernel clock and the GPIOB/GPIOF bus clocks are SCMI clocks too
  (rows 13 and 15).
- D349:461 ("Pulse PB6"): right, and the reason is that no part of ST's
  chain drives PB6 on a DK: U-Boot's ADV753x detection is EV1-only
  (U:`stm32mp2.c:622-626`).
- **uboot-ltdc-study's premise, refuted against the tags** (issue #1281):
  the study reported no LTDC/DSI/LVDS/I2C2 driver bound on a DK, none of
  `RCC_LTDCCFGR`, `RCC_DSICFGR`, `RCC_I2C2CFGR`, `SYSCFG DISPLAYCLKCR`
  written, and proposed rows 6, 7, 8, 14 as TF-A's or OP-TEE's. The same
  tags checked line by line do not sustain it — the drivers are bound and
  probed on a DK, all four registers are written, and `go` indeed performs
  no teardown, which is why those writes are what our image inherits
  (paragraph "U-Boot's run on a DK"). The corrected rows stand there.
