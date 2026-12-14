<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-5b091df8, rows 36-51 (entries 35-50)

commit 5b091df8e18fefc73b3ef67908c65072511328c5

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-14, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-14-imx8mp-gles3-x2-5b091df8-rows36-51`, rows 36-51 of `tools/cts/imx8mp-gles3-tree.txt` (entries 35-50, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261214-2240-es3-5b091df8-rows36-51-3eecc25a`.

## What ran

Run 2026-12-14, from 22:41:07 to 23:06:22 UTC (the host's clock): rows 36-51 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=35`, `36`, ... `50`, one call each), one boot per entry. Entries 35-50 are `shaders.matrix`
(negation .. post/pre-increment, unary_addition), `shaders.metamorphic`, `shaders.negative`, `shaders.operator`,
`shaders.precision`, `shaders.preprocessor`, `shaders.qualification_order`, `shaders.random`, `shaders.return`,
`shaders.scoping`, `shaders.struct`, `shaders.switch`, `shaders.swizzle_math_operations` and `shaders.swizzles`
(11,491 mustpass cases). Plan #321 item c35, inside its 120-minute wall: the 16 board calls took 25 min 15 s.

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
`records/x2/<YYYYMMDD-HHMM>-es3-5b091df8-rows36-51-<image sha8>`), one call per entry (`N` = 35 ... 50,
in order; the next call started only after the previous one ended with wrapper rc 0 and `rc=0 verdict=done`):

```
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-5b091df8/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 \
  X2_CONSOLE_LOG=<file> timeout 3600 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
tools/cts/x2-console-split.py <one continuous capture of the console> $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
```

- Each call ran under a host `timeout 3600`; none needed it.
- `NAMES=0`: no name-page boots; every case's status comes from its console line.
- `X2_PING=ssh`: the lent task machine gets no ICMP answer from the board, so board.sh's wait used
  `tools/cts/x2-ping/` (the board answers when its sshd does).
- `X2_KEEP_KEY=1`: board.sh found every live key persisted already ("nothing to keep"), and after each
  entry the wrapper put the persisted `authorized_keys` back, sha256 checked ("is back as it was", 16
  times). ssh came back by itself after every reset; the console was only read, never typed into.
  Nothing else on the board was written outside `/tmp/yakogl-kexec`, apart from board.sh's own lease file.
- The image and stage 1 were rebuilt on the task machine from a worktree of the campaign commit
  (`IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh gles3`, then
  `IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-build.sh es3-5b091df8 'dEQP-GLES3.info.*' --table
  tools/cts/imx8mp-gles3-tree.txt`). Its `zephyr.bin` has the same sha256 (`3eecc25a...`) as the image of
  the rows01-13, rows14-16 and rows17-26 slices of this commit.
