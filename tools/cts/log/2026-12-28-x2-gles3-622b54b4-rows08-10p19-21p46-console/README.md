<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-622b54b4, rows 8-10, 19-21, 46 (entries 7-9, 18-20, 45)

commit 622b54b415788fb191783ee8fd29db6485bb0d72

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-28, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-28-x2-gles3-622b54b4-rows08-10p19-21p46-console`, rows 8-10, 19-21, 46 of `tools/cts/imx8mp-gles3-tree.txt` (entries 7-9, 18-20, 45, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261228-1458-es3-622b54b4-rows08-10p19-21p46-console-0523145c`.

## What ran

Run 2026-12-28, 14:59-15:09 UTC (the board's clock): rows 8-10, 19-21, 46 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=7-9,18-20,45`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-622b54b4` (bytes, sha256, file below `$IMX8MP_OUT`):

```
17195984 0523145c5b5df7ebef9cc9ae48a19b9e76ecc582e79c1ab89aa3da1b56b26b7d x2/es3-622b54b4/zephyr/zephyr.bin
53017424 42eca755fe104a79002ac1a8e6e93eabf685da4dc785756e750fc458381e8049 x2/es3-622b54b4/zephyr/zephyr.elf
38164 5b7a612379058051e8be1d1983829e7c13254e817289282fe6e38f99bbedb82f x2/es3-622b54b4.table.conf
132944 2fff51840518bd589eb2eaa700bacc120b365448b2ac0ada7bcdccf2bf5bb2e8 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732236 7b842c954d403450601f75fe245b47581233cc870a778598800065b41a0885cc deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
Memory region         Used Size  Region Size  %age Used
           FLASH:           0 B          0 B
             RAM:     203620 KB       256 MB     77.67%
```

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit 622b54b415788fb191783ee8fd29db6485bb0d72 --out $IMX8MP_OUT`: 14 `ok` lines, `preflight: all ok`.

Plan #626 (issue #24), item x2-console-residue: the same entries as the 622b54b4 slices of plan #623
(`2026-12-28-x2-gles3-622b54b4-rows03-10`, `-rows19-21` and `-rows30p46p48p53p118-122p129`), run again from the
same image with the console read, so that each case's dEQP message is in `cases.tsv`. The image was built on the
task machine from a clean detached worktree of the commit above: stage 1 from the dependency cache's VK-GL-CTS
tree at its pin (`93bca01`, with its external sources) given as `CTS`, `IMX8MP_BOARD=x2 DEQP_MODULE=gles3
tools/cts/imx8mp-deqp-stage1.sh gles3` (rc=0), then `IMX8MP_BOARD=x2 tools/cts/imx8mp-deqp-build.sh --gles3
es3-622b54b4 'dEQP-GLES3.info.*' --table tools/cts/imx8mp-gles3-tree.txt` (rc=0, `check-deqp-images: the dEQP
image recipes build what conformance needs`). Its `zephyr.bin` has the same sha256 as the image of plan #623's
sessions. The loader and the record tool (`X2_TOOLS`, outside the tree) came from the commit's
`driver/tools/kexec-zephyr`, compiled with clang (`--target=aarch64-linux-gnu -O2 -ffreestanding
-fno-stack-protector`) and linked with the Zephyr SDK's `aarch64-zephyr-elf-ld.bfd -m aarch64elf -static`.

The run, knob names only (values come from the environment; `$REC` is
`records/x2/20261228-1458-es3-622b54b4-rows08-10p19-21p46-console-0523145c`, gitignored), one call per entry
(`N` = 7, 8, 9, 18, 19, 20, 45, in order; the next call started only after the previous one ended with wrapper
rc 0 and a verdict other than `not_back`, `refused`, `no_jump` or `done_with_resets`):

```
TREE_ROWS=N TREE_IMAGE=$IMX8MP_OUT/x2/es3-622b54b4/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST BOARD_UART=$BOARD_UART NAMES=0 \
  X2_TOOLS=<loader dir> X2_PING=ssh X2_KEEP_KEY=1 timeout 3600 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC      # then --check: clean
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
python3 -I tools/cts/imx8mp-console-scan.py $REC/*/console.txt
IMX8MP_BOARD=x2 python3 -I tools/cts/imx8mp-gles3-slice.py --campaign --rows 8-10,19-21,46 ...
```

`BOARD_UART` was the console resource's RFC 2217 bridge, which `board.sh x2` probed and then
captured itself for each boot (`tools/uart_rfc2217.py capture`), so no outside console tool held the bridge and
no split was needed. `NAMES=0`: no name-page boots, the console names every case. Every jump ended `rc=0
verdict=done boot_verdict=complete`, well inside WDOG1's 600 s; none needed the host `timeout`, none hung.
`X2_KEEP_KEY=1` put the persisted `authorized_keys` back after every entry. Nothing was typed into the console;
nothing on the board was written outside the tmpfs `/tmp/yakogl-kexec` apart from that file and board.sh's own
lease file. The slice writer refuses a name with a suffix, so it wrote the slice as
`2026-12-28-x2-gles3-622b54b4-rows08-10p19-21p46` under `$TMPDIR` and the directory was then given the
`-console` suffix (in its name and in the name lines of `slice.txt`, `cases.tsv` and this README).

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e07 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b089a,000000ed,00000000 back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 e08 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08dc,000e0175,0000000b back_after=46s (kexec-dev: a development run, never a row)
board.sh x2 e09 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00260129,00000041 back_after=70s (kexec-dev: a development run, never a row)
board.sh x2 e18 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0818,000000fc,00000030 back_after=44s (kexec-dev: a development run, never a row)
board.sh x2 e19 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0830,00000108,00000030 back_after=44s (kexec-dev: a development run, never a row)
board.sh x2 e20 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08b2,000b015b,00000013 back_after=47s (kexec-dev: a development run, never a row)
board.sh x2 e45 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0870,00000258,00000000 back_after=66s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e7 | 0 | done | 0 | 39s | - | 0 | 237 | 237 | 0 | 0 | 0 | - |
| e8 | 0 | done | 0 | 46s | - | 0 | 398 | 373 | 14 | 11 | 0 | - |
| e9 | 0 | done | 0 | 70s | - | 0 | 400 | 297 | 38 | 65 | 0 | - |
| e18 | 0 | done | 0 | 44s | - | 0 | 300 | 252 | 0 | 48 | 0 | - |
| e19 | 0 | done | 0 | 44s | - | 0 | 312 | 264 | 0 | 48 | 0 | - |
| e20 | 0 | done | 0 | 47s | - | 0 | 377 | 347 | 11 | 19 | 0 | - |
| e45 | 0 | done | 0 | 66s | - | 0 | 600 | 600 | 0 | 0 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e7: none named
- e8: none named
- e9: none named
- e18: none named
- e19: none named
- e20: none named
- e45: none named

## Console

Captured by `board.sh x2` itself from `BOARD_UART` for every boot, from before the jump to Linux's login after
the image's reset; each run directory's `console.txt` holds one entry (the consoles are not copied into the
slice: they print addresses). `board.sh` read `resets=0` on every verdict line from them. Every entry ends
`deqp: summary: N cases begun, N with a result, 0 without` with the record's counts (`imx8mp-gles3-slice.py`
checked every count against LPGPR1..3 before it wrote `cases.tsv`). `tools/cts/imx8mp-console-scan.py` over the
seven consoles: `recoveries 0` on every row, no `NO FINISH` line, no `GC7000 stall dump` or `recover:` line.
Each entry ended by the image's own SoC reset (`I: sample done (0)` for e7, e18, e19, e45 and `I: sample done
(-1)` for e8, e9, e20, the entries with fails; U-Boot then printed `reset cause: watchdog`, which is how that
reset reads on this board), not by the watchdog expiring.

What failed, by group, with the console's message (`cases.tsv`'s `detail` column has it per case):

- e8: `fbo.invalidate.{sub,whole}.unbind_blit_msaa_*` (8 cases): "Framebuffer is not complete:
  'GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT' at es3fFboTestCase.cpp:146".
- e8: `fbo.invalidate.sub.unbind_read_{depth,depth_stencil,stencil}` and
  `fbo.invalidate.whole.unbind_read_{color,color_stencil,stencil}`: "Image comparison failed".
- e9: `fbo.msaa.{2,4}_samples.*` (all formats): "Got GL_INVALID_OPERATION at es3fFboTestCase.cpp:154", with the
  driver's `I: GL error 0x502 in glRenderbufferStorageMultisample` before it.
- e9: `fbo.render.shared_colorbuffer.tex2d_rg16f`, `..._depth_rbo_depth24_stencil8`,
  `..._depth_stencil_rbo_depth24_stencil8` and `fbo.render.shared_colorbuffer_clear.tex2d_rg16f`: "Image
  comparison failed".
- e20: `fragment_out.random.{0,11,17,27,31,33,41,43,64,71,72}`: "Image comparison failed".
- e7, e18, e19, e45: no fail. In e45, `shaders.random.all_features.fragment.{6,16,21,48,72}` are Pass.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
