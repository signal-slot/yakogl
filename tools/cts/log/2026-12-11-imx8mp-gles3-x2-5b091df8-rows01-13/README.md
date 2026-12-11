<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-5b091df8, rows 1-13 (entries 0-12)

commit 5b091df8e18fefc73b3ef67908c65072511328c5

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-11, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-11-imx8mp-gles3-x2-5b091df8-rows01-13`, rows 1-13 of `tools/cts/imx8mp-gles3-tree.txt` (entries 0-12, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261211-1555-es3-5b091df8-rows01-13-3eecc25a`.

## What ran

Run 2026-12-11, 15:55-16:10 UTC (the board's clock): rows 1-13 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=0-12`), one boot per entry.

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
`records/x2/<YYYYMMDD-HHMM>-es3-5b091df8-rows01-13-<image sha8>`):

```
TREE_ROWS=0-12 NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-5b091df8/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 \
  X2_CONSOLE_LOG=<file> tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
tools/cts/x2-console-split.py <one continuous capture of the console> $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
```

- `NAMES=0`: no name-page boots; every case's status comes from its console line.
- `X2_PING=ssh`: the lent task machine gets no ICMP answer from the board, so board.sh's
  wait used `tools/cts/x2-ping/` (the board answers when its sshd does).
- `X2_KEEP_KEY=1`: the wrapper persisted the lease's ssh key for the session (one live key line)
  and put the persisted `authorized_keys` back afterwards, sha256 checked ("is back as it was").
  Nothing else on the board was written outside `/tmp/yakogl-kexec`, apart from board.sh's own
  lease file.
- The image and stage 1 were built on the task machine from a worktree of the campaign commit
  (`IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh gles3`, then
  `IMX8MP_BOARD=x2 tools/cts/imx8mp-deqp-build.sh --gles3 es3-5b091df8 'dEQP-GLES3.info.*' --table
  tools/cts/imx8mp-gles3-tree.txt`). The image is the same size as the earlier build of this commit
  (16,844,432 bytes), but its sha256 differs. Build paths are compiled into the image (recipe
  section 1), and this build's worktree path was not that build's; the difference was not
  checked further.
