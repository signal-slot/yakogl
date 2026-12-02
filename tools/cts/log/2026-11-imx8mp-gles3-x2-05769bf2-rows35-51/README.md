<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-05769bf2, rows 35-51 (entries 34-50)

commit 05769bf2c24a00a8c69c608c2310c0edab3f807c

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-02, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-11-imx8mp-gles3-x2-05769bf2-rows35-51`, rows 35-51 of `tools/cts/imx8mp-gles3-tree.txt` (entries 34-50, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261202-1829-es3-05769bf2-rows35-51-851891a6`.

## What ran

Run 2026-12-02, 18:30-19:06 UTC (the board's clock): rows 35-51 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=34-50`), one boot per entry.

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
`records/x2/<YYYYMMDD-HHMM>-es3-05769bf2-rows35-51-<image sha8>`):

```
TREE_ROWS=34-50 TREE_IMAGE=$IMX8MP_OUT/x2/es3-05769bf2/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST [BOARD_UART=$BOARD_UART] \
  tools/cts/imx8mp-gles3-board.sh tree $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh tally $REC
```

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e34 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b087c,000003de,00000000 back_after=81s (kexec-dev: a development run, never a row)
board.sh x2 e35 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0838,0000033c,00000000 back_after=85s (kexec-dev: a development run, never a row)
board.sh x2 e36 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08f8,0000039c,00000000 back_after=85s (kexec-dev: a development run, never a row)
board.sh x2 e37 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b084c,000003c6,00000000 back_after=85s (kexec-dev: a development run, never a row)
board.sh x2 e38 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0880,000003e0,00000000 back_after=90s (kexec-dev: a development run, never a row)
board.sh x2 e39 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0808,000003a4,00000000 back_after=85s (kexec-dev: a development run, never a row)
board.sh x2 e40 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08ac,00000276,00000000 back_after=70s (kexec-dev: a development run, never a row)
board.sh x2 e41 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0820,000003b0,00000000 back_after=85s (kexec-dev: a development run, never a row)
board.sh x2 e42 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0880,00000160,00000000 back_after=52s (kexec-dev: a development run, never a row)
board.sh x2 e43 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0804,00010321,00000000 back_after=71s (kexec-dev: a development run, never a row)
board.sh x2 e44 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08b6,0000027b,00000000 back_after=50s (kexec-dev: a development run, never a row)
board.sh x2 e45 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0870,00080250,00000000 back_after=65s (kexec-dev: a development run, never a row)
board.sh x2 e46 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08a8,000001f4,00000000 back_after=49s (kexec-dev: a development run, never a row)
board.sh x2 e47 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0870,00160242,00000000 back_after=59s (kexec-dev: a development run, never a row)
board.sh x2 e48 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0864,00000252,00000000 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e49 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0800,00000220,00000000 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e50 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08d0,00000288,00000000 back_after=55s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e34 | 0 | done | absent | 81s | - | 0 | 990 | 990 | 0 | 0 | 0 | - |
| e35 | 0 | done | absent | 85s | - | 0 | 828 | 828 | 0 | 0 | 0 | - |
| e36 | 0 | done | absent | 85s | - | 0 | 924 | 924 | 0 | 0 | 0 | - |
| e37 | 0 | done | absent | 85s | - | 0 | 966 | 966 | 0 | 0 | 0 | - |
| e38 | 0 | done | absent | 90s | - | 0 | 992 | 992 | 0 | 0 | 0 | - |
| e39 | 0 | done | absent | 85s | - | 0 | 932 | 932 | 0 | 0 | 0 | - |
| e40 | 0 | done | absent | 70s | - | 0 | 630 | 630 | 0 | 0 | 0 | - |
| e41 | 0 | done | absent | 85s | - | 0 | 944 | 944 | 0 | 0 | 0 | - |
| e42 | 0 | done | absent | 52s | - | 0 | 352 | 352 | 0 | 0 | 0 | - |
| e43 | 0 | done | absent | 71s | - | 1 | 802 | 801 | 1 | 0 | 0 | - |
| e44 | 0 | done | absent | 50s | - | 0 | 635 | 635 | 0 | 0 | 0 | - |
| e45 | 0 | done | absent | 65s | - | 2 | 600 | 592 | 8 | 0 | 0 | - |
| e46 | 0 | done | absent | 49s | - | 0 | 500 | 500 | 0 | 0 | 0 | - |
| e47 | 0 | done | absent | 59s | - | 6 | 600 | 578 | 22 | 0 | 0 | - |
| e48 | 0 | done | absent | 55s | - | 0 | 594 | 594 | 0 | 0 | 0 | - |
| e49 | 0 | done | absent | 55s | - | 0 | 544 | 544 | 0 | 0 | 0 | - |
| e50 | 0 | done | absent | 55s | - | 0 | 648 | 648 | 0 | 0 | 0 | - |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e34: none named
- e35: none named
- e36: none named
- e37: none named
- e38: none named
- e39: none named
- e40: none named
- e41: none named
- e42: none named
- e43: 1 failing: dEQP-GLES3.functional.shaders.precision.int.highp_div_fragment
- e44: none named
- e45: 8 failing: dEQP-GLES3.functional.shaders.random.all_features.fragment.10; crc:df69; dEQP-GLES3.functional.shaders.random.all_features.fragment.17; crc:fadd; dEQP-GLES3.functional.shaders.random.all_features.fragment.42; crc:c152; crc:0ba1; dEQP-GLES3.functional.shaders.random.basic_expression.fragment.38
- e46: none named
- e47: 22 failing: dEQP-GLES3.functional.shaders.random.texture.fragment.1; dEQP-GLES3.functional.shaders.random.texture.fragment.139; dEQP-GLES3.functional.shaders.random.scalar_conversion.combined.87,dEQP-GLES3.functional.shaders.random.texture.fragment.143; dEQP-GLES3.functional.shaders.random.texture.fragment.29; dEQP-GLES3.functional.shaders.random.texture.fragment.40; dEQP-GLES3.functional.shaders.random.texture.fragment.6; dEQP-GLES3.functional.shaders.random.texture.fragment.64; dEQP-GLES3.functional.shaders.random.texture.fragment.70; dEQP-GLES3.functional.shaders.random.texture.fragment.75; dEQP-GLES3.functional.shaders.random.texture.fragment.76; dEQP-GLES3.functional.shaders.random.texture.fragment.78; dEQP-GLES3.functional.shaders.random.texture.fragment.81; dEQP-GLES3.functional.shaders.random.texture.vertex.1; dEQP-GLES3.functional.shaders.random.texture.vertex.18; dEQP-GLES3.functional.shaders.random.texture.vertex.19; dEQP-GLES3.functional.shaders.random.texture.vertex.23; dEQP-GLES3.functional.shaders.random.texture.vertex.29; dEQP-GLES3.functional.shaders.random.texture.vertex.34; dEQP-GLES3.functional.shaders.random.texture.vertex.4; dEQP-GLES3.functional.shaders.random.texture.vertex.45; dEQP-GLES3.functional.shaders.random.texture.vertex.6; dEQP-GLES3.functional.shaders.random.texture.vertex.9
- e48: none named
- e49: none named
- e50: none named

