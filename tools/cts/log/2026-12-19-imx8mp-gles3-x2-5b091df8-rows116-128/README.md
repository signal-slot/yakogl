<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-5b091df8, rows 116-128 (entries 115-127)

commit 5b091df8e18fefc73b3ef67908c65072511328c5

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-19, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-19-imx8mp-gles3-x2-5b091df8-rows116-128`, rows 116-128 of `tools/cts/imx8mp-gles3-tree.txt` (entries 115-127, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261219-0821-es3-5b091df8-rows116-128-3eecc25a`.

## What ran

Run 2026-12-19, from 08:21:15 to 08:40:31 UTC (the host's clock): rows 116-128 of
`tools/cts/imx8mp-gles3-tree.txt` (`TREE_ROWS=115`, `116`, ... `127`, one call each), one boot per entry. Entries
115 and 116 are the last `texture.wrap` groups (115 `etc1`, `etc2_eac_rgba8`, `etc2_eac_srgb8_alpha8` and
`etc2_rgb8`; 116 `etc2_rgb8_punchthrough_alpha1`, `etc2_srgb8`, `etc2_srgb8_punchthrough_alpha1` and the rest of
the row), 117-121 `transform_feedback` (117 `array.interleaved`, 118 `array.separate`, 119
`basic_types.interleaved`, 120 `basic_types.separate`, `interpolation`, `point_size` and `position`, 121
`random_full_array_capture`), 122-127 `ubo` (122 `instance_array_basic_type`, `multi_basic_types` and
`multi_nested_struct`, 123 `random`, 124 `single_basic_array` and `single_basic_type.packed`, 125
`single_basic_type.shared`, 126 `single_basic_type.std140`, `single_nested_struct` and
`single_nested_struct_array`, 127 `single_nested_struct_mixed_matrix_packing`, `single_struct` and
`single_struct_array`): 3,527 cases began, 3,525 of them mustpass cases (the filter of e123 also reaches
`ubo.random.all_per_block_buffers.35` and `ubo.random.nested_structs_arrays.9`, which the mustpass leaves out; both
passed, and `imx8mp-gles3-merge.py` counts them outside the mustpass totals). Plan #321 item c115, inside its
110-minute wall: the 13 board calls took 19 min 16 s.

Entries 117-127 were also measured on 2026-12-18 by plan #350 (slices
`2026-12-18-imx8mp-gles3-x2-5b091df8-rows118-125`, from this `3eecc25a...` image, and `-rows126-133`, from an
image of the same commit built elsewhere, `ff8428d2...`). This session gives
the same record words, the same recovery counts and the same status for every one of those cases (3,239 cases
compared, none differs); entries 115 and 116 had no slice at this commit before this one.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-5b091df8` (bytes, sha256, file below `$IMX8MP_OUT`):

```
16844432 3eecc25ab79af4e99d12fcb068ab1c2fca9e19d3b8eccc8f52c23ade79f8b93b x2/es3-5b091df8/zephyr/zephyr.bin
47691784 e04f8b663b806edaba6d4c25a4780026fd2ffaff5cdfb62d33e5c520300f915f x2/es3-5b091df8/zephyr/zephyr.elf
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

The image is byte-identical to the `3eecc25a...` image of the earlier 5b091df8 slices (`zephyr.bin`, `zephyr.elf`
and the table have the same sha256 as in the rows103-115 slice). It was rebuilt on a fresh task machine: stage 1
from the VK-GL-CTS clone at the pin (`93bca01`) kept in the machine's dependency cache, the image in a worktree of
the campaign commit, both under the dependency cache.

