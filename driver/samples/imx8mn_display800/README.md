<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# imx8mn_display800

The i.MX 8M Nano EVK's HDMI output (eLCDIF -> MIPI DSI -> ADV7535 on the
MIPI-to-HDMI card at J801) brought up by the yakogl-drivers crate's
`soc::imx8mn::display` (`driver/rust/src/soc/imx8mn/display.rs`), showing a
CPU-drawn 800x800 picture. No GPU.

    west build -p always -b imx8m_nano_evk/mimx8mn6/a53 -d build/imx8mn_display800 \
      yakogl/driver/samples/imx8mn_display800

## Forcing 1920x1080

`CONFIG_IMX8MN_DISPLAY800_FORCE_1080P` (off by default, `Kconfig`) sends
1920x1080@60 (CEA VIC 16) even when the sink's EDID prefers another mode, for
a look at the 800x800 picture inside a 1920x1080 output through a sink whose
EDID prefers 800x800:

    west build -p always -b imx8m_nano_evk/mimx8mn6/a53 -d build/imx8mn_display800_1080p \
      yakogl/driver/samples/imx8mn_display800 -- -DCONFIG_IMX8MN_DISPLAY800_FORCE_1080P=y

The EDID is still read (it decides HDMI or DVI), and the line of step 2 is

    display: mode 1920x1080@148500000 forced, fit <verdict>

with `<verdict>` still about the EDID's preferred mode. The picture is at
(560, 140). The 800x800 panel stays dark with this option: it shows only its
own mode.

What it does:

1. Applies the I2C2 pads (`boards/imx8m_nano_evk_mimx8mn6_a53.overlay`) and
   maps the seven register ranges.
2. `yd_imx8mn_display_prepare`: the display clocks, the GPC's DISPMIX and
   MIPI domains, DISPLAY_BLK_CTRL, I2C2, the ADV7535's probe and the sink's
   EDID; the mode is the EDID's preferred one when `mode_fit` accepts it,
   otherwise 1920x1080@60. It prints one line:

       display: mode WxH@<pixel clock Hz> from edid|fallback, fit <verdict>

   `<verdict>` describes the EDID's preferred mode: `ok` (it is the mode),
   `refused <Rule> at <n> lanes`, `no-edid <errno>` (no sink, no answer or
   a bad block) or `too-big WxH` (larger than the 1920x1080 buffer).

   The EDID is read once hot-plug detect has been high for 100 ms, up to three
   times; each failed read is a warning. A `from fallback` line has a warning
   before it: 1920x1080 is then not a mode the sink offered, and the 800x800
   panel, which shows only its own mode, stays dark.
3. Draws the frame at the mode's size (`src/frame.c`): a (40, 40, 40)
   background with the 800x800 test picture of `../imx8mn_pattern/pattern.c`
   centred, at (560, 140) in 1920x1080, the origin
   `tools/cts/kvm-region-compare.py` takes by default. When the mode is
   800x800 the picture fills the screen. The reference for a comparison is
   `driver/samples/imx8mn_pattern/reference.ppm`;
   `driver/samples/imx8mn_pattern/selftest.sh` checks on the host that the
   frame holds its pixels.
4. `yd_imx8mn_display_start`: the pixel clock, the eLCDIF, the DSIM, the
   ADV7535; then `imx8mn_display800: up, WxH on N lanes at <Hz> a lane`.
   N is 4 for every mode. An eLCDIF that Linux left running (a warm reboot) is
   stopped first: `elcdif: running at entry, stopping it`.

A failure prints `imx8mn_display800: failed at stage S (errno E)`, S being
display.rs's `stage` numbers.

The image builds its own `libyakogl_drivers.a` with the feature `imx8mn`
(CMakeLists.txt) and switches the Vivante driver off (prj.conf), so that the
driver module builds no second copy. What the board showed with it is in
section 4.7 of `docs/notes/imx8mn-display-800x800.md`.
