# Pi 5 dEQP-GLES2 tree, image T3 (row 24 of 31, V3D 7.1) at 0e958d2a

Plan #379 item tree14-b (issue #7, ROADMAP stage 5 item 14): image `T3`,
row 24 (counted from 1; `TREE_ROWS` index 23) of
`tools/cts/pi5-full-tree.txt`, one of the ten rows whose last run was at `77089c50` (plan #570's reruns, slices `*-pi5-gles2-77089c50-rows01-16` and `-rows17-31`), run again here, at the same commit as
tree14-a's slices (`2026-12-23-pi5-gles2-0e958d2a-*`), one slice per image,
so that every row of the tree has a slice from that one commit.
Its filter: `dEQP-GLES2.functional.texture.mipmap.*,dEQP-GLES2.functional.texture.specification.*`.

It ran on the Raspberry Pi 5 itself (BCM2712 D0, V3D 7.1.10) from 2026-12-23 22:46:53 to
2026-12-23 22:54:38 (host clock of the session, UTC; `tools/board.sh`'s row start and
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
  `zephyr: af17c0c8aa2a`. sha256 `32c2e84df6781cf5454c3b933332a092faf2c93f7880c9f1bed4063cb39b4204`.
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
board.sh pi5 T3 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=424s
```

## End lines of the console

```
deqp: done: 304 passed, 0 failed, 0 not supported, 0 warnings, complete=1
deqp: summary: 304 cases begun, 304 with a result, 0 without
v3d_deqp: build 0e958d2a8 DONE, all passed: 304 cases, P 304 F 0 R 0 N 0 other 0
```
