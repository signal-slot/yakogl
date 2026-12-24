<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK dEQP-GLES2 at b4282dbb, default image (ring-init flop reset on by default): the remaining lane-z shards, two boots each

Plan #548, item dk-default-rerun (ROADMAP stage 5, issues #7 and #1281).
These are the shards that hold the 35 remaining lane-z Fail cases of the
default report (the `2026-12-23-mp2-gles2-7d917455-*` slices; families
`lanez-fs-dynamic-indexing`, `lanez-vs-arithmetic` and `lanez-fs-arithmetic`
of `tools/cts/mp2-gles2-families.txt`). They ran again with the default DK
dEQP image of an origin/main commit, `b4282dbb`. That commit has `63cd4bafb`,
which makes `YAKOGL_STM32MP2_GC_FLOP_RESET` default y, and the flop-init-fix
`d19a6da49`. No option or knob is on the build line. This is a default slice
(no `variant=`): its commit is newer than 7d917455, so in the default report
its cases replace those shards' cases. These are the same shards that
`../2026-12-24-mp2-gles2-89192e49-flopinit/` ran with the option turned on by
hand. Measured on the STM32MP257F-DK.

## What ran, against what

| | |
|---|---|
| Commit | origin/main `b4282dbb` (`b4282dbb525ad17f9286eada7e2006aeb416f104`). It is the image's tree (`sample: build tree=b4282dbb5` in each console) and the runner's checkout (`build b4282dbb5` in each log's first runner line) |
| Stage 1 | the DK's own (`driver/samples/zephyr/deqp/README.md`, DK section): VK-GL-CTS `93bca01`, `BOARD=stm32mp257f_dk/stm32mp257fxx/a35 CFLAGS=-O2 CXXFLAGS=-O2 tools/cts/cts-build-zephyr.sh`, built on 2026-12-24 |
| Image | `west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 driver/samples/zephyr/deqp -- -DZEPHYR_MODULES=... -DYAKOGL_DIR=<yakogl> -DYAKOGL_WERROR=ON -DDEQP_SRC=<stage 1>/cts -DDEQP_BUILD=<stage 1>/build -DEXTRA_CONF_FILE=<yakogl>/tools/probes/stm32mp257f_dk/sdlog_conf/sdlog.conf`. The only conf fragment is the SD console channel's. No `-DCONFIG_*` is on the line. Zephyr `af17c0c8`, SDK 1.0.1. `zephyr.bin`: 11,283,608 bytes, sha256 `2ac5ed42f3284670255658fc5c3595a78e5dfdc459cb87ffde5f02678e4d61ee` |
| `.config` | `CONFIG_YAKOGL_STM32MP2_GC_FLOP_RESET=y` comes from its Kconfig default (`driver/zephyr/lib/board/stm32mp2/Kconfig`): neither `sdlog.conf`, the sample's confs nor the build line sets it. Also `CONFIG_DEQP_MP2_LANE_Z_MODE=0` (no knob), `CONFIG_DEQP_MP2_LANE_Z_LEVEL=y`, no `CONFIG_DEQP_MP2_LANE_Z_LEVEL_UNSPLIT`, no `CONFIG_DEQP_MP2_COLOROUT_T1`, no `CONFIG_YAKOGL_STM32MP2_GC_SH_EU_CG_OFF`, `CONFIG_YAKOGL_RAMLOG=y`, `CONFIG_YAKOGL_STM32MP2_SDLOG=y`, `CONFIG_DEQP_CASE="dEQP-GLES2.info.*"` (the default; each shard's list is written into the case slot) |
| Level line | Without the `LEVEL_UNSPLIT` test knob, the default image's level line reads `deqp: lane-z level=n/a step=unsplit-off rc=0` on every boot, so this slice has no lane-z level per boot. The flopinit slice has the level for the same image settings (exact on all 22 boots) |
| Lifetime / bound | `CONFIG_YAKOGL_STM32MP2_LIFETIME_S=600`, `RUN_BOUND=700` |
| Shard plan | `manifest.tsv` has this slice's rows. The plan is the 7d917455 sweep's: `cases.txt` sha256 `47d14a5e…` (17,165 cases) and `shards/manifest.tsv` sha256 `a2926a32…`, so shard N holds the same cases here as in the 7d917455 slices |

## Which shards

The same 11 shards as the flopinit slice: 34, 46, 47, 48, 58, 59, 60, 62,
79, 80 and 82. Together they hold all 35 Fail cases of the default report's
lane-z families.

## How the shards were run (2026-12-24)

