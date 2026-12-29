<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-622b54b4, rows 3-10 (entries 2-9)

commit 622b54b415788fb191783ee8fd29db6485bb0d72

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-28, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-28-x2-gles3-622b54b4-rows03-10`, rows 3-10 of `tools/cts/imx8mp-gles3-tree.txt` (entries 2-9, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261228-0405-es3-622b54b4-rows03-10-0523145c`.

## What ran

Run 2026-12-28, 04:05-04:33 UTC (the board's clock): rows 3-10 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=2-9`), one boot per entry.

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

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit 622b54b415788fb191783ee8fd29db6485bb0d72 --out $IMX8MP_OUT`: 13 `ok` lines, `preflight: all ok`.

Plan #623 (issue #24), item x2s1b: session 1 of the plan's X2 dEQP-GLES3 campaign, rows 3-10 (draw, fbo, and
the clipping/clear/dither entry before them). The commit above was origin/main's tip when the session started
(fetched over HTTPS from github.com/signal-slot/yakogl, `main`); `python3 -I tools/check_reader_inventory.py
--unresolved` exited 0 on it. The image was built on the task machine from a worktree of that commit with no
local change: stage 1 from the dependency cache's VK-GL-CTS tree at its pin (`93bca01`, with its external
sources) given as `CTS`, `IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh gles3` (rc=0), then
`IMX8MP_BOARD=x2 tools/cts/imx8mp-deqp-build.sh --gles3 es3-622b54b4 'dEQP-GLES3.info.*' --table
tools/cts/imx8mp-gles3-tree.txt` (rc=0, `check-deqp-images: the dEQP image recipes build what conformance
needs`). The loader and the record tool (`X2_TOOLS`, outside the tree) came from the commit's
`driver/tools/kexec-zephyr`, compiled with clang (`--target=aarch64-linux-gnu`, the README's flags) and linked
with the Zephyr SDK's `aarch64-zephyr-elf-ld.bfd -m aarch64elf`.

The run, knob names only (values come from the environment; `$REC` is
`records/x2/20261228-0405-es3-622b54b4-rows03-10-0523145c`, gitignored), one call per entry (`N` = 2 to 9, in
order; the next call started only after the previous one ended with wrapper rc 0):

```
TREE_ROWS=N TREE_IMAGE=$IMX8MP_OUT/x2/es3-622b54b4/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_TOOLS=<loader dir> \
  X2_PING=ssh X2_KEEP_KEY=1 timeout 7000 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC      # then --check: 91 files clean
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
tools/cts/slices.py cases --mustpass tools/cts/gles3-mustpass.txt <this directory>
```

The session held the board only, not its console (armadillo-x2-console was not leased), so `BOARD_UART` and
`X2_CONSOLE_LOG` were unset and the failing cases were named the console-free way: `NAMES` was left at its
default, so after each entry with fails `board.sh x2 tree` ran the same image again with the `DEQP_FAILS` page
selectors, four names a boot (e8: 4 page boots, e9: 10). Every one of the 22 jumps ended `rc=0 verdict=done
boot_verdict=complete`, by the image's own SoC reset; none needed the host `timeout`, none hung. `X2_KEEP_KEY=1`
put the persisted `authorized_keys` back after every entry (sha256 unchanged). Nothing was typed into the
console; nothing on the board was written outside the tmpfs `/tmp/yakogl-kexec` apart from that file and
board.sh's own lease file.

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e02 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b087a,000002dd,00000000 back_after=87s (kexec-dev: a development run, never a row)
board.sh x2 e03 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b08e0,00000144,0000004c back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e04 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b08cc,00000122,00000064 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e05 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b08de,000000e1,0000002e back_after=47s (kexec-dev: a development run, never a row)
board.sh x2 e06 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b08ce,00000166,00000021 back_after=67s (kexec-dev: a development run, never a row)
board.sh x2 e07 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b089a,000000ed,00000000 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e08 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b08dc,000e0175,0000000b back_after=50s (kexec-dev: a development run, never a row)
board.sh x2 e09 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b08e0,00260129,00000041 back_after=65s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e2 | 0 | done | unread | 87s | - | 0 | 733 | 733 | 0 | 0 | 0 | - |
| e3 | 0 | done | unread | 55s | - | 0 | 400 | 324 | 0 | 76 | 0 | - |
| e4 | 0 | done | unread | 55s | - | 0 | 390 | 290 | 0 | 100 | 0 | - |
| e5 | 0 | done | unread | 47s | - | 0 | 271 | 225 | 0 | 46 | 0 | - |
| e6 | 0 | done | unread | 67s | - | 0 | 391 | 358 | 0 | 33 | 0 | - |
| e7 | 0 | done | unread | 35s | - | 0 | 237 | 237 | 0 | 0 | 0 | - |
| e8 | 0 | done | unread | 50s | - | 4 | 398 | 373 | 14 | 11 | 0 | - |
| e9 | 0 | done | unread | 65s | - | 10 | 400 | 297 | 38 | 65 | 0 | - |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e2: none named
- e3: none named
- e4: none named
- e5: none named
- e6: none named
- e7: none named
- e8: 14 failing: dEQP-GLES3.functional.fbo.invalidate.sub.unbind_blit_msaa_color; dEQP-GLES3.functional.fbo.invalidate.sub.unbind_blit_msaa_depth; dEQP-GLES3.functional.fbo.invalidate.sub.unbind_blit_msaa_depth_stencil; dEQP-GLES3.functional.fbo.invalidate.sub.unbind_blit_msaa_stencil; dEQP-GLES3.functional.fbo.invalidate.sub.unbind_read_depth; dEQP-GLES3.functional.fbo.invalidate.sub.unbind_read_depth_stencil; dEQP-GLES3.functional.fbo.invalidate.sub.unbind_read_stencil; dEQP-GLES3.functional.fbo.invalidate.whole.unbind_blit_msaa_color; dEQP-GLES3.functional.fbo.invalidate.whole.unbind_blit_msaa_depth; dEQP-GLES3.functional.fbo.invalidate.whole.unbind_blit_msaa_depth_stencil; dEQP-GLES3.functional.fbo.invalidate.whole.unbind_blit_msaa_stencil; dEQP-GLES3.functional.fbo.invalidate.whole.unbind_read_color; dEQP-GLES3.functional.fbo.invalidate.whole.unbind_read_color_stencil; dEQP-GLES3.functional.fbo.invalidate.whole.unbind_read_stencil
- e9: 38 failing: dEQP-GLES3.functional.fbo.msaa.2_samples.depth24_stencil8; dEQP-GLES3.functional.fbo.msaa.2_samples.depth32f_stencil8; dEQP-GLES3.functional.fbo.msaa.2_samples.depth_component16; dEQP-GLES3.functional.fbo.msaa.2_samples.depth_component24; dEQP-GLES3.functional.fbo.msaa.2_samples.depth_component32f; dEQP-GLES3.functional.fbo.msaa.2_samples.r16f; dEQP-GLES3.functional.fbo.msaa.2_samples.r8; dEQP-GLES3.functional.fbo.msaa.2_samples.rg16f; dEQP-GLES3.functional.fbo.msaa.2_samples.rg8; dEQP-GLES3.functional.fbo.msaa.2_samples.rgb10_a2; dEQP-GLES3.functional.fbo.msaa.2_samples.rgb565; dEQP-GLES3.functional.fbo.msaa.2_samples.rgb5_a1,dEQP-GLES3.functional.fbo.render.recreate_color.tex2d_rg8ui_depth_stencil_rbo_depth24_stencil8; dEQP-GLES3.functional.fbo.msaa.2_samples.rgb8; dEQP-GLES3.functional.fbo.msaa.2_samples.rgba4; dEQP-GLES3.functional.fbo.msaa.2_samples.rgba8; dEQP-GLES3.functional.fbo.msaa.2_samples.srgb8_alpha8; dEQP-GLES3.functional.fbo.msaa.2_samples.stencil_index8; dEQP-GLES3.functional.fbo.msaa.4_samples.depth24_stencil8; dEQP-GLES3.functional.fbo.msaa.4_samples.depth32f_stencil8; dEQP-GLES3.functional.fbo.msaa.4_samples.depth_component16; dEQP-GLES3.functional.fbo.msaa.4_samples.depth_component24; dEQP-GLES3.functional.fbo.msaa.4_samples.depth_component32f; dEQP-GLES3.functional.fbo.msaa.4_samples.r16f; dEQP-GLES3.functional.fbo.msaa.4_samples.r8; dEQP-GLES3.functional.fbo.msaa.4_samples.rg16f; dEQP-GLES3.functional.fbo.msaa.4_samples.rg8; dEQP-GLES3.functional.fbo.msaa.4_samples.rgb10_a2; dEQP-GLES3.functional.fbo.msaa.4_samples.rgb565; dEQP-GLES3.functional.fbo.msaa.4_samples.rgb5_a1; dEQP-GLES3.functional.fbo.msaa.4_samples.rgb8; dEQP-GLES3.functional.fbo.msaa.4_samples.rgba4; dEQP-GLES3.functional.fbo.msaa.4_samples.rgba8; dEQP-GLES3.functional.fbo.msaa.4_samples.srgb8_alpha8; dEQP-GLES3.functional.fbo.msaa.4_samples.stencil_index8; dEQP-GLES3.functional.fbo.render.shared_colorbuffer.tex2d_rg16f; dEQP-GLES3.functional.fbo.render.shared_colorbuffer.tex2d_rg16f_depth_rbo_depth24_stencil8; dEQP-GLES3.functional.fbo.render.shared_colorbuffer.tex2d_rg16f_depth_stencil_rbo_depth24_stencil8; dEQP-GLES3.functional.fbo.render.shared_colorbuffer_clear.tex2d_rg16f

## Console

Not captured: the console was not leased to this session, so `board.sh` printed `resets=unread` on every
verdict line and GPU recoveries were not read. The record (LPGPR1..3) is the result; no dEQP detail message is
in `cases.tsv`.

## The slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: `listed=notpass`, the mustpass cases of
rows 3-10 that failed, from the count table `results.tsv` (`slices.py cases` printed one "resets unread (no
console read), not a measured 0" note per entry, the reason it exits 1; `slices.py check` passes). The count
table names failing cases only: the NotSupported cases of these rows (the `n.s.` column above) are counted, not
named.

One name page of e9 recorded a CRC that two names share (`ec9b`: `fbo.msaa.2_samples.rgb5_a1` and
`fbo.render.recreate_color.tex2d_rg8ui_depth_stencil_rbo_depth24_stencil8`, docs/es3/board-recipe-imx8mp.md).
It appears once, between `fbo.msaa.2_samples.rgb565` and `.rgb8`, so it is the msaa case; with it e9 has 38 names
for 38 fails. `cases.tsv` keeps `fbo.msaa.2_samples.rgb5_a1` and leaves the `recreate_color` name out (its title
line says so); `results.tsv` keeps both names as the page decoded them.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.
