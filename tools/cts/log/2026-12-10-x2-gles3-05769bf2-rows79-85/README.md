<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-05769bf2, rows 79-85 (entries 78-84)

commit 05769bf2c24a00a8c69c608c2310c0edab3f807c

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-10, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-10-x2-gles3-05769bf2-rows79-85`, rows 79-85 of `tools/cts/imx8mp-gles3-tree.txt` (entries 78-84, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261210-0249-es3-05769bf2-rows79-85-464ea9ed`.

## What ran

Run 2026-12-10, 02:49-03:22 UTC (the board's clock): rows 79-85 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=78-84`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-05769bf2` (bytes, sha256, file below `$IMX8MP_OUT`):

```
16593552 464ea9ed4fd53ad4714cf2c65e06be11989444d61fb9a311c03d3a0ea8bdb199 x2/es3-05769bf2/zephyr/zephyr.bin
43921624 2e3c05422524e7c8480d51af27f58aadde08c397b223ad1607a27c290161099e x2/es3-05769bf2/zephyr/zephyr.elf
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
`records/x2/<YYYYMMDD-HHMM>-es3-05769bf2-rows79-85-<image sha8>`):

```
TREE_ROWS=78-84 TREE_IMAGE=$IMX8MP_OUT/x2/es3-05769bf2/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST [BOARD_UART=$BOARD_UART] \
  tools/cts/imx8mp-gles3-board.sh tree $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh tally $REC
```

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e78 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,00020026,00000000 back_after=38s (kexec-dev: a development run, never a row)
board.sh x2 e79 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0810,00080020,00000000 back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 e80 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b091e,555555aa,05555ff5 back_after=31s (kexec-dev: a development run, never a row)
board.sh x2 e81 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0920,55555555,55555555 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e82 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0918,55555555,00005555 back_after=31s (kexec-dev: a development run, never a row)
board.sh x2 e83 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08c0,000c0074,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e84 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08a0,00200042,000e0000 back_after=66s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e78 | 0 | done | absent | 38s | - | 1 | 40 | 38 | 2 | 0 | 0 | - |
| e79 | 0 | done | absent | 39s | - | 2 | 40 | 32 | 8 | 0 | 0 | - |
| e80 | 0 | done | absent | 31s | - | 1 | 30 | 22 | 4 | 4 | 0 | 0 |
| e81 | 0 | done | absent | 36s | - | 0 | 32 | 32 | 0 | 0 | 0 | 0 |
| e82 | 0 | done | absent | 31s | - | 0 | 24 | 24 | 0 | 0 | 0 | 0 |
| e83 | 0 | done | absent | 40s | - | 3 | 128 | 116 | 12 | 0 | 0 | - |
| e84 | 0 | done | absent | 66s | - | 12 | 112 | 66 | 32 | 0 | 14 | - |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e78: 2 failing: dEQP-GLES3.functional.texture.format.sized.cube.rg32f_npot; dEQP-GLES3.functional.texture.format.sized.cube.rg32f_pot
- e79: 8 failing: dEQP-GLES3.functional.texture.format.sized.cube.rgb32f_npot; dEQP-GLES3.functional.texture.format.sized.cube.rgb32f_pot; dEQP-GLES3.functional.texture.format.sized.cube.rgb32i_npot; dEQP-GLES3.functional.texture.format.sized.cube.rgb32i_pot; dEQP-GLES3.functional.texture.format.sized.cube.rgb32ui_npot; dEQP-GLES3.functional.texture.format.sized.cube.rgb32ui_pot; dEQP-GLES3.functional.texture.format.sized.cube.rgba32f_npot; dEQP-GLES3.functional.texture.format.sized.cube.rgba32f_pot
- e80: 4 failing: dEQP-GLES3.functional.texture.format.sized.cube.rgba32i_npot; dEQP-GLES3.functional.texture.format.sized.cube.rgba32i_pot; dEQP-GLES3.functional.texture.format.sized.cube.rgba32ui_npot; dEQP-GLES3.functional.texture.format.sized.cube.rgba32ui_pot
- e81: none named
- e82: none named
- e83: 12 failing: dEQP-GLES3.functional.texture.mipmap.2d.base_level.linear_linear; dEQP-GLES3.functional.texture.mipmap.2d.base_level.linear_nearest; dEQP-GLES3.functional.texture.mipmap.2d.base_level.nearest_linear; dEQP-GLES3.functional.texture.mipmap.2d.base_level.nearest_nearest; dEQP-GLES3.functional.texture.mipmap.2d.max_lod.linear_linear; dEQP-GLES3.functional.texture.mipmap.2d.max_lod.linear_nearest; dEQP-GLES3.functional.texture.mipmap.2d.max_lod.nearest_linear; dEQP-GLES3.functional.texture.mipmap.2d.max_lod.nearest_nearest; dEQP-GLES3.functional.texture.mipmap.2d.min_lod.linear_linear; dEQP-GLES3.functional.texture.mipmap.2d.min_lod.linear_nearest; dEQP-GLES3.functional.texture.mipmap.2d.min_lod.nearest_linear; dEQP-GLES3.functional.texture.mipmap.2d.min_lod.nearest_nearest
- e84: 46 failing: crc:9ca5; crc:72a4; crc:f442; crc:780a; dEQP-GLES3.functional.texture.mipmap.3d.max_lod.linear_linear; dEQP-GLES3.functional.texture.mipmap.3d.max_lod.linear_nearest; dEQP-GLES3.functional.texture.mipmap.3d.max_lod.nearest_linear; dEQP-GLES3.functional.texture.mipmap.3d.max_lod.nearest_nearest; dEQP-GLES3.functional.texture.mipmap.3d.min_lod.linear_linear; dEQP-GLES3.functional.texture.mipmap.3d.min_lod.linear_nearest; dEQP-GLES3.functional.texture.mipmap.3d.min_lod.nearest_linear; dEQP-GLES3.functional.texture.mipmap.3d.min_lod.nearest_nearest; dEQP-GLES3.functional.texture.mipmap.cube.base_level.linear_linear; dEQP-GLES3.functional.texture.mipmap.cube.base_level.linear_nearest; dEQP-GLES3.functional.texture.mipmap.cube.base_level.nearest_linear; dEQP-GLES3.functional.texture.mipmap.cube.base_level.nearest_nearest; dEQP-GLES3.functional.texture.mipmap.cube.basic.linear_linear; dEQP-GLES3.functional.texture.mipmap.cube.basic.linear_nearest; crc:0267; crc:d2d3; dEQP-GLES3.functional.texture.mipmap.cube.generate.a8_fastest; dEQP-GLES3.functional.texture.mipmap.cube.generate.a8_nicest; dEQP-GLES3.functional.texture.mipmap.cube.generate.l8_fastest; dEQP-GLES3.functional.texture.mipmap.cube.generate.la88_fastest; dEQP-GLES3.functional.texture.mipmap.cube.generate.rgb565_fastest; dEQP-GLES3.functional.texture.mipmap.cube.generate.rgb565_nicest; dEQP-GLES3.functional.texture.mipmap.cube.generate.rgb888_fastest; dEQP-GLES3.functional.texture.mipmap.cube.generate.rgb888_nicest; dEQP-GLES3.functional.texture.mipmap.cube.generate.rgba4444_fastest; dEQP-GLES3.functional.texture.mipmap.cube.generate.rgba4444_nicest; dEQP-GLES3.functional.texture.mipmap.cube.generate.rgba5551_fastest; dEQP-GLES3.functional.texture.mipmap.cube.generate.rgba5551_nicest; dEQP-GLES3.functional.texture.mipmap.cube.generate.rgba8888_fastest; dEQP-GLES3.functional.texture.mipmap.cube.generate.rgba8888_nicest; dEQP-GLES3.functional.texture.mipmap.cube.max_level.linear_linear; crc:8776; crc:1334; crc:83c3; crc:0525; crc:e034; dEQP-GLES3.functional.texture.mipmap.cube.min_lod.linear_linear; dEQP-GLES3.functional.texture.mipmap.cube.min_lod.linear_nearest; dEQP-GLES3.functional.texture.mipmap.cube.min_lod.nearest_linear; dEQP-GLES3.functional.texture.mipmap.cube.min_lod.nearest_nearest; crc:5484; crc:0be0

## Board times

Per entry, pass 1 (`NAMES=0`), from `=== eNN` to `=== eNN rc=0` in the session log (staging, jump, boot,
ssh back, record read), and `back_after` (jump to ssh) from the verdict line. Pass 1 ran 02:49-02:57 UTC, 7 entries.

| entry | wall | back_after |
|---|---|---|
| e78 | 100 s | 38 s |
| e79 | 49 s | 39 s |
| e80 | 43 s | 31 s |
| e81 | 47 s | 36 s |
| e82 | 41 s | 31 s |
| e83 | 53 s | 40 s |
| e84 | 78 s | 66 s |

Pass 2 (name pages, `NAMES` unset) ran 02:57-03:21 UTC: 19 page boots (e78 1, e79 2, e80 1, e83 3, e84 12; e81 and
e82 have no fails), about 1.2 minutes each (24 minutes in all). The session used 32 minutes of board time of the 150 allowed. No entry
was `not_back`, no jump was refused, and no entry was near the 600 s WDOG1 window (the longest, e84, took 78 s).

## Console

`BOARD_UART` was unset (the lease's console is a bridge with one client, the console MCP), so `tools/board.sh`
kept no console. The console MCP buffer (the last 1 MiB, from pass 2's last page boots of e84, offset 3949479 on)
was searched for `recover`, `watchdog`, `gpu hang`, `hang detected` and `gc_wdog`. The only hits are
U-Boot's own line after the image's own end-of-run reset, `reset cause: watchdog` (the same line that
`sample done (-1): resetting the SoC` precedes), once per boot; no GPU recovery line and no WDOG1 stop of a hung
image. The earlier boots' consoles (pass 1 and the first pages) were not kept, so recoveries there were not
observed; `resets=absent` is `board.sh`'s and does not count them. The zero-recovery proof is therefore
partial, reported, not claimed. WDOG1 expiring on a hung image was not seen here either.

## Notes

- `cases.tsv` lists the 59 not-pass names `results.tsv` resolved, against 58 Fail + 4 not supported + 14 other in the
  tally; the 4 e80 `not supported` cases and e84's 14 `other` are counted in `results.tsv` only;
  13 of e84's page names stayed `crc:xxxx` (no mustpass name has that CRC-16; `DEQP_CASELIST`, the full case list of
  a null build of VK-GL-CTS, was not set).
- Entries 78-82 were also run in `2026-12-08-x2-gles3-05769bf2-rows76-83` (entries 75-82) from a build whose stage 1
  path differs, so `zephyr.bin` differs in bytes; this slice's entries 78-82 are the same table rows, same counts.
- Stage 1 and the image were rebuilt for this session from a worktree of 05769bf2 with this host's stage 1
  path; the loader and `snvs_lpgpr` come from the main tip `b2dfd7615`, built with clang and rust-lld.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.
