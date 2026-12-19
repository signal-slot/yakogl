<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-5b091df8, rows 129-133 (entries 128-132)

commit 5b091df8e18fefc73b3ef67908c65072511328c5

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-19, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-19-imx8mp-gles3-x2-5b091df8-rows129-133`, rows 129-133 of `tools/cts/imx8mp-gles3-tree.txt` (entries 128-132, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261219-1453-es3-5b091df8-rows129-133-f541beb4`.

## What ran

Run 2026-12-19, from 14:59:26 to 15:08:13 UTC (the host's clock): rows 129-133 of
`tools/cts/imx8mp-gles3-tree.txt` (`TREE_ROWS=128`, `129`, ... `132`, one call each), one boot per entry. Entry 128
is `uniform_api.info_query` and `uniform_api.random`, 129 `uniform_api.value.assigned.{basic_array_assign_full,
basic_array_assign_partial,by_pointer}`, 130 `uniform_api.value.assigned.{by_value,unused_uniforms}` and
`uniform_api.value.initial`, 131 `vertex_array_objects`, `vertex_arrays.multiple_attributes` and
`vertex_arrays.single_attribute.{first,normalize,offset,output_types,strides}`, 132
`vertex_arrays.single_attribute.usages` and `info`: 3,203 cases began, 3,202 of them mustpass cases (the filter of
e128 also reaches `uniform_api.random.23`, which the mustpass leaves out; `imx8mp-gles3-merge.py` counts it outside
the mustpass totals). Plan #321 item c128, the last GLES3 session of the campaign, inside its 75-minute wall: the
5 board calls took 8 min 47 s.

Entries 128-132 were also measured on 2026-12-18 by plan #350 (slice `2026-12-18-imx8mp-gles3-x2-5b091df8-rows126-133`,
from an image of the same commit built elsewhere, `ff8428d2...`). This session gives the same record words for
every entry and the same status for every one of those cases (3,203 cases compared, none differs).

`tools/cts/imx8mp-gles3-artefacts.sh x2/es3-5b091df8` (bytes, sha256, file below `$IMX8MP_OUT`):

```
16844432 f541beb40351d0a8af37dd64226cb69a50624682d5dc84dd87f4b94f26bab83c x2/es3-5b091df8/zephyr/zephyr.bin
47691784 19f6bb51efda8f45698530169104e9b721422c34fdc2dd55ddfaa25663b3cd9b x2/es3-5b091df8/zephyr/zephyr.elf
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

The image was rebuilt on a fresh task machine: stage 1 from a VK-GL-CTS clone at the pin (`93bca01`, with
`external/fetch_sources.py`) in the machine's dependency cache, the image in a worktree of the campaign commit,
both under the dependency cache. The two stage 1 libraries and the table fragment have the shas of the earlier
5b091df8 slices; `zephyr.bin` and `zephyr.elf` differ from the `3eecc25a...` and `ff8428d2...` images of the earlier
5b091df8 slices only because build paths are compiled in (recipe section 1), and this README names the image it ran.

The run, knob names only (values come from the environment; `$REC` is
`records/x2/<YYYYMMDD-HHMM>-es3-5b091df8-rows129-133-<image sha8>`), one call per entry (`N` = 128 ... 132,
in order; the next call started only after the previous one ended with wrapper rc 0 and `rc=0 verdict=done` in the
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
- `X2_KEEP_KEY=1`: every call printed "1 live key line(s) persisted for the session" from the wrapper, "every live
  key is persisted already; nothing to keep" from board.sh, and after the return "the persisted
  /root/.ssh/authorized_keys is back as it was" (the same sha256 prefix after all 5 calls). ssh came back by itself
  after every reset; the console was only read, never typed into. Nothing on the board was written outside the
  tmpfs `/tmp/yakogl-kexec`, apart from that key file and board.sh's own lease file; no `/boot` file and no U-Boot
  variable was touched, no module loaded or unloaded, no container ran, Tailscale and sshd left alone.
- The loader and the record tool came from the tip's `driver/tools/kexec-zephyr`, compiled with clang
  (`--target=aarch64-linux-gnu`, the README's flags) and linked with the Zephyr SDK's
  `aarch64-zephyr-elf-ld.bfd -m aarch64elf`.

Wall time per entry on the host (from the call's start to its end: staging, jump, run, return, record
read and the wrapper's key check):

| entry | start | end | wall |
|---|---|---|---|
| e128 | 14:59:26 | 15:01:33 | 2 min 7 s |
| e129 | 15:01:39 | 15:03:10 | 1 min 31 s |
| e130 | 15:03:11 | 15:04:32 | 1 min 21 s |
| e131 | 15:04:32 | 15:06:51 | 2 min 19 s |
| e132 | 15:06:51 | 15:08:13 | 1 min 22 s |

No entry hung, and none reset the GPU or ended through the watchdog's expiry.

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27). The lines of `board.sh x2 tally`, recomputed from the run's files after `x2-console-split.py` wrote each run's `console.txt`; the run itself printed the same lines with `resets=unread` in place of `resets=0` (its console file was empty during the run; see Console), every other field the same:

```
board.sh x2 e128 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08b0,000202f6,00000000 back_after=64s (kexec-dev: a development run, never a row)
board.sh x2 e129 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a6,00000273,00000000 back_after=56s (kexec-dev: a development run, never a row)
board.sh x2 e130 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08f6,0000031b,00000000 back_after=60s (kexec-dev: a development run, never a row)
board.sh x2 e131 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08da,0000030d,00000000 back_after=117s (kexec-dev: a development run, never a row)
board.sh x2 e132 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a0,000000f0,00000000 back_after=61s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e128 | 0 | done | 0 | 64s | - | 0 | 760 | 758 | 2 | 0 | 0 | - |
| e129 | 0 | done | 0 | 56s | - | 0 | 627 | 627 | 0 | 0 | 0 | - |
| e130 | 0 | done | 0 | 60s | - | 0 | 795 | 795 | 0 | 0 | 0 | - |
| e131 | 0 | done | 0 | 117s | - | 0 | 781 | 781 | 0 | 0 | 0 | - |
| e132 | 0 | done | 0 | 61s | - | 0 | 240 | 240 | 0 | 0 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e128: none named
- e129: none named
- e130: none named
- e131: none named
- e132: none named

