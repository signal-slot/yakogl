<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-9bc82915, rows 108-117 (entries 107-116)

commit 9bc82915e06367b46e3a62b644dbf2bb659d72ad

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-01, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-11-imx8mp-gles3-9bc82915-rows108-117`, rows 108-117 of `tools/cts/imx8mp-gles3-tree.txt` (entries 107-116, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261201-0157-es3-9bc82915-rows108-117-e031170f`.

## What ran

Run 2026-12-01, 01:57-02:06 UTC (the board's clock): rows 108-117 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=107-116`), one boot per entry.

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
`records/x2/<YYYYMMDD-HHMM>-es3-9bc82915-rows108-117-<image sha8>`):

```
TREE_ROWS=107-116 TREE_IMAGE=$IMX8MP_OUT/x2/es3-9bc82915/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST [BOARD_UART=$BOARD_UART] \
  tools/cts/imx8mp-gles3-board.sh tree $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh tally $REC
```

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e107 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08e0,00000000,00000090 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e108 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08e0,00000000,00000090 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e109 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08e0,00000000,00000090 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e110 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08e0,00000000,00000090 back_after=33s (kexec-dev: a development run, never a row)
board.sh x2 e111 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08e0,00000000,00000090 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e112 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08e0,00000000,00000090 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e113 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08e0,00000000,00000090 back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 e114 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08e0,00000000,00000090 back_after=38s (kexec-dev: a development run, never a row)
board.sh x2 e115 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08e0,0000006c,00000024 back_after=49s (kexec-dev: a development run, never a row)
board.sh x2 e116 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08e0,00000024,0000006c back_after=39s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e107 | 0 | done | absent | 37s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e108 | 0 | done | absent | 37s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e109 | 0 | done | absent | 37s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e110 | 0 | done | absent | 33s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e111 | 0 | done | absent | 37s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e112 | 0 | done | absent | 37s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e113 | 0 | done | absent | 39s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e114 | 0 | done | absent | 38s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e115 | 0 | done | absent | 49s | - | 0 | 144 | 108 | 0 | 36 | 0 | - |
| e116 | 0 | done | absent | 39s | - | 0 | 144 | 36 | 0 | 108 | 0 | - |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e107: none named
- e108: none named
- e109: none named
- e110: none named
- e111: none named
- e112: none named
- e113: none named
- e114: none named
- e115: none named
- e116: none named

## Console

not captured, recoveries not observed: `BOARD_UART` was unset, so `tools/board.sh` kept no console
for these boots and GPU recoveries were not observable (`resets=absent` is `board.sh`'s, it does
not count them on this board). The zero-recovery proof of the recipe is missing for every row; this is
reported, not claimed.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.

## Session notes

- **Knobs.** `X2_PING=ssh` and `X2_KEEP_KEY=1` (the board is reached through an ssh forward), `BOARD_BOOT`
  unset (the X2's only boot route is `kexec-dev`), `DEQP_CASELIST` set to the full dEQP-GLES3 case list
  (48,306 `TEST:` names, `dEQP-GLES3-cases.txt` of a `DEQP_TARGET=null` build of VK-GL-CTS 93bca01).
  All ten entries' filters select 144 cases each, all in `tools/cts/gles3-mustpass.txt`, so no CRC of this slice
  resolves outside the mustpass and no `crc-resolved.tsv` is needed.
- **Build.** The image was built on the session host at the campaign commit (`IMX8MP_BOARD=x2`,
  `imx8mp-deqp-build.sh --gles3`, stage 1 from `imx8mp-deqp-stage1.sh gles3`, 453 steps, `rc=0`). The two stage 1
  libraries have the shas of the Verdin slices; the host's `zephyr.bin` differs from the `rows14-16` image
  (`c7bda171…`) because it embeds the stage 1 path. The loader and `snvs_lpgpr` were linked with clang
  (`--target=aarch64-linux-gnu`, lld) with the recipe's flags: the Zephyr SDK's `aarch64-zephyr-elf-gcc` links them
  into the wrong layout (its default linker script) and is not usable for this.
- **Timeline.** Pass 1 ran 01:57-02:06 UTC: every row `rc=0 verdict=done boot_verdict=complete resets=absent`,
  `back_after` 33-49 s, 40-60 s a row from jump to the next jump (45 s typical). Total wall time of the ten rows
  8 min 33 s, against the planner's 2,880 s (48 min): the entries are almost all NotSupported and finish at once.
- **No pass 2.** No entry has a Fail, so no failure-name page ran.
- **What the counts say.** 1,440 cases begun, exactly the slice's mustpass count, no shortfall. 144 Pass, 0 Fail,
  1,296 NotSupported, 0 other, 0 without a result. The eight ASTC entries (e107-e114) and the compressed formats
  of e115 and e116 are mostly NotSupported on the GC7000UL (the driver's compressed-format list; not analysed here):
  e107-e114 144 of 144 NotSupported; e115 108 Pass, 36 NotSupported; e116 36 Pass, 108 NotSupported.
- **Console.** The console lease was held by the session but `BOARD_UART` was not set (the bridge cannot be
  opened by `board.sh` when the lease is the only client), as for `rows14-16`.
