<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-5b091df8, rows 59-69 (entries 58-68)

commit 5b091df8e18fefc73b3ef67908c65072511328c5

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-15, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-15-imx8mp-gles3-x2-5b091df8-rows59-69`, rows 59-69 of `tools/cts/imx8mp-gles3-tree.txt` (entries 58-68, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261215-0431-es3-5b091df8-rows59-69-f541beb4`.

## What ran

Run 2026-12-15, from 04:31:45 to 04:43:30 UTC (the host's clock): rows 59-69 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=58`, `59`, ... `68`, one call each), one boot per entry. Entries 58-65 are `texture.filtering.3d`
(combinations, formats, sizes), entry 66 is `texture.filtering.3d.sizes` (4x8x8, 63x63x63), entry 67 is
`texture.filtering.cube` and entry 68 is `texture.format.compressed` (eac, etc1): 460 cases began, 297 of them
mustpass cases; the other 163 match the entries' filters but are not in the mustpass (e59 52, e62 1, e66 4,
e67 106; `imx8mp-gles3-merge.py --check` counts them outside the mustpass totals). Plan #321
item c58, inside its 100-minute wall: the 11 board calls took 11 min 45 s.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-5b091df8` (bytes, sha256, file below `$IMX8MP_OUT`):

```
16844432 f541beb40351d0a8af37dd64226cb69a50624682d5dc84dd87f4b94f26bab83c x2/es3-5b091df8/zephyr/zephyr.bin
47691992 c943e413d1d82f33ebf9dc5d605c1289446b4fb2e62417051f3d14b18b7c4cf0 x2/es3-5b091df8/zephyr/zephyr.elf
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

