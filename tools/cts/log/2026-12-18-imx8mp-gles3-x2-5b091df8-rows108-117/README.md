<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-5b091df8, rows 108-117 (entries 107-116)

commit 5b091df8e18fefc73b3ef67908c65072511328c5

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-18, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-18-imx8mp-gles3-x2-5b091df8-rows108-117`, rows 108-117 of `tools/cts/imx8mp-gles3-tree.txt` (entries 107-116, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261218-1916-es3-5b091df8-rows108-117-ff8428d2`.

## What ran

Run 2026-12-18, from 19:16:23 to 19:27:44 UTC (the host's clock): rows 108-117 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=107`, `108`, ... `116`, one call each), one boot per entry. Entries 107-113 are the `texture.wrap` ASTC
groups (107 `astc_10x10`, `astc_10x5` and their `_srgb`; 108 `astc_10x6`, `astc_10x8`; 109 `astc_12x10`, `astc_12x12`;
110 `astc_4x4`, `astc_5x4`; 111 `astc_5x5`, `astc_6x5`; 112 `astc_6x6`, `astc_8x5`; 113 `astc_8x6`, `astc_8x8`, each with
its `_srgb` group), 114 the four `eac_*` groups, 115 `etc1`, `etc2_eac_rgba8`, `etc2_eac_srgb8_alpha8` and `etc2_rgb8`,
116 `etc2_rgb8_punchthrough_alpha1`, `etc2_srgb8`, `etc2_srgb8_punchthrough_alpha1` and `rgba8`: 1,440 cases began, every
one of them a mustpass case. Plan #350 item x2s-108: the 10 board calls took 11 min 21 s.

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-5b091df8` (bytes, sha256, file below `$IMX8MP_OUT`):

```
16844432 ff8428d282d0e7f57fe96d6d68ea4bb21346884bdce046a712482b894a221bd6 x2/es3-5b091df8/zephyr/zephyr.bin
47691992 85fe2d9cbbc84d0fa15e7e5f484b810a4e2d1d52a68a4632828959c328c7f46e x2/es3-5b091df8/zephyr/zephyr.elf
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
`records/x2/<YYYYMMDD-HHMM>-es3-5b091df8-rows108-117-<image sha8>`), one call per entry (`N` = 107 ... 116,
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
- `X2_KEEP_KEY=1`: every call printed "1 live key line(s) persisted for the session" from the wrapper, "every live
  key is persisted already; nothing to keep" from board.sh, and after the return "the persisted
  /root/.ssh/authorized_keys is back as it was" (the same sha256 prefix after all 10 calls). ssh came back by itself
  after every reset; the console was only read, never typed into. Nothing on the board was written outside the tmpfs
  `/tmp/yakogl-kexec` apart from that key copy, put back byte for byte, and board.sh's own lease file (removed; read
  back absent after the last entry). No container ran on the board.
