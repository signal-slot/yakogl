<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-5b091df8, rows 99-107 (entries 98-106)

commit 5b091df8e18fefc73b3ef67908c65072511328c5

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-18, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-18-imx8mp-gles3-x2-5b091df8-rows99-107`, rows 99-107 of `tools/cts/imx8mp-gles3-tree.txt` (entries 98-106, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261218-0813-es3-5b091df8-rows99-107-3eecc25a`.

## What ran

Run 2026-12-18, from 08:13:26 to 08:26:33 UTC (the host's clock): rows 99-107 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=98`, `99`, ... `106`, one call each), one boot per entry. Entries 98-103 are `texture.specification`
(98 `teximage2d_pbo`, `teximage2d_unpack_params`, `teximage3d_depth` and `teximage3d_depth_pbo`; 99 `teximage3d_pbo` and
`teximage3d_unpack_params`; 100 `texstorage2d`; 101 `texstorage3d` and three `texsubimage2d` groups; 102 `texsubimage2d_pbo`,
`texsubimage2d_unpack_params` and `texsubimage3d_depth`; 103 `texsubimage3d_pbo` and `texsubimage3d_unpack_params`),
104 `texture.swizzle` and `texture.units.2_units`, 105 `texture.units` 4, 8 and all units and `texture.vertex.2d`, 106
the other `texture.vertex` groups: 1,246 cases began, 1,142 mustpass cases and 104 that the entries' filters also reach
outside the mustpass. Plan #350 item x2s-99: the 9 board calls took 13 min 7 s, and the rerun of e105 (below) 2 min 38 s.

**Entry 105 (row 106) was ended by dEQP itself** (`verdict=done_stopped`, rc 4; the run's own line, printed before
the tally read the console, said `rc=0 verdict=done`): its 145th case,
`texture.units.all_units.only_cube.4`, is a `ResourceError`. The console shows why:

```
E: pool: 12558336 bytes at align 64 does not fit (124849408 of 133824512 used)
I: texture 256x256 x6 fmt 20 (9 levels, 12558336 bytes): out of GPU memory
I: GL error 0x505 in glTexImage2D
deqp: ResourceError dEQP-GLES3.functional.texture.units.all_units.only_cube.4
  ResourceError (Set cube map image data: glGetError() returned GL_OUT_OF_MEMORY at es3fTextureUnitTests.cpp:1054)
Test run was ABORTED!
deqp: done: 129 passed, 16 failed, 0 not supported, 0 warnings, complete=0
deqp: summary: 145 cases begun, 145 with a result, 0 without
I: sample done (-1): resetting the SoC
```

The GPU pool (`driver/src/vivante/gc_render.c`, `gc_render_alloc`) cannot place the cube's 12,558,336 bytes, the
upload answers `GL_OUT_OF_MEMORY`, and dEQP stops the session after a `ResourceError`: the cases after it never began.
Those are the 39 mustpass cases of `texture.vertex.2d` (NoResult in `cases.tsv`) and 11 cases outside the mustpass
(`all_units.only_cube.5`-`.9` and the other `texture.vertex.2d` cases: the entry began 195 cases at 05769bf2, 145 here). It is not a hang: no stall dump, no `recover:` line, and the image ended the entry with
its own SoC reset. The entry was run once more, alone (`TREE_ROWS=105`, the same knobs, its own records directory
`records/x2/20261218-0827-es3-5b091df8-rows106-rerun-3eecc25a` and its own console capture of 193,373 bytes, 08:27:54
to 08:30:32 UTC): the same record word for word (`594b08e2,000f0081,00010000`, back_after 149 s), the same 145
`deqp:` result lines in the same order and the same `pool:` line, so the stop is a property of the case and is recorded
as it is (step 11 of "Running a GLES3 slice session"). The slice holds the first run. At 05769bf2 the same entry ran all
of its cases (`2026-12-11-x2-gles3-05769bf2-rows104-110`, record `594b0846,004e0075,00000000`). Cause line:
`gc-pool-oom-stop` in `tools/cts/imx8mp-gles3-causes.tsv` (the stopping case and the `texture.vertex.2d` cases that did
not begin). `imx8mp-gles3-merge.py --check` does not accept a `done_stopped` entry, so entry 105 stays open for the
campaign until the pool can hold that upload.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-5b091df8` (bytes, sha256, file below `$IMX8MP_OUT`):

```
16844432 3eecc25ab79af4e99d12fcb068ab1c2fca9e19d3b8eccc8f52c23ade79f8b93b x2/es3-5b091df8/zephyr/zephyr.bin
47691992 9445789c4043125ce3fc4fa6b1080aea588facd6325714d46c6253a16ac5437b x2/es3-5b091df8/zephyr/zephyr.elf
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
`records/x2/<YYYYMMDD-HHMM>-es3-5b091df8-rows99-107-<image sha8>`), one call per entry (`N` = 98 ... 106,
in order; the next call started only after the previous one ended with wrapper rc 0):

