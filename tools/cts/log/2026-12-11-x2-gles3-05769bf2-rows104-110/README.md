<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-05769bf2, rows 104-110 (entries 103-109)

commit 05769bf2c24a00a8c69c608c2310c0edab3f807c

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-11, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-11-x2-gles3-05769bf2-rows104-110`, rows 104-110 of `tools/cts/imx8mp-gles3-tree.txt` (entries 103-109, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261211-1955-es3-05769bf2-rows104-110-464ea9ed`.

## What ran

Run 2026-12-11, 19:55-21:09 UTC (the board's clock): rows 104-110 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=103-109`), one boot per entry.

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
`records/x2/<YYYYMMDD-HHMM>-es3-05769bf2-rows104-110-<image sha8>`):

```
TREE_ROWS=103-109 TREE_IMAGE=$IMX8MP_OUT/x2/es3-05769bf2/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST [BOARD_UART=$BOARD_UART] \
  tools/cts/imx8mp-gles3-board.sh tree $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh tally $REC
```

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e103 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08b8,000f006d,00000000 back_after=50s (kexec-dev: a development run, never a row)
board.sh x2 e104 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08ca,0006007f,00000000 back_after=43s (kexec-dev: a development run, never a row)
board.sh x2 e105 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0846,004e0075,00000000 back_after=108s (kexec-dev: a development run, never a row)
board.sh x2 e106 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08f2,000a008f,00000000 back_after=89s (kexec-dev: a development run, never a row)
board.sh x2 e107 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08e0,00000000,00000090 back_after=32s (kexec-dev: a development run, never a row)
board.sh x2 e108 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08e0,00000000,00000090 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e109 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08e0,00000000,00000090 back_after=31s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e103 | 0 | done | absent | 50s | - | 4 | 124 | 109 | 15 | 0 | 0 | - |
| e104 | 0 | done | absent | 43s | - | 2 | 133 | 127 | 6 | 0 | 0 | - |
| e105 | 0 | done | absent | 108s | - | 20 | 195 | 117 | 78 | 0 | 0 | - |
| e106 | 0 | done | absent | 89s | - | 3 | 153 | 143 | 10 | 0 | 0 | - |
| e107 | 0 | done | absent | 32s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e108 | 0 | done | absent | 36s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e109 | 0 | done | absent | 31s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e103: 15 failing: dEQP-GLES3.functional.texture.specification.texsubimage3d_pbo.rg32f_2d_array; dEQP-GLES3.functional.texture.specification.texsubimage3d_pbo.rg32f_3d; dEQP-GLES3.functional.texture.specification.texsubimage3d_pbo.rgb32f_2d_array; dEQP-GLES3.functional.texture.specification.texsubimage3d_pbo.rgb32f_3d; dEQP-GLES3.functional.texture.specification.texsubimage3d_pbo.rgb32i_2d_array; dEQP-GLES3.functional.texture.specification.texsubimage3d_pbo.rgb32i_3d; dEQP-GLES3.functional.texture.specification.texsubimage3d_pbo.rgb32ui_2d_array; dEQP-GLES3.functional.texture.specification.texsubimage3d_pbo.rgb32ui_3d; dEQP-GLES3.functional.texture.specification.texsubimage3d_pbo.rgba32f_2d_array; dEQP-GLES3.functional.texture.specification.texsubimage3d_pbo.rgba32f_3d; dEQP-GLES3.functional.texture.specification.texsubimage3d_pbo.rgba32i_2d_array; dEQP-GLES3.functional.texture.specification.texsubimage3d_pbo.rgba32i_3d; dEQP-GLES3.functional.texture.specification.texsubimage3d_pbo.rgba32ui_2d_array; dEQP-GLES3.functional.texture.specification.texsubimage3d_pbo.rgba32ui_3d; dEQP-GLES3.functional.texture.specification.texsubimage3d_unpack_params.rgba32f_complex
- e104: 6 failing: dEQP-GLES3.functional.texture.units.2_units.mixed.2; dEQP-GLES3.functional.texture.units.2_units.mixed.5; dEQP-GLES3.functional.texture.units.2_units.only_2d.3; dEQP-GLES3.functional.texture.units.2_units.only_2d_array.3; dEQP-GLES3.functional.texture.units.2_units.only_3d.3; dEQP-GLES3.functional.texture.units.2_units.only_cube.3
- e105: 78 failing: dEQP-GLES3.functional.texture.units.4_units.mixed.2; dEQP-GLES3.functional.texture.units.4_units.mixed.4; dEQP-GLES3.functional.texture.units.4_units.mixed.5; dEQP-GLES3.functional.texture.units.4_units.mixed.7; dEQP-GLES3.functional.texture.units.4_units.only_2d.3; dEQP-GLES3.functional.texture.units.4_units.only_2d.4; dEQP-GLES3.functional.texture.units.4_units.only_2d.6; dEQP-GLES3.functional.texture.units.4_units.only_2d_array.3; dEQP-GLES3.functional.texture.units.4_units.only_2d_array.4; dEQP-GLES3.functional.texture.units.4_units.only_2d_array.6; dEQP-GLES3.functional.texture.units.4_units.only_3d.3; dEQP-GLES3.functional.texture.units.4_units.only_3d.4; dEQP-GLES3.functional.texture.units.4_units.only_3d.6; dEQP-GLES3.functional.texture.units.8_units.mixed.2; dEQP-GLES3.functional.texture.units.8_units.mixed.5; dEQP-GLES3.functional.texture.units.8_units.mixed.7; dEQP-GLES3.functional.texture.units.8_units.only_2d.2; dEQP-GLES3.functional.texture.units.8_units.only_2d.3; dEQP-GLES3.functional.texture.units.8_units.only_2d.4; dEQP-GLES3.functional.texture.units.8_units.only_2d.6; dEQP-GLES3.functional.texture.units.8_units.only_2d.7; dEQP-GLES3.functional.texture.units.8_units.only_2d.8; dEQP-GLES3.functional.texture.units.8_units.only_2d_array.2; dEQP-GLES3.functional.texture.units.8_units.only_2d_array.3; dEQP-GLES3.functional.texture.units.8_units.only_2d_array.4; dEQP-GLES3.functional.texture.units.8_units.only_2d_array.6; dEQP-GLES3.functional.texture.units.8_units.only_2d_array.7; dEQP-GLES3.functional.texture.units.8_units.only_2d_array.8; dEQP-GLES3.functional.texture.units.8_units.only_3d.2; dEQP-GLES3.functional.texture.units.8_units.only_3d.3; dEQP-GLES3.functional.texture.units.8_units.only_3d.4; dEQP-GLES3.functional.texture.units.8_units.only_3d.6; dEQP-GLES3.functional.texture.units.8_units.only_3d.7; dEQP-GLES3.functional.texture.units.8_units.only_3d.8; dEQP-GLES3.functional.texture.units.8_units.only_cube.1; dEQP-GLES3.functional.texture.units.8_units.only_cube.2; dEQP-GLES3.functional.texture.units.8_units.only_cube.3; dEQP-GLES3.functional.texture.units.8_units.only_cube.4; dEQP-GLES3.functional.texture.units.8_units.only_cube.5; dEQP-GLES3.functional.texture.units.8_units.only_cube.6; dEQP-GLES3.functional.texture.units.8_units.only_cube.8; crc:fb10; crc:cb73; crc:db52; crc:8bf7; crc:9bd6; crc:7a18; crc:09ed; crc:19cc; crc:692b; crc:4969; crc:5948; crc:a8a7; crc:b886; crc:5a80; crc:4aa1; crc:3a46; crc:1a04; crc:0a25; crc:fbca; crc:ebeb; crc:7f59; crc:6f78; crc:1f9f; crc:3fdd; crc:2ffc; crc:de13; crc:ce32; dEQP-GLES3.functional.texture.units.all_units.only_cube.0; crc:f44f; crc:c42c; crc:d40d; crc:a4ea; crc:b4cb; crc:84a8; crc:9489; crc:6566; crc:7547
- e106: 10 failing: dEQP-GLES3.functional.texture.vertex.cube.filtering.linear_mipmap_linear_linear_clamp; dEQP-GLES3.functional.texture.vertex.cube.filtering.linear_mipmap_linear_linear_mirror; dEQP-GLES3.functional.texture.vertex.cube.filtering.linear_mipmap_linear_nearest_clamp; dEQP-GLES3.functional.texture.vertex.cube.filtering.linear_mipmap_linear_nearest_mirror; dEQP-GLES3.functional.texture.vertex.cube.wrap.clamp_clamp; dEQP-GLES3.functional.texture.vertex.cube.wrap.clamp_mirror; dEQP-GLES3.functional.texture.vertex.cube.wrap.clamp_repeat; dEQP-GLES3.functional.texture.vertex.cube.wrap.mirror_clamp; dEQP-GLES3.functional.texture.vertex.cube.wrap.mirror_mirror; dEQP-GLES3.functional.texture.vertex.cube.wrap.mirror_repeat
- e107: none named
- e108: none named
- e109: none named

