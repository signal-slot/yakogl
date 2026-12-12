<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-05769bf2, rows 117-122 (entries 116-121): entries 116, 119 and 120 recorded

commit 05769bf2c24a00a8c69c608c2310c0edab3f807c

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-12, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-12-x2-gles3-05769bf2-rows117-122`, rows 117-122 of `tools/cts/imx8mp-gles3-tree.txt` (entries 116-121, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

**Recorded here: entries 116, 119 and 120 only.** All six entries ran and came back (`rc=0 verdict=done`), but the
console showed GPU recoveries in entries 117, 118 and 121. `board.sh` printed `resets=absent` for them only because it kept
no console. They are not 0-reset rows, so this slice does not record them ("Entries not recorded" below).

Records (gitignored): `records/x2/20261212-0044-es3-05769bf2-rows117-122-851891a6` (all six runs) and
`records/x2/20261212-0044-es3-05769bf2-rows117-122-851891a6-clean` (the three recorded runs, tallied alone).

## What ran

Run 2026-12-12, 00:44-00:54 UTC (the host's clock): rows 117-122 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=116-121`), one boot per entry.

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
`records/x2/<YYYYMMDD-HHMM>-es3-05769bf2-rows117-122-<image sha8>`):

```
TREE_ROWS=116-121 NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-05769bf2/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 \
  tools/cts/imx8mp-gles3-board.sh tree $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh tally $REC
```

`BOARD_HOST` is named, never its value. `BOARD_UART` was unset; the console was read through the console resource.

## Verdict lines

Verbatim from `tools/board.sh x2`, the recorded entries (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e116 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08e0,00000090,00000000 back_after=52s (kexec-dev: a development run, never a row)
board.sh x2 e119 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b083a,000000bd,00000000 back_after=49s (kexec-dev: a development run, never a row)
board.sh x2 e120 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08be,000000ff,00000000 back_after=50s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | console recoveries | back_after | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e116 | 0 | done | absent | 0 | 52s | 0 | 144 | 144 | 0 | 0 | 0 | - |
| e119 | 0 | done | absent | 0 | 49s | 0 | 189 | 189 | 0 | 0 | 0 | - |
| e120 | 0 | done | absent | 0 | 50s | 0 | 255 | 255 | 0 | 0 | 0 | - |

Board time per entry (meta `started` to `ended`, the jump to ssh back included): e116 58 s, e119 56 s, e120 56 s.

## Not-pass list

- e116: none (144 of 144 pass)
- e119: none (189 of 189 pass)
- e120: none (255 of 255 pass)

## Console

Read through the console resource (UART2 on the X2's CP2102N through the farm's serial bridge, read only: nothing
was typed). `tools/board.sh` did not save it (`BOARD_UART` unset), so this slice has no capture file. The bridge
buffered all six boots (674 KB, from the e116 jump to Linux back after e121, untruncated). I searched it for the recovery and stop
lines `imx8mp-console-scan.py` counts (`recovering the GPU (`, `recover: GPU reset and re-initialised`, `fence N
did not complete`, `GC7000 stall dump`, `the reset did not take`, `re-init failed`), for `gc_wdog_arm: FAILED`, for the
watchdog's `feeding bound`, and for a `deqp: summary` with cases without a result:

- e116, e119, e120: none of those lines. Each boot printed `deqp: selector <N>` and its table filter, then
  `deqp: done: ... complete=1` and `deqp: summary: <n> cases begun, <n> with a result, 0 without` (e116 144 passed,
  e119 189, e120 255).
- e117, e118, e121: GPU recoveries (below). No watchdog stop in any boot: every boot ended with `complete=1` and the
  image's own reset.

## Entries not recorded (GPU recoveries on the console)

These three ran and came back, and their records are complete, but each boot had fence timeouts. The driver reset
and re-initialised the GPU each time (`E: fence N did not complete in 2000 ms`, `GC7000 stall dump: fence timeout`
with the front end idle in its WAIT loop and `NOTHING PENDING`, then `recover: GPU reset and re-initialised (reset
N)`). The case running at the time ended `Fail (Result comparison failed)`. `board.sh` printed `resets=absent`
because it had no console. With `BOARD_UART` it would have counted the recoveries, and the row would have been
`done_with_resets`.

| entry | filter | rc | verdict (board.sh) | record | back_after | board time | begun | pass | fail | GPU recoveries (console) |
|---|---|---|---|---|---|---|---|---|---|---|
| e117 | `transform_feedback.array.interleaved.*` | 0 | done | 594b083a,001200ab,00000000 | 110s | 1 min 56 s | 189 | 171 | 18 | 27 |
| e118 | `transform_feedback.array.separate.*` | 0 | done | 594b083a,001200ab,00000000 | 103s | 1 min 50 s | 189 | 171 | 18 | 27 |
| e121 | `transform_feedback.random_full_array_capture.*` | 0 | done | 594b0838,000e002e,00000000 | 89s | 1 min 36 s | 60 | 46 | 14 | 23 |

The failing cases seen on the console are `triangles` cases of matrix types: in e117 `array.interleaved.triangles.`
highp_mat3, highp_mat3x2, highp_mat3x4, ..., mediump_mat4x2, mediump_mat4x3, and in e118 the same names under
`array.separate.triangles.`. In e121, `random_full_array_capture.separate.triangles.9` and others fail after a
recovery, and some cases end `Fail (Compile failed: '' at es3fTransformFeedbackTests.cpp:1043)`. This slice does not
name the fails completely. A rerun of these three entries with the console saved names them all, and counts the
recoveries in the verdict line.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` are the tally of
the three recorded runs alone.
