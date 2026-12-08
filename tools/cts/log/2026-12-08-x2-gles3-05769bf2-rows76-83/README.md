<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-05769bf2, rows 76-83 (entries 75-82)

commit 05769bf2c24a00a8c69c608c2310c0edab3f807c

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-08, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-08-x2-gles3-05769bf2-rows76-83`, rows 76-83 of `tools/cts/imx8mp-gles3-tree.txt` (entries 75-82, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/imx8mp/20261208-2310-es3-05769bf2-rows76-83-4a6633f1`.

## What ran

Run 2026-12-08, 23:10-23:28 UTC (the board's clock): rows 76-83 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=75-82`), one boot per entry, then one boot per name page.
This is plan #350 item s07b, the second half of the superseded s07 (rows68-83); s07a holds rows68-75.
Entries 75-82 are all `texture.format` (the end of `sized.2d_array`, `sized.3d`, `sized.cube` and `unsized`);
no `texture.filtering.cube` group falls in these entries.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-05769bf2` (bytes, sha256, file below `$IMX8MP_OUT`):

```
16593552 4a6633f18b38d1d5148cde462f20c80be0d99743a8c24bde8bed6a3be859bb1f x2/es3-05769bf2/zephyr/zephyr.bin
43921720 4a0a13a8e86356f5690bb8bbbdfe4ba3b3aeba3981142cd90ceb77dbee4cae04 x2/es3-05769bf2/zephyr/zephyr.elf
38164 5b7a612379058051e8be1d1983829e7c13254e817289282fe6e38f99bbedb82f x2/es3-05769bf2.table.conf
132944 a6268a5ced4776571545147220ba2520c97c103b71d2bd9708970810ede01ea7 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732364 ee053c084bd86f8daeea8fb714b9e03c20365dcdf3167ba1c71722bce07833af deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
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
`records/imx8mp/<YYYYMMDD-HHMM>-es3-05769bf2-rows76-83-<image sha8>`):

```
TREE_ROWS=75-82 TREE_IMAGE=$IMX8MP_OUT/x2/es3-05769bf2/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST [BOARD_UART=$BOARD_UART] \
  tools/cts/imx8mp-gles3-board.sh tree $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh tally $REC
```

`BOARD_HOST` and `BOARD_UART` are named, never their values.

Two passes in one record directory, both with `X2_PING=ssh X2_KEEP_KEY=1` (a lent machine reaching the
board through a forward): pass 1 `TREE_ROWS=75-82 NAMES=0` (the eight rows, 23:10-23:18 UTC), then pass 2
`TREE_ROWS=75-82` with `NAMES` unset (23:19-23:28 UTC): `board.sh` skipped the eight finished rows and ran
the name pages of the six rows with fails (e75 1, e76 2, e77 2, e78 1, e79 2, e80 1: nine boots). Every
row had at most 8 fails, far below the 160 names that 40 pages hold, so every fail is named.
`X2_KEEP_KEY` found every live key persisted already and kept nothing; after each pass the wrapper
printed the persisted `authorized_keys` back as it was.

