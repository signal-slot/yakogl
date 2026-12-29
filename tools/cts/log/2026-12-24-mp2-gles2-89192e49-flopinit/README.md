<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK dEQP-GLES2 at 89192e49 with the ring-init flop reset on, no lane-z knob: the remaining lane-z shards, two boots each

Plan #548, item flop-init-boot (ROADMAP stage 5, issues #7 and #1281). The
shards that hold the 35 remaining lane-z Fail cases of the default report
(the `2026-12-23-mp2-gles2-7d917455-*` slices; families
`lanez-fs-dynamic-indexing`, `lanez-vs-arithmetic` and `lanez-fs-arithmetic`
of `tools/cts/mp2-gles2-families.txt`) were run again with the driver option
`CONFIG_YAKOGL_STM32MP2_GC_FLOP_RESET=y`. That option runs the PPU
flop-reset job at every ring init. The run is from an origin/main commit
that has the flop-init-fix (`d19a6da49`, the job's second wait no longer
waits on the front end in its idle loop). No lane-z knob mode is set. This
is a variant slice (`variant=flopinit`): it does not replace the default
report's shards. Measured on the STM32MP257F-DK.

## What ran, against what

| | |
|---|---|
| Commit | origin/main `89192e49` (`89192e49119262e7de6da634ae10cf27fa3a0db6`; it contains `d19a6da49`), the image's tree (`sample: build tree=89192e491` in each console) and the runner's checkout (`build 89192e491` in each log's first runner line) |
| Stage 1 | the DK's own (`driver/samples/zephyr/deqp/README.md`, DK section): VK-GL-CTS `93bca01`, `BOARD=stm32mp257f_dk/stm32mp257fxx/a35 CFLAGS=-O2 CXXFLAGS=-O2 tools/cts/cts-build-zephyr.sh`, built on 2026-12-24 |
| Image | `west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 driver/samples/zephyr/deqp -- -DYAKOGL_WERROR=ON -DDEQP_SRC=<stage 1>/cts -DDEQP_BUILD=<stage 1>/build '-DCONFIG_DEQP_CASE="dEQP-GLES2.info.*"' -DEXTRA_CONF_FILE=<yakogl>/tools/probes/stm32mp257f_dk/sdlog_conf/sdlog.conf -DCONFIG_DEQP_MP2_LANE_Z_LEVEL_UNSPLIT=y -DCONFIG_YAKOGL_STM32MP2_GC_FLOP_RESET=y` (with `-DZEPHYR_MODULES` and `-DYAKOGL_DIR` as `board-stage.sh`'s `dk_build` passes them; Zephyr `af17c0c8`, SDK 1.0.1): `zephyr.bin` 11,283,608 bytes, sha256 `01796eb9accfa5859ccc82a72b5b82a2ae9508964d08863cc094758efd0163ad`, footprint 168,890,368 bytes (the runner's line). `.config`: `CONFIG_YAKOGL_STM32MP2_GC_FLOP_RESET=y`, `CONFIG_DEQP_MP2_LANE_Z_MODE=0` (no knob), no `CONFIG_DEQP_MP2_COLOROUT_T1`, no `CONFIG_YAKOGL_STM32MP2_GC_SH_EU_CG_OFF`, `CONFIG_YAKOGL_RAMLOG=y`, `CONFIG_YAKOGL_STM32MP2_SDLOG=y`. The ramlog.conf fragment is not added. |
| Level line | `CONFIG_DEQP_MP2_LANE_Z_LEVEL_UNSPLIT=y` is the same test knob the 27e77735 rerun slices used. It compiles only the level draw without the z/w split; the cases keep the default compile. So each boot prints its lane-z level before the first case. |
| Lifetime / bound | `CONFIG_YAKOGL_STM32MP2_LIFETIME_S=600`, `RUN_BOUND=700` |
| Shard plan | `manifest.tsv` has this slice's rows. The plan is the 7d917455 sweep's: `cases.txt` sha256 `47d14a5e…` (17,165 cases) and `shards/manifest.tsv` sha256 `a2926a32…`, so shard N holds the same cases here as in the 7d917455 slices. |

## Which shards

Each of the 35 Fail cases in the default report's cases.tsv was found in
the shard log of its 7d917455 slice. That gives 11 shards: 34 (6 Fail),
46 (1), 47 (5), 48 (1), 58 (1), 59 (8), 60 (2), 62 (2), 79 (2), 80 (1),
82 (6). Shards 61, 81 and 118..120, which the 27e77735 reruns also ran,
hold none of the 35 and were not run here.

## How the shards were run (2026-12-24)

This was an ssh-only session: no serial console, no display, no reset line,
no KVM. Every run was blind (`MP2_NO_CONSOLE=1`). The image copied its
console from the printk ring to raw card sectors before its PSCI reset,
and the runner read it back over ssh (`MP2_SDLOG=1`). The runner's U-Boot
hook was not on the card at the start (`install: absent`). It was put in
place first with `tools/board-stm32mp2.sh install`. That edits only the
U-Boot environment, and the pristine copy is kept. The board was left with
it installed. Commands:

    MP2_NO_CONSOLE=1 MP2_SDLOG=1 RUN_BOUND=700 BOARD_HOST=<from the lease> \
    MP2_RAMLOG_CONFIG=<image>/zephyr/.config \
    tools/cts/mp2-deqp-sweep.sh --first <n> --last <m> --budget-ms 12500 <image>/zephyr/zephyr.bin <sweep>

Shard 34 ran alone first, and its console was checked: flop reset on, the
job ran, no stall, case results. Then the ranges 46..48, 58..60, 62,
79..80 and 82 ran (`boot1/`). All eleven shards then ran a second time
into a second sweep directory (`boot2/`), so every shard has two separate
boots. Every shard's sources line reads
`console_source=sdlog sdlog=ok row_eligible=yes sdlog_lost=- runner_rc=0: counted`.
No shard was retried, and every runner exit was 0.

An earlier attempt in the same item was cut off when its task machine went
away. Its image came from the same commit and options but was not byte for
byte the same. It ran shard 34 three times, 46 and 47 twice, and the other
eight shards once, and every one of those consoles showed the same as below
(level `exact`, 0 Fail). Its logs were lost with the machine, so nothing of
it is in this slice. It was cut off during a third boot of shard 48, whose
result was never read. It left that boot's staged one-shot image on bootfs,
and `tools/board-stm32mp2.sh disarm` removed it before this slice's runs.

Each `boot<k>/shard-NNNN.log` is the sweep's own log: the runner's output,
then that run's `console.txt` (the decoded ring, from the image's first line
to `mp2: sdlog wrote 2048 sectors at 10485760`). Before the commit, the
sweep directory in the runner's record lines was replaced by `<run>/`. The
logs have no control bytes. The runner had already replaced the board's
host name (`<board-host>`) and IPv4 addresses. `mp2-log-redact-check.sh` on
this directory: clean. `cases.tsv` and `slice.txt` were written by
`tools/cts/mp2-deqp-results.py --slice` from the 22 raw shard logs, and
`variant=flopinit` was added by hand (the tool has no variant option).
`slices.py cases --stdout` over the redacted logs gives the same case lines.
Before the first run and after the last, `tools/board-stm32mp2.sh status`
read `left behind: nothing recorded`. After the last run it read
`stock boot files: unchanged since install`, and `/boot/yakogl` held only
its backup.

