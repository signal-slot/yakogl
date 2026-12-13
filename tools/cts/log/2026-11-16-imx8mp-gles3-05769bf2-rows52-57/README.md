<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-05769bf2, rows 52-57 (entries 51-56)

commit 05769bf2c24a00a8c69c608c2310c0edab3f807c

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-03, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-11-16-imx8mp-gles3-05769bf2-rows52-57`, rows 52-57 of `tools/cts/imx8mp-gles3-tree.txt` (entries 51-56, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261203-1708-es3-05769bf2-rows52-57-851891a6`.

This run is a second session over the same entries at the same commit and on the same board as
`2026-11-imx8mp-gles3-x2-05769bf2-rows52-57` (run 14:42 UTC the same day, image `464ea9ed`, table order);
`slice.txt` names it in `replaces=`. This one ran entry 54 first and from the `851891a6` image. The two
runs agree case for case: the same counts per entry and the same 16 named e52 Fails in `cases.tsv`.

## What ran

Run 2026-12-03, 17:08-17:20 UTC (the host's clock): rows 52-57 of `tools/cts/imx8mp-gles3-tree.txt`
(entries 51-56, run in the order `TREE_ROWS=54,51,52,53,55,56`: entry 54 first), one boot per entry, then
the four name pages of e52.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-05769bf2` (bytes, sha256, file below `$IMX8MP_OUT`):

```
16593552 851891a6c1eb9666e3c8358a4a1ab1449a0219a6b4ff5146e43fa0fb86aca503 x2/es3-05769bf2/zephyr/zephyr.bin
43921624 c2f71b09afe50e6ac677c8eae2900229495175f515dea186b805eafd1964ee72 x2/es3-05769bf2/zephyr/zephyr.elf
38164 5b7a612379058051e8be1d1983829e7c13254e817289282fe6e38f99bbedb82f x2/es3-05769bf2.table.conf
132944 2fff51840518bd589eb2eaa700bacc120b365448b2ac0ada7bcdccf2bf5bb2e8 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732236 7b842c954d403450601f75fe245b47581233cc870a778598800065b41a0885cc deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
Memory region         Used Size  Region Size  %age Used
           FLASH:           0 B          0 B
             RAM:     233864 KB       256 MB     89.21%
```

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit 05769bf2c24a00a8c69c608c2310c0edab3f807c --out $IMX8MP_OUT`: 13 `ok` lines, `preflight: all ok`.

The run, knob names only (values come from the environment; `$REC` is
`records/x2/<YYYYMMDD-HHMM>-es3-05769bf2-rows52-57-<image sha8>`):

```
export TREE_IMAGE=$IMX8MP_OUT/x2/es3-05769bf2/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 X2_STOP_APPS=1
TREE_ROWS=54,51,52,53,55,56 NAMES=0 timeout 14400 tools/cts/imx8mp-gles3-board.sh tree $REC   # pass 1: the rows
TREE_ROWS=52 timeout 3600 tools/cts/imx8mp-gles3-board.sh tree $REC                            # pass 2: e52's name pages
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh tally $REC
```

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

The rows' lines, in table order (the run order and the four page lines are in `verdicts.txt`). Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e51 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0878,017c01e0,00000000 back_after=85s (kexec-dev: a development run, never a row)
board.sh x2 e52 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0842,000f02a9,00000009 back_after=52s (kexec-dev: a development run, never a row)
board.sh x2 e53 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08cc,00000086,00000000 back_after=38s (kexec-dev: a development run, never a row)
board.sh x2 e54 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08d8,00000000,0000008c back_after=38s (kexec-dev: a development run, never a row)
board.sh x2 e55 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08bc,00000000,0000007e back_after=38s (kexec-dev: a development run, never a row)
board.sh x2 e56 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0894,000000de,0000000c back_after=40s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e51 | 0 | done | absent | 85s | - | 0 | 860 | 480 | 380 | 0 | 0 | - |
| e52 | 0 | done | absent | 52s | - | 4 | 705 | 681 | 15 | 9 | 0 | - |
| e53 | 0 | done | absent | 38s | - | 0 | 134 | 134 | 0 | 0 | 0 | - |
| e54 | 0 | done | absent | 38s | - | 0 | 140 | 0 | 0 | 140 | 0 | - |
| e55 | 0 | done | absent | 38s | - | 0 | 126 | 0 | 0 | 126 | 0 | - |
| e56 | 0 | done | absent | 40s | - | 0 | 234 | 222 | 0 | 12 | 0 | - |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e51: none named
- e52: 15 failing: dEQP-GLES3.functional.state_query.integers.max_color_attachments_getfloat; dEQP-GLES3.functional.state_query.integers.max_color_attachments_getinteger64; dEQP-GLES3.functional.state_query.integers.max_draw_buffers_getfloat; dEQP-GLES3.functional.state_query.integers.implementation_color_read_getinteger,dEQP-GLES3.functional.state_query.integers.max_draw_buffers_getinteger64; dEQP-GLES3.functional.state_query.integers.max_samples_getfloat; dEQP-GLES3.functional.state_query.integers.max_samples_getinteger64; dEQP-GLES3.functional.state_query.integers.max_vertex_output_components_getfloat; dEQP-GLES3.functional.state_query.integers.max_vertex_output_components_getinteger64; dEQP-GLES3.functional.state_query.integers64.max_combined_fragment_uniform_components_getfloat; dEQP-GLES3.functional.state_query.integers64.max_combined_fragment_uniform_components_getinteger; dEQP-GLES3.functional.state_query.integers64.max_combined_vertex_uniform_components_getfloat; dEQP-GLES3.functional.state_query.integers64.max_combined_vertex_uniform_components_getinteger; dEQP-GLES3.functional.state_query.integers64.max_uniform_block_size_getfloat; dEQP-GLES3.functional.state_query.integers64.max_uniform_block_size_getinteger; dEQP-GLES3.functional.state_query.rbo.renderbuffer_component_size_color
- e53: none named
- e54: none named
- e55: none named
- e56: none named

## Console

Not captured by `tools/board.sh` (`BOARD_UART` unset): the X2's UART2 reached this session only through
connected's serial-console lease of the console resource (target `x2-console`, read through the console
MCP), which holds the bridge's one client connection. That console was read, never written, and nothing
from it is committed (no `console.txt`, `e<NN>.console.txt` or `console-scan.txt`).

