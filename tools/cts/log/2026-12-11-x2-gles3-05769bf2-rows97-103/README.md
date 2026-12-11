<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-05769bf2, rows 97-103 (entries 96-102)

commit 05769bf2c24a00a8c69c608c2310c0edab3f807c

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-11, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-11-x2-gles3-05769bf2-rows97-103`, rows 97-103 of `tools/cts/imx8mp-gles3-tree.txt` (entries 96-102, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261211-1342-es3-05769bf2-rows97-103-851891a6`.

## What ran

Run 2026-12-11, 13:42-14:22 UTC (the board's clock): rows 97-103 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=96-102`), one boot per entry.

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
`records/x2/<YYYYMMDD-HHMM>-es3-05769bf2-rows97-103-<image sha8>`):

```
TREE_ROWS=96-102 TREE_IMAGE=$IMX8MP_OUT/x2/es3-05769bf2/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST [BOARD_UART=$BOARD_UART] \
  tools/cts/imx8mp-gles3-board.sh tree $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh tally $REC
```

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e96 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08e6,0015007e,00000000 back_after=66s (kexec-dev: a development run, never a row)
board.sh x2 e97 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0840,0001003f,00000000 back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 e98 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08c6,000f0074,00000000 back_after=47s (kexec-dev: a development run, never a row)
board.sh x2 e99 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08bc,000f006f,00000000 back_after=44s (kexec-dev: a development run, never a row)
board.sh x2 e100 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08c0,0011006f,00000000 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e101 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0826,000e00a5,00000000 back_after=75s (kexec-dev: a development run, never a row)
board.sh x2 e102 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08be,000f0070,00000000 back_after=44s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e96 | 0 | done | absent | 66s | - | 6 | 147 | 126 | 21 | 0 | 0 | - |
| e97 | 0 | done | absent | 39s | - | 1 | 64 | 63 | 1 | 0 | 0 | - |
| e98 | 0 | done | absent | 47s | - | 4 | 131 | 116 | 15 | 0 | 0 | - |
| e99 | 0 | done | absent | 44s | - | 4 | 126 | 111 | 15 | 0 | 0 | - |
| e100 | 0 | done | absent | 55s | - | 5 | 128 | 111 | 17 | 0 | 0 | - |
| e101 | 0 | done | absent | 75s | - | 4 | 179 | 165 | 14 | 0 | 0 | - |
| e102 | 0 | done | absent | 44s | - | 4 | 127 | 112 | 15 | 0 | 0 | - |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e96: 21 failing: dEQP-GLES3.functional.texture.specification.basic_texsubimage2d.rg32f_2d; dEQP-GLES3.functional.texture.specification.basic_texsubimage2d.rg32f_cube; dEQP-GLES3.functional.texture.specification.basic_texsubimage2d.rgb32f_2d; dEQP-GLES3.functional.texture.specification.basic_texsubimage2d.rgb32f_cube; dEQP-GLES3.functional.texture.specification.basic_texsubimage2d.rgb32i_2d; dEQP-GLES3.functional.texture.specification.basic_texsubimage2d.rgb32i_cube; dEQP-GLES3.functional.texture.specification.basic_texsubimage2d.rgb32ui_2d; dEQP-GLES3.functional.texture.specification.basic_texsubimage2d.rgb32ui_cube; dEQP-GLES3.functional.texture.specification.basic_texsubimage2d.rgba32f_2d; dEQP-GLES3.functional.texture.specification.basic_texsubimage2d.rgba32f_cube; dEQP-GLES3.functional.texture.specification.basic_texsubimage2d.rgba32i_2d; dEQP-GLES3.functional.texture.specification.basic_texsubimage2d.rgba32i_cube; dEQP-GLES3.functional.texture.specification.basic_texsubimage2d.rgba32ui_2d; dEQP-GLES3.functional.texture.specification.basic_texsubimage2d.rgba32ui_cube; dEQP-GLES3.functional.texture.specification.basic_texsubimage3d.rg32f_3d; dEQP-GLES3.functional.texture.specification.basic_texsubimage3d.rgb32f_3d; dEQP-GLES3.functional.texture.specification.basic_texsubimage3d.rgb32i_3d; dEQP-GLES3.functional.texture.specification.basic_texsubimage3d.rgb32ui_3d; dEQP-GLES3.functional.texture.specification.basic_texsubimage3d.rgba32f_3d; dEQP-GLES3.functional.texture.specification.basic_texsubimage3d.rgba32i_3d; dEQP-GLES3.functional.texture.specification.basic_texsubimage3d.rgba32ui_3d
- e97: 1 failing: dEQP-GLES3.functional.texture.specification.random_teximage2d.cube_7
- e98: 15 failing: dEQP-GLES3.functional.texture.specification.teximage2d_pbo.rg32f_2d; dEQP-GLES3.functional.texture.specification.teximage2d_pbo.rg32f_cube; dEQP-GLES3.functional.texture.specification.teximage2d_pbo.rgb32f_2d; dEQP-GLES3.functional.texture.specification.teximage2d_pbo.rgb32f_cube; dEQP-GLES3.functional.texture.specification.teximage2d_pbo.rgb32i_2d; dEQP-GLES3.functional.texture.specification.teximage2d_pbo.rgb32i_cube; dEQP-GLES3.functional.texture.specification.teximage2d_pbo.rgb32ui_2d; dEQP-GLES3.functional.texture.specification.teximage2d_pbo.rgb32ui_cube; dEQP-GLES3.functional.texture.specification.teximage2d_pbo.rgba32f_2d; dEQP-GLES3.functional.texture.specification.teximage2d_pbo.rgba32f_cube; dEQP-GLES3.functional.texture.specification.teximage2d_pbo.rgba32i_2d; dEQP-GLES3.functional.texture.specification.teximage2d_pbo.rgba32i_cube; dEQP-GLES3.functional.texture.specification.teximage2d_pbo.rgba32ui_2d; dEQP-GLES3.functional.texture.specification.teximage2d_pbo.rgba32ui_cube; dEQP-GLES3.functional.texture.specification.teximage2d_unpack_params.rgba32f_complex
- e99: 15 failing: dEQP-GLES3.functional.texture.specification.teximage3d_pbo.rg32f_2d_array; dEQP-GLES3.functional.texture.specification.teximage3d_pbo.rg32f_3d; dEQP-GLES3.functional.texture.specification.teximage3d_pbo.rgb32f_2d_array; dEQP-GLES3.functional.texture.specification.teximage3d_pbo.rgb32f_3d; dEQP-GLES3.functional.texture.specification.teximage3d_pbo.rgb32i_2d_array; dEQP-GLES3.functional.texture.specification.teximage3d_pbo.rgb32i_3d; dEQP-GLES3.functional.texture.specification.teximage3d_pbo.rgb32ui_2d_array; dEQP-GLES3.functional.texture.specification.teximage3d_pbo.rgb32ui_3d; dEQP-GLES3.functional.texture.specification.teximage3d_pbo.rgba32f_2d_array; dEQP-GLES3.functional.texture.specification.teximage3d_pbo.rgba32f_3d; dEQP-GLES3.functional.texture.specification.teximage3d_pbo.rgba32i_2d_array; dEQP-GLES3.functional.texture.specification.teximage3d_pbo.rgba32i_3d; dEQP-GLES3.functional.texture.specification.teximage3d_pbo.rgba32ui_2d_array; dEQP-GLES3.functional.texture.specification.teximage3d_pbo.rgba32ui_3d; dEQP-GLES3.functional.texture.specification.teximage3d_unpack_params.rgba32f_complex
- e100: 17 failing: dEQP-GLES3.functional.texture.specification.texstorage2d.base_level.rgba8_1023x1023_level_5; dEQP-GLES3.functional.texture.specification.texstorage2d.base_level.rgba8_257x257_level_3; dEQP-GLES3.functional.texture.specification.texstorage2d.base_level.rgba8_511x511_level_3; dEQP-GLES3.functional.texture.specification.texstorage2d.format.rg32f_2d; dEQP-GLES3.functional.texture.specification.texstorage2d.format.rg32f_cube; dEQP-GLES3.functional.texture.specification.texstorage2d.format.rgb32f_2d; dEQP-GLES3.functional.texture.specification.texstorage2d.format.rgb32f_cube; dEQP-GLES3.functional.texture.specification.texstorage2d.format.rgb32i_2d; dEQP-GLES3.functional.texture.specification.texstorage2d.format.rgb32i_cube; dEQP-GLES3.functional.texture.specification.texstorage2d.format.rgb32ui_2d; dEQP-GLES3.functional.texture.specification.texstorage2d.format.rgb32ui_cube; dEQP-GLES3.functional.texture.specification.texstorage2d.format.rgba32f_2d; dEQP-GLES3.functional.texture.specification.texstorage2d.format.rgba32f_cube; dEQP-GLES3.functional.texture.specification.texstorage2d.format.rgba32i_2d; dEQP-GLES3.functional.texture.specification.texstorage2d.format.rgba32i_cube; dEQP-GLES3.functional.texture.specification.texstorage2d.format.rgba32ui_2d; dEQP-GLES3.functional.texture.specification.texstorage2d.format.rgba32ui_cube
- e101: 14 failing: dEQP-GLES3.functional.texture.specification.texstorage3d.format.rg32f_2d_array; dEQP-GLES3.functional.texture.specification.texstorage3d.format.rg32f_3d; dEQP-GLES3.functional.texture.specification.texstorage3d.format.rgb32f_2d_array; dEQP-GLES3.functional.texture.specification.texstorage3d.format.rgb32f_3d; dEQP-GLES3.functional.texture.specification.texstorage3d.format.rgb32i_2d_array; dEQP-GLES3.functional.texture.specification.texstorage3d.format.rgb32i_3d; dEQP-GLES3.functional.texture.specification.texstorage3d.format.rgb32ui_2d_array; dEQP-GLES3.functional.texture.specification.texstorage3d.format.rgb32ui_3d; dEQP-GLES3.functional.texture.specification.texstorage3d.format.rgba32f_2d_array; dEQP-GLES3.functional.texture.specification.texstorage3d.format.rgba32f_3d; dEQP-GLES3.functional.texture.specification.texstorage3d.format.rgba32i_2d_array; dEQP-GLES3.functional.texture.specification.texstorage3d.format.rgba32i_3d; dEQP-GLES3.functional.texture.specification.texstorage3d.format.rgba32ui_2d_array; dEQP-GLES3.functional.texture.specification.texstorage3d.format.rgba32ui_3d
- e102: 15 failing: dEQP-GLES3.functional.texture.specification.texsubimage2d_pbo.rg32f_2d; dEQP-GLES3.functional.texture.specification.texsubimage2d_pbo.rg32f_cube; dEQP-GLES3.functional.texture.specification.texsubimage2d_pbo.rgb32f_2d; dEQP-GLES3.functional.texture.specification.texsubimage2d_pbo.rgb32f_cube; dEQP-GLES3.functional.texture.specification.texsubimage2d_pbo.rgb32i_2d; dEQP-GLES3.functional.texture.specification.texsubimage2d_pbo.rgb32i_cube; dEQP-GLES3.functional.texture.specification.texsubimage2d_pbo.rgb32ui_2d; dEQP-GLES3.functional.texture.specification.texsubimage2d_pbo.rgb32ui_cube; dEQP-GLES3.functional.texture.specification.texsubimage2d_pbo.rgba32f_2d; dEQP-GLES3.functional.texture.specification.texsubimage2d_pbo.rgba32f_cube; dEQP-GLES3.functional.texture.specification.texsubimage2d_pbo.rgba32i_2d; dEQP-GLES3.functional.texture.specification.texsubimage2d_pbo.rgba32i_cube; dEQP-GLES3.functional.texture.specification.texsubimage2d_pbo.rgba32ui_2d; dEQP-GLES3.functional.texture.specification.texsubimage2d_pbo.rgba32ui_cube; dEQP-GLES3.functional.texture.specification.texsubimage2d_unpack_params.rgba32f_complex

