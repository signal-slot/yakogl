<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-31-pi5-gltest-4e8df3a3-cpudefault: gl_test, the landed defaults

commit: 4e8df3a3ee7a559f427979ce98d21b98aedc209a

Plan #634 item after-pi5, issue #34069. Run on the Raspberry Pi 5 (BCM2712 D0,
V3D 7.1.10) on 2026-12-31 (UTC), board and console leased together. The results
are read from the console; no picture was captured.

## What ran, against what

- Commit, toolchain and runner: as in
  `2026-12-31-pi5-glmark2-4e8df3a3-cpudefault`.
- Build: `west build -p always -b rpi_5 <gl_test sample> --
  -DZEPHYR_MODULES=<modules> -DYAKOGL_DIR=<checkout> -DYAKOGL_WERROR=ON`, no
  option set by hand. The configure output prints `YakoGL: Rust target
  features '-strict-align'`; `zephyr.map` has the four memory functions in
  `libyakogl.a(yakogl_mem.o)`. `.config` has `CONFIG_YAKOGL_RUST_UNALIGNED=y`
  and `CONFIG_SIZE_OPTIMIZATIONS=y`.
- Cases: the image's default list on one context, one boot.
- `GTdef`: image sha256
  `60af4fe510ad4e1919bb6e96128e7d9a2846bbb8be4b8df0a237241cc4918f23`,
  throttled 0x0 before and after.

## Verdict, as `tools/board.sh` printed it

```
board.sh pi5 GTdef rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end resets=0 record=absent back_after=377s
```

## The run's own time

6 of 6 cases passed (1242 ms; the `ua` boot of
`2026-12-30-pi5-gltest-bf174991-cpuarms`: 1246 ms). This time holds the
start-up, the shader compiles and the GPU waits of the whole list; it is one
boot and not a time per frame. The console shows `MMU faults 0; recoveries 0`
and no failed case.

## Files

- `GTdef.console.txt`: the Zephyr part of the record's console, from the board
  layer's first line to the record end; the boot loader's lines are left out.
- `cases.tsv`: one line per case.
