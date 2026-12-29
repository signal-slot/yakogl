<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-622b54b4, rows 38-45, 47, 49-51 (entries 37-44, 46, 48-50)

commit 622b54b415788fb191783ee8fd29db6485bb0d72

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-29, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-29-x2-gles3-622b54b4-rows38-45p47p49-51`, rows 38-45, 47, 49-51 of `tools/cts/imx8mp-gles3-tree.txt` (entries 37-44, 46, 48-50, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261229-2149-es3-622b54b4-rows38-45p47p49-51-0523145c`.

## What ran

Run 2026-12-29, 21:49-22:09 UTC (the host's clock): rows 38-45, 47, 49-51 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=37-44,46,48-50`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-622b54b4` (bytes, sha256, file below `$IMX8MP_OUT`):

```
17195984 0523145c5b5df7ebef9cc9ae48a19b9e76ecc582e79c1ab89aa3da1b56b26b7d x2/es3-622b54b4/zephyr/zephyr.bin
53016928 653fa7e7cb97df4e1d3939d95edffe26604510cc47ac32e1b3f4f9563aba6942 x2/es3-622b54b4/zephyr/zephyr.elf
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
sha256 as the image of the other 622b54b4 slices. The loader and the record tool (`X2_TOOLS`, outside the tree) came
from the commit's `driver/tools/kexec-zephyr`, compiled with clang (`--target=aarch64-linux-gnu -O2 -ffreestanding
-fno-stack-protector`) and linked with the Zephyr SDK's `aarch64-zephyr-elf-ld.bfd -m aarch64elf -static`. The
scripts that ran the session are those of main's tip `9b87f0e69`.

The run, knob names only (values come from the environment; `$REC` is the records directory above), one call per
entry (`N` = 37 to 44, 46, 48, 49, 50, in order; the next call started only after the previous one ended with wrapper
rc 0 and `verdict=done`):

```
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-622b54b4/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 X2_TOOLS=<loader dir> \
  X2_CONSOLE_LOG=<empty file> timeout 1800 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
python3 -I tools/console_unescape.py --since 0 --json < <the console tool's serial_read replies> > <capture>
python3 -I tools/cts/x2-console-split.py <capture> $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC      # then --check: clean
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
python3 -I tools/cts/imx8mp-console-scan.py $REC/*/console.txt
IMX8MP_BOARD=x2 python3 -I tools/cts/imx8mp-gles3-slice.py --campaign --rows 38-45,47,49-51 ...
```

`NAMES=0`: no name-page boots, the console names every case. No entry was run twice. No entry hung, and none reset
the GPU or ended through the watchdog's expiry; none needed the host `timeout`. `X2_KEEP_KEY=1` put the persisted
`authorized_keys` back after every entry. Nothing was typed into the console; nothing on the board was written
outside the tmpfs `/tmp/yakogl-kexec` apart from that file and board.sh's own lease file.

Wall time per entry on the host (UTC; staging, jump, run, return, record read, tally):

| entry | start | end | wall |
|---|---|---|---|
| e37 | 21:49:42 | 21:52:39 | 177 s |
| e38 | 21:52:43 | 21:54:30 | 107 s |
| e39 | 21:54:35 | 21:56:15 | 100 s |
| e40 | 21:56:23 | 21:57:49 | 86 s |
| e41 | 21:57:55 | 21:59:36 | 101 s |
| e42 | 21:59:39 | 22:00:50 | 71 s |
| e43 | 22:00:57 | 22:02:32 | 95 s |
| e44 | 22:02:33 | 22:03:45 | 72 s |
| e46 | 22:03:49 | 22:05:02 | 73 s |
| e48 | 22:05:02 | 22:06:21 | 79 s |
| e49 | 22:06:24 | 22:07:33 | 69 s |
| e50 | 22:07:33 | 22:08:49 | 76 s |

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e37 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b084c,000003c6,00000000 back_after=92s (kexec-dev: a development run, never a row)
board.sh x2 e38 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0880,000003e0,00000000 back_after=94s (kexec-dev: a development run, never a row)
board.sh x2 e39 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0808,000003a4,00000000 back_after=85s (kexec-dev: a development run, never a row)
board.sh x2 e40 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08ac,00000276,00000000 back_after=71s (kexec-dev: a development run, never a row)
board.sh x2 e41 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0820,000003b0,00000000 back_after=85s (kexec-dev: a development run, never a row)
board.sh x2 e42 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0880,00000160,00000000 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e43 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0804,00000322,00000000 back_after=80s (kexec-dev: a development run, never a row)
board.sh x2 e44 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08b6,0000027b,00000000 back_after=56s (kexec-dev: a development run, never a row)
board.sh x2 e46 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a8,000001f4,00000000 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e48 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0864,00000252,00000000 back_after=61s (kexec-dev: a development run, never a row)
board.sh x2 e49 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0800,00000220,00000000 back_after=50s (kexec-dev: a development run, never a row)
board.sh x2 e50 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08d0,00000288,00000000 back_after=59s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e37 | 0 | done | 0 | 92s | - | 0 | 966 | 966 | 0 | 0 | 0 | - |
| e38 | 0 | done | 0 | 94s | - | 0 | 992 | 992 | 0 | 0 | 0 | - |
| e39 | 0 | done | 0 | 85s | - | 0 | 932 | 932 | 0 | 0 | 0 | - |
| e40 | 0 | done | 0 | 71s | - | 0 | 630 | 630 | 0 | 0 | 0 | - |
| e41 | 0 | done | 0 | 85s | - | 0 | 944 | 944 | 0 | 0 | 0 | - |
| e42 | 0 | done | 0 | 55s | - | 0 | 352 | 352 | 0 | 0 | 0 | - |
| e43 | 0 | done | 0 | 80s | - | 0 | 802 | 802 | 0 | 0 | 0 | - |
| e44 | 0 | done | 0 | 56s | - | 0 | 635 | 635 | 0 | 0 | 0 | - |
| e46 | 0 | done | 0 | 55s | - | 0 | 500 | 500 | 0 | 0 | 0 | - |
| e48 | 0 | done | 0 | 61s | - | 0 | 594 | 594 | 0 | 0 | 0 | - |
| e49 | 0 | done | 0 | 50s | - | 0 | 544 | 544 | 0 | 0 | 0 | - |
| e50 | 0 | done | 0 | 59s | - | 0 | 648 | 648 | 0 | 0 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e37: none named
- e38: none named
- e39: none named
- e40: none named
- e41: none named
- e42: none named
- e43: none named
- e44: none named
- e46: none named
- e48: none named
- e49: none named
- e50: none named

## Console

Captured. The lease's console tool held the bridge's one connection, so `board.sh` was given an empty
`X2_CONSOLE_LOG` and printed `resets=unread` while it ran; the verdict lines above are `board.sh x2 tally`'s,
recomputed after the split with `resets=0`. The tool was only read; the capture is 14 `serial_read` replies, each
from the previous reply's `next_offset`, from 0 (before the first jump) to 3223447 (after Linux's login prompt
behind the last entry), joined by `tools/console_unescape.py` into one continuous capture with no gap and none
truncated. One byte the image prints as it resets the SoC is not UTF-8 and reads as U+FFFD, so the capture is 2 bytes
longer per entry than the tool's counts; it is in no line a tool reads. `tools/cts/x2-console-split.py` cut it at its
12 jump lines (`sysrq: Trigger a crash`) and wrote each run's `console.txt` (`selector N: ok` for every entry). The
consoles are not copied into the slice (they print addresses).

- Every entry ends `deqp: summary: N cases begun, N with a result, 0 without`, with the record's counts
  (`imx8mp-gles3-slice.py` checked every count against LPGPR1..3 before it wrote `cases.tsv`).
- `tools/cts/imx8mp-console-scan.py` over the 12 consoles: `recoveries 0` on every row, no `NO FINISH` line; no
  `GC7000 stall dump` and no `recover:` line.
- Every entry was ended by the image's own SoC reset (`I: sample done (0): resetting the SoC`; U-Boot then prints
  `reset cause: watchdog`, which is how that reset reads on this board), and Linux came back to its login prompt.

Every case is Pass. `shaders.precision.int.highp_div_fragment` (e43), a Fail of the 5b091df8 campaign (cause
`gc-idiv-float-quotient`), is among them: the fix, b6bbee76, is in this commit.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
