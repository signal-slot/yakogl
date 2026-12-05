<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-05769bf2, rows 52-57 (entries 51-56)

commit 05769bf2c24a00a8c69c608c2310c0edab3f807c

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-03, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-11-imx8mp-gles3-x2-05769bf2-rows52-57`, rows 52-57 of `tools/cts/imx8mp-gles3-tree.txt` (entries 51-56, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261203-1441-es3-05769bf2-rows52-57-464ea9ed`.

## What ran

Run 2026-12-03, 14:42-14:54 UTC (the board's clock): rows 52-57 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=51-56`), one boot per entry.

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
`records/x2/<YYYYMMDD-HHMM>-es3-05769bf2-rows52-57-<image sha8>`):

```
TREE_ROWS=51-56 TREE_IMAGE=$IMX8MP_OUT/x2/es3-05769bf2/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST [BOARD_UART=$BOARD_UART] \
  tools/cts/imx8mp-gles3-board.sh tree $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh tally $REC
```

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e51 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0878,017c01e0,00000000 back_after=90s (kexec-dev: a development run, never a row)
board.sh x2 e52 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0842,000f02a9,00000009 back_after=51s (kexec-dev: a development run, never a row)
board.sh x2 e53 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08cc,00000086,00000000 back_after=38s (kexec-dev: a development run, never a row)
board.sh x2 e54 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08d8,00000000,0000008c back_after=32s (kexec-dev: a development run, never a row)
board.sh x2 e55 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08bc,00000000,0000007e back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e56 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0894,000000de,0000000c back_after=40s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e51 | 0 | done | absent | 90s | - | 0 | 860 | 480 | 380 | 0 | 0 | - |
| e52 | 0 | done | absent | 51s | - | 4 | 705 | 681 | 15 | 9 | 0 | - |
| e53 | 0 | done | absent | 38s | - | 0 | 134 | 134 | 0 | 0 | 0 | - |
| e54 | 0 | done | absent | 32s | - | 0 | 140 | 0 | 0 | 140 | 0 | - |
| e55 | 0 | done | absent | 36s | - | 0 | 126 | 0 | 0 | 126 | 0 | - |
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

