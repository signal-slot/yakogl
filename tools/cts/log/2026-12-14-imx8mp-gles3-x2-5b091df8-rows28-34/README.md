<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-5b091df8, rows 28-34 (entries 27-33)

commit 5b091df8e18fefc73b3ef67908c65072511328c5

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-14, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-14-imx8mp-gles3-x2-5b091df8-rows28-34`, rows 28-34 of `tools/cts/imx8mp-gles3-tree.txt` (entries 27-33, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261214-2029-es3-5b091df8-rows28-35-3eecc25a`.

## What ran

Run 2026-12-14, from 20:29:41 to 21:10:25 UTC (the host's clock): rows 28-34 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=27`, `28`, ... `33`, one call each), one boot per entry, and entry 34 (row 35), which ran on the board
but is not in this slice (below, "Entry 34"). Plan #321 item c27 (entries 27-34, 100-minute wall): the board was
held from 20:29 to 21:10, 41 minutes.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-5b091df8` (bytes, sha256, file below `$IMX8MP_OUT`):

```
16844432 3eecc25ab79af4e99d12fcb068ab1c2fca9e19d3b8eccc8f52c23ade79f8b93b x2/es3-5b091df8/zephyr/zephyr.bin
47691504 a5b923384bd21f9e7a6a9afee368f72aed9a4f02ef25f7df3d478baa52365050 x2/es3-5b091df8/zephyr/zephyr.elf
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
`records/x2/<YYYYMMDD-HHMM>-es3-5b091df8-rows28-35-<image sha8>`), one call per entry (`N` = 27 ... 34,
in order; the next call started only after the previous one ended):

```
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-5b091df8/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 \
  X2_CONSOLE_LOG=<file> timeout 3600 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
tools/cts/x2-console-split.py <one continuous capture of the console> $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
```

- `NAMES=0`: no name-page boots; every case's status comes from its console line.
- `X2_PING=ssh`: the lent task machine gets no ICMP answer from the board, so board.sh's wait used
  `tools/cts/x2-ping/`.
- `X2_KEEP_KEY=1`: before every jump the wrapper found the lease's key line already in the persisted
  `authorized_keys` ("every live key is persisted already; nothing to keep"), so nothing was persisted
  or restored on the board. Nothing on the board was written outside `/tmp/yakogl-kexec`, apart from
  board.sh's own lease file.
- The image and stage 1 were rebuilt on the task machine from a worktree of the campaign commit
  (`IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh gles3`, then
  `IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-build.sh es3-5b091df8 'dEQP-GLES3.info.*' --table
  tools/cts/imx8mp-gles3-tree.txt`). Its `zephyr.bin` has the same sha256 (`3eecc25a...`) as the image of
  the rows01-13, rows14-16 and rows17-26 slices of this commit; the table conf and the stage-1 libraries
  are byte-identical too.
