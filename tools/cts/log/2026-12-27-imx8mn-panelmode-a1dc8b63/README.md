<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX 8M Nano EVK: the board sends the Waveshare 800x800 panel's mode, at a1dc8b63

Plan #598 item panel-mode-session (acceptance criterion c12), issue #7
(ROADMAP stage 5). The board is the NXP i.MX 8M Nano EVK under NXP's demo image
(U-Boot `2026.04-lf_v2026.04+g6eeef838dac+p0`, Linux 6.18.20-2.0.0). Run:
2026-12-27, 06:25 to about 06:34 UTC. Nothing was written to the board's
storage, and U-Boot's environment stayed its built-in default.

## What was on the HDMI output, and what could not be done

The item asked to give the NanoKVM (kvm-imx8m-nano) the panel's EDID and to
read the mode on the KVM's input. **That was not possible in this session**,
for two reasons, both seen on the farm:

- The EVK's HDMI output was connected to the **Waveshare 3.4" panel itself**,
  not to the NanoKVM. Linux's connector read the EDID with monitor name
  `WSD034` (bytes in `linux-reads.txt`), and the KVM's `cube_screenshot`
  answered "screenshot capture is temporarily unavailable" (no input) before
  and during the run.
- The NanoKVM's MCP server offers no EDID tool (only `cube_screenshot` and
  the keyboard and mouse tools), and the farm has no ssh access to the KVM
  (`ask_farm`, 2026-12-27). The KVM's EDID was therefore **not changed** by
  this session; it stays what it was before it (the display-survey sessions
  of 2026-12-24 and 2026-12-26 left it on Sipeed's 1080P template, and
  nothing on the farm can read it back).

So the mode recorded here is the one **the board says it sends** to the real
panel, from the panel's own EDID, on our image and on NXP's Linux. No external
capture read the HDMI signal: the panel's picture was not seen (no camera on
the lease).

## What ran, against what

- Commit `a1dc8b63` (`a1dc8b63c0b484bce0437d454e4132079df6e295`), origin/main's
  tip at the session's start; the image was built from a clean checkout of it.
- Image: `driver/samples/imx8mn_display800`, built by
  `tools/cts/board-stage.sh imx8mn display` (`west build -p always -b
  imx8m_nano_evk/mimx8mn6/a53`, Zephyr `af17c0c8aa2a`, Zephyr SDK 1.0.1).
  `zephyr.bin` sha256
  `0ec53e392a79d7167b6b075156b8838d1c78fd1ac0fac46c84021a1f402dcc85`,
  82096 bytes, CRC-32 `3d48c0d4`.
- Commands, with `BOARD_UART` set to the lease's bridge:
  1. read-only reads on NXP's Linux (before: connector status, mode list and
     EDID), `linux-reads.txt`;
  2. `tools/board.sh imx8mn run <zephyr.bin> <records> panelmode` with
     `RUN_BOUND` (90 s; the image has no end line and never resets) and
     `NETBOOT_NO_WATCHDOG=1` (the display image arms no watchdog by design;
     the session held the power lease to end the run);
  3. `power_cycle` through the lease's power tool (the image waits forever
     once the picture is up), then `tools/board.sh imx8mn status` until
     `state=login`;
  4. read-only reads on NXP's Linux booted with the panel attached (CRTC mode,
     the display clocks), `linux-reads.txt`.

## The mode sent

Our image (`console.txt`):

```
adv7535: chip revision 0x14
display: mode 800x800@59400000 from edid, fit ok
imx8mn_display800: picture at 0,0 in 800x800, fb 0x60035000
adv7535: up, 800x800 at 59400000 Hz, 4 lanes
imx8mn_display800: up, 800x800 on 4 lanes at 356400000 a lane
```

The chain read the panel's EDID through the ADV7535, took its preferred
detailed timing (800x800, 59.4 MHz; the EDID's timing is h 800/68/32/200,
v 800/16/4/80, -hsync -vsync, `edid-make.py from-edid` on the bytes read),
found it fits (`fit ok`), and drove it at 59.4 MHz on 4 DSI lanes at
356.4 Mbit/s a lane: 1100 x 900 total, 60.00 Hz.

NXP's Linux after the power cycle, booted with the panel attached
(`linux-reads.txt`): CRTC 35 at `800x800 60.00 800 868 900 1100 800 816 820
900 59400 nhsync nvsync`, preferred; `video_pll`, `disp_pixel` and
`disp_pixel_clk` at 59400000 Hz.

The EDID read here differs from the tree's test data
`driver/rust/src/ip/edid/wsd034.rs` in one byte and the extension's checksum:
CTA-861 byte 3 is `0x70` here (underscan, basic audio, YCbCr 4:4:4), `0x40`
in the test data. The detailed timings are the same.

## The runner's verdict line

```
board.sh imx8mn panelmode rc=5 verdict=no_reset boot=uboot-loady row boot_verdict=no_reset result=none resets=absent record=absent back_after=?s
```

`no_reset` is expected for this image: it prints no end line and does not
reset, so the runner's 90 s bound ran out with the picture up; the power cycle
then brought NXP's Linux back to its login.

## Span

Board clock UTC. The `go` at 06:29:25; the image's last line at 06:29:25; the
runner's bound at 06:30:55; the power cycle after it; NXP's Linux at its login
at the first check, about 20 s after the cycle.