- The loader and the record tool came from the tip's `driver/tools/kexec-zephyr`, compiled with clang
  (`--target=aarch64-linux-gnu`, the README's flags) and linked with the Zephyr SDK's
  `aarch64-zephyr-elf-ld.bfd -m aarch64elf`.
- The image was built on a fresh task machine from a worktree of the campaign commit, stage 1 from the VK-GL-CTS clone
  at the pin (`93bca01`) in the machine's dependency cache; its two stage 1 libraries and the table fragment have the
  shas of the earlier 5b091df8 slices. `zephyr.bin` has their size (16,844,432 bytes) but another sha256 than the
  `3eecc25a...` image of rows01-88: build paths are compiled in (recipe section 1) and this worktree's path was not
  that build's, as for `2026-12-18-imx8mp-gles3-x2-5b091df8-rows89-102`.

Wall time per entry on the host (from the call's start to its end: staging, jump, run, return, record
read and the wrapper's key check):

| entry | start | end | wall |
|---|---|---|---|
| e107 | 19:16:23 | 19:18:23 | 2 min 0 s (includes the session's first lock) |
| e108 | 19:18:49 | 19:19:39 | 50 s |
| e109 | 19:19:40 | 19:20:32 | 52 s |
| e110 | 19:20:32 | 19:21:23 | 51 s |
| e111 | 19:21:23 | 19:22:16 | 53 s |
| e112 | 19:22:17 | 19:23:11 | 54 s |
| e113 | 19:23:11 | 19:24:08 | 57 s |
| e114 | 19:24:09 | 19:25:24 | 1 min 15 s |
| e115 | 19:25:25 | 19:26:35 | 1 min 10 s |
| e116 | 19:26:35 | 19:27:44 | 1 min 9 s |

No entry hung, and none reset the GPU or ended through the watchdog's expiry.

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27). The lines of `board.sh x2 tally`, recomputed from the run's files after `x2-console-split.py` wrote each run's `console.txt`; the run itself printed the same lines with `resets=unread` in place of `resets=0` (its console file was empty during the run; see Console), every other field the same:

```
board.sh x2 e107 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000000,00000090 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e108 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000000,00000090 back_after=33s (kexec-dev: a development run, never a row)
board.sh x2 e109 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000000,00000090 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e110 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000000,00000090 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e111 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000000,00000090 back_after=36s (kexec-dev: a development run, never a row)
board.sh x2 e112 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000000,00000090 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e113 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000000,00000090 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e114 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000090,00000000 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e115 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000090,00000000 back_after=52s (kexec-dev: a development run, never a row)
board.sh x2 e116 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e0,00000090,00000000 back_after=47s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e107 | 0 | done | 0 | 37s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e108 | 0 | done | 0 | 33s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e109 | 0 | done | 0 | 37s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e110 | 0 | done | 0 | 37s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e111 | 0 | done | 0 | 36s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e112 | 0 | done | 0 | 37s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e113 | 0 | done | 0 | 37s | - | 0 | 144 | 0 | 0 | 144 | 0 | - |
| e114 | 0 | done | 0 | 55s | - | 0 | 144 | 144 | 0 | 0 | 0 | - |
| e115 | 0 | done | 0 | 52s | - | 0 | 144 | 144 | 0 | 0 | 0 | - |
| e116 | 0 | done | 0 | 47s | - | 0 | 144 | 144 | 0 | 0 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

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

The pass ran with `NAMES=0`, so the record names no case. `cases.tsv` names every case from its console
line: 1,008 NotSupported, 432 Pass, 0 Fail, 0 without a result.

- e107-e113: every case NotSupported (144 each, 1,008 in all), `texture.wrap.astc_*` (every ASTC block size,
  linear and sRGB), each "ASTC not supported";
- e114-e116: every case passed (`texture.wrap.eac_*`, `etc1`, `etc2_*` and `rgba8`).

The record words of all ten entries are those of the 05769bf2 Armadillo-X2 slices of these rows
(`2026-12-11-x2-gles3-05769bf2-rows104-110`, `2026-12-11-x2-gles3-05769bf2-rows111-116`,
`2026-12-12-x2-gles3-05769bf2-rows117-122`): `594b08e0,00000000,00000090` for e107-e113 and
`594b08e0,00000090,00000000` for e114-e116.

## Console

Captured. The lease's console tool held the bridge's one connection, so `board.sh` was given
`X2_CONSOLE_LOG`, an empty file during the run (this is why the run's own verdict lines said
`resets=unread`; the lines above are `board.sh x2 tally`'s, recomputed from the run's files after
`x2-console-split.py` wrote each run's `console.txt`). That tool's replies were kept as one continuous capture of UART2
(813,500 bytes, from before the first jump to Linux's login prompt after the last entry, no gap: each kept reply
began at the offset the previous one ended, and its length matched its offset span). The byte the tool could not show
after each `resetting the SoC` is a replacement character in the capture. `tools/cts/x2-console-split.py` cut it at the
10 jump lines (`sysrq: Trigger a crash`) and rewrote each run's `console.txt` (`selector N: ok` for all 10); the tally
and the counts above are from that console. The capture holds 10 jumps, so nothing else ran on the board during the
session. On this console:

- every entry ends `deqp: summary: 144 cases begun, 144 with a result, 0 without`, and its counts are the
  record's (`imx8mp-gles3-slice.py` checks every count against LPGPR1..3 before it writes `cases.tsv`); every
  `deqp: done:` line says `complete=1`;
- `tools/cts/imx8mp-console-scan.py` over the 10 consoles: `recoveries 0` on every row, no `NO FINISH`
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
