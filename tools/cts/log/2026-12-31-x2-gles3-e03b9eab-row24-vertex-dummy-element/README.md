<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-e03b9eab, row 24 (entry 23), with the dummy vertex element

commit e03b9eab1cb2af9723fcfaaea932191b901a9b2e

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-31, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-31-x2-gles3-e03b9eab-row24-vertex-dummy-element`, row 24 of `tools/cts/imx8mp-gles3-tree.txt` (entry 23, counted from 0 as the
selector does), one crash-route kexec, from the origin/main commit above. The Toradex Verdin iMX8M Plus is off
the farm; by the owner's decision of 2026-11-27 kexec-dev runs (board.sh's `DEV`, "never a row") are recorded as
rows. This is not a slice of the declared campaign: `slice.txt` says `variant=vertex-dummy-element`, so the default
X2 GLES3 state does not take its cases. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261231-0451-es3-e03b9eab-row24-aa4b9032`.

## What ran

Run 2026-12-31, 04:51-04:53 UTC (the board's clock): row 24 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=23`), one boot.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-e03b9eab` (bytes, sha256, file below `$IMX8MP_OUT`):

```
17250344 aa4b9032f3b42e693f304be2bd3fc54167ce54f1c3543422f5ae1a06e89539ee x2/es3-e03b9eab/zephyr/zephyr.bin
53706400 3980bc0d364a6bd24886b23722fe5f2e0898e6dd65d96632341aebcbda9a7494 x2/es3-e03b9eab/zephyr/zephyr.elf
38164 684af7b817e09427e4f94402000952890b0186681db2b358f623c8d3cd809c75 x2/es3-e03b9eab.table.conf
132944 a6268a5ced4776571545147220ba2520c97c103b71d2bd9708970810ede01ea7 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732364 ee053c084bd86f8daeea8fb714b9e03c20365dcdf3167ba1c71722bce07833af deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
Memory region         Used Size  Region Size  %age Used
           FLASH:           0 B          0 B
             RAM:     203724 KB       256 MB     77.71%
```

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit e03b9eab1cb2af9723fcfaaea932191b901a9b2e --out $IMX8MP_OUT`: 13 `ok` lines, `preflight: all ok`.

The image is the recipe's default X2 GLES3 image, which has `CONFIG_YAKOGL_MSAA_FBO=y` at this commit
(`imx8mp-deqp-build.sh`, `MSAA_FBO`); the baseline's image had not. Stage 1 and the image were built on the task
machine from a clean detached worktree of the commit. `zephyr.bin` holds the watchdog marker `gc_wdog_arm: armed`.
The loader and the record tool (`X2_TOOLS`) are that commit's `driver/tools/kexec-zephyr`, compiled with clang and
linked with the Zephyr SDK's ld.

The run, one jump, knob names only (values come from the environment; `$REC` is the records directory above):

```
TREE_ROWS=23 NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-e03b9eab/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 X2_TOOLS=<loader dir> \
  X2_CONSOLE_LOG=<empty file> timeout 1800 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
python3 -I tools/console_unescape.py --since 0 --json < <the console tool's serial_read reply> > <capture>
python3 -I tools/cts/x2-console-split.py <capture> $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC      # then --check: clean
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
```

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e23 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08de,000001e5,0000002a back_after=61s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e23 | 0 | done | 0 | 61s | - | 0 | 527 | 485 | 0 | 42 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e23: none named

## Console

Captured, and only read. The lease's console tool held the bridge's one connection, so `board.sh` had an empty
`X2_CONSOLE_LOG` and printed `resets=unread` while it ran; the verdict line above is `board.sh x2 tally`'s, recomputed
after the split. The capture is one `serial_read` reply from offset 0 (before the jump) to 185567 (after Linux's login
prompt), not truncated. The console is not copied into the slice (it prints addresses).

- `tools/cts/imx8mp-console-scan.py`: `row 23 ... results 527 recoveries 0`, with its finish line. The console has no
  `GC7000 stall dump`, no `did not complete` and no `recover:` line.
- The entry ends `deqp: summary: 527 cases begun, 527 with a result, 0 without`, then
  `I: sample done (0): resetting the SoC`: the image's own reset, not the watchdog's expiry.

## Against the baseline

Baseline: `2026-12-30-x2-gles3-622b54b4-rows03-07p24-26`, entry 23, `rc=4 verdict=done_with_resets resets=2`. Its GPU
recovered at fence 399, during `negative_api.vertex_array.draw_elements_instanced_invalid_program`, and at fence 404,
during `negative_api.vertex_array.gen_vertex_arrays`. Here neither happens: no recovery, and both cases report Pass, as
they did there.

The two runs have the same 527 cases. No case got worse; 22 changed status, all to Pass:

- NotSupported to Pass: the 16 cases of `multisample.fbo_4_samples` (the baseline's image offered one sample).
- Fail to Pass: `multisample.fbo_max_samples.proportionality_alpha_to_coverage`, `proportionality_sample_coverage`,
  `proportionality_sample_coverage_inverted` and `sample_coverage_invert`;
  `negative_api.buffer.blit_framebuffer_multisample` and `read_pixels_fbo_format_mismatch`.

These 22 are not the dummy element's doing: all of them already pass in `2026-12-30-x2-gles3-4821b037-msaa`, an
`MSAA_FBO=1` image of a commit without that change. What is not Pass now is NotSupported in both runs:
`multisample.default_framebuffer`, `multisample.fbo_8_samples`, four `negative_api.fragment` cases
(GL_EXT_draw_buffers_indexed) and six `pbo.renderbuffer` float formats.

What the comparison does not separate: this commit has the dummy vertex element (`aaab27fdd`), but also the other
changes of main since 622b54b4 (depth and multisample storage among them) and the multisample default. The run shows
that the recoveries are gone at this commit; that the dummy element alone ended them is the expected reading, not
isolated by an image that differs in that change only. It is one run; by its README,
the baseline's two recoveries came in the same cases at the same fences in the 5b091df8 campaign too.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of the
entry with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