This was an ssh-only session: no serial console, no display, no reset line
and no KVM. Every run was blind (`MP2_NO_CONSOLE=1`) through the SD console
channel (`MP2_SDLOG=1`). The runner's U-Boot hook was in place when the
board was first looked at. When the shards were started it was `absent`,
because the board had been given back in the meantime. It was put back with
`tools/board-stm32mp2.sh install`, which edits only the U-Boot environment
and keeps the pristine copy. Before that, the first try of shard 34 was
refused with runner exit 3 before the board was changed; its log is not in
this slice. Commands:

    MP2_NO_CONSOLE=1 MP2_SDLOG=1 RUN_BOUND=700 BOARD_HOST=<from the lease> \
    MP2_RAMLOG_CONFIG=<image>/zephyr/.config \
    tools/cts/mp2-deqp-sweep.sh --first <n> --last <m> --budget-ms 12500 <image>/zephyr/zephyr.bin <sweep>

Shard 34 ran alone first, and its console was checked: `gc_power:
flop-reset on`, the job ran, no stall, case results. The ranges 46..48,
58..60, 62, 79..80 and 82 ran next (`boot1/`). Then all eleven shards ran
again into a second sweep directory (`boot2/`). Every shard's sources line
reads `console_source=sdlog sdlog=ok row_eligible=yes sdlog_lost=-
runner_rc=0: counted`. No shard was retried, and every runner exit was 0.

Each `boot<k>/shard-NNNN.log` is the sweep's own log: the runner's output,
followed by that run's `console.txt`. The sweep directory in the runner's
record lines was replaced by `<run>/`. The runner had already replaced the
board's host name (`<board-host>`). `mp2-log-redact-check.sh` on this
directory: clean (44 files). `cases.tsv` and `slice.txt` were written by
`tools/cts/mp2-deqp-results.py --slice` from the 22 raw shard logs.
`slices.py cases --stdout` over the redacted logs gives the same case lines.
After the last run, `tools/board-stm32mp2.sh status` read `install: ok`,
`left behind: nothing recorded` and `stock boot files: unchanged since
install`. The hook was left installed.

## What the consoles show (the same on all 22 boots)

```
gc_power: flop-reset on
I: reset to idle: CLOCK_CONTROL=0x00070100 IDLE_STATE=0x7fffffff
I: mmu: on (PTA 0xfa801000 entry 0 -> MTLB 0xfa800000, safe page 0xfa802000)
I: fe: running the idle loop at 0xfa844000 (WAIT 24414 cycles)
I: flop reset: PPU job ran (input 0xfa854000 output 0xfa854180 shader 0xfa854300; opt-in)
I: render service up: 30 events, pool 65152 KiB free
deqp: lane-z level=n/a step=unsplit-off rc=0
deqp: lane-z mode=0
deqp: summary: 125 cases begun, 125 with a result, 0 without
```

The job line still says `opt-in`, the driver's fixed wording from before the
option was on by default. None of the 22 consoles has an `fe: not idle`
line, a `flop reset: pipe: not idle` line, `W: mmu: already enabled` or any
`E:` line. The only `W:` line is `AHB_CONTROL (0x3a8) reads 0xdeaddeac ...`,
which the flopinit and 27e77735 consoles have too.

## Fail per shard and per family

| shard | Fail at 7d917455 (default) | flopinit (89192e49, option by hand) | boot1 | boot2 |
|---|---|---|---|---|
| 0034 | 6 | 0 / 0 | 0 | 0 |
| 0046 | 1 | 0 / 0 | 0 | 0 |
| 0047 | 5 | 0 / 0 | 0 | 0 |
| 0048 | 1 | 0 / 0 | 0 | 0 |
| 0058 | 1 | 0 / 0 | 0 | 0 |
| 0059 | 8 | 0 / 0 | 0 | 0 |
| 0060 | 2 | 0 / 0 | 0 | 0 |
| 0062 | 2 | 0 / 0 | 0 | 0 |
| 0079 | 2 | 0 / 0 | 0 | 0 |
| 0080 | 1 | 0 / 0 | 0 | 0 |
| 0082 | 6 | 0 / 0 | 0 | 0 |

On each boot all 125 cases of the shard passed: 1,375 cases per set of
boots, every one Pass on both boots. These shards hold no NotSupported or
QualityWarning case.
`slices.py families --board mp2 --set gles2 --rules tools/cts/mp2-gles2-families.txt`
(the default report), before this slice and with it:

| family | before (7d917455 cases) | with this slice |
|---|---|---|
| lanez-fs-dynamic-indexing | Fail 7 | 0 (no longer listed) |
| lanez-vs-arithmetic | Fail 12 | 0 (no longer listed) |
| lanez-fs-arithmetic | Fail 16 | 0 (no longer listed) |

The other families are unchanged.

## Verdicts

One line per run, as the runner printed it: boot1 then boot2, in shard
order.

```
board-stm32mp2.sh stm32mp257f-dk shard-0034 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0046 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0047 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0048 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0058 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=65s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0059 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0060 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0062 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0079 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0080 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0082 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0034 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=49s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0046 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0047 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0048 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0058 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0059 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0060 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=58s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0062 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=62s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0079 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0080 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0082 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
```
