<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-5b091df8, rows 81-88 (entries 80-87)

commit 5b091df8e18fefc73b3ef67908c65072511328c5

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-15, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-15-imx8mp-gles3-x2-5b091df8-rows81-88`, rows 81-88 of `tools/cts/imx8mp-gles3-tree.txt` (entries 80-87, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261215-1719-es3-5b091df8-rows81-88-3eecc25a`.

## What ran

Run 2026-12-15, from 17:17:41 to 17:25:48 UTC (the host's clock): rows 81-88 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=80`, `81`, ... `87`, one call each), one boot per entry. Entry 80 is the last `texture.format.sized.cube`
formats, entries 81-82 `texture.format.unsized`, 83-84 `texture.mipmap` (2d; 3d and cube), 85-87 `texture.shadow`
(2d linear and nearest groups, then the 2d_array linear groups): 542 cases began, every one of them a mustpass case.
Plan #321 item c80, inside its 90-minute wall: the 8 board calls took 8 min 7 s.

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

The image is byte-identical to the `3eecc25a...` image of the earlier 5b091df8 slices (rows01-58, rows70-80),
`zephyr.elf` included. It was rebuilt on a fresh task machine: stage 1 from the VK-GL-CTS clone at the pin (`93bca01`)
kept in the machine's dependency cache, the image in a worktree of the campaign commit, both under the dependency
cache.

The run, knob names only (values come from the environment; `$REC` is
`records/x2/<YYYYMMDD-HHMM>-es3-5b091df8-rows81-88-<image sha8>`), one call per entry (`N` = 80 ... 87,
in order; the next call started only after the previous one ended with wrapper rc 0 and `rc=0 verdict=done`):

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
- `X2_KEEP_KEY=1`: every call printed "every live key is persisted already; nothing to keep". ssh came back by
  itself after every reset; the console was only read, never typed into. Nothing on the board was written outside
  the tmpfs `/tmp/yakogl-kexec`, apart from board.sh's own lease file (removed; read back absent after the last
  entry).