How it was read: from before the first jump on, each boot's span was searched with the regular expression
`deqp: summary...|recovering the GPU \(|gc_wdog_arm: (FAILED|feeding bound|proof)`, each search starting
where the previous boot's summary ended, so a recovery or watchdog line would have matched before the
boot's own summary. The two recovery strings are those `tools/cts/imx8mp-console-scan.py` counts
(`gc_render.c`'s "recovering the GPU (...)" and the watchdog end lines of `gc_wdog_arm.c`). Every search
matched the boot's own `deqp: summary` line first, for the six rows and the four e52 pages: every byte
the board printed from e54's jump to e52-p3's summary was searched.

**No GPU recovery and no watchdog end was printed in any of the 6 entries or the 4 name pages.** Each
entry printed `complete=1`, `0 warnings` and a summary line that agrees with the record words and
`results.tsv`:

```
e54 deqp: summary: 140 cases begun, 140 with a result, 0 without   (done: 0 passed, 0 failed, 140 not supported)
e51 deqp: summary: 860 cases begun, 860 with a result, 0 without   (done: 480 passed, 380 failed, 0 not supported)
e52 deqp: summary: 705 cases begun, 705 with a result, 0 without   (done: 681 passed, 15 failed, 9 not supported)
e53 deqp: summary: 134 cases begun, 134 with a result, 0 without   (done: 134 passed, 0 failed, 0 not supported)
e55 deqp: summary: 126 cases begun, 126 with a result, 0 without   (done: 0 passed, 0 failed, 126 not supported)
e56 deqp: summary: 234 cases begun, 234 with a result, 0 without   (done: 222 passed, 0 failed, 12 not supported)
```

The four e52 pages printed the same e52 totals. What the console showed per group of e51, read from
the running `yk-record:` tally words (w1 = fails << 16 | passes) at the group boundaries:

- `shaders.texture_functions` (609 cases begun: the 560 mustpass cases and 49 filter-only ones): 230 Pass,
  379 Fail. The Fails seen are `Fail (Shader failed)` after `online shaderc: the code generator refused
  this ... shader: Select(Unsupported("textureSize at a level other than a literal 0 is not selected
  yet"))` and the like: compile refusals of the Vivante shader back end, not hangs.
- `shaders.uniform_block` (138 cases begun: the 118 mustpass cases and 20 filter-only ones): **138 Pass,
  0 Fail**; no `deqp:` line of the group has a status other than Pass. So the 118 mustpass cases are 118/118
  Pass, as expected.
- `state_query.boolean`, `buffer_object`, `fbo` (113 cases): 112 Pass, 1 Fail,
  `state_query.fbo.framebuffer_attachment_component_type` (`Got invalid error`, after `GL error 0x502 in
  glTexStorage2D`).
- e54 and e55 (ASTC): every case `NotSupported (ASTC not supported)`.

`resets=absent` is `board.sh`'s; the recovery count above is from the MCP read, not from a
`console-scan.txt`. Every run ended with the image's own reset, so WDOG1 expiring on a hung image is still
not observed on the X2.

## Session notes

- **Board.** The Armadillo-X2 stands in for the Verdin iMX8M Plus, off the farm since 2026-11-16 (owner's
  rule of 2026-11-27). The image is the campaign commit's (`05769bf2`), built for `armadillo_x2/mimx8ml8/a53`
  (`IMX8MP_BOARD=x2`, `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`, `gc_wdog_arm: armed` in the image) from a clean
  worktree of `05769bf2`, with a gles3 stage 1 built in the same session from VK-GL-CTS `93bca01`. Its
  sha256 `851891a6` is the one of `2026-11-imx8mp-gles3-x2-05769bf2-rows01-13`; the table conf, the stage 1
  package and functional libraries are byte-identical to `rows35-51`'s. The runner and the loader
  `kexec_zephyr` / `snvs_lpgpr` come from the integration tip `3707d3793` (the loader compiled with `clang
  --target=aarch64-linux-gnu -c` and linked with `aarch64-zephyr-elf-ld.bfd`). `board.sh` read the image's
  build as `YAKOGL_SAMPLE_TREE=05769bf2c`, `YAKOGL_SAMPLE_TABLE=6c5b8a70`, Zephyr `af17c0c8aa2a`, footprint
  239,476,736 bytes (inside the 256 MiB crash window).
- **Runner knobs.** `X2_PING=ssh`, `X2_KEEP_KEY=1` and `X2_STOP_APPS=1`. Before the jumps, the session's
  key was in the board's live `authorized_keys` and not in the persisted copy (the failure of the s01b
  session); `X2_KEEP_KEY=1` persisted it (`1 live key line(s) persisted`) and both passes ended with `the
  persisted /root/.ssh/authorized_keys is back as it was`. The board ran no container (`containers=0`), so
  `X2_STOP_APPS` stopped nothing. Each pass ran under `timeout`; it did not fire.