- The loader and the record tool came from the tip's `driver/tools/kexec-zephyr`, compiled with clang
  (`--target=aarch64-linux-gnu`, the README's flags) and linked with the Zephyr SDK's
  `aarch64-zephyr-elf-ld.bfd -m aarch64elf`.

Wall time per entry on the host (from `=== eNN` to `=== eNN rc=`: staging, jump, run, return and record
read):

| entry | start | end | wall |
|---|---|---|---|
| e27 | 20:29:41 | 20:35:28 | 5 min 47 s (includes the session's first lock) |
| e28 | 20:35:51 | 20:37:13 | 1 min 22 s |
| e29 | 20:37:40 | 20:39:14 | 1 min 34 s |
| e30 | 20:39:20 | 20:40:47 | 1 min 27 s |
| e31 | 20:40:48 | 20:42:11 | 1 min 23 s |
| e32 | 20:42:07 | 20:43:49 | 1 min 42 s |
| e33 | 20:43:46 | 20:45:24 | 1 min 38 s |
| e34 | 20:45:15 | 21:10:25 | 25 min 10 s (not_back: board.sh's 1500 s wait for ssh ran out; not in this slice) |

(A start a few seconds before the previous end is the wrapper's key check after board.sh's own `rc=`
line.) No entry hung, none reset the GPU, none needed the host `timeout`.

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27):

```
board.sh x2 e27 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0882,009804c9,00000000 back_after=182s (kexec-dev: a development run, never a row)
board.sh x2 e28 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0834,0000033a,00000000 back_after=65s (kexec-dev: a development run, never a row)
board.sh x2 e29 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,012c039c,00000000 back_after=78s (kexec-dev: a development run, never a row)
board.sh x2 e30 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a8,000002f4,00000000 back_after=70s (kexec-dev: a development run, never a row)
board.sh x2 e31 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0808,00000324,00000000 back_after=66s (kexec-dev: a development run, never a row)
board.sh x2 e32 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b081c,0000042e,00000000 back_after=80s (kexec-dev: a development run, never a row)
board.sh x2 e33 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b085c,0000034e,00000000 back_after=75s (kexec-dev: a development run, never a row)
```

These are the lines of `board.sh x2 tally`, recomputed from the run's files after `x2-console-split.py`
wrote each run's `console.txt`. The runs themselves printed the same lines with `resets=unread` in place of
`resets=0` (the `X2_CONSOLE_LOG` file was empty while they ran; see Console); every other field is the same.

## Entry 34 (row 35): ran, not in this slice

Entry 34 (`shaders.matrix.mul`, `mul_assign`) ran on the board but is not a row here. Verbatim from
`board.sh x2 tally` (the run printed the same line with `resets=unread`):

```
board.sh x2 e34 rc=5 verdict=not_back boot=kexec-dev DEV boot_verdict=not_back result=none resets=0 record=absent back_after=?s (kexec-dev: a development run, never a row)
```

The image ran to its end: the console shows `deqp: selector 34`, `deqp: done: 990 passed, 0 failed, 0 not
supported, 0 warnings, complete=1`, `deqp: summary: 990 cases begun, 990 with a result, 0 without` and the
image's own `I: sample done (0): resetting the SoC`; Linux was at its login prompt about a minute after the
jump. ssh did not take the lease's key afterwards: the lease's forwarder first answered "Not allowed at this
time", and after the lease was granted again the board answered "Permission denied (publickey)". board.sh's
wait ended at 1500 s with `not_back`, so LPGPR1..3 were not read. The recovery through the console (log in,
put the key back into the tmpfs) was tried once: the console login asks for a password, and none is typed on
the console, so the dialog was left at `Login incorrect` and the login prompt. As the stop rule says, the entry
was not run again. `imx8mp-gles3-slice.py --campaign` refuses an entry whose console cannot be checked against
a record, so entry 34 is left to a later slice.

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e27 | 0 | done | 0 | 182s | - | 0 | 1377 | 1225 | 152 | 0 | 0 | - |
| e28 | 0 | done | 0 | 65s | - | 0 | 826 | 826 | 0 | 0 | 0 | - |
| e29 | 0 | done | 0 | 78s | - | 0 | 1224 | 924 | 300 | 0 | 0 | - |
| e30 | 0 | done | 0 | 70s | - | 0 | 756 | 756 | 0 | 0 | 0 | - |
| e31 | 0 | done | 0 | 66s | - | 0 | 804 | 804 | 0 | 0 | 0 | - |
| e32 | 0 | done | 0 | 80s | - | 0 | 1070 | 1070 | 0 | 0 | 0 | - |
| e33 | 0 | done | 0 | 75s | - | 0 | 846 | 846 | 0 | 0 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e27: none named
- e28: none named
- e29: none named
- e30: none named
- e31: none named
- e32: none named
- e33: none named

The pass ran with `NAMES=0`, so the record names no case. `cases.tsv` names every case of the seven entries
from its console line: 452 Fail, 6451 Pass, 0 without a result.

- e27 (152 Fail): `shaders.builtin_functions.precision` sinh, smoothstep, sqrt, step, sub, tan, tanh and trunc
  12 each and transpose 54 (132 "Error in draw: glGetError() returned GL_INVALID_OPERATION", 18 "Shader
  compilation failed"), and `shaders.constant_expressions.other.complex_fragment` and `complex_vertex`
  ("expected shaders to compile and link properly, but failed to compile").
- e29 (300 Fail): all in `shaders.derivate` (dfdx, dfdy and fwidth alike: fastest 20, nicest 20, texture 32,
  fbo_float 12, fbo_msaa2 8, fbo_msaa4 8 each): 180 "Draw: glGetError() returned GL_INVALID_OPERATION" and
  120 "Runtime check failed: 'gl.checkFramebufferStatus(GL_FRAMEBUFFER) == GL_FRAMEBUFFER_COMPLETE'".
- e28 and e30-e33: every case passes.

## Console

Captured. The lease's console tool held the bridge's one connection, so `board.sh` was given
`X2_CONSOLE_LOG`, a file that stayed empty while the entries ran (this is why the runs' own lines said
`resets=unread`). The tool's buffer was read after each entry, from offset 0 to the end of the session,
into one continuous capture of UART2 (3,013,790 bytes, no gap: every read began at or before the offset the
previous one ended, and each reply's length matched its offset span). The byte the tool could not show after
each `resetting the SoC` (printed as U+FFFD) is a `?`. `tools/cts/x2-console-split.py` cut it at the 8 jump
lines (`sysrq: Trigger a crash`) and wrote each run's `console.txt`; each segment's `deqp: selector N` matched
its run. On this console:

- every entry ends `deqp: summary: N cases begun, N with a result, 0 without` (1377, 826, 1224, 756, 804,
  1070, 846 and, for entry 34, 990), and the counts of entries 27-33 are the record's
  (`imx8mp-gles3-slice.py` checks every count against LPGPR1..3 before it writes `cases.tsv`);
- `tools/cts/imx8mp-console-scan.py` over the 8 consoles: `recoveries 0` on every row, no `NO FINISH`; no
  `GC7000 stall dump` or `recover:` line anywhere in the capture;
- each entry ended with the image's own SoC reset (`I: sample done (0)` six times, `(-1)` for e27 and e29,
  the entries with fails); U-Boot then printed `reset cause: watchdog`, which is how the image's reset reads
  on this board (WDOG1 did not expire: each run finished first), and Linux came back to its login prompt;
- the capture holds 8 jumps, so nothing else ran on the board during the session. After entry 34 the console
  also holds the one login attempt described above (`root`, an empty line at the password prompt, `Login
  incorrect`).

The console files are not copied here, because they print addresses. `cases.tsv` holds every case's status.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
