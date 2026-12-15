<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Armadillo-X2 glmark2-es2 800x600, booted by U-Boot from the eMMC (uboot-mmc), at 02d37ba7

Plan #373 item x2-signoff-bench, issue #23138 (support gate, criterion 3, the
glmark2 part). **Measured on the Armadillo-X2** (Atmark Techno AX2210, NXP
i.MX 8M Plus, Vivante GC7000UL, Armadillo Base OS 3.24, U-Boot
2020.04-at30), which stands in for the Verdin iMX8M Plus (same SoC and GPU),
off the farm. **Boot form: `uboot-mmc`**: one U-Boot one-shot. Atmark's U-Boot
loaded the image from a file on the eMMC (`load mmc 2:5 0x60000000
/tmp/yakogl/once-….bin`, 13210152 bytes in 294 ms) and started it with `go
0x60000000`. The next boot was Armadillo Base OS again. This slice has no
kexec-dev run. Run: 2026-12-15, 04:54 to 05:01 UTC.

## What ran, against what

- Commit `02d37ba7` (`02d37ba7ae21055072534117c9e2a5e0a520c7da`), the commit
  of the `x2-gles2` slices (`2026-12-14-x2-gles2-02d37ba7-a`) and of
  `2026-12-14-x2-gltest-02d37ba7`. The image was built in a git worktree of
  exactly that commit.
- Image: the glmark2 sample with its default list of 33 entries at 800x600
  (`CONFIG_GLMARK2_ARGS=""`), built the way `tools/cts/x2-common.sh` builds
  its GM row:
  `west build -p always -b armadillo_x2/mimx8ml8/a53 driver/samples/zephyr/glmark2
  -- -DZEPHYR_MODULES=<that commit's zephyr-modules.sh> -DYAKOGL_DIR=<worktree>
  -DCONFIG_GC_BOARD_WDOG_SELF_ARM=y -DGLMARK2_SRC=<glmark2 22c527c>`, Zephyr
  `af17c0c8aa2a`.
  - `zephyr.bin` sha256
    `f2f8fe7ed252045aba29f36d392dadab23feeef2bbe5d3757c583f41d90aaead`,
    13210152 bytes. Two clean builds on different machines gave the same
    sha256.
  - Watchdog marker `gc_wdog_arm: armed`: one hit.
  - `python3 -I tools/x2-image-preflight.py` on its `zephyr.elf` printed
    `PASS`: lowest paddr 0x60000000, highest end 0x6a132000 (under
    0x70000000), the marker in a PT_LOAD segment.
- Commands, all with `BOARD_BOOT=uboot-mmc X2_KEEP_KEY=1`:
  1. `tools/board.sh x2 status`: hook absent.
  2. `install`: environment saved first, UNDO printed.
  3. `RUN_BOUND=1200 … run <image> <logdir>`.
  4. `uninstall`: bootcmd restored.
  5. `status`: hook absent.

  The `fw_printenv` taken after `uninstall` is identical to the backup taken
  before `install`.

  `RUN_BOUND=1200` is the runner's bound for a glmark2 image on the imx95
  uboot-mmc route. The 33 scenes take about six minutes.

  No container was running. The lease key was persisted for the reboot, and
  the persisted `authorized_keys` was put back after the return
  (`key_restore=persisted copy back after the return`).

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
then Linux came up. ssh was back 396 s after the reboot.

## Pictures

The display came up cold in this boot form: `x2 display: cold (HDMIMIX
off), 1920x1080`, then `I: hdmi: up, 60.121 Hz, health 0xef01` (stage 8).
The image also logged `W: hdmi: no hot-plug detect (assumed connected)`.

**The pictures could not be seen on target:x2-display.** Each NanoKVM
screenshot while the scenes ran (during `[shading]`, `[desktop]` and
`[buffer]`) was the same uniform dark frame. So was a screenshot taken after
Linux was back up, even though Linux reported HDMI `connected` and
`enabled`. Before the session, at 04:12 UTC, the NanoKVM showed Linux's
console normally. This repeats what x2-uboot-display2 reported: no HPD, no
picture captured.

The only check of the pictures is the image's own read of each scene's
window. Each of the 33 scenes has a `glmark2-picture` line (corner and
centre probes, crc16, mean) in `console.txt`, and every one says `black no`.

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
