<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-15-pi5-gltest-04aaf6ba: gl_test's default list on the Raspberry Pi 5 through the V3D 7.1 table

commit: 04aaf6baa61fef1b1a0e186ce1f2e5acc67548b7

Plan #379 item gm71-tex2 (item 13 of docs/notes/rpi5-deqp-glmark2.md
section 7; issue #7), the GT row of `tools/cts/board-stage.sh pi5 common`,
run on the Raspberry Pi 5 (BCM2712 D0, V3D 7.1.10) on 2026-12-15 (UTC) with
the board, its console and its HDMI capture leased together. The results
are read from the console.

## What ran, against what

- Commit: `04aaf6ba` (`04aaf6baa61fef1b1a0e186ce1f2e5acc67548b7`), the tip
  of `origin/main` when the session started, no commit on top. It contains
  `0198ce921` and `3fd63d1ef`.
- Image: `driver/samples/zephyr/gl_test` for `rpi_5`, built by
  `tools/cts/cts-common.sh pi5 build` (`-DYAKOGL_WERROR=ON`), the image's
  default list `5,58,59,66,67,102` on one context. Image sha256
  `13ee335f0390a43218e9764bf29c8d396943151563f5a2525c9e9c890231b2a8`,
  3288392 bytes; build stamp `V3D_BUILD=04aaf6baa`, `zephyr: af17c0c8aa2a`.
- Command (knob names only): `BOARD_CONSOLE_LOG=<file>
  BOARD_HOST=<user@board> PI5_COMMON_GM=1 tools/cts/board-stage.sh pi5
  common`, whose run step is `TREE_IMAGE_DIR=build/common/pi5-04aaf6ba
  tools/board.sh pi5 tree tools/cts/common-tree.txt
  records/pi5/common-04aaf6ba` (rows GM and GT; the dry run is in
  `2026-12-15-pi5-glmark2-04aaf6ba/README.md`). This slice is the GT run's
  record, `records/pi5/common-04aaf6ba/20261215-0329-GT-13ee335f`.
- `board.sh` ran in its console-file mode. The file was filled from the
  console MCP's `serial_read` replies through `tools/console_unescape.py
  --json`, from the reboot into the image to the record end.

## Verdict, as `tools/board.sh` printed it

```
board.sh pi5 GT rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end resets=0 record=absent back_after=373s
```

The tree's recomputation from the run's files gives the same line. Tryboot
at 03:30:00, record end at 03:32:41, back on Linux 373 s after the tryboot,
no reset (UTC). The image's own verdicts:

```
v3d_gl_test: case 5 PASS
v3d_gl_test: case 58 PASS
v3d_gl_test: case 59 PASS
v3d_gl_test: case 66 PASS
v3d_gl_test: case 67 PASS
v3d_gl_test: case 102 PASS
v3d_gl_test: 6 of 6 cases passed (1244 ms)
v3d_gl_test RECORD end, build 04aaf6baa
```

The OSAL: 27 jobs submitted, 27 completed, failed 0, MMU faults 0,
recoveries 0, hung none. Every case passed; nothing here needs a cause.

## One copy gap in the console

The console text has one gap: two `gl_test: px GGGG...` rows (92 bytes) are
missing from case 59's second picture dump, which shows 30 of its 32 rows.
The session agent dropped them while copying one `serial_read` reply into the
file, and `tools/console_unescape.py` flagged it (`says 8075 bytes, 7983
written`). By then `board.sh` had already read that part. The case's checks
and every verdict line are intact.

## Files

- `GT.console.txt`: the Zephyr part of the record's `console.txt`, from the
  board layer's first line to `v3d_gl_test RECORD end`, each line with the
  UTC time `board.sh` read it. The boot loader's lines are left out.
- `cases.tsv`: `python3 -I tools/cts/slices.py cases` from `GT.console.txt`.
