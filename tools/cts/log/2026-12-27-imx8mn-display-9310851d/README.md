<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX 8M Nano EVK display session: imx8mn_display800 on HDMI, NanoKVM region compare, at 9310851d

Plan #598 item display-session (criterion c11), issue #7 (ROADMAP stage 5).
The board is the NXP i.MX 8M Nano EVK (8MNANOD4-EVK). The farm reaches it
through its serial console (UART2, 115200 8N1, through the adapter's raw TCP
bridge), sees its HDMI output (the MIPI-DSI to HDMI card, ADV7535) through
the NanoKVM `kvm-imx8m-nano`, and switches its mains through the plug
`imx8m-nano-evk-power`. Two runs on 2026-12-27, 05:32 to 05:43 and 06:02 to
06:20 UTC.

**Result: no measurement.** In both runs our image brought the display path
up and reported it on the console. In both runs the NanoKVM stopped giving
screenshots once our image drove HDMI, so `tools/cts/kvm-region-compare.py`
never ran. The case `kvm.region.800x800` is `NoResult`: neither Pass nor
Fail.

## What ran, against what

- Commit `9310851d` (`9310851dc7174ae7ecb6ef9dadd62cbc4c8dd6a9`), origin/main's
  tip when the work started. The image was built from a clean tree of
  exactly that commit.
