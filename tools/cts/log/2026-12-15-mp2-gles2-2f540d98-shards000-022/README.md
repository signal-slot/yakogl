<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK dEQP-GLES2 at 2f540d98 through board.sh, part 1 of 6 (shards 0..22)

Part 1 of the DK's whole dEQP-GLES2 list as a P10 sign-off
(`docs/notes/stm32mp257f-dk-p10.md` section 6, step 5; plan #502, item
p10-gles2-p1; issues #1281 and #7): the same list and shard plan as the
`2026-12-12-mp2-gles2-7abb37b1-shards000-022` slice, but every shard is a
`tools/board.sh` run with the console read from a file, so each shard is a
row, not a blind run judged afterwards. Measured on the STM32MP257F-DK. All
six parts run from one origin/main commit and one image; each adds its own
`<date>-mp2-gles2-2f540d98-shardsAAA-BBB` slice.

| | |
|---|---|
| Commit | origin/main `2f540d98` (`2f540d984c360311fdece5e75884b74f6f690bdd`), the image and the runner's checkout (detached) |
| Stage 1 | the DK's own (`driver/samples/zephyr/deqp/README.md`, DK section): VK-GL-CTS `93bca01861b0`, `BOARD=stm32mp257f_dk/stm32mp257fxx/a35 CFLAGS=-O2 CXXFLAGS=-O2 tools/cts/cts-build-zephyr.sh`, built on 2026-12-15 |
| Stage 2 | `DEQP_STAGE1_DK=<stage 1> tools/cts/board-stage.sh stm32mp257f-dk deqp` at `2f540d98`: `build/deqp/stm32mp257f-dk-2f540d98/zephyr/zephyr.bin`, 10,989,520 bytes, sha256 `700dbc28f3d87114128d423d5258269e5883e72959dd8d969878b200bcb7af5e`, footprint `0xa0000000..0xabf0f000`. Two builds of it on two task machines gave this same sha256 |
| Kconfig | `CONFIG_YAKOGL_STM32MP2_LIFETIME_S=600`, `CONFIG_DEQP_CASE_SLOT=y` (`CONFIG_DEQP_CASE_SLOT_SIZE=16384`, room 16,383 bytes), `CONFIG_DEQP_TEST_KNOBS=y` (no knob set: the default build), the watchdog arm (`gc_wdog_arm: armed`) |
| Runner | `MP2_SWEEP_RUNNER='bash tools/board.sh stm32mp257f-dk'`, `BOARD_BOOT=uboot-sd` (the env-armed one-shot), `BOARD_CONSOLE_LOG=<console file>`, `RUN_BOUND=700`, `LC_ALL=C` |
| Sweep | `tools/cts/mp2-deqp-sweep.sh --budget-ms 12500 --first 0 --last 22 <zephyr.bin> records/stm32mp257f-dk/gles2-2f540d98-p1` |
| Case list | `mp2-deqp-gles2.txt` minus `mp2-deqp-gles2-exclude.txt` at `2f540d98` (the exclude file excludes nothing, as at `7abb37b1`), expanded by the sweep: `cases.txt` sha256 `47d14a5e9abe302ae120c6622ee459ba3069cdea9086d74d578575fbe01e163b`, the same bytes as the `7abb37b1` part's |
| Shard plan | `mp2-deqp-shards.py cases.txt --out shards --budget-ms 12500 --max-bytes 16383`: `shards/manifest.tsv` sha256 `a2926a324fa2f366e838f66ceddda96274712d5d6156632cbebc175b95d88a84`, the same as the `7abb37b1` part's. `manifest.tsv` here holds this part's rows |

## How a shard was run

The sweep called `bash tools/board.sh stm32mp257f-dk run slot-NNNN.bin
run/shard-NNNN shard-NNNN` for each shard: board.sh took the board lease and
handed the run to `tools/board-stm32mp2.sh` (backend `uboot-sd`), which
staged the slot image on bootfs, armed the one-shot, rebooted, followed the
console file until the end line, checked that the one-shot was gone,
removed the staged image and printed the verdict line.

The A35 console is a leased farm resource reached only through its MCP
tools, so the session filled the console file by hand while each run was
under way (`tools/board-stm32mp2.sh` header, the console file). It
appended a trimmed window per shard, and only after the runner had started
that shard's capture. The window holds lines of the console in console
order. It does not hold the bootloaders' and Linux's lines, the GPU
power-up chatter, the `deqp: case filter` line or the per-case `Test case`
and `  Pass (...)` lines. The window was:

- shard 0: typed from the full `serial_read` of the image's output, from
  `yakogl-mp2: go` to `mp2: board: run over: PSCI SYSTEM_RESET`. It holds
  the image's start lines (`MP2:`, `mp2-handover:`, `mp2:`, `gc_wdog_arm:`,
  `sample: build tree=2f540d984`, the GPU identity, `*** Booting Zephyr`,
  `deqp: slot filter`, `dEQP Core`), every `deqp: <Status> <case>` line,
  one `  NotSupported (...)` message line, and the end block (`DONE!`,
  `deqp: done:`, `deqp: summary:`, `deqp: PASS`, `yk-record:`, the end
  line);
