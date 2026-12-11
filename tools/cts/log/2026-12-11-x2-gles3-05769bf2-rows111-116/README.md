<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-05769bf2, rows 111-116 (entries 110-115)

commit 05769bf2c24a00a8c69c608c2310c0edab3f807c

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-11, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-11-x2-gles3-05769bf2-rows111-116`, rows 111-116 of `tools/cts/imx8mp-gles3-tree.txt` (entries 110-115, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261211-2212-es3-05769bf2-rows111-116-851891a6`.

## What ran

Run 2026-12-11, 22:13-22:20 UTC (the board's clock): rows 111-116 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=110-115`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-05769bf2` (bytes, sha256, file below `$IMX8MP_OUT`):

```
16593552 851891a6c1eb9666e3c8358a4a1ab1449a0219a6b4ff5146e43fa0fb86aca503 x2/es3-05769bf2/zephyr/zephyr.bin
43921624 c2f71b09afe50e6ac677c8eae2900229495175f515dea186b805eafd1964ee72 x2/es3-05769bf2/zephyr/zephyr.elf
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
`records/x2/<YYYYMMDD-HHMM>-es3-05769bf2-rows111-116-<image sha8>`):

```
TREE_ROWS=110-115 TREE_IMAGE=$IMX8MP_OUT/x2/es3-05769bf2/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST [BOARD_UART=$BOARD_UART] \
  tools/cts/imx8mp-gles3-board.sh tree $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh tally $REC
```

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e110 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08e0,00000000,00000090 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e111 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08e0,00000000,00000090 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e112 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08e0,00000000,00000090 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e113 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08e0,00000000,00000090 back_after=32s (kexec-dev: a development run, never a row)
board.sh x2 e114 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08e0,00000090,00000000 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e115 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08e0,00000090,00000000 back_after=47s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e110 | 0 | done | absent | 37s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e111 | 0 | done | absent | 36s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e112 | 0 | done | absent | 36s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e113 | 0 | done | absent | 32s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e114 | 0 | done | absent | 55s | - | 0 | 144 | 144 | 0 | 0 | 0 | - |
| e115 | 0 | done | absent | 47s | - | 0 | 144 | 144 | 0 | 0 | 0 | - |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e110: none named
- e111: none named
- e112: none named
- e113: none named
- e114: none named
- e115: none named

## Console

Read through the console resource (UART2 on the X2's CP2102N, the farm's serial bridge, read only:
nothing was typed), not saved by `tools/board.sh` (`BOARD_UART` unset), so no capture file is in this
slice. The bridge buffered all six boots (about 485 KB, from the e110 jump to Linux back after e115).
A search of that whole buffer for the recovery and stop lines `imx8mp-console-scan.py` counts
(`recovering the GPU (`, `recover: GPU reset and re-initialised`, `fence N: wait abandoned`,
`fence N: nothing retired`, `fence N did not complete`, `GC7000 stall dump`, `the reset did not take`,
`re-init failed`), for `gc_wdog_arm: FAILED` and the watchdog's `feeding bound ... over`, and for a
`deqp: summary` with cases without a result found none: no GPU recovery and no watchdog stop. The e110 boot was read in
full: `sample: build tree=05769bf2c table=6c5b8a70`, `NotSupported (ASTC not supported)` for every
case, `deqp: done: 0 passed, 0 failed, 144 not supported, 0 warnings, complete=1`, `deqp: summary: 144
cases begun, 144 with a result, 0 without`, `I: sample done (0): resetting the SoC`, then U-Boot's
`reset cause: watchdog` (the image's own reset, not an expiry). The other boots were not read line by
line; their results are the records above.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.
