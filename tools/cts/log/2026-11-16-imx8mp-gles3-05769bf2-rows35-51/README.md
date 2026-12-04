<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-05769bf2, rows 35-51 (entries 34-50)

commit 05769bf2c24a00a8c69c608c2310c0edab3f807c

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-03, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-11-16-imx8mp-gles3-05769bf2-rows35-51`, rows 35-51 of `tools/cts/imx8mp-gles3-tree.txt` (entries 34-50, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261203-0701-es3-05769bf2-rows35-51-464ea9ed`.

## What ran

Run 2026-12-03, 07:01-07:40 UTC (the board's clock): rows 35-51 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=34-50`), one boot per entry.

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
`records/x2/<YYYYMMDD-HHMM>-es3-05769bf2-rows35-51-<image sha8>`):

```
TREE_ROWS=34-50 TREE_IMAGE=$IMX8MP_OUT/x2/es3-05769bf2/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST [BOARD_UART=$BOARD_UART] \
  tools/cts/imx8mp-gles3-board.sh tree $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh tally $REC
```

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e34 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b087c,000003de,00000000 back_after=81s (kexec-dev: a development run, never a row)
board.sh x2 e35 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0838,0000033c,00000000 back_after=85s (kexec-dev: a development run, never a row)
board.sh x2 e36 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08f8,0000039c,00000000 back_after=85s (kexec-dev: a development run, never a row)
board.sh x2 e37 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b084c,000003c6,00000000 back_after=86s (kexec-dev: a development run, never a row)
board.sh x2 e38 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0880,000003e0,00000000 back_after=90s (kexec-dev: a development run, never a row)
board.sh x2 e39 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0808,000003a4,00000000 back_after=85s (kexec-dev: a development run, never a row)
board.sh x2 e40 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08ac,00000276,00000000 back_after=70s (kexec-dev: a development run, never a row)
board.sh x2 e41 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0820,000003b0,00000000 back_after=78s (kexec-dev: a development run, never a row)
board.sh x2 e42 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0880,00000160,00000000 back_after=52s (kexec-dev: a development run, never a row)
board.sh x2 e43 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0804,00010321,00000000 back_after=71s (kexec-dev: a development run, never a row)
board.sh x2 e44 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08b6,0000027b,00000000 back_after=56s (kexec-dev: a development run, never a row)
board.sh x2 e45 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0870,00080250,00000000 back_after=65s (kexec-dev: a development run, never a row)
board.sh x2 e46 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08a8,000001f4,00000000 back_after=56s (kexec-dev: a development run, never a row)
board.sh x2 e47 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0870,00160242,00000000 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e48 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0864,00000252,00000000 back_after=60s (kexec-dev: a development run, never a row)
board.sh x2 e49 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0800,00000220,00000000 back_after=50s (kexec-dev: a development run, never a row)
board.sh x2 e50 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08d0,00000288,00000000 back_after=59s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e34 | 0 | done | absent | 81s | - | 0 | 990 | 990 | 0 | 0 | 0 | - |
| e35 | 0 | done | absent | 85s | - | 0 | 828 | 828 | 0 | 0 | 0 | - |
| e36 | 0 | done | absent | 85s | - | 0 | 924 | 924 | 0 | 0 | 0 | - |
| e37 | 0 | done | absent | 86s | - | 0 | 966 | 966 | 0 | 0 | 0 | - |
| e38 | 0 | done | absent | 90s | - | 0 | 992 | 992 | 0 | 0 | 0 | - |
| e39 | 0 | done | absent | 85s | - | 0 | 932 | 932 | 0 | 0 | 0 | - |
| e40 | 0 | done | absent | 70s | - | 0 | 630 | 630 | 0 | 0 | 0 | - |
| e41 | 0 | done | absent | 78s | - | 0 | 944 | 944 | 0 | 0 | 0 | - |
| e42 | 0 | done | absent | 52s | - | 0 | 352 | 352 | 0 | 0 | 0 | - |
| e43 | 0 | done | absent | 71s | - | 1 | 802 | 801 | 1 | 0 | 0 | - |
| e44 | 0 | done | absent | 56s | - | 0 | 635 | 635 | 0 | 0 | 0 | - |
| e45 | 0 | done | absent | 65s | - | 2 | 600 | 592 | 8 | 0 | 0 | - |
| e46 | 0 | done | absent | 56s | - | 0 | 500 | 500 | 0 | 0 | 0 | - |
| e47 | 0 | done | absent | 55s | - | 6 | 600 | 578 | 22 | 0 | 0 | - |
| e48 | 0 | done | absent | 60s | - | 0 | 594 | 594 | 0 | 0 | 0 | - |
| e49 | 0 | done | absent | 50s | - | 0 | 544 | 544 | 0 | 0 | 0 | - |
| e50 | 0 | done | absent | 59s | - | 0 | 648 | 648 | 0 | 0 | 0 | - |

## Not-pass list