## Console

not captured, recoveries not observed: `BOARD_UART` was unset, so `tools/board.sh` kept no console
for these boots and GPU recoveries were not observable (`resets=absent` is `board.sh`'s, it does
not count them on this board). The zero-recovery proof of the recipe is missing for every row; this is
reported, not claimed.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.

## Session notes (plan #265 item s06b)

- Pass 1 (`NAMES=0`, rows 104-110, 7 boots) 19:55-20:07 UTC; pass 2 (`NAMES` unset, `TREE_ROWS=103-106`, the
  name pages of the four entries with fails) 20:16-21:09 UTC, 29 page boots (e103 4, e104 2, e105 20, e106 3), every
  one `rc=0 verdict=done`. Board time about 74 min, inside the 120 min box. No entry was refused or `not_back`,
  nothing was retried, and no entry of e103..e109 was left unrun.
- Pass 1 board time per entry (`=== eNN` to `=== eNN rc=0`; e103 includes staging the loader): e103 3 min 51 s,
  e104 54 s, e105 1 min 57 s, e106 1 min 39 s, e107 39 s, e108 44 s, e109 41 s; `back_after` 50, 43, 108, 89,
  32, 36, 31 s. The 600 s WDOG1 window was never near.
- Image: `es3-05769bf2` built this session from a clean worktree of `05769bf2` (stage 1 from VK-GL-CTS
  `93bca01`), `zephyr.bin` sha256 `464ea9ed`, the build the earlier X2 slices of this commit ran (the other of the
  two byte-different builds the `imagesha` item compared, `851891a6`, ran rows 97-103). The table conf and both
  stage 1 libraries are the same bytes as there. The loader and `snvs_lpgpr` were built from the tip with the SDK's
  `aarch64-zephyr-elf-gcc` and a private linker script (no aarch64 Linux gcc on the lent machine), used through
  `X2_TOOLS`. `X2_PING=ssh` and `X2_KEEP_KEY=1` were set; the persisted key file came back unchanged
  (sha256 `ff97ecf0`).
