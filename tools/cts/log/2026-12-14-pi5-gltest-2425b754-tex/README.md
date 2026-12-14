<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-14-pi5-gltest-2425b754-tex: gl_test cases 2 115 118 on the Raspberry Pi 5 through the V3D 7.1 texture path

commit: 2425b75400d7fa8ea29a749db57550e79ce1c4cb

Plan #333 item cube71slice2 (acceptance c7: the first cube-map case, 115,
with texture cases 2 and 118; issue #7), the repeat of
`2026-12-12-pi5-gltest-5fea93dc-tex` after the product build's texture path
landed (`0198ce921`, "v3d71: the product table samples textures through the
real texture path"). Run on the Raspberry Pi 5 (BCM2712 D0, V3D 7.1.10) on
2026-12-14, tryboot at 18:29:13, record end read at 18:30:26, back on Linux
369 s after the tryboot (UTC).

## What ran, against what

- Commit: `2425b754` (`2425b75400d7fa8ea29a749db57550e79ce1c4cb`), the tip
  of `origin/main` when the session started; no commit on top of it. It
  contains `0198ce921`: no `REF_NO_TEXTURES` stub remains in `src/`.
- Image: `driver/samples/zephyr/gl_test` for `rpi_5`, built as
  `zephyr_werror_image` builds it (`west build -p always -b rpi_5 ... --
  -DZEPHYR_MODULES=<tools/cts/zephyr-modules.sh> -DYAKOGL_DIR=<checkout>
  -DYAKOGL_WERROR=ON`), plus `-DCONFIG_V3D_GL_TEST_CASES="2,115,118"`; the
  build passed (RAM 92020 KB of 96 MB, 93.61 %). Kconfig in the image:
  `CONFIG_YAKOGL_GPU_V3D71=y`, `CONFIG_V3D_GL_TEST_CASES="2,115,118"`.
- Image sha256
  `32b13892bdc1cfb58241a7f9ec173e21538d5f0800841ffe2914cc0941b811ab`,
  3288392 bytes; build stamp `2425b7540`, `zephyr: af17c0c8aa2a`.
- Command: `BOARD_CONSOLE_LOG=<file> BOARD_HOST=<user@board> tools/board.sh
  pi5 run <zephyr.bin> <records/rpi5> gltest-2425b754-tex`. The farm leased
  the console to the session, so `board.sh` ran in its file mode: the file
  was filled from the console's MCP `serial_read` replies through
  `tools/console_unescape.py --json`, every byte from before the reboot to
  the record end (offsets 0 to 12335, no gap).

## Verdict, as `tools/board.sh` printed it

```
board.sh pi5 gltest-2425b754-tex rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end resets=0 record=absent back_after=369s
```

`verdict=failed` is the image's: the run completed and reached its record
end, and two of the three cases failed. The image's own verdicts:

```
v3d_gl_test: case 2 FAIL
v3d_gl_test: case 115 FAIL
v3d_gl_test: case 118 PASS
v3d_gl_test: 1 of 3 cases passed (306 ms)
v3d_gl_test RECORD end, build 2425b7540
```

## Case 118 (mipmaps): PASS

All twelve sub-checks pass (uploaded 42x42 and 14x14 chains under the four
mipmap filters, and the `glGenerateMipmap` chain through the 7.1 TFU), each
with 0 invalid pixels; its controls accept the 16 reference colours and
reject the 30 wrong ones. This is the first textured draw of the GL core on
the Pi 5 through the product texture path. The OSAL counted 12 jobs
submitted and 12 completed, failed 0, MMU faults 0, hung none.

## Cases 2 and 115: refused by name, no seamless-cube answer yet

The first draw of case 2 is refused before a job is built:

```
yakogl/v3d71: draw refused: table71tex: V3D 7.1: a texture's tiled copy is not 4 KiB aligned inside the V3D's 32-bit address space
yakogl: glDrawArrays was not recorded (-134); the frame is missing it
```

That is `REF_ADDRESS` of `src/v3d/table71tex.rs`, returned when the copy's
GPU address fails `gpu32` (non-zero and a multiple of 4096). Case 115's draw
fails the same way (-134); its refusal line is not printed again because
the log prints each cause once (`log: 0 causes logged once, 1 repeats not
printed`). The Zephyr OSAL's `z_gpu_alloc` (`src/osal/zephyr_v3d71.c`)
aligns an allocation to 4 KiB only when it is at least 4 KiB long and
otherwise to its 256-byte granule; `Textures::copy` asks for exactly the
copy's size, so a small copy (case 2's 2x2 texture, case 115's 4x4 cube)
is placed off a page. Case 118's copies are larger and passed. This is a
new cause for the planner, not fixed here.

So seamless cube filtering through the GL path (case 115) has **no board
answer** from this run: the cube draw never reached the GPU. The case's
controls passed ("the probe can tell them apart"), so the check itself is
sound.

## Resets

None. The board's one reboot is the PM watchdog's after the record, which
brought it back to Linux as designed (the staged image removed and
`tryboot.txt` put back by `board.sh`; nothing of the run left under
`/boot/firmware`; `throttled=0x0` before and after).

## Files

- `gltest.console.txt`: the record's console from the board layer's first
  line to `v3d_gl_test RECORD end`, each line stamped when `board.sh` read
  it. The boot loader's lines before it are left out (they name the board).
- `cases.tsv`: written by `tools/cts/slices.py cases` from that console.
