<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-05769bf2, rows 68-75 (entries 67-74)

commit 05769bf2c24a00a8c69c608c2310c0edab3f807c

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-08, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-08-x2-gles3-05769bf2-rows68-75`, rows 68-75 of `tools/cts/imx8mp-gles3-tree.txt` (entries 67-74, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/imx8mp/20261208-1758-es3-05769bf2-rows68-75-851891a6`.

## What ran

Run 2026-12-08, 17:58-18:16 UTC (the board's clock): rows 68-75 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=67-74`), one boot per entry.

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
`records/imx8mp/<YYYYMMDD-HHMM>-es3-05769bf2-rows68-75-<image sha8>`):

```
TREE_ROWS=67-74 TREE_IMAGE=$IMX8MP_OUT/x2/es3-05769bf2/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST [BOARD_UART=$BOARD_UART] \
  tools/cts/imx8mp-gles3-board.sh tree $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh tally $REC
```

`BOARD_HOST` and `BOARD_UART` are named, never their values.

How the rows were run: the image was built in a worktree of the campaign commit (stage 1 and the table
image), the loader and `snvs_lpgpr` from the checkout at `0d777e56d` (as the recipe says). Three calls,
each with `X2_PING=ssh X2_KEEP_KEY=1` and the one record directory: (1) `TREE_ROWS=67 NAMES=0`; (2)
`TREE_ROWS=68-74 NAMES=0`; (3) `TREE_ROWS=70-71,73-74` with names, which reused each row's finished run
(`finished run ..., skipped`) and ran only the name pages: e70 1 page, e71 3, e73 1, e74 3 (32-40 s each,
every one `verdict=done`; all lines in `verdicts.txt`). `DEQP_CASELIST` was unset; every page CRC resolved
against the mustpass (no `crc:` left). After each call the persisted `authorized_keys` was put back as it
was (sha256 checked by the wrapper).

**e67 is left at counts.** It has 171 fails, more than the 160 names that the 40 pages `board.sh` reads
can hold, and each page is a full rerun of the entry (149 s from jump to ssh), so naming it would have
cost about 100 min of board time for an incomplete list. The recipe treats e25, e26 and e29 the same way
("Failing names"). Its 171 fails and 12 NotSupported cases, and e72's 4 NotSupported cases, are counted
in `results.tsv` and `rows.md` but are not named, so they are not in `cases.tsv`. `cases.tsv`
(`listed=notpass`, written by `tools/cts/slices.py cases`) holds the 28 named fails of e70, e71, e73 and
e74. A reader of `cases.tsv` alone must not take e67's cases as passed: the counts are in `results.tsv`.
e67 begins 230 cases, more than its 124 mustpass cases, because its filter
`dEQP-GLES3.functional.texture.filtering.cube.*` also selects cases outside the mustpass.

No row hung, aborted or ended in a WDOG1 reset, and no case was refused by the loader: every row and page
is `rc=0 verdict=done boot_verdict=complete`, Linux back on ssh 32-40 s after the jump (e67 149 s; a
watchdog end would come back after about 640 s).

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e67 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b088c,00ab002f,0000000c back_after=149s (kexec-dev: a development run, never a row)
board.sh x2 e68 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0914,55555555,00000055 back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e69 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,00000028,00000000 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e70 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,00020026,00000000 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e71 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,000c001c,00000000 back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e72 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,00000024,00000004 back_after=32s (kexec-dev: a development run, never a row)
board.sh x2 e73 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,00040024,00000000 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e74 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,000a001e,00000000 back_after=35s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e67 | 0 | done | absent | 149s | - | 0 | 230 | 47 | 171 | 12 | 0 | - |
| e68 | 0 | done | absent | 34s | - | 0 | 20 | 20 | 0 | 0 | 0 | 0 |
| e69 | 0 | done | absent | 35s | - | 0 | 40 | 40 | 0 | 0 | 0 | - |
| e70 | 0 | done | absent | 35s | - | 1 | 40 | 38 | 2 | 0 | 0 | - |
| e71 | 0 | done | absent | 34s | - | 3 | 40 | 28 | 12 | 0 | 0 | - |
| e72 | 0 | done | absent | 32s | - | 0 | 40 | 36 | 0 | 4 | 0 | - |
| e73 | 0 | done | absent | 35s | - | 1 | 40 | 36 | 4 | 0 | 0 | - |
| e74 | 0 | done | absent | 35s | - | 3 | 40 | 30 | 10 | 0 | 0 | - |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e67: none named
- e68: none named
- e69: none named
- e70: 2 failing: dEQP-GLES3.functional.texture.format.sized.2d.rg32f_npot; dEQP-GLES3.functional.texture.format.sized.2d.rg32f_pot
- e71: 12 failing: dEQP-GLES3.functional.texture.format.sized.2d.rgb32f_npot; dEQP-GLES3.functional.texture.format.sized.2d.rgb32f_pot; dEQP-GLES3.functional.texture.format.sized.2d.rgb32i_npot; dEQP-GLES3.functional.texture.format.sized.2d.rgb32i_pot; dEQP-GLES3.functional.texture.format.sized.2d.rgb32ui_npot; dEQP-GLES3.functional.texture.format.sized.2d.rgb32ui_pot; dEQP-GLES3.functional.texture.format.sized.2d.rgba32f_npot; dEQP-GLES3.functional.texture.format.sized.2d.rgba32f_pot; dEQP-GLES3.functional.texture.format.sized.2d.rgba32i_npot; dEQP-GLES3.functional.texture.format.sized.2d.rgba32i_pot; dEQP-GLES3.functional.texture.format.sized.2d.rgba32ui_npot; dEQP-GLES3.functional.texture.format.sized.2d.rgba32ui_pot
- e72: none named
- e73: 4 failing: dEQP-GLES3.functional.texture.format.sized.2d_array.rg32f_npot; dEQP-GLES3.functional.texture.format.sized.2d_array.rg32f_pot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgb32f_npot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgb32f_pot
- e74: 10 failing: dEQP-GLES3.functional.texture.format.sized.2d_array.rgb32i_npot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgb32i_pot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgb32ui_npot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgb32ui_pot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgba32f_npot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgba32f_pot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgba32i_npot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgba32i_pot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgba32ui_npot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgba32ui_pot

## Console

Partly read, not captured into the records. `BOARD_UART` was unset (the X2 console is a TCP bridge,
not a local character device), so `tools/board.sh` kept no console file. The session read UART2
through the farm's console connection. It delivered text: the crash-route jump, the Zephyr banner
(`sample: build tree=05769bf2c table=6c5b8a70`, `*** Booting Zephyr OS build af17c0c8aa2a ***`),
`deqp: selector 67`, `deqp: case filter 'dEQP-GLES3.functional.texture.filtering.cube.*'` and
the first cube case's draw lines. About 1.7 MB came during the session, more than the connection's 1 MiB
buffer, and nothing else was read: no row's `deqp: done` or summary line, and no row was searched for
`gc_render` recovery lines. So GPU recoveries were not observed for any row. That is reported here,
not claimed as 0 (`resets=absent` is `board.sh`'s word, and it does not count recoveries on this
board). Nothing from the console is committed.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.
