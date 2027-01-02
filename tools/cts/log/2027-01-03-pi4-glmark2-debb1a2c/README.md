<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2027-01-03-pi4-glmark2-debb1a2c: glmark2-es2 on the Pi 4, RAM-ring build

commit: debb1a2cf366bfb8074933de108aedc20da87f99

connected's post-promote stage `board-common-pi4` for debb1a2c, on the Raspberry
Pi 4 (BCM2711, V3D 4.2), 2027-01-03 (board clock, UTC+9). This is a run of a
RAM-ring image, not of the stage's own image (`variant=ramlog`).

## The stage's own run gave no result

`tools/cts/board-stage.sh pi4 common` exited 1 (`common run failed`). Its images
(GM sha256 `7dcd0fdcadb475af045a81340bfb55eef564a825708a294ae53838fa1d75f2a8`,
GT `af368886eeaeaa0f39d5611567506a24078d4ee8c85191b379f12fa0a077bdc8`) booted,
the board came back, and nothing was captured: connecting to the serial bridge
timed out. The raw directory of that run went with its task machine; these are
the verdict lines it printed.

```
board.sh pi4 GM rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none resets=0 record=absent back_after=421s
board.sh pi4 GT rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none resets=0 record=absent back_after=420s
```

## What ran

- `west build -p always -b rpi_4b <checkout>/driver/samples/zephyr/glmark2 --
  -DZEPHYR_MODULES=<modules> -DYAKOGL_DIR=<checkout> -DGLMARK2_SRC=<GLMARK2_SRC>
  -DCONFIG_YAKOGL_RAMLOG=y -DCONFIG_YAKOGL_RAMLOG_ADDR=0x30000000
  -DCONFIG_YAKOGL_RAMLOG_SIZE=0x400000`. rustc 1.101.0-nightly (5d8fec066 2026-10-16),
  Zephyr `af17c0c8aa2a`, SDK 1.0.1, glmark2 `22c527cb`.
- Image sha256 `4385015eb385704705d5f3cf6e58e23341903efb574c2216956121a825482660`, build stamp `YAKOGL_SAMPLE_TREE=debb1a2cf YAKOGL_SAMPLE_TABLE=6c5b8a70`.
- Run: `BOARD_UART=file:<empty file> RUN_BOUND=60 RETURN_BOUND=660 tools/board.sh pi4
  run <image> <logdir> GM` with the lab's `BOARD_HDMI_TIMINGS`, tryboot. Linux
  cleared the RAM ring's magic word before the run and read the ring after it
  (`tools/cts/pi4-ramlog/README.md`); `ramlog_decode.py` exited 0.
  `GM.console.txt` is that text.

## Verdicts

As `tools/board.sh` printed it (it saw no console, so no end line):

```
board.sh pi4 GM rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none resets=0 record=absent back_after=423s
```

As `tools/board.sh pi4 tally` gives it on a copy of the record with the ring's text as
`console.txt`:

```
board.sh pi4 GM rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f00df,6184003f,00258320 back_after=423s unsupported=0
```

From Linux before and after: throttled=0x0, 67.6 C; throttled=0x0, 71.1 C.
`/boot/firmware` had the same file list and the same `config.txt` and
`tryboot.txt` sha256 sums after the run as before it.

## What it says

The console: `glmark2: score 223: 33 scenes ran, 0 failed, 0 unsupported (33 list entries)`,
`glmark2: 800x600, shown yes, GPU resets 0, GL errors recorded 0`, `yakogl: draws refused 0`,
`glmark2: PASS`. The pictures were not looked at by eye.
