<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-622b54b4, rows 68-83 (entries 67-82)

commit 622b54b415788fb191783ee8fd29db6485bb0d72

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-29, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-29-x2-gles3-622b54b4-rows68-83`, rows 68-83 of `tools/cts/imx8mp-gles3-tree.txt` (entries 67-82, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261229-1426-es3-622b54b4-rows68-83-0523145c`.

## What ran

Run 2026-12-29, 14:26-14:43 UTC (the host's clock): rows 68-83 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=67-82`), one boot per entry.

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
(`check-deqp-images: the dEQP image recipes build what conformance needs`). Its `zephyr.bin` has the same sha256
as the image of the other 622b54b4 slices. The loader and the record tool (`X2_TOOLS`, outside the tree) came
from the commit's `driver/tools/kexec-zephyr`, compiled with clang (`--target=aarch64-linux-gnu -O2
-ffreestanding -fno-stack-protector`) and linked with the Zephyr SDK's `aarch64-zephyr-elf-ld.bfd -m aarch64elf
-static`. The scripts that ran the session are those of main's tip `b1f028f3d`.

The run, knob names only (values come from the environment; `$REC` is `records/x2/20261229-1426-es3-622b54b4-rows68-83-0523145c`),
one call per entry (`N` = 67 to 82, in order; the next call started only after the previous one ended with
wrapper rc 0 and `verdict=done`):

```
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-622b54b4/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 X2_TOOLS=<loader dir> \
  X2_CONSOLE_LOG=<empty file> timeout 1800 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
python3 -I tools/console_unescape.py --since 0 --json < <the console tool's serial_read replies> > <capture>
python3 -I tools/cts/x2-console-split.py <capture> $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC      # then --check: clean
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
python3 -I tools/cts/imx8mp-console-scan.py $REC/*/console.txt
IMX8MP_BOARD=x2 python3 -I tools/cts/imx8mp-gles3-slice.py --campaign --rows 68-83 ...
```

Entries 76 to 82 were each run into a record directory of their own (`$REC-part-eN`), because the wrapper tallies
the whole directory again after every entry; their run directories were then moved into `$REC` unchanged, before
the split and the one tally the lines below come from.

`NAMES=0`: no name-page boots, the console names every case. No entry was run twice. No entry hung, and none reset
the GPU or ended through the watchdog's expiry; none needed the host `timeout`. `X2_KEEP_KEY=1` put the persisted
`authorized_keys` back after every entry. Nothing was typed into the console; nothing on the board was written
outside the tmpfs `/tmp/yakogl-kexec` apart from that file and board.sh's own lease file.

Wall time per entry on the host (UTC; staging, jump, run, return, record read, tally):

| entry | start | end | wall |
|---|---|---|---|
| e67 | 14:26:43 | 14:29:08 | 145 s |
| e68 | 14:29:13 | 14:30:02 | 49 s |
| e69 | 14:30:09 | 14:30:58 | 49 s |
| e70 | 14:31:04 | 14:31:54 | 50 s |
| e71 | 14:31:57 | 14:32:53 | 56 s |
| e72 | 14:32:55 | 14:33:53 | 58 s |
| e73 | 14:33:55 | 14:35:04 | 69 s |
| e74 | 14:35:06 | 14:36:17 | 71 s |
| e75 | 14:36:20 | 14:37:24 | 64 s |
| e76 | 14:37:32 | 14:38:22 | 50 s |
| e77 | 14:38:25 | 14:39:18 | 53 s |
| e78 | 14:39:20 | 14:40:10 | 50 s |
| e79 | 14:40:12 | 14:41:07 | 55 s |
| e80 | 14:41:10 | 14:42:01 | 51 s |
| e81 | 14:42:04 | 14:42:55 | 51 s |
| e82 | 14:42:57 | 14:43:43 | 46 s |

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e67 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b088c,000000da,0000000c back_after=51s (kexec-dev: a development run, never a row)
board.sh x2 e68 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0914,55555555,00000055 back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e69 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000028,00000000 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e70 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000028,00000000 back_after=30s (kexec-dev: a development run, never a row)
board.sh x2 e71 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000028,00000000 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e72 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000024,00000004 back_after=31s (kexec-dev: a development run, never a row)
board.sh x2 e73 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000028,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e74 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000028,00000000 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e75 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000024,00000004 back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e76 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000028,00000000 back_after=31s (kexec-dev: a development run, never a row)
board.sh x2 e77 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000024,00000004 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e78 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000028,00000000 back_after=31s (kexec-dev: a development run, never a row)
board.sh x2 e79 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0810,00000028,00000000 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e80 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b091e,55555555,05555ff5 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e81 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0920,55555555,55555555 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e82 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0918,55555555,00005555 back_after=30s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e67 | 0 | done | 0 | 51s | - | 0 | 230 | 218 | 0 | 12 | 0 | - |
| e68 | 0 | done | 0 | 34s | - | 0 | 20 | 20 | 0 | 0 | 0 | 0 |
| e69 | 0 | done | 0 | 35s | - | 0 | 40 | 40 | 0 | 0 | 0 | - |
| e70 | 0 | done | 0 | 30s | - | 0 | 40 | 40 | 0 | 0 | 0 | - |
| e71 | 0 | done | 0 | 35s | - | 0 | 40 | 40 | 0 | 0 | 0 | - |
| e72 | 0 | done | 0 | 31s | - | 0 | 40 | 36 | 0 | 4 | 0 | - |
| e73 | 0 | done | 0 | 40s | - | 0 | 40 | 40 | 0 | 0 | 0 | - |
| e74 | 0 | done | 0 | 41s | - | 0 | 40 | 40 | 0 | 0 | 0 | - |
| e75 | 0 | done | 0 | 34s | - | 0 | 40 | 36 | 0 | 4 | 0 | - |
| e76 | 0 | done | 0 | 31s | - | 0 | 40 | 40 | 0 | 0 | 0 | - |
| e77 | 0 | done | 0 | 35s | - | 0 | 40 | 36 | 0 | 4 | 0 | - |
| e78 | 0 | done | 0 | 31s | - | 0 | 40 | 40 | 0 | 0 | 0 | - |
| e79 | 0 | done | 0 | 36s | - | 0 | 40 | 40 | 0 | 0 | 0 | - |
| e80 | 0 | done | 0 | 35s | - | 0 | 30 | 26 | 0 | 4 | 0 | 0 |
| e81 | 0 | done | 0 | 35s | - | 0 | 32 | 32 | 0 | 0 | 0 | 0 |
| e82 | 0 | done | 0 | 30s | - | 0 | 24 | 24 | 0 | 0 | 0 | 0 |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e67: none named
- e68: none named
- e69: none named
- e70: none named
- e71: none named
- e72: none named
- e73: none named
- e74: none named
- e75: none named
- e76: none named
- e77: none named
- e78: none named
- e79: none named
- e80: none named
- e81: none named
- e82: none named

## Console

Captured. The lease's console tool held the bridge's one connection, so `board.sh` was given an empty
`X2_CONSOLE_LOG` and printed `resets=unread` while it ran; the verdict lines above are `board.sh x2 tally`'s,
recomputed after the split with `resets=0`. The tool was only read; the capture is six `serial_read` replies (`max_bytes`
262144), after entries 67, 70, 73, 76, 79 and 82, each from the previous reply's `next_offset` (0, 108370, 242792,
383554, 523819, 664326; the last ended at 795375), joined by `tools/console_unescape.py` into one continuous
capture with no gap and none truncated. One byte the image prints as it resets the SoC is not UTF-8 and reads as
U+FFFD, so the capture is 2 bytes longer per entry than the tool's counts; it is in no line a tool reads.
`tools/cts/x2-console-split.py` cut it at its 16 jump lines (`sysrq: Trigger a crash`) and wrote each run's
`console.txt` (`selector N: ok` for every entry). The consoles are not copied into the slice (they print addresses).

- Every entry ends `deqp: summary: N cases begun, N with a result, 0 without`, with the record's counts
  (`imx8mp-gles3-slice.py` checked every count against LPGPR1..3 before it wrote `cases.tsv`).
- `tools/cts/imx8mp-console-scan.py` over the 16 consoles: `recoveries 0` on every row, no `NO FINISH` line; no
  `GC7000 stall dump` and no `recover:` line.
- Every entry was ended by the image's own SoC reset (`I: sample done (0): resetting the SoC`; U-Boot then prints
  `reset cause: watchdog`, which is how that reset reads on this board), and Linux came back to its login prompt.

No case failed. The cases that are not Pass are NotSupported, all by the extension's absence
("GL_EXT_texture_sRGB_R8 is not supported." or "GL_EXT_texture_sRGB_RG8 is not supported."):

- e67: `texture.filtering.cube.formats.{srgb_r8,srgb_rg8}_*`
- e72, e75, e77, e80: `texture.format.sized.{2d,2d_array,3d,cube}.{srgb_r8,srgb_rg8}_{npot,pot}`

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
