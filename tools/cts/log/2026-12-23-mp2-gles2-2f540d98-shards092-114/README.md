<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK dEQP-GLES2 at 2f540d98 through board.sh, shards 92..114 (part 5 of 6, P10)

Part 5 of the DK's whole dEQP-GLES2 sweep from one origin/main commit, run
for the P10 sign-off (plan #502 item p10-gles2-p5, ROADMAP stage 5, issues #7
and #1281; `docs/notes/stm32mp257f-dk-p10.md` sections 4 and 6): each shard
is a `tools/board.sh stm32mp257f-dk run` (backend `uboot-sd`, the env-armed
one-shot of the board's own U-Boot) with the console read from a file, so
each verdict line is a row. The shard model is the P9 sweep's and part 5 of
`2026-12-13-mp2-gles2-7abb37b1-shards092-114`: 138 shards of at most 125
cases, 23 of them here. Measured on the STM32MP257F-DK.

## What ran, against what

| | |
|---|---|
| Commit | origin/main `2f540d98` (`2f540d984c360311fdece5e75884b74f6f690bdd`), the image's tree and the runner's detached checkout (`build 2f540d984` in each log's first runner line) |
| Stage 1 | the DK's own (`driver/samples/zephyr/deqp/README.md`, DK section): VK-GL-CTS `93bca01861b0`, `BOARD=stm32mp257f_dk/stm32mp257fxx/a35 CFLAGS=-O2 CXXFLAGS=-O2 tools/cts/cts-build-zephyr.sh`, built for this session from the 2f540d98 checkout |
| Image | `DEQP_STAGE1_DK=<stage 1> tools/cts/board-stage.sh stm32mp257f-dk deqp` at `2f540d98`: `build/deqp/stm32mp257f-dk-2f540d98/zephyr/zephyr.bin`, 10,989,520 bytes, sha256 `700dbc28f3d87114128d423d5258269e5883e72959dd8d969878b200bcb7af5e`, footprint `0xa0000000..0xabf0f000` (the stage's own check). The default build: no test knob, no `CONFIG_DEQP_QUIET_STAMPS`. The same bytes as the image of parts 1 to 3 |
| Case slot | `CONFIG_DEQP_CASE_SLOT_SIZE=16384`; each shard's slot image is the `image sha256` of its first runner line |
| Lifetime | `CONFIG_YAKOGL_STM32MP2_LIFETIME_S=600` |
| Runner bound | `RUN_BOUND=700` |
| Case list | `mp2-deqp-gles2.txt` minus `mp2-deqp-gles2-exclude.txt` at 2f540d98: 17,165 cases. `cases.txt` holds this slice's names in shard order and is byte for byte part 5's `cases.txt` at 7abb37b1 |
| Shard plan | `mp2-deqp-shards.py cases.txt --out shards --budget-ms 12500` (the sweep's own step): 138 shards; `manifest.tsv` has this slice's rows, the same as part 5's at 7abb37b1 |

## How a shard was run (2026-12-23)

One sweep, from the 2f540d98 checkout:

    BOARD_HOST=<lease> BOARD_BOOT=uboot-sd BOARD_CONSOLE_LOG=<console file> \
    MP2_SWEEP_RUNNER='bash tools/board.sh stm32mp257f-dk' RUN_BOUND=700 \
    tools/cts/mp2-deqp-sweep.sh --first 92 --last 114 --budget-ms 12500 <zephyr.bin> <sweep>

`board.sh` took the board lease and handed each `run` to
`tools/board-stm32mp2.sh` (env-armed one-shot, console file mode; meta
`console_capture=file`, `console_via=the farm's console connection`). The
A35 console is the farm's leased serial resource, read through its MCP. The
console file is the console's whole stream from before the first shard to
after the last, with no gap: for each shard, about 50 s after the run's
reboot was in its `meta.txt`, the session read the console from where the
last read had ended in one `serial_read` (up to 262,144 bytes) and appended
the reply, as the MCP gave it, through `python3 -I
tools/console_unescape.py --json --since <offset>` (each reply checked to
start at the last one's `next_offset`). So each `console.txt` is the console
from where the previous read ended (Linux after the previous shard's
return) through the Linux shutdown, BL2, U-Boot's hook, the whole image and
Linux's return to its login, nothing dropped or edited (the runner stamps each line with the time it read it,
so the stamps are not per-case times). `console_unescape.py` warned that
each reply wrote a few bytes more than its `bytes` count: the console's own
`\xNN`-like text, as its header says; the case lines are unaffected
(`slices.py cases` reads 125 results per shard).

`shard-NNNN.log` is the sweep's: the runner's output (its verdict line and
record path), then the run's `console.txt`, ANSI colour codes included.
Before the commit, MAC addresses (`<mac>`, two lines of Linux's USB gadget a
shard) and the e-mail address of the kernel's `pps_core` line (`<email>`)
were replaced; the runner had already replaced the board's ssh host and the
host name derived from it (`<board-host>`), the console file's path and
IPv4 addresses. `mp2-log-redact-check.sh` is clean.

The runner's U-Boot hook was already installed when the session started
(`status`: `install: ok`, no `yako_once` pending, `left behind: nothing
recorded`, stock boot files unchanged since install), so `install` was not
run; it was left installed, with no one-shot pending, no staged image under
`/boot/yakogl` (only its backup) and the stock files unchanged (`status`
after the sweep). `findmnt /var/tmp` on the board printed nothing:
`/var/tmp` is on the rootfs. The raw run directories are under
`records/stm32mp257f-dk/` of the runner's checkout (gitignored).

## Verdicts

One line per shard, as the runner printed it under `board.sh`:

```
board-stm32mp2.sh stm32mp257f-dk shard-0092 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=61s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0093 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0094 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0096 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0097 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=49s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0100 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0101 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=49s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0098 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0095 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=50s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0102 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0105 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=47s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0104 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=65s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0109 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0106 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=64s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0099 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0108 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0113 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=46s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0103 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=47s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0110 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0112 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0114 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=60s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0107 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0111 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=48s resets=absent record=594b0201,00000002,00000000,00000000
```

Every line says `row`: the console came from the file, not a blind run.
`verdict=failed` (rc 4) is a shard with at least one dEQP Fail; the board
came back from every run. Each log's `deqp: summary` reads `125 cases begun,
125 with a result, 0 without`. No hang, no refusal, no run cut by the
lifetime, no reset other than the layer's own PSCI SYSTEM_RESET at the end
(BL2: `Reset reason: System reset (SYSRST)`), no rerun.

## Where the numbers come from

`cases.tsv` (`slices.py cases`) is the per-case result and `times.tsv` the
per-shard time; the commit message of this slice gives the counts, the
`mp2-p9-diff.py --report-only` line and the comparison with the 7abb37b1
part 5. They are not copied into any document.

Session window: 2026-12-23 14:31 to 15:04 UTC (host clock).