```
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-5b091df8/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 \
  X2_CONSOLE_LOG=<file> timeout 1200 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
tools/cts/x2-console-split.py <one continuous capture of the console> $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
```

- Each call ran under a host `timeout 1200`; none needed it.
- `NAMES=0`: no name-page boots; every case's status comes from its console line.
- `X2_PING=ssh`: the lent task machine gets no ICMP answer from the board, so board.sh's wait used
  `tools/cts/x2-ping/` (the board answers when its sshd does).
- `X2_KEEP_KEY=1`: every call printed "1 live key line(s) persisted for the session" from the wrapper, "every live
  key is persisted already; nothing to keep" from board.sh, and after the return "the persisted
  /root/.ssh/authorized_keys is back as it was" (the same sha256 prefix after all 9 calls and the rerun). ssh came back
  by itself after every reset; the console was only read, never typed into. Nothing on the board was written outside
  the tmpfs `/tmp/yakogl-kexec` apart from that key copy, put back byte for byte, and board.sh's own lease file
  (removed; read back absent after the last entry and after the rerun).
- The loader and the record tool came from the tip's `driver/tools/kexec-zephyr`, compiled with clang
  (`--target=aarch64-linux-gnu`, the README's flags) and linked with the Zephyr SDK's
  `aarch64-zephyr-elf-ld.bfd -m aarch64elf`.
- The image is byte-identical to the `3eecc25a...` image of the earlier 5b091df8 slices, `zephyr.elf` included. It was
  rebuilt on a fresh task machine: stage 1 from the VK-GL-CTS clone at the pin (`93bca01`) in the machine's dependency
  cache, the image in a worktree of the campaign commit, both under the dependency cache.

Wall time per entry on the host (from the call's start to its end: staging, jump, run, return, record
read and the wrapper's key check):

| entry | start | end | wall |
|---|---|---|---|
| e98 | 08:13:26 | 08:14:44 | 1 min 18 s (includes the session's first lock) |
| e99 | 08:14:54 | 08:15:50 | 56 s |
| e100 | 08:15:57 | 08:17:07 | 1 min 10 s |
| e101 | 08:17:18 | 08:18:53 | 1 min 35 s |
| e102 | 08:18:58 | 08:19:55 | 57 s |
| e103 | 08:19:59 | 08:21:02 | 1 min 3 s |
| e104 | 08:21:07 | 08:22:04 | 57 s |
| e105 | 08:22:08 | 08:24:48 | 2 min 40 s (dEQP stopped the session, above) |
| e106 | 08:24:54 | 08:26:33 | 1 min 39 s |
| e105 rerun | 08:27:54 | 08:30:32 | 2 min 38 s (not a row of this slice) |

No entry hung, and none reset the GPU or ended through the watchdog's expiry; entry 105 was stopped by dEQP after
a `ResourceError` (above).

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27). The lines of `board.sh x2 tally`, recomputed from the run's files after `x2-console-split.py` wrote each run's `console.txt`; the run itself printed the same lines with `resets=unread` in place of `resets=0` (its console file was empty during the run; see Console), and for e105 `rc=0 verdict=done`, because the stop shows only in the console's `complete=0`; every other field the same:

```
board.sh x2 e98 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08c6,00000083,00000000 back_after=48s (kexec-dev: a development run, never a row)
board.sh x2 e99 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08bc,0000007e,00000000 back_after=46s (kexec-dev: a development run, never a row)
board.sh x2 e100 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08c0,00000080,00000000 back_after=61s (kexec-dev: a development run, never a row)
board.sh x2 e101 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0826,000000b3,00000000 back_after=85s (kexec-dev: a development run, never a row)
board.sh x2 e102 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08be,0000007f,00000000 back_after=46s (kexec-dev: a development run, never a row)
board.sh x2 e103 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08b8,0000007c,00000000 back_after=52s (kexec-dev: a development run, never a row)
board.sh x2 e104 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08ca,00000085,00000000 back_after=47s (kexec-dev: a development run, never a row)
board.sh x2 e105 rc=4 verdict=done_stopped boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e2,000f0081,00010000 back_after=148s (kexec-dev: a development run, never a row)
board.sh x2 e106 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08f2,00000099,00000000 back_after=88s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e98 | 0 | done | 0 | 48s | - | 0 | 131 | 131 | 0 | 0 | 0 | - |
| e99 | 0 | done | 0 | 46s | - | 0 | 126 | 126 | 0 | 0 | 0 | - |
| e100 | 0 | done | 0 | 61s | - | 0 | 128 | 128 | 0 | 0 | 0 | - |
| e101 | 0 | done | 0 | 85s | - | 0 | 179 | 179 | 0 | 0 | 0 | - |
| e102 | 0 | done | 0 | 46s | - | 0 | 127 | 127 | 0 | 0 | 0 | - |
| e103 | 0 | done | 0 | 52s | - | 0 | 124 | 124 | 0 | 0 | 0 | - |
| e104 | 0 | done | 0 | 47s | - | 0 | 133 | 133 | 0 | 0 | 0 | - |
| e105 | 4 | done_stopped | 0 | 148s | - | 0 | 145 | 129 | 15 | 0 | 1 | - |
| e106 | 0 | done | 0 | 88s | - | 0 | 153 | 153 | 0 | 0 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e98: none named
- e99: none named
- e100: none named
- e101: none named
- e102: none named
- e103: none named
- e104: none named
- e105: none named
- e106: none named

The pass ran with `NAMES=0`, so the record names no case. `cases.tsv` names every case from its console
line: 1,230 Pass, 15 Fail, 1 ResourceError, and 39 mustpass cases without a result (NoResult: the cases of entry 105
that never began).

- e98-e104 and e106: every case passed;
- e105: 15 Fail, `texture.units.4_units.mixed.7`, `8_units.mixed.7`, `8_units.only_cube.2`-`.8` and
  `all_units.{mixed.3,mixed.7,only_cube.0-.3}`, each "Image comparison failed"; 1 ResourceError,
  `texture.units.all_units.only_cube.4` ("Set cube map image data: glGetError() returned GL_OUT_OF_MEMORY at
  es3fTextureUnitTests.cpp:1054"); 39 NoResult, every mustpass case of `texture.vertex.2d` (the session stop).

At 05769bf2 (`2026-12-11-x2-gles3-05769bf2-rows97-103`, `2026-12-11-x2-gles3-05769bf2-rows104-110`) every one of these
entries had Fails: the second record words (fail << 16 | pass) of e98-e104 and e106 went from `000f0074`, `000f006f`,
`0011006f`, `000e00a5`, `000f0070`, `000f006d`, `0006007f` and `000a008f` there to `00000083`, `0000007e`, `00000080`,
`000000b3`, `0000007f`, `0000007c`, `00000085` and `00000099` here (no Fail), and e105's from `004e0075` (78 Fail, 117
Pass, every case run) to `000f0081` (15 Fail, 129 Pass, the session stopped at its 145th case).

## Console

Captured. The lease's console tool held the bridge's one connection, so `board.sh` was given
`X2_CONSOLE_LOG`, an empty file during the run (this is why the run's own verdict lines said
`resets=unread`; the lines above are `board.sh x2 tally`'s, recomputed from the run's files after
`x2-console-split.py` wrote each run's `console.txt`). That tool's replies were kept as one continuous capture of UART2
(2,164,509 bytes, from before the first jump to Linux's login prompt after the last entry, no gap: each kept reply
began at the offset the previous one ended, and its length matched its offset span). The byte the tool could not show
after each `resetting the SoC` is a replacement character in the capture. `tools/cts/x2-console-split.py` cut it at the 9
jump lines (`sysrq: Trigger a crash`) and rewrote each run's `console.txt` (`selector N: ok` for all 9); the tally and
the counts above are from that console. The capture holds 9 jumps, so nothing else ran on the board during the
session. On this console:

- every entry ends `deqp: summary: N cases begun, N with a result, 0 without`, and its counts are the
  record's (`imx8mp-gles3-slice.py` checks every count against LPGPR1..3 before it writes `cases.tsv`); entry 105's
  `deqp: done:` line says `complete=0` (above);
- `tools/cts/imx8mp-console-scan.py` over the 9 consoles: `recoveries 0` on every row, no `NO FINISH`
  line, no `GC7000 stall dump` or `recover:` line;
- each entry was ended by the image's own SoC reset (`I: sample done (-1): resetting the SoC` for e105, whose session
  dEQP stopped, `I: sample done (0): ...` for the others; U-Boot then prints `reset cause: watchdog`, the WDOG1 reset
  the image asks for), not by the watchdog expiring, and Linux came back to its login prompt after each.

The console files are not copied here, because they print addresses. `cases.tsv` holds every case's
status.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