The image is not byte-identical to the `3eecc25a...` image of the earlier slices of this commit. It was rebuilt on
a fresh task machine from a worktree of the campaign commit, with stage 1 rebuilt from a new VK-GL-CTS clone at
the same pin (`93bca01`, `external/fetch_sources.py`). The table, the `.config` lines above, the two stage-1
libraries and the image size are the same; `zephyr.bin` and `zephyr.elf` differ (build paths are compiled in, as
the recipe's section 1 says). The README names the image it ran.

The run, knob names only (values come from the environment; `$REC` is
`records/x2/<YYYYMMDD-HHMM>-es3-5b091df8-rows59-69-<image sha8>`), one call per entry (`N` = 58 ... 68,
in order; the next call started only after the previous one ended with wrapper rc 0 and `rc=0 verdict=done`):

```
TREE_ROWS=N NAMES=0 TREE_IMAGE=$IMX8MP_OUT/x2/es3-5b091df8/zephyr/zephyr.bin IMX8MP_BOARD=x2 \
  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST X2_PING=ssh X2_KEEP_KEY=1 \
  X2_CONSOLE_LOG=<file> timeout T tools/cts/imx8mp-gles3-board.sh --board x2 tree $REC
tools/cts/x2-console-split.py <one continuous capture of the console> $REC
python3 -I tools/cts/imx8mp-gles3-redact.py --fix $REC
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --board x2 tally $REC
```

- Each call ran under a host `timeout`: `T` = 3600 s for entries 58-60 (`texture.filtering.3d`, the plan's
  watchdog-risk entries) and 1200 s for entries 61-68. None needed it.
- `NAMES=0`: no name-page boots; every case's status comes from its console line.
- `X2_PING=ssh`: the lent task machine gets no ICMP answer from the board, so board.sh's wait used
  `tools/cts/x2-ping/` (the board answers when its sshd does).
- `X2_KEEP_KEY=1`: every call printed "every live key is persisted already; nothing to keep", and after each
  entry the wrapper checked the persisted `authorized_keys` ("is back as it was", 11 times; same sha256 read on the
  board once more after the last entry). ssh came back by itself after every reset; the console was only read,
  never typed into. Nothing else on the board was written outside `/tmp/yakogl-kexec`, apart from board.sh's own
  lease file (removed).
- The loader and the record tool came from the tip's `driver/tools/kexec-zephyr`, compiled with clang
  (`--target=aarch64-linux-gnu`, the README's flags) and linked with the Zephyr SDK's
  `aarch64-zephyr-elf-ld.bfd -m aarch64elf`.

Wall time per entry on the host (from the call's start to its end: staging, jump, run, return, record
read and the wrapper's key check):

| entry | start | end | wall |
|---|---|---|---|
| e58 | 04:31:45 | 04:33:46 | 2 min 1 s (includes the session's first lock) |
| e59 | 04:33:49 | 04:34:43 | 54 s |
| e60 | 04:34:51 | 04:35:42 | 51 s |
| e61 | 04:35:42 | 04:36:30 | 48 s |
| e62 | 04:36:30 | 04:37:23 | 53 s |
| e63 | 04:37:23 | 04:38:11 | 48 s |
| e64 | 04:38:11 | 04:38:59 | 48 s |
| e65 | 04:38:59 | 04:39:46 | 47 s |
| e66 | 04:39:46 | 04:40:35 | 49 s |
| e67 | 04:40:35 | 04:42:36 | 2 min 1 s |
| e68 | 04:42:37 | 04:43:30 | 53 s |

No entry hung, and none reset the GPU or ended through the watchdog. The `texture.filtering.3d` entries 58-60,
expected to risk the watchdog, each ended within a minute like the others.

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27). The lines of `board.sh x2 tally`, recomputed from the run's files after `x2-console-split.py` wrote each run's `console.txt`; the run itself printed the same lines with `resets=unread` in place of `resets=0` (its console file was empty during the run; see Console), every other field the same:

```
board.sh x2 e58 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e59 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00000048,00000000 back_after=41s (kexec-dev: a development run, never a row)
board.sh x2 e60 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e61 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e62 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=40s (kexec-dev: a development run, never a row)
board.sh x2 e63 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e64 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,fffff555,0000000f back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e65 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0912,55555555,00000005 back_after=30s (kexec-dev: a development run, never a row)
board.sh x2 e66 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b090c,00555555,00000000 back_after=34s (kexec-dev: a development run, never a row)
board.sh x2 e67 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b088c,000000da,0000000c back_after=103s (kexec-dev: a development run, never a row)
board.sh x2 e68 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0914,55555555,00000055 back_after=35s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e58 | 0 | done | 0 | 36s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e59 | 0 | done | 0 | 41s | - | 0 | 72 | 72 | 0 | 0 | 0 | - |
| e60 | 0 | done | 0 | 36s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e61 | 0 | done | 0 | 35s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e62 | 0 | done | 0 | 40s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e63 | 0 | done | 0 | 35s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e64 | 0 | done | 0 | 34s | - | 0 | 18 | 6 | 0 | 12 | 0 | 0 |
| e65 | 0 | done | 0 | 30s | - | 0 | 18 | 18 | 0 | 0 | 0 | 0 |
| e66 | 0 | done | 0 | 34s | - | 0 | 12 | 12 | 0 | 0 | 0 | 0 |
| e67 | 0 | done | 0 | 103s | - | 0 | 230 | 218 | 0 | 12 | 0 | - |
| e68 | 0 | done | 0 | 35s | - | 0 | 20 | 20 | 0 | 0 | 0 | 0 |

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
- e67: none named
- e68: none named

The pass ran with `NAMES=0`, so the record names no case. `cases.tsv` names every case from its console
line: 0 Fail, 24 NotSupported, 436 Pass, 0 without a result. The record words of e58-e66 are the same as
those of the 05769bf2 Armadillo-X2 slice of these rows (`2026-11-16-imx8mp-gles3-05769bf2-rows58-67`), and e68's
is the same as in `2026-12-08-x2-gles3-05769bf2-rows68-72`. e67 (`texture.filtering.cube`) differs: at 05769bf2
its word was `00ab002f` (171 Fail, 47 Pass), here `000000da` (218 Pass, 0 Fail), with the same 12 NotSupported.

- e58-e63, e65, e66, e68: every case passed;
- e64: 12 NotSupported, `texture.filtering.3d.formats.srgb_r8_*` ("GL_EXT_texture_sRGB_R8 is not supported")
  and `srgb_rg8_*` ("GL_EXT_texture_sRGB_RG8 is not supported"), 6 each;
- e67: 12 NotSupported, the same 12 formats in `texture.filtering.cube.formats`.

## Console

Captured. The lease's console tool held the bridge's one connection, so `board.sh` was given
`X2_CONSOLE_LOG`, an empty file during the run (this is why the run's own verdict lines said
`resets=unread`; the lines above are `board.sh x2 tally`'s, recomputed from the run's files after
`x2-console-split.py` wrote each run's `console.txt`, every other field the same). That tool's replies were kept
as one continuous capture of UART2 (1,314,469 bytes, from before the first jump to Linux's login prompt after
the last entry, no gap: each kept reply began at the offset the previous one ended, and its length matched its
offset span). The byte the tool could not show after each `resetting the SoC` is a `?` in the capture.
`tools/cts/x2-console-split.py` cut it at the 11 jump lines (`sysrq: Trigger a crash`) and rewrote each run's
`console.txt` (`selector N: ok` for all 11); the tally and the counts above are from that console. The capture
holds 11 jumps, so nothing else ran on the board during the session. On this console:

- every entry ends `deqp: summary: N cases begun, N with a result, 0 without` (18, 72, 18, 18, 18, 18, 18, 18,
  12, 230 and 20), and its counts are the record's (`imx8mp-gles3-slice.py` checks every count against
  LPGPR1..3 before it writes `cases.tsv`);
- `tools/cts/imx8mp-console-scan.py` over the 11 consoles: `recoveries 0` on every row, no `NO FINISH`
  line, no `GC7000 stall dump` or `recover:` line;
- each entry was ended by the image's own SoC reset (`I: sample done (0): resetting the SoC`), not by WDOG1;
  U-Boot then printed `reset cause: watchdog`, which is how the image's reset reads on this board, and Linux
  came back to its login prompt after each.

The console files are not copied here, because they print addresses. `cases.tsv` holds every case's
status.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
