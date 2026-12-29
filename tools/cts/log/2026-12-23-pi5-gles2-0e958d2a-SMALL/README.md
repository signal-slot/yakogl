# Pi 5 dEQP-GLES2 tree, image SMALL (row 20 of 31, V3D 7.1) at 0e958d2a

Plan #379 item tree14-b (issue #7, ROADMAP stage 5 item 14): image `SMALL`,
row 20 (counted from 1; `TREE_ROWS` index 19) of
`tools/cts/pi5-full-tree.txt`, one of the ten rows of the second half of the rows that were not run again after `05f6abccc`, at the same commit as
tree14-a's slices (`2026-12-23-pi5-gles2-0e958d2a-*`), one slice per image,
so that every row of the tree has a slice from that one commit.
Its filter: `dEQP-GLES2.info.*,dEQP-GLES2.functional.prerequisite.*,dEQP-GLES2.functional.color_clear.*,dEQP-GLES2.functional.implementation_limits.*,dEQP-GLES2.functional.read_pixels.*,dEQP-GLES2.functional.depth_range.*,dEQP-GLES2.functional.dither.*,dEQP-GLES2.functional.default_vertex_attrib.*,dEQP-GLES2.functional.shader_api.*,dEQP-GLES2.functional.buffer.*`.

It ran on the Raspberry Pi 5 itself (BCM2712 D0, V3D 7.1.10) from 2026-12-23 20:55:15 to
2026-12-23 21:03:00 (host clock of the session, UTC; `tools/board.sh`'s row start and
end).

## What ran, against what

- Commit: `0e958d2a` (`0e958d2a8c345477560f54472be2256da21b9077`), the head of
  gate.yml run 51186703501 on main (success), the commit tree14-a used.
  No prediction commit.
- Image built with `YAKOGL_WERROR=ON tools/cts/pi5-deqp-images.sh
  tools/cts/pi5-full-tree.txt <dir> <labels>` (rpi_5, `DEQP_MODULE`
  gles2) from a checkout of that commit, stage-1 tree made the same day by
  `tools/cts/deps-env.sh --build --board rpi_5 DEQP_WORK` from the same
  checkout; build rc 0. Build stamp `V3D_BUILD=0e958d2a8`,
  `zephyr: af17c0c8aa2a`. sha256 `2b7a713df0aa5283a875e10d8b5c5e2187600a64c741c40be68e63ccd9cf8bca`.
- Command (names only, no values): `BOARD_UART=file:<path>
  BOARD_HOST=<user@board> TREE_IMAGE_DIR=<dir> TREE_ROWS=<rows>
  tools/board.sh pi5 tree tools/cts/pi5-full-tree.txt <outdir>`. One
  tryboot; the board came back to Linux by itself after it (the image's PM
  watchdog).
- Console: `board.sh`'s console-file mode. The leased console's raw
  stream was appended to the file by a byte relay on the task machine
  (read only, nothing typed), so the capture is the console's own bytes.

## Verdict, as `tools/board.sh` printed it

```
board.sh pi5 SMALL rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=420s
```

## End lines of the console

```
deqp: done: 227 passed, 0 failed, 0 not supported, 0 warnings, complete=1
deqp: summary: 227 cases begun, 227 with a result, 0 without
v3d_deqp: build 0e958d2a8 DONE, all passed: 227 cases, P 227 F 0 R 0 N 0 other 0
```
