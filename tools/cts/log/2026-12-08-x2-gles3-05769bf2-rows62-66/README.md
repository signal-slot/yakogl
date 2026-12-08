<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-05769bf2, rows 62-66 (entries 61-65)

commit 05769bf2c24a00a8c69c608c2310c0edab3f807c

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-08, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-08-x2-gles3-05769bf2-rows62-66`, rows 62-66 of `tools/cts/imx8mp-gles3-tree.txt` (entries 61-65, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261208-1955-es3-05769bf2-rows62-66-851891a6`.

## What ran

Run 2026-12-08, 19:55-20:01 UTC (the board's clock): rows 62-66 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=61-65`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-05769bf2` (bytes, sha256, file below `$IMX8MP_OUT`):

```
16593552 851891a6c1eb9666e3c8358a4a1ab1449a0219a6b4ff5146e43fa0fb86aca503 x2/es3-05769bf2/zephyr/zephyr.bin
43921832 00b53422e222bfc222932766165cda41a43df7d7edcb8d5cb231db867365e558 x2/es3-05769bf2/zephyr/zephyr.elf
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
`records/x2/<YYYYMMDD-HHMM>-es3-05769bf2-rows62-66-<image sha8>`):

```
TREE_ROWS=61-65 TREE_IMAGE=$IMX8MP_OUT/x2/es3-05769bf2/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST [BOARD_UART=$BOARD_UART] \
  tools/cts/imx8mp-gles3-board.sh tree $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh tally $REC
```

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e61 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0912,55555555,00000005 back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 e62 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0912,55555555,00000005 back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 e63 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0912,55555555,00000005 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e64 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0912,fffff555,0000000f back_after=30s (kexec-dev: a development run, never a row)
board.sh x2 e65 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0912,55555555,00000005 back_after=34s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e61 | 0 | done | absent | 39s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e62 | 0 | done | absent | 39s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e63 | 0 | done | absent | 40s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e64 | 0 | done | absent | 30s | - | 0 | 18 | 6 | 0 | 12 | 0 | 0 |
| e65 | 0 | done | absent | 34s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e61: none named
- e62: none named
- e63: none named
- e64: none named
- e65: none named

## Board times per entry

From the runner's `===` lines (jump to the end of the wait for ssh, the board's clock): e61 153 s (19h55 to 19h58,
the first boot of the session), e62 48 s, e63 48 s, e64 38 s, e65 42 s. All are far inside the 600 s WDOG1 window
(no entry came near it, and none ended by the watchdog: `resets=absent`, every record complete). Pass 1 took 6 minutes;
a second pass of the same five entries (`TREE_ROWS=61-65` without `NAMES=0`, the recipe's name pass) was run too and had no
failing case to name, so it gave the same five lines.

## The not-pass cases

Entry 64 (`texture.filtering.3d.formats.srgb8_*,srgb_*`) has 12 NotSupported cases and no other entry of the slice has
a case that is not Pass. The count table (`results.tsv`) holds counts and the names of failing cases only, so it does not
name them: `cases.tsv` lists the 12 from the UART2 console of that boot (`deqp: NotSupported <case>`, then
`NotSupported (GL_EXT_texture_sRGB_R8 is not supported. at es3fTextureFilteringTests.cpp:75)` for the six `srgb_r8_*`
cases and `GL_EXT_texture_sRGB_RG8 ... :78` for the six `srgb_rg8_*` cases). Those lines were written by hand from what the
console returned (the console MCP, the transcript is not kept in the tree), not by `slices.py cases`; they are the 12 names
of the entry's `srgb_r8_*`/`srgb_rg8_*` filter, which `gles3-mustpass.txt` lists, and the count table's 12 NotSupported agree.
The other six cases of that entry (`srgb8_*`) passed.

## Console

Read through the console resource (`target:x2-console`, UART2 over the tailnet bridge, one reader), not through
`BOARD_UART`, which was unset: the whole session, 256,547 bytes from the first jump to the last reboot, was read back.
It holds, per entry, the Linux crash-route panic (`sysrq: Trigger a crash`, `Starting crashdump kernel...`), the image's
`sample: build tree=05769bf2c table=6c5b8a70`, `deqp: selector 6N`, the case lines, `deqp: done: ...` and
`sample done (0): resetting the SoC`, then U-Boot (`reset cause: watchdog`, the image's own reset) and Linux again.
Searched for `recover`, `WDOG1`, `gc_wdog`, `gpu hang`, `hang detected` and for Zephyr `E:`/`W:` lines about GC, MMU, FE or
IRQ after the first reset: **no GPU recovery and no watchdog stop, none of those lines**. The line `gc_wdog_arm: armed` does
not appear on this board's console (the first GPC line is the first one printed; board.sh's own check reads it from the
image). Every entry ended `deqp: done: ... complete=1`. Note: this image (`zephyr.bin` sha 851891a6...) is a
rebuild of `05769bf2` in a fresh worktree; its table (`5b7a6123...`) and both stage-1 libraries have the sha256 of the earlier
X2 slices of this commit, and `zephyr.bin` differs from theirs (`464ea9ed...`) as the build path is in the binary.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.
