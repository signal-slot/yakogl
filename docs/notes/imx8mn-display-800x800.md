<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX 8M Nano EVK: the Waveshare 3.4" 800x800 HDMI panel and the DSI-to-HDMI path's mode limits

Which timing Waveshare publishes for its round 3.4-inch 800x800 HDMI panel
(no EDID is published, only a Raspberry Pi `hdmi_timings` line that does not
agree with itself), which mode limits the i.MX 8M Nano's LCDIF, Samsung DSIM
and ADV7535 path applies (mainline v6.12 and NXP linux-imx `lf-6.12.y`, each
limit with file and line), and the ranked hypotheses a board session tests to
find out why an EDID offering only 800x800 at 47.25 MHz (CVT reduced
blanking) and 640x480 got 640x480 on 2026-12-24. Sections 1 to 3 were
written from sources only; section 4 ('On the board') is the board session
that tested them. Issue #7 (ROADMAP stage 5).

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

## 4. On the board

Board session of 2026-12-24 on the i.MX 8M Nano EVK under NXP's demo image
(kernel `6.18.20-2.0.0-gb096ce610e95`, NXP Linux 6.18.20_2.0.0), over the
serial console, record `records/imx8mn/20261224-display-survey/` (raw console
text, the two EDIDs as built, the host model `pms.py` and its output). Nothing
was written to the eMMC or the U-Boot environment and no kernel was changed:
the only changes were run-time ones (`/sys/module/drm/parameters/debug`, the
connector's debugfs `edid_override`, `systemctl restart weston`, two files on
`/run`), all undone at the end. The NanoKVM stayed on Sipeed's 1080P EDID the
whole time (its tools cannot change it, 4.4). Source lines below are NXP
`nxp-imx/linux-imx` tag `lf-6.18.20-2.0.0`, the commit (`b096ce610e95`)
the board's kernel names. A second session on 2026-12-26 (4.6, record
`records/imx8mn/20261226-display-survey/`) repeated 4.2 and the panel's
EDID, and found that the same Weston restart can wedge the display.

### 4.1 The board does not run the drivers section 2 read [observe][sources]

- The display path is bound to **NXP's own drivers**, not mainline's: the
  LCDIF to `imx8mm-lcdif` (`drivers/gpu/drm/imx/lcdif/`, card `imx-drm`), the
  DSI host to `imx_sec_dsim_drv` (`drivers/gpu/drm/imx/sec_mipi_dsim-imx.c`
  over `drivers/gpu/drm/bridge/sec-dsim.c`), the bridge to `adv7511` with
  `adi,dsi-lanes = <4>`. [observe] So the samsung-dsim lines of 2.2 do not
  apply to this image; the ADV7535 lines of 2.1 do (`adv7533.c:136-147`: the
  same two maximums, no minimum).
- The DSI PHY reference (`dsi_phy_ref`) runs at **12 MHz**, not the 24 MHz of
  2.2 (`clk_summary`) [observe]; `PHY_REF_CLK` is 12000 kHz in
  `sec_mipi_dsim-imx.c:41` [sources].
- No fixed mode anywhere: the command line has no `video=` and
  `/etc/xdg/weston/weston.ini` has no `[output]` section, so Weston takes the
  connector's preferred mode. But Weston **keeps its current mode when the
  connector's EDID changes under it** (it stayed at 1920x1080 after an EDID
  change and a reprobe), and takes the new preferred mode only when it starts.
  [observe]

### 4.2 Modes accepted and refused with the KVM's 1080P EDID [observe]

The connector reads the KVM's EDID (`NanoKVM`, preferred 1920x1080 at
148.5 MHz, eight established, two standard and six CTA modes; the same bytes
at the start and at the end of the session). With `drm.debug=0x1e` set at run
time and a forced reprobe:

| Mode | Pixel clock (kHz) | Result | Reason in the log |
| --- | --- | --- | --- |
| 1920x1080 60 (preferred), 1920x1080 50 | 148500 | accepted | |
| 1280x1024 75 / 60 | 135000 / 108000 | accepted | |
| 1280x720 60 / 50 | 74250 | accepted | |
| 1024x768 75 / 60 | 78750 / 65000 | accepted | |
| 800x600 75 / 60 | 49500 / 40000 | accepted | |
| 640x480 75 / 60 | 31500 / 25200 | accepted | |
| 1920x1080 59.94 | 148352 | refused | `CLOCK_RANGE` |
| 1280x720 59.94 | 74176 | refused | `CLOCK_RANGE` |
| 640x480 59.94 (DMT 0x04, VIC 1) | 25175 | refused | `CLOCK_RANGE` |
| 720x400 70 | 28320 | refused | `CLOCK_RANGE` |
| 1920x1080i 50 | 74250 | refused | `NO_INTERLACE` |

