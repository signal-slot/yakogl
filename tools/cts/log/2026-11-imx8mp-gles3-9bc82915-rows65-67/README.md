<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-9bc82915, rows 65-67 (entries 64-66)

commit 9bc82915e06367b46e3a62b644dbf2bb659d72ad

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-09, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-11-imx8mp-gles3-9bc82915-rows65-67`, rows 65-67 of `tools/cts/imx8mp-gles3-tree.txt` (entries 64-66, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261209-es3-9bc82915-rows65-67-e031170f`.

## What ran

This slice is the unchanged record of that one run; it is re-landed on a current main after the first pull request failed on a gate row (`tools/mp2s_model_sim_diff_selftest.sh`, a broken pipe) that this slice does not touch.

Run 2026-12-09, 04:04-04:08 UTC (the board's clock): rows 65-67 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=64-66`), one boot per entry.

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
`records/x2/<YYYYMMDD-HHMM>-es3-9bc82915-rows65-67-<image sha8>`):

```
TREE_ROWS=64-66 TREE_IMAGE=$IMX8MP_OUT/x2/es3-9bc82915/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST [BOARD_UART=$BOARD_UART] \
  tools/cts/imx8mp-gles3-board.sh tree $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh tally $REC
```

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e64 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0912,fffff555,0000000f back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e65 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0912,55555555,00000005 back_after=31s (kexec-dev: a development run, never a row)
board.sh x2 e66 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b090c,00555555,00000000 back_after=34s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e64 | 0 | done | absent | 34s | - | 0 | 18 | 6 | 0 | 12 | 0 | 0 |
| e65 | 0 | done | absent | 31s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e66 | 0 | done | absent | 34s | - | 0 | 12 | 12 | 0 | 0 | 0 | 0 |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e64: none named
- e65: none named
- e66: none named

## Board times and hang guard

One entry per `tools/cts/imx8mp-gles3-board.sh` invocation, each under a 60-minute wall-clock limit, with an
`NAMES=0` pass 1 only (no entry has a failing case, so there is no name page to run). Jump to the board back on
ssh, from the run log's timestamps:

| entry | jump | back on ssh | jump to back | whole row (log) |
|---|---|---|---|---|
| e64 | 04:04:25 | 04:04:59 | 34 s | 04:04:19 - 04:05:40 |
| e65 | 04:06:19 | 04:06:50 | 31 s | 04:06:14 - 04:06:52 |
| e66 | 04:07:02 | 04:07:36 | 34 s | 04:06:56 - 04:07:38 |

None of the three entries hung, made no progress or came near the limit: every row ended `rc=0 verdict=done` with a
complete record, the board came back on ssh each time, and no case was excluded. The 9bc82915 sessions' risk
label for these entries (a WDOG1 end by run time alone, filtering.3d about 22 s a case) did not show on the X2:
the three entries together took under four minutes. e64 has 12 NotSupported cases (the record's bits for them
are `?`; the tally counts them as `n.s.`), and no case Fails.

The `board.sh x2 e<NN> rc=... verdict=...` lines are in `verdicts.txt` beside this README.

## Console

not captured, recoveries not observed: `BOARD_UART` was unset, so `tools/board.sh` kept no console
for these boots and GPU recoveries were not observable (`resets=absent` is `board.sh`'s, it does
not count them on this board). The zero-recovery proof of the recipe is missing for every row; this is
reported, not claimed.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.
