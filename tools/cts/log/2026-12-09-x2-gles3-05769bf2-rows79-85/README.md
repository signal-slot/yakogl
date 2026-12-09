<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-05769bf2, rows 79-85 (entries 78-84)

commit 05769bf2c24a00a8c69c608c2310c0edab3f807c

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-09, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-09-x2-gles3-05769bf2-rows79-85`, rows 79-85 of `tools/cts/imx8mp-gles3-tree.txt` (entries 78-84, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261209-1138-es3-05769bf2-rows79-85-464ea9ed`.

## What ran

Run 2026-12-09, 11:38-12:06 UTC (the board's clock): rows 79-85 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=78-84`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-05769bf2` (bytes, sha256, file below `$IMX8MP_OUT`):

```
16593552 464ea9ed4fd53ad4714cf2c65e06be11989444d61fb9a311c03d3a0ea8bdb199 x2/es3-05769bf2/zephyr/zephyr.bin
43921624 2e3c05422524e7c8480d51af27f58aadde08c397b223ad1607a27c290161099e x2/es3-05769bf2/zephyr/zephyr.elf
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
board.sh x2 e78 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,00020026,00000000 back_after=32s (kexec-dev: a development run, never a row)
board.sh x2 e79 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,00080020,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e80 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b091e,555555aa,05555ff5 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e81 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0920,55555555,55555555 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e82 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0918,55555555,00005555 back_after=30s (kexec-dev: a development run, never a row)
board.sh x2 e83 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08c0,000c0074,00000000 back_after=42s (kexec-dev: a development run, never a row)
board.sh x2 e84 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08a0,00200042,000e0000 back_after=61s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e78 | 0 | done | absent | 32s | - | 1 | 40 | 38 | 2 | 0 | 0 | - |
| e79 | 0 | done | absent | 40s | - | 2 | 40 | 32 | 8 | 0 | 0 | - |
| e80 | 0 | done | absent | 35s | - | 1 | 30 | 22 | 4 | 4 | 0 | 0 |
| e81 | 0 | done | absent | 36s | - | 0 | 32 | 32 | 0 | 0 | 0 | 0 |
| e82 | 0 | done | absent | 30s | - | 0 | 24 | 24 | 0 | 0 | 0 | 0 |
| e83 | 0 | done | absent | 42s | - | 3 | 128 | 116 | 12 | 0 | 0 | - |
| e84 | 0 | done | absent | 61s | - | 12 | 112 | 66 | 32 | 0 | 14 | - |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e78: 2 failing: dEQP-GLES3.functional.texture.format.sized.cube.rg32f_npot; dEQP-GLES3.functional.texture.format.sized.cube.rg32f_pot
- e79: 8 failing: dEQP-GLES3.functional.texture.format.sized.cube.rgb32f_npot; dEQP-GLES3.functional.texture.format.sized.cube.rgb32f_pot; dEQP-GLES3.functional.texture.format.sized.cube.rgb32i_npot; dEQP-GLES3.functional.texture.format.sized.cube.rgb32i_pot; dEQP-GLES3.functional.texture.format.sized.cube.rgb32ui_npot; dEQP-GLES3.functional.texture.format.sized.cube.rgb32ui_pot; dEQP-GLES3.functional.texture.format.sized.cube.rgba32f_npot; dEQP-GLES3.functional.texture.format.sized.cube.rgba32f_pot
- e80: 4 failing: dEQP-GLES3.functional.texture.format.sized.cube.rgba32i_npot; dEQP-GLES3.functional.texture.format.sized.cube.rgba32i_pot; dEQP-GLES3.functional.texture.format.sized.cube.rgba32ui_npot; dEQP-GLES3.functional.texture.format.sized.cube.rgba32ui_pot
- e81: none named
- e82: none named
- e83: 12 failing: dEQP-GLES3.functional.texture.mipmap.2d.base_level.linear_linear; dEQP-GLES3.functional.texture.mipmap.2d.base_level.linear_nearest; dEQP-GLES3.functional.texture.mipmap.2d.base_level.nearest_linear; dEQP-GLES3.functional.texture.mipmap.2d.base_level.nearest_nearest; dEQP-GLES3.functional.texture.mipmap.2d.max_lod.linear_linear; dEQP-GLES3.functional.texture.mipmap.2d.max_lod.linear_nearest; dEQP-GLES3.functional.texture.mipmap.2d.max_lod.nearest_linear; dEQP-GLES3.functional.texture.mipmap.2d.max_lod.nearest_nearest; dEQP-GLES3.functional.texture.mipmap.2d.min_lod.linear_linear; dEQP-GLES3.functional.texture.mipmap.2d.min_lod.linear_nearest; dEQP-GLES3.functional.texture.mipmap.2d.min_lod.nearest_linear; dEQP-GLES3.functional.texture.mipmap.2d.min_lod.nearest_nearest
- e84: 46 failing: dEQP-GLES3.functional.texture.mipmap.3d.base_level.linear_linear; dEQP-GLES3.functional.texture.mipmap.3d.base_level.linear_nearest; dEQP-GLES3.functional.texture.mipmap.3d.base_level.nearest_linear; dEQP-GLES3.functional.texture.mipmap.3d.base_level.nearest_nearest; dEQP-GLES3.functional.texture.mipmap.3d.max_lod.linear_linear; dEQP-GLES3.functional.texture.mipmap.3d.max_lod.linear_nearest; dEQP-GLES3.functional.texture.mipmap.3d.max_lod.nearest_linear; dEQP-GLES3.functional.texture.mipmap.3d.max_lod.nearest_nearest; dEQP-GLES3.functional.texture.mipmap.3d.min_lod.linear_linear; dEQP-GLES3.functional.texture.mipmap.3d.min_lod.linear_nearest; dEQP-GLES3.functional.texture.mipmap.3d.min_lod.nearest_linear; dEQP-GLES3.functional.texture.mipmap.3d.min_lod.nearest_nearest; dEQP-GLES3.functional.texture.mipmap.cube.base_level.linear_linear; dEQP-GLES3.functional.texture.mipmap.cube.base_level.linear_nearest; dEQP-GLES3.functional.texture.mipmap.cube.base_level.nearest_linear; dEQP-GLES3.functional.texture.mipmap.cube.base_level.nearest_nearest; dEQP-GLES3.functional.texture.mipmap.cube.basic.linear_linear; dEQP-GLES3.functional.texture.mipmap.cube.basic.linear_nearest; dEQP-GLES3.functional.texture.mipmap.cube.bias.linear_linear; dEQP-GLES3.functional.texture.mipmap.cube.bias.linear_nearest; dEQP-GLES3.functional.texture.mipmap.cube.generate.a8_fastest; dEQP-GLES3.functional.texture.mipmap.cube.generate.a8_nicest; dEQP-GLES3.functional.texture.mipmap.cube.generate.l8_fastest; dEQP-GLES3.functional.texture.mipmap.cube.generate.la88_fastest; dEQP-GLES3.functional.texture.mipmap.cube.generate.rgb565_fastest; dEQP-GLES3.functional.texture.mipmap.cube.generate.rgb565_nicest; dEQP-GLES3.functional.texture.mipmap.cube.generate.rgb888_fastest; dEQP-GLES3.functional.texture.mipmap.cube.generate.rgb888_nicest; dEQP-GLES3.functional.texture.mipmap.cube.generate.rgba4444_fastest; dEQP-GLES3.functional.texture.mipmap.cube.generate.rgba4444_nicest; dEQP-GLES3.functional.texture.mipmap.cube.generate.rgba5551_fastest; dEQP-GLES3.functional.texture.mipmap.cube.generate.rgba5551_nicest; dEQP-GLES3.functional.texture.mipmap.cube.generate.rgba8888_fastest; dEQP-GLES3.functional.texture.mipmap.cube.generate.rgba8888_nicest; dEQP-GLES3.functional.texture.mipmap.cube.max_level.linear_linear; dEQP-GLES3.functional.texture.mipmap.cube.max_level.linear_nearest; dEQP-GLES3.functional.texture.mipmap.cube.max_lod.linear_linear; dEQP-GLES3.functional.texture.mipmap.cube.max_lod.linear_nearest; dEQP-GLES3.functional.texture.mipmap.cube.max_lod.nearest_linear; dEQP-GLES3.functional.texture.mipmap.cube.max_lod.nearest_nearest; dEQP-GLES3.functional.texture.mipmap.cube.min_lod.linear_linear; dEQP-GLES3.functional.texture.mipmap.cube.min_lod.linear_nearest; dEQP-GLES3.functional.texture.mipmap.cube.min_lod.nearest_linear; dEQP-GLES3.functional.texture.mipmap.cube.min_lod.nearest_nearest; dEQP-GLES3.functional.texture.mipmap.cube.projected.linear_linear; dEQP-GLES3.functional.texture.mipmap.cube.projected.linear_nearest

## Board time per entry

Wall time from the `=== e<NN>` line to its `rc=0` line of the wrapper (staging, jump, the boot back and the reads;
board clock, 2026-12-09 UTC), pass 1 (`NAMES=0`): e78 77 s (from 11:38:15), e79 48 s, e80 44 s, e81 43 s, e82 37 s, e83 50 s,
e84 69 s. The jump-to-ssh times are the `back_after` column above (30-61 s); every `ping lost` came at about 9 s. No entry came near
the 600 s WDOG1 window or `board.sh`'s 1500 s bound, and no entry was re-split.
Pass 2 (the name pages, `NAMES` unset, 19 pages: e78 1, e79 2, e80 1, e83 3, e84 12; the rows themselves were not rerun) ran from 11:45 to 12:06 UTC,
44-75 s a page; the 19 page lines are in `verdicts.txt` (`done`, `resets=absent`). Board time of the slice, both passes: about 28 min,
inside the 150 min cap. The first not_back entry or refused jump would have stopped the chain; there was none.
The per-entry boot timeline is in `e<NN>.meta.txt` (`jump`, `lost`, `timeline`).

## Console

`BOARD_UART` was unset (the console resource's bridge is a TCP port the connected task read through its console tool, which `board.sh`
cannot open), so `board.sh` kept no console and `resets=absent` is `board.sh`'s, which does not count GPU recoveries on this board.
The task's console tool kept only the last 1 MiB of UART2 output, which is the end of pass 2 (the tail of e84's name pages, offsets
4394144-5442720 of that tool's buffer). In it: one dEQP run ended `deqp: done: 66 passed, 32 failed, 0 not supported, 14 warnings,
complete=1` and `deqp: summary: 112 cases begun, 112 with a result, 0 without` (e84), the image printed `I: sample done (-1): resetting the SoC`,
and U-Boot printed `reset cause: watchdog` after it: that is the image's own end-of-run SoC reset (the X2 route's normal end), not WDOG1
expiring on a hung image. A search of that window for `recovering the GPU`, `recover: GPU reset and re-initialised`, `feeding bound` and
`reset did not take` found none. The console before that window (all of pass 1 and most of pass 2) was not kept, so the zero-recovery
proof is for that window only; for the rest `resets=absent` and the count tables are the record, and no recovery is claimed absent.

## Notes

- The image `es3-05769bf2` was rebuilt for this slice from a worktree of `05769bf2c24a00a8c69c608c2310c0edab3f807c` (stage 1 and table
  image; `IMX8MP_BOARD=x2`, `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`); its sha256 (`464ea9ed...`) is the one the `rows52-57` slice ran. The loader
  and `snvs_lpgpr` were built from the integration tip (`2756c6fb7`). `DEQP_CASELIST` named the dEQP-GLES3 texture case list (the
  `TEST:` names of a `DEQP_TARGET=null` build of VK-GL-CTS 93bca01, `--deqp-case='dEQP-GLES3.functional.texture.*'`, 6,118 names) at tally time, so
  every CRC resolved to a name.
- `results.tsv` names 72 cases (e78 2, e79 8, e80 4, e83 12, e84 46). `cases.tsv` holds 59: `slices.py cases` keeps only the mustpass
  cases of an entry, and 13 of e84's names (`mipmap.3d.base_level.*` and some `mipmap.cube.{bias,max_level,max_lod,projected}.*`) are not in
  `tools/cts/gles3-mustpass.txt`. They are the entry's `other` count (14, the runner's warnings), named in `results.tsv` and not listed as cases.
  e80's record (`DEQP_CASES`) does not tell NotSupported from Fail, so its 4 `notsup` and 4 `fail` count as the 4 named cases.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.
