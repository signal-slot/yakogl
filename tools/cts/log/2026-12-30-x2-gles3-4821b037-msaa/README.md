<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# X2 dEQP-GLES3 multisample rows with MSAA_FBO=1, image es3-msaa-4821b037

commit 4821b0377199c67a4ccc541de13890a8d6780f11

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-30, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-30-x2-gles3-4821b037-msaa`, all four entries of `tools/cts/x2-msaa-tree.txt` (selectors 0-3), one crash-route kexec per
entry. **The image was built with `MSAA_FBO=1`** (`driver/samples/zephyr/deqp/msaa-fbo.conf`, the crate's `msaa-fbo`
feature), so GL_MAX_SAMPLES is 4. The Toradex Verdin iMX8M Plus is off the farm; by the owner's decision of
2026-11-27 its work runs on the X2 (board.sh calls these runs `DEV`, "never a row"). Plan #623 (issue #24), item
x2-msaa-cov.

It runs the entries of the slice `2026-12-30-x2-gles3-8f2dffa1-msaa` again. The commit was the tip of origin/main when
the image was built, and contains the fixes made after that slice:

- `daf5c4660`: owned storage is allocated on its layout's alignment
- `7eb1c94c1`: an owned depth image starts on a page
- `56a3eb814` and `482aa8c09`: depth and stencil of a 4x framebuffer object
- `821304e8c`: a window's owned depth and stencil is row-linear, for the draw and for the blit

`CONFIG_YAKOGL_GC_ALLOC_PAGE_ALIGN` is not set.

Records (gitignored): `records/x2/20261230-es3-msaa-4821b037-7360c055`.

## What ran

22:12-22:17 UTC (the host's clock), one boot per entry, in the order 3, 0, 1, 2:

| entry | what |
|---|---|
| e00 | `fbo.msaa`, `fbo.invalidate.*.unbind_blit_msaa_*`, `fbo.completeness.samples`, two `negative_api.buffer` cases, `state_query.integers.max_samples_*` |
| e01 | `multisample.fbo_{4,8,max}_samples`, `rasterization.fbo.rbo_multisample_{4,max}` |
| e02 | `shaders.derivate` on `texture.msaa4`, `fbo_msaa2` and `fbo_msaa4` (the `fbo_msaa*` cases are outside the mustpass) |
| e03 | control group, single-sample: `fbo.blit.default_framebuffer`, `fbo.color.tex2d`, `rasterization.primitives` |

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-msaa-4821b037` (bytes, sha256, file below `$IMX8MP_OUT`), and lines of
the image's `zephyr/.config`:

```
17185576 7360c05581fb01c17f6037de680723cdf77aca9a845bcdabe64833d0b3e9d185 x2/es3-msaa-4821b037/zephyr/zephyr.bin
53291696 899535c284ed7ae633b80a131aa02bab0034e6eda5249428242a8a0c870f9763 x2/es3-msaa-4821b037/zephyr/zephyr.elf
1481 1e7e81ab65cf1cabe9fab9c2df20364c5625706168e6c34b58788ede9055772b x2/es3-msaa-4821b037.table.conf
132944 2fff51840518bd589eb2eaa700bacc120b365448b2ac0ada7bcdccf2bf5bb2e8 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732236 7b842c954d403450601f75fe245b47581233cc870a778598800065b41a0885cc deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_GC_ALLOC_PAGE_ALIGN is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
CONFIG_YAKOGL_MSAA_FBO=y
Memory region         Used Size  Region Size  %age Used
           FLASH:           0 B          0 B
             RAM:     203612 KB       256 MB     77.67%
```