## What the consoles show (the same on all 22 boots)

```
gc_power: flop-reset on
I: reset to idle: CLOCK_CONTROL=0x00070100 IDLE_STATE=0x7fffffff
I: mmu: on (PTA 0xfa801000 entry 0 -> MTLB 0xfa800000, safe page 0xfa802000)
I: fe: running the idle loop at 0xfa844000 (WAIT 24414 cycles)
I: flop reset: PPU job ran (input 0xfa854000 output 0xfa854180 shader 0xfa854300; opt-in)
I: render service up: 30 events, pool 65152 KiB free
deqp: lane-z level=exact texel=0x80808080 even=2048/0/0/0 odd=2048/0/0/0 alpha=none
deqp: lane-z mode=0
deqp: summary: 125 cases begun, 125 with a result, 0 without
```

None of the 22 consoles has an `fe: not idle` line, a
`flop reset: pipe: not idle` line, `W: mmu: already enabled` or any `E:`
line. The only `W:` line is `AHB_CONTROL (0x3a8) reads 0xdeaddeac ...`, and
the 27e77735 rerun consoles have it too.

The lane-z level read `exact` on all 22 boots. The same level draw on the
27e77735 baseline image (no flop reset; `../2026-12-23-mp2-gles2-27e77735-rerun-base/`)
read high on 9 of its 16 boots, low on 6 and exact on 1.

