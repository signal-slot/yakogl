<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-5b091df8, rows 118-125 (entries 117-124)

commit 5b091df8e18fefc73b3ef67908c65072511328c5

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-18, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-18-imx8mp-gles3-x2-5b091df8-rows118-125`, rows 118-125 of `tools/cts/imx8mp-gles3-tree.txt` (entries 117-124, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261218-2142-es3-5b091df8-rows118-125-3eecc25a`.

## What ran

Run 2026-12-18, from 21:42:54 to 21:58:14 UTC (the host's clock): rows 118-125 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=117`, `118`, ... `124`, one call each), one boot per entry. Entries 117-121 are `transform_feedback`
(117 `array.interleaved`, 118 `array.separate`, 119 `basic_types.interleaved`, 120 `basic_types.separate`,
`interpolation`, `point_size` and `position`, 121 `random_full_array_capture`), 122-124 are `ubo` (122
`instance_array_basic_type`, `multi_basic_types` and `multi_nested_struct`, 123 `random`, 124 `single_basic_array` and
`single_basic_type.packed`): 2,225 cases began, 2,223 of them mustpass cases (the filter of e123 also reaches
`ubo.random.all_per_block_buffers.35` and `ubo.random.nested_structs_arrays.9`, which the mustpass leaves out; both
passed). Plan #350 item x2s-118: the 8 board
calls took 15 min 20 s.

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
`records/x2/<YYYYMMDD-HHMM>-es3-5b091df8-rows118-125-<image sha8>`), one call per entry (`N` = 117 ... 124,
in order; the next call started only after the previous one ended with wrapper rc 0 and `rc=0 verdict=done`):

```
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-5b091df8/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 \
  X2_CONSOLE_LOG=<file> timeout 1200 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
tools/cts/x2-console-split.py <one continuous capture of the console> $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
```

- Each call ran under a host `timeout 1200`; none needed it.
- `NAMES=0`: no name-page boots; every case's status comes from its console line.
- `X2_PING=ssh`: the lent task machine gets no ICMP answer from the board, so board.sh's wait used
  `tools/cts/x2-ping/` (the board answers when its sshd does).
- `X2_KEEP_KEY=1`: every call printed "1 live key line(s) persisted for the session" from the wrapper, "every live
  key is persisted already; nothing to keep" from board.sh, and after the return "the persisted
  /root/.ssh/authorized_keys is back as it was" (the same sha256 prefix after all 8 calls). ssh came back by itself
  after every reset; the console was only read, never typed into. Nothing on the board was written outside the tmpfs
  `/tmp/yakogl-kexec` apart from that key copy, put back byte for byte, and board.sh's own lease file (removed; read
  back absent after the last entry). The `snvs_lpgpr` that board.sh stages again after the last return was removed
  with `/tmp/yakogl-kexec`. No container ran on the board.
