<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-5b091df8, rows 14-16 (entries 13-15)

commit 5b091df8e18fefc73b3ef67908c65072511328c5

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-13, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-13-imx8mp-gles3-x2-5b091df8-rows14-16`, rows 14-16 of `tools/cts/imx8mp-gles3-tree.txt` (entries 13-15, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261213-0609-es3-5b091df8-rows14-16-3eecc25a`.

## What ran

Run 2026-12-13, 06:09-06:16 UTC (the board's clock): rows 14-16 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=13`, `14`, `15`, one call each), one boot per entry.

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
`records/x2/<YYYYMMDD-HHMM>-es3-5b091df8-rows14-16-<image sha8>`), one call per entry (`N` = 13, 14, 15):

```
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-5b091df8/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 \
  X2_CONSOLE_LOG=<file> timeout 3600 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
tools/cts/x2-console-split.py <one continuous capture of the console> $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
```

- Plan #321 item c13, from the campaign commit above. These entries gave no result in the 9bc82915
  campaign; each ran under a host `timeout 3600` and inside the session's 60-minute wall. None needed it.
- `NAMES=0`: no name-page boots; every case's status comes from its console line.
- `X2_PING=ssh`: the lent task machine gets no ICMP answer from the board, so board.sh's
  wait used `tools/cts/x2-ping/` (the board answers when its sshd does).
- `X2_KEEP_KEY=1`: the wrapper persisted the lease's ssh key for the session (one live key line)
  and after each entry put the persisted `authorized_keys` back, sha256 checked ("is back as it was").
  ssh came back by itself after every reset; the console was only read, never typed into.
  Nothing else on the board was written outside `/tmp/yakogl-kexec`, apart from board.sh's own
  lease file.
- The image and stage 1 were built on the task machine from a worktree of the campaign commit
  (`IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh gles3`, then
  `IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-build.sh es3-5b091df8 'dEQP-GLES3.info.*' --table
  tools/cts/imx8mp-gles3-tree.txt`). Its `zephyr.bin` has the same sha256 (`3eecc25a...`) as the image of
  the rows01-13 slice of this commit.
- The loader and the record tool came from the tip's `driver/tools/kexec-zephyr`, compiled with
  clang (`--target=aarch64-linux-gnu`, the README's flags) and linked with the Zephyr SDK's
  `aarch64-zephyr-elf-ld.bfd -m aarch64elf` (no lld on the machine).

Wall time per entry on the host (from `=== eNN` to `=== eNN rc=`, staging, jump, run,
return and record read):

| entry | start | end | wall |
|---|---|---|---|
| e13 | 06:09:56 | 06:12:33 | 2 min 37 s (includes the session's first lock and key setup) |
| e14 | 06:13:10 | 06:14:08 | 0 min 58 s |
| e15 | 06:14:22 | 06:16:15 | 1 min 53 s |

The three calls took 6 min 28 s together (from 06:09:54 to 06:16:22, with the wrapper's key restore after each).
No entry hung, and none reset the GPU or reached the watchdog.

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e13 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0844,000001c2,00000000 back_after=58s (kexec-dev: a development run, never a row)
board.sh x2 e14 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08b4,000000fa,00000000 back_after=44s (kexec-dev: a development run, never a row)
board.sh x2 e15 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0886,000001e3,00000000 back_after=96s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e13 | 0 | done | absent | 58s | - | 0 | 450 | 450 | 0 | 0 | 0 | - |
| e14 | 0 | done | absent | 44s | - | 0 | 250 | 250 | 0 | 0 | 0 | - |
| e15 | 0 | done | absent | 96s | - | 0 | 483 | 483 | 0 | 0 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e13: none named
- e14: none named
- e15: none named

No case of these entries failed: each record's fail count is 0, and the consoles print no
`deqp: Fail` line. `cases.tsv` lists all 1,183 cases as Pass.

## Console

Captured. The lease's console tool held the bridge's one connection, so `board.sh` read
`X2_CONSOLE_LOG`. That tool's replies were kept as one continuous capture of UART2 (535,233 bytes,
the session's whole console, no gap, with replies that overlapped compared byte for byte). After the
last entry, `tools/cts/x2-console-split.py` cut it at the 3 jump lines (`sysrq: Trigger a crash`) and
rewrote each run's `console.txt`; each segment's `deqp: selector N` matched its run. The tally and
the verdict lines above are from that complete console. The capture holds 3 jumps, so
nothing else ran on the board during the session. On this console:

- every entry ends `deqp: summary: N cases begun, N with a result, 0 without` (450, 250 and 483), and its
  counts are the record's (`imx8mp-gles3-slice.py` checks every count against LPGPR1..3 before it writes
  `cases.tsv`);
- `tools/cts/imx8mp-console-scan.py` over the 3 consoles: `recoveries 0` on every row, no
  `NO FINISH` line;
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
