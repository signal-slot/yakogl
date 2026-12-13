<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-9bc82915, rows 68-75 (entries 67-74)

commit 9bc82915e06367b46e3a62b644dbf2bb659d72ad

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-09, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-11-imx8mp-gles3-9bc82915-rows68-75`, rows 68-75 of `tools/cts/imx8mp-gles3-tree.txt` (entries 67-74, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261209-2312-es3-9bc82915-rows68-75-e031170f`.

## What ran

Run 2026-12-09, 23:12-23:32 UTC (the board's clock): rows 68-75 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=67-74`), one boot per entry.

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
`records/x2/<YYYYMMDD-HHMM>-es3-9bc82915-rows68-75-<image sha8>`):

```
TREE_ROWS=67-74 TREE_IMAGE=$IMX8MP_OUT/x2/es3-9bc82915/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST [BOARD_UART=$BOARD_UART] \
  tools/cts/imx8mp-gles3-board.sh tree $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh tally $REC
```

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e67 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b088c,00ab002f,0000000c back_after=155s (kexec-dev: a development run, never a row)
board.sh x2 e68 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0914,ffffffff,00000055 back_after=33s (kexec-dev: a development run, never a row)
board.sh x2 e69 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,00000018,00000010 back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e70 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,000a001e,00000000 back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e71 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,000c001c,00000000 back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e72 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,00040020,00000004 back_after=31s (kexec-dev: a development run, never a row)
board.sh x2 e73 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,00080020,00000000 back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 e74 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,000a001e,00000000 back_after=34s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e67 | 0 | done | absent | 155s | - | 0 | 230 | 47 | 171 | 12 | 0 | - |
| e68 | 0 | done | absent | 33s | - | 0 | 20 | 4 | 0 | 16 | 0 | 0 |
| e69 | 0 | done | absent | 34s | - | 0 | 40 | 24 | 0 | 16 | 0 | - |
| e70 | 0 | done | absent | 34s | - | 3 | 40 | 30 | 10 | 0 | 0 | - |
| e71 | 0 | done | absent | 34s | - | 3 | 40 | 28 | 12 | 0 | 0 | - |
| e72 | 0 | done | absent | 31s | - | 1 | 40 | 32 | 4 | 4 | 0 | - |
| e73 | 0 | done | absent | 39s | - | 2 | 40 | 32 | 8 | 0 | 0 | - |
| e74 | 0 | done | absent | 34s | - | 3 | 40 | 30 | 10 | 0 | 0 | - |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e67: none named
- e68: none named
- e69: none named
- e70: 10 failing: dEQP-GLES3.functional.texture.format.sized.2d.r32i_npot; dEQP-GLES3.functional.texture.format.sized.2d.r32i_pot; dEQP-GLES3.functional.texture.format.sized.2d.r32ui_npot; dEQP-GLES3.functional.texture.format.sized.2d.r32ui_pot; dEQP-GLES3.functional.texture.format.sized.2d.rg32f_npot; dEQP-GLES3.functional.texture.format.sized.2d.rg32f_pot; dEQP-GLES3.functional.texture.format.sized.2d.rg32i_npot; dEQP-GLES3.functional.texture.format.sized.2d.rg32i_pot; dEQP-GLES3.functional.texture.format.sized.2d.rg32ui_npot; dEQP-GLES3.functional.texture.format.sized.2d.rg32ui_pot
- e71: 12 failing: dEQP-GLES3.functional.texture.format.sized.2d.rgb32f_npot; dEQP-GLES3.functional.texture.format.sized.2d.rgb32f_pot; dEQP-GLES3.functional.texture.format.sized.2d.rgb32i_npot; dEQP-GLES3.functional.texture.format.sized.2d.rgb32i_pot; dEQP-GLES3.functional.texture.format.sized.2d.rgb32ui_npot; dEQP-GLES3.functional.texture.format.sized.2d.rgb32ui_pot; dEQP-GLES3.functional.texture.format.sized.2d.rgba32f_npot; dEQP-GLES3.functional.texture.format.sized.2d.rgba32f_pot; dEQP-GLES3.functional.texture.format.sized.2d.rgba32i_npot; dEQP-GLES3.functional.texture.format.sized.2d.rgba32i_pot; dEQP-GLES3.functional.texture.format.sized.2d.rgba32ui_npot; dEQP-GLES3.functional.texture.format.sized.2d.rgba32ui_pot
- e72: 4 failing: dEQP-GLES3.functional.texture.format.sized.2d_array.r32i_npot; dEQP-GLES3.functional.texture.format.sized.2d_array.r32i_pot; dEQP-GLES3.functional.texture.format.sized.2d_array.r32ui_npot; dEQP-GLES3.functional.texture.format.sized.2d_array.r32ui_pot
- e73: 8 failing: dEQP-GLES3.functional.texture.format.sized.2d_array.rg32f_npot; dEQP-GLES3.functional.texture.format.sized.2d_array.rg32f_pot; dEQP-GLES3.functional.texture.format.sized.2d_array.rg32i_npot; dEQP-GLES3.functional.texture.format.sized.2d_array.rg32i_pot; dEQP-GLES3.functional.texture.format.sized.2d_array.rg32ui_npot; dEQP-GLES3.functional.texture.format.sized.2d_array.rg32ui_pot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgb32f_npot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgb32f_pot
- e74: 10 failing: dEQP-GLES3.functional.texture.format.sized.2d_array.rgb32i_npot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgb32i_pot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgb32ui_npot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgb32ui_pot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgba32f_npot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgba32f_pot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgba32i_npot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgba32i_pot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgba32ui_npot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgba32ui_pot

