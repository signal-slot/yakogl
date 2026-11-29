<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-9bc82915, rows 58-61 (entries 57-60)

commit 9bc82915e06367b46e3a62b644dbf2bb659d72ad

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-11-29, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-11-imx8mp-gles3-9bc82915-rows58-61`, rows 58-61 of `tools/cts/imx8mp-gles3-tree.txt` (entries 57-60, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261129-1524-es3-9bc82915-rows58-61-e031170f`.

## What ran

Run 2026-11-29, 15:29-15:50 UTC (the board's clock): rows 58-61 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=57-60`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-9bc82915` (bytes, sha256, file below `$IMX8MP_OUT`):

```
16443024 e031170f43cf116b0998d8c47a02212a447013d24550550ba5be3720c188bfe8 x2/es3-9bc82915/zephyr/zephyr.bin
41869288 47513f7ffd301d99663a74a9992e771e2fd3c8cc82cf4f6a6b18aebbfc4629c9 x2/es3-9bc82915/zephyr/zephyr.elf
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
`records/x2/<YYYYMMDD-HHMM>-es3-9bc82915-rows58-61-<image sha8>`):

```
TREE_ROWS=57-60 TREE_IMAGE=$IMX8MP_OUT/x2/es3-9bc82915/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST [BOARD_UART=$BOARD_UART] \
  tools/cts/imx8mp-gles3-board.sh tree $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh tally $REC
```

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e57 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b087c,000000d2,0000000c back_after=69s (kexec-dev: a development run, never a row)
board.sh x2 e58 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0912,a69a9a69,00000009 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e59 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0850,00300018,00000000 back_after=47s (kexec-dev: a development run, never a row)
board.sh x2 e60 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0912,9a6a69a6,00000006 back_after=36s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e57 | 0 | done | absent | 69s | - | 0 | 222 | 210 | 0 | 12 | 0 | - |
| e58 | 0 | done | absent | 40s | - | 3 | 18 | 6 | 12 | 0 | 0 | 0 |
| e59 | 0 | done | absent | 47s | - | 12 | 72 | 24 | 48 | 0 | 0 | - |
| e60 | 0 | done | absent | 36s | - | 3 | 18 | 6 | 12 | 0 | 0 | 0 |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e57: none named
- e58: 12 failing: dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_linear_clamp_clamp_mirror; dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_linear_clamp_clamp_repeat; dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_linear_clamp_mirror_mirror; dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_linear_clamp_mirror_repeat; dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_linear_clamp_repeat_mirror; dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_linear_clamp_repeat_repeat; dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_linear_mirror_clamp_clamp; dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_linear_mirror_clamp_repeat; dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_linear_mirror_mirror_clamp; dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_linear_mirror_mirror_repeat; dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_linear_mirror_repeat_clamp; dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_linear_mirror_repeat_repeat
- e59: 48 failing: dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_linear_repeat_clamp_clamp; dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_linear_repeat_clamp_mirror; dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_linear_repeat_mirror_clamp; dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_linear_repeat_mirror_mirror; dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_linear_repeat_repeat_clamp; dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_linear_repeat_repeat_mirror; dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_nearest_clamp_clamp_mirror; dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_nearest_clamp_clamp_repeat; dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_nearest_clamp_mirror_mirror; dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_nearest_clamp_mirror_repeat; dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_nearest_clamp_repeat_mirror; dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_nearest_clamp_repeat_repeat; dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_nearest_mirror_clamp_clamp; dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_nearest_mirror_clamp_repeat; dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_nearest_mirror_mirror_clamp; dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_nearest_mirror_mirror_repeat; dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_nearest_mirror_repeat_clamp; dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_nearest_mirror_repeat_repeat; dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_nearest_repeat_clamp_clamp; dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_nearest_repeat_clamp_mirror; dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_nearest_repeat_mirror_clamp; dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_nearest_repeat_mirror_mirror; dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_nearest_repeat_repeat_clamp; dEQP-GLES3.functional.texture.filtering.3d.combinations.linear_nearest_repeat_repeat_mirror; dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_linear_clamp_clamp_mirror; dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_linear_clamp_clamp_repeat; dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_linear_clamp_mirror_mirror; dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_linear_clamp_mirror_repeat; dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_linear_clamp_repeat_mirror; dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_linear_clamp_repeat_repeat; dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_linear_mirror_clamp_clamp; dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_linear_mirror_clamp_repeat; dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_linear_mirror_mirror_clamp; dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_linear_mirror_mirror_repeat; dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_linear_mirror_repeat_clamp; dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_linear_mirror_repeat_repeat; dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_linear_repeat_clamp_clamp; dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_linear_repeat_clamp_mirror; dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_linear_repeat_mirror_clamp; dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_linear_repeat_mirror_mirror; dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_linear_repeat_repeat_clamp; dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_linear_repeat_repeat_mirror; dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_nearest_clamp_clamp_mirror; dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_nearest_clamp_clamp_repeat; dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_nearest_clamp_mirror_mirror; dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_nearest_clamp_mirror_repeat; dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_nearest_clamp_repeat_mirror; dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_nearest_clamp_repeat_repeat
- e60: 12 failing: dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_nearest_mirror_clamp_clamp; dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_nearest_mirror_clamp_repeat; dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_nearest_mirror_mirror_clamp; dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_nearest_mirror_mirror_repeat; dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_nearest_mirror_repeat_clamp; dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_nearest_mirror_repeat_repeat; dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_nearest_repeat_clamp_clamp; dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_nearest_repeat_clamp_mirror; dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_nearest_repeat_mirror_clamp; dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_nearest_repeat_mirror_mirror; dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_nearest_repeat_repeat_clamp; dEQP-GLES3.functional.texture.filtering.3d.combinations.nearest_nearest_repeat_repeat_mirror

## Console

not captured, recoveries not observed: `BOARD_UART` was unset, so `tools/board.sh` kept no console
for these boots and GPU recoveries were not observable (`resets=absent` is `board.sh`'s, it does
not count them on this board). The zero-recovery proof of the recipe is missing for every row; this is
reported, not claimed.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.

## Session notes (measured on the Armadillo-X2)

- **Wall time.** Pass 1 (the four rows, `NAMES=0`): 15h29m16s to 15h33m36s UTC, 4 min 20 s. Pass 2 (the name pages, 18 pages
  of four names for e58, e59 and e60; e57 has no fail to name): 15h34m05s to 15h50m06s, about 16 min. The whole session,
  from the first jump to the last page, took 21 min. Every jump ended `rc=0 verdict=done boot_verdict=complete
  resets=absent`; no row and no page ended in a watchdog, a refusal or `not_back`, and no case was excluded.
- **Per row, jump to ssh (`back_after`):** e57 69 s, e58 40 s, e59 47 s, e60 36 s; pages 34-56 s. The row wall times
  (`=== eNN` to `=== eNN rc=0`) are 109 s (e57), 47 s, 54 s and 44 s. **Entry 59 was not slow.** The recipe's run
  advice expected about 440-500 s of the 600 s WDOG1 window for it (an AM62P-derived rate of 22-25 s a case); the
  board began 72 cases and finished them in 54 s. The risk of a time overrun there did not materialise.
- **Entry 57 (`texture.filtering.2d_array`) did not hang** (as the recipe predicted: no case was excluded): 222 begun,
  210 Pass, 12 NotSupported, 0 Fail.
- **Entries 58-60 (`texture.filtering.3d.combinations`):** begun 18, 72 and 18; Pass 6, 24 and 6, Fail 12, 48 and 12;
  every Fail case is named (all 72 are in `results.tsv`). The Fail cases are those of the combinations
  that wrap or mirror an axis against a clamp or a repeat; the cause is for the triage item.
- **Case counts.** The filters begin more cases than the entries hold in `tools/cts/gles3-mustpass.txt` (e57 begins
  222 and the mustpass has 134 of them): the runner counts every case its filter matches. `merge.py` warns on the
  shortfall direction only.
- **Case list.** The tally ran with `DEQP_CASELIST` set to the full dEQP-GLES3 case list: the 48,306 `TEST:` names of
  `dEQP-GLES3-cases.txt` of a `DEQP_TARGET=null` build of VK-GL-CTS 93bca01.
- **Knobs.** `X2_PING=ssh X2_KEEP_KEY=1` (the host reaches the board only through an ssh forward). The loader and the
  record tool were built from the integration tip with clang and the Zephyr SDK's `aarch64-zephyr-elf-ld.bfd`. The
  stage 1 and the image were built on the session's host from the `9bc82915` worktree: the image's sha256 above
  differs from the `rows14-16` image's because the stage 1 directory path differs (the recipe's note on the
  libraries' `__FILE__` strings). The two stage 1 libraries have the same sha256 as the recipe's.
- **Console.** The console resource's bridge was not opened by this session (`BOARD_UART` unset), so nothing was
  scanned; the record is the result.
