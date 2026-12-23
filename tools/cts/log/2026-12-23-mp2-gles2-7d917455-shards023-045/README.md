<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK dEQP-GLES2 at 7d917455, shards 23..45 (part 2 of 6)

Part 2 of the DK's whole dEQP-GLES2 sweep from one origin/main commit that
has vs-split-default (`326b51bdf`, "vivante: the ST profile keeps VS mul/mad
results out of lanes z and w") beside zw-split-default (`87ac0838c`), plan
#443 item dk-gles2-vsdefault (ROADMAP stage 5, issues #7 and #1281). Both
splits are the ST profile's default at this commit: the image sets no lane-z
knob. The list, the shard model and the shard ranges are the f2538b20
sweep's (`tools/cts/log/2026-12-22-mp2-gles2-f2538b20-shards000-022/README.md`):
138 shards of at most 125 cases, so shard N holds the same cases there and
here. Measured on the STM32MP257F-DK.

## What ran, against what

| | |
|---|---|
| Commit | origin/main `7d917455` (`7d9174550abe73574cf8f271434c4ecd80f98ea0`), the image's tree (`sample: build tree=7d9174550` in each console) and the runner's checkout (`build 7d9174550` in each log's first runner line) |
| Stage 1 | the DK's own (`driver/samples/zephyr/deqp/README.md`, DK section): VK-GL-CTS `93bca01861b0`, `BOARD=stm32mp257f_dk/stm32mp257fxx/a35 CFLAGS=-O2 CXXFLAGS=-O2 tools/cts/cts-build-zephyr.sh`, built on 2026-12-23 |
| Image | `DEQP_STAGE1_DK=<stage 1> tools/cts/board-stage.sh stm32mp257f-dk deqp` at `7d917455`: `build/deqp/stm32mp257f-dk-7d917455/zephyr/zephyr.bin`, 11,237,928 bytes, sha256 `3d7398a7ccd28429852439df9d06236ccf6f36385e2dc11ad602189ee2358287`, footprint `0xa0000000..0xaa0fa000` (the stage's own check). The default build: `CONFIG_DEQP_MP2_LANE_Z_MODE=0` (`CONFIG_DEQP_MP2_LANE_Z` not set), no `CONFIG_DEQP_QUIET_STAMPS`; each console's `deqp: lane-z level=n/a` line is the default build's (no level draw) |
| Case slot | `mp2-deqp-slot.py show`: room 16,383 bytes; each shard's slot image is the `image sha256` of its runner line |
| Lifetime | `CONFIG_YAKOGL_STM32MP2_LIFETIME_S=600` |
| Runner bound | `RUN_BOUND=700` |
| Case list | `mp2-deqp-gles2.txt` minus `mp2-deqp-gles2-exclude.txt` at 7d917455, expanded by `mp2-deqp-sweep.sh`: `cases.txt` sha256 `47d14a5e9abe302ae120c6622ee459ba3069cdea9086d74d578575fbe01e163b`, the same list as the f2538b20 and 7abb37b1 sweeps |
| Shard plan | `mp2-deqp-shards.py cases.txt --out shards --budget-ms 12500 --max-bytes 16383`: 138 shards; `shards/manifest.tsv` sha256 `a2926a324fa2f366e838f66ceddda96274712d5d6156632cbebc175b95d88a84`, the same plan as the f2538b20 slices. `manifest.tsv` has this slice's rows |
| Baseline of the diff | the i.MX8MP's, `mp2-p9-diff.py`'s default |

## How the shards were run (2026-12-23)

`tools/cts/mp2-deqp-sweep.sh --first <n> --last <m> --budget-ms 12500
<zephyr.bin> <sweep>` (`BOARD_HOST` from the lease,
`BOARD_CONSOLE_LOG=<file>`, `RUN_BOUND=700`), the shards one after another:
0..22, then 23..137, then 51 again (below). Each shard was a row with the
console file (`tools/board-stm32mp2.sh`, header "The console file"): once
the runner's run directory said the board was back and cleaned up, the leased
console was read from the end of the previous read up to that moment in one
`serial_read` reply (`truncated` false, at most 262,144 bytes), and
appended through `tools/console_unescape.py --json --since <offset>`; the
replies join without a gap. That read holds the shard's image run and the ST
Linux boot after its PSCI SYSTEM_RESET, so each console here runs on to the
Linux login. Each `shard-NNNN.log` is the sweep's own: the runner's output,
then that run's `console.txt` (the runner's `HH:MM:SS` stamps, taken when
it read the file). Before the commit, MAC addresses (`<mac>`), the e-mail
address of the kernel's `pps_core` line (`<email>`) and the host path of
the runner's lock directory (`<run>`) were replaced, CRs dropped and other
control bytes written as `\xNN`; the runner had already replaced IPv4
addresses and the board's host name (`<board-host>`).
`mp2-log-redact-check.sh` on this directory: clean. Each sweep's own exit
was 1, from that check on the raw logs before this redaction.

Before shard 0, `tools/board-stm32mp2.sh status` read `install: ok`,
`left behind: nothing recorded`, stock boot files unchanged. An interrupted
earlier attempt of this item had left a staged one-shot image on
`/boot/yakogl`; it was removed with `tools/board-stm32mp2.sh disarm` before
shard 0 ran, and no shard of that attempt is in these slices. After the last
shard, `status` read the same and `/boot/yakogl` held only its backup.

Shard 23 ran twice. The first sweep over 23..137 was started under a 2 h
tool limit too short for 115 shards; it was stopped with SIGTERM while shard
23's runner had already rebooted the board into its one-shot. The runner
ended through its undo, the image ran while no runner followed the console, and
`tools/board-stm32mp2.sh disarm` then removed the staged image (`status`:
`left behind: nothing recorded`). That run's log was set aside; the shard 23
here is the next sweep's run, from the same slot image.

The serial capture has no board time stamps, so there are no per-case times;
the per-shard time in `times.tsv` is the layer's own
`mp2: board: run over: PSCI SYSTEM_RESET at <n> ms`.

## Verdicts

One line per shard, as the runner printed it:

```
board-stm32mp2.sh stm32mp257f-dk shard-0023 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0024 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=60s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0025 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=74s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0026 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=60s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0027 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=73s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0028 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0029 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0030 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=49s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0031 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0032 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0033 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=61s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0034 rc=4 verdict=failed boot=uboot-sd row boot_verdict=complete result=record:APP back_after=49s resets=absent record=594b0201,00000002,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0035 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=61s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0036 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0037 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=61s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0038 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=59s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0039 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0040 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0041 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0042 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=47s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0043 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0044 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000001,00000000,00000000
board-stm32mp2.sh stm32mp257f-dk shard-0045 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000
```

`verdict=failed` is a shard with at least one `Fail` case; every boot was
`complete`, no shard reached the lifetime, no case was without a result,
and every console's `yakogl: draws refused` line reads 0.

## Where the numbers come from

`cases.tsv` (`slices.py cases`) is the per-case result and `times.tsv` the
per-shard time and counts; the commit message of this slice gives the counts
and the comparison with the f2538b20 slices. They are not copied into any
document.

Record (gitignored): `records/stm32mp257f-dk/20261223-vsdefault-gles2-7d917455/`
(`cases.txt`, `shards/`, `run/shard-NNNN/<date>-shard-NNNN-<image>/` with
`INDEX.txt`, `meta.txt`, `console.raw`, `console.txt`, the raw
`shard-NNNN.log`, the sweep outputs and the serial tool's replies under
`serial/`).

Session window: 2026-12-23 10:37 to 14:03 UTC (host clock).
