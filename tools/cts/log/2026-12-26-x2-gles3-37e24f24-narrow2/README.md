<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-37e24f24, rows 10, 20 (entries 9, 19)

commit 37e24f24631fe3ad2af9d7bd3b0effbf351cba4b

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-26, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-26-x2-gles3-37e24f24-narrow2`, rows 10, 20 of `tools/cts/imx8mp-gles3-tree.txt` (entries 9, 19, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/narrow2-combined`.

## What ran

Run 2026-12-26, 02:50-02:53 UTC (the board's clock): rows 10, 20 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=9`, then `TREE_ROWS=19`, one call per entry, `NAMES=0`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-37e24f24` (bytes, sha256, file below `$IMX8MP_OUT`):

```
17175504 8ee0666564f8c36d70a84180c53b531ce04cc9e34e5aa65916d0590db83da588 x2/es3-37e24f24/zephyr/zephyr.bin
52782672 06502761b2ee0c1770637986e95312b39fdbf8d1d138fd8fd79b5db069de9d48 x2/es3-37e24f24/zephyr/zephyr.elf
38164 5b7a612379058051e8be1d1983829e7c13254e817289282fe6e38f99bbedb82f x2/es3-37e24f24.table.conf
132944 2fff51840518bd589eb2eaa700bacc120b365448b2ac0ada7bcdccf2bf5bb2e8 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732236 7b842c954d403450601f75fe245b47581233cc870a778598800065b41a0885cc deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
Memory region         Used Size  Region Size  %age Used
           FLASH:           0 B          0 B
             RAM:     203600 KB       256 MB     77.67%
```

The run, knob names only (values come from the environment; `$REC` is
`records/x2/<YYYYMMDD-HHMM>-es3-37e24f24-narrow2-<image sha8>`):

```
TREE_ROWS=9,19 TREE_IMAGE=$IMX8MP_OUT/x2/es3-37e24f24/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST BOARD_UART=$BOARD_UART X2_PING=ssh X2_KEEP_KEY=1 NAMES=0 \
  tools/cts/imx8mp-gles3-board.sh tree $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh tally $REC
```

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e09 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00260129,00000041 back_after=70s (kexec-dev: a development run, never a row)
board.sh x2 e19 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0830,00000108,00000030 back_after=39s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e9 | 0 | done | 0 | 70s | - | 0 | 400 | 297 | 38 | 65 | 0 | - |
| e19 | 0 | done | 0 | 39s | - | 0 | 312 | 264 | 0 | 48 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e9: none named (`NAMES=0`; the failing cases are on the console, above)
- e19: none named

## Console

Captured by `board.sh` (`BOARD_UART` was the console bridge's RFC 2217 address), one `console.txt` per entry under `$REC`.
`tools/cts/imx8mp-console-scan.py` over them: `recoveries 0` for e9 and e19, and the finish line
(`deqp: summary: N cases begun, N with a result, 0 without`) for both. No `GC7000 stall dump` and no
`recover:` line. Each entry ended by the image's own SoC reset and Linux came back to ssh after it. The lease's
console tool was not used.

The console files are not copied here, because they print addresses. `cases.tsv` holds every case's status.

Not-pass cases (case prefix, 38 in all, all in e9; e19 has none):

- `fbo.msaa.{2_samples,4_samples}.*` (34 cases): Fail; family rc8-blit-msaa (`dEQP-GLES3.functional.fbo.msaa.*`), recorded only.
- `fbo.render.shared_colorbuffer.tex2d_rg16f`, `...tex2d_rg16f_depth_rbo_depth24_stencil8`,
  `...tex2d_rg16f_depth_stencil_rbo_depth24_stencil8` and `fbo.render.shared_colorbuffer_clear.tex2d_rg16f`:
  Fail; RG16F, family gc-16f-readback (it lists the `rbo_rg16f` forms of the same pattern), recorded only.

Every `fbo.render.recreate_color.*`, `fbo.render.shared_colorbuffer.*` and `fbo.render.shared_colorbuffer_clear.*`
case of the gc-narrow-target rule file (r8, rg8, rgb8, rgb565) and `fragment_out.basic.fixed.r8_highp_float` pass.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
