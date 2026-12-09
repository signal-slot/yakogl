<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-9bc82915, rows 95-107 (entries 94-106)

commit 9bc82915e06367b46e3a62b644dbf2bb659d72ad

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-09, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-11-imx8mp-gles3-9bc82915-rows95-107`, rows 95-107 of `tools/cts/imx8mp-gles3-tree.txt` (entries 94-106, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261209-1027-es3-9bc82915-rows95-107-e031170f`.

## What ran

Run 2026-12-09, 10:27-10:48 UTC (the board's clock): rows 95-107 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=94-106`), one boot per entry.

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
`records/x2/<YYYYMMDD-HHMM>-es3-9bc82915-rows95-107-<image sha8>`):

```
TREE_ROWS=94-106 TREE_IMAGE=$IMX8MP_OUT/x2/es3-9bc82915/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST [BOARD_UART=$BOARD_UART] \
  tools/cts/imx8mp-gles3-board.sh tree $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh tally $REC
```

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e94 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08ac,00160060,00000000 back_after=61s (kexec-dev: a development run, never a row)
board.sh x2 e95 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0884,0016004c,00000000 back_after=62s (kexec-dev: a development run, never a row)
board.sh x2 e96 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08e6,00210072,00000000 back_after=70s (kexec-dev: a development run, never a row)
board.sh x2 e97 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0840,0001003f,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e98 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08c6,0017006c,00000000 back_after=47s (kexec-dev: a development run, never a row)
board.sh x2 e99 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08bc,00170067,00000000 back_after=49s (kexec-dev: a development run, never a row)
board.sh x2 e100 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08c0,00190067,00000000 back_after=59s (kexec-dev: a development run, never a row)
board.sh x2 e101 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0826,0016009d,00000000 back_after=81s (kexec-dev: a development run, never a row)
board.sh x2 e102 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08be,00170068,00000000 back_after=45s (kexec-dev: a development run, never a row)
board.sh x2 e103 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08b8,00170065,00000000 back_after=45s (kexec-dev: a development run, never a row)
board.sh x2 e104 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08ca,0067001e,00000000 back_after=44s (kexec-dev: a development run, never a row)
board.sh x2 e105 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0846,0084003f,00000000 back_after=86s (kexec-dev: a development run, never a row)
board.sh x2 e106 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08f2,001c007d,00000000 back_after=89s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e94 | 0 | done | absent | 61s | - | 0 | 118 | 96 | 22 | 0 | 0 | - |
| e95 | 0 | done | absent | 62s | - | 0 | 98 | 76 | 22 | 0 | 0 | - |
| e96 | 0 | done | absent | 70s | - | 0 | 147 | 114 | 33 | 0 | 0 | - |
| e97 | 0 | done | absent | 40s | - | 0 | 64 | 63 | 1 | 0 | 0 | - |
| e98 | 0 | done | absent | 47s | - | 0 | 131 | 108 | 23 | 0 | 0 | - |
| e99 | 0 | done | absent | 49s | - | 0 | 126 | 103 | 23 | 0 | 0 | - |
| e100 | 0 | done | absent | 59s | - | 0 | 128 | 103 | 25 | 0 | 0 | - |
| e101 | 0 | done | absent | 81s | - | 0 | 179 | 157 | 22 | 0 | 0 | - |
| e102 | 0 | done | absent | 45s | - | 0 | 127 | 104 | 23 | 0 | 0 | - |
| e103 | 0 | done | absent | 45s | - | 0 | 124 | 101 | 23 | 0 | 0 | - |
| e104 | 0 | done | absent | 44s | - | 0 | 133 | 30 | 103 | 0 | 0 | - |
| e105 | 0 | done | absent | 86s | - | 0 | 195 | 63 | 132 | 0 | 0 | - |
| e106 | 0 | done | absent | 89s | - | 0 | 153 | 125 | 28 | 0 | 0 | - |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e94: none named
- e95: none named
- e96: none named
- e97: none named
- e98: none named
- e99: none named
- e100: none named
- e101: none named
- e102: none named
- e103: none named
- e104: none named
- e105: none named
- e106: none named

## Console

not captured, recoveries not observed: `BOARD_UART` was unset, so `tools/board.sh` kept no console
for these boots and GPU recoveries were not observable (`resets=absent` is `board.sh`'s, it does
not count them on this board). The zero-recovery proof of the recipe is missing for every row; this is
reported, not claimed.

## Session notes

- **Board.** The Armadillo-X2 stands in for the Verdin iMX8M Plus, which has been off the farm since 2026-11-16
  (owner's rule of 2026-11-27). The image is the campaign commit's, built for `armadillo_x2/mimx8ml8/a53`
  (`IMX8MP_BOARD=x2`, `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`) from a clean worktree of `9bc82915`; the runner and the
  loader `kexec_zephyr` and `snvs_lpgpr` come from the tip. Runner knobs: `X2_PING=ssh`, `X2_KEEP_KEY=1`,
  `TREE_ROWS=94-106 NAMES=0`.
- **Times.** Pass 1 took from 10:27 to 10:48 UTC (20 min 4 s); per entry, `=== eNN` to `=== eNN rc=0`: e94 4 min 8 s
  (it includes the first staging), e95 1 min 12 s, e96 1 min 21 s, e97 50 s, e98 57 s, e99 59 s, e100 1 min 9 s, e101 1 min 43 s,
  e102 1 min 3 s, e103 1 min 8 s, e104 1 min 6 s, e105 1 min 42 s, e106 1 min 50 s. Every entry ended with the image's own
  reset: no watchdog end, no rc 5, no entry near `board.sh`'s 1500 s bound. `basic_teximage3d` (e95) did not hang.
- **No pass 2 (failure names).** Pass 1 ran with `NAMES=0`; the failing names are not in `results.tsv`. Entries with
  at most 160 fails could be named by pass 2 (a page names four cases, 40 pages at most); this slice's session
  did not run it.
- **Case list.** `DEQP_CASELIST` held the full dEQP-GLES3 case list: 48,306 names, `dEQP-GLES3-cases.txt` of a
  `DEQP_TARGET=null` build of VK-GL-CTS 93bca01.
- **Begun beyond the mustpass.** Six entries began cases outside `tools/cts/gles3-mustpass.txt` (their filters
  select them): e95 29 above its 69 mustpass cases (all 69 have a result), e98 1, e100 7, e101 42, e105 47, e106 18.
  `imx8mp-gles3-merge.py --check` reports them as `info` and counts them outside the mustpass totals.
- **What the counts say.** 1,723 cases begun, 1,243 Pass, 480 Fail, 0 NotSupported, 0 other, 0 without a result.
  The two entries that mostly fail are e104 (`texture.swizzle`, `texture.units.2_units`: 103 of 133) and e105 (`units.4_units`,
  `8_units`, `all_units`, ...: 132 of 195).

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.
