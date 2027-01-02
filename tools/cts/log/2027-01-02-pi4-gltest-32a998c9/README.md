<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2027-01-02-pi4-gltest-32a998c9: gl_test on the Pi 4, RAM-ring build

commit: 32a998c9840834693817bb5862ea02f83b7ca088

connected's post-promote stage `board-common-pi4` for 32a998c9, on the Raspberry
Pi 4 (BCM2711, V3D 4.2), 2027-01-02 (board clock). This is a run of a RAM-ring
image, not of the stage's own image (`variant=ramlog`).

## The stage's own run gave no result

`tools/cts/board-stage.sh pi4 common` exited 1 (`common run failed`). Its images
(GM sha256 `b04a12e427810f03aa7c7219c3b2f4d6a0c7061a3d7830de6e24988466b0c74b`,
GT `d5db4c38a7b4db871c811dd527a8114c9ba055dff5c7380501ff70dbeb6022e9`) booted,
the board came back, and the console file stayed empty: the serial bridge timed
out.

```
board.sh pi4 GM rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none resets=0 record=absent back_after=421s
board.sh pi4 GT rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none resets=0 record=absent back_after=421s
```

## What ran

- `west build -p always -b rpi_4b <checkout>/driver/samples/zephyr/gl_test --
  -DZEPHYR_MODULES=<modules> -DYAKOGL_DIR=<checkout>
  -DCONFIG_YAKOGL_RAMLOG=y -DCONFIG_YAKOGL_RAMLOG_ADDR=0x30000000
  -DCONFIG_YAKOGL_RAMLOG_SIZE=0x400000`. rustc 1.101.0-nightly (5d8fec066 2026-10-16),
  Zephyr `af17c0c8aa2a`, SDK 1.0.1.
- Image sha256 `4284cf81c5d6420f3ea2306e06aef90809407e8040ec92062a07b93c0037f484`, build stamp `V3D_BUILD=32a998c98`.
- Run: `BOARD_UART=file:<empty file> RUN_BOUND=60 RETURN_BOUND=660 tools/board.sh pi4
  run <image> <logdir> GT` with the lab's `BOARD_HDMI_TIMINGS`, tryboot. Linux
  cleared the RAM ring's magic word before the run and read the ring after it
  (`tools/cts/pi4-ramlog/README.md`); `ramlog_decode.py` reported no lost byte.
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

From Linux before and after: throttled=0x0, 70.1 C; throttled=0x0, 68.1 C.
`/boot/firmware` had the same file list and the same `config.txt` and
`tryboot.txt` sha256 sums after the run as before it.

## What it says

`v3d_gl_test: 13 of 13 cases passed (2809 ms)`, no timeout, MMU fault or recovery.
