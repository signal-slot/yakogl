<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-13-pi5-gltest-837305c4: GT of `board-stage.sh pi5 common` on the Raspberry Pi 5 through the V3D 7.1 table

commit: 837305c42bae127c97cb7b1022990b3bc00a96d4

Plan #379 item gm71-board (item 13 of `docs/notes/rpi5-deqp-glmark2.md`
section 7; issue #7). The first run of the Pi 5's common set through the
stage, `tools/cts/board-stage.sh pi5 common`, on the Raspberry Pi 5 (BCM2712
D0, V3D 7.1.10) on 2026-12-13: tryboot at 07:19:30, record end 07:21:51,
back on Linux 370 s after the tryboot (host clock, UTC).

## What ran, against what

- Commit: `837305c4` (`837305c42bae127c97cb7b1022990b3bc00a96d4`), the tip
  of `origin/main` when the session started; no commit on top of it.
- Command (names only, no values): `BOARD_CONSOLE_LOG=<file>
  tools/cts/board-stage.sh pi5 common`, with the board and console taken
  from the farm's leases. The stage ran `tools/cts/cts-common.sh pi5 build
  build/common/pi5-837305c4 GT` and then `TREE_ROWS=1 tools/cts/cts-common.sh
  pi5 run ...`, that is `tools/board.sh pi5 tree tools/cts/common-tree.txt
  records/pi5/common-837305c4` with the GT row only.
- GM (glmark2) was neither built nor run. `PI5_COMMON_GM` was unset, and the
  stage named the gap in its own words:

  ```
  board-stage.sh: pi5 common: gap: GM (glmark2) is not built or run: its rpi_5 image links -Werror, but the 7.1 table samples no texture yet (P10); docs/notes/rpi5-deqp-glmark2.md section 7, item 5. PI5_COMMON_GM=1 builds and runs it
  ```

  At `837305c4` the 7.1 table's texture path is still compiled only with
  `host-test` (`src/v3d/table71.rs`, `REF_NO_TEXTURES`). A product
  `gpu-v3d71` image samples no texture, so GM waits on P10.
- Image: GT of `tools/cts/common-tree.txt`, `driver/samples/zephyr/gl_test`
  for `rpi_5` with `-DYAKOGL_WERROR=ON`. Its build log has no warning.
  Kconfig in the image: `CONFIG_YAKOGL_GPU_V3D71=y` (the GL core through
  src/v3d's 7.1 table, cargo feature `gpu-v3d71`),
  `CONFIG_V3D_GL_TEST_CASES="5,58,59,66,67,102"` (boards/rpi_5.conf),
  `CONFIG_YAKOGL_RPI5_WDOG=y`, `CONFIG_YAKOGL_RPI5_WDOG_HOLD_S=200`.
- Image sha256
  `5637fcfeebddc345e6f990d7323f72abf47daf914cc61cef706be92bcaf1e1a8`,
  2905888 bytes; build stamp `V3D_BUILD=837305c42`, `zephyr: af17c0c8aa2a`.
- Console: the farm leased the console to the session, so `board.sh` ran in
  its file mode. The file was filled from the console MCP's `serial_read`
  replies through `tools/console_unescape.py --json --since <offset>`, with
  every byte from before the reboot to the record end (offsets 0 to 23112,
  no gap, no escape warning).

## Verdict, as `tools/board.sh` printed it

```
board.sh pi5 GT rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end resets=0 record=absent back_after=370s
```

The tree exited 0 (`cts-common: board.sh tree rc=0`) and the stage ended with
`board-stage.sh: pi5 common at 837305c4 done`. `record=absent`: the gl_test
image prints no `yk-record` line, so its record is the console. The image's
own verdicts:

```
v3d_gl_test: case 5 PASS
v3d_gl_test: case 58 PASS
v3d_gl_test: case 59 PASS
v3d_gl_test: case 66 PASS
v3d_gl_test: case 67 PASS
v3d_gl_test: case 102 PASS
v3d_gl_test: 6 of 6 cases passed (1244 ms)
v3d_gl_test RECORD end, build 837305c42
```

The OSAL line: `jobs 27 submitted, 27 completed (last rc 0); ... failed 0;
MMU faults 0; recoveries 0; ... hung: none`. No case was refused.

## Resets

None. The board rebooted once, when the PM watchdog fired after the record.
That reboot brought it back to Linux as designed: `board.sh` read
`throttled=0x0` before and after the run, and it removed the staged image
and `tryboot.txt` and read the clean-up back.

## Files

- `gltest.console.txt`: the record's console from the board layer's first
  line to `v3d_gl_test RECORD end`, each line stamped when `board.sh` read
  it. The boot loader's lines before it are left out because they name the
  board.
- `cases.tsv`: written by `tools/cts/slices.py cases` from that console.
