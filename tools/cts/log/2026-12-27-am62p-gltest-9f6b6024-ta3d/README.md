<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-27-am62p-gltest-9f6b6024-ta3d

Verdin AM62P, gl_test case 267 `ta3d` alone with the PowerVR HWPerf stream
on: the stand-in of issue #33927 (what a 3D job costs a TA job that runs
beside it).

## What ran, against what

- origin/main `9f6b6024` (`9f6b60243b59cfae8132a4ad34cf4ac27e5b16db`), and on
  top of it the one commit that adds the case, `aa0478630`
  (`aa047863027934738864a0b5dba91a2f547b7f45`; the image's build line says
  `tree=aa0478630`).
- Image sha256 `befe023b7d8dce40184ac9f64175c2bf5afe37f0ed983e6b2a0c1496d3e1b515`,
  build stamp `YAKOGL_SAMPLE_TABLE=6c5b8a70,YAKOGL_SAMPLE_TREE=aa0478630`,
  Zephyr `af17c0c8aa2a`.

## The commands

```
PVR_ARM_CONF=<overlay> tools/cts/common-images.sh --cases 267 am62p tools/cts/common-tree.txt <img-dir> GT
# overlay (-DEXTRA_CONF_FILE): CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF=y
BOARD_BOOT=uboot-mmc BOARD_HOST=... BOARD_UART=file:<path> tools/board.sh am62p run <img-dir>/GT/zephyr/zephyr.bin <logdir> ta3d
```

Kconfig in the image: `CONFIG_GL_TEST_CASES="267"`,
`CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF=y` (buffer 1024 KiB),
`CONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y`.

The farm's console lease held the serial bridge, so the console came from
a file (`BOARD_UART=file:`, "The am62p console file" in `tools/board.sh`):
the lease's replies were appended to it through
`tools/console_unescape.py`, whole, from the console's first byte to the
Linux login prompt.

## Verdict

```
board.sh am62p ta3d rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=250s
```

The image's own lines: `gl_test: case 267 ta3d: PASS`,
`gl_test: all: 0 of 1 cases failed`.

## Files

- `console.txt`: the run's `console.txt` as `tools/board.sh` wrote it, whole,
  with the module and carrier serial numbers, the board's host name and the
  tty name replaced (`<serial>`, `<board-host>`, `<tty>`) and bytes that are
  not printable ASCII as `?`. The time at the start of a line is when
  board.sh read the line from the console file, which was filled a reply
  at a time: it is not when the board printed it. The case's own times are
  the firmware's (HWPerf) and the GPU's busy counters.
- `cases.tsv`: `slices.py cases`.

How to read the case's lines: the header of
`driver/tools/pvrlab/gl_test_ta3d.inc`.

## Resets

GPU recoveries 0 (the console's `HWR counter 0`; board.sh's `resets=0`).
The board rebooted only as the route does: into the image, and back into
Linux when the image reset the SoC after `gl_test: done`.

## Span

Board.sh's clock (UTC) 2026-12-27, 07:26:45 (start) to 07:31:18 (Linux
answering again); `back_after=250s`.
