<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-25-pi5-gltest-fa70b037: gl_test on the Raspberry Pi 5 through the V3D 7.1 table

commit: fa70b037ba5ce39ef485f812a8278a42f5398cfd

Plan #593 item pi5-board-gm4 (issue #7). The GT row of the same
`board-stage.sh pi5 common` run as `2026-12-25-pi5-glmark2-fa70b037`, on the
Raspberry Pi 5 (BCM2712 D0, V3D 7.1.10) on 2026-12-25 (UTC), board and
console leased together. The results are read from the console.

## What ran, against what

- Commit: `fa70b037` (`fa70b037ba5ce39ef485f812a8278a42f5398cfd`), the tip of
  `origin/main` when the session started; the host checks made on it before
  the run are listed in the glmark2 slice's README. Built and run from it
  exactly, no commit on top.
- Image: `driver/samples/zephyr/gl_test` for `rpi_5`, built by
  `tools/cts/cts-common.sh pi5 build` (`-DYAKOGL_WERROR=ON`), the image's
  default case list 5,58,59,66,67,102 on one context. Image sha256
  `9755761b3181581b85af357159a5bc49465ab6b91725cb28a9c444ae65b505d8`,
  3448848 bytes; build `V3D_BUILD=v0.1.0-8957-gfa70b037b`, `zephyr:
  af17c0c8aa2a`.
- Commands (knob names only): `BOARD_CONSOLE_LOG=<file> PI5_COMMON_GM=1
  tools/cts/board-stage.sh pi5 common` (`BOARD_HOST` from the lease), which
  ran `TREE_IMAGE_DIR=build/common/pi5-fa70b037 tools/board.sh pi5 tree
  tools/cts/common-tree.txt records/pi5/common-fa70b037`. This slice is the
  GT row's record (`records/pi5/common-fa70b037/20261225-2139-GT-9755761b`).
- Console-file mode: a raw-TCP relay appended the leased console's forwarded
  stream to the file `board.sh` followed.
- `throttled_before=0x0`, `throttled_after=0x0`; the staged image was removed
  and `tryboot.txt` put back (read back).

## Verdict, as `tools/board.sh` printed it

```
board.sh pi5 GT rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end resets=0 record=absent back_after=407s
```

The image's own end lines: `v3d_gl_test: 6 of 6 cases passed (1245 ms)`,
`v3d_gl_test RECORD end, build v0.1.0-8957-gfa70b037b`.

## Files

- `GT.console.txt`: the Zephyr part of the record's `console.txt`, from the
  board layer's first line to the record end, each line with the UTC time
  `board.sh` read it; the boot loader's lines are left out.
- `cases.tsv`: `python3 -I tools/cts/slices.py cases` from `GT.console.txt`.
