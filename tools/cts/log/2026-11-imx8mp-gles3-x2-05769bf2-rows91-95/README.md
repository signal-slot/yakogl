<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-05769bf2, rows 91-95 (entries 90-94)

commit 05769bf2c24a00a8c69c608c2310c0edab3f807c

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-09, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-11-imx8mp-gles3-x2-05769bf2-rows91-95`, rows 91-95 of `tools/cts/imx8mp-gles3-tree.txt` (entries 90-94, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261209-1632-es3-05769bf2-rows91-95-464ea9ed`.

## What ran

Run 2026-12-09, 16:32-16:56 UTC (the board's clock): rows 91-95 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=90-94`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-05769bf2` (bytes, sha256, file below `$IMX8MP_OUT`):

```
16593552 464ea9ed4fd53ad4714cf2c65e06be11989444d61fb9a311c03d3a0ea8bdb199 x2/es3-05769bf2/zephyr/zephyr.bin
43921624 2e3c05422524e7c8480d51af27f58aadde08c397b223ad1607a27c290161099e x2/es3-05769bf2/zephyr/zephyr.elf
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
`records/x2/<YYYYMMDD-HHMM>-es3-05769bf2-rows91-95-<image sha8>`):

```
TREE_ROWS=90-94 TREE_IMAGE=$IMX8MP_OUT/x2/es3-05769bf2/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST [BOARD_UART=$BOARD_UART] \
  tools/cts/imx8mp-gles3-board.sh tree $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh tally $REC
```

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e90 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0850,00480000,00000000 back_after=31s (kexec-dev: a development run, never a row)
board.sh x2 e91 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0918,55555555,00005555 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e92 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0918,55555555,00005555 back_after=30s (kexec-dev: a development run, never a row)
board.sh x2 e93 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=absent record=594b0920,55555555,55555555 back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 e94 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08ac,000e0068,00000000 back_after=54s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e90 | 0 | done | absent | 31s | - | 18 | 72 | 0 | 72 | 0 | 0 | - |
| e91 | 0 | done | absent | 41s | - | 0 | 24 | 24 | 0 | 0 | 0 | 0 |
| e92 | 0 | done | absent | 30s | - | 0 | 24 | 24 | 0 | 0 | 0 | 0 |
| e93 | 0 | done | absent | 39s | - | 0 | 32 | 32 | 0 | 0 | 0 | 0 |
| e94 | 0 | done | absent | 54s | - | 4 | 118 | 104 | 14 | 0 | 0 | - |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e90: 72 failing: dEQP-GLES3.functional.texture.shadow.cube.nearest.always_depth24_stencil8; dEQP-GLES3.functional.texture.shadow.cube.nearest.always_depth_component16; dEQP-GLES3.functional.texture.shadow.cube.nearest.always_depth_component32f; dEQP-GLES3.functional.texture.shadow.cube.nearest.equal_depth24_stencil8; dEQP-GLES3.functional.texture.shadow.cube.nearest.equal_depth_component16; dEQP-GLES3.functional.texture.shadow.cube.nearest.equal_depth_component32f; dEQP-GLES3.functional.texture.shadow.cube.nearest.greater_depth24_stencil8; dEQP-GLES3.functional.texture.shadow.cube.nearest.greater_depth_component16; dEQP-GLES3.functional.texture.shadow.cube.nearest.greater_depth_component32f; dEQP-GLES3.functional.texture.shadow.cube.nearest.greater_or_equal_depth24_stencil8; dEQP-GLES3.functional.texture.shadow.cube.nearest.greater_or_equal_depth_component16; dEQP-GLES3.functional.texture.shadow.cube.nearest.greater_or_equal_depth_component32f; dEQP-GLES3.functional.texture.shadow.cube.nearest.less_depth24_stencil8; dEQP-GLES3.functional.texture.shadow.cube.nearest.less_depth_component16; dEQP-GLES3.functional.texture.shadow.cube.nearest.less_depth_component32f; dEQP-GLES3.functional.texture.shadow.cube.nearest.less_or_equal_depth24_stencil8; dEQP-GLES3.functional.texture.shadow.cube.nearest.less_or_equal_depth_component16; dEQP-GLES3.functional.texture.shadow.cube.nearest.less_or_equal_depth_component32f; dEQP-GLES3.functional.texture.shadow.cube.nearest.never_depth24_stencil8; dEQP-GLES3.functional.texture.shadow.cube.nearest.never_depth_component16; dEQP-GLES3.functional.texture.shadow.cube.nearest.never_depth_component32f; dEQP-GLES3.functional.texture.shadow.cube.nearest.not_equal_depth24_stencil8; dEQP-GLES3.functional.texture.shadow.cube.nearest.not_equal_depth_component16; dEQP-GLES3.functional.texture.shadow.cube.nearest.not_equal_depth_component32f; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_linear.always_depth24_stencil8; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_linear.always_depth_component16; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_linear.always_depth_component32f; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_linear.equal_depth24_stencil8; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_linear.equal_depth_component16; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_linear.equal_depth_component32f; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_linear.greater_depth24_stencil8; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_linear.greater_depth_component16; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_linear.greater_depth_component32f; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_linear.greater_or_equal_depth24_stencil8; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_linear.greater_or_equal_depth_component16; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_linear.greater_or_equal_depth_component32f; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_linear.less_depth24_stencil8; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_linear.less_depth_component16; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_linear.less_depth_component32f; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_linear.less_or_equal_depth24_stencil8; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_linear.less_or_equal_depth_component16; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_linear.less_or_equal_depth_component32f; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_linear.never_depth24_stencil8; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_linear.never_depth_component16; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_linear.never_depth_component32f; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_linear.not_equal_depth24_stencil8; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_linear.not_equal_depth_component16; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_linear.not_equal_depth_component32f; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_nearest.always_depth24_stencil8; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_nearest.always_depth_component16; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_nearest.always_depth_component32f; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_nearest.equal_depth24_stencil8; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_nearest.equal_depth_component16; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_nearest.equal_depth_component32f; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_nearest.greater_depth24_stencil8; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_nearest.greater_depth_component16; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_nearest.greater_depth_component32f; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_nearest.greater_or_equal_depth24_stencil8; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_nearest.greater_or_equal_depth_component16; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_nearest.greater_or_equal_depth_component32f; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_nearest.less_depth24_stencil8; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_nearest.less_depth_component16; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_nearest.less_depth_component32f; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_nearest.less_or_equal_depth24_stencil8; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_nearest.less_or_equal_depth_component16; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_nearest.less_or_equal_depth_component32f; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_nearest.never_depth24_stencil8; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_nearest.never_depth_component16; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_nearest.never_depth_component32f; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_nearest.not_equal_depth24_stencil8; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_nearest.not_equal_depth_component16; dEQP-GLES3.functional.texture.shadow.cube.nearest_mipmap_nearest.not_equal_depth_component32f
- e91: none named
- e92: none named
- e93: none named
- e94: 14 failing: dEQP-GLES3.functional.texture.specification.basic_teximage2d.rg32f_2d; dEQP-GLES3.functional.texture.specification.basic_teximage2d.rg32f_cube; dEQP-GLES3.functional.texture.specification.basic_teximage2d.rgb32f_2d; dEQP-GLES3.functional.texture.specification.basic_teximage2d.rgb32f_cube; dEQP-GLES3.functional.texture.specification.basic_teximage2d.rgb32i_2d; dEQP-GLES3.functional.texture.specification.basic_teximage2d.rgb32i_cube; dEQP-GLES3.functional.texture.specification.basic_teximage2d.rgb32ui_2d; dEQP-GLES3.functional.texture.specification.basic_teximage2d.rgb32ui_cube; dEQP-GLES3.functional.texture.specification.basic_teximage2d.rgba32f_2d; dEQP-GLES3.functional.texture.specification.basic_teximage2d.rgba32f_cube; dEQP-GLES3.functional.texture.specification.basic_teximage2d.rgba32i_2d; dEQP-GLES3.functional.texture.specification.basic_teximage2d.rgba32i_cube; dEQP-GLES3.functional.texture.specification.basic_teximage2d.rgba32ui_2d; dEQP-GLES3.functional.texture.specification.basic_teximage2d.rgba32ui_cube

## Console

Not captured by `tools/board.sh` (`BOARD_UART` unset): the X2's UART2 reached this session only through
connected's serial-console lease of the console resource (target `x2-console`, read through the console
MCP), which holds the bridge's one client connection. That console was read, never written, and nothing
from it is committed (no `console.txt`, `e<NN>.console.txt` or `console-scan.txt`).

How it was read: the five rows were each searched right after their boot, up to that boot's
`deqp: summary` line; the name pages were searched in three spans afterwards, with the regular expression
`recovering the GPU \(|gc_wdog_arm: (FAILED|feeding bound|proof)|ZEPHYR FATAL|complete=0`. The MCP keeps
1 MiB: the start of e90-p0 and most of e90-p1 dropped out of it before their span was searched, so those
two page boots were not read; every other boot was.

**No GPU recovery, no watchdog end, no fatal error and no incomplete run was printed in any boot that was
read.** Each row printed its totals and summary line, and they agree with the record words and
`results.tsv`:

```
e90 deqp: summary: 72 cases begun, 72 with a result, 0 without    (done: 0 passed, 72 failed, 0 not supported)
e91 deqp: summary: 24 cases begun, 24 with a result, 0 without    (done: 24 passed, 0 failed, 0 not supported)
e92 deqp: summary: 24 cases begun, 24 with a result, 0 without    (done: 24 passed, 0 failed, 0 not supported)
e93 deqp: summary: 32 cases begun, 32 with a result, 0 without    (done: 32 passed, 0 failed, 0 not supported)
e94 deqp: summary: 118 cases begun, 118 with a result, 0 without  (done: 104 passed, 14 failed, 0 not supported)
```

(Every row printed `complete=1` and `0 warnings`.) `resets=absent` is `board.sh`'s; the recovery
finding above is from the MCP read, not from a `console-scan.txt`. Every run ended with the image's own
reset (`I: sample done (-1): resetting the SoC`), so WDOG1 expiring on a hung image is still not observed
on the X2.

What the console says about the fails:
- e90 (`texture.shadow.cube.nearest*`, 72 of 72): each case's fragment shader is refused before it runs:
  `online shaderc: the code generator refused this fragment shader: Select(Unsupported("an ES 3.00 texture
  look-up (a shadow sampler, an integer result, a gradient, an offset or a cube fetch) is not selected
  yet"))`, then `Fail (Failed to compile shader program at glsTextureTestUtil.cpp:411)`. Once per boot the
  osal also printed `a free refused, memory kept (the first; the rest are counted) ... refused 1 (1
  unsubmitted ...), 48 KiB kept`, which is not a recovery.
- e94 (`texture.specification.basic_teximage2d.*`, 14 of 118): the 32-bit-per-channel formats rg32f, rgb32f,
  rgba32f, rgb32i, rgba32i, rgb32ui and rgba32ui, each as `_2d` and `_cube`; the other formats of the entry pass.

## Session notes

- **Board and image.** The Armadillo-X2 stands in for the Verdin iMX8M Plus, off the farm since
  2026-11-16 (owner's rule of 2026-11-27). The image is the campaign commit's (`05769bf2`), built for
  `armadillo_x2/mimx8ml8/a53` (`IMX8MP_BOARD=x2`, `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`, `gc_wdog_arm: armed`)
  from a clean worktree of `05769bf2` on this session's host, with a gles3 stage 1 built in the same session
  from VK-GL-CTS `93bca01`. The stage 1 libraries (`2fff5184`, `7b842c95`), the table conf (`5b7a6123`) and
  `zephyr.bin` (16,593,552 bytes, sha256 **`464ea9ed`**) are byte for byte those of `rows129-133` and
  `rows17-34`. The loader `kexec_zephyr` and `snvs_lpgpr` come from the main tip `d0d7887b` (`clang -c`,
  linked with `aarch64-zephyr-elf-ld.bfd`). `board.sh` read the image's build as
  `YAKOGL_SAMPLE_TREE=05769bf2c`, `YAKOGL_SAMPLE_TABLE=6c5b8a70`, Zephyr `af17c0c8aa2a`, footprint
  239,476,736 bytes.
- **Runner knobs** (`tools/cts/imx8mp-gles3-board.sh`): `X2_PING=ssh`, `X2_KEEP_KEY=1`, `BOARD_UART` unset.
  Two wrapper calls with `TREE_ROWS=90-94`: pass 1 with `NAMES=0` (the rows), pass 2 with `NAMES` unset (the
  rows were skipped as done; e90's 18 and e94's 4 name pages ran). Both ended rc 0 with `X2_KEEP_KEY: the
  persisted /root/.ssh/authorized_keys is back as it was`. No container was running on the board.
- **Per entry** (wall time from the `=== eNN` line to its `rc=` line, staging and the record read
  included; `ssh back` from `meta.txt`):

  | entry | start (UTC) | ssh back | wall | pages (window) |
  |---|---|---|---|---|
  | e90 | 16:32:34 | 24 s | 72 s | 18 (16:37:34 to 16:50:42, 39-47 s each) |
  | e91 | 16:33:49 | 39 s | 47 s | - |
  | e92 | 16:34:39 | 24 s | 38 s | - |
  | e93 | 16:35:20 | 39 s | 47 s | - |
  | e94 | 16:36:10 | 54 s | 62 s | 4 (16:51:42 to 16:56:02, 62-67 s each) |

  Board time of the slice: 16:32:23 (pass 1) to 16:56:02 (the last page), 23 min 39 s, inside the
  item's 120 min cap. The longest row is e94: 54 s from the jump to ssh, far inside the 600 s WDOG1
  window. No row needs re-splitting.
- **Names.** Every failing case is named by its pages (72 + 14 names, no `crc:` name left).
- **What the counts say.** 270 cases begun, 184 Pass, 86 Fail, 0 NotSupported, 0 other, 0 without a
  result.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.
