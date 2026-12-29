<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-622b54b4, rows 52, 54-58 (entries 51, 53-57)

commit 622b54b415788fb191783ee8fd29db6485bb0d72

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-29, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-29-x2-gles3-622b54b4-rows52p54-58`, rows 52, 54-58 of `tools/cts/imx8mp-gles3-tree.txt` (entries 51, 53-57, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261229-1632-es3-622b54b4-rows52p54-58-0523145c`.

## What ran

Run 2026-12-29, 16:32-16:41 UTC (the board's clock): rows 52, 54-58 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=51,53-57`), one boot per entry.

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

Plan #265 (issue #1262), item x2c3. The image was built on the task machine from a clean detached worktree of the
commit above: stage 1 from the dependency cache's VK-GL-CTS tree at its pin (`93bca01`, with its external sources)
given as `CTS`, `IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh gles3` (rc=0), then
`IMX8MP_BOARD=x2 tools/cts/imx8mp-deqp-build.sh --gles3 es3-622b54b4 'dEQP-GLES3.info.*' --table
tools/cts/imx8mp-gles3-tree.txt` (rc=0, `check-deqp-images: the dEQP image recipes build what conformance needs`).
Its `zephyr.bin` has the same sha256 as the image of the other 622b54b4 slices. The loader and the record tool
(`X2_TOOLS`, outside the tree) came from the commit's `driver/tools/kexec-zephyr`, compiled with clang
(`--target=aarch64-linux-gnu -O2 -ffreestanding -fno-stack-protector`) and linked with the Zephyr SDK's
`aarch64-zephyr-elf-ld.bfd -m aarch64elf -static`. The board scripts are those of main at `7b7326d67`.

The run, knob names only (values come from the environment; `$REC` is
`records/x2/20261229-1632-es3-622b54b4-rows52p54-58-0523145c`, gitignored), one call per entry (`N` = 51, 53, 54,
55, 56, 57, in order; the next call started only after the previous one ended with wrapper rc 0 and
`verdict=done`):

```
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-622b54b4/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 X2_TOOLS=<loader dir> \
  X2_CONSOLE_LOG=<empty file> timeout 580 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
python3 -I tools/console_unescape.py --since 0 --json < <the console tool's serial_read replies> > <capture>
python3 -I tools/cts/x2-console-split.py <capture> $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC      # then --check: 33 files clean
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
python3 -I tools/cts/imx8mp-console-scan.py $REC/*/console.txt
IMX8MP_BOARD=x2 python3 -I tools/cts/imx8mp-gles3-slice.py --campaign --rows 52,54-58 --lines <the tally's output> ...
```

`NAMES=0`: no name-page boots, the console names every case. Each entry was booted once. No entry hung, and none
reset the GPU, reached the watchdog or needed the host `timeout`. `X2_KEEP_KEY=1` put the persisted
`authorized_keys` back after every entry (sha256 unchanged). Nothing was typed into the console; nothing on the
board was written outside the tmpfs `/tmp/yakogl-kexec` apart from that file and board.sh's own lease file.

Wall time per entry on the host (from the call's start to its end: staging, jump, run, return, record read):
e51 3 min 3 s, e53 53 s, e54 57 s, e55 49 s, e56 1 min 7 s, e57 1 min 15 s.

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2 tally` after the console split (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e51 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0878,0000035c,00000000 back_after=105s (kexec-dev: a development run, never a row)
board.sh x2 e53 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08cc,00000086,00000000 back_after=33s (kexec-dev: a development run, never a row)
board.sh x2 e54 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08d8,00000000,0000008c back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e55 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08bc,00000000,0000007e back_after=32s (kexec-dev: a development run, never a row)
board.sh x2 e56 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0894,000000de,0000000c back_after=44s (kexec-dev: a development run, never a row)
board.sh x2 e57 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b087c,000000d2,0000000c back_after=55s (kexec-dev: a development run, never a row)
```

Each run's own line, printed before the split, read `resets=unread` (board.sh was given an empty
`X2_CONSOLE_LOG`); the tally counted the recoveries from the split `console.txt`. The rest of each line is the
same, word for word.

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e51 | 0 | done | 0 | 105s | - | 0 | 860 | 860 | 0 | 0 | 0 | - |
| e53 | 0 | done | 0 | 33s | - | 0 | 134 | 134 | 0 | 0 | 0 | - |
| e54 | 0 | done | 0 | 36s | - | 0 | 140 | 0 | 0 | 140 | 0 | - |
| e55 | 0 | done | 0 | 32s | - | 0 | 126 | 0 | 0 | 126 | 0 | - |
| e56 | 0 | done | 0 | 44s | - | 0 | 234 | 222 | 0 | 12 | 0 | - |
| e57 | 0 | done | 0 | 55s | - | 0 | 222 | 210 | 0 | 12 | 0 | - |

## Not-pass list

No case failed: each record's fail count is 0 and the consoles print no `deqp: Fail` line, so
`tally-results.tsv` names none. The cases that are not Pass are all NotSupported (`cases.tsv` lists each with its
message):

- e54, e55: every case, `texture.compressed.astc.*`: "ASTC not supported";
- e56: `texture.filtering.2d.formats.{srgb_r8,srgb_rg8}_*`: "GL_EXT_texture_sRGB_R8 is not supported" and
  "GL_EXT_texture_sRGB_RG8 is not supported" (es3fTextureFilteringTests.cpp:75 and :78);
- e57: `texture.filtering.2d_array.formats.{srgb_r8,srgb_rg8}_*`: the same two messages.

e51 and e53 are Pass throughout.

## Console

Captured. The lease's console tool held the bridge's one connection, so `board.sh` was given an empty
`X2_CONSOLE_LOG`, and the console was read through the tool in four `serial_read` replies (`max_bytes` 262144),
each starting at the previous reply's `next_offset` (0, 262144, 419634, 574223; the last ended at 790558), after
e51 (its first part), e53, e55 and e57. `tools/console_unescape.py --since 0 --json` joined them into one continuous capture of UART2,
from before the first jump to Linux's login prompt after the last entry, with no gap. (The byte the image prints as
it resets the SoC is not UTF-8 and the tool shows it as U+FFFD, so the last three replies unescaped to 4 bytes more
than their counts; it is in no line a tool reads.) `tools/cts/x2-console-split.py` cut the capture at the 6 jump
lines (`sysrq: Trigger a crash`) and wrote each run's `console.txt` (`selector N: ok` for every entry). The consoles
are not copied into the slice: they print addresses. On them:

- every entry ends `deqp: done: ... complete=1` and `deqp: summary: N cases begun, N with a result, 0 without`
  with the record's counts (`imx8mp-gles3-slice.py` checked every count against LPGPR1..3 before it wrote
  `cases.tsv`);
- `tools/cts/imx8mp-console-scan.py`: `recoveries 0` and a finish line on every row, no `NO FINISH` line; no
  `GC7000 stall dump` and no `recover:` line;
- each entry was ended by the image's own SoC reset (`I: sample done (0): resetting the SoC`; U-Boot then printed
  `reset cause: watchdog`, which is how that reset reads on this board), not by the watchdog expiring.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