- The loader and the record tool came from the tip's `driver/tools/kexec-zephyr`, compiled with clang
  (`--target=aarch64-linux-gnu`, the README's flags) and linked with the Zephyr SDK's
  `aarch64-zephyr-elf-ld.bfd -m aarch64elf`.
- The image was built on a fresh task machine from a worktree of the campaign commit, stage 1 from the VK-GL-CTS
  clone at the pin (`93bca01`) in the machine's dependency cache; its two stage 1 libraries and the table fragment have
  the shas of the earlier 5b091df8 slices, and `zephyr.bin` is byte for byte the `3eecc25a...` image of rows01-88
  (this build's paths matched that build's; `zephyr.elf` differs, as the recipe says it does per host).

Wall time per entry on the host (from the call's start to its end: staging, jump, run, return, record
read and the wrapper's key check):

| entry | start | end | wall |
|---|---|---|---|
| e117 | 21:42:54 | 21:46:45 | 3 min 51 s (includes the session's first lock) |
| e118 | 21:47:08 | 21:49:17 | 2 min 9 s |
| e119 | 21:49:29 | 21:50:39 | 1 min 10 s |
| e120 | 21:50:44 | 21:52:00 | 1 min 16 s |
| e121 | 21:52:06 | 21:54:02 | 1 min 56 s |
| e122 | 21:54:09 | 21:55:20 | 1 min 11 s |
| e123 | 21:55:26 | 21:56:48 | 1 min 22 s |
| e124 | 21:56:54 | 21:58:14 | 1 min 20 s |

No entry hung or ended through the watchdog's expiry. Three entries reset the GPU and went on: e117 (27 recoveries),
e118 (27) and e121 (24), the `transform_feedback` cases of 14 or more vertex outputs. Each recovery reads
`E: fence N did not complete in 2000 ms`, then `GC7000 stall dump: fence timeout` with `idle: BUSY -> FE PE SH`,
`ring: NOTHING PENDING` and `mmu: SEC_STATUS 0x00000000 ... fault addr 0x00000000` (no MMU fault; the same three lines
all 78 times), then `recover: GPU reset and re-initialised (reset k)`; `yakogl: GPU work lost: backend finish
returned -140` is printed once per entry, at the first loss. Every recovery fell in a case that ended
`Fail (Result comparison failed)`; no passing case had one. That is the listed cause `gc-xfb-recover-14-outputs`
(`tools/cts/imx8mp-gles3-causes.tsv`, whose globs are these three entries' filters); no cause line was added.
board.sh's run lines said `rc=0 verdict=done resets=unread` (the console file it was given stayed empty, see Console);
`board.sh x2 tally`, recomputed from the split consoles, counts the recoveries and prints `rc=4
verdict=done_with_resets` for these three entries.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27). The lines of `board.sh x2 tally`, recomputed from the run's files after `x2-console-split.py` wrote each run's `console.txt`; the run itself printed the same lines with `rc=0 verdict=done resets=unread` (its console file was empty during the run; see Console), every other field the same:

```
board.sh x2 e117 rc=4 verdict=done_with_resets boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=27 record=594b083a,001200ab,00000000 back_after=111s (kexec-dev: a development run, never a row)
board.sh x2 e118 rc=4 verdict=done_with_resets boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=27 record=594b083a,001200ab,00000000 back_after=106s (kexec-dev: a development run, never a row)
board.sh x2 e119 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b083a,000000bd,00000000 back_after=48s (kexec-dev: a development run, never a row)
board.sh x2 e120 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08be,000000ff,00000000 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e121 rc=4 verdict=done_with_resets boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=24 record=594b0838,000d002f,00000000 back_after=89s (kexec-dev: a development run, never a row)
board.sh x2 e122 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0820,000001b0,00000000 back_after=48s (kexec-dev: a development run, never a row)
board.sh x2 e123 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b084a,00000145,00000000 back_after=58s (kexec-dev: a development run, never a row)
board.sh x2 e124 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0854,0000024a,00000000 back_after=55s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e117 | 4 | done_with_resets | 27 | 111s | - | 0 | 189 | 171 | 18 | 0 | 0 | - |
| e118 | 4 | done_with_resets | 27 | 106s | - | 0 | 189 | 171 | 18 | 0 | 0 | - |
| e119 | 0 | done | 0 | 48s | - | 0 | 189 | 189 | 0 | 0 | 0 | - |
| e120 | 0 | done | 0 | 55s | - | 0 | 255 | 255 | 0 | 0 | 0 | - |
| e121 | 4 | done_with_resets | 24 | 89s | - | 0 | 60 | 47 | 13 | 0 | 0 | - |
| e122 | 0 | done | 0 | 48s | - | 0 | 432 | 432 | 0 | 0 | 0 | - |
| e123 | 0 | done | 0 | 58s | - | 0 | 325 | 325 | 0 | 0 | 0 | - |
| e124 | 0 | done | 0 | 55s | - | 0 | 586 | 586 | 0 | 0 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e117: none named
- e118: none named
- e119: none named
- e120: none named
- e121: none named
- e122: none named
- e123: none named
- e124: none named

The pass ran with `NAMES=0`, so the record names no case. `cases.tsv` names every case from its console
line: 2,176 Pass, 49 Fail, 0 NotSupported, 0 without a result. Every Fail's console message is
`Fail (Result comparison failed)`, and every one had GPU recoveries:

- e117, e118: the 18 `transform_feedback.array.interleaved.triangles.*` and the 18
  `transform_feedback.array.separate.triangles.*` cases of the `mat3`, `mat3x2`, `mat3x4`, `mat4`, `mat4x2` and
  `mat4x3` types at `lowp`, `mediump` and `highp` (1 recovery in each `mat3*` case, 2 in each `mat4*` case);
- e121: 13 `transform_feedback.random_full_array_capture.*` cases, `interleaved.lines.9`, `interleaved.points.1` and
  `.3`, `interleaved.triangles.1`, `.5`, `.7`, `.8` and `.9`, `separate.points.7` and `.9`, `separate.triangles.5`,
  `.7` and `.9` (2 recoveries each, 1 in `interleaved.points.3` and `separate.triangles.5`);
- e119, e120 and e122-e124: every case passed.

The record words of e117-e120 and e122-e124 are those of the 05769bf2 Armadillo-X2 slices of these rows
(`2026-12-13-x2-gles3-05769bf2-rows118-118`, `-rows119-119`, `2026-12-12-x2-gles3-05769bf2-rows117-122`,
`2026-12-12-x2-gles3-05769bf2-rows123-128`). e121 differs: `594b0838,000d002f,00000000` (47 pass, 13 fail) here,
`594b0838,000e002e,00000000` (46 pass, 14 fail, 23 recoveries) at 05769bf2
(`2026-12-13-x2-gles3-05769bf2-rows122-122`). The two cases the online compiler refused there (`Compile failed`,
`Abi(LoadBalancingTempsUnmeasured ...)`, cause `gc-xfb-varying-packing`) compile at 5b091df8:
`separate.triangles.8` now passes, and `interleaved.points.3` now draws, resets the GPU once and fails `Result
comparison failed`. No console line of this session says `Compile failed` or `refused`.

## Console

Captured. The lease's console tool held the bridge's one connection, so `board.sh` was given
`X2_CONSOLE_LOG`, an empty file during the run (this is why the run's own verdict lines said
`resets=unread`; the lines above are `board.sh x2 tally`'s, recomputed from the run's files after
`x2-console-split.py` wrote each run's `console.txt`). That tool's replies were kept as one continuous capture of UART2
(1,080,374 bytes, from before the first jump to Linux's login prompt after the last entry, no gap: each kept reply,
read after each entry, began at the offset the previous one ended, and its length matched its offset span; none was
truncated). The byte the tool could not show after each `resetting the SoC` is a replacement character in the
capture. `tools/cts/x2-console-split.py` cut it at the 8 jump lines (`sysrq: Trigger a crash`) and rewrote each run's
`console.txt` (`selector N: ok` for all 8); the tally and the counts above are from that console. The capture holds 8
jumps, so nothing else ran on the board during the session. On this console:

- every entry ends `deqp: summary: N cases begun, N with a result, 0 without` (N = 189, 189, 189, 255, 60, 432, 325,
  586), and its counts are the record's (`imx8mp-gles3-slice.py` checks every count against LPGPR1..3 before it
  writes `cases.tsv`); every `deqp: done:` line says `complete=1`;
- `tools/cts/imx8mp-console-scan.py` over the 8 consoles: `recoveries 27` on rows 117 and 118, `recoveries 24` on
  row 121, `recoveries 0` on the other five, no `NO FINISH` line; the 78 `GC7000 stall dump` and `recover:` lines are
  the ones described in "What ran"; none of `gc_wdog_arm: FAILED`, `the reset did not take`, `re-init failed` or
  `deqp: fatal`;
- each entry was ended by the image's own SoC reset (`I: sample done (-1): resetting the SoC` for e117, e118 and e121,
  which have fails, `I: sample done (0): resetting the SoC` for the other five; U-Boot then prints `reset cause:
  watchdog`, the WDOG1 reset the image asks for), not by the watchdog expiring, and Linux came back to its login
  prompt after each.

The console files are not copied here, because they print addresses. `cases.tsv` holds every case's
status.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
