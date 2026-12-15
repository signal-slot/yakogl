<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-5b091df8, rows 52-58 (entries 51-57)

commit 5b091df8e18fefc73b3ef67908c65072511328c5

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-15, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-15-imx8mp-gles3-x2-5b091df8-rows52-58`, rows 52-58 of `tools/cts/imx8mp-gles3-tree.txt` (entries 51-57, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261215-0135-es3-5b091df8-rows52-58-3eecc25a`.

## What ran

Run 2026-12-15, from 01:35:44 to 01:44:18 UTC (the host's clock): rows 52-58 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=51`, `52`, ... `57`, one call each), one boot per entry. Entries 51-57 are `shaders.texture_functions`,
`shaders.uniform_block` and `state_query` (boolean .. string, then `state_query.texture`),
`texture.compressed.astc` (two entries), `texture.filtering.2d` and `texture.filtering.2d_array` (2,421 mustpass
cases). Plan #321 item c51, inside its 90-minute wall: the 7 board calls took 8 min 34 s.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-5b091df8` (bytes, sha256, file below `$IMX8MP_OUT`):

```
16844432 3eecc25ab79af4e99d12fcb068ab1c2fca9e19d3b8eccc8f52c23ade79f8b93b x2/es3-5b091df8/zephyr/zephyr.bin
47691992 9445789c4043125ce3fc4fa6b1080aea588facd6325714d46c6253a16ac5437b x2/es3-5b091df8/zephyr/zephyr.elf
38164 5b7a612379058051e8be1d1983829e7c13254e817289282fe6e38f99bbedb82f x2/es3-5b091df8.table.conf
132944 2fff51840518bd589eb2eaa700bacc120b365448b2ac0ada7bcdccf2bf5bb2e8 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732236 7b842c954d403450601f75fe245b47581233cc870a778598800065b41a0885cc deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
Memory region         Used Size  Region Size  %age Used
           FLASH:           0 B          0 B
             RAM:     234244 KB       256 MB     89.36%
```

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit 5b091df8e18fefc73b3ef67908c65072511328c5 --out $IMX8MP_OUT`: 13 `ok` lines, `preflight: all ok`.

The run, knob names only (values come from the environment; `$REC` is
`records/x2/<YYYYMMDD-HHMM>-es3-5b091df8-rows52-58-<image sha8>`), one call per entry (`N` = 51 ... 57,
in order; the next call started only after the previous one ended with wrapper rc 0 and `rc=0 verdict=done`):

```
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-5b091df8/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 \
  X2_CONSOLE_LOG=<file> timeout T tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
tools/cts/x2-console-split.py <one continuous capture of the console> $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
```

- Each call ran under a host `timeout`: `T` = 1200 s for entries 51-56, and its own `T` = 1800 s for entry 57
  (`texture.filtering.2d_array`, the entry the plan's wall-time estimate flagged as a risk). None needed it.
- `NAMES=0`: no name-page boots; every case's status comes from its console line.
- `X2_PING=ssh`: the lent task machine gets no ICMP answer from the board, so board.sh's wait used
  `tools/cts/x2-ping/` (the board answers when its sshd does).
- `X2_KEEP_KEY=1`: the lease's key was a live-only line, so the wrapper persisted it for each call ("1 live key
  line(s) persisted for the session") with its UNDO line printed first, and after each entry put the persisted
  `authorized_keys` back, sha256 checked ("is back as it was", 7 times; checked once more on the board after the
  last entry). ssh came back by itself after every reset; the console was only read, never typed into. Nothing
  else on the board was written outside `/tmp/yakogl-kexec`, apart from board.sh's own lease file (removed).
- The image and stage 1 were rebuilt on the task machine from a worktree of the campaign commit
  (`IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh gles3` with `CTS` the pinned VK-GL-CTS
  checkout, then `IMX8MP_BOARD=x2 tools/cts/imx8mp-deqp-build.sh --gles3 es3-5b091df8 'dEQP-GLES3.info.*' --table
  tools/cts/imx8mp-gles3-tree.txt`). Its `zephyr.bin` has the same sha256 (`3eecc25a...`) as the image of the
  earlier slices of this commit.
- The loader and the record tool came from the tip's `driver/tools/kexec-zephyr`, compiled with clang
  (`--target=aarch64-linux-gnu`, the README's flags) and linked with the Zephyr SDK's
  `aarch64-zephyr-elf-ld.bfd -m aarch64elf`.

Wall time per entry on the host (from the call's start to its end: staging, jump, run, return, record
read and the wrapper's key restore):

| entry | start | end | wall |
|---|---|---|---|
| e51 | 01:35:44 | 01:38:04 | 2 min 20 s (includes the session's first lock) |
| e52 | 01:38:10 | 01:39:08 | 58 s |
| e53 | 01:39:21 | 01:40:09 | 48 s |
| e54 | 01:40:14 | 01:40:59 | 45 s |
| e55 | 01:41:05 | 01:41:54 | 49 s |
| e56 | 01:41:57 | 01:42:50 | 53 s |
| e57 | 01:42:56 | 01:44:18 | 1 min 22 s |

No entry hung, and none reset the GPU or ended through the watchdog; entry 57 ended like the others.

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27). The lines of `board.sh x2 tally`, recomputed from the run's files after `x2-console-split.py` wrote each run's `console.txt`; the run itself printed the same lines with `resets=unread` in place of `resets=0` (its console file was empty during the run; see Console), every other field the same:

```
board.sh x2 e51 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0878,017901e3,00000000 back_after=89s (kexec-dev: a development run, never a row)
board.sh x2 e52 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0842,000f02a9,00000009 back_after=47s (kexec-dev: a development run, never a row)
board.sh x2 e53 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08cc,00000086,00000000 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e54 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08d8,00000000,0000008c back_after=32s (kexec-dev: a development run, never a row)
board.sh x2 e55 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08bc,00000000,0000007e back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e56 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0894,000000de,0000000c back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e57 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b087c,000000d2,0000000c back_after=69s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e51 | 0 | done | 0 | 89s | - | 0 | 860 | 483 | 377 | 0 | 0 | - |
| e52 | 0 | done | 0 | 47s | - | 0 | 705 | 681 | 15 | 9 | 0 | - |
| e53 | 0 | done | 0 | 36s | - | 0 | 134 | 134 | 0 | 0 | 0 | - |
| e54 | 0 | done | 0 | 32s | - | 0 | 140 | 0 | 0 | 140 | 0 | - |
| e55 | 0 | done | 0 | 36s | - | 0 | 126 | 0 | 0 | 126 | 0 | - |
| e56 | 0 | done | 0 | 40s | - | 0 | 234 | 222 | 0 | 12 | 0 | - |
| e57 | 0 | done | 0 | 69s | - | 0 | 222 | 210 | 0 | 12 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e51: none named
- e52: none named
- e53: none named
- e54: none named
- e55: none named
- e56: none named
- e57: none named

The pass ran with `NAMES=0`, so the record names no case. `cases.tsv` names every case from its console
line: 392 Fail, 299 NotSupported, 1,730 Pass, 0 without a result. The record words of e52-e57 are the same as
those of the 05769bf2 Armadillo-X2 slice of these rows (`2026-11-16-imx8mp-gles3-05769bf2-rows52-57`, and its
rows58-67 slice for e57); e51 has 377 Fail where that slice has 380.

- e51: 377 `shaders.texture_functions` cases: 339 "Failed to compile shader program" (texelfetchoffset 24,
  texture 8, texturegrad 38, texturegradoffset 28, texturelod 2, texturelodoffset 26, textureoffset 39,
  textureproj 31, textureprojgrad 26, textureprojgradoffset 26, textureprojlod 26, textureprojlodoffset 26,
  textureprojoffset 39) and 38 `texturesize` cases, "Shader failed"; `shaders.uniform_block` and the
  `state_query` groups of this entry pass;
- e52: 15 `state_query` cases: `integers.max_color_attachments`, `max_draw_buffers`, `max_samples` and
  `max_vertex_output_components` (`_getfloat`, `_getinteger64`), `integers64.max_combined_fragment_uniform_components`,
  `max_combined_vertex_uniform_components` and `max_uniform_block_size` (`_getfloat`, `_getinteger`), "Got invalid
  float/integer value", and `rbo.renderbuffer_component_size_color`, "got invalid value"; 9 NotSupported are the
  `state_query.indexed` blend and color-mask cases;
- e53: none;
- e54, e55: every `texture.compressed.astc` case is NotSupported (140 and 126);
- e56, e57: none failed; 12 NotSupported each in `texture.filtering.2d` and `texture.filtering.2d_array`.

## Console

Captured. The lease's console tool held the bridge's one connection, so `board.sh` was given
`X2_CONSOLE_LOG`, an empty file during the run (this is why the run's own verdict lines said
`resets=unread`). That tool's replies were kept as one continuous capture of UART2 (1,283,215 bytes,
from before the first jump to Linux's login prompt after the last entry, no gap: each kept reply began
at the offset the previous one ended, and its length matched its offset span). The byte the tool could
not show after each `resetting the SoC` is a `?` in the capture. After the last entry,
`tools/cts/x2-console-split.py` cut it at the 7 jump lines (`sysrq: Trigger a crash`) and rewrote each
run's `console.txt` (`selector N: ok` for all 7); the tally and the counts above are from that console.
The capture holds 7 jumps, so nothing else ran on the board during the session. On this console:

- every entry ends `deqp: summary: N cases begun, N with a result, 0 without` (860, 705, 134, 140, 126,
  234 and 222), and its counts are the record's (`imx8mp-gles3-slice.py` checks every count against
  LPGPR1..3 before it writes `cases.tsv`);
- `tools/cts/imx8mp-console-scan.py` over the 7 consoles: `recoveries 0` on every row, no `NO FINISH`
  line, no `GC7000 stall dump` or `recover:` line;
- each entry was ended by the image's own SoC reset (`I: sample done (...): resetting the SoC`; `-1` for
  e51 and e52, which have failures, `0` for the others), not by WDOG1; U-Boot then printed
  `reset cause: watchdog`, which is how the image's reset reads on this board, and Linux came back to its
  login prompt after each.

The console files are not copied here, because they print addresses. `cases.tsv` holds every case's
status.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