- The loader and the record tool came from the tip's `driver/tools/kexec-zephyr`, compiled with clang
  (`--target=aarch64-linux-gnu`, the README's flags) and linked with the Zephyr SDK's
  `aarch64-zephyr-elf-ld.bfd -m aarch64elf`.

Wall time per entry on the host (from the call's start to its end: staging, jump, run, return, record
read and the wrapper's key restore):

| entry | start | end | wall |
|---|---|---|---|
| e35 | 22:41:07 | 22:43:41 | 2 min 34 s (includes the session's first lock) |
| e36 | 22:43:41 | 22:45:26 | 1 min 45 s |
| e37 | 22:45:26 | 22:47:06 | 1 min 40 s |
| e38 | 22:47:06 | 22:48:51 | 1 min 45 s |
| e39 | 22:48:51 | 22:50:25 | 1 min 34 s |
| e40 | 22:50:25 | 22:53:25 | 3 min 0 s (back_after 164 s: Linux was slow to answer ssh) |
| e41 | 22:53:25 | 22:55:00 | 1 min 35 s |
| e42 | 22:55:00 | 22:56:12 | 1 min 12 s |
| e43 | 22:56:12 | 22:57:46 | 1 min 34 s |
| e44 | 22:57:46 | 22:58:54 | 1 min 8 s |
| e45 | 22:58:54 | 23:00:15 | 1 min 21 s |
| e46 | 23:00:15 | 23:01:23 | 1 min 8 s |
| e47 | 23:01:23 | 23:02:42 | 1 min 19 s |
| e48 | 23:02:42 | 23:03:59 | 1 min 17 s |
| e49 | 23:03:59 | 23:05:11 | 1 min 12 s |
| e50 | 23:05:12 | 23:06:22 | 1 min 10 s |

No entry hung, and none reset the GPU or ended through the watchdog.

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27). The lines of `board.sh x2 tally`, recomputed from the run's files after `x2-console-split.py` wrote each run's `console.txt`; the run itself printed the same lines with `resets=unread` in place of `resets=0` (its console file was empty during the run; see Console), every other field the same:

```
board.sh x2 e35 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0838,0000033c,00000000 back_after=78s (kexec-dev: a development run, never a row)
board.sh x2 e36 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08f8,0000039c,00000000 back_after=85s (kexec-dev: a development run, never a row)
board.sh x2 e37 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b084c,000003c6,00000000 back_after=85s (kexec-dev: a development run, never a row)
board.sh x2 e38 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0880,000003e0,00000000 back_after=89s (kexec-dev: a development run, never a row)
board.sh x2 e39 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0808,000003a4,00000000 back_after=80s (kexec-dev: a development run, never a row)
board.sh x2 e40 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08ac,00000276,00000000 back_after=164s (kexec-dev: a development run, never a row)
board.sh x2 e41 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0820,000003b0,00000000 back_after=80s (kexec-dev: a development run, never a row)
board.sh x2 e42 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0880,00000160,00000000 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e43 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0804,00010321,00000000 back_after=76s (kexec-dev: a development run, never a row)
board.sh x2 e44 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08b6,0000027b,00000000 back_after=50s (kexec-dev: a development run, never a row)
board.sh x2 e45 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0870,00080250,00000000 back_after=66s (kexec-dev: a development run, never a row)
board.sh x2 e46 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a8,000001f4,00000000 back_after=50s (kexec-dev: a development run, never a row)
board.sh x2 e47 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0870,00160242,00000000 back_after=59s (kexec-dev: a development run, never a row)
board.sh x2 e48 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0864,00000252,00000000 back_after=59s (kexec-dev: a development run, never a row)
board.sh x2 e49 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0800,00000220,00000000 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e50 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08d0,00000288,00000000 back_after=55s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e35 | 0 | done | 0 | 78s | - | 0 | 828 | 828 | 0 | 0 | 0 | - |
| e36 | 0 | done | 0 | 85s | - | 0 | 924 | 924 | 0 | 0 | 0 | - |
| e37 | 0 | done | 0 | 85s | - | 0 | 966 | 966 | 0 | 0 | 0 | - |
| e38 | 0 | done | 0 | 89s | - | 0 | 992 | 992 | 0 | 0 | 0 | - |
| e39 | 0 | done | 0 | 80s | - | 0 | 932 | 932 | 0 | 0 | 0 | - |
| e40 | 0 | done | 0 | 164s | - | 0 | 630 | 630 | 0 | 0 | 0 | - |
| e41 | 0 | done | 0 | 80s | - | 0 | 944 | 944 | 0 | 0 | 0 | - |
| e42 | 0 | done | 0 | 55s | - | 0 | 352 | 352 | 0 | 0 | 0 | - |
| e43 | 0 | done | 0 | 76s | - | 0 | 802 | 801 | 1 | 0 | 0 | - |
| e44 | 0 | done | 0 | 50s | - | 0 | 635 | 635 | 0 | 0 | 0 | - |
| e45 | 0 | done | 0 | 66s | - | 0 | 600 | 592 | 8 | 0 | 0 | - |
| e46 | 0 | done | 0 | 50s | - | 0 | 500 | 500 | 0 | 0 | 0 | - |
| e47 | 0 | done | 0 | 59s | - | 0 | 600 | 578 | 22 | 0 | 0 | - |
| e48 | 0 | done | 0 | 59s | - | 0 | 594 | 594 | 0 | 0 | 0 | - |
| e49 | 0 | done | 0 | 55s | - | 0 | 544 | 544 | 0 | 0 | 0 | - |
| e50 | 0 | done | 0 | 55s | - | 0 | 648 | 648 | 0 | 0 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e35: none named
- e36: none named
- e37: none named
- e38: none named
- e39: none named
- e40: none named
- e41: none named
- e42: none named
- e43: none named
- e44: none named
- e45: none named
- e46: none named
- e47: none named
- e48: none named
- e49: none named
- e50: none named

The pass ran with `NAMES=0`, so the record names no case. `cases.tsv` names every case from its console
line: 31 Fail, 11,460 Pass, 0 without a result. The record words give the same counts per entry as the
9bc82915 X2 slice of these rows (`2026-11-imx8mp-gles3-9bc82915-rows35-51`).

- e43: `shaders.precision.int.highp_div_fragment` (no message);
- e45: 8 `shaders.random.all_features.fragment` cases (6, 10, 16, 17, 21, 42, 48, 72), "Failed to compile shader";
- e47: 22 `shaders.random.texture` cases, 12 fragment (1, 6, 29, 40, 64, 70, 75, 76, 78, 81, 139, 143) and
  10 vertex (1, 4, 6, 9, 18, 19, 23, 29, 34, 45), "Failed to compile shader".

## Console

Captured. The lease's console tool held the bridge's one connection, so `board.sh` was given
`X2_CONSOLE_LOG`, an empty file during the run (this is why the run's own verdict lines said
`resets=unread`). That tool's replies were kept as one continuous capture of UART2 (4,263,774 bytes,
from before the first jump to Linux's login prompt after the last entry, no gap: each kept reply began
at the offset the previous one ended, and its length matched its offset span). The byte the tool could
not show after each `resetting the SoC` is a `?` in the capture. After the last entry,
`tools/cts/x2-console-split.py` cut it at the 16 jump lines (`sysrq: Trigger a crash`) and rewrote each
run's `console.txt` (`selector N: ok` for all 16); the tally and the counts above are from that console.
The capture holds 16 jumps, so nothing else ran on the board during the session. On this console:

- every entry ends `deqp: summary: N cases begun, N with a result, 0 without` (828, 924, 966, 992, 932,
  630, 944, 352, 802, 635, 600, 500, 600, 594, 544 and 648), and its counts are the record's
  (`imx8mp-gles3-slice.py` checks every count against LPGPR1..3 before it writes `cases.tsv`);
- `tools/cts/imx8mp-console-scan.py` over the 16 consoles: `recoveries 0` on every row, no `NO FINISH`
  line, no `GC7000 stall dump` or `recover:` line;
- each entry was ended by the image's own SoC reset (`I: sample done (...): resetting the SoC`), not by
  WDOG1; U-Boot then printed `reset cause: watchdog`, which is how the image's reset reads on this
  board, and Linux came back to its login prompt after each.

The console files are not copied here, because they print addresses. `cases.tsv` holds every case's
status.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
