<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-b47e7498, rows 9-10, 24-25, 30, 53 (entries 8-9, 23-24, 29, 52)

commit b47e74981ba5ecce90e80f37ab178f02e33976b6

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-31, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-31-x2-gles3-b47e7498-rows09-10p24-25p30p53`, rows 9-10, 24-25, 30, 53 of `tools/cts/imx8mp-gles3-tree.txt` (entries 8-9, 23-24, 29, 52, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261231-1415-es3-b47e7498-rows09-10p24-25p30p53-88647035`.

## What ran

Run 2026-12-31, 14:15-14:26 UTC (the host's clock): rows 9-10, 24-25, 30, 53 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=8,9,23,24,29,52`), one boot per entry.

This is the default image: `MSAA_FBO` was unset, and since `1f65d274a` `tools/cts/imx8mp-deqp-build.sh` adds
`msaa-fbo.conf` to the X2's GLES3 images by itself. The image's `.config` has `CONFIG_YAKOGL_MSAA_FBO=y` and its build
log `msaa-fbo=ON`, so `GL_MAX_SAMPLES` is 4. The commit was the tip of origin/main when the build began and contains
`821304e8c` (a window's owned depth and stencil is row-linear) and `4e8df3a3e` (a 4x window's depth is super-tiled).

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-b47e7498` (bytes, sha256, file below `$IMX8MP_OUT`):

```
17250344 886470359d29c6156df3154ee9e320dcbf48a9e3934c78b549dd059084282a0a x2/es3-b47e7498/zephyr/zephyr.bin
53729912 a3a3eb2d8eb7de4fb6bfc2d586e46aefe94f513dc151391649a55534680d237b x2/es3-b47e7498/zephyr/zephyr.elf
38164 684af7b817e09427e4f94402000952890b0186681db2b358f623c8d3cd809c75 x2/es3-b47e7498.table.conf
132944 2fff51840518bd589eb2eaa700bacc120b365448b2ac0ada7bcdccf2bf5bb2e8 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732236 7b842c954d403450601f75fe245b47581233cc870a778598800065b41a0885cc deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
Memory region         Used Size  Region Size  %age Used
           FLASH:           0 B          0 B
             RAM:     203724 KB       256 MB     77.71%
```

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit b47e74981ba5ecce90e80f37ab178f02e33976b6 --out $IMX8MP_OUT`: 14 `ok` lines, `preflight: all ok`.

Built on the task machine from a clean detached worktree of the commit: stage 1 from a fresh VK-GL-CTS checkout at its
pin (`93bca01`, with its external sources), rc=0, then the image, rc=0, `check-deqp-images: the dEQP image recipes
build what conformance needs`. The loader and the record tool (`X2_TOOLS`, outside the tree) are the commit's
`driver/tools/kexec-zephyr`, compiled with clang and linked with the Zephyr SDK's `aarch64-zephyr-elf-ld.bfd`.

The commands, knob names only (values come from the environment; `$REC` is the records directory above; one call per
entry, `N` = 8, 9, 23, 24, 29, 52, each started after the previous one ended with wrapper rc 0):

```
IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh gles3
IMX8MP_BOARD=x2 tools/cts/imx8mp-deqp-build.sh --gles3 es3-b47e7498 'dEQP-GLES3.info.*' \
  --table tools/cts/imx8mp-gles3-tree.txt
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-b47e7498/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST BOARD_UART=$BOARD_UART X2_PING=ssh X2_KEEP_KEY=1 \
  X2_TOOLS=<loader dir> timeout 1800 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC      # then --check: clean
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
python3 -I tools/cts/imx8mp-console-scan.py $REC/*/console.txt
python3 -I tools/cts/imx8mp-gles3-slice.py --campaign --rows 9-10,24-25,30,53 ...
```

No entry was run twice, hung, reset the GPU or ran into the watchdog or the host `timeout`. Nothing was typed into the
console, and `X2_KEEP_KEY=1` put the persisted `authorized_keys` back after every entry.

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e08 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08dc,0000018a,00000004 back_after=51s (kexec-dev: a development run, never a row)
board.sh x2 e09 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000150,00000040 back_after=66s (kexec-dev: a development run, never a row)
board.sh x2 e23 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08de,000001e5,0000002a back_after=62s (kexec-dev: a development run, never a row)
board.sh x2 e24 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b080a,0000031a,000b0000 back_after=86s (kexec-dev: a development run, never a row)
board.sh x2 e29 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,000004c8,00000000 back_after=82s (kexec-dev: a development run, never a row)
board.sh x2 e52 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0842,000002b8,00000009 back_after=49s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e8 | 0 | done | 0 | 51s | - | 0 | 398 | 394 | 0 | 4 | 0 | - |
| e9 | 0 | done | 0 | 66s | - | 0 | 400 | 336 | 0 | 64 | 0 | - |
| e23 | 0 | done | 0 | 62s | - | 0 | 527 | 485 | 0 | 42 | 0 | - |
| e24 | 0 | done | 0 | 86s | - | 0 | 805 | 794 | 0 | 0 | 11 | - |
| e29 | 0 | done | 0 | 82s | - | 0 | 1224 | 1224 | 0 | 0 | 0 | - |
| e52 | 0 | done | 0 | 49s | - | 0 | 705 | 696 | 0 | 9 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

none for any entry: no case failed. By the console, the cases that are not Pass are (`cases.tsv` has every name):

- CompatibilityWarning, `rasterization.fbo.rbo_multisample_{4,max}`: `primitives.lines_wide` ("Rasterization of
  multisampled wide lines failed") and `interpolation.lines_wide` ("Interpolation of multisampled wide lines failed").
- QualityWarning, "Interpolation was calculated using projected coordinateds": line cases of
  `rasterization.interpolation.{basic,projected}` and `rasterization.fbo.{texture_2d,rbo_singlesample}.interpolation`.
- NotSupported, more samples than 4 or a format without multisampling: `multisample.fbo_8_samples` ("Maximum sample
  count returned by glGetInternalformativ() for GL_RGBA8 is only 4"), `fbo.msaa.8_samples` and
  `fbo.msaa.2_samples.rgba16f` ("Sample count not supported"), `fbo.msaa.*.{r11f_g11f_b10f,r32f,rg32f,rgba32f}`
  ("Format not supported").
- NotSupported, the window has one sample: `multisample.default_framebuffer` ("No multisample buffers").
- NotSupported, an absent extension or format: `fbo.render` (GL_EXT_color_buffer_float), `fbo.multiview`,
  `state_query.indexed` and `negative_api.fragment` (GL_EXT_draw_buffers_indexed), `pbo.renderbuffer` and
  `fbo.invalidate.format` (format not supported).

## Against the earlier default slices

The newest earlier default result of each case is in `2026-12-30-x2-gles3-fd3e9bb6-rows08-10p19-21p25` (rows 9, 10, 25),
`2026-12-30-x2-gles3-622b54b4-rows03-07p24-26` (row 24), `2026-12-30-x2-gles3-a2aabda8-rows30p95-104` (row 30) and
`2026-12-30-x2-gles3-622b54b4-rows28p30p46p48p53p118-122p129` (row 53), all from images without `msaa-fbo`. No case
is worse. Those that differ:

- Fail to Pass, single-sample: `fbo.invalidate.{sub,whole}.unbind_blit_{color,depth,stencil}` ("Image comparison failed"
  at fd3e9bb6). `unbind_blit_depth_stencil` passes in both.
- Fail to Pass, multisample: `fbo.invalidate.{sub,whole}.unbind_blit_msaa_*`, `fbo.msaa.{2,4}_samples`,
  `multisample.fbo_max_samples` (the three `proportionality_*` cases and `sample_coverage_invert`),
  `negative_api.buffer.{blit_framebuffer_multisample,read_pixels_fbo_format_mismatch}`,
  `shaders.derivate.{dfdx,dfdy,fwidth}` on `texture.msaa4` and on `fbo_msaa2` and `fbo_msaa4` (the `fbo_msaa*` cases
  are outside the mustpass), `state_query.integers.max_samples_{getfloat,getinteger64}`.
- NotSupported to Pass: seven cases of `fbo.completeness.samples`, `fbo.msaa.4_samples.rgba16f`,
  `multisample.fbo_4_samples`, `rasterization.fbo.rbo_multisample_4` but for its two `lines_wide` cases.
- To CompatibilityWarning: the four `lines_wide` cases above, from Fail (`rbo_multisample_max`) and from NotSupported
  (`rbo_multisample_4`).

Row 24 reset the GPU twice at 622b54b4 (fence timeouts in `negative_api.vertex_array`); here it did not.

## Against 2026-12-30-x2-gles3-4821b037-msaa

Every case that slice shares with these rows (its entries 0-2 and `rasterization.primitives`) has the same status here.
Its other cases (`fbo.blit.default_framebuffer`, `fbo.color.tex2d`) belong to rows this session did not run.

## Console

Captured by `board.sh x2` itself from `BOARD_UART` for every boot; the consoles are not copied here (they print
addresses). Every entry ends `deqp: summary: N cases begun, N with a result, 0 without`, and its counts are the record's
(LPGPR1..3), which `imx8mp-gles3-slice.py` checked before it wrote `cases.tsv`. No console has a `GC7000 stall dump`, a
`recover:` line or a `NO FINISH`. Every entry ended by the image's own SoC reset (`I: sample done (0): resetting the
SoC`). GPU recoveries per entry, from the verdict lines' `resets=`:
e8 0, e9 0, e23 0, e24 0, e29 0, e52 0.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
