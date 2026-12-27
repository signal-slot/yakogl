# Pi 5 dEQP-GLES2 tree, image T1 (row 21 of 31, V3D 7.1) at 51eb3c08

Plan #610 item c-deqp-2 (issue #7, ROADMAP stage 5; docs/notes/rpi5-deqp-glmark2.md
section 7, item 14): image `T1`, row 21 (counted from 1; `TREE_ROWS` index 20) of
`tools/cts/pi5-full-tree.txt`, one of rows 11-20 of the whole-tree run at one
origin/main commit (the commit of rows 0-10, item c-deqp-1), one slice per image.
Its filter: `dEQP-GLES2.functional.texture.completeness.*,dEQP-GLES2.functional.texture.format.*,dEQP-GLES2.functional.texture.wrap.*`.

It ran on the Raspberry Pi 5 itself (BCM2712 D0, V3D 7.1.10) from 2026-12-27 14:36:28 to
2026-12-27 14:44:13 (host clock of the session, UTC; `tools/board.sh`'s row start and
end).

## What ran, against what

- Commit: `51eb3c08` (`51eb3c0816b2b11f3de31fd1d5ff9efd9e8fcb2c`), the origin/main commit of the whole tree run
  (c-deqp-1 built rows 0-10 at it); this session checked it out, not the
  later tip. No prediction commit.
- Image built with `YAKOGL_WERROR=ON tools/cts/pi5-deqp-images.sh
  tools/cts/pi5-full-tree.txt <dir> <labels>` (rpi_5, `DEQP_MODULE`
  gles2) from a checkout of that commit, stage-1 tree made the same day by
  `tools/cts/deps-env.sh --build --board rpi_5 DEQP_WORK` from the same
  checkout; build rc 0. Build stamp `V3D_BUILD=51eb3c081`,
  `zephyr: af17c0c8aa2a`. sha256 `863bedf02d3b79a716f53b1be5235a76685067a85959638bce008902fa9832ac`.
- Command (names only, no values): `BOARD_UART=file:<path>
  BOARD_HOST=<user@board> TREE_IMAGE_DIR=<dir> TREE_ROWS=<rows>
  tools/board.sh pi5 tree tools/cts/pi5-full-tree.txt <outdir>`. One
  tryboot; the board came back to Linux by itself after it (the image's PM
  watchdog).
- Console: `board.sh`'s console-file mode. The leased console's raw
  stream was appended to the file by a byte relay on the task machine
  (read only, nothing typed), so the capture is the console's own bytes.
  The console is whole: every case of the image has its result line and
  the slice is `listed=all`.

## Verdict, as `tools/board.sh` printed it

```
board.sh pi5 T1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=415s
```

Resets: `resets=0`; the board came back to Linux after the row.

## End lines of the console

```
deqp: done: 134 passed, 0 failed, 0 not supported, 0 warnings, complete=1
deqp: summary: 134 cases begun, 134 with a result, 0 without
v3d_deqp: build 51eb3c081 DONE, all passed: 134 cases, P 134 F 0 R 0 N 0 other 0
```