- Failure names: `DEQP_CASELIST` was the `TEST:` lines (prefix removed) of a `DEQP_TARGET=null` build of `93bca01`.
  `results.tsv` names all 109 fails (e103 15, e104 6, e105 78, e106 10); `cases.tsv` (`slices.py cases`, mustpass
  cases only) holds 73 of them, the other 36 are cases the image ran outside `tools/cts/gles3-mustpass.txt`.
- e107, e108 and e109 (the ASTC `texture.wrap` groups) are 144 NotSupported cases each, nothing else: begun 144,
  pass 0, fail 0. The NotSupported cases are counted by the record, not named in `cases.tsv`.
- Totals of the slice: begun 1037, passed 496, failed 109, NotSupported 432, no other status.
- Fails by group: e103 are the 32-bit-per-channel `texsubimage3d_pbo`/`unpack_params` formats; e104 6 and e105 78
  are `texture.units` (`2_units`, `4_units`, `mixed`/`only_2d`/...); e106 are `texture.vertex.cube.filtering`.
- Console: the console resource's MCP held no bytes when the session began (`serial_status` current_offset 0), and
  at the end it had streamed 5.8 MB but kept only the last 1 MiB; that window shows the Linux boot after the last
  page (login prompt, `persist_file`), no watchdog line. The boots' own console text was not read, so GPU
  recoveries and watchdog stops are **not observed**, not observed to be absent; `resets=absent` is `board.sh`'s.
