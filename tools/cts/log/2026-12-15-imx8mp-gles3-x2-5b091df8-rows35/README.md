<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-5b091df8, rows 35 (entry 34)

commit 5b091df8e18fefc73b3ef67908c65072511328c5

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-15, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-15-imx8mp-gles3-x2-5b091df8-rows35`, rows 35 of `tools/cts/imx8mp-gles3-tree.txt` (entry 34, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261215-0001-es3-5b091df8-rows35-35-3eecc25a`.

## What ran

Run 2026-12-15, from 00:01:20 to 00:04:26 UTC (the host's clock): row 35 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=34`, one call), one boot. Entry 34 is `shaders.matrix.mul` and `shaders.matrix.mul_assign`. Plan #321
item c27 (entries 27-34): entries 27-33 are the slice `2026-12-14-imx8mp-gles3-x2-5b091df8-rows28-34`; this entry's
first run in that session (2026-12-14) ended `not_back` (the lease's ssh key was refused after the reset, no
record read; that slice's README quotes its line), so it was run again here once ssh worked, and is its own
slice because the records of entries 27-33 were not kept on the machine of this run.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-5b091df8` (bytes, sha256, file below `$IMX8MP_OUT`):

```
16844432 3eecc25ab79af4e99d12fcb068ab1c2fca9e19d3b8eccc8f52c23ade79f8b93b x2/es3-5b091df8/zephyr/zephyr.bin
47691312 9f25e6ae0d8d512cc52a0a4c860257662d7d9a8bfc6f0aebac154fc50b99613e x2/es3-5b091df8/zephyr/zephyr.elf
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
`records/x2/<YYYYMMDD-HHMM>-es3-5b091df8-rows35-35-<image sha8>`):

```
TREE_ROWS=34 NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-5b091df8/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 \
  X2_CONSOLE_LOG=<file> timeout 3600 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
tools/cts/x2-console-split.py <one continuous capture of the console> $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
```

- Wall time on the host (from `=== e34` to `=== e34 rc=`: staging, jump, run, return and record read):
  3 min 6 s. The host `timeout 3600` was not needed.
- `NAMES=0`: no name-page boots; every case's status comes from its console line.
- `X2_PING=ssh`: the lent task machine gets no ICMP answer from the board, so board.sh's wait used
  `tools/cts/x2-ping/`.
- `X2_KEEP_KEY=1`: the wrapper persisted the lease's one live key line for the entry, board.sh found it
  persisted ("nothing to keep"), and after the entry the wrapper put the persisted `authorized_keys` back
  ("is back as it was", sha256 checked). Nothing else on the board was written outside `/tmp/yakogl-kexec`,
  apart from board.sh's own lease file.
- The image and stage 1 were rebuilt on the task machine from a worktree of the campaign commit
  (`IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh gles3`, then
  `IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-build.sh es3-5b091df8 'dEQP-GLES3.info.*' --table
  tools/cts/imx8mp-gles3-tree.txt`). Its `zephyr.bin` has the same sha256 (`3eecc25a...`) as the image of the
  rows01-13 to rows28-34 slices of this commit; the table conf and the stage-1 libraries are byte-identical.
- The loader and the record tool came from the tip's `driver/tools/kexec-zephyr`, compiled with clang
  (`--target=aarch64-linux-gnu`, the README's flags) and linked with the Zephyr SDK's
  `aarch64-zephyr-elf-ld.bfd -m aarch64elf`.

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e34 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b087c,000003de,00000000 back_after=81s (kexec-dev: a development run, never a row)
```

This is the line of `board.sh x2 tally`, recomputed after `x2-console-split.py` wrote the run's `console.txt`.
The run itself printed the same line with `resets=unread` in place of `resets=0` (its `X2_CONSOLE_LOG` file
was empty while it ran; see Console); every other field is the same.

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e34 | 0 | done | 0 | 81s | - | 0 | 990 | 990 | 0 | 0 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e34: none named

The pass ran with `NAMES=0`, so the record names no case. `cases.tsv` names every case of the entry from its
console line: 990 Pass, 0 Fail, 0 without a result.

## Console

Captured. The lease's console tool held the bridge's one connection, so `board.sh` was given
`X2_CONSOLE_LOG`, a file that stayed empty while the entry ran. The tool's buffer was read afterwards from
offset 0 as one continuous capture of UART2 (331,945 bytes, no gap; each reply's length matched its offset
span), from the board's Linux before the jump through the image's run, its reset, U-Boot and Linux's boot to
`armadillo login:`. The byte the tool could not show after `resetting the SoC` (printed as U+FFFD) is a `?`.
`tools/cts/x2-console-split.py` wrote the run's `console.txt` from it (`selector 34: ok`). On this console:

- `deqp: selector 34`, one `deqp:` line for each of the 990 cases, then `deqp: done: 990 passed, 0 failed, 0
  not supported, 0 warnings, complete=1` and `deqp: summary: 990 cases begun, 990 with a result, 0 without`;
  the counts are the record's (`imx8mp-gles3-slice.py` checks them against LPGPR1..3);
- `tools/cts/imx8mp-console-scan.py`: `recoveries 0`, no `NO FINISH`; no `GC7000 stall dump` or `recover:`
  line;
- the entry ended with the image's own SoC reset (`I: sample done (0): resetting the SoC`); U-Boot then printed
  `reset cause: watchdog`, which is how the image's reset reads on this board (WDOG1 did not expire), and Linux
  came back to its login prompt. The console was only read, never typed into.

The console file is not copied here, because it prints addresses. `cases.tsv` holds every case's status.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