- shards 1..22: the console's end block for each shard was read through
  `serial_expect`. In every one of them the image printed
  `deqp: done: 125 passed, 0 failed, 0 not supported, 0 warnings,
  complete=1` and `deqp: summary: 125 cases begun, 125 with a result, 0
  without`. For those shards the `deqp: Pass <case>` lines were written
  from the shard's own case list, in its order (the order the image runs
  the slot filter). The end block was copied as the console printed it.
  The per-case lines of these shards were not read one by one. The image's
  own counters and the last case name the console showed (checked against
  the shard list's last line) are what they rest on.

Each window was checked before it was appended: every case named once,
every case of the shard present, and the tally equal to the image's
`deqp: done:` line. The whole serial text of each run is in the farm's
console transcript, not here. The runner stamped each console line with the
time it read it (`HH:MM:SS`), so the stamps are not per-case times.

`shard-NNNN.log` is the sweep's own log of the shard: the runner's output
(board.sh, the runner's undo line, its summary of our console lines, the
verdict line, the record path) followed by the run's `console.txt`.
Redacted: the runtime directory of the lock files (`<run>`). The runner had
already replaced the board's ssh host (`<board-host>`). Each window's
`deqp: <Status>` lines are what `cases.tsv` is read from
(`tools/cts/slices.py cases`). The NotSupported cases carry no message,
because the windows hold only one of their message lines.

The env-armed hook was already installed when the session began.
`status` printed `install: ok`, `left behind: nothing recorded` and
`stock boot files: unchanged since install`, with no `yako_once` pending.
The hook was left installed, and `status` after shard 22 said the same.
Every shard ran once: none was cut, hung or rerun. The runner wrote its raw
run directories under
`records/stm32mp257f-dk/gles2-2f540d98-p1/run/shard-NNNN/20261215-HHMM-shard-NNNN-<sha8>/`
(`meta.txt`, `console.raw`, `console.txt`, `INDEX.txt`). They were inside
the detached checkout on the task machine and were deleted when that
checkout was removed. Each run's `console.txt` and the runner's output
survive in `shard-NNNN.log` here. The session's console file and the sweep's
own log were kept under `records/stm32mp257f-dk/gles2-2f540d98-p1/`
(gitignored) on the task machine.

## Span

2026-12-15, 03:10 to 03:47 UTC (host clock; the record paths in the
shard logs carry each start), one boot of the image per shard, each followed by ST's
Linux.

## Verdict lines

One per shard, as the runner printed it through `tools/board.sh` (board.sh
prints no line of its own for the DK; `docs/notes/stm32mp257f-dk-p10.md`
section 4):

```
board-stm32mp2.sh stm32mp257f-dk shard-0000 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0001 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0002 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=73s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0003 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0004 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0005 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0006 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=84s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0007 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0008 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=64s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0009 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0010 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0011 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=64s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0012 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=73s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0013 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=215s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0014 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0015 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=61s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0016 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0017 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0018 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0019 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0020 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0021 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=74s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0022 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000
```
