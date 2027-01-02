<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-56fcd3f4, rows 1-27, 134 (entries 0-26, 133)

commit 56fcd3f4aa871ac4b25e4108a6670109f036dca1

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2027-01-02, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2027-01-02-x2-gles3-56fcd3f4-rows01-27p134`, rows 1-27, 134 of `tools/cts/imx8mp-gles3-tree.txt` (entries 0-26, 133, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20270102-0652-es3-56fcd3f4-rows01-27p134-36f4a309`.

## What ran

Run 2027-01-02, 06:53-07:45 UTC (the host's clock): rows 1-27, 134 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=0-26,133`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-56fcd3f4` (bytes, sha256, file below `$IMX8MP_OUT`):

```
17266344 36f4a309d1e3fa8e68d0718d0d2159742a936ee3c018319e5da4635c54e6a1e5 x2/es3-56fcd3f4/zephyr/zephyr.bin
53949272 cc2e522ed5b3a29a88d66832110ea1bb2663822fb333197eaf80ce0380e9f4e3 x2/es3-56fcd3f4/zephyr/zephyr.elf
38164 684af7b817e09427e4f94402000952890b0186681db2b358f623c8d3cd809c75 x2/es3-56fcd3f4.table.conf
132944 2fff51840518bd589eb2eaa700bacc120b365448b2ac0ada7bcdccf2bf5bb2e8 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732236 7b842c954d403450601f75fe245b47581233cc870a778598800065b41a0885cc deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
Memory region         Used Size  Region Size  %age Used
           FLASH:           0 B          0 B
             RAM:     203736 KB       256 MB     77.72%
```

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit 56fcd3f4aa871ac4b25e4108a6670109f036dca1 --out $IMX8MP_OUT`: 13 `ok` lines, `preflight: all ok`.

The image was built on the task machine from a clean detached worktree of the commit above, the default X2 build (no
`MSAA_FBO` override, `CONFIG_YAKOGL_MSAA_FBO=y`): stage 1 from the dependency cache's VK-GL-CTS tree at its pin
(`93bca01`, with its external sources) given as `CTS`, `IMX8MP_BOARD=x2 DEQP_MODULE=gles3
tools/cts/imx8mp-deqp-stage1.sh gles3`, then `IMX8MP_BOARD=x2 tools/cts/imx8mp-deqp-build.sh --gles3 es3-56fcd3f4
'dEQP-GLES3.info.*' --table tools/cts/imx8mp-gles3-tree.txt` (rc=0). The loader and the record tool (`X2_TOOLS`, outside
the tree) came from the commit's `driver/tools/kexec-zephyr`, compiled with clang (`--target=aarch64-linux-gnu -O2
-static -nostdlib -ffreestanding -fno-stack-protector`) and linked with the Zephyr SDK's `aarch64-zephyr-elf-ld.bfd -m aarch64elf
-static`. The scripts that ran the session are those of main at `3b757c062`.

The run, knob names only (values come from the environment; `$REC` is the records directory above), one call per
entry (`N` = 0 to 26, then 133; the next call started only after the previous one ended with wrapper rc 0 and
`verdict=done`):

```
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-56fcd3f4/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 X2_TOOLS=<loader dir> \
  X2_CONSOLE_LOG=<capture> timeout 1800 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
python3 -I tools/cts/x2-console-split.py <capture> $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC      # then --check: clean
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
python3 -I tools/cts/imx8mp-console-scan.py $REC/*/console.txt
python3 -I tools/cts/imx8mp-gles3-slice.py --campaign --rows 1-27,134 ...
```

`NAMES=0`: no name-page boots, the console names every case. No entry was run twice. No entry hung, and none reset the
GPU or ended through the watchdog's expiry; none needed the host `timeout`. Nothing was typed into the console.

Wall time per entry on the host (UTC; staging, jump, run, return, record read, tally):

| entry | start | end | wall |
|---|---|---|---|
| e00 | 06:53:00 | 06:53:52 | 52 s |
| e01 | 06:53:52 | 06:55:00 | 68 s |
| e02 | 06:55:00 | 06:56:39 | 99 s |
| e03 | 06:56:39 | 06:57:43 | 64 s |
| e04 | 06:57:43 | 06:58:50 | 67 s |
| e05 | 06:58:50 | 06:59:48 | 58 s |
| e06 | 06:59:48 | 07:00:59 | 71 s |
| e07 | 07:00:59 | 07:01:49 | 50 s |
| e08 | 07:01:49 | 07:02:51 | 62 s |
| e09 | 07:02:51 | 07:04:09 | 78 s |
| e10 | 07:04:09 | 07:05:14 | 65 s |
| e11 | 07:05:14 | 07:06:07 | 53 s |
| e12 | 07:06:07 | 07:07:17 | 70 s |
| e13 | 07:07:17 | 07:08:26 | 69 s |
| e14 | 07:08:26 | 07:09:31 | 65 s |
| e15 | 07:09:31 | 07:11:19 | 108 s |
| e16 | 07:11:19 | 07:12:56 | 97 s |
| e17 | 07:12:56 | 07:14:22 | 86 s |
| e18 | 07:14:22 | 07:15:21 | 59 s |
| e19 | 07:15:21 | 07:16:22 | 61 s |
| e20 | 07:16:22 | 07:17:27 | 65 s |
| e21 | 07:17:27 | 07:18:13 | 46 s |
| e22 | 07:18:13 | 07:19:02 | 49 s |
| e23 | 07:19:02 | 07:20:14 | 72 s |
| e24 | 07:20:14 | 07:21:53 | 99 s |
| e25 | 07:21:53 | 07:28:54 | 421 s |
| e26 | 07:28:54 | 07:37:27 | 513 s |
| e133 | 07:37:27 | 07:45:13 | 466 s |

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e00 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0814,0000012a,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e01 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b082e,000002b7,00000000 back_after=56s (kexec-dev: a development run, never a row)
board.sh x2 e02 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b087a,000002dd,00000000 back_after=87s (kexec-dev: a development run, never a row)
board.sh x2 e03 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000144,0000004c back_after=54s (kexec-dev: a development run, never a row)
board.sh x2 e04 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08cc,00000122,00000064 back_after=56s (kexec-dev: a development run, never a row)
board.sh x2 e05 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08de,000000e1,0000002e back_after=46s (kexec-dev: a development run, never a row)
board.sh x2 e06 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08ce,00000166,00000021 back_after=60s (kexec-dev: a development run, never a row)
board.sh x2 e07 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b089a,000000ed,00000000 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e08 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08dc,0000018a,00000004 back_after=50s (kexec-dev: a development run, never a row)
board.sh x2 e09 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000150,00000040 back_after=66s (kexec-dev: a development run, never a row)
board.sh x2 e10 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0848,000001c4,00000000 back_after=52s (kexec-dev: a development run, never a row)
board.sh x2 e11 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08b4,000000fa,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e12 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0848,000001c4,00000000 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e13 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0844,000001c2,00000000 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e14 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08b4,000000fa,00000000 back_after=47s (kexec-dev: a development run, never a row)
board.sh x2 e15 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0886,000001e3,00000000 back_after=94s (kexec-dev: a development run, never a row)
board.sh x2 e16 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0862,000001d1,00000000 back_after=83s (kexec-dev: a development run, never a row)
board.sh x2 e17 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08ac,00000176,00000000 back_after=71s (kexec-dev: a development run, never a row)
board.sh x2 e18 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0818,000000fc,00000030 back_after=45s (kexec-dev: a development run, never a row)
board.sh x2 e19 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0830,00000108,00000030 back_after=45s (kexec-dev: a development run, never a row)
board.sh x2 e20 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08b2,00000166,00000013 back_after=46s (kexec-dev: a development run, never a row)
board.sh x2 e21 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b081a,0000002d,00000000 back_after=31s (kexec-dev: a development run, never a row)
board.sh x2 e22 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0834,0000003a,00000000 back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e23 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08de,000001e5,0000002a back_after=56s (kexec-dev: a development run, never a row)
board.sh x2 e24 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b080a,0000031a,000b0000 back_after=85s (kexec-dev: a development run, never a row)
board.sh x2 e25 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0830,00000438,00000000 back_after=407s (kexec-dev: a development run, never a row)
board.sh x2 e26 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0814,000001aa,00000000 back_after=498s (kexec-dev: a development run, never a row)
board.sh x2 e133 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08dc,0000010e,00000000 back_after=447s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e0 | 0 | done | 0 | 40s | - | 0 | 298 | 298 | 0 | 0 | 0 | - |
| e1 | 0 | done | 0 | 56s | - | 0 | 695 | 695 | 0 | 0 | 0 | - |
| e2 | 0 | done | 0 | 87s | - | 0 | 733 | 733 | 0 | 0 | 0 | - |
| e3 | 0 | done | 0 | 54s | - | 0 | 400 | 324 | 0 | 76 | 0 | - |
| e4 | 0 | done | 0 | 56s | - | 0 | 390 | 290 | 0 | 100 | 0 | - |
| e5 | 0 | done | 0 | 46s | - | 0 | 271 | 225 | 0 | 46 | 0 | - |
| e6 | 0 | done | 0 | 60s | - | 0 | 391 | 358 | 0 | 33 | 0 | - |
| e7 | 0 | done | 0 | 35s | - | 0 | 237 | 237 | 0 | 0 | 0 | - |
| e8 | 0 | done | 0 | 50s | - | 0 | 398 | 394 | 0 | 4 | 0 | - |
| e9 | 0 | done | 0 | 66s | - | 0 | 400 | 336 | 0 | 64 | 0 | - |
| e10 | 0 | done | 0 | 52s | - | 0 | 452 | 452 | 0 | 0 | 0 | - |
| e11 | 0 | done | 0 | 40s | - | 0 | 250 | 250 | 0 | 0 | 0 | - |
| e12 | 0 | done | 0 | 55s | - | 0 | 452 | 452 | 0 | 0 | 0 | - |
| e13 | 0 | done | 0 | 55s | - | 0 | 450 | 450 | 0 | 0 | 0 | - |
| e14 | 0 | done | 0 | 47s | - | 0 | 250 | 250 | 0 | 0 | 0 | - |
| e15 | 0 | done | 0 | 94s | - | 0 | 483 | 483 | 0 | 0 | 0 | - |
| e16 | 0 | done | 0 | 83s | - | 0 | 465 | 465 | 0 | 0 | 0 | - |
| e17 | 0 | done | 0 | 71s | - | 0 | 374 | 374 | 0 | 0 | 0 | - |
| e18 | 0 | done | 0 | 45s | - | 0 | 300 | 252 | 0 | 48 | 0 | - |
| e19 | 0 | done | 0 | 45s | - | 0 | 312 | 264 | 0 | 48 | 0 | - |
| e20 | 0 | done | 0 | 46s | - | 0 | 377 | 358 | 0 | 19 | 0 | - |
| e21 | 0 | done | 0 | 31s | - | 0 | 45 | 45 | 0 | 0 | 0 | - |
| e22 | 0 | done | 0 | 34s | - | 0 | 58 | 58 | 0 | 0 | 0 | - |
| e23 | 0 | done | 0 | 56s | - | 0 | 527 | 485 | 0 | 42 | 0 | - |
| e24 | 0 | done | 0 | 85s | - | 0 | 805 | 794 | 0 | 0 | 11 | - |
| e25 | 0 | done | 0 | 407s | - | 0 | 1080 | 1080 | 0 | 0 | 0 | - |
| e26 | 0 | done | 0 | 498s | - | 0 | 426 | 426 | 0 | 0 | 0 | - |
| e133 | 0 | done | 0 | 447s | - | 0 | 270 | 270 | 0 | 0 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e0: none named
- e1: none named
- e2: none named
- e3: none named
- e4: none named
- e5: none named
- e6: none named
- e7: none named
- e8: none named
- e9: none named
- e10: none named
- e11: none named
- e12: none named
- e13: none named
- e14: none named
- e15: none named
- e16: none named
- e17: none named
- e18: none named
- e19: none named
- e20: none named
- e21: none named
- e22: none named
- e23: none named
- e24: none named
- e25: none named
- e26: none named
- e133: none named

## Console

Captured. One receive-only TCP client held the console bridge from before the first jump to Linux's login prompt after
the last entry and wrote one file: one connection, never closed or reopened, 4585376 bytes, so the capture has no gap
on the host's side. `board.sh` read that file as `X2_CONSOLE_LOG` while it ran and printed `resets=0` itself; the verdict
lines above are `board.sh x2 tally`'s after the split, the same lines. `tools/cts/x2-console-split.py` cut the file at its
28 jump lines (`sysrq: Trigger a crash`) and wrote each run's `console.txt` (`selector N: ok` for every entry). The
consoles are not copied into the slice (they print addresses).

- Every entry ends `deqp: summary: N cases begun, N with a result, 0 without`, with the record's counts
  (`imx8mp-gles3-slice.py` checked every count against LPGPR1..3 before it wrote `cases.tsv`).
- `tools/cts/imx8mp-console-scan.py` over the consoles: `recoveries 0` on every row, no `NO FINISH` line; no
  `GC7000 stall dump` and no `recover:` line.
- Every entry was ended by the image's own SoC reset (`I: sample done (0): resetting the SoC`; U-Boot then prints
  `reset cause: watchdog`, which is how that reset reads on this board), and Linux came back.

No case failed and none is NoResult. What is not Pass, by group, with the console's reason (`cases.tsv` has every name):

- e24, CompatibilityWarning: `rasterization.fbo.rbo_multisample_{4,max}.interpolation.lines_wide` ("Interpolation of
  multisampled wide lines failed") and `.primitives.lines_wide` ("Rasterization of multisampled wide lines failed");
  family gc-msaa-wide-lines.
- e24, QualityWarning ("Interpolation was calculated using projected coordinateds"; family gc-line-interpolation):
  `rasterization.interpolation.basic.{lines,line_strip,line_strip_wide}`, `projected.{lines,lines_wide}`,
  `rasterization.fbo.texture_2d.interpolation.lines` and `rbo_singlesample.interpolation.lines`.
  `basic.line_strip_wide` and `projected.lines_wide` are outside the mustpass.
- NotSupported, e3: `draw_buffers_indexed.*` (GL_EXT_draw_buffers_indexed, GL_KHR_blend_equation_advanced).
- NotSupported, e4, e5, e6, e8, e9: `fbo.blit.conversion`, `fbo.blit.default_framebuffer`, `fbo.color.*`,
  `fbo.invalidate.format` and `fbo.msaa.*` ("Format not supported"), `fbo.render.*` ("Format not supported, requires
  GL_EXT_color_buffer_float"), `fbo.blit.depth_stencil` ("Separate depth and stencil buffers not supported"),
  `fbo.msaa.{2,8}_samples` ("Sample count not supported"), `fbo.multiview` ("Multiview is not supported").
- NotSupported, e18, e19, e20: `fragment_out.{array.float,basic.float,random}` ("Unsupported attachment format").
- NotSupported, e23: `multisample.default_framebuffer` ("No multisample buffers"), `multisample.fbo_8_samples`
  ("Maximum sample count returned by glGetInternalformativ() for GL_RGBA8 is only 4"), `pbo.renderbuffer` with
  r11f_g11f_b10f, rg32f and rgba32f ("Renderbuffer format not supported"), and four `negative_api.fragment` cases
  (GL_EXT_draw_buffers_indexed).

Against `2027-01-01-x2-gles3-b3b7ccda-rows01-27p134` (the same entries at b3b7ccda) no case changed: `cases.tsv` has the
same cases with the same status and message, and every record word is the same.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
