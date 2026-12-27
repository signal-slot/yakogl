# Pi 5 dEQP-GLES2 tree, image U1 (row 28 of 31, V3D 7.1) at 51eb3c08

Plan #610 item c-deqp-3 (issue #7, ROADMAP stage 5; docs/notes/rpi5-deqp-glmark2.md
section 7, item 14): image `U1`, row 28 (counted from 1; `TREE_ROWS` index 27) of
`tools/cts/pi5-full-tree.txt`, one of rows 21-30 of the whole-tree run at the
plan's one commit (c-deqp-1's), one slice per image.
Its filter: `dEQP-GLES2.functional.uniform_api.*`.

It ran on the Raspberry Pi 5 itself (BCM2712 D0, V3D 7.1.10) from 2026-12-27 16:08:25 to
2026-12-27 16:15:57 (host clock of the session, UTC; `tools/board.sh`'s row start and
end).

## What ran, against what

- Commit: `51eb3c08` (`51eb3c0816b2b11f3de31fd1d5ff9efd9e8fcb2c`), the plan's commit named by c-deqp-1 (the
  tip of origin/main when that session started). No prediction commit.
- Image built with `YAKOGL_WERROR=ON tools/cts/pi5-deqp-images.sh
  tools/cts/pi5-full-tree.txt <dir> <labels>` (rpi_5, `DEQP_MODULE`
  gles2) from a checkout of that commit, stage-1 tree made the same day by
  `tools/cts/deps-env.sh --build --board rpi_5 DEQP_WORK` from the same
  checkout; build rc 0. Build stamp `V3D_BUILD=51eb3c081`,
  `zephyr: af17c0c8aa2a`. sha256 `7176320f4e37102e19655efa49e1d038c02f13d7c1199a5099e13abb9f072401`.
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
board.sh pi5 U1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=415s
```

Resets: `resets=0`; the board came back to Linux after the row.

## End lines of the console

```
deqp: done: 1267 passed, 0 failed, 0 not supported, 0 warnings, complete=1
deqp: summary: 1267 cases begun, 1267 with a result, 0 without
v3d_deqp: build 51eb3c081 DONE, all passed: 1267 cases, P 1267 F 0 R 0 N 0 other 0
```
