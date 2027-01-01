<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-a74637cb, rows 7-10, 19-21 (entries 6-9, 18-20)

commit a74637cb41fcfa23a0cc69acda9a3f5d8b28ed12

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) in place of the Verdin i.MX8MP (same SoC and GPU), which is off the farm.

Run 2027-01-01, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2027-01-01-x2-gles3-a74637cb-targets`, rows 7-10, 19-21 of `tools/cts/imx8mp-gles3-tree.txt` (entries 6-9, 18-20, counted from 0 as the
selector does), one crash-route kexec per entry, from the commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20270101-1622-es3-a74637cb-targets-9a9cb75c`.

## What ran

Run 2027-01-01, 16:22-16:34 UTC (the host's clock): rows 7-10, 19-21 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=6-9,18-20`), one boot per entry, in the order 18, 19, 20, 6, 7, 8, 9.

Plan #583 (issue #24, owned tiled storage on the GC7000UL), item x2-targets-deqp. Purpose: the colour-target sets after
`src/vivante/wide_target.rs` (deleted in `6ed9e19a4`) and `src/vivante/tiled_rt.rs` (deleted in `a7be37c62`) are gone, and
before `src/vivante/ds_cache.rs` is deleted, so that a fault has one cause. The commit was the tip of origin/main when the
image was built. `git ls-tree` finds neither file in it, it still has `ds_cache.rs`, and it contains `821304e8c`.

| set | entries |
|---|---|
| `fragment_out` | 18, 19, 20 |
| `fbo.color` | 6 |
| `fbo.depth` | 8 |
| `fbo.msaa` | 9 |
| `fbo.completeness` | 6, 7, 8 |
| `fbo.invalidate.{sub,whole}.unbind_blit_{color,depth,depth_stencil,stencil}` and `..._msaa_*` | 8 |

Every mustpass case of these sets ran; nothing was left out. The entries also hold the rest of `fbo.invalidate`,
`fbo.multiview`, `fbo.render`, `fbo.stencil`, `fence_sync` and `implementation_limits`, which are in `cases.tsv` too.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-a74637cb` (bytes, sha256, file below `$IMX8MP_OUT`):

```
17250264 9a9cb75cebdfc2f2770134ccc69bec5e7e92b471da8b8e9a7708eb2d1446c493 x2/es3-a74637cb/zephyr/zephyr.bin
53493968 924a98dff7878659f5462040744849ee8fa1485ce444a18d4b3f59451764f39b x2/es3-a74637cb/zephyr/zephyr.elf
38164 684af7b817e09427e4f94402000952890b0186681db2b358f623c8d3cd809c75 x2/es3-a74637cb.table.conf
132944 a6268a5ced4776571545147220ba2520c97c103b71d2bd9708970810ede01ea7 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732364 ee053c084bd86f8daeea8fb714b9e03c20365dcdf3167ba1c71722bce07833af deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
Memory region         Used Size  Region Size  %age Used
           FLASH:           0 B          0 B
             RAM:     203720 KB       256 MB     77.71%
```

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit a74637cb41fcfa23a0cc69acda9a3f5d8b28ed12 --out $IMX8MP_OUT`: 14 `ok` lines, `preflight: all ok`.

Built on the task machine from a clean detached worktree of the commit, with VK-GL-CTS at its pin (`93bca01`) given as
`CTS`: stage 1 rc=0, the image rc=0, `check-deqp-images: the dEQP image recipes build what conformance needs`. `MSAA_FBO=1`
was given; it is also the X2 GLES3 image's default, so `slice.txt` has no `variant=`. The image's `.config` has
`CONFIG_YAKOGL_MSAA_FBO=y`. The loader and the record tool (`X2_TOOLS`, outside the tree) are the commit's
`driver/tools/kexec-zephyr`, compiled with clang and linked with the Zephyr SDK's `aarch64-zephyr-elf-ld.bfd`.

The commands, knob names only (values come from the environment; `$REC` is the records directory above; one call per
entry, `N` = 18, 19, 20, 6, 7, 8, 9):

```
IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh gles3
IMX8MP_BOARD=x2 MSAA_FBO=1 tools/cts/imx8mp-deqp-build.sh --gles3 es3-a74637cb 'dEQP-GLES3.info.*' \
  --table tools/cts/imx8mp-gles3-tree.txt
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-a74637cb/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST BOARD_UART=$BOARD_UART X2_PING=ssh X2_KEEP_KEY=1 \
  X2_TOOLS=<loader dir> timeout 1800 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC      # then --check: clean
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
python3 -I tools/cts/imx8mp-console-scan.py $REC/*/console.txt
python3 -I tools/cts/imx8mp-gles3-slice.py --campaign --rows 7-10,19-21 ...
```

The slice writer names a slice by its rows, so the directory was renamed, and this README and `slice.txt`'s `scope=`
were completed by hand; `cases.tsv` and the tally are the writer's.

**Entry 8 ran twice.** At 16:30 it ended clean, but the serial bridge gave board.sh's capture no byte (`console.raw` is
empty; the cause is not known), so there was no status per case. It was run again at 16:33 for its console, and that run
is the one of this slice. Both runs have the same three record words (394 passed, 0 failed, 4 not supported). The first
run's line:

