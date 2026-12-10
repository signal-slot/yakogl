<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-05769bf2, rows 73-78 (entries 72-77)

commit 05769bf2c24a00a8c69c608c2310c0edab3f807c

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-10, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-10-x2-gles3-05769bf2-rows73-78`, rows 73-78 of `tools/cts/imx8mp-gles3-tree.txt` (entries 72-77, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261210-0134-es3-05769bf2-rows73-78-464ea9ed`.

## What ran

Run 2026-12-10, 01:34-01:51 UTC (the board's clock): rows 73-78 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=72-77`), two passes in one record directory, both with `X2_PING=ssh X2_KEEP_KEY=1` and `BOARD_UART` unset
(the console was read through the console resource, see "Console"): pass 1 `NAMES=0` (the six rows, 01:34-01:40 UTC), then pass 2
with `NAMES` unset (01:41-01:51 UTC): `board.sh` skipped the six finished rows and ran the name pages of the five rows with fails
(e73 1, e74 3, e75 1, e76 2, e77 2: nine boots). No row has more than 10 fails, far below the 160 names that 40 pages hold, so every fail is named.
This is plan #265 item s14a; stage 1 and the image were rebuilt for it from a worktree of the campaign commit (stage 1 from
VK-GL-CTS `93bca01` in this host's own path, so the two stage 1 libraries and `zephyr.bin` differ in bytes from the other slices' builds,
as the recipe says); the loader and `snvs_lpgpr` were built from the tip's sources. The 150-minute board cap was not reached.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-05769bf2` (bytes, sha256, file below `$IMX8MP_OUT`):

```
16593552 464ea9ed4fd53ad4714cf2c65e06be11989444d61fb9a311c03d3a0ea8bdb199 x2/es3-05769bf2/zephyr/zephyr.bin
43921112 20e5569db1c7ed17e6fcc54ebba0b92c15118a65c8e54a2c0627264f038358f8 x2/es3-05769bf2/zephyr/zephyr.elf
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
`records/x2/<YYYYMMDD-HHMM>-es3-05769bf2-rows73-78-<image sha8>`):

```
TREE_ROWS=72-77 TREE_IMAGE=$IMX8MP_OUT/x2/es3-05769bf2/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST [BOARD_UART=$BOARD_UART] \
  tools/cts/imx8mp-gles3-board.sh tree $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh tally $REC
```

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e72 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,00000024,00000004 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e73 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,00040024,00000000 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e74 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,000a001e,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e75 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,00020022,00000004 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e76 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,00060022,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e77 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,0006001e,00000004 back_after=33s (kexec-dev: a development run, never a row)
```

Name pages (pass 2):

```
board.sh x2 e73-p0 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_FAILS resets=absent record=594b0a04,41610ed0,b2fc4cac back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e74-p0 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_FAILS resets=absent record=594b0a0a,d70589af,03fef956 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e74-p1 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_FAILS resets=absent record=594b0a0a,38f5756e,5d0cb06d back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e74-p2 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_FAILS resets=absent record=594b0a0a,3a3c9c2c,ffffffff back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e75-p0 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_FAILS resets=absent record=594b0a02,c8006f71,ffffffff back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e76-p0 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_FAILS resets=absent record=594b0a06,d35d912b,b6a45428 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e76-p1 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_FAILS resets=absent record=594b0a06,de796486,ffffffff back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e77-p0 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_FAILS resets=absent record=594b0a06,e572e8be,808b2dbd back_after=33s (kexec-dev: a development run, never a row)
board.sh x2 e77-p1 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_FAILS resets=absent record=594b0a06,a7ec1e38,ffffffff back_after=40s (kexec-dev: a development run, never a row)
```

No row and no page ended in a WDOG1 reset, a hang, a refused jump or a board that did not come back: every boot is `verdict=done`,
`boot_verdict=complete`, Linux back on ssh 33-40 s after the jump. No entry overran the 600 s watchdog window.

## Per entry