- The loader and the record tool came from the tip's `driver/tools/kexec-zephyr`, compiled with clang
  (`--target=aarch64-linux-gnu`, the README's flags) and linked with the Zephyr SDK's
  `aarch64-zephyr-elf-ld.bfd -m aarch64elf`.

Wall time per entry on the host (from the call's start to its end: staging, jump, run, return, record
read and the wrapper's key check):

| entry | start | end | wall |
|---|---|---|---|
| e80 | 17:17:41 | 17:18:53 | 1 min 12 s (includes the session's first lock) |
| e81 | 17:19:01 | 17:19:49 | 48 s |
| e82 | 17:19:55 | 17:20:41 | 46 s |
| e83 | 17:20:46 | 17:21:37 | 51 s |
| e84 | 17:21:42 | 17:23:00 | 1 min 18 s |
| e85 | 17:23:10 | 17:23:59 | 49 s |
| e86 | 17:24:04 | 17:24:52 | 48 s |
| e87 | 17:24:57 | 17:25:48 | 51 s |

No entry hung, and none reset the GPU or ended through the watchdog's expiry.

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27). The lines of `board.sh x2 tally`, recomputed from the run's files after `x2-console-split.py` wrote each run's `console.txt`; the run itself printed the same lines with `resets=unread` in place of `resets=0` (its console file was empty during the run; see Console), every other field the same:

```
board.sh x2 e80 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b091e,55555555,05555ff5 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e81 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0920,55555555,55555555 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e82 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0918,55555555,00005555 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e83 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08c0,000c0074,00000000 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e84 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a0,0018004a,000e0000 back_after=66s (kexec-dev: a development run, never a row)
board.sh x2 e85 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00480000,00000000 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e86 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00480000,00000000 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e87 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00480000,00000000 back_after=40s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e80 | 0 | done | 0 | 36s | - | 0 | 30 | 26 | 0 | 4 | 0 | 0 |
| e81 | 0 | done | 0 | 36s | - | 0 | 32 | 32 | 0 | 0 | 0 | 0 |
| e82 | 0 | done | 0 | 36s | - | 0 | 24 | 24 | 0 | 0 | 0 | 0 |
| e83 | 0 | done | 0 | 40s | - | 0 | 128 | 116 | 12 | 0 | 0 | - |
| e84 | 0 | done | 0 | 66s | - | 0 | 112 | 74 | 24 | 0 | 14 | - |
| e85 | 0 | done | 0 | 37s | - | 0 | 72 | 0 | 72 | 0 | 0 | - |
| e86 | 0 | done | 0 | 37s | - | 0 | 72 | 0 | 72 | 0 | 0 | - |
| e87 | 0 | done | 0 | 40s | - | 0 | 72 | 0 | 72 | 0 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e80: none named
- e81: none named
- e82: none named
- e83: none named
- e84: none named
- e85: none named
- e86: none named
- e87: none named

The pass ran with `NAMES=0`, so the record names no case. `cases.tsv` names every case from its console
line: 252 Fail, 4 NotSupported, 14 QualityWarning, 272 Pass, 0 without a result.

- e81, e82: every case passed;
- e80: 4 NotSupported, `texture.format.sized.cube.srgb_r8_{pot,npot}` ("GL_EXT_texture_sRGB_R8 is not supported")
  and `srgb_rg8_{pot,npot}` ("GL_EXT_texture_sRGB_RG8 is not supported");
- e83: 12 Fail, `texture.mipmap.2d.{base_level,max_lod,min_lod}.*` (all four filter modes each), "Image
  verification failed";
- e84: 24 Fail, `texture.mipmap.{3d,cube}.{base_level,max_lod,min_lod}.*` (all four filter modes each), "Image
  verification failed"; 14 QualityWarning, `texture.mipmap.cube.generate.*` ("Low-quality method used");
- e85-e87: every case Fail (72 each, 216 in all), `texture.shadow.2d.*` and `texture.shadow.2d_array.linear*`
  (every compare function and depth format), each "Failed to compile shader program at
  glsTextureTestUtil.cpp:411".

The record words of e81-e83 and e85-e87 are those of the 05769bf2 Armadillo-X2 slices of these rows
(`2026-12-10-x2-gles3-05769bf2-rows79-85`, `2026-12-14-x2-gles3-05769bf2-rows86-90`). e80's third word went from
`555555aa` to `55555555`: the 4 `texture.format.sized.cube.rgba32{i,ui}_{pot,npot}` cases that failed at 05769bf2 pass here, and e84's second word from `00200042`
to `0018004a` (32 Fail there, 24 here; the second record word is fail << 16 | pass).

## Console

Captured. The lease's console tool held the bridge's one connection, so `board.sh` was given
`X2_CONSOLE_LOG`, an empty file during the run (this is why the run's own verdict lines said
`resets=unread`; the lines above are `board.sh x2 tally`'s, recomputed from the run's files after
`x2-console-split.py` wrote each run's `console.txt`, every other field the same). That tool's replies were kept
as one continuous capture of UART2 (856,045 bytes, from before the first jump to Linux's login prompt after
the last entry, no gap: each kept reply began at the offset the previous one ended, and its length matched its
offset span). `tools/cts/x2-console-split.py` cut it at the 8 jump lines (`sysrq: Trigger a crash`) and rewrote
each run's `console.txt` (`selector N: ok` for all 8); the tally and the counts above are from that console. The
capture holds 8 jumps, so nothing else ran on the board during the session. On this console:

- every entry ends `deqp: summary: N cases begun, N with a result, 0 without`, and its counts are the
  record's (`imx8mp-gles3-slice.py` checks every count against LPGPR1..3 before it writes `cases.tsv`);
- `tools/cts/imx8mp-console-scan.py` over the 8 consoles: `recoveries 0` on every row, no `NO FINISH`
  line, no `GC7000 stall dump` or `recover:` line;
- each entry was ended by the image's own SoC reset (`I: sample done (0): resetting the SoC`; U-Boot then prints
  `reset cause: watchdog`, the WDOG1 reset the image asks for), not by the watchdog expiring, and Linux came back
  to its login prompt after each.

The console files are not copied here, because they print addresses. `cases.tsv` holds every case's
status.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
