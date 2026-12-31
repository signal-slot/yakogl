<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-bc96cf3b, rows 58-68, 84-85, 93-94, 105-107 (entries 57-67, 83-84, 92-93, 104-106)

commit bc96cf3bd82940242450bfd4db91037107cc8fa8

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) in place of the Verdin i.MX8MP, which is off the farm.

Run 2026-12-30, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-30-x2-gles3-bc96cf3b-tiledstore`, rows 58-68, 84-85, 93-94, 105-107 of `tools/cts/imx8mp-gles3-tree.txt` (entries 57-67, 83-84, 92-93, 104-106, counted from 0 as the
selector does), one crash-route kexec per entry, from the commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261230-1749-es3-bc96cf3b-tiledstore-63641c88`.

## What ran

Run 2026-12-30, 17:49-18:13 UTC (the board's clock): rows 58-68, 84-85, 93-94, 105-107 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=57-67,83-84,92-93,104-106`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-bc96cf3b` (bytes, sha256, file below `$IMX8MP_OUT`):

```
17201960 63641c885e7e89f22d33a66202374cf0e2f30d1199f358265d86860e9e0d24e2 x2/es3-bc96cf3b/zephyr/zephyr.bin
53143944 a1998548ac319d5ba287d0342e748de458e33a125e86fd340d5ef7979e4b6acd x2/es3-bc96cf3b/zephyr/zephyr.elf
38164 684af7b817e09427e4f94402000952890b0186681db2b358f623c8d3cd809c75 x2/es3-bc96cf3b.table.conf
132944 b20e3c16f5de65ad356f38c567d724ba7bf70b2dd6fcfb3a0eb9b8436a1ecf3f deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732332 eafee00553450e59273319ec8bb28aec7a0f6cee58c1e6dc4270d8b83ba126e6 deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
Memory region         Used Size  Region Size  %age Used
           FLASH:           0 B          0 B
             RAM:     203628 KB       256 MB     77.68%
```

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit bc96cf3bd82940242450bfd4db91037107cc8fa8 --out $IMX8MP_OUT`: 13 `ok` lines, `preflight: all ok`.

Plan #583 (issue #24, tiled-only GC7000 texture storage), item x2-deqp-tex3: the "after" slice of
`2026-12-23-x2-gles3-0bbfe09e-pretiled`. The commit is on origin/main; `src/vivante/tiled_copy.rs` is gone from it, and
it contains `daf5c4660` (owned storage allocated on its layout's alignment) and `7eb1c94c1` (an owned depth image
starts on a page), each checked with `git merge-base --is-ancestor`. The
build is the default one (`CONFIG_YAKOGL_GC_ALLOC_PAGE_ALIGN` is not set), so `slice.txt` has no `variant=` key;
`-tiledstore` in the directory's name only says what the run was for. `mipmap.2d` (entry 83) and
`vertex.{2d_array,3d,cube}` (entry 106) ran with the named sets, as in the "before" slice.

The image was built on the task machine from a clean checkout of the commit: `IMX8MP_BOARD=x2
tools/cts/imx8mp-deqp-stage1.sh gles3` (rc=0, VK-GL-CTS at its pin `93bca01` given as `CTS`), then `IMX8MP_BOARD=x2
tools/cts/imx8mp-deqp-build.sh --gles3 es3-bc96cf3b 'dEQP-GLES3.info.*' --table tools/cts/imx8mp-gles3-tree.txt`
(rc=0, `check-deqp-images: the dEQP image recipes build what conformance needs`). The stage 1 libraries carry the
path of their sources, so their sha256 differ from slices built in another directory. The loader and the record tool
(`X2_TOOLS`, outside the tree) came from the commit's `driver/tools/kexec-zephyr`, compiled with clang and linked with
the Zephyr SDK's `aarch64-zephyr-elf-ld.bfd`.

The run, knob names only (values come from the environment; `$REC` is the records directory above), one call per
entry (`N` = 104, 105, 57 to 67, 83, 84, 92, 93, 106, in this order):

```
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-bc96cf3b/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST BOARD_UART=$BOARD_UART \
  X2_TOOLS=<loader dir> X2_PING=ssh X2_KEEP_KEY=1 timeout 1800 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC      # then --check: clean
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
python3 -I tools/cts/imx8mp-console-scan.py $REC/*/console.txt
```

No entry was run twice, none hung, and nothing was typed into the console.

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e57 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b087c,000000d2,0000000c back_after=59s (kexec-dev: a development run, never a row)
board.sh x2 e58 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=31s (kexec-dev: a development run, never a row)
board.sh x2 e59 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00000048,00000000 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e60 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=31s (kexec-dev: a development run, never a row)
board.sh x2 e61 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=38s (kexec-dev: a development run, never a row)
board.sh x2 e62 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e63 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=38s (kexec-dev: a development run, never a row)
board.sh x2 e64 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,fffff555,0000000f back_after=30s (kexec-dev: a development run, never a row)
board.sh x2 e65 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=32s (kexec-dev: a development run, never a row)
board.sh x2 e66 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b090c,00555555,00000000 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e67 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b088c,000000da,0000000c back_after=52s (kexec-dev: a development run, never a row)
board.sh x2 e83 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08c0,00000080,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e84 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a0,00000062,000e0000 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e92 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0918,55555555,00005555 back_after=32s (kexec-dev: a development run, never a row)
board.sh x2 e93 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0920,55555555,55555555 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e104 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08ca,00000085,00000000 back_after=44s (kexec-dev: a development run, never a row)
board.sh x2 e105 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0846,000000c3,00000000 back_after=122s (kexec-dev: a development run, never a row)
board.sh x2 e106 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08f2,00000099,00000000 back_after=62s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e57 | 0 | done | 0 | 59s | - | 0 | 222 | 210 | 0 | 12 | 0 | - |
| e58 | 0 | done | 0 | 31s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e59 | 0 | done | 0 | 41s | - | 0 | 72 | 72 | 0 | 0 | 0 | - |
| e60 | 0 | done | 0 | 31s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e61 | 0 | done | 0 | 38s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e62 | 0 | done | 0 | 36s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e63 | 0 | done | 0 | 38s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e64 | 0 | done | 0 | 30s | - | 0 | 18 | 6 | 0 | 12 | 0 | 0 |
| e65 | 0 | done | 0 | 32s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e66 | 0 | done | 0 | 35s | - | 0 | 12 | 12 | 0 | 0 | 0 | 0 |
| e67 | 0 | done | 0 | 52s | - | 0 | 230 | 218 | 0 | 12 | 0 | - |
| e83 | 0 | done | 0 | 40s | - | 0 | 128 | 128 | 0 | 0 | 0 | - |
| e84 | 0 | done | 0 | 37s | - | 0 | 112 | 98 | 0 | 0 | 14 | - |
| e92 | 0 | done | 0 | 32s | - | 0 | 24 | 24 | 0 | 0 | 0 | 0 |
| e93 | 0 | done | 0 | 41s | - | 0 | 32 | 32 | 0 | 0 | 0 | 0 |
| e104 | 0 | done | 0 | 44s | - | 0 | 133 | 133 | 0 | 0 | 0 | - |
| e105 | 0 | done | 0 | 122s | - | 0 | 195 | 195 | 0 | 0 | 0 | - |
| e106 | 0 | done | 0 | 62s | - | 0 | 153 | 153 | 0 | 0 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e57: none named
- e58: none named
- e59: none named
- e60: none named
- e61: none named
- e62: none named
- e63: none named
- e64: none named
- e65: none named
- e66: none named
- e67: none named
- e83: none named
- e84: none named
- e92: none named
- e93: none named
- e104: none named
- e105: none named
- e106: none named

## Console

Captured by `board.sh x2` itself from `BOARD_UART` for every boot (not copied into the slice: the consoles print
addresses). `tools/cts/imx8mp-console-scan.py` over them: `recoveries 0` on every row. Every entry ran whole
(`deqp: summary: N cases begun, N with a result, 0 without`) and ended by the image's own reset.

## Against the earlier slices

- `texture.units.all_units.only_cube.4` passes, and so does every case after it: entry 105 runs to its end. In
  `2026-12-29-x2-gles3-622b54b4-rows92-106` dEQP stopped that entry at `only_cube.1` (GL_OUT_OF_MEMORY), so
  `only_cube.2` to `.9` and `texture.vertex.2d.*` had no result there; they pass here. (`only_cube.1` to `.9` are not
  mustpass cases; the entry's filter runs them.)
- No case is worse than in the newest earlier X2 slice that names it.
- Not Pass, all as before: `texture.filtering.{2d_array,3d,cube}.formats.srgb_{r8,rg8}_*` NotSupported
  (GL_EXT_texture_sRGB_R8 and _RG8 are not supported), and `texture.mipmap.cube.generate.*_{fastest,nicest}` QualityWarning
  ("Low-quality method used").

`slices.py cases` over the same consoles gives the same cases and statuses as this `cases.tsv`.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
