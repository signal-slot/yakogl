<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2027-01-02-pi4-glmark2-32a998c9: glmark2 on the Pi 4, RAM-ring build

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

- `west build -p always -b rpi_4b <checkout>/driver/samples/zephyr/glmark2 --
  -DZEPHYR_MODULES=<modules> -DYAKOGL_DIR=<checkout> -DGLMARK2_SRC=<GLMARK2_SRC>
  -DCONFIG_YAKOGL_RAMLOG=y -DCONFIG_YAKOGL_RAMLOG_ADDR=0x30000000
  -DCONFIG_YAKOGL_RAMLOG_SIZE=0x400000`. rustc 1.101.0-nightly (5d8fec066 2026-10-16),
  Zephyr `af17c0c8aa2a`, SDK 1.0.1, glmark2 `22c527cb`.
- Image sha256 `95436f5e3339d43fd2b1adc81208bc34d055973a4409141ac52ede0cf895dc68`, build stamp `YAKOGL_SAMPLE_TREE=32a998c98 YAKOGL_SAMPLE_TABLE=6c5b8a70`.
- Run: `BOARD_UART=file:<empty file> RUN_BOUND=60 RETURN_BOUND=660 tools/board.sh pi4
  run <image> <logdir> GM` with the lab's `BOARD_HDMI_TIMINGS`, tryboot. Linux
  cleared the RAM ring's magic word before the run and read the ring after it
  (`tools/cts/pi4-ramlog/README.md`); `ramlog_decode.py` reported no lost byte.
  `GM.console.txt` is that text.

## Verdicts

As `tools/board.sh` printed it (it saw no console, so no end line):

```
board.sh pi4 GM rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none resets=0 record=absent back_after=422s
```

As `tools/board.sh pi4 tally` gives it on a copy of the record with the ring's text as
`console.txt`:

```
board.sh pi4 GM rc=0 verdict=done boot=tryboot row boot_verdict=complete result=record:GLMARK2 resets=0 record=594b1201,fc3f00e0,6184003f,00258320 back_after=422s unsupported=0
```

From Linux before and after: throttled=0x0, 66.2 C; throttled=0x0, 70.6 C.
`/boot/firmware` had the same file list and the same `config.txt` and
`tryboot.txt` sha256 sums after the run as before it.

## What it says

The console: `glmark2: score 224: 33 scenes ran, 0 failed, 0 unsupported (33 list entries)`,
`glmark2: 800x600, shown yes, GPU resets 0, GL errors recorded 0`, `yakogl: draws refused 0`,
`glmark2: PASS`. The pictures were not looked at by eye.