The image was built for this session from a worktree of the campaign commit (stage 1 from VK-GL-CTS
`93bca01` in this host's own path, so the two stage 1 libraries and `zephyr.bin` differ in bytes from
the other slices' builds, as the recipe says); the loader and `snvs_lpgpr` from the integration tip
`7a0ff479e`.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e75 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,00020022,00000004 back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e76 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,00060022,00000000 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e77 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,0006001e,00000004 back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 e78 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,00020026,00000000 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e79 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,00080020,00000000 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e80 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b091e,555555aa,05555ff5 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e81 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0920,55555555,55555555 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e82 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0918,55555555,00005555 back_after=35s (kexec-dev: a development run, never a row)
```

Name pages (pass 2):

```
board.sh x2 e75-p0 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_FAILS resets=absent record=594b0a02,c8006f71,ffffffff back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e76-p0 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_FAILS resets=absent record=594b0a06,d35d912b,b6a45428 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e76-p1 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_FAILS resets=absent record=594b0a06,de796486,ffffffff back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 e77-p0 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_FAILS resets=absent record=594b0a06,e572e8be,808b2dbd back_after=32s (kexec-dev: a development run, never a row)
board.sh x2 e77-p1 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_FAILS resets=absent record=594b0a06,a7ec1e38,ffffffff back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 e78-p0 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_FAILS resets=absent record=594b0a02,6870aa9b,ffffffff back_after=38s (kexec-dev: a development run, never a row)
board.sh x2 e79-p0 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_FAILS resets=absent record=594b0a08,16b7f2c2,734e37c1 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e79-p1 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_FAILS resets=absent record=594b0a08,bd90d143,869b5d7b back_after=32s (kexec-dev: a development run, never a row)
board.sh x2 e80-p0 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_FAILS resets=absent record=594b0a04,e3629878,12292c46 back_after=35s (kexec-dev: a development run, never a row)
```

No row and no page ended in a WDOG1 reset, a hang, a refused jump or a board that did not come back:
every boot is `verdict=done`, `boot_verdict=complete`, Linux back on ssh 32-40 s after the jump.

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e75 | 0 | done | absent | 34s | - | 1 | 40 | 34 | 2 | 4 | 0 | - |
| e76 | 0 | done | absent | 35s | - | 2 | 40 | 34 | 6 | 0 | 0 | - |
| e77 | 0 | done | absent | 39s | - | 2 | 40 | 30 | 6 | 4 | 0 | - |
| e78 | 0 | done | absent | 37s | - | 1 | 40 | 38 | 2 | 0 | 0 | - |
| e79 | 0 | done | absent | 37s | - | 2 | 40 | 32 | 8 | 0 | 0 | - |
| e80 | 0 | done | absent | 35s | - | 1 | 30 | 22 | 4 | 4 | 0 | 0 |
| e81 | 0 | done | absent | 36s | - | 0 | 32 | 32 | 0 | 0 | 0 | 0 |
| e82 | 0 | done | absent | 35s | - | 0 | 24 | 24 | 0 | 0 | 0 | 0 |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e75: 2 failing: dEQP-GLES3.functional.texture.format.sized.3d.rg32f_npot; dEQP-GLES3.functional.texture.format.sized.3d.rg32f_pot
- e76: 6 failing: dEQP-GLES3.functional.texture.format.sized.3d.rgb32f_npot; dEQP-GLES3.functional.texture.format.sized.3d.rgb32f_pot; dEQP-GLES3.functional.texture.format.sized.3d.rgb32i_npot; dEQP-GLES3.functional.texture.format.sized.3d.rgb32i_pot; dEQP-GLES3.functional.texture.format.sized.3d.rgb32ui_npot; dEQP-GLES3.functional.texture.format.sized.3d.rgb32ui_pot
- e77: 6 failing: dEQP-GLES3.functional.texture.format.sized.3d.rgba32f_npot; dEQP-GLES3.functional.texture.format.sized.3d.rgba32f_pot; dEQP-GLES3.functional.texture.format.sized.3d.rgba32i_npot; dEQP-GLES3.functional.texture.format.sized.3d.rgba32i_pot; dEQP-GLES3.functional.texture.format.sized.3d.rgba32ui_npot; dEQP-GLES3.functional.texture.format.sized.3d.rgba32ui_pot
- e78: 2 failing: dEQP-GLES3.functional.texture.format.sized.cube.rg32f_npot; dEQP-GLES3.functional.texture.format.sized.cube.rg32f_pot
- e79: 8 failing: dEQP-GLES3.functional.texture.format.sized.cube.rgb32f_npot; dEQP-GLES3.functional.texture.format.sized.cube.rgb32f_pot; dEQP-GLES3.functional.texture.format.sized.cube.rgb32i_npot; dEQP-GLES3.functional.texture.format.sized.cube.rgb32i_pot; dEQP-GLES3.functional.texture.format.sized.cube.rgb32ui_npot; dEQP-GLES3.functional.texture.format.sized.cube.rgb32ui_pot; dEQP-GLES3.functional.texture.format.sized.cube.rgba32f_npot; dEQP-GLES3.functional.texture.format.sized.cube.rgba32f_pot
- e80: 4 failing: dEQP-GLES3.functional.texture.format.sized.cube.rgba32i_npot; dEQP-GLES3.functional.texture.format.sized.cube.rgba32i_pot; dEQP-GLES3.functional.texture.format.sized.cube.rgba32ui_npot; dEQP-GLES3.functional.texture.format.sized.cube.rgba32ui_pot
- e81: none named
- e82: none named

## Console

not captured, recoveries not observed: `BOARD_UART` was unset, so `tools/board.sh` kept no console
for these boots and GPU recoveries were not observable (`resets=absent` is `board.sh`'s, it does
not count them on this board). The zero-recovery proof of the recipe is missing for every row; this is
reported, not claimed. The console was read through the console resource for part of e75 only: it printed
one `deqp: <status> <case>` line per case (for example `deqp: Fail
dEQP-GLES3.functional.texture.format.sized.3d.rg32f_npot`, `Fail (Image comparison failed)`, after the
image's debug lines showed the rg32f level 0 reading NaN). Nothing from it is saved in the tree.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv`, `rows.md` and `verdicts.txt`
of the same tally stand beside this README; `cases.tsv` is `tools/cts/slices.py cases` of `results.tsv`.
