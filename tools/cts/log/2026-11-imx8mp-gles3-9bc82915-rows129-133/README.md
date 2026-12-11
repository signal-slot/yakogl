<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-9bc82915, rows 129-133 (entries 128-132)

commit 9bc82915e06367b46e3a62b644dbf2bb659d72ad

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-11-28, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-11-imx8mp-gles3-9bc82915-rows129-133`, rows 129-133 of `tools/cts/imx8mp-gles3-tree.txt` (entries 128-132, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261128-2036-es3-9bc82915-rows129-133-e031170f`.

## What ran

Run 2026-11-28, 20:46-20:56 UTC (the board's clock): rows 129-133 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=128-132`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-9bc82915` (bytes, sha256, file below `$IMX8MP_OUT`):

```
16443024 e031170f43cf116b0998d8c47a02212a447013d24550550ba5be3720c188bfe8 x2/es3-9bc82915/zephyr/zephyr.bin
41869288 138a5654f7ee00f07d668b3efb3b19d7b852a41dc674a1315fb8c797ab08d02e x2/es3-9bc82915/zephyr/zephyr.elf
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
`records/x2/<YYYYMMDD-HHMM>-es3-9bc82915-rows129-133-<image sha8>`):

```
TREE_ROWS=128-132 TREE_IMAGE=$IMX8MP_OUT/x2/es3-9bc82915/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST [BOARD_UART=$BOARD_UART] \
  tools/cts/imx8mp-gles3-board.sh tree $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh tally $REC
```

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e128 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08b0,000302f5,00000000 back_after=61s (kexec-dev: a development run, never a row)
board.sh x2 e129 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08a6,00000273,00000000 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e130 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08f6,0000031b,00000000 back_after=61s (kexec-dev: a development run, never a row)
board.sh x2 e131 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08da,0000030d,00000000 back_after=121s (kexec-dev: a development run, never a row)
board.sh x2 e132 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08a0,000000f0,00000000 back_after=61s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e128 | 0 | done | absent | 61s | - | 1 | 760 | 757 | 3 | 0 | 0 | - |
| e129 | 0 | done | absent | 55s | - | 0 | 627 | 627 | 0 | 0 | 0 | - |
| e130 | 0 | done | absent | 61s | - | 0 | 795 | 795 | 0 | 0 | 0 | - |
| e131 | 0 | done | absent | 121s | - | 0 | 781 | 781 | 0 | 0 | 0 | - |
| e132 | 0 | done | absent | 61s | - | 0 | 240 | 240 | 0 | 0 | 0 | - |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e128: 3 failing: dEQP-GLES3.functional.uniform_api.random.21; dEQP-GLES3.functional.uniform_api.random.23; dEQP-GLES3.functional.uniform_api.random.83
- e129: none named
- e130: none named
- e131: none named
- e132: none named

## Session notes (by hand)

- **Image.** Rebuilt on the lent task machine from the campaign commit's worktree (stage 1 with `MODULE=gles3`, then
  `IMX8MP_BOARD=x2 imx8mp-deqp-build.sh --gles3 es3-9bc82915 'dEQP-GLES3.info.*' --table tools/cts/imx8mp-gles3-tree.txt`,
  `rc=0`). Its `zephyr.bin` (sha256 prefix `e031170f`) differs from the rows14-16 image (`e6ea1c2b`) by the build path
  strings the recipe names. The loader and `snvs_lpgpr` were built with the Zephyr SDK's `aarch64-zephyr-elf-gcc` and a
  minimal linker script (`-O2 -static -nostdlib -ffreestanding -fno-stack-protector -T`), because the machine has no
  `ld.lld` and no aarch64 Linux gcc; the board accepted `kexec_zephyr` on all six jumps.
- **Knobs.** `X2_PING=ssh` and `X2_KEEP_KEY=1` as in "Running on the Armadillo-X2: the 9bc82915 slices"; the wrapper
  printed `X2_KEEP_KEY: the persisted /root/.ssh/authorized_keys is back as it was` after both passes (the same sha256
  prefix both times). `DEQP_CASELIST` named the full dEQP-GLES3 case list (48,306 names, the `TEST:` lines of
  `dEQP-GLES3-cases.txt` of a `DEQP_TARGET=null` build of VK-GL-CTS 93bca01), at run time and at tally time.
- **Boot timeline per row** (`meta.txt`): `ping lost 9s` every time; ssh back at 54 s for e128, e129, e130, e132 and
  e128-p0 (`back_after` 61, 55, 61, 61, 57 s in the verdict lines) and at 114 s for e131 (`back_after=121s`, the
  slowest of the slice). Every row ended with the image's own reset; no watchdog end, no row near `board.sh`'s 1500 s
  bound. Wall time of pass 1: 20:46:11 to 20:53:52 UTC (staging and reads included); pass 2: 20:54 to 20:56.
- **Counts.** 3,203 cases begun: 3,200 Pass, 3 Fail, 0 NotSupported, 0 other, 0 without a result. The mustpass counts of
  the five entries are 759, 627, 795, 781 and 240 (3,202). e128 began 760, one more, because
  `dEQP-GLES3.functional.uniform_api.random.23` is in the filter `uniform_api.random.*` and not in
  `tools/cts/gles3-mustpass.txt`; it is one of the three Fails. The other four entries began exactly their mustpass count.
- **Pass 2.** Only e128 has fails, so one page of four names (`e128-p0`, `record=594b0a03,423d627f,ffffadf6`) names them.
  The page carries CRC-16s of the case names, and `random.23` resolves only against the full case list (`crc:423d`
  against the mustpass alone), so `results.tsv` was made with `DEQP_CASELIST` set at tally time and names
  `uniform_api.random.21`, `.23` and `.83`; no `crc-resolved.tsv` is needed. A first attempt of pass 2 was refused
  before any jump (`TREE_IMAGE` expanded empty in the shell: `no image`, rc 3; nothing ran on the board).
- **What the counts say.** The host prediction for entries 128-132 (uniform_api and vertex arrays, no colour-target or
  texture-filtering paths) holds: nearly everything passes. The three Fails are three `uniform_api.random` cases.

## Console

not captured, recoveries not observed: `BOARD_UART` was unset, so `tools/board.sh` kept no console
for these boots and GPU recoveries were not observable (`resets=absent` is `board.sh`'s, it does
not count them on this board). The zero-recovery proof of the recipe is missing for every row; this is
reported, not claimed.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.
