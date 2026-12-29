<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK dEQP-GLES2 at 2f540d98 through board.sh, shards 69..91 (part 4 of 6, P10)

Part 4 of the DK's whole dEQP-GLES2 sweep from one origin/main commit, run
for the P10 sign-off (plan #502 item p10-gles2-p4, ROADMAP stage 5, issues #7
and #1281; `docs/notes/stm32mp257f-dk-p10.md` sections 4 and 6): each shard
is a `tools/board.sh stm32mp257f-dk run` (backend `uboot-sd`, the env-armed
one-shot of the board's own U-Boot) with the console read from a file, so
each verdict line is a row. The shard model is the P9 sweep's and part 4 of
`2026-12-13-mp2-gles2-7abb37b1-shards069-091`: 138 shards of at most 125
cases, 23 of them here. Measured on the STM32MP257F-DK.

## What ran, against what

| | |
|---|---|
| Commit | origin/main `2f540d98` (`2f540d984c360311fdece5e75884b74f6f690bdd`), the image's tree and the runner's detached checkout (`build 2f540d984` in each log's first runner line) |
| Stage 1 | the DK's own (`driver/samples/zephyr/deqp/README.md`, DK section): VK-GL-CTS `93bca01861b0`, `BOARD=stm32mp257f_dk/stm32mp257fxx/a35 CFLAGS=-O2 CXXFLAGS=-O2 tools/cts/cts-build-zephyr.sh`, built from the 2f540d98 checkout into the deps layout's `deqp-stage1-stm32mp2` |
| Image | `DEQP_STAGE1_DK=<stage 1> tools/cts/board-stage.sh stm32mp257f-dk deqp` at `2f540d98`: `build/deqp/stm32mp257f-dk-2f540d98/zephyr/zephyr.bin`, 10,989,520 bytes, sha256 `700dbc28f3d87114128d423d5258269e5883e72959dd8d969878b200bcb7af5e`, footprint `0xa0000000..0xabf0f000` (the stage's own check). The default build: no test knob, no `CONFIG_DEQP_QUIET_STAMPS`. The same bytes as the image of parts 1 to 3 (the image carries the stage 1 directory's path in dEQP's file names: a stage 1 at another path gives another sha256 of the same size) |
| Case slot | `CONFIG_DEQP_CASE_SLOT_SIZE=16384`; each shard's slot image is the `image sha256` of its first runner line |
| Lifetime | `CONFIG_YAKOGL_STM32MP2_LIFETIME_S=600` |
| Runner bound | `RUN_BOUND=700` |
| Case list | `mp2-deqp-gles2.txt` minus `mp2-deqp-gles2-exclude.txt` at 2f540d98: 17,165 cases. `cases.txt` holds this slice's names in shard order; they are the names of part 4's `cases.tsv` at 7abb37b1 |
| Shard plan | `mp2-deqp-shards.py cases.txt --out shards --budget-ms 12500` (the sweep's own step): 138 shards; `manifest.tsv` has this slice's rows |

## How the shards were run (2026-12-23)

One sweep, from the 2f540d98 checkout:

    LC_ALL=C BOARD_HOST=<lease> BOARD_BOOT=uboot-sd RUN_BOUND=700 \
    BOARD_CONSOLE_LOG=<console file> \
    MP2_SWEEP_RUNNER='bash tools/board.sh stm32mp257f-dk' \
    tools/cts/mp2-deqp-sweep.sh --first 69 --last 91 --budget-ms 12500 <zephyr.bin> <sweep>

`board.sh` took the board lease and handed each `run` to
`tools/board-stm32mp2.sh` (stage, arm, reboot, U-Boot's hook loads and runs
the image, the board comes back to ST's Linux, clean-up; console file mode:
meta `console_capture=file`, `console_via=the farm's console connection`).

The A35 console is the farm's leased serial resource, reachable only
through its MCP server. The console file was filled by a process, not by
hand, as in part 1: `tools/cts/imx8mp-glmark2-console-relay.py <the console
MCP's URL> <console file> --from-now`, started before the sweep and stopped
after it. Once a second it calls the server's `serial_read` with `since` =
the offset it has reached, turns the server's `\xNN` escapes back into
bytes and appends them; it never writes to the console. It ended with
`relay: 3297992 bytes, lost 0`. The runner followed that file from its size
at each shard's capture start.

`shard-NNNN.log` is the sweep's: the runner's output (its verdict line and
record path), then the run's `console.txt` (`HH:MM:SS line`, stamped when
the runner read the file at its 5 s polls, so the stamps are not per-case
times). The console text runs from the Linux shutdown before the reboot
through TF-A, OP-TEE, U-Boot's hook, the whole image (every `deqp: <Status>
<case>` line with its message line, the end block) and back to ST's Linux,
ANSI colour codes included. Before the commit, MAC addresses (`<mac>`), the
e-mail address of the kernel's `pps_core` line (`<email>`) and the host
paths (`<sweep>`, `<workspace>`) were replaced; the runner had already
replaced the board's ssh host and the host name derived from it
(`<board-host>`) and IPv4 addresses. `mp2-log-redact-check.sh` is clean.

The runner's U-Boot hook was already installed when the session started
(`status`: `install: ok`, no one-shot pending, `left behind: nothing
recorded`, stock boot files unchanged since install), so `install` was not
run; it was left installed, and `status` after the sweep said the same,
with no staged image under `/boot/yakogl` (only its `backup`). BL2 after
every reset of the session: `Reset reason: System reset (SYSRST) (0x2074).
Warm boot.`. The raw run directories are under `records/stm32mp257f-dk/` of
the runner's checkout (gitignored).

## Verdicts

One line per shard, as the runner printed it under `board.sh`:

```
board-stm32mp2.sh stm32mp257f-dk shard-0069 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=65s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0070 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0071 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0072 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0073 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0074 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0075 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=74s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0076 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0077 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=78s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0078 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0079 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0080 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0081 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=72s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0082 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0083 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0084 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0085 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0086 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0087 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0088 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0089 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0090 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0091 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000002,00000000,00000000
```

Every line says `row`: the console came from the file, not a blind run.
`verdict=failed` (rc 4) is a shard with at least one dEQP Fail; the board
came back from every run. Each log's `deqp: summary` reads `125 cases begun,
125 with a result, 0 without`. No hang, no refusal, no run cut by the
lifetime, no reset other than the layer's own PSCI SYSTEM_RESET at the end,
no `not_back`, no NEEDS A PERSON, no rerun.

## Where the numbers come from

`cases.tsv` (`slices.py cases`, read from the shard logs) is the per-case
result and `times.tsv` the per-shard time; the commit message of this slice
gives the counts, the `mp2-p9-diff.py --report-only` line and the
comparison with the 7abb37b1 part 4. They are not copied into any document.

Session window: 2026-12-23 09:25 to 09:57 UTC (host clock).
