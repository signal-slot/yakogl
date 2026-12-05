<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-9bc82915, rows 62-64 (entries 61-63)

commit 9bc82915e06367b46e3a62b644dbf2bb659d72ad

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-04, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-11-imx8mp-gles3-9bc82915-rows62-64`, rows 62-64 of `tools/cts/imx8mp-gles3-tree.txt` (entries 61-63, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261204-0421-es3-9bc82915-rows62-64-e031170f`.

## What ran

Run 2026-12-04, 04:21-04:26 UTC (the board's clock): rows 62-64 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=61-63`), one boot per entry.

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
`records/x2/<YYYYMMDD-HHMM>-es3-9bc82915-rows62-64-<image sha8>`):

```
TREE_ROWS=61-63 TREE_IMAGE=$IMX8MP_OUT/x2/es3-9bc82915/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST [BOARD_UART=$BOARD_UART] \
  tools/cts/imx8mp-gles3-board.sh tree $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh tally $REC
```

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e61 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0912,55555555,00000005 back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 e62 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0912,55555555,00000005 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e63 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0912,55555555,00000005 back_after=34s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e61 | 0 | done | absent | 39s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e62 | 0 | done | absent | 40s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e63 | 0 | done | absent | 34s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e61: none named
- e62: none named
- e63: none named

## Console

not captured, recoveries not observed: `BOARD_UART` was unset, so `tools/board.sh` kept no console
for these boots and GPU recoveries were not observable (`resets=absent` is `board.sh`'s, it does
not count them on this board). The zero-recovery proof of the recipe is missing for every row; this is
reported, not claimed.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.

## Session notes

Entries 61-63 (rows 62-64) were run as three separate `board.sh x2` invocations, one entry each, under
`timeout 3600` (the hang-guarded form of item s62a, which replaces the 29-hour s62 over entries 61-66).
Every entry begins 18 dEQP-GLES3 `texture.filtering.3d.formats` cases (e61 `r11f_*`, `rgb10_*`, `rgb565_*`; e62 `rgb5_*`,
`rgb9_*`, `rgba16f_*`; e63 `rgba4_*`, `rgba8_*`), and the whole slice is 54 cases (e62's mustpass holds 17 of its 18: the filter selects one case beyond the mustpass list, and it passed too).

Board times (jump to ssh, `back_after`): e61 39 s, e62 40 s, e63 34 s; wall time per entry, from the log:
e61 04:21:13 to 04:23:59, e62 04:24:23 to 04:25:19, e63 04:25:19 to 04:26:11 UTC, about 5 minutes for the slice.

Hang notes: **no entry hung.** No entry came near the 10-minute no-progress rule or the 60-minute limit, the
board came back on ssh after every jump (`boot_verdict=complete`), so no console reset, reboot or partial
record was needed and no case is excluded. Every entry ended by the image's own reset with its three-word
record (`record:DEQP_CASES`): 18 begun, 18 pass, 0 fail, 0 no-result. The 3D-texture filtering formats of
entries 61-63 therefore did not cause the hang of the superseded s62; it lay in entries 64-66 (s62b) or in
the session itself. The console was read over the X2 console bridge during the runs and delivered no text
(`BOARD_UART` stays unset, the record is the result); recoveries were not observed.

Image: built from a worktree of `9bc82915` with `IMX8MP_BOARD=x2` (stage 1 and image on this host, 4 min 15 s and
1 min 31 s). The full dEQP-GLES3 case list (`DEQP_CASELIST`) was not put in place: no case of this slice failed, so no
CRC name had to be resolved and `results.tsv` needs no `crc-resolved.tsv`. Pages (`NAMES`) were not run.

Records (gitignored, redacted): `records/x2/20261204-0421-es3-9bc82915-rows62-64-e031170f`.