- **Time.** Pass 1: `=== e54` at 17:08:35, `=== e56 rc=0` at 17:15:49 UTC (7 min 14 s for six rows); pass
  2, e52's four pages, from 17:16:09 to 17:20:22 UTC. `back_after` 38-85 s; no row comes near the 600 s WDOG1 window
  or `board.sh`'s 1500 s bound, so no entry of this slice needs re-splitting.
- **Entry 54 first, and what its time says.** e54 ran first so its time could rescale the texture
  estimates. It gives a floor, not a texture rate: all 140 ASTC cases are refused at once (`ASTC not
  supported`), so its 38 s from jump to ssh (`ping back 25s`, Linux back) and 96 s of wall time with
  staging and the record read are the cost of one boot with no rendering. e55 (126 ASTC cases, also all
  NotSupported) took the same 38 s. The texture rate comes from e56 (`texture.filtering.2d`, 234 cases,
  222 Pass, 12 NotSupported): 40 s from jump to ssh, so about 2 s above the empty boot for 234 cases. Of
  the time estimates, entries with only refused or quick texture cases cost about one boot (≈40 s jump to
  ssh, ≈1.5 min of wall time per row); the slow texture entries (filtering.3d, size, mipmap, specification)
  need their own measurement.
- **Names.** Pass 2 ran only for e52 (15 Fails, four pages of four names: 15 named, one slot with two CRC
  candidates `implementation_color_read_getinteger,max_draw_buffers_getinteger64`). e51's 380 Fails are
  more than the 40 pages × 4 = 160 names a row can have, so e51 is left at counts (the recipe's rule, as
  `rows14-16` did); its Fails are named by group above from the console. e52's 9 NotSupported are not
  named by the pages (they name Fails).
- **What the counts say.** 2,199 cases begun, 1,517 Pass, 395 Fail, 287 NotSupported, 0 other, 0 without
  a result (`TALLY` of this slice's rows; `merge.py` counts 180 of the begun cases as filter-only, outside
  the mustpass: e51 69, e52 6, e56 105). No hang, abort, refusal or WDOG1 reset.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.

## Console names, 2026-12-13

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP: one crash-route kexec per entry with tools/board.sh x2 (through tools/cts/imx8mp-gles3-board.sh, `NAMES=0`, `X2_PING=ssh X2_KEEP_KEY=1`), the 05769bf2 table image (sha256 `851891a6`, rebuilt byte-identical from 05769bf2 with stage 1 from VK-GL-CTS `93bca01`), the console of each run read through the console lease and cut with `tools/cts/x2-console-split.py`. The count records are unchanged; the page loop is not used, so the page selector's overlapping bit fields (pages 32 and up) do not matter. `eNN.console.txt` runs from the kernel's jump line to the image's own reset line (`I: sample done (-1): resetting the SoC`); the HH:MM:SS stamps are when the split tool ran, not the board's times. `results.tsv` names every failing case of the entry from its console, and `cases.tsv` is regenerated by `tools/cts/slices.py cases` (it lists only the cases of `tools/cts/gles3-mustpass.txt`; a failing case outside that list is named in `results.tsv` and the console only). `board.sh x2` printed `resets=unread` (no `BOARD_UART`); the recoveries were read from the console instead.

Verdict lines (verbatim from tools/board.sh x2; `back_after` is the jump to ssh):

```
board.sh x2 e51 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=unread record=594b0878,017c01e0,00000000 back_after=89s
```

| entry | console result | board time (jump to ssh back included) | GPU recoveries in the console | watchdog stop |
|---|---|---|---|---|
| e51 (row 52) | 860 begun, 480 pass, 380 fail | 1 min 36 s | 0 | none |

No `recovering the GPU` or `stall dump` line, no `gc_wdog_arm: FAILED`, `re-init failed` or `deqp: fatal`; each run ended with `deqp: summary: ... 0 without` and the image's own reset.
