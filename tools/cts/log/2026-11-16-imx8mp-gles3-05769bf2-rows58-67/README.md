<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-05769bf2, rows 58-67 (entries 57-66)

commit 05769bf2c24a00a8c69c608c2310c0edab3f807c

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-08, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-11-16-imx8mp-gles3-05769bf2-rows58-67`, rows 58-67 of `tools/cts/imx8mp-gles3-tree.txt` (entries 57-66, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261208-0317-es3-05769bf2-rows58-67-464ea9ed`.

## What ran

Run 2026-12-08, 03:17-03:27 UTC (the board's clock): rows 58-67 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=57-66`), one boot per entry.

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
`records/x2/<YYYYMMDD-HHMM>-es3-05769bf2-rows58-67-<image sha8>`):

```
TREE_ROWS=57-66 TREE_IMAGE=$IMX8MP_OUT/x2/es3-05769bf2/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST [BOARD_UART=$BOARD_UART] \
  tools/cts/imx8mp-gles3-board.sh tree $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh tally $REC
```

`BOARD_HOST` and `BOARD_UART` are named, never their values.

How the rows were split (the recipe's run advice for this slice: entry 57 alone, then 58-66 in small
groups, because a WDOG1 end stops a chain): `TREE_ROWS=57`, `58`, `59-61`, `62-64`, `65-66`, each with
`NAMES=0 X2_PING=ssh X2_KEEP_KEY=1` and one record directory. No row failed a case, so no name pages
(pass 2) were needed.

No row ended in a WDOG1 reset: every row is `verdict=done`, `boot_verdict=complete`, Linux back on ssh
33-70 s after the jump (a watchdog end would come back after about 640 s). The 3d entries 58-66 took
33-41 s from jump to ssh each, not the 440-500 s the planner assumed from the AM62P rate for entry 59.

**e59 ran twice; the row is its second run.** An unintended `TREE_ROWS=58-60` (an operator error) was
started after e58 and stopped by hand at 03:19:59 UTC, just as it jumped into e59 (e58 it skipped, its
run directory was finished). The image ran on: Linux was back on ssh by 03:20:45 UTC, and LPGPR1..3, read
by hand with `snvs_lpgpr`, held `594b0850,00000048,00000000`; the console printed `deqp: done: 72 passed,
0 failed, 0 not supported, 0 warnings, complete=1` and `deqp: summary: 72 cases begun, 72 with a result,
0 without`. `board.sh` printed no verdict line for it (it was stopped), so its run directory was set aside
(`records/x2/20261208-0317-es3-05769bf2-rows58-67-464ea9ed.interrupted/`, with a note) and e59 was run
again through `board.sh` in `TREE_ROWS=59-61`. The second run's record is the same word for word. This is
a rerun of a run that lost its verdict line, not a rerun for a better result.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e57 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b087c,000000d2,0000000c back_after=70s (kexec-dev: a development run, never a row)
board.sh x2 e58 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0912,55555555,00000005 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e59 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0850,00000048,00000000 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e60 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0912,55555555,00000005 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e61 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0912,55555555,00000005 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e62 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0912,55555555,00000005 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e63 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0912,55555555,00000005 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e64 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0912,fffff555,0000000f back_after=33s (kexec-dev: a development run, never a row)
board.sh x2 e65 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0912,55555555,00000005 back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e66 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b090c,00555555,00000000 back_after=34s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e57 | 0 | done | absent | 70s | - | 0 | 222 | 210 | 0 | 12 | 0 | - |
| e58 | 0 | done | absent | 36s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e59 | 0 | done | absent | 41s | - | 0 | 72 | 72 | 0 | 0 | 0 | - |
| e60 | 0 | done | absent | 36s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e61 | 0 | done | absent | 37s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e62 | 0 | done | absent | 41s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e63 | 0 | done | absent | 40s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e64 | 0 | done | absent | 33s | - | 0 | 18 | 6 | 0 | 12 | 0 | 0 |
| e65 | 0 | done | absent | 34s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e66 | 0 | done | absent | 34s | - | 0 | 12 | 12 | 0 | 0 | 0 | 0 |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e57: none named
- e58: none named
- e59: none named
- e60: none named
- e61: none named
- e62: none named
- e63: none named
- e64: none named
- e65: none named
- e66: none named

## Console

Partly read, not captured into the records. `BOARD_UART` was unset (the X2 console is a TCP bridge,
not a local character device), so `tools/board.sh` kept no console file. The session read UART2
through the farm's console connection while the rows ran, and the console delivered text (the
Zephyr banner, `deqp: selector N`, per-case `deqp: <Status>` lines):

- e57: `deqp: done: 210 passed, 0 failed, 12 not supported, 0 warnings, complete=1`, `deqp: summary:
  222 cases begun, 222 with a result, 0 without`. No `gc_render` recovery line between its selector
  line and its summary.
- e58: `deqp: done: 18 passed, 0 failed, 0 not supported, 0 warnings, complete=1`, `deqp: summary: 18
  cases begun, 18 with a result, 0 without`. No `gc_render` recovery line between its selector line
  and its summary.
- e59 (the interrupted first run, above): `deqp: done: 72 passed, 0 failed, ...` and `deqp: summary:
  72 cases begun, 72 with a result, 0 without`. Not searched for recovery lines.
- e59 (the row) to e66: not read. The console connection's buffer was reset before they were read.
  GPU recoveries were not observed for these rows. That is reported here, not claimed as 0
  (`resets=absent` is `board.sh`'s word, and it does not count recoveries on this board).

The NotSupported cases (e57 12, e64 12) are not named. The record carries counts only, and no row
failed, so there were no name pages. This is why `slice.txt` says `result=none`: the slice names no
case, and an empty not-pass list would read as "every case passed".

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.
