<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-5b091df8, row 27 (entry 26)

commit 5b091df8e18fefc73b3ef67908c65072511328c5

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-14, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-14-imx8mp-gles3-x2-5b091df8-rows27`, row 27 of `tools/cts/imx8mp-gles3-tree.txt` (entry 26, counted from 0 as the
selector does), one crash-route kexec, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261214-0019-es3-5b091df8-rows27-27-f541beb4`.

## What ran

Run 2026-12-14, from 00:19:15 to 00:29:33 UTC (the host's clock): row 27 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=26`, one call), one boot. Entry 26 is `shaders.builtin_functions.precision` `dot` .. `sin`
(696 mustpass cases). Plan #321 item c26, inside its 75-minute wall: the board call took 10 min 18 s.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-5b091df8` (bytes, sha256, file below `$IMX8MP_OUT`):

```
16844432 f541beb40351d0a8af37dd64226cb69a50624682d5dc84dd87f4b94f26bab83c x2/es3-5b091df8/zephyr/zephyr.bin
47691800 236872bc9e1ce44d60d58fc24fec66b08ecf6e9382035ca7a60664a7932e1732 x2/es3-5b091df8/zephyr/zephyr.elf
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
           FLASH:           0 B          0 B
             RAM:     234244 KB       256 MB     89.36%
```

`tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit 5b091df8e18fefc73b3ef67908c65072511328c5 --out $IMX8MP_OUT`: 13 `ok` lines, `preflight: all ok`.

The run, knob names only (values come from the environment; `$REC` is
`records/x2/<YYYYMMDD-HHMM>-es3-5b091df8-rows27-27-<image sha8>`):

```
TREE_ROWS=26 NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-5b091df8/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 \
  X2_CONSOLE_LOG=<file> timeout 3600 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
tools/cts/x2-console-split.py <one continuous capture of the console> $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
```

- The host `timeout 3600` was not needed: the entry ended by itself. In earlier campaigns this entry
  was where a lent task machine lost the board's ssh after the reset (before `X2_KEEP_KEY`). This time
  ssh came back by itself 411 s after the jump (`timeline=jump 0s, ping lost 9s, ping back 402s, ssh
  back 402s`), Linux's uptime was 21 s at the record read, and the console was only read, never typed into.
- `NAMES=0`: no name-page boots; every case's status comes from its console line (378 fails are above
  the 160 the pages can name).
- `X2_PING=ssh`: the lent task machine gets no ICMP answer from the board, so board.sh's wait used
  `tools/cts/x2-ping/`.
- `X2_KEEP_KEY=1`: the wrapper persisted the lease's key line for the session, board.sh found every live
  key persisted (`key_keep=... nothing kept`), and after the entry the wrapper put the persisted
  `authorized_keys` back ("is back as it was", sha256 checked). Nothing else on the board was written
  outside `/tmp/yakogl-kexec`, apart from board.sh's own lease file.
- The image and stage 1 were rebuilt on the task machine from a worktree of the campaign commit
  (`IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh gles3`, then
  `IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-build.sh es3-5b091df8 'dEQP-GLES3.info.*' --table
  tools/cts/imx8mp-gles3-tree.txt`). Its `zephyr.bin` (`f541beb4...`) differs from the `3eecc25a...` of the
  rows01-13, rows14-16 and rows17-26 slices of this commit only as the recipe says it can (section 1: the
  libraries and the image carry the absolute paths of the build directories); the size, the table conf and
  the stage-1 libraries are byte-identical.
- The loader and the record tool came from the tip's `driver/tools/kexec-zephyr`, compiled with clang
  (`--target=aarch64-linux-gnu`, the README's flags) and linked with the Zephyr SDK's
  `aarch64-zephyr-elf-ld.bfd -m aarch64elf`.

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27). The line of `board.sh x2 tally`, recomputed from the run's files after `x2-console-split.py` wrote its `console.txt`:

```
board.sh x2 e26 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0830,017a013e,00000000 back_after=411s (kexec-dev: a development run, never a row)
```

The run itself printed the same line with `resets=unread` in place of `resets=0` (its console file was
still empty then; see Console). Every other field is the same: `rc=0 verdict=done`, `record=594b0830,017a013e,00000000`,
`back_after=411s`.

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e26 | 0 | done | 0 | 411s | - | 0 | 696 | 318 | 378 | 0 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e26: none named

The pass ran with `NAMES=0`, so the record names no case. `cases.tsv` names every case of the entry from
its console line: 378 Fail, 318 Pass, 0 without a result (the same counts as entry 26 of the 05769bf2 X2
slice, `2026-11-imx8mp-gles3-x2-05769bf2-rows17-34`). 342 Fail lines are "Error in draw: glGetError()
returned GL_INVALID_OPERATION": 12 in each of exp, exp2, faceforward, floor, fract, inversesqrt, log, log2,
max, min, mix, mod, mul, normalize, pow, radians, reflect, refract, round, roundeven, sign and sin, 6 in
inverse, and 36 each in matrixcompmult and outerproduct. The other 36 are "Shader compilation failed": the
mat4, mat4x2 and mat4x3 cases of matrixcompmult and outerproduct in all six precision/stage groups.

## Console

Captured. The lease's console tool held the bridge's one connection, so `board.sh` was given
`X2_CONSOLE_LOG`, an empty file during the run (its meta.txt: "0 lines read"); this is why the run's own verdict
line said `resets=unread`. The tool's buffer was read afterwards from offset 0 as one continuous capture of
UART2: 262,144 bytes, from the Linux kernel's `sysrq: Trigger a crash` (the jump) through the image's run,
its `resetting the SoC`, U-Boot and Linux's boot up to the kernel's memory set-up. The last 26,647 bytes the
tool held (the rest of Linux's boot to `armadillo login:` and the wrapper's `persist_file`) were seen but are
not in the capture. One byte the tool could not show (after `resetting the SoC`, printed as U+FFFD) is a `?`.
`tools/cts/x2-console-split.py` wrote the run's `console.txt` from it (`selector 26: ok`), and
`board.sh x2 tally` recomputed the line from it as `... resets=0 ...` (record and back_after unchanged).
On this console:

- `deqp: selector 26`, one `deqp:` line for each of the 696 cases, then `deqp: done: 318 passed, 378 failed,
  0 not supported, 0 warnings, complete=1` and `deqp: summary: 696 cases begun, 696 with a result, 0 without`;
  the counts are the record's (`imx8mp-gles3-slice.py` checks them against LPGPR1..3);
- `tools/cts/imx8mp-console-scan.py`: `recoveries 0`, no `NO FINISH`; no `GC7000 stall dump` or `recover:`
  line;
- the entry ended with the image's own SoC reset (`I: sample done (-1): resetting the SoC`); U-Boot then
  printed `reset cause: watchdog`, which is how the image's reset reads on this board (WDOG1 did not expire:
  the run finished first), and Linux came back to its login prompt.

The console file is not copied here, because it prints addresses. `cases.tsv` holds every case's status.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of the
entry with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
