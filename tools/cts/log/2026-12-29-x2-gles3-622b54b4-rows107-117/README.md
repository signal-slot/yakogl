<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-622b54b4, rows 107-117 (entries 106-116)

commit 622b54b415788fb191783ee8fd29db6485bb0d72

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-29, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-29-x2-gles3-622b54b4-rows107-117`, rows 107-117 of `tools/cts/imx8mp-gles3-tree.txt` (entries 106-116, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261229-2225-es3-622b54b4-rows107-117-0523145c`.

## What ran

Run 2026-12-29, 22:26-22:38 UTC (the host's clock): rows 107-117 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=106-116`), one boot per entry.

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
sha256 as the image of the other 622b54b4 slices. The loader and the record tool (`X2_TOOLS`, outside the tree)
came from the commit's `driver/tools/kexec-zephyr`, compiled with clang (`--target=aarch64-linux-gnu -O2
-ffreestanding -fno-stack-protector`) and linked with the Zephyr SDK's `aarch64-zephyr-elf-ld.bfd -m aarch64elf
-static`. The scripts that ran the session are those of main's tip `7aaa2cd72`.

The run, knob names only (values come from the environment; `$REC` is `records/x2/20261229-2225-es3-622b54b4-rows107-117-0523145c`),
one call per entry (`N` = 106 to 116, in order; the next call started only after the previous one ended with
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
IMX8MP_BOARD=x2 python3 -I tools/cts/imx8mp-gles3-slice.py --campaign --rows 107-117 ...
```

Entries 113 to 116 were each run into a record directory of their own (`$REC-part-eN`), because the wrapper
tallies the whole directory again after every entry; their run directories were then moved into `$REC`
unchanged, before the split and the one tally the lines below come from.

`NAMES=0`: no name-page boots, the console names every case. No entry was run twice. No entry hung, and none reset
the GPU or ended through the watchdog's expiry; none needed the host `timeout`. `X2_KEEP_KEY=1` put the persisted
`authorized_keys` back after every entry. Nothing was typed into the console; nothing on the board was written
outside the tmpfs `/tmp/yakogl-kexec` apart from that file and board.sh's own lease file.

Wall time per entry on the host (UTC; staging, jump, run, return, record read, tally):

| entry | start | end | wall |
|---|---|---|---|
| e106 | 22:26:07 | 22:28:59 | 172 s |
| e107 | 22:29:04 | 22:29:53 | 49 s |
| e108 | 22:29:55 | 22:30:43 | 48 s |
| e109 | 22:30:45 | 22:31:35 | 50 s |
| e110 | 22:31:38 | 22:32:28 | 50 s |
| e111 | 22:32:32 | 22:33:24 | 52 s |
| e112 | 22:33:27 | 22:34:23 | 56 s |
| e113 | 22:34:28 | 22:35:13 | 45 s |
| e114 | 22:35:17 | 22:36:24 | 67 s |
| e115 | 22:36:28 | 22:37:31 | 63 s |
| e116 | 22:37:31 | 22:38:36 | 65 s |

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e106 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08f2,00000099,00000000 back_after=103s (kexec-dev: a development run, never a row)
board.sh x2 e107 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000000,00000090 back_after=38s (kexec-dev: a development run, never a row)
board.sh x2 e108 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000000,00000090 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e109 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000000,00000090 back_after=38s (kexec-dev: a development run, never a row)
board.sh x2 e110 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000000,00000090 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e111 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000000,00000090 back_after=38s (kexec-dev: a development run, never a row)
board.sh x2 e112 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000000,00000090 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e113 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000000,00000090 back_after=33s (kexec-dev: a development run, never a row)
board.sh x2 e114 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000090,00000000 back_after=56s (kexec-dev: a development run, never a row)
board.sh x2 e115 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000090,00000000 back_after=52s (kexec-dev: a development run, never a row)
board.sh x2 e116 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000090,00000000 back_after=53s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e106 | 0 | done | 0 | 103s | - | 0 | 153 | 153 | 0 | 0 | 0 | - |
| e107 | 0 | done | 0 | 38s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e108 | 0 | done | 0 | 37s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e109 | 0 | done | 0 | 38s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e110 | 0 | done | 0 | 37s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e111 | 0 | done | 0 | 38s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e112 | 0 | done | 0 | 40s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e113 | 0 | done | 0 | 33s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e114 | 0 | done | 0 | 56s | - | 0 | 144 | 144 | 0 | 0 | 0 | - |
| e115 | 0 | done | 0 | 52s | - | 0 | 144 | 144 | 0 | 0 | 0 | - |
| e116 | 0 | done | 0 | 53s | - | 0 | 144 | 144 | 0 | 0 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e106: none named
- e107: none named
- e108: none named
- e109: none named
- e110: none named
- e111: none named
- e112: none named
- e113: none named
- e114: none named
- e115: none named
- e116: none named

## Console

Captured. The lease's console tool held the bridge's one connection, so `board.sh` was given an empty
`X2_CONSOLE_LOG` and printed `resets=unread` while it ran; the verdict lines above are `board.sh x2 tally`'s,
recomputed after the split with `resets=0`. The tool was only read; the capture is eleven `serial_read` replies
(`max_bytes` 262144), one after each entry, each from the previous reply's `next_offset` (0, 80780, 164068,
247098, 330635, 413485, 496438, 579391, 662129, 738533, 815530; the last ended at 894124), joined by
`tools/console_unescape.py` into one continuous capture with no gap and none truncated. One byte the image prints
as it resets the SoC is not UTF-8 and reads as U+FFFD, so the capture is 2 bytes longer per entry than the tool's
counts; it is in no line a tool reads. `tools/cts/x2-console-split.py` cut it at its 11 jump lines (`sysrq: Trigger
a crash`) and wrote each run's `console.txt` (`selector N: ok` for every entry). The consoles are not copied into
the slice (they print addresses).

- Every entry ends `deqp: summary: N cases begun, N with a result, 0 without`, with the record's counts
  (`imx8mp-gles3-slice.py` checked every count against LPGPR1..3 before it wrote `cases.tsv`).
- `tools/cts/imx8mp-console-scan.py` over the 11 consoles: `recoveries 0` on every row, no `NO FINISH` line; no
  `GC7000 stall dump` and no `recover:` line.
- Every entry was ended by the image's own SoC reset (`I: sample done (0): resetting the SoC`; U-Boot then prints
  `reset cause: watchdog`, which is how that reset reads on this board), and Linux came back to its login prompt.

No case failed. The cases that are not Pass are NotSupported, all by the extension's absence ("ASTC not supported"):

- e107 to e113: every `texture.wrap.astc_*` case (family gc-astc-wrap-absent)

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