## Console

not captured, recoveries not observed: `BOARD_UART` was unset, so `tools/board.sh` kept no console
for these boots and GPU recoveries were not observable (`resets=absent` is `board.sh`'s, it does
not count them on this board). The zero-recovery proof of the recipe is missing for every row; this is
reported, not claimed.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.

## Session notes (plan #265 item s06a)

- Pass 1 (`NAMES=0`, rows) from 13:42 to 13:50 UTC, 7 boots; pass 2 (`NAMES` unset, the name pages) 13:51-14:22
  UTC, 27 page boots, every one `rc=0 verdict=done`. Board time about 40 min, inside the 120 min box. No
  entry was refused or `not_back`; nothing was retried.
- Pass 1 board time per entry (`=== eNN` to `=== eNN rc=0`): e96 1 min 50 s, e97 47 s, e98 54 s, e99 51 s,
  e100 61 s, e101 83 s, e102 52 s; `back_after` 66, 39, 47, 44, 55, 75, 44 s.
- Image: `es3-05769bf2` built this session from a clean worktree of `05769bf2` (stage 1 from VK-GL-CTS `93bca01`),
  `zephyr.bin` sha256 `851891a6`: the second of the two byte-different builds of this commit that the plan's
  `imagesha` item compared (the earlier X2 slices ran `464ea9ed`); table conf `5b7a6123` and both stage 1
  libraries are the same bytes as theirs, and the image names `YAKOGL_SAMPLE_TREE=05769bf2c`.
