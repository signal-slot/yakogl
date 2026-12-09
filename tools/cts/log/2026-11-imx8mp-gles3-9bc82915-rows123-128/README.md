<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-9bc82915, rows 123-128 (entries 122-127)

commit 9bc82915e06367b46e3a62b644dbf2bb659d72ad

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-11-29, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-11-imx8mp-gles3-9bc82915-rows123-128`, rows 123-128 of `tools/cts/imx8mp-gles3-tree.txt` (entries 122-127, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261129-2252-es3-9bc82915-rows123-128-e031170f`.

## What ran

Run 2026-11-29, 22:52-23:01 UTC (the board's clock): rows 123-128 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=122-127`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-9bc82915` (bytes, sha256, file below `$IMX8MP_OUT`):

```
16443024 e031170f43cf116b0998d8c47a02212a447013d24550550ba5be3720c188bfe8 x2/es3-9bc82915/zephyr/zephyr.bin
41869288 fbab1c0a5572058c52387be8cededdd2f7b4011d061f3dffe71a3bfb44082d26 x2/es3-9bc82915/zephyr/zephyr.elf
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
`records/x2/<YYYYMMDD-HHMM>-es3-9bc82915-rows123-128-<image sha8>`):

```
TREE_ROWS=122-127 TREE_IMAGE=$IMX8MP_OUT/x2/es3-9bc82915/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST [BOARD_UART=$BOARD_UART] \
  tools/cts/imx8mp-gles3-board.sh tree $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh tally $REC
```

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e122 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0820,000001b0,00000000 back_after=46s (kexec-dev: a development run, never a row)
board.sh x2 e123 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b084a,00000145,00000000 back_after=56s (kexec-dev: a development run, never a row)
board.sh x2 e124 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0854,0000024a,00000000 back_after=49s (kexec-dev: a development run, never a row)
board.sh x2 e125 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0896,0000016b,00000000 back_after=44s (kexec-dev: a development run, never a row)
board.sh x2 e126 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08f6,0000019b,00000000 back_after=52s (kexec-dev: a development run, never a row)
board.sh x2 e127 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08a0,000000f0,00000000 back_after=85s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e122 | 0 | done | absent | 46s | - | 0 | 432 | 432 | 0 | 0 | 0 | - |
| e123 | 0 | done | absent | 56s | - | 0 | 325 | 325 | 0 | 0 | 0 | - |
| e124 | 0 | done | absent | 49s | - | 0 | 586 | 586 | 0 | 0 | 0 | - |
| e125 | 0 | done | absent | 44s | - | 0 | 363 | 363 | 0 | 0 | 0 | - |
| e126 | 0 | done | absent | 52s | - | 0 | 411 | 411 | 0 | 0 | 0 | - |
| e127 | 0 | done | absent | 85s | - | 0 | 240 | 240 | 0 | 0 | 0 | - |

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

not captured, recoveries not observed: `BOARD_UART` was unset, so `tools/board.sh` kept no console
for these boots and GPU recoveries were not observable (`resets=absent` is `board.sh`'s, it does
not count them on this board). The console lease of the task buffered 0 bytes over the session (the
bridge's one client was the lease, which was opened after the rows ran). The zero-recovery proof of the
recipe is missing for every row; this is reported, not claimed.

## Session notes

- **Board.** The Armadillo-X2 stands in for the Verdin iMX8M Plus (off the farm since 2026-11-16, owner's rule
  of 2026-11-27). Measured on the Armadillo-X2. The image is a rebuild of the campaign commit's table image
  (`IMX8MP_BOARD=x2`, from a clean worktree of `9bc82915`, stage 1 rebuilt on the session's machine, so its
  `zephyr.bin` differs in bytes from `rows14-16`'s `c7bda171` by the stage 1 path; the two stage 1 libraries
  have the same sha256 as the Verdin's). Runner and loader from the integration tip (`d40203e6`). The image
  reported `YAKOGL_SAMPLE_TREE=9bc82915`, `YAKOGL_SAMPLE_TABLE=6c5b8a70`, footprint 227,909,632 bytes.
- **Order.** Entry 126 ran first on its own (`TREE_ROWS=126`, 22:52, the recipe's cheapest first check: the four former
  `single_nested_struct_array` link refusals), then `TREE_ROWS=122-125,127` in table order. Entry 127 (240 cases, the
  `row_major`/`column_major` read-lane check) ran last of the five and had the longest boot (85 s). All six rows
  `rc=0 verdict=done boot_verdict=complete resets=absent`; no watchdog end, no `not_back`.
- **Runner knobs:** `X2_PING=ssh`, `X2_KEEP_KEY=1`, `NAMES=0`. The wrapper persisted the live
  `authorized_keys` before each of the two `board.sh` calls and put the persisted copy back (sha256 `38dab798...`
  unchanged) after each.
- **Timeline** (`=== eNNN` lines of the session log, board clock 2026-11-29): e126 22:52:55 to 22:54:38, e122 to 22:55:43,
  e123 to 22:56:56, e124 to 22:58:04, e125 to 22:59:07, e127 to 23:00:50. The six rows took 7 min 55 s with staging
  (22:52:55 to 23:00:50), 44-85 s each from the jump to ssh; the planner's 1,178 s estimate for them was high.
- **No pass 2.** No row has a Fail, so there are no failure names to read and no pages were run.
- **Case list.** The tally ran with `DEQP_CASELIST` set to the full dEQP-GLES3 case list: 48,306 names
  (`TEST:` lines of `dEQP-GLES3-cases.txt` of a `DEQP_TARGET=null` build of VK-GL-CTS 93bca01). Entry 123
  (`ubo.random.*`) began 325 cases against 323 in `tools/cts/gles3-mustpass.txt`: the two beyond the mustpass are
  `dEQP-GLES3.functional.ubo.random.all_per_block_buffers.35` and `...random.nested_structs_arrays.9`; both
  Passed. The slice holds 2,357 begun cases, 2 more than the 2,355 mustpass cases of the six entries.
  `results.tsv` has no failing names, so no `crc-resolved.tsv` is needed.
- **What the counts say.** 2,357 begun, 2,357 Pass, 0 Fail, 0 NotSupported, 0 other, 0 without a result. The
  recipe's host prediction (nearly all Pass if the constant-offset `load` of `block_read` works on the silicon)
  holds: all six ubo entries pass in full, including the `packed`/`shared` scalars of 124-125, the
  `row_major`/`column_major` cases of 127 and the four former link refusals of 126. No hang.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.
