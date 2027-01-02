<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2027-01-03-pi4-glmark2-a8a113eb: glmark2 on the Pi 4, RAM-ring build

commit: a8a113ebe65c7b37012beecb3703a96977fd631d

connected's post-promote stage `board-common-pi4` for a8a113eb, on the Raspberry
Pi 4 (BCM2711, V3D 4.2), 2027-01-03 (board clock, UTC+9). This is a run of a
RAM-ring image, not of the stage's own image (`variant=ramlog`).

## The stage's own run gave no result

`tools/cts/board-stage.sh pi4 common` exited 1 (`common run failed`). Its images
(GM sha256 `de35dc08e6f1c327b6a6077b6326be7a32db12df60fd9ee11ccc6dc356a45a7e`,
GT `a0c647c20bf9dd85d674460621295e4450997887eaa644dd03c7e0625f1ffe7a`) booted,
the board came back, and nothing was captured: connecting to the serial bridge
timed out. The raw directory of that run went with its task machine; these are
the verdict lines it printed.

```
board.sh pi4 GM rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none resets=0 record=absent back_after=420s
board.sh pi4 GT rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none resets=0 record=absent back_after=421s
```

## What ran

- `west build -p always -b rpi_4b <checkout>/driver/samples/zephyr/glmark2 --
  -DZEPHYR_MODULES=<modules> -DYAKOGL_DIR=<checkout> -DGLMARK2_SRC=<GLMARK2_SRC>
  -DCONFIG_YAKOGL_RAMLOG=y -DCONFIG_YAKOGL_RAMLOG_ADDR=0x30000000
  -DCONFIG_YAKOGL_RAMLOG_SIZE=0x400000`. rustc 1.101.0-nightly (5d8fec066 2026-10-16),
  Zephyr `af17c0c8aa2a`, SDK 1.0.1,
  glmark2 `22c527cb`.
- Image sha256 `36cf3baba8b794a15668e9c95d06b36a64dfaa36d2e884332a3b817f240b181c`, build stamp `YAKOGL_SAMPLE_TREE=a8a113ebe YAKOGL_SAMPLE_TABLE=6c5b8a70`.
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

From Linux before and after: throttled=0x0, 64.2 C; throttled=0x0, 70.6 C.
`/boot/firmware` had the same file list and the same `config.txt` and
`tryboot.txt` sha256 sums after the run as before it.

## What it says

The console: `glmark2: score 223: 33 scenes ran, 0 failed, 0 unsupported (33 list entries)`,
`glmark2: 800x600, shown yes, GPU resets 0, GL errors recorded 0`, `yakogl: draws refused 0`,
`glmark2: PASS`. The pictures were not looked at by eye.
