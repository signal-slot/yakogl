# Pi 5 dEQP-GLES2 tree, image T4 (row 25 of 31, V3D 7.1) at 51eb3c08

Plan #610 item c-deqp-3 (issue #7, ROADMAP stage 5; docs/notes/rpi5-deqp-glmark2.md
section 7, item 14): image `T4`, row 25 (counted from 1; `TREE_ROWS` index 24) of
`tools/cts/pi5-full-tree.txt`, one of rows 21-30 of the whole-tree run at the
plan's one commit (c-deqp-1's), one slice per image.
Its filter: `dEQP-GLES2.functional.texture.size.2d.1024x1024_l8,dEQP-GLES2.functional.texture.size.2d.1024x1024_l8_mipmap,dEQP-GLES2.functional.texture.size.2d.1024x1024_rgb888,dEQP-GLES2.functional.texture.size.2d.1024x1024_rgb888_mipmap,dEQP-GLES2.functional.texture.size.2d.1024x1024_rgba4444_mipmap,dEQP-GLES2.functional.texture.size.2d.1024x1024_rgba8888,dEQP-GLES2.functional.texture.size.2d.1024x1024_rgba8888_mipmap,dEQP-GLES2.functional.texture.size.2d.512x512_l8,dEQP-GLES2.functional.texture.size.2d.512x512_l8_mipmap,dEQP-GLES2.functional.texture.size.2d.512x512_rgb888,dEQP-GLES2.functional.texture.size.2d.512x512_rgb888_mipmap,dEQP-GLES2.functional.texture.size.2d.512x512_rgba4444_mipmap,dEQP-GLES2.functional.texture.size.2d.512x512_rgba8888,dEQP-GLES2.functional.texture.size.2d.512x512_rgba8888_mipmap,dEQP-GLES2.functional.texture.size.2d.64x64_l8,dEQP-GLES2.functional.texture.size.2d.64x64_l8_mipmap,dEQP-GLES2.functional.texture.size.2d.64x64_rgb888,dEQP-GLES2.functional.texture.size.2d.64x64_rgb888_mipmap,dEQP-GLES2.functional.texture.size.2d.64x64_rgba4444,dEQP-GLES2.functional.texture.size.2d.64x64_rgba4444_mipmap,dEQP-GLES2.functional.texture.size.2d.64x64_rgba8888,dEQP-GLES2.functional.texture.size.2d.64x64_rgba8888_mipmap,dEQP-GLES2.functional.texture.size.2d.65x63_l8,dEQP-GLES2.functional.texture.size.2d.65x63_rgb888,dEQP-GLES2.functional.texture.size.2d.65x63_rgba8888,dEQP-GLES2.functional.texture.size.cube.*`.

It ran on the Raspberry Pi 5 itself (BCM2712 D0, V3D 7.1.10) from 2026-12-27 15:45:37 to
2026-12-27 15:53:15 (host clock of the session, UTC; `tools/board.sh`'s row start and
end).

## What ran, against what

- Commit: `51eb3c08` (`51eb3c0816b2b11f3de31fd1d5ff9efd9e8fcb2c`), the plan's commit named by c-deqp-1 (the
  tip of origin/main when that session started). No prediction commit.
- Image built with `YAKOGL_WERROR=ON tools/cts/pi5-deqp-images.sh
  tools/cts/pi5-full-tree.txt <dir> <labels>` (rpi_5, `DEQP_MODULE`
  gles2) from a checkout of that commit, stage-1 tree made the same day by
  `tools/cts/deps-env.sh --build --board rpi_5 DEQP_WORK` from the same
  checkout; build rc 0. Build stamp `V3D_BUILD=51eb3c081`,
  `zephyr: af17c0c8aa2a`. sha256 `16f4317ad6ade5dd5f6c1922eec2b8e4dcd7af1f2ee841269579f9675fd1759c`.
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
board.sh pi5 T4 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=418s
```

Resets: `resets=0`; the board came back to Linux after the row.

## End lines of the console

```
deqp: done: 69 passed, 0 failed, 0 not supported, 0 warnings, complete=1
deqp: summary: 69 cases begun, 69 with a result, 0 without
v3d_deqp: build 51eb3c081 DONE, all passed: 69 cases, P 69 F 0 R 0 N 0 other 0
```