Board time per entry: the jump to Linux back on ssh is `back_after` (33-40 s); a row with its name pages took about one minute per boot
(the record directories are stamped 01:34, 01:36, 01:36, 01:37, 01:38, 01:39 for the six rows and 01:41-01:49 for the nine pages).

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e72 | 0 | done | absent | 37s | - | 0 | 40 | 36 | 0 | 4 | 0 | - |
| e73 | 0 | done | absent | 35s | - | 1 | 40 | 36 | 4 | 0 | 0 | - |
| e74 | 0 | done | absent | 40s | - | 3 | 40 | 30 | 10 | 0 | 0 | - |
| e75 | 0 | done | absent | 35s | - | 1 | 40 | 34 | 2 | 4 | 0 | - |
| e76 | 0 | done | absent | 40s | - | 2 | 40 | 34 | 6 | 0 | 0 | - |
| e77 | 0 | done | absent | 33s | - | 2 | 40 | 30 | 6 | 4 | 0 | - |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e72: none named
- e73: 4 failing: dEQP-GLES3.functional.texture.format.sized.2d_array.rg32f_npot; dEQP-GLES3.functional.texture.format.sized.2d_array.rg32f_pot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgb32f_npot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgb32f_pot
- e74: 10 failing: dEQP-GLES3.functional.texture.format.sized.2d_array.rgb32i_npot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgb32i_pot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgb32ui_npot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgb32ui_pot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgba32f_npot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgba32f_pot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgba32i_npot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgba32i_pot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgba32ui_npot; dEQP-GLES3.functional.texture.format.sized.2d_array.rgba32ui_pot
- e75: 2 failing: dEQP-GLES3.functional.texture.format.sized.3d.rg32f_npot; dEQP-GLES3.functional.texture.format.sized.3d.rg32f_pot
- e76: 6 failing: dEQP-GLES3.functional.texture.format.sized.3d.rgb32f_npot; dEQP-GLES3.functional.texture.format.sized.3d.rgb32f_pot; dEQP-GLES3.functional.texture.format.sized.3d.rgb32i_npot; dEQP-GLES3.functional.texture.format.sized.3d.rgb32i_pot; dEQP-GLES3.functional.texture.format.sized.3d.rgb32ui_npot; dEQP-GLES3.functional.texture.format.sized.3d.rgb32ui_pot
- e77: 6 failing: dEQP-GLES3.functional.texture.format.sized.3d.rgba32f_npot; dEQP-GLES3.functional.texture.format.sized.3d.rgba32f_pot; dEQP-GLES3.functional.texture.format.sized.3d.rgba32i_npot; dEQP-GLES3.functional.texture.format.sized.3d.rgba32i_pot; dEQP-GLES3.functional.texture.format.sized.3d.rgba32ui_npot; dEQP-GLES3.functional.texture.format.sized.3d.rgba32ui_pot

## Console

`BOARD_UART` was unset, so `tools/board.sh` kept no console of its own and `resets=absent` is `board.sh`'s word (it does not count GPU
recoveries on this board). The console resource (UART2, through the serial MCP, read only: nothing was typed) was read over the whole
session, 814,313 bytes from the first boot of this task to the end of pass 2. It carries each boot's `deqp: Pass|Fail <case>` lines and the
`deqp: done: ... complete=1` / `deqp: summary: ... 0 without` lines, then `I: sample done (-1): resetting the SoC` and the U-Boot SPL banner: the image
ended each run itself. Searches over the whole capture found no GPU recovery or hang line from the image (patterns `recover`, `hang`,
`stuck`, `timed out`, `reset-attempt n=[2-9]`: the only `recover`/`timeout` matches are the Linux kernel's own boot text and U-Boot's
`WDT: Started with servicing (10s timeout)`), and no WDOG1 stop (no boot ended other than by `sample done ... resetting the SoC`). The
only `gc diag: reset-attempt n=1` line per boot is the normal bring-up. Nothing from the capture is saved in the tree.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.
