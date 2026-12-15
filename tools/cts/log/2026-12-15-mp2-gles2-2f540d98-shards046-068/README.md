<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK dEQP-GLES2 at 2f540d98 through board.sh, shards 46..68 (part 3 of 6, P10)

Part 3 of the DK's whole dEQP-GLES2 sweep from one origin/main commit, run
for the P10 sign-off (plan #502 item p10-gles2-p3, ROADMAP stage 5, issues #7
and #1281; `docs/notes/stm32mp257f-dk-p10.md` sections 4 and 6): each shard
is a `tools/board.sh stm32mp257f-dk run` (backend `uboot-sd`, the env-armed
one-shot of the board's own U-Boot) with the console read from a file, so
each verdict line is a row. The shard model is the P9 sweep's and part 3 of
`2026-12-12-mp2-gles2-7abb37b1-shards046-068`: 138 shards of at most 125
cases, 23 of them here. Measured on the STM32MP257F-DK.

## What ran, against what

| | |
|---|---|
| Commit | origin/main `2f540d98` (`2f540d984c360311fdece5e75884b74f6f690bdd`), the image's tree and the runner's detached checkout (`build 2f540d984` in each log's first runner line) |
| Stage 1 | the DK's own (`driver/samples/zephyr/deqp/README.md`, DK section): VK-GL-CTS `93bca01861b0`, `BOARD=stm32mp257f_dk/stm32mp257fxx/a35 CFLAGS=-O2 CXXFLAGS=-O2 tools/cts/cts-build-zephyr.sh`, built from the 2f540d98 checkout |
| Image | `DEQP_STAGE1_DK=<stage 1> tools/cts/board-stage.sh stm32mp257f-dk deqp` at `2f540d98`: `build/deqp/stm32mp257f-dk-2f540d98/zephyr/zephyr.bin`, 10,989,520 bytes, sha256 `700dbc28f3d87114128d423d5258269e5883e72959dd8d969878b200bcb7af5e`, footprint `0xa0000000..0xabf0f000` (the stage's own check). The default build: no test knob, no `CONFIG_DEQP_QUIET_STAMPS`. Built on three task machines in turn with the same bytes each time |
| Case slot | `CONFIG_DEQP_CASE_SLOT_SIZE=16384`; each shard's slot image is the `image sha256` of its first runner line |
| Lifetime | `CONFIG_YAKOGL_STM32MP2_LIFETIME_S=600` |
| Runner bound | `RUN_BOUND=700` |
| Case list | `mp2-deqp-gles2.txt` minus `mp2-deqp-gles2-exclude.txt` at 2f540d98 (the exclude file differs from 7abb37b1's in a comment only): 17,165 cases. `cases.txt` holds this slice's names in shard order and is byte for byte part 3's `cases.txt` at 7abb37b1 |
| Shard plan | `mp2-deqp-shards.py cases.txt --out shards --budget-ms 12500` (the sweep's own step): 138 shards; `manifest.tsv` has this slice's rows |

## How a shard was run (2026-12-15)

One sweep, from the 2f540d98 checkout:

    BOARD_HOST=<lease> BOARD_BOOT=uboot-sd BOARD_CONSOLE_LOG=<console file> \
    MP2_SWEEP_RUNNER='bash tools/board.sh stm32mp257f-dk' RUN_BOUND=700 \
    tools/cts/mp2-deqp-sweep.sh --first 46 --last 68 --budget-ms 12500 <zephyr.bin> <sweep>

`board.sh` took the board lease and handed each `run` to
`tools/board-stm32mp2.sh` (env-armed one-shot, console file mode; meta
`console_capture=file`, `console_via=the farm's console connection`). The
A35 console is the farm's leased serial resource, read through its MCP. For
each shard, once the run's reboot was in its `meta.txt`, the session noted
the console's offset, waited for the image's window and read the console
from that offset on in one `serial_read` (90,000 bytes; for shards 46..49,
up to just past the end line), and appended the reply, as the MCP gave it,
through `python3 -I tools/console_unescape.py --json --since <offset>` to the
console file the runner follows. So each `console.txt` is the console from
the Linux shutdown before the reboot through BL2, U-Boot's hook, the whole
image and the start of Linux's return, nothing dropped or edited (the
runner stamps each line with the time it read it and drops CRs). `console_unescape.py`
warned that each reply wrote 2 to 4 bytes more than its `bytes` count: the
console's own `\xNN`-like text, as its header says; the case lines are
unaffected (`slices.py cases` reads 125 results per shard).

`shard-NNNN.log` is the sweep's: the runner's output (its verdict line and
record path), then the run's `console.txt`. Before the commit the host paths
were replaced (`<sweep>`, `<workspace>`); the runner had already replaced the
board's ssh host (`<board-host>`), the console file's path and IPv4
addresses. No MAC address, e-mail address or board host name is in these
windows. `mp2-log-redact-check.sh` is clean.

The runner's U-Boot hook was already installed when the session started
(`status`: `install: ok`, no one-shot pending, stock boot files unchanged
since install); it was left installed, with no one-shot pending, no staged
image under `/boot/yakogl` and the stock files unchanged (`status` after the
sweep). The raw run directories are under `records/stm32mp257f-dk/` of the
runner's checkout (gitignored).

## Verdicts

One line per shard, as the runner printed it under `board.sh`:

```
board-stm32mp2.sh stm32mp257f-dk shard-0046 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=77s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0047 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0048 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0049 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0050 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0051 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0052 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0053 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0054 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0055 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=60s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0056 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=73s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0057 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0058 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=60s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0059 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=75s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0060 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=61s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0061 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0062 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0063 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=73s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0064 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0065 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0066 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0067 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=84s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0068 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000002,00000000,00000000
```

Every line says `row`: the console came from the file, not a blind run.
`verdict=failed` (rc 4) is a shard with at least one dEQP Fail; the board
came back from every run. Each log's `deqp: summary` reads `125 cases begun,
125 with a result, 0 without`. No hang, no refusal, no run cut by the
lifetime, no reset other than the layer's own PSCI SYSTEM_RESET at the end,
no rerun.

## Where the numbers come from

`cases.tsv` (`slices.py cases`) is the per-case result and `times.tsv` the
per-shard time; the commit message of this slice gives the counts, the
`mp2-p9-diff.py --report-only` line and the comparison with the 7abb37b1
part 3. They are not copied into any document.

Session window: 2026-12-15 04:01 to 04:39 UTC (host clock).
