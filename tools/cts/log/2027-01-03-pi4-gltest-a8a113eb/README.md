<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2027-01-03-pi4-gltest-a8a113eb: gl_test on the Pi 4, RAM-ring build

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

- `west build -p always -b rpi_4b <checkout>/driver/samples/zephyr/gl_test --
  -DZEPHYR_MODULES=<modules> -DYAKOGL_DIR=<checkout>
  -DCONFIG_YAKOGL_RAMLOG=y -DCONFIG_YAKOGL_RAMLOG_ADDR=0x30000000
  -DCONFIG_YAKOGL_RAMLOG_SIZE=0x400000`. rustc 1.101.0-nightly (5d8fec066 2026-10-16),
  Zephyr `af17c0c8aa2a`, SDK 1.0.1.
- Image sha256 `6dafa03a5185da15dbb9a3ed7997d1364ab544b28a8e3f37ecf7e000b01a081a`, build stamp `V3D_BUILD=a8a113ebe`.
- Run: `BOARD_UART=file:<empty file> RUN_BOUND=60 RETURN_BOUND=660 tools/board.sh pi4
  run <image> <logdir> GT` with the lab's `BOARD_HDMI_TIMINGS`, tryboot. Linux
  cleared the RAM ring's magic word before the run and read the ring after it
  (`tools/cts/pi4-ramlog/README.md`); `ramlog_decode.py` exited 0.
  `GT.console.txt` is that text.

## Verdicts

As `tools/board.sh` printed it (it saw no console, so no end line):

```
board.sh pi4 GT rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none resets=0 record=absent back_after=262s
```

As `tools/board.sh pi4 tally` gives it on a copy of the record with the ring's text as
`console.txt`:

```
board.sh pi4 GT rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end resets=0 record=absent back_after=262s
```

From Linux before and after: throttled=0x0, 71.5 C; throttled=0x0, 69.1 C.
`/boot/firmware` had the same file list and the same `config.txt` and
`tryboot.txt` sha256 sums after the run as before it.

## What it says

`v3d_gl_test: 13 of 13 cases passed (2809 ms)`, no timeout, MMU fault or recovery.
