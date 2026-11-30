<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-9bc82915, rows 118-122 (entries 117-121)

commit 9bc82915e06367b46e3a62b644dbf2bb659d72ad

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-11-30, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-11-imx8mp-gles3-9bc82915-rows118-122`, rows 118-122 of `tools/cts/imx8mp-gles3-tree.txt` (entries 117-121, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261130-1552-es3-9bc82915-rows118-122-e031170f`.

## What ran

Run 2026-11-30, 16:08-17:12 UTC (the board's clock): rows 118-122 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=117-121`), one boot per entry.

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
`records/x2/<YYYYMMDD-HHMM>-es3-9bc82915-rows118-122-<image sha8>`):

```
TREE_ROWS=117-121 TREE_IMAGE=$IMX8MP_OUT/x2/es3-9bc82915/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST [BOARD_UART=$BOARD_UART] \
  tools/cts/imx8mp-gles3-board.sh tree $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh tally $REC
```

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e117 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b083a,001b00a2,00000000 back_after=171s (kexec-dev: a development run, never a row)
board.sh x2 e118 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b083a,001b00a2,00000000 back_after=169s (kexec-dev: a development run, never a row)
board.sh x2 e119 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b083a,000000bd,00000000 back_after=54s (kexec-dev: a development run, never a row)
board.sh x2 e120 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08be,000000ff,00000000 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e121 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0838,0011002b,00000000 back_after=101s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e117 | 0 | done | absent | 171s | - | 7 | 189 | 162 | 27 | 0 | 0 | - |
| e118 | 0 | done | absent | 169s | - | 7 | 189 | 162 | 27 | 0 | 0 | - |
| e119 | 0 | done | absent | 54s | - | 0 | 189 | 189 | 0 | 0 | 0 | - |
| e120 | 0 | done | absent | 55s | - | 0 | 255 | 255 | 0 | 0 | 0 | - |
| e121 | 0 | done | absent | 101s | - | 5 | 60 | 43 | 17 | 0 | 0 | - |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e117: 27 failing: dEQP-GLES3.functional.transform_feedback.array.interleaved.points.highp_mat4; dEQP-GLES3.functional.transform_feedback.array.interleaved.points.highp_mat4x2; dEQP-GLES3.functional.transform_feedback.array.interleaved.points.highp_mat4x3; dEQP-GLES3.functional.transform_feedback.array.interleaved.points.lowp_mat4; dEQP-GLES3.functional.transform_feedback.array.interleaved.points.lowp_mat4x2; dEQP-GLES3.functional.transform_feedback.array.interleaved.points.lowp_mat4x3; dEQP-GLES3.functional.transform_feedback.array.interleaved.points.mediump_mat4; dEQP-GLES3.functional.transform_feedback.array.interleaved.points.mediump_mat4x2; dEQP-GLES3.functional.transform_feedback.array.interleaved.points.mediump_mat4x3; dEQP-GLES3.functional.transform_feedback.array.interleaved.triangles.highp_mat3; dEQP-GLES3.functional.transform_feedback.array.interleaved.triangles.highp_mat3x2; dEQP-GLES3.functional.transform_feedback.array.interleaved.triangles.highp_mat3x4; dEQP-GLES3.functional.transform_feedback.array.interleaved.triangles.highp_mat4; dEQP-GLES3.functional.transform_feedback.array.interleaved.triangles.highp_mat4x2; dEQP-GLES3.functional.transform_feedback.array.interleaved.triangles.highp_mat4x3; dEQP-GLES3.functional.transform_feedback.array.interleaved.triangles.lowp_mat3; dEQP-GLES3.functional.transform_feedback.array.interleaved.triangles.lowp_mat3x2; dEQP-GLES3.functional.transform_feedback.array.interleaved.triangles.lowp_mat3x4; dEQP-GLES3.functional.transform_feedback.array.interleaved.triangles.lowp_mat4; dEQP-GLES3.functional.transform_feedback.array.interleaved.triangles.lowp_mat4x2; dEQP-GLES3.functional.transform_feedback.array.interleaved.triangles.lowp_mat4x3; dEQP-GLES3.functional.transform_feedback.array.interleaved.triangles.mediump_mat3; dEQP-GLES3.functional.transform_feedback.array.interleaved.triangles.mediump_mat3x2; dEQP-GLES3.functional.transform_feedback.array.interleaved.triangles.mediump_mat3x4; dEQP-GLES3.functional.transform_feedback.array.interleaved.triangles.mediump_mat4; dEQP-GLES3.functional.transform_feedback.array.interleaved.triangles.mediump_mat4x2; dEQP-GLES3.functional.transform_feedback.array.interleaved.triangles.mediump_mat4x3
- e118: 27 failing: dEQP-GLES3.functional.transform_feedback.array.separate.points.highp_mat4; dEQP-GLES3.functional.transform_feedback.array.separate.points.highp_mat4x2; dEQP-GLES3.functional.transform_feedback.array.separate.points.highp_mat4x3; dEQP-GLES3.functional.transform_feedback.array.separate.points.lowp_mat4; dEQP-GLES3.functional.transform_feedback.array.separate.points.lowp_mat4x2; dEQP-GLES3.functional.transform_feedback.array.separate.points.lowp_mat4x3; dEQP-GLES3.functional.transform_feedback.array.separate.points.mediump_mat4; dEQP-GLES3.functional.transform_feedback.array.separate.points.mediump_mat4x2; dEQP-GLES3.functional.transform_feedback.array.separate.points.mediump_mat4x3; dEQP-GLES3.functional.transform_feedback.array.separate.triangles.highp_mat3; dEQP-GLES3.functional.transform_feedback.array.separate.triangles.highp_mat3x2; dEQP-GLES3.functional.transform_feedback.array.separate.triangles.highp_mat3x4; dEQP-GLES3.functional.transform_feedback.array.separate.triangles.highp_mat4; dEQP-GLES3.functional.transform_feedback.array.separate.triangles.highp_mat4x2; dEQP-GLES3.functional.transform_feedback.array.separate.triangles.highp_mat4x3; dEQP-GLES3.functional.transform_feedback.array.separate.triangles.lowp_mat3; dEQP-GLES3.functional.transform_feedback.array.separate.triangles.lowp_mat3x2; dEQP-GLES3.functional.transform_feedback.array.separate.triangles.lowp_mat3x4; dEQP-GLES3.functional.transform_feedback.array.separate.triangles.lowp_mat4; dEQP-GLES3.functional.transform_feedback.array.separate.triangles.lowp_mat4x2; dEQP-GLES3.functional.transform_feedback.array.separate.triangles.lowp_mat4x3; dEQP-GLES3.functional.transform_feedback.array.separate.triangles.mediump_mat3; dEQP-GLES3.functional.transform_feedback.array.separate.triangles.mediump_mat3x2; dEQP-GLES3.functional.transform_feedback.array.separate.triangles.mediump_mat3x4; dEQP-GLES3.functional.transform_feedback.array.separate.triangles.mediump_mat4; dEQP-GLES3.functional.transform_feedback.array.separate.triangles.mediump_mat4x2; dEQP-GLES3.functional.transform_feedback.array.separate.triangles.mediump_mat4x3
- e119: none named
- e120: none named
- e121: 17 failing: dEQP-GLES3.functional.transform_feedback.random_full_array_capture.interleaved.lines.2; dEQP-GLES3.functional.transform_feedback.random_full_array_capture.interleaved.lines.4; dEQP-GLES3.functional.transform_feedback.random_full_array_capture.interleaved.lines.9; dEQP-GLES3.functional.transform_feedback.random_full_array_capture.interleaved.points.1; dEQP-GLES3.functional.transform_feedback.random_full_array_capture.interleaved.points.3; dEQP-GLES3.functional.transform_feedback.random_full_array_capture.interleaved.points.5; dEQP-GLES3.functional.transform_feedback.random_full_array_capture.interleaved.triangles.1; dEQP-GLES3.functional.transform_feedback.random_full_array_capture.interleaved.triangles.5; dEQP-GLES3.functional.transform_feedback.random_full_array_capture.interleaved.triangles.7; dEQP-GLES3.functional.transform_feedback.random_full_array_capture.interleaved.triangles.8; dEQP-GLES3.functional.transform_feedback.random_full_array_capture.interleaved.triangles.9; dEQP-GLES3.functional.transform_feedback.random_full_array_capture.separate.points.7; dEQP-GLES3.functional.transform_feedback.random_full_array_capture.separate.points.9; dEQP-GLES3.functional.transform_feedback.random_full_array_capture.separate.triangles.5; dEQP-GLES3.functional.transform_feedback.random_full_array_capture.separate.triangles.7; dEQP-GLES3.functional.transform_feedback.random_full_array_capture.separate.triangles.8; dEQP-GLES3.functional.transform_feedback.random_full_array_capture.separate.triangles.9

