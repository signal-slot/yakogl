<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-31-pi5-gltest-f36c92be-depth: gl_test with V3D 7.1 sampling depth from its depth buffer

commit: f36c92bee97895aabbeb89ccc1e5b33a428f5ddf

Plan #634 item pi5-depth-run, issue #34069. Run on the Raspberry Pi 5 (BCM2712
D0, V3D 7.1.10) on 2026-12-31 (UTC), board and console leased together. The
results are read from the console.

## What ran, against what

- Commit, toolchain and runner: as the `after` arm of
  `2026-12-31-pi5-glmark2-f36c92be-depth`.
- Build: `west build -p always -b rpi_5 <gl_test sample> --
  -DZEPHYR_MODULES=<modules> -DYAKOGL_DIR=<checkout> -DYAKOGL_WERROR=ON`, no
  option set by hand.
- Cases: the image's default list on one context, one boot.
- `GTafter`: image sha256
  `3b8ec593d00da89260b2fb0dc7f7c6fe8f7ce14c27d4dc2b37f10114e0f8157f`,
  throttled 0x0 before and after.

## Verdict, as `tools/board.sh` printed it

```
board.sh pi5 GTafter rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end resets=0 record=absent back_after=374s
```

6 of 6 cases passed. The console shows `failed 0; MMU faults 0; recoveries 0`
and `0 allocations refused`.

## Files

- `GTafter.console.txt`: the Zephyr part of the record's console, from the
  board layer's first line to the record end; the boot loader's lines are left
  out.
- `cases.tsv`: one line per case.
