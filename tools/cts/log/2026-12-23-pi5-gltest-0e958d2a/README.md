<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-23-pi5-gltest-0e958d2a: gl_test on the Raspberry Pi 5 through the V3D 7.1 table

commit: 0e958d2a8c345477560f54472be2256da21b9077

Plan #379 item c7-board9 (item 13 of docs/notes/rpi5-deqp-glmark2.md
section 7; issue #7). Run on the Raspberry Pi 5 (BCM2712 D0, V3D 7.1.10) on
2026-12-23 (UTC), with the board, its console and its HDMI capture leased
together. The results are read from the console.

## What ran, against what

- Commit: `0e958d2a` (`0e958d2a8c345477560f54472be2256da21b9077`), a commit
  of `origin/main` whose gate.yml run on main, 51186703501
  (`workflow_dispatch`, every row), completed with conclusion `success`; the
  same commit as `2026-12-23-pi5-glmark2-0e958d2a`. Built and run from it
  exactly, no commit on top.
- Image: `driver/samples/zephyr/gl_test` for `rpi_5`, built by
  `tools/cts/cts-common.sh pi5 build` (`-DYAKOGL_WERROR=ON`). Image sha256
  `93fca0c2ea64b40480c7e8ee2e3eaf5bdf929c79482e051eae46aee5759f255c`;
  `zephyr: af17c0c8aa2a`; the image's list `5,58,59,66,67,102` on one
  context.
- Command (knob names only): `BOARD_CONSOLE_LOG=<file>
  BOARD_HOST=<user@board> PI5_COMMON_GM=1 tools/cts/board-stage.sh pi5
  common`, the GT row of `TREE_IMAGE_DIR=build/common/pi5-0e958d2a
  tools/board.sh pi5 tree tools/cts/common-tree.txt
  records/pi5/common-0e958d2a`. This slice is that row's record
  (`records/pi5/common-0e958d2a/20261223-0417-GT-93fca0c2`).
- The farm leased the console to the session, so `board.sh` ran in its
  console-file mode, the file filled by the session agent from the console
  MCP's `serial_read` replies through `tools/console_unescape.py --json`,
  from the reboot into the image to `v3d_gl_test RECORD end`.

## Verdict, as `tools/board.sh` printed it

```
board.sh pi5 GT rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end resets=0 record=absent back_after=369s
```

The image's own lines: `gl_test: all: 0 of 6 cases failed (6 passed; 0 timed
out; ...)`, `v3d_gl_test: 6 of 6 cases passed (1246 ms)`, and
`osal(v3d71): jobs 27 submitted, 27 completed (last rc 0); ... failed 0;
MMU faults 0`.

## Cases that did not pass

None: all six cases pass.

## Files

- `GT.console.txt`: the Zephyr part of the record's `console.txt`, from the
  board layer's first line to `v3d_gl_test RECORD end`, each line with the
  UTC time `board.sh` read it. The boot loader's lines are left out.
- `cases.tsv`: `python3 -I tools/cts/slices.py cases` from `GT.console.txt`.
