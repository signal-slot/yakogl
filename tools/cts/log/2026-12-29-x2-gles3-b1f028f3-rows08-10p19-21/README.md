<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-b1f028f3, rows 8-10, 19-21 (entries 7-9, 18-20)

commit b1f028f3d4d8aefde5d08e9c19dda7e99f681703

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-29, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-29-x2-gles3-b1f028f3-rows08-10p19-21`, rows 8-10, 19-21 of `tools/cts/imx8mp-gles3-tree.txt` (entries 7-9, 18-20, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261229-1310-es3-b1f028f3-rows08-10p19-21-365201b4`.

## What ran

Run 2026-12-29, 13:10-13:18 UTC (the board's clock): rows 8-10, 19-21 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=7-9,18-20`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-b1f028f3` (bytes, sha256, file below `$IMX8MP_OUT`):

```
17207624 365201b47ddd5b5c83b36f1e28137a8f7f14738eed5c6a2656d6d69283b61bf1 x2/es3-b1f028f3/zephyr/zephyr.bin
53114672 c22874c2c7f661ca77a42e2665cffc83bf08f2a98824ae049ccb3f2c1373c2b8 x2/es3-b1f028f3/zephyr/zephyr.elf
38164 5b7a612379058051e8be1d1983829e7c13254e817289282fe6e38f99bbedb82f x2/es3-b1f028f3.table.conf
132944 2fff51840518bd589eb2eaa700bacc120b365448b2ac0ada7bcdccf2bf5bb2e8 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732236 7b842c954d403450601f75fe245b47581233cc870a778598800065b41a0885cc deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
Memory region         Used Size  Region Size  %age Used
           FLASH:           0 B          0 B
             RAM:     203632 KB       256 MB     77.68%
```

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit b1f028f3d4d8aefde5d08e9c19dda7e99f681703 --out $IMX8MP_OUT`: 13 `ok` lines, `preflight: all ok`.

Plan #626 (issue #24), item x2-rerun-fixes: the entries that still held failing cases of this plan at 622b54b4
(`2026-12-28-x2-gles3-622b54b4-rows08-10p19-21p46-console`), run again at a commit of origin/main that contains the
fixes `f38bd6747` (an alpha-less attachment 0 and the other draw buffers' alpha), `f2bb40175` (the blue of an RG16F
texture) and `b327c1e4e` (an ES 3.0 depth texture through the D24X8 view), each checked with
`git merge-base --is-ancestor`. The commit also has everything else that landed on main in between. The image was
built on the task machine from a clean detached worktree: `IMX8MP_BOARD=x2 DEQP_MODULE=gles3
tools/cts/imx8mp-deqp-stage1.sh gles3` (rc=0, VK-GL-CTS at its pin `93bca01` given as `CTS`), then `IMX8MP_BOARD=x2
tools/cts/imx8mp-deqp-build.sh --gles3 es3-b1f028f3 'dEQP-GLES3.info.*' --table tools/cts/imx8mp-gles3-tree.txt`
(rc=0, `check-deqp-images: the dEQP image recipes build what conformance needs`). The two stage 1 libraries have the
sha256 of the 622b54b4 slice's. The loader and the record tool (`X2_TOOLS`, outside the tree) came from the commit's
`driver/tools/kexec-zephyr`, compiled with clang (`--target=aarch64-linux-gnu -O2 -ffreestanding
-fno-stack-protector`) and linked with the Zephyr SDK's `aarch64-zephyr-elf-ld.bfd -m aarch64elf -static`.

The run, knob names only (values come from the environment; `$REC` is the records directory above), one call per
entry (`N` = 7, 8, 9, 18, 19, 20, in order; the next call started only after the previous one ended with wrapper rc 0
and a verdict other than `not_back`, `refused`, `no_jump` or `done_with_resets`):

```
TREE_ROWS=N TREE_IMAGE=$IMX8MP_OUT/x2/es3-b1f028f3/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST BOARD_UART=$BOARD_UART NAMES=0 \
  X2_TOOLS=<loader dir> X2_PING=ssh X2_KEEP_KEY=1 timeout 3600 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC      # then --check: clean
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
python3 -I tools/cts/imx8mp-console-scan.py $REC/*/console.txt
IMX8MP_BOARD=x2 python3 -I tools/cts/imx8mp-gles3-slice.py --campaign --rows 8-10,19-21 ...
```

`BOARD_UART` was the console resource's RFC 2217 bridge, which `board.sh x2` captured itself for each boot; it was
unset only while the preflight ran. `NAMES=0`: no name-page boots, the console names every case. No entry hung, and
none reset the GPU or ended through the watchdog's expiry. Nothing was typed into the console.

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e07 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b089a,000000ed,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e08 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08dc,0008017b,0000000b back_after=45s (kexec-dev: a development run, never a row)
board.sh x2 e09 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,0022012d,00000041 back_after=69s (kexec-dev: a development run, never a row)
board.sh x2 e18 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0818,000000fc,00000030 back_after=44s (kexec-dev: a development run, never a row)
board.sh x2 e19 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0830,00000108,00000030 back_after=44s (kexec-dev: a development run, never a row)
board.sh x2 e20 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08b2,00000166,00000013 back_after=47s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e7 | 0 | done | 0 | 40s | - | 0 | 237 | 237 | 0 | 0 | 0 | - |
| e8 | 0 | done | 0 | 45s | - | 0 | 398 | 379 | 8 | 11 | 0 | - |
| e9 | 0 | done | 0 | 69s | - | 0 | 400 | 301 | 34 | 65 | 0 | - |
| e18 | 0 | done | 0 | 44s | - | 0 | 300 | 252 | 0 | 48 | 0 | - |
| e19 | 0 | done | 0 | 44s | - | 0 | 312 | 264 | 0 | 48 | 0 | - |
| e20 | 0 | done | 0 | 47s | - | 0 | 377 | 358 | 0 | 19 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e7: none named
- e8: none named
- e9: none named
- e18: none named
- e19: none named
- e20: none named

## Console

Captured by `board.sh x2` itself from `BOARD_UART` for every boot, from before the jump to Linux's return after the
image's reset; each run directory's `console.txt` holds one entry (the consoles are not copied into the slice: they
print addresses). `board.sh` read `resets=0` on every verdict line from them. Every entry ends
`deqp: summary: N cases begun, N with a result, 0 without` with the record's counts (`imx8mp-gles3-slice.py` checked
every count against LPGPR1..3 before it wrote `cases.tsv`). `tools/cts/imx8mp-console-scan.py` over the consoles:
`recoveries 0` on every row, no `NO FINISH` line, no `GC7000 stall dump` or `recover:` line. Each entry ended by the
image's own SoC reset (`I: sample done (0)` for e7, e18, e19, e20 and `I: sample done (-1)` for e8, e9, the entries
with fails; U-Boot then printed `reset cause: watchdog`, which is how that reset reads on this board).

The cases that failed at 622b54b4 with "Image comparison failed" and are Pass here:

- e8: `fbo.invalidate.sub.unbind_read_{depth,depth_stencil,stencil}` and
  `fbo.invalidate.whole.unbind_read_{color,color_stencil,stencil}`.
- e9: `fbo.render.shared_colorbuffer.tex2d_rg16f`, `..._depth_rbo_depth24_stencil8`,
  `..._depth_stencil_rbo_depth24_stencil8` and `fbo.render.shared_colorbuffer_clear.tex2d_rg16f`.
- e20: `fragment_out.random.{0,11,17,27,31,33,41,43,64,71,72}`.

Every other case of these entries has the status it had in the 622b54b4 console slice. What still fails, by group,
with the console's message (`cases.tsv`'s `detail` column has it per case), all of it multisampling:

- e8: `fbo.invalidate.{sub,whole}.unbind_blit_msaa_*`: "Framebuffer is not complete:
  'GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT' at es3fFboTestCase.cpp:146".
- e9: `fbo.msaa.{2,4}_samples.*` (all formats): "Got GL_INVALID_OPERATION at es3fFboTestCase.cpp:154".
- e7, e18, e19, e20: no fail.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
