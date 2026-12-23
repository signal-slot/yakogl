<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 texture sets at 0bbfe09e, before tiled storage (issue #24)

commit 0bbfe09ee5d301fffe25d31257e656a509f60b11

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), standing in for the Verdin i.MX8MP (off the farm since
2026-11-16; owner's decision of 2026-11-27), with tools/board.sh x2 (crash-route kexec).

Plan #583 (issue #24, tiled-only GC7000 texture storage), item x2-baseline-tex: the "before" slice. The commit is
origin/main's tip when the session started; main's newest completed gate run (a hand-started run on
0e958d2a8, an ancestor of this commit) concluded success. At this commit src/vivante/tiled_copy.rs still keeps the
derived 4x4-tiled twin under BUDGET (16 MiB) and ENTRIES (16) with LRU eviction; the issue #24 commits on main so
far (docs note, tiled_texels, the GL core's texel hooks, the owned layout, descriptor and mipmap-chain modules) are
not used by the Vivante back end's texture paths, so the behaviour is the twin's. `variant=pretiled` keeps this
slice apart from later ones.

## What ran

Entries of `tools/cts/imx8mp-gles3-tree.txt` (counted from 0 as the selector does), one `tools/cts/imx8mp-gles3-board.sh
--board x2 tree` call and one crash-route kexec each, in this order: 104, 105, 106 (texture.swizzle, texture.units 2/4/8/all,
texture.vertex 2d, 2d_array, 3d, cube), 92, 93 (texture.size 2d and cube), 83, 84 (texture.mipmap 2d, 3d, cube),
57-67 (texture.filtering 2d_array, 3d, cube), 72-77 (texture.format.sized, the 2d tail, 2d_array, 3d and the cube
depth formats). texture.filtering.2d (entry 56) and the cube/ unsized format entries 78-82 were not part of the item.
Run 2026-12-23, 13:18-13:44 UTC, from one image built on the task machine from the commit above (no local change):

```
CTS=<VK-GL-CTS at 93bca01 in the dependency cache> IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh gles3
IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-build.sh --gles3 es3-0bbfe09e 'dEQP-GLES3.info.*' --table tools/cts/imx8mp-gles3-tree.txt
tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit 0bbfe09ee --out $IMX8MP_OUT        # preflight: all ok
TREE_ROWS=N NAMES=0 TREE_IMAGE=<es3-0bbfe09e zephyr.bin> IMX8MP_BOARD=x2 BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt \
  BOARD_HOST=<lease ssh> X2_PING=ssh X2_KEEP_KEY=1 X2_TOOLS=<loader dir> tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
tools/cts/x2-console-split.py <one continuous console capture> $REC       # 24 segments ok
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC   # then --check: 123 files clean
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
python3 -I tools/cts/slices.py cases <this directory> --mustpass tools/cts/gles3-mustpass.txt
```

Image `es3-0bbfe09e`, `rc=0`, `imx8mp: 133 table rows`, `gc_wdog_arm: armed`. The console was the lease's serial tool
(one continuous capture, cut at the jump lines by x2-console-split.py), so board.sh printed `resets=unread` while it
ran; the tally recomputed the lines below from the split consoles (`resets=0`). Nothing was typed into the console;
nothing on the board was written outside the tmpfs `/tmp/yakogl-kexec` apart from the persisted key file that
`X2_KEEP_KEY=1` put back after each entry.

## Verdict lines

Printed by `board.sh x2` during the run (`resets=unread`):

```
board.sh x2 e104 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b08ca,00000085,00000000 back_after=46s (kexec-dev: a development run, never a row)
board.sh x2 e105 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b08dc,0000008d,00010000 back_after=127s (kexec-dev: a development run, never a row)
board.sh x2 e106 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b08f2,00000099,00000000 back_after=103s (kexec-dev: a development run, never a row)
board.sh x2 e57 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b087c,000000d2,0000000c back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e58 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=unread record=594b0912,55555555,00000005 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e59 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b0850,00000048,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e60 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=unread record=594b0912,55555555,00000005 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e61 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=unread record=594b0912,55555555,00000005 back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 e62 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=unread record=594b0912,55555555,00000005 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e63 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=unread record=594b0912,55555555,00000005 back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 e64 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=unread record=594b0912,fffff555,0000000f back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e65 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=unread record=594b0912,55555555,00000005 back_after=31s (kexec-dev: a development run, never a row)
board.sh x2 e66 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=unread record=594b090c,00555555,00000000 back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e67 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b088c,000000da,0000000c back_after=47s (kexec-dev: a development run, never a row)
board.sh x2 e72 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b0810,00000024,00000004 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e73 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b0810,00000028,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e74 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b0810,00000028,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e75 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b0810,00000024,00000004 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e76 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b0810,00000028,00000000 back_after=31s (kexec-dev: a development run, never a row)
board.sh x2 e77 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b0810,00000024,00000004 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e83 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b08c0,00000080,00000000 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e84 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b08a0,00000062,000e0000 back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 e92 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=unread record=594b0918,55555555,00005555 back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e93 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=unread record=594b0920,55555555,55555555 back_after=40s (kexec-dev: a development run, never a row)
```

The tally's lines over the split consoles (the same entries; the consoles show e105 stopped, so the tally reads
it `done_stopped`, rc 4, where the live line read `done`):

```
board.sh x2 e104 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08ca,00000085,00000000 back_after=46s (kexec-dev: a development run, never a row)
board.sh x2 e105 rc=4 verdict=done_stopped boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08dc,0000008d,00010000 back_after=127s (kexec-dev: a development run, never a row)
board.sh x2 e106 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08f2,00000099,00000000 back_after=103s (kexec-dev: a development run, never a row)
board.sh x2 e57 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b087c,000000d2,0000000c back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e58 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e59 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00000048,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e60 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e61 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 e62 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e63 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 e64 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,fffff555,0000000f back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e65 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=31s (kexec-dev: a development run, never a row)
board.sh x2 e66 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b090c,00555555,00000000 back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e67 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b088c,000000da,0000000c back_after=47s (kexec-dev: a development run, never a row)
board.sh x2 e72 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000024,00000004 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e73 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000028,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e74 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000028,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e75 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000024,00000004 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e76 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000028,00000000 back_after=31s (kexec-dev: a development run, never a row)
board.sh x2 e77 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000024,00000004 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e83 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08c0,00000080,00000000 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e84 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a0,00000062,000e0000 back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 e92 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0918,55555555,00005555 back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e93 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0920,55555555,55555555 back_after=40s (kexec-dev: a development run, never a row)
```

## Not-pass

`cases.tsv` keeps the mustpass cases only (320 cases of these entries are outside `tools/cts/gles3-mustpass.txt`).

- 48 NotSupported: the `srgb_r8` and `srgb_rg8` formats of texture.filtering 2d_array, 3d and cube and texture.format.sized
  ("GL_EXT_texture_sRGB_R8 / RG8 is not supported").
- 14 QualityWarning: texture.mipmap.cube.
- No Fail. No case reported a result other than those.
- 39 NoResult: every mustpass case of `texture.vertex.2d.*` (entry 105). Entry 105 ends `done_stopped`: the console shows
  `E: pool: 4199679 bytes at align 64 does not fit (130902784 of 133824512 used)` and then
  `ResourceError (Draw: glGetError() returned GL_OUT_OF_MEMORY at es3fTextureUnitTests.cpp:1184)` for
  `dEQP-GLES3.functional.texture.units.all_units.only_cube.1` (not in the mustpass list, so not in cases.tsv; the
  image counted 141 passed, 1 failed, complete=0), and the image ended there. The cases behind it, `texture.vertex.2d.*`,
  never began: gc-pool-oom-cube4 at this commit. Entry 106 (texture.vertex 2d_array, 3d, cube) ran separately and passed.

gc-units-cube-mixed (4_units.mixed.7, 8_units.mixed.7, 8_units.only_cube.2-8) and gc-units-cube-residual
(2_units.only_cube.3, all_units.only_cube.0) all read Pass at this commit. At 5b091df8 gc-pool-oom-cube4 stopped the
entry at `only_cube.4`; here it stops one case earlier, at `only_cube.1`, with the same 39 mustpass cases left.
