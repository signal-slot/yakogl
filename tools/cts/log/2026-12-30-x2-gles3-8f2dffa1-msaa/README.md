<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# X2 dEQP-GLES3 multisample rows with MSAA_FBO=1, image es3-msaa-8f2dffa1

commit 8f2dffa1eb62d5ef5a9a4b1928e3142b28cf03c0

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-30, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-30-x2-gles3-8f2dffa1-msaa`, all four entries of `tools/cts/x2-msaa-tree.txt` (selectors 0-3), one crash-route kexec per
entry. **The image was built with `MSAA_FBO=1`** (`driver/samples/zephyr/deqp/msaa-fbo.conf`, the crate's `msaa-fbo`
feature), so GL_MAX_SAMPLES is 4: this is the first board run of the GC7000UL's 4x framebuffer-object path. The
Toradex Verdin iMX8M Plus is off the farm; by the owner's decision of 2026-11-27 its work runs on the X2 (board.sh
calls these runs `DEV`, "never a row"). Plan #623 (issue #24), item x2-msaa.

The commit was the tip of origin/main when the image was built. It contains `6137347db` (a 4x draw applies its sample
mask and alpha to coverage) and `020b7c735` (owned tiled storage on by default).

Records (gitignored): `records/x2/20261230-es3-msaa-8f2dffa1-f2c7b100`.

## What ran

05:46-05:51 UTC (the host's clock), one boot per entry, in the order 3, 0, 1, 2:

| entry | what |
|---|---|
| e00 | `fbo.msaa`, `fbo.invalidate.*.unbind_blit_msaa_*`, `fbo.completeness.samples`, two `negative_api.buffer` cases, `state_query.integers.max_samples_*` |
| e01 | `multisample.fbo_{4,8,max}_samples`, `rasterization.fbo.rbo_multisample_{4,max}` |
| e02 | `shaders.derivate` on `texture.msaa4`, `fbo_msaa2` and `fbo_msaa4` (the `fbo_msaa*` cases are outside the mustpass) |
| e03 | control group, single-sample: `fbo.blit.default_framebuffer`, `fbo.color.tex2d`, `rasterization.primitives` |

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-msaa-8f2dffa1` (bytes, sha256, file below `$IMX8MP_OUT`), and the
feature's line of the image's `zephyr/.config`:

```
17195504 f2c7b1005b793d66cf3b2ac78d2eb45383d4e5c391d451d9bebdffb50731621e x2/es3-msaa-8f2dffa1/zephyr/zephyr.bin
53351200 a07192bdbfe9f2e556e89547ec7e32d57c2deeb9e80cfc0b6746e21ed91a506e x2/es3-msaa-8f2dffa1/zephyr/zephyr.elf
1481 1e7e81ab65cf1cabe9fab9c2df20364c5625706168e6c34b58788ede9055772b x2/es3-msaa-8f2dffa1.table.conf
132944 2fff51840518bd589eb2eaa700bacc120b365448b2ac0ada7bcdccf2bf5bb2e8 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732236 7b842c954d403450601f75fe245b47581233cc870a778598800065b41a0885cc deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
CONFIG_YAKOGL_MSAA_FBO=y
Memory region         Used Size  Region Size  %age Used
           FLASH:           0 B          0 B
             RAM:     203624 KB       256 MB     77.68%
```

Built on the task machine from a clean detached worktree of the commit: stage 1 from the dependency cache's VK-GL-CTS
tree at its pin (`93bca01`), `IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh gles3` (rc=0), then
the command below (rc=0, `check-deqp-images: the dEQP image recipes build what conformance needs`). The loader and
the record tool came from the commit's `driver/tools/kexec-zephyr` (clang, linked with the Zephyr SDK's
`aarch64-zephyr-elf-ld.bfd`). The preflight's checks were `ok` except "no image is named after commit 8f2dffa1": it
looks for `es3-<hash8>`, and this image is named `es3-msaa-<hash8>`. The marker that check guards
(`gc_wdog_arm: armed`) was looked up in the image by hand and is there.

Knob names only (values come from the environment; `N` = 3, 0, 1, 2):

```
IMX8MP_BOARD=x2 DEQP_MODULE=gles3 MSAA_FBO=1 tools/cts/imx8mp-deqp-build.sh es3-msaa-8f2dffa1 'dEQP-GLES3.info.*' \
  --table tools/cts/x2-msaa-tree.txt
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-msaa-8f2dffa1/zephyr/zephyr.bin X2_TOOLS=<loader dir> X2_KEEP_KEY=1 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST BOARD_UART=$BOARD_UART \
  PATH=tools/cts/x2-ping:$PATH timeout 1800 tools/board.sh x2 tree tools/cts/x2-msaa-tree.txt $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC      # then --check: clean
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
python3 -I tools/cts/imx8mp-console-scan.py $REC/*/console.txt
python3 -I tools/cts/imx8mp-gles3-slice.py --campaign --table tools/cts/x2-msaa-tree.txt --rows 1-4 ...
```