## Fail per shard and per family

| shard | Fail at 7d917455 (default) | 27e77735 baseline (level / Fail) | 27e77735 mode 7 | boot1 (level / Fail) | boot2 (level / Fail) |
|---|---|---|---|---|---|
| 0034 | 6 | high / 6 | 0 | exact / 0 | exact / 0 |
| 0046 | 1 | high / 1 | 0 | exact / 0 | exact / 0 |
| 0047 | 5 | high / 6 | 0 | exact / 0 | exact / 0 |
| 0048 | 1 | high / 1 | 0 | exact / 0 | exact / 0 |
| 0058 | 1 | low / 0 | 0 | exact / 0 | exact / 0 |
| 0059 | 8 | high / 8 | 0 | exact / 0 | exact / 0 |
| 0060 | 2 | low / 0 | 0 | exact / 0 | exact / 0 |
| 0062 | 2 | high / 2 | 0 | exact / 0 | exact / 0 |
| 0079 | 2 | low / 0 | 0 | exact / 0 | exact / 0 |
| 0080 | 1 | high / 6 | 0 | exact / 0 | exact / 0 |
| 0082 | 6 | exact / 0 | 0 | exact / 0 | exact / 0 |

Each boot passed all 125 of its cases: 1,375 cases a boot set, every one
Pass on both boots, and no NotSupported or QualityWarning case is in these
shards. All 35 cases of the default report's lane-z families are among
them and Pass on both boots.
`slices.py families --board mp2 --set gles2 --variant flopinit --rules tools/cts/mp2-gles2-families.txt`
reads 0 not-pass cases in 0 families:

| family | default (7d917455) | variant lanez-mode7 (27e77735) | variant flopinit (this slice) |
|---|---|---|---|
| lanez-fs-dynamic-indexing | Fail 7 | 0 | 0 |
| lanez-vs-arithmetic | Fail 12 | 0 | 0 |
| lanez-fs-arithmetic | Fail 16 | 0 | 0 |

(The lanez-mode7 variant also ran the texture shards 118..120, which hold
its QualityWarning cases. This slice does not run them.)

What this slice does not show: the job's output buffer is never read (galcore
checks it only in debug builds). The reset's effect is seen only in the
level line and the case results above.

## Verdicts

One line per run, as the runner printed it, boot1 then boot2:

```
board-stm32mp2.sh stm32mp257f-dk shard-0034 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=63s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0046 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0047 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0048 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0058 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0059 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0060 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=65s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0062 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=50s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0079 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0080 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=50s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0082 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0034 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=46s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0046 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0047 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0048 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0058 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=51s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0059 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0060 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=59s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0062 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=71s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0079 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=57s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0080 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=70s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
board-stm32mp2.sh stm32mp257f-dk shard-0082 rc=0 verdict=done boot=uboot-sd row boot_verdict=complete result=record:APP back_after=52s resets=absent record=594b0201,00000001,00000000,00000000 console=sdlog
```
