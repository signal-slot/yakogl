<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-5b091df8, rows 89-102 (entries 88-101)

commit 5b091df8e18fefc73b3ef67908c65072511328c5

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-18, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-18-imx8mp-gles3-x2-5b091df8-rows89-102`, rows 89-102 of `tools/cts/imx8mp-gles3-tree.txt` (entries 88-101, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261218-0601-es3-5b091df8-rows89-102-3eecc25a`.

## What ran

Run 2026-12-18, from 06:01:42 to 06:16:32 UTC (the host's clock): rows 89-102 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=88`, `89`, ... `101`, one call each), one boot per entry. Entries 88-90 are the last `texture.shadow`
groups (2d_array nearest, then cube linear and cube nearest), 91-93 `texture.size` (2d, then cube), 94-101
`texture.specification` (basic_copyteximage2d ... basic_texsubimage3d, entry 95 `basic_teximage3d` alone): 1287 cases
began, 81 of them outside the mustpass (filter-only cases of e93, e95, e98, e100 and e101, which
`imx8mp-gles3-merge.py` counts outside the mustpass totals). Plan #321 item c88r, inside its 110-minute wall: the 14 board calls took
14 min 50 s.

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

The image is byte-identical to the `3eecc25a...` image of the earlier 5b091df8 slices (`zephyr.bin` and the table;
the `zephyr.elf` differs from theirs in its non-loaded bytes only, `zephyr.bin` is what runs). It was rebuilt on a fresh
task machine: stage 1 from the VK-GL-CTS clone at the pin (`93bca01`) kept in the machine's dependency cache, the
image in a worktree of the campaign commit, both under the dependency cache.

The run, knob names only (values come from the environment; `$REC` is
`records/x2/<YYYYMMDD-HHMM>-es3-5b091df8-rows89-102-<image sha8>`), one call per entry (`N` = 88 ... 101,
in order; the next call started only after the previous one ended with wrapper rc 0 and `rc=0 verdict=done`):

```
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-5b091df8/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 \
  X2_CONSOLE_LOG=<file> timeout 1200 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
  # entry 95: RUN_BOUND=800 and timeout 3600 (the plan's budget for basic_teximage3d)
tools/cts/x2-console-split.py <one continuous capture of the console> $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
```

- Each call ran under a host `timeout` (1200 s; 3600 s for entry 95); none needed it. Entry 95 was given
  `RUN_BOUND=800` as the plan asked; `board.sh` does not read it on `kexec-dev` (its bound to Linux back is
  1500 s), and the entry ended by itself in 1 min 18 s.
- `NAMES=0`: no name-page boots; every case's status comes from its console line.
- `X2_PING=ssh`: the lent task machine gets no ICMP answer from the board, so board.sh's wait used
  `tools/cts/x2-ping/` (the board answers when its sshd does).
- `X2_KEEP_KEY=1`: every call persisted the session's one live key line for the reset and put the persisted
  `authorized_keys` back afterwards ("the persisted /root/.ssh/authorized_keys is back as it was", the same sha256
  after each of the 14 calls); `board.sh` itself printed "every live key is persisted already; nothing to keep".
  ssh came back by itself after every reset; the console was only read, never typed into. Nothing on the board was
  written outside the tmpfs `/tmp/yakogl-kexec`, apart from that key file and `board.sh`'s own lease file.
- The loader and the record tool came from the tip's `driver/tools/kexec-zephyr`, compiled with clang
  (`--target=aarch64-linux-gnu`, the README's flags) and linked with the Zephyr SDK's
  `aarch64-zephyr-elf-ld.bfd -m aarch64elf`.

Wall time per entry on the host (from the call's start to its end: staging, jump, run, return, record
read and the wrapper's key check):

| entry | start | end | wall |
|---|---|---|---|
| e88 | 06:01:42 | 06:02:51 | 1 min 9 s (includes the session's first lock) |
| e89 | 06:02:51 | 06:03:35 | 44 s |
| e90 | 06:03:35 | 06:04:26 | 51 s |
| e91 | 06:04:26 | 06:05:17 | 51 s |
| e92 | 06:05:17 | 06:06:04 | 47 s |
| e93 | 06:06:04 | 06:06:55 | 51 s |
| e94 | 06:06:55 | 06:08:07 | 1 min 12 s |
| e95 | 06:08:07 | 06:09:25 | 1 min 18 s |
| e96 | 06:09:25 | 06:10:47 | 1 min 22 s |
| e97 | 06:10:47 | 06:11:38 | 51 s |
| e98 | 06:11:38 | 06:12:38 | 1 min 0 s |
| e99 | 06:12:38 | 06:13:40 | 1 min 2 s |
| e100 | 06:13:40 | 06:14:53 | 1 min 13 s |
| e101 | 06:14:53 | 06:16:32 | 1 min 39 s |

No entry hung, and none reset the GPU or ended through the watchdog's expiry.

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27). The lines of `board.sh x2 tally`, recomputed from the run's files after `x2-console-split.py` wrote each run's `console.txt`; the run itself printed the same lines with `resets=unread` in place of `resets=0` (its console file was empty during the run; see Console), every other field the same:

```
board.sh x2 e88 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00480000,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e89 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00480000,00000000 back_after=32s (kexec-dev: a development run, never a row)
board.sh x2 e90 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00480000,00000000 back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 e91 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0918,55555555,00005555 back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 e92 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0918,55555555,00005555 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e93 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0920,55555555,55555555 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e94 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08ac,00000076,00000000 back_after=61s (kexec-dev: a development run, never a row)
board.sh x2 e95 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0884,00000062,00000000 back_after=67s (kexec-dev: a development run, never a row)
board.sh x2 e96 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e6,00000093,00000000 back_after=70s (kexec-dev: a development run, never a row)
board.sh x2 e97 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0840,00000040,00000000 back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 e98 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08c6,00000083,00000000 back_after=47s (kexec-dev: a development run, never a row)
board.sh x2 e99 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08bc,0000007e,00000000 back_after=50s (kexec-dev: a development run, never a row)
board.sh x2 e100 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08c0,00000080,00000000 back_after=61s (kexec-dev: a development run, never a row)
board.sh x2 e101 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0826,000000b3,00000000 back_after=86s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e88 | 0 | done | 0 | 40s | - | 0 | 72 | 0 | 72 | 0 | 0 | - |
| e89 | 0 | done | 0 | 32s | - | 0 | 72 | 0 | 72 | 0 | 0 | - |
| e90 | 0 | done | 0 | 39s | - | 0 | 72 | 0 | 72 | 0 | 0 | - |
| e91 | 0 | done | 0 | 39s | - | 0 | 24 | 24 | 0 | 0 | 0 | 0 |
| e92 | 0 | done | 0 | 35s | - | 0 | 24 | 24 | 0 | 0 | 0 | 0 |
| e93 | 0 | done | 0 | 40s | - | 0 | 32 | 32 | 0 | 0 | 0 | 0 |
| e94 | 0 | done | 0 | 61s | - | 0 | 118 | 118 | 0 | 0 | 0 | - |
| e95 | 0 | done | 0 | 67s | - | 0 | 98 | 98 | 0 | 0 | 0 | - |
| e96 | 0 | done | 0 | 70s | - | 0 | 147 | 147 | 0 | 0 | 0 | - |
| e97 | 0 | done | 0 | 39s | - | 0 | 64 | 64 | 0 | 0 | 0 | - |
| e98 | 0 | done | 0 | 47s | - | 0 | 131 | 131 | 0 | 0 | 0 | - |
| e99 | 0 | done | 0 | 50s | - | 0 | 126 | 126 | 0 | 0 | 0 | - |
| e100 | 0 | done | 0 | 61s | - | 0 | 128 | 128 | 0 | 0 | 0 | - |
| e101 | 0 | done | 0 | 86s | - | 0 | 179 | 179 | 0 | 0 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e88: none named
- e89: none named
- e90: none named
- e91: none named
- e92: none named
- e93: none named
- e94: none named
- e95: none named
- e96: none named
- e97: none named
- e98: none named
- e99: none named
- e100: none named
- e101: none named

The pass ran with `NAMES=0`, so the record names no case. `cases.tsv` names every case from its console
line: 216 Fail, 1071 Pass, 0 without a result.

- e88-e90: every case Fail (72 each, 216 in all), `texture.shadow.2d_array.nearest*` and `texture.shadow.cube.*`
  (every compare function and depth format), each "Failed to compile shader program at
  glsTextureTestUtil.cpp:411", the same cause as `texture.shadow.2d*` in the rows81-88 slice;
- e91-e101: every case passed (`texture.size.*` and `texture.specification.basic_*`).

## Console

Captured. The lease's console tool held the bridge's one connection, so `board.sh` was given
`X2_CONSOLE_LOG`, an empty file during the run (this is why the run's own verdict lines said
`resets=unread`; the lines above are `board.sh x2 tally`'s, recomputed from the run's files after
`x2-console-split.py` wrote each run's `console.txt`, every other field the same). That tool's replies were kept
as one continuous capture of UART2 (2,813,876 bytes, from before the first jump to Linux's login prompt after
the last entry, no gap: each kept reply began at or before the offset the previous one ended, the overlapping
bytes were equal, and each reply's length matched its offset span; one byte the tool showed as U+FFFD, in the
line `I: sample done (0): resetting the SoC`, is kept as `?`). `tools/cts/x2-console-split.py` cut it at the 14
jump lines (`sysrq: Trigger a crash`) and rewrote each run's `console.txt` (`selector N: ok` for all 14); the
tally and the counts above are from that console. The capture holds 14 jumps, so nothing else ran on the board
during the session. On this console:

- every entry ends `deqp: summary: N cases begun, N with a result, 0 without`, and its counts are the
  record's (`imx8mp-gles3-slice.py` checks every count against LPGPR1..3 before it writes `cases.tsv`);
- `tools/cts/imx8mp-console-scan.py` over the 14 consoles: `recoveries 0` on every row, no `NO FINISH`
  line, no `GC7000 stall dump` or `recover:` line;
- each entry was ended by the image's own SoC reset (`I: sample done (0): resetting the SoC`, or `(-1)` for
  e88-e90, whose every case failed; U-Boot then prints `reset cause: watchdog`, the WDOG1 reset the image asks for),
  not by the watchdog expiring, and Linux came back to its login prompt after each.

The console files are not copied here, because they print addresses. `cases.tsv` holds every case's
status.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