## Console

`BOARD_UART` was unset, so `tools/board.sh` kept no console capture for these boots (nothing from the
console is committed). The X2's UART2 was read instead through the console resource (the console MCP), as
the recipe's X2 section says: after each boot ended, the session searched that boot's console output for
`recovering the GPU` up to the boot's `deqp: summary` line. All 26 boots (17 rows, 9 name pages) were read
this way and each reached its `deqp: summary: <n> cases begun, <n> with a result, 0 without` line with no
`recovering the GPU` line before it: **no GPU recovery, and no watchdog end**. Each boot ended with
`I: sample done (0): resetting the SoC` and U-Boot's `reset cause: watchdog`, which is the image's own reset at
its end, not a WDOG1 expiry. The console totals matched the records for every row (for example e47:
`deqp: done: 578 passed, 22 failed, 0 not supported, 0 warnings, complete=1`).

## Session notes

- Knobs: `X2_PING=ssh X2_KEEP_KEY=1 RUN_BOUND=800` (`RUN_BOUND` is not read on `kexec-dev`), names on
  (one pass, `NAMES` unset; each row's name pages ran right after it), the chain under `timeout` with a
  900 s no-new-output guard (it did not fire). `X2_KEEP_KEY` put the persisted
  `/root/.ssh/authorized_keys` back unchanged at the end.
- The image was rebuilt on this session's host from `05769bf2` (stage 1 VK-GL-CTS `93bca01` in
  `$IMX8MP_OUT/deqp-stage1-gles3`). Its sha256 `851891a6` is byte-identical to the rows01-13 image's. The
  kexec loader and `snvs_lpgpr` were built from the integration tip (`clang -c` plus
  `aarch64-zephyr-elf-ld.bfd`).
- Wall time per boot, from `=== eNN` to its `rc=` line (staging, jump, run and reboot to ssh): e34 123 s,
  e35 95 s, e36 95 s, e37 95 s, e38 101 s, e39 95 s, e40 80 s, e41 94 s, e42 61 s, e43 80 s (+ p0 89 s),
  e44 62 s, e45 75 s (+ p0 71 s, p1 76 s), e46 60 s, e47 68 s (+ p0..p5 65-70 s each), e48 66 s, e49 71 s,
  e50 67 s. Session total 36 min (18:30-19:06 UTC). No entry comes near the 600 s WDOG1 window, so
  none needs a re-split.
- Name pages: every row with fails was named in full (e43 1 page, e45 2, e47 6). Four e45 names are
  `crc:<hex>`: their CRC matches no case of the row's filters in `tools/cts/gles3-mustpass.txt` (the
  failing `random.all_features` cases outside the mustpass). One e47 name is a CRC that matches two cases
  (`random.scalar_conversion.combined.87,random.texture.fragment.143`); it is left as `board.sh` wrote it.
  This name list is identical, entry by entry, to the Verdin's `2026-11-imx8mp-gles3-9bc82915-rows35-51`
  (e43 1, e45 8, e47 22 fails).
- The e47 fails read on the console (`random.texture.vertex.45`, `.6`, `.9`) are `Fail (Failed to compile
  shader)`: the online shader compiler refuses the vertex shader with `an ES 3.00 texture look-up (a shadow
  sampler, an integer result, a gradient, an offset or a cube fetch) is not selected yet`. The session read
  only the tail of each boot's output, not every fail line.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.