The video PLL runs at 148.5 MHz and `disp_pixel` at 148.5 MHz (divider 1)
for the 1920x1080 mode.

### 4.3 Why: the DSIM's exact-PLL rule [sources][observe]

`CLOCK_RANGE` comes from the DSIM bridge's `mode_valid`
(`sec-dsim.c:1638-1667`): when the last bridge is an HDMI bridge with
detect and EDID (the ADV7535), it computes the lane clock
`pixel clock x 24 / 4` (`sec_mipi_dsim_check_pll_out`, `:1248-1311`) and
refuses the mode unless its PLL search (`sec_mipi_dsim_calc_pmsk`,
`:1128-1246`, `k` forced to 0) finds `p`, `m`, `s` with
`m x 12 MHz / (p x 2^s)` equal to it **exactly** (`pms_delta != 0`, `:1661`).
The limits are `p` 1..63 narrowed by Fpref 2..30 MHz to 1..6, `m` 64..1023,
`s` 0..5, VCO 1050..2100 MHz (`drivers/gpu/drm/imx/sec_mipi_pll_1432x.h`).
The other `CLOCK_RANGE` check, `sec_dsim_mode_valid`
(`sec_mipi_dsim-imx.c:214-241`, `clk_round_rate` of a "pixel" clock), does
nothing on this board: the DSI node has no "pixel" clock (its `clock-names`
are `cfg pll-ref apb-root`). The LCDIF's `lcdif_crtc_mode_valid`
(`lcdif/lcdif-crtc.c:230-264`) checks only CEA and DMT modes, against the
video PLL's rounding, and gives `MODE_BAD`, which the log never shows.

The host model in the record, a line-for-line copy of that search, gives
the board's result for all 16 distinct progressive modes above (12 accepted, 4
refused). For pixel clocks from 43.75 to 87.5 MHz (the `s = 2` band, where
800x800 modes fall) it reduces to: **accepted if and only if the pixel clock
in kHz is a multiple of 100 or of 125** (checked over the band in 5 kHz
steps).

| 800x800 timing | Pixel clock | DSIM PLL (model) | Result |
| --- | --- | --- | --- |
| CVT-RB 59.8 Hz (the KVM test of 2026-12-24) | 47.25 MHz | p 2, m 189, s 2, exact | accepted |
| Waveshare `hdmi_timings` as written, 49.09 Hz | 59.4 MHz | p 5, m 594, s 2, exact | accepted |
| Waveshare raster at 60 Hz | 72.6 MHz | p 5, m 726, s 2, exact | accepted (model only; not sent on the board) |

### 4.4 The panel's EDID on the board [observe]

**The KVM's EDID could not be set.** The NanoKVM's MCP server offers only
`cube_screenshot`, `cube_press_keys`, `cube_type_text` and the mouse tools;
none selects or uploads an EDID. So the KVM stayed on Sipeed's 1080P template
throughout, and "the mode the KVM reads with the panel's EDID" could not be
measured.

In its place the board was given the EDIDs at run time through
`/sys/kernel/debug/dri/1/HDMI-A-1/edid_override` (no storage written; undone
with `printf reset`; `echo reset` with a newline is refused with EINVAL):

- **The panel's EDID**, built from Waveshare's `hdmi_timings` (section 1):
  800x800, 59.4 MHz, h 68/32/200, negative syncs, with 640x480 at 59.94 as
  the one established mode. Waveshare's **vertical front porch of 68 lines
  cannot be written into an EDID** detailed timing (the field is 6 bits,
  0..63), so the EDID carries v 63/32/205: the same 1100x1100 raster and
  clock, vsync 5 lines earlier. The connector then offered exactly one mode,
  `"800x800": 49 59400 800 868 900 1100 800 863 895 1100`, with 640x480
  at 25.175 MHz refused (`CLOCK_RANGE`). After a Weston restart the CRTC ran
  that mode: `video_pll` and `disp_pixel` at exactly 59400000 Hz, and the
  DSIM registers (read-only through `/dev/mem`) held PLLCTRL `p 5, m 594,
  s 2` (the model's answer), MDRESOL 800x800 and MVPORCH 63/205.
- **The CVT-RB EDID** of 2026-12-24's KVM test, rebuilt (800x800, 47.25 MHz,
  h 48/32/80, v 3/10/10, +h -v): the connector offered
  `"800x800": 60 47250 800 848 880 960 800 803 813 823`, the CRTC ran it after
  a Weston restart, `video_pll` and `disp_pixel` at exactly 47250000 Hz, DSIM
  PLLCTRL `p 2, m 189, s 2`.
