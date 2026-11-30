<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-9bc82915, rows 84-94 (entries 83-93)

commit 9bc82915e06367b46e3a62b644dbf2bb659d72ad

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-11-30, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-11-imx8mp-gles3-9bc82915-rows84-94`, rows 84-94 of `tools/cts/imx8mp-gles3-tree.txt` (entries 83-93, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261130-1335-es3-9bc82915-rows84-94-e031170f`.

## What ran

Run 2026-11-30, 13:35-14:03 UTC (the board's clock): rows 84-94 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=83-93`), one boot per entry.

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
`records/x2/<YYYYMMDD-HHMM>-es3-9bc82915-rows84-94-<image sha8>`):

```
TREE_ROWS=83-93 TREE_IMAGE=$IMX8MP_OUT/x2/es3-9bc82915/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST [BOARD_UART=$BOARD_UART] \
  tools/cts/imx8mp-gles3-board.sh tree $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh tally $REC
```

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e83 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08c0,000c0074,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e84 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08a0,00200042,000e0000 back_after=63s (kexec-dev: a development run, never a row)
board.sh x2 e85 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0850,00480000,00000000 back_after=38s (kexec-dev: a development run, never a row)
board.sh x2 e86 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0850,00480000,00000000 back_after=33s (kexec-dev: a development run, never a row)
board.sh x2 e87 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0850,00480000,00000000 back_after=38s (kexec-dev: a development run, never a row)
board.sh x2 e88 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0850,00480000,00000000 back_after=32s (kexec-dev: a development run, never a row)
board.sh x2 e89 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0850,00480000,00000000 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e90 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0850,00480000,00000000 back_after=33s (kexec-dev: a development run, never a row)
board.sh x2 e91 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0918,55555555,00005555 back_after=42s (kexec-dev: a development run, never a row)
board.sh x2 e92 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0918,55555555,00005555 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e93 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0920,55555555,55555555 back_after=40s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e83 | 0 | done | absent | 40s | - | 0 | 128 | 116 | 12 | 0 | 0 | - |
| e84 | 0 | done | absent | 63s | - | 0 | 112 | 66 | 32 | 0 | 14 | - |
| e85 | 0 | done | absent | 38s | - | 0 | 72 | 0 | 72 | 0 | 0 | - |
| e86 | 0 | done | absent | 33s | - | 0 | 72 | 0 | 72 | 0 | 0 | - |
| e87 | 0 | done | absent | 38s | - | 0 | 72 | 0 | 72 | 0 | 0 | - |
| e88 | 0 | done | absent | 32s | - | 0 | 72 | 0 | 72 | 0 | 0 | - |
| e89 | 0 | done | absent | 37s | - | 0 | 72 | 0 | 72 | 0 | 0 | - |
| e90 | 0 | done | absent | 33s | - | 0 | 72 | 0 | 72 | 0 | 0 | - |
| e91 | 0 | done | absent | 42s | - | 0 | 24 | 24 | 0 | 0 | 0 | 0 |
| e92 | 0 | done | absent | 40s | - | 0 | 24 | 24 | 0 | 0 | 0 | 0 |
| e93 | 0 | done | absent | 40s | - | 0 | 32 | 32 | 0 | 0 | 0 | 0 |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e83: none named
- e84: none named
- e85: none named
- e86: none named
- e87: none named
- e88: none named
- e89: none named
- e90: none named
- e91: none named
- e92: none named
- e93: none named

## Console

not captured, recoveries not observed: `BOARD_UART` was unset, so `tools/board.sh` kept no console
for these boots and GPU recoveries were not observable (`resets=absent` is `board.sh`'s, it does
not count them on this board). The zero-recovery proof of the recipe is missing for every row; this is
reported, not claimed.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.

## Session notes

- One session, entries 83-93 in one `tree` pass with `NAMES=0` (counts only, no name pages: seven rows have
  72 fails, above what four-name pages can cover in a useful time), `X2_PING=ssh X2_KEEP_KEY=1`, window
  13:35-14:03 UTC (`=== e83` 13:35:52, `=== e93 rc=0` 14:02:22, 26 min 30 s of wall time against the planner's
  5,100 s). Every row `rc=0 verdict=done boot_verdict=complete resets=absent`; `back_after` 32-63 s.
- The image was rebuilt on a fresh task machine from a worktree of `9bc82915` (stage 1 gles3, then
  `imx8mp-deqp-build.sh es3-9bc82915`); its sha256 starts `e031170f`, not the `e6ea1c2b` of the `rows14-16`
  image, so the build is not byte-reproducible across machines. Source tree and table are the same
  commit; the image carries `gc_wdog_arm: armed`.
- The tally ran with `DEQP_CASELIST` set to the full dEQP-GLES3 case list of a `DEQP_TARGET=null` build of
  VK-GL-CTS 93bca01 (50,676 names in this build; the `rows14-16` README counted 48,306). Pages were not run, so no
  CRC was resolved to a name.
- Totals: 752 begun, 262 pass, 476 fail, 14 other, 0 without a result. e84 (`mipmap.2d`) has the 14 other.
  e85-e90 (`mipmap.3d`/`cube` and the `shadow` entries) fail every case (72 of 72).
