<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-622b54b4, rows 59-67, 123-128, 130-133 (entries 58-66, 122-127, 129-132)

commit 622b54b415788fb191783ee8fd29db6485bb0d72

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2027-01-01, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2027-01-01-x2-gles3-622b54b4-rows59-67p123-128p130-133`, rows 59-67, 123-128, 130-133 of `tools/cts/imx8mp-gles3-tree.txt` (entries 58-66, 122-127, 129-132, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20270101-0456-es3-622b54b4-rows59-67p123-128p130-133-0523145c`.

## What ran

Run 2027-01-01, 04:56-05:21 UTC (the host's clock): rows 59-67, 123-128, 130-133 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=58-66,122-127,129-132`), one boot per entry.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-622b54b4` (bytes, sha256, file below `$IMX8MP_OUT`):

```
17195984 0523145c5b5df7ebef9cc9ae48a19b9e76ecc582e79c1ab89aa3da1b56b26b7d x2/es3-622b54b4/zephyr/zephyr.bin
53017776 bede0dcb14f5e5a0bad3aa97f16513d335c8178c55ed9a33885339ca5ce00cb2 x2/es3-622b54b4/zephyr/zephyr.elf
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
`IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh gles3`, then `IMX8MP_BOARD=x2
tools/cts/imx8mp-deqp-build.sh --gles3 es3-622b54b4 'dEQP-GLES3.info.*' --table tools/cts/imx8mp-gles3-tree.txt`
(rc=0). Its `zephyr.bin` has the same sha256 as the image of the other 622b54b4 slices. The loader and the record tool
(`X2_TOOLS`, outside the tree) came from the commit's `driver/tools/kexec-zephyr`, compiled with clang
(`--target=aarch64-linux-gnu -O2 -ffreestanding -fno-stack-protector`) and linked with the Zephyr SDK's
`aarch64-zephyr-elf-ld.bfd -m aarch64elf -static`. The scripts that ran the session are those of main at `2f012008a`.

The run, knob names only (values come from the environment; `$REC` is the records directory above), one call per
entry (`N` = 58 to 66, 122 to 127 and 129 to 132, in order; the next call started only after the previous one ended with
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
python3 -I tools/cts/imx8mp-gles3-slice.py --campaign --rows 59-67,123-128,130-133 ...
```

`NAMES=0`: no name-page boots, the console names every case. No entry was run twice. No entry hung, and none reset the
GPU or ended through the watchdog's expiry; none needed the host `timeout`. Nothing was typed into the console.

Wall time per entry on the host (UTC; staging, jump, run, return, record read, tally):

| entry | start | end | wall |
|---|---|---|---|
| e58 | 04:56:31 | 04:57:24 | 53 s |
| e59 | 04:57:27 | 04:58:25 | 58 s |
| e60 | 04:58:33 | 04:59:29 | 56 s |
| e61 | 04:59:37 | 05:00:34 | 57 s |
| e62 | 05:00:36 | 05:01:34 | 58 s |
| e63 | 05:01:38 | 05:02:33 | 55 s |
| e64 | 05:02:35 | 05:03:25 | 50 s |
| e65 | 05:03:28 | 05:04:27 | 59 s |
| e66 | 05:04:30 | 05:05:26 | 56 s |
| e122 | 05:05:29 | 05:06:45 | 76 s |
| e123 | 05:06:49 | 05:08:14 | 85 s |
| e124 | 05:08:18 | 05:09:36 | 78 s |
| e125 | 05:09:40 | 05:10:51 | 71 s |
| e126 | 05:10:54 | 05:12:10 | 76 s |
| e127 | 05:12:13 | 05:14:25 | 132 s |
| e129 | 05:14:29 | 05:15:52 | 83 s |
| e130 | 05:15:55 | 05:17:26 | 91 s |
| e131 | 05:17:29 | 05:19:52 | 143 s |
| e132 | 05:19:56 | 05:21:20 | 84 s |

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e58 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e59 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00000048,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e60 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e61 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e62 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=42s (kexec-dev: a development run, never a row)
board.sh x2 e63 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e64 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,fffff555,0000000f back_after=31s (kexec-dev: a development run, never a row)
board.sh x2 e65 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e66 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b090c,00555555,00000000 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e122 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0820,000001b0,00000000 back_after=53s (kexec-dev: a development run, never a row)
board.sh x2 e123 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b084a,00000145,00000000 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e124 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0854,0000024a,00000000 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e125 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0896,0000016b,00000000 back_after=46s (kexec-dev: a development run, never a row)
board.sh x2 e126 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08f6,0000019b,00000000 back_after=51s (kexec-dev: a development run, never a row)
board.sh x2 e127 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a0,000000f0,00000000 back_after=95s (kexec-dev: a development run, never a row)
board.sh x2 e129 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a6,00000273,00000000 back_after=57s (kexec-dev: a development run, never a row)
board.sh x2 e130 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08f6,0000031b,00000000 back_after=61s (kexec-dev: a development run, never a row)
board.sh x2 e131 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08da,0000030d,00000000 back_after=117s (kexec-dev: a development run, never a row)
board.sh x2 e132 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a0,000000f0,00000000 back_after=61s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e58 | 0 | done | 0 | 36s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e59 | 0 | done | 0 | 40s | - | 0 | 72 | 72 | 0 | 0 | 0 | - |
| e60 | 0 | done | 0 | 36s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e61 | 0 | done | 0 | 40s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e62 | 0 | done | 0 | 42s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e63 | 0 | done | 0 | 40s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e64 | 0 | done | 0 | 31s | - | 0 | 18 | 6 | 0 | 12 | 0 | 0 |
| e65 | 0 | done | 0 | 35s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e66 | 0 | done | 0 | 35s | - | 0 | 12 | 12 | 0 | 0 | 0 | 0 |
| e122 | 0 | done | 0 | 53s | - | 0 | 432 | 432 | 0 | 0 | 0 | - |
| e123 | 0 | done | 0 | 55s | - | 0 | 325 | 325 | 0 | 0 | 0 | - |
| e124 | 0 | done | 0 | 55s | - | 0 | 586 | 586 | 0 | 0 | 0 | - |
| e125 | 0 | done | 0 | 46s | - | 0 | 363 | 363 | 0 | 0 | 0 | - |
| e126 | 0 | done | 0 | 51s | - | 0 | 411 | 411 | 0 | 0 | 0 | - |
| e127 | 0 | done | 0 | 95s | - | 0 | 240 | 240 | 0 | 0 | 0 | - |
| e129 | 0 | done | 0 | 57s | - | 0 | 627 | 627 | 0 | 0 | 0 | - |
| e130 | 0 | done | 0 | 61s | - | 0 | 795 | 795 | 0 | 0 | 0 | - |
| e131 | 0 | done | 0 | 117s | - | 0 | 781 | 781 | 0 | 0 | 0 | - |
| e132 | 0 | done | 0 | 61s | - | 0 | 240 | 240 | 0 | 0 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e58: none named
- e59: none named
- e60: none named
- e61: none named
- e62: none named
- e63: none named
- e64: none named
- e65: none named
- e66: none named
- e122: none named
- e123: none named
- e124: none named
- e125: none named
- e126: none named
- e127: none named
- e129: none named
- e130: none named
- e131: none named
- e132: none named

## Console

Captured. The lease's console tool held the bridge's one connection, so `board.sh` was given an empty
`X2_CONSOLE_LOG` and printed `resets=unread` while it ran; the verdict lines above are `board.sh x2 tally`'s,
recomputed after the split with `resets=0` and otherwise the same. The tool was only read; the capture is ten
`serial_read` replies (`max_bytes` 262144) from offsets 0, 100133, 264062, 526206, 788350, 1009512, 1271656, 1533800,
1795944 and 2058088, each the previous reply's `next_offset` (the last ended at 2269738), joined by
`tools/console_unescape.py` with no gap and none truncated. One byte the image prints as it resets the SoC is not UTF-8
and reads as U+FFFD, so the capture is 2 bytes longer per entry than the tool's counts; it is in no line a tool reads.
`tools/cts/x2-console-split.py` cut it at its jump lines (`sysrq: Trigger a crash`) and wrote each run's `console.txt`
(`selector N: ok` for every entry). The consoles are not copied into the slice (they print addresses).

- Every entry ends `deqp: summary: N cases begun, N with a result, 0 without`, with the record's counts
  (`imx8mp-gles3-slice.py` checked every count against LPGPR1..3 before it wrote `cases.tsv`).
- `tools/cts/imx8mp-console-scan.py` over the consoles: `recoveries 0` on every row, no `NO FINISH` line; no
  `GC7000 stall dump` and no `recover:` line.
- Every entry was ended by the image's own SoC reset (`I: sample done (0): resetting the SoC`; U-Boot then prints
  `reset cause: watchdog`, which is how that reset reads on this board), and Linux came back.

No case failed. The cases that are not Pass are NotSupported, all in e64 and all by an absent extension (family
gc-srgb-r8-rg8-ext-absent):

- `texture.filtering.3d.formats.srgb_r8_*`: "GL_EXT_texture_sRGB_R8 is not supported."
- `texture.filtering.3d.formats.srgb_rg8_*`: "GL_EXT_texture_sRGB_RG8 is not supported."

The filters of e59, e62, e66 and e123 also select cases that `tools/cts/gles3-mustpass.txt` does not name, all Pass:
`texture.filtering.3d.combinations.linear_nearest_*` and `nearest_linear_*` (all but `clamp_clamp_clamp` of each),
`texture.filtering.3d.formats.rgba16f_linear_mipmap_linear`, the four mipmapped `texture.filtering.3d.sizes.63x63x63_*`
cases, `ubo.random.all_per_block_buffers.35` and `ubo.random.nested_structs_arrays.9`. `cases.tsv` lists them with the
others.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
