<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2027-01-02-pi4-gltest-32a998c9: the Pi 4 common set, console from the RAM ring

commit: 32a998c9840834693817bb5862ea02f83b7ca088

The post-landing stage of the common set on the Raspberry Pi 4 (BCM2711, V3D
4.2), run on 2027-01-02.

## Why not the stage's own run

`tools/cts/board-stage.sh pi4 common` built both images and ran them, but the
serial console's bridge was offline: each row's console had no byte and read
`verdict=no_end_line result=none record=absent resets=0`. Nothing of that run
is a result. The same two samples at the same commit were then built with the
RAM ring added and run again; that run is this slice.

## What ran

- `west build -p always -b rpi_4b <checkout>/driver/samples/zephyr/gl_test --
  -DZEPHYR_MODULES=<modules> -DYAKOGL_DIR=<checkout>
  -DCONFIG_YAKOGL_RAMLOG=y -DCONFIG_YAKOGL_RAMLOG_ADDR=0x30000000
  -DCONFIG_YAKOGL_RAMLOG_SIZE=0x400000`, Zephyr `af17c0c8aa2a`.
- Image sha256 `4284cf81c5d6420f3ea2306e06aef90809407e8040ec92062a07b93c0037f484`.
- `BOARD_UART=file:<empty file> RUN_BOUND=60 RETURN_BOUND=660 tools/board.sh pi4
  run <image> <logdir> GT` with the lab's `BOARD_HDMI_TIMINGS`, tryboot. Linux
  cleared the ring's magic word before the run and read the ring after it
  (`tools/cts/pi4-ramlog/README.md`).

## Verdict

As `tools/board.sh` printed it (it saw no console, so no end line):

```
board.sh pi4 GT rc=4 verdict=no_end_line boot=tryboot row boot_verdict=no_end_line result=none resets=0 record=absent back_after=263s
```

As `tools/board.sh pi4 tally` gives it on a copy of the record with the ring's
text as `console.txt`:

```
board.sh pi4 GT rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end resets=0 record=absent back_after=263s
```

`vcgencmd get_throttled` on Linux read 0x0 before and after.
