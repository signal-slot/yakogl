# Pi 5 dEQP-GLES2 tree, image NS (row 12 of 31, V3D 7.1) at 51eb3c08

Plan #610 item c-deqp-2 (issue #7, ROADMAP stage 5; docs/notes/rpi5-deqp-glmark2.md
section 7, item 14): image `NS`, row 12 (counted from 1; `TREE_ROWS` index 11) of
`tools/cts/pi5-full-tree.txt`, one of rows 11-20 of the whole-tree run at one
origin/main commit (the commit of rows 0-10, item c-deqp-1), one slice per image.
Its filter: `dEQP-GLES2.functional.negative_api.*,dEQP-GLES2.functional.state_query.*`.

It ran on the Raspberry Pi 5 itself (BCM2712 D0, V3D 7.1.10) from 2026-12-27 13:25:32 to
2026-12-27 13:33:43 (host clock of the session, UTC; `tools/board.sh`'s row start and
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
  `zephyr: af17c0c8aa2a`. sha256 `5c775737614f5c3a9890c4f1bf1877fc0b34244d43cc6590f0d7b7b9bad4c3fd`.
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
- Before the run the board still held what an earlier, interrupted run had
  left (a staged `yakogl-DR.bin` and a changed `tryboot.txt` with its
  `.yk-orig` backup); the first start of this row refused on it (rc 3,
  nothing staged). They were removed with the UNDO steps `board.sh` prints
  (the backup copied back, compared, then removed), and the row started
  again.

## Verdict, as `tools/board.sh` printed it

```
board.sh pi5 NS rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=418s
```

Resets: `resets=0`; the board came back to Linux after the row.

## End lines of the console

```
deqp: done: 633 passed, 0 failed, 9 not supported, 0 warnings, complete=1
deqp: summary: 642 cases begun, 642 with a result, 0 without
v3d_deqp: build 51eb3c081 DONE, none failed: 642 cases, P 633 F 0 R 0 N 9 other 0
```