- The loader and the record tool came from the tip's `driver/tools/kexec-zephyr`, compiled with
  clang (`--target=aarch64-linux-gnu`, the README's flags) and linked with the Zephyr SDK's
  `aarch64-zephyr-elf-ld.bfd -m aarch64elf` (no lld on the machine).

Wall time per entry on the host (from `=== eNN` to `=== eNN rc=`, staging, jump, run,
return and record read):

| entry | start | end | wall |
|---|---|---|---|
| e00 | 15:55:08 | 15:56:52 | 1 min 44 s (includes the session's first lock and key setup) |
| e01 | 15:56:55 | 15:57:58 | 1 min 03 s |
| e02 | 15:58:01 | 15:59:33 | 1 min 32 s |
| e03 | 15:59:39 | 16:00:42 | 1 min 03 s |
| e04 | 16:00:47 | 16:01:50 | 1 min 03 s |
| e05 | 16:01:56 | 16:02:55 | 0 min 59 s |
| e06 | 16:03:01 | 16:04:09 | 1 min 08 s |
| e07 | 16:04:14 | 16:04:57 | 0 min 43 s |
| e08 | 16:05:03 | 16:06:00 | 0 min 57 s |
| e09 | 16:06:04 | 16:07:14 | 1 min 10 s |
| e10 | 16:07:19 | 16:08:17 | 0 min 58 s |
| e11 | 16:08:21 | 16:09:08 | 0 min 47 s |
| e12 | 16:09:13 | 16:10:15 | 1 min 02 s |

The 13 entries took 15 min 07 s; no entry hung, and none reset the GPU or reached the watchdog.

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e00 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0814,0000012a,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e01 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b082e,000002b7,00000000 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e02 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b087a,001802c5,00000000 back_after=85s (kexec-dev: a development run, never a row)
board.sh x2 e03 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08e0,0007013d,0000004c back_after=56s (kexec-dev: a development run, never a row)
board.sh x2 e04 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08cc,00220100,00000064 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e05 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08de,002000c1,0000002e back_after=51s (kexec-dev: a development run, never a row)
board.sh x2 e06 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08ce,0047011f,00000021 back_after=60s (kexec-dev: a development run, never a row)
board.sh x2 e07 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b089a,000000ed,00000000 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e08 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08dc,0025015e,0000000b back_after=49s (kexec-dev: a development run, never a row)
board.sh x2 e09 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08e0,004c0103,00000041 back_after=62s (kexec-dev: a development run, never a row)
board.sh x2 e10 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0848,000001c4,00000000 back_after=51s (kexec-dev: a development run, never a row)
board.sh x2 e11 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b08b4,000000fa,00000000 back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 e12 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0848,000001c4,00000000 back_after=55s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e0 | 0 | done | absent | 40s | - | 0 | 298 | 298 | 0 | 0 | 0 | - |
| e1 | 0 | done | absent | 55s | - | 0 | 695 | 695 | 0 | 0 | 0 | - |
| e2 | 0 | done | absent | 85s | - | 0 | 733 | 709 | 24 | 0 | 0 | - |
| e3 | 0 | done | absent | 56s | - | 0 | 400 | 317 | 7 | 76 | 0 | - |
| e4 | 0 | done | absent | 55s | - | 0 | 390 | 256 | 34 | 100 | 0 | - |
| e5 | 0 | done | absent | 51s | - | 0 | 271 | 193 | 32 | 46 | 0 | - |
| e6 | 0 | done | absent | 60s | - | 0 | 391 | 287 | 71 | 33 | 0 | - |
| e7 | 0 | done | absent | 35s | - | 0 | 237 | 237 | 0 | 0 | 0 | - |
| e8 | 0 | done | absent | 49s | - | 0 | 398 | 350 | 37 | 11 | 0 | - |
| e9 | 0 | done | absent | 62s | - | 0 | 400 | 259 | 76 | 65 | 0 | - |
| e10 | 0 | done | absent | 51s | - | 0 | 452 | 452 | 0 | 0 | 0 | - |
| e11 | 0 | done | absent | 39s | - | 0 | 250 | 250 | 0 | 0 | 0 | - |
| e12 | 0 | done | absent | 55s | - | 0 | 452 | 452 | 0 | 0 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e0: none named
- e1: none named
- e2: none named
- e3: none named
- e4: none named
- e5: none named
- e6: none named
- e7: none named
- e8: none named
- e9: none named
- e10: none named
- e11: none named
- e12: none named

None is named here because the run used `NAMES=0`, so there were no name pages. The record holds
only the counts. The 281 failing cases are named in `cases.tsv`, from each entry's console, and the
slice tool checked them against the record's counts.

## Console

Captured. The lease's console tool held the bridge's one connection, so `board.sh` read
`X2_CONSOLE_LOG`. That tool's replies were kept as one continuous capture of UART2 (2,183,131 bytes,
the session's whole console, no gap, with replies that overlapped compared byte for byte). After the
last entry, `tools/cts/x2-console-split.py` cut it at the 13 jump lines (`sysrq: Trigger a crash`) and
rewrote each run's `console.txt`; each segment's `deqp: selector N` matched its run. The tally and
the verdict lines above are from that complete console. The capture holds 13 jumps, so
nothing else ran on the board during the session. On this console:

- every entry ends `deqp: summary: N cases begun, N with a result, 0 without`, and its counts are
  the record's (`imx8mp-gles3-slice.py` checks every count and failing name against LPGPR1..3
  before it writes `cases.tsv`);
- `tools/cts/imx8mp-console-scan.py` over the 13 consoles: `recoveries 0` on every row, no
  `NO FINISH` line;
- each entry was ended by the image's own SoC reset, not by WDOG1 (`resets=absent`).

The console files are not copied here, because they print addresses. `cases.tsv` holds every case's
status and the failure messages, scrubbed.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
