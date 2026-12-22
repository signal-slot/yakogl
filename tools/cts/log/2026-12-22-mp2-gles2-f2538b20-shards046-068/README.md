<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK dEQP-GLES2 at f2538b20, shards 46..68 (part 3 of 6)

Part 3 of the DK's whole dEQP-GLES2 sweep from one origin/main commit that
has zw-split-default (`87ac0838c`, "vivante: the ST profile keeps FS mul/mad
results out of lanes z and w"), plan #443 item dk-gles2-confirm (ROADMAP
stage 5, issues #7 and #1281). The split is the ST profile's default at this
commit: the image sets no lane-z knob. The procedure and the shard model are
the 7abb37b1 sweep's (`tools/cts/log/2026-12-12-mp2-gles2-7abb37b1-shards000-022/README.md`
and the P9 note, section 6): 138 shards of at most 125 cases. Measured on the
STM32MP257F-DK.

## What ran, against what

| | |
|---|---|
| Commit | origin/main `f2538b20` (`f2538b20670b785916932e0457e868798f534018`), the image's tree and the runner's checkout (`build f2538b206` in each log's first runner line) |
| Stage 1 | the DK's own (`driver/samples/zephyr/deqp/README.md`, DK section): VK-GL-CTS `93bca01861b0`, `BOARD=stm32mp257f_dk/stm32mp257fxx/a35 CFLAGS=-O2 CXXFLAGS=-O2 tools/cts/cts-build-zephyr.sh`, built on 2026-12-22 |
| Image | `DEQP_STAGE1_DK=<stage 1> tools/cts/board-stage.sh stm32mp257f-dk deqp` at `f2538b20`: `build/deqp/stm32mp257f-dk-f2538b20/zephyr/zephyr.bin`, 11,229,736 bytes, sha256 `d7f39f276016e955e44701c2598ceec6855b1b7389680b0aa53f131dbe6cb686`, footprint `0xa0000000..0xaa100000` (the stage's own check). The default build: no test knob, no `CONFIG_DEQP_QUIET_STAMPS` |
| Case slot | `mp2-deqp-slot.py show`: room 16,383 bytes; each shard's slot image is the `image sha256` of its runner line |
| Lifetime | `CONFIG_YAKOGL_STM32MP2_LIFETIME_S=600` |
| Runner bound | `RUN_BOUND=700` |
| Case list | `mp2-deqp-gles2.txt` minus `mp2-deqp-gles2-exclude.txt` at f2538b20 (excludes nothing), expanded as `mp2-deqp-sweep.sh` does: 17,165 cases, `cases.txt` sha256 `47d14a5e9abe302ae120c6622ee459ba3069cdea9086d74d578575fbe01e163b`, the same list as the 7abb37b1 sweep (`mp2-deqp-list-check.sh`: `ok, 83 groups, 0 excluded, 17165 mustpass cases to run`) |
| Shard plan | `mp2-deqp-shards.py cases.txt --out shards --budget-ms 12500 --max-bytes 16383`: 138 shards; `shards/manifest.tsv` sha256 `a2926a324fa2f366e838f66ceddda96274712d5d6156632cbebc175b95d88a84`, the same plan as the 7abb37b1 slices, so shard N holds the same cases there and here. `manifest.tsv` has this slice's rows |

## How a shard was run (2026-12-22)

The A35 console is reached through the farm's serial tool, so each shard ran
blind and the console came from that tool:

1. `python3 -I tools/cts/mp2-deqp-slot.py write <zephyr.bin> --case-list shards/shard-NNNN.txt -o slot-NNNN.bin`
2. `MP2_NO_CONSOLE=1 RUN_BOUND=700 tools/board-stm32mp2.sh run slot-NNNN.bin run/shard-NNNN shard-NNNN`
   (`BOARD_HOST` from the lease), the shards one after another.
3. The serial tool's buffer was read with `serial_read` (`max_bytes` at most
   262144) in replies that join without a gap (each `from_offset` the last
   `next_offset`; none truncated), saved as they came and turned back into
   the console's bytes by `tools/console_unescape.py --json`. The stream was
   cut into one piece per shard: from the Linux `reboot: Restarting system`
   line of the runner's reboot (or `systemd-shutdown[1]: Rebooting.` when the
   reset cut that line) to the ST Linux automatic login after the image's
   PSCI SYSTEM_RESET, with CRs and non-ASCII bytes dropped, then
   `tools/board-stm32mp2.sh judge <rundir> <piece>`, which writes the run's
   `console.txt` and prints the verdict line.
4. `shard-NNNN.log` is the runner's output, then the `judge` output, then that
   `console.txt`. Before the commit, MAC addresses (`<mac>`), the board's
   MAC-derived host name (`<board-hostname>`), the e-mail address of the
   kernel's `pps_core` line (`<email>`) and host paths (`<sweep>`,
   `<workspace>`, `<run>`) were replaced and control bytes written as
   `\xNN`; the runner had already replaced IPv4 addresses and the ssh host.
   `mp2-log-redact-check.sh` is clean.

The runner's U-Boot hook was already installed (`status`: `install: ok`,
`left behind: nothing recorded`, stock boot files unchanged since install).
An interrupted earlier attempt of this item had left a staged one-shot image
on `/boot/yakogl`; it was removed with `tools/board-stm32mp2.sh disarm` before
shard 0 ran, and no shard of that attempt is in these slices.

The serial capture has no time stamps, so there are no per-case times; the
per-shard time in `times.tsv` is the layer's own
`mp2: board: run over: PSCI SYSTEM_RESET at <n> ms`.

## Verdicts

One line per shard, as `judge` printed it:

```
board-stm32mp2.sh stm32mp257f-dk shard-0046 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0047 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0048 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0049 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0050 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0051 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0052 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0053 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0054 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0055 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=60s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0056 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=64s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0057 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0058 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0059 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0060 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000002,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0061 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0062 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0063 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0064 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0065 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0066 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0067 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=61s resets=absent record=594b0201,00000001,00000000,00000000 console=external
board-stm32mp2.sh stm32mp257f-dk shard-0068 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=external
```

## Where the numbers come from

`cases.tsv` (`slices.py cases`) is the per-case result and `times.tsv` the
per-shard time; the commit message of this slice gives the counts and the
comparison with the 7abb37b1 slices. They are not copied into any document.
