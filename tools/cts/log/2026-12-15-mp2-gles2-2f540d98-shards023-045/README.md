<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK dEQP-GLES2 at 2f540d98 through board.sh, shards 23..45 (part 2 of 6, P10)

Part 2 of the DK's whole dEQP-GLES2 sweep from one origin/main commit, run
through `tools/board.sh` as the P10 sign-off (plan #502 item p10-gles2-p2;
ROADMAP stage 5, issues #7 and #1281; `docs/notes/stm32mp257f-dk-p10.md`
section 6, step 5). The shard model is the P9 sweep's
(`tools/cts/log/2026-11-mp2-gles2-p9/README.md`): 138 shards of at most 125
cases, one board session for 23 of them. Unlike the 7abb37b1 parts, each
shard here is a row: the runner read the console itself (console file) and
judged it, no shard ran blind.

## What ran, against what

| | |
|---|---|
| Commit | origin/main `2f540d98` (`2f540d984c360311fdece5e75884b74f6f690bdd`), the image's tree and the runner's checkout, a detached checkout (`build 2f540d984` in each log's first runner line) |
| Stage 1 | the DK's own (`driver/samples/zephyr/deqp/README.md`, DK section): VK-GL-CTS `93bca01861b0`, `BOARD=stm32mp257f_dk/stm32mp257fxx/a35 CFLAGS=-O2 CXXFLAGS=-O2 tools/cts/cts-build-zephyr.sh`, built from the 2f540d98 checkout |
| Image | `DEQP_STAGE1_DK=<stage 1> tools/cts/board-stage.sh stm32mp257f-dk deqp` at `2f540d98`: `build/deqp/stm32mp257f-dk-2f540d98/zephyr/zephyr.bin`, 10,989,520 bytes, sha256 `700dbc28f3d87114128d423d5258269e5883e72959dd8d969878b200bcb7af5e`, footprint `0xa0000000..0xabf0f000` (the stage's own check). The default build: no test knob, no `CONFIG_DEQP_QUIET_STAMPS` |
| Case slot | `mp2-deqp-slot.py show`: room 16,383 bytes; each shard's slot image is the `image sha256` of its runner line |
| Lifetime | `CONFIG_YAKOGL_STM32MP2_LIFETIME_S=600` |
| Runner bound | `RUN_BOUND=700` |
| Case list | `mp2-deqp-gles2.txt` (83 groups) minus `mp2-deqp-gles2-exclude.txt` at 2f540d98, which excludes nothing: 17,165 cases (`mp2-deqp-list-check.sh`: `ok, 83 groups, 0 excluded, 17165 mustpass cases to run`). `cases.txt` holds this slice's 2,875 names in shard order, byte-equal to the 7abb37b1 part 2's |
| Shard plan | `mp2-deqp-shards.py cases.txt --out shards --budget-ms 12500 --max-bytes 16383`: 138 shards, 137 of 125 cases and the last of 40, the same rows as the 7abb37b1 plan's. `manifest.tsv` has this slice's rows |

The first case is `fragment_ops.depth_stencil.stencil_ops.decr_replace_decr_wrap`,
the last `shaders.indexing.varying_array.float_static_write_static_loop_read`.

## How the shards were run (2026-12-15)

One command ran the 23 shards, from the detached checkout:

```
LC_ALL=C BOARD_HOST=<lease> BOARD_BOOT=uboot-sd RUN_BOUND=700 \
BOARD_CONSOLE_LOG=<workspace>/dk.console \
MP2_SWEEP_RUNNER='bash tools/board.sh stm32mp257f-dk' \
tools/cts/mp2-deqp-sweep.sh --budget-ms 12500 --first 23 --last 45 \
    build/deqp/stm32mp257f-dk-2f540d98/zephyr/zephyr.bin <sweep>
```

Each shard is `tools/board.sh stm32mp257f-dk run slot-NNNN.bin
<sweep>/run/shard-NNNN shard-NNNN`: board.sh takes the lease and hands the
env-armed one-shot to `tools/board-stm32mp2.sh` (stage, arm, reboot, U-Boot
loads and runs the image, the board comes back to ST's Linux, clean-up). The
A35 console is the farm's leased serial console, so the runner followed a
console file (`BOARD_CONSOLE_LOG`, the runner's header "The console file"):
after each shard's board came back, the console's serial_read reply from the
end of the previous one was appended to the file through
`tools/console_unescape.py --json`, and the runner read the end line from it
and printed the verdict. `console-unescape` warned 4 bytes more than the
reply's count on each append (the console's own `\xNN`-looking bytes); no
reply was truncated and none left a gap.

`shard-NNNN.log` is what the sweep writes: the runner's output, then the
run's `console.txt` (`HH:MM:SS line`, stamped when the runner read it). The
console text runs from the previous shard's tail through the image's run and
back to the ST Linux login, ANSI colour codes included. Before the commit,
MAC addresses (`<mac>`), the board's MAC-derived host name
(`<board-hostname>`), the e-mail address of the kernel's `pps_core` line
(`<email>`) and host paths (`<sweep>`, `<workspace>`) were replaced; the
runner had already replaced IPv4 addresses and the ssh host.
`mp2-log-redact-check.sh` is clean.

The runner's U-Boot hook was installed when the session started (`status`:
`install: ok`, stock boot files unchanged since install, no one-shot
pending) and was left installed; the `status` after the sweep said the same
(`left behind: nothing recorded`), and no staged image is left on
`/boot/yakogl`.

## Verdicts

One line per shard, as the runner printed it under `tools/board.sh`:

```
board-stm32mp2.sh stm32mp257f-dk shard-0023 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=84s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0024 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=84s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0025 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0026 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=84s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0027 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0028 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=78s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0029 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0030 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0031 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=65s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0032 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0033 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0034 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0035 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0036 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0037 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=64s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0038 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0039 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0040 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=61s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0041 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0042 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0043 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=64s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0044 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=75s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0045 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=61s resets=absent record=594b0201,00000001,00000000,00000000
```

`verdict=failed` (rc 4) is a shard with at least one dEQP Fail; the board
came back from every run. Each log's `deqp: summary` reads `125 cases begun,
125 with a result, 0 without`. No hang, no refusal, no run cut by the
lifetime, no reset other than the layer's own PSCI SYSTEM_RESET at the end
(BL2: `Reset reason: System reset (SYSRST)` after every run).

## Where the numbers come from

`cases.tsv` (`slices.py cases`) is the per-case result and `times.tsv` the
per-shard time; the commit message of this slice gives the counts, the
`mp2-p9-diff.py --report-only` line and the comparison with the 7abb37b1
part 2. They are not copied into any document.

Session window: 2026-12-15 02:13 to 02:54 UTC (host clock).