The pass ran with `NAMES=0`, so the record names no case. `cases.tsv` names every case from its console
line: 3,201 Pass, 2 Fail, none NotSupported, none NoResult.

- e128: 2 Fail, `uniform_api.random.83` and `uniform_api.random.23` (the latter outside the mustpass), each
  "Compile failed"; the console's link error is "the constant registers the two stages need (vertex 372,
  fragment 0: uniforms and literals) exceed the 320 this GPU has" for random.83 and "(vertex 0, fragment 377 ...)"
  for random.23, the listed cause `gc-default-uniform-overflow` of `tools/cts/imx8mp-gles3-causes.tsv`;
- e129-e132: every case passed (`uniform_api.value.*`, `vertex_array_objects`, `vertex_arrays.*` and `info`).

## Console

Captured. The lease's console tool held the bridge's one connection, so `board.sh` was given
`X2_CONSOLE_LOG`, an empty file during the run (this is why the run's own verdict lines said
`resets=unread`; the lines above are `board.sh x2 tally`'s, recomputed from the run's files after
`x2-console-split.py` wrote each run's `console.txt`). That tool's replies were kept
as one continuous capture of UART2 (1,250,290 bytes in five replies, from before the first jump to Linux's login
prompt after the last entry, no gap: each kept reply began at the offset the previous one ended, and each reply's
length matched its offset span; the byte the tool showed as U+FFFD in the line `I: sample done (N): resetting the
SoC`, once per entry, is kept as `?`). `tools/cts/x2-console-split.py` cut it at the 5 jump lines
(`sysrq: Trigger a crash`) and rewrote each run's `console.txt` (`selector N: ok` for all 5); the tally and the
counts above are from that console. The capture holds 5 jumps, so nothing else ran on the board during the
session. On this console:

- every entry ends `deqp: summary: N cases begun, N with a result, 0 without` after `complete=1`, and its counts
  are the record's (`imx8mp-gles3-slice.py` checks every count against LPGPR1..3 before it writes `cases.tsv`);
- `tools/cts/imx8mp-console-scan.py` over the 5 consoles: `recoveries 0` on every row, a finish line on every row
  and no `NO FINISH` line; no `GC7000 stall dump` or `recover:` line;
- each entry was ended by the image's own SoC reset (`I: sample done (0): resetting the SoC`, or `(-1)` for e128,
  whose dEQP session reported fails; U-Boot then prints `reset cause: watchdog`, the WDOG1 reset the image asks
  for), not by the watchdog expiring, and Linux came back to its login prompt after each.

The console files are not copied here, because they print addresses. `cases.tsv` holds every case's
status.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
