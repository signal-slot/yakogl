<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-31-pi5-gltest-dc8bd438-draw: gl_test after the queue check and the mipmap stamp

commit: dc8bd438e8cdc693bb15156c517f93c1385ba6a2

Plan #634 item pi5-draw-run, issue #34069. Run on the Raspberry Pi 5 (BCM2712
D0, V3D 7.1.10) on 2026-12-31 (UTC), board and console leased together. The
results are read from the console.

## What ran, against what

- Commit, toolchain and runner: as `2026-12-31-pi5-glmark2-dc8bd438-draw`.
- Build: `west build -p always -b rpi_5 <gl_test sample> --
  -DZEPHYR_MODULES=<modules> -DYAKOGL_DIR=<checkout> -DYAKOGL_WERROR=ON`, no
  option set by hand.
- Cases: the image's default list on one context, one boot.
- `GTafter`: image sha256
  `428a06acd42389ba2b325cd8392e4a37cf1f58cb3dcbb5f90fe0f379d2f43589`,
  throttled 0x0 after the run.

## Verdict, as `tools/board.sh` printed it

```
board.sh pi5 GTafter rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end resets=0 record=absent back_after=378s
```

6 of 6 cases passed. The console shows `failed 0; MMU faults 0; recoveries 0`
and `0 allocations refused`.

## Files

- `GTafter.console.txt`: the Zephyr part of the record's console, from the
  board layer's first line to the record end; the boot loader's lines are left
  out.
- `cases.tsv`: one line per case.
