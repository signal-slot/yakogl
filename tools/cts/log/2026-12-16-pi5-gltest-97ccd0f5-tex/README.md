<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-16-pi5-gltest-97ccd0f5-tex: gl_test cases 2 115 118 on the Raspberry Pi 5 through the V3D 7.1 texture path

commit: 97ccd0f5ac96aea46a65d5856dba0fff1b687a9b

Plan #333 item cube71slice3 (acceptance c7: the first cube-map case, 115,
with texture cases 2 and 118; issue #7). This repeats
`2026-12-14-pi5-gltest-2425b754-tex` after the small-copy fix landed
(`997940b9b`, "v3d71: a tiled copy is asked of the OSAL in whole pages, so
a small texture's copy starts on a page"). Run on the Raspberry Pi 5
(BCM2712 D0, V3D 7.1.10) on 2026-12-16: tryboot at 06:30:43, back on Linux
381 s after the tryboot (UTC).

## What ran, against what

- Commit: `97ccd0f5` (`97ccd0f5ac96aea46a65d5856dba0fff1b687a9b`), the tip
  of `origin/main` when the session started, with no commit on top of it.
  It contains `997940b9b`.
- Image: `driver/samples/zephyr/gl_test` for `rpi_5`, built the way
  `zephyr_werror_image` builds it (`west build -p always -b rpi_5 ... --
  -DZEPHYR_MODULES=<tools/cts/zephyr-modules.sh> -DYAKOGL_DIR=<checkout>
  -DYAKOGL_WERROR=ON`), plus `-DCONFIG_V3D_GL_TEST_CASES="2,115,118"`. The
  build passed (RAM 92024 KB of 96 MB, 93.61 %). Kconfig in the image:
  `CONFIG_YAKOGL_GPU_V3D71=y`, `CONFIG_V3D_GL_TEST_CASES="2,115,118"`.
- Image sha256
  `bdd3ed107ccb369aa89804c1d023a332f01029c22246d22cf67d72e6b77351dd`,
  3292488 bytes. Build stamp `97ccd0f5a`, `zephyr: af17c0c8aa2a`.
- Command: `BOARD_CONSOLE_LOG=<file> BOARD_HOST=<user@board> tools/board.sh
  pi5 run <zephyr.bin> <records/rpi5> gltest-97ccd0f5-tex`. The farm leased
  the console to the session, so `board.sh` ran in its file mode. The file
  was filled from the console's MCP `serial_read` replies through
  `tools/console_unescape.py --json`: every byte from before the reboot
  through the record end and into the boot loader's Linux boot (offsets 0 to
  29719, no gap). The replies were added after the image had already
  finished, so the times in `gltest.console.txt` show when `board.sh` read
  the lines (06:36), not when the board printed them.

## Verdict, as `tools/board.sh` printed it

```
board.sh pi5 gltest-97ccd0f5-tex rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end resets=0 record=absent back_after=381s
```

The image's own verdicts:

```
v3d_gl_test: case 2 PASS
v3d_gl_test: case 115 PASS
v3d_gl_test: case 118 PASS
v3d_gl_test: 3 of 3 cases passed (1312 ms)
v3d_gl_test RECORD end, build 97ccd0f5a
```

## Case 2 (texture): PASS

All 29 checks pass:

- 2x2, 4x4, 8x8 and 64x64 textures on the full-screen quad.
- The 8x8 gradient texels.
- Uploaded and generated mip levels and trilinear filtering.
- Two texture units, including with the units swapped.

The 2x2 and 4x4 copies now start on a page (`@0x369100` is the CPU view;
the draw was not refused). In the 2026-12-14 run this case was refused with
`REF_ADDRESS`.

## Case 115 (seamless cube map, U8): PASS

This is the first board answer for seamless cube filtering through the GL
path on the Pi 5. The controls tell the outputs apart:

- face table: 0 wrong faces and 0 wrong (s, t) of 6144 pixels;
- LINEAR differs from NEAREST on 3456 of 3456 interior pixels;
- neighbouring faces differ on 6144 of 6144.

For each of the six faces:

- NEAREST: 1024 of 1024 pixels exact.
- LINEAR: 576 of 576 judged pixels within 3.98, with largest error 0.56.

The 448 edge pixels of each face are not judged (largest edge error 112 to
174). `REF_ADDRESS` does not appear.

## Case 118 (mipmaps): PASS

All twelve sub-checks pass with 0 invalid pixels: the uploaded 42x42 and
14x14 chains under the four mipmap filters, and the `glGenerateMipmap` chain
through the 7.1 TFU. Its controls accept the 16 reference colours and
reject the 30 wrong ones.

## The OSAL

36 jobs submitted and 36 completed, 0 failed, 0 MMU faults, 0 recoveries,
binner out of memory 0, hung none. Carve-out: 2654208 bytes in use at the
end and 2698240 at most, of 49803264. 0 allocations refused for lack of GPU
memory. Log: 0 causes logged once, 0 repeats not printed.

## Resets

None. The board rebooted once: the PM watchdog reset after the record,
which brought it back to Linux as designed. `board.sh` removed the staged
image and put `tryboot.txt` back (read back). `throttled=0x0` before and
after.

## Files

- `gltest.console.txt`: the record's console from the board layer's first
  line to `v3d_gl_test RECORD end`, each line stamped when `board.sh` read
  it. The boot loader's lines before it are left out (they name the board).
- `cases.tsv`: written by `tools/cts/slices.py cases` from that console.
