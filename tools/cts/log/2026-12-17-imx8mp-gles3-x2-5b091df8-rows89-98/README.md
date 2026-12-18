<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-5b091df8, rows 89-98 (entries 88-97)

commit 5b091df8e18fefc73b3ef67908c65072511328c5

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-17, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-17-imx8mp-gles3-x2-5b091df8-rows89-98`, rows 89-98 of `tools/cts/imx8mp-gles3-tree.txt` (entries 88-97, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261217-2352-es3-5b091df8-rows89-98-3eecc25a`.

## What ran

Run 2026-12-17 to 2026-12-18, from 23:52:08 to 00:02:40 UTC (the host's clock): rows 89-98 of
`tools/cts/imx8mp-gles3-tree.txt` (`TREE_ROWS=88`, `89`, ... `97`, one call each), one boot per entry. Entries
88-90 are the last `texture.shadow` groups (`2d_array` nearest groups, `cube` linear and nearest groups), 91-93
`texture.size` (2d 512-2048, 2d 64/65x63 and cube 15/128, the other cube sizes), 94-97 `texture.specification`
(`basic_copyteximage2d`/`basic_copytexsubimage2d` and the next groups; `basic_teximage3d`; `basic_texsubimage2d`
and `basic_texsubimage3d`; `random_teximage2d`, `teximage2d_align` and the next groups): 723 cases began: 692 mustpass cases and
31 the entries' filters also reach outside the mustpass (2 in e93, 29 in e95; `imx8mp-gles3-merge.py --check`
counts them complete, outside the mustpass totals). Plan #350 item x2s-89: the 10 board calls took 10 min 32 s.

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

The image is byte-identical to the `3eecc25a...` image of the earlier 5b091df8 slices (rows01-58, rows70-88),
`zephyr.elf` included. It was rebuilt on a fresh task machine: stage 1 from the VK-GL-CTS clone at the pin (`93bca01`)
kept in the machine's dependency cache, the image in a worktree of the campaign commit, both under the dependency
cache.

