<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX 8M Nano EVK: first glmark2-es2 run, 800x600, at 59b844ac

Plan #628 item glmark2-run, issue #7 (ROADMAP stage 5). Measured on the NXP
i.MX 8M Nano EVK (8MNANOD4-EVK, i.MX8MN, Vivante GC7000UL rev 0x6203) on
2026-12-30, about 07:19 to 07:49 UTC (host clock; the image ran 07:40 to
07:46). The farm reaches the board through its serial console (UART2, the
adapter's raw TCP bridge) and switches its mains through
`imx8m-nano-evk-power`. Nothing looked at the picture.

**Result.** The image ran the sample's whole default list and ended by
itself: every scene ran, none failed, none was unsupported. The console's own
lines (`console.txt`):

```
glmark2: score 134: 33 scenes ran, 0 failed, 0 unsupported (33 list entries)
glmark2: 800x600, shown yes, GPU resets 0, GL errors recorded 0
glmark2: GL errors raised 0, draws that sampled an incomplete texture 0
glmark2: PASS
```

The per-scene frame times are `cases.tsv` (`value=ms`), read from
`console.txt` by `tools/cts/slices.py cases`.

## What ran, against what

- Commit `59b844ac` (`59b844ac02f4c82244257c85d8fa92bbb97de148`),
  origin/main's tip when the work started.
- Image: `tools/cts/board-stage.sh imx8mn glmark2`
  (`west build -p always -b imx8m_nano_evk/mimx8mn6/a53 driver/samples/zephyr/glmark2`,
  with `GLMARK2_SRC` at upstream `22c527cb0556f3a1ac4445aaa52cc532760928d5`,
  2023.01), Zephyr `af17c0c8aa2a`, Zephyr SDK 1.0.1. Kconfig in the image:
  `CONFIG_GLMARK2_SIZE="800x600"`, `CONFIG_GLMARK2_ARGS=""` (the default 33
  entries), `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`, `CONFIG_YAKOGL_VIVANTE_IMX8MN=y`.
  Build stamp on the console: `sample: build tree=59b844ac0 table=6c5b8a70`.
- `zephyr.bin` 13544752 bytes, sha256
  `aa549a5b13ee3a4aad91f60622532237cacf778c2afb111ced164586fa614c8d`,
  CRC-32 `fd599aea`. `tools/imx8mn-image-preflight.py zephyr.elf`: PASS
  (base 0x60000000, highest end 0x68344000, marker `gc_wdog_arm: armed`
  found, footprint 137641984).

## The boot route

The board boots the owner's jog chain (U-Boot SPL, a small U-Boot that starts
the jog Zephyr image; `tools/cts/log/2026-12-28-imx8mn-display-b5b51ed7`).
This run did not change it. The image went onto the eMMC's FAT partition from
NXP's Linux, was read from there at the full U-Boot's prompt after a cold
start, and was started by `go`:

1. `IMX8MN_FROM=power tools/board.sh imx8mn linux`, then `power_cycle`: the
   prompt was reached and `run linux_bootcmd` gave NXP's login.
2. `tools/board.sh imx8mn stage <zephyr.bin>`: `/yakogl/zephyr.bin` (sent as
   8887795 gzip bytes in 1153 s, no segment sent again; the runner's estimate
   was about 1124 s at a round trip of 0.33 s) and `/yakogl/left`; the
   sha256 read back from the board is the image's. No `arm`: no `/boot.scr`
   was written.
3. `IMX8MN_FROM=power tools/board.sh imx8mn run --staged <zephyr.bin> records/imx8mn glmark2`,
   then `power_cycle`. At the prompt the runner typed
   `fatload mmc 2:1 0x60000000 /yakogl/zephyr.bin` (13544752 bytes),
   `crc32 0x60000000 0xcead30` (`fd599aea`), `dcache off`, `icache off`,
   `go 0x60000000`. `BOARD_UART` came from the lease.

So the GPU was brought up by our image from a cold start (`Reset cause: POR`
in the full U-Boot), not after NXP's Linux: `gc_power: GPU PLL: 1200000000 Hz
(programmed)`, `gc_power: imx8mn power-up rc=0`, `core clock 600000000 Hz`.

## The runner's verdict line

```
board.sh imx8mn glmark2 rc=4 verdict=died_after=render_step_dev_ready boot=uboot-loady row boot_verdict=done result=record:PROGRESS resets=absent record=594b0505,00000102,00000001,00000005 back_after=366s
```

and its phase scan:

```
imx8mn-scan: verdict=done phases=console_open,waiting,spl_seen,prompt,typed,size_ok,crc_ok,go,end_line,reset_seen,jog_back
```

The image did not die. `boot_verdict=done` and the phase scan are the run:
the end line came 340 s after the `go`, the image held 20 s and reset the SoC
itself (`board: resetting the SoC`), and the board was back 366 s after the
power cycle's SPL. The `rc=4 verdict=died_after=render_step_dev_ready` comes
from the record scan. After the reset the board starts the jog image
(`*** Booting Zephyr OS build v4.4.0-9848-gaf17c0c8aa2a ***`), and that image
prints `yk-record:` lines of its own (uptime 1 ms, sequence 2 to 5). The
console is read until the jog image shows, so those four lines are scanned as
if they were ours, and the last of them (a PROGRESS record) is taken as the
verdict record. Our image's last record is the one before them:

```
yk-record: 594b120e fc3f0086 6184003f 00258320
  GLMARK2 (18) seq 14: score 134 status 1 (pass) scenes ran 33 failed 0 unsupported 0 size 800x600 on-screen; first failed: none; unsupported: none, none; GL errors raised 0, draws that sampled an incomplete texture 0
```

On the jog chain every run that returns to the jog image gets this verdict
until the scan stops at the reset (`U-Boot SPL` after the `go`).

## Resets and span

- GPU resets: 0 (the console's `GPU resets 0`). Board resets: the image's
  own one at its end; none during the scenes.
- The run: `started=2026-12-30 07:39:34`, `ended=2026-12-30 07:46:06` (host
  clock, UTC); `back_after=366s`, `back_to=jog`.

## Cleanup

After the run: `IMX8MN_FROM=power tools/board.sh imx8mn linux` with a power
cycle (the first cold start was missed, `verdict=jog_started`; the second
reached the prompt), `tools/board.sh imx8mn disarm` (`disarm done`), a read
of the FAT partition from the root shell (no `yakogl`, no `boot.scr`), and a
last power cycle with nothing typed: the console showed `jog: the Jog Display
at 800x800`. No `saveenv`, no `fw_setenv`, nothing written outside `/yakogl`.

## Files

- `slice.txt`, `cases.tsv`: the slice.
- `console.txt`: the run's console from U-Boot SPL of the power cycle to the
  jog image after the reset, the runner's `console.txt` without its time
  column and escape bytes.
