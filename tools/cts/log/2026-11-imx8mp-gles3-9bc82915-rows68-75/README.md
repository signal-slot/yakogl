<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-9bc82915, rows 68-75 (entries 67-74)

commit 9bc82915e06367b46e3a62b644dbf2bb659d72ad

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-11-29, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-11-imx8mp-gles3-9bc82915-rows68-75`, rows 68-75 of `tools/cts/imx8mp-gles3-tree.txt` (entries 67-74, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261129-0025-es3-9bc82915-rows68-75-e031170f`.

## What ran

Run 2026-11-29, 00:25-00:38 UTC (the board's clock): rows 68-75 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=67-74`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-9bc82915` (bytes, sha256, file below `$IMX8MP_OUT`):

```
16443024 e031170f43cf116b0998d8c47a02212a447013d24550550ba5be3720c188bfe8 x2/es3-9bc82915/zephyr/zephyr.bin
41869288 47100098091ad2ce679135cf37dac432cabfaf09ea0a0fd9a7ee0bf11986980f x2/es3-9bc82915/zephyr/zephyr.elf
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
board.sh x2 e68 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0914,ffffffff,00000055 back_after=29s (kexec-dev: a development run, never a row)
board.sh x2 e69 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,00000018,00000010 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e70 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,000a001e,00000000 back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e71 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,000c001c,00000000 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e72 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,00040020,00000004 back_after=32s (kexec-dev: a development run, never a row)
board.sh x2 e73 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,00080020,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e74 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,000a001e,00000000 back_after=35s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e67 | 0 | done | absent | 155s | - | 0 | 230 | 47 | 171 | 12 | 0 | - |
| e68 | 0 | done | absent | 29s | - | 0 | 20 | 4 | 0 | 16 | 0 | 0 |
| e69 | 0 | done | absent | 35s | - | 0 | 40 | 24 | 0 | 16 | 0 | - |
| e70 | 0 | done | absent | 34s | - | 0 | 40 | 30 | 10 | 0 | 0 | - |
| e71 | 0 | done | absent | 35s | - | 0 | 40 | 28 | 12 | 0 | 0 | - |
| e72 | 0 | done | absent | 32s | - | 0 | 40 | 32 | 4 | 4 | 0 | - |
| e73 | 0 | done | absent | 40s | - | 0 | 40 | 32 | 8 | 0 | 0 | - |
| e74 | 0 | done | absent | 35s | - | 0 | 40 | 30 | 10 | 0 | 0 | - |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e67: none named
- e68: none named
- e69: none named
- e70: none named
- e71: none named
- e72: none named
- e73: none named
- e74: none named

## Console

not captured, recoveries not observed: `BOARD_UART` was unset, so `tools/board.sh` kept no console
for these boots and GPU recoveries were not observable (`resets=absent` is `board.sh`'s, it does
not count them on this board). The zero-recovery proof of the recipe is missing for every row; this is
reported, not claimed.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.

## Session notes

- **Board.** The Armadillo-X2 stands in for the Verdin iMX8M Plus (off the farm since 2026-11-16; owner's rule of
  2026-11-27). This slice, entries 67-74 (`texture.filtering.cube`, `texture.format.compressed` eac, etc2 and
  etc1, `texture.format.sized.2d` and `2d_array`), was measured on the Armadillo-X2. The image is
  `es3-9bc82915` built for `armadillo_x2/mimx8ml8/a53` from a clean worktree of `9bc82915`
  (`CONFIG_GC_BOARD_WDOG_SELF_ARM=y`, `gc_wdog_arm: armed` in the image; the preflight ended `preflight: all ok`).
  The task machine had no earlier build, so stage 1 and the image were rebuilt there: the zephyr.bin above
  (sha256 `e031170f...`) is a rebuild of the same commit and differs from the `c7bda171...` of `rows14-16` (embedded
  build paths); `board.sh` read the same `YAKOGL_SAMPLE_TREE=9bc82915`, `YAKOGL_SAMPLE_TABLE=6c5b8a70`, Zephyr
  `af17c0c8aa2a`.
- **Runner knobs.** `TREE_ROWS=67-74 NAMES=0`, `X2_PING=ssh`, `X2_KEEP_KEY=1`, `IMX8MP_BOARD=x2`. The wrapper
  printed `X2_KEEP_KEY: the persisted /root/.ssh/authorized_keys is back as it was` at the end. The loader
  `kexec_zephyr` and `snvs_lpgpr` were built with the Zephyr SDK's aarch64 gcc and a small linker script
  (no aarch64 Linux cross compiler or lld on the machine).
- **Timeline.** Eight rows, 00:25:36 to 00:37:31 UTC (about 12 min): `ping lost` at 9 s every row; ssh back after
  145 s (e67, the first jump), 24 s (e68-e72, e74) and 39 s (e73). Every row ended with the image's own reset; no
  watchdog end, no row near `board.sh`'s 1500 s bound.
- **e68 record kind.** e68 (eac, 20 cases) printed `record:DEQP_CASES` with `ffffffff` in w1, not `record:DEQP`:
  the three-word per-case form. `board.sh` read it as begun 20, pass 4, fail 0, other 16, and the tally as 16
  NotSupported (compressed EAC formats are not supported on the GC7000UL). It is a complete record.
- **No pass 2 (failure names).** e67 fails 171 cases, more than 40 pages of four names (160) name, and the rule is to
  run pass 2 only when every row with fails is at or below 160; the rows keep their counts (`NAMES=0`).
- **Case list.** The tally ran with `DEQP_CASELIST` set to the full dEQP-GLES3 case list: 48,306 names from a
  `DEQP_TARGET=null` build of VK-GL-CTS 93bca01. e67's filter `filtering.cube.*` begins 230 cases against 124 in
  the mustpass; the other seven match their mustpass counts.
- **Counts.** 490 cases begun: 227 Pass, 215 Fail, 48 NotSupported, 0 other, 0 without a result.
- **Console.** The UART2 console was not read in this session, and `BOARD_UART` was unset.
