<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-9bc82915, rows 52-57 (entries 51-56)

commit 9bc82915e06367b46e3a62b644dbf2bb659d72ad

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-11-28, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-11-imx8mp-gles3-9bc82915-rows52-57`, rows 52-57 of `tools/cts/imx8mp-gles3-tree.txt` (entries 51-56, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261128-1729-es3-9bc82915-rows52-57-e031170f`.

## What ran

Run 2026-11-28, 17:29-17:37 UTC (the board's clock): rows 52-57 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=51-56`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-9bc82915` (bytes, sha256, file below `$IMX8MP_OUT`):

```
16443024 e031170f43cf116b0998d8c47a02212a447013d24550550ba5be3720c188bfe8 x2/es3-9bc82915/zephyr/zephyr.bin
41869288 9753efc1e99bceaf5265741f4ea5787258e4193aff6cde782951be6a60e39ab0 x2/es3-9bc82915/zephyr/zephyr.elf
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
`records/x2/<YYYYMMDD-HHMM>-es3-9bc82915-rows52-57-<image sha8>`):

```
TREE_ROWS=51-56 TREE_IMAGE=$IMX8MP_OUT/x2/es3-9bc82915/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST [BOARD_UART=$BOARD_UART] \
  tools/cts/imx8mp-gles3-board.sh tree $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh tally $REC
```

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e51 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0878,017f01dd,00000000 back_after=88s (kexec-dev: a development run, never a row)
board.sh x2 e52 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0842,001302a5,00000009 back_after=52s (kexec-dev: a development run, never a row)
board.sh x2 e53 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08cc,00000086,00000000 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e54 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08d8,00000000,0000008c back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e55 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08bc,00000000,0000007e back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e56 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0894,000000de,0000000c back_after=44s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e51 | 0 | done | absent | 88s | - | 0 | 860 | 477 | 383 | 0 | 0 | - |
| e52 | 0 | done | absent | 52s | - | 0 | 705 | 677 | 19 | 9 | 0 | - |
| e53 | 0 | done | absent | 37s | - | 0 | 134 | 134 | 0 | 0 | 0 | - |
| e54 | 0 | done | absent | 36s | - | 0 | 140 | 0 | 0 | 140 | 0 | - |
| e55 | 0 | done | absent | 36s | - | 0 | 126 | 0 | 0 | 126 | 0 | - |
| e56 | 0 | done | absent | 44s | - | 0 | 234 | 222 | 0 | 12 | 0 | - |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e51: none named
- e52: none named
- e53: none named
- e54: none named
- e55: none named
- e56: none named

## Console

not captured, recoveries not observed: `BOARD_UART` was unset, so `tools/board.sh` kept no console
for these boots and GPU recoveries were not observable (`resets=absent` is `board.sh`'s, it does
not count them on this board). The zero-recovery proof of the recipe is missing for every row; this is
reported, not claimed.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.

## Session notes (measured on the Armadillo-X2)

- **Measured on the Armadillo-X2**, which stands in for the Verdin i.MX8MP (off the farm since 2026-11-16);
  same SoC and GPU. Image: `es3-9bc82915` rebuilt from a worktree of 9bc82915 on a new machine (stage 1 at
  VK-GL-CTS 93bca01 rebuilt there too), so its sha256 (`e031170f…`) is not the one of the `rows14-16` image;
  c1 asks for one commit, not one image. The loader and record tool came from the integration tip
  (`d40203e6f`), built with the clang and `ld.bfd` fallback of the recipe.
- **Knobs:** `X2_PING=ssh` (no ICMP to the board from the runner), `X2_KEEP_KEY=1` (the farm key lives in a
  tmpfs; the persisted copy was put back after the run, sha256 checked), `DEQP_CASELIST` = the full
  dEQP-GLES3 case list (48,306 names, `dEQP-GLES3-cases.txt` of a `DEQP_TARGET=null` build of VK-GL-CTS
  93bca01, `TEST:` lines only). No `crc-resolved.tsv`: see the filters below.
- **Timeline** (board's clock, 2026-11-28, hh:mm): e51 17:29 to 17:31 (144 s from `===` to rc, `back_after`
  88 s); e52 17:31-17:32 (59 s); e53 17:32-17:33 (44 s); e54 17:33-17:34 (44 s); e55 17:34-17:35 (44 s);
  e56 17:35-17:36 (52 s). Six boots, 6 min 45 s from the first `===` to the last rc, all
  `rc=0 verdict=done boot_verdict=complete resets=absent`.
- **No pass 2 (failure names).** e51 fails 383 cases, more than 40 pages of four names (160) cover, so it
  keeps its count without names as e13-e15 did. e52 fails 19, so a pass 2 for e52 alone (`TREE_ROWS=52`, about 5 pages) would name them; it was not run
  (the recipe runs pass 2 when every row with fails is at or below 160). The failing names of both rows are
  empty here, "none named" above.
- **Counts.** 2,199 cases begun: 1,510 Pass, 402 Fail, 287 NotSupported, 0 other, 0 without a result. e54
  (140) and e55 (126) are NotSupported throughout, e56 12 NotSupported, e52 9. The case counts of each entry
  equal the entry's mustpass count (tools/cts/gles3-mustpass.txt), no shortfall.
- **Console:** not read. The console resource was leased but not opened by `board.sh` (`BOARD_UART` unset),
  nothing from it was saved, and GPU recoveries were not observed.
