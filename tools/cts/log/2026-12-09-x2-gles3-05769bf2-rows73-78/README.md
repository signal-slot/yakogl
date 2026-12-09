<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-05769bf2, rows 73-78 (entries 72-77)

commit 05769bf2c24a00a8c69c608c2310c0edab3f807c

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-09, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-09-x2-gles3-05769bf2-rows73-78`, rows 73-78 of `tools/cts/imx8mp-gles3-tree.txt` (entries 72-77, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261209-0706-es3-05769bf2-rows73-78-851891a6`.

## What ran

Run 2026-12-09, 07:06-07:26 UTC (the board's clock): rows 73-78 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=72-77`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-05769bf2` (bytes, sha256, file below `$IMX8MP_OUT`):

```
16593552 851891a6c1eb9666e3c8358a4a1ab1449a0219a6b4ff5146e43fa0fb86aca503 x2/es3-05769bf2/zephyr/zephyr.bin
43920888 bb27e5d94b2d821969aadff5bd2130b2f40c036c72783b06e171eb92ee0527f0 x2/es3-05769bf2/zephyr/zephyr.elf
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
`records/x2/<YYYYMMDD-HHMM>-es3-05769bf2-rows73-78-<image sha8>`):

```
TREE_ROWS=72-77 TREE_IMAGE=$IMX8MP_OUT/x2/es3-05769bf2/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST [BOARD_UART=$BOARD_UART] \
  tools/cts/imx8mp-gles3-board.sh tree $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh tally $REC
```

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e72 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,00000024,00000004 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e73 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,00040024,00000000 back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e74 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,000a001e,00000000 back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e75 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,00020022,00000004 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e76 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,00060022,00000000 back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 e77 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,0006001e,00000004 back_after=33s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e72 | 0 | done | absent | 37s | - | 0 | 40 | 36 | 0 | 4 | 0 | - |
| e73 | 0 | done | absent | 34s | - | 1 | 40 | 36 | 4 | 0 | 0 | - |
| e74 | 0 | done | absent | 34s | - | 3 | 40 | 30 | 10 | 0 | 0 | - |
| e75 | 0 | done | absent | 35s | - | 1 | 40 | 34 | 2 | 4 | 0 | - |
| e76 | 0 | done | absent | 39s | - | 2 | 40 | 34 | 6 | 0 | 0 | - |
| e77 | 0 | done | absent | 33s | - | 2 | 40 | 30 | 6 | 4 | 0 | - |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e72: none named
- e73: 4 failing: dEQP-GLES3.functional.texture.format.sized.2d_array.rg32f_npot; dEQP-GLES3.functional.texture.format.sized.2d_array.rg32f_pot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgb32f_npot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgb32f_pot
- e74: 10 failing: dEQP-GLES3.functional.texture.format.sized.2d_array.rgb32i_npot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgb32i_pot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgb32ui_npot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgb32ui_pot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgba32f_npot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgba32f_pot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgba32i_npot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgba32i_pot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgba32ui_npot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgba32ui_pot
- e75: 2 failing: dEQP-GLES3.functional.texture.format.sized.3d.rg32f_npot; dEQP-GLES3.functional.texture.format.sized.3d.rg32f_pot
- e76: 6 failing: dEQP-GLES3.functional.texture.format.sized.3d.rgb32f_npot; dEQP-GLES3.functional.texture.format.sized.3d.rgb32f_pot; dEQP-GLES3.functional.texture.format.sized.3d.rgb32i_npot; dEQP-GLES3.functional.texture.format.sized.3d.rgb32i_pot; dEQP-GLES3.functional.texture.format.sized.3d.rgb32ui_npot; dEQP-GLES3.functional.texture.format.sized.3d.rgb32ui_pot
- e77: 6 failing: dEQP-GLES3.functional.texture.format.sized.3d.rgba32f_npot; dEQP-GLES3.functional.texture.format.sized.3d.rgba32f_pot; dEQP-GLES3.functional.texture.format.sized.3d.rgba32i_npot; dEQP-GLES3.functional.texture.format.sized.3d.rgba32i_pot; dEQP-GLES3.functional.texture.format.sized.3d.rgba32ui_npot; dEQP-GLES3.functional.texture.format.sized.3d.rgba32ui_pot

## Console

not captured, recoveries not observed: `BOARD_UART` was unset, so `tools/board.sh` kept no console
for these boots and GPU recoveries were not observable (`resets=absent` is `board.sh`'s, it does
not count them on this board). The zero-recovery proof of the recipe is missing for every row; this is
reported, not claimed.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.

## Board time per entry

Measured on the Armadillo-X2. Pass 1 (`NAMES=0`) ran 07:06-07:12 UTC, the name pages (pass 2) 07:16-07:24. `jump to ssh back` is
`t_back - t_reboot` of each run's `meta.txt` (the image's run, its reset and Linux's return; the `e<NN>.meta.txt` files above hold them).
No entry came near the 600 s WDOG1 window; none overran it.

| entry | jump to ssh back |
|---|---|
| e72 | 37 s |
| e73 | 34 s |
| e74 | 34 s |
| e75 | 35 s |
| e76 | 39 s |
| e77 | 33 s |

The image commit is 05769bf2 built here from a worktree of it with `IMX8MP_BOARD=x2`; its `zephyr.bin` is 851891a6 (the earlier rows52-57 slice
ran 464ea9ed: the stage 1 path differs between hosts, see `docs/es3/board-recipe-imx8mp.md`, "Stage 1"). BOARD_UART was unset: the console was
not read through the recipe's path, so GPU recoveries are counted only by the record's `resets=` (absent for every run); no watchdog stop
occurred (every entry ended `verdict=done`, `boot_verdict=complete`).
