<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-26-am62p-gltest-0e4a3a2a-ta3d

Verdin AM62P, gl_test case 267 `ta3d` alone with the PowerVR HWPerf stream
on: the stand-in of issue #33927 (what a 3D job costs a TA job that runs
beside it).

## What ran, against what

- origin/main `0e4a3a2a` (`0e4a3a2ae3ddb5b633dbef33fc17845c074a7370`), and on
  top of it the one commit that adds the case,
  `f3c4571bd` (`f3c4571bde45b097411a1751557504648d8826cc`). The image's build line says `tree=bacdbed4a`: that is
  the same tree, built before the commit's message was reworded.
- Image sha256 `0d7f49e456336f35ea33ab8ffefbe9a937452b17527ebbd716d1b5517c30b61f`,
  build stamp `YAKOGL_SAMPLE_TABLE=6c5b8a70,YAKOGL_SAMPLE_TREE=bacdbed4a`,
  Zephyr `af17c0c8aa2a`.

## The commands

```
PVR_ARM_CONF=<overlay> tools/cts/common-images.sh --cases 267 am62p tools/cts/common-tree.txt <img-dir> GT
# overlay (-DEXTRA_CONF_FILE): CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF=y
```

Kconfig in the image: `CONFIG_GL_TEST_CASES="267"`,
`CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF=y` (buffer 1024 KiB),
`CONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y`.

The farm's console lease held the serial bridge, so `tools/board.sh am62p
run` was not used: the run was made by hand with the steps of its
uboot-mmc route as `tools/board.sh --dry-run am62p run` prints them
(`BOARD_BOOT=uboot-mmc`):

1. copy the image to the board's stage directory as `once-<token>.bin` and
   compare its sha256 there;
2. `fw_setenv` of `yako_once`, `yako_src=mmc`, `yako_file`;
3. `systemctl reboot`; the console read through the lease;
4. after the run: Linux back, `yako_once` empty, the staged image removed.

So there is no run directory, no `INDEX.txt` and no `verdict=` line of
board.sh. The verdict is the image's own lines, in `console.txt`:
`gl_test: case 267 ta3d: PASS`, `gl_test: all: 0 of 1 cases failed`,
`GPU recoveries 0 (HWR counter 0)`.

## Files

- `console.txt`: an excerpt of the console, copied by hand from the
  lease's replies. Kept: the build and watchdog lines, the case's
  calibration lines, every check line seen, each variant's `busy`,
  `hwperf` and `histogram` lines, and the per-task lines of one job of
  some variants (a job is given whole or not at all, except `end80` and
  `covermq`, whose first lines were cut by the reply). Left out: the boot
  loader, the HWRT dumps, the drain's totals and lane lines, the other
  jobs' task lines, the `begin` lines of six variants, check lines 11
  to 13, 15 and 16 (not read back), the wait's re-post warnings, the
  drain's warning at each wrap of the HWPerf buffer, and the pool summary
  but its last two lines.
- `cases.tsv`: `slices.py cases`.

## Resets

GPU recoveries 0 (the console's `HWR counter 0`). The board rebooted only
as the route does: into the image, and back into Linux when the image's
watchdog ran out after `gl_test: done`.

## Earlier attempts of the session (no slice)

- A first image, whose context A drew the whole mesh visibly, never
  completed its first kick: the parameter-buffer freelist stopped at 1536
  pages. The case was changed (culled draws).
- A run of this image whose variant `endstart` had no 3D job ending inside
  the TA job (the first 3D job was too short); the variant was changed and
  the image rebuilt.
- One boot of this slice's image gave no console at all through the lease
  (the board ran it and came back); it was run again, and that run is this
  slice.

## Span

Board clock 2026-12-26, 22:17:35 UTC (the reboot) to 22:20:14 UTC (Linux
answering again).
