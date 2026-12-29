<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX 8M Nano EVK display session 2: imx8mn_display800 after the signal fix, at b5b51ed7

Plan #598 item display-session2 (criteria c11 and c12), issue #7 (ROADMAP
stage 5). Measured on the i.MX 8M Nano EVK (8MNANOD4-EVK) on 2026-12-28,
about 12:17 to 13:05 UTC. The farm reaches the board through its serial
console (UART2, 115200 8N1, the adapter's raw TCP bridge), sees HDMI
through the NanoKVM `kvm-imx8m-nano`, and switches mains through
`imx8m-nano-evk-power`.

**Result.** No case passed. Our image stopped before it drove HDMI, in both
runs (`imx8mn_display800.bringup`, Fail). The NanoKVM is not on the board's
HDMI output any more (`kvm.region.800x800`, NoResult), and the KVM's EDID
cannot be set from the farm (`kvm.edid.panel.mode`, NoResult).

## The board as found: a new boot chain and the panel on HDMI

Since the last display session (2026-12-27), the board was set up
differently, by someone other than this session:

- **The boot chain.** At power-on, a U-Boot built on 2026-12-28 (`U-Boot
  2026.04-g35ccdb119a1d-dirty`, environment `<NULL>`, no autoboot line) loads
  and starts a Zephyr image ("jog: the Jog Display at 800x800", from
  `/root/jog-display.bin` on the eMMC's second partition). It hands over to a
  second, full U-Boot ("jog: full U-Boot", built the same day 09:30 +0900)
  only when a key comes at the right moment. That U-Boot reads a stored
  environment (`Loading Environment from MMC... OK`), has `bootdelay=0` and a
  `bootcmd` that runs `jog_boot`, then `linux_bootcmd` (NXP's Linux, still
  on the eMMC). This session wrote nothing and changed no setting there.
- **The sink.** The EVK's HDMI goes to the Waveshare 3.4" panel, not to the
  NanoKVM. NXP's Linux reads the sink's EDID with monitor name `WSD034` and
  lists 800x800 first (`linux-reads.txt`). The panel's USB touch controller
  (0483:5750, 800 x 800) and a Stream Deck sit on the board's USB, behind a
  hub. The jog image drives the panel at `800x800 at 59400000 Hz, 4 lanes`
  (h 800+68+32+200, v 800+16+4+80).
- **The KVM.** Every `cube_screenshot` call answered "screenshot capture is
  temporarily unavailable": at the start (jog running), and at the end (jog
  running again). That is the answer it gives with no input signal.

Reaching U-Boot's prompt took Ctrl-C and space sent continuously from the
start of SPL. It worked after 7 of 8 cold power cycles, and after none of 3
warm reboots from NXP's Linux (each time the jog image started).

## What ran, against what

- Commit `b5b51ed7` (`b5b51ed7862b2864ce2bb144ea5d0e128896f84f`),
  origin/main's tip when the work started. It contains display-signal-diff
  and elcdif-warm-reset.
- Image: `tools/cts/board-stage.sh imx8mn display`
  (`west build -p always -b imx8m_nano_evk/mimx8mn6/a53 driver/samples/imx8mn_display800`),
  Zephyr `af17c0c8aa2a`, Zephyr SDK 1.0.1. `zephyr.bin` 86192 bytes, sha256
  `9f3f27b701f81316c21638b396f1847ef2fd54340bb0a6f782f8c6d8c7ecef4d`,
  CRC-32 `1b779f5d`.
- Each run: a power cycle, U-Boot stopped at the full U-Boot's prompt, then
  `NETBOOT_NO_WATCHDOG=1 RUN_BOUND=240 RETURN_BOUND=60 tools/board.sh imx8mn run <zephyr.bin> records/imx8mn display800`
  (run 2: `RUN_BOUND=30 RETURN_BOUND=10`). The runner found the prompt, sent
  the image by `loady`, checked its size and CRC-32 and typed `go`. The
  sample arms no watchdog, so `NETBOOT_NO_WATCHDOG=1` was needed. Run 2
  started from the prompt of a second cold start, after a read-only
  `printenv`.

## The console's lines (console.txt)

Both runs:

```
*** Booting Zephyr OS build af17c0c8aa2a ***
imx8mn_display800: start
imx8mn_display800: failed at stage 2 (errno -116)
```

Stage 2 is `stage::DISPMIX` (`driver/rust/src/soc/imx8mn/display.rs`):
`gpc::power_up(.., &gpc::DISPMIX)` returned `-ETIMEDOUT`. Either the
power-up request (`GPC_PU_PGC_SW_PUP_REQ` bit 10) did not clear, or the
ADB400 handshake acknowledge (`GPC_PU_PWRHSK` bit 25) did not come. No EDID
was read, so there is no `display: mode` line and no `adv7535: up` line
(with `hdmi|dvi`). Because the image never reached the eLCDIF, these runs say
nothing about elcdif-warm-reset's change.

Read-only `md.l` at the full U-Boot's prompt after a cold start, before any
image ran:

| Register | Value |
| --- | --- |
| `GPC_PGC_CPU_0_1_MAPPING` (0x303A00EC) | 0x0000FFFF |
| `GPC_PU_PGC_SW_PUP_REQ` (0x303A00F8) | 0x00000000 |
| `GPC_PU_PWRHSK` (0x303A01FC) | 0x00FFFFFF: request bit 7 (DISPMIX) set, acknowledge bit 25 clear |
| `GPC_PGC_CTRL(16)` .. +0xC (MIPI, 0x303A0C00) | 0x00000000 0x00000781 0x00000801 0x00000000 |
| `GPC_PGC_CTRL(26)` .. +0xC (DISPMIX, 0x303A0E80) | 0x00000000 0x00000781 0x00000801 0x00000000 |

So on this cold path, DISPMIX's handshake request is already high and its
acknowledge is low before our image starts. Reading the DISPLAY_BLK_CTRL at
0x32E28000 at that prompt hung U-Boot (a power cycle brought it back), which
shows the domain was not powered. The same registers could not be read under
NXP's Linux: `/dev/mem` gave a bus error. Whether our power-up fails only on
this new boot chain, or on any cold start, is not settled. The display
sessions of 2026-12-27 started from a warm reboot of NXP's Linux, and those
runs passed stage 2. The jog image brings the same display path up from a
cold start, but it runs from the first U-Boot, not the full one.

## The runner's verdict lines

```
board.sh imx8mn display800 rc=5 verdict=no_reset boot=uboot-loady row boot_verdict=no_reset result=none resets=absent record=absent back_after=?s
board.sh imx8mn display800 rc=5 verdict=no_reset boot=uboot-loady row boot_verdict=no_reset result=none resets=absent record=absent back_after=?s
```

`no_reset`: the image prints no end line and does not reset. It stopped at
stage 2 and stayed there, so the runner's bound ran out each time. The next
power cycle started the jog image again.

## c11: the region compare

Not run. There was no screenshot: the KVM has no input, and our image sent
no signal. The planned command was
`tools/cts/kvm-region-compare.py <shot> driver/samples/imx8mn_pattern/reference.ppm --x 0 --y 0 --tsv-row`.

## c12: the mode under the panel's EDID

- **The KVM's EDID was not changed, and so not restored either.** The
  NanoKVM's MCP server offers `cube_screenshot` and keyboard and mouse tools,
  and none of them sets an EDID. `ask_farm` (2026-12-28) names no other path
  to the KVM: it is not reached over ssh. Whatever EDID it held before the
  session, it still holds.
- **The KVM's read mode:** none. It is not on the board's output.
- **Our image's chosen mode:** none. It stopped at stage 2, before the EDID
  read.
- **The sink's EDID** (NXP's Linux, `linux-reads.txt`) is the panel's own:
  the same 256 bytes as `driver/rust/src/ip/edid/wsd034.rs`, except CTA-861
  byte 3 (offset 131), which is `0x40` today against `0x70` in the tree, and
  the extension's checksum (`0xF4` against `0xC4`). On 2026-12-27 the panel
  gave `0x70`. So the panel's EDID itself varies in that byte from one read
  to another. The detailed timings are the same.

## What a person must do

To measure c11 and c12 through the KVM, the EVK's HDMI cable must go back
from the Waveshare panel to the NanoKVM's HDMI input. To measure c12 as
asked, the KVM must also be given the panel's EDID (and later Sipeed's 1080P
template again) from its own shell or web UI, because the farm has no tool
for that.

## Files

- `slice.txt`, `cases.tsv`: the slice. It has three cases: the image's
  bring-up (Fail), the region compare (NoResult) and the panel-EDID mode
  (NoResult).
- `console.txt`: the cold boot chain up to the full U-Boot's prompt before
  run 1, and the two runs' consoles.
- `linux-reads.txt`: NXP's Linux, read-only: the command line, the kernel,
  the HDMI connector's status, modes and EDID.
