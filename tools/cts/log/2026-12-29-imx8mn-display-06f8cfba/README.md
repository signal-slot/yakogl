<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX 8M Nano EVK display session 3: imx8mn_display800 from a cold start on the Waveshare panel, at 06f8cfba

Plan #598 item display-session3, issue #7 (ROADMAP stage 5). Measured on the
i.MX 8M Nano EVK (8MNANOD4-EVK) on 2026-12-29, 19:36 to 19:49 UTC (host
clock). The board was reached through its serial console (UART2, 115200 8N1,
the adapter's raw TCP bridge) and its mains plug `imx8m-nano-evk-power`. The
camera `tailvision-imx8mn` looked at the panel.

**Result.** All three cases passed, in two runs, each from its own cold
start. The display domain powers up from cold, the image sends the panel's
own mode (800x800 at 59.4 MHz, from its EDID), and the panel shows the
image's picture. The failure of
`tools/cts/log/2026-12-28-imx8mn-display-b5b51ed7` (stage 2, errno -116) did
not come back: the fix is commit `a04cf7b1e` (plan item dispmix-cold).

## What ran, against what

- Commit `06f8cfba` (`06f8cfba9670922019c7d65637862c91c1eb4c15`), on
  origin/main. It contains `a04cf7b1e`.
- Image: `tools/cts/board-stage.sh imx8mn display`
  (`west build -p always -b imx8m_nano_evk/mimx8mn6/a53 driver/samples/imx8mn_display800`),
  Zephyr `af17c0c8aa2a`, Zephyr SDK 1.0.1. `zephyr.bin` 98480 bytes, sha256
  `96a9ed69f34a22d0704e261f8f616d4041121efcb31a23953e4f2621fac0d29c`,
  CRC-32 `4172dbe3`.
- Each run: a power cycle; Ctrl-C and space sent from the first line of SPL
  until the full U-Boot's prompt (2 of 2 power cycles reached it); two
  read-only `md.l` there; then
  `NETBOOT_NO_WATCHDOG=1 RUN_BOUND=240 RETURN_BOUND=60 tools/board.sh imx8mn run <zephyr.bin> records/imx8mn display800`.
- The boot chain is the one of 2026-12-28 (SPL, a first U-Boot, "jog: full
  U-Boot"). Nothing was written to the eMMC or to U-Boot's environment.

## The start was cold

Neither boot printed U-Boot's `Video Link 0`, and the image did not print
`elcdif: running at entry`. At the prompt, before the go, in both runs:

| Register | Value |
| --- | --- |
| `GPC_PU_PGC_SW_PUP_REQ` (0x303A00F8) | 0x00000000 |
| `GPC_PU_PWRHSK` (0x303A01FC) | 0x00F7FFFF: DISPMIX's request bit 7 set, its acknowledge bit 25 clear |

On 2026-12-28 the second register read 0x00FFFFFF. Bit 19 differs. Why is not
known; bits 7 and 25, DISPMIX's, are the same. DISPLAY_BLK_CTRL (0x32E28000)
was not read: at this prompt that hangs the board.

## The image's console lines (console.txt)

The same in both runs:

```
*** Booting Zephyr OS build af17c0c8aa2a ***
imx8mn_display800: start
adv7535: chip revision 0x14
display: mode 800x800@59400000 from edid, fit ok
imx8mn_display800: picture at 0,0 in 800x800, fb 0x60039000
adv7535: up, 800x800 at 59400000 Hz, 4 lanes, hdmi
imx8mn_display800: up, 800x800 on 4 lanes at 356400000 a lane
```

The image does not print the sink's monitor name, so `WSD034` was not read in
this session. That the sink is the panel follows from the mode, which is the
panel's preferred one, and from the camera: the panel shows our picture.

## The runner's verdict lines

```
board.sh imx8mn display800 rc=5 verdict=no_reset boot=uboot-loady row boot_verdict=no_reset result=none resets=absent record=absent back_after=?s
board.sh imx8mn display800 rc=5 verdict=no_reset boot=uboot-loady row boot_verdict=no_reset result=none resets=absent record=absent back_after=?s
```

`no_reset` is expected: the sample prints no end line and never resets, so
the 240 s bound ran out while the picture was up.

## The camera's view

This was the first use of the camera. It sees the whole round panel near the
middle of its 2304x1296 frame, and part of the board's Stream Deck at the top
left. With the panel bright, the automatic exposure of the whole frame can
burn it out to white. `take_screenshot` with `manual_corners`
(506,368) (1280,368) (1280,1096) (506,1096) gives the panel alone, well
exposed.

- **What the panel shows.** A board of 100-pixel squares: every second one a
  flat red-to-green ramp on blue, the others a diagonal green ramp with a
  sharp edge where it wraps. That is `pattern_pixel` of
  `driver/samples/imx8mn_display800/src/pattern.c`, the picture the image
  draws. The corner of low x and low y (blue) is at the lower left, high x
  (magenta) at the upper left, high y (cyan, green) at the lower right. So
  the picture is turned about 65 degrees counter-clockwise in the frame, and
  not mirrored. The panel is round, so the picture's corners are not visible.
- **Against `imx8mn_pattern/reference.ppm`.** The panel does not show that
  picture (eight colour bars, a grey ramp and a grid), and should not: the
  sample compiles its own `src/pattern.c` and never draws the other one.
- **A fit as a cross-check.** The sample's picture, computed on the host and
  fitted to the camera's crop with a perspective map, correlates at 0.85 in
  both runs, and at 0.27 and 0.13 when mirrored. `reference.ppm` reaches
  0.59 and 0.58 at best. The eight free parameters raise every figure, so
  this supports the look at the picture and does not replace it. It is not a
  pixel compare, and colours were not measured.
- **The panel lights up late.** In run 2 a picture that arrived 8.9 s after
  the `up` line shows the panel still dark; one at 31.4 s shows it lit. In
  run 1 the first picture, 23.7 s after `up`, shows it lit. When exactly it
  lights up, and whether the panel or our signal causes the delay, was not
  measured.

The pictures stay out of the tree (they show the room); they are in the run
host's `records/imx8mn/camera/`.

## The board afterwards

After run 2, one more power cycle with nothing sent: the Jog Display image
started by itself (`jog: the Jog Display at 800x800`, `adv7535: up, 800x800 at
59400000 Hz, 4 lanes`, then its frame reports), and the camera shows its
picture on the panel. The end of `console.txt` has the lines.

## Files

- `slice.txt`, `cases.tsv`: the slice.
- `console.txt`: both cold boot chains with the register reads, both runs,
  and the last power cycle.
