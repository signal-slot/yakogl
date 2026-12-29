<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 row 27 part b (entry 26, builtin precision normalize to sin) at 622b54b4

commit 622b54b415788fb191783ee8fd29db6485bb0d72

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-28, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-28-x2-gles3-622b54b4-rows27b`, part b of row 27 of `tools/cts/imx8mp-gles3-tree.txt` (entry 26, counted from 0 as the selector
does), one crash-route kexec, at the campaign commit above. The Toradex Verdin iMX8M Plus is off the farm; by the
owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never a row") are rows of this campaign.
The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3 slice on the Armadillo-X2". Its other half is
the slice `2026-12-28-x2-gles3-622b54b4-rows27a`; the two together hold every mustpass case of row 27 once.

Records (gitignored): `records/x2/20261228-1109-es3-622b54b4-rows27b-616d0b87`.

## Why row 27 ran in two parts

Plan #623 (issue #24), item x2s3b. Entry 26 does not fit the image's watchdog window (`CONFIG_GC_BOARD_WDOG_SECONDS`,
600 s) on the X2. The same session first ran it unsplit from the campaign image `x2/es3-622b54b4` (zephyr.bin
sha256 `0523145c`, the image of `2026-12-28-x2-gles3-622b54b4-rows03-10`):

```
board.sh x2 e26 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b0817,0000022b,00000000 back_after=687s (kexec-dev: a development run, never a row)
```

That boot came back 687 s after the jump with 21 s of uptime: it was reset about 665 s after the jump, which
is the WDOG1 expiry after the 600 s feeding bound, not the image's own reset. Its record counts the cases
that gave a result before the watchdog ended it. The cases after them never began, and without a console
nothing names them (the X2's three-word record has no `begun`), so that run is not a slice: its count table
would read the cases that never began as passed. The earlier console-read run of this entry (`2026-12-23-x2-gles3-11544520-rows27p86-91p106`)
ended the same way after `precision.reflect.highp_fragment.vec2` (family `gc-precision-watchdog-end`).

So the entry was split in two, without changing any other entry: two images built from the same worktree of
the campaign commit, with no change to the source, from a table that is `tools/cts/imx8mp-gles3-tree.txt` with
its entry 26 cut at `precision.normalize.*` (part a: its first 18 patterns, `dot` to `mul`; part b: its last
10, `normalize` to `sin`). The other 132 entries are byte-identical in each image's `table.conf`. The split
table is not committed: recipe step 16's committed split (`imx8mp-gles3-gen.py`'s `SPLIT`) renumbers every
later entry and restarts the campaign, which this item does not do. The record's `tree.txt` filter of e26 was set
to the filter the image ran before `board.sh x2 tally`, so the filter column of `tally-results.tsv` for entry
26 is part b's.

## What ran

Run 2026-12-28, 11:09-11:17 UTC (the board's clock): part b of row 27 (`TREE_ROWS=26`), one boot.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-622b54b4-r27b` (bytes, sha256, file below `$IMX8MP_OUT`):

```
17195984 616d0b87812c808a40b987ab2aef2e96af4d378073b54d2d7b437531ae698f08 x2/es3-622b54b4-r27b/zephyr/zephyr.bin
53016944 089f4841518e2acf954b3145c9a9cb3f80918393c95141aa87983e9151882e8f x2/es3-622b54b4-r27b/zephyr/zephyr.elf
36971 29e5fb2782b08586bf63fff12031327f7b68f71d0b0abeb0cdbcd631904512e2 x2/es3-622b54b4-r27b.table.conf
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

The image was built in a worktree of the campaign commit with no local change. Stage 1 came from the dependency
cache's VK-GL-CTS tree at its pin (`93bca01`, with its external sources) given as `CTS`:
`IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh gles3` (rc=0). The campaign image was then
built with `IMX8MP_BOARD=x2 tools/cts/imx8mp-deqp-build.sh --gles3 es3-622b54b4 'dEQP-GLES3.info.*' --table
tools/cts/imx8mp-gles3-tree.txt` (rc=0; zephyr.bin sha256 `0523145c`, the same bytes as session 1's). This
part's image was built with the same command, named `es3-622b54b4-r27b`, with `--table` pointing at the
split table (rc=0, `check-deqp-images: the dEQP image recipes build what conformance needs`). The image stamp
reads `YAKOGL_SAMPLE_TABLE=6c5b8a70 YAKOGL_SAMPLE_TREE=622b54b41`, and the zephyr.bin carries the marker `gc_wdog_arm: armed`. The loader and the record tool (`X2_TOOLS`,
outside the tree) came from the commit's `driver/tools/kexec-zephyr`. They were compiled with clang
(`--target=aarch64-linux-gnu`, the README's flags) and linked with the Zephyr SDK's
`aarch64-zephyr-elf-ld.bfd -m aarch64elf`.

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit 622b54b415788fb191783ee8fd29db6485bb0d72 --out $IMX8MP_OUT`
(before the session's first jump): 13 `ok` lines, `preflight: all ok`.

The run, knob names only (values come from the environment; `$REC` is `records/x2/20261228-1109-es3-622b54b4-rows27b-616d0b87`):

```
TREE_ROWS=26 TREE_IMAGE=$IMX8MP_OUT/x2/es3-622b54b4-r27b/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_TOOLS=<loader dir> \
  X2_PING=ssh X2_KEEP_KEY=1 timeout 7000 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC      # then --check: 7 files clean
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
```

The session held the board only, not its console (armadillo-x2-console was not leased), so `BOARD_UART` and
`X2_CONSOLE_LOG` were unset. The jump ended `rc=0 verdict=done boot_verdict=complete`, by the image's own SoC
reset: ssh came back 457 s after the jump with about 21 s of uptime, so the reset came well inside the 600 s
feeding bound. No name page ran, because nothing failed. The host `timeout` was not needed. `X2_KEEP_KEY=1`
found every live key already persisted, so nothing was kept or restored. Nothing was typed into the console.
Nothing on the board was written outside the tmpfs `/tmp/yakogl-kexec`, apart from board.sh's own lease file.

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e26 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b08dc,0000010e,00000000 back_after=457s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e26 (part b) | 0 | done | unread | 457s | - | 0 | 270 | 270 | 0 | 0 | 0 | - |

## Not-pass list

- e26 part b: none. The record counts no failing, not-supported or other case.

No entry hung, and none reset the GPU or ended through the watchdog's expiry. The unsplit run above is not
part of this slice.

## Console

Not captured: the console was not leased to this session, so `board.sh` printed `resets=unread` and GPU
recoveries were not read. The record (LPGPR1..3) is the result.

## The slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads. The slice is `listed=all`: `cases.tsv` lists
the 250 mustpass cases that part b's filter selects, all Pass. The record began as many cases as it passed,
with none failed, not supported or other, and the run ended by the image's own reset, so every case the filter
selects gave a result. The record's count is above the mustpass count because the filter also selects cases
outside the mustpass, which are left out of `cases.tsv`. `slices.py check` passes. The count table is kept as
`tally-results.tsv` (a `listed=all` slice holds no `results.tsv`), beside `rows.md` and `e26.meta.txt`
(the run's timeline). The scope is written as "part b of row 27" and not as `rows 27`, so that the views do not
read this half as the whole row.
