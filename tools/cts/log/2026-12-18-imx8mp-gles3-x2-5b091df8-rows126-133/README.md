<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX8MP dEQP-GLES3 table image es3-5b091df8, rows 126-133 (entries 125-132)

commit 5b091df8e18fefc73b3ef67908c65072511328c5

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.

Run 2026-12-18, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec): the slice
`2026-12-18-imx8mp-gles3-x2-5b091df8-rows126-133`, rows 126-133 of `tools/cts/imx8mp-gles3-tree.txt` (entries 125-132, counted from 0 as the
selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M
Plus is off the farm; by the owner's decision of 2026-11-27 these kexec-dev runs (board.sh's `DEV`, "never
a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3
slice on the Armadillo-X2".

Records (gitignored): `records/x2/20261218-2219-es3-5b091df8-rows126-133-ff8428d2`.

## What ran

Run 2026-12-18, from 22:19:29 to 22:32:57 UTC (the host's clock): rows 126-133 of `tools/cts/imx8mp-gles3-tree.txt`
(`TREE_ROWS=125`, `126`, ... `132`, one call each), one boot per entry. Entry 125 is `ubo.single_basic_type.shared`,
126 `ubo.single_basic_type.std140`, `single_nested_struct` and `single_nested_struct_array`, 127
`ubo.single_nested_struct_mixed_matrix_packing`, `single_struct` and `single_struct_array`, 128
`uniform_api.info_query` and `uniform_api.random`, 129 `uniform_api.value.assigned.{basic_array_assign_full,
basic_array_assign_partial,by_pointer}`, 130 `uniform_api.value.assigned.{by_value,unused_uniforms}` and
`uniform_api.value.initial`, 131 `vertex_array_objects` and `vertex_arrays.multiple_attributes` and
`vertex_arrays.single_attribute.{first,normalize,offset,output_types,strides}`, 132
`vertex_arrays.single_attribute.usages` and `info`: 4,217 cases began, one of them outside the mustpass
(`uniform_api.random.23`, in e128's filter only, which `imx8mp-gles3-merge.py` counts outside the mustpass totals).
Plan #350 item x2s-126: the 8 board calls took 13 min 28 s.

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

The image was built on a fresh task machine from a worktree of the campaign commit, stage 1 from the VK-GL-CTS
checkout at the pin (`93bca01`) in the machine's dependency cache (`cts-build-zephyr.sh` works on its own `--shared`
clone of it). The two stage 1 libraries and the table fragment have the shas of the earlier 5b091df8 slices;
`zephyr.bin` and `zephyr.elf` are byte-identical to the `ff8428d2...` image of
`2026-12-18-imx8mp-gles3-x2-5b091df8-rows108-117` (the same worktree path), and differ from the `3eecc25a...` image of
rows01-88 only because build paths are compiled in (recipe section 1).

The run, knob names only (values come from the environment; `$REC` is
`records/x2/<YYYYMMDD-HHMM>-es3-5b091df8-rows126-133-<image sha8>`), one call per entry (`N` = 125 ... 132,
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
  /root/.ssh/authorized_keys is back as it was" (the same sha256 prefix after all 8 calls). ssh came back by itself
  after every reset; the console was only read, never typed into. Nothing on the board was written outside the tmpfs
  `/tmp/yakogl-kexec` apart from that key copy, put back byte for byte, and board.sh's own lease file (removed; read
  back absent after the last entry). No container ran on the board; no module was loaded or unloaded.
- The loader and the record tool came from the tip's `driver/tools/kexec-zephyr`, compiled with clang
  (`--target=aarch64-linux-gnu`, the README's flags) and linked with the Zephyr SDK's
  `aarch64-zephyr-elf-ld.bfd -m aarch64elf`.

Wall time per entry on the host (from the call's start to its end: staging, jump, run, return, record
read and the wrapper's key check):

| entry | start | end | wall |
|---|---|---|---|
| e125 | 22:19:29 | 22:20:57 | 1 min 28 s (includes the session's first lock) |
| e126 | 22:21:22 | 22:22:28 | 1 min 6 s |
| e127 | 22:22:35 | 22:24:38 | 2 min 3 s |
| e128 | 22:24:44 | 22:26:01 | 1 min 17 s |
| e129 | 22:26:23 | 22:27:31 | 1 min 8 s |
| e130 | 22:27:48 | 22:28:56 | 1 min 8 s |
| e131 | 22:29:11 | 22:31:28 | 2 min 17 s |
| e132 | 22:31:42 | 22:32:57 | 1 min 15 s |

No entry hung, and none reset the GPU or ended through the watchdog's expiry.

`BOARD_HOST` and `BOARD_UART` are named, never their values.

## Verdict lines

Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh's words, rows here by the owner's decision of 2026-11-27). The lines of `board.sh x2 tally`, recomputed from the run's files after `x2-console-split.py` wrote each run's `console.txt`; the run itself printed the same lines with `resets=unread` in place of `resets=0` (its console file was empty during the run; see Console), every other field the same:

```
board.sh x2 e125 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b0896,0000016b,00000000 back_after=44s (kexec-dev: a development run, never a row)
board.sh x2 e126 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08f6,0000019b,00000000 back_after=54s (kexec-dev: a development run, never a row)
board.sh x2 e127 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a0,000000f0,00000000 back_after=111s (kexec-dev: a development run, never a row)
board.sh x2 e128 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08b0,000202f6,00000000 back_after=63s (kexec-dev: a development run, never a row)
board.sh x2 e129 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a6,00000273,00000000 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e130 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08f6,0000031b,00000000 back_after=55s (kexec-dev: a development run, never a row)
board.sh x2 e131 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08da,0000030d,00000000 back_after=121s (kexec-dev: a development run, never a row)
board.sh x2 e132 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=0 record=594b08a0,000000f0,00000000 back_after=61s (kexec-dev: a development run, never a row)
```

## Per entry

| entry | rc | verdict | resets | back_after | uptime | pages | begun | pass | fail | n.s. | other | none |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| e125 | 0 | done | 0 | 44s | - | 0 | 363 | 363 | 0 | 0 | 0 | - |
| e126 | 0 | done | 0 | 54s | - | 0 | 411 | 411 | 0 | 0 | 0 | - |
| e127 | 0 | done | 0 | 111s | - | 0 | 240 | 240 | 0 | 0 | 0 | - |
| e128 | 0 | done | 0 | 63s | - | 0 | 760 | 758 | 2 | 0 | 0 | - |
| e129 | 0 | done | 0 | 55s | - | 0 | 627 | 627 | 0 | 0 | 0 | - |
| e130 | 0 | done | 0 | 55s | - | 0 | 795 | 795 | 0 | 0 | 0 | - |
| e131 | 0 | done | 0 | 121s | - | 0 | 781 | 781 | 0 | 0 | 0 | - |
| e132 | 0 | done | 0 | 61s | - | 0 | 240 | 240 | 0 | 0 | 0 | - |

## Not-pass list

The failing names `tally-results.tsv` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from
there; the other statuses come from the per-case sources beside it):

- e125: none named
- e126: none named
- e127: none named
- e128: none named
- e129: none named
- e130: none named
- e131: none named
- e132: none named

The pass ran with `NAMES=0`, so the record names no case. `cases.tsv` names every case from its console
line: 2 Fail, 4,215 Pass, 0 without a result.

- e125-e127, e129-e132: every case passed (the `ubo` entries 125-127 included: the record words of e125-e127 are
  those of the 05769bf2 Armadillo-X2 slice `2026-12-12-x2-gles3-05769bf2-rows123-128`, every case Pass there too);
- e128: 2 Fail, `uniform_api.random.83` and `uniform_api.random.23` (the latter outside the mustpass), each
  "Compile failed"; the console's link error is "the constant registers the two stages need (vertex 372,
  fragment 0: uniforms and literals) exceed the 320 this GPU has" for random.83 and "(vertex 0, fragment 377 ...)"
  for random.23. Both are the listed cause `gc-default-uniform-overflow` of `tools/cts/imx8mp-gles3-causes.tsv`
  (same register counts); no cause line was added.

## Console

Captured. The lease's console tool held the bridge's one connection, so `board.sh` was given
`X2_CONSOLE_LOG`, an empty file during the run (this is why the run's own verdict lines said
`resets=unread`; the lines above are `board.sh x2 tally`'s, recomputed from the run's files after
`x2-console-split.py` wrote each run's `console.txt`, every other field the same). That tool's replies were kept
as one continuous capture of UART2 (1,689,339 bytes, from before the first jump to Linux's login prompt after
the last entry, no gap: each kept reply began at or before the offset the previous one ended, the overlap matched
the bytes already kept byte for byte, and each reply's length matched its offset span). The tool shows the one
undecodable byte the SoC reset leaves after `resetting the SoC` as U+FFFD; the capture keeps one byte (`0xff`) in
its place, so the offsets stay the board's. `tools/cts/x2-console-split.py` cut it at the 8 jump lines
(`sysrq: Trigger a crash`) and rewrote each run's `console.txt` (`selector N: ok` for all 8); the tally and the
counts above are from that console. The capture holds 8 jumps, so nothing else ran on the board during the
session. On this console:

- every entry ends `deqp: summary: N cases begun, N with a result, 0 without` and its counts are the
  record's (`imx8mp-gles3-slice.py` checks every count against LPGPR1..3 before it writes `cases.tsv`);
- `tools/cts/imx8mp-console-scan.py` over the 8 consoles: `recoveries 0` on every row, no `NO FINISH`
  line, no `GC7000 stall dump` or `recover:` line;
- each entry was ended by the image's own SoC reset (`I: sample done (0): resetting the SoC`, `(-1)` for e128,
  the entry with Fails; U-Boot then prints `reset cause: watchdog`, the WDOG1 reset the image asks for), not by the
  watchdog expiring, and Linux came back to its login prompt after each.

The console files are not copied here, because they print addresses. `cases.tsv` holds every case's
status.

## Slice

`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these
entries with the status of its `deqp:` line in the entry's console, which was checked against the
record before this slice was written, and NoResult for a mustpass case without such a line.
`tally-results.tsv` is `board.sh x2 tally`'s `results.tsv` (renamed: a listed=all slice holds no count table
named `results.tsv`).

`imx8mp-gles3-merge.py --check` reads the verdict lines above and `tally-results.tsv`.
