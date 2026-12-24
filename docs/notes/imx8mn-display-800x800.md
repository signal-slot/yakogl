<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX 8M Nano EVK: the Waveshare 3.4" 800x800 HDMI panel and the DSI-to-HDMI path's mode limits

Which timing Waveshare publishes for its round 3.4-inch 800x800 HDMI panel
(no EDID is published, only a Raspberry Pi `hdmi_timings` line that does not
agree with itself), which mode limits the i.MX 8M Nano's LCDIF, Samsung DSIM
and ADV7535 path applies (mainline v6.12 and NXP linux-imx `lf-6.12.y`, each
limit with file and line), and the ranked hypotheses a board session tests to
find out why an EDID offering only 800x800 at 47.25 MHz (CVT reduced
blanking) and 640x480 got 640x480 on 2026-12-24. Written from sources only;
no board was touched. Issue #7 (ROADMAP stage 5).

## 1. The panel's own timing, from Waveshare's documents

Sources read on 2026-12-24:

- Product page `https://www.waveshare.com/3.4inch-800x800-lcd.htm`
  (SKU 27478): resolution 800x800, display interface HDMI, touch over USB
  Type-C. It lists **no** refresh rate, supported HDMI timings, pixel clock
  or EDID, and links no datasheet or timing file; it points to the wiki.
- Wiki `https://www.waveshare.com/wiki/3.4inch_800x800_LCD`, sections
  "Parameters" (table: Resolution 800x800 pixels, Refreshing Rate 60 Hz,
  Display Interface "Standard HDMI Interface", display area 87.60 x 87.60 mm),
  "User Guide > Working with Raspberry Pi > Software Setting" step 2 and
  "Working with PC > Support Windows" ("Windows will automatically recognize
  the display function"). The wiki's "Resource" section holds a 3D drawing and
  third-party projects only.

**Waveshare publishes no EDID dump.** The only timing is the Raspberry Pi
`config.txt` text of "Software Setting" step 2:

```
hdmi_group=2
hdmi_mode=87
hdmi_force_hotplug=1
hdmi_timings=800 0 68 32 200 800 0 68 32 200 0 0 0 60 0 59400000 0
```

Read in the Raspberry Pi firmware's field order (h_active, h_sync_polarity,
h_front_porch, h_sync_pulse, h_back_porch, the same five for v, then
v_sync_offset_a, v_sync_offset_b, pixel_rep, frame_rate, interlaced,
pixel_freq, aspect_ratio). That order is the firmware's convention, not stated
on Waveshare's page, and this session could not re-read Raspberry Pi's own
text (its page was too long for the fetch tool): treat the mapping as
unverified. Under it:

| Item | Value | Source |
| --- | --- | --- |
| h active / front porch / sync / back porch | 800 / 68 / 32 / 200 (total 1100) | wiki, Software Setting step 2 |
| v active / front porch / sync / back porch | 800 / 68 / 32 / 200 (total 1100) | same line |
| sync polarity (h, v) | 0, 0 (negative in the firmware's convention) | same line |
| pixel clock | 59.400 MHz | same line, 16th field |
| frame_rate field | 60 | same line; wiki "Parameters": 60 Hz |
| interlaced | 0 | same line |

**The line does not agree with itself.** 1100 x 1100 pixels at 59.4 MHz is
49.09 Hz; 60 Hz at that raster needs 72.6 MHz. Either the frame_rate field is
only a label and the panel runs at about 49 Hz, or the porches are not what
the mapping above says. Waveshare gives no other number to settle it. The
v-front-porch and v-back-porch of 68 and 200 lines are unusually large for a
square panel, which suggests the line was tuned for the Raspberry Pi
firmware, not copied from the panel's EDID. Whether the panel accepts other
modes is not stated anywhere on either page; Windows is said to recognise it
over HDMI (so it presents some EDID), and the Raspberry Pi line forces
`hdmi_group=2` (DMT) `hdmi_mode=87` (custom), which says a Pi did not get a
usable mode by itself without the line.

The CVT timing (800x800, 59.8 Hz, 47.25 MHz) in the KVM's EDID is not the
panel's timing and is not used here except as the thing the board was asked
to send.

**What a board session must read from the panel** once a person connects it
to the board's HDMI (or to any host that can read DDC):

1. Its EDID over DDC, whole 128-byte base block and every extension block
   (`cat /sys/class/drm/card*-HDMI-A-1/edid`, or `i2cdump` on the DDC at
   0x50): the detailed timing descriptors (pixel clock, h/v active, blanking,
   sync offset and width, sync polarity flags), the established and standard
   timing bits, the monitor range limits descriptor (min/max h and v rates,
   max pixel clock), and the CTA-861 block's video data blocks if any.
2. Whether the first detailed descriptor is the preferred mode and whether
   it is 800x800 or something the panel scales (a 1080p or 720p input
   scaled into the round 800x800 glass would explain the 60 Hz label).
3. The mode the kernel then lists (`modetest -c`, `drm_info`), to compare
   with the EDID.
4. Whether the panel lights with the `hdmi_timings` mode above, using the
   timing both as written (59.4 MHz) and with a 72.6 MHz clock for 60 Hz.

## 2. The path's limits

The path (i.MX 8M Nano reference manual, as the drivers' own comments cite it)
is LCDIF -> DSIM (Samsung MIPI DSI host) -> NXP's DSI-to-HDMI adapter on J801
with an ADV7535 -> HDMI connector. References below are mainline Linux
`v6.12` (tag) and NXP `nxp-imx/linux-imx` branch `lf-6.12.y` (tip
`df24f9428e38` on 2025-11-21). The release the board runs is not yet known
(the survey item records it); `lf-6.12.y`'s `samsung-dsim.c` is
byte-identical to mainline v6.12's, so the DSIM lines are the same for both.

### 2.1 ADV7535 (drivers/gpu/drm/bridge/adv7511/)

- `adv7533.c:103-117` (mainline) / `adv7533.c:133-147` (lf-6.12.y)
  `adv7533_mode_valid`: refuses `mode->clock > info->max_mode_clock_khz`
  (line 110 / 140) and `mode->clock * bpp > info->max_lane_freq_khz *
  num_dsi_lanes` (line 114 / 144), both `MODE_CLOCK_HIGH`. It has **no
  minimum**, no size check and no polarity check.
- `adv7511_drv.c:1405-1414` (mainline) / `1505-1514` (lf-6.12.y)
  `adv7535_chip_info`: `max_mode_clock_khz = 148500`, `max_lane_freq_khz =
  891000`. (ADV7533, for comparison: 80000 and 800000, `1395-1403`.)
  `adv7511_drv.c:936-946` routes a DSI part to `adv7533_mode_valid`; the
  plain ADV7511 limit of 165000 kHz (`adv7511_drv.c:722-727`) does not apply.
- `adv7533.c:169-179` (mainline) `adv7533_parse_dt` reads `adi,dsi-lanes`
  (1..4); lf-6.12.y (`adv7533.c:205-213`) requires 2..4. The clock divider
  register 0x16 is written from `clock_div_by_lanes[] = { 6, 4, 3 }` for
  2, 3, 4 lanes (`adv7533.c:32,42-43` mainline; `adv7533.c:75,88-89` lf-6.12.y).
- `adv7533.c:159-161` (mainline) / `adv7533.c:189-` (lf-6.12.y, same flags)
  `adv7533_attach_dsi`: `MIPI_DSI_MODE_VIDEO | MIPI_DSI_MODE_VIDEO_SYNC_PULSE
  | MIPI_DSI_MODE_NO_EOT_PACKET | MIPI_DSI_MODE_VIDEO_HSE`, RGB888: **sync
  pulse mode, no burst flag**, 24 bits per pixel.
- The bridge programs the mode's blanking into its own timing generator
  (`adv7533.c:28-63` mainline: htotal, hsw, hfp, hbp, vtotal, vsw, vfp, vbp
  from `curr_mode`). The ADV7535's datasheet minimum pixel clock is not in
  the driver and is not read here; it is a board-session question (below).

### 2.2 DSIM (drivers/gpu/drm/bridge/samsung-dsim.c)

All line numbers are identical in both trees.

- `imx8mm_dsi_driver_data` (`samsung-dsim.c:491-510`), used for the Nano
  (`:519-520`; the Nano's node says `"fsl,imx8mn-mipi-dsim",
  "fsl,imx8mm-mipi-dsim"`, `imx8mn.dtsi:1087`): `max_freq = 2100`,
  `min_freq = 1050` (MHz, VCO), `pll_fin_min = 2`, `pll_fin_max = 30`
  (MHz), `m_min = 64`, `m_max = 1023`.
- `samsung_dsim_pll_find_pms` (`:564-615`): tries p in
  [ceil(fin/30 MHz), fin/2 MHz], s in 0..5, m = fout*(p<<s)/fin, and keeps
  only m in [64, 1023] with the VCO `m*fin/p` in [1050, 2100] MHz; the
  output is VCO / 2^s. With the 24 MHz reference of `imx8mn.dtsi:1167-1170`
  (`assigned-clock-rates` for `IMX8MN_CLK_DSI_PHY_REF`), the lowest and
  highest HS clocks it can make are about 1050/32 = 33 MHz and 2100 MHz.
  If no (p, m, s) fits it fails with "failed to find PLL PMS" (`:649-651`).
- The HS lane clock asked for (`:709-715`): `pix_clk * bpp / lanes`, unless
  the dts gives `samsung,burst-clock-frequency` (`:1878-1883`). The EVK
  dts do not give it, so the lane rate follows the pixel clock; a mode with
  too small a pixel clock lands under the PLL's 33 MHz floor only below
  about 4 x 33 / 24 = 5.5 MHz pixel clock.
- `samsung_dsim_atomic_check` (`:1579-1631`): for `DSIM_TYPE_IMX8MM`, which
  the Nano uses (`:1601-1603`), it **forces the adjusted mode to
  negative HS/VS** (clears `PHSYNC|PVSYNC`, sets `NHSYNC|NVSYNC`) whatever
  the sink's EDID says, because the glue logic inverts them; and when `lanes
  > 1` it raises `hsync_start/hsync_end/htotal` so the front porch is a
  multiple of the lane count (`:1619-1627`). There is **no `mode_valid`
  in the DSIM** bridge ops (`:1651-1662`): it filters nothing.
- The sync-pulse display-mode setup converts porches to byte clocks
  (`:985-1000`).
- Escape clock from `samsung,esc-clock-frequency`, 10 MHz in
  `imx8mn-evk.dtsi:358` (mainline).

### 2.3 LCDIF and the video PLL

- `lcdif_kms.c:540` `clk_set_rate(lcdif->clk, m->clock * 1000)`: the pixel
  clock is requested exactly from the "pix" clock of
  `imx8mn.dtsi:1068-1085` (`IMX8MN_CLK_DISP_PIXEL_ROOT`), no mode filter in
  `lcdif_kms.c`/`lcdif_drv.c` (`grep mode_valid` finds none); the display
  size limits are `LCDIF_MIN/MAX_XRES/YRES` (`lcdif_drv.c:195-198`; their
  values are in `lcdif_drv.h`, not read here, far from 800).
- `disp_pixel` is a composite clock with `CLK_SET_RATE_PARENT`
  (`clk-imx8mn.c:473`), its parents include `video_pll_out`
  (`clk-imx8mn.c:106`), and `video_pll` is `imx_clk_hw_pll14xx(...,
  &imx_1443x_pll)` (`clk-imx8mn.c:361`) from a 24 MHz-class reference
  (`:352`). The dts parks `DISP_PIXEL` on `VIDEO_PLL1_OUT` at 24 MHz
  (`imx8mn.dtsi:1166-1181`).
- The 1443x PLL has a four-row static table (1039.5, 650, 594, 519.75 MHz,
  `clk-pll14xx.c:62-67`) and otherwise computes (p, m, s, k) itself
  (`:128-198`: p 1..63, m 64..1023, s 0..6, k -32768..32767), so a 47.25 or
  59.4 MHz pixel clock, or 8x or 16x of them if the composite divider needs
  it, can be made with k set; the exact result depends on the composite
  divider's choice, which has to be read on the board (`clk_summary`).
- The EVK dts: LCDIF and DSIM enabled (`imx8mn-evk.dtsi:353-370` mainline,
  `:413-426` lf-6.12.y); ADV7535 at I2C 0x3d with **`adi,dsi-lanes = <4>`**
  (`imx8mn-evk.dtsi:224-230` mainline, `:277-282` lf-6.12.y; lf-6.12.y
  adds `adi,addr-cec = <0x3b>`); DSIM output `data-lanes = <1 2 3 4>`
  (`imx8mn-evk.dtsi:365-368` mainline).

### 2.4 Which limit applies to which mode

| Reason a mode could be refused or replaced | CVT 800x800, 47.25 MHz (the KVM's EDID) | Waveshare's `hdmi_timings`, 59.4 MHz |
| --- | --- | --- |
| ADV7535 `max_mode_clock_khz` 148500 (`adv7533.c:110`) | passes | passes |
| ADV7535 lane rate: clock x 24 <= 891000 x 4 (`adv7533.c:114`): 1.134e6 vs 3.564e6 | passes | passes (1.426e6) |
| ADV7535 minimum clock | no check in the driver; datasheet not read | same |
| DSIM HS clock = clock x 24 / 4 = 283.5 / 356.4 MHz, needs VCO in 1050..2100 (`:588-596`) at 24 MHz reference | passes with s = 2 (VCO 1134), p = 2, m = 94 gives 282 MHz, about 0.5 % low | passes with s = 2 (VCO 1426), a nearby (p, m) exists |
| DSIM `m` in [64,1023], `p` in 1..12 | passes | passes |
| DSIM forced negative syncs (`:1601-1603`) | CVT-RB wants +hsync -vsync: the output is -/-, differing from the EDID's flags | the line's polarity 0 is negative; matches |
| DSIM front porch multiple of lane count (`:1619-1627`) | hfp 48 = 12 x 4, unchanged | hfp 68 = 17 x 4, unchanged |
| LCDIF pixel clock from video PLL (`lcdif_kms.c:540`, `clk-pll14xx.c:128-198`) | not refused by a limit; exact rate depends on the composite divider | same |
| Total timing sanity (frame rate) | 59.8 Hz by construction | 49.09 Hz at 1100 x 1100 and 59.4 MHz, 60 Hz needs 72.6 MHz (section 1): the panel's tolerance is unknown |

No limit in these sources refuses either mode: every driver-side check is a
maximum, and 47.25 and 59.4 MHz are far below all of them. A refusal at the
driver level is therefore not expected; the cause is probably above the
drivers (which mode the image's display stack asks for) or below them (the
EDID never read, or the sink's capture), which the hypotheses cover.

## 3. What must change for the panel's mode to be sent: hypotheses

Ranked by evidence, for the display-survey board session. Each names its test.

1. **The image's display stack does not take the mode from the connected
   sink's EDID.** On 2026-12-24 the KVM first showed a 1920x1080 Yocto splash
   (the board's own output with the KVM's earlier EDID), and the new EDID
   offered no 1080p: a splash or compositor configured for a fixed mode
   (a `video=` kernel parameter, a U-Boot-set mode, a weston/DRM config)
   falls back when that mode is absent, and 640x480 is the other mode in the
   EDID. Test: `cat /proc/cmdline`, U-Boot `printenv` for `video`/`mmcargs`,
   the compositor's config, `modetest -c` on the board, then ask for 800x800
   explicitly (`modetest -s <connector>:800x800` or
   `video=HDMI-A-1:800x800@60`).
2. **The ADV7535 did not deliver the new EDID** (DDC read failure, HPD or the
   KVM's EDID timing): the driver then lists only fallback modes, and
   640x480 is among them. Test: read `/sys/class/drm/*HDMI-A-1/edid` and
   `status`; check the connector's mode list against the KVM's EDID; the
   NXP tree sets the EDID and CEC I2C addresses explicitly
   (`adv7511_drv.c:1350-1371` in lf-6.12.y, `adi,addr-cec` in the dts), and a
   wrong address would show as a failed EDID read. If it fails, the fix is a
   dts address or HPD change, not a timing change.
3. **The sink (the KVM's HDMI input) cannot capture a non-CEA, non-DMT
   800x800 raster**, so "HDMI error" is the KVM's, not the board's, while the
   board did send 800x800. Test: read the board's mode and the DSIM and
   ADV7535 registers while the KVM shows the error, and give the KVM an EDID
   with 800x800 plus a standard mode; or use the panel itself.
4. **Forced negative sync polarity** (`samsung-dsim.c:1601-1603`) against a
   sink that insists on CVT-RB's +hsync -vsync. Weak for the panel (its
   timing is negative/negative) and for a monitor that locks on any
   polarity; test by comparing captured sync polarity, patch by making the
   Nano keep the EDID's flags (a driver change, not for this note).
5. **Pixel clock the video PLL or composite divider cannot make exactly**
   (47.25 or 59.4 MHz), so the rate lands off and the sink loses lock.
   Test: `clk_summary` for `video_pll`, `disp_pixel`; if the rate is far
   off, set `assigned-clock-rates` of `DISP_PIXEL` (`imx8mn.dtsi:1166-1181`)
   or choose a mode whose clock divides a table PLL rate, for example
   594 MHz / 10 = 59.4 MHz exactly (`clk-pll14xx.c:64` is the 594 MHz row,
   so 59.4 MHz is reachable as a table rate divided by 10).
6. **DSIM PLL cannot hit the lane clock**: not expected, section 2.4 finds a
   solution for both clocks; test with the debug line "hs_clk = ..." the
   DSIM prints (`:731`) and the PMS line (`:653`).

What to change if hypotheses 1 or 2 hold, and the panel's own timing is
needed because its EDID is not as Waveshare's line suggests: give the kernel
the EDID read from the panel (`drm.edid_firmware=HDMI-A-1:<file>` with the
file in the image's firmware directory) or a `video=HDMI-A-1:800x800@60`
parameter, and for the panel's `hdmi_timings` as written a modeline of
`59.40 800 868 900 1100 800 868 900 1100 -hsync -vsync` (derived from the
wiki's numbers with the mapping of section 1, to be replaced by the real
EDID), then confirm the pixel clock actually reaches 59.4 MHz.

Open points the board session closes: the panel's EDID; the ADV7535's
datasheet minimum pixel clock; the kernel release the board runs; the values
of `LCDIF_MIN_XRES` and friends (not expected to matter at 800).
