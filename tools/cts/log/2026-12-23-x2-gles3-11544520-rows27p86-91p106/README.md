<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-11544520, rows 27, 86-91, 106 (entries 26, 85-90, 105)

commit 115445207eca77ddb79a9144f2e23cd54060c90d

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-23, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-23-x2-gles3-11544520-rows27p86-91p106`, rows 27, 86-91, 106 of `tools/cts/imx8mp-gles3-tree.txt` (entries 26, 85-90, 105, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261223-2047-es3-11544520-rerun3-798e4386`.

## What ran

Run 2026-12-23, 20:47-21:09 UTC (the board's clock): rows 27, 86-91, 106 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=26,85-90,105`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-11544520` (bytes, sha256, file below `$IMX8MP_OUT`):

```
17158984 798e4386a0b7252cbaf49b0b038796654f73bd27f35c681043e639706e5da3fb x2/es3-11544520/zephyr/zephyr.bin
52507720 b5ecbc3a4f800810d60846303c6b57b41f443c9ade9d641283eba69ad273c79f x2/es3-11544520/zephyr/zephyr.elf
38164 5b7a612379058051e8be1d1983829e7c13254e817289282fe6e38f99bbedb82f x2/es3-11544520.table.conf
132944 2fff51840518bd589eb2eaa700bacc120b365448b2ac0ada7bcdccf2bf5bb2e8 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732236 7b842c954d403450601f75fe245b47581233cc870a778598800065b41a0885cc deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
Memory region         Used Size  Region Size  %age Used
           FLASH:           0 B          0 B
             RAM:     203504 KB       256 MB     77.63%
```

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit 115445207eca77ddb79a9144f2e23cd54060c90d --out $IMX8MP_OUT`: 13 `ok` lines, `preflight: all ok`.

The run, knob names only (values come from the environment; `$REC` is
`records/x2/20261223-2047-es3-11544520-rerun3-798e4386`, gitignored), one call per entry (`N` = 85, 86, 87, 88,
89, 90, 105, 26, in order; the next call started only after the previous one ended with wrapper rc 0 or 4):

```
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-11544520/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST BOARD_UART=$BOARD_UART X2_PING=ssh X2_KEEP_KEY=1 \
  timeout 3600 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
```

- The scope is the x2-gles3-rerun3 item of plan #432 (issue #24): the texture.shadow entries 85-90 (rule
  `gc-shadow-compiler`), entry 105 (rule `gc-pool-oom-cube4`) and entry 26 (rule `gc-precision-watchdog-end`),
  rerun at the origin/main tip of the session's start.
- Entry 26 ran unsplit: the split of `shaders.builtin_functions.precision` (step 16 of the recipe) renumbers the
  table and needs a committed change of `tools/cts/imx8mp-gles3-gen.py` and the table, which this slice does not make.
- `BOARD_UART` was the console bridge's RFC 2217 address, so `board.sh` captured each boot's console itself.
- `NAMES=0`: no name-page boots; every case's status comes from its console line.
- No entry needed the host `timeout`. ssh came back by itself after every reset; nothing was typed into the
  console; nothing on the board was written outside the tmpfs `/tmp/yakogl-kexec`, apart from board.sh's own
  lease file and the kept key (`X2_KEEP_KEY=1`: after every entry the persisted `authorized_keys` was put back as
  it was).
- The image was built on the task machine at the commit above (stage 1 from the dependency cache's VK-GL-CTS tree
  at its pin, then `IMX8MP_BOARD=x2 tools/cts/imx8mp-deqp-build.sh --gles3 es3-11544520 'dEQP-GLES3.info.*'
  --table tools/cts/imx8mp-gles3-tree.txt`, rc=0). The loader and the record tool were compiled with clang
  (`--target=aarch64-linux-gnu`, the README's flags) and linked with the Zephyr SDK's
  `aarch64-zephyr-elf-ld.bfd -m aarch64elf`, outside the tree.

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e26 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0815,0000022a,00000000 back_after=682s (kexec-dev: a development run, never a row)
board.sh x2 e85 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00480000,00000000 back_after=48s (kexec-dev: a development run, never a row)
board.sh x2 e86 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00480000,00000000 back_after=44s (kexec-dev: a development run, never a row)
board.sh x2 e87 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00480000,00000000 back_after=49s (kexec-dev: a development run, never a row)
board.sh x2 e88 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00480000,00000000 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e89 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00480000,00000000 back_after=59s (kexec-dev: a development run, never a row)
board.sh x2 e90 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00480000,00000000 back_after=48s (kexec-dev: a development run, never a row)
board.sh x2 e105 rc=4 verdict=done_stopped boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08dc,0000008d,00010000 back_after=129s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e26 | 0 | done | 0 | 682s | - | 0 | 554 | 554 | 0 | 0 | 0 | - |
| e85 | 0 | done | 0 | 48s | - | 0 | 72 | 0 | 72 | 0 | 0 | - |
| e86 | 0 | done | 0 | 44s | - | 0 | 72 | 0 | 72 | 0 | 0 | - |
| e87 | 0 | done | 0 | 49s | - | 0 | 72 | 0 | 72 | 0 | 0 | - |
| e88 | 0 | done | 0 | 41s | - | 0 | 72 | 0 | 72 | 0 | 0 | - |
| e89 | 0 | done | 0 | 59s | - | 0 | 72 | 0 | 72 | 0 | 0 | - |
| e90 | 0 | done | 0 | 48s | - | 0 | 72 | 0 | 72 | 0 | 0 | - |
| e105 | 4 | done_stopped | 0 | 129s | - | 0 | 142 | 141 | 0 | 0 | 1 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e26: none named
- e85: none named
- e86: none named
- e87: none named
- e88: none named
- e89: none named
- e90: none named
- e105: none named

## Resets and hangs

- e105 (`verdict=done_stopped`): dEQP ended the session itself after
  `dEQP-GLES3.functional.texture.units.all_units.only_cube.1` returned ResourceError (`Draw: glGetError() returned
  GL_OUT_OF_MEMORY at es3fTextureUnitTests.cpp:1184`; `deqp: done: ... complete=0`); the cases of entry 105 after
  it never began and are NoResult in `cases.tsv`. The image's own SoC reset ended the boot.
- WDOG1 e26: the entry ended on a WDOG1 reset (rc=0 verdict=done resets=0 back_after=682s); last case dEQP-GLES3.functional.shaders.builtin_functions.precision.reflect.highp_fragment.vec2

## Console

Captured by `board.sh` (`BOARD_UART`), one `console.txt` per run under `$REC`.
`tools/cts/imx8mp-console-scan.py` over the eight consoles: `recoveries 0` on every row; a finish line
(`deqp: summary: N cases begun, N with a result, 0 without`) on every row but entry 26, whose console ends with
`gc_wdog_arm: feeding bound of 600 s over; WDOG1 resets the SoC within 60000 ms` and the scan's
`!! NO FINISH row 26 (watchdog end)`, last result
`dEQP-GLES3.functional.shaders.builtin_functions.precision.reflect.highp_fragment.vec2`: its cases after that one
are NoResult in `cases.tsv`. The other seven entries ended by the image's own reset
(`I: sample done (-1): resetting the SoC`). No `GC7000 stall dump` and no `recover:` line. Linux came back to its
login prompt after each entry.

Every case of entries 85-90 (texture.shadow) has a result and Fails with `Image verification failed`: no compile
refusal is left in them.

The console files are not copied here, because they print addresses. `cases.tsv` holds every case's status.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
