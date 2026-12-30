<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-622b54b4, rows 92-106 (entries 91-105)

commit 622b54b415788fb191783ee8fd29db6485bb0d72

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-29, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-29-x2-gles3-622b54b4-rows92-106`, rows 92-106 of `tools/cts/imx8mp-gles3-tree.txt` (entries 91-105, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261229-2019-es3-622b54b4-rows92-106-0523145c`.

## What ran

Run 2026-12-29, 20:19-20:36 UTC (the host's clock): rows 92-106 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=91-105`), one boot per entry.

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
`IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh gles3`, then `IMX8MP_BOARD=x2
tools/cts/imx8mp-deqp-build.sh --gles3 es3-622b54b4 'dEQP-GLES3.info.*' --table tools/cts/imx8mp-gles3-tree.txt`
(`check-deqp-images: the dEQP image recipes build what conformance needs`). Its `zephyr.bin` has the same sha256
as the image of the other 622b54b4 slices. The loader and the record tool (`X2_TOOLS`, outside the tree) came
from the commit's `driver/tools/kexec-zephyr`, compiled with clang (`--target=aarch64-linux-gnu -O2
-ffreestanding -fno-stack-protector`) and linked with the Zephyr SDK's `aarch64-zephyr-elf-ld.bfd -m aarch64elf
-static`. The scripts that ran the session are those of main's tip `18dd941b8`.

The run, knob names only (values come from the environment; `$REC` is
`records/x2/20261229-2019-es3-622b54b4-rows92-106-0523145c`), one call per entry (`N` = 91 to 105, in order; the
next call started only after the previous one ended with wrapper rc 0 and `verdict=done`):

```
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-622b54b4/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 X2_TOOLS=<loader dir> \
  X2_CONSOLE_LOG=<empty file> timeout 1800 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
python3 -I tools/console_unescape.py --since 0 --json < <the console tool's serial_read replies> > <capture>
python3 -I tools/cts/x2-console-split.py <capture> $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC      # then --check: clean
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
python3 -I tools/cts/imx8mp-console-scan.py $REC/*/console.txt
IMX8MP_BOARD=x2 python3 -I tools/cts/imx8mp-gles3-slice.py --campaign --rows 92-106 ...
```

`NAMES=0`: no name-page boots, the console names every case. No entry was run twice. No entry hung, none reset the
GPU, none ended through the watchdog's expiry and none needed the host `timeout`. Nothing was typed into the
console.

Wall time per entry on the host (UTC; staging, jump, run, return, record read, tally):

| entry | start | end | wall |
|---|---|---|---|
| e91 | 20:19:20 | 20:21:02 | 102 s |
| e92 | 20:21:06 | 20:21:49 | 43 s |
| e93 | 20:21:57 | 20:22:50 | 53 s |
| e94 | 20:22:54 | 20:23:48 | 54 s |
| e95 | 20:23:52 | 20:24:46 | 54 s |
| e96 | 20:24:50 | 20:25:46 | 56 s |
| e97 | 20:25:52 | 20:26:44 | 52 s |
| e98 | 20:26:47 | 20:27:44 | 57 s |
| e99 | 20:27:47 | 20:28:43 | 56 s |
| e100 | 20:28:46 | 20:29:42 | 56 s |
| e101 | 20:29:46 | 20:30:49 | 63 s |
| e102 | 20:30:51 | 20:31:49 | 58 s |
| e103 | 20:31:54 | 20:32:51 | 57 s |
| e104 | 20:32:54 | 20:33:54 | 60 s |
| e105 | 20:33:57 | 20:36:24 | 147 s |

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e91 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0918,55555555,00005555 back_after=42s (kexec-dev: a development run, never a row)
board.sh x2 e92 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0918,55555555,00005555 back_after=30s (kexec-dev: a development run, never a row)
board.sh x2 e93 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0920,55555555,55555555 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e94 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08ac,00000076,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e95 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0884,00000062,00000000 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e96 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e6,00000093,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e97 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0840,0004003c,00000000 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e98 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08c6,0004007f,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e99 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08bc,0000007e,00000000 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e100 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08c0,00000080,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e101 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0826,000200b1,00000000 back_after=45s (kexec-dev: a development run, never a row)
board.sh x2 e102 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08be,0002007d,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e103 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08b8,0000007c,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e104 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08ca,00000085,00000000 back_after=42s (kexec-dev: a development run, never a row)
board.sh x2 e105 rc=4 verdict=done_stopped boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08dc,0000008d,00010000 back_after=128s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e91 | 0 | done | 0 | 42s | - | 0 | 24 | 24 | 0 | 0 | 0 | 0 |
| e92 | 0 | done | 0 | 30s | - | 0 | 24 | 24 | 0 | 0 | 0 | 0 |
| e93 | 0 | done | 0 | 41s | - | 0 | 32 | 32 | 0 | 0 | 0 | 0 |
| e94 | 0 | done | 0 | 40s | - | 0 | 118 | 118 | 0 | 0 | 0 | - |
| e95 | 0 | done | 0 | 41s | - | 0 | 98 | 98 | 0 | 0 | 0 | - |
| e96 | 0 | done | 0 | 40s | - | 0 | 147 | 147 | 0 | 0 | 0 | - |
| e97 | 0 | done | 0 | 37s | - | 0 | 64 | 60 | 4 | 0 | 0 | - |
| e98 | 0 | done | 0 | 40s | - | 0 | 131 | 127 | 4 | 0 | 0 | - |
| e99 | 0 | done | 0 | 37s | - | 0 | 126 | 126 | 0 | 0 | 0 | - |
| e100 | 0 | done | 0 | 40s | - | 0 | 128 | 128 | 0 | 0 | 0 | - |
| e101 | 0 | done | 0 | 45s | - | 0 | 179 | 177 | 2 | 0 | 0 | - |
| e102 | 0 | done | 0 | 40s | - | 0 | 127 | 125 | 2 | 0 | 0 | - |
| e103 | 0 | done | 0 | 40s | - | 0 | 124 | 124 | 0 | 0 | 0 | - |
| e104 | 0 | done | 0 | 42s | - | 0 | 133 | 133 | 0 | 0 | 0 | - |
| e105 | 4 | done_stopped | 0 | 128s | - | 0 | 142 | 141 | 0 | 0 | 1 | - |

## Not-pass list

The console names the cases (`NAMES=0`), so `tally-results.tsv` holds counts and no names; `cases.tsv` has every
case with its message.

- e97: `texture.specification.{teximage2d_depth,teximage2d_depth_pbo}.{depth_component32f,depth32f_stencil8}`
  Fail, "Image comparison failed".
- e98: `texture.specification.{teximage3d_depth,teximage3d_depth_pbo}.{depth_component32f,depth32f_stencil8}_2d_array`
  Fail, "Image comparison failed".
- e101: `texture.specification.texsubimage2d_depth.{depth_component32f,depth32f_stencil8}` Fail, "Image comparison
  failed".
- e102: `texture.specification.texsubimage3d_depth.{depth_component32f,depth32f_stencil8}_2d_array` Fail, "Image
  comparison failed".
- e105: `texture.units.all_units.only_cube.1` ResourceError, "Draw: glGetError() returned GL_OUT_OF_MEMORY at
  es3fTextureUnitTests.cpp:1184". dEQP stopped the entry there ("Test run was ABORTED!", `complete=0`), so
  `texture.units.all_units.only_cube.2` to `.9` and the mustpass cases of `texture.vertex.2d.{filtering,wrap}`
  never began: NoResult.

The twelve Fail cases are the float depth uploads (32F) only; the 16-bit and 24-bit depth cases beside them pass.
They pass in the slice `2026-12-18-imx8mp-gles3-x2-5b091df8-rows89-102`. The cause was not traced here.

In e105 the driver printed, before the error:

```
E: pool: 4199679 bytes at align 64 does not fit (130902784 of 133824512 used)
I: vivante: no GPU memory for a 4195584-byte tiled copy
I: yakogl/vivante: draw refused (-1); 1 refused since init
```

At 5b091df8 (`2026-12-18-imx8mp-gles3-x2-5b091df8-rows103-115`) the entry stopped at `only_cube.4`, in the upload
of its cube map; here it stopped at `only_cube.1`, in the draw. The entry was not run again.

## Console

Captured. The lease's console tool held the bridge's one connection, so `board.sh` was given an empty
`X2_CONSOLE_LOG` and printed `resets=unread` while it ran; the verdict lines above are `board.sh x2 tally`'s,
recomputed after the split with `resets=0`. For e105 the run printed `rc=0 verdict=done`, because the record alone
does not say that dEQP stopped; with the console the tally gives `rc=4 verdict=done_stopped`. The tool was only
read; the capture is five `serial_read` replies from offsets 0, 196128, 458272, 720416 and 853416 (the last ended at
986624), joined by `tools/console_unescape.py` into one continuous capture with no gap and none truncated. One byte
the image prints as it resets the SoC is not UTF-8 and reads as U+FFFD, so the capture is 2 bytes longer per entry
than the tool's counts; it is in no line a tool reads. `tools/cts/x2-console-split.py` cut it at its 15 jump lines
(`sysrq: Trigger a crash`) and wrote each run's `console.txt` (`selector N: ok` for every entry). The consoles are
not copied into the slice (they print addresses).

- Every entry ends `deqp: summary: N cases begun, N with a result, 0 without`, with the record's counts
  (`imx8mp-gles3-slice.py` checked every count against LPGPR1..3 before it wrote `cases.tsv`).
- `tools/cts/imx8mp-console-scan.py` over the 15 consoles: `recoveries 0` on every row, no `NO FINISH` line; no
  `GC7000 stall dump` and no `recover:` line.
- Every entry was ended by the image's own SoC reset (`I: sample done`; U-Boot then prints `reset cause:
  watchdog`, which is how that reset reads on this board), and Linux came back to its login prompt.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
The eight lines `texture.units.all_units.only_cube.2` to `.9` were added by hand: they are not mustpass cases, so
the writer leaves them out, but the entry selects them (dEQP's group has ten cases) and they never began.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`; it fails on e105, which is
`done_stopped`, not a clean `done`.
