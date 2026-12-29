<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-622b54b4, rows 1-2, 22-23, 31-37 (entries 0-1, 21-22, 30-36)

commit 622b54b415788fb191783ee8fd29db6485bb0d72

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-29, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-29-x2-gles3-622b54b4-rows01-02p22-23p31-37`, rows 1-2, 22-23, 31-37 of `tools/cts/imx8mp-gles3-tree.txt` (entries 0-1, 21-22, 30-36, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261229-2130-es3-622b54b4-rows01-37-0523145c`.

## What ran

Run 2026-12-29, 21:31-21:47 UTC (the host's clock): rows 1-2, 22-23, 31-37 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=0-1,21-22,30-36`), one boot per entry.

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

The image was built on the task machine from a clean detached worktree of the commit above: stage 1 from the
dependency cache's VK-GL-CTS tree at its pin (`93bca01`, with its external sources) given as `CTS`,
`IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh gles3` (rc=0), then `IMX8MP_BOARD=x2
tools/cts/imx8mp-deqp-build.sh --gles3 es3-622b54b4 'dEQP-GLES3.info.*' --table tools/cts/imx8mp-gles3-tree.txt`
(rc=0, `check-deqp-images: the dEQP image recipes build what conformance needs`). Its `zephyr.bin` has the same
sha256 as the image of the other 622b54b4 slices. The loader and the record tool (`X2_TOOLS`, outside the tree)
came from the commit's `driver/tools/kexec-zephyr`, compiled with clang (`--target=aarch64-linux-gnu -O2
-ffreestanding -fno-stack-protector`) and linked with the Zephyr SDK's `aarch64-zephyr-elf-ld.bfd -m aarch64elf
-static`. The scripts that ran the session are those of main at `249f3f792`.

The run, knob names only (values come from the environment; `$REC` is `records/x2/20261229-2130-es3-622b54b4-rows01-37-0523145c`),
one call per entry (`N` = 0, 1, 21, 22, 30 to 36, in order; the next call started only after the previous one ended
with wrapper rc 0 and `verdict=done`):

```
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-622b54b4/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 X2_TOOLS=<loader dir> \
  X2_CONSOLE_LOG=<empty file> timeout 1800 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
python3 -I tools/console_unescape.py --since 0 --json < <the console tool's serial_read replies> > <capture>
python3 -I tools/cts/x2-console-split.py <capture> $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC      # then --check: clean
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
python3 -I tools/cts/imx8mp-console-scan.py $REC/*/console.txt
IMX8MP_BOARD=x2 python3 -I tools/cts/imx8mp-gles3-slice.py --campaign --rows 1-2,22-23,31-37 ...
```

`NAMES=0`: no name-page boots, the console names every case. No entry was run twice. No entry hung, and none reset
the GPU or ended through the watchdog's expiry; none needed the host `timeout`. `X2_KEEP_KEY=1` put the persisted
`authorized_keys` back after every entry. Nothing was typed into the console.

Wall time per entry on the host (UTC; staging, jump, run, return, record read, tally):

| entry | start | end | wall |
|---|---|---|---|
| e0 | 21:31:15 | 21:32:33 | 78 s |
| e1 | 21:32:40 | 21:33:53 | 73 s |
| e21 | 21:34:00 | 21:34:47 | 47 s |
| e22 | 21:34:49 | 21:35:40 | 51 s |
| e30 | 21:35:43 | 21:37:11 | 88 s |
| e31 | 21:37:14 | 21:38:33 | 79 s |
| e32 | 21:38:38 | 21:40:15 | 97 s |
| e33 | 21:40:20 | 21:41:49 | 89 s |
| e34 | 21:41:53 | 21:43:26 | 93 s |
| e35 | 21:43:31 | 21:45:10 | 99 s |
| e36 | 21:45:16 | 21:46:56 | 100 s |

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e00 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0814,0000012a,00000000 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e01 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b082e,000002b7,00000000 back_after=60s (kexec-dev: a development run, never a row)
board.sh x2 e21 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b081a,0000002d,00000000 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e22 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0834,0000003a,00000000 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e30 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a8,000002f4,00000000 back_after=75s (kexec-dev: a development run, never a row)
board.sh x2 e31 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0808,00000324,00000000 back_after=67s (kexec-dev: a development run, never a row)
board.sh x2 e32 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b081c,0000042e,00000000 back_after=85s (kexec-dev: a development run, never a row)
board.sh x2 e33 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b085c,0000034e,00000000 back_after=76s (kexec-dev: a development run, never a row)
board.sh x2 e34 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b087c,000003de,00000000 back_after=79s (kexec-dev: a development run, never a row)
board.sh x2 e35 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0838,0000033c,00000000 back_after=85s (kexec-dev: a development run, never a row)
board.sh x2 e36 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08f8,0000039c,00000000 back_after=85s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e0 | 0 | done | 0 | 41s | - | 0 | 298 | 298 | 0 | 0 | 0 | - |
| e1 | 0 | done | 0 | 60s | - | 0 | 695 | 695 | 0 | 0 | 0 | - |
| e21 | 0 | done | 0 | 36s | - | 0 | 45 | 45 | 0 | 0 | 0 | - |
| e22 | 0 | done | 0 | 35s | - | 0 | 58 | 58 | 0 | 0 | 0 | - |
| e30 | 0 | done | 0 | 75s | - | 0 | 756 | 756 | 0 | 0 | 0 | - |
| e31 | 0 | done | 0 | 67s | - | 0 | 804 | 804 | 0 | 0 | 0 | - |
| e32 | 0 | done | 0 | 85s | - | 0 | 1070 | 1070 | 0 | 0 | 0 | - |
| e33 | 0 | done | 0 | 76s | - | 0 | 846 | 846 | 0 | 0 | 0 | - |
| e34 | 0 | done | 0 | 79s | - | 0 | 990 | 990 | 0 | 0 | 0 | - |
| e35 | 0 | done | 0 | 85s | - | 0 | 828 | 828 | 0 | 0 | 0 | - |
| e36 | 0 | done | 0 | 85s | - | 0 | 924 | 924 | 0 | 0 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e0: none named
- e1: none named
- e21: none named
- e22: none named
- e30: none named
- e31: none named
- e32: none named
- e33: none named
- e34: none named
- e35: none named
- e36: none named

## Console

Read through the leased console's tool during the session as one continuous capture, from before the first jump to
Linux's login prompt after the last entry, with no gap (each kept reply began at the offset the previous one ended,
which `console_unescape.py` checks). `x2-console-split.py` cut it at the jump lines and wrote each run's
`console.txt` (`selector N: ok` for every entry). The consoles are not copied into the slice: they print addresses.
The console tool held the bridge's one connection, so `board.sh` itself printed `resets=unread` during the session;
the verdict lines above are `board.sh x2 tally`'s, recomputed from the split consoles, with `resets=0`; every
other field is the one printed at the run.

Every entry ends `deqp: summary: N cases begun, N with a result, 0 without` with the record's counts
(`imx8mp-gles3-slice.py` checked every count against LPGPR1..3 before it wrote `cases.tsv`).
`tools/cts/imx8mp-console-scan.py` over the consoles: `recoveries 0` on every row, no `NO FINISH` line, no
`GC7000 stall dump` or `recover:` line. Each entry ended by the image's own SoC reset (`I: sample done (0):
resetting the SoC`), not by the watchdog expiring. No case failed.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
