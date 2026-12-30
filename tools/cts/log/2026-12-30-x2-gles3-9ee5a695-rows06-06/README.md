<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-9ee5a695, rows 6 (entry 5)

commit 9ee5a6955ed65564d772e58023292dda4447cd52

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-30, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-30-x2-gles3-9ee5a695-rows06-06`, rows 6 of `tools/cts/imx8mp-gles3-tree.txt` (entry 5, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261230-2233-es3-9ee5a695-rows06-06-e24e815e`.

## What ran

Run 2026-12-30, 22:33-22:34 UTC (the board's clock): row 6 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=5-5`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-9ee5a695` (bytes, sha256, file below `$IMX8MP_OUT`):

```
17210152 e24e815e34fad7f0ef00e253e5561aa628d53ff090dc6147f0bf54efc4cb6193 x2/es3-9ee5a695/zephyr/zephyr.bin
53254504 31b736122d5a69f1d670600637253dc9d125dff8f63929670f254bd9350c8e5b x2/es3-9ee5a695/zephyr/zephyr.elf
38164 684af7b817e09427e4f94402000952890b0186681db2b358f623c8d3cd809c75 x2/es3-9ee5a695.table.conf
132944 2fff51840518bd589eb2eaa700bacc120b365448b2ac0ada7bcdccf2bf5bb2e8 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732236 7b842c954d403450601f75fe245b47581233cc870a778598800065b41a0885cc deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
Memory region         Used Size  Region Size  %age Used
           FLASH:           0 B          0 B
             RAM:     203636 KB       256 MB     77.68%
```

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit 9ee5a6955ed65564d772e58023292dda4447cd52 --out $IMX8MP_OUT`: 13 `ok` lines, `preflight: all ok`.

The run, knob names only (values come from the environment; `$REC` is
`records/x2/<YYYYMMDD-HHMM>-es3-9ee5a695-rows06-06-<image sha8>`):

```
TREE_ROWS=5-5 TREE_IMAGE=$IMX8MP_OUT/x2/es3-9ee5a695/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST [BOARD_UART=$BOARD_UART] \
  tools/cts/imx8mp-gles3-board.sh tree $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh tally $REC
```

The wrapper also had `NAMES=0`, `X2_PING=ssh`, `X2_KEEP_KEY=1`, `X2_TOOLS=<loader dir>` and a host `timeout 3600`.
`BOARD_UART` was set for the run and unset only for the preflight. `NAMES=0`: no name-page boots, the console names
every case. Between run and tally, `imx8mp-gles3-redact.py --fix $REC` ran (then `--check`: clean).

`BOARD_HOST` and `BOARD_UART` are named, never their values.

Plan #623 (issue #24), item x2-blit-rows: the entry with `fbo.blit.depth_stencil.*`, with owned tiled storage as the
default. The commit contains, each checked with `git merge-base --is-ancestor`, `7eb1c94c1` (an owned depth image
starts on a page) and `821304e8c` (a window's owned depth and stencil is row-linear, for the draw and for the blit).
The image is the ordinary table image: `# CONFIG_YAKOGL_MSAA_FBO is not set`. It was built on the task machine from a
clean worktree of the commit, stage 1 included (VK-GL-CTS at its pin `93bca01`).

Row 9 (`fbo.invalidate.*`) is not in this slice: `2026-12-30-x2-gles3-fd3e9bb6-rows08-10p19-21p25` holds it, at a
commit with `7eb1c94c1` but without `821304e8c`.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e05 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08de,000000e1,0000002e back_after=52s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e5 | 0 | done | 0 | 52s | - | 0 | 271 | 225 | 0 | 46 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e5: none named

## Console

The console was read. GPU recoveries per entry, from the verdict lines' `resets=`:
e5 0.

Captured by `board.sh x2` itself, from before the jump to Linux's return (not copied into the slice: it prints
addresses). `tools/cts/imx8mp-console-scan.py`: `recoveries 0`, no `NO FINISH` line. The entry ran whole
(`deqp: summary: 271 cases begun, 271 with a result, 0 without`) and ended by the image's own SoC reset.

Nothing fails. What is NotSupported, by group, with the console's message:

- `fbo.blit.conversion.*` and `fbo.blit.default_framebuffer.*`: "Format not supported".
- `fbo.blit.depth_stencil.*`: "Separate depth and stencil buffers not supported".

Against `2026-12-30-x2-gles3-622b54b4-rows03-07p24-26`, the newest earlier slice of this row, no case differs in
status or message.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