```
board.sh x2 e08 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b08dc,0000018a,00000004 back_after=51s (kexec-dev: a development run, never a row)
```

No other entry was run twice. None hung, and nothing was typed into the console.

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e06 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08ce,00000166,00000021 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e07 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b089a,000000ed,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e08 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08dc,0000018a,00000004 back_after=50s (kexec-dev: a development run, never a row)
board.sh x2 e09 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000150,00000040 back_after=66s (kexec-dev: a development run, never a row)
board.sh x2 e18 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0818,000000fc,00000030 back_after=46s (kexec-dev: a development run, never a row)
board.sh x2 e19 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0830,00000108,00000030 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e20 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08b2,00000166,00000013 back_after=47s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e6 | 0 | done | 0 | 55s | - | 0 | 391 | 358 | 0 | 33 | 0 | - |
| e7 | 0 | done | 0 | 40s | - | 0 | 237 | 237 | 0 | 0 | 0 | - |
| e8 | 0 | done | 0 | 50s | - | 0 | 398 | 394 | 0 | 4 | 0 | - |
| e9 | 0 | done | 0 | 66s | - | 0 | 400 | 336 | 0 | 64 | 0 | - |
| e18 | 0 | done | 0 | 46s | - | 0 | 300 | 252 | 0 | 48 | 0 | - |
| e19 | 0 | done | 0 | 41s | - | 0 | 312 | 264 | 0 | 48 | 0 | - |
| e20 | 0 | done | 0 | 47s | - | 0 | 377 | 358 | 0 | 19 | 0 | - |

## Not-pass list

No case failed in any entry (`tally-results.tsv` names none). By the console, every case that is not Pass is NotSupported,
which is not a pass: these formats and sample counts were not tested. `cases.tsv` has every name.

- "Unsupported attachment format" or "Format not supported": `r11f_g11f_b10f`, `r32f`, `rg32f` and `rgba32f` in
  `fragment_out.{array,basic}.float`, `fbo.color`, `fbo.msaa`, `fbo.render` and `fbo.invalidate` ("requires
  GL_EXT_color_buffer_float" in `fbo.render`), and the `fragment_out.random` cases that drew such a format.
- "Sample count not supported": `fbo.msaa.8_samples` and `fbo.msaa.2_samples.rgba16f`.
- "Multiview is not supported": `fbo.multiview`.

What the two deleted files served is tested and passes: 64-bit targets (`rgba16f`, `rgba16i`, `rgba16ui`, `rg32i`,
`rg32ui`), 128-bit integer targets (`rgba32i`, `rgba32ui`), the other integer targets, and the mixed-format
`fragment_out.random` cases whose formats are supported.

## Against the earlier slices

Each case was compared with the newest earlier X2 dEQP-GLES3 slice that has it (newest by commit), whatever its build, and
again with default builds alone. **No case differs in status**, and no case lacks an earlier result. The slices compared with:

- `2026-12-31-x2-gles3-b47e7498-rows09-10p24-25p30p53` (entries 8 and 9)
- `2026-12-30-x2-gles3-fd3e9bb6-rows08-10p19-21p25` (entries 7 and 18 to 20)
- `2026-12-30-x2-gles3-622b54b4-rows03-07p24-26` (entry 6), and `2026-12-30-x2-gles3-4821b037-msaa` for the `fbo.color.tex2d`
  cases, which it has later

Both deleted files are still in all four of those commits.

## Console

`eNN.console.txt` is board.sh's console of entry NN from `Starting crashdump kernel` to U-Boot's `reset cause:` line, with
control and non-ASCII bytes removed and addresses redacted. Every entry ends `deqp: summary: N cases begun, N with a
result, 0 without`, and its counts are the record's (`imx8mp-gles3-slice.py` checked them before it wrote `cases.tsv`).
`tools/cts/imx8mp-console-scan.py`: `recoveries 0` on every row. There is no `NO FINISH`, `GC7000 stall dump`, `recover:` or
refused-draw line. Every entry ended by the image's own reset (`I: sample done (0): resetting the SoC`; U-Boot then prints
`reset cause: watchdog`, which is how that reset reads on this board).

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
