<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-9bc82915, rows 65-67 (entries 64-66)

commit 9bc82915e06367b46e3a62b644dbf2bb659d72ad

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-01, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-11-imx8mp-gles3-9bc82915-rows65-67`, rows 65-67 of `tools/cts/imx8mp-gles3-tree.txt` (entries 64-66, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261201-2040-es3-9bc82915-rows65-67-e031170f`.

## What ran

Run 2026-12-01, 20:40-20:44 UTC (the board's clock): rows 65-67 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=64-66`), one boot per entry.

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
`records/x2/<YYYYMMDD-HHMM>-es3-9bc82915-rows65-67-<image sha8>`):

```
TREE_ROWS=64-66 TREE_IMAGE=$IMX8MP_OUT/x2/es3-9bc82915/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST [BOARD_UART=$BOARD_UART] \
  tools/cts/imx8mp-gles3-board.sh tree $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh tally $REC
```

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e64 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0912,fffff555,0000000f back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e65 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0912,55555555,00000005 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e66 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b090c,00555555,00000000 back_after=35s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e64 | 0 | done | absent | 35s | - | 0 | 18 | 6 | 0 | 12 | 0 | 0 |
| e65 | 0 | done | absent | 36s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e66 | 0 | done | absent | 35s | - | 0 | 12 | 12 | 0 | 0 | 0 | 0 |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e64: none named
- e65: none named
- e66: none named

## Console

Not captured by `tools/board.sh`, recoveries not counted: `BOARD_UART` was unset, so `tools/board.sh` kept no console
for these boots and GPU recoveries were not observable (`resets=absent` is `board.sh`'s, it does
not count them on this board). The zero-recovery proof of the recipe is missing for every row; this is
reported, not claimed.

## Session notes (the split of s62)

- **Why this slice exists.** Plan #410's item s62 (entries 61-66, 3D-texture filtering) ran 1,732 minutes without
  finishing. It was split into s62a (entries 61-63) and this slice, s62b (entries 64-66), each run one entry per
  invocation under a 60-minute wall-clock limit, with the X2 console watched for a stall of 10 minutes.
  Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.
- **No hang.** All three entries came back inside 36 s of the jump, ended on the image's own reset
  (`sample done (0): resetting the SoC` on the console for e64), and no limit or stall rule fired. No case
  is named as hanging, no board reset was made, and nothing was excluded from any filter. The 60-minute and
  10-minute rules were never needed; every entry took about a minute of wall time, including staging.
  The whole session (three invocations, e64 at 20:40:43, e66 back at 20:43:28 on the board's clock) took under 4 minutes.
- **Console.** Read through connected's serial lease while e64 ran (read only, nothing typed). It showed the
  image stamp `sample: build tree=9bc82915e table=6c5b8a70`, `deqp: selector 64`, the entry's case filter
  `...filtering.3d.formats.srgb8_*,...formats.srgb_*`, one `deqp: <status> <case>` line per case,
  `deqp: done: 6 passed, 0 failed, 12 not supported, 0 warnings, complete=1`, `deqp: summary: 18 cases begun, 18
  with a result, 0 without`, then the SoC reset and Linux's boot. e65 and e66 were not read from the console.
  There is no `console-scan.txt`.
- **Image.** Built for `armadillo_x2/mimx8ml8/a53` (`IMX8MP_BOARD=x2`) in a clean worktree of `9bc82915` on this
  session's host, stage 1 built there too (the libraries' shas are those of the recipe's `9bc82915` stage 1).
  `zephyr.bin` 16,443,024 bytes, sha256 `e031170f...`; it differs from the `rows14-16` image (`c7bda171...`)
  because the stage 1 directory path of the two hosts differs (the libraries carry their source paths).
  The stamp is `tree 9bc82915 table 6c5b8a70`, Zephyr `af17c0c8aa2a`.
  The loader and `snvs_lpgpr` were built with the Zephyr SDK's aarch64 gcc and a minimal linker script, not a
  Linux toolchain (none on the host).
- **Runner knobs.** `X2_PING=ssh X2_KEEP_KEY=1`, `NAMES=0`, `TREE_ROWS=64`, then `65`, then `66`, one
  invocation each. The wrapper persisted the session's key lines and put the persisted copy back after each.
- **Results.** e64 (`formats.srgb8_*`, `formats.srgb_*`): 18 begun, 6 Pass (the `srgb8_alpha8` cases),
  12 NotSupported (`srgb_r8` and `srgb_rg8`: `GL_EXT_texture_sRGB_R8` / `_RG8` is not supported). e65 (`sizes.128x32x64_*`,
  `32x64x16_*`, `3x7x5_*`): 18 begun, 18 Pass. e66 (`sizes.4x8x8_*`, `63x63x63_*`): 12 begun, 12 Pass; the entry's
  mustpass count is 8, so its filters begin 4 cases outside `gles3-mustpass.txt`, and begun is not below the mustpass
  count (no shortfall). 48 begun, 36 Pass, 0 Fail, 12 NotSupported, 0 without a result. No Fail, so no failing name is
  needed, no pass 2 ran, and no `crc-resolved.tsv` is needed. The `DEQP_CASELIST` full list was not available
  on this host; with no failing CRC to resolve it changes nothing in `results.tsv`.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.
