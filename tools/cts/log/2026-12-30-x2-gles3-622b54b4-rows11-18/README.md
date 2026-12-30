<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-622b54b4, rows 11-18 (entries 10-17)

commit 622b54b415788fb191783ee8fd29db6485bb0d72

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-30, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-30-x2-gles3-622b54b4-rows11-18`, rows 11-18 of `tools/cts/imx8mp-gles3-tree.txt` (entries 10-17, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261230-0647-es3-622b54b4-rows11-18-0523145c`.

## What ran

Run 2026-12-30, 06:47-06:58 UTC (the host's clock): rows 11-18 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=10-17`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-622b54b4` (bytes, sha256, file below `$IMX8MP_OUT`):

```
17195984 0523145c5b5df7ebef9cc9ae48a19b9e76ecc582e79c1ab89aa3da1b56b26b7d x2/es3-622b54b4/zephyr/zephyr.bin
53017424 42eca755fe104a79002ac1a8e6e93eabf685da4dc785756e750fc458381e8049 x2/es3-622b54b4/zephyr/zephyr.elf
38164 5b7a612379058051e8be1d1983829e7c13254e817289282fe6e38f99bbedb82f x2/es3-622b54b4.table.conf
132944 2fff51840518bd589eb2eaa700bacc120b365448b2ac0ada7bcdccf2bf5bb2e8 deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a
12732236 7b842c954d403450601f75fe245b47581233cc870a778598800065b41a0885cc deqp-stage1-gles3/build/modules/gles3/functional/libdeqp-gles3-functional.a
# CONFIG_DEQP_REPORT_ES2 is not set
# CONFIG_YAKOGL_REPORT_ES2 is not set
CONFIG_BOARD="armadillo_x2"
CONFIG_GC_BOARD_WDOG_SELF_ARM=y
Memory region         Used Size  Region Size  %age Used
           FLASH:           0 B          0 B
             RAM:     203620 KB       256 MB     77.67%
```

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit 622b54b415788fb191783ee8fd29db6485bb0d72 --out $IMX8MP_OUT`: 13 `ok` lines, `preflight: all ok`.

Plan #623 (issue #24), item x2-rows11-18: the `fragment_ops` rows, which the plan's X2 dEQP-GLES3 campaign at this
commit had left out. The image was built on the task machine from a clean detached worktree of the commit above: stage 1
from the dependency cache's VK-GL-CTS tree at its pin (`93bca01`, with its external sources) given as `CTS`,
`IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh gles3` (rc=0), then `IMX8MP_BOARD=x2
tools/cts/imx8mp-deqp-build.sh --gles3 es3-622b54b4 'dEQP-GLES3.info.*' --table tools/cts/imx8mp-gles3-tree.txt`
(rc=0). Its `zephyr.bin` has the same sha256 as the image of the other 622b54b4 slices. The loader and the record tool
(`X2_TOOLS`, outside the tree) came from the commit's `driver/tools/kexec-zephyr`, compiled with clang
(`--target=aarch64-linux-gnu -O2 -ffreestanding -fno-stack-protector`) and linked with the Zephyr SDK's
`aarch64-zephyr-elf-ld.bfd -m aarch64elf -static`. The scripts that ran the session are those of main at `56d56a839`.

The run, knob names only (values come from the environment; `$REC` is
`records/x2/20261230-0647-es3-622b54b4-rows11-18-0523145c`, gitignored), one call per entry (`N` = 10 to 17, in
order; the next call started only after the previous one ended with wrapper rc 0 and `verdict=done`):

```
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-622b54b4/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 X2_TOOLS=<loader dir> \
  X2_CONSOLE_LOG=<empty file> timeout 1800 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
python3 -I tools/console_unescape.py --since 0 --json < <the console tool's serial_read replies> > <capture>
python3 -I tools/cts/x2-console-split.py <capture> $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC      # then --check: clean
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
python3 -I tools/cts/imx8mp-console-scan.py $REC/*/console.txt
python3 -I tools/cts/imx8mp-gles3-slice.py --campaign --rows 11-18 ...
```

`NAMES=0`: no name-page boots, the console names every case. No entry was run twice. No entry hung, and none reset the
GPU or ended through the watchdog's expiry; none needed the host `timeout`. `X2_KEEP_KEY=1` put the persisted
`authorized_keys` back after every entry (sha256 checked). Nothing was typed into the console.

Wall time per entry on the host (UTC; staging, jump, run, return, record read, tally):

| entry | start | end | wall |
|---|---|---|---|
| e10 | 06:47:52 | 06:48:55 | 63 s |
| e11 | 06:49:02 | 06:49:53 | 51 s |
| e12 | 06:49:53 | 06:51:00 | 67 s |
| e13 | 06:51:00 | 06:52:11 | 71 s |
| e14 | 06:52:11 | 06:53:10 | 59 s |
| e15 | 06:53:10 | 06:55:00 | 110 s |
| e16 | 06:55:00 | 06:56:39 | 99 s |
| e17 | 06:56:39 | 06:58:03 | 84 s |

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e10 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0848,000001c4,00000000 back_after=52s (kexec-dev: a development run, never a row)
board.sh x2 e11 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08b4,000000fa,00000000 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e12 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0848,000001c4,00000000 back_after=56s (kexec-dev: a development run, never a row)
board.sh x2 e13 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0844,000001c2,00000000 back_after=59s (kexec-dev: a development run, never a row)
board.sh x2 e14 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08b4,000000fa,00000000 back_after=47s (kexec-dev: a development run, never a row)
board.sh x2 e15 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0886,000001e3,00000000 back_after=95s (kexec-dev: a development run, never a row)
board.sh x2 e16 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0862,000001d1,00000000 back_after=86s (kexec-dev: a development run, never a row)
board.sh x2 e17 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08ac,00000176,00000000 back_after=71s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e10 | 0 | done | 0 | 52s | - | 0 | 452 | 452 | 0 | 0 | 0 | - |
| e11 | 0 | done | 0 | 41s | - | 0 | 250 | 250 | 0 | 0 | 0 | - |
| e12 | 0 | done | 0 | 56s | - | 0 | 452 | 452 | 0 | 0 | 0 | - |
| e13 | 0 | done | 0 | 59s | - | 0 | 450 | 450 | 0 | 0 | 0 | - |
| e14 | 0 | done | 0 | 47s | - | 0 | 250 | 250 | 0 | 0 | 0 | - |
| e15 | 0 | done | 0 | 95s | - | 0 | 483 | 483 | 0 | 0 | 0 | - |
| e16 | 0 | done | 0 | 86s | - | 0 | 465 | 465 | 0 | 0 | 0 | - |
| e17 | 0 | done | 0 | 71s | - | 0 | 374 | 374 | 0 | 0 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e10: none named
- e11: none named
- e12: none named
- e13: none named
- e14: none named
- e15: none named
- e16: none named
- e17: none named

## Console

Captured. The lease's console tool held the bridge's one connection, so `board.sh` was given an empty
`X2_CONSOLE_LOG` and printed `resets=unread` while it ran; the verdict lines above are `board.sh x2 tally`'s,
recomputed after the split with `resets=0` and otherwise the same. The tool was only read; the capture is eight
`serial_read` replies (`max_bytes` 262144) from offsets 0, 216265, 478409, 553805, 815949, 887338, 1089237 and
1268428, each the previous reply's `next_offset` (the last ended at 1404271), joined by `tools/console_unescape.py`
with no gap and none truncated. One byte the image prints as it resets the SoC is not UTF-8 and reads as U+FFFD, so the
capture is 2 bytes longer per entry than the tool's counts; it is in no line a tool reads.
`tools/cts/x2-console-split.py` cut it at its jump lines (`sysrq: Trigger a crash`) and wrote each run's `console.txt`
(`selector N: ok` for every entry). The consoles are not copied into the slice (they print addresses).

- Every entry ends `deqp: summary: N cases begun, N with a result, 0 without`, with the record's counts
  (`imx8mp-gles3-slice.py` checked every count against LPGPR1..3 before it wrote `cases.tsv`).
- `tools/cts/imx8mp-console-scan.py` over the consoles: `recoveries 0` on every row, no `NO FINISH` line; no
  `GC7000 stall dump` and no `recover:` line.
- Every entry was ended by the image's own SoC reset (`I: sample done (0): resetting the SoC`; U-Boot then prints
  `reset cause: watchdog`, which is how that reset reads on this board), and Linux came back.

Every case passed: none failed, and none is NotSupported or a warning.

The filter of e17 also selects six cases that `tools/cts/gles3-mustpass.txt` does not name, all Pass:
`fragment_ops.interaction.basic_shader.` 4, 20, 27, 44, 78 and 84. `cases.tsv` lists them with the others.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