- Image: `driver/samples/imx8mn_display800`, built by
  `tools/cts/board-stage.sh imx8mn display`
  (`west build -p always -b imx8m_nano_evk/mimx8mn6/a53 driver/samples/imx8mn_display800`),
  Zephyr `af17c0c8aa2a`, Zephyr SDK 1.0.1. `zephyr.bin`: 82096 bytes, sha256
  `0ec53e392a79d7167b6b075156b8838d1c78fd1ac0fac46c84021a1f402dcc85`,
  CRC-32 `3d48c0d4`. Two builds, on two task machines, gave the same bytes.
  The same image ran in both runs.
  - The picture is the sample's `src/pattern.c` (`pattern_pixel`), which is
    the reference picture of `driver/samples/imx8mn_pattern/reference.ppm`
    (the sample's README). It is drawn by the CPU, and no GPU is used.
  - The image has no watchdog. It holds the board until the power is cycled.

## The commands (each run)

With `BOARD_UART` set to the lease's bridge:

1. `tools/board.sh imx8mn status`: `imx8mn-status: state=shell`.
2. A NanoKVM screenshot (`cube_screenshot`) before the run. Both times it
   showed NXP's Weston desktop as an **800x800** picture, not 1920x1080
   (more under "The KVM's EDID").
3. `NETBOOT_NO_WATCHDOG=1 RUN_BOUND=420 tools/board.sh imx8mn run <zephyr.bin> records/imx8mn display800`
   (`RUN_BOUND=480` in run 2). The runner rebooted Linux, stopped U-Boot,
   sent the image by `loady` (about 18 s), checked size and CRC-32 and typed
   `go 0x60000000`. `NETBOOT_NO_WATCHDOG=1` was needed because the sample
   arms no watchdog. `RUN_BOUND` gave the session a window for the
   screenshots.
4. `cube_screenshot` while the image ran. Every try answered
   `screenshot capture is temporarily unavailable`:
   - run 1 (go at 05:33:05): five tries. Two came within about 30 s of the
     image's `up` line, then one each at about 05:33:49, 05:34:48 and
     05:36:30.
   - run 2 (go at 06:08:04): three tries, at 06:08:30 (the first try was
     held back to 26 s after the `up` line, in case an early capture had
     caused run 1's failure), 06:10:09 and 06:12:18.
5. `power_cycle` of `imx8m-nano-evk-power`, at about 05:37:10 and 06:13:00.
   The runner saw U-Boot SPL (`reset_seen`) and NXP's login (`linux_back`),
   and ended with the verdicts below.
6. More `cube_screenshot` calls under NXP's Linux after the power cycle, all
   with the same answer:
   - run 1: four calls from 05:38 to 05:43. At that time the board's Linux
     reported `/sys/class/drm/card1-HDMI-A-1 connected 800x800`, and
     `systemctl is-active weston` printed `active`. That console read was
     read-only, after a `root` login.
   - run 2: two calls, at 06:15:10 and 06:19:49.

Nothing was written to the board's storage. No `saveenv`, and the NanoKVM's
EDID was not touched.

## The console's lines (console.txt)

Run 1 (run 2 printed the same lines, with go at 06:08:04):

```
05:33:05 u-boot=> go 0x60000000
05:33:05 *** Booting Zephyr OS build af17c0c8aa2a ***
05:33:05 imx8mn_display800: start
05:33:05 adv7535: chip revision 0x14
05:33:05 display: mode 800x800@59400000 from edid, fit ok
05:33:05 imx8mn_display800: picture at 0,0 in 800x800, fb 0x60035000
05:33:05 elcdif: running at entry, stopping it
05:33:05 elcdif: RUN still set after 50000 us, soft reset
05:33:05 adv7535: up, 800x800 at 59400000 Hz, 4 lanes
05:33:05 imx8mn_display800: up, 800x800 on 4 lanes at 356400000 a lane
```

The image read the sink's EDID and took its preferred mode, 800x800 at
59.4 MHz (`from edid, fit ok`). It placed the picture at 0,0, so the picture
filled the output. It did not run the 1920x1080 fallback. In both runs the
eLCDIF that Linux left running did not stop within 50 ms and was
soft-reset (`elcdif: RUN still set after 50000 us, soft reset`).

## The runner's verdict lines

```
board.sh imx8mn display800 rc=4 verdict=no_record boot=uboot-loady row boot_verdict=done result=none resets=absent record=absent back_after=293s
board.sh imx8mn display800 rc=4 verdict=no_record boot=uboot-loady row boot_verdict=done result=none resets=absent record=absent back_after=342s
```

- `boot_verdict=done`: every phase of the one-shot ran (`console_open`
  through `go`, then `reset_seen` and `linux_back`).
- `verdict=no_record` and `rc=4` come from the image itself: the sample
  prints no `yk-record:` line, and the image kind is `other`.
- `reset_seen` was the farm's power cycle, not a reset by the image.
- `back_after` runs from the reboot to NXP's login. It includes the time
  the session waited for screenshots before the power cycle.

## The region compare

Not run: there was no screenshot to give it. The planned command was
`tools/cts/kvm-region-compare.py <shot> driver/samples/imx8mn_pattern/reference.ppm --x 0 --y 0 --tsv-row`.
The 800x800 output fills the KVM's whole 800x800 capture, so the origin is
0,0 and not the 1080p default of 560,140. Pillow was set up in a venv for
the JPEG input.

## The KVM's EDID

The item expected the NanoKVM to offer Sipeed's 1080P EDID template. It
did not: before each run, NXP's Linux drove 800x800, and the KVM captured
800x800. The KVM's EDID offered 800x800 as its preferred mode on that day.
Who set it, and to which bytes, was not read. As the item required, this
session did not change it.

## The KVM's state

- The capture worked under NXP's Linux before each run: at 05:18 (the
  board's clock) and at 06:02.
- It failed from the first try after our image started, in both runs.
- It stayed failed after the power cycle, under NXP's own 800x800 mode: for
  6 minutes after run 1 and 7 minutes after run 2. So the failure did not
  end when our signal ended.
- After run 1 it was working again by 06:02. Between 05:45 and 06:02 the
  devices were given back, and another task held the board, so what brought
  it back is not known.

Our image's HDMI signal has now come before the capture failure twice in a
row. That points to the signal from our display path (or the change to it)
as what puts the NanoKVM's capture into that state. This session cannot
tell how. Two possible causes are a timing that differs from Linux's for the
same mode (porches, sync polarity, the ADV7535's AVI/infoframe setup) and
the KVM's own capture service. Both are left to a follow-up.

## Files

- `slice.txt`, `cases.tsv`: the slice (one case, `kvm.region.800x800`,
  `NoResult`; `value=levels` is the unit the compare's mean absolute error
  would have carried).
- `console.txt`: both runs' consoles, each from U-Boot SPL after the reboot
  to the image's last line, then the power cycle back to NXP's U-Boot and
  login. NXP's Linux boot logs are left out.
- No screenshot: none could be taken.
