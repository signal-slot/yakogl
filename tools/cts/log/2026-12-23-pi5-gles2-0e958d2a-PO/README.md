# Pi 5 dEQP-GLES2 tree, image PO (row 11 of 31, V3D 7.1) at 0e958d2a

Plan #379 item tree14-a (issue #7, ROADMAP stage 5 item 14): image `PO`,
row 11 (counted from 1; `TREE_ROWS` index 10) of
`tools/cts/pi5-full-tree.txt`, one of the eleven rows that were not run
again after `05f6abccc` and that this item reruns, one slice per image.
Its filter: `dEQP-GLES2.functional.polygon_offset.*`.

It ran on the Raspberry Pi 5 itself (BCM2712 D0, V3D 7.1.10) from 2026-12-23 14:56:26 to
2026-12-23 15:04:05 (host clock of the session, UTC; `tools/board.sh`'s row start and
end).

## What ran, against what

- Commit: `0e958d2a` (`0e958d2a8c345477560f54472be2256da21b9077`), the head of the
  newest completed `gate.yml` run on main whose conclusion is success
  (run 51186703501, workflow_dispatch, 2026-12-22). No prediction commit.
- Image built with `YAKOGL_WERROR=ON tools/cts/pi5-deqp-images.sh
  tools/cts/pi5-full-tree.txt <dir> <labels>` (rpi_5, `DEQP_MODULE`
  gles2) from a checkout of that commit, stage-1 tree made the same day by
  `tools/cts/deps-env.sh --build --board rpi_5 DEQP_WORK` from the same
  checkout; build rc 0. Build stamp `V3D_BUILD=0e958d2a8`,
  `zephyr: af17c0c8aa2a`. sha256 `3563c82f8f38a3724c33fabb144861a632e8380f01bf7549d9b1832dc46ef393`.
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
board.sh pi5 PO rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=420s
```

Resets: `resets=0`; the board came back to Linux after the row.

## End lines of the console

```
deqp: done: 14 passed, 0 failed, 0 not supported, 0 warnings, complete=1
deqp: summary: 14 cases begun, 14 with a result, 0 without
v3d_deqp: build 0e958d2a8 DONE, all passed: 14 cases, P 14 F 0 R 0 N 0 other 0
```
