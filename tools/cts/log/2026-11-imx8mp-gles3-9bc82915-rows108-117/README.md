<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-9bc82915, rows 108-117 (entries 107-116)

commit 9bc82915e06367b46e3a62b644dbf2bb659d72ad

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-09, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-11-imx8mp-gles3-9bc82915-rows108-117`, rows 108-117 of `tools/cts/imx8mp-gles3-tree.txt` (entries 107-116, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261209-0220-es3-9bc82915-rows108-117-e031170f`.

## What ran

Run 2026-12-09, 02:20-02:29 UTC (the board's clock): rows 108-117 of `tools/cts/imx8mp-gles3-tree.txt`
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
board.sh x2 e107 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08e0,00000000,00000090 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e108 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08e0,00000000,00000090 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e109 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08e0,00000000,00000090 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e110 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08e0,00000000,00000090 back_after=32s (kexec-dev: a development run, never a row)
board.sh x2 e111 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08e0,00000000,00000090 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e112 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08e0,00000000,00000090 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e113 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08e0,00000000,00000090 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e114 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08e0,00000000,00000090 back_after=32s (kexec-dev: a development run, never a row)
board.sh x2 e115 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08e0,0000006c,00000024 back_after=48s (kexec-dev: a development run, never a row)
board.sh x2 e116 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08e0,00000024,0000006c back_after=41s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e107 | 0 | done | absent | 36s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e108 | 0 | done | absent | 37s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e109 | 0 | done | absent | 37s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e110 | 0 | done | absent | 32s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e111 | 0 | done | absent | 36s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e112 | 0 | done | absent | 37s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e113 | 0 | done | absent | 36s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e114 | 0 | done | absent | 32s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e115 | 0 | done | absent | 48s | - | 0 | 144 | 108 | 0 | 36 | 0 | - |
| e116 | 0 | done | absent | 41s | - | 0 | 144 | 36 | 0 | 108 | 0 | - |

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

## Session notes

- **Board.** The Armadillo-X2 stands in for the Toradex Verdin iMX8M Plus, which has been off the farm since 2026-11-16
  (owner's rule of 2026-11-27). Every number here was measured on the Armadillo-X2, not on the Verdin. The image is
  `9bc82915`'s, built for `armadillo_x2/mimx8ml8/a53` (`IMX8MP_BOARD=x2`, `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`) in a clean
  worktree of the campaign commit with a freshly built stage 1 (VK-GL-CTS 93bca01); `board.sh` read it as
  `YAKOGL_SAMPLE_TREE=9bc82915`, `YAKOGL_SAMPLE_TABLE=6c5b8a70`, Zephyr `af17c0c8aa2a`, footprint 227,909,632 bytes (inside
  the 256 MiB crash window). The runner, the loader `kexec_zephyr` and `snvs_lpgpr` come from the tip (`0c28e7628`).
  The sha256 of this image differs from the one of the `rows14-16` session: c1 asks for one commit, not one image.
- **Runner knobs** (`tools/cts/imx8mp-gles3-board.sh`): `X2_PING=ssh` and `X2_KEEP_KEY=1`, besides `TREE_ROWS=107-116
  NAMES=0`. The host reached the board through an ssh forward only (no ICMP). `X2_KEEP_KEY` found every live key
  already persisted ("nothing to keep") and left the persisted `authorized_keys` as it was.
- **Time.** Ten boots, one per entry, from 02:20 to 02:29 UTC (the host's clock, 8 min 50 s of wall time with staging
  and reads). Per row from the runner log's start line to its rc line: e107 100 s (the first, with the lease and key checks), e108 45 s,
  e109 45 s, e110 39 s, e111 44 s, e112 43 s, e113 44 s, e114 39 s, e115 54 s, e116 47 s. `back_after`
  (jump to ssh) 32-48 s. Every row ended with the image's own reset (`boot_verdict=complete`); no watchdog end, no `not_back`.
- **No pass 2 (failure names).** No row has a Fail, so there is nothing for the name pages to name: `pages` is 0 for every row.
- **Case list.** The tally ran with `DEQP_CASELIST` set to the full dEQP-GLES3 case list: 48,306 names, the `TEST:`
  lines of `dEQP-GLES3-cases.txt` of a `DEQP_TARGET=null` build of VK-GL-CTS 93bca01 (`--deqp-runmode=txt-caselist`).
  No row has a failure name page, so no CRC needed resolving.
- **What the counts say.** 1,440 cases begun, exactly the slice's mustpass count, with no shortfall. 144 Pass, 0 Fail,
  1,296 NotSupported, 0 other, 0 without a result. Entries 107-116 are the `texture.wrap` groups (144 cases each):
  e107-e113 the ASTC formats (`astc_10x10` .. `astc_8x6`, with their `_srgb`), e114 `eac_r11` and its siblings, e115 and
  e116 the ETC1 and ETC2 groups. e107-e114 are NotSupported to the case (144 each: the GC7000UL path of this image
  exposes no ASTC or EAC compressed format to the CTS); e115 passes 108 and e116 36 cases, the rest of each
  NotSupported.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.
