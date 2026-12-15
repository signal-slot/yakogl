<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-5b091df8, rows 17-26 (entries 16-25)

commit 5b091df8e18fefc73b3ef67908c65072511328c5

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-13, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-13-imx8mp-gles3-x2-5b091df8-rows17-26`, rows 17-26 of `tools/cts/imx8mp-gles3-tree.txt` (entries 16-25, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261213-1756-es3-5b091df8-rows17-26-3eecc25a`.

## What ran

Run 2026-12-13, 17:57-18:13 UTC (the host's clock): rows 17-26 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=16`, `17`, ... `25`, one call each), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-5b091df8` (bytes, sha256, file below `$IMX8MP_OUT`):

```
16844432 3eecc25ab79af4e99d12fcb068ab1c2fca9e19d3b8eccc8f52c23ade79f8b93b x2/es3-5b091df8/zephyr/zephyr.bin
47691800 180e638b6af5fcdcec9b8106a097acb76792ef2bc543ac9decf597fea414660a x2/es3-5b091df8/zephyr/zephyr.elf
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
`records/x2/<YYYYMMDD-HHMM>-es3-5b091df8-rows17-26-<image sha8>`), one call per entry (`N` = 16 ... 25,
in order; the next call started only after the previous one ended with wrapper rc 0):

```
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-5b091df8/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 \
  X2_CONSOLE_LOG=<file> timeout 3600 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
tools/cts/x2-console-split.py <one continuous capture of the console> $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
```

- Plan #321 item c16, from the campaign commit above, inside the session's 100-minute wall; each call
  ran under a host `timeout 3600`. None needed it.
- `NAMES=0`: no name-page boots; every case's status comes from its console line.
- `X2_PING=ssh`: the lent task machine gets no ICMP answer from the board, so board.sh's
  wait used `tools/cts/x2-ping/` (the board answers when its sshd does).
- `X2_KEEP_KEY=1`: the wrapper persisted the lease's ssh key for the session (one live key line)
  and after each entry put the persisted `authorized_keys` back, sha256 checked ("is back as it was",
  10 times). ssh came back by itself after every reset; the console was only read, never typed into.
  Nothing else on the board was written outside `/tmp/yakogl-kexec`, apart from board.sh's own
  lease file.
- The image and stage 1 were rebuilt on the task machine from a worktree of the campaign commit
  (`IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh gles3`, then
  `IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-build.sh es3-5b091df8 'dEQP-GLES3.info.*' --table
  tools/cts/imx8mp-gles3-tree.txt`). Its `zephyr.bin` has the same sha256 (`3eecc25a...`) as the image of
  the rows01-13 and rows14-16 slices of this commit.
- The loader and the record tool came from the tip's `driver/tools/kexec-zephyr`, compiled with
  clang (`--target=aarch64-linux-gnu`, the README's flags) and linked with the Zephyr SDK's
  `aarch64-zephyr-elf-ld.bfd -m aarch64elf` (no lld on the machine).

Wall time per entry on the host (from `=== eNN` to `=== eNN rc=`: staging, jump, run,
return and record read):

| entry | start | end | wall |
|---|---|---|---|
| e16 | 17:57:17 | 17:59:43 | 2 min 26 s (includes the session's first lock and key setup) |
| e17 | 17:59:53 | 18:01:11 | 1 min 18 s |
| e18 | 18:01:24 | 18:02:16 | 0 min 52 s |
| e19 | 18:02:22 | 18:03:09 | 0 min 47 s |
| e20 | 18:03:15 | 18:04:07 | 0 min 52 s |
| e21 | 18:04:16 | 18:04:55 | 0 min 39 s |
| e22 | 18:05:05 | 18:05:48 | 0 min 43 s |
| e23 | 18:05:59 | 18:07:01 | 1 min 2 s |
| e24 | 18:07:09 | 18:08:43 | 1 min 34 s |
| e25 | 18:08:51 | 18:13:09 | 4 min 18 s |

The ten calls took 16 min 1 s together (from 17:57:16 to 18:13:17, with the wrapper's key restore after each).
No entry hung, and none reset the GPU through the watchdog; e23 recovered the GPU twice and went on (Console).

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e16 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0862,000001d1,00000000 back_after=85s (kexec-dev: a development run, never a row)
board.sh x2 e17 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08ac,00000176,00000000 back_after=70s (kexec-dev: a development run, never a row)
board.sh x2 e18 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0818,003c00c0,00000030 back_after=44s (kexec-dev: a development run, never a row)
board.sh x2 e19 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0830,002400e4,00000030 back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 e20 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08b2,0058010e,00000013 back_after=44s (kexec-dev: a development run, never a row)
board.sh x2 e21 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b081a,0000002d,00000000 back_after=31s (kexec-dev: a development run, never a row)
board.sh x2 e22 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0834,0000003a,00000000 back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e23 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08de,000b01ca,0000003a back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e24 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b080a,001a02f8,0007000c back_after=86s (kexec-dev: a development run, never a row)
board.sh x2 e25 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0830,016c02cc,00000000 back_after=250s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e16 | 0 | done | absent | 85s | - | 0 | 465 | 465 | 0 | 0 | 0 | - |
| e17 | 0 | done | absent | 70s | - | 0 | 374 | 374 | 0 | 0 | 0 | - |
| e18 | 0 | done | absent | 44s | - | 0 | 300 | 192 | 60 | 48 | 0 | - |
| e19 | 0 | done | absent | 39s | - | 0 | 312 | 228 | 36 | 48 | 0 | - |
| e20 | 0 | done | absent | 44s | - | 0 | 377 | 270 | 88 | 19 | 0 | - |
| e21 | 0 | done | absent | 31s | - | 0 | 45 | 45 | 0 | 0 | 0 | - |
| e22 | 0 | done | absent | 34s | - | 0 | 58 | 58 | 0 | 0 | 0 | - |
| e23 | 0 | done | absent | 55s | - | 0 | 527 | 458 | 11 | 58 | 0 | - |
| e24 | 0 | done | absent | 86s | - | 0 | 805 | 760 | 26 | 12 | 7 | - |
| e25 | 0 | done | absent | 250s | - | 0 | 1080 | 716 | 364 | 0 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e16: none named
- e17: none named
- e18: none named
- e19: none named
- e20: none named
- e21: none named
- e22: none named
- e23: none named
- e24: none named
- e25: none named

The pass ran with `NAMES=0`, so the record names no case. `cases.tsv` names every case of the ten entries
from its console line: 585 Fail, 185 NotSupported, 7 QualityWarning (rasterization line interpolation,
"Interpolation was calculated using projected coordinateds"), 3566 Pass, 0 without a result. The Fail
lines by group: shaders.builtin_functions.common 190, shaders.builtin_functions.precision 174,
fragment_out.array 96, fragment_out.random 58, fragment_out.basic 24, read_pixels alignment/rowlength/skip
8 each, multisample.fbo_max_samples 4, pbo.renderbuffer 4, negative_api.buffer 3, rasterization.fbo 2,
implementation_limits 6 (max_color_attachments, max_combined_fragment_uniform_components,
max_combined_vertex_uniform_components, max_draw_buffers, max_uniform_block_size,
max_vertex_output_components).

## Console

Captured. The lease's console tool held the bridge's one connection, so `board.sh` read
`X2_CONSOLE_LOG`. That tool's replies were kept as one continuous capture of UART2 (1,741,896 bytes,
the session's whole console, no gap: each reply began at the offset the previous one ended, and its
length matched its offset span). One byte the tool could not show (the byte after each
`resetting the SoC`, printed as U+FFFD) is a `?` in the capture. After the last entry,
`tools/cts/x2-console-split.py` cut it at the 10 jump lines (`sysrq: Trigger a crash`) and rewrote
each run's `console.txt`; each segment's `deqp: selector N` matched its run. The tally and the counts
above are from that complete console. The capture holds 10 jumps, so nothing else ran on the board
during the session. On this console:

- every entry ends `deqp: summary: N cases begun, N with a result, 0 without` (465, 374, 300, 312, 377,
  45, 58, 527, 805 and 1080), and its counts are the record's (`imx8mp-gles3-slice.py` checks every count
  against LPGPR1..3 before it writes `cases.tsv`);
- `tools/cts/imx8mp-console-scan.py` over the 10 consoles: `recoveries 0` on every row but e23, no
  `NO FINISH` line;
- e23 (multisample, negative_api, occlusion_query, pbo, polygon_offset, prerequisite): `recoveries 2`.
  Two `GC7000 stall dump: fence timeout` lines, each followed by `recover: GPU reset and re-initialised`
  (reset 1, fences 399..402; reset 2, fences 404..407), while
  `negative_api.vertex_array.draw_elements_instanced_invalid_program` and
  `negative_api.vertex_array.gen_vertex_arrays` ran. Both cases and every later case of the entry
  report Pass, and the entry ended normally;
- each entry was ended by the image's own SoC reset, not by WDOG1 (`resets=absent`), and Linux came
  back to its login prompt after each.

The console files are not copied here, because they print addresses. `cases.tsv` holds every case's
status.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
