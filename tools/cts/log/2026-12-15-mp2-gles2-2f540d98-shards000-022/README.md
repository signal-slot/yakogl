<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK dEQP-GLES2 at 2f540d98 through board.sh, shards 0..22 (part 1 of 6, P10)

Part 1 of the DK's whole dEQP-GLES2 sweep from one origin/main commit, run
through `tools/board.sh` as the P10 sign-off (plan #502 item p10-gles2-p1;
ROADMAP stage 5, issues #7 and #1281; `docs/notes/stm32mp257f-dk-p10.md`
section 6, step 5). The shard model is the P9 sweep's
(`tools/cts/log/2026-11-mp2-gles2-p9/README.md`): 138 shards of at most 125
cases, one board session for 23 of them. Unlike the 7abb37b1 parts, each
shard here is a row: the runner read the console itself (console file) and
judged it, no shard ran blind. Measured on the STM32MP257F-DK.

## What ran, against what

| | |
|---|---|
| Commit | origin/main `2f540d98` (`2f540d984c360311fdece5e75884b74f6f690bdd`), the image's tree and the runner's checkout, a detached checkout (`build 2f540d984` in each log's first runner line) |
| Stage 1 | the DK's own (`driver/samples/zephyr/deqp/README.md`, DK section): VK-GL-CTS `93bca01861b0`, `BOARD=stm32mp257f_dk/stm32mp257fxx/a35 CFLAGS=-O2 CXXFLAGS=-O2 tools/cts/cts-build-zephyr.sh`, built from the 2f540d98 checkout |
| Image | `DEQP_STAGE1_DK=<stage 1> tools/cts/board-stage.sh stm32mp257f-dk deqp` at `2f540d98`: `build/deqp/stm32mp257f-dk-2f540d98/zephyr/zephyr.bin`, 10,989,520 bytes, sha256 `700dbc28f3d87114128d423d5258269e5883e72959dd8d969878b200bcb7af5e` (byte-equal to the image of part 2), footprint `0xa0000000..0xabf0f000` (the stage's own check). The default build: no test knob, no `CONFIG_DEQP_QUIET_STAMPS` |
| Case slot | `mp2-deqp-slot.py`: slot at `0x937328`, room 16,383 bytes; each shard's slot image is the `image sha256` of its runner line |
| Lifetime | `CONFIG_YAKOGL_STM32MP2_LIFETIME_S=600` |
| Runner bound | `RUN_BOUND=700` |
| Case list | `mp2-deqp-gles2.txt` minus `mp2-deqp-gles2-exclude.txt` at 2f540d98, which excludes nothing: 17,165 cases, expanded by the sweep (its `cases.txt` byte-equal to the 7abb37b1 sweep's). `cases.txt` here holds this slice's 2,875 names in shard order, the same names as the 7abb37b1 part 1's |
| Shard plan | `mp2-deqp-shards.py cases.txt --out shards --budget-ms 12500 --max-bytes 16383`: 138 shards, 137 of 125 cases and the last of 40; its `manifest.tsv` byte-equal to the 7abb37b1 plan's. `manifest.tsv` here has this slice's rows |

The first case is `attribute_location.bind.float`, the last
`fragment_ops.depth_stencil.stencil_ops.decr_replace_decr`.

## How the shards were run (2026-12-15)

One command ran the 23 shards, from the detached checkout:

```
LC_ALL=C BOARD_HOST=<lease> BOARD_BOOT=uboot-sd RUN_BOUND=700 \
BOARD_CONSOLE_LOG=<task dir>/dk.console \
MP2_SWEEP_RUNNER='bash tools/board.sh stm32mp257f-dk' \
tools/cts/mp2-deqp-sweep.sh --budget-ms 12500 --first 0 --last 22 \
    build/deqp/stm32mp257f-dk-2f540d98/zephyr/zephyr.bin <sweep>
```

Each shard is `tools/board.sh stm32mp257f-dk run slot-NNNN.bin
<sweep>/run/shard-NNNN shard-NNNN`: board.sh takes the lease and hands the
env-armed one-shot to `tools/board-stm32mp2.sh` (stage, arm, reboot, U-Boot
loads and runs the image, the board comes back to ST's Linux, clean-up).

The A35 console is the farm's leased serial console, reachable only through
its MCP server. The console file was filled by a process, not by hand:
`tools/cts/imx8mp-glmark2-console-relay.py <the console MCP's URL>
<task dir>/dk.console --from-now` was started before the sweep and ran
through all of it. Once a second it calls the server's `serial_read` with
`since` = the offset it has reached, turns the server's `\xNN` escapes back
into bytes and appends them, so the file holds the console's bytes in the
order the board sent them. It never writes to the console. It ended with
`relay: 3136227 bytes, lost 0`: the server's buffer dropped nothing
between two reads. The runner followed that file from its size at each
shard's capture start (`meta.txt`: `console_capture=file`). The runner's
`meta.txt` text for that mode names `tools/console_unescape.py` as the
appender; here the relay did the same job.

`shard-NNNN.log` is what the sweep writes: the runner's output, then the
run's `console.txt` (`HH:MM:SS line`, stamped when the runner read the
file, at its 5 s polls, so the stamps are not per-case times). The console
text runs from the previous shard's Linux shutdown through TF-A, OP-TEE,
U-Boot, the image's run (every `deqp: <Status> <case>` line with its
`  <Status> (<message>)` line, the end block) and back to the ST Linux
login, ANSI colour codes included. Before the commit, MAC addresses
(`<mac>`), the e-mail address of the kernel's `pps_core` line (`<email>`)
and the sweep's record path (`<sweep>`) were replaced; the runner had
already replaced the board's ssh host and the host name derived from it
(`<board-host>`). `mp2-log-redact-check.sh` is clean.

The runner's U-Boot hook was installed when the session started (`status`:
`install: ok`, stock boot files unchanged since install, no `yako_once`
pending, `left behind: nothing recorded`) and was left installed; the
`status` after the sweep said the same, and no staged image is left on
`/boot/yakogl`. `findmnt /var/tmp` on the board printed nothing: `/var/tmp`
is on the rootfs, so board.sh's lease file survives the reboots.

## Verdicts

One line per shard, as the runner printed it under `tools/board.sh`:

```
board-stm32mp2.sh stm32mp257f-dk shard-0000 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0001 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=59s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0002 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0003 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=65s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0004 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0005 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0006 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=84s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0007 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=65s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0008 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0009 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=76s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0010 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0011 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=78s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0012 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0013 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=228s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0014 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0015 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0016 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0017 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0018 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=60s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0019 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0020 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0021 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0022 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000
```

`verdict=failed` (rc 4) is shard 10, with 12 dEQP Fails
(`fbo.render.color.mix_{,npot_}tex2d_{rgb,rgba,bgra}{,_depth_component16}`,
each `Image comparison failed`); the board came back from every run. Each
log's `deqp: summary` reads `125 cases begun, 125 with a result, 0
without`. No hang, no refusal, no run cut by the lifetime, no reset other
than the layer's own PSCI SYSTEM_RESET at the end (BL2: `Reset reason:
System reset (SYSRST) (0x2074). Warm boot.` after every run). Shard 13,
which holds the five `flush_finish` cases, ran 162.6 s of the image's
600 s lifetime, hence its longer `back_after`; the console stamps are poll
times, so which case took the time is not read from this record.

## Where the numbers come from

`cases.tsv` (`slices.py cases`, read from the shard logs) is the per-case
result and `times.tsv` the per-shard time; the commit message of this slice
gives the counts, the `mp2-p9-diff.py --report-only` line and the
comparison with the 7abb37b1 part 1. They are not copied into any document.

Session window: 2026-12-15 04:58 to 05:34 UTC (host clock).
