<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-05769bf2, rows 123-128 (entries 122-127)

commit 05769bf2c24a00a8c69c608c2310c0edab3f807c

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-12, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-12-x2-gles3-05769bf2-rows123-128`, rows 123-128 of `tools/cts/imx8mp-gles3-tree.txt` (entries 122-127, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261212-0906-es3-05769bf2-rows123-128-464ea9ed`.

## What ran

Run 2026-12-12, 09:07-09:15 UTC (the board's clock): rows 123-128 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=122-127`), one boot per entry.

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
`records/x2/<YYYYMMDD-HHMM>-es3-05769bf2-rows123-128-<image sha8>`):

```
export IMX8MP_BOARD=x2 TREE_IMAGE=$IMX8MP_OUT/x2/es3-05769bf2/zephyr/zephyr.bin \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1
TREE_ROWS=122-127 NAMES=0 tools/cts/imx8mp-gles3-board.sh tree $REC     # pass 1: the rows
DEQP_CASELIST=<dEQP-GLES3 case list> IMX8MP_BOARD=x2 BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt \
  tools/cts/imx8mp-gles3-board.sh tally $REC
```

`BOARD_HOST` is named, never its value. `BOARD_UART` was unset (the console lease is the bridge's only client, so
`board.sh` cannot open it); the console was read through the console resource instead ("Console" below).
`DEQP_CASELIST` was the `TEST:` lines (prefix removed) of a `DEQP_TARGET=null` build of VK-GL-CTS `93bca01`
(48,306 names).

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e122 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0820,000001b0,00000000 back_after=51s (kexec-dev: a development run, never a row)
board.sh x2 e123 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b084a,00000145,00000000 back_after=59s (kexec-dev: a development run, never a row)
board.sh x2 e124 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0854,0000024a,00000000 back_after=53s (kexec-dev: a development run, never a row)
board.sh x2 e125 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0896,0000016b,00000000 back_after=44s (kexec-dev: a development run, never a row)
board.sh x2 e126 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08f6,0000019b,00000000 back_after=51s (kexec-dev: a development run, never a row)
board.sh x2 e127 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08a0,000000f0,00000000 back_after=101s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e122 | 0 | done | absent | 51s | - | 0 | 432 | 432 | 0 | 0 | 0 | - |
| e123 | 0 | done | absent | 59s | - | 0 | 325 | 325 | 0 | 0 | 0 | - |
| e124 | 0 | done | absent | 53s | - | 0 | 586 | 586 | 0 | 0 | 0 | - |
| e125 | 0 | done | absent | 44s | - | 0 | 363 | 363 | 0 | 0 | 0 | - |
| e126 | 0 | done | absent | 51s | - | 0 | 411 | 411 | 0 | 0 | 0 | - |
| e127 | 0 | done | absent | 101s | - | 0 | 240 | 240 | 0 | 0 | 0 | - |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e122: none named
- e123: none named
- e124: none named
- e125: none named
- e126: none named
- e127: none named

## Console

Read through the console resource (UART2 on the X2's CP2102N through the farm's serial bridge, read only: nothing
was typed). `tools/board.sh` did not save it (`BOARD_UART` unset), so this slice has no capture file and commits no
console text. The bridge buffered every boot of this session; each boot was searched while it was still in the
bridge's 1 MiB buffer, from its `deqp: selector <N>` line on, for the recovery and stop lines
`imx8mp-console-scan.py` counts (`recovering the GPU (`, `recover: GPU reset and re-initialised`, `fence N did not
complete`, `GC7000 stall dump`, `the reset did not take`, `re-init failed`), for `gc_wdog_arm: FAILED`, for the
watchdog's `feeding bound`, and for a `deqp: summary` with cases without a result.

- e122-e127: none of those lines in any of the six boots. Each boot printed `deqp: selector <N>` and its filter,
  then `deqp: done: <n> passed, 0 failed, 0 not supported, 0 warnings, complete=1`, `deqp: summary: <n> cases begun,
  <n> with a result, 0 without` (e122 432, e123 325, e124 586, e125 363, e126 411, e127 240) and the image's own
  reset at its end.
- GPU recoveries: 0 in six boots. Watchdog stops: none. Hangs: none.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.

## Session notes (plan #265 item s13)

- These were the hang/watchdog-risk entries of the table (the uniform-buffer groups), run last so a stuck board
  could not hold back the safe rows. None hung or came near the watchdog: every boot ran to `complete=1`.
- One pass (`NAMES=0`), 09:07-09:15 UTC, six boots, every one `rc=0 verdict=done`; no entry had a fail, so no name
  page ran. Nothing was refused, `not_back` or retried.
- Board time per entry (meta `started` to `ended`, the jump to ssh back included): e122 60 s, e123 67 s, e124 60 s,
  e125 53 s, e126 59 s, e127 108 s; `back_after` 51, 59, 53, 44, 51, 101 s with Linux uptime 17-22 s at the read.
  The longest image run (e127) was under 80 s of the 600 s WDOG1 window.
- Image: `es3-05769bf2`, `zephyr.bin` sha256 `464ea9ed` (built this session from a clean worktree of `05769bf2`,
  stage 1 from VK-GL-CTS `93bca01`; one of the two builds of this commit the plan's `imagesha` item accepted),
  table conf `5b7a6123`, `YAKOGL_SAMPLE_TREE=05769bf2c`. The same image ran rows 96 in the slice
  `2026-12-12-x2-gles3-05769bf2-rows96-96` in the same session.
- Totals: 2,357 cases begun, 2,357 passed, no fail, no NotSupported, no other status. `cases.tsv` therefore lists
  no case (`listed=notpass`).
