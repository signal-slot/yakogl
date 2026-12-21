<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Armadillo-X2 glmark2-es2 800x600, booted by U-Boot from the eMMC (uboot-mmc), at 1dd0e707

Plan #373 item x2-signoff3-short, issue #23138 (support gate, criterion 3,
the glmark2 part). **Measured on the Armadillo-X2** (Atmark Techno AX2210,
NXP i.MX 8M Plus, Vivante GC7000UL, Armadillo Base OS 3.24, U-Boot
2020.04-at30), which stands in for the Verdin iMX8M Plus (same SoC and GPU),
off the farm. **Boot form: `uboot-mmc`**: one U-Boot one-shot. Atmark's U-Boot
loaded the image from a file on the eMMC (`load mmc 2:5 0x60000000 ...`,
13413496 bytes in 299 ms) and started it with `go 0x60000000`. The next boot
was Armadillo Base OS again. This slice has no kexec-dev run. Run:
2026-12-21, 21:28 to 21:35 UTC.

## What ran, against what

- Commit `1dd0e707` (`1dd0e707b535da434beaaaa82f7e66d9388dd565`), origin/main's
  tip at the session's start, the commit of `2026-12-21-x2-gltest-1dd0e707`.
  It contains `ed5f4bcf7` (`CONFIG_FPU_SHARING=y` as the X2 default, issue
  #29797). The image was built from a clean checkout of exactly that commit;
  it printed `sample: build tree=1dd0e707b`.
- Image: the glmark2 sample with its default list of 33 entries at 800x600
  (`CONFIG_GLMARK2_ARGS=""`), built the way `tools/cts/x2-common.sh` builds
  its GM row:
  `west build -p always -b armadillo_x2/mimx8ml8/a53 driver/samples/zephyr/glmark2
  -- -DZEPHYR_MODULES=<that commit's zephyr-modules.sh> -DYAKOGL_DIR=<checkout>
  -DCONFIG_GC_BOARD_WDOG_SELF_ARM=y -DGLMARK2_SRC=<glmark2 22c527c>`, Zephyr
  `af17c0c8aa2a`. Its `.config` has `CONFIG_FPU_SHARING=y` and `CONFIG_SMP=y`.
  - `zephyr.bin` sha256
    `9a838bea6696c4485520e3246cb0c476a478992adc60e3f94f2fe8527001a1d6`,
    13413496 bytes.
  - Watchdog marker `gc_wdog_arm: armed`: one hit.
  - `python3 -I tools/x2-image-preflight.py` on its `zephyr.elf` and
    `zephyr.bin` printed `PASS`: highest end 0x68312000 (under 0x70000000),
    the marker found in the .bin.
- Commands, all with `BOARD_BOOT=uboot-mmc X2_KEEP_KEY=1`: `tools/board.sh x2
  status` (hook absent), `install` (environment saved first, UNDO printed),
  the gl_test run of `2026-12-21-x2-gltest-1dd0e707`, then
  `RUN_BOUND=1200 … run <image> <logdir>`, `uninstall` (bootcmd restored),
  `status` (hook absent). The `fw_printenv` taken after `uninstall` is
  identical to the one taken before `install`, and to the runner's own backup.

  `RUN_BOUND=1200` is the runner's bound for a glmark2 image on the imx95
  uboot-mmc route; the 33 scenes take about six minutes. No container was
  running. The lease key was persisted for the reboot and the persisted
  `authorized_keys` put back after the return.

## The runner's verdict line

```
board.sh x2 zephyr rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:GLMARK2 resets=unread record=594b120e,fc3f002d,6184003f back_after=396s unsupported=0 uptime=19s
```

The runner's tally: `GLMARK2 (18) seq 14: score 45 status 1 scenes ran 33
failed 0 unsupported 0`. The console's end lines:

```
glmark2: score 45: 33 scenes ran, 0 failed, 0 unsupported (33 list entries)
glmark2: 800x600, shown yes, GPU resets 0, GL errors recorded 0
glmark2: GL errors raised 0, draws that sampled an incomplete texture 0
yakogl: draws refused 0
glmark2: PASS
```

After `board: resetting the SoC`, U-Boot printed `reset cause: watchdog`,
then Linux came up.

## Pictures

The display came up cold in this boot form: `x2 display: cold (HDMIMIX
off), 1920x1080`, `W: hdmi: no hot-plug detect (assumed connected)`, then
`I: hdmi: up, 60.121 Hz, health 0xef01` (stage 8).

**The pictures could not be seen on target:x2-display.** The NanoKVM
screenshots taken while the scenes ran (during `[shading]` and a later scene)
were one uniform dark frame (the same 35537-byte JPEG each time), and so was
the one taken after Linux was back at its login. This repeats what
x2-uboot-display2 and `2026-12-15-x2-glmark2-02d37ba7` reported.

What this session adds: **before** this run, after the gl_test run of the same
session (whose image left HDMI off: `hdmi: on = -22 (stage 0, cold)`), the
NanoKVM showed Linux's boot console normally. After this image drove HDMI from
cold, it showed the dark frame, and kept showing it after Linux had booted and
driven HDMI again. So the capture is lost after our cold HDMI bring-up, not
from the start; that points at what the image does to the HDMI link (or at how
the NanoKVM takes it), not only at the cable to CON8. Nothing was changed to
work around it.

The only check of the pictures is the image's own read of each scene's
window: each of the 33 scenes has a `glmark2-picture` line (corner and centre
probes, crc16, mean) in `console.txt`, and every one says `black no`.

## The console

The serial lease held the bridge's one connection, so `BOARD_UART` was not
set (`resets=unread`). The lease's buffer was read out with `serial_read`.
`console.txt` runs from the hook line `yakogl-netboot: once=...` to U-Boot's
`reset cause: watchdog` after the image's reset. Carriage returns, NULs and
U-Boot's countdown backspaces were removed; the byte the reset garbled shows
as U+FFFD. The Linux boots before and after are left out.
`tools/cts/console-redact.py` rewrote nothing.

## Files

- `slice.txt`.
- `cases.tsv`: 33 scenes and `glmark2 score`, ms a frame, written by
  `python3 -I tools/cts/slices.py cases`; `check` exits 0.
- `console.txt`.
- The runner's own record (`meta.txt`, `INDEX.txt`, `snvs.txt`,
  `env-before.txt`) stays out of the tree. What it says is quoted above.
