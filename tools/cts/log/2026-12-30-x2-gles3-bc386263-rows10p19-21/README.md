<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-bc386263, rows 10, 19-21 (entries 9, 18-20)

commit bc3862639d464f170ff5b782a45cfdf5d4e95783

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-30, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-30-x2-gles3-bc386263-rows10p19-21`, rows 10, 19-21 of `tools/cts/imx8mp-gles3-tree.txt` (entries 9, 18-20, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261230-0625-es3-bc386263-rows10p19-21-6d4ac2e7`.

## What ran

Run 2026-12-30, 06:25-06:30 UTC (the board's clock): rows 10, 19-21 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=9,18-20`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-bc386263` (bytes, sha256, file below `$IMX8MP_OUT`):

```
17240560 6d4ac2e7c0a68287172d89adbdfda1da360c74ad6584154333b6c27504401825 x2/es3-bc386263/zephyr/zephyr.bin
53431512 28b5f3f36433eb463954a78d5c2b0f2a75dce53e59493caa99005a2135d0c2c2 x2/es3-bc386263/zephyr/zephyr.elf
38164 5b7a612379058051e8be1d1983829e7c13254e817289282fe6e38f99bbedb82f x2/es3-bc386263.table.conf
132944 2fff51840518bd589eb2eaa700bacc120b365448b2ac0ada7bcdccf2bf5bb2e8 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732236 7b842c954d403450601f75fe245b47581233cc870a778598800065b41a0885cc deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
Memory region         Used Size  Region Size  %age Used
           FLASH:           0 B          0 B
             RAM:     203668 KB       256 MB     77.69%
```

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit bc3862639d464f170ff5b782a45cfdf5d4e95783 --out $IMX8MP_OUT`: 13 `ok` lines, `preflight: all ok`.

Plan #626 (issue #24), item x2-mrt-rerun: the entries that exercise several colour attachments, run at a commit of
origin/main that contains `b8f5799e6` (an alpha-less attachment at draw buffer 1 or later keeps its alpha of 1),
`be1035409` (each attachment's own clear alpha) and `78446b556` (destination-alpha blend factors per draw buffer), each
checked with `git merge-base --is-ancestor`. The commit also has everything else that landed on main since b1f028f3,
among it `020b7c735` (owned tiled storage is on by default), which decides this run's result ("Console" below). The
image was built on the task machine from a clean checkout: `IMX8MP_BOARD=x2 DEQP_MODULE=gles3
tools/cts/imx8mp-deqp-stage1.sh gles3` (rc=0, VK-GL-CTS at its pin `93bca01` given as `CTS`), then `IMX8MP_BOARD=x2
tools/cts/imx8mp-deqp-build.sh --gles3 es3-bc386263 'dEQP-GLES3.info.*' --table tools/cts/imx8mp-gles3-tree.txt`
(rc=0, `check-deqp-images: the dEQP image recipes build what conformance needs`). The two stage 1 libraries have the
sha256 of the b1f028f3 slice's. The loader and the record tool (`X2_TOOLS`, outside the tree) came from the commit's
`driver/tools/kexec-zephyr`, compiled with clang and linked with the Zephyr SDK's `aarch64-zephyr-elf-ld.bfd`.

The run, knob names only (values come from the environment; `$REC` is the records directory above), one call per
entry (`N` = 9, 18, 19, 20, in order):

```
TREE_ROWS=N TREE_IMAGE=$IMX8MP_OUT/x2/es3-bc386263/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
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
board.sh x2 e09 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00bf0090,00000041 back_after=64s (kexec-dev: a development run, never a row)
board.sh x2 e18 rc=4 verdict=done_stopped boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e2,00000078,00010018 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e19 rc=4 verdict=done_stopped boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0822,00000030,00010000 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e20 rc=4 verdict=done_stopped boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0822,00000030,00010000 back_after=31s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e9 | 0 | done | 0 | 64s | - | 0 | 400 | 144 | 191 | 65 | 0 | - |
| e18 | 4 | done_stopped | 0 | 36s | - | 0 | 145 | 120 | 0 | 24 | 1 | - |
| e19 | 4 | done_stopped | 0 | 36s | - | 0 | 49 | 48 | 0 | 0 | 1 | - |
| e20 | 4 | done_stopped | 0 | 31s | - | 0 | 49 | 48 | 0 | 0 | 1 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e9: none named
- e18: none named
- e19: none named
- e20: none named

## Console

Captured by `board.sh x2` itself from `BOARD_UART` for every boot, from before the jump to Linux's return after the
image's reset (the consoles are not copied into the slice: they print addresses). `tools/cts/imx8mp-console-scan.py`
over them: `recoveries 0` on every row, no `NO FINISH` line, no `GC7000 stall dump` or `recover:` line. Every entry
ended by the image's own SoC reset (`I: sample done (-1)`).

e9 ran whole. e18, e19 and e20 stopped early: dEQP aborts the session at a ResourceError ("Test run was ABORTED!"), so
the cases after it never began and are `NoResult` in `cases.tsv`; all of `fragment_out.random` is among them.
The case that stopped each, all three with "After framebuffer setup: glGetError() returned GL_OUT_OF_MEMORY at
es3fFragmentOutputTests.cpp:286":

- e18: `fragment_out.array.float.rg16f_highp_float`
- e19: `fragment_out.array.uint.rg32ui_highp_uint`
- e20: `fragment_out.basic.int.rg32i_highp_int`

The line before each is `I: renderbuffer 64x64: storage off the owned layout's alignment` and `GL error 0x505 in
glRenderbufferStorage`: owned storage of 8- and 16-byte texels asks for a 4096-byte base (`WIDE_BASE_ALIGN`,
`src/vivante/owned.rs`), and `src/gl/framebuffer.rs` refuses an allocation that is not on it.

What fails in e9, by group, with the console's message (`cases.tsv`'s `detail` column has it per case):

- as at b1f028f3, `fbo.msaa.{2,4}_samples.*`: "Got GL_INVALID_OPERATION at es3fFboTestCase.cpp:154".
- Pass at b1f028f3, `fbo.render.{recreate_color,resize,shared_colorbuffer}.*` whose colour is RG16F, RGB16F, RGBA16F,
  RG32I, RG32UI, RGBA16I, RGBA16UI, RGBA32I or RGBA32UI: "GL_OUT_OF_MEMORY: '' at es3fFboRenderTest.cpp:340", the
  refused alignment; `fbo.render.resize.tex2d_rgba16f_stencil_rbo_stencil_index8`: "Got unexpected error";
  `fbo.render.shared_colorbuffer_clear.{rbo,tex2d}_{rg16f,rgb16f,rgba16f}`: "Framebuffer is not complete:
  'GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT' at es3fFboRenderTest.cpp:834".
- Pass at b1f028f3, cases of `fbo.render.{recreate_color,recreate_depth_stencil,resize,shared_colorbuffer,
  shared_depth_stencil}` with a narrower colour and a depth attachment: "Image comparison failed".

The same commit built with the one line `ENABLED` of `src/vivante/owned.rs` set to false (a diagnostic image, not a
commit of main and not in this slice's `cases.tsv`) ran the same four entries whole in the same session, and every case
had its b1f028f3 status, `fragment_out.random.33` and `.71` Pass among them. So owned storage causes the changes
above, and the per-attachment alpha changes cause none of them.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
