<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-7ea663fb, rows 8-10, 19-21, 25, 58-68, 84-85, 93-94, 105-107 (entries 7-9, 18-20, 24, 57-67, 83-84, 92-93, 104-106)

commit 7ea663fb0377cb9c3474428ead22c1bef4e25f27

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) in place of the Verdin i.MX8MP (same SoC and GPU), which is off the farm.

Run 2027-01-01, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2027-01-01-x2-gles3-7ea663fb-noderived`, rows 8-10, 19-21, 25, 58-68, 84-85, 93-94, 105-107 of `tools/cts/imx8mp-gles3-tree.txt` (entries 7-9, 18-20, 24, 57-67, 83-84, 92-93, 104-106, counted from 0 as the
selector does), one crash-route kexec per entry, from the commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20270101-1927-es3-7ea663fb-noderived-171ae634`.

## What ran

Run 2027-01-01, 19:27-20:00 UTC (the host's clock): rows 8-10, 19-21, 25, 58-68, 84-85, 93-94, 105-107 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=7-9,18-20,24,57-67,83-84,92-93,104-106`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-7ea663fb` (bytes, sha256, file below `$IMX8MP_OUT`):

```
17194928 171ae6341f2bf5fe8058c4f0ffc08ee33949d7c385f689b6dcc652c443f65853 x2/es3-7ea663fb/zephyr/zephyr.bin
53155296 d9bffe839ff3109809184f95b42482f461864bdee469afff1515b28db0c10e8d x2/es3-7ea663fb/zephyr/zephyr.elf
38164 684af7b817e09427e4f94402000952890b0186681db2b358f623c8d3cd809c75 x2/es3-7ea663fb.table.conf
132944 2fff51840518bd589eb2eaa700bacc120b365448b2ac0ada7bcdccf2bf5bb2e8 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732236 7b842c954d403450601f75fe245b47581233cc870a778598800065b41a0885cc deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
Memory region         Used Size  Region Size  %age Used
           FLASH:           0 B          0 B
             RAM:     203664 KB       256 MB     77.69%
```

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit 7ea663fb0377cb9c3474428ead22c1bef4e25f27 --out $IMX8MP_OUT`: 13 `ok` lines, `preflight: all ok`.

Plan #583 (issue #24, owned tiled storage on the GC7000UL), item x2-after-deqp. Purpose: the texture sets of
`2026-12-30-x2-gles3-bc96cf3b-tiledstore` and the entries of `2026-12-30-x2-gles3-fd3e9bb6-rows08-10p19-21p25`, after the
last module that kept a derived copy is deleted. The commit was the tip of origin/main when the image was built.
`git ls-tree` finds none of `wide_target.rs`, `tiled_rt.rs`, `depth_sample.rs` and `ds_cache.rs` in its `src/vivante/`, and it
contains `4d7805c5e` (`ds_cache.rs` deleted) and `821304e8c` (a window's owned depth is row-linear, for the draw and for
the blit), each checked with `git merge-base --is-ancestor`.

| set | entries |
|---|---|
| `texture.filtering.{2d_array,3d,cube}` | 57, 58 to 66, 67 |
| `texture.mipmap.{2d,3d,cube}` | 83, 84 |
| `texture.size.cube` | 92, 93 |
| `texture.units`, `texture.swizzle`, `texture.vertex` | 104, 105, 106 |
| `fbo.{depth,invalidate,msaa,multiview,render,stencil}` and the `fbo.completeness` cases of these entries | 7, 8, 9 |
| `fragment_out` | 18, 19, 20 |
| `read_pixels` | 24 |

An entry runs whole, so the other groups of these rows ran too (entry 24 also holds `rasterization`), as in the two
slices above. Every case of them is in `cases.tsv`.

Built on the task machine from a clean detached worktree of the commit, with VK-GL-CTS at its pin (`93bca01`) given as
`CTS`: stage 1 rc=0, the image rc=0, `check-deqp-images: the dEQP image recipes build what conformance needs`. It is the
default build, so `slice.txt` has no `variant=`: `CONFIG_YAKOGL_MSAA_FBO=y` (the X2 GLES3 image's default since
`1f65d274a`) and `CONFIG_YAKOGL_GC_ALLOC_PAGE_ALIGN` not set. The loader and the record tool (`X2_TOOLS`, outside the
tree) are the commit's `driver/tools/kexec-zephyr`, compiled with clang and linked with the Zephyr SDK's
`aarch64-zephyr-elf-ld.bfd`.

The commands, knob names only (values come from the environment; `$REC` is the records directory above; one call per
entry, `N` = 8, 7, 9, 18, 19, 20, 24, 57 to 67, 83, 84, 92, 93, 104, 105, 106, in this order):

```
IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh gles3
IMX8MP_BOARD=x2 tools/cts/imx8mp-deqp-build.sh --gles3 es3-7ea663fb 'dEQP-GLES3.info.*' \
  --table tools/cts/imx8mp-gles3-tree.txt
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-7ea663fb/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST BOARD_UART=$BOARD_UART X2_PING=ssh X2_KEEP_KEY=1 \
  X2_TOOLS=<loader dir> timeout 3600 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC      # then --check: clean
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
python3 -I tools/cts/imx8mp-console-scan.py $REC/*/console.txt
python3 -I tools/cts/imx8mp-gles3-slice.py --campaign --rows 8-10,19-21,25,58-68,84-85,93-94,105-107 ...
```

`BOARD_UART` was unset only while the preflight ran. The slice writer names a slice by its rows, so the directory was
renamed, and this README and `slice.txt`'s `scope=` were completed by hand; `cases.tsv` and the tally are the writer's.

No case failed, so no entry was run a second time. None hung, and nothing was typed into the console.

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e07 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b089a,000000ed,00000000 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e08 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08dc,0000018a,00000004 back_after=50s (kexec-dev: a development run, never a row)
board.sh x2 e09 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000150,00000040 back_after=66s (kexec-dev: a development run, never a row)
board.sh x2 e18 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0818,000000fc,00000030 back_after=45s (kexec-dev: a development run, never a row)
board.sh x2 e19 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0830,00000108,00000030 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e20 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08b2,00000166,00000013 back_after=47s (kexec-dev: a development run, never a row)
board.sh x2 e24 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b080a,0000031a,000b0000 back_after=86s (kexec-dev: a development run, never a row)
board.sh x2 e57 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b087c,000000d2,0000000c back_after=60s (kexec-dev: a development run, never a row)
board.sh x2 e58 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=31s (kexec-dev: a development run, never a row)
board.sh x2 e59 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00000048,00000000 back_after=43s (kexec-dev: a development run, never a row)
board.sh x2 e60 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e61 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=38s (kexec-dev: a development run, never a row)
board.sh x2 e62 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e63 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=38s (kexec-dev: a development run, never a row)
board.sh x2 e64 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,fffff555,0000000f back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e65 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e66 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b090c,00555555,00000000 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e67 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b088c,000000da,0000000c back_after=53s (kexec-dev: a development run, never a row)
board.sh x2 e83 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08c0,00000080,00000000 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e84 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a0,00000062,000e0000 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e92 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0918,55555555,00005555 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e93 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0920,55555555,55555555 back_after=42s (kexec-dev: a development run, never a row)
board.sh x2 e104 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08ca,00000085,00000000 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e105 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0846,000000c3,00000000 back_after=127s (kexec-dev: a development run, never a row)
board.sh x2 e106 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08f2,00000099,00000000 back_after=58s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e7 | 0 | done | 0 | 41s | - | 0 | 237 | 237 | 0 | 0 | 0 | - |
| e8 | 0 | done | 0 | 50s | - | 0 | 398 | 394 | 0 | 4 | 0 | - |
| e9 | 0 | done | 0 | 66s | - | 0 | 400 | 336 | 0 | 64 | 0 | - |
| e18 | 0 | done | 0 | 45s | - | 0 | 300 | 252 | 0 | 48 | 0 | - |
| e19 | 0 | done | 0 | 40s | - | 0 | 312 | 264 | 0 | 48 | 0 | - |
| e20 | 0 | done | 0 | 47s | - | 0 | 377 | 358 | 0 | 19 | 0 | - |
| e24 | 0 | done | 0 | 86s | - | 0 | 805 | 794 | 0 | 0 | 11 | - |
| e57 | 0 | done | 0 | 60s | - | 0 | 222 | 210 | 0 | 12 | 0 | - |
| e58 | 0 | done | 0 | 31s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e59 | 0 | done | 0 | 43s | - | 0 | 72 | 72 | 0 | 0 | 0 | - |
| e60 | 0 | done | 0 | 36s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e61 | 0 | done | 0 | 38s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e62 | 0 | done | 0 | 35s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e63 | 0 | done | 0 | 38s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e64 | 0 | done | 0 | 35s | - | 0 | 18 | 6 | 0 | 12 | 0 | 0 |
| e65 | 0 | done | 0 | 35s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e66 | 0 | done | 0 | 35s | - | 0 | 12 | 12 | 0 | 0 | 0 | 0 |
| e67 | 0 | done | 0 | 53s | - | 0 | 230 | 218 | 0 | 12 | 0 | - |
| e83 | 0 | done | 0 | 41s | - | 0 | 128 | 128 | 0 | 0 | 0 | - |
| e84 | 0 | done | 0 | 41s | - | 0 | 112 | 98 | 0 | 0 | 14 | - |
| e92 | 0 | done | 0 | 35s | - | 0 | 24 | 24 | 0 | 0 | 0 | 0 |
| e93 | 0 | done | 0 | 42s | - | 0 | 32 | 32 | 0 | 0 | 0 | 0 |
| e104 | 0 | done | 0 | 41s | - | 0 | 133 | 133 | 0 | 0 | 0 | - |
| e105 | 0 | done | 0 | 127s | - | 0 | 195 | 195 | 0 | 0 | 0 | - |
| e106 | 0 | done | 0 | 58s | - | 0 | 153 | 153 | 0 | 0 | 0 | - |

## Not-pass list

No case failed in any entry and none is without a result (`tally-results.tsv` names none). By the console, what is not Pass
(`cases.tsv` has every name and message):

- NotSupported, which is not a pass: these cases were not tested.
  - "Unsupported attachment format", "Format not supported" and "Format not supported, requires
    GL_EXT_color_buffer_float": cases of `fragment_out` and `fbo`.
  - "Sample count not supported": `fbo.msaa`. "Multiview is not supported": `fbo.multiview`.
  - "GL_EXT_texture_sRGB_R8 is not supported" and "GL_EXT_texture_sRGB_RG8 is not supported":
    `texture.filtering.{2d_array,3d,cube}.formats`.
- QualityWarning: `texture.mipmap.cube.generate.*_{fastest,nicest}` ("Low-quality method used") and, in entry 24,
  `rasterization.fbo.{rbo_singlesample,texture_2d}.interpolation.lines`,
  `rasterization.interpolation.basic.{line_strip,line_strip_wide,lines}` and
  `rasterization.interpolation.projected.{lines,lines_wide}` ("Interpolation was calculated using projected coordinateds").
- CompatibilityWarning, entry 24: `rasterization.fbo.rbo_multisample_{4,max}.interpolation.lines_wide` ("Interpolation of
  multisampled wide lines failed") and `rasterization.fbo.rbo_multisample_{4,max}.primitives.lines_wide`
  ("Rasterization of multisampled wide lines failed").

## Against the earlier slices

Each case was compared with the two slices named above; together they have every case of this one. **No case is worse.**

- `2026-12-30-x2-gles3-bc96cf3b-tiledstore` (entries 57 to 106): no case differs in status.
- `2026-12-30-x2-gles3-fd3e9bb6-rows08-10p19-21p25` (entries 7 to 24):
  - `fbo.invalidate.{sub,whole}.unbind_blit_{color,depth,stencil}`, the six cases that were Fail there with "Image comparison
    failed", all pass. `821304e8c` is the fix for them, and that slice's commit does not contain it.
  - `fbo.invalidate.{sub,whole}.unbind_blit_msaa_{color,depth,depth_stencil,stencil}` and the `fbo.msaa.{2,4}_samples` cases
    that failed there pass, and so do seven `fbo.completeness.samples` cases and `fbo.msaa.4_samples.rgba16f`, which were
    not Pass there.
  - `rasterization.fbo.rbo_multisample_4.*`, NotSupported there ("Test requires 4x msaa rbo"), now runs: all Pass but the two
    `lines_wide` cases, CompatibilityWarning. The two `rbo_multisample_max` `lines_wide` cases went from Fail to
    CompatibilityWarning.

  That slice's commit is older than `1f65d274a`, so its default image had no 4x framebuffer objects and this one has them.
  The changes of the 4x cases are therefore not evidence about the deleted modules.

Two newer slices, whose images have 4x framebuffer objects, were compared as well, over the cases they share with this one:
`2026-12-31-x2-gles3-b47e7498-rows09-10p24-25p30p53` and `2027-01-01-x2-gles3-a74637cb-targets`. No case differs in status.
The latter's commit still had `ds_cache.rs`.

## Console

Captured by `board.sh x2` itself from `BOARD_UART`, the console resource's RFC 2217 bridge, for every boot. The consoles are
not copied into the slice: they print addresses. Every entry ends `deqp: summary: N cases begun, N with a result, 0
without`, and its counts are the record's (`imx8mp-gles3-slice.py` checked them before it wrote `cases.tsv`).
`tools/cts/imx8mp-console-scan.py`: `recoveries 0` on every row. There is no `NO FINISH`, `GC7000 stall dump`, `recover:` or
"draw refused" line. Every entry ended by the image's own reset (`I: sample done (0): resetting the SoC`; U-Boot then
prints `reset cause: watchdog`, which is how that reset reads on this board).

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