- **What the KVM showed**: with the board sending 800x800 at 59.4 MHz and the
  KVM still presenting its 1080P EDID, `cube_screenshot` answered "screenshot
  capture is temporarily unavailable", then "failed to capture screenshot".
  After the switch to 47.25 MHz the KVM's MCP server refused connections
  (TCP connection refused) and had not come back by the end of the session.
  The board went back to the KVM's own EDID and 1920x1080 at once (the
  connector's EDID hash matched the one read at the start, 12 modes, CRTC at
  1920x1080 148.5 MHz).

### 4.5 The hypotheses of section 3, tested

1. **Display stack does not take the sink's mode**: does not hold as stated
   (no `video=`, no Weston `[output]` mode), but one part does: Weston keeps
   the old mode across an EDID change and switches only when it is started
   again. Not the cause of a refusal.
2. **ADV7535 did not deliver the EDID**: does not hold. The EDID is read
   over the ADV7535 whole (both blocks) and the mode list follows it.
3. **The KVM cannot capture an 800x800 raster**: holds for the KVM on its
   1080P EDID. The board sent 800x800 at both clocks and the KVM gave no
   picture. Whether it captures 800x800 when its own EDID offers it was not
   testable (4.4).
4. **Forced sync polarity**: not tested (nothing on the farm measures the
   polarity on the wire). Correction to 2.2: NXP's DSIM forces the adjusted
   mode to **positive** HS and VS (`sec-dsim.c:1572-1580`), the opposite of
   mainline's.
5. **Pixel clock the video PLL cannot make**: does not hold. The 1443x PLL
   made 59.4 and 47.25 MHz exactly with `disp_pixel` at divider 1.
6. **DSIM PLL cannot hit the lane clock**: this is the rule that refuses
   modes on this board (4.3). It refuses every 59.94 Hz-family clock and
   720x400, but it accepts both 800x800 clocks and the 72.6 MHz variant.

So on this image no driver refuses the panel's timing. The path sends 800x800
at 59.4 MHz (or 47.25 or 72.6 MHz) whenever the connected sink's EDID offers
it as the preferred mode and Weston starts after the sink is connected.
What decides whether the panel's mode is sent:

- The panel's real EDID (still unread) must carry an 800x800 mode whose clock
  in kHz is a multiple of 100 or 125 (4.3). A 59.94 Hz-style clock would be
  refused by `sec-dsim.c:1661` and the next mode in its EDID sent instead.
  If it does not, give the board a corrected EDID at run time through
  `edid_override` or with `drm.edid_firmware=` (a file in the image), not a
  driver change.
- Weston must start after the panel is connected, and the board should
  **boot with the panel connected**. If the sink changes from a wider one
  to the panel while Linux runs, the kernel's fbdev console keeps its
  boot-time 1920-wide framebuffer. It restores that framebuffer onto the
  800x800 mode when Weston closes the DRM device, and NXP's LCDIF then stops
  (4.6). Restarting Weston is therefore not a safe way to pick up the panel.
- Our own driver (the tree's `samsung_dsim.rs`) need not copy NXP's
  exact-PMS refusal. The refusal comes from NXP's choice of `k = 0` (the
  `TODO` at `sec-dsim.c:1158-1163`), not from the hardware.

What 2026-12-24's 640x480 result was cannot be settled from here: its EDID
bytes were not kept, and a rebuilt CVT-RB 800x800 EDID is accepted. The
likely reading, given 4.4, is that the board sent 800x800 and the KVM did
not show it.

### 4.6 Second session, 2026-12-26: confirmed, and a wedge on Weston's exit [observe][sources]