`BOARD_HOST` and `BOARD_UART` are named, never their values. The slice writer names a slice by its rows and names
the campaign's table, so the directory was renamed and this README and `slice.txt`'s `scope=` were written by hand;
`cases.tsv` and the tally are the writer's. Nothing was typed into the console; `X2_KEEP_KEY=1` put the persisted
`authorized_keys` back after every entry.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e00 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0880,00180029,0000001f back_after=43s (kexec-dev: a development run, never a row)
board.sh x2 e01 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00020032,00040010 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e02 rc=4 verdict=done_stopped boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0802,00000020,00010000 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e03 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08f0,00170067,0000001a back_after=45s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e0 | 0 | done | 0 | 43s | - | 0 | 96 | 41 | 24 | 31 | 0 | - |
| e1 | 0 | done | 0 | 55s | - | 0 | 72 | 50 | 2 | 16 | 4 | - |
| e2 | 4 | done_stopped | 0 | 36s | - | 0 | 33 | 32 | 0 | 0 | 1 | - |
| e3 | 0 | done | 0 | 45s | - | 0 | 152 | 103 | 23 | 26 | 0 | - |

## Entry 2 stopped early

Entry 2 ended `rc=4 verdict=done_stopped`: `shaders.derivate.dfdx.texture.msaa4.float_highp` got a ResourceError
("Texture upload failed: glGetError() returned GL_OUT_OF_MEMORY at gluTexture.cpp:188"), and dEQP ends the session
after one. The cases after it never began. `cases.tsv` lists those of the mustpass (`texture.msaa4`) as NoResult; the
`fbo_msaa2` and `fbo_msaa4` cases that never began are outside the mustpass and so are not listed. This entry says
nothing about them.

## What did not pass, by message

`cases.tsv` has every case with its message. `NAMES=0`: `tally-results.tsv` names no failing case.

1. **GL_OUT_OF_MEMORY from an allocation check, no multisampling involved.** The console prints `texture WxH x1 fmt N:
   storage off the owned layout's alignment` (`src/gl/texture.rs`) or `renderbuffer WxH: ...` (`src/gl/framebuffer.rs`)
   and then `GL error 0x505`. All are images of 8 or 16 bytes a texel, whose owned layout wants a base on a 4096-byte
   page (`src/vivante/owned.rs`, `WIDE_BASE_ALIGN`), while `src/osal/zephyr_gc.c` allocates at 64 bytes
   (`CONFIG_YAKOGL_GC_ALLOC_PAGE_ALIGN` is not set). Whether a case hits it depends on the address the pool gives.
   - e03, every Fail of the control group: `fbo.blit.default_framebuffer.{rg16f,rgba16f}*` and
     `fbo.color.tex2d.{rg16f,rg32i,rg32ui,rgb16f,rgba16f,rgba16i,rgba16ui,rgba32i,rgba32ui}`
   - e00: `fbo.msaa.{2,4}_samples.rg16f`, `fbo.msaa.4_samples.rgba16f` ("Got GL_OUT_OF_MEMORY at
     es3fFboTestCase.cpp:154") and `negative_api.buffer.read_pixels_fbo_format_mismatch` ("Got invalid error")
   - e02: the ResourceError above
2. **Depth and stencil of a 4x framebuffer object.**
   - e00, "Image comparison failed": `fbo.msaa.{2,4}_samples.{depth_component16,depth_component24,depth_component32f,
     depth24_stencil8,depth32f_stencil8,stencil_index8}` and
     `fbo.invalidate.{sub,whole}.unbind_blit_msaa_{color,depth,depth_stencil,stencil}`
   - e01, "Failed": `multisample.fbo_4_samples.depth` and `multisample.fbo_max_samples.depth`
3. **Wide lines, CompatibilityWarning.** e01: `rasterization.fbo.rbo_multisample_{4,max}.primitives.lines_wide`
   ("Rasterization of multisampled wide lines failed") and `....interpolation.lines_wide` ("Interpolation of
   multisampled wide lines failed").

NotSupported: "Sample count not supported" and "Maximum sample count returned by glGetInternalformativ() for GL_RGBA8
is only 4" (the 8-sample cases, and 2 samples of one float format), and "Format not supported" (formats without a
renderable surface, the control group's included).

The alpha to coverage and sample coverage cases of `multisample.fbo_{4,max}_samples` pass at this commit.

## Console

Captured by `board.sh x2` itself from `BOARD_UART` for every boot; the consoles are not copied here (they print
addresses). Every entry's counts agree with its record (LPGPR1..3), which `imx8mp-gles3-slice.py` checked before it
wrote `cases.tsv`. `tools/cts/imx8mp-console-scan.py`: `recoveries 0` on every row, no `NO FINISH`, no `GC7000 stall
dump` and no `recover:` line. Every entry ended by the image's own SoC reset (`I: sample done (-1): resetting the
SoC`; U-Boot then prints `reset cause: watchdog`, which is how that reset reads on this board).

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads (listed=all). `tally-results.tsv` is `board.sh x2
tally`'s `results.tsv`, renamed as a listed=all slice needs; `e00` to `e03` are the table's selectors.
