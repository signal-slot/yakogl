<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-fd3e9bb6, rows 8-10, 19-21, 25 (entries 7-9, 18-20, 24)

commit fd3e9bb660f9cefe2ee88d1bcb987fc0bfe64043

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-30, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-30-x2-gles3-fd3e9bb6-rows08-10p19-21p25`, rows 8-10, 19-21, 25 of `tools/cts/imx8mp-gles3-tree.txt` (entries 7-9, 18-20, 24, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261230-1451-es3-fd3e9bb6-rows08-10p19-21p25-da1232a6`.

## What ran

Run 2026-12-30, 14:51-15:01 UTC (the board's clock): rows 8-10, 19-21, 25 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=7-9,18-20,24`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-fd3e9bb6` (bytes, sha256, file below `$IMX8MP_OUT`):

```
17197864 da1232a6cb74d471f7393eb43d9118220097ef8bf03e6038d5fca24fb20e1709 x2/es3-fd3e9bb6/zephyr/zephyr.bin
53107440 ca2a9de02f9bc6d860076a90bec7a7cd55ad9965dc910b4ee09fd58f78e9242c x2/es3-fd3e9bb6/zephyr/zephyr.elf
38164 684af7b817e09427e4f94402000952890b0186681db2b358f623c8d3cd809c75 x2/es3-fd3e9bb6.table.conf
132944 2fff51840518bd589eb2eaa700bacc120b365448b2ac0ada7bcdccf2bf5bb2e8 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732236 7b842c954d403450601f75fe245b47581233cc870a778598800065b41a0885cc deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
Memory region         Used Size  Region Size  %age Used
           FLASH:           0 B          0 B
             RAM:     203624 KB       256 MB     77.68%
```

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit fd3e9bb660f9cefe2ee88d1bcb987fc0bfe64043 --out $IMX8MP_OUT`: 13 `ok` lines, `preflight: all ok`.

Plan #626 (issue #24), item x2-owned-rerun: the entries of the bc386263 slice and rows 8, 9 and 25, at the newest
commit of origin/main when the session began. It contains both owned-storage fixes, each checked with
`git merge-base --is-ancestor`: `daf5c4660` (owned storage of 8- and 16-byte texels gets the page-aligned base it
asks for, `tests/gc_owned_base_align.rs`) and `7eb1c94c1` (an owned depth image starts on a page,
`tests/gc_owned_depth_pictures.rs`). `TREE_ROWS=24` is the entry with `rasterization.*`, the line cases of
`tools/cts/x2-gles3-families/gc-line-interpolation.txt`.

The image was built on the task machine from a clean worktree of the commit: `IMX8MP_BOARD=x2 DEQP_MODULE=gles3
tools/cts/imx8mp-deqp-stage1.sh gles3` (rc=0, VK-GL-CTS at its pin `93bca01` given as `CTS`), then `IMX8MP_BOARD=x2
tools/cts/imx8mp-deqp-build.sh --gles3 es3-fd3e9bb6 'dEQP-GLES3.info.*' --table tools/cts/imx8mp-gles3-tree.txt`
(rc=0, `check-deqp-images: the dEQP image recipes build what conformance needs`). The two stage 1 libraries have the
sha256 of the bc386263 slice's. The loader and the record tool (`X2_TOOLS`, outside the tree) came from the commit's
`driver/tools/kexec-zephyr`, compiled with clang and linked with the Zephyr SDK's `aarch64-zephyr-elf-ld.bfd`.

The run, knob names only (values come from the environment; `$REC` is the records directory above), one call per
entry (`N` = 7, 8, 9, 18, 19, 20, 24, in order):

```
TREE_ROWS=N TREE_IMAGE=$IMX8MP_OUT/x2/es3-fd3e9bb6/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST BOARD_UART=$BOARD_UART NAMES=0 \
  X2_TOOLS=<loader dir> X2_PING=ssh X2_KEEP_KEY=1 timeout 3600 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC      # then --check: clean
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
python3 -I tools/cts/imx8mp-console-scan.py $REC/*/console.txt
```

`BOARD_UART` was the console resource's RFC 2217 bridge, which `board.sh x2` captured itself for each boot; it was
unset only while the preflight ran. `NAMES=0`: no name-page boots, the console names every case. No entry hung, and
none reset the GPU or ended through the watchdog's expiry. Nothing was typed into the console.

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e07 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b089a,000000ed,00000000 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e08 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08dc,000e0175,0000000b back_after=51s (kexec-dev: a development run, never a row)
board.sh x2 e09 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,0022012d,00000041 back_after=63s (kexec-dev: a development run, never a row)
board.sh x2 e18 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0818,000000fc,00000030 back_after=45s (kexec-dev: a development run, never a row)
board.sh x2 e19 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0830,00000108,00000030 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e20 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08b2,00000166,00000013 back_after=46s (kexec-dev: a development run, never a row)
board.sh x2 e24 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b080a,00020310,0007000c back_after=83s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e7 | 0 | done | 0 | 36s | - | 0 | 237 | 237 | 0 | 0 | 0 | - |
| e8 | 0 | done | 0 | 51s | - | 0 | 398 | 373 | 14 | 11 | 0 | - |
| e9 | 0 | done | 0 | 63s | - | 0 | 400 | 301 | 34 | 65 | 0 | - |
| e18 | 0 | done | 0 | 45s | - | 0 | 300 | 252 | 0 | 48 | 0 | - |
| e19 | 0 | done | 0 | 41s | - | 0 | 312 | 264 | 0 | 48 | 0 | - |
| e20 | 0 | done | 0 | 46s | - | 0 | 377 | 358 | 0 | 19 | 0 | - |
| e24 | 0 | done | 0 | 83s | - | 0 | 805 | 784 | 2 | 12 | 7 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e7: none named
- e8: none named
- e9: none named
- e18: none named
- e19: none named
- e20: none named
- e24: none named

## Console

Captured by `board.sh x2` itself from `BOARD_UART` for every boot, from before the jump to Linux's return after the
image's reset (the consoles are not copied into the slice: they print addresses). `tools/cts/imx8mp-console-scan.py`
over them: `recoveries 0` on every row, no `NO FINISH` line, no `GC7000 stall dump` or `recover:` line. Every entry
ran whole (`deqp: summary: N cases begun, N with a result, 0 without`) and ended by the image's own SoC reset.

What does not pass, by group, with the console's message (`cases.tsv`'s `detail` column has it per case):

- e8, `fbo.invalidate.{sub,whole}.unbind_blit_msaa_{color,depth,depth_stencil,stencil}`, as at b1f028f3: "Framebuffer
  is not complete: 'GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT' at es3fFboTestCase.cpp:146".
- e8, `fbo.invalidate.{sub,whole}.unbind_blit_{color,depth,stencil}`, Pass at b1f028f3: "Image comparison failed". The
  bc386263 slice did not run this entry. These are the single-sampled cases that blit depth or stencil to the default
  framebuffer; `unbind_blit_depth_stencil`, which blits only colour, passes.
- e9, `fbo.msaa.{2,4}_samples.*`, as at b1f028f3 and bc386263: "Got GL_INVALID_OPERATION at es3fFboTestCase.cpp:154".
- e24, `rasterization.fbo.rbo_multisample_max.interpolation.lines_wide`: "Found invalid pixel values";
  `rasterization.fbo.rbo_multisample_max.primitives.lines_wide`: "Incorrect rasterization".
- e24, QualityWarning "Interpolation was calculated using projected coordinateds":
  `rasterization.fbo.{rbo_singlesample,texture_2d}.interpolation.lines`,
  `rasterization.interpolation.basic.{line_strip,line_strip_wide,lines}`,
  `rasterization.interpolation.projected.{lines,lines_wide}`.

Against `2026-12-29-x2-gles3-b1f028f3-rows08-10p19-21`, the six `unbind_blit_{color,depth,stencil}` cases above are the
only ones that are worse. Against `2026-12-30-x2-gles3-bc386263-rows10p19-21` none is worse: every "Image comparison
failed", GL_OUT_OF_MEMORY and incomplete-framebuffer case of `fbo.render` there passes, and entries 18-20, which
stopped early there, ran whole without a Fail.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