The run, knob names only (values come from the environment; `$REC` is
`records/x2/<YYYYMMDD-HHMM>-es3-5b091df8-rows89-98-<image sha8>`), one call per entry (`N` = 88 ... 97,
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
  /root/.ssh/authorized_keys is back as it was" (the same sha256 prefix after all 10 calls). ssh came back by
  itself after every reset; the console was only read, never typed into. Nothing on the board was written outside
  the tmpfs `/tmp/yakogl-kexec` apart from that key copy, put back byte for byte, and board.sh's own lease file
  (removed; read back absent after the last entry).
- The loader and the record tool came from the tip's `driver/tools/kexec-zephyr`, compiled with clang
  (`--target=aarch64-linux-gnu`, the README's flags) and linked with the Zephyr SDK's
  `aarch64-zephyr-elf-ld.bfd -m aarch64elf`.

Wall time per entry on the host (from the call's start to its end: staging, jump, run, return, record
read and the wrapper's key check):

| entry | start | end | wall |
|---|---|---|---|
| e88 | 23:52:08 | 23:53:16 | 1 min 8 s (includes the session's first lock) |
| e89 | 23:53:24 | 23:54:07 | 43 s |
| e90 | 23:54:15 | 23:55:03 | 48 s |
| e91 | 23:55:06 | 23:55:57 | 51 s |
| e92 | 23:56:03 | 23:56:49 | 46 s |
| e93 | 23:56:54 | 23:57:45 | 51 s |
| e94 | 23:57:45 | 23:58:57 | 1 min 12 s |
| e95 | 23:59:04 | 00:00:17 | 1 min 13 s |
| e96 | 00:00:24 | 00:01:45 | 1 min 21 s |
| e97 | 00:01:49 | 00:02:40 | 51 s |

No entry hung, and none reset the GPU or ended through the watchdog's expiry.

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27). The lines of `board.sh x2 tally`, recomputed from the run's files after `x2-console-split.py` wrote each run's `console.txt`; the run itself printed the same lines with `resets=unread` in place of `resets=0` (its console file was empty during the run; see Console), every other field the same:

```
board.sh x2 e88 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00480000,00000000 back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 e89 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00480000,00000000 back_after=32s (kexec-dev: a development run, never a row)
board.sh x2 e90 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0850,00480000,00000000 back_after=37s (kexec-dev: a development run, never a row)
board.sh x2 e91 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0918,55555555,00005555 back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 e92 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0918,55555555,00005555 back_after=35s (kexec-dev: a development run, never a row)
board.sh x2 e93 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP_CASES resets=0 record=594b0920,55555555,55555555 back_after=39s (kexec-dev: a development run, never a row)
board.sh x2 e94 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08ac,00000076,00000000 back_after=61s (kexec-dev: a development run, never a row)
board.sh x2 e95 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0884,00000062,00000000 back_after=62s (kexec-dev: a development run, never a row)
board.sh x2 e96 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08e6,00000093,00000000 back_after=70s (kexec-dev: a development run, never a row)
board.sh x2 e97 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0840,00000040,00000000 back_after=40s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e88 | 0 | done | 0 | 39s | - | 0 | 72 | 0 | 72 | 0 | 0 | - |
| e89 | 0 | done | 0 | 32s | - | 0 | 72 | 0 | 72 | 0 | 0 | - |
| e90 | 0 | done | 0 | 37s | - | 0 | 72 | 0 | 72 | 0 | 0 | - |
| e91 | 0 | done | 0 | 39s | - | 0 | 24 | 24 | 0 | 0 | 0 | 0 |
| e92 | 0 | done | 0 | 35s | - | 0 | 24 | 24 | 0 | 0 | 0 | 0 |
| e93 | 0 | done | 0 | 39s | - | 0 | 32 | 32 | 0 | 0 | 0 | 0 |
| e94 | 0 | done | 0 | 61s | - | 0 | 118 | 118 | 0 | 0 | 0 | - |
| e95 | 0 | done | 0 | 62s | - | 0 | 98 | 98 | 0 | 0 | 0 | - |
| e96 | 0 | done | 0 | 70s | - | 0 | 147 | 147 | 0 | 0 | 0 | - |
| e97 | 0 | done | 0 | 40s | - | 0 | 64 | 64 | 0 | 0 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e88: none named
- e89: none named
- e90: none named
- e91: none named
- e92: none named
- e93: none named
- e94: none named
- e95: none named
- e96: none named
- e97: none named

The pass ran with `NAMES=0`, so the record names no case. `cases.tsv` names every case from its console
line: 216 Fail, 507 Pass, 0 without a result.

- e91-e97: every case passed;
- e88-e90: every case Fail (72 each, 216 in all), `texture.shadow.2d_array.nearest*` and `texture.shadow.cube.*`
  (every compare function and depth format), each "Failed to compile shader program at
  glsTextureTestUtil.cpp:411"; the console's `yakogl-refusal` line before each is the online shaderc code
  generator refusing an ES 3.00 shadow-sampler look-up, the cause the e85-e87 Fails of rows81-88 have.

The record words of e88-e93 are those of the 05769bf2 Armadillo-X2 slices of these rows
(`2026-12-14-x2-gles3-05769bf2-rows86-90`, `2026-12-09-x2-gles3-05769bf2-rows91-95`). e94-e97 now pass every case:
their second record words (fail << 16 | pass) went from `000e0068`, `000e0054`, `0015007e` and `0001003f` at
05769bf2 to `00000076`, `00000062`, `00000093` and `00000040` here (14, 14, 21 and 1 Fail there, none here).

## Console

Captured. The lease's console tool held the bridge's one connection, so `board.sh` was given
`X2_CONSOLE_LOG`, an empty file during the run (this is why the run's own verdict lines said
`resets=unread`; the lines above are `board.sh x2 tally`'s, recomputed from the run's files after
`x2-console-split.py` wrote each run's `console.txt`, every other field the same). That tool's replies were kept
as one continuous capture of UART2 (1,558,556 bytes, from before the first jump to Linux's login prompt after
the last entry, no gap: each kept reply began at the offset the previous one ended, and its length matched its
offset span). The byte the tool could not show after each `resetting the SoC` is a `?` in the capture.
`tools/cts/x2-console-split.py` cut it at the 10 jump lines (`sysrq: Trigger a crash`) and rewrote
each run's `console.txt` (`selector N: ok` for all 10); the tally and the counts above are from that console. The
capture holds 10 jumps, so nothing else ran on the board during the session. On this console:

- every entry ends `deqp: summary: N cases begun, N with a result, 0 without`, and its counts are the
  record's (`imx8mp-gles3-slice.py` checks every count against LPGPR1..3 before it writes `cases.tsv`);
- `tools/cts/imx8mp-console-scan.py` over the 10 consoles: `recoveries 0` on every row, no `NO FINISH`
  line, no `GC7000 stall dump` or `recover:` line;
- each entry was ended by the image's own SoC reset (`I: sample done (-1): resetting the SoC` for e88-e90, whose
  cases failed, `I: sample done (0): ...` for e91-e97; U-Boot then prints `reset cause: watchdog`, the WDOG1
  reset the image asks for), not by the watchdog expiring, and Linux came back to its login prompt after each.

The console files are not copied here, because they print addresses. `cases.tsv` holds every case's
status.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
