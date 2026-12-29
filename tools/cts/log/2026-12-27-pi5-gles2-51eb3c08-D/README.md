# Pi 5 dEQP-GLES2 tree, image D (row 2 of 31, V3D 7.1) at 51eb3c08

Plan #610 item c-deqp-1 (issue #7, ROADMAP stage 5; docs/notes/rpi5-deqp-glmark2.md
section 7, item 14): image `D`, row 2 (counted from 1; `TREE_ROWS` index 1) of
`tools/cts/pi5-full-tree.txt`, one of rows 0-10 of the whole-tree run at one
origin/main commit, one slice per image.
Its filter: `dEQP-GLES2.functional.shaders.algorithm.*,dEQP-GLES2.functional.shaders.builtin_variable.*,dEQP-GLES2.functional.shaders.conditionals.*,dEQP-GLES2.functional.shaders.declarations.*,dEQP-GLES2.functional.shaders.discard.*,dEQP-GLES2.functional.shaders.fragdata.*,dEQP-GLES2.functional.shaders.function.*,dEQP-GLES2.functional.shaders.misc.*,dEQP-GLES2.functional.shaders.qualification_order.*,dEQP-GLES2.functional.shaders.reserved_operators.*,dEQP-GLES2.functional.shaders.return.*,dEQP-GLES2.functional.shaders.linkage.*,dEQP-GLES2.functional.shaders.invariance.*`.

It ran on the Raspberry Pi 5 itself (BCM2712 D0, V3D 7.1.10) from 2026-12-27 06:11:16 to
2026-12-27 06:18:56 (host clock of the session, UTC; `tools/board.sh`'s row start and
end).

## What ran, against what

- Commit: `51eb3c08` (`51eb3c0816b2b11f3de31fd1d5ff9efd9e8fcb2c`), the tip of origin/main when the session
  started (2026-12-27). No prediction commit.
- Image built with `YAKOGL_WERROR=ON tools/cts/pi5-deqp-images.sh
  tools/cts/pi5-full-tree.txt <dir> <labels>` (rpi_5, `DEQP_MODULE`
  gles2) from a checkout of that commit, stage-1 tree made the same day by
  `tools/cts/deps-env.sh --build --board rpi_5 DEQP_WORK` from the same
  checkout; build rc 0. Build stamp `V3D_BUILD=51eb3c081`,
  `zephyr: af17c0c8aa2a`. sha256 `aae96e8275de0e565603ad3f88a78c6ab6867c3adc94f36b56a34864f1b83836`.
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
board.sh pi5 D rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=422s
```

Resets: `resets=0`; the board came back to Linux after the row.

## End lines of the console

```
deqp: done: 305 passed, 0 failed, 0 not supported, 0 warnings, complete=1
deqp: summary: 305 cases begun, 305 with a result, 0 without
v3d_deqp: build 51eb3c081 DONE, all passed: 305 cases, P 305 F 0 R 0 N 0 other 0
```
