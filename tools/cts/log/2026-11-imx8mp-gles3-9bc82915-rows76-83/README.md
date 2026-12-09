<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-9bc82915, rows 76-83 (entries 75-82)

commit 9bc82915e06367b46e3a62b644dbf2bb659d72ad

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-09, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-11-imx8mp-gles3-9bc82915-rows76-83`, rows 76-83 of `tools/cts/imx8mp-gles3-tree.txt` (entries 75-82, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261209-2122-es3-9bc82915-rows76-83-e031170f`.

## What ran

Run 2026-12-09, 21:22-21:45 UTC (the board's clock): rows 76-83 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=75-82`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-9bc82915` (bytes, sha256, file below `$IMX8MP_OUT`):

```
16443024 e031170f43cf116b0998d8c47a02212a447013d24550550ba5be3720c188bfe8 x2/es3-9bc82915/zephyr/zephyr.bin
41867496 e49d6d5f584bf4d4e9644fc0e9e91aa6bc611364c3241152cf036b8e8b26d529 x2/es3-9bc82915/zephyr/zephyr.elf
38164 5b7a612379058051e8be1d1983829e7c13254e817289282fe6e38f99bbedb82f x2/es3-9bc82915.table.conf
132944 2fff51840518bd589eb2eaa700bacc120b365448b2ac0ada7bcdccf2bf5bb2e8 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732236 7b842c954d403450601f75fe245b47581233cc870a778598800065b41a0885cc deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
Memory region         Used Size  Region Size  %age Used
           FLASH:           0 B          0 B
             RAM:     222568 KB       256 MB     84.90%
```

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit 9bc82915e06367b46e3a62b644dbf2bb659d72ad --out $IMX8MP_OUT`: 13 `ok` lines, `preflight: all ok`.

The run, knob names only (values come from the environment; `$REC` is
`records/x2/<YYYYMMDD-HHMM>-es3-9bc82915-rows76-83-<image sha8>`):

```
TREE_ROWS=75-82 TREE_IMAGE=$IMX8MP_OUT/x2/es3-9bc82915/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST [BOARD_UART=$BOARD_UART] \
  tools/cts/imx8mp-gles3-board.sh tree $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh tally $REC
```

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e75 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,0008001c,00000004 back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 e76 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,00080020,00000000 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e77 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,0006001e,00000004 back_after=140s (kexec-dev: a development run, never a row)
board.sh x2 e78 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,000a001e,00000000 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e79 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,00080020,00000000 back_after=51s (kexec-dev: a development run, never a row)
board.sh x2 e80 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b091e,555555aa,05555ff5 back_after=31s (kexec-dev: a development run, never a row)
board.sh x2 e81 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0920,55555555,55555555 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e82 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0918,55555555,00005555 back_after=31s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e75 | 0 | done | absent | 39s | - | 2 | 40 | 28 | 8 | 4 | 0 | - |
| e76 | 0 | done | absent | 35s | - | 2 | 40 | 32 | 8 | 0 | 0 | - |
| e77 | 0 | done | absent | 140s | - | 2 | 40 | 30 | 6 | 4 | 0 | - |
| e78 | 0 | done | absent | 37s | - | 3 | 40 | 30 | 10 | 0 | 0 | - |
| e79 | 0 | done | absent | 51s | - | 2 | 40 | 32 | 8 | 0 | 0 | - |
| e80 | 0 | done | absent | 31s | - | 1 | 30 | 22 | 4 | 4 | 0 | 0 |
| e81 | 0 | done | absent | 36s | - | 0 | 32 | 32 | 0 | 0 | 0 | 0 |
| e82 | 0 | done | absent | 31s | - | 0 | 24 | 24 | 0 | 0 | 0 | 0 |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e75: 8 failing: dEQP-GLES3.functional.texture.format.sized.3d.r32i_npot; dEQP-GLES3.functional.texture.format.sized.3d.r32i_pot; dEQP-GLES3.functional.texture.format.sized.3d.r32ui_npot; dEQP-GLES3.functional.texture.format.sized.3d.r32ui_pot; dEQP-GLES3.functional.texture.format.sized.3d.rg32f_npot; dEQP-GLES3.functional.texture.format.sized.3d.rg32f_pot; dEQP-GLES3.functional.texture.format.sized.3d.rg32i_npot; dEQP-GLES3.functional.texture.format.sized.3d.rg32i_pot
- e76: 8 failing: dEQP-GLES3.functional.texture.format.sized.3d.rg32ui_npot; dEQP-GLES3.functional.texture.format.sized.3d.rg32ui_pot; dEQP-GLES3.functional.texture.format.sized.3d.rgb32f_npot; dEQP-GLES3.functional.texture.format.sized.3d.rgb32f_pot; dEQP-GLES3.functional.texture.format.sized.3d.rgb32i_npot; dEQP-GLES3.functional.texture.format.sized.3d.rgb32i_pot; dEQP-GLES3.functional.texture.format.sized.3d.rgb32ui_npot; dEQP-GLES3.functional.texture.format.sized.3d.rgb32ui_pot
- e77: 6 failing: dEQP-GLES3.functional.texture.format.sized.3d.rgba32f_npot; dEQP-GLES3.functional.texture.format.sized.3d.rgba32f_pot; dEQP-GLES3.functional.texture.format.sized.3d.rgba32i_npot; dEQP-GLES3.functional.texture.format.sized.3d.rgba32i_pot; dEQP-GLES3.functional.texture.format.sized.3d.rgba32ui_npot; dEQP-GLES3.functional.texture.format.sized.3d.rgba32ui_pot
- e78: 10 failing: dEQP-GLES3.functional.texture.format.sized.cube.r32i_npot; dEQP-GLES3.functional.texture.format.sized.cube.r32i_pot; dEQP-GLES3.functional.texture.format.sized.cube.r32ui_npot; dEQP-GLES3.functional.texture.format.sized.cube.r32ui_pot; dEQP-GLES3.functional.texture.format.sized.cube.rg32f_npot; dEQP-GLES3.functional.texture.format.sized.cube.rg32f_pot; dEQP-GLES3.functional.texture.format.sized.cube.rg32i_npot; dEQP-GLES3.functional.texture.format.sized.cube.rg32i_pot; dEQP-GLES3.functional.texture.format.sized.cube.rg32ui_npot; dEQP-GLES3.functional.texture.format.sized.cube.rg32ui_pot
- e79: 8 failing: dEQP-GLES3.functional.texture.format.sized.cube.rgb32f_npot; dEQP-GLES3.functional.texture.format.sized.cube.rgb32f_pot; dEQP-GLES3.functional.texture.format.sized.cube.rgb32i_npot; dEQP-GLES3.functional.texture.format.sized.cube.rgb32i_pot; dEQP-GLES3.functional.texture.format.sized.cube.rgb32ui_npot; dEQP-GLES3.functional.texture.format.sized.cube.rgb32ui_pot; dEQP-GLES3.functional.texture.format.sized.cube.rgba32f_npot; dEQP-GLES3.functional.texture.format.sized.cube.rgba32f_pot
- e80: 4 failing: dEQP-GLES3.functional.texture.format.sized.cube.rgba32i_npot; dEQP-GLES3.functional.texture.format.sized.cube.rgba32i_pot; dEQP-GLES3.functional.texture.format.sized.cube.rgba32ui_npot; dEQP-GLES3.functional.texture.format.sized.cube.rgba32ui_pot
- e81: none named
- e82: none named

## Session notes

- **Session.** Pass 1 (rows e75-e82, `NAMES=0`) ran 21:22 to 21:32 UTC (9 min 28 s for eight rows, one boot each; `back_after`
  31-140 s, e77 the slowest). Pass 2 (the name pages) ran 21:35 to 21:45 UTC (10 min 6 s, 12 pages, every one rc=0): every row
  with fails is at or below 160 fails, so every failing case is named. The tally followed. All 20 boots ended rc=0, no `rc 5`.
- **Image.** Built for this session at `9bc82915` (`IMX8MP_BOARD=x2`, stage 1 of VK-GL-CTS 93bca01): `zephyr.bin` is byte-identical
  to the other `9bc82915` X2 slices (sha256 `e031170f...`), the two stage-1 libraries have the sha256 of the recipe.
  The runner and the tools are those of the checkout the session ran from.
- **Case list.** `DEQP_CASELIST` named the full dEQP-GLES3 case list (48,306 names, the `TEST:` lines of `dEQP-GLES3-cases.txt` of a
  `DEQP_TARGET=null` build of VK-GL-CTS 93bca01). Use the bare names, not the file with its `TEST:`/`GROUP:` prefixes: with the
  prefixes no CRC resolves and the failing names stay `crc:<hex>`.
- **What the counts say.** Every failing case is a 32-bit integer or float texture format (`r32i`, `r32ui`, `rg32*`, `rgb32*`,
  `rgba32*`) of the 3D and cube targets, in both `pot` and `npot`; the NotSupported cases are in e75, e77 and e80. The 2D-array
  entry e75 also holds sized 3D cases. e81 and e82 (unsized formats) pass whole. The causes are for the triage item, not this slice.

## Console

not captured, recoveries not observed: `BOARD_UART` was unset, so `tools/board.sh` kept no console
for these boots and GPU recoveries were not observable (`resets=absent` is `board.sh`'s, it does
not count them on this board). The zero-recovery proof of the recipe is missing for every row; this is
reported, not claimed.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.