Board session of 2026-12-26 on the same image (kernel
`6.18.20-2.0.0-gb096ce610e95`), serial console, record
`records/imx8mn/20261226-display-survey/` (console lines, the panel EDID as
built with `mkedid.py`, the read-only register reader `rd.py`). Nothing was
written to the eMMC or the U-Boot environment.

- **4.2 holds unchanged.** The connector's EDID read back byte-equal at the
  start and at the end (same hash). With it, `modetest -c` listed the same 12
  modes. With `drm.debug=0x1e` and a reprobe, the same modes were rejected:
  148.352, 74.176, 25.175 (twice) and 28.32 MHz with `CLOCK_RANGE`, and
  1920x1080i 50 with `NO_INTERLACE`. `dsi_phy_ref` is again 12 MHz, and
  `video_pll` and `disp_pixel_clk` are at 148.5 MHz.
- **The panel's EDID gives the same single mode.** The EDID was built again
  from Waveshare's timing (v 63/32/205, 640x480 at 59.94 established, a range
  descriptor) and given through `edid_override`. The 1080P modes went
  `STALE`, 640x480 at 25.175 MHz was `CLOCK_RANGE`, and the one mode offered
  was `800x800 49.09 800 868 900 1100 800 863 895 1100 59400 nhsync nvsync`,
  preferred.
- **Restarting Weston wedged the display.** Weston did not stop on SIGTERM:
  systemd killed it after 90 s, and the next start hung in `chvt 7` in D
  state. The first error is `[CRTC:35:crtc-0] vblank wait timed out`
  (`drm_atomic_helper.c:1918`). It came from Weston's `close()` of the DRM
  device: `drm_release`, then `drm_fbdev_client_restore`,
  `drm_fb_helper_lastclose` and `drm_fb_helper_hotplug_event`, then the
  fbdev client's modeset to the new 800x800 mode, then
  `lcdif_drm_atomic_commit_tail`. Every later commit timed out
  (`flip_done timed out` every 10 s).
  `video_pll` and `disp_pixel_clk` stood at exactly 59.4 MHz, and the LCDIF's
  interrupt count stopped moving.
- **Why the LCDIF stopped** (its registers, read-only through `/dev/mem`):
  CTRL has RUN set, CUR_FRAME_DONE never sets, UNDERFLOW is set, and STAT has
  both FIFOs empty and BUSY clear. VDCTRL0..2 hold the panel's timing (vsync
  32, vertical period 1100, hsync 32, horizontal period 1100), but
  TRANSFER_COUNT holds **V 800, H 1920**: an active line of 1920 pixels in a
  1100-pixel line. The DSIM held MDRESOL 800x800 and MVPORCH 63/205. The H
  count is the fbdev framebuffer's width, written there by NXP's
  crop path. `lcdif_plane_atomic_update` (`lcdif/lcdif-plane.c:152-163`)
  takes `crop` when the plane's `src_w` (800) differs from the framebuffer's
  stride in pixels (1920, the fbdev framebuffer made at boot for the 1080P
  sink). `lcdif_set_fb_hcrop` (`drivers/gpu/imx/lcdif/lcdif-common.c:396-408`)
  then writes the stride into TRANSFER_COUNT's H count and VDCTRL4's
  H_VALID_DATA_CNT. Any mode whose horizontal total is shorter than the
  framebuffer's stride cannot run this way. [sources]
- Putting the KVM's EDID back (`edid_override` reset) gave the 1080P mode
  list again, but the queued commits did not move the CRTC off 59.4 MHz in
  five minutes, with PID 1 among the processes in D state. The board was
  rebooted with sysrq (`s`, `u`, `b`), not by cutting power. After the
  reboot: the same EDID hash, 12 modes, the CRTC at 1920x1080 148.5 MHz,
  Weston active, no DRM errors, and the KVM showing Weston's desktop.

What 2026-12-24's successful restart (4.4) did differently is not known from
its record. Either way the panel's mode is safe from the first modeset at
boot with the panel attached, because the fbdev framebuffer is then made at
800x800. A sink changed to the panel while Linux runs is not safe.

**Request for a person** (the one step that needs the real panel): connect
the Waveshare panel's HDMI input to J801's HDMI output in place of the
NanoKVM, and its USB-C (power and touch) to a 5 V USB supply. A later
session then reads its EDID from `/sys/class/drm/card1-HDMI-A-1/edid` over
the serial console, and a person says whether it lights. Put the NanoKVM
back afterwards.
