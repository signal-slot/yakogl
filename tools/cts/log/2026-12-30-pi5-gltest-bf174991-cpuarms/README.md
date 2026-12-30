<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-30-pi5-gltest-bf174991-cpuarms: gl_test, the four arms of the memory-access builds

commit: bf1749916efd661b45fdb3d376fa3349ac95cb3e

Plan #634 item run-pi5, issue #34069. Run on the Raspberry Pi 5 (BCM2712 D0,
V3D 7.1.10) on 2026-12-30 (UTC), board and console leased together. The results
are read from the console; no picture was captured.

## What ran, against what

- Commit: `bf174991`, on `origin/main`. Every image is built from a detached
  checkout of it, nothing on top, with one toolchain for all arms:
  rustc 1.101.0-nightly (5d8fec066 2026-10-16) with rust-src
  (`RUSTUP_TOOLCHAIN=nightly`), Zephyr SDK 1.0.1.
- Build: `west build -p always -b rpi_5 <sample> -- -DZEPHYR_MODULES=<modules>
  -DYAKOGL_DIR=<checkout> -DYAKOGL_WERROR=ON -DEXTRA_CONF_FILE=<arm conf>`.
- Runs: `BOARD_CONSOLE_LOG=<file> tools/board.sh pi5 run <image> <logdir>
  <name>` (`BOARD_HOST` from the lease), tryboot, one boot a run. A raw-TCP
  relay appended the leased console's forwarded stream to the file.
- Arm conf: `base`, empty; `ua`, `CONFIG_YAKOGL_RUST_UNALIGNED=y`; `sp`,
  `CONFIG_SPEED_OPTIMIZATIONS=y`; `uasp`, both. gl_test has no C++
  exceptions, so its base is size-optimised and links the byte-loop memory
  functions of the SDK's `lib/space/libc.a`: the four arms are four builds.
- Cases: the image's default list on one context.
- Order: base, uasp, ua, sp, one boot each.

- `GTbase`: image sha256 `3563c7c4ab21aed3b093619e7de1e3a1abb6320abc925c869b1637e2b04767f7`, throttled before 0x0, after 0x0.
- `GTuasp`: image sha256 `eb923d330d19d55156e54779036fe1f9c977703429a517262a47fb0a049aff08`, throttled before 0x0, after 0x0.
- `GTua`: image sha256 `064a06948dcc93e9ee05bb17d454c3b46c6f56558df63431770670caa1a96745`, throttled before 0x0, after 0x0.
- `GTsp`: image sha256 `ac8d8faf55ccb895498dc14e9a2a28d5f058fe67fcdd3fbda80110dd6173a8a7`, throttled before 0x0, after 0x0.

## Verdicts, as `tools/board.sh` printed them

```
board.sh pi5 GTbase rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end resets=0 record=absent back_after=374s
board.sh pi5 GTuasp rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end resets=0 record=absent back_after=372s
board.sh pi5 GTua rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end resets=0 record=absent back_after=374s
board.sh pi5 GTsp rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end resets=0 record=absent back_after=371s
```

## The run's own time

- base: 6 of 6 cases passed (1246 ms)
- uasp: 6 of 6 cases passed (1242 ms)
- ua: 6 of 6 cases passed (1246 ms)
- sp: 6 of 6 cases passed (1242 ms)

This time holds the start-up, the shader compiles and the GPU waits of the
whole list; it is one boot an arm and not a time per frame. No console has a
fault, a GPU reset or a failed case.

## Files

- `<run>.console.txt`: the Zephyr part of the record's console, from the
  board layer's first line to the record end; the boot loader's lines are
  left out.
- `cases.tsv`: one line per case and arm.
