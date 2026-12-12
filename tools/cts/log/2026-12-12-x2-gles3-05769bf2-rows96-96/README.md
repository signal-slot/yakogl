<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-05769bf2, rows 96 (entry 95)

commit 05769bf2c24a00a8c69c608c2310c0edab3f807c

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-12, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-12-x2-gles3-05769bf2-rows96-96`, rows 96 of `tools/cts/imx8mp-gles3-tree.txt` (entry 95, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261212-0902-es3-05769bf2-rows96-96-464ea9ed`.

## What ran

Run 2026-12-12, 09:03-09:20 UTC (the board's clock): row 96 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=95-95`), one boot per entry.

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
`records/x2/<YYYYMMDD-HHMM>-es3-05769bf2-rows96-96-<image sha8>`):

```
export IMX8MP_BOARD=x2 TREE_IMAGE=$IMX8MP_OUT/x2/es3-05769bf2/zephyr/zephyr.bin \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1
TREE_ROWS=95 NAMES=0 tools/cts/imx8mp-gles3-board.sh tree $REC     # pass 1: the rows
TREE_ROWS=95 tools/cts/imx8mp-gles3-board.sh tree $REC             # pass 2: the name pages
DEQP_CASELIST=<dEQP-GLES3 case list> IMX8MP_BOARD=x2 BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt \
  tools/cts/imx8mp-gles3-board.sh tally $REC
```

`BOARD_HOST` is named, never its value. `BOARD_UART` was unset (the console lease is the bridge's only client, so
`board.sh` cannot open it); the console was read through the console resource instead ("Console" below).
`DEQP_CASELIST` was the `TEST:` lines (prefix removed) of a `DEQP_TARGET=null` build of VK-GL-CTS `93bca01`
(48,306 names).

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e95 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0884,000e0054,00000000 back_after=62s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e95 | 0 | done | absent | 62s | - | 4 | 98 | 84 | 14 | 0 | 0 | - |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e95: 14 failing: dEQP-GLES3.functional.texture.specification.basic_teximage3d.rg32f_2d_array; dEQP-GLES3.functional.texture.specification.basic_teximage3d.rg32f_3d; dEQP-GLES3.functional.texture.specification.basic_teximage3d.rgb32f_2d_array; dEQP-GLES3.functional.texture.specification.basic_teximage3d.rgb32f_3d; dEQP-GLES3.functional.texture.specification.basic_teximage3d.rgb32i_2d_array; dEQP-GLES3.functional.texture.specification.basic_teximage3d.rgb32i_3d; dEQP-GLES3.functional.texture.specification.basic_teximage3d.rgb32ui_2d_array; dEQP-GLES3.functional.texture.specification.basic_teximage3d.rgb32ui_3d; dEQP-GLES3.functional.texture.specification.basic_teximage3d.rgba32f_2d_array; dEQP-GLES3.functional.texture.specification.basic_teximage3d.rgba32f_3d; dEQP-GLES3.functional.texture.specification.basic_teximage3d.rgba32i_2d_array; dEQP-GLES3.functional.texture.specification.basic_teximage3d.rgba32i_3d; dEQP-GLES3.functional.texture.specification.basic_teximage3d.rgba32ui_2d_array; dEQP-GLES3.functional.texture.specification.basic_teximage3d.rgba32ui_3d

## Console

Read through the console resource (UART2 on the X2's CP2102N through the farm's serial bridge, read only: nothing
was typed). `tools/board.sh` did not save it (`BOARD_UART` unset), so this slice has no capture file and commits no
console text. The bridge buffered every boot of this session; each boot was searched while it was still in the
bridge's 1 MiB buffer, from its `deqp: selector <N>` line on, for the recovery and stop lines
`imx8mp-console-scan.py` counts (`recovering the GPU (`, `recover: GPU reset and re-initialised`, `fence N did not
complete`, `GC7000 stall dump`, `the reset did not take`, `re-init failed`), for `gc_wdog_arm: FAILED`, for the
watchdog's `feeding bound`, and for a `deqp: summary` with cases without a result.

- e95 (the row) and all four page boots (e95-p0..p3, full reruns of the entry): none of those lines. Each boot
  printed `deqp: selector <N>` and the entry's filter, then `deqp: done: 84 passed, 14 failed, 0 not supported, 0
  warnings, complete=1` and `deqp: summary: 98 cases begun, 98 with a result, 0 without`, then `I: sample done (-1):
  resetting the SoC` (the image's own reset; U-Boot then printed `reset cause: watchdog`, which is how that reset
  reads on this board, not a WDOG1 expiry of a hung image).
- GPU recoveries: 0 in five boots. Watchdog stops: none. Resets other than the image's own end-of-run reset: none.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.

## Session notes (plan #265 item s13)

- e95 was the first entry of the session (the hang/watchdog-risk rows were run last in the campaign so a stuck
  board could not hold back the safe rows). It ran clean: no hang, no recovery, no watchdog stop.
- Pass 1 (`NAMES=0`) 09:03-09:07 UTC, one boot; pass 2 (`NAMES` unset, the name pages) 09:15-09:20 UTC, four
  page boots (14 fails, four names a page), every one `rc=0 verdict=done`. Nothing was refused, `not_back` or retried.
- Board time (meta `started` to `ended`, the jump to ssh back included): e95 69 s (back_after 62 s, Linux uptime
  21 s at the read); pages 67, 72, 71 and 71 s. The image itself ran for well under a minute of the 600 s WDOG1 window.
- Image: `es3-05769bf2` built this session from a clean worktree of `05769bf2` (stage 1 from VK-GL-CTS `93bca01`):
  `zephyr.bin` sha256 `464ea9ed`, one of the two byte-different builds of this commit that the plan's `imagesha`
  item accepted (the other is `851891a6`); table conf `5b7a6123` and both stage 1 libraries are the same bytes as
  every other 05769bf2 X2 slice's, and the image names `YAKOGL_SAMPLE_TREE=05769bf2c`.
- The loader and `snvs_lpgpr` were built from the tip with the SDK's `aarch64-zephyr-elf-gcc` and a private linker
  script (`-nostartfiles -T <ld --verbose -m aarch64elf>`); no lld or aarch64 Linux gcc on the lent machine.
- Fails: 14 of 98, all 32-bit-per-channel formats (rg32f, rgb32f/i/ui, rgba32f/i/ui), 2d_array and 3d, the same
  family as rows 91-103. Six of the fourteen (`rg32f_3d`, `rgb32f_3d`, `rgb32i_3d`, `rgb32ui_3d`, `rgba32i_3d`,
  `rgba32ui_3d`) are not in `tools/cts/gles3-mustpass.txt` (the image runs the filter over the full case list:
  98 begun against 69 mustpass cases); their page tokens resolved uniquely against `DEQP_CASELIST`. `results.tsv`
  names all 14; `cases.tsv` (`slices.py cases`, mustpass cases only) holds the other 8.
