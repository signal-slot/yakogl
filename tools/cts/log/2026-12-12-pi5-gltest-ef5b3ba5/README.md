<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-12-pi5-gltest-ef5b3ba5: gl_test cases 5 58 59 66 67 102 on the Raspberry Pi 5 through the V3D 7.1 table

commit: ef5b3ba55c93456be5e34900c1f853c501aab576

Plan #333 item slice71b (acceptance c6; P9 of `docs/notes/pre-study-rpi5.md`;
issue #7). Run on the Raspberry Pi 5 (BCM2712 D0, V3D 7.1.10) on 2026-12-12,
tryboot at 11:38:28, record end 11:40:27, back on Linux 375 s after the
tryboot (board clock, UTC).

## What ran, against what

- Commit: `ef5b3ba5` (`ef5b3ba55c93456be5e34900c1f853c501aab576`), the tip
  of `origin/main` when the session started; no commit on top of it.
- Image: `driver/samples/zephyr/gl_test` for `rpi_5`, built as
  `zephyr_werror_image` builds it (`west build -p always -b rpi_5 ... --
  -DZEPHYR_MODULES=<tools/cts/zephyr-modules.sh> -DYAKOGL_DIR=<checkout>
  -DYAKOGL_WERROR=ON`), with no warning in the build log. Kconfig in the
  image: `CONFIG_YAKOGL_GPU_V3D71=y` (the GL core through src/v3d's 7.1
  table, cargo feature `gpu-v3d71`), `CONFIG_V3D_GL_TEST_CASES="5,58,59,66,67,102"`,
  `CONFIG_YAKOGL_RPI5_WDOG=y`, `CONFIG_YAKOGL_RPI5_WDOG_HOLD_S=200`.
- Image sha256
  `4d447fec65b1dd057c94f018ebc9eb99d7a486d4d505f65a36bfa885148b3410`,
  2905888 bytes; build stamp `V3D_BUILD=ef5b3ba55`, `zephyr: af17c0c8aa2a`.
- Command: `BOARD_CONSOLE_LOG=<file> BOARD_HOST=<user@board> tools/board.sh
  pi5 run <zephyr.bin> <records/rpi5> gltest-ef5b3ba5`. The farm leased the
  console to the session, so `board.sh` ran in its file mode: the file was
  filled from the console's MCP `serial_read` replies through
  `tools/console_unescape.py`, every byte from before the reboot to the
  record end (offsets 0 to 23138, no gap).

## Verdict, as `tools/board.sh` printed it

```
board.sh pi5 gltest-ef5b3ba5 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end resets=0 record=absent back_after=375s
```

`record=absent`: the gl_test image prints no `yk-record` line; its record is
the console. The image's own verdicts:

```
v3d_gl_test: case 5 PASS
v3d_gl_test: case 58 PASS
v3d_gl_test: case 59 PASS
v3d_gl_test: case 66 PASS
v3d_gl_test: case 67 PASS
v3d_gl_test: case 102 PASS
v3d_gl_test: 6 of 6 cases passed (1245 ms)
v3d_gl_test RECORD end, build ef5b3ba55
```

The OSAL line: `jobs 27 submitted, 27 completed (last rc 0); ... failed 0;
MMU faults 0; recoveries 0; ... hung: none`. No case was refused.

## Resets

None. The GPU had no recovery (`recoveries 0`); the board's one reboot is
the PM watchdog's after the record, which brought it back to Linux as
designed (a new boot id, the staged image and `tryboot.txt` removed by
`board.sh`, `throttled=0x0`).

## Files

- `gltest.console.txt`: the record's console from the board layer's first
  line to `v3d_gl_test RECORD end`, each line stamped when `board.sh` read
  it. The boot loader's lines before it are left out (they name the board).
- `cases.tsv`: written by `tools/cts/slices.py cases` from that console.
