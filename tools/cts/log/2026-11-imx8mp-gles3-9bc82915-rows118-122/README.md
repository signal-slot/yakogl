<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-9bc82915, rows 118-122 (entries 117-121)

commit 9bc82915e06367b46e3a62b644dbf2bb659d72ad

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-10, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-11-imx8mp-gles3-9bc82915-rows118-122`, rows 118-122 of `tools/cts/imx8mp-gles3-tree.txt` (entries 117-121, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261210-0720-es3-9bc82915-rows118-122-e031170f`.

## What ran

Run 2026-12-10, 07:21-08:23 UTC (the board's clock): rows 118-122 of `tools/cts/imx8mp-gles3-tree.txt`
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
board.sh x2 e117 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b083a,001b00a2,00000000 back_after=170s (kexec-dev: a development run, never a row)
board.sh x2 e118 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b083a,001b00a2,00000000 back_after=163s (kexec-dev: a development run, never a row)
board.sh x2 e119 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b083a,000000bd,00000000 back_after=53s (kexec-dev: a development run, never a row)
board.sh x2 e120 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08be,000000ff,00000000 back_after=59s (kexec-dev: a development run, never a row)
board.sh x2 e121 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0838,0011002b,00000000 back_after=99s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e117 | 0 | done | absent | 170s | - | 7 | 189 | 162 | 27 | 0 | 0 | - |
| e118 | 0 | done | absent | 163s | - | 7 | 189 | 162 | 27 | 0 | 0 | - |
| e119 | 0 | done | absent | 53s | - | 0 | 189 | 189 | 0 | 0 | 0 | - |
| e120 | 0 | done | absent | 59s | - | 0 | 255 | 255 | 0 | 0 | 0 | - |
| e121 | 0 | done | absent | 99s | - | 5 | 60 | 43 | 17 | 0 | 0 | - |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e117: 27 failing: dEQP-GLES3.functional.transform_feedback.array.interleaved.points.highp_mat4; dEQP-GLES3.functional.transform_feedback.array.interleaved.points.highp_mat4x2; dEQP-GLES3.functional.transform_feedback.array.interleaved.points.highp_mat4x3; dEQP-GLES3.functional.transform_feedback.array.interleaved.points.lowp_mat4; dEQP-GLES3.functional.transform_feedback.array.interleaved.points.lowp_mat4x2; dEQP-GLES3.functional.transform_feedback.array.interleaved.points.lowp_mat4x3; dEQP-GLES3.functional.transform_feedback.array.interleaved.points.mediump_mat4; dEQP-GLES3.functional.transform_feedback.array.interleaved.points.mediump_mat4x2; dEQP-GLES3.functional.transform_feedback.array.interleaved.points.mediump_mat4x3; dEQP-GLES3.functional.transform_feedback.array.interleaved.triangles.highp_mat3; dEQP-GLES3.functional.transform_feedback.array.interleaved.triangles.highp_mat3x2; dEQP-GLES3.functional.transform_feedback.array.interleaved.triangles.highp_mat3x4; dEQP-GLES3.functional.transform_feedback.array.interleaved.triangles.highp_mat4; dEQP-GLES3.functional.transform_feedback.array.interleaved.triangles.highp_mat4x2; dEQP-GLES3.functional.transform_feedback.array.interleaved.triangles.highp_mat4x3; dEQP-GLES3.functional.transform_feedback.array.interleaved.triangles.lowp_mat3; dEQP-GLES3.functional.transform_feedback.array.interleaved.triangles.lowp_mat3x2; dEQP-GLES3.functional.transform_feedback.array.interleaved.triangles.lowp_mat3x4; dEQP-GLES3.functional.transform_feedback.array.interleaved.triangles.lowp_mat4; dEQP-GLES3.functional.transform_feedback.array.interleaved.triangles.lowp_mat4x2; dEQP-GLES3.functional.transform_feedback.array.interleaved.triangles.lowp_mat4x3; dEQP-GLES3.functional.transform_feedback.array.interleaved.triangles.mediump_mat3; dEQP-GLES3.functional.transform_feedback.array.interleaved.triangles.mediump_mat3x2; dEQP-GLES3.functional.transform_feedback.array.interleaved.triangles.mediump_mat3x4; dEQP-GLES3.functional.transform_feedback.array.interleaved.triangles.mediump_mat4; dEQP-GLES3.functional.transform_feedback.array.interleaved.triangles.mediump_mat4x2; dEQP-GLES3.functional.transform_feedback.array.interleaved.triangles.mediump_mat4x3
- e118: 27 failing: dEQP-GLES3.functional.transform_feedback.array.separate.points.highp_mat4; dEQP-GLES3.functional.transform_feedback.array.separate.points.highp_mat4x2; dEQP-GLES3.functional.transform_feedback.array.separate.points.highp_mat4x3; dEQP-GLES3.functional.transform_feedback.array.separate.points.lowp_mat4; dEQP-GLES3.functional.transform_feedback.array.separate.points.lowp_mat4x2; dEQP-GLES3.functional.transform_feedback.array.separate.points.lowp_mat4x3; dEQP-GLES3.functional.transform_feedback.array.separate.points.mediump_mat4; dEQP-GLES3.functional.transform_feedback.array.separate.points.mediump_mat4x2; dEQP-GLES3.functional.transform_feedback.array.separate.points.mediump_mat4x3; dEQP-GLES3.functional.transform_feedback.array.separate.triangles.highp_mat3; dEQP-GLES3.functional.transform_feedback.array.separate.triangles.highp_mat3x2; dEQP-GLES3.functional.transform_feedback.array.separate.triangles.highp_mat3x4; dEQP-GLES3.functional.transform_feedback.array.separate.triangles.highp_mat4; dEQP-GLES3.functional.transform_feedback.array.separate.triangles.highp_mat4x2; dEQP-GLES3.functional.transform_feedback.array.separate.triangles.highp_mat4x3; dEQP-GLES3.functional.transform_feedback.array.separate.triangles.lowp_mat3; dEQP-GLES3.functional.transform_feedback.array.separate.triangles.lowp_mat3x2; dEQP-GLES3.functional.transform_feedback.array.separate.triangles.lowp_mat3x4; dEQP-GLES3.functional.transform_feedback.array.separate.triangles.lowp_mat4; dEQP-GLES3.functional.transform_feedback.array.separate.triangles.lowp_mat4x2; dEQP-GLES3.functional.transform_feedback.array.separate.triangles.lowp_mat4x3; dEQP-GLES3.functional.transform_feedback.array.separate.triangles.mediump_mat3; dEQP-GLES3.functional.transform_feedback.array.separate.triangles.mediump_mat3x2; dEQP-GLES3.functional.transform_feedback.array.separate.triangles.mediump_mat3x4; dEQP-GLES3.functional.transform_feedback.array.separate.triangles.mediump_mat4; dEQP-GLES3.functional.transform_feedback.array.separate.triangles.mediump_mat4x2; dEQP-GLES3.functional.transform_feedback.array.separate.triangles.mediump_mat4x3
- e119: none named
- e120: none named
- e121: 17 failing: dEQP-GLES3.functional.transform_feedback.random_full_array_capture.interleaved.lines.2; dEQP-GLES3.functional.transform_feedback.random_full_array_capture.interleaved.lines.4; dEQP-GLES3.functional.transform_feedback.random_full_array_capture.interleaved.lines.9; dEQP-GLES3.functional.transform_feedback.random_full_array_capture.interleaved.points.1; dEQP-GLES3.functional.transform_feedback.random_full_array_capture.interleaved.points.3; dEQP-GLES3.functional.transform_feedback.random_full_array_capture.interleaved.points.5; dEQP-GLES3.functional.transform_feedback.random_full_array_capture.interleaved.triangles.1; dEQP-GLES3.functional.transform_feedback.random_full_array_capture.interleaved.triangles.5; dEQP-GLES3.functional.transform_feedback.random_full_array_capture.interleaved.triangles.7; dEQP-GLES3.functional.transform_feedback.random_full_array_capture.interleaved.triangles.8; dEQP-GLES3.functional.transform_feedback.random_full_array_capture.interleaved.triangles.9; dEQP-GLES3.functional.transform_feedback.random_full_array_capture.separate.points.7; dEQP-GLES3.functional.transform_feedback.random_full_array_capture.separate.points.9; dEQP-GLES3.functional.transform_feedback.random_full_array_capture.separate.triangles.5; dEQP-GLES3.functional.transform_feedback.random_full_array_capture.separate.triangles.7; dEQP-GLES3.functional.transform_feedback.random_full_array_capture.separate.triangles.8; dEQP-GLES3.functional.transform_feedback.random_full_array_capture.separate.triangles.9

## Console

not captured, recoveries not observed: `BOARD_UART` was unset, so `tools/board.sh` kept no console
for these boots and GPU recoveries were not observable (`resets=absent` is `board.sh`'s, it does
not count them on this board). The zero-recovery proof of the recipe is missing for every row; this is
reported, not claimed.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.

## Notes of the session

- **Image.** Built for this session from a worktree of 9bc82915 with `IMX8MP_BOARD=x2` (stage 1 and stage 2 on
  a fresh host); `zephyr.bin` is byte for byte the image of the other 9bc82915 X2 slices (sha256 e031170f...). Its
  `zephyr.elf` differs from theirs, because the libraries carry the absolute path of the stage 1 directory.
- **Pass 1** (`NAMES=0`) ran 07:21-07:31 UTC, five entries, every one `verdict=done`, `resets=absent`. **Pass 2**
  (the name pages, `NAMES` unset) ran 07:32-08:23 UTC: e117 7 pages, e118 7 pages, e121 5 pages, each at most 160
  names, all `rc=0`. The board came back after every jump, and the persisted key file was put back as it was.
- **Case list.** `DEQP_CASELIST` was the 48,306 plain names of the `TEST:` lines of `dEQP-GLES3-cases.txt` of a
  `DEQP_TARGET=null` build of VK-GL-CTS 93bca01 (`--deqp-runmode=txt-caselist`), without the `TEST: ` prefix; the
  failing names resolved, none stayed `crc:xxxx`. The pass-1 tally before the pass 2 ran without it and gave the same
  counts.
- **Against the prediction.** Only two of the 71 failing cases are the ones the cause map names
  (`gc-xfb-varying-packing`, e121: `random_full_array_capture.interleaved.points.3` and
  `random_full_array_capture.separate.triangles.8`). The other 69 are not mapped: 54 of `array.interleaved` and
  `array.separate` (e117, e118: `mat3`/`mat3x2`/`mat3x4` and `mat4`/`mat4x2`/`mat4x3` at every precision, `triangles`,
  and the `mat4` family at `points`) and 15 more of `random_full_array_capture` (e121). e119 (`basic_types.interleaved`)
  and e120 (`basic_types.separate`, `interpolation`, `point_size`, `position`) pass whole.
- **Console.** Not captured (see above).