The run, knob names only (values come from the environment; `$REC` is
`records/x2/<YYYYMMDD-HHMM>-es3-5b091df8-rows116-128-<image sha8>`), one call per entry (`N` = 115 ... 127,
in order; the next call started only after the previous one ended with wrapper rc 0 and `verdict=done` in the
run's own line):

```
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-5b091df8/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 \
  X2_CONSOLE_LOG=<file> timeout 1200 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
tools/cts/x2-console-split.py <one continuous capture of the console> $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
```

- Each call ran under a host `timeout` of 1200 s; none needed it.
- `NAMES=0`: no name-page boots; every case's status comes from its console line.
- `X2_PING=ssh`: the lent task machine gets no ICMP answer from the board, so board.sh's wait used
  `tools/cts/x2-ping/` (the board answers when its sshd does).
- `X2_KEEP_KEY=1`: every call persisted the session's one live key line for the reset and put the persisted
  `authorized_keys` back afterwards ("the persisted /root/.ssh/authorized_keys is back as it was", the same sha256
  after each of the 13 calls); `board.sh` itself printed "every live key is persisted already; nothing to keep".
  ssh came back by itself after every reset; the console was only read, never typed into. Nothing on the board
  was written outside the tmpfs `/tmp/yakogl-kexec`, apart from that key file and `board.sh`'s own lease file; no
  `/boot` file and no U-Boot variable was touched, no module loaded or unloaded, Tailscale and sshd left alone.
- The loader and the record tool came from the tip's `driver/tools/kexec-zephyr`, compiled with clang
  (`--target=aarch64-linux-gnu`, the README's flags) and linked with the Zephyr SDK's
  `aarch64-zephyr-elf-ld.bfd -m aarch64elf`.

Wall time per entry on the host (from the call's start to its end: staging, jump, run, return, record
read and the wrapper's key check):

| entry | start | end | wall |
|---|---|---|---|
| e115 | 08:21:15 | 08:22:50 | 1 min 35 s (includes the session's first lock) |
| e116 | 08:22:55 | 08:23:54 | 59 s |
| e117 | 08:24:08 | 08:26:11 | 2 min 3 s |
| e118 | 08:26:12 | 08:28:15 | 2 min 3 s |
| e119 | 08:28:23 | 08:29:26 | 1 min 3 s |
| e120 | 08:29:26 | 08:30:35 | 1 min 9 s |
| e121 | 08:30:40 | 08:32:26 | 1 min 46 s |
| e122 | 08:32:26 | 08:33:33 | 1 min 7 s |
| e123 | 08:33:40 | 08:34:55 | 1 min 15 s |
| e124 | 08:34:55 | 08:36:02 | 1 min 7 s |
| e125 | 08:36:09 | 08:37:09 | 1 min 0 s |
| e126 | 08:37:09 | 08:38:19 | 1 min 10 s |
| e127 | 08:38:24 | 08:40:31 | 2 min 7 s |

No entry hung or ended through the watchdog's expiry. Three entries reset the GPU and went on: e117 (27 recoveries),
e118 (27) and e121 (24), the `transform_feedback` cases of the listed cause `gc-xfb-recover-14-outputs`. Each
recovery reads `E: === GC7000 stall dump: fence timeout ===`, then `E: recover: GPU reset and re-initialised
(reset k); fences through N report a lost context`; `I: yakogl: GPU work lost: backend finish returned -140` is
printed once per entry, at the first loss. Every recovery fell in a case that ended `Fail (Result comparison
failed)` (27 recoveries in 18 cases of e117, 27 in 18 of e118, 24 in 13 of e121); no passing case had one. The
image recovered each time and every one of these entries ended by the image's own SoC reset. board.sh's run lines
said `rc=0 verdict=done resets=unread` (the console file it was given stayed empty, see Console); `board.sh x2
tally`, recomputed from the split consoles, counts the recoveries and prints `rc=4 verdict=done_with_resets` for
these three entries.

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27). The lines of `board.sh x2 tally`, recomputed from the run's files after `x2-console-split.py` wrote each run's `console.txt`; the run itself printed the same lines with `resets=unread` in place of `resets=0`, and for e117, e118 and e121 `rc=0 verdict=done resets=unread` in place of `rc=4 verdict=done_with_resets resets=N` (its console file was empty during the run; see Console), every other field the same:

```
board.sh x2 e115 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000090,00000000 back_after=51s (kexec-dev: a development run, never a row)
board.sh x2 e116 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000090,00000000 back_after=46s (kexec-dev: a development run, never a row)
board.sh x2 e117 rc=4 verdict=done_with_resets boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=27 record=594b083a,001200ab,00000000 back_after=111s (kexec-dev: a development run, never a row)
board.sh x2 e118 rc=4 verdict=done_with_resets boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=27 record=594b083a,001200ab,00000000 back_after=109s (kexec-dev: a development run, never a row)
board.sh x2 e119 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b083a,000000bd,00000000 back_after=49s (kexec-dev: a development run, never a row)
board.sh x2 e120 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08be,000000ff,00000000 back_after=54s (kexec-dev: a development run, never a row)
board.sh x2 e121 rc=4 verdict=done_with_resets boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=24 record=594b0838,000d002f,00000000 back_after=90s (kexec-dev: a development run, never a row)
board.sh x2 e122 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0820,000001b0,00000000 back_after=52s (kexec-dev: a development run, never a row)
board.sh x2 e123 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b084a,00000145,00000000 back_after=60s (kexec-dev: a development run, never a row)
board.sh x2 e124 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0854,0000024a,00000000 back_after=49s (kexec-dev: a development run, never a row)
board.sh x2 e125 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0896,0000016b,00000000 back_after=45s (kexec-dev: a development run, never a row)
board.sh x2 e126 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08f6,0000019b,00000000 back_after=54s (kexec-dev: a development run, never a row)
board.sh x2 e127 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a0,000000f0,00000000 back_after=111s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e115 | 0 | done | 0 | 51s | - | 0 | 144 | 144 | 0 | 0 | 0 | - |
| e116 | 0 | done | 0 | 46s | - | 0 | 144 | 144 | 0 | 0 | 0 | - |
| e117 | 4 | done_with_resets | 27 | 111s | - | 0 | 189 | 171 | 18 | 0 | 0 | - |
| e118 | 4 | done_with_resets | 27 | 109s | - | 0 | 189 | 171 | 18 | 0 | 0 | - |
| e119 | 0 | done | 0 | 49s | - | 0 | 189 | 189 | 0 | 0 | 0 | - |
| e120 | 0 | done | 0 | 54s | - | 0 | 255 | 255 | 0 | 0 | 0 | - |
| e121 | 4 | done_with_resets | 24 | 90s | - | 0 | 60 | 47 | 13 | 0 | 0 | - |
| e122 | 0 | done | 0 | 52s | - | 0 | 432 | 432 | 0 | 0 | 0 | - |
| e123 | 0 | done | 0 | 60s | - | 0 | 325 | 325 | 0 | 0 | 0 | - |
| e124 | 0 | done | 0 | 49s | - | 0 | 586 | 586 | 0 | 0 | 0 | - |
| e125 | 0 | done | 0 | 45s | - | 0 | 363 | 363 | 0 | 0 | 0 | - |
| e126 | 0 | done | 0 | 54s | - | 0 | 411 | 411 | 0 | 0 | 0 | - |
| e127 | 0 | done | 0 | 111s | - | 0 | 240 | 240 | 0 | 0 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e115: none named
- e116: none named
- e117: none named
- e118: none named
- e119: none named
- e120: none named
- e121: none named
- e122: none named
- e123: none named
- e124: none named
- e125: none named
- e126: none named
- e127: none named

The pass ran with `NAMES=0`, so the record names no case. `cases.tsv` names every case from its console
line: 3,478 Pass, 49 Fail, none NotSupported, none NoResult.

- e117: 18 Fail, each "Result comparison failed", every one with GPU recoveries:
  `transform_feedback.array.interleaved.triangles.{lowp,mediump,highp}_{mat3,mat3x2,mat3x4,mat4,mat4x2,mat4x3}`;
- e118: 18 Fail, the same 18 types under `transform_feedback.array.separate.triangles.*`, the same reason, every one
  with GPU recoveries;
- e121: 13 Fail, each "Result comparison failed", every one with GPU recoveries:
  `transform_feedback.random_full_array_capture.interleaved.{lines.9, points.1, points.3, triangles.1, triangles.5,
  triangles.7, triangles.8, triangles.9}` and `separate.{points.7, points.9, triangles.5, triangles.7, triangles.9}`;
- e115, e116, e119, e120 and e122-e127: every case passed (`texture.wrap.etc*`, the other `transform_feedback`
  groups and every `ubo` group of these entries).

## Console

Captured. The lease's console tool held the bridge's one connection, so `board.sh` was given
`X2_CONSOLE_LOG`, an empty file during the run (this is why the run's own verdict lines said
`resets=unread`; the lines above are `board.sh x2 tally`'s, recomputed from the run's files after
`x2-console-split.py` wrote each run's `console.txt`). That tool's replies were kept
as one continuous capture of UART2 (1,675,146 bytes in seven replies, from before the first jump to Linux's login
prompt after the last entry, no gap: each kept reply began at the offset the previous one ended, and each reply's
length matched its offset span; the byte the tool showed as U+FFFD in the line `I: sample done (N): resetting the
SoC`, once per entry, is kept as `?`). `tools/cts/x2-console-split.py` cut it at the 13 jump lines
(`sysrq: Trigger a crash`) and rewrote each run's `console.txt` (`selector N: ok` for all 13); the tally and the
counts above are from that console. The capture holds 13 jumps, so nothing else ran on the board during the
session. On this console:

- every entry ends `deqp: summary: N cases begun, N with a result, 0 without` after `complete=1`, and its counts
  are the record's (`imx8mp-gles3-slice.py` checks every count against LPGPR1..3 before it writes `cases.tsv`);
- `tools/cts/imx8mp-console-scan.py` over the 13 consoles: `recoveries 27` on rows 117 and 118, `recoveries 24`
  on row 121, `recoveries 0` on the other ten, a finish line on every row and no `NO FINISH` line; the
  `GC7000 stall dump` and `recover:` lines are only those of the three entries above;
- each entry was ended by the image's own SoC reset (`I: sample done (0): resetting the SoC`, or `(-1)` for
  e117, e118 and e121, whose dEQP sessions reported fails; U-Boot then prints `reset cause: watchdog`, the WDOG1
  reset the image asks for), not by the watchdog expiring, and Linux came back to its login prompt after each.

The console files are not copied here, because they print addresses. `cases.tsv` holds every case's
status.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