How it was read: every boot of the slice (the six rows and e52's four name pages, ten boots) was searched
right after it ended, before it dropped out of the MCP's 1 MiB buffer, with the regular expression
`recovering the GPU \(|gc_wdog_arm: (FAILED|feeding bound|proof)|ZEPHYR FATAL|deqp: summary...`, each search
starting where the previous boot's summary ended. The offsets of consecutive summaries never jumped by
more than the buffer, so no boot's span was skipped.

**No GPU recovery, no watchdog end and no fatal error was printed in any of the ten boots.** Each boot
printed the dEQP totals and its summary line, and they agree with the record words and `results.tsv`:

```
e51 deqp: summary: 860 cases begun, 860 with a result, 0 without   (done: 480 passed, 380 failed, 0 not supported)
e52 deqp: summary: 705 cases begun, 705 with a result, 0 without   (done: 681 passed, 15 failed, 9 not supported; the same in all four pages)
e53 deqp: summary: 134 cases begun, 134 with a result, 0 without   (done: 134 passed, 0 failed, 0 not supported)
e54 deqp: summary: 140 cases begun, 140 with a result, 0 without   (done: 0 passed, 0 failed, 140 not supported)
e55 deqp: summary: 126 cases begun, 126 with a result, 0 without   (done: 0 passed, 0 failed, 126 not supported)
e56 deqp: summary: 234 cases begun, 234 with a result, 0 without   (done: 222 passed, 0 failed, 12 not supported)
```

(Every boot also printed `complete=1` and `0 warnings`.) `resets=absent` is `board.sh`'s; the recovery
count above is from the MCP read, not from a `console-scan.txt`. Every run ended with the image's own
reset, so WDOG1 expiring on a hung image is still not observed on the X2.

## Session notes

- **Board and image.** The Armadillo-X2 stands in for the Verdin iMX8M Plus, off the farm since
  2026-11-16 (owner's rule of 2026-11-27). The image is the campaign commit's (`05769bf2`), built for
  `armadillo_x2/mimx8ml8/a53` (`IMX8MP_BOARD=x2`, `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`, `gc_wdog_arm: armed`)
  from a clean worktree of `05769bf2`, with a gles3 stage 1 built in the same session from VK-GL-CTS
  `93bca01`. The stage 1 libraries (`2fff5184`, `7b842c95`) and the table conf (`5b7a6123`) are byte for
  byte those of `rows01-13`; `zephyr.bin` has the same size (16,593,552 bytes) and sha256 **`464ea9ed`**,
  the same as `rows17-34`'s build and not `rows01-13`'s `851891a6` (a build-host difference, not the
  commit; c1 asks for one commit, recipe "Campaign commit and image"). The runner and the loader
  `kexec_zephyr` and `snvs_lpgpr` come from the integration tip `1e5d190c` (`clang -c`, linked with
  `aarch64-zephyr-elf-ld.bfd`; no lld on the host). `board.sh` read the image's build as
  `YAKOGL_SAMPLE_TREE=05769bf2c`, `YAKOGL_SAMPLE_TABLE=6c5b8a70`, Zephyr `af17c0c8aa2a`, footprint
  239,476,736 bytes.
- **Runner knobs** (`tools/cts/imx8mp-gles3-board.sh`): `X2_PING=ssh`, `X2_KEEP_KEY=1`, `X2_STOP_APPS=1`
  and `RUN_BOUND=800` (`board.sh x2` does not read it), `BOARD_UART` unset, `NAMES` unset (names on). No
  container was running on the board (`containers=0`), so nothing was stopped or started. Each wrapper call
  ran under `timeout` with a host-side guard that would stop it after 900 s without a new `=== e` line; the
  guard never fired. Every call ended with `X2_KEEP_KEY: the persisted /root/.ssh/authorized_keys is back as
  it was`.
- **Order of the calls.** (1) `TREE_ROWS=51-56` with names, stopped by hand (`kill -TERM` of the wrapper
  right after the `=== e51 rc=0` line, while `e51-p0` was being staged and before its jump; the board stayed
  in Linux and the key restore ran: `STOPPED by signal at e51`); (2) `TREE_ROWS=52-56` with names, into the
  same record directory. Why (1) was stopped: e51 has 380 fails, more than the 160 that 40 pages of four
  names can hold, and the recipe ("Pages") leaves such a row at counts. The unjumped `e51-p0` directory
  (staging only, no record) was moved out of the record directory, so e51 is a counts-only row.
- **Per entry** (`meta.txt` timeline; wall time from the `=== eNN` line to its `rc=` line, staging and the
  record read included; Linux uptime when the record was read):

  | entry | start (UTC) | ping lost | ssh back | Linux uptime at the read | wall | pages (window) |
  |---|---|---|---|---|---|---|
  | e51 | 14:42:00 | 9 s | 85 s | 24 s | 143 s | counts only |
  | e52 | 14:45:09 | 9 s | 40 s | 20 s | 62 s | 4 (14:46-14:50, 59-68 s each) |
  | e53 | 14:50:32 | 9 s | 25 s | 22 s | 50 s | - |
  | e54 | 14:51:27 | 9 s | 24 s | 17 s | 49 s | - |
  | e55 | 14:52:21 | 9 s | 24 s | 22 s | 47 s | - |
  | e56 | 14:53:12 | 9 s | 40 s | 18 s | 57 s | - |

  The six rows and four pages took 12 min 9 s of wall time (`=== e51` at 14:42:00, `=== e56 rc=0` at
  14:54:09). The longest row is e51: 85 s from the jump to ssh, so about 60 s in the image, far inside the
  600 s WDOG1 window. No row needs re-splitting.
- **Names.** e52 is named in full: 15 fails on four pages (16 names), one CRC matching two cases is written
  as both, joined by a comma (`implementation_color_read_getinteger,max_draw_buffers_getinteger64`). e51
  (380 fails: shaders.texture_functions, uniform_block and the first state_query groups of the entry) is
  counts only. e53-e56 have no fail.
- **What the counts say.** 2,199 cases begun, 1,517 Pass, 395 Fail, 287 NotSupported (e54 and e55 are the
  ASTC block-size and partition groups, all NotSupported), 0 other, 0 without a result.

`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the
same tally stand beside this README.