## Session notes

Measured on the Armadillo-X2, 2026-11-30: pass 1 (`NAMES=0`) 16:08 to 16:19 UTC, pass 2 (the name
pages, `NAMES` unset) 16:19 to 17:11 UTC. Every `board.sh x2` line of both passes was `rc=0
verdict=done boot_verdict=complete resets=absent`: 5 rows and 19 pages, no rc 5, no second jump.
Row times (`back_after`, jump to ssh): e117 171 s, e118 169 s, e119 54 s, e120 55 s, e121 101 s; the five
rows took 11 min of wall time with staging and reads, a page 2-3 min.
Knobs: `X2_PING=ssh X2_KEEP_KEY=1`; `DEQP_CASELIST` = the 48,306 `TEST:` names of the dEQP-GLES3 case list
of a `DEQP_TARGET=null` build of VK-GL-CTS 93bca01 (`--deqp-runmode=txt-caselist`, the prefix stripped), so
the failing names resolve against the full list; every one resolved, no `crc:` entry. The image was rebuilt
for this session in a worktree of the campaign commit; its bytes differ from the `rows14-16` image (sha256
above): the merge check asks for one commit, not one image. The loader and the record tool were built from
the integration tip. Pass 2 ran because every row with fails had at most 27 of them.

Result: 71 cases failed (e117 27, e118 27, e121 17), not only the two `gc-xfb-varying-packing` cases the
host prediction named. e117 and e118 (array interleaved and separate): the `points` `mat4`, `mat4x2` and
`mat4x3` cases and the `triangles` `mat3`, `mat3x2`, `mat3x4`, `mat4`, `mat4x2` and `mat4x3` cases of
every precision. e121: random_full_array_capture cases of both buffer modes. e119 and e120 pass entirely.

## Console

not captured, recoveries not observed: `BOARD_UART` was unset, so `tools/board.sh` kept no console
for these boots and GPU recoveries were not observable (`resets=absent` is `board.sh`'s, it does
not count them on this board). The zero-recovery proof of the recipe is missing for every row; this is
reported, not claimed.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.