Built on the task machine from a clean detached worktree of the commit: stage 1 from the dependency cache's VK-GL-CTS
tree at its pin (`93bca01`), `IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh gles3` (rc=0), then
the command below (rc=0, `check-deqp-images: the dEQP image recipes build what conformance needs`). The table and the
two stage 1 libraries have the shas of the earlier slice. The loader and the record tool came from the commit's
`driver/tools/kexec-zephyr` (clang, linked with the Zephyr SDK's `aarch64-zephyr-elf-ld.bfd`). The preflight's checks
were `ok` except "no image is named after commit 4821b037": it looks for `es3-<hash8>`, and this image is named
`es3-msaa-<hash8>`. The marker that check guards (`gc_wdog_arm: armed`) was looked up in the image by hand and is there.

Knob names only (values come from the environment; `N` = 3, 0, 1, 2):

```
IMX8MP_BOARD=x2 DEQP_MODULE=gles3 MSAA_FBO=1 tools/cts/imx8mp-deqp-build.sh es3-msaa-4821b037 'dEQP-GLES3.info.*' \
  --table tools/cts/x2-msaa-tree.txt
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-msaa-4821b037/zephyr/zephyr.bin X2_KEEP_KEY=1 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST BOARD_UART=$BOARD_UART \
  PATH=tools/cts/x2-ping:$PATH timeout 1800 tools/board.sh x2 tree tools/cts/x2-msaa-tree.txt $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC      # then --check: clean
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
python3 -I tools/cts/imx8mp-console-scan.py $REC/*/console.txt
python3 -I tools/cts/imx8mp-gles3-slice.py --campaign --table tools/cts/x2-msaa-tree.txt --rows 1-4 ...
```

`BOARD_HOST` and `BOARD_UART` are named, never their values. The slice writer names a slice by its rows and names
the campaign's table, so the directory was renamed and this README, `slice.txt`'s `variant=` and `scope=` and the
`.license` texts were written by hand; the results in `cases.tsv` and the tally are the writer's. Nothing was typed
into the console; `X2_KEEP_KEY=1` put the persisted `authorized_keys` back after every entry.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e00 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0880,00000041,0000001f back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e01 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00000034,00040010 back_after=46s (kexec-dev: a development run, never a row)
board.sh x2 e02 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08b0,00000078,00000000 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e03 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08f0,0000007e,0000001a back_after=45s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e0 | 0 | done | 0 | 36s | - | 0 | 96 | 65 | 0 | 31 | 0 | - |
| e1 | 0 | done | 0 | 46s | - | 0 | 72 | 52 | 0 | 16 | 4 | - |
| e2 | 0 | done | 0 | 36s | - | 0 | 120 | 120 | 0 | 0 | 0 | - |
| e3 | 0 | done | 0 | 45s | - | 0 | 152 | 126 | 0 | 26 | 0 | - |

Entry 2, which stopped early at `8f2dffa1` (`rc=4 verdict=done_stopped`), ran to its end. The control group has no Fail.

## Against 2026-12-30-x2-gles3-8f2dffa1-msaa

Every case whose result differs passes now:

- Fail to Pass, wide texels: `fbo.blit.default_framebuffer.{rg16f,rgba16f}*`,
  `fbo.color.tex2d.{rg16f,rg32i,rg32ui,rgb16f,rgba16f,rgba16i,rgba16ui,rgba32i,rgba32ui}`, `fbo.msaa.{2,4}_samples.rg16f`,
  `fbo.msaa.4_samples.rgba16f`, `negative_api.buffer.read_pixels_fbo_format_mismatch`
- Fail to Pass, 4x depth and stencil: `fbo.msaa.{2,4}_samples.{depth_component16,depth_component24,depth_component32f,
  depth24_stencil8,depth32f_stencil8,stencil_index8}`, `fbo.invalidate.{sub,whole}.unbind_blit_msaa_{color,depth,
  depth_stencil,stencil}`, `multisample.fbo_{4,max}_samples.depth`
- ResourceError to Pass: `shaders.derivate.dfdx.texture.msaa4.float_highp`
- not run there, Pass here: the cases of entry 2 after that one (`dfdx.texture.msaa4`, then all of `dfdy` and `fwidth`)

## What did not pass, by message

`cases.tsv` has every case with its message. No case failed.

- CompatibilityWarning, as before: `rasterization.fbo.rbo_multisample_{4,max}.primitives.lines_wide` ("Rasterization of
  multisampled wide lines failed") and `....interpolation.lines_wide` ("Interpolation of multisampled wide lines failed")
- NotSupported, the same cases as before: "Sample count not supported", "Maximum sample count returned by
  glGetInternalformativ() for GL_RGBA8 is only 4" and "Format not supported"

## Console

Captured by `board.sh x2` itself from `BOARD_UART` for every boot; the consoles are not copied here (they print
addresses). Every entry's counts agree with its record (LPGPR1..3), which `imx8mp-gles3-slice.py` checked before it
wrote `cases.tsv`. `tools/cts/imx8mp-console-scan.py`: `recoveries 0` on every row, no `NO FINISH`. The consoles have no
`GC7000 stall dump`, no `recover:`, no `GL error 0x505` and no "storage off the owned layout's alignment" line. Every
entry ended by the image's own SoC reset (`I: sample done (0): resetting the SoC`).

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads (listed=all). `tally-results.tsv` is `board.sh x2
tally`'s `results.tsv`, renamed as a listed=all slice needs; `e00` to `e03` are the table's selectors.
