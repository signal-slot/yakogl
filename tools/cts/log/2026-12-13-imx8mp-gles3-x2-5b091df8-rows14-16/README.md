<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-5b091df8, rows 14-16 (entries 13-15)

commit 5b091df8e18fefc73b3ef67908c65072511328c5

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-28, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-13-imx8mp-gles3-x2-5b091df8-rows14-16`, rows 14-16 of `tools/cts/imx8mp-gles3-tree.txt` (entries 13-15, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2". The slice keeps its name (the date of its first run, 2026-12-13); this run of
2026-12-28 replaces that run's records, which ran before `board.sh x2` counted recoveries from the console
(their lines read `resets=absent`).

Records (gitignored): `records/x2/20261228-1653-es3-5b091df8-rows14-16-3eecc25a`.

## What ran

Run 2026-12-28, 16:53-16:59 UTC (the host's clock): rows 14-16 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=13`, `14`, `15`, one call each), one boot per entry.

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

The image and stage 1 were built on a fresh task machine: stage 1 from the VK-GL-CTS clone at the pin (`93bca01`)
in the machine's dependency cache (`IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh gles3`), the
image in a worktree of the campaign commit (`IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-build.sh
es3-5b091df8 'dEQP-GLES3.info.*' --table tools/cts/imx8mp-gles3-tree.txt`). Its `zephyr.bin` and table have the
same sha256 (`3eecc25a...`, `5b7a6123...`) as the image of every other 5b091df8 slice; only `zephyr.elf` differs
(its debug paths). The loader and the record tool came from the tip's `driver/tools/kexec-zephyr`, compiled with
clang (`--target=aarch64-linux-gnu`, the README's flags) and linked with the Zephyr SDK's
`aarch64-zephyr-elf-ld.bfd -m aarch64elf`.

The run, knob names only (values come from the environment; `$REC` is
`records/x2/<YYYYMMDD-HHMM>-es3-5b091df8-rows14-16-<image sha8>`), one call per entry (`N` = 13, 14, 15, each
started after the previous one ended with wrapper rc 0 and `verdict=done`):

```
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-5b091df8/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 X2_TOOLS=<loader dir> \
  X2_CONSOLE_LOG=<empty file> timeout 1800 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
python3 -I tools/console_unescape.py --since 0 --json < <the console tool's serial_read replies> > <capture>
tools/cts/x2-console-split.py <capture> $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC      # then --check: 18 files clean
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
tools/cts/slices.py cases <this directory> --mustpass tools/cts/gles3-mustpass.txt
```

- Each call ran under a host `timeout` of 1800 s; none needed it.
- `NAMES=0`: no name-page boots; every case's status comes from its console line.
- `X2_PING=ssh`: the lent task machine gets no ICMP answer from the board, so board.sh's wait used
  `tools/cts/x2-ping/` (the board answers when its sshd does).
- `X2_KEEP_KEY=1`: `board.sh` printed "every live key is persisted already; nothing to keep" for each entry.
  ssh came back by itself after every reset; the console was only read, never typed into. Nothing on the board
  was written outside the tmpfs `/tmp/yakogl-kexec`, apart from `board.sh`'s own lease file.

Wall time per entry on the host (from the call's start to its end: staging, jump, run, return and record read):

| entry | start | end | wall |
|---|---|---|---|
| e13 | 16:53:23 | 16:55:21 | 1 min 58 s (includes the session's first lock) |
| e14 | 16:55:44 | 16:57:02 | 1 min 18 s |
| e15 | 16:57:21 | 16:59:22 | 2 min 1 s |

The three calls took 5 min 59 s together. No entry hung, and none reset the GPU or reached the watchdog.

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2 tally` after the console split (`back_after` is the jump to ssh; `DEV` and
"never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e13 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0844,000001c2,00000000 back_after=58s (kexec-dev: a development run, never a row)
board.sh x2 e14 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08b4,000000fa,00000000 back_after=43s (kexec-dev: a development run, never a row)
board.sh x2 e15 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0886,000001e3,00000000 back_after=100s (kexec-dev: a development run, never a row)
```

Each run's own line, printed before the split, read `resets=unread` (board.sh read the empty `X2_CONSOLE_LOG`);
the tally recomputed it from the split `console.txt`, which covers each run from the jump through GPU bring-up
to the image's reset. The record words are the same, word for word, as those of the 2026-12-13 run of these
entries.

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e13 | 0 | done | 0 | 58s | - | 0 | 450 | 450 | 0 | 0 | 0 | - |
| e14 | 0 | done | 0 | 43s | - | 0 | 250 | 250 | 0 | 0 | 0 | - |
| e15 | 0 | done | 0 | 100s | - | 0 | 483 | 483 | 0 | 0 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e13: none named
- e14: none named
- e15: none named

No case of these entries failed: each record's fail count is 0, and the consoles print no
`deqp: Fail` line. `cases.tsv` lists all 1,183 cases as Pass.

## Console

Captured. The lease's console tool held the bridge's one connection, so `board.sh` was given an empty
`X2_CONSOLE_LOG`, and the console was read through the tool after each entry: three `serial_read` replies
(`max_bytes` 262144), each starting at the previous reply's `next_offset` (0, 205610, 333748; the last ended at
535544), joined by `tools/console_unescape.py --since 0 --json` into one continuous capture of UART2 with no gap.
The tool shows one byte the image prints as it resets the SoC (not UTF-8) as U+FFFD, so each reply unescaped to
2 bytes more than its count; that byte is in no line a tool reads. `tools/cts/x2-console-split.py` cut the
capture at the 3 jump lines (`sysrq: Trigger a crash`) and wrote each run's `console.txt`; each segment's
`deqp: selector N` matched its run. The capture holds 3 jumps, so nothing else ran on the board during the
session. On this console:

- every entry ends `deqp: done: N passed, 0 failed, 0 not supported, 0 warnings, complete=1` and
  `deqp: summary: N cases begun, N with a result, 0 without` (450, 250 and 483), the record's counts;
- `tools/cts/imx8mp-console-scan.py` over the 3 consoles: `recoveries 0` and a finish line on every row, no
  `NO FINISH` line; no `GC7000 stall dump` and no `recover:` line;
- each entry was ended by the image's own SoC reset (`I: sample done (0): resetting the SoC`), not by WDOG1
  expiring, and Linux came back to its login prompt after each.

`e13.console.txt`, `e14.console.txt` and `e15.console.txt` are each entry's console from the crash jump to the
image's own reset line, after `imx8mp-gles3-redact.py --fix`, with the non-printing bytes removed; Linux's boot
before and after is left out. The time stamps are those of the split (one stamp for the whole capture), not
the board's.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console (`slices.py cases` from the three
`eNN.console.txt`; the counts agree with each record), and NoResult for a mustpass case without such a line
(none here). `tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no
count table named `results.tsv`); it and `rows.md` are byte for byte those of the 2026-12-13 run.
`e13.meta.txt` ... `e15.meta.txt` are the runs' `meta.txt` (copied by `imx8mp-gles3-slice.py`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