The failing names `results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e34: none named
- e35: none named
- e36: none named
- e37: none named
- e38: none named
- e39: none named
- e40: none named
- e41: none named
- e42: none named
- e43: 1 failing: dEQP-GLES3.functional.shaders.precision.int.highp_div_fragment
- e44: none named
- e45: 8 failing: dEQP-GLES3.functional.shaders.random.all_features.fragment.10; crc:df69; dEQP-GLES3.functional.shaders.random.all_features.fragment.17; crc:fadd; dEQP-GLES3.functional.shaders.random.all_features.fragment.42; crc:c152; crc:0ba1; dEQP-GLES3.functional.shaders.random.basic_expression.fragment.38
- e46: none named
- e47: 22 failing: dEQP-GLES3.functional.shaders.random.texture.fragment.1; dEQP-GLES3.functional.shaders.random.texture.fragment.139; dEQP-GLES3.functional.shaders.random.scalar_conversion.combined.87,dEQP-GLES3.functional.shaders.random.texture.fragment.143; dEQP-GLES3.functional.shaders.random.texture.fragment.29; dEQP-GLES3.functional.shaders.random.texture.fragment.40; dEQP-GLES3.functional.shaders.random.texture.fragment.6; dEQP-GLES3.functional.shaders.random.texture.fragment.64; dEQP-GLES3.functional.shaders.random.texture.fragment.70; dEQP-GLES3.functional.shaders.random.texture.fragment.75; dEQP-GLES3.functional.shaders.random.texture.fragment.76; dEQP-GLES3.functional.shaders.random.texture.fragment.78; dEQP-GLES3.functional.shaders.random.texture.fragment.81; dEQP-GLES3.functional.shaders.random.texture.vertex.1; dEQP-GLES3.functional.shaders.random.texture.vertex.18; dEQP-GLES3.functional.shaders.random.texture.vertex.19; dEQP-GLES3.functional.shaders.random.texture.vertex.23; dEQP-GLES3.functional.shaders.random.texture.vertex.29; dEQP-GLES3.functional.shaders.random.texture.vertex.34; dEQP-GLES3.functional.shaders.random.texture.vertex.4; dEQP-GLES3.functional.shaders.random.texture.vertex.45; dEQP-GLES3.functional.shaders.random.texture.vertex.6; dEQP-GLES3.functional.shaders.random.texture.vertex.9
- e48: none named
- e49: none named
- e50: none named

## Console

Not captured by `tools/board.sh` (`BOARD_UART` unset): the X2's UART2 reached this session only through
connected's serial-console lease of the console resource (target `x2-console`, read through the console
MCP), which holds the bridge's one client connection. That console was read, never written, and nothing
from it is committed (no `console.txt`, `e<NN>.console.txt` or `console-scan.txt`).

How it was read: after each entry's `rc=` line, its span was searched with the regular expression
`deqp: done...summary...|recovering the GPU \(|gc_wdog_arm: (FAILED|feeding bound|proof)`, each search
starting where the previous entry's summary ended, so a recovery or watchdog line would have matched before
the entry's own summary. The two recovery strings are those `tools/cts/imx8mp-console-scan.py` counts
(`gc_render.c`'s "recovering the GPU (...)" and the watchdog end lines of `gc_wdog_arm.c`). Every search
matched the entry's own `deqp: done` / `deqp: summary` pair first. The nine name-page boots of pass 2
(e43-p0, e45-p0/p1, e47-p0..p5) were searched the same way, in spans that each ended inside the console
MCP's 1 MiB window, so every byte the board printed from e34's jump to e47-p5's return was searched.

**No GPU recovery and no watchdog end was printed in any of the 17 entries or the 9 name pages.** Each
entry printed the dEQP totals and its summary line; the 17 summary lines agree with the record words and
`results.tsv`:

```
e34 deqp: summary: 990 cases begun, 990 with a result, 0 without   (done: 990 passed, 0 failed, 0 not supported)
e35 deqp: summary: 828 cases begun, 828 with a result, 0 without   (done: 828 passed, 0 failed, 0 not supported)
e36 deqp: summary: 924 cases begun, 924 with a result, 0 without   (done: 924 passed, 0 failed, 0 not supported)
e37 deqp: summary: 966 cases begun, 966 with a result, 0 without   (done: 966 passed, 0 failed, 0 not supported)
e38 deqp: summary: 992 cases begun, 992 with a result, 0 without   (done: 992 passed, 0 failed, 0 not supported)
e39 deqp: summary: 932 cases begun, 932 with a result, 0 without   (done: 932 passed, 0 failed, 0 not supported)
e40 deqp: summary: 630 cases begun, 630 with a result, 0 without   (done: 630 passed, 0 failed, 0 not supported)
e41 deqp: summary: 944 cases begun, 944 with a result, 0 without   (done: 944 passed, 0 failed, 0 not supported)
e42 deqp: summary: 352 cases begun, 352 with a result, 0 without   (done: 352 passed, 0 failed, 0 not supported)
e43 deqp: summary: 802 cases begun, 802 with a result, 0 without   (done: 801 passed, 1 failed, 0 not supported)
e44 deqp: summary: 635 cases begun, 635 with a result, 0 without   (done: 635 passed, 0 failed, 0 not supported)
e45 deqp: summary: 600 cases begun, 600 with a result, 0 without   (done: 592 passed, 8 failed, 0 not supported)
e46 deqp: summary: 500 cases begun, 500 with a result, 0 without   (done: 500 passed, 0 failed, 0 not supported)
e47 deqp: summary: 600 cases begun, 600 with a result, 0 without   (done: 578 passed, 22 failed, 0 not supported)
e48 deqp: summary: 594 cases begun, 594 with a result, 0 without   (done: 594 passed, 0 failed, 0 not supported)
e49 deqp: summary: 544 cases begun, 544 with a result, 0 without   (done: 544 passed, 0 failed, 0 not supported)
e50 deqp: summary: 648 cases begun, 648 with a result, 0 without   (done: 648 passed, 0 failed, 0 not supported)
```

(Every entry also printed `complete=1` and `0 warnings`.) What the console showed of the Fails:

- e43: `deqp: Fail dEQP-GLES3.functional.shaders.precision.int.highp_div_fragment` (the one Fail; the name
  page agrees).
- e47: the Fails seen in the console's last spans (`random.texture.vertex.45`, `.6`, `.9`, in every e47
  boot) are `Fail (Failed to compile shader)` after `online shaderc: the code generator refused this vertex
  shader: Select(Unsupported("an ES 3.00 texture look-up (a shadow sampler, an integer result, a gradient,
  an offset or a cube fetch) is not selected yet"))`: compile refusals of the Vivante shader back end, not
  hangs. The e47 pages and the slice boot gave the same 22 Fails every time.

`resets=absent` is `board.sh`'s; the recovery count above is from the MCP read, not from a
`console-scan.txt`. Every run ended with the image's own reset, so WDOG1 expiring on a hung image is still
not observed on the X2.

## Session notes

- **Board.** The Armadillo-X2 stands in for the Verdin iMX8M Plus, off the farm since 2026-11-16 (owner's rule
  of 2026-11-27). The image is the campaign commit's (`05769bf2`), built for `armadillo_x2/mimx8ml8/a53`
  (`IMX8MP_BOARD=x2`, `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`, `gc_wdog_arm: armed` in the image) from a clean
  worktree of `05769bf2`, with a gles3 stage 1 built in the same session from VK-GL-CTS `93bca01`. Its
  sha256 `464ea9ed` differs from the `851891a6` of `2026-11-imx8mp-gles3-x2-05769bf2-rows01-13` (another
  build host and paths; the recipe: "c1 asks for one commit, not one image"); the table conf, the stage 1
  package and functional libraries are byte-identical to that slice's. The runner and the loader
  `kexec_zephyr` / `snvs_lpgpr` come from the integration tip `effdee0f6` (the loader compiled with `clang
  --target=aarch64-linux-gnu -c` and linked with `aarch64-zephyr-elf-ld.bfd`). `board.sh` read the image's
  build as `YAKOGL_SAMPLE_TREE=05769bf2c`, `YAKOGL_SAMPLE_TABLE=6c5b8a70`, Zephyr `af17c0c8aa2a`, footprint
  239,476,736 bytes (inside the 256 MiB crash window).
- **Runner knobs** (`tools/cts/imx8mp-gles3-board.sh`): `X2_PING=ssh`, `X2_KEEP_KEY=1` and `X2_STOP_APPS=1`
  besides `TREE_ROWS=34-50` (`NAMES=0` for pass 1). The board ran no container this session (`containers=0`
  in every `meta.txt`), so `X2_STOP_APPS` stopped nothing. Both passes printed `X2_KEEP_KEY: the persisted
  /root/.ssh/authorized_keys is back as it was`. Each pass ran under `timeout`; it did not fire.
- **Time.** Pass 1, the 17 rows: `=== e34` at 07:01:11, `=== e50 rc=0` at 07:26:37 UTC (25 min 26 s);
  `back_after` 50-90 s, no row near the 600 s WDOG1 window or `board.sh`'s 1500 s bound: no entry of this
  slice needs re-splitting. Pass 2, the nine name pages (one per four Fails: e43 1, e45 2, e47 6), ended
  with `=== e47-p5 rc=0` at 07:39:46 UTC; all nine `rc=0 verdict=done result=record:DEQP_FAILS`.
- **Names.** 31 Fails, 26 named in `results.tsv`. Four e45 slots are written `crc:<hash>` (the name page's
  CRC matched no mustpass case of the entry) and one e47 slot names two candidates
  (`random.scalar_conversion.combined.87,random.texture.fragment.143`, a CRC collision); the e45 console
  spans had left the MCP window before the names could be read from them.
- **What the counts say.** 12,481 cases begun, 12,450 Pass, 31 Fail, 0 NotSupported, 0 other, 0 without
  a result (`TALLY` of this slice's rows). The Verdin's `9bc82915` slice of the same rows
  (`2026-11-imx8mp-gles3-9bc82915-rows35-51`) is a different commit and is not compared here.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.
