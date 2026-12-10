<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-05769bf2, rows 79-85 (entries 78-84)

commit 05769bf2c24a00a8c69c608c2310c0edab3f807c

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-10, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-10-x2-gles3-05769bf2-rows79-85`, rows 79-85 of `tools/cts/imx8mp-gles3-tree.txt` (entries 78-84, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261210-0912-es3-05769bf2-rows79-85-464ea9ed`.

## What ran

Run 2026-12-10, 09:12-09:40 UTC (the board's clock): rows 79-85 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=78-84`), two passes in one record directory, both with `X2_PING=ssh X2_KEEP_KEY=1` and `BOARD_UART` unset
(the console was read through the console resource): pass 1 `NAMES=0` (the seven rows, 09:12-09:18 UTC), then pass 2 with `NAMES` unset
(09:18-09:40 UTC): the name pages of the five rows with fails (e78 1, e79 2, e80 1, e83 3, e84 12: 19 boots; e84's 32 fails and 14 warnings
need 12 pages). No row has more than 160 fails, so every fail has a page; four names of e84 stayed `crc:` names because `DEQP_CASELIST`
(the full case list of a `DEQP_TARGET=null` build) was not set, only the mustpass resolves them. This is plan #265 item s14b; stage 1 (VK-GL-CTS `93bca01`
in this host's own path) and the image were rebuilt for it from a worktree of the campaign commit, so the two stage 1 libraries and `zephyr.bin`
differ in bytes from other slices' builds, as the recipe says; the loader was linked with the Zephyr SDK's aarch64 binutils and a plain linker script
(`snvs_lpgpr` with the SDK's gcc). The 150-minute board cap was not reached (28 minutes).

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-05769bf2` (bytes, sha256, file below `$IMX8MP_OUT`):

```
16593552 464ea9ed4fd53ad4714cf2c65e06be11989444d61fb9a311c03d3a0ea8bdb199 x2/es3-05769bf2/zephyr/zephyr.bin
43920888 b4f4d3133b19800ad7893a89067f7eed9df59f150405c1bf2b4f83c68b77382a x2/es3-05769bf2/zephyr/zephyr.elf
38164 5b7a612379058051e8be1d1983829e7c13254e817289282fe6e38f99bbedb82f x2/es3-05769bf2.table.conf
132944 2fff51840518bd589eb2eaa700bacc120b365448b2ac0ada7bcdccf2bf5bb2e8 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732236 7b842c954d403450601f75fe245b47581233cc870a778598800065b41a0885cc deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
Memory region         Used Size  Region Size  %age Used
           FLASH:           0 B          0 B
             RAM:     233864 KB       256 MB     89.21%
```

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit 05769bf2c24a00a8c69c608c2310c0edab3f807c --out $IMX8MP_OUT`: 13 `ok` lines, `preflight: all ok`.

The run, knob names only (values come from the environment; `$REC` is
`records/x2/<YYYYMMDD-HHMM>-es3-05769bf2-rows79-85-<image sha8>`):

```
TREE_ROWS=78-84 TREE_IMAGE=$IMX8MP_OUT/x2/es3-05769bf2/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST [BOARD_UART=$BOARD_UART] \
  tools/cts/imx8mp-gles3-board.sh tree $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh tally $REC
```

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e78 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,00020026,00000000 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e79 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,00080020,00000000 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e80 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b091e,555555aa,05555ff5 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e81 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0920,55555555,55555555 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e82 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0918,55555555,00005555 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e83 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08c0,000c0074,00000000 back_after=42s (kexec-dev: a development run, never a row)
board.sh x2 e84 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08a0,00200042,000e0000 back_after=67s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e78 | 0 | done | absent | 37s | - | 1 | 40 | 38 | 2 | 0 | 0 | - |
| e79 | 0 | done | absent | 37s | - | 2 | 40 | 32 | 8 | 0 | 0 | - |
| e80 | 0 | done | absent | 35s | - | 1 | 30 | 22 | 4 | 4 | 0 | 0 |
| e81 | 0 | done | absent | 35s | - | 0 | 32 | 32 | 0 | 0 | 0 | 0 |
| e82 | 0 | done | absent | 35s | - | 0 | 24 | 24 | 0 | 0 | 0 | 0 |
| e83 | 0 | done | absent | 42s | - | 3 | 128 | 116 | 12 | 0 | 0 | - |
| e84 | 0 | done | absent | 67s | - | 12 | 112 | 66 | 32 | 0 | 14 | - |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e78: 2 failing: dEQP-GLES3.functional.texture.format.sized.cube.rg32f_npot; dEQP-GLES3.functional.texture.format.sized.cube.rg32f_pot
- e79: 8 failing: dEQP-GLES3.functional.texture.format.sized.cube.rgb32f_npot; dEQP-GLES3.functional.texture.format.sized.cube.rgb32f_pot; dEQP-GLES3.functional.texture.format.sized.cube.rgb32i_npot; dEQP-GLES3.functional.texture.format.sized.cube.rgb32i_pot; dEQP-GLES3.functional.texture.format.sized.cube.rgb32ui_npot; dEQP-GLES3.functional.texture.format.sized.cube.rgb32ui_pot; dEQP-GLES3.functional.texture.format.sized.cube.rgba32f_npot; dEQP-GLES3.functional.texture.format.sized.cube.rgba32f_pot
- e80: 4 failing: dEQP-GLES3.functional.texture.format.sized.cube.rgba32i_npot; dEQP-GLES3.functional.texture.format.sized.cube.rgba32i_pot; dEQP-GLES3.functional.texture.format.sized.cube.rgba32ui_npot; dEQP-GLES3.functional.texture.format.sized.cube.rgba32ui_pot
- e81: none named
- e82: none named
- e83: 12 failing: dEQP-GLES3.functional.texture.mipmap.2d.base_level.linear_linear; dEQP-GLES3.functional.texture.mipmap.2d.base_level.linear_nearest; dEQP-GLES3.functional.texture.mipmap.2d.base_level.nearest_linear; dEQP-GLES3.functional.texture.mipmap.2d.base_level.nearest_nearest; dEQP-GLES3.functional.texture.mipmap.2d.max_lod.linear_linear; dEQP-GLES3.functional.texture.mipmap.2d.max_lod.linear_nearest; dEQP-GLES3.functional.texture.mipmap.2d.max_lod.nearest_linear; dEQP-GLES3.functional.texture.mipmap.2d.max_lod.nearest_nearest; dEQP-GLES3.functional.texture.mipmap.2d.min_lod.linear_linear; dEQP-GLES3.functional.texture.mipmap.2d.min_lod.linear_nearest; dEQP-GLES3.functional.texture.mipmap.2d.min_lod.nearest_linear; dEQP-GLES3.functional.texture.mipmap.2d.min_lod.nearest_nearest
- e84: 46 failing: crc:9ca5; crc:72a4; crc:f442; crc:780a; dEQP-GLES3.functional.texture.mipmap.3d.max_lod.linear_linear; dEQP-GLES3.functional.texture.mipmap.3d.max_lod.linear_nearest; dEQP-GLES3.functional.texture.mipmap.3d.max_lod.nearest_linear; dEQP-GLES3.functional.texture.mipmap.3d.max_lod.nearest_nearest; dEQP-GLES3.functional.texture.mipmap.3d.min_lod.linear_linear; dEQP-GLES3.functional.texture.mipmap.3d.min_lod.linear_nearest; dEQP-GLES3.functional.texture.mipmap.3d.min_lod.nearest_linear; dEQP-GLES3.functional.texture.mipmap.3d.min_lod.nearest_nearest; dEQP-GLES3.functional.texture.mipmap.cube.base_level.linear_linear; dEQP-GLES3.functional.texture.mipmap.cube.base_level.linear_nearest; dEQP-GLES3.functional.texture.mipmap.cube.base_level.nearest_linear; dEQP-GLES3.functional.texture.mipmap.cube.base_level.nearest_nearest; dEQP-GLES3.functional.texture.mipmap.cube.basic.linear_linear; dEQP-GLES3.functional.texture.mipmap.cube.basic.linear_nearest; crc:0267; crc:d2d3; dEQP-GLES3.functional.texture.mipmap.cube.generate.a8_fastest; dEQP-GLES3.functional.texture.mipmap.cube.generate.a8_nicest; dEQP-GLES3.functional.texture.mipmap.cube.generate.l8_fastest; dEQP-GLES3.functional.texture.mipmap.cube.generate.la88_fastest; dEQP-GLES3.functional.texture.mipmap.cube.generate.rgb565_fastest; dEQP-GLES3.functional.texture.mipmap.cube.generate.rgb565_nicest; dEQP-GLES3.functional.texture.mipmap.cube.generate.rgb888_fastest; dEQP-GLES3.functional.texture.mipmap.cube.generate.rgb888_nicest; dEQP-GLES3.functional.texture.mipmap.cube.generate.rgba4444_fastest; dEQP-GLES3.functional.texture.mipmap.cube.generate.rgba4444_nicest; dEQP-GLES3.functional.texture.mipmap.cube.generate.rgba5551_fastest; dEQP-GLES3.functional.texture.mipmap.cube.generate.rgba5551_nicest; dEQP-GLES3.functional.texture.mipmap.cube.generate.rgba8888_fastest; dEQP-GLES3.functional.texture.mipmap.cube.generate.rgba8888_nicest; dEQP-GLES3.functional.texture.mipmap.cube.max_level.linear_linear; crc:8776; crc:1334; crc:83c3; crc:0525; crc:e034; dEQP-GLES3.functional.texture.mipmap.cube.min_lod.linear_linear; dEQP-GLES3.functional.texture.mipmap.cube.min_lod.linear_nearest; dEQP-GLES3.functional.texture.mipmap.cube.min_lod.nearest_linear; dEQP-GLES3.functional.texture.mipmap.cube.min_lod.nearest_nearest; crc:5484; crc:0be0

Board time per entry (the jump to Linux back on ssh is `back_after`): a row took about one minute; e78-e82 35-37 s `back_after`, e83 42 s,
e84 66-67 s (its 12 pages 61-66 s each). Pass 1 wall clock per entry: e78 09:12, e79 09:13, e80 09:14, e81 09:14, e82 09:15, e83 09:16, e84 09:17;
the 19 pages 09:18-09:40. No entry came near the 600 s watchdog window.

## Console

`BOARD_UART` was unset, so `tools/board.sh` kept no console of its own and `resets=absent` is `board.sh`'s word (it does not count GPU
recoveries on this board). The console resource (UART2, through the serial MCP, read only: nothing was typed) keeps only its last
1 MiB, which at the end of the session held the last pages of e84 up to the final Linux login prompt. In that window the image printed its
`deqp: Pass|Fail|... <case>` lines, `deqp: done: ... complete=1`, `deqp: summary: 112 cases begun, 112 with a result, 0 without` and
`I: sample done (-1): resetting the SoC`, and Linux came back (`Welcome to Alpine Linux 3.24`). A search of the window for `gc ... recover|hang|stuck|timeout`,
`reset-attempt n=[2-9]`, `ZEPHYR FATAL` and a WDOG1 stop found nothing. The console of the earlier entries (e78-e83 and pass 1) was not retained, so for
them the statement rests on the records: every verdict is `done`, `boot_verdict=complete`, `resets=absent`, and no boot ended by the watchdog
(every `back_after` is 32-67 s, far under the 600 s window). Nothing from the capture is saved in the tree.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.
