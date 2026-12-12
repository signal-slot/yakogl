<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-12-pi5-gltest-5fea93dc-tex: gl_test cases 2 115 118 on the Raspberry Pi 5 through the V3D 7.1 table

commit: 5fea93dc1c54d68125d7e8397e3d8fe5bcd27dc9

Plan #333 item cube71slice (acceptance c7: the first cube-map case, 115,
with texture cases 2 and 118; issue #7). Run on the Raspberry Pi 5
(BCM2712 D0, V3D 7.1.10) on 2026-12-12, tryboot at 15:46:54, record end
15:47:58, back on Linux 378 s after the tryboot (board clock, UTC).

## What ran, against what

- Commit: `5fea93dc` (`5fea93dc1c54d68125d7e8397e3d8fe5bcd27dc9`), the tip
  of `origin/main` when the session started; no commit on top of it.
- Image: `driver/samples/zephyr/gl_test` for `rpi_5`, built as
  `zephyr_werror_image` builds it (`west build -p always -b rpi_5 ... --
  -DZEPHYR_MODULES=<tools/cts/zephyr-modules.sh> -DYAKOGL_DIR=<checkout>
  -DYAKOGL_WERROR=ON`), plus `-DCONFIG_V3D_GL_TEST_CASES="2,115,118"`; the
  build passed. Kconfig in the image: `CONFIG_YAKOGL_GPU_V3D71=y` (the GL
  core through src/v3d's 7.1 table, cargo feature `gpu-v3d71`),
  `CONFIG_V3D_GL_TEST_CASES="2,115,118"`.
- Image sha256
  `33cb470818c77f9bb6094f5b2d29a89736ce600c05abf180f77002e5e7af0e5f`,
  2905888 bytes; build stamp `5fea93dc1`, `zephyr: af17c0c8aa2a`.
- Command: `BOARD_CONSOLE_LOG=<file> BOARD_HOST=<user@board> tools/board.sh
  pi5 run <zephyr.bin> <records/rpi5> gltest-5fea93dc-tex`. The farm leased
  the console to the session, so `board.sh` ran in its file mode: the file
  was filled from the console's MCP `serial_read` replies through
  `tools/console_unescape.py`, every byte from before the reboot to the
  record end (offsets 0 to 10947, no gap).

## Verdict, as `tools/board.sh` printed it

```
board.sh pi5 gltest-5fea93dc-tex rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end resets=0 record=absent back_after=378s
```

`verdict=failed` is the image's: the run completed and reached its record
end, and every case failed. The image's own verdicts:

```
v3d_gl_test: case 2 FAIL
v3d_gl_test: case 115 FAIL
v3d_gl_test: case 118 FAIL
v3d_gl_test: 0 of 3 cases passed (186 ms)
v3d_gl_test RECORD end, build 5fea93dc1
```

## Why: every case is refused by name

The first draw of each case is refused by the 7.1 table before a job is
built:

```
yakogl/v3d71: draw refused: V3D 7.1: the table samples no texture in this build (the texture path is host-test only)
yakogl: glDrawArrays was not recorded (-134); the frame is missing it
```

That is `REF_NO_TEXTURES` (`src/v3d/table71.rs`). The texture path of the
7.1 table (`mod tex`) is compiled only with the `host-test` feature; a
product build (this image) takes the stub that refuses every sampled draw.
So the OSAL line reads `jobs 0 submitted, 0 completed ... failed 0; MMU
faults 0; recoveries 0; ... hung: none`: no texture job reached the GPU.
The cases' own controls passed (case 115: "the probe can tell them apart";
case 118: "the check can tell them apart"), so the image's checks are
sound; only the draw is missing.

## Resets

None. The board's one reboot is the PM watchdog's after the record, which
brought it back to Linux as designed (the staged image removed and
`tryboot.txt` put back by `board.sh`, `throttled=0x0` before and after).

## Files

- `gltest.console.txt`: the record's console from the board layer's first
  line to `v3d_gl_test RECORD end`, each line stamped when `board.sh` read
  it. The boot loader's lines before it are left out (they name the board).
- `cases.tsv`: written by `tools/cts/slices.py cases` from that console.
