<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-27-pi5-gltest-51eb3c08: gl_test on the Raspberry Pi 5 through the V3D 7.1 table

commit: 51eb3c0816b2b11f3de31fd1d5ff9efd9e8fcb2c

Plan #610 item c-common (issue #7). The GT row of the same
`board-stage.sh pi5 common` run as `2026-12-27-pi5-glmark2-51eb3c08`, on the
Raspberry Pi 5 (BCM2712 D0, V3D 7.1.10) on 2026-12-27 (UTC), board and
console leased together. The results are read from the console.

## What ran, against what

- Commit: `51eb3c08` (`51eb3c0816b2b11f3de31fd1d5ff9efd9e8fcb2c`), the plan's
  commit (the dEQP-GLES2 rows `2026-12-27-pi5-gles2-51eb3c08-*`). Built and
  run from a detached checkout of it exactly, no commit on top.
- Image: `driver/samples/zephyr/gl_test` for `rpi_5`, built by
  `tools/cts/cts-common.sh pi5 build` (`-DYAKOGL_WERROR=ON`), the image's
  default case list 5,58,59,66,67,102 on one context. Image sha256
  `5042ef8b858532a153f188c9499a1fbb36eb104ba77ca4877489c151ecc09f1f`;
  build `V3D_BUILD=51eb3c081`, `zephyr: af17c0c8aa2a`.
- Commands (knob names only): `BOARD_CONSOLE_LOG=<file> PI5_COMMON_GM=1
  tools/cts/board-stage.sh pi5 common` (`BOARD_HOST` from the lease), which
  ran `TREE_IMAGE_DIR=build/common/pi5-51eb3c08 tools/board.sh pi5 tree
  tools/cts/common-tree.txt records/pi5/common-51eb3c08`. This slice is the
  GT row's record (`records/pi5/common-51eb3c08/20261227-1010-GT-5042ef8b`).
- Console-file mode: a raw-TCP relay appended the leased console's forwarded
  stream to the file `board.sh` followed.
- `throttled_before=0x0`, `throttled_after=0x0`; the staged image was removed
  and `tryboot.txt` put back (read back).

## Verdict, as `tools/board.sh` printed it

```
board.sh pi5 GT rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end resets=0 record=absent back_after=373s
```

The image's own end lines: `v3d_gl_test: 6 of 6 cases passed (1245 ms)`,
`v3d_gl_test RECORD end, build 51eb3c081`. The same cases and statuses as
`2026-12-25-pi5-gltest-fa70b037`.

## Files

- `GT.console.txt`: the Zephyr part of the record's `console.txt`, from the
  board layer's first line to the record end, each line with the UTC time
  `board.sh` read it; the boot loader's lines are left out.
- `cases.tsv`: `python3 -I tools/cts/slices.py cases` from `GT.console.txt`.
