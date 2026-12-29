<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-28-pi5-gltest-e2ca75f9-C: gl_test list C on the Raspberry Pi 5 through the V3D 7.1 table

commit: e2ca75f98258b976809548014a284bd3a87afb0a

Plan #621, item board-bcd (issue #7). Run on the Raspberry Pi 5 (BCM2712 D0,
V3D 7.1.10) on 2026-12-28 at 08:16 UTC, with the board and its console
leased together. The results come from the console, which is complete.

## What ran, against what

- Commit: `e2ca75f9` (`e2ca75f98258b976809548014a284bd3a87afb0a`), the
  `origin/main` commit of lists A and B. The image was built from exactly
  this commit, with no commit on top.
- Image: `driver/samples/zephyr/gl_test` for `rpi_5`, built by
  `V3D_GL_TEST_RECORD_AT_S=180 V3D_GL_TEST_HOLD_S=290
  tools/cts/common-images.sh --cases <list> pi5 tools/cts/common-tree.txt
  <img-dir> GT` (`-DYAKOGL_WERROR=ON`, `-DCONFIG_V3D_GL_TEST_CASES="<list>"`,
  `-DCONFIG_V3D_GL_TEST_RECORD_AT_S=180`, `-DCONFIG_V3D_GL_TEST_HOLD_S=290`;
  no `V3D_GL_TEST_MRT4`). Image sha256
  `1afd35feef5c212418ad7aa1283ea5a8c80e4d8129787c65f68ecfce2aaf6d6d`;
  `zephyr: af17c0c8aa2a`. The image printed `the list ... (56 cases) on one
  context`.
- The list holds every gl_test case from 209 to 267 that no earlier Pi 5
  slice had run, in ascending order:
  `209,210,211,212,213,214,216,217,218,219,221,222,223,224,225,226,227,228,
  229,230,231,232,233,234,235,236,237,238,239,240,241,242,243,244,245,246,
  247,249,250,251,252,253,254,255,256,257,258,259,260,261,262,263,264,265,
  266,267`.
- Command (knob names only): `RUN_BOUND=3000 BOARD_UART=file:<console file>
  BOARD_HOST=<user@board> tools/board.sh pi5 run
  <img-dir>/GT/zephyr/zephyr.bin records/pi5/gltest-c-e2ca75f9 GT`. This
  slice is that run's record
  (`records/pi5/gltest-c-e2ca75f9/20261228-0816-GT-1afd35fe`).

## Verdict, as `tools/board.sh` printed it

```
board.sh pi5 GT rc=4 verdict=failed boot=tryboot row boot_verdict=complete result=legacy:gl_test_record_end resets=0 record=absent back_after=464s
```

`verdict=failed` means that some cases failed. The boot and the record are
complete, there were no GPU recoveries, and the watchdog brought the board
back to Linux. The image's own lines:

```
gl_test: all: 10 of 43 cases failed (33 passed; 0 timed out; first failure case 210 at index 1; second failure case 217; 13 skipped, first skip case 211); precompiled hits 0, compiler runs 317
v3d_gl_test RECORD (the UART), build e2ca75f98, 24 s after boot: DONE
osal(v3d71): jobs 887 submitted, 887 completed (last rc 0); slow 0 (the slowest 0 ms); failed 0; MMU faults 0; recoveries 0; binner out of memory 0 (2 overflow blocks of 256 KiB); hung: none
v3d_gl_test: 33 of 43 cases passed (24217 ms)
```

Cases 217, 219, 253 and 254 printed `no such case` (all are vendor-only)
and are not among the 43. gl_test's own count of 10 failures includes
those four.

## Cases that did not pass

The lines below are in `GT.console.txt`.

- **210 occlacc**: `GL error 0x502 in glBeginQuery` / `glEndQuery`, then
  `GL error 0x502 after occlacc draws`. Cause: occlusion queries are not
  implemented on 7.1 (the same cause as list B's 196).
- **218 shadowcmp**: all 32 reads mismatch. For example, `LESS nearest
  (0,0) ( 4,56) = 0xff0f0f0f want 0xff000000` and `GEQUAL linear (3,3)
  (60, 8) = 0xff4b4b4b want 0xffffffff`. Each read is the depth texel
  itself, identical for LESS and GEQUAL. Cause: the 7.1 texture path
  ignores `GL_TEXTURE_COMPARE_MODE` on a depth texture, so a `sampler2DShadow`
  lookup returns the stored depth, not the comparison result.
- **241 es3_precision_int**, **242 es3_precision_uint**: `draw refused:
  glue71: V3D 7.1: no GL format is glued for this colour surface yet
  (RGBA8, RGB8 and SRGB8_ALPHA8 are)`, then `GL error 0x502` and R = 0 at
  every check. Cause: glue71 has no integer colour surface (R32I/R32UI).
- **245 mrt4**: `draw refused: fill71: V3D 7.1: v3d_job71 writes one colour
  write mask for every render target (the targets' masks differ)`. The four
  per-attachment clears read 0, the none-slot draw leaves attachment 1
  with the draw's green instead of its clear, the scissored clear of
  attachment 3 does not land, and the 16F pairs read 0. The final line is
  `mrt4 fail mask ... = 16192015 want 0`. The case's own skip covers
  only GL_MAX_DRAW_BUFFERS < 4. The 7.1 table offers 4 draw buffers
  without the MRT4 knob, so the case ran instead of skipping. Causes:
  v3d_job71 has one colour write mask for all render targets, and the 7.1
  path has no per-attachment clear and no 16F colour surface.
- **250 miplevels**: `miplevels 800x600: levels 10, differ 7510, max |d|
  14` (levels 4 to 7 differ, for example `L4: first at (10, 2) got
  0x7c7e7a7f up 0x7b7e787f even 0x7b7e787f`); `miplevels 256x256: ...
  differ 0`. Cause: the 7.1 mipmap generation of a non-power-of-two chain
  is wrong at the odd-sized levels (800x600 from level 4, 50x37, down).
  The power-of-two chain is exact.

SKIP, as each one printed: 211, 214 `no 4x EGL config offered`; 223
`GL_MAX_SAMPLES 1 < 4: 4x FBOs are off in this build, cargo feature
msaa-fbo`; 228's multisample part `negapi_readpix_fmt: multisample: SKIP
(GL_MAX_SAMPLES 1 < 4 ...)` (its other checks print `ok`); 222 `the GC7000's
depth surface and texture unit`; 244 `the two-plane RGBA32 path is the
GC7000's`; 246 `the GC7000's tile status`; 247 `the GC7000's depth surface`;
251 `the PowerVR's tile-buffer spill`; 252 `no transfer knob:
CONFIG_GL_TEST_PVR_TQ on a PowerVR image with the test knobs`; 255 `the
two-plane RGBA32 target is the GC7000's`. 261 ferate and 262 vsfscost print
no line of their own (they skip by name off the GC7000UL); the image's
verdict list gives them as `SKIP`.

## What the console file holds

The console reached `board.sh` through its console-file mode
(`BOARD_UART=file:<path>`), filled from the console's `serial_read` replies
by `tools/console_unescape.py --json`, as for list B. Every reply's byte
count matched what was written, with no gap. After the run, the block of
verdict lines in the file was matched once more against the console with
`serial_expect`.

## Files

- `GT.console.txt`: the Zephyr part of the record's `console.txt`, from the
  board layer's first line to the record end. Each line has the UTC time
  `board.sh` read it. The boot loader's lines are left out.
- `cases.tsv`: the output of `python3 -I tools/cts/slices.py cases` on
  `GT.console.txt` (56 cases, `gl_test.<N>`).
