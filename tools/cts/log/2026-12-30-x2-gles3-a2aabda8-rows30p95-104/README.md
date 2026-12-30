<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-a2aabda8, rows 30, 95-104 (entries 29, 94-103)

commit a2aabda8e6a0dc78bd17508162ed0351413d9ee9

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-30, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-30-x2-gles3-a2aabda8-rows30p95-104`, rows 30, 95-104 of `tools/cts/imx8mp-gles3-tree.txt` (entries 29, 94-103, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261230-1735-es3-a2aabda8-rows30p95-104-e6359d66`.

## What ran

Run 2026-12-30, 17:35-17:49 UTC (the board's clock): rows 30, 95-104 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=29,94-103`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-a2aabda8` (bytes, sha256, file below `$IMX8MP_OUT`):

```
17201960 e6359d66aadfb863182dde32bc9376909f2fee82cf411a6574fae57d675756de x2/es3-a2aabda8/zephyr/zephyr.bin
53145072 b42d14c600e2edbf310c80ed4276c61b4ea98248ea6b1994f1e5b6310f22d6f1 x2/es3-a2aabda8/zephyr/zephyr.elf
38164 684af7b817e09427e4f94402000952890b0186681db2b358f623c8d3cd809c75 x2/es3-a2aabda8.table.conf
132944 2fff51840518bd589eb2eaa700bacc120b365448b2ac0ada7bcdccf2bf5bb2e8 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732236 7b842c954d403450601f75fe245b47581233cc870a778598800065b41a0885cc deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
Memory region         Used Size  Region Size  %age Used
           FLASH:           0 B          0 B
             RAM:     203628 KB       256 MB     77.68%
```

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit a2aabda8e6a0dc78bd17508162ed0351413d9ee9 --out $IMX8MP_OUT`: 13 `ok` lines, `preflight: all ok`.

Plan #626 (issue #24), item x2-spec-derivate-rerun: every entry with `texture.specification.*` and the entry with
`shaders.derivate.*`, at the newest commit of origin/main when the session began. It contains, each checked with
`git merge-base --is-ancestor`, `b327c1e4e` (how a depth texture is sampled), `020b7c735` (owned tiled storage is the
default) and its fixes `daf5c4660` and `7eb1c94c1`. The image is the default one, without `MSAA_FBO=1`.

The image was built on the task machine from a clean worktree of the commit: `IMX8MP_BOARD=x2 DEQP_MODULE=gles3
tools/cts/imx8mp-deqp-stage1.sh gles3` (rc=0, VK-GL-CTS at its pin `93bca01` given as `CTS`), then `IMX8MP_BOARD=x2
tools/cts/imx8mp-deqp-build.sh --gles3 es3-a2aabda8 'dEQP-GLES3.info.*' --table tools/cts/imx8mp-gles3-tree.txt`
(rc=0, `check-deqp-images: the dEQP image recipes build what conformance needs`). The loader and the record tool
(`X2_TOOLS`, outside the tree) came from the commit's `driver/tools/kexec-zephyr`, compiled with clang and linked with
the Zephyr SDK's `aarch64-zephyr-elf-ld.bfd`.

The run, knob names only (values come from the environment; `$REC` is the records directory above), one call per
entry (`N` = 29, then 94 to 103, in order):

```
TREE_ROWS=N TREE_IMAGE=$IMX8MP_OUT/x2/es3-a2aabda8/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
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
board.sh x2 e29 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00780450,00000000 back_after=82s (kexec-dev: a development run, never a row)
board.sh x2 e94 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08ac,00000076,00000000 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e95 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0884,00000062,00000000 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e96 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e6,00000093,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e97 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0840,00000040,00000000 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e98 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08c6,00000083,00000000 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e99 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08bc,0000007e,00000000 back_after=38s (kexec-dev: a development run, never a row)
board.sh x2 e100 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08c0,00000080,00000000 back_after=42s (kexec-dev: a development run, never a row)
board.sh x2 e101 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0826,000000b3,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e102 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08be,0000007f,00000000 back_after=42s (kexec-dev: a development run, never a row)
board.sh x2 e103 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08b8,0000007c,00000000 back_after=36s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e29 | 0 | done | 0 | 82s | - | 0 | 1224 | 1104 | 120 | 0 | 0 | - |
| e94 | 0 | done | 0 | 41s | - | 0 | 118 | 118 | 0 | 0 | 0 | - |
| e95 | 0 | done | 0 | 41s | - | 0 | 98 | 98 | 0 | 0 | 0 | - |
| e96 | 0 | done | 0 | 40s | - | 0 | 147 | 147 | 0 | 0 | 0 | - |
| e97 | 0 | done | 0 | 37s | - | 0 | 64 | 64 | 0 | 0 | 0 | - |
| e98 | 0 | done | 0 | 41s | - | 0 | 131 | 131 | 0 | 0 | 0 | - |
| e99 | 0 | done | 0 | 38s | - | 0 | 126 | 126 | 0 | 0 | 0 | - |
| e100 | 0 | done | 0 | 42s | - | 0 | 128 | 128 | 0 | 0 | 0 | - |
| e101 | 0 | done | 0 | 40s | - | 0 | 179 | 179 | 0 | 0 | 0 | - |
| e102 | 0 | done | 0 | 42s | - | 0 | 127 | 127 | 0 | 0 | 0 | - |
| e103 | 0 | done | 0 | 36s | - | 0 | 124 | 124 | 0 | 0 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e29: none named
- e94: none named
- e95: none named
- e96: none named
- e97: none named
- e98: none named
- e99: none named
- e100: none named
- e101: none named
- e102: none named
- e103: none named

## Console

Captured by `board.sh x2` itself from `BOARD_UART` for every boot, from before the jump to Linux's return after the
image's reset (the consoles are not copied into the slice: they print addresses). `tools/cts/imx8mp-console-scan.py`
over them: `recoveries 0` on every row, no `NO FINISH` line, no `GC7000 stall dump` or `recover:` line. Every entry
ran whole (`deqp: summary: N cases begun, N with a result, 0 without`).

What does not pass, with the console's message (`cases.tsv`'s `detail` column has it per case):

- e29, `shaders.derivate.{dfdx,dfdy,fwidth}.{fbo_msaa2,fbo_msaa4,fastest.fbo_msaa4,nicest.fbo_msaa4,texture.msaa4}.*`:
  "Runtime check failed: 'gl.checkFramebufferStatus(GL_FRAMEBUFFER) == GL_FRAMEBUFFER_COMPLETE' at
  es3fShaderDerivateTests.cpp:757". These are the multisampled framebuffer cases; the image has no `MSAA_FBO=1`.

Entries 94-103, `texture.specification.*`, pass whole. That includes the `depth_component32f` and `depth32f_stencil8`
cases of `teximage2d_depth`, `teximage2d_depth_pbo`, `teximage3d_depth`, `teximage3d_depth_pbo`, `texsubimage2d_depth`
and `texsubimage3d_depth`, which failed at 622b54b4 with "Image comparison failed"
(`2026-12-29-x2-gles3-622b54b4-rows92-106`).

No case is worse than in the newest earlier slice of its entry: `2026-12-29-x2-gles3-622b54b4-rows92-106` for entries
94-103, `2026-12-30-x2-gles3-622b54b4-rows28p30p46p48p53p118-122p129` for entry 29, where every status is the same.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
