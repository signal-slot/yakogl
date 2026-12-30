<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX 8M Nano EVK: the Waveshare 3.4" 800x800 HDMI panel and the DSI-to-HDMI path's mode limits

The timing of Waveshare's round 3.4-inch 800x800 HDMI panel (its EDID, read
from the panel on 2026-12-27; Waveshare publishes only a Raspberry Pi
`hdmi_timings` line that is wrong), which mode limits the i.MX 8M Nano's LCDIF, Samsung DSIM
and ADV7535 path applies (mainline v6.12 and NXP linux-imx `lf-6.12.y`, each
limit with file and line), and the ranked hypotheses a board session tests to
find out why an EDID offering only 800x800 at 47.25 MHz (CVT reduced
blanking) and 640x480 got 640x480 on 2026-12-24. Sections 1 to 3 were
written from sources only; section 4 ('On the board') is the board session
that tested them, and 4.7 is the panel itself on our own driver (issue
#33916). Section 5 compares our 800x800 signal with NXP's Linux's for the same
EDID mode, register for register, and says which differences the tree
removed. Issue #7 (ROADMAP stage 5).

## 1. The panel's own timing, from its EDID

Read on 2026-12-27 from the EVK's Linux 6.18
(`/sys/class/drm/card1-HDMI-A-1/edid`) with the panel on the EVK's HDMI
connector: a base block and one CTA-861 extension, monitor name `WSD034`. The
bytes are the test data `driver/rust/src/ip/edid/wsd034.rs`, and a test of
`ip::edid` parses them to this mode:

| Item | Value |
| --- | --- |
| preferred mode | 800x800 at 60 Hz, 59.400 MHz |
| h front porch / sync / back porch | 68 / 32 / 200 (total 1100) |
| v front porch / sync / back porch | 16 / 4 / 80 (total 900) |
| sync polarity | -hsync -vsync |
| range limits | 20 to 120 Hz vertical, 290 MHz pixel clock |
| CTA-861 video data block | VICs 4, 19, 3, 2, 7, 6, 1 |

The extension repeats the same detailed timing four times.

**The VIC list is not true of the glass.** 1280x720 sent by the EVK left the
panel dark: it shows 800x800 and nothing else, so a fixed 1920x1080 fallback
is a dark panel. While it gets no video it accepts, it drops HPD for about
0.5 s every 20 s or so; that stops once a picture is accepted.

**What was believed before, and why it was wrong.** Waveshare publishes no
EDID (product page `https://www.waveshare.com/3.4inch-800x800-lcd.htm` and
wiki `https://www.waveshare.com/wiki/3.4inch_800x800_LCD`, read on
2026-12-24). The wiki's only timing is a Raspberry Pi line:

```
hdmi_timings=800 0 68 32 200 800 0 68 32 200 0 0 0 60 0 59400000 0
```

It gives the vertical porches as 68/32/200, the horizontal ones again. That is
49.09 Hz at 59.4 MHz and not the 60 Hz it states, and a vertical front porch
of 68 does not fit an EDID's 6-bit field. The horizontal numbers, the clock
and the polarity are the panel's; the vertical ones are not. Until 2026-12-27
this note, the tests and the two board sessions of section 4 used that line
(as v 63/32/205 where an EDID was needed).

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
| Total timing sanity (frame rate) | 59.8 Hz by construction | 49.09 Hz at the line's 1100 x 1100; the panel's EDID has 1100 x 900, 60 Hz (section 1) |

No limit in these sources refuses either mode: every driver-side check is a
maximum, and 47.25 and 59.4 MHz are far below all of them. A refusal at the
driver level is therefore not expected; the cause is probably above the
drivers (which mode the image's display stack asks for) or below them (the
EDID never read, or the sink's capture), which the hypotheses cover.

## 3. What must change for the panel's mode to be sent: hypotheses

Ranked by evidence, for the display-survey board session. Each names its test.
Written before the panel's EDID was read (section 1).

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

The panel's own mode as a modeline, from its EDID:
`59.40 800 868 900 1100 800 816 820 900 -hsync -vsync`.

Open points: the ADV7535's datasheet minimum pixel clock; the values of
`LCDIF_MIN_XRES` and friends (not expected to matter at 800).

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
the board's result for every distinct progressive mode above, accepted or
refused. For pixel clocks from 43.75 to 87.5 MHz (the `s = 2` band, where
800x800 modes fall) it reduces to: **accepted if and only if the pixel clock
in kHz is a multiple of 100 or of 125** (checked over the band in 5 kHz
steps).

| 800x800 timing | Pixel clock | DSIM PLL (model) | Result |
| --- | --- | --- | --- |
| CVT-RB 59.8 Hz (the KVM test of 2026-12-24) | 47.25 MHz | p 2, m 189, s 2, exact | accepted |
| Waveshare `hdmi_timings` as written, 49.09 Hz | 59.4 MHz | p 5, m 594, s 2, exact | accepted |
| Waveshare raster at 60 Hz | 72.6 MHz | p 5, m 726, s 2, exact | accepted (model only; not sent on the board) |

### 4.4 An EDID built from Waveshare's line on the board [observe]

The panel's real EDID is in section 1; this session did not have it.

**The KVM's EDID could not be set.** The NanoKVM's MCP server offers only
`cube_screenshot`, `cube_press_keys`, `cube_type_text` and the mouse tools;
none selects or uploads an EDID. So the KVM stayed on Sipeed's 1080P template
throughout, and "the mode the KVM reads with the panel's EDID" could not be
measured.

In its place the board was given the EDIDs at run time through
`/sys/kernel/debug/dri/1/HDMI-A-1/edid_override` (no storage written; undone
with `printf reset`; `echo reset` with a newline is refused with EINVAL):

- **The panel's EDID as then believed**, built from Waveshare's `hdmi_timings` (section 1):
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
   mainline's. The register at the LCDIF is the same in both trees; the rule
   is in 4.7.
5. **Pixel clock the video PLL cannot make**: does not hold. The 1443x PLL
   made 59.4 and 47.25 MHz exactly with `disp_pixel` at divider 1.
6. **DSIM PLL cannot hit the lane clock**: this is the rule that refuses
   modes on this board (4.3). It refuses every 59.94 Hz-family clock and
   720x400, but it accepts both 800x800 clocks and the 72.6 MHz variant.

So on this image no driver refuses the panel's timing. The path sends 800x800
at 59.4 MHz (or 47.25 or 72.6 MHz) whenever the connected sink's EDID offers
it as the preferred mode and Weston starts after the sink is connected.
What decides whether the panel's mode is sent:

- The clock in kHz must be a multiple of 100 or 125 (4.3), or
  `sec-dsim.c:1661` refuses the mode. The panel's 59.4 MHz is (section 1).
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
- **The EDID as then believed gives the same single mode.** It was built again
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

### 4.7 The panel on our own driver, 2026-12-27: what the chain had wrong [observe][sources]

The panel was connected to the EVK's HDMI output. Linux shows its mode; the
tree's chain (`soc::imx8mn::display`) left it dark until the following were
right. Sources: `nxp-imx/linux-imx` tag `lf-6.18.20-2.0.0` (the board's
kernel) as "NXP", mainline v6.12.

- **The kind of video mode is the bridge's to say.** The ADV7535 asks its host
  for video, sync pulses, no EoT packet and HSE packets (NXP `adv7533.c:188-189`,
  mainline `:159-160`). The chain sent sync events. DSI_CONFIG `SyncInform`
  (bit 27) alone gives and takes the picture on the board; EoT (28) and HSE
  (23) made no difference there and are set because the bridge asks for them.
  In the tree: `adv7535::DSI_MODE_FLAGS`, obeyed by `samsung_dsim::config`.
- **The LCDIF's sync polarity is the DSIM's input, not the sink's.** The DSIM
  takes active-high signals, and the glue between the blocks on the 8M Mini and
  Nano inverts, so the LCDIF drives HS, VS and DE active low for every mode:
  mainline forces it (`samsung-dsim.c:1587-1603`), NXP turns the mode positive
  in the DSIM (`sec-dsim.c:1568-1590`) and inverts in the LCDIF
  (`lcdif-common.c:69-73,470-494`). The chain had taken only NXP's second half.
  A DSI link carries no sync level; the ADV7535 makes the polarity on the HDMI
  side, main map 0x17 bit 6 (vsync) and bit 5 (hsync), set for a negative sync
  (NXP `adv7511_drv.c:667-673,753-754`). Mainline leaves them 0.
- **Four lanes for every mode.** The rule "3 lanes up to 80 MHz" was written
  for the ADV7533 (Linux `62b2f026cd8e`) and removed from mainline
  (`9a0cdcd6649b`) and from NXP's tree (`0b259ad083d9`). ST's v6.6 tree, which
  the ADV7535 port follows, still has it. The panel was dark on 3 lanes. Three
  lanes in sync-pulse mode from the start were not tried, so the board does not
  say that the part cannot do it.
- **The LCDIF already runs when our image starts**; it is stopped before it is
  programmed (`ip::elcdif`, rule 1). This was first put down to the Linux
  before the warm reboot; the evidence points to U-Boot's video (4.9).
- **An EDID read can fall into one of the panel's HPD drops** (section 1). It
  is read once HPD has been high for 100 ms, and retried.

The ADV7535's own test pattern (DSI map 0x55 = 0x80) shows on the panel
whatever the DSIM sends: it tells the HDMI side from the DSI side.

### 4.8 The panel's mode sent from its own EDID, 2026-12-27 [observe]

Board session of plan #598's item panel-mode-session, record
`tools/cts/log/2026-12-27-imx8mn-panelmode-a1dc8b63/`. Nothing was written to
the board's storage.

- **Which EDID.** The panel's own EDID, read from the panel on the EVK's HDMI
  output (section 1), not one built from Waveshare's published timing. The
  item meant to put that EDID on the NanoKVM and read the mode on the KVM's
  input. That was not done: the EVK's HDMI output had the panel itself on it,
  not the KVM, and the KVM's tools cannot set an EDID (4.4). The KVM's EDID
  was not changed.
- **Why the earlier offers were refused.** No driver refused 800x800 on this
  path. With NXP's Linux the KVM on its 1080P EDID could not capture the
  800x800 the board sent (4.4, 4.5 item 3). Our chain left the panel dark
  until the four points of 4.7 were right.
- **What changed.** The sink is now the panel, and its EDID gives one
  preferred detailed timing, 800x800 at 59.4 MHz, -hsync -vsync, 1100 x 900
  (section 1). Our chain carries the 4.7 fixes. The display image reads that
  EDID through the ADV7535 and fits the mode. It then drives the mode on four
  lanes: `display: mode 800x800@59400000 from edid, fit ok`, then `adv7535:
  up, 800x800 at 59400000 Hz, 4 lanes`. NXP's Linux, booted with the panel
  attached, runs the same mode (`800x800 60.00`, 59400 kHz, `nhsync nvsync`).
  Its video PLL and pixel clock are at exactly 59.4 MHz.
- **What is not shown.** These are the board's own reports. No capture
  device read the HDMI signal, and nobody looked at the panel in this session.
- **The test data differs from the bytes read here** in one byte.
  `driver/rust/src/ip/edid/wsd034.rs` has CTA-861 byte 3 at `0x40`, and the
  board read `0x70`. The checksum differs to match. The detailed timings are
  the same.

### 4.9 The cold start, 2026-12-29: DISPMIX's handshake needs the block control's bus [sources][observe]

**The failure.** From a cold start, on a boot chain whose U-Boot does not
bring the display up, `imx8mn_display800` stopped with `failed at stage 2
(errno -116)` in both runs
(`tools/cts/log/2026-12-28-imx8mn-display-b5b51ed7/`). Stage 2 is the power-up
of DISPMIX. At that U-Boot's prompt `GPC_PU_PWRHSK` read 0x00FFFFFF: the
handshake request (bit 7) set, the acknowledge (bit 25) clear. A read of
DISPLAY_BLK_CTRL (0x32E28000) there hung the board.

**The cause.** `soc::imx8mn::display` waited for the ADB400 acknowledge before
it set DISPLAY_BLK_CTRL's bus bit (bit 8 of `CLK_EN` and `SFT_RSTN`), and the
acknowledge does not come without that bus clock:

- Linux v6.12 `drivers/pmdomain/imx/gpcv2.c:384-395` has the wait commented
  out: it "needs the BLK-CTL module BUS clk-en bit being set". The bits are set
  by the block control's power-on notifier,
  `drivers/pmdomain/imx/imx8m-blk-ctrl.c:594-617` (`CLK_EN`, `SFT_RSTN`, 5 us).
- NXP's BL31 (`nxp-imx/imx-atf` at `0779f89a5`, the commit the board's BL31
  names) `plat/imx/imx8m/imx8mn/gpc.c:61-87` waits for the power-up request to
  clear, writes 0x100 to 0x32E28000 and 0x32E28004, then sets the handshake
  request and polls the acknowledge.

The failed runs did not say which of the two waits expired, so on the board
this cause is an inference, not a measurement.

**Why the earlier runs passed.** Each recorded run of 2026-12-27 started from NXP's
U-Boot of 2026-06-02, which had printed `Video Link 0 (1920 x 1080)` through
`lcdif@32e00000`, `dsi@32e10000` and `adv7535@3d` before our image
started (`2026-12-27-imx8mn-display-9310851d/console.txt`,
`2026-12-27-imx8mn-panelmode-a1dc8b63/console.txt`). DISPMIX was up and its bus
clock on. The LCDIF that ran at our image's entry (`elcdif: running at entry,
stopping it`) is then most likely that U-Boot's too, not the one of the Linux
before the reboot: SPL and U-Boot ran in between. No register was read between
the two to prove it.

**The fix.** `gpc::power_up` maps the domain, sends the request and waits until
it clears, clears `PCR`, waits 5 us, sets the handshake request, releases the
bus (`disp_clk::bus_release`: `CLK_EN` bit 8, `SFT_RSTN` bit 8, 5 us, Linux's
order; BL31 has the two writes the other way round) and only then polls the
acknowledge. The bounds of both waits are unchanged (1 ms). The block control
is not accessed before the request has cleared. A wait that expires prints one
line with the GPC's registers, and does not read the block control:

```
display: dispmix power-up request not cleared in 1000 us: MAPPING .. PUP_REQ .. PWRHSK .. PGC_CTRL ..
display: dispmix handshake not acknowledged in 1000 us: MAPPING .. PUP_REQ .. PWRHSK .. PGC_CTRL ..
```

A warm start, with the domain already up, takes the same path; the bits it
sets are set already. The host tests' register model now gives the acknowledge
only with the request and both bus bits, and the old order fails against it
(`a_cold_dispmix_is_acknowledged_only_with_both_bus_bits`).

**On the board [observe].** On 2026-12-29 an `imx8mn_display800` image
with this order was started twice, each time from a cold
start (record `tools/cts/log/2026-12-29-imx8mn-display-06f8cfba/`): no `Video
Link 0` from U-Boot, no `elcdif: running at entry`, and at the prompt
`GPC_PU_PWRHSK` read 0x00F7FFFF, DISPMIX's request set and its acknowledge
(bit 25) clear. Both runs passed stage 2 and came up at 800x800 from the
panel's EDID. So the new order works on the board. The runs do not show which
of the two waits had expired in the failed runs of 2026-12-28.

The farm's camera saw the panel lit with our picture (the sample's
`src/pattern.c`; looked at, not a pixel compare). The panel can light late: in
one run it was still dark some seconds after the `up` line and lit in a later
picture (the times are in the record's README). The cause was not measured.

## 5. Our signal against NXP's Linux's for the same mode [sources]

Why: in the display session of 2026-12-27
(`tools/cts/log/2026-12-27-imx8mn-display-9310851d/`) the NanoKVM showed NXP's
Linux's 800x800 (README.md:42) and lost its capture each time our image
started HDMI (README.md:51, console.txt:70 and :230), and it did not recover
under Linux for minutes (README.md:131). The modes were the same: ours
`display: mode 800x800@59400000 from edid` (console.txt:66), Linux's
`800x800 60.00 800 868 900 1100 800 816 820 900 59400 nhsync nvsync`
(`2026-12-27-imx8mn-panelmode-a1dc8b63/linux-reads.txt:44`). So the
difference is in how the same mode is sent.

Sources: NXP `nxp-imx/linux-imx` tag `lf-6.18.20-2.0.0` (the board's kernel,
4.1), fetched from GitHub: `drivers/gpu/drm/bridge/adv7511/adv7511_drv.c`
("drv"), `adv7533.c` ("dsi"), `adv7511.h`,
`drivers/gpu/drm/display/drm_hdmi_state_helper.c` ("helper"),
`drivers/gpu/drm/drm_edid.c` ("edid"), `drivers/video/hdmi.c`,
`drivers/gpu/drm/bridge/sec-dsim.c` ("sec"),
`drivers/gpu/drm/imx/sec_mipi_dsim-imx.c`,
`drivers/gpu/drm/imx/sec_mipi_dphy_ln14lpp.h` and
`arch/arm64/boot/dts/freescale/imx8mn-evk.dtsi` ("dts"); mainline v6.12 from
kernel.org for comparison. Our side: `ip::adv7535` (ported from ST's
`v6.6-stm32mp-r3.1`, which the STM32MP257F-DK runs and which keeps that
path), `ip::samsung_dsim`, `soc::imx8mn::display`. The i.MX 8M Nano now takes
NXP's enable, `adv7535::Bridge::start_nxp`; the host tests that pin each row
are in `soc::imx8mn::display`'s and `ip::adv7535`'s tests.

### 5.1 Already the same before this change

| Item | Ours and NXP's Linux | Evidence |
| --- | --- | --- |
| DSI lanes | 4 for every mode (`adi,dsi-lanes = <4>`, dts:285; no lane switch in dsi:186) | 4.7; `the_panels_edid_gives_800x800_on_four_lanes` |
| DSIM PLL and lane rate | P 5, M 594, S 2 from 12 MHz: 356.4 Mbit/s a lane (sec:1248-1311, `k` 0) | PLLCTRL 0x00816524 read on the board (4.4) |
| Porches into the DSIM | MHPORCH 0x002D0090, MSYNC 0x01000012, MVPORCH 16/80 with CmdAllow 0 (sec:875-925: DIV_ROUND_UP(porch x 3, 4) - 6) | `start_runs_lcdif_reset_pixel_clock_lcdif_dsim_then_the_bridge` |
| DSIM video mode | non-burst, sync pulses, no EoT, HSE: CONFIG 0x1A80707F (dsi:188-189, sec:927-1004) | same test, 4.7 |
| eLCDIF timing and polarity | the raster of the mode, HS/VS/DE active low into the DSIM (VDCTRL0 0x10300004) | 4.7; `the_lcdif_timing_is_the_raster_of_the_mode` |
| HDMI sync polarity | 0x17 = 0x60 for -h -v (drv:667-672,753-754) | `both_800x800_edids_give_the_clock_and_dsim_pll_the_board_ran` |
| Low refresh rate | none at 60 Hz (0x4A bits 3:2, drv:737-751) | `the_800x800_hdmi_side_is_nxp_linuxs` |
| ADV7535 clock divider, timing generator values | 0x16 = 0x18 (4 lanes, dsi:75,88-89); 0x28-0x37 from the mode (dsi:27-63) | same test |
| Probe | revision read, fixed registers, packets off, the three addresses, CEC map patch, power off, CEC power down (drv:1314-1374) | `init_sequence_is_the_probe` |

The pixel word counts agree for both 800x800 modes and 1080p because every
porch there is a multiple of 4. For a porch that is not, NXP rounds up
(`DIV_ROUND_UP`, sec:894-901,914-917) and `samsung_dsim::blank_wc` rounds
down: one word apart. Left as it is: no mode the i.MX 8M Nano sends has such
a porch, and the function is shared with the i.MX 8M Plus.

### 5.2 Different, and changed to NXP's Linux's

| What | Before (ST r3.1 / mainline path) | NXP's Linux, now ours | Source |
| --- | --- | --- | --- |
| HDMI or DVI | HDMI with an AVI frame for every sink | HDMI only when the EDID's CTA-861 extension (revision 3 or later) has an HDMI VSDB of 5 or more payload bytes; else DVI, no infoframe at all. No EDID is DVI. The extension is read; one with a bad checksum is left out | edid:5060-5092,5181-5185,6354-6356; helper:793-794,1005-1006; drv:244-257 |
| AVI PB1 | 0x10 (no scan information) | 0x12: underscan (S = 2) | edid:7354; hdmi.c:136-143 |
| AVI PB2 | 4:3 (0x18) for the square 800x800 | "no aspect" for VIC 0 (0x08); the VIC's aspect when there is one | edid:7310,7324-7330,7352-7353 |
| AVI PB3 | Q default (0) | Q full (0x08) for VIC 0 and 1, Q limited (0x04) for any other CEA mode | helper:683-685,701; edid:6000-6007,7386-7390 |
| AVI checksum, 800x800 | 0x47 | 0x4D (frame 02 0D 4D 12 08 08 00 ...) | `avi_infoframe_nxp`; `the_nxp_infoframes` |
| GC (general control) packet | off | on: PACKET_ENABLE0 bit 7, colour depth 0x4C = 0x04 (24 bit), down dither 0x49 = 0 | dsi:109-116 |
| SPD infoframe | none | "Analog" / "ADV7535", source PC, packet map 0x00, PACKET_ENABLE0 bit 6 | drv:969-974,1382-1383; helper:710-732,1029-1032; hdmi.c:222-238,281-312 |
| HDMI vendor infoframe | none | sent (packet map 0xC0, bit 0) when the sink takes it: HDMI VSDB byte 8 bit 5, or an HDMI Forum VSDB / SCDB. The panel's EDID does not, so the panel gets none | edid:6234,6371-6372,6442-6446; helper:760-784,1035-1041; hdmi.c:552-650 |
| PACKET_ENABLE1 at power-up | not rewritten: the part resets it to 0x79 (every audio packet on) at power-down, and the AVI enable kept those bits | 0x00 rewritten by `regcache_sync` (probe's packet disable), then only AVI: 0x10 | drv:47-80 (0x44 default), :354, :1328 |
| CEC_CTRL at power-up | not rewritten | power down (0x01) rewritten by `regcache_sync` | drv:354,1373-1374 |
| HDMI_CFG (0xAF) | bit 1 updated | 0x16 written whole, then the HDMI/DVI bit | dsi:100; drv:256-257 |
| AVI PB1/PB2 early writes | none | 0x55 = 0x10, and 0x56 = 0x28 (16:9) or 0x18 (4:3) by h x 100 / v; nothing for 800x800 | dsi:102-107; adv7511.h:231-233 |
| DSI LP oscillator | not touched | CEC map 0x03 bit 1 cleared first ("Gate DSI LP Oscillator") | dsi:77-78 |
| CEC power mode | not touched | CEC map 0xBE = 0x3D ("Always Active") | dsi:118-119 |
| Order of the DSI receiver's writes | timing image with 0x16 first, 0x1C, generator reset, 0x03, 0x55, the CEC fixed registers last | 0x03 bit 1, the CEC fixed registers, 0x1C, 0x16, 0x1C, 0x27 = 0xCB, porches, 0x27 = 0xCB 0x8B 0xCB, ..., 0xBE, 0x03 = 0x89, 0x55 = 0 | dsi:71-126 (mainline v6.12 dsi:66-93 is our old order) |
| Timing generator after the polarity | the sync polarity (0x17) written after the generator's last reset | `adv7511_mode_set` writes 0x4A and 0x17, then programs and resets the generator again, so its last reset follows the polarity | drv:795-822,753-760 |
| AVI packet disable before the colour setup | yes (r3.1) | no: this tree's `adv7511_set_config_csc` does not | drv:215-258 |
| CEC map I2C address | the part's 0x3C (0xE1 = 0x78) | 0x3B (`adi,addr-cec = <0x3b>`, 0xE1 = 0x76): `adv7535::Config::as_wired`, `ip::imx_i2c::ADV7535_ADDRS`; the map's contents are the same | dts:284; drv:1278-1279,1357-1358,1122-1123 |
| Power-up register replay | the EDID and packet addresses rewritten, POWER and POWER2 not | `regcache_sync`'s list: POWER, PACKET_ENABLE1, POWER2, 0xE1, CEC_CTRL; 0x43 and 0x45 only when not the defaults | drv:47-80,354; regcache.c:316-324,403-418; `the_nxp_sequence_for_the_panels_800x800_is_linuxs` |
| DSIM escape clock | prescaler 5 (mainline's 10 MHz, v6.12 imx8mn-evk.dtsi:358) | prescaler 3: DIV_ROUND_UP(byte clock, 20 MHz); CLKCTRL 0x91F80003 for 800x800 (6 for 1080p) | sec:238,1082-1111 |

1080p (VIC 16) takes the same enable: its frame is 02 0D 21 12 28 04 10, with
NXP's PB2 pre-write of 0x28 (`the_1080p_avi_frame_is_nxp_linuxs`).

### 5.3 The two suspects left open, since changed; and what is still left as it is

Section 5 first listed two differences as the remaining suspects for the
NanoKVM losing capture of our 800x800 signal while it keeps NXP's Linux's:
the D-PHY timings and the ADV7535's CEC address. Both have since been
changed to NXP's Linux's values (same sources as above, tag
`lf-6.18.20-2.0.0`).

- **The D-PHY timings (changed).** NXP does not compute them: it looks them
  up in `dphy_timing_ln14lpp_v1p2` (`sec_mipi_dsim-imx.c:291-293`) by the lane
  rate in Mbit/s, any row within 5 (`sec_mipi_dsim.h`
  `dphy_timing_default_cmp`; `sec-dsim.c:1006-1054`). For the panel's
  356.4 Mbit/s that is the 360 row (`sec_mipi_dphy_ln14lpp.h:196`). Before,
  `ip::dphy_timing::compute` gave the D-PHY minimums rounded up. Now
  `samsung_dsim::IMX8MN.dphy_rows` is NXP's whole table
  (`samsung_dsim::NXP_LN14LPP_V1P2`, 203 rows, 2100 down to 80 Mbit/s in steps
  of 10; `NXP_LN14LPP_360` is its 360 row), and `samsung_dsim::dphy_timing_for`
  picks the row as NXP does (the rate in kHz rounded up, then in MHz to
  nearest, the kernel's `bsearch`, a row within 5 MHz). The driver takes lane
  rates of 80 to 1500 Mbit/s (`ip::dphy_timing`'s `RATE_MIN` and `RATE_MAX`)
  and refuses any other with `EINVAL`; every rate in that range has a row, so
  on the i.MX 8M Nano each takes NXP's (1080p's 891 Mbit/s the 890 row). A
  rate with no row would get `compute`'s minimums. That is what the
  i.MX 8M Plus gets at every rate: `IMX8MP.dphy_rows` is empty. NXP's halving
  of the key for 1280x720@60 on two lanes (`sec-dsim.c:1019-1033`) is not
  taken over.
  The panel's words at 356.4 Mbit/s,
  in byte clocks (clk prepare/zero/post/trail, hs prepare/zero/trail, lpx,
  hs exit):

  | | before | now (NXP's) |
  | --- | --- | --- |
  | clk | 2/12/10/3 | 2/15/9/3 |
  | hs | 3/5/4 | 3/4/6 |
  | lpx, hs exit | 3, 5 | 2, 4 |
  | PHYTIMING | 0x00000305 | 0x00000204 |
  | PHYTIMING1 | 0x020C0A03 | 0x020F0903 |
  | PHYTIMING2 | 0x00030504 | 0x00030406 |

  The escape clock was already NXP's (prescaler 3, `sec-dsim.c:1106-1108`).
  Mainline's samsung-dsim.c would give 2/12/9/3, 2/5/5, 2, 4; NXP's table
  follows neither rule, so its rows are taken as they stand. Host tests:
  `wsd034_dphy_timings_and_escape_clock_are_nxp_linuxs`,
  `the_nanos_table_is_nxps_and_covers_every_rate`,
  `phytiming_words_for_1080p_cvt_rb_and_the_panel_are_nxps_rows`.
- **The ADV7535's CEC address (changed).** NXP's devicetree has
  `adi,addr-cec = <0x3b>` (`imx8mn-evk.dtsi:284`), so probe writes
  0xE1 = 0x76 (`adv7511_drv.c:1278-1279,1357-1358,1122-1123`). Earlier
  sessions wrote 0xE1 = 0x78 and talked to the DSI/CEC map at the part's
  default 0x3C. `adv7535::Config::as_wired` now sets `cec_addr` to
  `CEC_ADDR_IMX8MN_EVK` (0x3B) and `ip::imx_i2c::ADV7535_ADDRS` sends the
  DSI/CEC bus to 0x3B; the map's contents are the same. Host test:
  `the_nxp_sequence_for_the_panels_800x800_is_linuxs`.

The panel shows our picture from an image that has these changes (2026-12-29,
4.9, record `tools/cts/log/2026-12-29-imx8mn-display-06f8cfba/`). Whether the
NanoKVM now keeps its capture of our signal is not known: that session did not
use it. It is for a display session with the NanoKVM on the board's HDMI
output to see.

Still different, left as they are:

- **The DSIM's other words.** PLLTMR: NXP 0x8000 (sec:842), ours 250000
  (3000 PFD periods at the fastest APB clock); it only times the PLL's
  stable flag. TIMEOUT: NXP 0x00FF00FF (sec:1056-1058), ours the reset value
  0x00FFFFFF; it times bus turn-around and low-power reads, which neither
  sends. RGB_STATUS: NXP writes 0 (sec:938), the reset value, which we leave.
- **The DSIM's bring-up order.** NXP writes the mode and CONFIG before the
  PLL and has no software reset in its enable (sec:1333-1392); ours follows
  the reference manual's case 16 (PLL, software reset, then every register),
  and holds the data lanes in stop state until the eLCDIF runs. The words
  that result are the same (5.1).