- The loader and `snvs_lpgpr` were built from the tip with the SDK's `aarch64-zephyr-elf-gcc` (no lld or
  aarch64 Linux gcc on the lent machine; a private linker script with a larger RAM region).
- Failure-name CRCs: 9 page tokens (e100 one, e101 eight) do not occur in `tools/cts/gles3-mustpass.txt`; they
  resolve uniquely against the full dEQP-GLES3 case list (`DEQP_CASELIST`, the `TEST:` lines of a
  `DEQP_TARGET=null` build of `93bca01`). The image runs the entries' filters over the full list, not only the mustpass
  names (begun 128 vs 121 mustpass in e100, 179 vs 137 in e101, 131 vs 130 in e98). `results.tsv` names all 98
  fails; `cases.tsv` (`slices.py cases`, mustpass cases only) holds 89 of them: the nine non-mustpass names
  are `texstorage2d.format.rgba32ui_2d` and `texstorage3d.format.` rg32f_2d_array, rgb32f_2d_array,
  rgb32f_3d, rgb32i_2d_array, rgb32ui_2d_array, rgba32f_2d_array, rgba32i_2d_array, rgba32ui_3d.
- Fails (all 32-bit-per-channel formats, as in rows 91-95): e96 21 of 147, e97 1 of 64 (`random_teximage2d.cube_7`),
  e98 15 of 131, e99 15 of 126, e100 17 of 128, e101 14 of 179, e102 15 of 127. Totals begun 902, passed 804, failed 98 (21+1+15+15+17+14+15), no
  NotSupported, no other status.
- Console: the console resource's MCP buffered 0 bytes during this session (`serial_status`: current_offset 0,
  the daemon had been restarted), so no boot's console text was read. Nothing from the console is committed.
  GPU recoveries and watchdog stops were therefore **not observed**, not observed to be absent; `resets=absent`
  is `board.sh`'s. The record words are consistent with complete runs (`boot_verdict=complete`).
