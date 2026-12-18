<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-5b091df8, rows 103-115 (entries 102-114)

commit 5b091df8e18fefc73b3ef67908c65072511328c5

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-18, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-18-imx8mp-gles3-x2-5b091df8-rows103-115`, rows 103-115 of `tools/cts/imx8mp-gles3-tree.txt` (entries 102-114, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261218-1952-es3-5b091df8-rows103-115-3eecc25a` (the slice), and
`records/x2/20261218-2010-es3-5b091df8-rows106-rerun-3eecc25a` (the one rerun of entry 105, below; not a row of
this slice).

## What ran

Run 2026-12-18, from 19:52:33 to 20:09:12 UTC (the host's clock): rows 103-115 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=102`, `103`, ... `114`, one call each), one boot per entry. Entry 102 is the last
`texture.specification` group (texsubimage2d_pbo, texsubimage2d_unpack_params, texsubimage3d_depth), 103
`texsubimage3d_pbo` and `texsubimage3d_unpack_params`, 104 `texture.swizzle` and `texture.units.2_units`, 105
`texture.units.4_units`, `8_units`, `all_units` and `texture.vertex.2d`, 106 `texture.vertex.2d_array`, `3d` and
`cube`, 107-113 `texture.wrap.astc_*` (four ASTC block sizes, linear and sRGB, per entry) and 114
`texture.wrap.eac_*`: 1834 cases began (some of them outside the mustpass, which `imx8mp-gles3-merge.py` counts
outside the mustpass totals). Plan #321 item c102, inside its 110-minute wall: the 13 board calls took
16 min 39 s, and the one rerun of entry 105 another 2 min 48 s.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-5b091df8` (bytes, sha256, file below `$IMX8MP_OUT`):

```
16844432 3eecc25ab79af4e99d12fcb068ab1c2fca9e19d3b8eccc8f52c23ade79f8b93b x2/es3-5b091df8/zephyr/zephyr.bin
47691784 e04f8b663b806edaba6d4c25a4780026fd2ffaff5cdfb62d33e5c520300f915f x2/es3-5b091df8/zephyr/zephyr.elf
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

The image is byte-identical to the `3eecc25a...` image of the earlier 5b091df8 slices (`zephyr.bin`, `zephyr.elf`
and the table have the same sha256 as in the rows89-102 slice). It was rebuilt on a fresh task machine: stage 1
from the VK-GL-CTS clone at the pin (`93bca01`) kept in the machine's dependency cache, the image in a worktree of
the campaign commit, both under the dependency cache.

The run, knob names only (values come from the environment; `$REC` is
`records/x2/<YYYYMMDD-HHMM>-es3-5b091df8-rows103-115-<image sha8>`), one call per entry (`N` = 102 ... 114,
in order; the next call started only after the previous one ended with wrapper rc 0 and `verdict=done` in the
run's own line):

```
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-5b091df8/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 \
  X2_CONSOLE_LOG=<file> timeout 1200 tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
tools/cts/x2-console-split.py <one continuous capture of the console> $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
```

- Each call ran under a host `timeout` of 1200 s; none needed it.
- `NAMES=0`: no name-page boots; every case's status comes from its console line.
- `X2_PING=ssh`: the lent task machine gets no ICMP answer from the board, so board.sh's wait used
  `tools/cts/x2-ping/` (the board answers when its sshd does).
- `X2_KEEP_KEY=1`: every call persisted the session's one live key line for the reset and put the persisted
  `authorized_keys` back afterwards ("the persisted /root/.ssh/authorized_keys is back as it was", the same sha256
  after each of the 14 calls, the rerun included); `board.sh` itself printed "every live key is persisted already;
  nothing to keep". ssh came back by itself after every reset; the console was only read, never typed into.
  Nothing on the board was written outside the tmpfs `/tmp/yakogl-kexec`, apart from that key file and
  `board.sh`'s own lease file; no `/boot` file and no U-Boot variable was touched.
- The loader and the record tool came from the tip's `driver/tools/kexec-zephyr`, compiled with clang
  (`--target=aarch64-linux-gnu`, the README's flags) and linked with the Zephyr SDK's
  `aarch64-zephyr-elf-ld.bfd -m aarch64elf`.

Wall time per entry on the host (from the call's start to its end: staging, jump, run, return, record
read and the wrapper's key check):

| entry | start | end | wall |
|---|---|---|---|
| e102 | 19:52:33 | 19:54:40 | 2 min 7 s (includes the session's first lock) |
| e103 | 19:54:40 | 19:55:43 | 1 min 3 s |
| e104 | 19:55:43 | 19:56:46 | 1 min 3 s |
| e105 | 19:56:46 | 19:59:32 | 2 min 46 s |
| e106 | 19:59:32 | 20:01:20 | 1 min 48 s |
| e107 | 20:01:20 | 20:02:14 | 54 s |
| e108 | 20:02:14 | 20:03:12 | 58 s |
| e109 | 20:03:12 | 20:04:10 | 58 s |
| e110 | 20:04:10 | 20:05:09 | 59 s |
| e111 | 20:05:09 | 20:06:06 | 57 s |
| e112 | 20:06:06 | 20:07:03 | 57 s |
| e113 | 20:07:03 | 20:07:55 | 52 s |
| e114 | 20:07:55 | 20:09:12 | 1 min 17 s |
| e105 (rerun) | 20:10:33 | 20:13:21 | 2 min 48 s |

No entry hung, and none reset the GPU or ended through the watchdog's expiry. One entry ended early by dEQP's
own decision, below.

### Entry 105 (row 106): dEQP stopped after a ResourceError

Entry 105 (`texture.units.4_units`, `8_units`, `all_units`, `texture.vertex.2d`) ran to a clean end of the image
(`I: sample done (-1): resetting the SoC`, Linux back after 149 s), but dEQP ended the session itself after case
145: `texture.units.all_units.only_cube.4` reported ResourceError and dEQP does not go on after one. The console:

```
E: pool: 12558336 bytes at align 64 does not fit (124849408 of 133824512 used)
I: texture 256x256 x6 fmt 20 (9 levels, 12558336 bytes): out of GPU memory
I: GL error 0x505 in glTexImage2D
deqp: ResourceError dEQP-GLES3.functional.texture.units.all_units.only_cube.4
  ResourceError (Set cube map image data: glGetError() returned GL_OUT_OF_MEMORY at es3fTextureUnitTests.cpp:1054)
deqp: done: 129 passed, 16 failed, 0 not supported, 0 warnings, complete=0
deqp: summary: 145 cases begun, 145 with a result, 0 without
```

So the rest of `all_units` and every `texture.vertex.2d` case never began; the 39 mustpass `texture.vertex.2d`
cases are NoResult in `cases.tsv`. `board.sh x2 tally` reads the entry as `rc=4 verdict=done_stopped` (the run's
own line, printed before the console was split, read `rc=0 verdict=done ... resets=unread`; the tally reads the
`complete=0` line from the split console). By step 11 of "Running a GLES3 slice session" the row was rerun once,
alone, in its own record directory (`...-rows106-rerun-...`), with the console captured the same way: the same
record word for word (`594b08e2,000f0081,00010000`), the same 145 cases with the same statuses, the same
ResourceError on the same case and `complete=0`. The stop is a property of the image at this commit (the 128 MiB
GPU carveout is nearly full when the cube textures of `all_units.only_cube.4` are specified), so the row stands as
it is; the rerun is not a row of this slice. Its line, as `board.sh x2 tally` recomputed it after its split:

```
board.sh x2 e105 rc=4 verdict=done_stopped boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e2,000f0081,00010000 back_after=153s (kexec-dev: a development run, never a row)
```

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27). The lines of `board.sh x2 tally`, recomputed from the run's files after `x2-console-split.py` wrote each run's `console.txt`; the run itself printed the same lines with `resets=unread` in place of `resets=0` (its console file was empty during the run; see Console), and for e105 `rc=0 verdict=done` in place of `rc=4 verdict=done_stopped` (see "Entry 105" above), every other field the same:

```
board.sh x2 e102 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08be,0000007f,00000000 back_after=45s (kexec-dev: a development run, never a row)
board.sh x2 e103 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08b8,0000007c,00000000 back_after=47s (kexec-dev: a development run, never a row)
board.sh x2 e104 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08ca,00000085,00000000 back_after=46s (kexec-dev: a development run, never a row)
board.sh x2 e105 rc=4 verdict=done_stopped boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e2,000f0081,00010000 back_after=149s (kexec-dev: a development run, never a row)
board.sh x2 e106 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08f2,00000099,00000000 back_after=90s (kexec-dev: a development run, never a row)
board.sh x2 e107 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000000,00000090 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e108 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000000,00000090 back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 e109 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000000,00000090 back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 e110 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000000,00000090 back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 e111 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000000,00000090 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e112 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000000,00000090 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e113 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000000,00000090 back_after=32s (kexec-dev: a development run, never a row)
board.sh x2 e114 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000090,00000000 back_after=55s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e102 | 0 | done | 0 | 45s | - | 0 | 127 | 127 | 0 | 0 | 0 | - |
| e103 | 0 | done | 0 | 47s | - | 0 | 124 | 124 | 0 | 0 | 0 | - |
| e104 | 0 | done | 0 | 46s | - | 0 | 133 | 133 | 0 | 0 | 0 | - |
| e105 | 4 | done_stopped | 0 | 149s | - | 0 | 145 | 129 | 15 | 0 | 1 | - |
| e106 | 0 | done | 0 | 90s | - | 0 | 153 | 153 | 0 | 0 | 0 | - |
| e107 | 0 | done | 0 | 37s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e108 | 0 | done | 0 | 39s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e109 | 0 | done | 0 | 39s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e110 | 0 | done | 0 | 39s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e111 | 0 | done | 0 | 37s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e112 | 0 | done | 0 | 37s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e113 | 0 | done | 0 | 32s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e114 | 0 | done | 0 | 55s | - | 0 | 144 | 144 | 0 | 0 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e102: none named
- e103: none named
- e104: none named
- e105: none named
- e106: none named
- e107: none named
- e108: none named
- e109: none named
- e110: none named
- e111: none named
- e112: none named
- e113: none named
- e114: none named

The pass ran with `NAMES=0`, so the record names no case. `cases.tsv` names every case from its console
line: 810 Pass, 15 Fail, 1 ResourceError, 1008 NotSupported, 39 NoResult (mustpass cases that never began).

- e105: 15 Fail, each "Image comparison failed": `texture.units.4_units.mixed.7`, `8_units.mixed.7`,
  `8_units.only_cube.2` ... `.8`, `all_units.mixed.3`, `all_units.mixed.7` and `all_units.only_cube.0` ... `.3`
  (every failing case uses cube maps or a mixed set with them); 1 ResourceError,
  `texture.units.all_units.only_cube.4` (GL_OUT_OF_MEMORY from glTexImage2D: the GPU pool is out of room, above);
  39 NoResult, every mustpass `texture.vertex.2d.*` case, never begun because dEQP stopped after that
  ResourceError;
- e107-e113: every case NotSupported (144 each, 1008 in all), `texture.wrap.astc_*`, each "ASTC not supported"
  (the GC7000UL path offers no ASTC);
- e102-e104, e106 and e114: every case passed (`texture.specification.texsubimage*`, `texture.swizzle`,
  `texture.units.2_units`, `texture.vertex.2d_array`, `3d`, `cube`, and `texture.wrap.eac_*`).

## Console

Captured. The lease's console tool held the bridge's one connection, so `board.sh` was given
`X2_CONSOLE_LOG`, an empty file during the run (this is why the run's own verdict lines said
`resets=unread`; the lines above are `board.sh x2 tally`'s, recomputed from the run's files after
`x2-console-split.py` wrote each run's `console.txt`). That tool's replies were kept
as one continuous capture of UART2 (1,567,383 bytes, from before the first jump to Linux's login prompt after
the last entry, no gap: each kept reply began at the offset the previous one ended, and each reply's length
matched its offset span; the byte the tool showed as U+FFFD in the line `I: sample done (N): resetting the SoC`,
once per entry, is kept as `?`). `tools/cts/x2-console-split.py` cut it at the 13 jump lines
(`sysrq: Trigger a crash`) and rewrote each run's `console.txt` (`selector N: ok` for all 13); the tally and the
counts above are from that console. The capture holds 13 jumps, so nothing else ran on the board during the
session. The rerun of entry 105 has its own capture (193,476 bytes, one jump, `selector 105: ok`). On this console:

- every entry ends `deqp: summary: N cases begun, N with a result, 0 without`, and its counts are the
  record's (`imx8mp-gles3-slice.py` checks every count against LPGPR1..3 before it writes `cases.tsv`);
  entry 105's dEQP line before it says `complete=0` (above);
- `tools/cts/imx8mp-console-scan.py` over the 13 consoles and the rerun's: `recoveries 0` on every row, no `NO
  FINISH` line, no `GC7000 stall dump` or `recover:` line;
- each entry was ended by the image's own SoC reset (`I: sample done (0): resetting the SoC`, or `(-1)` for
  e105, whose dEQP session reported fails and stopped; U-Boot then prints `reset cause: watchdog`, the WDOG1 reset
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