## Console

not captured, recoveries not observed: `BOARD_UART` was unset, so `tools/board.sh` kept no console
for these boots and GPU recoveries were not observable (`resets=absent` is `board.sh`'s, it does
not count them on this board). The zero-recovery proof of the recipe is missing for every row; this is
reported, not claimed.

## Session notes

- **Board.** The Armadillo-X2 stands in for the Toradex Verdin iMX8M Plus, which has been off the farm since 2026-11-16
  (owner's rule of 2026-11-27). Every number here was measured on the Armadillo-X2, not on the Verdin. The image is
  `9bc82915`'s, built for `armadillo_x2/mimx8ml8/a53` (`IMX8MP_BOARD=x2`, `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`) in a clean
  worktree of the campaign commit with a freshly built gles3 stage 1 (VK-GL-CTS 93bca01); `board.sh` read it as
  `YAKOGL_SAMPLE_TREE=9bc82915`, `YAKOGL_SAMPLE_TABLE=6c5b8a70`. The runner, the loader and `snvs_lpgpr` come from the
  tip (`004c1f6dd`); the loader and the record tool were linked with the Zephyr SDK's `aarch64-zephyr-elf` gcc and ld
  and a small linker script (no `lld` on the host).
- **Runner knobs.** `X2_PING=ssh` and `X2_KEEP_KEY=1`, `TREE_ROWS=67-74 NAMES=0` for pass 1 and `TREE_ROWS=70-74` for
  pass 2 (name pages). The host reached the board through an ssh forward only.
- **Time (UTC, the host's clock).** Pass 1: 23:12-23:21, eight boots. Row times from the runner log: e67 155 s jump to
  ssh (the first boot of the session, `back_after=155s`), the rest 31-39 s; each row ended with the image's own reset
  (`boot_verdict=complete`), no watchdog end, no `not_back`. Pass 2: 23:22-23:32, five entries with 11 name pages.
- **Names.** e70-e74 are at or below 160 fails, so pass 2 named them (3, 3, 1, 2 and 3 pages). e67
  (`filtering.cube`) has 171 fails, above the 160 names 40 pages hold, so it stays at counts, as the recipe says. e68
  and e69 have no Fail (only NotSupported).
- **Case list.** `DEQP_CASELIST` was the 48,306 plain names of the `TEST:` lines of `dEQP-GLES3-cases.txt` of a
  `DEQP_TARGET=null` build of VK-GL-CTS 93bca01 (`--deqp-runmode=txt-caselist`), without the `TEST: ` prefix: with the
  prefix the CRCs do not resolve and every name stays `crc:xxxx`. The first tally of pass 2 ran with the prefixed file
  and was repeated with the plain one (the tally reads only the records).
- **What the counts say.** e67 230 begun (47 Pass, 171 Fail, 12 NotSupported); e68 (`compressed.eac`, `etc1`) 20 begun,
  4 Pass, 16 NotSupported; e69 40 begun, 24 Pass, 16 NotSupported; e70 10, e71 12, e72 4, e73 8 and e74 10 Fail of 40
  each. The failing names of e70-e74 are the 32-bit-per-channel sized 2d and 2d_array formats (r32i, r32ui, rg32*, rgb32*,
  rgba32*). e68's page 0 record (`DEQP_CASES`) carries 0x55 where its filter matched 20: the runner counts its own
  filter.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.
