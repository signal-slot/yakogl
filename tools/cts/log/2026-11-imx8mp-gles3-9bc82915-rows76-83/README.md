<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-9bc82915, rows 76-83 (entries 75-82)

commit 9bc82915e06367b46e3a62b644dbf2bb659d72ad

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-11-29, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-11-imx8mp-gles3-9bc82915-rows76-83`, rows 76-83 of `tools/cts/imx8mp-gles3-tree.txt` (entries 75-82, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261129-0324-es3-9bc82915-rows76-83-1bf844e4`.

## What ran

Run 2026-11-29, 03:24-03:36 UTC (the board's clock): rows 76-83 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=75-82`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-9bc82915` (bytes, sha256, file below `$IMX8MP_OUT`):

```
16443024 1bf844e4793f0f5b7ec46cc3dae0f46c2f2e4dcd8b37d635e1add39d7a3522eb x2/es3-9bc82915/zephyr/zephyr.bin
41869288 d0e6c7e2a0763e06b7dac6f2bee2ad6c6c87a83e727169d262ff8e05d92657e3 x2/es3-9bc82915/zephyr/zephyr.elf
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
board.sh x2 e75 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,0008001c,00000004 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e76 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,00080020,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e77 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,0006001e,00000004 back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e78 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,000a001e,00000000 back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 e79 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,00080020,00000000 back_after=38s (kexec-dev: a development run, never a row)
board.sh x2 e80 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b091e,555555aa,05555ff5 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e81 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0920,55555555,55555555 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e82 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0918,55555555,00005555 back_after=36s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e75 | 0 | done | absent | 41s | - | 0 | 40 | 28 | 8 | 4 | 0 | - |
| e76 | 0 | done | absent | 40s | - | 0 | 40 | 32 | 8 | 0 | 0 | - |
| e77 | 0 | done | absent | 34s | - | 0 | 40 | 30 | 6 | 4 | 0 | - |
| e78 | 0 | done | absent | 39s | - | 0 | 40 | 30 | 10 | 0 | 0 | - |
| e79 | 0 | done | absent | 38s | - | 0 | 40 | 32 | 8 | 0 | 0 | - |
| e80 | 0 | done | absent | 36s | - | 0 | 30 | 22 | 4 | 4 | 0 | 0 |
| e81 | 0 | done | absent | 36s | - | 0 | 32 | 32 | 0 | 0 | 0 | 0 |
| e82 | 0 | done | absent | 36s | - | 0 | 24 | 24 | 0 | 0 | 0 | 0 |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e75: none named
- e76: none named
- e77: none named
- e78: none named
- e79: none named
- e80: none named
- e81: none named
- e82: none named

## Console

not captured, recoveries not observed: `BOARD_UART` was unset, so `tools/board.sh` kept no console
for these boots and GPU recoveries were not observable (`resets=absent` is `board.sh`'s, it does
not count them on this board). The zero-recovery proof of the recipe is missing for every row; this is
reported, not claimed.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.

## Session notes (measured on the Armadillo-X2)

- Run 2026-11-29, 03:24-03:36 UTC (the board's clock), `TREE_ROWS=75-82 NAMES=0`, `X2_PING=ssh X2_KEEP_KEY=1`; the first
  jump 03:24, `=== e82 rc=0` at 03:35:37. Eight rows, each `rc=0 verdict=done boot_verdict=complete resets=absent`,
  `back_after` 34-41 s. The persisted `authorized_keys` was put back after the run (sha256 checked by the wrapper).
- 286 cases began: 230 Pass, 44 Fail, 12 NotSupported, 0 other, 0 without a result. e80-e82 are `DEQP_CASES` records
  (the per-case two-bit table): e81 and e82 passed every case.
- `NAMES=0`: no name pages were run, so the failing names are not in `results.tsv`; `DEQP_CASELIST` was left at its
  default (gles2 + gles3 mustpass lists), which only matters for CRC name resolution in pass 2.
- The image was built on a lent host (stage 1 and image rebuilt for this item); its sha256 differs from the
  `rows14-16` image's because the libraries carry the stage 1 path, as the recipe's stage 1 section explains.
  `kexec_zephyr` was built with the Zephyr SDK's aarch64-zephyr-elf gcc (no Linux cross compiler on that host).
